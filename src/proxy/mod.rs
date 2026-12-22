//! Proxy snapshots and delay measurements.
use crate::{MihomoClient, MihomoError, Operation, Result};
use futures_util::{stream, StreamExt};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{collections::BTreeMap, time::Duration};

#[derive(Debug, Serialize, Deserialize)]
pub struct ProxiesResponse {
    pub proxies: BTreeMap<String, ProxyInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyInfo {
    #[serde(rename = "type")]
    pub proxy_type: String,
    #[serde(default)]
    pub now: Option<String>,
    #[serde(default)]
    pub all: Option<Vec<String>>,
    #[serde(default)]
    pub alive: Option<bool>,
    #[serde(
        default,
        deserialize_with = "crate::core::types::deserialize_null_as_empty_vec"
    )]
    pub history: Vec<DelayHistory>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DelayHistory {
    pub time: String,
    pub delay: u32,
}

#[derive(Debug, Serialize)]
pub struct ProxyNode<'a> {
    pub name: &'a str,
    #[serde(rename = "type")]
    pub proxy_type: &'a str,
    pub delay_ms: Option<u32>,
    pub alive: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct ProxyGroup<'a> {
    pub name: &'a str,
    #[serde(rename = "type")]
    pub group_type: &'a str,
    pub now: Option<&'a str>,
    pub all: &'a [String],
}

impl ProxyInfo {
    pub fn is_group(&self) -> bool {
        self.all.is_some()
            || matches!(
                self.proxy_type.as_str(),
                "Selector" | "URLTest" | "Fallback" | "LoadBalance" | "Relay"
            )
    }

    pub fn latest_delay_ms(&self) -> Option<u32> {
        self.history
            .last()
            .map(|item| item.delay)
            .filter(|delay| *delay > 0)
    }
}

impl ProxiesResponse {
    /// Iterate in name order without re-querying the controller.
    pub fn nodes(&self) -> impl Iterator<Item = ProxyNode<'_>> {
        self.proxies
            .iter()
            .filter(|(_, proxy)| !proxy.is_group())
            .map(|(name, proxy)| ProxyNode {
                name,
                proxy_type: &proxy.proxy_type,
                delay_ms: proxy.latest_delay_ms(),
                alive: proxy.alive,
            })
    }

    pub fn groups(&self) -> impl Iterator<Item = ProxyGroup<'_>> {
        self.proxies
            .iter()
            .filter(|(_, proxy)| proxy.is_group())
            .map(|(name, proxy)| ProxyGroup {
                name,
                group_type: &proxy.proxy_type,
                now: proxy.now.as_deref(),
                all: proxy.all.as_deref().unwrap_or_default(),
            })
    }
}

#[derive(Deserialize)]
struct DelayTestResponse {
    delay: u32,
}

fn validate_timeout(timeout: u32) -> Result<()> {
    if !(1..=32767).contains(&timeout) {
        return Err(MihomoError::config("Delay timeout must be 1 to 32767 ms"));
    }
    Ok(())
}

impl MihomoClient {
    pub async fn get_proxies(&self) -> Result<ProxiesResponse> {
        Self::decode(
            self.request(Method::GET, &["proxies"])?,
            Operation::GetProxies,
        )
        .await
    }

    pub async fn get_proxy(&self, name: &str) -> Result<ProxyInfo> {
        Self::decode(
            self.request(Method::GET, &["proxies", name])?,
            Operation::GetProxy,
        )
        .await
    }

    pub async fn switch_proxy(&self, group: &str, proxy: &str) -> Result<()> {
        let request = self
            .request(Method::PUT, &["proxies", group])?
            .json(&json!({"name": proxy}));
        Self::send(request, Operation::SwitchProxy).await?;
        Ok(())
    }

    pub async fn test_delay(&self, proxy: &str, test_url: &str, timeout: u32) -> Result<u32> {
        validate_timeout(timeout)?;
        let request = self
            .request(Method::GET, &["proxies", proxy, "delay"])?
            .query(&[
                ("timeout", timeout.to_string()),
                ("url", test_url.to_owned()),
            ])
            .timeout(Duration::from_millis(u64::from(timeout)) + Duration::from_secs(3));
        let data: DelayTestResponse = Self::decode(request, Operation::TestDelay).await?;
        Ok(data.delay)
    }

    /// Query at most eight nodes concurrently. Individual failures stay in the result.
    pub async fn test_all_delays(
        &self,
        test_url: &str,
        timeout: u32,
    ) -> Result<BTreeMap<String, Result<u32>>> {
        validate_timeout(timeout)?;
        let snapshot = self.get_proxies().await?;
        let results = stream::iter(snapshot.nodes())
            .map(|node| async move {
                let delay = self.test_delay(node.name, test_url, timeout).await;
                (node.name.to_owned(), delay)
            })
            .buffer_unordered(8)
            .collect()
            .await;
        Ok(results)
    }
}
