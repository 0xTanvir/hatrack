//! `hat hook <shell>`: prints the shell integration.

use std::io::{self, Write};

use anyhow::Result;

use crate::ExitStatus;
use crate::shell::{self, Shell};

pub(crate) fn run(shell: Shell) -> Result<ExitStatus> {
    let script = shell::hook_script(shell)?;
    io::stdout().lock().write_all(script.as_bytes())?;
    Ok(ExitStatus::Success)
}
