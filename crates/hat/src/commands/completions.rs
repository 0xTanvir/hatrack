//! `hat completions <shell>`: prints a completion script.

use std::io::{self, Write};

use anyhow::Result;
use clap::CommandFactory;

use crate::ExitStatus;
use crate::args::Args;

pub(crate) fn run(shell: clap_complete::Shell) -> Result<ExitStatus> {
    let mut command = Args::command();
    let name = command.get_name().to_owned();

    // `generate` panics if the writer fails, so it writes to a buffer and the buffer goes to
    // stdout, where a closed pipe is an ordinary error.
    let mut script = Vec::new();
    clap_complete::generate(shell, &mut command, name, &mut script);
    io::stdout().lock().write_all(&script)?;
    Ok(ExitStatus::Success)
}
