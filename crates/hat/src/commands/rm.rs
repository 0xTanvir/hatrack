//! `hat rm <id>`: deletes a hat's file after asking, and with `--purge` its state directory.

use std::env;
use std::io::{self, BufRead as _, IsTerminal as _, Write as _};
use std::path::PathBuf;

use anyhow::{Result, bail};

use crate::ExitStatus;
use crate::hats::{Dirs, PIN_VAR, Removal};

pub(crate) fn run(id: &str, purge: bool, yes: bool) -> Result<ExitStatus> {
    let dirs = Dirs::from_env()?;
    let removal = Removal::find(&dirs, id)?;

    // `find` fails when there is neither a file nor a state directory, so this is the one case
    // with nothing to do: the file is gone and only the state is left.
    if let (None, Some(state_dir), false) = (&removal.file, &removal.state_dir, purge) {
        bail!(
            "hat `{id}` has no file; only its state directory {} is left, and \
             `hat rm --purge {id}` deletes it",
            state_dir.display()
        );
    }

    let deleted: Vec<&PathBuf> = removal
        .file
        .iter()
        .chain(removal.state_dir.iter().filter(|_| purge))
        .collect();
    let label = match &removal.name {
        Some(name) => format!("{id} ({name})"),
        None => id.to_owned(),
    };

    if !yes {
        // The question goes to stderr and the answer comes from stdin, so both must be the
        // terminal. A script passes --yes instead.
        if !(io::stdin().is_terminal() && io::stderr().is_terminal()) {
            eprintln!(
                "hat: `hat rm` asks before it deletes anything, and there is no terminal to ask \
                 in; add --yes to remove `{id}`"
            );
            return Ok(ExitStatus::Usage);
        }
        let paths: Vec<String> = deleted
            .iter()
            .map(|path| path.display().to_string())
            .collect();
        if !confirm(&format!(
            "Remove {label}? This deletes {}.",
            paths.join(" and ")
        ))? {
            eprintln!("hat: nothing removed");
            return Ok(ExitStatus::Failure);
        }
    }

    removal.remove(&dirs, purge)?;

    let mut out = io::stdout().lock();
    writeln!(out, "removed {label}")?;
    for path in &deleted {
        writeln!(out, "  deleted  {}", path.display())?;
    }
    if !purge && let Some(state_dir) = &removal.state_dir {
        writeln!(
            out,
            "  kept     {}; `hat rm --purge {id}` deletes it",
            state_dir.display()
        )?;
    }
    if removal.focused {
        writeln!(
            out,
            "  cleared  the focus; {id} was worn in Hatrack for the whole machine"
        )?;
    }
    // The hook takes the hat off at the next prompt either way, but a pin stays until
    // `hat off`, and until then every `hat` command reports it.
    if env::var(PIN_VAR).is_ok_and(|pin| pin == id) {
        writeln!(
            out,
            "This shell is pinned to {id}; `hat off` removes the pin."
        )?;
    }
    Ok(ExitStatus::Success)
}

/// Asks a yes-or-no question on the terminal. Anything but `y` or `yes` is no.
fn confirm(question: &str) -> Result<bool> {
    {
        let mut err = io::stderr().lock();
        write!(err, "{question} [y/N] ")?;
        err.flush()?;
    }
    let mut answer = String::new();
    if io::stdin().lock().read_line(&mut answer)? == 0 {
        // Ctrl-D ends the input without a newline, and the next line would follow the question.
        eprintln!();
    }
    let answer = answer.trim();
    Ok(answer.eq_ignore_ascii_case("y") || answer.eq_ignore_ascii_case("yes"))
}
