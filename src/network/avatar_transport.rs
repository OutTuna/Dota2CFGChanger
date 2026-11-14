use crate::logic::error::Result;

pub const MAX_AVATAR_BYTES: usize = 4 * 1024 * 1024;

pub fn download_avatar(url: &str, active: &dyn Fn() -> bool) -> Result<Vec<u8>> {
    todo!("{url} {}", active())
}
