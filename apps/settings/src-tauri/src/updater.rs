//! GitHub Releases auto-updater for Camdok.
//!
//! Queries `nocternuss/camdok` releases, streams `Camdok-kurulum.exe` with live
//! progress events, verifies the SHA-256 digest published by GitHub when
//! available, and runs the installer silently in `/S /UPDATE` mode so user
//! settings stay intact and the dock restarts automatically.

use std::{
    fs::{self, File},
    io::{Read, Write},
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};

const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/nocternuss/camdok/releases/latest";
const RELEASES_PREFIX: &str = "https://github.com/nocternuss/camdok/releases/";
const DOWNLOAD_PREFIX: &str = "https://github.com/nocternuss/camdok/releases/download/";
const INSTALLER_ASSET: &str = "Camdok-kurulum.exe";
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

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    pub stage: &'static str,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub bytes_per_sec: u64,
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
    let minor = parts.next()?.parse().ok()?;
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
    let asset = release
        .assets
        .into_iter()
        .find(|item| {
            item.name.eq_ignore_ascii_case(INSTALLER_ASSET)
                && is_allowed_download(&item.browser_download_url)
        })
        .ok_or_else(|| "Installer asset not found in latest release".to_owned())?;
    if asset.size > MAX_INSTALLER_BYTES {
        return Err("Installer exceeds maximum expected size".into());
    }
    let sha256 = asset
        .digest
        .as_deref()
        .and_then(|value| value.strip_prefix("sha256:"))
        .map(str::trim)
        .filter(|hex| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase);
    let release_url = if is_release_page(&release.html_url) {
        release.html_url
    } else {
        format!("{RELEASES_PREFIX}tag/v{remote}")
    };
    Ok(Some(ReleaseUpdate {
        version: remote.to_owned(),
        current_version: current.to_owned(),
        notes: release.body.trim().to_owned(),
        release_url,
        download_url: asset.browser_download_url,
        size: asset.size,
        sha256,
    }))
}

fn temp_installer_path(version: &str) -> PathBuf {
    let safe: String = version
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' })
        .collect();
    std::env::temp_dir().join(format!("Camdok-update-{safe}.exe"))
}

pub fn download_and_install(app: &AppHandle, update: &ReleaseUpdate) -> Result<(), String> {
    if !is_allowed_download(&update.download_url) {
        return Err("Blocked untrusted download URL".into());
    }
    let mut response = client(Duration::from_secs(300))?
        .get(&update.download_url)
        .send()
        .map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err(format!("Download failed (HTTP {})", response.status().as_u16()));
    }
    let total = response
        .content_length()
        .or((update.size > 0).then_some(update.size));
    if let Some(expected) = total
        && expected > MAX_INSTALLER_BYTES
    {
        return Err("Installer exceeds maximum allowed size".into());
    }

    let path = temp_installer_path(&update.version);
    let _ = fs::remove_file(&path);
    let mut file = File::create(&path).map_err(|error| error.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 32 * 1024];
    let mut downloaded = 0u64;
    let started = Instant::now();
    let mut last_emit = Instant::now() - Duration::from_secs(1);

    let _ = app.emit(
        "update-progress",
        UpdateProgress {
            stage: "downloading",
            downloaded: 0,
            total,
            bytes_per_sec: 0,
        },
    );

    let result = (|| -> Result<(), String> {
        loop {
            let read = response.read(&mut buf).map_err(|error| error.to_string())?;
            if read == 0 {
                break;
            }
            downloaded += read as u64;
            if downloaded > MAX_INSTALLER_BYTES {
                return Err("Installer exceeded maximum allowed size".into());
            }
            file.write_all(&buf[..read])
                .map_err(|error| error.to_string())?;
            hasher.update(&buf[..read]);
            if last_emit.elapsed() >= Duration::from_millis(65) {
                let elapsed = started.elapsed().as_secs_f64().max(0.05);
                let bytes_per_sec = (downloaded as f64 / elapsed) as u64;
                let _ = app.emit(
                    "update-progress",
                    UpdateProgress {
                        stage: "downloading",
                        downloaded,
                        total,
                        bytes_per_sec,
                    },
                );
                last_emit = Instant::now();
            }
        }
        file.flush().map_err(|error| error.to_string())?;
        Ok(())
    })();

    drop(file);
    if let Err(error) = result {
        let _ = fs::remove_file(&path);
        return Err(error);
    }

    let elapsed = started.elapsed().as_secs_f64().max(0.05);
    let _ = app.emit(
        "update-progress",
        UpdateProgress {
            stage: "verifying",
            downloaded,
            total: total.or(Some(downloaded)),
            bytes_per_sec: (downloaded as f64 / elapsed) as u64,
        },
    );

    if let Some(expected_hex) = update.sha256.as_deref() {
        let actual_hex: String = hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if actual_hex != expected_hex {
            let _ = fs::remove_file(&path);
            return Err("SHA-256 checksum mismatch".into());
        }
    }

    let _ = app.emit(
        "update-progress",
        UpdateProgress {
            stage: "installing",
            downloaded,
            total: total.or(Some(downloaded)),
            bytes_per_sec: 0,
        },
    );

    // Silent update mode: NSIS hooks cleanly quit camdok.exe, preserve all
    // user settings & autostart, swap binaries, and relaunch the new dock.
    Command::new(&path)
        .args(["/S", "/UPDATE"])
        .spawn()
        .map_err(|error| {
            let _ = fs::remove_file(&path);
            error.to_string()
        })?;

    std::thread::sleep(Duration::from_millis(350));
    app.exit(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_tags() {
        assert!(is_newer("v0.1.53", "0.1.52"));
        assert!(is_newer("0.2.0", "0.1.99"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("0.1.52", "0.1.52"));
        assert!(!is_newer("0.1.51", "0.1.52"));
    }

    #[test]
    fn enforces_repository_urls() {
        assert!(is_allowed_download(
            "https://github.com/nocternuss/camdok/releases/download/v0.1.53/Camdok-kurulum.exe"
        ));
        assert!(!is_allowed_download(
            "https://evil.example/Camdok-kurulum.exe"
        ));
        assert!(is_release_page(
            "https://github.com/nocternuss/camdok/releases/tag/v0.1.53"
        ));
        assert!(!is_release_page("https://github.com/other/repo/releases/tag/v1"));
    }
}
