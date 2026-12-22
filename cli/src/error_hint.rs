use mihound::{ErrorCode, MihomoError, Operation};

pub(crate) const LEGACY_HINT: &str = "For live queries, use --controller <URL> and add --secret-env <NAME> if authentication is enabled.\n\
    Before switching, check `mihound version current`, `mihound config current` and `mihound config check`.\n\
    Pause any old supervisor, then run `mihound service restart` without --current. This interrupts connections.";

pub fn format_cli_error(error: &anyhow::Error) -> String {
    let mut message = format!("Error: {error}");
    let Some(cause) = error.downcast_ref::<MihomoError>() else {
        return message;
    };
    if error.chain().next().is_some_and(|e| !e.is::<MihomoError>()) {
        message.push_str(&format!(" ({cause})"));
    }
    if let Some((line, column)) = cause.yaml_location() {
        message.push_str(&format!(" at line {line}, column {column}"));
    }
    let hint = match cause {
        MihomoError::NoKernelSelected => "Run `version update` or `version use <VERSION>`.",
        MihomoError::AlreadyRunning => "Use `service status` to inspect the running kernel.",
        MihomoError::LegacyService { .. } => LEGACY_HINT,
        MihomoError::NotRunning => "Run `service start` or use --controller for an existing endpoint.",
        MihomoError::ServiceChanged => "Refresh the current service and select the target again.",
        MihomoError::RestartRequired => "Use `service restart --current` for the running source or `service restart` for the next selection.",
        MihomoError::NotReady { .. } => "Inspect `service status` before another start. Use `service stop` to stop the tracked process.",
        MihomoError::Restart { .. } => "Use `service status` to check whether a replacement is running before recovery.",
        MihomoError::ProfileRejected(_) | MihomoError::Yaml(_) => "Repeat `config check` with the same input and --details in a private terminal. Details may contain credentials.",
        MihomoError::Decode { .. } => {
            "Check the controller address, reverse proxy path and kernel version."
        }
        MihomoError::AmbiguousProxy(_) => {
            "Use `proxy list` to check sources, then specify --provider <NAME> or --global."
        }
        MihomoError::Config(detail) | MihomoError::Version(detail) => match detail.code {
            Some(ErrorCode::InvalidExternalController) => {
                "Use a host:port listener in YAML or a full URL or IPC path with --controller."
            }
            Some(ErrorCode::InvalidProfileName) => {
                "Use a name like work, without a YAML extension, path separators or surrounding spaces."
            }
            Some(ErrorCode::InvalidVersion) => "Use a release tag or a supported channel.",
            _ => return message,
        },
        MihomoError::Status {
            status: 401 | 403, ..
        } => {
            "Check the controller and secret. Pair --controller with --secret-env <NAME>, or MIHOMO_CONTROLLER with MIHOMO_SECRET. Restart after changing a managed secret."
        }
        MihomoError::Status {
            operation: Operation::SwitchProxy,
            status: 400,
            ..
        } => {
            "Check the exact member name with `proxy show <GROUP>` and whether the group allows switching."
        }
        MihomoError::Status {
            operation: Operation::ResetProxy,
            status: 400,
            ..
        } => {
            "Only automatic groups can be reset. Use `proxy switch` for a Selector."
        }
        MihomoError::Status {
            operation: Operation::TestDelay,
            status: 504,
            ..
        } => "The delay measurement timed out. Try a longer --timeout or a different --url.",
        MihomoError::Status {
            operation: Operation::TestDelay,
            status: 503,
            ..
        } => "The kernel could not measure this route. Compare the same node with a known working --url. For IPv6, check the outbound route as well as DNS.",
        MihomoError::Status {
            operation: Operation::UpdateRuleProvider, status: 404, ..
        } => "Use `rule providers` to find the exact rule set name.",
        MihomoError::Status {
            operation: Operation::GetProxyProvider | Operation::UpdateProxyProvider | Operation::CheckProxyProvider,
            status: 404, ..
        } => "Use `proxy providers` to find the exact provider name.",
        MihomoError::Status {
            operation: Operation::SwitchProxy | Operation::ResetProxy | Operation::GetProxy | Operation::TestDelay,
            status: 404,
            ..
        } => {
            "Use `proxy groups` or `proxy list` to find the exact name."
        }
        MihomoError::Request {
            operation:
                Operation::SwitchProxy
                | Operation::ResetProxy
                | Operation::PatchConfig
                | Operation::UpdateProxyProvider
                | Operation::UpdateRuleProvider
                | Operation::CheckProxyProvider
                | Operation::ReloadConfig
                | Operation::CloseConnection
                | Operation::CloseAllConnections,
            ..
        } => "The outcome is unknown. Query the current state before trying again.",
        MihomoError::RateLimited { .. } => {
            "Use `version list` to find an installed kernel and `version use <VERSION>` to select it offline."
        }
        MihomoError::Http(source) if source.is_timeout() => {
            "The GitHub request timed out. Check network access before retrying."
        }
        MihomoError::Request { source, .. } if source.is_timeout() => {
            "The controller timed out. Check the address and service status."
        }
        MihomoError::Request { source, .. } if source.is_connect() => {
            "Cannot connect. Check the controller address, service and TLS certificate."
        }
        _ => return message,
    };
    format!("{message}\n{hint}")
}
