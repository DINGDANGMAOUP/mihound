//! Profile directory resolution, selection and persistence.

use super::Profile;
use crate::core::{
    find_available_port,
    home::{atomic_write, resolve_link, same_path, stage_file, Settings},
    validate_profile_name,
};
use crate::{MihomoError, MihomoHome, Result};
use std::path::{Path, PathBuf};
use tokio::fs;

/// Manage the profiles for one Home. Obtain this from [`MihomoHome::profiles`].
pub struct ConfigManager {
    home: MihomoHome,
}

/// Source of the effective profile directory, in decreasing priority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ConfigDirSource {
    /// The `MIHOMO_CONFIGS_DIR` override.
    Env,
    /// The `paths.configs_dir` setting in `config.toml`.
    #[serde(rename = "config.toml")]
    Settings,
    /// The `configs` subdirectory of the Home.
    Default,
}

impl ConfigDirSource {
    /// Short display label for the selected source.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Env => "env",
            Self::Settings => "config.toml",
            Self::Default => "default",
        }
    }
}

/// Resolved profile directory and where it was configured.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ConfigDirInfo {
    /// Absolute path, which may not exist yet.
    pub path: PathBuf,
    /// Setting responsible for selecting this directory.
    pub source: ConfigDirSource,
}

impl ConfigManager {
    pub(crate) fn for_home(home: MihomoHome) -> Self {
        Self { home }
    }

    fn directory(&self, settings: &Settings) -> Result<ConfigDirInfo> {
        let (path, source) = if let Some(path) = &self.home.configs_override {
            (self.home.resolve_configs_dir(path)?, ConfigDirSource::Env)
        } else if let Some(dir) = &settings.paths.configs_dir {
            (
                self.home.resolve_configs_dir(Path::new(dir.trim()))?,
                ConfigDirSource::Settings,
            )
        } else {
            (self.home.path().join("configs"), ConfigDirSource::Default)
        };
        Ok(ConfigDirInfo { path, source })
    }

    /// Resolve the effective directory without creating it.
    pub fn get_config_dir_info(&self) -> Result<ConfigDirInfo> {
        self.directory(&self.home.settings()?)
    }

    /// Store an absolute or Home-relative path and return the effective directory.
    /// A leading `~` in a profile directory refers to the user's home directory.
    /// An environment override remains in effect even after a successful write.
    /// Files stay in place. [`Self::selected`] resolves the same profile name
    /// under the effective directory, where the file may be missing.
    pub async fn set_configs_dir(&self, path: &str) -> Result<ConfigDirInfo> {
        let path = path.trim();
        self.home.resolve_configs_dir(Path::new(path))?;
        self.home.update(|settings| {
            settings.paths.configs_dir = Some(path.into());
            self.directory(settings)
        })
    }

    /// Remove the stored override and return the effective directory.
    /// As with [`Self::set_configs_dir`], the files and selected name stay unchanged.
    pub async fn unset_configs_dir(&self) -> Result<ConfigDirInfo> {
        self.home.update(|settings| {
            settings.paths.configs_dir = None;
            self.directory(settings)
        })
    }

    fn path(&self, settings: &Settings, profile: &str) -> Result<PathBuf> {
        validate_profile_name(profile)?;
        Ok(self
            .directory(settings)?
            .path
            .join(format!("{profile}.yaml")))
    }

    /// Resolve a named profile without creating it. Use this path with a bundled kernel.
    pub fn profile_path(&self, profile: &str) -> Result<PathBuf> {
        self.path(&self.home.settings()?, profile)
    }

    fn write_path(&self, profile: &str) -> Result<PathBuf> {
        let path = self.profile_path(profile)?;
        // Older versions allowed names like "work.yaml" for work.yaml.yaml.
        if super::has_yaml_extension(profile) && !path.try_exists()? {
            return Err(MihomoError::config_with_code(
                crate::ErrorCode::InvalidProfileName,
                "A new profile name cannot end in .yaml or .yml",
            ));
        }
        Ok(path)
    }

    /// Read the original profile text, including any embedded credentials.
    pub async fn load(&self, profile: &str) -> Result<String> {
        super::read_profile(&self.profile_path(profile)?).await
    }

    /// Store a new YAML file without replacing any existing file or link.
    /// Supply a name like `work`. The `.yaml` extension is added automatically.
    /// Does not change the selection. Use [`Self::save`] to replace a profile.
    pub async fn create(&self, profile: &str, content: &str) -> Result<()> {
        super::validate_owned(content.to_owned()).await?;
        let _lock = self.home.lock()?;
        let path = self.write_path(profile)?;
        stage_file(&path, content.as_bytes())?
            .persist_noclobber(&path)
            .map_err(|e| e.error)?;
        Ok(())
    }

