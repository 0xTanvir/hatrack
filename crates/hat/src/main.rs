use std::process::ExitCode;

use clap::Parser;
use hat::{Args, ExitStatus};

fn main() -> ExitCode {
    // On a usage error clap prints the message and exits with code 2 by itself.
    let args = Args::parse();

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
