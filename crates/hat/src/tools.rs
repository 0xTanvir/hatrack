//! The tool contract: finding `hat-<name>`, and the JSON it reads and writes.
//!
//! This module is a future `hat_runner` crate. It must not import clap, `context` or `shell`.
//!
//! Running tools is not implemented yet: spawning with the time limit, merging the deltas and
//! reporting conflicts all wait for the hook, which is the only caller.

use std::collections::BTreeMap;
use std::env;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// The `version` field of the input. It changes only for a breaking change.
pub const CONTRACT_VERSION: u32 = 1;

/// How long one `activate` or `deactivate` call may run.
pub const TIME_LIMIT: Duration = Duration::from_secs(5);

/// What a tool reads on stdin for both `activate` and `deactivate`.
#[derive(Debug, Clone, Serialize)]
pub struct Input {
    pub version: u32,
    pub context: ContextRef,
    /// The `[tools.<name>]` section, with `~` and `{state_dir}` already expanded.
    pub config: serde_json::Value,
    pub state_dir: PathBuf,
    pub cwd: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContextRef {
    pub id: String,
    pub name: String,
}

/// What `activate` writes to stdout. Fields this build does not know are ignored.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Output {
    #[serde(default)]
    pub env: EnvDelta,
    pub summary: Option<String>,
}

/// Environment changes a tool asks for. Only `hat` applies them, through the hook.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct EnvDelta {
    #[serde(default)]
    pub set: BTreeMap<String, String>,
    #[serde(default)]
    pub unset: Vec<String>,
}

/// The executable name for a `[tools.<name>]` section.
pub fn executable_name(tool: &str) -> String {
    format!("hat-{tool}")
}

/// Finds `hat-<tool>` on `PATH`.
pub fn find_executable(tool: &str) -> Option<PathBuf> {
    let name = executable_name(tool);
    let path = env::var_os("PATH")?;
    env::split_paths(&path)
        .map(|dir| dir.join(&name))
        .find(|candidate| {
            candidate
                .metadata()
                .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        })
}
