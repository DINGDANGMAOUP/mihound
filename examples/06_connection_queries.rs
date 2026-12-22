//! Optional positional filters: HOST CHAIN RULE_TYPE INBOUND_TYPE SOURCE_IP.
//! A full IP literal matches exactly. Other host text is a case-sensitive substring.
use mihound::{ConnectionFilter, MihomoClient, RuleMatch};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = MihomoClient::from_env()?;
    let mut args = std::env::args().skip(1);
    let host = args.next();
    let chain = args.next();
    let rule_type = args.next();
    let inbound_type = args.next();
    let source_ip = args.next().map(|s| s.parse()).transpose()?;
    let snapshot = client.get_connections().await?;
    let matches: Vec<_> = snapshot
        .matching(ConnectionFilter {
            host: host.as_deref(),
            source_ip,
            connection_type: inbound_type.as_deref(),
            chain: chain.as_deref(),
            rule: rule_type.as_deref().map(RuleMatch::Type),
            ..Default::default()
        })?
        .collect();
    println!(
        "{} of {} connections match",
        matches.len(),
        snapshot.connections.len()
    );
    // Inspect the source actually used by each hop, even after a group switch.
    for connection in matches.iter().take(3) {
        let source = &connection.metadata;
        print!("{} {}  ", source.connection_type, source.source_ip);
        if connection.rule.is_empty() {
            print!("No matched rule");
        } else {
            print!("{} {}", connection.rule, connection.rule_payload);
        }
        for (name, provider) in connection.hops() {
            print!(" -> {name}");
            if let Some(source) = provider {
                print!(" [{source}]");
            }
        }
        println!();
    }
    println!(
        "traffic total down={} up={}",
        snapshot.download_total, snapshot.upload_total
    );

    Ok(())
}
