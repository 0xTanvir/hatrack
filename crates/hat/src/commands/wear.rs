//! `hat wear <id>`: pins this shell to a context. It works through the hook, which evaluates
//! what this command prints.

use anyhow::{Result, bail};

use crate::ExitStatus;

pub(crate) fn run(id: &str) -> Result<ExitStatus> {
    bail!(
        "cannot pin this shell to `{id}`: `hat wear` needs the shell hook, which is not implemented yet"
    )
}
