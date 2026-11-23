use crate::logic::backups::copy_config_with_backup;
use crate::logic::config_preview::{ConfigPreview, preview_config_transfer};
use crate::logic::error::{Error, Result};
use crate::logic::file_ops::{
    default_steam_userdata, normalize_user_path, reject_config_link, write_file_atomic,
};
use crate::logic::file_tasks::{
    FileTaskCompletion, file_tasks_busy, file_tasks_request_stop, file_tasks_shutdown, file_tasks_start,
};
use crate::logic::localization::{language_code, set_language};
use crate::logic::ui_events;
use crate::network::steam_api;
use crate::platform::config_dir;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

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

pub static DATA: LazyLock<Mutex<AppData>> = LazyLock::new(|| {
    Mutex::new(AppData {
        src_path: String::new(),
        dst_path: String::new(),
        src_list: Vec::new(),
        dst_list: Vec::new(),
        nick_cache: BTreeMap::new(),
        avatar_url_cache: BTreeMap::new(),
        status_msg: "ready".to_string(),
        status_detail: String::new(),
    })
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

const PROFILE_RETRY_DELAY: Duration = Duration::from_secs(30);
const PROFILE_TIMEOUT_MS: u64 = 6000;
const MAX_THEME: u64 = 4;

#[derive(Default)]
struct ProfileRequest {
    fetching: bool,
    success: bool,
    failed_at: Option<Instant>,
}

struct SettingsState {
    invalid: Option<Vec<u8>>,
    rejected_defaults: String,
}

struct SavedCaches {
    generation: u64,
    names: String,
    avatars: String,
}

struct CopyRequest {
    source_id: String,
    destination_id: String,
    source_nick: String,
    destination_nick: String,
    source_path: String,
    destination_path: String,
    expected: Option<ConfigPreview>,
}

static SCAN_WORKER: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);
static STOP_SCAN: AtomicBool = AtomicBool::new(false);
static STOPPING_APP: AtomicBool = AtomicBool::new(false);
static PREVIEW_GENERATION: AtomicU64 = AtomicU64::new(0);
static PROFILES: Mutex<BTreeMap<String, ProfileRequest>> = Mutex::new(BTreeMap::new());
static PROFILES_READY: Condvar = Condvar::new();
static SETTINGS: Mutex<SettingsState> = Mutex::new(SettingsState {
    invalid: None,
    rejected_defaults: String::new(),
});

fn set_status(status: &str, detail: &str) {
    let mut data = DATA.lock().unwrap();
    data.status_msg = status.to_string();
    data.status_detail = detail.to_string();
    app_status_changed();
}

fn set_error_status(error: &Error) {
    set_status(&error.key, &error.detail);
}

fn error_message(error: &Error) -> &str {
    if error.key == "error" {
        &error.detail
    } else {
        &error.key
    }
}

pub fn set_config_path(target: PathTarget, path: &str) -> bool {
    let normalized = match normalize_user_path(path) {
        Ok(normalized) => normalized,
        Err(error) => {
            set_error_status(&error);
            return false;
        }
    };
    if normalized.len() >= PATH_BUF_SIZE {
        set_status("path_too_long", "");
        return false;
    }
    let mut data = DATA.lock().unwrap();
    match target {
        PathTarget::Source => {
            if data.src_path != normalized {
                data.src_list.clear();
                SELECTED_SRC.store(-1, Ordering::SeqCst);
            }
            data.src_path = normalized;
        }
        PathTarget::Destination => {
            if data.dst_path != normalized {
                data.dst_list.clear();
                SELECTED_DST.store(-1, Ordering::SeqCst);
            }
            data.dst_path = normalized;
        }
    }
    app_ui_changed();
    true
}

fn settings_path() -> PathBuf {
    config_dir().join(SETTINGS_FILE)
}

fn nick_cache_path() -> PathBuf {
    config_dir().join(CACHE_FILE)
}

fn avatar_url_cache_path() -> PathBuf {
    config_dir().join(AVATAR_URL_CACHE_FILE)
}

fn settings_json() -> String {
    let data = DATA.lock().unwrap();
    let mut settings = BTreeMap::new();
    settings.insert("src", Value::from(data.src_path.as_str()));
    settings.insert("dst", Value::from(data.dst_path.as_str()));
    settings.insert("theme", Value::from(THEME.load(Ordering::SeqCst)));
    settings.insert("language", Value::from(language_code()));
    serde_json::to_string(&settings).unwrap_or_default()
}

fn json_unsigned(value: &Value, maximum: u64) -> std::result::Result<u64, String> {
    let number = value
        .as_u64()
        .ok_or_else(|| "Expected a non-negative integer".to_string())?;
    if number > maximum {
        return Err("Integer is out of range".to_string());
    }
    Ok(number)
}

fn string_field(
    object: &serde_json::Map<String, Value>,
    key: &str,
    fallback: &str,
) -> std::result::Result<String, String> {
    match object.get(key) {
        None => Ok(fallback.to_string()),
        Some(Value::String(text)) => Ok(text.clone()),
        Some(_) => Err(format!("Expected a string in {key}")),
    }
}

fn apply_settings(encoded: &[u8], default_path: &str, migrate: bool) -> std::result::Result<(), String> {
    let parsed: Value = serde_json::from_slice(encoded).map_err(|error| error.to_string())?;
    let object = parsed
        .as_object()
        .ok_or_else(|| "Expected a settings object".to_string())?;
    let source = string_field(object, "src", default_path)?;
    let destination = string_field(object, "dst", default_path)?;
    let theme = match object.get("theme") {
        Some(value) => json_unsigned(value, MAX_THEME)?,
        None => 0,
    };
    let language = string_field(object, "language", "en")?;
    THEME.store(theme as i32, Ordering::SeqCst);
    set_language(&language);
    set_config_path(PathTarget::Source, &source);
    set_config_path(PathTarget::Destination, &destination);
    #[cfg(windows)]
    if migrate && crate::platform::write_registry_settings(&parsed.to_string()) {
        let _ = fs::remove_file(settings_path());
    }
    #[cfg(not(windows))]
    let _ = migrate;
    Ok(())
}

fn cache_entries(path: &Path) -> Option<Vec<(String, Value)>> {
    let bytes = fs::read(path).ok()?;
    let parsed = serde_json::Deserializer::from_slice(&bytes)
        .into_iter::<Value>()
        .next()?
        .ok()?;
    Some(match parsed {
        Value::Object(object) => object.into_iter().collect(),
        Value::Array(items) => items
            .into_iter()
            .enumerate()
            .map(|(index, value)| (index.to_string(), value))
            .collect(),
        Value::Null => Vec::new(),
        other => vec![(String::new(), other)],
    })
}

fn load_cache(path: &Path, name: &str, cache: fn(&mut AppData) -> &mut BTreeMap<String, String>) {
    if !path.exists() {
        return;
    }
    let complete = cache_entries(path).is_some_and(|entries| {
        let mut data = DATA.lock().unwrap();
        let target = cache(&mut data);
        for (key, value) in entries {
            let Value::String(text) = value else {
                return false;
            };
            target.insert(key, text);
        }
        true
    });
    if !complete {
        set_status("profile_cache_invalid", name);
    }
}

pub fn load_settings() {
    {
        let mut state = SETTINGS.lock().unwrap();
        state.invalid = None;
        state.rejected_defaults.clear();
    }
    let default_path = default_steam_userdata();
    set_config_path(PathTarget::Source, &default_path);
    set_config_path(PathTarget::Destination, &default_path);
    #[cfg(windows)]
    let registry_settings = crate::platform::read_registry_settings();
    #[cfg(windows)]
    let migrate = registry_settings.is_empty();
    #[cfg(windows)]
    let have_settings = !registry_settings.is_empty() || settings_path().exists();
    #[cfg(not(windows))]
    let migrate = false;
    #[cfg(not(windows))]
    let have_settings = settings_path().exists();
    if have_settings {
        #[cfg(windows)]
        let encoded = if registry_settings.is_empty() {
            fs::read(settings_path()).ok()
        } else {
            Some(registry_settings.into_bytes())
        };
        #[cfg(not(windows))]
        let encoded = fs::read(settings_path()).ok();
        let failure = match &encoded {
            Some(bytes) => apply_settings(bytes, &default_path, migrate).err(),
            None => Some("Cannot read settings".to_string()),
        };
        if let Some(detail) = failure {
            let rejected_defaults = settings_json();
            {
                let mut state = SETTINGS.lock().unwrap();
                state.invalid = encoded;
                state.rejected_defaults = rejected_defaults;
            }
            set_status("settings_load_failed", &detail);
        }
    }
    load_cache(&nick_cache_path(), CACHE_FILE, |data| &mut data.nick_cache);
    load_cache(&avatar_url_cache_path(), AVATAR_URL_CACHE_FILE, |data| {
        &mut data.avatar_url_cache
    });
    CACHE_GENERATION.fetch_add(1, Ordering::SeqCst);
    app_ui_changed();
}

fn write_settings(saved: &mut String) -> Result<()> {
    let settings = settings_json();
    let mut state = SETTINGS.lock().unwrap();
    if !state.rejected_defaults.is_empty() {
        if settings == state.rejected_defaults {
            return Ok(());
        }
        let Some(invalid) = state.invalid.as_ref() else {
            return Ok(());
        };
        let mut recovery = settings_path().into_os_string();
        recovery.push(".invalid");
        let recovery = PathBuf::from(recovery);
        reject_config_link(&recovery)?;
        if recovery.exists() {
            if !fs::read(&recovery).is_ok_and(|bytes| bytes == *invalid) {
                return Err(Error::other(format!(
                    "Resolve the earlier settings recovery file: {}",
                    recovery.to_string_lossy()
                )));
            }
        } else {
            write_file_atomic(&recovery, invalid)?;
        }
    }
    if settings == *saved && state.rejected_defaults.is_empty() {
        return Ok(());
    }
    #[cfg(windows)]
    if crate::platform::write_registry_settings(&settings) {
        let _ = fs::remove_file(settings_path());
    } else {
        return Err(Error::other("Cannot save registry settings"));
    }
    #[cfg(not(windows))]
    write_file_atomic(&settings_path(), settings.as_bytes())?;
    *saved = settings;
    state.invalid = None;
    state.rejected_defaults.clear();
    Ok(())
}

pub fn save_settings() {
    static SAVED: Mutex<String> = Mutex::new(String::new());
    let mut saved = SAVED.lock().unwrap();
    if let Err(error) = write_settings(&mut saved) {
        set_status("settings_save_failed", error_message(&error));
    }
}

fn write_caches(saved: &mut SavedCaches) -> Result<()> {
    let (generation, names, avatars) = {
        let data = DATA.lock().unwrap();
        (
            CACHE_GENERATION.load(Ordering::SeqCst),
            serde_json::to_string(&data.nick_cache)?,
            serde_json::to_string(&data.avatar_url_cache)?,
        )
    };
    if names != saved.names {
        write_file_atomic(&nick_cache_path(), names.as_bytes())?;
        saved.names = names;
    }
    if avatars != saved.avatars {
        write_file_atomic(&avatar_url_cache_path(), avatars.as_bytes())?;
        saved.avatars = avatars;
    }
    saved.generation = generation;
    Ok(())
}

pub fn save_profile_caches() -> bool {
    static SAVED: Mutex<SavedCaches> = Mutex::new(SavedCaches {
        generation: 0,
        names: String::new(),
        avatars: String::new(),
    });
    let mut saved = SAVED.lock().unwrap();
    if saved.generation == CACHE_GENERATION.load(Ordering::SeqCst) {
        return true;
    }
    match write_caches(&mut saved) {
        Ok(()) => true,
        Err(error) => {
            set_status("settings_save_failed", error_message(&error));
            false
        }
    }
}

fn account_views(ids: &[String], names: &BTreeMap<String, String>) -> Vec<AccountView> {
    ids.iter()
        .map(|id| AccountView {
            id: id.clone(),
            label: format!("{} ({id})", names.get(id).unwrap_or(id)),
        })
        .collect()
}

pub fn app_ui_snapshot() -> Arc<UiSnapshot> {
    static CACHED: Mutex<Option<Arc<UiSnapshot>>> = Mutex::new(None);
    let mut cached = CACHED.lock().unwrap();
    let shared = cached.get_or_insert_with(Arc::default);
    if shared.generation == UI_GENERATION.load(Ordering::SeqCst) {
        return Arc::clone(shared);
    }
    let snapshot = Arc::make_mut(shared);
    {
        let data = DATA.lock().unwrap();
        let account_generation = ACCOUNT_GENERATION.load(Ordering::SeqCst);
        if account_generation != snapshot.account_generation {
            snapshot.source = account_views(&data.src_list, &data.nick_cache);
            snapshot.destination = account_views(&data.dst_list, &data.nick_cache);
            snapshot.account_generation = account_generation;
        }
        snapshot.status = data.status_msg.clone();
        snapshot.detail = data.status_detail.clone();
        snapshot.generation = UI_GENERATION.load(Ordering::SeqCst);
    }
    Arc::clone(shared)
}

fn stopping_app() -> bool {
    STOPPING_APP.load(Ordering::SeqCst)
}

fn fetch_profile(id: &str) -> bool {
    let xml = steam_api::fetch_profile_xml(steam_api::steam3_to_64(id), PROFILE_TIMEOUT_MS);
    if xml.is_empty() || stopping_app() {
        return false;
    }
    let nick = steam_api::extract_tag(&xml, "steamID");
    let avatar_url = ["avatarMedium", "avatarFull", "avatarIcon"]
        .iter()
        .map(|tag| steam_api::extract_tag(&xml, tag))
        .find(|url| !url.is_empty())
        .unwrap_or_default();
    let success = !nick.is_empty() || !avatar_url.is_empty();
    let mut data = DATA.lock().unwrap();
    let names_changed = !nick.is_empty() && data.nick_cache.get(id) != Some(&nick);
    let avatar_changed = !avatar_url.is_empty() && data.avatar_url_cache.get(id) != Some(&avatar_url);
    if names_changed {
        data.nick_cache.insert(id.to_string(), nick);
    }
    if avatar_changed {
        data.avatar_url_cache.insert(id.to_string(), avatar_url);
    }
    if names_changed || avatar_changed {
        CACHE_GENERATION.fetch_add(1, Ordering::SeqCst);
    }
    if names_changed {
        app_ui_changed();
    }
    success
}

pub fn ensure_profile_info(id: &str) -> bool {
    if stopping_app() {
        return false;
    }
    {
        let mut profiles = PROFILES.lock().unwrap();
        if profiles.entry(id.to_string()).or_default().fetching {
            let profiles = PROFILES_READY
                .wait_while(profiles, |profiles| {
                    profiles.get(id).is_some_and(|request| request.fetching) && !stopping_app()
                })
                .unwrap();
            return !stopping_app() && profiles.get(id).is_some_and(|request| request.success);
        }
        {
            let data = DATA.lock().unwrap();
            if data.nick_cache.contains_key(id) && data.avatar_url_cache.contains_key(id) {
                return true;
            }
        }
        let request = profiles.entry(id.to_string()).or_default();
        if request
            .failed_at
            .is_some_and(|failed_at| failed_at.elapsed() < PROFILE_RETRY_DELAY)
        {
            return false;
        }
        request.fetching = true;
    }
    let success = fetch_profile(id);
    {
        let mut profiles = PROFILES.lock().unwrap();
        let request = profiles.entry(id.to_string()).or_default();
        request.success = success;
        request.fetching = false;
        request.failed_at = if success { None } else { Some(Instant::now()) };
    }
    PROFILES_READY.notify_all();
    success
}

fn same_file(left: &Path, right: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        matches!(
            (fs::metadata(left), fs::metadata(right)),
            (Ok(left), Ok(right)) if left.dev() == right.dev() && left.ino() == right.ino()
        )
    }
    #[cfg(not(unix))]
    {
        matches!(
            (fs::canonicalize(left), fs::canonicalize(right)),
            (Ok(left), Ok(right)) if left == right
        )
    }
}

