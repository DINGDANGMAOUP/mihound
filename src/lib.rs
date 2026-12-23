//! MiHound is a Rust SDK for the mihomo (Clash.Meta) controller API and local proxy management.
//!
//! In a Tokio application, run `cargo add mihound` for controller access or
//! `cargo add mihound --features local` to also manage profiles and processes.
//! Import types from the crate root with `use mihound::{MihomoClient, Result};`.
//! The docs.rs build includes `local`. The default build omits the `config`,
//! `service` and `version` modules and local diagnostics.
//!
//! [Rust quick start](https://github.com/DINGDANGMAOUP/mihound#rust-sdk) ·
//! [Desktop examples](https://github.com/DINGDANGMAOUP/mihound/tree/main/examples) ·
//! [Migrate from mihomo-rs](https://github.com/DINGDANGMAOUP/mihound/issues/205) ·
//! [Install the separate CLI](https://github.com/DINGDANGMAOUP/mihound#install-the-cli)
//!
//! # Choose an integration
//!
//! - **Existing service** (default features). Use [`MihomoClient::new`] with the
//!   controller URL or IPC path and an optional secret. [`MihomoClient::from_env`]
//!   reads `MIHOMO_CONTROLLER` and optional `MIHOMO_SECRET`. Call
//!   [`MihomoClient::get_version`] to check the connection. Clones share the HTTP pool.
//! - **Bundled binary** (`local`). Give the app its own `MihomoHome::at(dir)`.
//!   Use `KernelLaunch::new(binary, profile)` with the optional `data_dir` for
//!   resources. Call `home.service().start_with(&launch)`. No install is required.
//! - **Managed install** (`local`). Use `MihomoHome::from_env()` to share the CLI
//!   directories. `home.versions().update()` installs and selects a stable build.
//!   `home.service().start()` applies the selected build and profile.
//!   Use `home.client()` to reach an already running kernel.
//!
//! # Building a desktop application
//!
//! - [`MihomoClient::get_proxies`] fetches just the global table. For provider
//!   nodes use [`MihomoClient::get_proxy_catalog`] and [`ProxyCatalog::nodes`].
//!   Store [`ProxyNode::target`] when a row must keep its source across calls.
//!   Render [`ProxyCatalog::group_members`] and pass [`DelayScope::GroupSnapshot`]
//!   to [`MihomoClient::stream_delays`] to keep the same indexes during refresh.
//!   To measure only the current route, use [`MihomoClient::test_group_route`].
//!   Refresh and read [`ProxyInfo::health_for`] for a specific URL after probing.
//!   On a provider page, reuse the loaded [`ProxyProvider`] with
//!   [`MihomoClient::test_provider_node`] or [`DelayScope::ProviderSnapshot`].
//!   [`MihomoClient::test_delays`] collects results in input order.
//! - [`MihomoClient::select_and_observe`] separates an accepted selection from
//!   its subsequent read. An automatic group's [`ProxyInfo::now`] may differ
//!   from the requested member. Inspect [`Connection::hops`] for the actual route and sources.
//! - [`MihomoClient::get_rules`] returns rules in evaluation order. Look up each
//!   `RULE-SET` by name in [`MihomoClient::get_rule_providers`]. Filter live
//!   connections with [`ConnectionSnapshot::matching`]. After confirmation, send
//!   only the selected IDs to [`MihomoClient::close_many`] and check each [`CloseOutcome`].
//! - Read the active settings with [`MihomoClient::get_config`]. Use
//!   [`MihomoClient::patch_config`] for temporary changes and [`ReloadSource`]
//!   for an explicit controller reload. For a managed editor keep the original
//!   `record.read_source()` text, call `service.save_source_if_current` and then
//!   `service.reload_saved(&record, &draft)`. A newer edit returns `ProfileChanged`.
//!   After a restart prompt use `service.restart_saved(&record, &draft)`.
//! - Add `futures-util = "0.3"` to your dependencies and import
//!   `futures_util::StreamExt` to read a [`Subscription`]. Traffic, memory,
//!   logs and full connection snapshots have independent streams. Drop each
//!   stream when the page closes. After a restart, get a fresh client and
//!   snapshot before subscribing again.
//!
//! # Local lifecycle
//!
//! One Home tracks one kernel. Selecting the next profile does not change
//! the running process. Launching returns a `RunningKernel` with a record,
//! an optional probed client and an exit notification. Dropping the handle
//! leaves the kernel running. Keep the record when a window opens. Pass it to
//! `reload_if_current`, `restart_if_current` or `stop_if_current` when the user
//! confirms an operation on this specific run. Refresh on `ServiceChanged`.
#![cfg_attr(
    feature = "local",
    doc = "See [`MihomoHome`], [`KernelLaunch`], [`ServiceManager`] and [`RunningKernel`]."
)]
//!
//! # Errors
//!
//! Use [`MihomoError::operation`], [`MihomoError::status_code`] and [`MihomoError::is_timeout`]
//! for control flow. [`MihomoError::diagnostic`] can contain credentials.
//! Show it only on request in a trusted editor. A lost response to a write
//! leaves its outcome uncertain. Query the service before deciding to repeat it.
#![warn(missing_docs)]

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
