//! Shell integration: the hook script, the per-shell state, and the code the hook evaluates.
//!
//! This module is a future `hat_shell` crate. It must not import clap, `context` or `tools`.
//!
//! The hook calls `hat export <shell>` and evaluates what it prints. Everything `hat` needs to
//! remember about one shell lives in that shell's environment, in [`STATE_VAR`]. [`plan`] and
//! [`render`] are pure: they read the environment through a closure and return a value.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

/// The environment variable that holds a shell's [`State`] as JSON.
pub const STATE_VAR: &str = "__HAT_STATE";

const STATE_VERSION: u32 = 1;

/// The shells `hat` can integrate with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shell {
    Zsh,
}

impl Shell {
    pub fn name(self) -> &'static str {
        match self {
            Shell::Zsh => "zsh",
        }
    }
}

/// What `hat` has applied to one shell, and how to undo it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    v: u32,
    /// The context this shell is in. `None` means no context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<Applied>,
    /// Why applying `context` failed. When this is set, `vars` and `tools` are empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// A fingerprint of the problems the hook last reported, so it reports each one once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reported: Option<String>,
    /// The tools that were activated, in order, with the input each one got.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<AppliedTool>,
    /// Every variable `hat` changed, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub vars: BTreeMap<String, Var>,
}

/// A context id and the fingerprint of its file when it was applied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Applied {
    pub id: String,
    pub fingerprint: String,
}

/// A tool that was activated. `input` is kept so that `deactivate` gets the same JSON even if
/// the context file has changed since.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedTool {
    pub name: String,
    pub input: serde_json::Value,
}

/// One variable `hat` changed. `None` means unset, for both fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Var {
    /// The context file section that asked for the change: `env` or `tools.<name>`.
    pub by: String,
    /// The value `hat` gave the variable.
    pub set: Option<String>,
    /// The value before `hat` touched it, restored when the shell leaves the context.
    pub prev: Option<String>,
}

/// A shell with no context.
impl Default for State {
    fn default() -> Self {
        Self {
            v: STATE_VERSION,
            context: None,
            error: None,
            reported: None,
            tools: Vec::new(),
            vars: BTreeMap::new(),
        }
    }
}

impl State {
    /// The same state with a different record of what was reported.
    #[must_use]
    pub fn with_reported(self, reported: Option<String>) -> Self {
        Self { reported, ..self }
    }

    /// Decodes the value of [`STATE_VAR`]. A value this build cannot read is `None`, which the
    /// caller treats as a shell with no context.
    pub fn decode(raw: &str) -> Option<Self> {
        let state: Self = serde_json::from_str(raw).ok()?;
        (state.v == STATE_VERSION).then_some(state)
    }

    pub fn encode(&self) -> String {
        serde_json::to_string(self).expect("a State always serializes")
    }
}

/// One change a context wants: set `name` to `value`, or unset it when `value` is `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assignment {
    pub name: String,
    pub value: Option<String>,
    pub by: String,
}

/// Where a shell should end up.
#[derive(Debug, Clone, Default)]
pub struct Target {
    pub context: Option<Applied>,
    pub error: Option<String>,
    pub reported: Option<String>,
    pub tools: Vec<AppliedTool>,
    /// At most one assignment per variable.
    pub vars: Vec<Assignment>,
}

/// One statement for the shell to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    Set { name: String, value: String },
    Unset { name: String },
}

/// The outcome of [`plan`]: what to run in the shell and what to remember afterwards.
#[derive(Debug, Clone)]
pub struct Plan {
    pub ops: Vec<Op>,
    pub state: State,
    /// Messages for the user. They go to stderr, never into the rendered code.
    pub warnings: Vec<String>,
}

