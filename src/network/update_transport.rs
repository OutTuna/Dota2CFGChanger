use crate::logic::error::{Error, Result};
use crate::logic::release_info::{LINUX_ASSET_NAME, REPOSITORY_URL, ReleaseInfo, WINDOWS_ASSET_NAME};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

const RELEASE_API_URL: &str =
    "https://api.github.com/repos/OutTuna/Dota2CFGChanger/releases/tags/rust-latest";
const USER_AGENT: &str = "DotaManager";
const MAX_RELEASE_BYTES: usize = 2 * 1024 * 1024;
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const CANCEL_GRACE: Duration = Duration::from_secs(2);

fn agent(total: Duration, connect: Duration, redirects: u32) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(redirects)
        .max_redirects_will_error(true)
        .timeout_global(Some(total))
        .timeout_connect(Some(connect))
        .user_agent(USER_AGENT)
        .build()
        .into()
}

fn supervise<T: Send + 'static>(
    work: impl FnOnce(&AtomicBool) -> T + Send + 'static,
    keep_going: &dyn Fn() -> bool,
) -> Option<T> {
    let cancelled = Arc::new(AtomicBool::new(false));
    let (sender, receiver) = mpsc::channel();
    let flag = Arc::clone(&cancelled);
    std::thread::Builder::new()
        .spawn(move || {
            let _ = sender.send(work(&flag));
        })
        .ok()?;
    loop {
        match receiver.recv_timeout(POLL_INTERVAL) {
            Ok(value) => return Some(value),
            Err(RecvTimeoutError::Disconnected) => return None,
            Err(RecvTimeoutError::Timeout) => {
                if !keep_going() {
                    cancelled.store(true, Ordering::SeqCst);
                    let _ = receiver.recv_timeout(CANCEL_GRACE);
                    return None;
                }
            }
        }
    }
}

fn request_failed() -> Error {
    Error::other("GitHub request failed")
}

fn request_release(cancelled: &AtomicBool) -> Result<String> {
    let response = agent(Duration::from_secs(10), Duration::from_secs(4), 0)
        .get(RELEASE_API_URL)
        .header("Accept", "application/vnd.github+json")
        .config()
        .http_status_as_error(false)
        .build()
        .call()
        .map_err(|_| request_failed())?;
    match response.status().as_u16() {
        200 => {}
        403 | 429 => return Err(Error::other("GitHub API rate limit")),
        _ => return Err(request_failed()),
    }
    let mut reader = response.into_body().into_reader();
    let mut body = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        if cancelled.load(Ordering::SeqCst) {
            return Err(request_failed());
        }
        let count = reader.read(&mut chunk).map_err(|_| request_failed())?;
        if count == 0 {
            break;
        }
        if count > MAX_RELEASE_BYTES - body.len() {
            return Err(request_failed());
        }
        body.extend_from_slice(&chunk[..count]);
    }
    String::from_utf8(body).map_err(|_| request_failed())
}

pub fn fetch_update_release(active: &dyn Fn() -> bool) -> Result<String> {
    if !active() {
        return Err(request_failed());
    }
    let body = supervise(request_release, active).unwrap_or_else(|| Err(request_failed()))?;
    if !active() {
        return Err(request_failed());
    }
    Ok(body)
}

fn transfer(url: &str, size: u64, mut output: File, written: &AtomicU64, cancelled: &AtomicBool) -> bool {
    let Ok(response) = agent(Duration::from_secs(300), Duration::from_secs(5), 5)
        .get(url)
        .call()
    else {
        return false;
    };
    if response.status().as_u16() != 200 {
        return false;
    }
    let mut reader = response.into_body().into_reader();
    let mut chunk = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        if cancelled.load(Ordering::SeqCst) {
            return false;
        }
        let Ok(count) = reader.read(&mut chunk) else {
            return false;
        };
        if count == 0 {
            break;
        }
        if count as u64 > size - total || output.write_all(&chunk[..count]).is_err() {
            return false;
        }
        total += count as u64;
        written.store(total, Ordering::SeqCst);
    }
    output.flush().is_ok() && total == size
}

pub fn download_update_asset(
    release: &ReleaseInfo,
    partial: &Path,
    progress: &dyn Fn(u64) -> bool,
) -> Result<()> {
    let expected = format!(
        "{REPOSITORY_URL}/releases/download/rust-latest/{}",
        release.asset_name
    );
    if (release.asset_name != WINDOWS_ASSET_NAME && release.asset_name != LINUX_ASSET_NAME)
        || release.download_url != expected
    {
        return Err(Error::other("Unexpected update URL"));
    }
    let output = File::create(partial).map_err(|_| Error::other("Cannot create download file"))?;
    let written = Arc::new(AtomicU64::new(0));
    let counter = Arc::clone(&written);
    let url = release.download_url.clone();
    let size = release.size;
    let finished = supervise(
        move |cancelled| transfer(&url, size, output, &counter, cancelled),
        &|| progress(written.load(Ordering::SeqCst)),
    );
    let total = written.load(Ordering::SeqCst);
    if finished != Some(true) || total != size || !progress(total) {
        return Err(Error::other("Download incomplete"));
    }
    Ok(())
}
