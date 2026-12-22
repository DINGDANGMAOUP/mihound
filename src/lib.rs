//! Control a running mihomo instance with [MihomoClient].
//! Enable the `local` feature to manage installations, profiles and processes.
#[cfg(feature = "local")]
pub mod config;
pub mod connection;
pub mod core;
#[cfg(feature = "local")]
pub mod doctor;
pub mod proxy;
#[cfg(feature = "local")]
pub mod service;
#[cfg(feature = "local")]
pub mod version;

#[cfg(feature = "local")]
pub use config::{ConfigDirInfo, ConfigDirSource, ConfigManager, Profile};
pub use connection::{
    CloseOutcome, Connection, ConnectionFilter, ConnectionMetadata, ConnectionSnapshot,
};
pub use core::{
    ClientOptions, ControllerConfig, Diagnostic, ErrorCode, ErrorDetail, LogEntry, LogLevel,
    MemoryData, MihomoClient, MihomoError, Operation, ReloadSource, Result, RoutingMode,
    RuntimePatch, Subscription, TrafficData, TunConfig, Version,
};
#[cfg(feature = "local")]
pub use doctor::{
    DoctorCheckResult, DoctorExplain, DoctorFixAction, DoctorFixReport, DoctorReport, DoctorStatus,
};
pub use proxy::{DelayHistory, ProxiesResponse, ProxyGroup, ProxyInfo, ProxyNode};
#[cfg(feature = "local")]
pub use service::{ServiceManager, ServiceStatus};
#[cfg(feature = "local")]
pub use version::{Channel, VersionManager};

#[cfg(feature = "local")]
use std::path::Path;

#[cfg(feature = "local")]
pub async fn install_mihomo(version: Option<&str>) -> Result<String> {
    let vm = VersionManager::new()?;
    if let Some(v) = version {
        vm.install(v).await?;
        Ok(v.to_string())
    } else {
        let version = vm.install_channel(Channel::Stable).await?;
        Ok(version)
    }
}

#[cfg(feature = "local")]
pub async fn start_service(config_path: &Path) -> Result<()> {
    let vm = VersionManager::new()?;
    let binary = vm.get_binary_path(None).await?;
    let sm = ServiceManager::new(binary, config_path.to_path_buf())?;
    sm.start().await
}

#[cfg(feature = "local")]
pub async fn stop_service(_config_path: &Path) -> Result<()> {
    ServiceManager::stop_current().await
}

#[cfg(feature = "local")]
pub async fn switch_proxy(group: &str, proxy: &str) -> Result<()> {
    let cm = ConfigManager::new()?;
    let url = cm.get_external_controller().await?;
    let client = MihomoClient::new(&url, None)?;
    client.switch_proxy(group, proxy).await
}