/// Rejects assignments that cannot be rendered safely.
///
/// A tool's output is data, so a name is checked before it gets near the shell. Names that start
/// with `HAT_` or `__HAT_` belong to `hat`.
pub fn validate(vars: &[Assignment]) -> Result<()> {
    for var in vars {
        let Assignment { name, value, by } = var;
        let mut bytes = name.bytes();
        let starts_well = bytes
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_');
        if !starts_well || !bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            bail!("[{by}] sets `{name}`, which is not a valid variable name");
        }
        if name.starts_with("HAT_") || name.starts_with("__HAT_") {
            bail!("[{by}] sets `{name}`, but `HAT_` and `__HAT_` names are reserved for hat");
        }
        if value.as_deref().is_some_and(|value| value.contains('\0')) {
            bail!("[{by}] sets `{name}` to a value that contains a NUL byte");
        }
    }
    Ok(())
}

/// Works out how to move a shell from `old` to `target`.
///
/// `env` looks up a variable in the shell's current environment. The move has two steps: undo
/// what `old` applied, then apply `target` on top. Only the net difference becomes an [`Op`], so
/// a variable both contexts set to the same value is not touched.
pub fn plan(old: &State, env: impl Fn(&str) -> Option<String>, target: Target) -> Result<Plan> {
    validate(&target.vars)?;

    let mut warnings = Vec::new();
    // The value each touched variable should have at the end. `None` means unset.
    let mut wanted: BTreeMap<String, Option<String>> = BTreeMap::new();

    for (name, var) in &old.vars {
        if env(name) == var.set {
            wanted.insert(name.clone(), var.prev.clone());
        } else {
            // Someone changed it after hat did. Their value wins.
            warnings.push(format!(
                "{name} was changed after hat set it; leaving it as it is"
            ));
        }
    }

    let mut vars = BTreeMap::new();
    for Assignment { name, value, by } in target.vars {
        // If the old context also set this variable, `prev` is the value from before that.
        let prev = match wanted.get(&name) {
            Some(restored) => restored.clone(),
            None => env(&name),
        };
        wanted.insert(name.clone(), value.clone());
        vars.insert(
            name,
            Var {
                by,
                set: value,
                prev,
            },
        );
    }

    let ops = wanted
        .into_iter()
        .filter(|(name, value)| env(name) != *value)
        .map(|(name, value)| match value {
            Some(value) => Op::Set { name, value },
            None => Op::Unset { name },
        })
        .collect();

    let state = State {
        v: STATE_VERSION,
        context: target.context,
        error: target.error,
        reported: target.reported,
        tools: target.tools,
        vars,
    };
    Ok(Plan {
        ops,
        state,
        warnings,
    })
}

/// Renders a plan as code for `shell`: the ops, then the new state.
pub fn render(plan: &Plan, shell: Shell) -> String {
    let state = Op::Set {
        name: STATE_VAR.to_owned(),
        value: plan.state.encode(),
    };

    let mut script = String::new();
    for op in plan.ops.iter().chain([&state]) {
        // Writing to a String cannot fail.
        let _ = match (shell, op) {
            (Shell::Zsh, Op::Set { name, value }) => {
                writeln!(script, "export {name}={}", quote_posix(value))
            }
            (Shell::Zsh, Op::Unset { name }) => writeln!(script, "unset {name}"),
        };
    }
    script
}

/// Single-quotes a string for a POSIX-style shell. Inside single quotes only `'` is special.
fn quote_posix(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

/// Returns the script that `eval "$(hat hook <shell>)"` loads.
///
/// `exe` is the path of the running binary. The script calls it by that path so the hook keeps
/// working when `PATH` changes.
pub fn hook_script(shell: Shell, exe: &Path) -> String {
    let exe = quote_posix(&exe.to_string_lossy());
    match shell {
        Shell::Zsh => format!(
            r#"hat() {{
  case "$1" in
    wear|off)
      local code
      code="$({exe} export zsh "$@")" || return
      eval "$code"
      ;;
    *)
      {exe} "$@"
      ;;
  esac
}}
_hat_hook() {{
  eval "$({exe} export zsh)"
}}
autoload -Uz add-zsh-hook
add-zsh-hook precmd _hat_hook
add-zsh-hook chpwd _hat_hook
"#
        ),
    }
}
