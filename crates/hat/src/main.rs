use std::env;
use std::process::ExitCode;

use clap::Parser;
use hat::{Args, ExitStatus};

fn main() -> ExitCode {
    let args = match Args::try_parse() {
        Ok(args) => args,
        // The shell evaluates everything `hat export` prints to stdout, and clap prints `--help`
        // there. Under `export`, whatever clap has to say goes to stderr.
        Err(err) if env::args_os().nth(1).is_some_and(|arg| arg == "export") => {
            eprint!("{}", err.render());
            return if err.use_stderr() {
                ExitStatus::Usage
            } else {
                ExitStatus::Success
            }
            .into();
        }
        // Prints help to stdout or a usage error to stderr, and exits with 0 or 2.
        Err(err) => err.exit(),
    };

    match hat::run(args) {
        Ok(status) => status.into(),
        Err(err) => {
            eprintln!("hat: {err}");
            for cause in err.chain().skip(1) {
                // A TOML error ends with a newline of its own.
                eprintln!("  caused by: {}", cause.to_string().trim_end());
            }
            ExitStatus::Failure.into()
        }
    }
}
