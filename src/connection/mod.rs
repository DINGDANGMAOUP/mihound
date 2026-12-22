//! Connection snapshots, local filtering and explicit close requests.
use crate::core::types::deserialize_null_as_empty_vec;
use crate::rule::matches_rule_type;
use crate::{MihomoClient, MihomoError, Operation, Result};
use futures_util::{stream, StreamExt};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use std::net::IpAddr;

/// One active connection as observed in a snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Connection {
    /// Full controller-assigned ID required by `close_connection`.
    pub id: String,
    /// Transport, address and process information.
    #[serde(default)]
    pub metadata: ConnectionMetadata,
    /// Bytes uploaded on this connection.
    #[serde(default)]
    pub upload: u64,
    /// Bytes downloaded on this connection.
    #[serde(default)]
    pub download: u64,
    /// Start timestamp supplied by the controller.
    #[serde(default)]
    pub start: String,
    /// Proxy chain in the order reported by the controller.
    #[serde(default, deserialize_with = "deserialize_null_as_empty_vec")]
    pub chains: Vec<String>,
    /// Source names in the same order as [`Self::chains`]. Empty entries are
    /// unqualified. Use [`Self::hops`] to also support older responses.
    #[serde(
        rename = "providerChains",
        default,
        deserialize_with = "deserialize_null_as_empty_vec"
    )]
    pub provider_chains: Vec<String>,
    /// Name of the matched routing rule.
    #[serde(default)]
    pub rule: String,
    /// Value that matched the routing rule.
    #[serde(rename = "rulePayload")]
    #[serde(default)]
    pub rule_payload: String,
}

impl Connection {
    /// Pair every route name with its optional provider in kernel order.
    /// A missing provider list leaves all hops visible.
    pub fn hops(&self) -> impl Iterator<Item = (&str, Option<&str>)> {
        self.chains.iter().enumerate().map(|(index, name)| {
            let provider = self
                .provider_chains
                .get(index)
                .map(String::as_str)
                .filter(|s| !s.is_empty());
            (name.as_str(), provider)
        })
    }
}

/// Endpoint information. Fields unavailable to the controller are empty strings.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
#[non_exhaustive]
pub struct ConnectionMetadata {
    /// Transport protocol such as TCP or UDP.
    pub network: String,
    /// Inbound connection type.
    #[serde(rename = "type")]
    pub connection_type: String,
    /// Source address reported by mihomo.
    #[serde(rename = "sourceIP")]
    pub source_ip: String,
    /// Destination address, which may be absent before resolution.
    #[serde(rename = "destinationIP")]
    pub destination_ip: String,
    /// Source port in its wire representation.
    pub source_port: String,
    /// Destination port in its wire representation.
    pub destination_port: String,
    /// Requested host name.
    pub host: String,
    /// DNS handling mode.
    pub dns_mode: String,
    /// Executable name, if the controller identified the process.
    pub process: String,
    /// Path of the originating process when available.
    pub process_path: String,
    /// Explicit proxy override, if any.
    pub special_proxy: String,
}

/// Full connection list and service-wide traffic counters at a point in time.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ConnectionSnapshot {
    /// Total downloaded bytes, including connections outside the current filter.
    #[serde(rename = "downloadTotal")]
    #[serde(default)]
    pub download_total: u64,
    /// Total uploaded bytes, including connections outside the current filter.
    #[serde(rename = "uploadTotal")]
    #[serde(default)]
    pub upload_total: u64,
    /// Active connections. A null list from the kernel becomes an empty vector.
    #[serde(default, deserialize_with = "deserialize_null_as_empty_vec")]
    pub connections: Vec<Connection>,
}

/// Choose one rule matching policy for both inspection and batch operations.
#[derive(Debug, Clone, Copy)]
pub enum RuleMatch<'a> {
    /// A complete profile or controller type, as in [`crate::Rule::matches_type`].
    Type(&'a str),
    /// A case-sensitive substring of the controller's rule name.
    Contains(&'a str),
}

/// Non-empty filters are combined with AND. Host matches a name or destination IP.
#[derive(Debug, Default, Clone, Copy)]
pub struct ConnectionFilter<'a> {
    /// A complete IP literal matches the destination IP or a numeric host exactly.
    /// IPv6 accepts brackets and equivalent spellings. Other text matches a
    /// case-sensitive substring of the host name or destination IP.
    pub host: Option<&'a str>,
    /// Exact client IP address. Connections with no reported address do not match.
    pub source_ip: Option<IpAddr>,
    /// Complete inbound type, ignoring ASCII case, e.g. `HTTPS` or `Socks5`.
    pub connection_type: Option<&'a str>,
    /// Substring of the process name or path.
    pub process: Option<&'a str>,
    /// Match a complete rule type or explicitly opt into a substring search.
    pub rule: Option<RuleMatch<'a>>,
    /// Exact payload of the matched rule, for example a rule set name.
    pub rule_payload: Option<&'a str>,
    /// Exact, case-sensitive node, group or action name anywhere in the chain.
    pub chain: Option<&'a str>,
    /// Exact provider. With `chain`, both must match the same hop.
    pub provider: Option<&'a str>,
}

