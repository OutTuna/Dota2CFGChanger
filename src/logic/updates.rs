use crate::logic::checksum::file_sha256;
use crate::logic::error::{Error, Result};
use crate::logic::file_ops::reject_config_link;
use crate::logic::release_info::{ReleaseInfo, parse_release_info, parse_version};
use crate::logic::ui_events;
use crate::logic::update_install::{UPDATES_DIR, prepare_update_install};
use crate::network::update_transport::{download_update_asset, fetch_update_release};
use crate::platform::config_dir;
use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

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

pub type UpdateFetch = fn(&dyn Fn() -> bool) -> Result<String>;
pub type UpdateDownload = fn(&ReleaseInfo, &Path, &dyn Fn(u64) -> bool) -> Result<()>;
pub type UpdateInstall = fn(&Path, &ReleaseInfo, &dyn Fn() -> bool) -> Result<()>;

#[derive(Clone, Copy)]
pub struct UpdateHooks {
    pub version: &'static str,
    pub config_dir: fn() -> PathBuf,
    pub fetch: UpdateFetch,
    pub download: UpdateDownload,
    pub install: UpdateInstall,
}

impl Default for UpdateHooks {
    fn default() -> Self {
        Self {
            version: app_version(),
            config_dir,
            fetch: fetch_update_release,
            download: download_update_asset,
            install: prepare_update_install,
        }
    }
}

static STATE: LazyLock<Mutex<UpdateSnapshot>> = LazyLock::new(Mutex::default);
static WORKER: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);
static HOOKS: Mutex<Option<UpdateHooks>> = Mutex::new(None);
static STOPPING: AtomicBool = AtomicBool::new(false);
static RESTART_READY: AtomicBool = AtomicBool::new(false);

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

pub fn updates_set_hooks(hooks: Option<UpdateHooks>) {
    *HOOKS.lock().unwrap_or_else(PoisonError::into_inner) = hooks;
}

fn hooks() -> UpdateHooks {
    let hooks = *HOOKS.lock().unwrap_or_else(PoisonError::into_inner);
    hooks.unwrap_or_default()
}

fn state() -> MutexGuard<'static, UpdateSnapshot> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn active() -> bool {
    !STOPPING.load(Ordering::SeqCst)
}

fn fail(key: &str, detail: String) {
    let mut state = state();
    state.phase = UpdatePhase::Failed;
    state.error_key = key.to_string();
    state.detail = detail;
    ui_events::request_redraw();
}

fn start_worker(key: &'static str, work: impl FnOnce() -> Result<()> + Send + 'static) {
    let mut worker = WORKER.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(previous) = worker.take() {
        let _ = previous.join();
    }
    STOPPING.store(false, Ordering::SeqCst);
    let spawned = thread::Builder::new().spawn(move || {
        if let Err(error) = work() {
            fail(key, error.to_string());
        }
    });
    match spawned {
        Ok(handle) => *worker = Some(handle),
        Err(error) => fail(key, error.to_string()),
    }
}

pub fn updates_snapshot() -> UpdateSnapshot {
    state().clone()
}

pub fn updates_phase() -> UpdatePhase {
    state().phase
}

pub fn updates_dismiss() {
    state().popup = false;
    ui_events::request_redraw();
}

pub fn updates_check(manual: bool) {
    let hooks = hooks();
    if !manual && hooks.version == "0.0" {
        return;
    }
    {
        let mut state = state();
        if matches!(
            state.phase,
            UpdatePhase::Checking | UpdatePhase::Downloading | UpdatePhase::Installing
        ) {
            if manual {
                state.popup = true;
                ui_events::request_redraw();
            }
            return;
        }
        *state = UpdateSnapshot {
            phase: UpdatePhase::Checking,
            popup: manual,
            ..UpdateSnapshot::default()
        };
        ui_events::request_redraw();
    }
    start_worker("update_check_failed", move || {
        let body = (hooks.fetch)(&active)?;
        let release = parse_release_info(&body, cfg!(windows))?;
        let available = parse_version(&release.version)? > parse_version(hooks.version)?;
        let mut state = state();
        state.release = release;
        state.phase = if available {
            UpdatePhase::Available
        } else {
            UpdatePhase::Current
        };
        state.popup = manual || available;
        ui_events::request_redraw();
        Ok(())
    });
}

fn is_regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_file())
}

fn appended(path: &Path, suffix: &str) -> PathBuf {
    let mut value = path.as_os_str().to_owned();
    value.push(suffix);
    PathBuf::from(value)
}

