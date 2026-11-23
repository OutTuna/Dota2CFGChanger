use crate::logic::error::{Error, Result};
use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

pub(crate) const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/125.0.0.0 Safari/537.36";
const CONNECT_TIMEOUT: Duration = Duration::from_millis(4000);
const MAX_REDIRECTS: u32 = 50;
const MAX_PROFILE_BYTES: usize = 512 * 1024;
const POLL_INTERVAL: Duration = Duration::from_millis(10);

static STOPPING: AtomicBool = AtomicBool::new(false);

fn request(
    url: &str,
    accept: Option<&str>,
    timeout: Duration,
    limit: usize,
    cancelled: &AtomicBool,
) -> Result<Vec<u8>> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .max_redirects(MAX_REDIRECTS)
        .http_status_as_error(false)
        .build()
        .new_agent();
    let mut builder = agent.get(url).header("User-Agent", USER_AGENT);
    if let Some(accept) = accept {
        builder = builder.header("Accept", accept);
    }
    let response = builder.call().map_err(|error| Error::other(error.to_string()))?;
    if response.status().as_u16() != 200 {
        return Err(Error::other(format!("HTTP {}", response.status().as_u16())));
    }
    let mut reader = response.into_body().into_reader();
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        if cancelled.load(Ordering::SeqCst) {
            return Err(Error::other("Request cancelled"));
        }
        let count = reader.read(&mut chunk)?;
        if count == 0 {
            return Ok(bytes);
        }
        if count > limit - bytes.len() {
            return Err(Error::other("Response is too large"));
        }
        bytes.extend_from_slice(&chunk[..count]);
    }
}

pub(crate) fn http_get(
    url: &str,
    accept: Option<&str>,
    timeout: Duration,
    limit: usize,
    active: &dyn Fn() -> bool,
) -> Result<Vec<u8>> {
    if !active() {
        return Err(Error::other("Request cancelled"));
    }
    let cancelled = Arc::new(AtomicBool::new(false));
    let (sender, receiver) = mpsc::channel();
    let worker_cancelled = Arc::clone(&cancelled);
    let worker_url = url.to_string();
    let worker_accept = accept.map(str::to_string);
    thread::Builder::new().spawn(move || {
        let result = request(
            &worker_url,
            worker_accept.as_deref(),
            timeout,
            limit,
            &worker_cancelled,
        );
        let _ = sender.send(result);
    })?;
    loop {
        match receiver.recv_timeout(POLL_INTERVAL) {
            Ok(result) => {
                return if active() {
                    result
                } else {
                    Err(Error::other("Request cancelled"))
                };
            }
            Err(RecvTimeoutError::Timeout) => {
                if !active() {
                    cancelled.store(true, Ordering::SeqCst);
                    return Err(Error::other("Request cancelled"));
                }
            }
            Err(RecvTimeoutError::Disconnected) => return Err(Error::other("Request failed")),
        }
    }
}

pub fn cancel_requests() {
    STOPPING.store(true, Ordering::SeqCst);
}

pub fn fetch_profile_xml(steam64: u64, timeout_ms: u64) -> String {
    if steam64 == 0 || STOPPING.load(Ordering::SeqCst) {
        return String::new();
    }
    let url = format!("https://steamcommunity.com/profiles/{steam64}?xml=1");
    let active = || !STOPPING.load(Ordering::SeqCst);
    match http_get(
        &url,
        Some("text/xml,application/xml,*/*"),
        Duration::from_millis(timeout_ms),
        MAX_PROFILE_BYTES,
        &active,
    ) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(_) => String::new(),
    }
}
