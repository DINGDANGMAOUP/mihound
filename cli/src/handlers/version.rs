use crate::{
    commands::VersionAction,
    output::{print_info, print_json, print_success, print_table},
};
use mihound::{core::validate_version_name, Channel, MihomoHome, VersionInfo};
use serde_json::json;

pub async fn handle_version(action: VersionAction, json: bool) -> anyhow::Result<()> {
    // Validate here so clap and the install progress never echo a pasted URL.
    match &action {
        VersionAction::Install {
            version: Some(version),
        }
        | VersionAction::Use { version }
        | VersionAction::Uninstall { version } => {
            validate_version_name(version).map_err(crate::usage)?
        }
        _ => {}
    }

    // Listing remote releases does not require a local Home.
    let versions = || MihomoHome::from_env().map(|home| home.versions());
    match action {
        VersionAction::Install { version } => {
            let versions = versions()?;
            let requested = version.as_deref().unwrap_or("stable");
            let version = if let Ok(channel) = requested.parse::<Channel>() {
                eprintln!("Installing {} channel...", channel.as_str());
                versions.install_channel(channel).await?
            } else {
                eprintln!("Installing version {requested}...");
                versions.install(requested).await?
            };
            if json {
                return print_json(&json!({"version":version,"installed":true}));
            }
            print_success(format_args!(
                "Installed {version}. Select it with `mihound version use {version}`"
            ))?;
        }
        VersionAction::Update => {
            eprintln!("Updating to latest stable version...");
            let version = versions()?.update().await?;
            if json {
                return print_json(&json!({"version":version,"selected":true}));
            }
            print_success(format_args!(
                "Selected version {version} for the next start"
            ))?;
        }
        VersionAction::Use { version } => {
            versions()?.select(&version).await?;
            if json {
                return print_json(&json!({"version":version,"selected":true}));
            }
            print_success(format_args!(
                "Selected version {version} for the next start"
            ))?;
        }
        VersionAction::Uninstall { version } => {
            versions()?.uninstall(&version).await?;
            if json {
                return print_json(&json!({"version":version,"uninstalled":true}));
            }
            print_success(format_args!("Uninstalled version {version}"))?;
        }
        VersionAction::Current => {
            let version = versions()?.selected().await?;
            if json {
                return print_json(&json!({"version":version}));
            }
            match version {
                Some(version) => print_info(version)?,
                None => print_info(
                    "No kernel selected. Run `version update` or `version use <VERSION>`.",
                )?,
            }
        }
        VersionAction::List => list_installed(&versions()?.list_installed().await?, json)?,
        VersionAction::ListRemote { limit } => list_remote(limit.get(), json).await?,
    }
    Ok(())
}

fn list_installed(versions: &[VersionInfo], json: bool) -> anyhow::Result<()> {
    if json {
        return print_json(&versions);
    }
    if versions.is_empty() {
        print_info(
            "No kernels installed. Run `mihound version update` to install and select stable.",
        )?;
    } else {
        let rows: Vec<Vec<String>> = versions
            .iter()
            .map(|v| {
                vec![
                    if v.selected { "* " } else { "  " }.to_string() + &v.version,
                    v.path.display().to_string(),
                ]
            })
            .collect();
        print_table(&["Version", "Path"], rows)?;
    }
    Ok(())
}

async fn list_remote(limit: usize, json: bool) -> anyhow::Result<()> {
    eprintln!("Fetching {} latest releases...", limit);
    let releases = mihound::version::fetch_releases(limit).await?;
    if json {
        let rows: Vec<_> = releases
            .iter()
            .map(|r| {
                json!({
                    "version": r.version,
                    "name": r.name,
                    "prerelease": r.prerelease,
                    "published_at": r.published_at,
                })
            })
            .collect();
        return print_json(&rows);
    }
    if releases.is_empty() {
        print_info("No releases found")?;
    } else {
        let rows: Vec<Vec<String>> = releases
            .iter()
            .map(|r| {
                vec![
                    r.version.clone(),
                    r.name.clone().unwrap_or_default(),
                    if r.prerelease { "Yes" } else { "No" }.to_string(),
                    super::truncate_for_display(&r.published_at, 10),
                ]
            })
            .collect();
        print_table(&["Version", "Name", "Prerelease", "Date"], rows)?;
    }
    Ok(())
}
