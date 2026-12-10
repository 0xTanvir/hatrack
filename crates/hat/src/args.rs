//! clap definitions only. No logic lives here.

use clap::builder::NonEmptyStringValueParser;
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
        /// The hat id, as in `~/.config/hat/hats/<id>.toml`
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
    /// Make a new hat
    ///
    /// Writes ~/.config/hat/hats/<id>.toml after the checks the "New hat" form in Hatrack
    /// makes, and never replaces a file. Tools are not set here: once the hat exists,
    /// `hat tool add` adds one.
    New {
        /// The hat id: a-z, 0-9 and `-`. It names the file, and `hat wear` takes it
        id: String,
        /// The name shown for the hat. Without it, the id is the name
        #[arg(short, long)]
        name: Option<String>,
        /// A directory that selects the hat; repeat for more. A relative path is taken from
        /// the current directory, and one in your home is written with `~`
        #[arg(short, long = "path", value_name = "DIR", value_parser = NonEmptyStringValueParser::new())]
        paths: Vec<String>,
        /// A variable the hat sets; repeat for more. The value may start with `~` and use
        /// `{state_dir}`, the hat's own folder
        #[arg(short, long, value_name = "NAME=VALUE", value_parser = parse_env)]
        env: Vec<(String, String)>,
        /// Print the file instead of writing it
        #[arg(long)]
        dry_run: bool,
    },
    /// Delete a hat's file, after asking
    ///
    /// The hat's state directory, where its tools keep files such as a login, stays unless
    /// --purge is given. `--purge` also works after the file is gone. Removing the focus hat
    /// clears the focus. Shells that wear the hat take it off at their next prompt.
    #[command(visible_alias = "remove")]
    Rm {
        /// The hat id, as in `~/.config/hat/hats/<id>.toml`
        id: String,
        /// Also delete the hat's state directory, `~/.local/state/hat/hats/<id>`
        #[arg(long)]
        purge: bool,
        /// Do not ask first. Needed when stdin is not a terminal
        #[arg(short, long)]
        yes: bool,
    },
    /// List tools, and add, change and remove the tools a hat runs
    ///
    /// `add` and `set` change one section of the hat's file and keep the rest as written. When
    /// `hat-<tool> describe` works, they check each key against it and give each value its
    /// type; otherwise every value is a string. Shells that wear the hat see the change at
    /// their next prompt.
    Tool {
        #[command(subcommand)]
        command: ToolCommand,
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

#[derive(Debug, Subcommand)]
pub enum ToolCommand {
    /// List hat-<name> executables on PATH and the hats that name each
    Ls {
        /// Print JSON instead of human-readable text
        #[arg(long)]
        json: bool,
    },
    /// Add a tool to a hat, as a new [tools.<tool>] section at the end of its file
    Add {
        /// The hat id, as in `~/.config/hat/hats/<id>.toml`
        id: String,
        /// The tool, as in [tools.<tool>]; its executable is hat-<tool>
        tool: String,
        /// A setting; repeat for more. Give a list's key once per item. A path in your home
        /// is written with `~`
        #[arg(value_name = "KEY=VALUE", value_parser = parse_setting)]
        settings: Vec<(String, String)>,
        /// Print the file instead of writing it
        #[arg(long)]
        dry_run: bool,
    },
    /// Change settings in a tool's section; keys not named stay as they are
    Set {
        /// The hat id, as in `~/.config/hat/hats/<id>.toml`
        id: String,
        /// The tool, as in [tools.<tool>]
        tool: String,
        /// A setting to set; repeat for more. Give a list's key once per item, and the list
        /// is replaced
        #[arg(
            value_name = "KEY=VALUE",
            value_parser = parse_setting,
            required_unless_present = "unset"
        )]
        settings: Vec<(String, String)>,
        /// A key to remove from the section; repeat for more
        #[arg(long, value_name = "KEY")]
        unset: Vec<String>,
        /// Print the file instead of writing it
        #[arg(long)]
        dry_run: bool,
    },
    /// Remove a tool's section from a hat
    #[command(visible_alias = "remove")]
    Rm {
        /// The hat id, as in `~/.config/hat/hats/<id>.toml`
        id: String,
        /// The tool, as in [tools.<tool>]
        tool: String,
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

/// Splits `--env NAME=VALUE` at the first `=`. Whether the name is one a shell accepts is
/// checked later, by the rule the hook applies before it exports a variable.
fn parse_env(arg: &str) -> Result<(String, String), String> {
    match arg.split_once('=') {
        Some((name, value)) if !name.is_empty() => Ok((name.to_owned(), value.to_owned())),
        _ => Err("expected NAME=VALUE".to_owned()),
    }
}

/// Splits at the first `=`, so a value may contain `=`.
fn parse_setting(arg: &str) -> Result<(String, String), String> {
    match arg.split_once('=') {
        Some((key, value)) if !key.is_empty() => Ok((key.to_owned(), value.to_owned())),
        _ => Err("expected KEY=VALUE".to_owned()),
    }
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
