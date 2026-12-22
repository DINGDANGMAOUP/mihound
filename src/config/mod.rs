//! Local YAML profiles and selection settings. Requires the `local` feature.

mod controller;
mod listeners;
mod manager;
mod profile;

pub(crate) use controller::RuntimeConfig;
pub(crate) use listeners::Listeners;

pub use manager::{ConfigDirInfo, ConfigDirSource, ConfigManager};
pub use profile::Profile;

/// Require a top-level YAML mapping in an in-memory draft, without
/// writing files, opening sockets or invoking mihomo. Use [`crate::KernelLaunch::check_yaml`]
/// to check the draft's rules and referenced resources with the target kernel.
/// Run this synchronous parser on a worker thread for large editor buffers.
pub fn validate_yaml(text: &str) -> crate::Result<()> {
    controller::parse_yaml(text).map(|_| ())
}

pub(crate) async fn validate_owned(text: String) -> crate::Result<()> {
    tokio::task::spawn_blocking(move || validate_yaml(&text))
        .await
        .map_err(std::io::Error::other)?
}

pub(crate) async fn read_profile(path: &std::path::Path) -> crate::Result<String> {
    crate::core::validate_local_path(path)?;
    tokio::fs::read_to_string(path).await.map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            missing_profile(path)
        } else {
            err.into()
        }
    })
}

fn has_yaml_extension(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("yaml") || ext.eq_ignore_ascii_case("yml"))
}

fn missing_profile(path: &std::path::Path) -> crate::MihomoError {
    let mut message = format!("Missing profile '{}'", path.display());
    if path
        .file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(has_yaml_extension)
    {
        message.push_str(". Use the profile name without the YAML extension");
    }
    crate::MihomoError::NotFound(message)
}
