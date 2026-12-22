//! Connection snapshots, local filtering and explicit close requests.
use crate::core::types::deserialize_null_as_empty_vec;
use crate::{MihomoClient, MihomoError, Operation, Result};
use reqwest::Method;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Connection {
    pub id: String,
    #[serde(default)]
    pub metadata: ConnectionMetadata,
    #[serde(default)]
    pub upload: u64,
    #[serde(default)]
    pub download: u64,
    #[serde(default)]
    pub start: String,
    #[serde(default, deserialize_with = "deserialize_null_as_empty_vec")]
    pub chains: Vec<String>,
    #[serde(default)]
    pub rule: String,
    #[serde(rename = "rulePayload")]
    #[serde(default)]
    pub rule_payload: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ConnectionMetadata {
    #[serde(default)]
    pub network: String,
    #[serde(rename = "type")]
    #[serde(default)]
    pub connection_type: String,
    #[serde(rename = "sourceIP")]
    #[serde(default)]
    pub source_ip: String,
    #[serde(rename = "destinationIP")]
    #[serde(default)]
    pub destination_ip: String,
    #[serde(rename = "sourcePort")]
    #[serde(default)]
    pub source_port: String,
    #[serde(rename = "destinationPort")]
    #[serde(default)]
    pub destination_port: String,
    #[serde(default)]
    pub host: String,
    #[serde(rename = "dnsMode")]
    #[serde(default)]
    pub dns_mode: String,
    #[serde(rename = "processPath")]
    #[serde(default)]
    pub process_path: String,
    #[serde(rename = "specialProxy")]
    #[serde(default)]
    pub special_proxy: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionSnapshot {
    #[serde(rename = "downloadTotal")]
    #[serde(default)]
    pub download_total: u64,
    #[serde(rename = "uploadTotal")]
    #[serde(default)]
    pub upload_total: u64,
    #[serde(default, deserialize_with = "deserialize_null_as_empty_vec")]
    pub connections: Vec<Connection>,
}

/// Non-empty filters are combined with AND. Host matches a name or destination IP.
#[derive(Debug, Default, Clone, Copy)]
pub struct ConnectionFilter<'a> {
    pub host: Option<&'a str>,
    pub process: Option<&'a str>,
    pub rule: Option<&'a str>,
}

impl ConnectionSnapshot {
    /// Select connections locally. Totals always refer to the complete snapshot.
    pub fn matching<'a>(
        &'a self,
        filter: ConnectionFilter<'a>,
    ) -> Result<impl Iterator<Item = &'a Connection>> {
        for value in [filter.host, filter.process, filter.rule]
            .into_iter()
            .flatten()
        {
            if value.trim().is_empty() {
                return Err(MihomoError::config("Connection filters cannot be blank"));
            }
        }
        Ok(self.connections.iter().filter(move |connection| {
            let meta = &connection.metadata;
            filter
                .host
                .is_none_or(|host| meta.host.contains(host) || meta.destination_ip.contains(host))
                && filter
                    .process
                    .is_none_or(|name| meta.process_path.contains(name))
                && filter
                    .rule
                    .is_none_or(|rule| connection.rule.contains(rule))
        }))
    }
}

/// A successful DELETE acknowledges the request, even for an ID that has disappeared.
#[derive(Debug)]
pub enum CloseOutcome {
    Accepted,
    Rejected(MihomoError),
    Unknown(MihomoError),
}

impl MihomoClient {
    pub async fn get_connections(&self) -> Result<ConnectionSnapshot> {
        Self::decode(
            self.request(Method::GET, &["connections"])?,
            Operation::GetConnections,
        )
        .await
    }

    pub async fn close_all_connections(&self) -> Result<()> {
        Self::send(
            self.request(Method::DELETE, &["connections"])?,
            Operation::CloseAllConnections,
        )
        .await?;
        Ok(())
    }

    pub async fn close_connection(&self, id: &str) -> Result<()> {
        Self::send(
            self.request(Method::DELETE, &["connections", id])?,
            Operation::CloseConnection,
        )
        .await?;
        Ok(())
    }

    /// Submit exactly the supplied IDs, preserving order and every outcome.
    pub async fn close_many<'a>(
        &self,
        ids: impl IntoIterator<Item = &'a str>,
    ) -> Vec<(String, CloseOutcome)> {
        let mut results = Vec::new();
        for id in ids {
            let outcome = match self.close_connection(id).await {
                Ok(()) => CloseOutcome::Accepted,
                Err(
                    error @ (MihomoError::Config(_)
                    | MihomoError::Status {
                        status: 400..=499, ..
                    }),
                ) => CloseOutcome::Rejected(error),
                Err(error) => CloseOutcome::Unknown(error),
            };
            results.push((id.to_owned(), outcome));
        }
        results
    }
}
