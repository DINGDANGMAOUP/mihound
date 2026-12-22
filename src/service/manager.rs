use super::process;
use crate::core::{get_home_dir, MihomoError, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceStatus {
    Running(u32),
    Stopped,
    Stale(u32),
}

pub struct ServiceManager {
    binary_path: PathBuf,
    config_path: PathBuf,
    pid_file: PathBuf,
    stop_retries: u32,
    stop_interval: Duration,
}

const DEFAULT_STOP_RETRIES: u32 = 50;
const DEFAULT_STOP_INTERVAL_MS: u64 = 100;

impl ServiceManager {
    pub fn new(binary_path: PathBuf, config_path: PathBuf) -> Result<Self> {
        Ok(Self::with_home(binary_path, config_path, get_home_dir()?))
    }

    pub fn with_home(binary_path: PathBuf, config_path: PathBuf, home: PathBuf) -> Self {
        let pid_file = home.join("mihomo.pid");

        Self {
            binary_path,
            config_path,
            pid_file,
            stop_retries: DEFAULT_STOP_RETRIES,
            stop_interval: Duration::from_millis(DEFAULT_STOP_INTERVAL_MS),
        }
    }

    pub fn with_pid_file(binary_path: PathBuf, config_path: PathBuf, pid_file: PathBuf) -> Self {
        Self {
            binary_path,
            config_path,
            pid_file,
            stop_retries: DEFAULT_STOP_RETRIES,
            stop_interval: Duration::from_millis(DEFAULT_STOP_INTERVAL_MS),
        }
    }

    pub fn with_stop_wait(mut self, retries: u32, interval: Duration) -> Self {
        self.stop_retries = retries.max(1);
        self.stop_interval = interval.max(Duration::from_millis(1));
        self
    }

    pub async fn start(&self) -> Result<()> {
        if self.is_running().await? {
            return Err(MihomoError::Service(
                "Service is already running".to_string(),
            ));
        }

        let pid = process::spawn_daemon(&self.binary_path, &self.config_path).await?;

        tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;

        let start_time = process::start_time(pid)?
            .ok_or_else(|| MihomoError::Service("Service failed to start".into()))?;
        process::write_pid_record(&self.pid_file, pid, Some(start_time)).await?;

        Ok(())
    }

    pub async fn stop(&self) -> Result<()> {
        Self::stop_at(&self.pid_file, self.stop_retries, self.stop_interval).await
    }

    pub async fn stop_current() -> Result<()> {
        Self::stop_at(
            &get_home_dir()?.join("mihomo.pid"),
            DEFAULT_STOP_RETRIES,
            Duration::from_millis(DEFAULT_STOP_INTERVAL_MS),
        )
        .await
    }

    async fn stop_at(path: &Path, retries: u32, interval: Duration) -> Result<()> {
        let record = process::read_pid_record(path).await?;
        record.terminate()?;
        for _ in 0..retries {
            if !record.matches()? {
                if process::read_pid_record(path).await? == record {
                    process::remove_pid_file(path).await?;
                }
                return Ok(());
            }
            tokio::time::sleep(interval).await;
        }
        Err(MihomoError::Service(
            "Service did not stop within timeout".into(),
        ))
    }

    pub async fn restart(&self) -> Result<()> {
        if self.is_running().await? {
            self.stop().await?;
            tokio::time::sleep(tokio::time::Duration::from_secs(1)).await;
        }
        self.start().await
    }

    pub async fn status(&self) -> Result<ServiceStatus> {
        Self::status_at(&self.pid_file).await
    }

    pub async fn current_status() -> Result<ServiceStatus> {
        Self::status_at(&get_home_dir()?.join("mihomo.pid")).await
    }

    pub(crate) async fn status_at(path: &Path) -> Result<ServiceStatus> {
        match process::read_pid_record(path).await {
            Ok(record) if record.matches()? => Ok(ServiceStatus::Running(record.pid)),
            Ok(record) => Ok(ServiceStatus::Stale(record.pid)),
            Err(MihomoError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                Ok(ServiceStatus::Stopped)
            }
            Err(err) => Err(err),
        }
    }

    pub async fn is_running(&self) -> Result<bool> {
        Ok(matches!(self.status().await?, ServiceStatus::Running(_)))
    }
}
