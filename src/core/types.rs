//! Controller responses. Byte counts use the units returned by the kernel.

use serde::{Deserialize, Serialize};

// Providers without a successful refresh can report Go's zero time.
pub(crate) fn provider_updated_at<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    Ok(
        Option::<String>::deserialize(deserializer)?
            .filter(|value| value != "0001-01-01T00:00:00Z"),
    )
}

pub(crate) fn deserialize_null_as_empty_vec<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    let opt = Option::<Vec<T>>::deserialize(deserializer)?;
    Ok(opt.unwrap_or_default())
}

/// Information about the running kernel, independent of the SDK version.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Version {
    /// Build identifier reported by the controller, such as `v1.19.35`.
    pub version: String,
    /// Whether the controller reports the premium flag.
    #[serde(default)]
    pub premium: bool,
    /// Whether the controller identifies itself as Meta.
    #[serde(default)]
    pub meta: bool,
}

/// A structured event from the log subscription.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    /// Kernel log level, such as `info` or `warning`.
    #[serde(rename = "type")]
    pub level: String,
    /// Original message. It may contain network or process details.
    pub payload: String,
}

/// One pair of transfer rates from the traffic subscription.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrafficData {
    /// Upload rate in bytes per second.
    pub up: u64,
    /// Download rate in bytes per second.
    pub down: u64,
}

/// One sample from the controller memory feed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryData {
    /// Bytes currently in use.
    #[serde(rename = "inuse")]
    pub in_use: u64,
    /// Operating system limit in bytes. Zero means the kernel did not report a limit.
    #[serde(rename = "oslimit")]
    pub os_limit: u64,
}

/// How the running kernel chooses an outbound route.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RoutingMode {
    /// Follow the configured routing rules.
    Rule,
    /// Route through the GLOBAL group.
    Global,
    /// Bypass proxy groups.
    Direct,
}

impl std::fmt::Display for RoutingMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Rule => "rule",
            Self::Global => "global",
            Self::Direct => "direct",
        })
    }
}

impl std::str::FromStr for RoutingMode {
    type Err = crate::MihomoError;

    fn from_str(text: &str) -> crate::Result<Self> {
        match text.to_ascii_lowercase().as_str() {
            "rule" => Ok(Self::Rule),
            "global" => Ok(Self::Global),
            "direct" => Ok(Self::Direct),
            _ => Err(crate::MihomoError::config(
                "Expected rule, global or direct",
            )),
        }
    }
}

/// Minimum log level accepted by the kernel. Received log entries keep their
/// original strings so an unfamiliar level does not interrupt the subscription.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    /// Include debugging information.
    Debug,
    /// Informational messages and above.
    Info,
    /// Warnings and errors.
    Warning,
    /// Errors only.
    Error,
    /// Suppress logging.
    Silent,
}

impl LogLevel {
    /// Name used by the controller's log filter.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Debug => "debug",
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
            Self::Silent => "silent",
        }
    }
}

impl std::str::FromStr for LogLevel {
    type Err = crate::MihomoError;

    fn from_str(text: &str) -> crate::Result<Self> {
        match text.to_ascii_lowercase().as_str() {
            "debug" => Ok(Self::Debug),
            "info" => Ok(Self::Info),
            "warning" => Ok(Self::Warning),
            "error" => Ok(Self::Error),
            "silent" => Ok(Self::Silent),
            _ => Err(crate::MihomoError::config(
                "Expected debug, info, warning, error or silent",
            )),
        }
    }
}

/// One live change. Populate only the fields edited by the user with
/// `RuntimePatch { ipv6: Some(false), ..Default::default() }`.
/// Missing fields are omitted even when another setting is explicitly false.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[must_use]
pub struct RuntimePatch {
    /// Routing policy.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<RoutingMode>,
    /// Minimum logging threshold.
    #[serde(alias = "log_level", skip_serializing_if = "Option::is_none")]
    pub log_level: Option<LogLevel>,
    /// Enable or disable IPv6 resolution in the kernel. A proxy can still
    /// receive a literal IPv6 destination even when this is disabled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ipv6: Option<bool>,
    /// Switch the configured sniffer. A profile without a sniffer may ignore this.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sniffing: Option<bool>,
    /// Try multiple TCP connection candidates concurrently.
    #[serde(alias = "tcp_concurrent", skip_serializing_if = "Option::is_none")]
    pub tcp_concurrent: Option<bool>,
}

