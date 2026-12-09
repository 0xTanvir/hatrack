//! `hat wear <id>` without the hook. With the hook, the `hat` shell function sends `wear` to
//! `hat export`, so reaching this command means the hook is not loaded.

use anyhow::Result;

use super::hook_required;
use crate::ExitStatus;

pub(crate) fn run() -> Result<ExitStatus> {
    hook_required("wear")
}
