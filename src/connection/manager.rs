use crate::core::{Connection, ConnectionSnapshot, ConnectionsResponse, MihomoClient, Result};

pub struct ConnectionManager {
    client: MihomoClient,
}

impl ConnectionManager {
    pub fn new(client: MihomoClient) -> Self {
        Self { client }
    }

    pub async fn list(&self) -> Result<Vec<Connection>> {
        let response = self.client.get_connections().await?;
        log::debug!("Listed {} active connections", response.connections.len());
        Ok(response.connections)
    }

    pub async fn get_all(&self) -> Result<ConnectionsResponse> {
        self.client.get_connections().await
    }

    pub async fn close(&self, id: &str) -> Result<()> {
        self.client.close_connection(id).await
    }

    pub async fn close_all(&self) -> Result<()> {
        self.client.close_all_connections().await
    }

    pub async fn filter_by_host(&self, host: &str) -> Result<Vec<Connection>> {
        let connections = self.list().await?;
        let filtered: Vec<Connection> = connections
            .into_iter()
            .filter(|c| matches_host_filter(c, host))
            .collect();
        log::debug!(
            "Filtered {} connections matching host '{}'",
            filtered.len(),
            host
        );
        Ok(filtered)
    }

    pub async fn filter_by_process(&self, process: &str) -> Result<Vec<Connection>> {
        let connections = self.list().await?;
        let filtered: Vec<Connection> = connections
            .into_iter()
            .filter(|c| c.metadata.process_path.contains(process))
            .collect();
        log::debug!(
            "Filtered {} connections matching process '{}'",
            filtered.len(),
            process
        );
        Ok(filtered)
    }

    pub async fn filter_by_rule(&self, rule: &str) -> Result<Vec<Connection>> {
        let connections = self.list().await?;
        let filtered: Vec<Connection> = connections
            .into_iter()
            .filter(|c| c.rule.contains(rule))
            .collect();
        log::debug!(
            "Filtered {} connections matching rule '{}'",
            filtered.len(),
            rule
        );
        Ok(filtered)
    }

    pub async fn get_statistics(&self) -> Result<(u64, u64, usize)> {
        let response = self.client.get_connections().await?;
        Ok((
            response.download_total,
            response.upload_total,
            response.connections.len(),
        ))
    }

    pub async fn stream(&self) -> Result<tokio::sync::mpsc::UnboundedReceiver<ConnectionSnapshot>> {
        self.client.stream_connections().await
    }

    pub async fn close_by_host(&self, host: &str) -> Result<usize> {
        let connections = self.filter_by_host(host).await?;
        let count = connections.len();
        for conn in connections {
            self.close(&conn.id).await?;
        }
        log::debug!("Closed {} connections for host '{}'", count, host);
        Ok(count)
    }

    pub async fn close_by_process(&self, process: &str) -> Result<usize> {
        let connections = self.filter_by_process(process).await?;
        let count = connections.len();
        for conn in connections {
            self.close(&conn.id).await?;
        }
        log::debug!("Closed {} connections for process '{}'", count, process);
        Ok(count)
    }
}

fn matches_host_filter(connection: &Connection, host_filter: &str) -> bool {
    connection.metadata.host.contains(host_filter)
        || connection.metadata.destination_ip.contains(host_filter)
}
