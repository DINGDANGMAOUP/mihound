//! Control a running mihomo instance with [MihomoClient].
//! Enable the `local` feature to manage installations, profiles and processes.
#[cfg(feature = "local")]
pub mod config;
pub mod connection;
pub mod core;
pub mod doctor;
pub mod proxy;
pub mod rule;
#[cfg(feature = "local")]
pub mod service;
#[cfg(feature = "local")]
pub mod version;

#[cfg(feature = "local")]
pub use config::{ConfigDirInfo, ConfigDirSource, ConfigManager, Profile};
pub use connection::{
    CloseOutcome, Connection, ConnectionFilter, ConnectionMetadata, ConnectionSnapshot, RuleMatch,
};
#[cfg(feature = "local")]
pub use core::home::MihomoHome;
pub use core::{
    ClientOptions, ControllerConfig, Diagnostic, ErrorCode, ErrorDetail, LogEntry, LogLevel,
    MemoryData, MihomoClient, MihomoError, Operation, ReloadSource, Result, RoutingMode,
    RuntimePatch, Subscription, TrafficData, TunConfig, Version,
};
pub use doctor::{
    DoctorCheckMeta, DoctorCheckResult, DoctorReport, DoctorRunOptions, DoctorStatus,
};
#[cfg(feature = "local")]
pub use doctor::{DoctorFixAction, DoctorFixReport};
pub use proxy::{
    DelayHistory, DelayMeasurement, DelayScope, GroupMember, ProxiesResponse, ProxyCatalog,
    ProxyGroup, ProxyHealth, ProxyInfo, ProxyNode, ProxyProvider, ProxyRef, SelectionOutcome,
    SubscriptionInfo,
};
pub use rule::{Rule, RuleProvider, RuleStats};
#[cfg(feature = "local")]
pub use service::{
    KernelLaunch, ManagedClient, RunRecord, RunningKernel, ServiceManager, ServiceStatus,
};
#[cfg(feature = "local")]
pub use version::{Channel, ChannelInfo, ReleaseInfo, VersionInfo, VersionManager};
