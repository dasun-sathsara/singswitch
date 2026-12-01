//! Verified sing-box release discovery and archive handling.
//!
//! The updater deliberately stops before replacing the managed executable. The
//! caller owns that privileged step and can therefore stop/restart its service
//! through the platform's existing elevation boundary.

use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

use flate2::read::GzDecoder;
use semver::Version;
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

use crate::error::{Result, SingSwitchError};

const RELEASE_API: &str = "https://api.github.com/repos/SagerNet/sing-box/releases/latest";
const MAX_RELEASE_JSON_BYTES: usize = 2 * 1024 * 1024;
const MAX_ARCHIVE_BYTES: usize = 256 * 1024 * 1024;

static UPDATE_AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(30)))
        .user_agent("singswitch-updater")
        .tls_config(crate::net::tls_config())
        .build()
        .new_agent()
});

#[derive(Debug, Clone, serde::Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Clone, serde::Deserialize)]
struct ReleaseAsset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
    size: u64,
}

/// A stable release asset matching this host's architecture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinaryUpdate {
    pub version: String,
    pub asset_name: String,
    pub asset_url: String,
    pub sha256: String,
    pub size: u64,
}

/// Discover the latest stable sing-box release for this target.
pub fn check_latest(current_version: &str) -> Result<Option<BinaryUpdate>> {
    let current = parse_version(current_version)?;
    let response = UPDATE_AGENT
        .get(RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|err| {
            SingSwitchError::general(format!("could not check sing-box updates: {err}"))
        })?;
    let mut body = Vec::new();
    response
        .into_body()
        .into_reader()
        .take(u64::try_from(MAX_RELEASE_JSON_BYTES + 1).unwrap_or(u64::MAX))
        .read_to_end(&mut body)
        .map_err(|err| {
            SingSwitchError::general(format!("could not read update metadata: {err}"))
        })?;
    if body.len() > MAX_RELEASE_JSON_BYTES {
        return Err(SingSwitchError::general(
            "sing-box update metadata exceeded the safety limit",
        ));
    }
    let release: Release = serde_json::from_slice(&body).map_err(|err| {
        SingSwitchError::general(format!("invalid sing-box update metadata: {err}"))
    })?;
    if release.draft || release.prerelease {
        return Ok(None);
    }
    let version = release.tag_name.trim_start_matches('v').to_string();
    let latest = parse_version(&version)?;
    if latest <= current {
        return Ok(None);
    }

    let (platform, extension) = target_asset_suffix()?;
    let expected_name = format!("sing-box-{version}-{platform}.{extension}");
    let asset = release
        .assets
        .into_iter()
        .find(|asset| asset.name == expected_name)
        .ok_or_else(|| {
            SingSwitchError::general(format!(
                "sing-box {version} has no {platform} release asset"
            ))
        })?;
    let digest = asset.digest.ok_or_else(|| {
        SingSwitchError::general(format!(
            "sing-box asset {} has no SHA-256 digest",
            asset.name
        ))
    })?;
    let sha256 = digest.strip_prefix("sha256:").ok_or_else(|| {
        SingSwitchError::general(format!(
            "sing-box asset {} has an unsupported digest",
            asset.name
        ))
    })?;
    if sha256.len() != 64 || !sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(SingSwitchError::general(format!(
            "sing-box asset {} has an invalid SHA-256 digest",
            asset.name
        )));
    }
    if !asset
        .browser_download_url
        .starts_with("https://github.com/")
    {
        return Err(SingSwitchError::general(
            "sing-box release asset URL was outside the trusted GitHub host",
        ));
    }
    if asset.size == 0 || asset.size > MAX_ARCHIVE_BYTES as u64 {
        return Err(SingSwitchError::general(
            "sing-box release asset has an unsafe size",
        ));
    }
    Ok(Some(BinaryUpdate {
        version,
        asset_name: asset.name,
        asset_url: asset.browser_download_url,
        sha256: sha256.to_ascii_lowercase(),
        size: asset.size,
    }))
}

/// Download an update archive into a private temporary file and verify the
/// immutable SHA-256 digest supplied by the GitHub release API.
pub fn download(update: &BinaryUpdate) -> Result<NamedTempFile> {
    let response = UPDATE_AGENT
        .get(&update.asset_url)
        .header("Accept", "application/octet-stream")
        .call()
        .map_err(|err| SingSwitchError::general(format!("could not download sing-box: {err}")))?;
    let mut body = Vec::new();
    response
        .into_body()
        .into_reader()
        .take(u64::try_from(MAX_ARCHIVE_BYTES + 1).unwrap_or(u64::MAX))
        .read_to_end(&mut body)
        .map_err(|err| {
            SingSwitchError::general(format!("could not read sing-box download: {err}"))
        })?;
    if body.len() > MAX_ARCHIVE_BYTES {
        return Err(SingSwitchError::general(
            "sing-box download exceeded the safety limit",
        ));
    }
    verify_bytes(&body, &update.sha256)?;
    let mut file = tempfile::Builder::new()
        .prefix("singswitch-sing-box-")
        .suffix(if update.asset_name.ends_with(".zip") {
            ".zip"
        } else {
            ".tar.gz"
        })
        .tempfile()
        .map_err(|err| {
            SingSwitchError::general(format!("could not create update staging file: {err}"))
        })?;
    file.write_all(&body)
        .and_then(|_| file.flush())
        .map_err(|err| {
            SingSwitchError::general(format!("could not stage sing-box update: {err}"))
        })?;
    Ok(file)
}

