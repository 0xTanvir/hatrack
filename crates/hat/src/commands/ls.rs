//! `hat ls`: every context, with the current one marked.

use std::fmt;
use std::path::PathBuf;

use anyhow::Result;
use serde::Serialize;

use super::Snapshot;
use crate::ExitStatus;
use crate::printer::Printer;

#[derive(Serialize)]
struct Report<'a> {
    contexts: Vec<Entry<'a>>,
    /// Only for the human message when there are no contexts.
    #[serde(skip)]
    dir: PathBuf,
}

#[derive(Serialize)]
struct Entry<'a> {
    id: &'a str,
    name: &'a str,
    current: bool,
}

impl fmt::Display for Report<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.contexts.is_empty() {
            return write!(f, "no contexts in {}", self.dir.display());
        }

        let width = self
            .contexts
            .iter()
            .map(|entry| entry.id.len())
            .max()
            .unwrap_or(0);
        for (index, entry) in self.contexts.iter().enumerate() {
            if index > 0 {
                writeln!(f)?;
            }
            let mark = if entry.current { '*' } else { ' ' };
            write!(f, "{mark} {:width$}  {}", entry.id, entry.name)?;
        }
        Ok(())
    }
}

pub(crate) fn run(printer: Printer) -> Result<ExitStatus> {
    let snapshot = Snapshot::capture()?;
    let current = snapshot
        .resolve()?
        .map(|resolution| resolution.context.id.as_str());

    let contexts = snapshot
        .contexts
        .iter()
        .map(|context| Entry {
            id: &context.id,
            name: &context.name,
            current: current == Some(context.id.as_str()),
        })
        .collect();
    printer.print(&Report {
        contexts,
        dir: snapshot.dirs.contexts_dir(),
    })?;
    Ok(ExitStatus::Success)
}
