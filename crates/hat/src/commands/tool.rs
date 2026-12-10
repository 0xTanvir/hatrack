//! `hat tool`: lists tools and edits a hat's `[tools.<name>]` sections.

use std::collections::BTreeMap;
use std::env;
use std::fmt;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use serde::Serialize;

use super::HatRef;
use crate::ExitStatus;
use crate::args::ToolCommand;
use crate::hats::{self, Dirs, Hat, HatEdit, SettingValue};
use crate::printer::Printer;
use crate::tools::{self, Description, Kind};

pub(crate) fn run(command: ToolCommand) -> Result<ExitStatus> {
    match command {
        ToolCommand::Ls { json } => ls(Printer::new(json)),
        ToolCommand::Add {
            id,
            tool,
            settings,
            dry_run,
        } => add(&id, &tool, &settings, dry_run),
        ToolCommand::Set {
            id,
            tool,
            settings,
            unset,
            dry_run,
        } => set(&id, &tool, &settings, &unset, dry_run),
        ToolCommand::Rm { id, tool } => rm(&id, &tool),
    }
}

fn add(id: &str, tool: &str, args: &[(String, String)], dry_run: bool) -> Result<ExitStatus> {
    let dirs = Dirs::from_env()?;
    check_tool_name(tool)?;
    let mut edit = HatEdit::open(&dirs, id)?;
    if edit.has_tool(tool) {
        bail!("hat `{id}` already has [tools.{tool}]; `hat tool set {id} {tool}` changes it");
    }

    // Running a tool no hat names yet is fine: naming it here is the consent.
    let description = description(tool);
    let settings = typed(tool, args, description.as_ref(), &dirs, &edit.hat().file)?;
    if let Some(description) = &description {
        let missing: Vec<String> = description
            .settings
            .iter()
            .filter(|setting| setting.required)
            .filter(|setting| !settings.iter().any(|(given, _)| *given == setting.key))
            .map(|setting| format!("`{}`", setting.key))
            .collect();
        if !missing.is_empty() {
            bail!(
                "{} needs {}; give each as KEY=VALUE",
                tools::executable_name(tool),
                and_list(&missing)
            );
        }
    }

    edit.add_tool(tool, &settings)?;
    finish(edit, &dirs, dry_run, "added", tool, "to")
}

fn set(
    id: &str,
    tool: &str,
    args: &[(String, String)],
    unset: &[String],
    dry_run: bool,
) -> Result<ExitStatus> {
    let dirs = Dirs::from_env()?;
    check_tool_name(tool)?;
    let mut edit = HatEdit::open(&dirs, id)?;
    if !edit.has_tool(tool) {
        bail!("hat `{id}` has no [tools.{tool}]; `hat tool add {id} {tool}` adds it");
    }
    if let Some((key, _)) = args.iter().find(|(key, _)| unset.contains(key)) {
        bail!("`{key}` is both set and unset");
    }

    let description = description(tool);
    let settings = typed(tool, args, description.as_ref(), &dirs, &edit.hat().file)?;
    // Unlisted keys may be unset, so a hand-written typo can be removed.
    if let Some(description) = &description
        && let Some(key) = unset.iter().find(|key| {
            description
                .setting(key)
                .is_some_and(|setting| setting.required)
        })
    {
        bail!(
            "{} needs `{key}`, so it cannot be unset",
            tools::executable_name(tool)
        );
    }

    edit.set_tool(tool, &settings, unset)?;
    finish(edit, &dirs, dry_run, "changed", tool, "in")
}

fn rm(id: &str, tool: &str) -> Result<ExitStatus> {
    let dirs = Dirs::from_env()?;
    check_tool_name(tool)?;
    let mut edit = HatEdit::open(&dirs, id)?;
    edit.remove_tool(tool)?;
    finish(edit, &dirs, false, "removed", tool, "from")
}

fn finish(
    edit: HatEdit,
    dirs: &Dirs,
    dry_run: bool,
    verb: &str,
    tool: &str,
    preposition: &str,
) -> Result<ExitStatus> {
    if dry_run {
        edit.check(dirs)?;
        io::stdout().lock().write_all(edit.to_toml().as_bytes())?;
        return Ok(ExitStatus::Success);
    }

    let hat = edit.save(dirs)?;
    let mut out = io::stdout().lock();
    writeln!(out, "{verb} {tool} {preposition} {}", label(&hat))?;
    writeln!(out, "  wrote  {}", hat.file.display())?;
    Ok(ExitStatus::Success)
}

/// Before the name goes into a `PATH` lookup.
fn check_tool_name(tool: &str) -> Result<()> {
    if !hats::is_valid_tool_name(tool) {
        bail!("`{tool}` is not a tool name; a tool name only contains a-z, 0-9, `-` and `_`");
    }
    Ok(())
}

fn description(tool: &str) -> Option<Description> {
    let exe = tools::executable_name(tool);
    let consequence = "so keys are not checked and every value is a string";
    match tools::find_executable(tool) {
        None => eprintln!("hat: warning: {exe} is not on PATH, {consequence}"),
        Some(path) => match tools::describe(&path) {
            Ok(description) => return Some(description),
            Err(err) => eprintln!(
                "hat: warning: {exe} gave no description, {consequence}\n  caused by: {err:#}"
            ),
        },
    }
    None
}

