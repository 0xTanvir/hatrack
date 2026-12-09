//! `hat why`: which resolution rule picked the context and which section set each variable.
//!
//! The rule is worked out fresh. The variables come from the state the hook keeps in this
//! shell's environment, which this process inherits.

use std::fmt;
use std::path::Path;

use anyhow::Result;
use serde::Serialize;

use super::{ContextRef, Snapshot};
use crate::ExitStatus;
use crate::context::{MARKER_FILE, PIN_VAR, Source};
use crate::printer::Printer;
use crate::shell::{STATE_VAR, State};

#[derive(Serialize)]
struct Report<'a> {
    cwd: &'a Path,
    context: Option<ContextRef<'a>>,
    source: Option<Source>,
    /// The context file.
    file: Option<&'a Path>,
    state_dir: Option<&'a Path>,
    /// Whether the hook is loaded in this shell.
    hook: bool,
    /// Whether this shell's environment is the one `context` asks for.
    applied: bool,
    /// Why applying `context` failed.
    error: Option<&'a str>,
    /// The variables hat has set in this shell.
    vars: Vec<VarLine<'a>>,
    /// The human explanation of `hook`, `applied` and `error`.
    #[serde(skip)]
    note: Option<String>,
}

#[derive(Serialize)]
struct VarLine<'a> {
    name: &'a str,
    /// The context file section that set it: `env` or `tools.<name>`.
    by: &'a str,
    /// `null` when hat unset the variable.
    value: Option<&'a str>,
}

impl fmt::Display for Report<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (&self.context, &self.source, self.file, self.state_dir) {
            (Some(context), Some(source), Some(file), Some(state_dir)) => {
                writeln!(f, "context  {} ({})", context.id, context.name)?;
                writeln!(f, "rule     {source}")?;
                writeln!(f, "file     {}", file.display())?;
                write!(f, "state    {}", state_dir.display())?;
            }
            _ => write!(
                f,
                "no context\n\
                 {PIN_VAR} is not set, no {MARKER_FILE} is in {cwd} or above it, \
                 no [match].paths entry is a prefix of it, \
                 and no focus context is worn",
                cwd = self.cwd.display()
            )?,
        }

        if !self.vars.is_empty() {
            let name_width = self
                .vars
                .iter()
                .map(|var| var.name.len())
                .max()
                .unwrap_or(0);
            // `+ 2` for the brackets around the section name.
            let by_width = self
                .vars
                .iter()
                .map(|var| var.by.len() + 2)
                .max()
                .unwrap_or(0);
            writeln!(f)?;
            for var in &self.vars {
                let by = format!("[{}]", var.by);
                let value = var.value.unwrap_or("(unset)");
                write!(f, "\n{:name_width$}  {by:by_width$}  {value}", var.name)?;
            }
        }

        if let Some(note) = &self.note {
            write!(f, "\n\n{note}")?;
        }
        Ok(())
    }
}

pub(crate) fn run(printer: Printer) -> Result<ExitStatus> {
    let snapshot = Snapshot::capture()?;
    let resolution = snapshot.resolve()?;

    let state = std::env::var(STATE_VAR)
        .ok()
        .as_deref()
        .and_then(State::decode);
    let hook = state.is_some();
    let state = state.unwrap_or_default();

    let wanted = resolution
        .as_ref()
        .map(|resolution| resolution.context.id.as_str());
    let in_shell = state.context.as_ref().map(|applied| applied.id.as_str());
    let applied = hook && wanted == in_shell && state.error.is_none();

    let note = if !hook {
        Some(
            "The shell hook is not loaded, so hat has set nothing in this shell.\n\
             Add this line to ~/.zshrc and open a new shell:\n\n    eval \"$(hat hook zsh)\""
                .to_owned(),
        )
    } else if wanted != in_shell {
        let now = in_shell.map_or("no context".to_owned(), |id| format!("`{id}`"));
        Some(format!(
            "This shell still has {now} applied. It changes at the next prompt."
        ))
    } else {
        state
            .error
            .as_ref()
            .map(|error| format!("Not applied: {error}"))
    };

    let vars = state
        .vars
        .iter()
        .map(|(name, var)| VarLine {
            name,
            by: &var.by,
            value: var.set.as_deref(),
        })
        .collect();

    let context = resolution.as_ref().map(|resolution| resolution.context);
    let report = Report {
        cwd: &snapshot.cwd,
        context: context.map(Into::into),
        source: resolution
            .as_ref()
            .map(|resolution| resolution.source.clone()),
        file: context.map(|context| context.file.as_path()),
        state_dir: context.map(|context| context.state_dir.as_path()),
        hook,
        applied,
        error: state.error.as_deref(),
        vars,
        note,
    };
    printer.print(&report)?;
    Ok(ExitStatus::Success)
}
