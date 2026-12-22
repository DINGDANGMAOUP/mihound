use crate::core::{ErrorCode, MihomoError, Result};
use reqwest::header::HeaderValue;
use std::path::PathBuf;
use url::Url;

/// HTTP and WebSocket must use the same address, path prefix and identity.
#[derive(Clone)]
pub(super) struct Endpoint {
    base: Url,
    pub ipc: Option<PathBuf>,
    pub authorization: Option<HeaderValue>,
}

fn invalid() -> MihomoError {
    MihomoError::config_with_code(
        ErrorCode::InvalidExternalController,
        "Expected an HTTP(S) controller without credentials, query or fragment, or a local IPC path",
    )
}

impl Endpoint {
    pub fn new(address: &str, secret: Option<String>) -> Result<Self> {
        #[cfg(unix)]
        let ipc = address
            .strip_prefix("unix://")
            .unwrap_or(address)
            .starts_with('/');
        #[cfg(windows)]
        let ipc = address.starts_with(r"\\.\pipe\");
        #[cfg(not(any(unix, windows)))]
        let ipc = false;

        if ipc {
            return Ok(Self {
                base: Url::parse("http://localhost/")?,
                ipc: Some(address.strip_prefix("unix://").unwrap_or(address).into()),
                authorization: None,
            });
        }
        let base = Url::parse(address).map_err(|_| invalid())?;
        if !matches!(base.scheme(), "http" | "https")
            || base.host().is_none()
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
        {
            return Err(invalid());
        }
        let authorization = match secret.filter(|s| !s.is_empty()) {
            Some(token) => {
                let mut header = HeaderValue::from_str(&format!("Bearer {token}"))
                    .map_err(|_| MihomoError::config("Invalid characters in controller secret"))?;
                header.set_sensitive(true);
                Some(header)
            }
            None => None,
        };
        Ok(Self {
            base,
            ipc: None,
            authorization,
        })
    }

    pub fn url(&self, path: &[&str]) -> Result<Url> {
        let mut url = self.base.clone();
        {
            let mut segments = url.path_segments_mut().map_err(|_| invalid())?;
            segments.pop_if_empty();
            for part in path {
                if part.trim().is_empty() || matches!(*part, "." | "..") {
                    return Err(MihomoError::config(
                        "A name or connection ID cannot be blank, '.' or '..'",
                    ));
                }
                segments.push(part);
            }
        }
        Ok(url)
    }

    pub fn websocket_url(&self, resource: &str) -> Result<Url> {
        let mut url = self.url(&[resource])?;
        let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
        url.set_scheme(scheme).map_err(|_| invalid())?;
        Ok(url)
    }
}
