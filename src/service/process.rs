use crate::core::{MihomoError, Result};
use sysinfo::{Pid, ProcessStatus, ProcessesToUpdate, System};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PidRecord {
    pub pid: u32,
    pub start_time: Option<u64>,
    #[cfg(target_os = "linux")]
    pub linux_start: Option<String>,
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

pub(super) fn start_time(pid: u32) -> Result<Option<u64>> {
    inspect(pid, |p| Ok(p.start_time()))
}

// Linux reports the task's original start in ticks since boot. Converting it
// to wall time on every lookup can change the result after a VM resumes.
#[cfg(target_os = "linux")]
pub(super) fn linux_start(pid: u32) -> Result<String> {
    let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
    let stat = std::fs::read(format!("/proc/{pid}/stat"))?;
    // Field 2 (comm) can contain spaces, ')' and non-UTF8 bytes. The fields
    // after its final ')' start at 3, so starttime (22) is at offset 19.
    let ticks = stat
        .rsplit(|&b| b == b')')
        .next()
        .and_then(|tail| std::str::from_utf8(tail).ok())
        .and_then(|tail| tail.split_ascii_whitespace().nth(19))
        .and_then(|ticks| ticks.parse::<u64>().ok())
        .ok_or_else(|| MihomoError::Service(format!("Cannot read start ticks of PID {pid}")))?;
    Ok(format!("{}:{ticks}", boot.trim()))
}

impl PidRecord {
    fn same_process(&self, process: &sysinfo::Process) -> Result<bool> {
        #[cfg(target_os = "linux")]
        if let Some(expected) = &self.linux_start {
            return match linux_start(self.pid) {
                Ok(key) => Ok(*expected == key),
                Err(MihomoError::Io(e))
                    if e.kind() == std::io::ErrorKind::NotFound && missing(self.pid) =>
                {
                    Ok(false)
                }
                Err(error) => Err(error),
            };
        }
        let expected = self.start_time.ok_or_else(|| {
            MihomoError::Service(format!(
                "Legacy PID {} is live but has no start time. Verify the process manually",
                self.pid
            ))
        })?;
        Ok(expected == process.start_time())
    }

    pub(super) fn matches(&self) -> Result<bool> {
        Ok(inspect(self.pid, |p| self.same_process(p))? == Some(true))
    }

    pub(super) fn terminate(&self) -> Result<()> {
        // Compare and signal the same process observation.
        let sent = inspect(self.pid, |p| {
            if !self.same_process(p)? {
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

impl std::str::FromStr for PidRecord {
    type Err = MihomoError;

    fn from_str(raw: &str) -> Result<Self> {
        let invalid = |_| MihomoError::Service("Invalid legacy mihomo.pid record".into());
        let (pid, start_time) = match raw.trim().split_once(':') {
            Some((pid, start)) => (pid, Some(start.trim().parse::<u64>().map_err(invalid)?)),
            None => (raw, None),
        };
        if start_time == Some(0) {
            return Err(MihomoError::Service(
                "Invalid start time in mihomo.pid".into(),
            ));
        }
        Ok(Self {
            pid: pid.trim().parse().map_err(invalid)?,
            start_time,
            #[cfg(target_os = "linux")]
            linux_start: None,
        })
    }
}
