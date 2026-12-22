use crate::{
    commands::{ProxyAction, ProxySource},
    output::{print_info, print_json, print_success, print_table},
};
use anyhow::{ensure, Context};
use futures_util::{Stream, StreamExt};
use mihound::{
    DelayMeasurement, DelayScope, MihomoClient, MihomoError, ProxyInfo, ProxyNode, ProxyProvider,
    SelectionOutcome,
};
use serde_json::json;
use std::io::{self, IsTerminal};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const DEFAULT_PROBE_URL: &str = "http://www.gstatic.com/generate_204";

pub async fn handle_proxy(
    client: &MihomoClient,
    action: ProxyAction,
    json: bool,
) -> anyhow::Result<()> {
    match action {
        ProxyAction::List { source, group } => {
            if let Some(group) = group {
                let catalog = client.get_proxy_catalog().await?;
                return list_members(catalog.group_members(&group)?, json);
            }
            if let Some(provider) = source.provider {
                return list_nodes(client.get_proxy_provider(&provider).await?.nodes(), json);
            }
            if source.global {
                return list_nodes(client.get_proxies().await?.nodes(), json);
            }
            list_nodes(client.get_proxy_catalog().await?.nodes(), json)?;
        }
        ProxyAction::Providers => return list_providers(client, json).await,
        ProxyAction::UpdateProvider { provider } => {
            client.update_proxy_provider(&provider).await?;
            if json {
                return print_json(&json!({"provider":provider,"status":"accepted"}));
            }
            print_success(format_args!("Refreshed provider {provider}"))?;
        }
        ProxyAction::CheckProvider { provider } => {
            client.health_check_proxy_provider(&provider).await?;
            if json {
                return print_json(&json!({"provider":provider,"status":"accepted"}));
            }
            print_success(format_args!("Health check accepted for {provider}"))?;
        }
        ProxyAction::Groups | ProxyAction::Current => {
            let snapshot = client.get_proxies().await?;
            let current = matches!(action, ProxyAction::Current);
            if json {
                if current {
                    let rows: Vec<_> = snapshot
                        .groups()
                        .map(|g| json!({"name":g.name,"now":g.now}))
                        .collect();
                    return print_json(&rows);
                }
                return print_json(&snapshot.groups().collect::<Vec<_>>());
            }
            let rows: Vec<_> = snapshot
                .groups()
                .map(|group| {
                    let now = group.now.unwrap_or("-").into();
                    if current {
                        vec![group.name.into(), now]
                    } else {
                        vec![
                            group.name.into(),
                            group.group_type.into(),
                            now,
                            group.fixed.unwrap_or("-").into(),
                            group.all.len().to_string(),
                        ]
                    }
                })
                .collect();
            if rows.is_empty() {
                print_info("No groups found")?;
            }
            let headers: &[&str] = if current {
                &["Group", "Current proxy"]
            } else {
                &["Name", "Type", "Current", "Pinned", "Total"]
            };
            print_table(headers, rows)?;
        }
        ProxyAction::Show { name, source } => {
            if let Some(key) = source.provider {
                let provider = client.get_proxy_provider(&key).await?;
                let info = provider
                    .proxies
                    .iter()
                    .find(|p| p.name == name)
                    .with_context(|| format!("No proxy named '{name}' in '{}'", provider.name))?;
                show_proxy(&name, Some(&provider), info, json)?;
            } else if source.global {
                let info = client
                    .get_proxy(&name)
                    .await
                    .with_context(|| format!("Could not inspect '{name}'"))?;
                show_proxy(&name, None, &info, json)?;
            } else {
                let catalog = client.get_proxy_catalog().await?;
                let (info, provider) = catalog.lookup(&name)?;
                show_proxy(&name, provider, info, json)?;
            }
        }
        ProxyAction::Reset { group } => {
            let accepted = client
                .reset_and_observe(&group)
                .await
                .with_context(|| format!("Could not resume automatic selection for '{group}'"))?;
            return report_selection(accepted, json);
        }
        ProxyAction::Switch { group, proxy } => {
            let accepted = client
                .select_and_observe(&group, &proxy)
                .await
                .with_context(|| format!("Could not switch group {group} to {proxy}"))?;
            return report_selection(accepted, json);
        }
        ProxyAction::Test {
            proxy,
            source,
            group,
            url,
            timeout,
        } => {
            let timeout = Duration::from_millis(timeout.into());
            let url = url.as_deref();
            if let Some(name) = proxy {
                let (delay, provider) = measure_one(client, &name, source, url, timeout)
                    .await
                    .with_context(|| format!("Could not measure '{name}'"))?;
                let ms = delay.as_millis();
                if json {
                    return print_json(&json!({"name":name, "provider":provider, "delay_ms":ms}));
                }
                print_success(format_args!("{name}: {ms}ms"))?;
                return Ok(());
            }
            let catalog;
            let provider;
            let (scope, url) = if let Some(ref name) = group {
                catalog = client.get_proxy_catalog().await?;
                let configured = catalog.global.group(name).and_then(|g| g.test_url);
                (
                    DelayScope::GroupSnapshot {
                        catalog: &catalog,
                        name,
                    },
                    url.or(configured),
                )
            } else if let Some(name) = source.provider {
                provider = client.get_proxy_provider(&name).await?;
                (
                    DelayScope::ProviderSnapshot(&provider),
                    url.or_else(|| provider_url(&provider)),
                )
            } else if source.global {
                (DelayScope::Global, url)
            } else {
                (DelayScope::All, url)
            };
            let probes = client
                .stream_delays(scope, url.unwrap_or(DEFAULT_PROBE_URL), timeout)
                .await?;
            render_measurements(probes, json).await?;
        }
    }
    Ok(())
}

