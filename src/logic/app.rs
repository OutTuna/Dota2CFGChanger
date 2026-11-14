use crate::logic::config_preview::ConfigPreview;
use crate::logic::ui_events;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub const SETTINGS_FILE: &str = "settings.json";
pub const CACHE_FILE: &str = "nick_cache.json";
pub const AVATAR_URL_CACHE_FILE: &str = "avatar_url_cache.json";
pub const AVATAR_DISK_DIR: &str = "avatar_cache";
pub const DOTA_ID: &str = "570";
pub const PATH_BUF_SIZE: usize = 4096;

pub struct AppData {
    pub src_path: String,
    pub dst_path: String,
    pub src_list: Vec<String>,
    pub dst_list: Vec<String>,
    pub nick_cache: BTreeMap<String, String>,
    pub avatar_url_cache: BTreeMap<String, String>,
    pub status_msg: String,
    pub status_detail: String,
}

pub static DATA: Mutex<AppData> = Mutex::new(AppData {
    src_path: String::new(),
    dst_path: String::new(),
    src_list: Vec::new(),
    dst_list: Vec::new(),
    nick_cache: BTreeMap::new(),
    avatar_url_cache: BTreeMap::new(),
    status_msg: String::new(),
    status_detail: String::new(),
});

pub static THEME: AtomicI32 = AtomicI32::new(0);
pub static SELECTED_SRC: AtomicI32 = AtomicI32::new(-1);
pub static SELECTED_DST: AtomicI32 = AtomicI32::new(-1);
pub static SCANNING: AtomicBool = AtomicBool::new(false);
pub static PROFILES_LOADING: AtomicBool = AtomicBool::new(false);
pub static UI_GENERATION: AtomicU64 = AtomicU64::new(1);
pub static ACCOUNT_GENERATION: AtomicU64 = AtomicU64::new(1);
pub static CACHE_GENERATION: AtomicU64 = AtomicU64::new(1);

pub fn app_status_changed() {
    UI_GENERATION.fetch_add(1, Ordering::SeqCst);
    ui_events::request_redraw();
}

pub fn app_ui_changed() {
    ACCOUNT_GENERATION.fetch_add(1, Ordering::SeqCst);
    app_status_changed();
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathTarget {
    Source,
    Destination,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccountView {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Default)]
pub struct UiSnapshot {
    pub generation: u64,
    pub account_generation: u64,
    pub source: Vec<AccountView>,
    pub destination: Vec<AccountView>,
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Clone, Default)]
pub struct SuccessPopupState {
    pub show: bool,
    pub closing: bool,
    pub anim_t: f32,
    pub close_t: f32,
    pub src_id: String,
    pub dst_id: String,
    pub src_nick: String,
    pub dst_nick: String,
    pub src_label: String,
    pub dst_label: String,
    pub src_folder: String,
    pub dst_folder: String,
}

pub static SUCCESS: Mutex<Option<SuccessPopupState>> = Mutex::new(None);
pub static COPY_PREVIEW: Mutex<Option<ConfigPreview>> = Mutex::new(None);

pub fn success_popup_animating() -> bool {
    SUCCESS
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|state| state.show && (state.closing || state.anim_t < 0.30))
}

pub fn set_config_path(target: PathTarget, path: &str) -> bool {
    todo!("{target:?} {path}")
}

pub fn app_ui_snapshot() -> Arc<UiSnapshot> {
    todo!()
}

pub fn load_settings() {
    todo!()
}

pub fn save_settings() {
    todo!()
}

pub fn save_profile_caches() -> bool {
    todo!()
}

pub fn ensure_profile_info(id: &str) -> bool {
    todo!("{id}")
}

pub fn copy_config(preview: Option<&ConfigPreview>) {
    todo!("{}", preview.is_some())
}

pub fn prepare_copy_preview() {
    todo!()
}

pub fn cancel_copy_preview() {
    todo!()
}

pub fn start_scan() {
    todo!()
}

pub fn app_shutdown() {
    todo!()
}

pub fn app_request_stop() {
    todo!()
}
