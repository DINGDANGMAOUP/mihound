//! Kernel releases, downloads and installation inventory. Requires the `local` feature.

mod channel;
mod download;
mod manager;

pub use channel::{fetch_latest, fetch_releases, Channel, ChannelInfo, ReleaseInfo};
pub use manager::{VersionInfo, VersionManager};
