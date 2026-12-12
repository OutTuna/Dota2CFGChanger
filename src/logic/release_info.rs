use crate::logic::error::{Error, Result};
use serde_json::Value;

pub const REPOSITORY_URL: &str = "https://github.com/OutTuna/Dota2CFGChanger";
pub const RELEASE_URL: &str = "https://github.com/OutTuna/Dota2CFGChanger/releases/tag/rust-latest";
pub const MAX_UPDATE_BYTES: u64 = 512 * 1024 * 1024;
pub const WINDOWS_ASSET_NAME: &str = "DotaManager-Rust.exe";
pub const LINUX_ASSET_NAME: &str = "Dota2_CFG_Changer-x86_64.AppImage";

#[cfg(windows)]
pub type VersionPart = u32;
#[cfg(not(windows))]
pub type VersionPart = u64;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub asset_name: String,
    pub download_url: String,
    pub digest: String,
    pub size: u64,
}

fn digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

pub fn parse_version(value: &str) -> Result<[VersionPart; 4]> {
    let invalid = || Error::other("Invalid version");
    let body = value.strip_prefix('v').unwrap_or(value);
    let parts: Vec<&str> = body.split('.').collect();
    if parts.len() > 4 || !parts.iter().all(|part| digits(part)) {
        return Err(invalid());
    }
    let mut result = [0; 4];
    for (slot, part) in result.iter_mut().zip(parts) {
        *slot = part.parse().map_err(|_| invalid())?;
    }
    Ok(result)
}

pub fn newer_version(candidate: &str, current: &str) -> bool {
    matches!(
        (parse_version(candidate), parse_version(current)),
        (Ok(candidate), Ok(current)) if candidate > current
    )
}

pub fn json_unsigned(value: &Value, maximum: u64) -> Result<u64> {
    let result = value
        .as_u64()
        .ok_or_else(|| Error::other("Expected a non-negative integer"))?;
    if result > maximum {
        return Err(Error::other("Integer is out of range"));
    }
    Ok(result)
}

fn bool_field(object: &Value, key: &str) -> Result<bool> {
    match object.get(key) {
        None => Ok(false),
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => Err(Error::other(format!("Release field {key} must be a boolean"))),
    }
}

fn text_field<'a>(object: &'a Value, key: &str) -> Result<&'a str> {
    match object.get(key) {
        None => Ok(""),
        Some(Value::String(value)) => Ok(value),
        Some(_) => Err(Error::other(format!("Release field {key} must be a string"))),
    }
}

fn release_version(name: &str) -> Option<&str> {
    let version = name.strip_prefix("Latest Build (")?.strip_suffix(')')?;
    let body = version.strip_prefix('v')?;
    let parts: Vec<&str> = body.split('.').collect();
    (parts.len() <= 4 && parts.iter().all(|part| digits(part))).then_some(version)
}

fn sha256_digest(value: &str) -> Option<&str> {
    let digest = value.strip_prefix("sha256:")?;
    (digest.len() == 64
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)))
    .then_some(digest)
}

pub fn parse_release_info(body: &str, windows: bool) -> Result<ReleaseInfo> {
    let release: Value = serde_json::from_str(body)?;
    if !release.is_object() {
        return Err(Error::other("Release is not an object"));
    }
    if bool_field(&release, "prerelease")? {
        return Err(Error::other("Release is a prerelease"));
    }
    if bool_field(&release, "draft")? {
        return Err(Error::other("Release is a draft"));
    }
    if text_field(&release, "tag_name")? != "rust-latest" {
        return Err(Error::other("Unexpected release tag"));
    }
    let version = release_version(text_field(&release, "name")?)
        .ok_or_else(|| Error::other("Release version is missing"))?;
    parse_version(version)?;
    let mut result = ReleaseInfo {
        version: version.to_string(),
        ..ReleaseInfo::default()
    };
    let assets = release
        .get("assets")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::other("Release assets are missing"))?;
    let wanted = if windows {
        WINDOWS_ASSET_NAME
    } else {
        LINUX_ASSET_NAME
    };
    let expected = format!("{REPOSITORY_URL}/releases/download/rust-latest/{wanted}");
    for asset in assets {
        if !asset.is_object() {
            return Err(Error::other("Release asset is not an object"));
        }
        if text_field(asset, "name")? != wanted || text_field(asset, "state")? != "uploaded" {
            continue;
        }
        if text_field(asset, "browser_download_url")? != expected {
            return Err(Error::other("Unexpected asset URL"));
        }
        let Some(digest) = asset
            .get("digest")
            .and_then(Value::as_str)
            .and_then(sha256_digest)
        else {
            continue;
        };
        let size = json_unsigned(
            asset
                .get("size")
                .ok_or_else(|| Error::other("Asset size is missing"))?,
            MAX_UPDATE_BYTES,
        )?;
        if size == 0 {
            return Err(Error::other("Invalid asset size"));
        }
        result.asset_name = wanted.to_string();
        result.download_url = expected;
        result.digest = digest.to_string();
        result.size = size;
        break;
    }
    Ok(result)
}
