use super::{process, record::StoredRun, RunRecord};
use crate::config::RuntimeConfig;
use crate::{Diagnostic, MihomoClient, MihomoError, Result};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::Duration;
use tempfile::TempPath;
use tokio::io::AsyncWriteExt;
use tokio::sync::oneshot;
use tokio::time::{sleep, timeout};

fn absolute(path: &Path) -> Result<PathBuf> {
    crate::core::validate_local_path(path)?;
    Ok(std::path::absolute(path)?)
}

/// Paths for an application-supplied binary. Checking and starting use the same inputs.
/// Relative paths are resolved when the operation begins.
#[derive(Debug, Clone)]
pub struct KernelLaunch {
    binary: PathBuf,
    config: PathBuf,
    data_dir: Option<PathBuf>,
}

impl RunRecord {
    /// Resolve the inputs used by this run, including a custom resource directory.
    /// For example, call `record.kernel_launch().check_yaml(draft)` before saving.
    /// Use [`super::ServiceManager::restart_if_current`] to preserve the managed version.
    pub fn kernel_launch(&self) -> KernelLaunch {
        KernelLaunch {
            binary: self.binary.clone(),
            config: self.config.clone(),
            data_dir: self.data_dir.clone(),
        }
    }

    pub(super) async fn prepare(&self, saved: Option<&str>) -> Result<Launch> {
        // Stage exactly the bytes compared here, even if an external editor
        // replaces the file during preflight.
        let text = self.read_source().await?;
        if saved.is_some_and(|expected| expected != text) {
            return Err(MihomoError::ProfileChanged);
        }
        self.kernel_launch()
            .prepare_source(self.version.clone(), Some(text))
            .await
    }
}

impl KernelLaunch {
    /// Use the configuration's parent for relative resources by default.
    pub fn new(binary: impl Into<PathBuf>, config: impl Into<PathBuf>) -> Self {
        Self {
            binary: binary.into(),
            config: config.into(),
            data_dir: None,
        }
    }

    /// Set the kernel's `-d` directory independently of the profile or draft location.
    pub fn data_dir(mut self, path: impl Into<PathBuf>) -> Self {
        self.data_dir = Some(path.into());
        self
    }

    /// Check listener declarations and run this binary with `-t`.
    /// The kernel may read or download resources referenced by the profile.
    pub async fn check(&self) -> Result<()> {
        let launch = self.prepare(None).await?;
        launch.check(&launch.config).await
    }

    /// Check an editor buffer with this kernel and data directory (`mihomo -t -f -`).
    /// The source path supplies the default resource directory and need not exist.
    /// The draft travels over stdin. The kernel may load referenced resources.
    pub async fn check_yaml(&self, yaml: &str) -> Result<()> {
        let launch = self.prepare_source(None, Some(yaml.to_owned())).await?;
        launch.check(Path::new("-")).await
    }

    pub(super) async fn prepare(&self, version: Option<String>) -> Result<Launch> {
        self.prepare_source(version, None).await
    }

    async fn prepare_source(
        &self,
        version: Option<String>,
        source: Option<String>,
    ) -> Result<Launch> {
        check_environment()?;
        let binary = absolute(&self.binary)?;
        let config = absolute(&self.config)?;
        let data_dir = match &self.data_dir {
            Some(dir) => absolute(dir)?,
            None => config
                .parent()
                .ok_or_else(|| MihomoError::config("Missing profile directory"))?
                .to_path_buf(),
        };
        let metadata = binary.metadata()?;
        if !metadata.is_file() {
            return Err(MihomoError::Service(format!(
                "Not an executable file: {}",
                binary.display()
            )));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o111 == 0 {
                return Err(MihomoError::Service(format!(
                    "Not executable: {}",
                    binary.display()
                )));
            }
        }
        let text = match source {
            Some(text) => text,
            None => crate::config::read_profile(&config).await?,
        };
        let (text, mut settings) = RuntimeConfig::parse(text, &data_dir).await?;
        settings.listeners.resolve_and_check().await?;
        let client = settings
            .address
            .as_ref()
            .map(|_| settings.client())
            .transpose()?;
        Ok(Launch {
            binary,
            config,
            text,
            data_dir,
            version,
            settings,
            client,
        })
    }
}

/// The process created by this launch. Dropping the handle leaves it running.
/// Only the program that started the child can observe its exit status.
pub struct RunningKernel {
    /// The process identity also returned by [`super::ServiceManager::status`].
    pub record: RunRecord,
    /// Already probed controller, absent when the API is disabled.
    pub client: Option<MihomoClient>,
    pub(super) exit: ExitReceiver,
}

type ExitReceiver = oneshot::Receiver<std::io::Result<ExitStatus>>;

impl RunningKernel {
    /// Wait for this particular child, including when another program stops it.
    pub async fn wait(self) -> Result<ExitStatus> {
        Ok(self
            .exit
            .await
            .map_err(|_| MihomoError::Service("Lost child exit notification".into()))??)
    }
}

pub(super) struct Launch {
    pub binary: PathBuf,
    pub version: Option<String>,
    pub config: PathBuf,
    text: String,
    pub data_dir: PathBuf,
    pub settings: RuntimeConfig,
    pub client: Option<MihomoClient>,
}

