use crate::logic::error::Result;
use crate::logic::release_info::ReleaseInfo;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct UpdateInstallJob {
    pub target: PathBuf,
    pub staged: PathBuf,
    pub release: ReleaseInfo,
    pub parent: u64,
}

pub fn parse_update_install_job(body: &str) -> Result<UpdateInstallJob> {
    todo!("{body}")
}

pub fn cleanup_update_installers() {
    todo!()
}

pub fn cleanup_update_downloads(current: &str) {
    todo!("{current}")
}

pub fn replace_update_executable(
    staged: &Path,
    target: &Path,
    release: &ReleaseInfo,
    launch: &dyn Fn() -> bool,
) -> Result<()> {
    todo!("{staged:?} {target:?} {release:?} {}", launch())
}

pub fn prepare_update_install(
    downloaded: &Path,
    release: &ReleaseInfo,
    active: &dyn Fn() -> bool,
) -> Result<()> {
    todo!("{downloaded:?} {release:?} {}", active())
}

pub fn update_helper_dispatch(arguments: &[String]) -> Option<i32> {
    todo!("{arguments:?}")
}

pub fn update_install_confirm_started(arguments: &[String]) {
    todo!("{arguments:?}")
}

pub fn update_install_startup_error(arguments: &[String]) -> String {
    todo!("{arguments:?}")
}
