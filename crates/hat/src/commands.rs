//! One submodule per subcommand. They only wire `hats`, `shell` and `tools` to the printer.

use std::env;
use std::path::PathBuf;

use anyhow::{Context as _, Result, bail};
use serde::Serialize;

use crate::ExitStatus;
use crate::hats::{self, Dirs, Hat, PIN_VAR, Resolution};

pub(crate) mod completions;
pub(crate) mod current;
pub(crate) mod doctor;
pub(crate) mod export;
pub(crate) mod hook;
pub(crate) mod ls;
pub(crate) mod new;
pub(crate) mod off;
pub(crate) mod rm;
pub(crate) mod tool;
pub(crate) mod wear;
pub(crate) mod why;

/// What resolution reads from the process: the config, the current directory and the pin.
struct Snapshot {
    dirs: Dirs,
    cwd: PathBuf,
    pinned: Option<String>,
    focus: Option<String>,
    hats: Vec<Hat>,
}

impl Snapshot {
    fn capture() -> Result<Self> {
        let dirs = Dirs::from_env()?;
        let cwd = env::current_dir().context("could not determine the current directory")?;
        let pinned = env::var(PIN_VAR).ok().filter(|id| !id.is_empty());
        let focus = hats::read_focus(&dirs);
        let loaded = hats::load_all(&dirs)?;
        for err in &loaded.errors {
            eprintln!("hat: warning: {}", format!("{err:#}").trim_end());
        }
        let hats = loaded.hats;
        Ok(Self {
            dirs,
            cwd,
            pinned,
            focus,
            hats,
        })
    }

    fn resolve(&self) -> Result<Option<Resolution<'_>>> {
        hats::resolve(
            &self.hats,
            &self.cwd,
            self.pinned.as_deref(),
            self.focus.as_deref(),
        )
    }
}

/// The `{"id": ..., "name": ...}` object that every JSON report uses for a hat.
#[derive(Serialize)]
struct HatRef<'a> {
    id: &'a str,
    name: &'a str,
}

impl<'a> From<&'a Hat> for HatRef<'a> {
    fn from(hat: &'a Hat) -> Self {
        Self {
            id: &hat.id,
            name: &hat.name,
        }
    }
}

/// The answer of `hat wear` and `hat off` when the binary is called directly. A process cannot
/// change its parent shell, so both only work through the `hat` function the hook defines.
fn hook_required(command: &str) -> Result<ExitStatus> {
    bail!(
        "`hat {command}` changes the current shell, which needs the shell hook.\n\
         Add this line to ~/.zshrc and open a new shell:\n\n    eval \"$(hat hook zsh)\""
    )
}
