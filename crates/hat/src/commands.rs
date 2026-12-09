//! One submodule per subcommand. They only wire `context`, `shell` and `tools` to the printer.

use std::env;
use std::path::PathBuf;

use anyhow::{Context as _, Result};
use serde::Serialize;

use crate::context::{self, Context, Dirs, PIN_VAR, Resolution};

pub(crate) mod completions;
pub(crate) mod current;
pub(crate) mod doctor;
pub(crate) mod hook;
pub(crate) mod ls;
pub(crate) mod off;
pub(crate) mod wear;
pub(crate) mod why;

/// What resolution reads from the process: the config, the current directory and the pin.
struct Snapshot {
    dirs: Dirs,
    cwd: PathBuf,
    pinned: Option<String>,
    contexts: Vec<Context>,
}

impl Snapshot {
    fn capture() -> Result<Self> {
        let dirs = Dirs::from_env()?;
        let cwd = env::current_dir().context("could not determine the current directory")?;
        let pinned = env::var(PIN_VAR).ok().filter(|id| !id.is_empty());
        let contexts = context::load_all(&dirs)?;
        Ok(Self {
            dirs,
            cwd,
            pinned,
            contexts,
        })
    }

    fn resolve(&self) -> Result<Option<Resolution<'_>>> {
        context::resolve(&self.contexts, &self.cwd, self.pinned.as_deref())
    }
}

/// The `{"id": ..., "name": ...}` object that every JSON report uses for a context.
#[derive(Serialize)]
struct ContextRef<'a> {
    id: &'a str,
    name: &'a str,
}

impl<'a> From<&'a Context> for ContextRef<'a> {
    fn from(context: &'a Context) -> Self {
        Self {
            id: &context.id,
            name: &context.name,
        }
    }
}