pub(super) fn check_environment() -> Result<()> {
    for key in [
        "CLASH_CONFIG_STRING",
        "CLASH_OVERRIDE_EXTERNAL_CONTROLLER",
        "CLASH_OVERRIDE_EXTERNAL_CONTROLLER_TLS",
        "CLASH_OVERRIDE_EXTERNAL_CONTROLLER_UNIX",
        "CLASH_OVERRIDE_EXTERNAL_CONTROLLER_PIPE",
        "CLASH_OVERRIDE_SECRET",
    ] {
        if std::env::var_os(key).is_some_and(|v| !v.is_empty()) {
            return Err(MihomoError::config(format!(
                "Unset {key} before launching a managed service"
            )));
        }
    }
    Ok(())
}

impl Launch {
    pub(super) fn stage(&self, record: &Path) -> Result<TempPath> {
        let dest = record.with_file_name(".runtime").join("profile");
        Ok(crate::core::home::stage_file(&dest, self.text.as_bytes())?.into_temp_path())
    }

    fn command(&self, profile: &Path) -> Command {
        let mut command = Command::new(&self.binary);
        command
            // An external controller's credentials belong to the client only.
            .env_remove("MIHOMO_SECRET")
            .env_remove("MIHOMO_CONTROLLER")
            .arg("-d")
            .arg(&self.data_dir)
            .arg("-f")
            .arg(profile)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    pub(super) async fn check(&self, profile: &Path) -> Result<()> {
        let mut command = tokio::process::Command::from(self.command(profile));
        if profile == Path::new("-") {
            command.stdin(Stdio::piped());
        }
        let mut child = command
            .arg("-t")
            .kill_on_drop(true)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let stdin = child.stdin.take();
        // Drain diagnostics while writing large drafts. Closing stdin signals EOF.
        let input = async {
            if let Some(mut pipe) = stdin {
                pipe.write_all(self.text.as_bytes()).await?;
            }
            std::io::Result::Ok(())
        };
        let (sent, output) = timeout(Duration::from_secs(30), async {
            futures_util::join!(input, child.wait_with_output())
        })
        .await
        .map_err(|_| MihomoError::Timeout("Kernel configuration check"))?;
        let output = output?;
        if !output.status.success() {
            let details = [output.stdout, output.stderr].concat();
            return Err(MihomoError::ProfileRejected(Diagnostic::new(
                String::from_utf8_lossy(&details).trim().to_owned(),
            )));
        }
        sent?;
        Ok(())
    }

    // No await between spawning and either publishing the identity or reaping the child.
    pub fn spawn(&self, path: &Path, mut profile: TempPath) -> Result<(StoredRun, ExitReceiver)> {
        let mut child = self.command(&profile).spawn()?;
        let pid = child.id();
        let publish = || -> Result<StoredRun> {
            let start_time = process::start_time(pid)?
                .ok_or_else(|| MihomoError::Service("Kernel exited before registration".into()))?;
            let record = StoredRun::new(
                RunRecord {
                    pid,
                    start_time,
                    binary: self.binary.clone(),
                    version: self.version.clone(),
                    config: self.config.clone(),
                    data_dir: Some(self.data_dir.clone()),
                    controller: self.settings.address.clone(),
                },
                self.settings.listeners.clone(),
                &profile,
            )?;
            record.save(path)?;
            Ok(record)
        };
        match publish() {
            Ok(record) => {
                // The run record owns the snapshot until stop or stale cleanup.
                profile.disable_cleanup(true);
                // A long-running SDK host must reap its own children. A CLI can exit immediately.
                let (sender, exit) = oneshot::channel();
                std::thread::spawn(move || {
                    let _ = sender.send(child.wait());
                });
                Ok((record, exit))
            }
            Err(error) => {
                let _ = child.kill();
                child.wait()?;
                Err(error)
            }
        }
    }

    pub async fn ready(&self, record: &StoredRun) -> Result<()> {
        let Some(client) = &self.client else {
            sleep(Duration::from_millis(300)).await;
            return Ok(());
        };
        let poll = async {
            loop {
                if !record.identity().matches()? {
                    return Err(MihomoError::Service("Kernel exited during startup".into()));
                }
                match client.get_version().await {
                    Ok(version) => {
                        if let Some(build) = &record.run.version {
                            if (build.starts_with('v') || build.starts_with("alpha-"))
                                && version.version != *build
                            {
                                return Err(MihomoError::Service(format!(
                                    "Expected kernel {build}, controller reported {}",
                                    version.version
                                )));
                            }
                        }
                        return Ok(());
                    }
                    Err(MihomoError::Request { source, .. }) if listener_pending(&source) => {
                        sleep(Duration::from_millis(120)).await;
                    }
                    Err(e) => return Err(e),
                }
            }
        };
        timeout(Duration::from_secs(6), poll)
            .await
            .map_err(|_| MihomoError::Timeout("Controller startup"))?
    }
}

// Only the local listener may still be starting. A bad certificate or a
// permission failure should reach the caller immediately.
fn listener_pending(source: &reqwest::Error) -> bool {
    crate::core::error::connect_error(source).is_some_and(|err| {
        matches!(
            err.kind(),
            ErrorKind::ConnectionRefused
                | ErrorKind::NotFound
                | ErrorKind::ConnectionReset
                | ErrorKind::WouldBlock
        )
    })
}