fn note_scan_error(scan_error: &mut String, value: &str) {
    if scan_error.is_empty() {
        *scan_error = value.to_string();
    }
}

fn scan_dir(
    path: &str,
    list: &mut Vec<String>,
    all_ids: &mut Vec<String>,
    scan_error: &mut String,
) -> Result<()> {
    if path.is_empty() || !Path::new(path).is_dir() {
        note_scan_error(scan_error, path);
        return Ok(());
    }
    let Ok(entries) = fs::read_dir(path) else {
        note_scan_error(scan_error, path);
        return Ok(());
    };
    for entry in entries {
        let Ok(entry) = entry else {
            note_scan_error(scan_error, path);
            break;
        };
        let entry_path = entry.path();
        let is_dir = match fs::metadata(&entry_path) {
            Ok(metadata) => metadata.is_dir(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(_) => {
                note_scan_error(scan_error, path);
                continue;
            }
        };
        if STOP_SCAN.load(Ordering::SeqCst) {
            break;
        }
        if !is_dir {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_digit()) {
            continue;
        }
        if steam_api::steam3_to_64(&name) == 0 {
            continue;
        }
        match reject_config_link(&entry_path) {
            Ok(()) => {}
            Err(error) if error.key == "error" => return Err(error),
            Err(_) => {
                note_scan_error(scan_error, &entry_path.to_string_lossy());
                continue;
            }
        }
        all_ids.push(name.clone());
        list.push(name);
    }
    Ok(())
}

fn scan_thread() -> Result<()> {
    SCANNING.store(true, Ordering::SeqCst);
    set_status("scanning", "");
    let mut all_ids = Vec::new();
    let mut new_src = Vec::new();
    let mut new_dst = Vec::new();
    let mut scan_error = String::new();
    let mut profile_errors = 0u32;
    let (source_path, destination_path) = {
        let data = DATA.lock().unwrap();
        (data.src_path.clone(), data.dst_path.clone())
    };
    scan_dir(&source_path, &mut new_src, &mut all_ids, &mut scan_error)?;
    if source_path == destination_path || same_file(Path::new(&source_path), Path::new(&destination_path)) {
        new_dst = new_src.clone();
    } else {
        scan_dir(&destination_path, &mut new_dst, &mut all_ids, &mut scan_error)?;
    }
    all_ids.sort();
    all_ids.dedup();
    {
        let mut data = DATA.lock().unwrap();
        SELECTED_SRC.store(-1, Ordering::SeqCst);
        SELECTED_DST.store(-1, Ordering::SeqCst);
        data.src_list = new_src;
        data.dst_list = new_dst;
        app_ui_changed();
    }
    if !STOP_SCAN.load(Ordering::SeqCst) {
        if scan_error.is_empty() {
            set_status("scan_complete", "");
        } else {
            set_status("folder_unreadable", &scan_error);
        }
    }
    PROFILES_LOADING.store(true, Ordering::SeqCst);
    SCANNING.store(false, Ordering::SeqCst);
    ui_events::request_redraw();
    for id in &all_ids {
        if STOP_SCAN.load(Ordering::SeqCst) {
            break;
        }
        if !ensure_profile_info(id) {
            profile_errors += 1;
        }
    }
    let caches_saved = save_profile_caches();
    if !STOP_SCAN.load(Ordering::SeqCst) && caches_saved && profile_errors != 0 {
        let mut data = DATA.lock().unwrap();
        if data.status_msg == "scan_complete" {
            data.status_msg = "scan_profile_warnings".to_string();
            data.status_detail = profile_errors.to_string();
            app_status_changed();
        }
    }
    Ok(())
}

pub fn cancel_copy_preview() {
    PREVIEW_GENERATION.fetch_add(1, Ordering::SeqCst);
    *COPY_PREVIEW.lock().unwrap() = None;
}

fn selected_index(selected: &AtomicI32, length: usize) -> Option<usize> {
    usize::try_from(selected.load(Ordering::SeqCst))
        .ok()
        .filter(|index| *index < length)
}

pub fn prepare_copy_preview() {
    cancel_copy_preview();
    let request = PREVIEW_GENERATION.load(Ordering::SeqCst);
    let (source, destination) = {
        let data = DATA.lock().unwrap();
        let (Some(source), Some(destination)) = (
            selected_index(&SELECTED_SRC, data.src_list.len()),
            selected_index(&SELECTED_DST, data.dst_list.len()),
        ) else {
            return;
        };
        (
            Path::new(&data.src_path)
                .join(&data.src_list[source])
                .join(DOTA_ID),
            Path::new(&data.dst_path)
                .join(&data.dst_list[destination])
                .join(DOTA_ID),
        )
    };
    file_tasks_start(move || -> FileTaskCompletion {
        match preview_config_transfer(&source, &destination) {
            Ok(preview) => Some(Box::new(move || {
                if request == PREVIEW_GENERATION.load(Ordering::SeqCst) {
                    *COPY_PREVIEW.lock().unwrap() = Some(preview);
                }
            })),
            Err(error) => {
                set_error_status(&error);
                None
            }
        }
    });
}

fn run_copy(request: &CopyRequest) -> Result<Option<SuccessPopupState>> {
    let source = Path::new(&request.source_path)
        .join(&request.source_id)
        .join(DOTA_ID);
    let destination = Path::new(&request.destination_path)
        .join(&request.destination_id)
        .join(DOTA_ID);
    if !source.exists() {
        set_status("no_config", "");
        return Ok(None);
    }
    if destination.exists() && same_file(&source, &destination) {
        set_status("same_folder", "");
        return Ok(None);
    }
    let result = copy_config_with_backup(
        &source,
        &destination,
        &config_dir().join("backups"),
        &request.destination_id,
        request.expected.as_ref(),
    )?;
    if !result.retained_backup.as_os_str().is_empty() {
        set_status("backup_retained", &result.retained_backup.to_string_lossy());
    } else if !result.cleanup_error.is_empty() {
        set_status("backup_cleanup_failed", &result.cleanup_error);
    } else {
        set_status("copy_success", &request.destination_id);
    }
    Ok(Some(SuccessPopupState {
        show: true,
        src_id: request.source_id.clone(),
        dst_id: request.destination_id.clone(),
        src_nick: request.source_nick.clone(),
        dst_nick: request.destination_nick.clone(),
        src_label: format!("{} (ID: {})", request.source_nick, request.source_id),
        dst_label: format!("{} (ID: {})", request.destination_nick, request.destination_id),
        src_folder: source.to_string_lossy().into_owned(),
        dst_folder: destination.to_string_lossy().into_owned(),
        ..SuccessPopupState::default()
    }))
}

pub fn copy_config(preview: Option<&ConfigPreview>) {
    if SCANNING.load(Ordering::SeqCst) || file_tasks_busy() {
        return;
    }
    let source_index = SELECTED_SRC.load(Ordering::SeqCst);
    let destination_index = SELECTED_DST.load(Ordering::SeqCst);
    if source_index < 0 || destination_index < 0 {
        set_status("select_first", "");
        return;
    }
    let request = {
        let data = DATA.lock().unwrap();
        let (Some(source_id), Some(destination_id)) = (
            data.src_list.get(source_index as usize),
            data.dst_list.get(destination_index as usize),
        ) else {
            return;
        };
        let nick = |id: &String| {
            data.nick_cache
                .get(id)
                .cloned()
                .unwrap_or_else(|| format!("ID: {id}"))
        };
        CopyRequest {
            source_id: source_id.clone(),
            destination_id: destination_id.clone(),
            source_nick: nick(source_id),
            destination_nick: nick(destination_id),
            source_path: data.src_path.clone(),
            destination_path: data.dst_path.clone(),
            expected: preview.cloned(),
        }
    };
    file_tasks_start(move || -> FileTaskCompletion {
        set_status("working", "");
        match run_copy(&request) {
            Ok(Some(success)) => Some(Box::new(move || {
                *SUCCESS.lock().unwrap() = Some(success);
            })),
            Ok(None) => None,
            Err(error) => {
                set_error_status(&error);
                None
            }
        }
    });
}

pub fn start_scan() {
    if stopping_app()
        || file_tasks_busy()
        || PROFILES_LOADING.load(Ordering::SeqCst)
        || SCANNING.swap(true, Ordering::SeqCst)
    {
        return;
    }
    let mut worker = SCAN_WORKER.lock().unwrap();
    if let Some(handle) = worker.take() {
        let _ = handle.join();
    }
    STOP_SCAN.store(false, Ordering::SeqCst);
    let spawned = thread::Builder::new().spawn(|| {
        if let Err(error) = scan_thread() {
            set_error_status(&error);
        }
        SCANNING.store(false, Ordering::SeqCst);
        PROFILES_LOADING.store(false, Ordering::SeqCst);
        ui_events::request_redraw();
    });
    match spawned {
        Ok(handle) => *worker = Some(handle),
        Err(error) => {
            SCANNING.store(false, Ordering::SeqCst);
            set_status("error", &error.to_string());
        }
    }
}

pub fn app_request_stop() {
    {
        let _profiles = PROFILES.lock().unwrap();
        STOPPING_APP.store(true, Ordering::SeqCst);
    }
    STOP_SCAN.store(true, Ordering::SeqCst);
    PROFILES_READY.notify_all();
    steam_api::cancel_requests();
    file_tasks_request_stop();
}

pub fn app_shutdown() {
    app_request_stop();
    let worker = SCAN_WORKER.lock().unwrap().take();
    if let Some(handle) = worker {
        let _ = handle.join();
    }
    file_tasks_shutdown();
    save_settings();
    save_profile_caches();
}
