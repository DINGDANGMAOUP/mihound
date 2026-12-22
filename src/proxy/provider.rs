use super::{ProxiesResponse, ProxyInfo, ProxyNode};
use crate::{MihomoClient, MihomoError, Operation, Result};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// A node address. Global and provider names belong to separate namespaces.
/// Plain strings passed to controller calls always address the global table.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ProxyRef {
    /// Full node or group name.
    pub name: String,
    /// Owning provider. `None` selects the global proxy table.
    pub provider: Option<String>,
}

impl ProxyRef {
    /// Address a node in a specific provider, even when other nodes share its name.
    pub fn provider(provider: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            provider: Some(provider.into()),
        }
    }

    pub(super) fn path(&self) -> Vec<&str> {
        match self.provider.as_deref() {
            Some(provider) => vec!["providers", "proxies", provider, &self.name],
            None => vec!["proxies", &self.name],
        }
    }
}

impl<S: Into<String>> From<S> for ProxyRef {
    fn from(name: S) -> Self {
        Self {
            name: name.into(),
            provider: None,
        }
    }
}

impl From<&ProxyRef> for ProxyRef {
    fn from(target: &ProxyRef) -> Self {
        target.clone()
    }
}

/// Subscription metadata as reported by the provider, independent of live traffic.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SubscriptionInfo {
    /// Uploaded bytes.
    #[serde(rename = "Upload")]
    pub upload_bytes: i64,
    /// Downloaded bytes.
    #[serde(rename = "Download")]
    pub download_bytes: i64,
    /// Traffic allowance in bytes. Zero does not establish a limit.
    #[serde(rename = "Total")]
    pub total_bytes: i64,
    /// Expiry in Unix seconds. Zero means there is no reported expiry.
    #[serde(rename = "Expire")]
    pub expires_at: i64,
}

/// A provider and its nodes in the order exposed by mihomo.
/// Debug and serialized output omit the configured health check URL.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct ProxyProvider {
    /// Provider identifier in the controller.
    pub name: String,
    /// Source type, for example `HTTP`, `File` or `Compatible`.
    pub vehicle_type: String,
    /// Last update timestamp. Missing or unset until a successful update.
    #[serde(default, deserialize_with = "crate::core::types::provider_updated_at")]
    pub updated_at: Option<String>,
    /// Usage and expiry from the subscription header, when present.
    pub subscription_info: Option<SubscriptionInfo>,
    /// Health check URL, if configured.
    #[serde(skip_serializing)]
    pub test_url: Option<String>,
    /// HTTP status range for the provider's own health check.
    pub expected_status: Option<String>,
    /// Provider members. A provider can be empty before its first update.
    #[serde(
        default,
        deserialize_with = "crate::core::types::deserialize_null_as_empty_vec"
    )]
    pub proxies: Vec<ProxyInfo>,
}

impl std::fmt::Debug for ProxyProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProxyProvider")
            .field("name", &self.name)
            .field("vehicle_type", &self.vehicle_type)
            .field("updated_at", &self.updated_at)
            .field("nodes", &self.proxies.len())
            .finish_non_exhaustive()
    }
}

impl ProxyProvider {
    /// Internal compatibility providers repeat the controller's global nodes.
    pub fn is_compatible(&self) -> bool {
        self.vehicle_type == "Compatible"
    }

    /// Borrow the provider's nodes with their source. If configured, the
    /// provider's own probe URL determines the displayed health and latency.
    pub fn nodes(&self) -> impl Iterator<Item = ProxyNode<'_>> {
        self.proxies
            .iter()
            .filter(|p| !p.is_group())
            .map(|p| p.node_view(&p.name, Some(&self.name), self.test_url.as_deref()))
    }
}

/// Global proxies and provider inventories, fetched once each.
/// The two requests are concurrent and do not form an atomic controller snapshot.
/// Serialized snapshots omit URL fields and per-URL health data. Keep the
/// original catalog for probes and refresh it after reconnecting.
#[derive(Debug, Serialize, Deserialize)]
pub struct ProxyCatalog {
    /// Global table, including groups and built-in actions.
    pub global: ProxiesResponse,
    /// Providers keyed by name, including kernel compatibility providers.
    pub providers: BTreeMap<String, ProxyProvider>,
}

/// One direct member of a group in its original position. A missing or
/// ambiguous source affects only this row. Selections are reported by name.
/// Serializes as a flat display row, without probe URLs or history. An
/// unresolved row keeps its name and error instead of inventing node fields.
#[derive(Debug)]
#[non_exhaustive]
pub struct GroupMember<'a> {
    /// Position in the group's `all` array, including actions such as REJECT.
    pub index: usize,
    /// Exact member name accepted by the group selection API.
    pub name: &'a str,
    /// Whether the name matches the group's current selection.
    pub current: bool,
    /// Whether the name matches the group's manual pin.
    pub pinned: bool,
    /// A node or nested group. If a group has a test URL, health and delay
    /// refer only to that URL. Missing history leaves both values unknown.
    pub proxy: Result<ProxyNode<'a>>,
}

impl Serialize for GroupMember<'_> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Row<'a> {
            index: usize,
            current: bool,
            pinned: bool,
            #[serde(flatten)]
            node: Option<&'a ProxyNode<'a>>,
            // Resolved rows already include the node name.
            #[serde(skip_serializing_if = "Option::is_none")]
            name: Option<&'a str>,
            ambiguous: bool,
            error: Option<String>,
        }

        let error = self.proxy.as_ref().err();
        Row {
            index: self.index,
            current: self.current,
            pinned: self.pinned,
            node: self.proxy.as_ref().ok(),
            name: error.map(|_| self.name),
            ambiguous: matches!(error, Some(MihomoError::AmbiguousProxy(_))),
            error: error.map(ToString::to_string),
        }
        .serialize(serializer)
    }
}

