//! Information about individual YAML profiles.

use crate::core::Result;
use std::path::PathBuf;

/// A local profile discovered in a Home's effective configuration directory.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Profile {
    /// Profile name without the `.yaml` suffix.
    pub name: String,
    /// Location of the profile file.
    pub path: PathBuf,
    /// Whether this profile is selected for the next launch.
    pub selected: bool,
}

impl Profile {
    /// Describe a profile without reading or changing the file.
    pub fn new(name: String, path: PathBuf, selected: bool) -> Self {
        Self {
            name,
            path,
            selected,
        }
    }

    /// Check file presence and YAML syntax. Use [`crate::ConfigManager::check`] for kernel validation.
    pub async fn validate_yaml(&self) -> Result<()> {
        let content = super::read_profile(&self.path).await?;
        super::validate_owned(content).await
    }

    /// Preferred controller address declared by this profile, if enabled.
    /// Relative sockets use the profile directory. For a running service use
    /// [`crate::MihomoHome::client`] to respect its actual data directory and credentials.
    pub async fn controller_address(&self) -> Result<Option<String>> {
        Ok(super::RuntimeConfig::load(&self.path, None).await?.address)
    }

    /// Copy the profile to a sibling `.yaml.bak` file, overwriting any earlier backup.
    pub async fn backup(&self) -> Result<PathBuf> {
        let backup_path = self.path.with_extension("yaml.bak");
        let content = tokio::fs::read(&self.path).await?;
        crate::core::home::atomic_write(&backup_path, &content)?;
        Ok(backup_path)
    }
}
