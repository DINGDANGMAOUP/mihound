//! Proxy snapshots and delay measurements.
mod delay;
mod provider;
use crate::{MihomoClient, Operation, Result};
pub use delay::{validate_delay_url, DelayMeasurement, DelayScope};
pub use provider::{GroupMember, ProxyCatalog, ProxyProvider, ProxyRef, SubscriptionInfo};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use std::fmt;

/// One response from `/proxies`, shared by the node and group views.
#[derive(Debug, Serialize, Deserialize)]
pub struct ProxiesResponse {
    /// All entries keyed by the name to use in subsequent API calls.
    pub proxies: BTreeMap<String, ProxyInfo>,
}

/// A selection the kernel has already accepted. A failed observation does not
/// undo the write. Refresh the group before deciding whether to try again.
#[derive(Debug)]
pub struct SelectionOutcome {
    /// Name of the affected group.
    pub group: String,
    /// Member requested, or `None` when clearing a manual pin.
    pub requested: Option<String>,
    /// One subsequent read. Compare [`ProxyInfo::now`] and [`ProxyInfo::fixed`]
    /// with the request. An automatic group may choose another live member.
    pub observed: Result<ProxyInfo>,
}

/// Data for a single proxy or group, preserving unknown kernel type names.
/// Debug and serialized output omit icon and probe URLs, including URL-keyed
/// health history. Read those fields from the live snapshot in trusted code.
#[derive(Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ProxyInfo {
    /// Node or group name. The provider that returned the node determines its source.
    pub name: String,
    /// Controller-issued identifier when present.
    pub id: Option<String>,
    /// Whether the controller reports UDP support.
    pub udp: Option<bool>,
    /// Optional group icon from the profile.
    #[serde(skip_serializing)]
    pub icon: Option<String>,
    /// Whether a desktop client should hide this group from its normal picker.
    pub hidden: Option<bool>,
    /// Health check target reported by the group.
    #[serde(rename = "testUrl", skip_serializing)]
    pub test_url: Option<String>,
    /// HTTP status range configured for a group's own health check.
    #[serde(rename = "expectedStatus")]
    pub expected_status: Option<String>,
    /// Type name as sent by the kernel.
    #[serde(rename = "type")]
    pub proxy_type: String,
    /// Current selection, if the group reports one.
    #[serde(default)]
    pub now: Option<String>,
    /// Requested pin of an automatic group. It can differ from [`Self::now`]
    /// when the group considers the pinned member unavailable.
    #[serde(default, deserialize_with = "optional_pin")]
    pub fixed: Option<String>,
    /// Members in controller order.
    #[serde(default)]
    pub all: Option<Vec<String>>,
    /// Last reported availability. A missing value means unknown.
    #[serde(default)]
    pub alive: Option<bool>,
    /// Reported latency measurements, oldest first.
    #[serde(
        default,
        deserialize_with = "crate::core::types::deserialize_null_as_empty_vec"
    )]
    pub history: Vec<DelayHistory>,
    // Probe URLs may contain private data. Do not include them in serialized UI rows.
    #[serde(rename = "extra", default, skip_serializing)]
    health: Option<BTreeMap<String, ProxyHealth>>,
}

impl fmt::Debug for ProxyInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProxyInfo")
            .field("name", &self.name)
            .field("proxy_type", &self.proxy_type)
            .field("now", &self.now)
            .field("alive", &self.alive)
            .finish_non_exhaustive()
    }
}

fn optional_pin<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<String>, D::Error> {
    Ok(Option::<String>::deserialize(deserializer)?.filter(|s| !s.is_empty()))
}

/// A single historical delay measurement.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DelayHistory {
    /// Timestamp string supplied by the kernel.
    pub time: String,
    /// Reported delay in milliseconds. Zero represents a failed measurement.
    pub delay: u32,
}

/// The history for one exact probe URL, independent of other measurements.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ProxyHealth {
    /// Last result for this URL, including its expected status check.
    pub alive: bool,
    /// Samples in controller order, oldest first.
    #[serde(
        default,
        deserialize_with = "crate::core::types::deserialize_null_as_empty_vec"
    )]
    pub history: Vec<DelayHistory>,
}

impl ProxyHealth {
    /// The last successful latency only if the latest sample succeeded.
    pub fn latest_delay_ms(&self) -> Option<u32> {
        self.history
            .last()
            .map(|item| item.delay)
            .filter(|delay| self.alive && *delay > 0)
    }
}

