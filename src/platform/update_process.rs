use crate::logic::error::Result;
use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub struct UpdateProcess {
    pub id: u64,
    pub handle: usize,
}

pub fn running_update_target() -> Result<PathBuf> {
    todo!()
}

pub fn current_process_id() -> u64 {
    todo!()
}

pub fn maximum_update_process_id() -> u64 {
    todo!()
}

pub fn watch_update_parent(id: u64) -> Result<UpdateProcess> {
    todo!("{id}")
}

pub fn launch_update_process(executable: &Path, arguments: &[String]) -> Result<UpdateProcess> {
    todo!("{executable:?} {arguments:?}")
}

pub fn update_process_exited(process: &UpdateProcess, milliseconds: u32) -> bool {
    todo!("{process:?} {milliseconds}")
}

pub fn stop_update_process(process: &UpdateProcess) {
    todo!("{process:?}")
}

pub fn release_update_process(process: &mut UpdateProcess) {
    todo!("{process:?}")
}
