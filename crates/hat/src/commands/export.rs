//! `hat export <shell> [wear <id> | off]`: prints the code the hook evaluates.
//!
//! Stdout is only ever shell code, written once at the end. Every message for the user goes to
//! stderr. If this command fails before that write, the shell stays as it was.
//!
//! The shell's environment always follows what the context files say right now. A context that
//! cannot be applied, and a resolution that fails, both leave the shell with no context
//! variables and a message; the state remembers what was reported so the next prompt is quiet.

use std::env;
use std::io::{self, Write};
use std::path::Path;

use anyhow::{Context as _, Result, bail};

use crate::ExitStatus;
use crate::args::ExportAction;
use crate::context::{self, Context, Dirs, PIN_VAR};
use crate::shell::{self, Applied, AppliedTool, Assignment, Op, Shell, State, Target};
use crate::tools::{self, EnvDelta};

pub(crate) fn run(shell: Shell, action: Option<ExportAction>) -> Result<ExitStatus> {
    let dirs = Dirs::from_env()?;
    let cwd = env::current_dir().context("could not determine the current directory")?;
    let loaded = context::load_all(&dirs)?;

    // A missing or unreadable state means this shell has no context.
    let known = env::var(shell::STATE_VAR)
        .ok()
        .as_deref()
        .and_then(State::decode);
    let first_run = known.is_none();
    let old = known.unwrap_or_default();

    let old_pin = env::var(PIN_VAR).ok().filter(|id| !id.is_empty());
    let explicit = action.is_some();
    let pin = match action {
        Some(ExportAction::Wear { id }) => {
            if context::find(&loaded.contexts, &id).is_none() {
                for err in &loaded.errors {
                    eprintln!("hat: warning: {}", format!("{err:#}").trim_end());
                }
                bail!("unknown context `{id}`; `hat ls` lists the contexts");
            }
            Some(id)
        }
        Some(ExportAction::Off) => None,
        None => old_pin.clone(),
    };

    // Invalid files and a failed resolution are problems to report, not reasons to stop.
    let mut problems: Vec<String> = loaded
        .errors
        .iter()
        .map(|err| format!("{err:#}").trim_end().to_owned())
        .collect();
    let focus = context::read_focus(&dirs);
    let resolution =
        match context::resolve(&loaded.contexts, &cwd, pin.as_deref(), focus.as_deref()) {
            Ok(resolution) => resolution,
            Err(err) => {
                problems.push(format!("{err:#}"));
                None
            }
        };
    let reported = (!problems.is_empty()).then(|| context::fingerprint(&problems.join("\n")));
    let wanted = resolution.as_ref().map(|resolution| Applied {
        id: resolution.context.id.clone(),
        fingerprint: resolution.context.fingerprint.clone(),
    });

    // `wear` and `off` always report and always re-apply; that is the way to retry a context
    // after fixing a tool. The prompt hook reports a problem once and does nothing when the
    // context is the one already applied.
    if explicit || reported != old.reported {
        for problem in &problems {
            eprintln!("hat: {problem}");
        }
    }

    let plan = if !explicit && !first_run && wanted == old.context {
        if reported == old.reported {
            // The fast path, taken on almost every prompt: nothing to print.
            return Ok(ExitStatus::Success);
        }
        // Only the problems changed. The context stays applied as it is.
        shell::Plan {
            ops: Vec::new(),
            state: old.with_reported(reported),
            warnings: Vec::new(),
        }
    } else {
        deactivate_all(&old.tools);
        let target = if let Some(resolution) = &resolution {
            enter(resolution.context, &cwd, wanted, reported)
        } else {
            if let Some(left) = &old.context {
                eprintln!("hat: left {}", left.id);
            }
            Target {
                reported,
                ..Target::default()
            }
        };

        let mut plan = shell::plan(&old, |name| env::var(name).ok(), target)?;
        if pin != old_pin {
            plan.ops.push(match pin {
                Some(id) => Op::Set {
                    name: PIN_VAR.to_owned(),
                    value: id,
                },
                None => Op::Unset {
                    name: PIN_VAR.to_owned(),
                },
            });
        }
        plan
    };

    for warning in &plan.warnings {
        eprintln!("hat: warning: {warning}");
    }
    io::stdout()
        .lock()
        .write_all(shell::render(&plan, shell).as_bytes())?;
    Ok(ExitStatus::Success)
}

/// Runs `deactivate` for tools that were activated, last one first.
fn deactivate_all(applied: &[AppliedTool]) {
    for tool in applied.iter().rev() {
        let Some(exe) = tools::find_executable(&tool.name) else {
            let name = tools::executable_name(&tool.name);
            eprintln!(
                "hat: warning: cannot deactivate [tools.{}]: no {name} on PATH",
                tool.name
            );
            continue;
        };
        if let Err(err) = tools::deactivate(&exe, &tool.input) {
            eprintln!("hat: warning: {err:#}");
        }
    }
}

/// Runs the context's tools and builds the target for it.
///
/// A missing or failing tool is reported and skipped. A conflict between sources, or a variable
/// that cannot be exported, fails the whole context: the target then carries the error and no
/// variables.
fn enter(
    context: &Context,
    cwd: &Path,
    applied: Option<Applied>,
    reported: Option<String>,
) -> Target {
    let env = EnvDelta {
        set: context.env.clone(),
        unset: Vec::new(),
    };
    let mut deltas = vec![("env".to_owned(), env)];
    let mut activated = Vec::new();
    let mut summaries = Vec::new();

    for section in &context.tools {
        let name = &section.name;
        let Some(exe) = tools::find_executable(name) else {
            let exe = tools::executable_name(name);
            eprintln!("hat: warning: skipping [tools.{name}]: no {exe} on PATH");
            continue;
        };

        let input = tools::Input {
            version: tools::CONTRACT_VERSION,
            context: tools::ContextRef {
                id: context.id.clone(),
                name: context.name.clone(),
            },
            config: section.config.clone(),
            state_dir: context.state_dir.clone(),
            cwd: cwd.to_path_buf(),
        };
        let output = serde_json::to_value(&input)
            .context("the tool input is not valid JSON")
            .and_then(|input| Ok((tools::activate(&exe, &input)?, input)));

        match output {
            Ok((output, input)) => {
                deltas.push((format!("tools.{name}"), output.env));
                activated.push(AppliedTool {
                    name: name.clone(),
                    input,
                });
                summaries.extend(output.summary);
            }
            // The tool's own stderr is already on the terminal. The other tools still run.
            Err(err) => eprintln!("hat: warning: skipping [tools.{name}]: {err:#}"),
        }
    }

    let vars = tools::merge(deltas).and_then(|merged| {
        let vars: Vec<Assignment> = merged
            .into_iter()
            .map(|var| Assignment {
                name: var.name,
                value: var.value,
                by: var.by,
            })
            .collect();
        shell::validate(&vars)?;
        Ok(vars)
    });

    match vars {
        Ok(vars) => {
            eprintln!("hat: wearing {} ({})", context.id, context.name);
            for summary in summaries {
                eprintln!("hat:   {summary}");
            }
            Target {
                context: applied,
                error: None,
                reported,
                tools: activated,
                vars,
            }
        }
        Err(err) => {
            deactivate_all(&activated);
            let error = format!("{err:#}");
            eprintln!("hat: cannot apply {}: {error}", context.id);
            Target {
                context: applied,
                error: Some(error),
                reported,
                ..Target::default()
            }
        }
    }
}