    /// Create or replace a profile, preserving its comments and line endings.
    /// Omit the YAML extension on new profiles. Existing names are used verbatim.
    /// Only the YAML document shape is checked. Use [`Self::check`] for kernel validation.
    /// This leaves the running snapshot unchanged. [`crate::ServiceManager::reload`]
    /// preflights and applies edits to its original source without changing selections.
    /// For a live editor use [`crate::ServiceManager::save_source_if_current`]
    /// to detect another window's changes before overwriting the source.
    pub async fn save(&self, profile: &str, content: &str) -> Result<()> {
        super::validate_owned(content.to_owned()).await?;
        let _lock = self.home.lock()?;
        let path = self.write_path(profile)?;
        atomic_write(&resolve_link(path)?, content.as_bytes())
    }

    /// Check a stored profile with the selected kernel (`mihomo -t`).
    /// This also checks listener declarations, without binding ports or changing
    /// the selection. The kernel may load external data referenced in the YAML.
    pub async fn check(&self, profile: &str) -> Result<()> {
        let path = self.profile_path(profile)?;
        let binary = self.home.versions().selected_binary().await?;
        crate::KernelLaunch::new(binary, path).check().await
    }

    /// List selectable YAML profiles in name order and mark the next selection.
    pub async fn list_profiles(&self) -> Result<Vec<Profile>> {
        let settings = self.home.settings()?;
        let dir = self.directory(&settings)?.path;
        let current = settings.default.profile.as_deref().unwrap_or("default");
        validate_profile_name(current)?;
        if !dir.try_exists()? {
            return Ok(Vec::new());
        }
        let selected = dir.join(format!("{current}.yaml"));
        let mut profiles = Vec::new();
        let mut entries = fs::read_dir(dir).await?;
        while let Some(entry) = entries.next_entry().await? {
            let path = entry.path();
            let Some(name) = path
                .file_name()
                .and_then(|s| s.to_str())
                .and_then(|s| s.strip_suffix(".yaml"))
            else {
                continue;
            };
            if validate_profile_name(name).is_err() || !path.is_file() {
                continue;
            }
            let is_selected = current == name
                || (current.eq_ignore_ascii_case(name) && same_path(&selected, &path)?);
            profiles.push(Profile::new(name.into(), path, is_selected));
        }
        profiles.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(profiles)
    }

    /// Delete a profile only when it is neither selected nor in use.
    pub async fn delete_profile(&self, profile: &str) -> Result<()> {
        let _lock = self.home.lock()?;
        let settings = self.home.settings()?;
        let path = self.path(&settings, profile)?;
        let selected = self.path(
            &settings,
            settings.default.profile.as_deref().unwrap_or("default"),
        )?;
        if same_path(&path, &selected)? {
            return Err(MihomoError::config("Cannot delete the selected profile"));
        }
        self.home
            .service()
            .status()
            .await?
            .ensure_unused(&path, false)?;
        std::fs::remove_file(path)?;
        Ok(())
    }

    /// Select an existing profile for the next launch. The current service is unchanged.
    pub async fn select(&self, profile: &str) -> Result<()> {
        self.home.update(|settings| {
            let path = self.path(settings, profile)?;
            if !path.is_file() {
                return Err(super::missing_profile(&path));
            }
            settings.default.profile = Some(profile.into());
            Ok(())
        })
    }

    /// Resolve the name and path for the next start. An implicit `default`
    /// can be selected before its file exists. See [`crate::ServiceManager::status`]
    /// for the profile a running process actually uses.
    pub async fn selected(&self) -> Result<Profile> {
        let settings = self.home.settings()?;
        let name = settings.default.profile.as_deref().unwrap_or("default");
        Ok(Profile::new(name.into(), self.path(&settings, name)?, true))
    }

    /// Only initialize an implicit default. An explicit selection must already exist.
    pub async fn ensure_default_config(&self) -> Result<()> {
        let _lock = self.home.lock()?;
        self.ensure_default_locked(&self.home.settings()?)
            .map(|_| ())
    }

    pub(crate) fn ensure_default_locked(&self, settings: &Settings) -> Result<PathBuf> {
        let selected = settings.default.profile.as_deref();
        let path = self.path(settings, selected.unwrap_or("default"))?;
        if path.try_exists()? {
            return Ok(path);
        }
        if path.is_symlink() {
            return Err(MihomoError::NotFound(format!(
                "Missing target of profile link '{}'",
                path.display()
            )));
        }
        if selected.is_some() {
            return Err(MihomoError::NotFound(format!(
                "Selected profile '{}' is missing",
                path.display()
            )));
        }
        let port = find_available_port(9090)
            .ok_or_else(|| MihomoError::config("No free controller port in 9090-9189"))?;
        let yaml = format!("# mihomo configuration\nport: 7890\nsocks-port: 7891\nallow-lan: false\nmode: rule\nlog-level: info\nexternal-controller: 127.0.0.1:{port}\n");
        atomic_write(&path, yaml.as_bytes())?;
        Ok(path)
    }
}
