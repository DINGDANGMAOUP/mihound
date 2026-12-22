use crate::{MihomoError, Result};
use reqwest::{Client, Response, StatusCode};
use serde::{Deserialize, Serialize};
use std::{
    str::FromStr,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use url::Url;

const RELEASES: &str = "https://api.github.com/repos/MetaCubeX/mihomo/releases";

/// Named upstream release channel. Parsing `nightly` selects `Alpha`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Channel {
    /// Most recent stable GitHub release.
    Stable,
    /// Upstream beta if available. Missing releases return an error.
    Beta,
    /// Rolling prerelease resolved to a concrete `alpha-<hash>` build.
    Alpha,
}

impl Channel {
    /// Canonical lower-case channel name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Beta => "beta",
            Self::Alpha => "alpha",
        }
    }

    pub(super) fn tag(self) -> Option<&'static str> {
        match self {
            Self::Stable => None,
            Self::Alpha => Some("Prerelease-Alpha"),
            Self::Beta => Some("Prerelease-Beta"),
        }
    }
}

impl FromStr for Channel {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "stable" => Ok(Self::Stable),
            "beta" => Ok(Self::Beta),
            "nightly" | "alpha" => Ok(Self::Alpha),
            _ => Err("Expected stable, beta, alpha or nightly".into()),
        }
    }
}

/// Concrete platform build resolved from a release channel.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelInfo {
    /// Requested release channel.
    pub channel: Channel,
    /// Concrete build identifier for the target architecture.
    pub version: String,
    /// Release publication timestamp from GitHub.
    pub release_date: String,
}

/// One entry in the upstream listing, including rolling release tags.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReleaseInfo {
    /// Release tag, which may name a rolling channel.
    #[serde(rename = "tag_name")]
    pub version: String,
    /// Optional title supplied by the release author.
    pub name: Option<String>,
    /// GitHub publication timestamp for this release.
    pub published_at: String,
    /// Whether the release is marked as a prerelease.
    pub prerelease: bool,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    published_at: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
}

pub(super) struct Package {
    pub build: String,
    /// Release publication timestamp from GitHub.
    pub release_date: String,
    pub url: String,
    pub digest: Option<String>,
}

pub(super) fn client() -> Result<Client> {
    Ok(Client::builder()
        .user_agent(concat!(
            env!("CARGO_PKG_NAME"),
            "/",
            env!("CARGO_PKG_VERSION")
        ))
        .https_only(true)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .build()?)
}

/// Resolve the build available for this platform, including the current rolling build.
pub async fn fetch_latest(channel: Channel) -> Result<ChannelInfo> {
    let package = resolve(&client()?, channel.tag()).await?;
    Ok(ChannelInfo {
        channel,
        version: package.build,
        release_date: package.release_date,
    })
}

fn check_response(response: Response) -> Result<Response> {
    let number = |name: &str| {
        response
            .headers()
            .get(name)?
            .to_str()
            .ok()?
            .parse::<u64>()
            .ok()
    };
    let exhausted = number("x-ratelimit-remaining") == Some(0);
    let retry_after = number("retry-after");
    if response.status() == StatusCode::TOO_MANY_REQUESTS
        || (response.status() == StatusCode::FORBIDDEN && (exhausted || retry_after.is_some()))
    {
        let wait = retry_after.or_else(|| {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
            number("x-ratelimit-reset")?.checked_sub(now)
        });
        return Err(MihomoError::RateLimited {
            status: response.status().as_u16(),
            retry_after_secs: wait,
        });
    }
    Ok(response.error_for_status()?)
}

/// List at most `limit` releases, in the order returned by GitHub.
pub async fn fetch_releases(limit: usize) -> Result<Vec<ReleaseInfo>> {
    let client = client()?;
    let mut releases = Vec::new();
    let per_page = limit.min(100);
    let mut page = 1;
    while releases.len() < limit {
        let response = client
            .get(RELEASES)
            .query(&[("per_page", per_page), ("page", page)])
            .send()
            .await?;
        let items: Vec<ReleaseInfo> = check_response(response)?.json().await?;
        let last = items.len() < per_page;
        releases.extend(items.into_iter().take(limit - releases.len()));
        if last {
            break;
        }
        page += 1;
    }
    Ok(releases)
}

pub(super) async fn resolve(client: &Client, tag: Option<&str>) -> Result<Package> {
    let mut url = Url::parse(RELEASES)?;
    if let Some(tag) = tag {
        url.path_segments_mut()
            .expect("GitHub is an HTTPS URL")
            .extend(["tags", tag]);
    } else {
        url.path_segments_mut()
            .expect("GitHub is an HTTPS URL")
            .push("latest");
    }
    let response = client.get(url).send().await?;
    if response.status() == StatusCode::NOT_FOUND {
        return Err(MihomoError::version(format!(
            "Release or channel '{}' is unavailable",
            tag.unwrap_or("stable")
        )));
    }
    let release: Release = check_response(response)?.json().await?;
    if tag.is_some_and(|requested| requested != release.tag_name) {
        return Err(MihomoError::version("Unexpected release tag"));
    }
    release.package()
}

impl Release {
    fn matches_build(&self, build: &str) -> bool {
        let prefix = match self.tag_name.as_str() {
            "Prerelease-Alpha" => "alpha-",
            "Prerelease-Beta" => "beta-",
            tag => return build == tag,
        };
        build
            .strip_prefix(prefix)
            .is_some_and(|hash| !hash.is_empty() && hash.bytes().all(|b| b.is_ascii_hexdigit()))
    }

    fn package(&self) -> Result<Package> {
        let (os, extension) = match std::env::consts::OS {
            "linux" => ("linux", "gz"),
            "macos" => ("darwin", "gz"),
            "windows" => ("windows", "zip"),
            os => {
                return Err(MihomoError::version(format!(
                    "Unsupported kernel platform {os}"
                )))
            }
        };
        let variants: &[&str] = match std::env::consts::ARCH {
            "x86_64" => &["amd64-v1", "amd64-compatible"],
            "aarch64" => &["arm64"],
            "arm" if cfg!(target_feature = "v7") => &["armv7"],
            arch => {
                return Err(MihomoError::version(format!(
                    "Unsupported kernel architecture {arch}"
                )))
            }
        };
        let suffix = format!(".{extension}");
        for variant in variants {
            let prefix = format!("mihomo-{os}-{variant}-");
            let mut candidates = self.assets.iter().filter_map(|asset| {
                let build = asset.name.strip_prefix(&prefix)?.strip_suffix(&suffix)?;
                self.matches_build(build).then_some((asset, build))
            });
            if let Some((asset, build)) = candidates.next() {
                if candidates.next().is_some() {
                    return Err(MihomoError::version(format!(
                        "Ambiguous {os}-{variant} release assets"
                    )));
                }
                crate::core::validate_version_name(build)?;
                return Ok(Package {
                    build: build.to_owned(),
                    release_date: self.published_at.clone(),
                    url: asset.browser_download_url.clone(),
                    digest: asset.digest.clone(),
                });
            }
        }
        Err(MihomoError::version(format!(
            "No matching {os}-{} asset for {}",
            variants[0], self.tag_name
        )))
    }
}
