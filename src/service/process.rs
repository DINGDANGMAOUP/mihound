use crate::core::{MihomoError, Result};
use std::path::Path;
use std::process::{Command, Stdio};
use sysinfo::{Pid, ProcessStatus, ProcessesToUpdate, System};
use tokio::fs;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PidRecord {
    pub pid: u32,
    pub start_time: Option<u64>,
}

pub async fn spawn_daemon(binary: &Path, config: &Path) -> Result<u32> {
    if !binary.exists() {
        return Err(MihomoError::NotFound(format!(
            "Binary not found: {}",
            binary.display()
        )));
    }

    if !config.exists() {
        return Err(MihomoError::NotFound(format!(
            "Config not found: {}",
            config.display()
        )));
    }

    let config_dir = config.parent().unwrap_or_else(|| Path::new("."));

    let child = Command::new(binary)
        .arg("-d")
        .arg(config_dir)
        .arg("-f")
        .arg(config)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| MihomoError::Service(format!("Failed to spawn process: {}", e)))?;

    let pid = child.id();
    Ok(pid)
}

// sysinfo can also omit an inaccessible process. Only an OS-confirmed
// disappearance can turn an unreadable PID into a stale record.
#[cfg(unix)]
fn missing(pid: u32) -> bool {
    // SAFETY: the positive PID fits pid_t. Signal zero only queries existence.
    (unsafe { libc::kill(pid as libc::pid_t, 0) == -1 })
        && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

#[cfg(windows)]
fn missing(pid: u32) -> bool {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_INVALID_PARAMETER},
        System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    // SAFETY: this query takes no pointers and we own the returned handle.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return std::io::Error::last_os_error().raw_os_error()
                == Some(ERROR_INVALID_PARAMETER as i32);
        }
        CloseHandle(handle);
    }
    false
}

fn inspect<T>(pid: u32, read: impl FnOnce(&sysinfo::Process) -> Result<T>) -> Result<Option<T>> {
    if pid == 0 || (cfg!(unix) && pid > i32::MAX as u32) {
        return Err(MihomoError::Service(format!("Invalid process ID {pid}")));
    }
    let mut system = System::new();
    let id = Pid::from_u32(pid);
    system.refresh_processes(ProcessesToUpdate::Some(&[id]), true);
    match system.process(id) {
        Some(p) if matches!(p.status(), ProcessStatus::Zombie | ProcessStatus::Dead) => Ok(None),
        Some(p) if p.start_time() != 0 => read(p).map(Some),
        None if missing(pid) => Ok(None),
        _ => Err(MihomoError::Service(format!(
            "Cannot verify the identity of PID {pid}"
        ))),
    }
}

pub(crate) fn start_time(pid: u32) -> Result<Option<u64>> {
    inspect(pid, |p| Ok(p.start_time()))
}

impl PidRecord {
    pub(crate) fn matches(self) -> Result<bool> {
        let Some(actual) = start_time(self.pid)? else {
            return Ok(false);
        };
        let expected = self.start_time.ok_or_else(|| {
            MihomoError::Service(format!(
                "Legacy PID {} is live but has no start time. Verify the process manually",
                self.pid
            ))
        })?;
        Ok(expected == actual)
    }

    pub(crate) fn terminate(self) -> Result<()> {
        // Compare and signal the same process observation.
        let sent = inspect(self.pid, |p| {
            if self.start_time != Some(p.start_time()) {
                return Ok(false);
            }
            #[cfg(unix)]
            let sent = p.kill_with(sysinfo::Signal::Term) == Some(true);
            #[cfg(windows)]
            let sent = p.kill();
            Ok(sent)
        })?;
        if sent != Some(true) {
            return Err(MihomoError::Service(format!(
                "Cannot stop PID {}. Check identity and permissions",
                self.pid
            )));
        }
        Ok(())
    }
}

pub async fn read_pid_file(path: &Path) -> Result<u32> {
    Ok(read_pid_record(path).await?.pid)
}

pub async fn read_pid_record(path: &Path) -> Result<PidRecord> {
    let content = fs::read_to_string(path).await?;
    let content = content.trim();

    // New format: "<pid>:<start_time>"
    if let Some((pid_str, start_time_str)) = content.split_once(':') {
        let pid = pid_str
            .trim()
            .parse::<u32>()
            .map_err(|e| MihomoError::Service(format!("Invalid PID in file: {}", e)))?;
        let start_time = start_time_str
            .trim()
            .parse::<u64>()
            .map_err(|e| MihomoError::Service(format!("Invalid start_time in PID file: {}", e)))?;
        return Ok(PidRecord {
            pid,
            start_time: Some(start_time),
        });
    }

    // Legacy format: "<pid>"
    let pid = content
        .parse::<u32>()
        .map_err(|e| MihomoError::Service(format!("Invalid PID in file: {}", e)))?;

    Ok(PidRecord {
        pid,
        start_time: None,
    })
}

pub async fn write_pid_file(path: &Path, pid: u32) -> Result<()> {
    write_pid_record(path, pid, None).await
}

pub async fn write_pid_record(path: &Path, pid: u32, start_time: Option<u64>) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).await?;
    }
    let content = match start_time {
        Some(start_time) => format!("{}:{}", pid, start_time),
        None => pid.to_string(),
    };
    fs::write(path, content).await?;
    Ok(())
}

pub async fn remove_pid_file(path: &Path) -> Result<()> {
    if path.exists() {
        fs::remove_file(path).await?;
    }
    Ok(())
}
