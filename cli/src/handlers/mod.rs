mod config;
mod connection;
mod doctor;
mod proxy;
mod rule;
mod service;
mod telemetry;
mod version;

use crate::{
    commands::{Commands, ConfigAction, ProxyAction, ServiceAction},
    target::ControllerOptions,
    usage,
};

pub async fn run(command: Commands, options: &ControllerOptions, json: bool) -> anyhow::Result<u8> {
    // clap evaluates requires per subcommand, but global flags can straddle it.
    if options.secret_env.is_some() && options.controller.is_none() {
        return Err(usage("--secret-env requires --controller"));
    }
    if options.controller.is_some() && !command.supports_controller() {
        return Err(usage(
            "This command is local and does not accept --controller",
        ));
    }
    if json
        && matches!(
            command,
            Commands::Config {
                action: ConfigAction::Show { .. }
            }
        )
    {
        return Err(usage("config show prints the original YAML including credentials. Omit --json or use config current --json for metadata"));
    }
    match command {
        Commands::Version { action } => version::handle_version(action, json).await?,
        Commands::Config { action } => config::handle_config(action, json).await?,
        Commands::Service { action } => match action {
            ServiceAction::Start => service::handle_start(json).await?,
            ServiceAction::Stop => service::handle_stop(json).await?,
            ServiceAction::Restart { current } => service::handle_restart(current, json).await?,
            ServiceAction::Status => service::handle_status(json).await?,
            ServiceAction::Info => {
                service::handle_info(&options.resolve().await?.client, json).await?
            }
            ServiceAction::Mode { mode } => {
                service::handle_mode(&options.resolve().await?.client, mode, json).await?
            }
            ServiceAction::Set {
                mode,
                log_level,
                ipv6,
                sniffing,
                tcp_concurrent,
            } => {
                service::handle_set(
                    &options.resolve().await?.client,
                    mihound::RuntimePatch {
                        mode,
                        log_level,
                        ipv6,
                        sniffing,
                        tcp_concurrent,
                    },
                    json,
                )
                .await?
            }
            ServiceAction::Reload => service::handle_reload(options, json).await?,
            ServiceAction::Logs { level, stream } => {
                telemetry::handle_logs(&options.resolve().await?.client, level, stream, json)
                    .await?
            }
            ServiceAction::Traffic(stream) => {
                telemetry::handle_traffic(&options.resolve().await?.client, stream, json).await?
            }
            ServiceAction::Memory { watch, count } => {
                telemetry::handle_memory(&options.resolve().await?.client, watch, count, json)
                    .await?
            }
        },
        Commands::Proxy { action } => {
            if let ProxyAction::Test { url: Some(url), .. } = &action {
                mihound::proxy::validate_delay_url(url)
                    .map_err(|e| usage(format!("--url: {e}")))?;
            }
            proxy::handle_proxy(&options.resolve().await?.client, action, json).await?
        }
        Commands::Rule { action } => {
            rule::handle_rule(&options.resolve().await?.client, action, json).await?
        }
        Commands::Connection { action } => {
            connection::handle_connection(options, action.normalize(), json).await?
        }
        Commands::Doctor { action } => return doctor::handle_doctor(action, options, json).await,
    }
    Ok(0)
}

fn truncate_for_display(input: &str, max_chars: usize) -> String {
    input.chars().take(max_chars).collect()
}
