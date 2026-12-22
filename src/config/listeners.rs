use crate::{MihomoError, Result};
use serde::{Deserialize, Serialize};
use std::net::{SocketAddr, TcpListener, UdpSocket};
use yaml_serde::Value;

/// Common ports owned by the kernel. Keep the protocols separate: a switch
/// from HTTP to mixed on the same port needs a new UDP bind before handoff.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Listeners {
    tcp: Vec<String>,
    udp: Vec<String>,
}

impl Listeners {
    pub(super) fn from_profile(config: &Value) -> Result<Self> {
        let mut listeners = Self::default();
        let host = if config["allow-lan"].as_bool() == Some(true) {
            match &config["bind-address"] {
                Value::Null => "0.0.0.0",
                Value::String(s) if matches!(s.as_str(), "" | "*") => "0.0.0.0",
                Value::String(s) => s,
                _ => return Err(MihomoError::config("Invalid bind-address in the profile")),
            }
        } else {
            "127.0.0.1"
        };
        for key in [
            "port",
            "socks-port",
            "mixed-port",
            "redir-port",
            "tproxy-port",
        ] {
            let value = &config[key];
            let port = match value.as_u64() {
                None if value.is_null() => continue,
                Some(0) => continue,
                Some(port @ 1..=65535) => port,
                _ => return Err(MihomoError::config(format!("Expected {key} in 0-65535"))),
            };
            let addr = if host.parse::<std::net::Ipv6Addr>().is_ok() {
                format!("[{host}]:{port}")
            } else {
                format!("{host}:{port}")
            };
            if key != "port" {
                listeners.udp.push(addr.clone());
            }
            listeners.tcp.push(addr);
        }
        let dns = &config["dns"];
        if dns["enable"].as_bool() == Some(true) {
            if let Some(addr) = dns["listen"]
                .as_str()
                .filter(|a| !a.is_empty() && !a.ends_with(":0"))
            {
                let addr = bind_address(addr);
                listeners.udp.push(addr.clone());
                listeners.tcp.push(addr);
            }
        }
        Ok(listeners)
    }

    pub(super) fn add_controller(&mut self, bind: &str) {
        self.tcp.push(bind_address(bind));
    }

    /// A hostname can resolve to both ::1 and 127.0.0.1. A successful bind on
    /// just one of them does not tell us which service an API probe will reach.
    pub(crate) async fn resolve_and_check(&mut self) -> Result<()> {
        for addresses in [&mut self.tcp, &mut self.udp] {
            let mut resolved = Vec::with_capacity(addresses.len());
            for addr in addresses.drain(..) {
                if addr.parse::<SocketAddr>().is_ok() {
                    resolved.push(addr);
                    continue;
                }
                let mut ips: Vec<_> = tokio::net::lookup_host(&addr)
                    .await
                    .map_err(|err| {
                        MihomoError::config(format!("Cannot resolve listener {addr}: {err}"))
                    })?
                    .collect();
                if ips.is_empty() {
                    return Err(MihomoError::config(format!(
                        "No address for listener {addr}"
                    )));
                }
                ips.sort_unstable();
                ips.dedup();
                resolved.extend(ips.into_iter().map(|ip| ip.to_string()));
            }
            *addresses = resolved;
        }

        // All supported UDP listeners also require TCP. Check duplicates once.
        for (i, bind) in self.tcp.iter().enumerate() {
            if let Some(other) = self.tcp[..i]
                .iter()
                .find(|other| overlap(bind, other) == Some(true))
            {
                return Err(MihomoError::config(format!(
                    "Conflicting TCP listeners in profile: {other} and {bind}"
                )));
            }
        }
        Ok(())
    }

    pub(super) fn check_available(&self, active: &Self) -> Result<()> {
        probe("TCP", &self.tcp, &active.tcp, |addr| {
            TcpListener::bind(addr)
        })?;
        probe("UDP", &self.udp, &active.udp, |addr| UdpSocket::bind(addr))
    }
}

fn bind_address(bind: &str) -> String {
    if bind.starts_with(':') {
        format!("0.0.0.0{bind}")
    } else {
        bind.to_owned()
    }
}

fn probe<T>(
    protocol: &str,
    addresses: &[String],
    active: &[String],
    bind: impl Fn(&str) -> std::io::Result<T>,
) -> Result<()> {
    // Keep all binds alive together to catch OS-specific dual-stack conflicts.
    let mut sockets = Vec::new();
    for addr in addresses {
        // A wildcard may still belong to the outgoing kernel.
        if active
            .iter()
            .any(|other| overlap(addr, other) != Some(false))
        {
            continue;
        }
        sockets.push(bind(addr).map_err(|err| {
            std::io::Error::new(
                err.kind(),
                format!("Cannot listen on {protocol} {addr}: {err}"),
            )
        })?);
    }
    Ok(())
}

// Return None when the OS has to resolve aliases or dual-stack behavior.
fn overlap(first: &str, second: &str) -> Option<bool> {
    if first.eq_ignore_ascii_case(second) {
        return Some(true);
    }
    if first.rsplit(':').next() != second.rsplit(':').next() {
        return Some(false);
    }
    let a = first.parse::<SocketAddr>().ok()?;
    let b = second.parse::<SocketAddr>().ok()?;
    let wildcard = a.ip().is_unspecified() || b.ip().is_unspecified();
    if wildcard && a.is_ipv4() != b.is_ipv4() {
        return None;
    }
    Some(a.ip() == b.ip() || wildcard)
}
