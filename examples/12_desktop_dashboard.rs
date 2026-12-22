//! A read-only desktop page. The UI renders the latest values, not a queue of old frames.
use futures_util::TryStreamExt;
use mihound::{MihomoClient, Result, TrafficData};
use std::time::Duration;
use tokio::sync::watch;

#[derive(Default)]
struct Dashboard {
    connections: usize,
    memory_bytes: Option<u64>,
    rates: Option<TrafficData>,
}

async fn observe(client: &MihomoClient, page: watch::Sender<Dashboard>) -> Result<()> {
    let (mut connections, mut memory, mut traffic) = tokio::try_join!(
        client.stream_connections_with_interval(Duration::from_millis(250)),
        client.stream_memory(),
        client.stream_traffic(),
    )?;
    loop {
        tokio::select! {
            frame = connections.try_next() => {
                let Some(frame) = frame? else { break };
                page.send_modify(|view| view.connections = frame.connections.len());
            }
            sample = memory.try_next() => {
                let Some(sample) = sample? else { break };
                page.send_modify(|view| view.memory_bytes = Some(sample.in_use));
            }
            rates = traffic.try_next() => {
                let Some(rates) = rates? else { break };
                page.send_modify(|view| view.rates = Some(rates));
            }
        }
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let client = MihomoClient::from_env()?;
    let (version, config) = tokio::try_join!(client.get_version(), client.get_config())?;
    println!("Kernel {} in {} mode", version.version, config.mode);

    // Each page or replacement kernel gets its own channel. A slow window
    // sees only the latest values. The example closes after three repaints.
    let (page, ui) = watch::channel(Dashboard::default());
    let window = async {
        for _ in 0..3 {
            tokio::time::sleep(Duration::from_millis(1100)).await;
            let view = ui.borrow();
            println!(
                "connections={} memory_bytes={:?} rates={:?}",
                view.connections, view.memory_bytes, view.rates
            );
        }
    };
    // Dropping the losing future closes its streams. When switching kernels,
    // start a new page with a freshly resolved client and a fresh channel.
    tokio::select! {
        result = observe(&client, page) => result,
        () = window => Ok(()),
    }
}
