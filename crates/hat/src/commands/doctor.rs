//! `hat doctor`: checks that context files parse, that each `[tools.*]` section has its
//! executable, and that the hook is loaded.

use std::env;
use std::io::{self, Write};

use anyhow::Result;

use crate::ExitStatus;
use crate::context::{self, Context, Dirs};
use crate::shell::STATE_VAR;
use crate::tools;

pub(crate) fn run() -> Result<ExitStatus> {
    let dirs = Dirs::from_env()?;
    let files = context::context_files(&dirs)?;
    let mut out = io::stdout().lock();
    let mut failed = false;

    if files.is_empty() {
        writeln!(
            out,
            "warn  no context files in {}",
            dirs.contexts_dir().display()
        )?;
    }

    for file in &files {
        match Context::load(file, &dirs) {
            Ok(context) => {
                writeln!(out, "ok    {}", file.display())?;
                // A missing tool is a warning, so one set of context files works on every
                // machine.
                for tool in &context.tools {
                    let name = &tool.name;
                    if tools::find_executable(name).is_none() {
                        let exe = tools::executable_name(name);
                        writeln!(
                            out,
                            "warn  {}: [tools.{name}] has no {exe} on PATH",
                            context.id
                        )?;
                    }
                }
            }
            Err(err) => {
                failed = true;
                // `{:#}` prints the error with its causes on one line.
                writeln!(out, "fail  {}", format!("{err:#}").trim_end())?;
            }
        }
    }

    // The hook exports its state on the first prompt, so the variable shows the hook has run in
    // this shell or in one it was started from.
    if env::var_os(STATE_VAR).is_some() {
        writeln!(out, "ok    shell hook is loaded")?;
    } else {
        failed = true;
        writeln!(
            out,
            "fail  shell hook is not loaded; add `eval \"$(hat hook zsh)\"` to ~/.zshrc and open a new shell"
        )?;
    }

    Ok(if failed {
        ExitStatus::Failure
    } else {
        ExitStatus::Success
    })
}
