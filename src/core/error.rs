//! Errors shared by controller operations and optional local management.

use thiserror::Error;

/// Detailed controller or kernel output, available explicitly for a local editor.
/// Treat it like a profile. It may contain credentials and is hidden from Debug.
pub struct Diagnostic {
    message: String,
    #[cfg(feature = "local")]
    yaml_location: Option<(usize, usize)>,
}

impl Diagnostic {
    pub(crate) fn new(text: String) -> Self {
        Self {
            message: text,
            #[cfg(feature = "local")]
            yaml_location: None,
        }
    }

    /// Read the unredacted message. Do not send it to application logs.
    pub fn as_str(&self) -> &str {
        &self.message
    }
}

impl std::fmt::Debug for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Diagnostic(<redacted>)")
    }
}

/// Controller operation associated with a transport, status or decoding error.
/// Match these values instead of the human-readable text of the error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Operation {
    /// Get version.
    GetVersion,
    /// Get config.
    GetConfig,
    /// Patch config.
    PatchConfig,
    /// Reload config.
    ReloadConfig,
    /// Sample memory.
    GetMemory,
    /// Get proxies.
    GetProxies,
    /// Get proxy.
    GetProxy,
    /// Switch proxy.
    SwitchProxy,
    /// Reset proxy.
    ResetProxy,
    /// Measure proxy delay.
    TestDelay,
    /// Get proxy providers.
    GetProxyProviders,
    /// Get proxy provider.
    GetProxyProvider,
    /// Update proxy provider.
    UpdateProxyProvider,
    /// Check proxy provider.
    CheckProxyProvider,
    /// Get rules.
    GetRules,
    /// Get rule providers.
    GetRuleProviders,
    /// Refresh one rule provider.
    UpdateRuleProvider,
    /// Get connections.
    GetConnections,
    /// Close connection.
    CloseConnection,
    /// Close all connections.
    CloseAllConnections,
    /// WebSocket handshake.
    WebSocketHandshake,
    /// Read a structured log event.
    StreamLogs,
    /// Read a traffic sample.
    StreamTraffic,
    /// Read a memory sample from a subscription.
    StreamMemory,
    /// Read a connection snapshot from a subscription.
    StreamConnections,
}

impl std::fmt::Display for Operation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::GetVersion => "get version",
            Self::GetConfig => "get config",
            Self::PatchConfig => "patch config",
            Self::ReloadConfig => "reload config",
            Self::GetMemory => "sample memory",
            Self::GetProxies => "get proxies",
            Self::GetProxy => "get proxy",
            Self::SwitchProxy => "switch proxy",
            Self::ResetProxy => "reset proxy",
            Self::TestDelay => "measure proxy delay",
            Self::GetProxyProviders => "get proxy providers",
            Self::GetProxyProvider => "get proxy provider",
            Self::UpdateProxyProvider => "update proxy provider",
            Self::CheckProxyProvider => "check proxy provider",
            Self::GetRules => "get rules",
            Self::GetRuleProviders => "get rule providers",
            Self::UpdateRuleProvider => "update rule provider",
            Self::GetConnections => "get connections",
            Self::CloseConnection => "close connection",
            Self::CloseAllConnections => "close all connections",
            Self::WebSocketHandshake => "WebSocket handshake",
            Self::StreamLogs => "log stream",
            Self::StreamTraffic => "traffic stream",
            Self::StreamMemory => "memory stream",
            Self::StreamConnections => "connection stream",
        })
    }
}

/// Stable machine-readable codes for invalid input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorCode {
    /// Controller address or listener configuration is invalid.
    InvalidExternalController,
    /// Profile name cannot be used as a single file name.
    InvalidProfileName,
    /// Build name cannot be used as a version directory.
    InvalidVersion,
}

/// Description of a configuration or version error with an optional stable code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorDetail {
    /// Code available for programmatic matching.
    pub code: Option<ErrorCode>,
    /// Human-readable explanation.
    pub message: String,
}

