use mihound::MihomoClient;

#[tokio::main]
async fn main() -> mihound::Result<()> {
    let client = MihomoClient::from_env()?;
    let catalog = client.get_proxy_catalog().await?;
    if let Some(name) = std::env::args().nth(1) {
        // Inspect a unique name without fetching the same node again.
        let (info, provider) = catalog.lookup(&name)?;
        let source = provider.map_or("global", |p| p.name.as_str());
        println!("{source} / {} ({})", info.name, info.proxy_type);
        return Ok(());
    }
    for provider in catalog.providers.values().filter(|p| !p.is_compatible()) {
        if let Some(usage) = &provider.subscription_info {
            println!(
                "{} uploaded {} bytes, downloaded {} bytes",
                provider.name, usage.upload_bytes, usage.download_bytes
            );
        }
    }
    for node in catalog.nodes().filter(|node| !node.builtin) {
        // Provider rows use the provider's health-check URL, including in
        // the combined catalogue. None means there is no result for it yet.
        let health = match (node.alive, node.delay_ms) {
            (Some(false), _) => "unavailable".to_owned(),
            (_, Some(ms)) => format!("{ms} ms"),
            (Some(true), None) => "available".to_owned(),
            (None, None) => "unknown".to_owned(),
        };
        println!(
            "{} / {} ({})  {health}",
            node.provider.unwrap_or("global"),
            node.name,
            node.proxy_type
        );
    }
    for group in catalog.global.groups().filter(|g| g.hidden != Some(true)) {
        print!("{} -> {}", group.name, group.now.unwrap_or("-"));
        if let Some(pin) = group.fixed {
            print!(" (pinned to {pin})");
        }
        println!();
    }
    Ok(())
}
