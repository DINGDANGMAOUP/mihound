//! Inspect the first ten matching live rules and their immediate group selections.
use mihound::{MihomoClient, Result, RoutingMode};

#[tokio::main]
async fn main() -> Result<()> {
    let client = MihomoClient::from_env()?;
    let config = client.get_config().await.inspect_err(|error| {
        if error.status_code() == Some(401) {
            eprintln!("Check MIHOMO_CONTROLLER and its matching MIHOMO_SECRET");
        } else if let Some(operation) = error.operation() {
            eprintln!("Could not {operation}");
        }
    })?;
    println!("mode={} IPv6 resolution={}", config.mode, config.ipv6);
    if config.mode != RoutingMode::Rule {
        println!("The configured rules are currently bypassed");
        return Ok(());
    }

    // A hit counts rule selection. Inspect live connections for the actual
    // chain and check the requesting application for a successful response.
    let rule_type = std::env::args().nth(1);
    let (proxies, rules, sets) = tokio::try_join!(
        client.get_proxies(),
        client.get_rules(),
        client.get_rule_providers(),
    )?;
    for rule in rules
        .iter()
        .filter(|r| rule_type.as_ref().is_none_or(|t| r.matches_type(t)))
        .take(10)
    {
        let choice = proxies.group(&rule.proxy).and_then(|group| group.now);
        let hits = rule
            .stats
            .as_ref()
            .map(|s| s.hit_count.to_string())
            .unwrap_or_else(|| "-".into());
        print!("#{} {}", rule.index, rule.rule_type);
        if !rule.payload.is_empty() {
            print!(" {}", rule.payload);
        }
        if rule.matches_type("RULE-SET") {
            if let Some(set) = sets.get(&rule.payload) {
                print!(" (size {}, {})", set.rule_count, set.vehicle_type);
            }
        }
        print!(" -> {}", rule.proxy);
        if let Some(name) = choice {
            print!(" -> {name}");
        }
        println!(" (hits: {hits})");
    }
    Ok(())
}
