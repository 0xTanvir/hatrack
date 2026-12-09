//! `hat doctor`: checks that context files parse and that each `[tools.*]` section has its
//! executable. The hook check waits for the hook.

use std::io::{self, Write};

use anyhow::Result;

use crate::ExitStatus;
use crate::context::{self, Context, Dirs};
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
                for tool in context.tools.keys() {
                    if tools::find_executable(tool).is_none() {
                        let executable = tools::executable_name(tool);
                        writeln!(
                            out,
                            "warn  {}: [tools.{tool}] has no {executable} on PATH",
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

    writeln!(out, "skip  shell hook: `hat hook` is not implemented yet")?;

    Ok(if failed {
        ExitStatus::Failure
    } else {
        ExitStatus::Success
    })
}
