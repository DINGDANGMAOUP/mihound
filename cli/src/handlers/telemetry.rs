use crate::commands::StreamOptions;
use crate::output::{print_info, print_json};
use futures_util::StreamExt;
use mihound::{MihomoClient, Subscription};
use serde_json::json;

pub(super) async fn consume<T>(
    stream: Subscription<T>,
    options: StreamOptions,
    mut render: impl FnMut(T) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let mut stream = stream.take(options.count.map_or(usize::MAX, |n| n.get()));
    let interrupt = tokio::signal::ctrl_c();
    tokio::pin!(interrupt);
    loop {
        tokio::select! {
            result = &mut interrupt => return Ok(result?),
            item = stream.next() => match item {
                Some(item) => render(item?)?,
                None => return Ok(()),
            },
        }
    }
}

pub async fn handle_logs(
    client: &MihomoClient,
    level: Option<mihound::LogLevel>,
    options: StreamOptions,
    json: bool,
) -> anyhow::Result<()> {
    let stream = client.stream_log_entries(level).await?;
    consume(stream, options, |log| {
        if json {
            return print_json(&log);
        }
        print_info(format_args!("[{}] {}", log.level, log.payload.trim_end()))?;
        Ok(())
    })
    .await
}

pub async fn handle_traffic(
    client: &MihomoClient,
    options: StreamOptions,
    json: bool,
) -> anyhow::Result<()> {
    consume(client.stream_traffic().await?, options, |traffic| {
        if json {
            return print_json(&json!({"upload_bytes_per_second": traffic.up, "download_bytes_per_second": traffic.down}));
        }
        print_info(format_args!("↑ {} KiB/s  ↓ {} KiB/s", traffic.up / 1024, traffic.down / 1024))?;
        Ok(())
    }).await
}

pub async fn handle_memory(
    client: &MihomoClient,
    watch: bool,
    count: Option<std::num::NonZeroUsize>,
    json: bool,
) -> anyhow::Result<()> {
    if watch || count.is_some() {
        consume(
            client.stream_memory().await?,
            StreamOptions { count },
            |sample| render_memory(sample, json),
        )
        .await
    } else {
        render_memory(client.get_memory().await?, json)
    }
}

fn render_memory(memory: mihound::MemoryData, json: bool) -> anyhow::Result<()> {
    let limit = (memory.os_limit > 0).then_some(memory.os_limit);
    if json {
        return print_json(&json!({"in_use_bytes":memory.in_use, "os_limit_bytes":limit}));
    }
    print_info(format_args!(
        "In use: {:.1} MiB",
        memory.in_use as f64 / 1048576.0
    ))?;
    match limit {
        Some(value) => print_info(format_args!(
            "OS limit: {:.1} MiB",
            value as f64 / 1048576.0
        )),
        None => print_info("OS limit: not reported"),
    }?;
    Ok(())
}
