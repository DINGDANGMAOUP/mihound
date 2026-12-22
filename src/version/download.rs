use super::channel::Package;
use super::manager::BINARY;
use crate::{MihomoError, Result};
use reqwest::Client;
use ring::digest::{Context, SHA256};
use std::fs::File;
use std::io::Seek;
use std::path::Path;
use std::time::Duration;
use tempfile::TempDir;
use tokio::io::AsyncWriteExt;

/// Keep the archive out of the final version directory. Both temporary files
/// and the staged directory are cleaned up if the download is cancelled.
pub(super) async fn stage(client: &Client, package: &Package, directory: &Path) -> Result<TempDir> {
    let expected = package
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|hex| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| {
            MihomoError::version(format!(
                "{} has no SHA-256 digest. Choose a release with verified assets",
                package.build
            ))
        })?;
    let mut response = client
        .get(&package.url)
        .timeout(Duration::from_secs(300))
        .send()
        .await?
        .error_for_status()?;
    crate::core::home::create_private_dir(directory)?;
    let mut archive = tokio::fs::File::from_std(tempfile::tempfile_in(directory)?);
    let mut digest = Context::new(&SHA256);
    while let Some(chunk) = response.chunk().await? {
        digest.update(&chunk);
        archive.write_all(&chunk).await?;
    }
    archive.flush().await?;
    let actual: String = digest
        .finish()
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if !actual.eq_ignore_ascii_case(expected) {
        return Err(MihomoError::version(format!(
            "SHA-256 mismatch for {}",
            package.build
        )));
    }

    let mut file = archive.into_std().await;
    let staged = tempfile::Builder::new()
        .prefix(".install-")
        .tempdir_in(directory)?;
    tokio::task::spawn_blocking(move || {
        file.rewind()?;
        let mut binary = File::create(staged.path().join(BINARY))?;
        let size = extract(file, &mut binary)?;
        if size == 0 {
            return Err(MihomoError::version("Downloaded kernel is empty"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            binary.set_permissions(std::fs::Permissions::from_mode(0o755))?;
        }
        Ok(staged)
    })
    .await
    .map_err(|e| MihomoError::version(format!("Kernel extraction failed: {e}")))?
}

#[cfg(unix)]
fn extract(archive: File, binary: &mut File) -> Result<u64> {
    let mut decoder = flate2::read::GzDecoder::new(archive);
    Ok(std::io::copy(&mut decoder, binary)?)
}

#[cfg(windows)]
fn extract(archive: File, binary: &mut File) -> Result<u64> {
    let mut zip = zip::ZipArchive::new(archive).map_err(|e| MihomoError::version(e.to_string()))?;
    if zip.len() != 1 {
        return Err(MihomoError::version(
            "Expected a single executable in the kernel archive",
        ));
    }
    let mut entry = zip
        .by_index(0)
        .map_err(|e| MihomoError::version(e.to_string()))?;
    if !entry.is_file() || !entry.name().is_ok_and(|name| name.ends_with(".exe")) {
        return Err(MihomoError::version("No kernel executable in the archive"));
    }
    Ok(std::io::copy(&mut entry, binary)?)
}
