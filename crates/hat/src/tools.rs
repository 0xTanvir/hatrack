//! The tool contract: finding `hat-<name>`, running it, reading its description, and merging
//! what tools return.
//!
//! This module is a future `hat_runner` crate. It must not import clap, `hats` or `shell`.

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail};
use serde::{Deserialize, Serialize};

/// The `version` field of the input. It changes only for a breaking change.
pub const CONTRACT_VERSION: u32 = 1;

/// How long one call of the contract may run.
pub const TIME_LIMIT: Duration = Duration::from_secs(5);

/// What a tool reads on stdin for both `activate` and `deactivate`.
#[derive(Debug, Clone, Serialize)]
pub struct Input {
    pub version: u32,
    pub hat: HatRef,
    /// The `[tools.<name>]` section, with `~` and `{state_dir}` already expanded.
    pub config: serde_json::Value,
    pub state_dir: PathBuf,
    pub cwd: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
pub struct HatRef {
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

/// What `describe` prints.
#[derive(Debug, Clone, Deserialize)]
pub struct Description {
    pub version: u32,
    pub summary: Option<String>,
    #[serde(default)]
    pub settings: Vec<Setting>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Setting {
    pub key: String,
    #[serde(rename = "type")]
    pub kind: Kind,
    pub label: Option<String>,
    pub help: Option<String>,
    #[serde(default)]
    pub required: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    String,
    Path,
    Bool,
    Integer,
    /// Of strings.
    List,
    Table,
    /// A type from a later contract; treated like `Table`.
    #[serde(other)]
    Other,
}

impl Description {
    pub fn setting(&self, key: &str) -> Option<&Setting> {
        self.settings.iter().find(|setting| setting.key == key)
    }

    /// `exe` names the tool in the messages.
    pub fn problems(&self, exe: &str, config: &serde_json::Value) -> Vec<String> {
        let empty = serde_json::Map::new();
        let section = config.as_object().unwrap_or(&empty);
        let mut problems = Vec::new();
        for (key, value) in section {
            match self.setting(key) {
                None => problems.push(format!("has `{key}`, which {exe} does not read")),
                Some(setting) if !setting.kind.matches(value) => {
                    problems.push(format!("`{key}` should be {}", setting.kind.expected()));
                }
                Some(_) => {}
            }
        }
        for setting in &self.settings {
            if setting.required && !section.contains_key(&setting.key) {
                problems.push(format!("needs `{}`", setting.key));
            }
        }
        problems
    }
}

impl Kind {
    fn matches(self, value: &serde_json::Value) -> bool {
        match self {
            Kind::String | Kind::Path => value.is_string(),
            Kind::Bool => value.is_boolean(),
            Kind::Integer => value.is_i64(),
            Kind::List => value
                .as_array()
                .is_some_and(|items| items.iter().all(serde_json::Value::is_string)),
            Kind::Table => value.is_object(),
            Kind::Other => true,
        }
    }

