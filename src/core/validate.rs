//! Local paths, profile names and kernel version identifiers.
use super::{ErrorCode, MihomoError, Result};
use std::path::Path;

/// Reject HTTP(S) links in local path fields without echoing a subscription token.
/// This does not check whether the file or directory exists.
pub fn validate_local_path(path: &Path) -> Result<()> {
    let prefix = path.to_str().and_then(|s| s.trim_start().split_once("://"));
    if prefix
        .is_some_and(|(s, _)| s.eq_ignore_ascii_case("http") || s.eq_ignore_ascii_case("https"))
    {
        return Err(MihomoError::config(
            "Expected a local path. Download the subscription YAML before importing it",
        ));
    }
    Ok(())
}

/// Check that a profile name is a single path component, including legacy names.
/// New profiles use names without a YAML extension.
pub fn validate_profile_name(name: &str) -> Result<()> {
    // A local profile is one portable filename, not an upstream release tag.
    if !matches!(name, "" | "." | "..")
        && name.trim() == name
        && !name.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
    {
        return Ok(());
    }
    Err(MihomoError::config_with_code(
        ErrorCode::InvalidProfileName,
        "Expected a profile name such as 'work', without a path or URL",
    ))
}

/// Validate a build directory name, including an optional SemVer build suffix.
pub fn validate_version_name(name: &str) -> Result<()> {
    if !matches!(name, "" | "." | "..")
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-' | b'+'))
    {
        return Ok(());
    }
    Err(MihomoError::version_with_code(
        ErrorCode::InvalidVersion,
        "Expected a kernel version such as v1.19.35, without a path or URL",
    ))
}
