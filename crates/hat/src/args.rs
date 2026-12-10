//! clap definitions only. No logic lives here.

use clap::{Parser, Subcommand, ValueEnum};

use crate::shell::Shell;

/// Switch a shell between hats, one for each company or client you work for.
///
/// With no subcommand, prints the current hat and why it applies.
#[derive(Debug, Parser)]
#[command(name = "hat", version, args_conflicts_with_subcommands = true)]
pub struct Args {
    #[command(subcommand)]
    pub command: Option<Command>,

    /// Print JSON instead of human-readable text
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Pin a hat to this shell
    Wear {
        /// The hat id, as in `~/.config/hat/contexts/<id>.toml`
        id: String,
    },
    /// Remove the pin and return to directory-based resolution
    Off,
    /// Explain which resolution rule picked the current hat
    Why {
        /// Print JSON instead of human-readable text
        #[arg(long)]
        json: bool,
    },
    /// List hats and mark the current one
    Ls {
        /// Print JSON instead of human-readable text
        #[arg(long)]
        json: bool,
    },
    /// Check hat files and the tools they name
    Doctor,
    /// Print the shell integration, loaded with `eval "$(hat hook zsh)"`
    Hook { shell: HookShell },
    /// Print a completion script
    Completions { shell: clap_complete::Shell },
    /// Print shell code for the hook to evaluate. The hook is the only caller.
    #[command(hide = true)]
    Export {
        shell: HookShell,
        #[command(subcommand)]
        action: Option<ExportAction>,
    },
}

/// What the `hat` shell function forwards to `hat export`.
#[derive(Debug, Subcommand)]
pub enum ExportAction {
    /// Pin a hat to this shell
    Wear { id: String },
    /// Remove the pin
    Off,
}

/// The shells `hat hook` accepts.
///
/// This mirrors [`Shell`] so that `shell.rs` does not have to import clap.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum HookShell {
    Zsh,
}

impl From<HookShell> for Shell {
    fn from(shell: HookShell) -> Self {
        match shell {
            HookShell::Zsh => Shell::Zsh,
        }
    }
}
