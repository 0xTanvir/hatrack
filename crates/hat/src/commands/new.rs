//! `hat new <id>`: writes a new hat file from flags, after the checks the Hatrack form makes.
//!
//! The file is written by `hats::create`, the code behind the form's Create button, so the two
//! refuse the same hats. The variable names go through `shell::validate`, the rule the hook
//! applies before it exports a variable.

use std::collections::BTreeSet;
use std::env;
use std::io::{self, Write as _};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context as _, Result, bail};

use crate::ExitStatus;
use crate::hats::{self, Dirs, Draft, Hat, Overlap};
use crate::shell::{self, Assignment};

pub(crate) fn run(
    id: &str,
    name: Option<&str>,
    paths: &[String],
    env: &[(String, String)],
    dry_run: bool,
) -> Result<ExitStatus> {
    let dirs = Dirs::from_env()?;

    let name = name.unwrap_or(id).trim();
    if name.is_empty() {
        bail!("a hat needs a name; leave out --name to use the id");
    }

    // A relative path only means something here, in the shell that typed it, so it is made
    // absolute before it goes into the file.
    let cwd = env::current_dir().context("could not determine the current directory")?;
    let paths = paths
        .iter()
        .map(|path| file_path(path, &cwd, &dirs.home))
        .collect();

    // A name the hook would refuse when it applies the hat is refused now, with its message.
    let mut names = BTreeSet::new();
    for (var, value) in env {
        shell::validate(&[Assignment {
            name: var.clone(),
            value: Some(value.clone()),
            by: "env".to_owned(),
        }])?;
        if !names.insert(var) {
            bail!("--env sets `{var}` twice");
        }
    }

    let draft = Draft {
        id: id.to_owned(),
        name: name.to_owned(),
        paths,
        env: env.to_vec(),
    };
    let hat = if dry_run {
        hats::check_new(&dirs, &draft)?
    } else {
        hats::create(&dirs, &draft)?
    };
    let notes = notes(&hat, &dirs)?;

    if dry_run {
        // Stdout is the file and nothing else, so it can be redirected into one.
        io::stdout().lock().write_all(draft.to_toml().as_bytes())?;
        for note in &notes {
            eprintln!("hat: note: {note}");
        }
    } else {
        let mut out = io::stdout().lock();
        if hat.name == hat.id {
            writeln!(out, "created {}", hat.id)?;
        } else {
            writeln!(out, "created {} ({})", hat.id, hat.name)?;
        }
        writeln!(out, "  wrote  {}", hat.file.display())?;
        for note in &notes {
            writeln!(out, "  note   {note}")?;
        }
    }
    Ok(ExitStatus::Success)
}

/// What is worth knowing about the new hat's paths and is not wrong: a path inside or around
/// another hat's path, where the longer one wins, or no path at all.
fn notes(hat: &Hat, dirs: &Dirs) -> Result<Vec<String>> {
    let id = &hat.id;
    if hat.paths.is_empty() {
        return Ok(vec![format!(
            "no path selects {id}; a shell wears it when pinned with `hat wear {id}`, named by \
             a .hat.toml, or worn in Hatrack"
        )]);
    }

    // After `create` the new hat is one of the hats, and it is not an overlap of its own.
    let others: Vec<Hat> = hats::load_all(dirs)?
        .hats
        .into_iter()
        .filter(|other| other.id != *id)
        .collect();
    let mut notes = Vec::new();
    for path in &hat.paths {
        for clash in hats::overlaps(path, &others) {
            let (theirs, other) = (clash.path.display(), &clash.hat.id);
            let mine = path.display();
            notes.push(match clash.overlap {
                Overlap::Inside => format!(
                    "{mine} is inside {theirs}, which selects {other}; {id} wins in there, as \
                     the longer path"
                ),
                Overlap::Contains => format!(
                    "{mine} contains {theirs}, which selects {other}; {other} keeps it, as the \
                     longer path"
                ),
                // `check_new` refuses a path another hat has, so this is not reached.
                Overlap::Same => continue,
            });
        }
    }
    Ok(notes)
}

/// Writes a path the way a hat file keeps it.
///
/// A path in the home directory starts with `~`, so the file also works on a machine whose
/// home is elsewhere: the shell has expanded the `~` that was typed. A relative path is taken
/// from `cwd`, with `.` and `..` worked out here, since the directory need not exist yet.
fn file_path(typed: &str, cwd: &Path, home: &Path) -> String {
    // A `~` that reaches here was quoted, or came after `=`. The parser expands it.
    if typed.starts_with('~') {
        return typed.to_owned();
    }

    let mut path = PathBuf::new();
    // `join` keeps an absolute `typed` as it is.
    for component in cwd.join(typed).components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                path.pop();
            }
            other => path.push(other),
        }
    }

    // With `/` as home, every path would start with `~`.
    match path.strip_prefix(home) {
        Ok(rest) if home.parent().is_some() => {
            if rest.as_os_str().is_empty() {
                "~".to_owned()
            } else {
                format!("~/{}", rest.display())
            }
        }
        _ => path.display().to_string(),
    }
}
