//! `hat hook <shell>`: prints the shell integration.

use std::io::{self, Write};
use std::{env, path};

use anyhow::{Context as _, Result};

use crate::ExitStatus;
use crate::shell::{self, Shell};

pub(crate) fn run(shell: Shell) -> Result<ExitStatus> {
    // `absolute` does not resolve symlinks. That is on purpose: a package manager's stable
    // symlink, such as /opt/homebrew/bin/hat, survives an upgrade and the versioned path behind
    // it does not.
    let exe = env::current_exe()
        .and_then(path::absolute)
        .context("could not determine the path of the hat binary")?;

    let script = shell::hook_script(shell, &exe);
    io::stdout().lock().write_all(script.as_bytes())?;
    Ok(ExitStatus::Success)
}
