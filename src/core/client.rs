//! Reusable HTTP and WebSocket connections to a single controller.

mod endpoint;
mod stream;

use super::types::{
    ControllerConfig, MemoryData, ReloadSource, RoutingMode, RuntimePatch, Version,
};
use super::{Diagnostic, MihomoError, Operation, Result};
use endpoint::Endpoint;
use futures_util::TryStreamExt;
use reqwest::{header::AUTHORIZATION, Client, Method, RequestBuilder, Response};
use serde::de::DeserializeOwned;
use serde_json::json;
use std::time::Duration;
use tokio::io::AsyncBufReadExt;
use tokio_util::io::StreamReader;

pub use stream::Subscription;

/// Deadlines when creating a [`MihomoClient`]. All default to ten seconds.
#[derive(Debug, Clone, Copy)]
pub struct ClientOptions {
    /// Time to establish an HTTP connection.
    pub connect_timeout: Duration,
    /// Entire ordinary HTTP request, including the response body. Delay probes
    /// use the requested measurement timeout plus a transport allowance instead.
    pub request_timeout: Duration,
    /// Connection and WebSocket upgrade only. Open streams have no time limit.
    pub ws_connect_timeout: Duration,
}

impl Default for ClientOptions {
    fn default() -> Self {
        let timeout = Duration::from_secs(10);
        Self {
            connect_timeout: timeout,
            request_timeout: timeout,
            ws_connect_timeout: timeout,
        }
    }
}

