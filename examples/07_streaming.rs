use futures_util::StreamExt;
use mihound::{LogLevel, MihomoClient};

#[tokio::main]
async fn main() -> mihound::Result<()> {
    let client = MihomoClient::from_env()?;

    let mut logs = client.stream_log_entries(Some(LogLevel::Info)).await?;
    let mut traffic = client.stream_traffic().await?;

    for _ in 0..3 {
        tokio::select! {
            msg = logs.next() => {
                let Some(entry) = msg else { break };
                let entry = entry?;
                println!("[{}] {}", entry.level, entry.payload);
            }
            item = traffic.next() => {
                let Some(t) = item else { break };
                let t = t?;
                println!("traffic up={} down={}", t.up, t.down);
            }
        }
    }

    Ok(())
}
