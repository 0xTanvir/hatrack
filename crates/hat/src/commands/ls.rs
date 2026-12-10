//! `hat ls`: every hat, with the current one marked.

use std::fmt;
use std::path::PathBuf;

use anyhow::Result;
use serde::Serialize;

use super::Snapshot;
use crate::ExitStatus;
use crate::printer::Printer;

#[derive(Serialize)]
struct Report<'a> {
    hats: Vec<Entry<'a>>,
    /// Only for the human message when there are no hats.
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
        if self.hats.is_empty() {
            return write!(f, "no hats in {}", self.dir.display());
        }

        let width = self
            .hats
            .iter()
            .map(|entry| entry.id.len())
            .max()
            .unwrap_or(0);
        for (index, entry) in self.hats.iter().enumerate() {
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
        .map(|resolution| resolution.hat.id.as_str());

    let hats = snapshot
        .hats
        .iter()
        .map(|hat| Entry {
            id: &hat.id,
            name: &hat.name,
            current: current == Some(hat.id.as_str()),
        })
        .collect();
    printer.print(&Report {
        hats,
        dir: snapshot.dirs.hats_dir(),
    })?;
    Ok(ExitStatus::Success)
}
