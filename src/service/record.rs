use super::process::PidRecord;
use crate::config::Listeners;
use crate::core::home::atomic_write;
use crate::{MihomoError, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// A launch record never contains a controller secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RunRecord {
    /// Operating-system process identifier at launch.
    pub pid: u32,
    /// Process start time in Unix seconds as observed at launch.
    pub start_time: u64,
    /// Absolute path of the started executable.
    pub binary: PathBuf,
    /// Absolute path of the editable source. Reloads use this file, not the next selection.
    pub config: PathBuf,
    /// Kernel data directory for relative resources. Absent on older records.
    pub data_dir: Option<PathBuf>,
    /// Selected build identifier, absent for explicit executable paths.
    pub version: Option<String>,
    /// Resolved controller endpoint, absent when the profile disables the API.
    pub controller: Option<String>,
}

impl RunRecord {
    /// Read the editable source, including any secrets. This may differ from
    /// both the active snapshot and the profile selected for the next start.
    /// Keep this exact text for [`super::ServiceManager::save_source_if_current`].
    pub async fn read_source(&self) -> Result<String> {
        crate::config::read_profile(&self.config).await
    }
}

/// Read-only process state. Use diagnostics to check API readiness separately.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ServiceStatus {
    /// No managed process record exists.
    Stopped,
    /// The recorded process exited or its PID now belongs to another process.
    Stale {
        /// PID from the expired process record.
        pid: u32,
    },
    /// A verified legacy process whose launch profile is unknown.
    Legacy {
        /// PID verified against the legacy file.
        pid: u32,
        /// Recorded start time in Unix seconds.
        start_time: u64,
    },
    /// A verified process with its original launch settings.
    Running(RunRecord),
}

#[derive(PartialEq, Eq)]
pub(super) enum Record {
    Current(Box<StoredRun>),
    Legacy(PidRecord),
}

// Private recovery details stay out of the public status and CLI JSON.
#[derive(PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct StoredRun {
    #[serde(flatten)]
    pub run: RunRecord,
    // Basename only. Pre-snapshot launches read the source directly.
    runtime_file: Option<String>,
    #[cfg(target_os = "linux")]
    linux_start: Option<String>,
    // None identifies old records whose proxy listeners are unknown.
    pub listeners: Option<Listeners>,
    #[cfg(unix)]
    socket_id: Option<String>,
}

impl StoredRun {
    fn load(path: &Path) -> Result<Self> {
        // TOML type errors can include the rejected value in status and doctor reports.
        let record: Self = toml_edit::de::from_str(&fs::read_to_string(path)?).map_err(|_| {
            MihomoError::Service("Invalid run.toml. Check the kernel launch record".into())
        })?;
        let run = &record.run;
        if let Some(version) = &run.version {
            crate::core::validate_version_name(version)
                .map_err(|_| MihomoError::Service("Invalid kernel version in run.toml".into()))?;
        }
        if let Some(address) = &run.controller {
            // A managed TCP controller is stored as an origin, without credentials or query.
            let tcp = url::Url::parse(address).is_ok_and(|url| {
                matches!(url.scheme(), "http" | "https")
                    && url.origin().ascii_serialization() == *address
            });
            if !tcp && !Path::new(address).is_absolute() {
                return Err(MihomoError::Service(
                    "Invalid controller in run.toml".into(),
                ));
            }
        }
        if run.start_time == 0
            || record
                .runtime_file
                .as_deref()
                .is_some_and(|name| Path::new(name).file_name() != Some(name.as_ref()))
            || !run.binary.is_absolute()
            || !run.config.is_absolute()
            || run.data_dir.as_ref().is_some_and(|dir| !dir.is_absolute())
        {
            return Err(MihomoError::Service(
                "Invalid launch paths or start time in run.toml".into(),
            ));
        }
        Ok(record)
    }

    pub(super) fn new(run: RunRecord, listeners: Listeners, runtime: &Path) -> Result<Self> {
        Ok(Self {
            #[cfg(target_os = "linux")]
            linux_start: Some(super::process::linux_start(run.pid)?),
            run,
            runtime_file: runtime
                .file_name()
                .map(|s| s.to_string_lossy().into_owned()),
            listeners: Some(listeners),
            #[cfg(unix)]
            socket_id: None,
        })
    }

    pub(super) fn snapshot(&self, record: &Path) -> Option<PathBuf> {
        self.runtime_file
            .as_ref()
            .map(|name| record.with_file_name(".runtime").join(name))
    }

    pub(super) fn identity(&self) -> PidRecord {
        PidRecord {
            pid: self.run.pid,
            start_time: Some(self.run.start_time),
            #[cfg(target_os = "linux")]
            linux_start: self.linux_start.clone(),
        }
    }

