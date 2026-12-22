use super::launch::Launch;
use super::record::{Record, StoredRun};
use super::{KernelLaunch, RunRecord, RunningKernel, ServiceStatus};
use crate::config::RuntimeConfig;
use crate::core::home::{atomic_write, resolve_link, same_path};
use crate::{MihomoClient, MihomoError, MihomoHome, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::time::{sleep, timeout};

const PROCESS_POLL: Duration = Duration::from_millis(100);

/// Manage one process per home. Reading status and stopping never load the selected profile.
pub struct ServiceManager {
    home: MihomoHome,
    record: PathBuf,
}

/// One observation of the running process and its controller.
/// Use [`ServiceManager::client_for`] to recheck the target after a confirmation.
pub struct ManagedClient {
    /// Identity at the time of resolution.
    pub record: RunRecord,
    /// Controller for this observation. Reconnect after replacing the process.
    pub client: MihomoClient,
}

impl MihomoHome {
    /// Control the single managed process associated with this Home.
    pub fn service(&self) -> ServiceManager {
        ServiceManager {
            home: self.clone(),
            record: self.path().join("run.toml"),
        }
    }

    /// Resolve only the verified running service, independently of the next selection.
    pub async fn client(&self) -> Result<MihomoClient> {
        self.service().client().await
    }
}

impl ServiceManager {
    /// Read the record and verify the process. Missing, stale and legacy records are distinct.
    /// An unreadable or ambiguous identity returns an error without changing the record.
    pub async fn status(&self) -> Result<ServiceStatus> {
        match Record::read(&self.record)? {
            None => Ok(ServiceStatus::Stopped),
            Some(record) => record.status(),
        }
    }

    /// Connect to the verified running service using its launch profile.
    pub async fn client(&self) -> Result<MihomoClient> {
        Ok(self.attach().await?.client)
    }

    /// Resolve the running controller and process identity together.
    /// Returns [`MihomoError::LegacyService`] for a process started by `mihomo-rs`.
    /// Never infer its controller or credentials from the next launch selection.
    pub async fn attach(&self) -> Result<ManagedClient> {
        let active = self.running(None)?;
        let client = self.runtime(&active).await?.client()?;
        Ok(ManagedClient {
            client,
            record: active.run,
        })
    }

    /// Recheck a prior observation before acting on it. The check and a later
    /// controller write cannot be atomic across processes.
    pub async fn client_for(&self, expected: &RunRecord) -> Result<MihomoClient> {
        let active = self.running(Some(expected))?;
        self.runtime(&active).await?.client()
    }

    fn running(&self, expected: Option<&RunRecord>) -> Result<StoredRun> {
        match Record::read(&self.record)? {
            Some(Record::Current(active))
                if active.identity().matches()?
                    && expected.is_none_or(|record| record == &active.run) =>
            {
                if active.active_controller() != active.run.controller.as_deref() {
                    return Err(MihomoError::Service(
                        "Managed controller socket changed since startup".into(),
                    ));
                }
                Ok(*active)
            }
            _ if expected.is_some() => Err(MihomoError::ServiceChanged),
            Some(Record::Legacy(record)) if record.matches()? => {
                Err(MihomoError::LegacyService { pid: record.pid })
            }
            _ => Err(MihomoError::NotRunning),
        }
    }

    async fn runtime(&self, active: &StoredRun) -> Result<RuntimeConfig> {
        let record = &active.run;
        let path = active.snapshot(&self.record);
        let profile = path.as_deref().unwrap_or(&record.config);
        let settings = RuntimeConfig::load(profile, record.data_dir.as_deref()).await?;
        if settings.address != record.controller {
            return Err(MihomoError::RestartRequired);
        }
        Ok(settings)
    }

    /// Save edits to the observed run's source without applying them. Pass the
    /// original text from [`RunRecord::read_source`] including line endings.
    /// The Home lock serializes SDK writers. External editors do not take that lock.
    ///
    /// This checks YAML structure. Use [`KernelLaunch::check_yaml`] for kernel
    /// validation and [`Self::reload_saved`] to apply the same saved text.
    /// Keep the user's draft on [`MihomoError::ProfileChanged`] or
    /// [`MihomoError::ServiceChanged`] and refresh before deciding how to merge.
    pub async fn save_source_if_current(
        &self,
        expected: &RunRecord,
        original: &str,
        draft: &str,
    ) -> Result<()> {
        crate::config::validate_owned(draft.to_owned()).await?;
        let _lock = self.home.lock()?;
        let active = self.running(Some(expected))?;
        let path = resolve_link(active.run.config)?;
        if crate::config::read_profile(&path).await? != original {
            return Err(MihomoError::ProfileChanged);
        }
        atomic_write(&path, draft.as_bytes())
    }

    /// Preflight the running service's editable source and reload it in place.
    /// Changes to credentials or tracked listeners require an explicit restart.
    /// No configuration contents are sent over the controller connection.
    pub async fn reload(&self) -> Result<()> {
        self.reload_source(None, None).await
    }

    /// Reload the latest source of an observed run, or return [`MihomoError::ServiceChanged`]
    /// if another window stopped or replaced it. Use [`Self::reload_saved`] to
    /// require a particular file revision as well.
    pub async fn reload_if_current(&self, expected: &RunRecord) -> Result<()> {
        self.reload_source(Some(expected), None).await
    }

    /// Reload only the exact text confirmed in an editor, including line endings.
    /// Pass the draft saved by [`Self::save_source_if_current`]. A different source
    /// returns [`MihomoError::ProfileChanged`] without changing the running service.
    /// On [`MihomoError::RestartRequired`], confirm before calling [`Self::restart_saved`].
    pub async fn reload_saved(&self, expected: &RunRecord, saved: &str) -> Result<()> {
        self.reload_source(Some(expected), Some(saved)).await
    }

    async fn reload_source(&self, expected: Option<&RunRecord>, saved: Option<&str>) -> Result<()> {
        let _lock = self.home.lock()?;
        let active = self.running(expected)?;
        let snapshot = active
            .snapshot(&self.record)
            .ok_or(MihomoError::RestartRequired)?;
        let run = &active.run;
        let dir = run.data_dir.as_ref().ok_or(MihomoError::RestartRequired)?;
        let previous = crate::config::read_profile(&snapshot).await?;
        let (previous, mut current) = RuntimeConfig::parse(previous, dir).await?;
        current.listeners.resolve_and_check().await?;
        let next = run.prepare(saved).await?;
        if next.settings != current || current.address != run.controller {
            return Err(MihomoError::RestartRequired);
        }

        let client = current.client()?;
        let candidate = next.stage(&self.record)?;
        next.check(&candidate).await?;
        self.running(Some(run))?;
        candidate.persist(&snapshot).map_err(|err| err.error)?;
        if let Err(err) = client.reload_config(crate::ReloadSource::Original).await {
            // A rejected candidate must not replace the last known good file.
            atomic_write(&snapshot, previous.as_bytes())?;
            return Err(err);
        }
        Ok(())
    }

    pub(crate) async fn clear_stale_locked(&self) -> Result<bool> {
        if let Some(record) = Record::read(&self.record)? {
            if !record.identity().matches()? {
                record.remove_stale(&self.record).await?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Start the selected kernel and wait for its controller if enabled.
    /// A [`MihomoError::NotReady`] result leaves a tracked process that can be stopped.
    pub async fn start(&self) -> Result<RunningKernel> {
        self.launch(None, false).await
    }

    /// Start an application-provided kernel without changing the Home's selections.
    pub async fn start_with(&self, kernel: &KernelLaunch) -> Result<RunningKernel> {
        self.launch(Some(kernel), false).await
    }

    /// Preflight the next selection before interrupting an existing service.
    pub async fn restart(&self) -> Result<RunningKernel> {
        self.launch(None, true).await
    }

    /// Replace the service with an explicit kernel, leaving selections unchanged.
    pub async fn restart_with(&self, kernel: &KernelLaunch) -> Result<RunningKernel> {
        self.launch(Some(kernel), true).await
    }

    /// Restart only the observed process, using its binary, editable source and
    /// resource directory. Unlike [`Self::restart`], this ignores next-launch
    /// selections and never starts a stopped service.
    pub async fn restart_if_current(&self, expected: &RunRecord) -> Result<RunningKernel> {
        self.restart_observed(expected, None).await
    }

    /// Restart the observed run from the exact text confirmed in an editor.
    /// A different source returns [`MihomoError::ProfileChanged`] before stopping
    /// the process. The next launch selection is unchanged.
    pub async fn restart_saved(&self, expected: &RunRecord, saved: &str) -> Result<RunningKernel> {
        self.restart_observed(expected, Some(saved)).await
    }

    async fn restart_observed(
        &self,
        expected: &RunRecord,
        saved: Option<&str>,
    ) -> Result<RunningKernel> {
        let _lock = self.home.lock()?;
        let active = self.running(Some(expected))?;
        let launch = active.run.prepare(saved).await?;
        self.apply(launch, Some(Record::Current(Box::new(active))))
            .await
    }

    async fn prepare(&self, kernel: Option<&KernelLaunch>) -> Result<Launch> {
        if let Some(kernel) = kernel {
            return kernel.prepare(None).await;
        }
        let settings = self.home.settings()?;
        let version = settings
            .default
            .version
            .as_deref()
            .ok_or(MihomoError::NoKernelSelected)?;
        let binary = self.home.versions().binary_path(version)?;
        let config = self.home.profiles().ensure_default_locked(&settings)?;
        KernelLaunch::new(binary, config)
            .prepare(settings.default.version)
            .await
    }

    async fn launch(&self, kernel: Option<&KernelLaunch>, restart: bool) -> Result<RunningKernel> {
        let _lock = self.home.lock()?;
        let current = match Record::read(&self.record)? {
            Some(record) if !record.identity().matches()? => {
                record.remove_stale(&self.record).await?;
                None
            }
            Some(_) if !restart => return Err(MihomoError::AlreadyRunning),
            other => other,
        };
        let launch = self.prepare(kernel).await?;
        self.apply(launch, current).await
    }

    // The caller holds the Home lock across preflight and handoff.
    async fn apply(&self, launch: Launch, current: Option<Record>) -> Result<RunningKernel> {
        let profile = launch.stage(&self.record)?;
        if let Some(old) = &current {
            if let Record::Current(active) = old {
                if let Some(listeners) = &active.listeners {
                    launch
                        .settings
                        .check_available(listeners, active.active_controller())?;
                }
            }
            // Full validation can download resources. It is required before
            // interrupting an existing process, optional on a fresh start.
            launch.check(&profile).await?;
            self.stop_record(old).await?;
        }
        self.start_prepared(launch, profile, current.is_some())
            .await
            .map_err(|error| {
                let previous = match current {
                    None => return error,
                    Some(Record::Current(old)) => {
                        format!(
                            "'{}' and '{}'",
                            old.run.binary.display(),
                            old.run.config.display()
                        )
                    }
                    Some(Record::Legacy(_)) => "the previous legacy version and profile".into(),
                };
                MihomoError::Restart {
                    previous,
                    source: Box::new(error),
                }
            })
    }

    async fn start_prepared(
        &self,
        launch: Launch,
        profile: tempfile::TempPath,
        replacing: bool,
    ) -> Result<RunningKernel> {
        // A PID can disappear just before the OS releases its last socket.
        // Recheck the binds once after a handoff, never replay a spawn.
        let check = || launch.settings.check_available(&Default::default(), None);
        match check() {
            Err(MihomoError::Io(err))
                if replacing && err.kind() == std::io::ErrorKind::AddrInUse =>
            {
                sleep(PROCESS_POLL).await;
                check()?;
            }
            result => result?,
        }
        let (record, exit) = launch.spawn(&self.record, profile)?;
        let ready = launch.ready(&record).await;
        if !record.identity().matches()? {
            Record::Current(Box::new(record)).remove(&self.record)?;
            return Err(MihomoError::Service(
                "Kernel exited during startup. Check the profile with mihomo -t".into(),
            ));
        }
        ready.map_err(|source| MihomoError::NotReady {
            pid: record.run.pid,
            source: Box::new(source),
        })?;
        #[cfg(unix)]
        let record = record.save_socket(&self.record)?;
        Ok(RunningKernel {
            record: record.run,
            client: launch.client,
            exit,
        })
    }

    /// Request TERM on Unix. Windows uses process termination.
    pub async fn stop(&self) -> Result<()> {
        let _lock = self.home.lock()?;
        let record = Record::read(&self.record)?.ok_or(MihomoError::NotRunning)?;
        self.stop_record(&record).await
    }

    /// Stop only the observed run, even if another window has since restarted it.
    pub async fn stop_if_current(&self, expected: &RunRecord) -> Result<()> {
        let _lock = self.home.lock()?;
        let current = Record::read(&self.record)?.ok_or(MihomoError::ServiceChanged)?;
        if !matches!(&current, Record::Current(active) if &active.run == expected) {
            return Err(MihomoError::ServiceChanged);
        }
        self.stop_record(&current).await
    }

    async fn stop_record(&self, record: &Record) -> Result<()> {
        let identity = record.identity();
        #[cfg(unix)]
        let socket = record.socket_for_stop();
        identity.terminate()?;
        timeout(Duration::from_secs(5), async {
            while identity.matches()? {
                sleep(PROCESS_POLL).await;
            }
            #[cfg(unix)]
            if let Some((path, id)) = socket {
                super::record::remove_idle_socket(path, &id).await?;
            }
            record.remove(&self.record)
        })
        .await
        .map_err(|_| MihomoError::Timeout("Stopping service. Record retained"))?
    }
}

impl ServiceStatus {
    pub(crate) fn ensure_unused(&self, path: &Path, binary: bool) -> Result<()> {
        match self {
            Self::Legacy { .. } => Err(MihomoError::Service(
                "Stop the legacy process before deleting a profile or version".into(),
            )),
            Self::Running(record) => {
                let used = if binary {
                    &record.binary
                } else {
                    &record.config
                };
                if same_path(used, path)? {
                    return Err(MihomoError::Service(format!(
                        "Running service uses '{}'",
                        path.display()
                    )));
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}