fn ip_literal(value: &str) -> Option<IpAddr> {
    match value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
        Some(v6) => v6.parse().ok().map(IpAddr::V6),
        None => value.parse().ok(),
    }
}

impl ConnectionFilter<'_> {
    fn matches(self, connection: &Connection, host_ip: Option<IpAddr>) -> bool {
        let meta = &connection.metadata;
        let host_matches = match host_ip {
            Some(ip) => {
                ip_literal(&meta.destination_ip) == Some(ip) || ip_literal(&meta.host) == Some(ip)
            }
            None => self
                .host
                .is_none_or(|text| meta.host.contains(text) || meta.destination_ip.contains(text)),
        };
        host_matches
            && self
                .source_ip
                .is_none_or(|ip| meta.source_ip.parse::<IpAddr>() == Ok(ip))
            && self
                .connection_type
                .is_none_or(|kind| meta.connection_type.eq_ignore_ascii_case(kind))
            && self
                .process
                .is_none_or(|name| meta.process.contains(name) || meta.process_path.contains(name))
            && self.rule.is_none_or(|rule| match rule {
                RuleMatch::Type(name) => {
                    matches_rule_type(&connection.rule, &connection.rule_payload, name)
                }
                RuleMatch::Contains(text) => connection.rule.contains(text),
            })
            && self
                .rule_payload
                .is_none_or(|value| value == connection.rule_payload)
            && match (self.chain, self.provider) {
                (None, None) => true,
                (chain, provider) => connection.hops().any(|(name, source)| {
                    chain.is_none_or(|target| target == name)
                        && provider.is_none_or(|p| Some(p) == source)
                }),
            }
    }
}

impl ConnectionSnapshot {
    /// Select connections locally. Totals always refer to the complete snapshot.
    pub fn matching<'snapshot: 'filter, 'filter>(
        &'snapshot self,
        filter: ConnectionFilter<'filter>,
    ) -> Result<impl Iterator<Item = &'snapshot Connection> + 'filter> {
        let rule_text = filter.rule.map(|rule| match rule {
            RuleMatch::Type(text) | RuleMatch::Contains(text) => text,
        });
        for value in [
            filter.host,
            filter.connection_type,
            filter.process,
            rule_text,
            filter.rule_payload,
            filter.chain,
            filter.provider,
        ]
        .into_iter()
        .flatten()
        {
            if value.trim().is_empty() {
                return Err(MihomoError::config("Connection filters cannot be blank"));
            }
        }
        let host_ip = filter.host.and_then(ip_literal);
        Ok(self
            .connections
            .iter()
            .filter(move |c| filter.matches(c, host_ip)))
    }
}

/// A successful DELETE acknowledges the request, even for an ID that has disappeared.
#[derive(Debug)]
pub enum CloseOutcome {
    /// The controller acknowledged the request.
    Accepted,
    /// The SDK rejected an invalid ID or the controller returned a client error.
    Rejected(MihomoError),
    /// No definitive result. Refresh the snapshot before retrying.
    Unknown(MihomoError),
}

impl MihomoClient {
    /// Fetch the current connection list with its original totals.
    pub async fn get_connections(&self) -> Result<ConnectionSnapshot> {
        Self::decode(
            self.request(Method::GET, &["connections"])?,
            Operation::GetConnections,
        )
        .await
    }

    /// Request closure of all connections present when the controller handles the request.
    pub async fn close_all_connections(&self) -> Result<()> {
        Self::send(
            self.request(Method::DELETE, &["connections"])?,
            Operation::CloseAllConnections,
        )
        .await?;
        Ok(())
    }

    /// Submit one complete connection ID. Acknowledgment cannot prove the ID still existed.
    pub async fn close_connection(&self, id: &str) -> Result<()> {
        Self::send(
            self.request(Method::DELETE, &["connections", id])?,
            Operation::CloseConnection,
        )
        .await?;
        Ok(())
    }

    /// Submit a batch of owned or borrowed IDs, with up to eight requests in flight.
    /// Return every outcome in the same order as the input.
    pub async fn close_many(
        &self,
        ids: impl IntoIterator<Item = impl Into<String>>,
    ) -> Vec<(String, CloseOutcome)> {
        // Resolve borrowed IDs before awaiting. Each owned string moves into
        // its outcome, and the future can also run in a spawned task.
        let ids: Vec<String> = ids.into_iter().map(Into::into).collect();
        stream::iter(ids)
            .map(|id| async move {
                let outcome = match self.close_connection(&id).await {
                    Ok(()) => CloseOutcome::Accepted,
                    Err(
                        error @ (MihomoError::Config(_)
                        | MihomoError::Status {
                            status: 400..=499, ..
                        }),
                    ) => CloseOutcome::Rejected(error),
                    Err(error) => CloseOutcome::Unknown(error),
                };
                (id, outcome)
            })
            .buffered(8)
            .collect()
            .await
    }
}
