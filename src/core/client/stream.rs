use super::MihomoClient;
use crate::core::{MihomoError, Result, TrafficData};
use crate::{ConnectionSnapshot, LogEntry, LogLevel, MemoryData, Operation};
use futures_util::{stream, Stream, StreamExt};
use reqwest::header::AUTHORIZATION;
use std::{pin::Pin, time::Duration};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_tungstenite::{
    client_async, connect_async,
    tungstenite::{client::IntoClientRequest, protocol::frame::coding::CloseCode, Message},
    WebSocketStream,
};

/// A pull-based subscription. Dropping it closes the underlying connection.
pub type Subscription<T> = Pin<Box<dyn Stream<Item = Result<T>> + Send>>;

fn messages<S, T>(socket: WebSocketStream<S>, parse: fn(&str) -> Result<T>) -> Subscription<T>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    T: Send + 'static,
{
    Box::pin(stream::try_unfold(socket, move |mut socket| async move {
        while let Some(message) = socket.next().await {
            match message? {
                data @ (Message::Text(_) | Message::Binary(_)) => {
                    let value = parse(&data.into_text()?)?;
                    return Ok(Some((value, socket)));
                }
                Message::Close(Some(frame)) if frame.code != CloseCode::Normal => {
                    return Err(MihomoError::StreamClosed(frame.code.into()));
                }
                Message::Close(_) => break,
                _ => continue,
            }
        }
        Ok(None)
    }))
}

impl MihomoClient {
    async fn subscribe<T: Send + 'static>(
        &self,
        resource: &'static str,
        query: Option<(&str, &str)>,
        parse: fn(&str) -> Result<T>,
    ) -> Result<Subscription<T>> {
        let mut url = self.endpoint.websocket_url(resource)?;
        if let Some((key, value)) = query {
            url.query_pairs_mut().append_pair(key, value);
        }
        let mut request = url.as_str().into_client_request()?;
        if let Some(auth) = &self.endpoint.authorization {
            request.headers_mut().insert(AUTHORIZATION, auth.clone());
        }

        // Only connection setup has a deadline. The consumer owns the live stream.
        tokio::time::timeout(self.ws_connect_timeout, async {
            if let Some(path) = &self.endpoint.ipc {
                #[cfg(unix)]
                let socket = tokio::net::UnixStream::connect(path).await?;
                #[cfg(windows)]
                let socket = tokio::net::windows::named_pipe::ClientOptions::new().open(path)?;
                let (stream, _) = client_async(request, socket).await?;
                Ok(messages(stream, parse))
            } else {
                let (stream, _) = connect_async(request).await?;
                Ok(messages(stream, parse))
            }
        })
        .await
        .map_err(|_| MihomoError::Timeout(resource))?
    }

    /// Receive log levels and text without parsing JSON in the application.
    /// Use [`Self::stream_logs`] for unmodified WebSocket messages.
    pub async fn stream_log_entries(
        &self,
        level: Option<LogLevel>,
    ) -> Result<Subscription<LogEntry>> {
        self.subscribe("logs", level.map(|l| ("level", l.as_str())), |text| {
            Self::parse_response(text.as_bytes(), Operation::StreamLogs)
        })
        .await
    }

    /// Subscribe to raw log messages with an optional kernel-specific level.
    /// Each item is the original text of one WebSocket message.
    pub async fn stream_logs(&self, level: Option<&str>) -> Result<Subscription<String>> {
        self.subscribe("logs", level.map(|l| ("level", l)), |line| {
            Ok(line.to_owned())
        })
        .await
    }

    /// Subscribe to upload and download rates in bytes per second.
    pub async fn stream_traffic(&self) -> Result<Subscription<TrafficData>> {
        self.subscribe("traffic", None, |text| {
            Self::parse_response(text.as_bytes(), Operation::StreamTraffic)
        })
        .await
    }

    /// Receive continuous memory samples. Skip the kernel's initial zero placeholder.
    /// The first usable sample may take two seconds.
    pub async fn stream_memory(&self) -> Result<Subscription<MemoryData>> {
        let samples = self
            .subscribe("memory", None, |text| {
                Self::parse_response::<MemoryData>(text.as_bytes(), Operation::StreamMemory)
            })
            .await?;
        Ok(Box::pin(samples.enumerate().filter_map(
            |(index, sample)| async move {
                match sample {
                    Ok(value) if index == 0 && value.in_use == 0 => None,
                    item => Some(item),
                }
            },
        )))
    }

    /// Receive full snapshots, including totals, at the controller's default interval.
    pub async fn stream_connections(&self) -> Result<Subscription<ConnectionSnapshot>> {
        self.subscribe("connections", None, |text| {
            Self::parse_response(text.as_bytes(), Operation::StreamConnections)
        })
        .await
    }

    /// Receive full connection snapshots at a custom interval in whole milliseconds.
    /// Use a positive 32-bit signed value so the kernel can construct its ticker.
    pub async fn stream_connections_with_interval(
        &self,
        interval: Duration,
    ) -> Result<Subscription<ConnectionSnapshot>> {
        let millis = interval.as_millis();
        if !(1..=i32::MAX as u128).contains(&millis)
            || !interval.subsec_nanos().is_multiple_of(1_000_000)
        {
            return Err(MihomoError::config(
                "Connection interval must be 1 to 2147483647 whole milliseconds",
            ));
        }
        self.subscribe(
            "connections",
            Some(("interval", &millis.to_string())),
            |text| Self::parse_response(text.as_bytes(), Operation::StreamConnections),
        )
        .await
    }
}