async fn measure_one(
    client: &MihomoClient,
    name: &str,
    source: ProxySource,
    url: Option<&str>,
    timeout: Duration,
) -> mihound::Result<(Duration, Option<String>)> {
    let catalog;
    let global;
    let explicit;
    let (group, provider) = if let Some(key) = source.provider {
        explicit = client.get_proxy_provider(&key).await?;
        (None, Some(&explicit))
    } else if source.global {
        global = client.get_proxy(name).await?;
        (global.as_group(), None)
    } else {
        catalog = client.get_proxy_catalog().await?;
        let (info, provider) = catalog.lookup(name)?;
        (info.as_group(), provider)
    };
    if let Some(provider) = provider {
        let url = url
            .or_else(|| provider_url(provider))
            .unwrap_or(DEFAULT_PROBE_URL);
        let delay = client
            .test_provider_node(provider, name, url, timeout)
            .await?;
        return Ok((delay, Some(provider.name.clone())));
    }
    let delay = if let Some(group) = group {
        let url = url.or(group.test_url).unwrap_or(DEFAULT_PROBE_URL);
        client.test_group_route(&group, url, timeout).await?
    } else {
        client
            .test_delay(name, url.unwrap_or(DEFAULT_PROBE_URL), timeout)
            .await?
    };
    Ok((delay, None))
}

