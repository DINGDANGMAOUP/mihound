use crate::usage;
use clap::Args;
use mihound::{MihomoClient, MihomoHome, RunRecord, ServiceManager};
use std::env;

#[derive(Args)]
pub struct ControllerOptions {
    #[arg(long, global = true, help = "Live API URL, Unix socket or named pipe")]
    pub controller: Option<String>,

    #[arg(
        long,
        global = true,
        value_name = "NAME",
        help = "Name of the environment variable holding the secret for --controller"
    )]
    pub secret_env: Option<String>,
}

pub struct Target {
    pub client: MihomoClient,
    managed: Option<(ServiceManager, RunRecord)>,
}

impl ControllerOptions {
    /// A Home can preflight its editable source. An explicit target only
    /// knows the kernel's original path and must never receive a local file.
    pub async fn reload(&self) -> anyhow::Result<()> {
        match self.explicit_client()? {
            Some(client) => {
                client
                    .reload_config(mihound::ReloadSource::Original)
                    .await?
            }
            None => MihomoHome::from_env()?.service().reload().await?,
        }
        Ok(())
    }

    /// Pick the address and its matching credential together. Never fall back on failure.
    fn explicit_client(&self) -> anyhow::Result<Option<MihomoClient>> {
        let client = if let Some(address) = &self.controller {
            let secret = self
                .secret_env
                .as_deref()
                .map(|name| {
                    env::var(name).map_err(|error| match error {
                        env::VarError::NotPresent => usage(
                            "Variable not found. Pass the name of an exported variable to --secret-env",
                        ),
                        env::VarError::NotUnicode(_) => {
                            usage("The variable named by --secret-env must contain UTF-8")
                        }
                    })
                })
                .transpose()?;
            MihomoClient::new(address, secret)
        } else if env::var_os("MIHOMO_CONTROLLER").is_some() {
            MihomoClient::from_env()
        } else {
            if env::var_os("MIHOMO_SECRET").is_some() {
                return Err(usage("MIHOMO_SECRET requires MIHOMO_CONTROLLER"));
            }
            return Ok(None);
        }
        .map_err(|err| usage(err.to_string()))?;
        Ok(Some(client))
    }

    pub async fn resolve(&self) -> anyhow::Result<Target> {
        if let Some(client) = self.explicit_client()? {
            return Ok(Target {
                client,
                managed: None,
            });
        }
        let service = MihomoHome::from_env()?.service();
        let active = service.attach().await?;
        Ok(Target {
            client: active.client,
            managed: Some((service, active.record)),
        })
    }
}

impl Target {
    /// Re-resolve a managed target after selection or an interactive prompt.
    pub async fn confirmed_client(self) -> anyhow::Result<MihomoClient> {
        let Some((service, expected)) = self.managed else {
            return Ok(self.client);
        };
        Ok(service.client_for(&expected).await?)
    }
}
