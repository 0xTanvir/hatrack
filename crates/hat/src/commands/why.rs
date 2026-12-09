//! `hat why`: which resolution rule picked the context.
//!
//! The spec also wants this to say which tool set each variable. That needs the record the hook
//! keeps of what it applied, so it waits for the hook.

use std::fmt;
use std::path::Path;

use anyhow::Result;
use serde::Serialize;

use super::{ContextRef, Snapshot};
use crate::ExitStatus;
use crate::context::{MARKER_FILE, PIN_VAR, Source};
use crate::printer::Printer;

#[derive(Serialize)]
struct Report<'a> {
    cwd: &'a Path,
    context: Option<ContextRef<'a>>,
    source: Option<Source>,
    /// The context file.
    file: Option<&'a Path>,
    state_dir: Option<&'a Path>,
}

impl fmt::Display for Report<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (Some(context), Some(source), Some(file), Some(state_dir)) =
            (&self.context, &self.source, self.file, self.state_dir)
        else {
            return write!(
                f,
                "no context\n\
                 {PIN_VAR} is not set, no {MARKER_FILE} is in {cwd} or above it, \
                 and no [match].paths entry is a prefix of it",
                cwd = self.cwd.display()
            );
        };

        writeln!(f, "context  {} ({})", context.id, context.name)?;
        writeln!(f, "rule     {source}")?;
        writeln!(f, "file     {}", file.display())?;
        write!(f, "state    {}", state_dir.display())
    }
}

pub(crate) fn run(printer: Printer) -> Result<ExitStatus> {
    let snapshot = Snapshot::capture()?;
    let resolution = snapshot.resolve()?;

    let report = match &resolution {
        Some(resolution) => Report {
            cwd: &snapshot.cwd,
            context: Some(resolution.context.into()),
            source: Some(resolution.source.clone()),
            file: Some(&resolution.context.file),
            state_dir: Some(&resolution.context.state_dir),
        },
        None => Report {
            cwd: &snapshot.cwd,
            context: None,
            source: None,
            file: None,
            state_dir: None,
        },
    };
    printer.print(&report)?;
    Ok(ExitStatus::Success)
}
