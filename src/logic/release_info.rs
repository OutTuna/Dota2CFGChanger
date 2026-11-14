use crate::logic::error::Result;

pub const REPOSITORY_URL: &str = "https://github.com/OutTuna/Dota2CFGChanger";
pub const RELEASE_URL: &str = "https://github.com/OutTuna/Dota2CFGChanger/releases/tag/latest";
pub const MAX_UPDATE_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub asset_name: String,
    pub download_url: String,
    pub digest: String,
    pub size: u64,
}

pub fn newer_version(candidate: &str, current: &str) -> bool {
    todo!("{candidate} {current}")
}

pub fn parse_release_info(body: &str, windows: bool) -> Result<ReleaseInfo> {
    todo!("{body} {windows}")
}