impl ProxyCatalog {
    /// Global nodes followed by external provider nodes. Duplicate names keep their source.
    /// A provider row has the same health and delay here as in [`ProxyProvider::nodes`].
    pub fn nodes(&self) -> impl Iterator<Item = ProxyNode<'_>> {
        self.global.nodes().chain(
            self.providers
                .values()
                .filter(|p| !p.is_compatible())
                .flat_map(ProxyProvider::nodes),
        )
    }

    /// Join a group's ordered names to the global and provider inventories
    /// locally. Use [`crate::DelayScope::GroupSnapshot`] to measure these same rows.
    pub fn group_members(&self, name: &str) -> Result<impl Iterator<Item = GroupMember<'_>>> {
        let group = self
            .global
            .group(name)
            .ok_or_else(|| MihomoError::NotFound(format!("No proxy group named '{name}'")))?;
        let mut sources = HashMap::new();
        // Index before filtering any actions. A collision must stay ambiguous.
        for (key, provider, proxy) in self.entries() {
            sources
                .entry(key)
                .and_modify(|entry| *entry = None)
                .or_insert(Some((provider, proxy)));
        }
        Ok(group.all.iter().enumerate().map(move |(index, member)| {
            let proxy = match sources.get(member.as_str()) {
                Some(Some((provider, info))) => {
                    Ok(info.node_view(member, provider.map(|p| p.name.as_str()), group.test_url))
                }
                Some(None) => Err(MihomoError::AmbiguousProxy(member.clone())),
                None => Err(MihomoError::NotFound(format!("No proxy named '{member}'"))),
            };
            GroupMember {
                index,
                name: member,
                current: group.now == Some(member),
                pinned: group.fixed == Some(member),
                proxy,
            }
        }))
    }

    /// Keep a unique address for a later controller request. Use [`Self::lookup`]
    /// to inspect details already present in this snapshot.
    pub fn resolve(&self, name: &str) -> Result<ProxyRef> {
        let (_, provider) = self.lookup(name)?;
        Ok(ProxyRef {
            name: name.into(),
            provider: provider.map(|p| p.name.clone()),
        })
    }

    /// Borrow the unique node or group and its provider without another request.
    /// A global entry has no provider. A name shared by multiple sources returns
    /// [`MihomoError::AmbiguousProxy`].
    pub fn lookup(&self, name: &str) -> Result<(&ProxyInfo, Option<&ProxyProvider>)> {
        let mut matches = self
            .entries()
            .filter(|(candidate, _, _)| *candidate == name);
        let (_, provider, info) = matches
            .next()
            .ok_or_else(|| MihomoError::NotFound(format!("No proxy named '{name}'")))?;
        if matches.next().is_some() {
            return Err(MihomoError::AmbiguousProxy(name.into()));
        }
        Ok((info, provider))
    }

    fn entries(&self) -> impl Iterator<Item = (&str, Option<&ProxyProvider>, &ProxyInfo)> {
        let global = self
            .global
            .proxies
            .iter()
            .map(|(name, info)| (name.as_str(), None, info));
        let external = self
            .providers
            .values()
            .filter(|p| !p.is_compatible())
            .flat_map(|provider| {
                provider
                    .proxies
                    .iter()
                    .map(move |info| (info.name.as_str(), Some(provider), info))
            });
        global.chain(external)
    }
}

impl MihomoClient {
    /// Read all proxy providers, including the kernel's compatibility entries.
    pub async fn get_proxy_providers(&self) -> Result<BTreeMap<String, ProxyProvider>> {
        #[derive(Deserialize)]
        struct Providers {
            providers: BTreeMap<String, ProxyProvider>,
        }
        let request = self.request(Method::GET, &["providers", "proxies"])?;
        Ok(
            Self::decode::<Providers>(request, Operation::GetProxyProviders)
                .await?
                .providers,
        )
    }

    /// Fetch the latest state and nodes of one provider.
    pub async fn get_proxy_provider(&self, name: &str) -> Result<ProxyProvider> {
        Self::decode(
            self.request(Method::GET, &["providers", "proxies", name])?,
            Operation::GetProxyProvider,
        )
        .await
    }

    /// Request a provider refresh. The kernel may contact the provider's source.
    pub async fn update_proxy_provider(&self, name: &str) -> Result<()> {
        Self::send(
            self.request(Method::PUT, &["providers", "proxies", name])?,
            Operation::UpdateProxyProvider,
        )
        .await?;
        Ok(())
    }

    /// Ask the kernel to run the provider's configured health check.
    /// Read the provider again for per-node health and history.
    pub async fn health_check_proxy_provider(&self, name: &str) -> Result<()> {
        Self::send(
            self.request(Method::GET, &["providers", "proxies", name, "healthcheck"])?,
            Operation::CheckProxyProvider,
        )
        .await?;
        Ok(())
    }

    /// Load both inventories for a node picker or a name search.
    pub async fn get_proxy_catalog(&self) -> Result<ProxyCatalog> {
        let (global, providers) =
            futures_util::try_join!(self.get_proxies(), self.get_proxy_providers())?;
        Ok(ProxyCatalog { global, providers })
    }
}
