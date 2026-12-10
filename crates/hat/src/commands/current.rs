//! `hat` with no subcommand: the current hat and, in one line, why it applies.

use std::fmt;

use anyhow::Result;
use serde::Serialize;

use super::{HatRef, Snapshot};
use crate::ExitStatus;
use crate::hats::Source;
use crate::printer::Printer;

#[derive(Serialize)]
struct Report<'a> {
    hat: Option<HatRef<'a>>,
    source: Option<Source>,
}

impl fmt::Display for Report<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (&self.hat, &self.source) {
            (Some(hat), Some(source)) => {
                write!(f, "{} ({}): {source}", hat.id, hat.name)
            }
            _ => write!(f, "no hat"),
        }
    }
}

pub(crate) fn run(printer: Printer) -> Result<ExitStatus> {
    let snapshot = Snapshot::capture()?;
    let resolution = snapshot.resolve()?;

    let report = match resolution {
        Some(resolution) => Report {
            hat: Some(resolution.hat.into()),
            source: Some(resolution.source),
        },
        None => Report {
            hat: None,
            source: None,
        },
    };
    printer.print(&report)?;
    Ok(ExitStatus::Success)
}
