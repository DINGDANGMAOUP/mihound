use crate::handlers::telemetry;
use crate::{print_info, print_success, ServiceAction};
use mihound::{MihomoHome, RunRecord, ServiceStatus};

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

fn show_running(record: &RunRecord) {
    print_success(&format!(
        "PID {} running {} with {}",
        record.pid,
        record.binary.display(),
        record.config.display()
    ));
    print_info(&format!(
        "Controller: {}",
        record.controller.as_deref().unwrap_or("disabled")
    ));
}

pub async fn handle_start() -> anyhow::Result<()> {
    show_running(&MihomoHome::from_env()?.service().start().await?.record);
    Ok(())
}

pub async fn handle_stop() -> anyhow::Result<()> {
    MihomoHome::from_env()?.service().stop().await?;
    print_success("Service stopped");
    Ok(())
}

pub async fn handle_restart() -> anyhow::Result<()> {
    show_running(&MihomoHome::from_env()?.service().restart().await?.record);
    Ok(())
}

pub async fn handle_status() -> anyhow::Result<()> {
    match MihomoHome::from_env()?.service().status().await? {
        ServiceStatus::Stale { pid } => print_info(&format!(
            "Stale PID {pid}. Run doctor fix --only service.stale_pid"
        )),
        ServiceStatus::Running(record) => show_running(&record),
        ServiceStatus::Legacy { pid, .. } => print_info(&format!(
            "Legacy PID {pid} is running. Startup profile unknown"
        )),
        ServiceStatus::Stopped => print_info("No managed service recorded"),
    }
    Ok(())
}
