use mihound::{MihomoHome, Result};

#[tokio::main]
async fn main() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let home = MihomoHome::at(temp.path())?;
    let cm = home.profiles();
    let vm = home.versions();

    cm.ensure_default_config().await?;
    let profiles = cm.list_profiles().await?;
    let versions = vm.list_installed().await?;

    println!("home: {}", temp.path().display());
    println!("profiles: {}", profiles.len());
    println!("installed versions: {}", versions.len());
    Ok(())
}
