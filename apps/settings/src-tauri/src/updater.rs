//! GitHub Releases update checker for Camdok.
//!
//! Queries `nocternuss/camdok` releases and opens the official GitHub Releases
//! page in the user's browser instead of downloading and silently executing
//! unsigned installers from `%TEMP%` (avoids antivirus / Safe Browsing
//! false positives).

use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/nocternuss/camdok/releases/latest";
const RELEASES_PREFIX: &str = "https://github.com/nocternuss/camdok/releases/";
const DOWNLOAD_PREFIX: &str = "https://github.com/nocternuss/camdok/releases/download/";
const MAX_INSTALLER_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseUpdate {
    pub version: String,
    pub current_version: String,
    pub notes: String,
    pub release_url: String,
    pub download_url: String,
    pub size: u64,
    pub sha256: Option<String>,
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

pub fn is_release_page(url: &str) -> bool {
    url.starts_with(RELEASES_PREFIX) && !url.contains(char::is_whitespace)
}

pub fn is_allowed_download(url: &str) -> bool {
    url.starts_with(DOWNLOAD_PREFIX) && !url.contains(char::is_whitespace)
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let clean = raw.trim().trim_start_matches(['v', 'V']);
    let core = clean.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer(remote: &str, local: &str) -> bool {
    match (parse_semver(remote), parse_semver(local)) {
        (Some(r), Some(l)) => r > l,
        _ => false,
    }
}

fn client(timeout: Duration) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(10))
        .user_agent(format!("Camdok/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|error| error.to_string())
}

pub fn fetch_latest() -> Result<Option<ReleaseUpdate>, String> {
    let response = client(Duration::from_secs(15))?
        .get(LATEST_RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err(format!("GitHub HTTP {}", response.status().as_u16()));
    }
    let release: GithubRelease = response.json().map_err(|error| error.to_string())?;
    if release.draft || release.prerelease {
        return Ok(None);
    }
    let current = env!("CARGO_PKG_VERSION");
    let remote = release.tag_name.trim().trim_start_matches(['v', 'V']);
    if !is_newer(remote, current) {
        return Ok(None);
    }
    let release_url = if is_release_page(&release.html_url) {
        release.html_url
    } else {
        format!("{RELEASES_PREFIX}tag/v{remote}")
    };
    let asset = release.assets.into_iter().find(|item| {
        let lower = item.name.to_ascii_lowercase();
        (lower.ends_with(".zip") || lower.ends_with(".exe"))
            && item.size <= MAX_INSTALLER_BYTES
            && is_allowed_download(&item.browser_download_url)
    });
    let (download_url, size, sha256) = match asset {
        Some(item) => {
            let digest = item
                .digest
                .as_deref()
                .and_then(|value| value.strip_prefix("sha256:"))
                .map(str::trim)
                .filter(|hex| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
                .map(str::to_ascii_lowercase);
            (item.browser_download_url, item.size, digest)
        }
        None => (release_url.clone(), 0, None),
    };
    Ok(Some(ReleaseUpdate {
        version: remote.to_owned(),
        current_version: current.to_owned(),
        notes: release.body.trim().to_owned(),
        release_url,
        download_url,
        size,
        sha256,
    }))
}

pub fn download_and_install(_app: &AppHandle, update: &ReleaseUpdate) -> Result<(), String> {
    if !is_release_page(&update.release_url) {
        return Err("Blocked untrusted release URL".into());
    }
    camdok_shell::launcher::open(&update.release_url).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_tags() {
        assert_eq!(parse_semver("v1"), Some((1, 0, 0)));
        assert!(is_newer("v2", "1.0.0"));
        assert!(!is_newer("v1", "1.0.0"));
        assert!(is_newer("v0.1.53", "0.1.52"));
        assert!(is_newer("0.2.0", "0.1.99"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("0.1.52", "0.1.52"));
        assert!(!is_newer("0.1.51", "0.1.52"));
    }

    #[test]
    fn enforces_repository_urls() {
        assert!(is_allowed_download(
            "https://github.com/nocternuss/camdok/releases/download/v1/Camdok-v1-win-x64-setup.zip"
        ));
        assert!(!is_allowed_download(
            "https://evil.example/Camdok-kurulum.exe"
        ));
        assert!(is_release_page(
            "https://github.com/nocternuss/camdok/releases/tag/v1"
        ));
        assert!(!is_release_page("https://github.com/other/repo/releases/tag/v1"));
    }
}
