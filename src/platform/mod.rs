pub mod update_process;

use std::path::PathBuf;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FontPaths {
    pub regular: String,
    pub bold: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderChoice {
    Picked(String),
    Cancelled,
    Unavailable,
}

pub fn exe_dir() -> PathBuf {
    todo!()
}

pub fn config_dir() -> PathBuf {
    todo!()
}

pub fn browse_for_folder(title: &str) -> FolderChoice {
    todo!("{title}")
}

pub fn open_external(value: &str) -> bool {
    todo!("{value}")
}

pub fn show_fatal_error(detail: &str) {
    todo!("{detail}")
}

pub fn find_font_paths() -> FontPaths {
    todo!()
}

#[cfg(windows)]
pub fn read_registry_settings() -> String {
    todo!()
}

#[cfg(windows)]
pub fn write_registry_settings(settings: &str) -> bool {
    todo!("{settings}")
}
