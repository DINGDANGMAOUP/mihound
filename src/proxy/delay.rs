use super::{ProxyCatalog, ProxyGroup, ProxyNode, ProxyProvider, ProxyRef};
use crate::{MihomoClient, MihomoError, Operation, Result};
use futures_util::stream::{self, BoxStream, StreamExt};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Which routes to measure. Discovered batches skip pass/reject/compatibility actions.
#[derive(Debug)]
#[non_exhaustive]
pub enum DelayScope<'a> {
    /// Global nodes, including DIRECT, followed by external providers.
    All,
    /// Only the global proxy table.
    Global,
    /// All nodes in one provider.
    Provider(&'a str),
    /// Measure the rows already displayed by [`ProxyProvider::nodes`] in their
    /// original order, without fetching that provider a second time.
    ProviderSnapshot(&'a ProxyProvider),
    /// Immediate members in group order. A nested group is a single target.
    Group(&'a str),
    /// Use the rows in an existing catalogue without rediscovering members.
    /// The URL is supplied by the caller. The kernel still resolves names at request time.
    GroupSnapshot {
        /// Snapshot used to render the group.
        catalog: &'a ProxyCatalog,
        /// Group name in that snapshot.
        name: &'a str,
    },
    /// Explicit targets in input order, including duplicates. A batch with
    /// provider names reads the provider table once for expected HTTP statuses.
    /// Global-only batches make no discovery requests.
    Targets(Vec<ProxyRef>),
}

/// One completed measurement, including failures and unresolved group names.
/// Serialize each result directly as a progress event. Durations use `delay_ms`
/// and failures expose a summary without raw controller diagnostics.
#[derive(Debug, Serialize)]
pub struct DelayMeasurement {
    /// Zero-based index in the input before skipping non-probe actions.
    /// For a group, this indexes [`super::ProxyGroup::all`]. Gaps are intentional.
    pub index: usize,
    /// Display name of the requested node or group.
    pub name: String,
    /// Source when provider-qualified. Absent for global and unresolved names.
    pub provider: Option<String>,
    /// URL latency, or the reason this item could not be measured. A response
    /// can be timed even if its HTTP status fails the group's health check.
    #[serde(flatten, serialize_with = "serialize_delay")]
    pub delay: Result<Duration>,
}

fn serialize_delay<S: serde::Serializer>(
    delay: &Result<Duration>,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    use serde::ser::SerializeMap;
    let error = delay.as_ref().err();
    let mut fields = serializer.serialize_map(Some(5))?;
    fields.serialize_entry("delay_ms", &delay.as_ref().ok().map(Duration::as_millis))?;
    fields.serialize_entry("error", &error.map(ToString::to_string))?;
    fields.serialize_entry(
        "ambiguous",
        &matches!(error, Some(MihomoError::AmbiguousProxy(_))),
    )?;
    fields.serialize_entry("status_code", &error.and_then(MihomoError::status_code))?;
    fields.serialize_entry("timed_out", &error.is_some_and(MihomoError::is_timeout))?;
    fields.end()
}

/// Check the HTTP(S) target of a delay measurement without contacting a controller.
/// Enclose IPv6 literals in brackets, as in `https://[2001:db8::1]/`.
pub fn validate_delay_url(value: &str) -> Result<()> {
    // The URL parser also accepts forms like "http:host". The kernel receives
    // the original string and needs an explicit HTTP(S) authority.
    if value.split_once("://").is_some_and(|(scheme, rest)| {
        (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
            && !rest.starts_with('/')
            && url::Url::parse(value).is_ok_and(|url| url.has_host())
    }) {
        return Ok(());
    }
    Err(MihomoError::config(
        "Expected an HTTP(S) URL for the delay measurement. Enclose IPv6 addresses in brackets",
    ))
}

fn validate_measurement(url: &str, timeout: Duration) -> Result<()> {
    if !(1..=32767).contains(&timeout.as_millis())
        || !timeout.subsec_nanos().is_multiple_of(1_000_000)
    {
        return Err(MihomoError::config(
            "Delay timeout must be 1 to 32767 whole milliseconds",
        ));
    }
    validate_delay_url(url)
}

fn measurable(proxy_type: &str) -> bool {
    !matches!(
        proxy_type,
        "Pass" | "PassRule" | "Reject" | "RejectDrop" | "Compatible"
    )
}

enum Job {
    Target(ProxyRef, Option<String>),
    Unresolved(String, MihomoError),
}

type Jobs = Vec<(usize, Job)>;

fn nodes<'a>(
    nodes: impl Iterator<Item = ProxyNode<'a>>,
    expected: impl Fn(&ProxyNode<'a>) -> Option<String>,
) -> Jobs {
    nodes
        .enumerate()
        .filter(|(_, node)| measurable(node.proxy_type))
        .map(|(index, node)| (index, Job::Target(node.target(), expected(&node))))
        .collect()
}

// The kernel updates health by URL. Using a different expected status for the
// same URL would overwrite the result used by an automatic group.
fn expected_for(url: &str, configured: Option<&str>, status: Option<&str>) -> Option<String> {
    status
        .filter(|s| configured == Some(url) && !matches!(*s, "" | "*"))
        .map(str::to_owned)
}

impl ProxyCatalog {
    fn provider_expected(&self, node: &ProxyNode<'_>, url: &str) -> Option<String> {
        self.providers.get(node.provider?)?.expected_for(url)
    }

    fn group_jobs(&self, name: &str, url: &str) -> Result<Jobs> {
        let group = self.global.group(name).filter(|g| g.test_url == Some(url));
        Ok(self
            .group_members(name)?
            .filter_map(|row| {
                let job = match row.proxy {
                    Ok(proxy) if measurable(proxy.proxy_type) => {
                        let expected = match &group {
                            Some(g) => expected_for(url, g.test_url, g.expected_status),
                            None => self.provider_expected(&proxy, url),
                        };
                        Job::Target(proxy.target(), expected)
                    }
                    Ok(_) => return None,
                    Err(error) => Job::Unresolved(row.name.to_owned(), error),
                };
                Some((row.index, job))
            })
            .collect())
    }
}

impl ProxyProvider {
    fn expected_for(&self, url: &str) -> Option<String> {
        expected_for(
            url,
            self.test_url.as_deref(),
            self.expected_status.as_deref(),
        )
    }

    fn delay_jobs(&self, url: &str) -> Jobs {
        nodes(self.nodes(), |_| self.expected_for(url))
    }
}

impl MihomoClient {
    /// Measure one global name or provider-qualified node against an HTTP(S) URL.
    /// The kernel accepts whole milliseconds from 1 to 32767.
    /// The kernel probes the named route directly, bypassing inbound rule selection.
    /// For a group's configured status check, pass its snapshot to
    /// [`Self::test_group_route`].
    /// To compare IP families, probe the same node with separate IPv4 and
    /// bracketed IPv6 URLs. A 503 alone cannot identify which hop failed.
    /// A provider-qualified address first reads that provider's health policy.
    /// If the page already has the provider, [`Self::test_provider_node`] skips
    /// this extra request.
    pub async fn test_delay(
        &self,
        target: impl Into<ProxyRef>,
        url: &str,
        timeout: Duration,
    ) -> Result<Duration> {
        validate_measurement(url, timeout)?;
        let target = target.into();
        let expected = match target.provider.as_deref() {
            Some(name) => self.get_proxy_provider(name).await?.expected_for(url),
            None => None,
        };
        self.request_delay(&target, url, timeout, expected.as_deref())
            .await
    }

    /// Measure the group's current route in one request. The kernel chooses the
    /// member at request time. At the group's configured URL this preserves its
    /// expected HTTP status. Use [`DelayScope::GroupSnapshot`] to probe each member.
    pub async fn test_group_route(
        &self,
        group: &ProxyGroup<'_>,
        url: &str,
        timeout: Duration,
    ) -> Result<Duration> {
        validate_measurement(url, timeout)?;
        let expected = expected_for(url, group.test_url, group.expected_status);
        self.request_delay(&group.name.into(), url, timeout, expected.as_deref())
            .await
    }

    /// Measure one provider row using the same health policy as
    /// [`DelayScope::ProviderSnapshot`]. An override URL has its own history.
    pub async fn test_provider_node(
        &self,
        provider: &ProxyProvider,
        name: &str,
        url: &str,
        timeout: Duration,
    ) -> Result<Duration> {
        validate_measurement(url, timeout)?;
        let target = ProxyRef::provider(&provider.name, name);
        self.request_delay(&target, url, timeout, provider.expected_for(url).as_deref())
            .await
    }

    async fn request_delay(
        &self,
        target: &ProxyRef,
        url: &str,
        timeout: Duration,
        expected: Option<&str>,
    ) -> Result<Duration> {
        #[derive(Deserialize)]
        struct Response {
            delay: u32,
        }

        let mut path = target.path();
        path.push(if target.provider.is_some() {
            "healthcheck"
        } else {
            "delay"
        });
        let mut request = self
            .request(Method::GET, &path)?
            .query(&[
                ("timeout", timeout.as_millis().to_string().as_str()),
                ("url", url),
            ])
            .timeout(timeout + Duration::from_secs(3));
        if let Some(status) = expected {
            request = request.query(&[("expected", status)]);
        }
        let response: Response = Self::decode(request, Operation::TestDelay).await?;
        Ok(Duration::from_millis(response.delay.into()))
    }

    /// Measure up to eight targets at once. Results arrive in completion order.
    /// Drop the stream to stop scheduling work. No automatic group pin is cleared.
    /// Discovery failures fail the call; individual errors stay on their rows.
    /// A group probe uses the group's expected HTTP status at its configured URL.
    /// Otherwise discovered provider nodes use their own policy at their URL,
    /// including in [`DelayScope::All`]. Refresh the catalogue to read health.
    pub async fn stream_delays(
        &self,
        scope: DelayScope<'_>,
        url: &str,
        timeout: Duration,
    ) -> Result<BoxStream<'static, DelayMeasurement>> {
        validate_measurement(url, timeout)?;
        let jobs = match scope {
            DelayScope::All => {
                let catalog = self.get_proxy_catalog().await?;
                nodes(catalog.nodes(), |node| catalog.provider_expected(node, url))
            }
            DelayScope::Global => nodes(self.get_proxies().await?.nodes(), |_| None),
            DelayScope::Provider(name) => self.get_proxy_provider(name).await?.delay_jobs(url),
            DelayScope::ProviderSnapshot(provider) => provider.delay_jobs(url),
            DelayScope::Group(name) => self.get_proxy_catalog().await?.group_jobs(name, url)?,
            DelayScope::GroupSnapshot { catalog, name } => catalog.group_jobs(name, url)?,
            DelayScope::Targets(targets) => {
                let providers = if targets.iter().any(|target| target.provider.is_some()) {
                    self.get_proxy_providers().await?
                } else {
                    Default::default()
                };
                targets
                    .into_iter()
                    .map(|target| {
                        let expected = target
                            .provider
                            .as_ref()
                            .and_then(|name| providers.get(name))
                            .and_then(|p| p.expected_for(url));
                        Job::Target(target, expected)
                    })
                    .enumerate()
                    .collect()
            }
        };
        let client = self.clone();
        let url = url.to_owned();
        Ok(stream::iter(jobs)
            .map(move |(index, job)| {
                let client = client.clone();
                let url = url.clone();
                async move {
                    let (name, provider, delay) = match job {
                        Job::Target(target, expected) => {
                            let delay = client
                                .request_delay(&target, &url, timeout, expected.as_deref())
                                .await;
                            (target.name, target.provider, delay)
                        }
                        Job::Unresolved(name, error) => (name, None, Err(error)),
                    };
                    DelayMeasurement {
                        index,
                        name,
                        provider,
                        delay,
                    }
                }
            })
            .buffer_unordered(8)
            .boxed())
    }

    /// Collect a batch in input order. Use [`Self::stream_delays`] for progress.
    pub async fn test_delays(
        &self,
        scope: DelayScope<'_>,
        url: &str,
        timeout: Duration,
    ) -> Result<Vec<DelayMeasurement>> {
        let mut results: Vec<_> = self
            .stream_delays(scope, url, timeout)
            .await?
            .collect()
            .await;
        results.sort_unstable_by_key(|item| item.index);
        Ok(results)
    }
}