/// Types each value from the description; without one, every value is a string.
fn typed(
    tool: &str,
    args: &[(String, String)],
    description: Option<&Description>,
    dirs: &Dirs,
    file: &Path,
) -> Result<Vec<(String, SettingValue)>> {
    // A key given twice is a list's items.
    let mut grouped: Vec<(&str, Vec<&str>)> = Vec::new();
    for (key, value) in args {
        match grouped.iter_mut().find(|(seen, _)| seen == key) {
            Some((_, values)) => values.push(value),
            None => grouped.push((key, vec![value])),
        }
    }

    let exe = tools::executable_name(tool);
    let cwd = env::current_dir().context("could not determine the current directory")?;
    let mut settings = Vec::with_capacity(grouped.len());
    for (key, values) in grouped {
        // `config.a` would be written as one quoted key, not as `a` inside `config`.
        let bare = key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        if !bare {
            bail!(
                "`{key}` is not a key `hat tool` can set: a key is letters, digits, `_` and `-`, \
                 and a setting inside a table is edited in {}",
                file.display()
            );
        }

        let kind = match description {
            None => Kind::String,
            Some(description) => {
                let Some(setting) = description.setting(key) else {
                    let keys: Vec<String> = description
                        .settings
                        .iter()
                        .map(|setting| format!("`{}`", setting.key))
                        .collect();
                    if keys.is_empty() {
                        bail!("{exe} has no setting `{key}`; it takes no settings");
                    }
                    bail!("{exe} has no setting `{key}`; it takes {}", and_list(&keys));
                };
                setting.kind
            }
        };

        let value = match kind {
            Kind::Table => bail!(
                "`{key}` is a table in [tools.{tool}]; edit it in {}",
                file.display()
            ),
            Kind::Other => bail!(
                "`{key}` has a type this hat cannot write; edit it in {}",
                file.display()
            ),
            Kind::List => SettingValue::List(values.iter().map(|&v| v.to_owned()).collect()),
            Kind::String | Kind::Path | Kind::Bool | Kind::Integer => {
                let [value] = values[..] else {
                    bail!(
                        "`{key}` is given {} times; it takes one value",
                        values.len()
                    );
                };
                scalar(key, kind, value, &cwd, &dirs.home)?
            }
        };
        settings.push((key.to_owned(), value));
    }
    Ok(settings)
}

fn scalar(key: &str, kind: Kind, value: &str, cwd: &Path, home: &Path) -> Result<SettingValue> {
    Ok(match kind {
        Kind::Path if value.is_empty() => bail!("`{key}` needs a path"),
        // `hat` fills in `{state_dir}` when the tool runs.
        Kind::Path if value.starts_with("{state_dir}") => SettingValue::String(value.to_owned()),
        Kind::Path => SettingValue::String(hats::path_for_file(value, cwd, home)),
        Kind::Bool => match value {
            "true" => SettingValue::Bool(true),
            "false" => SettingValue::Bool(false),
            _ => bail!("`{key}` is true or false, not `{value}`"),
        },
        Kind::Integer => SettingValue::Integer(
            value
                .parse()
                .ok()
                .with_context(|| format!("`{key}` is a whole number, not `{value}`"))?,
        ),
        _ => SettingValue::String(value.to_owned()),
    })
}

/// `a`, `a and b`, `a, b and c`.
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

fn label(hat: &Hat) -> String {
    if hat.name == hat.id {
        hat.id.clone()
    } else {
        format!("{} ({})", hat.id, hat.name)
    }
}

#[derive(Serialize)]
struct Report<'a> {
    tools: Vec<Entry<'a>>,
}

#[derive(Serialize)]
struct Entry<'a> {
    name: String,
    executable: String,
    /// `None` when not on `PATH`.
    path: Option<PathBuf>,
    hats: Vec<HatRef<'a>>,
}

impl fmt::Display for Report<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.tools.is_empty() {
            return write!(
                f,
                "no hat-<name> executables on PATH, and no hat names a tool"
            );
        }

        let rows: Vec<(&str, String, String)> = self
            .tools
            .iter()
            .map(|entry| {
                let path = entry.path.as_ref().map_or_else(
                    || "not on PATH".to_owned(),
                    |path| path.display().to_string(),
                );
                let hats = if entry.hats.is_empty() {
                    "no hat".to_owned()
                } else {
                    let ids: Vec<&str> = entry.hats.iter().map(|hat| hat.id).collect();
                    ids.join(", ")
                };
                (entry.name.as_str(), path, hats)
            })
            .collect();
        let name_width = rows.iter().map(|row| row.0.len()).max().unwrap_or(0);
        let path_width = rows.iter().map(|row| row.1.len()).max().unwrap_or(0);
        for (index, (name, path, hats)) in rows.iter().enumerate() {
            if index > 0 {
                writeln!(f)?;
            }
            write!(f, "{name:name_width$}  {path:path_width$}  {hats}")?;
        }
        Ok(())
    }
}

/// Runs no tool: one that no hat names is not trusted.
fn ls(printer: Printer) -> Result<ExitStatus> {
    let dirs = Dirs::from_env()?;
    let loaded = hats::load_all(&dirs)?;
    for err in &loaded.errors {
        eprintln!("hat: warning: {}", format!("{err:#}").trim_end());
    }

    let entry = |name: &str, path: Option<PathBuf>| Entry {
        name: name.to_owned(),
        executable: tools::executable_name(name),
        path,
        hats: Vec::new(),
    };
    // Not a tool if no hat file could name it, such as `hat-git.bak`.
    let mut entries: BTreeMap<String, Entry<'_>> = tools::installed()
        .into_iter()
        .filter(|(name, _)| hats::is_valid_tool_name(name))
        .map(|(name, path)| (name.clone(), entry(&name, Some(path))))
        .collect();
    for hat in &loaded.hats {
        for section in &hat.tools {
            entries
                .entry(section.name.clone())
                .or_insert_with(|| entry(&section.name, None))
                .hats
                .push(HatRef::from(hat));
        }
    }

    printer.print(&Report {
        tools: entries.into_values().collect(),
    })?;
    Ok(ExitStatus::Success)
}
