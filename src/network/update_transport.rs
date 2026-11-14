use crate::logic::error::Result;
use crate::logic::release_info::ReleaseInfo;
use std::path::Path;

pub fn fetch_update_release(active: &dyn Fn() -> bool) -> Result<String> {
    todo!("{}", active())
}

pub fn download_update_asset(
    release: &ReleaseInfo,
    partial: &Path,
    progress: &dyn Fn(u64) -> bool,
) -> Result<()> {
    todo!("{release:?} {partial:?} {}", progress(0))
}
