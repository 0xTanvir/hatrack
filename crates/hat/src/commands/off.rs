//! `hat off`: removes the pin. It works through the hook, like `hat wear`.

use anyhow::{Result, bail};

use crate::ExitStatus;

pub(crate) fn run() -> Result<ExitStatus> {
    bail!("cannot remove the pin: `hat off` needs the shell hook, which is not implemented yet")
}
