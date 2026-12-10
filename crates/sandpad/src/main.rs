use sandpad::{cli::CliError, RunError};
use std::process::ExitCode;

/// The one place a run ends: the app's status, or a failure said in one
/// line with its status.
fn main() -> ExitCode {
    match sandpad::run() {
        Ok(status) => status,
        Err(error) => {
            let status = error.exit_status();
            match error {
                // clap words a usage error itself and picks the stream:
                // stdout for --help, stderr for a mistake
                RunError::Cli(CliError::Arguments(usage)) => {
                    if let Err(error) = usage.print() {
                        eprintln!("sandpad: {error}");
                    }
                }
                error => eprintln!("sandpad: {:#}", eyre::Report::new(error)),
            }
            status
        }
    }
}