/// Re-verify a staged archive immediately before an elevated installation. The
/// second check closes the gap between downloading as the user and replacing a
/// privileged binary after the UAC prompt.
pub fn verify_archive(archive: &Path, expected_sha256: &str) -> Result<()> {
    let body = fs::read(archive)
        .map_err(|err| SingSwitchError::general(format!("could not read update archive: {err}")))?;
    verify_bytes(&body, expected_sha256)
}

/// Extract only the executable and its optional Windows runtime DLL into a
/// caller-owned staging directory. Archive paths are rejected unless they are
/// ordinary relative files, preventing traversal through a malicious release.
pub fn extract_archive(archive: &Path, staging: &Path) -> Result<PathBuf> {
    fs::create_dir_all(staging).map_err(|err| {
        SingSwitchError::general(format!("could not create update staging directory: {err}"))
    })?;
    let is_windows = cfg!(windows);
    let target_name = if is_windows {
        "sing-box.exe"
    } else {
        "sing-box"
    };
    let mut found = None;
    if archive.extension().and_then(|ext| ext.to_str()) == Some("zip") {
        let bytes = fs::read(archive).map_err(|err| {
            SingSwitchError::general(format!("could not read update archive: {err}"))
        })?;
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|err| {
            SingSwitchError::general(format!("could not open sing-box zip: {err}"))
        })?;
        for index in 0..zip.len() {
            let mut entry = zip.by_index(index).map_err(|err| {
                SingSwitchError::general(format!("could not read sing-box zip: {err}"))
            })?;
            let Some(relative) = safe_archive_path(Path::new(entry.name())) else {
                continue;
            };
            let Some(file_name) = relative.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if entry.is_dir() || !matches!(file_name, "sing-box.exe" | "libcronet.dll" | "sing-box")
            {
                continue;
            }
            let destination = staging.join(file_name);
            let mut output = fs::File::create(&destination).map_err(|err| {
                SingSwitchError::general(format!("could not stage {}: {err}", file_name))
            })?;
            std::io::copy(&mut entry, &mut output).map_err(|err| {
                SingSwitchError::general(format!("could not extract {}: {err}", file_name))
            })?;
            if file_name == target_name {
                found = Some(destination);
            }
        }
    } else {
        let file = fs::File::open(archive).map_err(|err| {
            SingSwitchError::general(format!("could not read update archive: {err}"))
        })?;
        let decoder = GzDecoder::new(file);
        let mut tar = tar::Archive::new(decoder);
        for entry in tar.entries().map_err(|err| {
            SingSwitchError::general(format!("could not read sing-box archive: {err}"))
        })? {
            let mut entry = entry.map_err(|err| {
                SingSwitchError::general(format!("could not read sing-box archive: {err}"))
            })?;
            if !entry.header().entry_type().is_file() {
                continue;
            }
            let path = entry.path().map_err(|err| {
                SingSwitchError::general(format!("invalid sing-box archive path: {err}"))
            })?;
            let Some(relative) = safe_archive_path(&path) else {
                continue;
            };
            let Some(file_name) = relative.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if file_name != target_name {
                continue;
            }
            let destination = staging.join(target_name);
            let mut output = fs::File::create(&destination).map_err(|err| {
                SingSwitchError::general(format!("could not stage {target_name}: {err}"))
            })?;
            std::io::copy(&mut entry, &mut output).map_err(|err| {
                SingSwitchError::general(format!("could not extract {target_name}: {err}"))
            })?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&destination, fs::Permissions::from_mode(0o755)).map_err(
                    |err| {
                        SingSwitchError::general(format!(
                            "could not mark {target_name} executable: {err}"
                        ))
                    },
                )?;
            }
            found = Some(destination);
        }
    }
    found.ok_or_else(|| SingSwitchError::general("sing-box archive did not contain its executable"))
}

fn safe_archive_path(path: &Path) -> Option<PathBuf> {
    if path.is_absolute() {
        return None;
    }
    let mut safe = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(value) => safe.push(value),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    (!safe.as_os_str().is_empty()).then_some(safe)
}

fn parse_version(raw: &str) -> Result<Version> {
    Version::parse(raw.trim().trim_start_matches('v'))
        .map_err(|err| SingSwitchError::general(format!("invalid sing-box version {raw:?}: {err}")))
}

fn hex_digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn verify_bytes(bytes: &[u8], expected_sha256: &str) -> Result<()> {
    if bytes.len() > MAX_ARCHIVE_BYTES {
        return Err(SingSwitchError::general(
            "sing-box download exceeded the safety limit",
        ));
    }
    let expected = expected_sha256.trim().to_ascii_lowercase();
    let actual = hex_digest(bytes);
    if expected.len() != 64 || actual != expected {
        return Err(SingSwitchError::general(format!(
            "sing-box download checksum mismatch: expected {expected}, got {actual}"
        )));
    }
    Ok(())
}

fn target_asset_suffix() -> Result<(&'static str, &'static str)> {
    #[cfg(windows)]
    {
        return Ok(("windows-amd64", "zip"));
    }
    #[cfg(target_os = "macos")]
    {
        return Ok(("darwin-arm64", "tar.gz"));
    }
    #[allow(unreachable_code)]
    Err(SingSwitchError::general(
        "automatic sing-box updates are unavailable on this platform",
    ))
}
