use crate::error_hint::LEGACY_HINT;
use crate::output::{print_info, print_json, print_success};
use mihound::{
    MihomoClient, MihomoError, MihomoHome, RoutingMode, RunRecord, RuntimePatch, ServiceStatus,
};
use serde_json::json;

fn show_running(record: &RunRecord) -> std::io::Result<()> {
    print_success(format_args!(
        "PID {} running {} with {}",
        record.pid,
        record.binary.display(),
        record.config.display()
    ))?;
    print_info(format_args!(
        "Controller: {}",
        record.controller.as_deref().unwrap_or("disabled")
    ))
}

pub async fn handle_start(json: bool) -> anyhow::Result<()> {
    let running = MihomoHome::from_env()?.service().start().await?;
    show_status(ServiceStatus::Running(running.record), json)
}

pub async fn handle_stop(json: bool) -> anyhow::Result<()> {
    MihomoHome::from_env()?.service().stop().await?;
    if json {
        return print_json(&ServiceStatus::Stopped);
    }
    print_success("Service stopped")?;
    Ok(())
}

pub async fn handle_restart(current: bool, json: bool) -> anyhow::Result<()> {
    let service = MihomoHome::from_env()?.service();
    let running = if current {
        match service.status().await? {
            ServiceStatus::Running(run) => service.restart_if_current(&run).await?,
            ServiceStatus::Legacy { pid, .. } => {
                return Err(MihomoError::LegacyService { pid }.into());
            }
            ServiceStatus::Stopped | ServiceStatus::Stale { .. } => {
                anyhow::bail!("No running service to restart. Check `service status`");
            }
        }
    } else {
        service.restart().await?
    };
    show_status(ServiceStatus::Running(running.record), json)
}

pub async fn handle_status(json: bool) -> anyhow::Result<()> {
    show_status(MihomoHome::from_env()?.service().status().await?, json)
}

fn show_status(status: ServiceStatus, json: bool) -> anyhow::Result<()> {
    if json {
        return print_json(&status);
    }
    match status {
        ServiceStatus::Stale { pid } => print_info(format_args!(
            "Stale PID {pid}. Run doctor fix --only service.stale_pid"
        )),
        ServiceStatus::Running(record) => show_running(&record),
        ServiceStatus::Legacy { pid, .. } => print_info(format_args!(
            "Legacy kernel started by mihomo-rs (PID {pid}). Startup profile unknown.\n{LEGACY_HINT}"
        )),
        ServiceStatus::Stopped => print_info("No managed service recorded"),
    }?;
    Ok(())
}

pub async fn handle_info(client: &MihomoClient, json: bool) -> anyhow::Result<()> {
    let (kernel, config) = tokio::try_join!(client.get_version(), client.get_config())?;
    if json {
        return print_json(&json!({"kernel": kernel, "config": config}));
    }
    print_info(format_args!(
        "Kernel {}  Mode {}  Log {}",
        kernel.version, config.mode, config.log_level
    ))?;
    print_info(format_args!(
        "Allow LAN {}  IPv6 resolution {}",
        config.allow_lan, config.ipv6
    ))?;
    for (name, value) in [
        ("TUN", config.tun.as_ref().map(|t| t.enabled)),
        ("Sniffing", config.sniffing),
        ("Concurrent TCP", config.tcp_concurrent),
        ("Unified delay", config.unified_delay),
    ] {
        if let Some(enabled) = value {
            print_info(format_args!("{name} {enabled}"))?;
        }
    }
    if let Some(policy) = &config.find_process_mode {
        print_info(format_args!("Process lookup {policy}"))?;
    }
    let mut enabled = false;
    for (name, port) in [
        ("HTTP", config.port),
        ("SOCKS", config.socks_port),
        ("Mixed", config.mixed_port),
        ("Redirect", config.redir_port),
        ("TProxy", config.tproxy_port),
    ] {
        if port != 0 {
            enabled = true;
            print_info(format_args!("{name} port {port}"))?;
        }
    }
    if !enabled {
        print_info("No standard proxy ports enabled")?;
    }
    Ok(())
}

pub async fn handle_mode(
    client: &MihomoClient,
    mode: Option<RoutingMode>,
    json: bool,
) -> anyhow::Result<()> {
    if mode.is_some() {
        return handle_set(
            client,
            RuntimePatch {
                mode,
                ..Default::default()
            },
            json,
        )
        .await;
    }
    let current = client.get_config().await?.mode;
    if json {
        return print_json(&json!({"mode":current}));
    }
    print_info(current)?;
    Ok(())
}

pub async fn handle_set(
    client: &MihomoClient,
    patch: RuntimePatch,
    json: bool,
) -> anyhow::Result<()> {
    client.patch_config(patch).await?;
    let config = match client.get_config().await {
        Ok(config) => Some(config),
        Err(error) => {
            eprintln!("Change accepted but the read failed ({error}). Check `service info` before retrying.");
            None
        }
    };
    let unconfirmed = config
        .as_ref()
        .map(|current| patch.unconfirmed_fields(current));
    let applied = unconfirmed.as_ref().map(Vec::is_empty);
    if let Some(fields) = unconfirmed.as_ref().filter(|fields| !fields.is_empty()) {
        eprintln!(
            "Could not confirm {}. Check `service info` and the profile.",
            fields.join(", ")
        );
    }
    if json {
        return print_json(&json!({
            "status": "accepted",
            "mode": config.as_ref().map(|c| c.mode),
            "requested": {
                "mode":patch.mode, "log_level":patch.log_level, "ipv6":patch.ipv6,
                "sniffing":patch.sniffing, "tcp_concurrent":patch.tcp_concurrent
            },
            "applied": applied, "unconfirmed": unconfirmed, "config": config
        }));
    }
    if applied == Some(true) {
        if let Some(mode) = patch.mode {
            print_success(format_args!(
                "Live settings confirmed (mode {mode}). YAML unchanged"
            ))?;
        } else {
            print_success("Live settings confirmed. YAML unchanged")?;
        }
    } else {
        print_info("Change accepted. YAML unchanged")?;
    }
    Ok(())
}

pub async fn handle_reload(
    options: &crate::target::ControllerOptions,
    json: bool,
) -> anyhow::Result<()> {
    options.reload().await?;
    if json {
        return print_json(&json!({"status":"accepted"}));
    }
    print_success("Reload accepted. The next profile selection is unchanged")?;
    Ok(())
}
