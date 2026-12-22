use crate::{ConfigManager, MihomoError, Result, VersionManager};
use serde::Deserialize;
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use toml_edit::{DocumentMut, Item, Value};

/// Paths for one managed installation. Selections are re-read on each operation.
#[derive(Debug, Clone)]
pub struct MihomoHome {
    root: PathBuf,
    pub(crate) configs_override: Option<PathBuf>,
}

impl MihomoHome {
    /// Share the CLI's Home and honor `MIHOMO_CONFIGS_DIR`.
    ///
    /// `MIHOMO_HOME` is a literal path, as in [`Self::at`].
    /// Otherwise use `~/.config/mihound` for new installs
    /// and reuse an existing `~/.config/mihomo-rs` until the new path exists.
    /// A broken default Home symlink is an error. No files are moved.
    /// Whitespace around `MIHOMO_CONFIGS_DIR` is trimmed as in `mihomo-rs`.
    pub fn from_env() -> Result<Self> {
        let dir = match std::env::var_os("MIHOMO_HOME") {
            Some(dir) => PathBuf::from(dir),
            None => default_home()?,
        };
        let mut home = Self::at(dir)?;
        // Match config.toml and the path normalization used by mihomo-rs.
        home.configs_override =
            std::env::var_os("MIHOMO_CONFIGS_DIR").map(|value| match value.to_str() {
                Some(dir) => PathBuf::from(dir.trim()),
                None => PathBuf::from(value),
            });
        Ok(home)
    }

    /// Use an isolated home, ignoring both MIHOMO path variables.
    /// Relative paths are resolved against the current working directory.
    /// A leading `~` is a literal directory name.
    pub fn at(dir: impl AsRef<Path>) -> Result<Self> {
        let dir = dir.as_ref();
        super::validate_local_path(dir)?;
        if dir.as_os_str().is_empty() {
            return Err(MihomoError::config("Home directory cannot be empty"));
        }
        Ok(Self {
            root: std::path::absolute(dir)?,
            configs_override: None,
        })
    }

    /// Absolute path of this Home, independent of the current working directory.
    pub fn path(&self) -> &Path {
        &self.root
    }

    /// Access profiles and choose which one to use on the next start.
    pub fn profiles(&self) -> ConfigManager {
        ConfigManager::for_home(self.clone())
    }

    /// Inspect, install and select local kernel versions.
    pub fn versions(&self) -> VersionManager {
        VersionManager::for_home(self.clone())
    }

    pub(crate) fn resolve_configs_dir(&self, path: &Path) -> Result<PathBuf> {
        super::validate_local_path(path)?;
        if path.as_os_str().is_empty() {
            return Err(MihomoError::config("Profile directory cannot be empty"));
        }
        match path.strip_prefix("~") {
            Ok(suffix) => Ok(user_home()?.join(suffix)),
            Err(_) => Ok(self.root.join(path)),
        }
    }

    /// Writers keep this file open until the entire change is visible.
    pub(crate) fn lock(&self) -> Result<File> {
        create_private_dir(&self.root)?;
        let file = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.root.join(".lock"))?;
        file.try_lock().map_err(|e| match e {
            fs::TryLockError::WouldBlock => MihomoError::Service(format!(
                "Another operation is modifying {}",
                self.root.display()
            )),
            fs::TryLockError::Error(err) => err.into(),
        })?;
        Ok(file)
    }

    fn settings_file(&self) -> Result<(PathBuf, DocumentMut)> {
        let path = resolve_link(self.root.join("config.toml"))?;
        let document = match fs::read_to_string(&path) {
            Ok(s) => s.parse::<DocumentMut>().map_err(|e| {
                MihomoError::config(format!("Invalid config.toml: {}", e.message()))
            })?,
            Err(e) if e.kind() == ErrorKind::NotFound => DocumentMut::new(),
            Err(e) => return Err(e.into()),
        };
        Ok((path, document))
    }

    pub(crate) fn settings(&self) -> Result<Settings> {
        let (_, document) = self.settings_file()?;
        Settings::read(document)
    }

    pub(crate) fn update<T>(&self, change: impl FnOnce(&mut Settings) -> Result<T>) -> Result<T> {
        let _lock = self.lock()?;
        let (path, mut document) = self.settings_file()?;
        let mut settings = Settings::read(document.clone())?;
        let result = change(&mut settings)?;
        settings.apply(&mut document);
        atomic_write(&path, document.to_string().as_bytes())?;
        Ok(result)
    }
}

