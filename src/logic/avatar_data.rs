use crate::logic::app::{AVATAR_DISK_DIR, DATA, ensure_profile_info};
use crate::logic::file_ops::write_file_atomic;
use crate::logic::ui_events;
use crate::network::avatar_transport::{MAX_AVATAR_BYTES, download_avatar};
use crate::platform::config_dir;
use std::collections::{BTreeMap, VecDeque};
use std::fs::{self, File};
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct AvatarPixels {
    pub id: String,
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

const RETRY_DELAY: Duration = Duration::from_secs(30);
const MAX_WORKERS: usize = 8;
const MAX_SOURCE_SIDE: u32 = 512;
const AVATAR_SIDE: usize = 64;

#[derive(Default, PartialEq, Eq)]
enum AvatarState {
    #[default]
    Idle,
    Fetching,
    Ready,
    Uploaded,
    Failed,
}

#[derive(Default)]
struct AvatarEntry {
    state: AvatarState,
    pixels: Vec<u8>,
    width: u32,
    height: u32,
    failed_at: Option<Instant>,
}

struct Pool {
    queue: VecDeque<String>,
    threads: Vec<JoinHandle<()>>,
    stopping: bool,
}

static AVATARS: Mutex<BTreeMap<String, AvatarEntry>> = Mutex::new(BTreeMap::new());
static READY: AtomicBool = AtomicBool::new(false);
static POOL: Mutex<Pool> = Mutex::new(Pool {
    queue: VecDeque::new(),
    threads: Vec::new(),
    stopping: false,
});
static WORK: Condvar = Condvar::new();
static CANCELLED: AtomicBool = AtomicBool::new(false);

fn cancelled() -> bool {
    CANCELLED.load(Ordering::SeqCst)
}

fn worker() {
    loop {
        let id = {
            let mut pool = WORK
                .wait_while(POOL.lock().unwrap(), |pool| {
                    !pool.stopping && pool.queue.is_empty()
                })
                .unwrap();
            if pool.stopping {
                return;
            }
            match pool.queue.pop_front() {
                Some(id) => id,
                None => continue,
            }
        };
        fetch(&id);
    }
}

fn launch_fetch(id: &str) {
    let mut pool = POOL.lock().unwrap();
    if pool.stopping || cancelled() {
        return;
    }
    if pool.threads.len() < MAX_WORKERS
        && let Ok(handle) = thread::Builder::new().spawn(worker)
    {
        pool.threads.push(handle);
    }
    pool.queue.push_back(id.to_string());
    WORK.notify_one();
}

fn mark_failed(id: &str) {
    let mut avatars = AVATARS.lock().unwrap();
    let entry = avatars.entry(id.to_string()).or_default();
    entry.state = AvatarState::Failed;
    entry.failed_at = Some(Instant::now());
}

fn mark_ready(id: &str, pixels: Vec<u8>, width: u32, height: u32) {
    let mut avatars = AVATARS.lock().unwrap();
    let entry = avatars.entry(id.to_string()).or_default();
    entry.pixels = pixels;
    entry.width = width;
    entry.height = height;
    entry.state = AvatarState::Ready;
    READY.store(true, Ordering::SeqCst);
    ui_events::request_redraw();
}

fn disk_cache_path(id: &str) -> PathBuf {
    config_dir().join(AVATAR_DISK_DIR).join(format!("{id}.img"))
}

fn load_from_disk_cache(id: &str) -> Option<Vec<u8>> {
    let path = disk_cache_path(id);
    if !path.exists() {
        return None;
    }
    let metadata = fs::symlink_metadata(&path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_AVATAR_BYTES as u64 {
        return None;
    }
    let mut bytes = Vec::new();
    File::open(&path)
        .ok()?
        .take(MAX_AVATAR_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.is_empty() || bytes.len() > MAX_AVATAR_BYTES {
        return None;
    }
    Some(bytes)
}

fn save_to_disk_cache(id: &str, bytes: &[u8]) {
    if fs::create_dir_all(config_dir().join(AVATAR_DISK_DIR)).is_ok() {
        let _ = write_file_atomic(&disk_cache_path(id), bytes);
    }
}

fn decode_and_store(id: &str, bytes: &[u8]) -> bool {
    if bytes.is_empty() || bytes.len() > MAX_AVATAR_BYTES {
        return false;
    }
    let Ok(reader) = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format() else {
        return false;
    };
    let Ok((source_width, source_height)) = reader.into_dimensions() else {
        return false;
    };
    if source_width == 0
        || source_height == 0
        || source_width > MAX_SOURCE_SIDE
        || source_height > MAX_SOURCE_SIDE
    {
        return false;
    }
    let Ok(decoded) = image::load_from_memory(bytes) else {
        return false;
    };
    let data = decoded.to_rgba8();
    let w = data.width() as usize;
    let h = data.height() as usize;
    if w == 0 || h == 0 || w > MAX_SOURCE_SIDE as usize || h > MAX_SOURCE_SIDE as usize {
        return false;
    }
    let scale = w.max(h);
    let (width, height) = if scale > AVATAR_SIDE {
        ((w * AVATAR_SIDE / scale).max(1), (h * AVATAR_SIDE / scale).max(1))
    } else {
        (w, h)
    };
    let source = data.as_raw();
    let mut pixels = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            let offset = ((y * h / height) * w + x * w / width) * 4;
            pixels.extend_from_slice(&source[offset..offset + 4]);
        }
    }
    mark_ready(id, pixels, width as u32, height as u32);
    true
}

fn cached_avatar_url(id: &str) -> String {
    DATA.lock()
        .unwrap()
        .avatar_url_cache
        .get(id)
        .cloned()
        .unwrap_or_default()
}

fn fetch(id: &str) {
    if cancelled() {
        return;
    }
    if load_from_disk_cache(id).is_some_and(|bytes| decode_and_store(id, &bytes)) {
        return;
    }
    if cancelled() {
        return;
    }
    let mut avatar_url = cached_avatar_url(id);
    if avatar_url.is_empty() {
        ensure_profile_info(id);
        avatar_url = cached_avatar_url(id);
    }
    if avatar_url.is_empty() {
        mark_failed(id);
        return;
    }
    let downloaded = download_avatar(&avatar_url, &|| !cancelled());
    if cancelled() {
        return;
    }
    match downloaded {
        Ok(bytes) if decode_and_store(id, &bytes) => save_to_disk_cache(id, &bytes),
        _ => mark_failed(id),
    }
}

pub fn avatar_data_request(id: &str) {
    if cancelled() || id.is_empty() || id.len() > 10 || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return;
    }
    let mut avatars = AVATARS.lock().unwrap();
    match avatars.get_mut(id) {
        None => {
            avatars.insert(
                id.to_string(),
                AvatarEntry {
                    state: AvatarState::Fetching,
                    ..AvatarEntry::default()
                },
            );
            launch_fetch(id);
        }
        Some(entry) if entry.state == AvatarState::Failed => {
            let now = Instant::now();
            if entry
                .failed_at
                .is_none_or(|failed_at| now.duration_since(failed_at) >= RETRY_DELAY)
            {
                entry.state = AvatarState::Fetching;
                entry.failed_at = Some(now);
                launch_fetch(id);
            }
        }
        Some(_) => {}
    }
}

pub fn avatar_data_take_ready() -> Vec<AvatarPixels> {
    let mut result = Vec::new();
    if !READY.swap(false, Ordering::SeqCst) {
        return result;
    }
    let mut avatars = AVATARS.lock().unwrap();
    for (id, entry) in avatars.iter_mut() {
        if entry.state == AvatarState::Ready && !entry.pixels.is_empty() {
            result.push(AvatarPixels {
                id: id.clone(),
                pixels: std::mem::take(&mut entry.pixels),
                width: entry.width,
                height: entry.height,
            });
            entry.state = AvatarState::Uploaded;
        }
    }
    result
}

pub fn avatar_data_request_stop() {
    CANCELLED.store(true, Ordering::SeqCst);
    {
        let mut pool = POOL.lock().unwrap();
        pool.stopping = true;
        pool.queue.clear();
    }
    WORK.notify_all();
}

pub fn avatar_data_shutdown() {
    avatar_data_request_stop();
    let threads = std::mem::take(&mut POOL.lock().unwrap().threads);
    for handle in threads {
        let _ = handle.join();
    }
    let mut avatars = AVATARS.lock().unwrap();
    avatars.clear();
    READY.store(false, Ordering::SeqCst);
    POOL.lock().unwrap().stopping = false;
}