/// Node view borrowing the original proxy snapshot.
#[derive(Debug, Serialize)]
#[non_exhaustive]
pub struct ProxyNode<'a> {
    /// Name from the controller's proxy map.
    pub name: &'a str,
    /// Source namespace. Global nodes have no provider.
    pub provider: Option<&'a str>,
    /// Identifier observed in this snapshot, if supplied by the kernel.
    pub id: Option<&'a str>,
    /// Whether the controller reports UDP support.
    pub udp: Option<bool>,
    /// True for a nested group when inspecting group members.
    pub is_group: bool,
    /// True for the kernel's built-in actions such as DIRECT and REJECT.
    pub builtin: bool,
    /// Type name as sent by the kernel.
    #[serde(rename = "type")]
    pub proxy_type: &'a str,
    /// Latest delay in milliseconds. A missing or failed measurement yields `None`.
    pub delay_ms: Option<u32>,
    /// Last reported availability. A missing value means unknown.
    pub alive: Option<bool>,
}

impl ProxyNode<'_> {
    /// Keep the node's address for later inspection or measurement.
    pub fn target(&self) -> ProxyRef {
        ProxyRef {
            name: self.name.into(),
            provider: self.provider.map(str::to_owned),
        }
    }
}

/// Group view borrowing the original proxy snapshot.
/// Icon and probe URLs can contain credentials and are omitted from Debug and Serde.
#[derive(Serialize)]
#[non_exhaustive]
pub struct ProxyGroup<'a> {
    /// Name from the controller's proxy map.
    pub name: &'a str,
    /// Optional icon for display.
    #[serde(skip_serializing)]
    pub icon: Option<&'a str>,
    /// Visibility preference from the controller.
    pub hidden: Option<bool>,
    /// Health check URL, when available.
    #[serde(skip_serializing)]
    pub test_url: Option<&'a str>,
    /// Expected HTTP status range for health checks, if configured.
    pub expected_status: Option<&'a str>,
    /// Selection strategy reported by the controller.
    #[serde(rename = "type")]
    pub group_type: &'a str,
    /// Current selection, if the group reports one.
    pub now: Option<&'a str>,
    /// Manually pinned name. [`Self::now`] is the current choice even when a pin exists.
    pub fixed: Option<&'a str>,
    /// Members in controller order.
    pub all: &'a [String],
}

impl fmt::Debug for ProxyGroup<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProxyGroup")
            .field("name", &self.name)
            .field("group_type", &self.group_type)
            .field("now", &self.now)
            .field("fixed", &self.fixed)
            .finish_non_exhaustive()
    }
}

impl ProxyInfo {
    /// Recognize known group types and additional types that report members.
    pub fn is_group(&self) -> bool {
        self.all.is_some()
            || matches!(
                self.proxy_type.as_str(),
                "Selector" | "URLTest" | "Fallback" | "LoadBalance" | "Relay"
            )
    }

    /// Borrow the group details returned by [`MihomoClient::get_proxy`].
    /// Returns `None` for a single node.
    pub fn as_group(&self) -> Option<ProxyGroup<'_>> {
        self.group_view(&self.name)
    }

    fn group_view<'a>(&'a self, name: &'a str) -> Option<ProxyGroup<'a>> {
        self.is_group().then(|| ProxyGroup {
            name,
            icon: self.icon.as_deref(),
            hidden: self.hidden,
            test_url: self.test_url.as_deref().filter(|s| !s.is_empty()),
            expected_status: self.expected_status.as_deref(),
            group_type: &self.proxy_type,
            now: self.now.as_deref(),
            fixed: self.fixed.as_deref(),
            all: self.all.as_deref().unwrap_or_default(),
        })
    }

    fn node_view<'a>(
        &'a self,
        name: &'a str,
        provider: Option<&'a str>,
        url: Option<&str>,
    ) -> ProxyNode<'a> {
        let (alive, delay_ms) = match url {
            None | Some("") => (self.alive, self.latest_delay_ms()),
            Some(url) => match self.health_for(url) {
                Some(health) => (Some(health.alive), health.latest_delay_ms()),
                None => (None, None),
            },
        };
        ProxyNode {
            name,
            provider,
            id: self.id.as_deref(),
            udp: self.udp,
            is_group: self.is_group(),
            builtin: provider.is_none()
                && matches!(
                    name,
                    "DIRECT" | "COMPATIBLE" | "PASS" | "PASS-RULE" | "REJECT" | "REJECT-DROP"
                ),
            proxy_type: &self.proxy_type,
            delay_ms,
            alive,
        }
    }

    /// Read the last measurement. A failure never falls back to an older success.
    pub fn latest_delay_ms(&self) -> Option<u32> {
        self.history
            .last()
            .map(|item| item.delay)
            .filter(|delay| *delay > 0)
    }

    /// Look up the exact URL in the controller's per-target history. An
    /// unmeasured URL returns `None`, even when another URL succeeded.
    pub fn health_for(&self, url: &str) -> Option<&ProxyHealth> {
        self.health.as_ref()?.get(url)
    }
}

