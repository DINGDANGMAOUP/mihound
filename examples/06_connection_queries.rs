use mihound::{ConnectionFilter, MihomoClient};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let controller = std::env::var("MIHOMO_CONTROLLER")?;
    let client = MihomoClient::new(&controller, std::env::var("MIHOMO_SECRET").ok())?;
    let snapshot = client.get_connections().await?;
    let matches = snapshot.matching(ConnectionFilter {
        host: Some("example"),
        ..Default::default()
    })?;
    println!(
        "{} of {} connections match",
        matches.count(),
        snapshot.connections.len()
    );
    println!(
        "traffic total down={} up={}",
        snapshot.download_total, snapshot.upload_total
    );

    Ok(())
}
