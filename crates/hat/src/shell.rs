//! Shell integration: the hook script and the `export`/`unset` lines the hook evaluates.
//!
//! This module is a future `hat_shell` crate. It must not import clap, `context` or `tools`.
//!
//! Nothing here is implemented yet. The spec leaves the hook protocol open: how the `hat`
//! shell function calls the binary, and where the hook keeps the values it has to restore when
//! the shell leaves a context.

use anyhow::{Result, bail};

/// The shells `hat` can integrate with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shell {
    Zsh,
}

/// Returns the script that `eval "$(hat hook <shell>)"` loads.
pub fn hook_script(shell: Shell) -> Result<String> {
    match shell {
        Shell::Zsh => bail!("`hat hook zsh` is not implemented yet"),
    }
}