impl ProxiesResponse {
    /// Iterate in name order without re-querying the controller.
    pub fn nodes(&self) -> impl Iterator<Item = ProxyNode<'_>> {
        self.proxies
            .iter()
            .filter(|(_, proxy)| !proxy.is_group())
            .map(|(name, proxy)| proxy.node_view(name, None, None))
    }

    /// Borrow groups in name order while preserving each group's member order.
    pub fn groups(&self) -> impl Iterator<Item = ProxyGroup<'_>> {
        self.proxies
            .iter()
            .filter_map(|(name, proxy)| proxy.group_view(name))
    }

    /// Find a group in this snapshot, with no additional controller request.
    pub fn group(&self, name: &str) -> Option<ProxyGroup<'_>> {
        let (key, proxy) = self.proxies.get_key_value(name)?;
        proxy.group_view(key)
    }
}

impl MihomoClient {
    /// Retrieve the global proxy table in one request. Use [`Self::get_proxy_catalog`]
    /// to include nodes that only exist in a provider.
    pub async fn get_proxies(&self) -> Result<ProxiesResponse> {
        Self::decode(
            self.request(Method::GET, &["proxies"])?,
            Operation::GetProxies,
        )
        .await
    }

    /// Look up a global name or a [`ProxyRef::provider`] node directly.
    pub async fn get_proxy(&self, target: impl Into<ProxyRef>) -> Result<ProxyInfo> {
        Self::decode(
            self.request(Method::GET, &target.into().path())?,
            Operation::GetProxy,
        )
        .await
    }

    /// Ask the controller to select `proxy` in `group`. Success acknowledges the request.
    /// Automatic groups may choose a different live member. Read [`Self::get_proxy`]
    /// and compare [`ProxyInfo::now`] with the requested name and [`ProxyInfo::fixed`].
    /// Check the selection after a lost response before retrying.
    /// Use [`Self::select_and_observe`] when the UI needs an immediate refresh.
    pub async fn switch_proxy(&self, group: &str, proxy: &str) -> Result<()> {
        let request = self
            .request(Method::PUT, &["proxies", group])?
            .json(&json!({"name": proxy}));
        Self::send(request, Operation::SwitchProxy).await?;
        Ok(())
    }

    /// Remove a manual choice from a group that normally selects automatically.
    /// A plain Selector has no automatic choice and rejects this operation.
    pub async fn reset_proxy(&self, group: &str) -> Result<()> {
        Self::send(
            self.request(Method::DELETE, &["proxies", group])?,
            Operation::ResetProxy,
        )
        .await?;
        Ok(())
    }

    /// Select once and then read the group once. Only the selection can fail
    /// the outer result. Observation failures are kept on [`SelectionOutcome`].
    pub async fn select_and_observe(&self, group: &str, member: &str) -> Result<SelectionOutcome> {
        self.switch_proxy(group, member).await?;
        Ok(self.observe_selection(group, Some(member)).await)
    }

    /// Clear an automatic group's pin and read its current choice once.
    pub async fn reset_and_observe(&self, group: &str) -> Result<SelectionOutcome> {
        self.reset_proxy(group).await?;
        Ok(self.observe_selection(group, None).await)
    }

    async fn observe_selection(&self, group: &str, requested: Option<&str>) -> SelectionOutcome {
        SelectionOutcome {
            group: group.to_owned(),
            requested: requested.map(str::to_owned),
            observed: self.get_proxy(group).await,
        }
    }
}
