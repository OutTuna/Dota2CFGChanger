use crate::logic::error::{Error, Result};
use crate::logic::file_ops::{
    ConfigTree, config_path_contains, inspect_config_tree, link_status, parent_of, reject_config_link,
    weakly_canonical,
};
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
    let mut result = ConfigPreview {
        source: weakly_canonical(source)?,
        destination: weakly_canonical(destination)?,
        ..ConfigPreview::default()
    };
    if config_path_contains(&result.source, &result.destination)
        || config_path_contains(&result.destination, &result.source)
    {
        return Err(Error::key("overlap"));
    }
    result.source_state = inspect_config_tree(source)?;
    reject_config_link(destination)?;
    reject_config_link(parent_of(destination))?;
    result.destination_exists = link_status(destination)?.is_some();
    if result.destination_exists {
        result.destination_state = inspect_config_tree(destination)?;
    }
    result.changes = !result.destination_exists;
    for (name, item) in &result.source_state {
        let previous = result.destination_state.get(name);
        let change = match previous {
            None => ConfigChange::Add,
            Some(previous)
                if item.directory == previous.directory
                    && (item.directory || (item.size == previous.size && item.digest == previous.digest)) =>
            {
                ConfigChange::Unchanged
            }
            Some(_) => ConfigChange::Replace,
        };
        result.copy_bytes = result
            .copy_bytes
            .checked_add(item.size)
            .ok_or_else(|| Error::key("space_insufficient"))?;
        result.entries.push(ConfigChangeEntry {
            relative: name.clone(),
            change,
            directory: item.directory,
            bytes: item.size,
        });
        if change != ConfigChange::Unchanged {
            result.changes = true;
            if !item.directory || previous.is_some_and(|previous| !previous.directory) {
                result.affected_files += 1;
            }
        }
    }
    for (name, item) in &result.destination_state {
        if result.source_state.contains_key(name) {
            continue;
        }
        result.entries.push(ConfigChangeEntry {
            relative: name.clone(),
            change: ConfigChange::Remove,
            directory: item.directory,
            bytes: item.size,
        });
        result.changes = true;
        if !item.directory {
            result.affected_files += 1;
        }
    }
    validate_config_preview(&result, source, destination)?;
    Ok(result)
}

pub fn validate_config_preview(preview: &ConfigPreview, source: &Path, destination: &Path) -> Result<()> {
    if weakly_canonical(source)? != preview.source
        || weakly_canonical(destination)? != preview.destination
        || inspect_config_tree(source)? != preview.source_state
        || link_status(destination)?.is_some() != preview.destination_exists
        || (preview.destination_exists && inspect_config_tree(destination)? != preview.destination_state)
    {
        return Err(Error::key("config_changed"));
    }
    Ok(())
}