fn report_progress(now: u64, size: u64, last_notice: &Cell<Option<Instant>>) -> bool {
    let mut state = state();
    let clock = Instant::now();
    let progress = (now as f64 / size as f64) as f32;
    let due = last_notice
        .get()
        .is_none_or(|last| clock.duration_since(last) >= Duration::from_millis(16));
    if progress != state.progress && due {
        state.progress = progress;
        last_notice.set(Some(clock));
        ui_events::request_redraw();
    }
    active()
}

fn download_into(hooks: &UpdateHooks, release: &ReleaseInfo, target: &Path, workspace: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(workspace, fs::Permissions::from_mode(0o700))?;
    }
    let partial = workspace.join("payload.part");
    let last_notice = Cell::new(None);
    (hooks.download)(release, &partial, &|now| {
        report_progress(now, release.size, &last_notice)
    })?;
    if fs::metadata(&partial)?.len() != release.size {
        return Err(Error::other("Download incomplete"));
    }
    if file_sha256(&partial)? != release.digest {
        return Err(Error::other("Download checksum mismatch"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(&partial)?.permissions();
        permissions.set_mode(permissions.mode() | 0o100);
        fs::set_permissions(&partial, permissions)?;
    }
    fs::rename(&partial, target)?;
    fs::remove_dir(workspace)?;
    Ok(())
}

fn download_release(hooks: &UpdateHooks, release: &ReleaseInfo) -> Result<String> {
    let root = (hooks.config_dir)().join(UPDATES_DIR);
    let folder = root.join(&release.version);
    reject_config_link(&root)?;
    reject_config_link(&folder)?;
    fs::create_dir_all(&folder)?;
    let target = folder.join(&release.asset_name);
    reject_config_link(&target)?;
    let location = target
        .to_str()
        .ok_or_else(|| Error::other("Update path is not valid Unicode"))?
        .to_string();
    if target.try_exists()? {
        if !is_regular_file(&target) {
            return Err(Error::other("Invalid cached update file"));
        }
        if fs::metadata(&target)?.len() != release.size || file_sha256(&target)? != release.digest {
            return Err(Error::other(
                "Existing update file does not match release; open GitHub to download manually",
            ));
        }
        return Ok(location);
    }
    let workspace = appended(&target, ".download");
    fs::create_dir(&workspace).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            Error::other(format!(
                "An earlier download must be resolved: {}",
                workspace.display()
            ))
        } else {
            Error::from(error)
        }
    })?;
    if let Err(error) = download_into(hooks, release, &target, &workspace) {
        let _ = fs::remove_dir_all(&workspace);
        return Err(error);
    }
    Ok(location)
}

pub fn updates_download() {
    let release = {
        let mut state = state();
        if !matches!(state.phase, UpdatePhase::Available | UpdatePhase::Failed)
            || state.release.download_url.is_empty()
        {
            return;
        }
        state.phase = UpdatePhase::Downloading;
        state.downloaded_path.clear();
        state.error_key.clear();
        state.progress = 0.0;
        state.popup = true;
        ui_events::request_redraw();
        state.release.clone()
    };
    let hooks = hooks();
    start_worker("update_download_failed", move || {
        let location = download_release(&hooks, &release)?;
        let mut state = state();
        state.phase = UpdatePhase::Downloaded;
        state.progress = 1.0;
        state.downloaded_path = location;
        ui_events::request_redraw();
        Ok(())
    });
}

pub fn updates_request_stop() {
    STOPPING.store(true, Ordering::SeqCst);
}

pub fn updates_shutdown() {
    updates_request_stop();
    let worker = WORKER.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(worker) = worker {
        let _ = worker.join();
    }
}

pub fn updates_install() {
    let update = {
        let mut state = state();
        if !matches!(state.phase, UpdatePhase::Downloaded | UpdatePhase::Failed)
            || state.downloaded_path.is_empty()
        {
            return;
        }
        let update = state.clone();
        state.phase = UpdatePhase::Installing;
        state.error_key.clear();
        state.popup = true;
        ui_events::request_redraw();
        update
    };
    let hooks = hooks();
    start_worker("update_install_failed", move || {
        (hooks.install)(Path::new(&update.downloaded_path), &update.release, &active)?;
        RESTART_READY.store(true, Ordering::SeqCst);
        ui_events::request_redraw();
        Ok(())
    });
}

pub fn updates_should_exit() -> bool {
    RESTART_READY.load(Ordering::SeqCst)
}

pub fn updates_install_error(detail: &str) {
    fail("update_install_failed", detail.to_string());
    state().popup = true;
    ui_events::request_redraw();
}
