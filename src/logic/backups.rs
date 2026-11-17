use crate::logic::config_preview::{ConfigPreview, preview_config_transfer, validate_config_preview};
use crate::logic::error::{Error, Result};
use crate::logic::file_ops::{
    config_path_contains, copy_tree, create_directory, inspect_config_tree, link_status, parent_of,
    path_text, reject_config_link, remove_all, replace_config_directory, require_config_space, target_status,
    weakly_canonical, with_suffix,
};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConfigBackup {
    pub path: PathBuf,
    pub destination: PathBuf,
    pub account: String,
    pub date: String,
}

#[derive(Debug, Clone, Default)]
pub struct BackupCopyResult {
    pub retained_backup: PathBuf,
    pub cleanup_error: String,
}

fn invalid() -> Error {
    Error::key("backup_invalid")
}

fn what(error: &Error) -> String {
    if error.key == "error" {
        error.detail.clone()
    } else {
        error.key.clone()
    }
}

fn check_account(account: &str) -> Result<()> {
    if account.is_empty() || !account.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(invalid());
    }
    Ok(())
}

fn separate(a: &Path, b: &Path) -> Result<()> {
    let left = weakly_canonical(a)?;
    let right = weakly_canonical(b)?;
    if config_path_contains(&left, &right) || config_path_contains(&right, &left) {
        return Err(Error::key("overlap"));
    }
    Ok(())
}

fn check_store(root: &Path, account: &str) -> Result<()> {
    check_account(account)?;
    reject_config_link(root)?;
    reject_config_link(&root.join(account))
}

fn is_directory(path: &Path) -> Result<bool> {
    Ok(link_status(path)?.is_some_and(|metadata| metadata.is_dir()))
}

fn tree(path: &Path) -> Result<Value> {
    reject_config_link(path)?;
    reject_config_link(parent_of(path))?;
    if !is_directory(path)? {
        return Err(invalid());
    }
    let mut result = BTreeMap::new();
    for (relative, item) in inspect_config_tree(path)? {
        let mut parts = Vec::new();
        for component in relative.components() {
            parts.push(
                component
                    .as_os_str()
                    .to_str()
                    .ok_or_else(|| Error::other("File name is not valid UTF-8"))?,
            );
        }
        let value = if item.directory {
            json!({"directory": true})
        } else {
            json!({"sha256": item.digest, "size": item.size})
        };
        result.insert(parts.join("/"), value);
    }
    Ok(Value::Object(result.into_iter().collect::<Map<String, Value>>()))
}

fn field<'a>(value: &'a Value, key: &str) -> Result<&'a Value> {
    value
        .get(key)
        .ok_or_else(|| Error::other(format!("Backup field is missing: {key}")))
}

fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    field(value, key)?
        .as_str()
        .ok_or_else(|| Error::other(format!("Backup field is not text: {key}")))
}

fn metadata(folder: &Path) -> Result<Value> {
    let file = folder.join("backup.json");
    reject_config_link(folder)?;
    reject_config_link(&file)?;
    if !is_directory(folder)? || !link_status(&file)?.is_some_and(|metadata| metadata.is_file()) {
        return Err(invalid());
    }
    let bytes = fs::read(&file)?;
    let value = serde_json::Deserializer::from_slice(&bytes)
        .into_iter::<Value>()
        .next()
        .ok_or_else(|| Error::other("Backup description is empty"))??;
    let format = field(&value, "format")?
        .as_u64()
        .ok_or_else(|| Error::other("Expected a non-negative integer"))?;
    if format > 1 {
        return Err(Error::other("Integer is out of range"));
    }
    if format != 1 {
        return Err(invalid());
    }
    Ok(value)
}

fn timestamp(filename: bool) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = now.as_secs();
    let clock = seconds % 86400;
    let shifted = (seconds / 86400) as i64 + 719468;
    let era = shifted.div_euclid(146097);
    let day_of_era = shifted.rem_euclid(146097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36524 - day_of_era / 146096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    let (hour, minute, second) = (clock / 3600, clock % 3600 / 60, clock % 60);
    if filename {
        format!(
            "{year:04}{month:02}{day:02}T{hour:02}{minute:02}{second:02}-{}",
            now.as_nanos()
        )
    } else {
        format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC")
    }
}

fn prune(root: &Path, account: &str) -> String {
    let pruned = (|| -> Result<()> {
        for backup in list_config_backups(root, account, None)?.iter().skip(5) {
            remove_all(&backup.path)?;
        }
        Ok(())
    })();
    pruned.err().map(|error| what(&error)).unwrap_or_default()
}

