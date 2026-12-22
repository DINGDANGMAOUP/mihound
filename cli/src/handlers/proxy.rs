use crate::{print_info, print_success, print_table, ProxyAction};
use anyhow::Context;
use mihound::config::ConfigManager;
use mihound::core::MihomoClient;

pub async fn handle_proxy(action: ProxyAction) -> anyhow::Result<()> {
    let cm = ConfigManager::new()?;
    let url = cm.get_external_controller().await?;
    let client = MihomoClient::new(&url, None)?;

    match action {
        ProxyAction::List => {
            let snapshot = client.get_proxies().await?;
            let proxies: Vec<_> = snapshot.nodes().collect();
            if proxies.is_empty() {
                print_info("No proxies found");
            } else {
                let rows: Vec<Vec<String>> = proxies
                    .iter()
                    .map(|p| {
                        vec![
                            p.name.into(),
                            p.proxy_type.into(),
                            p.delay_ms
                                .map(|d| format!("{}ms", d))
                                .unwrap_or_else(|| "-".to_string()),
                        ]
                    })
                    .collect();
                print_table(&["Name", "Type", "Delay"], rows);
            }
        }
        ProxyAction::Groups => {
            let snapshot = client.get_proxies().await?;
            let groups: Vec<_> = snapshot.groups().collect();
            if groups.is_empty() {
                print_info("No groups found");
            } else {
                let rows: Vec<Vec<String>> = groups
                    .iter()
                    .map(|g| {
                        vec![
                            g.name.into(),
                            g.group_type.into(),
                            g.now.unwrap_or("-").into(),
                            g.all.len().to_string(),
                        ]
                    })
                    .collect();
                print_table(&["Name", "Type", "Current", "Total"], rows);
            }
        }
        ProxyAction::Switch { group, proxy } => {
            client
                .switch_proxy(&group, &proxy)
                .await
                .with_context(|| format!("Could not switch group {group} to {proxy}"))?;
            print_success(&format!("Switched {} to {}", group, proxy));
        }
        ProxyAction::Test {
            proxy,
            url,
            timeout,
        } => {
            if let Some(proxy) = proxy {
                let delay = client.test_delay(&proxy, &url, timeout).await?;
                print_success(&format!("{}: {}ms", proxy, delay));
            } else {
                let results = client.test_all_delays(&url, timeout).await?;
                let successes = results.values().filter(|r| r.is_ok()).count();
                let rows = results
                    .iter()
                    .map(|(name, delay)| {
                        let display = match delay {
                            Ok(delay) => format!("{delay}ms"),
                            Err(error) => error.to_string(),
                        };
                        vec![name.clone(), display]
                    })
                    .collect();
                print_table(&["Proxy", "Delay or error"], rows);
                println!("{} of {} measurements succeeded", successes, results.len());
                anyhow::ensure!(successes > 0, "No successful delay measurements");
            }
        }
        ProxyAction::Current => {
            let snapshot = client.get_proxies().await?;
            let groups: Vec<_> = snapshot.groups().collect();
            if groups.is_empty() {
                print_info("No groups found");
            } else {
                let rows: Vec<Vec<String>> = groups
                    .iter()
                    .map(|g| vec![g.name.into(), g.now.unwrap_or("-").into()])
                    .collect();
                print_table(&["Group", "Current Proxy"], rows);
            }
        }
    }

    Ok(())
}
