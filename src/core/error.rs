use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    InvalidExternalController,
    InvalidProfileName,
    InvalidVersion,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorDetail {
    pub code: Option<ErrorCode>,
    pub message: String,
}

impl ErrorDetail {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            code: None,
            message: message.into(),
        }
    }

    pub fn with_code(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code: Some(code),
            message: message.into(),
        }
    }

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

#[derive(Error, Debug)]
pub enum MihomoError {
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    /// YAML error; preserves the `serde_yaml::Error` payload and conversion in 2.x.
    #[error("YAML error: {0}")]
    Yaml(#[from] serde_yaml::Error),

    #[error("URL parse error: {0}")]
    UrlParse(#[from] url::ParseError),

    #[error("WebSocket error: {0}")]
    WebSocket(Box<tokio_tungstenite::tungstenite::Error>),

    #[error("Config error: {0}")]
    Config(ErrorDetail),

    #[error("Service error: {0}")]
    Service(String),

    #[error("Version error: {0}")]
    Version(ErrorDetail),

    #[error("Proxy error: {0}")]
    Proxy(String),

    #[error("Not found: {0}")]
    NotFound(String),
}

impl MihomoError {
    pub fn config(message: impl Into<String>) -> Self {
        Self::Config(ErrorDetail::new(message))
    }

    pub fn config_with_code(code: ErrorCode, message: impl Into<String>) -> Self {
        Self::Config(ErrorDetail::with_code(code, message))
    }

    pub fn version(message: impl Into<String>) -> Self {
        Self::Version(ErrorDetail::new(message))
    }

    pub fn version_with_code(code: ErrorCode, message: impl Into<String>) -> Self {
        Self::Version(ErrorDetail::with_code(code, message))
    }
}

// Manual From implementation for WebSocket error to box it
impl From<tokio_tungstenite::tungstenite::Error> for MihomoError {
    fn from(err: tokio_tungstenite::tungstenite::Error) -> Self {
        MihomoError::WebSocket(Box::new(err))
    }
}

pub type Result<T> = std::result::Result<T, MihomoError>;