impl ErrorDetail {
    /// Describe a failure without a specific code.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            code: None,
            message: message.into(),
        }
    }

    /// Associate a stable code with a diagnostic message.
    pub fn with_code(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code: Some(code),
            message: message.into(),
        }
    }

    /// Borrow the diagnostic message without the code.
    pub fn as_str(&self) -> &str {
        &self.message
    }
}

impl std::fmt::Display for ErrorDetail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<String> for ErrorDetail {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

impl From<&str> for ErrorDetail {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl std::fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let code = match self {
            ErrorCode::InvalidExternalController => "E_CFG_INVALID_EXTERNAL_CONTROLLER",
            ErrorCode::InvalidProfileName => "E_CFG_INVALID_PROFILE_NAME",
            ErrorCode::InvalidVersion => "E_VER_INVALID_VERSION",
        };
        f.write_str(code)
    }
}

impl std::str::FromStr for ErrorCode {
    type Err = ();

    fn from_str(code: &str) -> std::result::Result<Self, Self::Err> {
        match code {
            "E_CFG_INVALID_EXTERNAL_CONTROLLER" => Ok(ErrorCode::InvalidExternalController),
            "E_CFG_INVALID_PROFILE_NAME" => Ok(ErrorCode::InvalidProfileName),
            "E_VER_INVALID_VERSION" => Ok(ErrorCode::InvalidVersion),
            _ => Err(()),
        }
    }
}

