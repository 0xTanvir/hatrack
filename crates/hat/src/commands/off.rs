//! `hat off` without the hook. See `wear.rs`.

use anyhow::Result;

use super::hook_required;
use crate::ExitStatus;

pub(crate) fn run() -> Result<ExitStatus> {
    hook_required("off")
}
