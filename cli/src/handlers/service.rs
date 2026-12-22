use crate::handlers::telemetry;
use crate::{print_info, print_success, ServiceAction};
use mihound::config::ConfigManager;
use mihound::service::{ServiceManager, ServiceStatus};
use mihound::version::VersionManager;

pub async fn handle_service(action: ServiceAction) -> anyhow::Result<()> {
    match action {
        ServiceAction::Start => handle_start().await,
        ServiceAction::Stop => handle_stop().await,
        ServiceAction::Restart => handle_restart().await,
        ServiceAction::Status => handle_status().await,
        ServiceAction::Logs { level } => telemetry::handle_logs(level).await,
        ServiceAction::Traffic => telemetry::handle_traffic().await,
        ServiceAction::Memory => telemetry::handle_memory().await,
    }
}

pub async fn handle_start() -> anyhow::Result<()> {
    if matches!(
        ServiceManager::current_status().await?,
        ServiceStatus::Running(_)
    ) {
        anyhow::bail!("Service is already running");
    }
    let binary = VersionManager::new()?.get_binary_path(None).await?;
    let cm = ConfigManager::new()?;
    cm.ensure_default_config().await?;
    ServiceManager::new(binary, cm.get_current_path().await?)?
        .start()
        .await?;
    print_success("Service started");

    Ok(())
}

pub async fn handle_stop() -> anyhow::Result<()> {
    ServiceManager::stop_current().await?;
    print_success("Service stopped");
    Ok(())
}

pub async fn handle_restart() -> anyhow::Result<()> {
    let binary = VersionManager::new()?.get_binary_path(None).await?;
    let cm = ConfigManager::new()?;
    cm.ensure_default_config().await?;
    ServiceManager::new(binary, cm.get_current_path().await?)?
        .restart()
        .await?;
    print_success("Service restarted");
    Ok(())
}

pub async fn handle_status() -> anyhow::Result<()> {
    match ServiceManager::current_status().await? {
        ServiceStatus::Stale(pid) => print_info(&format!(
            "Stale PID {pid}. Run doctor fix --only service.stale_pid"
        )),
        ServiceStatus::Running(pid) => {
            print_success(&format!("Service is running (PID: {})", pid));
        }
        ServiceStatus::Stopped => {
            print_info("Service is stopped");
        }
    }
    Ok(())
}