fn default_home() -> Result<PathBuf> {
    let config = user_home()?.join(".config");
    let current = config.join("mihound");
    let legacy = config.join("mihomo-rs");
    for dir in [&current, &legacy] {
        if dir.try_exists()? {
            return Ok(dir.clone());
        }
        // An unavailable linked Home must never redirect writes to the other one.
        if dir.is_symlink() {
            return Err(MihomoError::config(format!(
                "Home link '{}' has no target. Restore it or set MIHOMO_HOME",
                dir.display()
            )));
        }
    }
    Ok(current)
}

fn user_home() -> Result<PathBuf> {
    std::env::home_dir()
        .filter(|home| !home.as_os_str().is_empty())
        .ok_or_else(|| MihomoError::config("Cannot resolve user home"))
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    pub default: Selection,
    pub paths: Paths,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct Selection {
    pub version: Option<String>,
    pub profile: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct Paths {
    pub configs_dir: Option<String>,
}

impl Settings {
    fn read(document: DocumentMut) -> Result<Self> {
        // Serde can also fill a struct positionally from an array. Only named
        // tables are valid here, including TOML's inline and dotted forms.
        for name in ["default", "paths"] {
            if document
                .get(name)
                .is_some_and(|section| !section.is_table_like())
            {
                return Err(MihomoError::config(format!(
                    "Expected a [{name}] table in config.toml"
                )));
            }
        }
        toml_edit::de::from_document(document).map_err(|_| {
            MihomoError::config(
                "Invalid config.toml: default.profile, default.version and paths.configs_dir must be strings",
            )
        })
    }

    // Only touch the keys this SDK owns. Preserve comments, inline tables and
    // the user's spelling of every value that did not change.
    fn apply(self, document: &mut DocumentMut) {
        for (section, key, value) in [
            ("default", "profile", self.default.profile),
            ("default", "version", self.default.version),
            ("paths", "configs_dir", self.paths.configs_dir),
        ] {
            let current = document
                .get(section)
                .and_then(|table| table.get(key))
                .and_then(Item::as_str);
            if current == value.as_deref() {
                continue;
            }
            if let Some(text) = value {
                let table = document
                    .entry(section)
                    .or_insert_with(|| Item::Table(toml_edit::Table::new()));
                let slot = &mut table[key];
                let mut new = Value::from(text);
                if let Some(old) = slot.as_value() {
                    *new.decor_mut() = old.decor().clone();
                }
                *slot = Item::Value(new);
            } else if let Some(table) = document[section].as_table_like_mut() {
                table.remove(key);
            }
        }
    }
}

/// Protect new directories containing profiles, executables and unauthenticated
/// IPC sockets. Existing directories retain their owner's permissions.
pub(crate) fn create_private_dir(path: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(path)
}

/// Follow a user-managed configuration link before staging a replacement.
/// A dangling link represents a missing target, not an uninitialized file.
pub(crate) fn resolve_link(path: PathBuf) -> Result<PathBuf> {
    if !path.is_symlink() {
        return Ok(path);
    }
    path.canonicalize().map_err(|error| {
        MihomoError::config(format!("Cannot resolve link '{}': {error}", path.display()))
    })
}

/// Also recognize a selected or running file through a symlink or case alias.
pub(crate) fn same_path(a: &Path, b: &Path) -> Result<bool> {
    Ok(a == b || (a.try_exists()? && b.try_exists()? && a.canonicalize()? == b.canonicalize()?))
}

/// Stage in the destination directory so readers see either full revision.
pub(crate) fn stage_file(path: &Path, bytes: &[u8]) -> Result<tempfile::NamedTempFile> {
    let parent = path
        .parent()
        .ok_or_else(|| MihomoError::config("Missing parent directory"))?;
    create_private_dir(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    Ok(tmp)
}

pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    stage_file(path, bytes)?
        .persist(path)
        .map_err(|e| e.error)?;
    Ok(())
}