async fn list_providers(client: &MihomoClient, json: bool) -> anyhow::Result<()> {
    let providers = client.get_proxy_providers().await?;
    let external = providers.values().filter(|p| !p.is_compatible());
    if json {
        return print_json(
            &external
                .map(|p| {
                    json!({
                        "name": p.name, "type": p.vehicle_type,
                        "updated_at": p.updated_at, "count": p.proxies.len(),
                        "subscription": p.subscription_info.as_ref().map(|s| json!({
                            "upload_bytes": s.upload_bytes, "download_bytes": s.download_bytes,
                            "total_bytes": s.total_bytes, "expires_at": s.expires_at
                        }))
                    })
                })
                .collect::<Vec<_>>(),
        );
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64;
    let rows: Vec<_> = external
        .map(|p| {
            let (usage, expiry) = subscription_cells(p.subscription_info.as_ref(), now);
            vec![
                p.name.clone(),
                p.vehicle_type.clone(),
                p.proxies.len().to_string(),
                usage,
                expiry,
                p.updated_at.clone().unwrap_or_else(|| "-".into()),
            ]
        })
        .collect();
    if rows.is_empty() {
        print_info("No external proxy providers")?;
    }
    print_table(
        &[
            "Provider",
            "Type",
            "Nodes",
            "Used / limit GiB",
            "Expires",
            "Updated",
        ],
        rows,
    )?;
    Ok(())
}

fn subscription_cells(info: Option<&mihound::SubscriptionInfo>, now: i64) -> (String, String) {
    let Some(info) = info else {
        return ("-".into(), "-".into());
    };
    const GIB: f64 = 1_073_741_824.0;
    let used = (info.upload_bytes as f64 + info.download_bytes as f64) / GIB;
    let total = if info.total_bytes > 0 {
        format!("{:.2}", info.total_bytes as f64 / GIB)
    } else {
        "-".into()
    };
    let expiry = match info.expires_at {
        t if t <= 0 => "-".into(),
        t if t <= now => "expired".into(),
        t if t - now < 86_400 => "<1d".into(),
        t => format!("{}d", (t - now) / 86_400),
    };
    (format!("{used:.2} / {total}"), expiry)
}

async fn render_measurements(
    mut probes: impl Stream<Item = DelayMeasurement> + Unpin,
    json: bool,
) -> anyhow::Result<()> {
    // Count scheduled rows, not the last group index. Skipped actions leave gaps.
    let (total, upper) = probes.size_hint();
    let progress = !json
        && total > 0
        && upper == Some(total)
        && io::stdout().is_terminal()
        && io::stderr().is_terminal();
    let mut results = Vec::with_capacity(total);
    if progress {
        eprint!("Measuring routes 0/{total}");
    }
    while let Some(row) = probes.next().await {
        results.push(row);
        if progress {
            eprint!("\rMeasuring routes {}/{total}", results.len());
        }
    }
    if progress {
        eprintln!();
    }
    results.sort_unstable_by_key(|row| row.index);
    let succeeded = results.iter().filter(|row| row.delay.is_ok()).count();
    if json {
        #[derive(serde::Serialize)]
        struct Report<'a> {
            results: &'a [DelayMeasurement],
            succeeded: usize,
            failed: usize,
        }
        print_json(&Report {
            results: &results,
            succeeded,
            failed: results.len() - succeeded,
        })?;
    } else {
        let rows = results
            .iter()
            .map(|row| {
                let delay = match &row.delay {
                    Ok(d) => format!("{}ms", d.as_millis()),
                    Err(error) => error.to_string(),
                };
                vec![
                    row.name.clone(),
                    row.provider.as_deref().unwrap_or("-").into(),
                    delay,
                ]
            })
            .collect();
        print_table(&["Proxy", "Provider", "Delay or error"], rows)?;
        print_info(format_args!(
            "{succeeded} of {} routes returned a delay",
            results.len()
        ))?;
    }
    if results
        .iter()
        .any(|row| matches!(row.delay, Err(MihomoError::AmbiguousProxy(_))))
    {
        eprintln!("Ambiguous members were skipped. Measure a single node with --provider <NAME> or --global.");
    }
    ensure!(succeeded > 0, "No successful delay measurements");
    Ok(())
}

fn provider_url(provider: &ProxyProvider) -> Option<&str> {
    provider.test_url.as_deref().filter(|url| !url.is_empty())
}

fn list_members<'a>(
    members: impl Iterator<Item = mihound::GroupMember<'a>>,
    json: bool,
) -> anyhow::Result<()> {
    if json {
        return print_json(&members.collect::<Vec<_>>());
    }
    let rows = members
        .map(|row| {
            let mut cells = vec![
                row.index.to_string(),
                row.name.into(),
                match (row.current, row.pinned) {
                    (true, true) => "now+pin",
                    (true, false) => "now",
                    (false, true) => "pin",
                    (false, false) => "-",
                }
                .into(),
            ];
            match row.proxy {
                Ok(node) => cells.extend([
                    node.provider.unwrap_or("global").into(),
                    node.proxy_type.into(),
                    delay_cell(node.delay_ms),
                    alive_cell(node.alive).into(),
                ]),
                Err(error) => {
                    let source = if matches!(error, MihomoError::AmbiguousProxy(_)) {
                        "ambiguous"
                    } else {
                        "missing"
                    };
                    cells.extend([source.into(), "-".into(), "-".into(), "-".into()]);
                }
            }
            cells
        })
        .collect::<Vec<_>>();
    if rows.is_empty() {
        print_info("No group members")?;
    }
    print_table(
        &["#", "Member", "State", "Source", "Type", "Delay", "Alive"],
        rows,
    )?;
    Ok(())
}

fn delay_cell(ms: Option<u32>) -> String {
    ms.map(|d| format!("{d}ms")).unwrap_or_else(|| "-".into())
}

fn alive_cell(alive: Option<bool>) -> &'static str {
    match alive {
        Some(true) => "yes",
        Some(false) => "no",
        None => "-",
    }
}

