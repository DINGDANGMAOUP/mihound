//! Diagnostics for local installations and explicitly selected remote controllers.
#[cfg(feature = "local")]
mod local;
#[cfg(feature = "local")]
use local::CHECKS;
#[cfg(feature = "local")]
pub use local::{fix_doctor, run_doctor, DoctorFixAction, DoctorFixReport};
#[cfg(not(feature = "local"))]
const CHECKS: &[DoctorCheckMeta] = &[API_CHECK];

use crate::{MihomoClient, MihomoError, Result};
use serde::Serialize;
use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

/// Result category for one diagnostic check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DoctorStatus {
    /// The check succeeded.
    Pass,
    /// An issue needs attention but does not fail the report.
    Warn,
    /// The check failed or could not inspect a required resource.
    Fail,
    /// The check does not apply to the observed installation.
    Skip,
}

impl DoctorStatus {
    /// Uppercase label for terminal output. JSON uses lower-case labels.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pass => "PASS",
            Self::Warn => "WARN",
            Self::Fail => "FAIL",
            Self::Skip => "SKIP",
        }
    }
}

/// One observation in the order defined by the check catalogue.
#[derive(Debug, Clone, Serialize)]
pub struct DoctorCheckResult {
    /// Stable check identifier accepted by `DoctorRunOptions::only`.
    pub id: String,
    /// Group name for selecting related checks together.
    pub category: String,
    /// Severity of this observation.
    pub status: DoctorStatus,
    /// Human-readable description of the observed result.
    pub summary: String,
    /// Additional context, when reported.
    pub detail: Option<String>,
    /// Suggested next step for a warning or failure.
    pub hint: Option<String>,
}

/// Observations collected by a single read-only diagnosis.
#[derive(Debug, Clone, Serialize)]
pub struct DoctorReport {
    /// Start time in Unix seconds.
    pub started_at_unix: u64,
    /// Completion time in Unix seconds.
    pub finished_at_unix: u64,
    /// Selected checks in catalogue order.
    pub checks: Vec<DoctorCheckResult>,
}

impl DoctorReport {
    /// Return true if any selected check failed.
    pub fn has_failures(&self) -> bool {
        self.checks
            .iter()
            .any(|check| check.status == DoctorStatus::Fail)
    }

    /// Count checks with a particular result.
    pub fn count_by_status(&self, status: DoctorStatus) -> usize {
        self.checks
            .iter()
            .filter(|check| check.status == status)
            .count()
    }
}

/// Filter the checks for a diagnostic run or a repair.
#[derive(Debug, Clone, Default)]
pub struct DoctorRunOptions {
    /// Check IDs or categories. `None` selects defaults. An empty or
    /// unknown selection is rejected before running any check or repair.
    pub only: Option<Vec<String>>,
}

/// Static explanation of a diagnostic check and its repair policy.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct DoctorCheckMeta {
    /// Stable check identifier accepted by `DoctorRunOptions::only`.
    pub id: &'static str,
    /// Group name for selecting related checks together.
    pub category: &'static str,
    /// What the check inspects.
    pub summary: &'static str,
    /// Reason this check matters to the installation.
    pub why: &'static str,
    /// How to interpret a failure.
    pub fail_means: &'static str,
    /// Suggested remediation for this check.
    pub hint: &'static str,
    /// Whether a repair is available for some failures of this check.
    pub fixable: bool,
    /// Whether a run without a filter selects this check.
    pub default_enabled: bool,
}

impl fmt::Display for DoctorCheckMeta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id)
    }
}

const API_CHECK: DoctorCheckMeta = DoctorCheckMeta {
    id: "controller.api_reachable",
    category: "controller",
    summary: "controller API responds when service is running",
    why: "Connection, proxy, and telemetry features depend on the controller being reachable.",
    fail_means: "The controller did not respond to an authenticated version query.",
    hint: "Check the controller address, credentials and TLS certificate.",
    fixable: false,
    default_enabled: true,
};

/// List available checks without reading local files or contacting a controller.
pub fn list_checks() -> &'static [DoctorCheckMeta] {
    CHECKS
}

/// Look up a single check by its complete identifier.
pub fn explain_check(check_id: &str) -> Result<DoctorCheckMeta> {
    let check = CHECKS
        .iter()
        .find(|check| check.id == check_id)
        .ok_or_else(|| MihomoError::config(format!("Unknown doctor check '{check_id}'")))?;

    Ok(*check)
}

impl DoctorRunOptions {
    /// Limit a run to the listed IDs or categories, for example
    /// `DoctorRunOptions::only(["service", "controller.api_reachable"])`.
    pub fn only(items: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            only: Some(items.into_iter().map(Into::into).collect()),
        }
    }

    fn selected(
        &self,
        checks: &'static [DoctorCheckMeta],
    ) -> Result<Vec<&'static DoctorCheckMeta>> {
        let Some(tokens) = &self.only else {
            return Ok(checks
                .iter()
                .filter(|check| check.default_enabled)
                .collect());
        };
        if tokens.is_empty() {
            return Err(MihomoError::config("No diagnostic checks selected"));
        }
        let matches =
            |check: &DoctorCheckMeta, token: &str| token == check.id || token == check.category;
        for token in tokens {
            if !checks.iter().any(|check| matches(check, token)) {
                return Err(MihomoError::config(format!(
                    "Invalid doctor filter '{token}' for this target"
                )));
            }
        }
        Ok(checks
            .iter()
            .filter(|check| tokens.iter().any(|token| matches(check, token)))
            .collect())
    }
}

impl DoctorCheckMeta {
    fn result(&self, status: DoctorStatus, summary: impl Into<String>) -> DoctorCheckResult {
        DoctorCheckResult {
            id: self.id.into(),
            category: self.category.into(),
            status,
            summary: summary.into(),
            detail: None,
            hint: matches!(status, DoctorStatus::Fail | DoctorStatus::Warn)
                .then(|| self.hint.to_owned()),
        }
    }
}

async fn check_api(
    check: &DoctorCheckMeta,
    client: &MihomoClient,
    target: &str,
) -> DoctorCheckResult {
    match client.get_version().await {
        Ok(version) => check.result(
            DoctorStatus::Pass,
            format!("{target} reports {}", version.version),
        ),
        Err(error) => check.result(DoctorStatus::Fail, format!("{target} failed ({error})")),
    }
}

/// Probe only the explicit controller without inspecting any local state.
pub async fn run_controller_doctor(
    client: &MihomoClient,
    options: DoctorRunOptions,
) -> Result<DoctorReport> {
    let started_at_unix = unix_ts();
    options.selected(&[API_CHECK])?;
    Ok(DoctorReport {
        started_at_unix,
        checks: vec![check_api(&API_CHECK, client, "Explicit controller").await],
        finished_at_unix: unix_ts(),
    })
}

fn unix_ts() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}
