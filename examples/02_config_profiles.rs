use mihound::{MihomoHome, Result};

#[tokio::main]
async fn main() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let cm = MihomoHome::at(temp.path())?.profiles();

    let profile = r#"port: 7890
socks-port: 7891
allow-lan: false
mode: rule
log-level: info
external-controller: 127.0.0.1:9090
"#;

    // The editor can check an unsaved buffer. create/save validate again on write.
    mihound::config::validate_yaml(profile)?;
    cm.create("work", profile).await?;
    cm.select("work").await?;
    let selected = cm.selected().await?;
    selected.validate_yaml().await?;

    for p in cm.list_profiles().await? {
        println!("{} selected={}", p.name, p.selected);
    }

    println!("next profile: {}", selected.name);
    println!(
        "configured controller: {:?}",
        selected.controller_address().await?
    );
    Ok(())
}