// Preserve the HTTP status even if a proxy returns HTML or the body is truncated.
async fn controller_message(mut response: Response) -> Option<Diagnostic> {
    #[derive(serde::Deserialize)]
    struct Message {
        message: String,
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len() + chunk.len() > 16 * 1024 {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    let message = serde_json::from_slice::<Message>(&body).ok()?.message;
    (!message.is_empty()).then(|| Diagnostic::new(message))
}

/// Reusable, authenticated client for one mihomo controller.
#[derive(Clone)]
pub struct MihomoClient {
    http: Client,
    endpoint: Endpoint,
    ws_connect_timeout: Duration,
}

impl MihomoClient {
    /// Connect to the existing controller named by `MIHOMO_CONTROLLER`, with
    /// an optional `MIHOMO_SECRET`. Never reads local files or starts a kernel.
    /// Use `MihomoHome::client` with the `local` feature for a managed process.
    pub fn from_env() -> Result<Self> {
        use std::env::{var, VarError};
        let address = var("MIHOMO_CONTROLLER").map_err(|error| match error {
            VarError::NotPresent => {
                MihomoError::config("Set MIHOMO_CONTROLLER to the controller URL or IPC path")
            }
            VarError::NotUnicode(_) => MihomoError::config("MIHOMO_CONTROLLER must contain UTF-8"),
        })?;
        let secret = match var("MIHOMO_SECRET") {
            Ok(secret) => Some(secret),
            Err(VarError::NotPresent) => None,
            Err(VarError::NotUnicode(_)) => {
                return Err(MihomoError::config("MIHOMO_SECRET must contain UTF-8"))
            }
        };
        Self::new(&address, secret)
    }

    /// Connect via HTTP(S), a local Unix socket, or a Windows named pipe.
    /// IPC uses operating-system access controls and never sends the secret.
    pub fn new(address: &str, secret: Option<String>) -> Result<Self> {
        Self::with_options(address, secret, ClientOptions::default())
    }

    /// Customize transport deadlines without changing the endpoint or retry behavior.
    pub fn with_options(
        address: &str,
        secret: Option<String>,
        options: ClientOptions,
    ) -> Result<Self> {
        let endpoint = Endpoint::new(address, secret)?;
        let mut builder = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(options.connect_timeout)
            .timeout(options.request_timeout);
        if let Some(path) = &endpoint.ipc {
            #[cfg(unix)]
            {
                builder = builder.unix_socket(path.clone());
            }
            #[cfg(windows)]
            {
                builder = builder.windows_named_pipe(path.clone().into_os_string());
            }
        }
        Ok(Self {
            http: builder.build()?,
            endpoint,
            ws_connect_timeout: options.ws_connect_timeout,
        })
    }

    pub(crate) fn request(&self, method: Method, path: &[&str]) -> Result<RequestBuilder> {
        let mut request = self.http.request(method, self.endpoint.url(path)?);
        if let Some(auth) = &self.endpoint.authorization {
            request = request.header(AUTHORIZATION, auth.clone());
        }
        Ok(request)
    }

    pub(crate) async fn send(request: RequestBuilder, operation: Operation) -> Result<Response> {
        let response = request
            .send()
            .await
            .map_err(|e| MihomoError::request(operation, e))?;
        if !response.status().is_success() {
            return Err(MihomoError::Status {
                operation,
                status: response.status().as_u16(),
                diagnostic: controller_message(response).await,
            });
        }
        Ok(response)
    }

    pub(crate) async fn decode<T: DeserializeOwned>(
        request: RequestBuilder,
        operation: Operation,
    ) -> Result<T> {
        let body = Self::send(request, operation)
            .await?
            .bytes()
            .await
            .map_err(|e| MihomoError::request(operation, e))?;
        Self::parse_response(&body, operation)
    }

    fn parse_response<T: DeserializeOwned>(body: &[u8], operation: Operation) -> Result<T> {
        serde_json::from_slice(body).map_err(|error| MihomoError::Decode {
            operation,
            diagnostic: Diagnostic::new(error.to_string()),
        })
    }

    /// Fetch the kernel build and the flags reported by `/version`.
    pub async fn get_version(&self) -> Result<Version> {
        Self::decode(
            self.request(Method::GET, &["version"])?,
            Operation::GetVersion,
        )
        .await
    }

    /// Read the live routing mode and proxy ports, independently of any local profile.
    pub async fn get_config(&self) -> Result<ControllerConfig> {
        Self::decode(
            self.request(Method::GET, &["configs"])?,
            Operation::GetConfig,
        )
        .await
    }

    /// Change only the running routing mode. The profile on disk is unchanged.
    /// A reload or restart may restore the mode declared in the profile.
    /// Success means the controller accepted the change. Read [`Self::get_config`]
    /// to display the current mode.
    pub async fn set_mode(&self, mode: RoutingMode) -> Result<()> {
        self.patch_config(RuntimePatch {
            mode: Some(mode),
            ..Default::default()
        })
        .await
    }

    /// Apply the supplied runtime fields in one PATCH without writing a file.
    /// Success means accepted. Read [`Self::get_config`] and use [`RuntimePatch::matches`]
    /// or [`RuntimePatch::unconfirmed_fields`] to verify the effective settings.
    /// A failed read should not repeat the write.
    pub async fn patch_config(&self, patch: RuntimePatch) -> Result<()> {
        if patch == RuntimePatch::default() {
            return Err(MihomoError::config("Specify at least one runtime setting"));
        }
        let request = self.request(Method::PATCH, &["configs"])?.json(&patch);
        Self::send(request, Operation::PatchConfig).await?;
        Ok(())
    }

    /// Ask the controller to apply a configuration with `force=true`. This can
    /// recreate proxy listeners. Success does not imply new controller credentials.
    /// Only [`ReloadSource::Yaml`] transmits configuration contents.
    /// Use `ServiceManager::reload` for edits to a managed service's source file.
    pub async fn reload_config(&self, source: ReloadSource<'_>) -> Result<()> {
        let body = match source {
            ReloadSource::Original => json!({}),
            ReloadSource::Path(path) if !path.trim().is_empty() => json!({"path": path}),
            ReloadSource::Yaml(yaml) if !yaml.trim().is_empty() => json!({"payload": yaml}),
            _ => return Err(MihomoError::config("Specify a non-empty reload source")),
        };
        let request = self
            .request(Method::PUT, &["configs"])?
            .query(&[("force", "true")])
            .json(&body);
        Self::send(request, Operation::ReloadConfig).await?;
        Ok(())
    }

    /// Read one sample from mihomo's continuous JSON lines response.
    /// The kernel sends an initial zero before it starts sampling.
    pub async fn get_memory(&self) -> Result<MemoryData> {
        let request = self.request(Method::GET, &["memory"])?;
        let response = Self::send(request, Operation::GetMemory).await?;
        let chunks = response.bytes_stream().map_err(|e| {
            let kind = if e.is_timeout() {
                std::io::ErrorKind::TimedOut
            } else {
                std::io::ErrorKind::Other
            };
            std::io::Error::new(kind, e.without_url())
        });
        let mut lines = StreamReader::new(chunks).lines();
        let line = lines
            .next_line()
            .await?
            .ok_or_else(|| MihomoError::Service("Memory stream closed without a sample".into()))?;
        let sample: MemoryData = Self::parse_response(line.as_bytes(), Operation::GetMemory)?;
        if sample.in_use == 0 {
            if let Some(line) = lines.next_line().await? {
                return Self::parse_response(line.as_bytes(), Operation::GetMemory);
            }
        }
        Ok(sample)
    }
}
