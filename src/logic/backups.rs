use crate::logic::config_preview::ConfigPreview;
use crate::logic::error::Result;
use std::path::{Path, PathBuf};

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

pub fn create_config_backup(destination: &Path, root: &Path, account: &str) -> Result<ConfigBackup> {
    todo!("{destination:?} {root:?} {account}")
}

pub fn list_config_backups(
    root: &Path,
    account: &str,
    invalid: Option<&mut Vec<String>>,
) -> Result<Vec<ConfigBackup>> {
    todo!("{root:?} {account} {}", invalid.is_some())
}

pub fn copy_config_with_backup(
    source: &Path,
    destination: &Path,
    root: &Path,
    account: &str,
    preview: Option<&ConfigPreview>,
) -> Result<BackupCopyResult> {
    todo!(
        "{source:?} {destination:?} {root:?} {account} {}",
        preview.is_some()
    )
}

pub fn restore_config_backup(
    backup: &ConfigBackup,
    destination: &Path,
    root: &Path,
    account: &str,
) -> Result<BackupCopyResult> {
    todo!("{backup:?} {destination:?} {root:?} {account}")
}
