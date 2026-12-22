//! Read-only monitor for the same Home as the CLI. Enter stands in for the
//! window's refresh action. Change settings or restart from a second terminal.
use futures_util::TryStreamExt;
use mihound::{MihomoHome, Result, ServiceManager};
use tokio::io::{self, AsyncBufReadExt, BufReader};

async fn show_run(service: &ServiceManager) -> Result<()> {
    let active = service.attach().await?;
    let config = active.client.get_config().await?;
    let pid = active.record.pid;
    println!("PID {pid} mode={} log={}", config.mode, config.log_level);

    let mut traffic = active.client.stream_traffic().await?;
    while let Some(sample) = traffic.try_next().await? {
        println!("PID {pid} up={} down={} B/s", sample.up, sample.down);
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let service = MihomoHome::from_env()?.service();
    let mut actions = BufReader::new(io::stdin()).lines();
    eprintln!("Press Enter to refresh or type q and press Enter to close");
    loop {
        // Leaving this scope drops the previous client and stream. A refresh
        // always resolves the current process, even if its address was reused.
        let action = tokio::select! {
            line = actions.next_line() => line?,
            result = show_run(&service) => {
                match result {
                    Ok(()) => eprintln!("Stream ended"),
                    Err(error) => eprintln!("Monitor disconnected: {error}"),
                }
                eprintln!("Press Enter when the service is ready");
                actions.next_line().await?
            }
        };
        if action.as_deref() != Some("") {
            return Ok(());
        }
    }
}
