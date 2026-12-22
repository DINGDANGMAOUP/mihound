//! Supply a dedicated Home, a trusted binary and a profile. No version download.
use mihound::{KernelLaunch, MihomoError, MihomoHome, Result};

#[tokio::main]
async fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let (Some(dir), Some(binary), Some(config)) = (args.next(), args.next(), args.next()) else {
        return Err(MihomoError::config("Pass HOME BINARY PROFILE [DATA_DIR]"));
    };
    let home = MihomoHome::at(dir)?;
    let mut launch = KernelLaunch::new(binary, config);
    if let Some(dir) = args.next() {
        launch = launch.data_dir(dir);
    }

    // A desktop editor can do this on demand before the first launch.
    // A restart always validates its candidate before stopping the old child.
    launch.check().await?;
    let service = home.service();
    let child = service.start_with(&launch).await?;
    println!("Started PID {}", child.record.pid);
    let snapshot = match child.client.as_ref() {
        Some(client) => client.get_config().await.map(Some),
        None => Ok(None),
    };

    // Only stop our own run, even if another window has replaced it.
    service.stop_if_current(&child.record).await?;
    println!("Kernel exited with {}", child.wait().await?);
    if let Some(config) = snapshot? {
        println!("Observed routing mode {}", config.mode);
    }
    Ok(())
}