/// An SDK operation failed. Match the variant and inspect its source for details.
#[derive(Error, Debug)]
#[non_exhaustive]
pub enum MihomoError {
    /// HTTP client creation or kernel download failed.
    #[error("HTTP error: {0}")]
    Http(#[source] reqwest::Error),

    /// GitHub rejected a kernel release query because its API quota was exhausted.
    #[cfg(feature = "local")]
    #[error("GitHub API rate limit reached (HTTP {status}). {}", rate_limit_hint(*.retry_after_secs))]
    RateLimited {
        /// HTTP response code (403 or 429).
        status: u16,
        /// Suggested wait in seconds, when provided by the server.
        retry_after_secs: Option<u64>,
    },

    /// The controller returned a non-success HTTP status.
    #[error("{operation} failed with HTTP {status}")]
    Status {
        /// Controller operation being attempted.
        operation: Operation,
        /// HTTP status code, including 401 or 403 on authorization failures.
        status: u16,
        /// Optional message from the controller. May contain private data.
        diagnostic: Option<Diagnostic>,
    },

    /// The controller request or response transfer failed. A write may already have taken effect.
    #[error("{operation} failed: {}", request_cause(.source))]
    Request {
        /// Controller operation being attempted.
        operation: Operation,
        /// Transport failure with the request URL removed.
        #[source]
        source: reqwest::Error,
    },

    /// A bounded operation exceeded its deadline.
    #[error("{0} timed out")]
    Timeout(&'static str),

    /// The peer ended a subscription with an abnormal WebSocket close code.
    #[error("Controller closed the stream with WebSocket code {0}")]
    StreamClosed(u16),

    /// File, process or socket I/O failed.
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    /// A successful HTTP response or a stream event had an unexpected format.
    #[error("Invalid response for {operation}")]
    Decode {
        /// Operation that received the response.
        operation: Operation,
        /// The parser message can quote a private field value.
        diagnostic: Diagnostic,
    },

    /// Could not parse local profile YAML. The parser is an implementation detail.
    #[cfg(feature = "local")]
    #[error("Invalid profile YAML")]
    Yaml(Diagnostic),

    /// Failed to parse a URL.
    #[error("URL parse error: {0}")]
    UrlParse(#[from] url::ParseError),

    /// The handshake, message transfer or frame decoding failed.
    #[error("WebSocket error: {0}")]
    WebSocket(#[source] Box<tokio_tungstenite::tungstenite::Error>),

    /// Invalid settings, profile or controller input.
    #[error("Config error: {0}")]
    Config(ErrorDetail),

    /// Service lifecycle or runtime state failure.
    #[error("Service error: {0}")]
    Service(String),

    /// No build was selected for a managed launch.
    #[cfg(feature = "local")]
    #[error("No kernel selected for this installation")]
    NoKernelSelected,

    /// The managed kernel is already running.
    #[cfg(feature = "local")]
    #[error("Service is already running")]
    AlreadyRunning,

    /// No verified running service exists in this Home.
    #[cfg(feature = "local")]
    #[error("No running managed service")]
    NotRunning,

    /// A verified process launched by `mihomo-rs` is running. Its PID record has no launch paths.
    /// Connect explicitly or confirm the next selections before restarting.
    #[cfg(feature = "local")]
    #[error("Kernel started by mihomo-rs (PID {pid}) has no recorded launch paths")]
    LegacyService {
        /// Verified process ID from the legacy record.
        pid: u32,
    },

    /// A previously observed process is no longer the current managed service.
    #[cfg(feature = "local")]
    #[error("Managed service changed during the operation")]
    ServiceChanged,

    /// Another editor saved a different version of the source after it was opened.
    #[cfg(feature = "local")]
    #[error("Profile contents changed since the editor opened the file")]
    ProfileChanged,

    /// A hot reload cannot safely apply changes to an active controller or listener.
    #[cfg(feature = "local")]
    #[error("Restart required to apply this profile to the managed service")]
    RestartRequired,

    /// No API endpoint was enabled for this kernel.
    #[cfg(feature = "local")]
    #[error("Controller is disabled")]
    ControllerDisabled,

    /// The selected executable rejected the configuration during its preflight.
    #[cfg(feature = "local")]
    #[error("Kernel rejected the profile during validation")]
    ProfileRejected(Diagnostic),

    /// The old service stopped before its replacement failed. Inspect the new status before recovery.
    #[cfg(feature = "local")]
    #[error("{source}. Previous service stopped. Previous launch used {previous}")]
    Restart {
        /// Previous launch paths or a description of a legacy service.
        previous: String,
        /// Underlying startup failure.
        #[source]
        source: Box<MihomoError>,
    },

    /// The process was registered but its controller did not become ready.
    #[cfg(feature = "local")]
    #[error("PID {pid} is running but the controller is not ready ({source})")]
    NotReady {
        /// Registered kernel process ID.
        pid: u32,
        /// Underlying startup failure.
        #[source]
        source: Box<MihomoError>,
    },

    /// Version selection, release lookup or archive verification failed.
    #[error("Version error: {0}")]
    Version(ErrorDetail),

    /// More than one source exposes this name. The caller must select a source.
    #[error("Proxy '{0}' occurs in multiple sources")]
    AmbiguousProxy(String),

    /// A required resource or selection is missing.
    #[error("Not found: {0}")]
    NotFound(String),
}

#[cfg(feature = "local")]
fn rate_limit_hint(seconds: Option<u64>) -> String {
    match seconds {
        Some(seconds) => format!("Retry in {seconds} seconds"),
        None => "Retry after the quota resets".into(),
    }
}

// reqwest hides the socket or TLS cause behind its generic "error sending request".
pub(crate) fn connect_error(error: &reqwest::Error) -> Option<&std::io::Error> {
    use std::error::Error;
    if !error.is_connect() {
        return None;
    }
    let mut cause = error.source();
    while let Some(err) = cause {
        if let Some(io) = err.downcast_ref::<std::io::Error>() {
            return Some(io);
        }
        cause = err.source();
    }
    None
}

fn request_cause(error: &reqwest::Error) -> &dyn std::fmt::Display {
    match connect_error(error) {
        Some(io) => io,
        None => error,
    }
}

impl MihomoError {
    fn underlying(&self) -> &Self {
        #[cfg(feature = "local")]
        if let Self::Restart { source, .. } | Self::NotReady { source, .. } = self {
            return source.underlying();
        }
        self
    }

    /// Controller operation for a failed request, HTTP status or decoding error, including
    /// failures wrapped by a local launch or restart.
    pub fn operation(&self) -> Option<Operation> {
        match self.underlying() {
            Self::Status { operation, .. }
            | Self::Request { operation, .. }
            | Self::Decode { operation, .. } => Some(*operation),
            _ => None,
        }
    }

    #[cfg(feature = "local")]
    pub(crate) fn yaml(error: yaml_serde::Error) -> Self {
        Self::Yaml(Diagnostic {
            yaml_location: error.location().map(|pos| (pos.line(), pos.column())),
            message: error.to_string(),
        })
    }

    /// One-based (line, column) of a YAML parser error, when available.
    /// A kernel rejection such as an unknown rule target has no parser position.
    #[cfg(feature = "local")]
    pub fn yaml_location(&self) -> Option<(usize, usize)> {
        match self.underlying() {
            Self::Yaml(detail) => detail.yaml_location,
            _ => None,
        }
    }

    pub(crate) fn request(operation: Operation, source: reqwest::Error) -> Self {
        Self::Request {
            operation,
            source: source.without_url(),
        }
    }

    /// Original error details for a local editor, hidden from Display and Debug.
    /// Profile excerpts and controller messages may include credentials. Never
    /// forward this value to a log, analytics service or user-visible report by default.
    pub fn diagnostic(&self) -> Option<&str> {
        match self.underlying() {
            Self::Status { diagnostic, .. } => diagnostic.as_ref().map(Diagnostic::as_str),
            Self::Decode { diagnostic, .. } => Some(diagnostic.as_str()),
            #[cfg(feature = "local")]
            Self::Yaml(detail) | Self::ProfileRejected(detail) => Some(detail.as_str()),
            _ => None,
        }
    }

    /// HTTP status from a controller request, WebSocket handshake or download.
    /// Startup errors retain the status of the underlying controller request.
    pub fn status_code(&self) -> Option<u16> {
        match self.underlying() {
            Self::Status { status, .. } => Some(*status),
            #[cfg(feature = "local")]
            Self::RateLimited { status, .. } => Some(*status),
            Self::Request { source, .. } | Self::Http(source) => {
                source.status().map(|s| s.as_u16())
            }
            _ => None,
        }
    }

    /// Recognize transport deadlines and controller HTTP 408/504 responses,
    /// including those nested in service startup errors. A timeout does not
    /// establish whether a write took effect.
    pub fn is_timeout(&self) -> bool {
        match self.underlying() {
            Self::Timeout(_)
            | Self::Status {
                status: 408 | 504, ..
            } => true,
            Self::Request { source, .. } | Self::Http(source) => source.is_timeout(),
            Self::Io(e) => e.kind() == std::io::ErrorKind::TimedOut,
            _ => false,
        }
    }

    /// Create a configuration error from a diagnostic message.
    pub fn config(message: impl Into<String>) -> Self {
        Self::Config(ErrorDetail::new(message))
    }

    /// Create a configuration error with a stable input code.
    pub fn config_with_code(code: ErrorCode, message: impl Into<String>) -> Self {
        Self::Config(ErrorDetail::with_code(code, message))
    }

    /// Create a kernel version error.
    pub fn version(message: impl Into<String>) -> Self {
        Self::Version(ErrorDetail::new(message))
    }

    /// Create a version error with a stable input code.
    pub fn version_with_code(code: ErrorCode, message: impl Into<String>) -> Self {
        Self::Version(ErrorDetail::with_code(code, message))
    }
}

impl From<reqwest::Error> for MihomoError {
    fn from(error: reqwest::Error) -> Self {
        // A redirected kernel download can include a temporary signature in its URL.
        Self::Http(error.without_url())
    }
}

impl From<tokio_tungstenite::tungstenite::Error> for MihomoError {
    fn from(err: tokio_tungstenite::tungstenite::Error) -> Self {
        match err {
            tokio_tungstenite::tungstenite::Error::Http(response) => Self::Status {
                operation: Operation::WebSocketHandshake,
                status: response.status().as_u16(),
                diagnostic: None,
            },
            err => Self::WebSocket(Box::new(err)),
        }
    }
}

/// Result returned by SDK operations.
pub type Result<T> = std::result::Result<T, MihomoError>;
