use mihound::{MihomoHome, Result};

#[tokio::main]
async fn main() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let vm = MihomoHome::at(temp.path())?.versions();

    let versions = vm.list_installed().await?;
    println!("installed versions: {}", versions.len());

    match vm.selected().await? {
        Some(v) => println!("next version: {v}"),
        None => println!("No kernel selected"),
    }

    Ok(())
}