    pub(super) fn active_controller(&self) -> Option<&str> {
        #[cfg(unix)]
        if let (Some(path), Some(id)) = (self.socket(), &self.socket_id) {
            if socket_id(path).as_ref() != Some(id) {
                return None;
            }
        }
        self.run.controller.as_deref()
    }

    pub(super) fn save(&self, path: &Path) -> Result<()> {
        let contents =
            toml_edit::ser::to_string(self).map_err(|e| MihomoError::Service(e.to_string()))?;
        atomic_write(path, contents.as_bytes())
    }
}

impl Record {
    pub(super) fn read(path: &Path) -> Result<Option<Self>> {
        let legacy = path.with_file_name("mihomo.pid");
        // A dangling link still occupies the record path. Reading it should
        // report the missing target instead of starting a second process.
        let present =
            |file: &Path| -> std::io::Result<bool> { Ok(file.try_exists()? || file.is_symlink()) };
        match (present(path)?, present(&legacy)?) {
            (false, false) => Ok(None),
            (true, true) => Err(MihomoError::Service(
                "Conflicting run.toml and mihomo.pid records. Verify both processes manually"
                    .into(),
            )),
            (false, true) => Ok(Some(Self::Legacy(fs::read_to_string(legacy)?.parse()?))),
            (true, false) => Ok(Some(Self::Current(Box::new(StoredRun::load(path)?)))),
        }
    }

    pub(super) fn identity(&self) -> PidRecord {
        match self {
            Self::Legacy(pid) => pid.clone(),
            Self::Current(record) => record.identity(),
        }
    }

    pub(super) fn status(self) -> Result<ServiceStatus> {
        let identity = self.identity();
        if !identity.matches()? {
            return Ok(ServiceStatus::Stale { pid: identity.pid });
        }
        match self {
            Self::Current(record) => Ok(ServiceStatus::Running(record.run)),
            Self::Legacy(PidRecord {
                pid,
                start_time: Some(start_time),
                ..
            }) => Ok(ServiceStatus::Legacy { pid, start_time }),
            Self::Legacy(_) => unreachable!("a live unverified PID cannot match"),
        }
    }

    // Older records have no file identity. Only take a fresh snapshot when
    // stopping a live kernel, never when recovering from a crash.
    #[cfg(unix)]
    pub(super) fn socket_for_stop(&self) -> Option<(&Path, String)> {
        let Self::Current(record) = self else {
            return None;
        };
        let path = record.socket()?;
        let id = record.socket_id.clone().or_else(|| socket_id(path))?;
        Some((path, id))
    }

    pub(super) async fn remove_stale(&self, path: &Path) -> Result<()> {
        #[cfg(unix)]
        if let Self::Current(record) = self {
            if let (Some(socket), Some(id)) = (record.socket(), &record.socket_id) {
                remove_idle_socket(socket, id).await?;
            }
        }
        self.remove(path)
    }

    pub(super) fn remove(&self, path: &Path) -> Result<()> {
        if Record::read(path)?.as_ref() != Some(self) {
            return Err(MihomoError::Service(
                "Service record changed during the operation".into(),
            ));
        }
        match self {
            Self::Current(run) => {
                if let Some(profile) = run.snapshot(path) {
                    match fs::remove_file(profile) {
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                        result => result?,
                    }
                }
                fs::remove_file(path)?;
            }
            Self::Legacy(_) => fs::remove_file(path.with_file_name("mihomo.pid"))?,
        }
        Ok(())
    }
}

#[cfg(unix)]
impl StoredRun {
    fn socket(&self) -> Option<&Path> {
        let path = Path::new(self.run.controller.as_deref()?);
        path.is_absolute().then_some(path)
    }

    pub(super) fn save_socket(mut self, path: &Path) -> Result<Self> {
        if let Some(id) = self.socket().and_then(socket_id) {
            self.socket_id = Some(id);
            self.save(path)?;
        }
        Ok(self)
    }
}

#[cfg(unix)]
fn socket_id(path: &Path) -> Option<String> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    let meta = path.symlink_metadata().ok()?;
    // The directory entry's mtime survives chmod. Unlike birth time, it is
    // available consistently to both glibc SDK hosts and static musl CLIs.
    meta.file_type().is_socket().then(|| {
        format!(
            "{}:{}:{}:{}",
            meta.dev(),
            meta.ino(),
            meta.mtime(),
            meta.mtime_nsec()
        )
    })
}

#[cfg(unix)]
pub(super) async fn remove_idle_socket(path: &Path, id: &str) -> Result<()> {
    use std::io::ErrorKind;
    use std::time::Duration;
    use tokio::{net::UnixStream, time::timeout};

    if socket_id(path).as_deref() != Some(id) {
        return Ok(());
    }
    if let Ok(Err(error)) = timeout(Duration::from_secs(1), UnixStream::connect(path)).await {
        if error.kind() == ErrorKind::ConnectionRefused && socket_id(path).as_deref() == Some(id) {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}
