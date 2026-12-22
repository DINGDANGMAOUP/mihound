use super::Listeners;
use crate::{ErrorCode, MihomoClient, MihomoError, Result};
use std::path::{Path, PathBuf};
use url::Url;
use yaml_serde::Value;

/// The launcher's view of the selected profile. Never serialize credentials.
#[derive(PartialEq, Eq)]
pub(crate) struct RuntimeConfig {
    pub address: Option<String>,
    secret: Option<String>,
    pub listeners: Listeners,
    socket: Option<PathBuf>,
}

fn invalid(field: &str) -> MihomoError {
    MihomoError::config_with_code(
        ErrorCode::InvalidExternalController,
        format!("Invalid {field} in the profile"),
    )
}

pub(crate) fn parse_yaml(content: &str) -> Result<Value> {
    let profile = yaml_serde::from_str(content).map_err(MihomoError::yaml)?;
    match profile {
        Value::Mapping(_) => Ok(profile),
        _ => Err(MihomoError::config(
            "Expected a YAML mapping for a mihomo profile",
        )),
    }
}

fn profile_secret(profile: &Value, text: &str) -> Result<Option<String>> {
    match &profile["secret"] {
        Value::Null => Ok(None),
        Value::String(s) => Ok((!s.is_empty()).then(|| s.clone())),
        Value::Bool(_) | Value::Number(_) => {
            // Go decodes into a string. Formatting a parsed number would lose
            // leading zeros, hexadecimal notation or the original exponent.
            #[derive(serde::Deserialize)]
            struct Credential {
                secret: String,
            }
            yaml_serde::from_str::<Credential>(text)
                .map(|field| Some(field.secret))
                .map_err(|_| MihomoError::config("Quote the inherited secret in the profile"))
        }
        _ => Err(MihomoError::config(
            "Expected a scalar secret in the profile",
        )),
    }
}

impl RuntimeConfig {
    pub async fn load(path: &Path, data_dir: Option<&Path>) -> Result<Self> {
        let text = super::read_profile(path).await?;
        let dir = data_dir
            .or_else(|| path.parent())
            .ok_or_else(|| MihomoError::config("Missing configuration directory"))?;
        let (_, config) = Self::parse(text, dir).await?;
        Ok(config)
    }

    // Keep the exact input bytes for staging or rollback. Parsing and dropping
    // the YAML tree can take an entire frame on a desktop event loop.
    pub async fn parse(text: String, data_dir: &Path) -> Result<(String, Self)> {
        let dir = data_dir.to_owned();
        tokio::task::spawn_blocking(move || {
            let config = Self::from_yaml(&text, &dir)?;
            Ok((text, config))
        })
        .await
        .map_err(std::io::Error::other)?
    }

    fn from_yaml(text: &str, data_dir: &Path) -> Result<Self> {
        let mut config = parse_yaml(text)?;
        config.apply_merge().map_err(MihomoError::yaml)?;
        let field = |key: &str| -> Result<Option<&str>> {
            match config.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(value)) => Ok((!value.is_empty()).then_some(value)),
                _ => Err(invalid(key)),
            }
        };

        let socket = field("external-controller-unix")?.map(|s| data_dir.join(s));
        #[cfg(unix)]
        let mut address = socket
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned());
        #[cfg(windows)]
        let mut address = match field("external-controller-pipe")? {
            Some(pipe) if pipe.starts_with(r"\\.\pipe\") => Some(pipe.to_owned()),
            Some(_) => return Err(invalid("external-controller-pipe")),
            None => None,
        };

        let mut listeners = Listeners::from_profile(&config)?;
        for (key, scheme) in [
            ("external-controller-tls", "https"),
            ("external-controller", "http"),
        ] {
            if let Some(bind) = field(key)? {
                let endpoint = tcp_endpoint(bind, scheme).ok_or_else(|| invalid(key))?;
                address.get_or_insert(endpoint);
                listeners.add_controller(bind);
            }
        }
        let secret = profile_secret(&config, text)?;
        Ok(Self {
            address,
            secret,
            listeners,
            socket,
        })
    }

    pub fn client(&self) -> Result<MihomoClient> {
        let address = self
            .address
            .as_deref()
            .ok_or(MihomoError::ControllerDisabled)?;
        MihomoClient::new(address, self.secret.clone())
    }

    /// During a restart the old kernel still owns its listeners. Once stopped,
    /// pass empty exclusions and check every address again before spawning.
    pub fn check_available(
        &self,
        active: &Listeners,
        active_controller: Option<&str>,
    ) -> Result<()> {
        // mihomo unlinks this path before binding. Never let it unlink an existing entry.
        if let Some(path) = self
            .socket
            .as_deref()
            .filter(|path| Some(*path) != active_controller.map(Path::new))
        {
            match path.symlink_metadata() {
                Ok(_) => {
                    return Err(MihomoError::Service(format!(
                        "Controller socket path '{}' is already in use",
                        path.display()
                    )))
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        #[cfg(windows)]
        if let Some(pipe) = self
            .address
            .as_deref()
            .filter(|v| v.starts_with(r"\\.\pipe\") && Some(*v) != active_controller)
        {
            tokio::net::windows::named_pipe::ServerOptions::new()
                .first_pipe_instance(true)
                .create(pipe)?;
        }
        self.listeners.check_available(active)
    }
}

// mihomo passes these addresses to net.Listen, so profiles contain host:port,
// while explicit SDK addresses can also contain a reverse-proxy prefix.
fn tcp_endpoint(bind: &str, scheme: &str) -> Option<String> {
    let (host, port) = bind.rsplit_once(':')?;
    let port = port.parse::<u16>().ok().filter(|p| *p != 0)?;
    let host = match host {
        "" | "0.0.0.0" => "127.0.0.1",
        "[::]" => "[::1]",
        other => other,
    };
    if host.contains(['@', '/', '?', '#', '\\']) {
        return None;
    }
    let url = Url::parse(&format!("{scheme}://{host}:{port}")).ok()?;
    Some(url.as_str().trim_end_matches('/').to_owned())
}
