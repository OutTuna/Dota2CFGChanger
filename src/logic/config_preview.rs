use crate::logic::error::Result;
use crate::logic::file_ops::ConfigTree;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigChange {
    Add,
    Replace,
    Unchanged,
    Remove,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigChangeEntry {
    pub relative: PathBuf,
    pub change: ConfigChange,
    pub directory: bool,
    pub bytes: u64,
}

#[derive(Debug, Clone, Default)]
pub struct ConfigPreview {
    pub source: PathBuf,
    pub destination: PathBuf,
    pub source_state: ConfigTree,
    pub destination_state: ConfigTree,
    pub destination_exists: bool,
    pub entries: Vec<ConfigChangeEntry>,
    pub affected_files: usize,
    pub copy_bytes: u64,
    pub changes: bool,
}

pub fn preview_config_transfer(source: &Path, destination: &Path) -> Result<ConfigPreview> {
    todo!("{source:?} {destination:?}")
}

pub fn validate_config_preview(preview: &ConfigPreview, source: &Path, destination: &Path) -> Result<()> {
    todo!("{} {source:?} {destination:?}", preview.changes)
}