fn build_backup(
    destination: &Path,
    root: &Path,
    account: &str,
    staged: &mut Option<PathBuf>,
) -> Result<ConfigBackup> {
    check_store(root, account)?;
    separate(destination, root)?;
    let before = tree(destination)?;
    let bytes = before
        .as_object()
        .into_iter()
        .flat_map(|files| files.values())
        .filter_map(|item| item.get("size").and_then(Value::as_u64))
        .fold(0u64, u64::saturating_add);
    require_config_space(root, bytes)?;
    let folder = root.join(account);
    fs::create_dir_all(&folder)?;
    let id = timestamp(true);
    let pending = folder.join(format!("pending-{id}"));
    if !create_directory(&pending)? {
        return Err(invalid());
    }
    *staged = Some(pending.clone());
    let copy = pending.join("570");
    copy_tree(destination, &copy)?;
    if tree(&copy)? != before || tree(destination)? != before {
        return Err(invalid());
    }
    let date = timestamp(false);
    let target = weakly_canonical(destination)?;
    let value = json!({
        "account": account,
        "date": date,
        "destination": path_text(&target),
        "files": before,
        "format": 1,
    });
    fs::write(pending.join("backup.json"), serde_json::to_string_pretty(&value)?).map_err(|_| invalid())?;
    let path = folder.join(id);
    fs::rename(&pending, &path)?;
    Ok(ConfigBackup {
        path,
        destination: weakly_canonical(destination)?,
        account: account.to_string(),
        date,
    })
}

pub fn create_config_backup(destination: &Path, root: &Path, account: &str) -> Result<ConfigBackup> {
    let mut staged = None;
    build_backup(destination, root, account, &mut staged).map_err(|error| {
        if let Some(pending) = &staged {
            let _ = remove_all(pending);
        }
        Error::config("backup_create_failed", what(&error))
    })
}

fn describe(folder: &Path, account: &str) -> Result<Option<ConfigBackup>> {
    let value = metadata(folder)?;
    if text(&value, "account")? != account {
        return Ok(None);
    }
    let destination = PathBuf::from(text(&value, "destination")?);
    if !destination.is_absolute() {
        return Ok(None);
    }
    Ok(Some(ConfigBackup {
        path: folder.to_path_buf(),
        destination,
        account: account.to_string(),
        date: text(&value, "date")?.to_string(),
    }))
}

pub fn list_config_backups(
    root: &Path,
    account: &str,
    mut invalid: Option<&mut Vec<String>>,
) -> Result<Vec<ConfigBackup>> {
    if let Some(names) = invalid.as_deref_mut() {
        names.clear();
    }
    check_store(root, account)?;
    let folder = root.join(account);
    if target_status(&folder)?.is_none() {
        return Ok(Vec::new());
    }
    let mut result = Vec::new();
    for entry in fs::read_dir(&folder)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("pending-") {
            continue;
        }
        match describe(&entry.path(), account) {
            Ok(Some(backup)) => result.push(backup),
            Ok(None) => {}
            Err(_) => {
                if let Some(names) = invalid.as_deref_mut() {
                    names.push(name);
                }
            }
        }
    }
    result.sort_by(|a, b| b.path.file_name().cmp(&a.path.file_name()));
    Ok(result)
}

pub fn copy_config_with_backup(
    source: &Path,
    destination: &Path,
    root: &Path,
    account: &str,
    preview: Option<&ConfigPreview>,
) -> Result<BackupCopyResult> {
    check_store(root, account)?;
    separate(source, destination)?;
    separate(source, root)?;
    separate(destination, root)?;
    let current = preview_config_transfer(source, destination)?;
    if let Some(preview) = preview {
        validate_config_preview(preview, source, destination)?;
    }
    if !current.changes {
        return Ok(BackupCopyResult::default());
    }
    let temp = with_suffix(destination, ".dotamanager_tmp");
    let recovery = with_suffix(destination, ".dotamanager_backup");
    if link_status(&temp)?.is_some() || link_status(&recovery)?.is_some() {
        return Err(Error::config("previous_copy", path_text(destination)));
    }
    let before_replace = || -> Result<()> {
        validate_config_preview(preview.unwrap_or(&current), source, destination)?;
        if link_status(destination)?.is_some() {
            create_config_backup(destination, root, account)?;
        }
        Ok(())
    };
    let retained_backup = replace_config_directory(source, destination, Some(&before_replace))?;
    Ok(BackupCopyResult {
        retained_backup,
        cleanup_error: prune(root, account),
    })
}

pub fn restore_config_backup(
    backup: &ConfigBackup,
    destination: &Path,
    root: &Path,
    account: &str,
) -> Result<BackupCopyResult> {
    check_store(root, account)?;
    if backup.account != account
        || weakly_canonical(parent_of(&backup.path))? != weakly_canonical(&root.join(account))?
    {
        return Err(invalid());
    }
    let value = metadata(&backup.path)?;
    let target = weakly_canonical(destination)?;
    let stored = backup.path.join("570");
    if text(&value, "account")? != account
        || target.file_name().is_none_or(|name| name != "570")
        || target
            .parent()
            .and_then(Path::file_name)
            .is_none_or(|name| name != account)
        || tree(&stored)? != *field(&value, "files")?
    {
        return Err(invalid());
    }
    separate(destination, root)?;
    let before_replace = || -> Result<()> {
        if tree(&stored)? != *field(&value, "files")? {
            return Err(invalid());
        }
        if link_status(destination)?.is_some() {
            create_config_backup(destination, root, account)?;
        }
        Ok(())
    };
    let retained_backup = replace_config_directory(&stored, destination, Some(&before_replace))?;
    Ok(BackupCopyResult {
        retained_backup,
        cleanup_error: prune(root, account),
    })
}
