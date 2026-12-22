//! Edit a fresh profile with a bundled kernel. Pass a NEW directory and a binary.
use mihound::{
    config, KernelLaunch, MihomoError, MihomoHome, Result, RunningKernel, ServiceManager,
};

async fn edit(service: &ServiceManager, run: &RunningKernel) -> Result<()> {
    // Keep the record and original text with this editor window. Never log the YAML.
    let record = &run.record;
    let original = record.read_source().await?;
    // Our generated default has no rules. A real editor supplies the full buffer.
    let draft = format!("{original}\nrules:\n  - MATCH,DIRECT\n");
    // This example's draft is tiny. Parse large buffers on a worker thread.
    config::validate_yaml(&draft).inspect_err(|err| {
        if let Some((line, column)) = err.yaml_location() {
            eprintln!("Check line {line}, column {column}");
        }
    })?;

    // Check without writing. A conflict leaves the newer file intact.
    record.kernel_launch().check_yaml(&draft).await?;
    service
        .save_source_if_current(record, &original, &draft)
        .await?;
    println!("Saved {}", record.config.display());

    // Only apply this draft. Another save in between returns ProfileChanged.
    // On RestartRequired, ask before using restart_saved(record, &draft).
    service.reload_saved(record, &draft).await?;
    let client = service.client_for(record).await?;
    println!(
        "Live rules after reload: {}",
        client.get_rules().await?.len()
    );
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let (Some(dir), Some(binary)) = (args.next(), args.next()) else {
        return Err(MihomoError::config("Pass NEW_HOME BINARY"));
    };
    let home = MihomoHome::at(dir)?;
    std::fs::create_dir(home.path())?;
    let profiles = home.profiles();
    profiles.ensure_default_config().await?;
    let launch = KernelLaunch::new(binary, profiles.selected().await?.path);
    let service = home.service();
    let run = service.start_with(&launch).await?;
    let result = edit(&service, &run).await;
    service.stop_if_current(&run.record).await?;
    println!("Kernel exited with {}", run.wait().await?);
    result
}
