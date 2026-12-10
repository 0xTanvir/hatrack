//! `hat doctor`: checks that hat files parse, that each `[tools.*]` section has its
//! executable and matches its description, and that the hook is loaded.

use std::collections::BTreeMap;
use std::env;
use std::io::{self, Write};

use anyhow::Result;

use crate::ExitStatus;
use crate::hats::{self, Dirs, Hat};
use crate::shell::STATE_VAR;
use crate::tools::{self, Description};

pub(crate) fn run() -> Result<ExitStatus> {
    let dirs = Dirs::from_env()?;
    let files = hats::hat_files(&dirs)?;
    let mut out = io::stdout().lock();
    let mut failed = false;
    let mut descriptions: BTreeMap<String, Option<Description>> = BTreeMap::new();

    if files.is_empty() {
        writeln!(out, "warn  no hats in {}", dirs.hats_dir().display())?;
    }

    for file in &files {
        match Hat::load(file, &dirs) {
            Ok(hat) => {
                writeln!(out, "ok    {}", file.display())?;
                // A missing tool is a warning, so one set of hat files works on every
                // machine.
                for tool in &hat.tools {
                    let name = &tool.name;
                    let exe = tools::executable_name(name);
                    let Some(path) = tools::find_executable(name) else {
                        writeln!(out, "warn  {}: [tools.{name}] has no {exe} on PATH", hat.id)?;
                        continue;
                    };
                    let description = descriptions
                        .entry(name.clone())
                        .or_insert_with(|| tools::describe(&path).ok());
                    for problem in description
                        .iter()
                        .flat_map(|description| description.problems(&exe, &tool.config))
                    {
                        writeln!(out, "warn  {}: [tools.{name}] {problem}", hat.id)?;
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
