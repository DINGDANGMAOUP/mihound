use mihound::MihomoClient;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let controller = std::env::var("MIHOMO_CONTROLLER")?;
    let client = MihomoClient::new(&controller, std::env::var("MIHOMO_SECRET").ok())?;

    let mut logs = client.stream_logs(Some("info")).await?;
    let mut traffic = client.stream_traffic().await?;

    for _ in 0..3 {
        tokio::select! {
            msg = logs.recv() => {
                if let Some(line) = msg {
                    println!("log: {line}");
                }
            }
            item = traffic.recv() => {
                if let Some(t) = item {
                    println!("traffic up={} down={}", t.up, t.down);
                }
            }
        }
    }

    Ok(())
}
