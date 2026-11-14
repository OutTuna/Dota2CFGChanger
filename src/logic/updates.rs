use crate::logic::release_info::ReleaseInfo;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UpdatePhase {
    #[default]
    Idle,
    Checking,
    Available,
    Current,
    Downloading,
    Downloaded,
    Installing,
    Failed,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateSnapshot {
    pub phase: UpdatePhase,
    pub release: ReleaseInfo,
    pub progress: f32,
    pub popup: bool,
    pub error_key: String,
    pub detail: String,
    pub downloaded_path: String,
}

pub fn app_version() -> &'static str {
    env!("DOTA_APP_VERSION")
}

pub fn app_release_channel() -> &'static str {
    env!("DOTA_RELEASE_CHANNEL")
}

pub fn app_build_version_label() -> String {
    let channel = app_release_channel();
    if channel == "stable" {
        app_version().to_string()
    } else {
        format!("{} {channel}", app_version())
    }
}

pub fn updates_check(manual: bool) {
    todo!("{manual}")
}

pub fn updates_download() {
    todo!()
}

pub fn updates_dismiss() {
    todo!()
}

pub fn updates_snapshot() -> UpdateSnapshot {
    todo!()
}

pub fn updates_phase() -> UpdatePhase {
    todo!()
}

pub fn updates_shutdown() {
    todo!()
}

pub fn updates_request_stop() {
    todo!()
}

pub fn updates_install() {
    todo!()
}

pub fn updates_should_exit() -> bool {
    todo!()
}

pub fn updates_install_error(detail: &str) {
    todo!("{detail}")
}
