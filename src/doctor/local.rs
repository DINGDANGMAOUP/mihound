//! Checks and repairs that operate on a local Home.
use super::{
    check_api, unix_ts, DoctorCheckMeta, DoctorCheckResult, DoctorReport, DoctorRunOptions,
    DoctorStatus, API_CHECK,
};
use crate::{MihomoError, MihomoHome, Result, ServiceStatus};
use serde::Serialize;
use tokio::sync::OnceCell;

/// A change actually applied to the Home.
#[derive(Debug, Clone, Serialize)]
pub struct DoctorFixAction {
    /// Stable check identifier accepted by `DoctorRunOptions::only`.
    pub id: String,
    /// Human-readable description of the observed result.
    pub summary: String,
}

/// Summary of changes applied during a repair.
#[derive(Debug, Clone, Serialize)]
pub struct DoctorFixReport {
    /// Applied changes, empty if no safe repair was needed.
    pub fixes: Vec<DoctorFixAction>,
}

pub(super) const CHECKS: &[DoctorCheckMeta] = &[
    DoctorCheckMeta {
        id: "config.settings_parse",
        category: "config",
        summary: "config.toml parses cleanly",
        why: "Doctor should flag broken app-level settings before other checks derive paths from them.",
        fail_means: "The app settings file exists but cannot be parsed as TOML.",
        hint: "Fix the TOML syntax in config.toml or remove the broken fields.",
        fixable: false,
        default_enabled: true,
    },
    DoctorCheckMeta {
        id: "config.configs_dir",
        category: "config",
        summary: "profile directory exists",
        why: "Users need to know which configs directory is active and whether it comes from env, config.toml, or default home.",
        fail_means: "The active configs directory cannot be resolved.",
        hint: "Check the effective profile directory and create it if missing.",
        fixable: true,
        default_enabled: true,
    },
    DoctorCheckMeta {
        id: "config.current_profile",
        category: "config",
        summary: "selected profile path resolves",
        why: "The selected profile determines which file the next managed start loads.",
        fail_means: "The selected profile is invalid or its resolved path cannot be constructed.",
        hint: "Set a valid default.profile in config.toml or switch to a valid profile name.",
        fixable: false,
        default_enabled: true,
    },
    DoctorCheckMeta {
        id: "config.current_yaml",
        category: "config",
        summary: "selected profile contains valid YAML",
        why: "The next managed start requires a readable YAML profile.",
        fail_means: "The current profile YAML is missing or invalid.",
        hint: "Restore the selected file or choose another profile.",
        fixable: true,
        default_enabled: true,
    },
    DoctorCheckMeta {
        id: "version.binary_available",
        category: "version",
        summary: "default mihomo binary is available",
        why: "Starting with a Home selection requires an installed kernel.",
        fail_means: "No default version is configured or its binary does not exist.",
        hint: "Install and select a kernel for managed starts.",
        fixable: false,
        default_enabled: true,
    },
    DoctorCheckMeta {
        id: "service.pid_state",
        category: "service",
        summary: "service PID record is consistent",
        why: "Stale PID files make lifecycle diagnostics confusing.",
        fail_means: "The service state check itself failed unexpectedly.",
        hint: "If the service is stopped but the pid file keeps reappearing, inspect the app home directory.",
        fixable: false,
        default_enabled: true,
    },
    DoctorCheckMeta {
        id: "service.stale_pid",
        category: "service",
        summary: "pid file does not point to a stale process",
        why: "A stale or malformed pid file makes service status and restart behavior confusing.",
        fail_means: "The pid file is malformed or points to a dead or mismatched process.",
        hint: "Remove only a record confirmed to be stale.",
        fixable: true,
        default_enabled: true,
    },
    DoctorCheckMeta {
        id: "controller.external_controller",
        category: "controller",
        summary: "selected profile has a valid controller and listener configuration",
        why: "Proxy, telemetry, and connection features rely on a valid controller endpoint.",
        fail_means: "The selected profile is missing or its listener settings are invalid.",
        hint: "Check the selected YAML file, controller address, proxy ports and DNS listener.",
        fixable: false,
        default_enabled: true,
    },
    API_CHECK,
];

/// Inspect the selected local resources without creating files or clearing stale records.
/// Check failures appear in the report. An invalid selection returns an error.
pub async fn run_doctor(home: &MihomoHome, options: DoctorRunOptions) -> Result<DoctorReport> {
    let started_at_unix = unix_ts();
    let mut checks = Vec::new();
    let status = OnceCell::new();
    for check in options.selected(CHECKS)? {
        let result = inspect(home, check, &status).await;
        checks.push(result.unwrap_or_else(|e| check.result(DoctorStatus::Fail, e.to_string())));
    }
    Ok(DoctorReport {
        started_at_unix,
        finished_at_unix: unix_ts(),
        checks,
    })
}

