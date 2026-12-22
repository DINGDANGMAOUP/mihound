//! Download and run a kernel in a new, persistent directory supplied by the caller.
//! Keep the directory on failure so a running service can still be stopped.
use mihound::{MihomoClient, MihomoHome, Result};

#[tokio::main]
async fn main() -> Result<()> {
    let dir = std::env::args_os()
        .nth(1)
        .ok_or_else(|| mihound::MihomoError::config("Pass a new directory for the example Home"))?;
    std::fs::create_dir(&dir)?;
    let home = MihomoHome::at(dir)?;
    println!("MIHOMO_HOME={}", home.path().display());
    home.versions().update().await?;

    let service = home.service();
    let child = service.start().await?;
    let result = match &child.client {
        Some(client) => print_runtime_data(client).await,
        None => Ok(()),
    };
    service.stop_if_current(&child.record).await?;
    println!("kernel exited with {}", child.wait().await?);
    result
}

async fn print_runtime_data(client: &MihomoClient) -> Result<()> {
    println!(
        "proxy groups: {}",
        client.get_proxies().await?.groups().count()
    );
    println!(
        "connections: {}",
        client.get_connections().await?.connections.len()
    );
    Ok(())
}
