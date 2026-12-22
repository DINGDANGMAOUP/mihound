use crate::{print_info, print_success, print_table, ConnectionAction};
use anyhow::{bail, ensure};
use futures_util::StreamExt;
use mihound::{
    CloseOutcome, ConfigManager, Connection, ConnectionFilter, ConnectionSnapshot, MihomoClient,
};
use std::cmp::Reverse;
use std::io::{self, IsTerminal, Write};

pub async fn handle_connection(action: ConnectionAction) -> anyhow::Result<()> {
    let cm = ConfigManager::new()?;
    let url = cm.get_external_controller().await?;
    let client = MihomoClient::new(&url, None)?;

    match action {
        ConnectionAction::List {
            host,
            process,
            rule,
        } => {
            let snapshot = client.get_connections().await?;
            let connections = snapshot.matching(ConnectionFilter {
                host: host.as_deref(),
                process: process.as_deref(),
                rule: rule.as_deref(),
            })?;
            render_list(connections);
        }
        ConnectionAction::Stats => {
            let snapshot = client.get_connections().await?;
            render_stats(&snapshot);
        }
        ConnectionAction::Stream => {
            let mut stream = client.stream_connections().await?;
            eprintln!("Streaming connections (Ctrl+C to stop)");
            while let Some(snapshot) = stream.next().await {
                let snapshot = snapshot?;
                render_stats(&snapshot);
                let mut top: Vec<_> = snapshot.connections.iter().collect();
                let key = |c: &&Connection| Reverse(u128::from(c.download) + u128::from(c.upload));
                if top.len() > 3 {
                    top.select_nth_unstable_by_key(3, key);
                    top.truncate(3);
                }
                top.sort_by_key(key);
                render_list(top);
            }
        }
        ConnectionAction::Close {
            legacy_id,
            id,
            all,
            host,
            process,
            force,
        } => {
            if let Some(id) = id.or(legacy_id) {
                client.close_connection(&id).await?;
                print_success(&format!("Close request accepted for {id}"));
                return Ok(());
            }
            ensure!(
                force || (io::stdin().is_terminal() && io::stderr().is_terminal()),
                "Batch closes in non-interactive mode require --force"
            );
            if all {
                if force || confirm("Close all connections, including new ones")? {
                    client.close_all_connections().await?;
                    print_success("Close-all request accepted");
                }
                return Ok(());
            }
            let snapshot = client.get_connections().await?;
            let ids: Vec<_> = snapshot
                .matching(ConnectionFilter {
                    host: host.as_deref(),
                    process: process.as_deref(),
                    rule: None,
                })?
                .map(|c| c.id.as_str())
                .collect();
            if ids.is_empty() {
                print_info("No matching connections");
                return Ok(());
            }
            if !force
                && !confirm(&format!(
                    "Submit close requests for {} matching connections",
                    ids.len()
                ))?
            {
                return Ok(());
            }
            let mut accepted = 0;
            for (id, outcome) in client.close_many(ids.iter().copied()).await {
                match outcome {
                    CloseOutcome::Accepted => accepted += 1,
                    CloseOutcome::Rejected(err) => eprintln!("{id} rejected: {err}"),
                    CloseOutcome::Unknown(err) => eprintln!("{id} outcome unknown: {err}"),
                }
            }
            println!("{accepted} of {} close requests accepted", ids.len());
            if accepted != ids.len() {
                bail!(
                    "Some close requests failed or have an unknown outcome. Check the current list"
                );
            }
        }
        _ => unreachable!("legacy actions are normalized before dispatch"),
    }
    Ok(())
}

fn confirm(prompt: &str) -> anyhow::Result<bool> {
    eprint!("{prompt}? [y/N] ");
    io::stderr().flush()?;
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    let yes = input.trim().eq_ignore_ascii_case("y");
    if !yes {
        eprintln!("Cancelled");
    }
    Ok(yes)
}

fn render_stats(snapshot: &ConnectionSnapshot) {
    println!(
        "{} connections, {:.2} MiB downloaded, {:.2} MiB uploaded",
        snapshot.connections.len(),
        snapshot.download_total as f64 / 1048576.0,
        snapshot.upload_total as f64 / 1048576.0
    );
}

fn render_list<'a>(connections: impl IntoIterator<Item = &'a Connection>) {
    let rows: Vec<_> = connections
        .into_iter()
        .map(|c| {
            let meta = &c.metadata;
            let host = if meta.host.is_empty() {
                &meta.destination_ip
            } else {
                &meta.host
            };
            vec![
                c.id.clone(),
                format!("{}:{}", host, meta.destination_port),
                meta.process_path.clone(),
                c.rule.clone(),
                c.chains.join(" -> "),
                format!("{:.1} KiB", c.download as f64 / 1024.0),
                format!("{:.1} KiB", c.upload as f64 / 1024.0),
            ]
        })
        .collect();
    if rows.is_empty() {
        print_info("No matching connections");
    } else {
        print_table(
            &[
                "ID", "Host", "Process", "Rule", "Chain", "Download", "Upload",
            ],
            rows,
        );
    }
}