fn list_nodes<'a>(nodes: impl Iterator<Item = ProxyNode<'a>>, json: bool) -> anyhow::Result<()> {
    if json {
        return print_json(&nodes.collect::<Vec<_>>());
    }
    let rows: Vec<_> = nodes
        .map(|node| {
            vec![
                node.name.into(),
                node.provider.unwrap_or("-").into(),
                node.proxy_type.into(),
                if node.builtin { "yes" } else { "no" }.into(),
                delay_cell(node.delay_ms),
                alive_cell(node.alive).into(),
            ]
        })
        .collect();
    if rows.is_empty() {
        print_info("No proxies found")?;
    }
    print_table(
        &["Name", "Provider", "Type", "Built-in", "Delay", "Alive"],
        rows,
    )?;
    Ok(())
}

// Automatic groups can acknowledge a pin while still routing through another member.
fn report_selection(outcome: SelectionOutcome, json: bool) -> anyhow::Result<()> {
    let group = outcome.group;
    let requested = outcome.requested.as_deref();
    let observed = outcome.observed.is_ok();
    let (now, fixed) = match outcome.observed {
        Ok(info) => (info.now, info.fixed),
        Err(error) => {
            eprintln!("Request accepted, but the current selection could not be read ({error}). Check `proxy show <GROUP>`.");
            (None, None)
        }
    };
    if json {
        let mut result =
            json!({"group":group,"status":"accepted","observed":observed,"now":now,"fixed":fixed});
        if let Some(proxy) = requested {
            result["proxy"] = proxy.into();
        }
        return print_json(&result);
    }
    match requested {
        Some(proxy) if now.as_deref() == Some(proxy) && fixed.is_none() => {
            print_success(format_args!("Switched {group} to {proxy}"))?;
            return Ok(());
        }
        Some(proxy) => print_info(format_args!("Requested {proxy} for {group}"))?,
        None => print_info(format_args!("Requested automatic selection for {group}"))?,
    }
    print_selection(now.as_deref(), fixed.as_deref())
}

fn print_selection(now: Option<&str>, fixed: Option<&str>) -> anyhow::Result<()> {
    print_info(format_args!("Current {}", now.unwrap_or("unknown")))?;
    if let Some(pin) = fixed {
        print_info(format_args!(
            "Pinned to {pin}. Use `proxy reset <GROUP>` to clear the pin"
        ))?;
        if now.is_some_and(|choice| choice != pin) {
            print_info("The pin is inactive. Run `proxy test --group <GROUP>` and check `proxy list --group <GROUP>`")?;
        }
    }
    Ok(())
}

fn show_proxy(
    name: &str,
    provider: Option<&ProxyProvider>,
    info: &ProxyInfo,
    json: bool,
) -> anyhow::Result<()> {
    let fixed = info.fixed.as_deref();
    let configured = provider
        .and_then(provider_url)
        .or_else(|| info.test_url.as_deref().filter(|s| !s.is_empty()));
    let (alive, delay_ms) = match configured {
        Some(url) => {
            let health = info.health_for(url);
            (
                health.map(|h| h.alive),
                health.and_then(|h| h.latest_delay_ms()),
            )
        }
        None => (info.alive, info.latest_delay_ms()),
    };
    let expected_status = provider
        .and_then(|p| p.expected_status.as_deref())
        .or(info.expected_status.as_deref());
    let provider = provider.map(|p| p.name.as_str());
    if json {
        return print_json(&json!({
            "name":name, "type":info.proxy_type, "alive":alive, "delay_ms":delay_ms,
            "all":info.all, "now":info.now, "fixed":fixed, "provider":provider, "hidden":info.hidden,
            "id":info.id, "udp":info.udp, "expected_status":expected_status
        }));
    }
    print_info(format_args!("{name} ({})", info.proxy_type))?;
    if let Some(provider) = provider {
        print_info(format_args!("Provider {provider}"))?;
    }
    if let Some(status) = expected_status.filter(|s| !matches!(*s, "" | "*")) {
        print_info(format_args!("Expected HTTP status {status}"))?;
    }
    if info.is_group() {
        print_selection(info.now.as_deref(), fixed)?;
        let members = info.all.as_deref().unwrap_or_default();
        if members.is_empty() {
            print_info("No members")?;
        }
        for member in members {
            let marker = if info.now.as_ref() == Some(member) {
                "*"
            } else {
                " "
            };
            print_info(format_args!("{marker} {member}"))?;
        }
    } else {
        print_info(format_args!(
            "Alive {}",
            match alive {
                Some(true) => "yes",
                Some(false) => "no",
                None => "unknown",
            }
        ))?;
        match delay_ms {
            Some(delay) => print_info(format_args!("Last delay {delay} ms"))?,
            None => print_info("Last delay unavailable")?,
        }
    }
    Ok(())
}
