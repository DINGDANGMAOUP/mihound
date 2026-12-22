//! Lifecycle and runtime identity for a managed kernel. Requires the `local` feature.

mod launch;
mod manager;
mod process;
mod record;

pub use launch::{KernelLaunch, RunningKernel};
pub use manager::{ManagedClient, ServiceManager};
pub use record::{RunRecord, ServiceStatus};
