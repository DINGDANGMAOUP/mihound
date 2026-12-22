use mihound::MihomoClient;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let controller = std::env::var("MIHOMO_CONTROLLER")?;
    let client = MihomoClient::new(&controller, std::env::var("MIHOMO_SECRET").ok())?;
    let snapshot = client.get_proxies().await?;
    println!("nodes: {}", snapshot.nodes().count());
    for group in snapshot.groups() {
        println!("{} -> {}", group.name, group.now.unwrap_or("-"));
    }
    Ok(())
}
