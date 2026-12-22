mod commands;
mod error_hint;
mod handlers;
mod output;
mod target;

use commands::{Cli, Commands};
use error_hint::format_cli_error;
use std::process::ExitCode;

use clap::error::{ContextKind, ContextValue};
use clap::Parser;

fn usage(message: impl std::fmt::Display) -> anyhow::Error {
    clap::Error::raw(clap::error::ErrorKind::ValueValidation, message.to_string()).into()
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::try_parse().unwrap_or_else(|mut error| {
        // clap can echo a pasted subscription URL before any handler runs.
        for key in [
            ContextKind::InvalidArg,
            ContextKind::InvalidValue,
            ContextKind::InvalidSubcommand,
        ] {
            if matches!(error.get(key), Some(ContextValue::String(s)) if s.contains("://")) {
                error.insert(key, ContextValue::String("<redacted URL>".into()));
            }
        }
        error.exit()
    });
    let command = cli.command.normalize();
    let is_doctor = matches!(command, Commands::Doctor { .. });
    if cli.verbose {
        eprintln!("{} {}", env!("CARGO_BIN_NAME"), env!("CARGO_PKG_VERSION"));
    }
    match handlers::run(command, &cli.target, cli.json).await {
        Ok(code) => ExitCode::from(code),
        // A downstream reader (for example head) has consumed what it needs.
        Err(error)
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == std::io::ErrorKind::BrokenPipe) =>
        {
            ExitCode::SUCCESS
        }
        Err(error) => {
            let invalid = error.is::<clap::Error>();
            if invalid {
                eprintln!("{error}");
            } else {
                eprintln!("{}", format_cli_error(&error));
                if cli.verbose {
                    for cause in error.chain().skip(1) {
                        eprintln!("  {cause}");
                    }
                }
            }
            ExitCode::from(if is_doctor || invalid { 2 } else { 1 })
        }
    }
}