async fn inspect(
    home: &MihomoHome,
    check: &DoctorCheckMeta,
    status: &OnceCell<Result<ServiceStatus>>,
) -> Result<DoctorCheckResult> {
    use DoctorStatus::{Fail, Pass, Skip, Warn};
    let profiles = home.profiles();
    let message = match check.id {
        "config.settings_parse" => {
            home.settings()?;
            format!("Settings readable in {}", home.path().display())
        }
        "config.configs_dir" => {
            let info = profiles.get_config_dir_info()?;
            if !info.path.is_dir() {
                return Ok(
                    check.result(Warn, format!("Missing directory '{}'", info.path.display()))
                );
            }
            format!("{} ({})", info.path.display(), info.source.as_str())
        }
        "config.current_profile" => profiles.selected().await?.path.display().to_string(),
        "config.current_yaml" | "controller.external_controller" => {
            let profile = profiles.selected().await?;
            let path = &profile.path;
            if !path.try_exists()?
                && !path.is_symlink()
                && home.settings()?.default.profile.is_none()
            {
                return Ok(check.result(Skip, "The default profile will be created on first start"));
            }
            if check.id == "config.current_yaml" {
                profile.validate_yaml().await?;
                format!("Valid YAML in {}", path.display())
            } else {
                let mut runtime = crate::config::RuntimeConfig::load(path, None).await?;
                runtime.listeners.resolve_and_check().await?;
                let Some(address) = runtime.address else {
                    return Ok(check.result(Skip, "Controller disabled in the selected profile"));
                };
                format!(
                    "Next profile '{}' declares {address} (configuration only)",
                    profile.name
                )
            }
        }
        "version.binary_available" => match home.versions().selected_binary().await {
            Ok(path) => path.display().to_string(),
            Err(MihomoError::NoKernelSelected)
                if matches!(
                    status.get_or_init(|| async { home.service().status().await }).await,
                    Ok(ServiceStatus::Running(run)) if run.version.is_none()
                ) =>
            {
                return Ok(check.result(Skip, "Running an application-provided kernel"))
            }
            Err(error) => return Err(error),
        },
        "service.pid_state" | "service.stale_pid" | "controller.api_reachable" => {
            let status = match status
                .get_or_init(|| async { home.service().status().await })
                .await
            {
                Ok(value) => value,
                Err(err) => return Ok(check.result(Fail, err.to_string())),
            };
            if check.id == "controller.api_reachable" {
                match status {
                    ServiceStatus::Stopped | ServiceStatus::Stale { .. } => {
                        return Ok(check.result(Skip, "No running managed service"))
                    }
                    ServiceStatus::Running(run) => {
                        let Some(address) = &run.controller else {
                            return Ok(check
                                .result(Skip, "Controller is disabled for the running service"));
                        };
                        let client = home.service().client_for(run).await?;
                        let target = format!("Running controller {address}");
                        return Ok(check_api(check, &client, &target).await);
                    }
                    ServiceStatus::Legacy { .. } => {
                        return Ok(check.result(Skip, "Legacy PID has no launch profile"))
                    }
                }
            }
            match status {
                ServiceStatus::Stale { pid } => {
                    return Ok(check.result(Warn, format!("Stale service record for PID {pid}")))
                }
                _ if check.id == "service.stale_pid" => "No stale service record".into(),
                ServiceStatus::Running(record) => format!("Running PID {}", record.pid),
                ServiceStatus::Legacy { pid, .. } => {
                    format!("Running legacy PID {pid}. Startup profile unknown")
                }
                ServiceStatus::Stopped => "No managed service recorded".into(),
            }
        }
        _ => unreachable!("unknown check metadata"),
    };
    Ok(check.result(Pass, message))
}

/// Only create missing directories and the implicit default, or clear verified stale records.
pub async fn fix_doctor(home: &MihomoHome, options: DoctorRunOptions) -> Result<DoctorFixReport> {
    let selected = options.selected(CHECKS)?;
    let mut fixes = Vec::new();
    if !selected.iter().any(|check| check.fixable) {
        return Ok(DoctorFixReport { fixes });
    }
    let profiles = home.profiles();
    let _lock = home.lock()?;
    for check in selected {
        let summary = match check.id {
            "config.configs_dir" => {
                let dir = profiles.get_config_dir_info()?.path;
                if dir.is_dir() {
                    continue;
                }
                crate::core::home::create_private_dir(&dir)?;
                format!("Created {}", dir.display())
            }
            "config.current_yaml" => {
                let settings = home.settings()?;
                if settings.default.profile.is_some()
                    || profiles.selected().await?.path.try_exists()?
                {
                    continue;
                }
                let path = profiles.ensure_default_locked(&settings)?;
                format!("Created {}", path.display())
            }
            "service.stale_pid" if home.service().clear_stale_locked().await? => {
                "Removed stale service record".into()
            }
            _ => continue,
        };
        fixes.push(DoctorFixAction {
            id: check.id.into(),
            summary,
        });
    }
    Ok(DoctorFixReport { fixes })
}
