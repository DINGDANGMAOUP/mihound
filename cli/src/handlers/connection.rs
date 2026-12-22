use crate::{
    commands::ConnectionAction,
    output::{print_info, print_json, print_success, print_table},
};
use crate::{target::ControllerOptions, usage};
use anyhow::bail;
use mihound::{CloseOutcome, Connection, ConnectionSnapshot};
use serde::{Serialize, Serializer};
use serde_json::{json, Value};
use std::cmp::Reverse;
use std::io::{self, IsTerminal, Write};

pub async fn handle_connection(
    options: &ControllerOptions,
    action: ConnectionAction,
    json: bool,
) -> anyhow::Result<()> {
    if let ConnectionAction::Close {
        legacy_id: None,
        id: None,
        all,
        filters,
        force,
    } = &action
    {
        if !all && *filters == Default::default() {
            return Err(usage("Specify --id <ID>, at least one filter, or --all"));
        }
        if !force && (json || !io::stdin().is_terminal() || !io::stderr().is_terminal()) {
            return Err(usage(
                "Batch closes with --json or without a terminal require --force",
            ));
        }
    }
    let target = options.resolve().await?;
    let client = &target.client;

    match action {
        ConnectionAction::List(filters) => {
            let snapshot = client.get_connections().await?;
            let connections = snapshot.matching(filters.as_filter())?;
            if json {
                return print_json(&connections.map(connection_json).collect::<Vec<_>>());
            }
            render_list(connections)?;
        }
        ConnectionAction::Stats => {
            let snapshot = client.get_connections().await?;
            if json {
                return print_json(&json!({
                    "count": snapshot.connections.len(),
                    "download_bytes": snapshot.download_total,
                    "upload_bytes": snapshot.upload_total,
                }));
            }
            render_stats(&snapshot)?;
        }
        ConnectionAction::Stream {
            interval,
            stream,
            filters,
        } => {
            let snapshots = match interval {
                Some(ms) => {
                    client
                        .stream_connections_with_interval(std::time::Duration::from_millis(
                            ms.into(),
                        ))
                        .await?
                }
                None => client.stream_connections().await?,
            };
            super::telemetry::consume(snapshots, stream, |snapshot| {
                let mut top: Vec<_> = snapshot.matching(filters.as_filter())?.collect();
                if json {
                    return print_json(&ConnectionFrame {
                        connections: &top,
                        total_count: snapshot.connections.len(),
                        download_bytes: snapshot.download_total,
                        upload_bytes: snapshot.upload_total,
                    });
                }
                render_stats(&snapshot)?;
                if top.len() != snapshot.connections.len() || top.len() > 3 {
                    print_info(format_args!(
                        "Showing {} of {} matches by bytes transferred",
                        top.len().min(3),
                        top.len()
                    ))?;
                }
                let key = |c: &&Connection| Reverse(u128::from(c.download) + u128::from(c.upload));
                if top.len() > 3 {
                    top.select_nth_unstable_by_key(3, key);
                    top.truncate(3);
                }
                top.sort_by_key(key);
                render_list(top)?;
                Ok(())
            })
            .await?;
        }
        ConnectionAction::Close {
            legacy_id,
            id,
            all,
            filters,
            force,
        } => {
            if let Some(id) = id.or(legacy_id) {
                client.close_connection(&id).await?;
                if json {
                    return print_json(&json!({"id":id,"status":"accepted"}));
                }
                print_success(format_args!("Close request accepted for {id}"))?;
                return Ok(());
            }
            if all {
                if force || confirm("Close all connections, including new ones")? {
                    target
                        .confirmed_client()
                        .await?
                        .close_all_connections()
                        .await?;
                    if json {
                        return print_json(&json!({"all":true,"status":"accepted"}));
                    }
                    print_success("Close-all request accepted")?;
                }
                return Ok(());
            }
            let snapshot = client.get_connections().await?;
            let ids: Vec<_> = snapshot
                .matching(filters.as_filter())?
                .map(|c| c.id.as_str())
                .collect();
            if ids.is_empty() {
                if json {
                    return print_json(
                        &json!({"results":[],"accepted":0,"rejected":0,"unknown":0}),
                    );
                }
                print_info("No matching connections")?;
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
            let client = target.confirmed_client().await?;
            let results = client.close_many(ids).await;
            render_close_results(results, json)?;
        }
    }
    Ok(())
}

fn render_close_results(results: Vec<(String, CloseOutcome)>, json: bool) -> anyhow::Result<()> {
    let total = results.len();
    let mut accepted = 0;
    let mut rejected = 0;
    let mut unknown = 0;
    let mut rows = Vec::new();
    for (id, outcome) in results {
        let (status, error) = match outcome {
            CloseOutcome::Accepted => {
                accepted += 1;
                ("accepted", None)
            }
            CloseOutcome::Rejected(err) => {
                rejected += 1;
                ("rejected", Some(err.to_string()))
            }
            CloseOutcome::Unknown(err) => {
                unknown += 1;
                ("unknown", Some(err.to_string()))
            }
        };
        if json {
            rows.push(json!({"id":id,"status":status,"error":error}));
        } else if let Some(message) = error {
            eprintln!("{id} {status}: {message}");
        }
    }
    if json {
        let mut report = json!({"accepted":accepted,"rejected":rejected,"unknown":unknown});
        report["results"] = Value::Array(rows);
        print_json(&report)?;
    } else {
        print_info(format_args!(
            "{accepted} of {total} close requests accepted"
        ))?;
    }
    if accepted != total {
        bail!("Some close requests failed or have an unknown outcome. Check the current list");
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

fn render_stats(snapshot: &ConnectionSnapshot) -> io::Result<()> {
    print_info(format_args!(
        "{} connections, {:.2} MiB downloaded, {:.2} MiB uploaded",
        snapshot.connections.len(),
        snapshot.download_total as f64 / 1048576.0,
        snapshot.upload_total as f64 / 1048576.0
    ))
}

fn endpoint(host: &str, port: &str) -> String {
    if port.is_empty() {
        return host.to_owned();
    }
    if host.parse::<std::net::Ipv6Addr>().is_ok() {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

fn render_list<'a>(connections: impl IntoIterator<Item = &'a Connection>) -> io::Result<()> {
    let rows: Vec<_> = connections
        .into_iter()
        .map(|c| {
            let meta = &c.metadata;
            let host = if meta.host.is_empty() {
                &meta.destination_ip
            } else {
                &meta.host
            };
            let source = if meta.source_ip.is_empty() {
                meta.connection_type.clone()
            } else {
                let addr = endpoint(&meta.source_ip, &meta.source_port);
                format!("{} {addr}", meta.connection_type)
            };
            vec![
                c.id.clone(),
                source,
                endpoint(host, &meta.destination_port),
                if meta.process_path.is_empty() {
                    meta.process.clone()
                } else {
                    meta.process_path.clone()
                },
                if c.rule.is_empty() {
                    "-".into()
                } else if c.rule_payload.is_empty() {
                    c.rule.clone()
                } else {
                    format!("{} ({})", c.rule, c.rule_payload)
                },
                c.hops()
                    .map(|(name, provider)| match provider {
                        Some(p) => format!("{name} [{p}]"),
                        None => name.to_owned(),
                    })
                    .collect::<Vec<_>>()
                    .join(" -> "),
                format!("{:.1} KiB", c.download as f64 / 1024.0),
                format!("{:.1} KiB", c.upload as f64 / 1024.0),
            ]
        })
        .collect();
    if rows.is_empty() {
        print_info("No matching connections")
    } else {
        print_table(
            &[
                "ID", "Source", "Host", "Process", "Rule", "Chain", "Download", "Upload",
            ],
            rows,
        )
    }
}

// The CLI exposes flat, unit-labelled fields. Borrow the SDK snapshot so a
// stream does not copy every string into an intermediate JSON tree.
#[derive(Serialize)]
struct ConnectionRow<'a> {
    chains: &'a [String],
    provider_chains: &'a [String],
    connection_type: &'a str,
    destination_ip: &'a str,
    destination_port: &'a str,
    download_bytes: u64,
    host: &'a str,
    id: &'a str,
    network: &'a str,
    process: &'a str,
    process_path: &'a str,
    rule: &'a str,
    rule_payload: &'a str,
    source_ip: &'a str,
    source_port: &'a str,
    start: &'a str,
    upload_bytes: u64,
}

fn connection_json(connection: &Connection) -> ConnectionRow<'_> {
    let meta = &connection.metadata;
    ConnectionRow {
        chains: &connection.chains,
        provider_chains: &connection.provider_chains,
        connection_type: &meta.connection_type,
        destination_ip: &meta.destination_ip,
        destination_port: &meta.destination_port,
        download_bytes: connection.download,
        host: &meta.host,
        id: &connection.id,
        network: &meta.network,
        process: &meta.process,
        process_path: &meta.process_path,
        rule: &connection.rule,
        rule_payload: &connection.rule_payload,
        source_ip: &meta.source_ip,
        source_port: &meta.source_port,
        start: &connection.start,
        upload_bytes: connection.upload,
    }
}

#[derive(Serialize)]
struct ConnectionFrame<'a> {
    #[serde(serialize_with = "serialize_connections")]
    connections: &'a [&'a Connection],
    total_count: usize,
    download_bytes: u64,
    upload_bytes: u64,
}

fn serialize_connections<S: Serializer>(
    connections: &[&Connection],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.collect_seq(connections.iter().copied().map(connection_json))
}