    fn expected(self) -> &'static str {
        match self {
            Kind::String | Kind::Path => "a string",
            Kind::Bool => "true or false",
            Kind::Integer => "a whole number",
            Kind::List => "a list of strings",
            Kind::Table => "a table",
            Kind::Other => "the type the tool describes",
        }
    }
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

/// Lists every `hat-<name>` executable on `PATH` as `(name, path)`, sorted by name. Where two
/// directories hold the same name, the first one wins, as it does when the shell runs it.
pub fn installed() -> Vec<(String, PathBuf)> {
    let mut found: BTreeMap<String, PathBuf> = BTreeMap::new();
    let Some(path) = env::var_os("PATH") else {
        return Vec::new();
    };

    for dir in env::split_paths(&path) {
        let Ok(entries) = dir.read_dir() else {
            continue;
        };
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let Some(name) = file_name
                .to_str()
                .and_then(|name| name.strip_prefix("hat-"))
            else {
                continue;
            };
            // `Path::metadata` follows symlinks, which is how package managers install.
            let is_executable = entry
                .path()
                .metadata()
                .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0);
            if is_executable && !name.is_empty() {
                found.entry(name.to_owned()).or_insert_with(|| entry.path());
            }
        }
    }
    found.into_iter().collect()
}

/// Runs `<exe> activate` and parses the environment delta it prints.
///
/// `input` is JSON, not [`Input`], because the caller keeps the exact value to replay for
/// [`deactivate`].
pub fn activate(exe: &Path, input: &serde_json::Value) -> Result<Output> {
    let stdout = run(exe, "activate", Some(input), Stdio::inherit())?;
    serde_json::from_slice(&stdout)
        .with_context(|| format!("{} activate did not print valid JSON", display_name(exe)))
}

/// Runs `<exe> deactivate` with the input its `activate` got. Its output is ignored.
pub fn deactivate(exe: &Path, input: &serde_json::Value) -> Result<()> {
    run(exe, "deactivate", Some(input), Stdio::inherit()).map(drop)
}

/// An error means no usable description, not a broken tool: the call is optional. Stderr is
/// discarded because a tool without the call answers with a usage error.
pub fn describe(exe: &Path) -> Result<Description> {
    let name = display_name(exe);
    let stdout = run(exe, "describe", None, Stdio::null())?;
    let description: Description = serde_json::from_slice(&stdout)
        .with_context(|| format!("{name} describe did not print a valid description"))?;
    if description.version != CONTRACT_VERSION {
        bail!(
            "{name} describes itself for contract version {}; this hat knows version \
             {CONTRACT_VERSION}",
            description.version
        );
    }
    let mut keys = BTreeSet::new();
    for setting in &description.settings {
        if !keys.insert(setting.key.as_str()) {
            bail!("{name} describe lists `{}` twice", setting.key);
        }
    }
    Ok(description)
}

/// Runs one call of the contract and returns the tool's stdout.
///
/// Stdout is always a pipe. `hat export` prints code that the shell evaluates, so a tool that
/// wrote to hat's own stdout would be running shell code.
fn run(
    exe: &Path,
    call: &str,
    input: Option<&serde_json::Value>,
    stderr: Stdio,
) -> Result<Vec<u8>> {
    let name = display_name(exe);
    let deadline = Instant::now() + TIME_LIMIT;

    let mut child = Command::new(exe)
        .arg(call)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(stderr)
        .spawn()
        .with_context(|| format!("failed to start {}", exe.display()))?;

    // The input is far smaller than a pipe buffer, so this write cannot block. A tool that
    // exits without reading stdin closes the pipe; that is its choice, so the error is ignored.
    // Dropping the handle at the end of the block closes stdin, which the tool sees as EOF.
    if let (Some(mut stdin), Some(input)) = (child.stdin.take(), input) {
        let _ = stdin.write_all(input.to_string().as_bytes());
    }

    // std has no "wait with a timeout", so a thread drains stdout while this one polls for
    // exit. Draining matters by itself: a tool that fills the pipe would otherwise block forever.
    let mut pipe = child.stdout.take().expect("stdout was piped");
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut stdout = Vec::new();
        let _ = pipe.read_to_end(&mut stdout);
        let _ = sender.send(stdout);
    });

    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            bail!(
                "{name} {call} did not finish in {} seconds",
                TIME_LIMIT.as_secs()
            );
        }
        thread::sleep(Duration::from_millis(1));
    };

    if !status.success() {
        bail!("{name} {call} failed ({status})");
    }

    // The tool has exited, so its stdout is normally at EOF already. It is not if the tool left
    // a background process holding the pipe open, and that must not hang the prompt.
    let remaining = deadline.saturating_duration_since(Instant::now());
    receiver.recv_timeout(remaining).map_err(|_| {
        anyhow::anyhow!("{name} {call} exited but something it started still holds its stdout")
    })
}

fn display_name(exe: &Path) -> String {
    exe.file_name()
        .unwrap_or(exe.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// One variable after merging: set to `value`, or unset when `value` is `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merged {
    pub name: String,
    pub value: Option<String>,
    /// The source that asked for it. For a value two sources agree on, the first one.
    pub by: String,
}

/// Merges deltas into one change per variable, in the order the variables first appear.
///
/// Each delta comes with the name of its source, which is only used for attribution and in
/// error messages. Two sources may ask for the same value; asking for different ones is an error
/// that names both.
pub fn merge(deltas: Vec<(String, EnvDelta)>) -> Result<Vec<Merged>> {
    let mut merged: Vec<Merged> = Vec::new();

    for (source, delta) in deltas {
        let sets = delta
            .set
            .into_iter()
            .map(|(name, value)| (name, Some(value)));
        let unsets = delta.unset.into_iter().map(|name| (name, None));

        for (name, value) in sets.chain(unsets) {
            match merged.iter().find(|existing| existing.name == name) {
                None => merged.push(Merged {
                    name,
                    value,
                    by: source.clone(),
                }),
                Some(existing) if existing.value == value => {}
                Some(existing) => bail!(
                    "[{}] and [{source}] disagree about {name}: {} and {}",
                    existing.by,
                    show_value(existing.value.as_deref()),
                    show_value(value.as_deref()),
                ),
            }
        }
    }
    Ok(merged)
}

fn show_value(value: Option<&str>) -> String {
    match value {
        Some(value) => format!("`{value}`"),
        None => "unset".to_owned(),
    }
}
