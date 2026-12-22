use super::{channel, download, Channel};
use crate::core::{home::same_path, validate_version_name, MihomoError, Result};
use crate::MihomoHome;
use semver::Version;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering as CmpOrdering;
use std::path::PathBuf;
use tokio::fs;

/// Installed kernel entry, independent of the running process.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionInfo {
    /// Build directory name used by the version selection commands.
    pub version: String,
    /// Directory containing the kernel executable.
    pub path: PathBuf,
    /// Whether this build is selected for the next start.
    pub selected: bool,
}

/// Manage kernel installations under one Home. Obtain this from [`MihomoHome::versions`].
pub struct VersionManager {
    install_dir: PathBuf,
    home: MihomoHome,
}

pub(super) const BINARY: &str = if cfg!(windows) {
    "mihomo.exe"
} else {
    "mihomo"
};

impl VersionManager {
    pub(crate) fn for_home(home: MihomoHome) -> Self {
        Self {
            install_dir: home.path().join("versions"),
            home,
        }
    }

    /// Install a release by its exact tag. Reuse an existing complete build.
    pub async fn install(&self, version: &str) -> Result<String> {
        validate_version_name(version)?;
        if self.installed(version)? {
            return Ok(version.to_owned());
        }
        self.install_release(Some(version)).await
    }

    /// Resolve a channel and install its concrete build without switching the selection.
    pub async fn install_channel(&self, channel: Channel) -> Result<String> {
        self.install_release(channel.tag()).await
    }

    async fn install_release(&self, tag: Option<&str>) -> Result<String> {
        let client = channel::client()?;
        let package = channel::resolve(&client, tag).await?;
        let version = &package.build;
        if self.installed(version)? {
            return Ok(package.build);
        }

        let staged = download::stage(&client, &package, &self.install_dir).await?;
        let _lock = self.home.lock()?;
        // Another writer may have installed the same build while we downloaded.
        if !self.installed(version)? {
            let target = self.install_dir.join(version);
            if target.try_exists()? {
                std::fs::remove_dir(&target).map_err(|e| {
                    MihomoError::version(format!(
                        "Inspect incomplete installation '{}': {e}",
                        target.display()
                    ))
                })?;
            }
            std::fs::rename(staged.path(), target)?;
        }
        Ok(package.build)
    }

    /// Install the latest stable build and select it for the next launch.
    pub async fn update(&self) -> Result<String> {
        let version = self.install_channel(Channel::Stable).await?;
        self.select(&version).await.map_err(|e| {
            MihomoError::version(format!(
                "{version} is installed but could not be selected: {e}"
            ))
        })?;
        Ok(version)
    }

    fn installed(&self, version: &str) -> Result<bool> {
        let path = self.install_dir.join(version).join(BINARY);
        let metadata = match path.metadata() {
            Ok(data) => data,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o111 == 0 {
                return Ok(false);
            }
        }
        Ok(metadata.is_file() && metadata.len() > 0)
    }

    /// List complete installations, with semantic versions first in descending order.
    pub async fn list_installed(&self) -> Result<Vec<VersionInfo>> {
        if !self.install_dir.try_exists()? {
            return Ok(vec![]);
        }

        let mut versions = vec![];
        let default_version = self.home.settings()?.default.version;

        let mut entries = fs::read_dir(&self.install_dir).await?;
        while let Some(entry) = entries.next_entry().await? {
            let version = entry.file_name().to_string_lossy().into_owned();
            if !version.starts_with('.')
                && validate_version_name(&version).is_ok()
                && entry.file_type().await?.is_dir()
                && self.installed(&version)?
            {
                let selected = match &default_version {
                    Some(selected) if selected.eq_ignore_ascii_case(&version) => {
                        same_path(&self.install_dir.join(selected), &entry.path())?
                    }
                    _ => false,
                };
                versions.push(VersionInfo {
                    version,
                    path: entry.path(),
                    selected,
                });
            }
        }

        versions.sort_by(|a, b| {
            match (
                Self::parse_semver(&a.version),
                Self::parse_semver(&b.version),
            ) {
                (Some(av), Some(bv)) => bv.cmp(&av),
                (Some(_), None) => CmpOrdering::Less,
                (None, Some(_)) => CmpOrdering::Greater,
                (None, None) => b.version.cmp(&a.version),
            }
        });
        Ok(versions)
    }

    fn parse_semver(raw: &str) -> Option<Version> {
        Version::parse(raw.trim_start_matches('v')).ok()
    }

    /// Select an installed build without restarting the current service.
    pub async fn select(&self, version: &str) -> Result<()> {
        self.home.update(|settings| {
            self.binary_path(version)?;
            settings.default.version = Some(version.to_owned());
            Ok(())
        })
    }

    /// Next launch selection, independent of any running version.
    /// A fresh Home has no selected kernel. Use [`Self::selected_binary`] to
    /// require a selection backed by an executable.
    pub async fn selected(&self) -> Result<Option<String>> {
        let selected = self.home.settings()?.default.version;
        if let Some(version) = &selected {
            validate_version_name(version)?;
        }
        Ok(selected)
    }

    /// Resolve a specific installed build without consulting the next selection.
    pub fn binary_path(&self, version: &str) -> Result<PathBuf> {
        validate_version_name(version)?;
        let path = self.install_dir.join(version).join(BINARY);
        if !self.installed(version)? {
            return Err(MihomoError::NotFound(format!(
                "Binary not found for version {version}"
            )));
        }
        Ok(path)
    }

    /// Executable for the next launch. Returns [`MihomoError::NoKernelSelected`]
    /// when the Home has no version selection.
    pub async fn selected_binary(&self) -> Result<PathBuf> {
        let version = self
            .selected()
            .await?
            .ok_or(MihomoError::NoKernelSelected)?;
        self.binary_path(&version)
    }

    /// Remove a build unless it is selected or still in use by the managed process.
    pub async fn uninstall(&self, version: &str) -> Result<()> {
        validate_version_name(version)?;
        let _lock = self.home.lock()?;
        let dir = self.install_dir.join(version);
        if let Some(selected) = self.home.settings()?.default.version {
            validate_version_name(&selected)?;
            let active = self.install_dir.join(selected);
            if same_path(&dir, &active)? || same_path(&dir.join(BINARY), &active.join(BINARY))? {
                return Err(MihomoError::version(
                    "Cannot uninstall the selected version",
                ));
            }
        }
        if !dir.is_dir() {
            return Err(MihomoError::NotFound(format!(
                "Version {version} is not installed"
            )));
        }
        self.home
            .service()
            .status()
            .await?
            .ensure_unused(&dir.join(BINARY), true)?;
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
