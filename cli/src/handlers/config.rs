use crate::{print_info, print_success, print_table, ConfigAction, ConfigKey};
use mihound::{ConfigDirSource, MihomoHome};

pub async fn handle_config(action: ConfigAction) -> anyhow::Result<()> {
    let cm = MihomoHome::from_env()?.profiles();

    match action {
        ConfigAction::List => {
            let profiles = cm.list_profiles().await?;
            if profiles.is_empty() {
                print_info("No profiles found");
            } else {
                let rows: Vec<Vec<String>> = profiles
                    .iter()
                    .map(|p| {
                        vec![
                            if p.selected { "* " } else { "  " }.to_string() + &p.name,
                            p.path.display().to_string(),
                        ]
                    })
                    .collect();
                print_table(&["Profile", "Path"], rows);
            }
        }
        ConfigAction::Current => {
            let profile = cm.selected().await?;
            print_table(
                &["Profile", "Path"],
                vec![vec![profile.name, profile.path.display().to_string()]],
            );
        }
        ConfigAction::Path => {
            let info = cm.get_config_dir_info()?;
            println!("{}", info.path.display());
        }
        ConfigAction::Set { key, value } => match key {
            ConfigKey::ConfigsDir => {
                let resolved = cm.set_configs_dir(&value).await?;
                print_success(&format!("Set configs-dir to '{}'", resolved.path.display()));
                if resolved.source == ConfigDirSource::Env {
                    print_info("MIHOMO_CONFIGS_DIR is set and currently overrides config.toml");
                }
            }
        },
        ConfigAction::Unset { key } => match key {
            ConfigKey::ConfigsDir => {
                let resolved = cm.unset_configs_dir().await?;
                print_success(&format!(
                    "Unset configs-dir, now using '{}'",
                    resolved.path.display()
                ));
                if resolved.source == ConfigDirSource::Env {
                    print_info("MIHOMO_CONFIGS_DIR is set and currently overrides config.toml");
                }
            }
        },
        ConfigAction::Use { profile } => {
            cm.select(&profile).await?;
            print_success(&format!("Selected profile for next start '{}'", profile));
        }
        ConfigAction::Show { profile } => {
            let profile = if let Some(p) = profile {
                p
            } else {
                cm.selected().await?.name
            };
            let content = cm.load(&profile).await?;
            print!("{content}");
        }
        ConfigAction::Delete { profile } => {
            cm.delete_profile(&profile).await?;
            print_success(&format!("Deleted profile '{}'", profile));
        }
    }

    Ok(())
}
