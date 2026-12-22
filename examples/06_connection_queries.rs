use mihound::{ConnectionManager, MihomoClient};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let controller = std::env::var("MIHOMO_CONTROLLER")?;
    let client = MihomoClient::new(&controller, std::env::var("MIHOMO_SECRET").ok())?;
    let conn = ConnectionManager::new(client);

    let list = conn.list().await?;
    let (down, up, count) = conn.get_statistics().await?;

    println!("connections: {} (list={})", count, list.len());
    println!("traffic total down={} up={}", down, up);

    let example_host = conn.filter_by_host("example").await?;
    println!("matched host 'example': {}", example_host.len());

    Ok(())
}
