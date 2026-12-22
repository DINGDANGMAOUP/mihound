//! Pass a group and optionally override its probe URL. The kernel makes real requests.
use futures_util::StreamExt;
use mihound::{DelayScope, MihomoClient, MihomoError, Result};
use std::time::Duration;

#[tokio::main]
async fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let name = args
        .next()
        .ok_or_else(|| MihomoError::config("Pass a group name"))?;
    let override_url = args.next();
    let client = MihomoClient::from_env()?;
    let catalog = client.get_proxy_catalog().await?;
    let group = catalog
        .global
        .group(&name)
        .ok_or_else(|| MihomoError::NotFound(format!("No proxy group named '{name}'")))?;
    for row in catalog.group_members(&name)? {
        let marker = if row.current { "*" } else { " " };
        println!("{marker} #{} {}", row.index, row.name);
    }
    let url = override_url
        .as_deref()
        .or(group.test_url)
        .ok_or_else(|| MihomoError::config("This group has no probe URL. Pass an HTTP(S) URL"))?;
    let timeout = Duration::from_secs(5);
    // The selected route may fail while other members are still available.
    match client.test_group_route(&group, url, timeout).await {
        Ok(delay) => println!("Current route: {} ms", delay.as_millis()),
        Err(error) => eprintln!("Current route failed: {error}"),
    }
    let scope = DelayScope::GroupSnapshot {
        catalog: &catalog,
        name: &name,
    };
    let mut results = client.stream_delays(scope, url, timeout).await?;

    // This indexes the group's original members. REJECT and other skipped
    // actions leave gaps. Refresh the page if its source changed during the probe.
    // A desktop frontend can receive each item directly via Serde.
    while let Some(item) = results.next().await {
        let value = match item.delay {
            Ok(delay) => format!("{} ms", delay.as_millis()),
            Err(error) => error.to_string(),
        };
        let provider = item.provider.as_deref().unwrap_or("-");
        println!("#{} {provider} / {}  {value}", item.index, item.name);
    }
    // The kernel times HTTP responses even when the group requires a different status.
    let fresh = client.get_proxy_catalog().await?;
    for row in fresh.group_members(&name)? {
        if row.proxy.is_ok_and(|node| node.alive == Some(false)) {
            println!("{} is unavailable in this group", row.name);
        }
    }
    Ok(())
}
