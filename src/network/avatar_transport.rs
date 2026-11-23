use crate::logic::error::Result;
use crate::network::profile_transport::http_get;
use std::time::Duration;

pub const MAX_AVATAR_BYTES: usize = 4 * 1024 * 1024;

pub fn download_avatar(url: &str, active: &dyn Fn() -> bool) -> Result<Vec<u8>> {
    http_get(url, None, Duration::from_millis(8000), MAX_AVATAR_BYTES, active)
}
