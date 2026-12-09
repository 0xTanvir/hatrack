//! `hat` with no subcommand: the current context and, in one line, why it applies.

use std::fmt;

use anyhow::Result;
use serde::Serialize;

use super::{ContextRef, Snapshot};
use crate::ExitStatus;
use crate::context::Source;
use crate::printer::Printer;

#[derive(Serialize)]
struct Report<'a> {
    context: Option<ContextRef<'a>>,
    source: Option<Source>,
}

impl fmt::Display for Report<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (&self.context, &self.source) {
            (Some(context), Some(source)) => {
                write!(f, "{} ({}): {source}", context.id, context.name)
            }
            _ => write!(f, "no context"),
        }
    }
}

pub(crate) fn run(printer: Printer) -> Result<ExitStatus> {
    let snapshot = Snapshot::capture()?;
    let resolution = snapshot.resolve()?;

    let report = match resolution {
        Some(resolution) => Report {
            context: Some(resolution.context.into()),
            source: Some(resolution.source),
        },
        None => Report {
            context: None,
            source: None,
        },
    };
    printer.print(&report)?;
    Ok(ExitStatus::Success)
}
