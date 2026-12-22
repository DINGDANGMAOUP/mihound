//! Controller transport, common response types and SDK errors.

mod client;
pub(crate) mod error;
#[cfg(feature = "local")]
pub(crate) mod home;
#[cfg(feature = "local")]
mod port;
pub(crate) mod types;
#[cfg(feature = "local")]
mod validate;

pub use client::{ClientOptions, MihomoClient, Subscription};
pub use error::{Diagnostic, ErrorCode, ErrorDetail, MihomoError, Operation, Result};
#[cfg(feature = "local")]
pub(crate) use port::find_available_port;
pub use types::*;
#[cfg(feature = "local")]
pub use validate::{validate_local_path, validate_profile_name, validate_version_name};
