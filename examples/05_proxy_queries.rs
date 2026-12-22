use mihound::{MihomoClient, ProxyManager};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let controller = std::env::var("MIHOMO_CONTROLLER")?;
    let client = MihomoClient::new(&controller, std::env::var("MIHOMO_SECRET").ok())?;
    let pm = ProxyManager::new(client);

    let groups = pm.list_groups().await?;
    println!("groups: {}", groups.len());

    let nodes = pm.list_proxies().await?;
    println!("nodes: {}", nodes.len());

    if let Some(group) = groups.first() {
        println!(
            "group {} current={}",
            group.name,
            pm.get_current(&group.name).await?
        );
    }

    Ok(())
}
