use mihound::{MihomoHome, Result};

#[tokio::main]
async fn main() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let home = MihomoHome::at(temp.path())?;
    println!("service status: {:?}", home.service().status().await?);
    Ok(())
}
