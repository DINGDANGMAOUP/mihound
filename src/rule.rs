//! Live routing rules in the order evaluated by the kernel.

use crate::{MihomoClient, Operation, Result};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A rule set loaded by mihomo. A `RULE-SET` rule refers to this provider by name.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct RuleProvider {
    /// Identifier used for refresh and for matching a rule's payload.
    pub name: String,
    /// Source type such as HTTP or File.
    pub vehicle_type: String,
    /// Matching behavior, such as Domain, IPCIDR or Classical.
    pub behavior: String,
    /// Controller name for the source format.
    pub format: String,
    /// Number of rules currently loaded in this set.
    pub rule_count: usize,
    /// Last update timestamp, if available.
    #[serde(default, deserialize_with = "crate::core::types::provider_updated_at")]
    pub updated_at: Option<String>,
}

/// One entry from the running controller's rule table.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Rule {
    /// Zero-based position in the controller's list.
    pub index: usize,
    /// Kernel type name, such as `DomainSuffix` or `Match`.
    #[serde(rename = "type")]
    pub rule_type: String,
    /// Pattern or rule set name. Catch-all rules have an empty payload.
    pub payload: String,
    /// Target proxy, group or built-in action.
    pub proxy: String,
    /// Entry count reported by the kernel, or -1 when not applicable.
    pub size: i64,
    /// Runtime state, when supplied by the kernel.
    #[serde(rename = "extra")]
    pub stats: Option<RuleStats>,
}

impl Rule {
    /// Match a controller type (`DomainSuffix`) or a profile type (`DOMAIN-SUFFIX`),
    /// ignoring ASCII case. The controller merges both IP families into `IPCIDR`.
    /// Use `IP-CIDR` for IPv4 or `IP-CIDR6` for IPv6, based on the live prefix.
    pub fn matches_type(&self, query: &str) -> bool {
        matches_rule_type(&self.rule_type, &self.payload, query)
    }
}

pub(crate) fn matches_rule_type(actual: &str, payload: &str, query: &str) -> bool {
    if actual.eq_ignore_ascii_case(query) {
        return true;
    }
    if !query.contains('-') || actual.is_empty() {
        return false;
    }
    if actual == "IPCIDR" {
        return match payload.contains(':') {
            true => query.eq_ignore_ascii_case("IP-CIDR6"),
            false => query.eq_ignore_ascii_case("IP-CIDR"),
        };
    }
    if actual == "SubRules" {
        return query.eq_ignore_ascii_case("SUB-RULE");
    }
    query
        .bytes()
        .filter(|&b| b != b'-')
        .map(|b| b.to_ascii_lowercase())
        .eq(actual.bytes().map(|b| b.to_ascii_lowercase()))
}

/// Live rule state and counters. Timestamps are the original kernel strings.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct RuleStats {
    /// Whether the kernel skips this rule.
    pub disabled: bool,
    /// Number of routing matches. A match is counted even if the subsequent
    /// connection or TLS handshake fails.
    pub hit_count: u64,
    /// Last match time. Consult `hit_count` before using it.
    pub hit_at: String,
    /// Number of evaluations that did not match.
    pub miss_count: u64,
    /// Last non-match time. Consult `miss_count` before using it.
    pub miss_at: String,
}

impl MihomoClient {
    /// Read the loaded rule sets by provider name. Look up a `RULE-SET`
    /// entry by its [`Rule::payload`] to display its size and update time.
    pub async fn get_rule_providers(&self) -> Result<BTreeMap<String, RuleProvider>> {
        #[derive(Deserialize)]
        struct Response {
            providers: BTreeMap<String, RuleProvider>,
        }
        let request = self.request(Method::GET, &["providers", "rules"])?;
        let response: Response = Self::decode(request, Operation::GetRuleProviders).await?;
        Ok(response.providers)
    }

    /// Refresh a named rule set from its configured source without reloading the profile.
    pub async fn update_rule_provider(&self, name: &str) -> Result<()> {
        Self::send(
            self.request(Method::PUT, &["providers", "rules", name])?,
            Operation::UpdateRuleProvider,
        )
        .await?;
        Ok(())
    }

    /// Read the live rule table in evaluation order, including optional counters.
    pub async fn get_rules(&self) -> Result<Vec<Rule>> {
        #[derive(Deserialize)]
        struct Response {
            rules: Vec<Rule>,
        }
        let response: Response =
            Self::decode(self.request(Method::GET, &["rules"])?, Operation::GetRules).await?;
        Ok(response.rules)
    }
}
