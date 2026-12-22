//! First installation in an empty MIHOMO_HOME, with MIHOMO_CONFIGS_DIR unset.
//! Downloads a kernel and starts a real service with the generated local profile.
use mihound::{
    start_service, stop_service, Channel, ConfigManager, ConnectionManager, MihomoClient,
    ProxyManager, Result, VersionManager,
};

#[tokio::main]
async fn main() -> Result<()> {
    let versions = VersionManager::new()?;
    let version = versions.install_channel(Channel::Stable).await?;
    versions.set_default(&version).await?;
    println!("default version: {version}");

    let cm = ConfigManager::new()?;
    cm.ensure_default_config().await?;
    let config_path = cm.get_current_path().await?;
    let controller = cm.get_external_controller().await?;
    let client = MihomoClient::new(&controller, None)?;

    start_service(&config_path).await?;
    let result = print_runtime_data(client).await;
    stop_service(&config_path).await?;
    result
}

async fn print_runtime_data(client: MihomoClient) -> Result<()> {
    let pm = ProxyManager::new(client.clone());
    let conn = ConnectionManager::new(client);

    println!("proxy groups: {}", pm.list_groups().await?.len());
    println!("connections: {}", conn.list().await?.len());

    Ok(())
}
