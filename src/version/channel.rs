use crate::core::Result;
use serde::{Deserialize, Serialize};
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Channel {
    Stable,
    Beta,
    Nightly,
}

impl Channel {
    pub fn as_str(&self) -> &str {
        match self {
            Channel::Stable => "stable",
            Channel::Beta => "beta",
            Channel::Nightly => "nightly",
        }
    }
}

impl FromStr for Channel {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "stable" => Ok(Channel::Stable),
            "beta" => Ok(Channel::Beta),
            "nightly" | "alpha" => Ok(Channel::Nightly),
            _ => Err(format!("Invalid channel: {}", s)),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelInfo {
    pub channel: Channel,
    pub version: String,
    pub release_date: String,
}

pub async fn fetch_latest(channel: Channel) -> Result<ChannelInfo> {
    fetch_latest_with_base("https://api.github.com", channel).await
}

async fn fetch_latest_with_base(api_base: &str, channel: Channel) -> Result<ChannelInfo> {
    let url = match channel {
        Channel::Stable => format!("{}/repos/MetaCubeX/mihomo/releases/latest", api_base),
        Channel::Beta | Channel::Nightly => {
            format!("{}/repos/MetaCubeX/mihomo/releases?per_page=20", api_base)
        }
    };

    let client = reqwest::Client::new();
    let resp = client
        .get(&url)
        .header("User-Agent", "mihomo-rs")
        .send()
        .await?;
    if !resp.status().is_success() {
        return Err(crate::core::MihomoError::version(format!(
            "GitHub API error: {}",
            resp.status()
        )));
    }

    let data: serde_json::Value = resp.json().await?;

    let (version, date) = if channel == Channel::Stable {
        let tag = data["tag_name"].as_str().unwrap_or_default().to_string();
        let date = data["published_at"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if tag.is_empty() {
            return Err(crate::core::MihomoError::version("No stable release found"));
        }
        (tag, date)
    } else {
        let empty_vec = vec![];
        let releases = data.as_array().unwrap_or(&empty_vec);
        let selected = match channel {
            Channel::Beta => releases
                .iter()
                .find(|release| release["prerelease"].as_bool().unwrap_or(false)),
            Channel::Nightly => releases
                .iter()
                .find(|release| {
                    let tag = release["tag_name"]
                        .as_str()
                        .unwrap_or_default()
                        .to_lowercase();
                    release["prerelease"].as_bool().unwrap_or(false)
                        || tag.contains("nightly")
                        || tag.contains("alpha")
                })
                .or_else(|| releases.first()),
            Channel::Stable => None,
        };

        if let Some(release) = selected {
            let tag = release["tag_name"].as_str().unwrap_or_default().to_string();
            let date = release["published_at"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            if tag.is_empty() {
                return Err(crate::core::MihomoError::version(
                    "Invalid release data: empty tag_name",
                ));
            }
            (tag, date)
        } else {
            return Err(crate::core::MihomoError::version(
                "No releases found for selected channel",
            ));
        }
    };

    Ok(ChannelInfo {
        channel,
        version,
        release_date: date,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReleaseInfo {
    #[serde(rename = "tag_name")]
    pub version: String,
    pub name: String,
    pub published_at: String,
    pub prerelease: bool,
}

pub async fn fetch_releases(limit: usize) -> Result<Vec<ReleaseInfo>> {
    fetch_releases_with_base("https://api.github.com", limit).await
}

async fn fetch_releases_with_base(api_base: &str, limit: usize) -> Result<Vec<ReleaseInfo>> {
    let client = reqwest::Client::new();
    let resp = client
        .get(format!(
            "{}/repos/MetaCubeX/mihomo/releases?per_page={}",
            api_base, limit
        ))
        .header("User-Agent", "mihomo-rs")
        .send()
        .await?;

    if !resp.status().is_success() {
        return Err(crate::core::MihomoError::version(format!(
            "GitHub API error: {}",
            resp.status()
        )));
    }

    let releases: Vec<ReleaseInfo> = resp.json().await?;
    Ok(releases)
}
