//! Human and `--json` output.
//!
//! A command builds one report value. Its `Display` impl is the human output and its
//! `Serialize` impl is the JSON output, so the two cannot drift apart in content.

use std::fmt::Display;
use std::io::{self, Write};

use anyhow::Result;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Human,
    Json,
}

#[derive(Debug, Clone, Copy)]
pub struct Printer {
    format: Format,
}

impl Printer {
    pub fn new(json: bool) -> Self {
        Self {
            format: if json { Format::Json } else { Format::Human },
        }
    }

    /// Writes a report to stdout in the selected format.
    pub fn print<T: Display + Serialize>(self, report: &T) -> Result<()> {
        let mut stdout = io::stdout().lock();
        match self.format {
            Format::Human => writeln!(stdout, "{report}")?,
            Format::Json => {
                serde_json::to_writer_pretty(&mut stdout, report)?;
                writeln!(stdout)?;
            }
        }
        Ok(())
    }
}
