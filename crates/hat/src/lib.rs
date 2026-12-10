//! `hat` switches a shell between hats, one for each company or client.
//!
//! The binary in `main.rs` is a thin wrapper around [`run`]. `hats`, `shell` and `tools` hold
//! the logic and do not depend on clap or on each other; `commands` wires them to the CLI.

use std::process::ExitCode;

use anyhow::Result;

pub use crate::args::Args;
use crate::args::Command;
use crate::printer::Printer;

pub mod args;
mod commands;
pub mod hats;
pub mod printer;
pub mod shell;
pub mod tools;

/// The exit codes `hat` promises to scripts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitStatus {
    /// The command did what was asked.
    Success,
    /// The command ran and failed.
    Failure,
    /// The command line was wrong. clap exits with this code itself on a parse error.
    Usage,
}

impl From<ExitStatus> for ExitCode {
    fn from(status: ExitStatus) -> Self {
        match status {
            ExitStatus::Success => ExitCode::from(0),
            ExitStatus::Failure => ExitCode::from(1),
            ExitStatus::Usage => ExitCode::from(2),
        }
    }
}

/// Runs one `hat` invocation.
pub fn run(args: Args) -> Result<ExitStatus> {
    match args.command {
        None => commands::current::run(Printer::new(args.json)),
        // `wear` and `off` are only reached when the `hat` shell function is not loaded. With
        // the hook, the function sends them to `export`.
        Some(Command::Wear { .. }) => commands::wear::run(),
        Some(Command::Off) => commands::off::run(),
        Some(Command::Why { json }) => commands::why::run(Printer::new(json)),
        Some(Command::Ls { json }) => commands::ls::run(Printer::new(json)),
        Some(Command::New {
            id,
            name,
            paths,
            env,
            dry_run,
        }) => commands::new::run(&id, name.as_deref(), &paths, &env, dry_run),
        Some(Command::Rm { id, purge, yes }) => commands::rm::run(&id, purge, yes),
        Some(Command::Tool { command }) => commands::tool::run(command),
        Some(Command::Doctor) => commands::doctor::run(),
        Some(Command::Hook { shell }) => commands::hook::run(shell.into()),
        Some(Command::Completions { shell }) => commands::completions::run(shell),
        Some(Command::Export { shell, action }) => commands::export::run(shell.into(), action),
    }
}