impl RuntimePatch {
    /// Compare only the requested fields with a fresh [`ControllerConfig`].
    /// A setting absent from the response cannot confirm a requested change.
    pub fn matches(&self, config: &ControllerConfig) -> bool {
        self.unconfirmed_fields(config).is_empty()
    }

    /// Names of requested settings that differ or are missing in the readback.
    /// These are the Rust field names, e.g. `tcp_concurrent`. A settings panel
    /// can highlight these controls and display the values from `config`.
    pub fn unconfirmed_fields(&self, config: &ControllerConfig) -> Vec<&'static str> {
        let mut fields = Vec::new();
        if self.mode.is_some_and(|v| v != config.mode) {
            fields.push("mode");
        }
        if self
            .log_level
            .is_some_and(|v| !config.log_level.eq_ignore_ascii_case(v.as_str()))
        {
            fields.push("log_level");
        }
        if self.ipv6.is_some_and(|v| v != config.ipv6) {
            fields.push("ipv6");
        }
        if self.sniffing.is_some_and(|v| Some(v) != config.sniffing) {
            fields.push("sniffing");
        }
        if self
            .tcp_concurrent
            .is_some_and(|v| Some(v) != config.tcp_concurrent)
        {
            fields.push("tcp_concurrent");
        }
        fields
    }
}

/// Input to [`crate::MihomoClient::reload_config`]. No implicit local file access.
#[derive(Clone, Copy)]
pub enum ReloadSource<'a> {
    /// Re-read the original file on the controller host.
    Original,
    /// An absolute path within an allowed directory on the controller host.
    Path(&'a str),
    /// Send this YAML, including any secrets, to the controller. Use only with a trusted endpoint.
    Yaml(&'a str),
}

/// Selected live settings from `/configs`, excluding credentials and other private fields.
/// A zero port means that listener is disabled.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ControllerConfig {
    /// Current routing policy.
    pub mode: RoutingMode,
    /// HTTP proxy port.
    #[serde(default)]
    pub port: u16,
    /// SOCKS proxy port.
    #[serde(default, alias = "socks-port")]
    pub socks_port: u16,
    /// Shared HTTP and SOCKS port.
    #[serde(default, alias = "mixed-port")]
    pub mixed_port: u16,
    /// TCP redirection port.
    #[serde(default, alias = "redir-port")]
    pub redir_port: u16,
    /// Transparent proxy port.
    #[serde(default, alias = "tproxy-port")]
    pub tproxy_port: u16,
    /// Whether inbound proxies accept connections from the LAN.
    #[serde(alias = "allow-lan")]
    pub allow_lan: bool,
    /// Kernel log level.
    #[serde(alias = "log-level")]
    pub log_level: String,
    /// Kernel IPv6 resolution setting. This reports configuration only.
    /// An upstream proxy needs its own working IPv6 route.
    pub ipv6: bool,
    /// Whether traffic sniffing is active, if reported.
    pub sniffing: Option<bool>,
    /// Whether TCP connection attempts run concurrently.
    #[serde(alias = "tcp-concurrent")]
    pub tcp_concurrent: Option<bool>,
    /// Whether the kernel uses unified latency measurement.
    #[serde(alias = "unified-delay")]
    pub unified_delay: Option<bool>,
    /// Process lookup policy, such as `strict`, `always` or `off`.
    #[serde(alias = "find-process-mode")]
    pub find_process_mode: Option<String>,
    /// Kernel-reported TUN settings, if available.
    pub tun: Option<TunConfig>,
}

/// Read-only TUN settings for a desktop status panel. The kernel's settings
/// do not establish that the operating system granted access to the device.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TunConfig {
    /// Whether TUN is enabled in the running configuration.
    #[serde(alias = "enable")]
    pub enabled: bool,
    /// Reported network stack.
    pub stack: Option<String>,
    /// Virtual device name.
    pub device: Option<String>,
    /// Whether automatic routing is configured.
    #[serde(alias = "auto-route")]
    pub auto_route: Option<bool>,
}
