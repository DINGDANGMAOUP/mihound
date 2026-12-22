use crate::{
    commands::{ConfigAction, ConfigKey},
    output::{print_info, print_json, print_success, print_table},
};
use anyhow::Context;
use mihound::core::{validate_local_path, validate_profile_name};
use mihound::{ConfigDirInfo, ConfigDirSource, KernelLaunch, MihomoError, MihomoHome};
use serde_json::json;
use std::io::{self, IsTerminal, Read, Write};
use std::path::Path;

pub async fn handle_config(action: ConfigAction, json: bool) -> anyhow::Result<()> {
    // clap includes rejected values in parser errors. A pasted subscription URL
    // can contain a token. Validate before reading stdin or displaying the input.
    let name = match &action {
        ConfigAction::Import { profile, .. }
        | ConfigAction::Use { profile }
        | ConfigAction::Delete { profile } => Some(profile),
        ConfigAction::Check { profile, .. } | ConfigAction::Show { profile } => profile.as_ref(),
        _ => None,
    };
    if let Some(name) = name {
        validate_profile_name(name).map_err(crate::usage)?;
    }
    let home = MihomoHome::from_env()?;
    let cm = home.profiles();

    match action {
        ConfigAction::Import {
            profile,
            file,
            force,
        } => {
            validate_local_path(&file).map_err(crate::usage)?;
            let content = read_yaml(&file)?;
            if force {
                cm.save(&profile, &content).await?;
            } else {
                match cm.create(&profile, &content).await {
                    Err(MihomoError::Io(error)) if error.kind() == io::ErrorKind::AlreadyExists => {
                        anyhow::bail!("Profile '{profile}' already exists. Choose another name or use --force to replace it")
                    }
                    result => result?,
                }
            }
            if json {
                return print_json(&json!({"name":profile,"imported":true}));
            }
            print_success(format_args!(
                "Saved '{profile}'. Selection and running service unchanged. Check it with `mihound config check <PROFILE>`"
            ))?;
        }
        ConfigAction::Check {
            profile,
            file,
            binary,
            data_dir,
            details,
        } => {
            let (name, path) = match (profile, file) {
                (_, Some(path)) => {
                    validate_local_path(&path).map_err(crate::usage)?;
                    (None, path)
                }
                (Some(name), None) => {
                    let path = cm.profile_path(&name)?;
                    (Some(name), path)
                }
                (None, None) => {
                    let selected = cm.selected().await?;
                    (Some(selected.name), selected.path)
                }
            };
            let binary = match binary {
                Some(path) => path,
                None => home.versions().selected_binary().await?,
            };
            let mut draft = KernelLaunch::new(binary, &path);
            if let Some(dir) = data_dir {
                draft = draft.data_dir(dir);
            }
            let stdin = path == Path::new("-");
            let result = if stdin {
                draft.check_yaml(&read_yaml(&path)?).await
            } else {
                draft.check().await
            };
            if let Err(error) = result {
                if details {
                    if let Some(message) = error.diagnostic() {
                        eprintln!("{message}");
                    }
                }
                return Err(error.into());
            }
            if stdin {
                if json {
                    return print_json(
                        &json!({"name":null,"path":null,"source":"stdin","valid":true}),
                    );
                }
                print_success("Kernel accepted the draft from stdin")?;
            } else if json {
                return print_json(&json!({"name":name,"path":path,"valid":true}));
            } else {
                print_success(format_args!("Kernel accepted '{}'", path.display()))?;
            }
        }
        ConfigAction::List => {
            let profiles = cm.list_profiles().await?;
            if json {
                return print_json(&profiles);
            }
            if profiles.is_empty() {
                print_info("No profiles yet. Use `mihound config import work ./work.yaml` or start with the built-in default.")?;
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
                print_table(&["Profile", "Path"], rows)?;
            }
        }
        ConfigAction::Current => {
            let profile = cm.selected().await?;
            let exists = profile.path.is_file();
            if json {
                return print_json(
                    &json!({"name":profile.name,"path":profile.path,"exists":exists}),
                );
            }
            print_table(
                &["Next profile", "Path", "Exists"],
                vec![vec![
                    profile.name,
                    profile.path.display().to_string(),
                    if exists { "yes" } else { "no" }.into(),
                ]],
            )?;
        }
        ConfigAction::Path => report_directory(&home, cm.get_config_dir_info()?, json, None)?,
        ConfigAction::Set {
            key: ConfigKey::ConfigsDir,
            value,
        } => {
            validate_local_path(Path::new(&value)).map_err(crate::usage)?;
            let info = cm.set_configs_dir(&value).await?;
            report_directory(
                &home,
                info,
                json,
                Some(format_args!("Saved configs-dir '{}'", value.trim())),
            )?;
        }
        ConfigAction::Unset {
            key: ConfigKey::ConfigsDir,
        } => {
            let info = cm.unset_configs_dir().await?;
            report_directory(&home, info, json, Some(format_args!("Unset configs-dir")))?;
        }
        ConfigAction::Use { profile } => {
            cm.select(&profile).await?;
            if json {
                return print_json(&json!({"name":profile,"selected":true}));
            }
            print_success(format_args!(
                "Selected profile for next start '{}'",
                profile
            ))?;
        }
        ConfigAction::Show { profile } => {
            let profile = match profile {
                Some(name) => name,
                None => cm.selected().await?.name,
            };
            let content = cm.load(&profile).await?;
            let mut out = io::stdout().lock();
            out.write_all(content.as_bytes())?;
            out.flush()?;
        }
        ConfigAction::Delete { profile } => {
            cm.delete_profile(&profile).await?;
            if json {
                return print_json(&json!({"name":profile,"deleted":true}));
            }
            print_success(format_args!("Deleted profile '{}'", profile))?;
        }
    }

    Ok(())
}

fn read_yaml(path: &Path) -> anyhow::Result<String> {
    if path != Path::new("-") {
        return std::fs::read_to_string(path)
            .with_context(|| format!("Cannot read '{}'", path.display()));
    }
    if io::stdin().is_terminal() {
        return Err(crate::usage("Pass a YAML file or pipe YAML into stdin"));
    }
    let mut yaml = String::new();
    io::stdin().read_to_string(&mut yaml)?;
    Ok(yaml)
}

fn report_directory(
    home: &MihomoHome,
    info: ConfigDirInfo,
    json: bool,
    change: Option<std::fmt::Arguments<'_>>,
) -> anyhow::Result<()> {
    if json {
        #[derive(serde::Serialize)]
        struct Directories<'a> {
            home: &'a Path,
            #[serde(flatten)]
            profiles: ConfigDirInfo,
        }
        return print_json(&Directories {
            home: home.path(),
            profiles: info,
        });
    }
    let Some(change) = change else {
        return Ok(print_info(info.path.display())?);
    };
    print_success(change)?;
    if info.source == ConfigDirSource::Env {
        print_info(format_args!(
            "MIHOMO_CONFIGS_DIR overrides this setting. Using '{}'",
            info.path.display()
        ))?;
    } else {
        print_info(format_args!(
            "Using '{}'. Files stay in place. Check the next profile with `config current`.",
            info.path.display()
        ))?;
    }
    Ok(())
}
