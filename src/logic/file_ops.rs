use crate::logic::error::Result;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConfigEntry {
    pub directory: bool,
    pub size: u64,
    pub digest: String,
}

pub type ConfigTree = BTreeMap<PathBuf, ConfigEntry>;

pub fn normalize_user_path(path: &str) -> Result<String> {
    todo!("{path}")
}

pub fn default_steam_userdata() -> String {
    todo!()
}

pub fn write_file_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    todo!("{path:?} {}", bytes.len())
}

pub fn replace_config_directory(
    source: &Path,
    destination: &Path,
    before_replace: Option<&dyn Fn() -> Result<()>>,
) -> Result<PathBuf> {
    todo!("{source:?} {destination:?} {}", before_replace.is_some())
}

pub fn config_path_contains(parent: &Path, child: &Path) -> bool {
    todo!("{parent:?} {child:?}")
}

pub fn reject_config_link(path: &Path) -> Result<()> {
    todo!("{path:?}")
}

pub fn inspect_config_tree(path: &Path) -> Result<ConfigTree> {
    todo!("{path:?}")
}

pub fn config_files_equal(left: &Path, right: &Path) -> Result<bool> {
    todo!("{left:?} {right:?}")
}

pub fn require_config_space(folder: &Path, bytes: u64) -> Result<()> {
    todo!("{folder:?} {bytes}")
}
