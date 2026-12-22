use crate::{
    commands::RuleAction,
    output::{print_info, print_json, print_success, print_table},
};
use mihound::MihomoClient;
use serde::Serialize;
use serde_json::json;

#[derive(Serialize)]
struct RuleRow<'a> {
    index: usize,
    #[serde(rename = "type")]
    rule_type: &'a str,
    payload: &'a str,
    proxy: &'a str,
    size: Option<u64>,
    disabled: Option<bool>,
    hit_count: Option<u64>,
    miss_count: Option<u64>,
}

pub async fn handle_rule(
    client: &MihomoClient,
    action: RuleAction,
    json: bool,
) -> anyhow::Result<()> {
    let (rule_type, payload, proxy, limit) = match action {
        RuleAction::List {
            rule_type,
            payload,
            proxy,
            limit,
        } => (rule_type, payload, proxy, limit),
        RuleAction::Providers => return list_providers(client, json).await,
        RuleAction::UpdateProvider { provider } => {
            client.update_rule_provider(&provider).await?;
            if json {
                return print_json(&json!({"provider":provider,"status":"accepted"}));
            }
            return Ok(print_success(format_args!(
                "Refreshed rule provider {provider}"
            ))?);
        }
    };
    let rules = client.get_rules().await?;
    let selected = rules
        .iter()
        .filter(|r| rule_type.as_ref().is_none_or(|s| r.matches_type(s)))
        .filter(|r| payload.as_ref().is_none_or(|s| r.payload.contains(s)))
        .filter(|r| proxy.as_ref().is_none_or(|s| &r.proxy == s))
        .take(limit.map_or(usize::MAX, |n| n.get()));
    if json {
        let rows: Vec<_> = selected
            .map(|r| {
                let stats = r.stats.as_ref();
                RuleRow {
                    index: r.index,
                    rule_type: &r.rule_type,
                    payload: &r.payload,
                    proxy: &r.proxy,
                    size: r.size.try_into().ok(),
                    disabled: stats.map(|s| s.disabled),
                    hit_count: stats.map(|s| s.hit_count),
                    miss_count: stats.map(|s| s.miss_count),
                }
            })
            .collect();
        return print_json(&rows);
    }
    let rows: Vec<_> = selected
        .map(|r| {
            let (hits, state) = match &r.stats {
                Some(s) => (
                    s.hit_count.to_string(),
                    if s.disabled { "disabled" } else { "enabled" },
                ),
                None => ("-".into(), "-"),
            };
            vec![
                r.index.to_string(),
                r.rule_type.clone(),
                r.payload.clone(),
                r.proxy.clone(),
                hits,
                state.into(),
            ]
        })
        .collect();
    if rows.is_empty() {
        print_info("No matching rules")?;
    }
    print_table(
        &["Index", "Type", "Payload", "Proxy", "Hits", "State"],
        rows,
    )?;
    Ok(())
}

async fn list_providers(client: &MihomoClient, json: bool) -> anyhow::Result<()> {
    let providers = client.get_rule_providers().await?;
    if json {
        let rows: Vec<_> = providers
            .values()
            .map(|p| {
                json!({
                    "name": p.name, "type": p.vehicle_type, "behavior": p.behavior,
                    "format": p.format, "rule_count": p.rule_count, "updated_at": p.updated_at
                })
            })
            .collect();
        return print_json(&rows);
    }
    if providers.is_empty() {
        return Ok(print_info("No rule providers")?);
    }
    let rows = providers
        .into_values()
        .map(|p| {
            vec![
                p.name,
                p.vehicle_type,
                p.behavior,
                p.format,
                p.rule_count.to_string(),
                p.updated_at.unwrap_or_else(|| "-".into()),
            ]
        })
        .collect();
    print_table(
        &["Provider", "Type", "Behavior", "Format", "Rules", "Updated"],
        rows,
    )?;
    Ok(())
}
