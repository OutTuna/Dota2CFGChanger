use crate::logic::error::{Error, Result};
use sha2::{Digest, Sha256};
use std::fmt::Write;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::Path;

pub fn file_sha256(path: &Path) -> Result<String> {
    let unreadable = || Error::other("Cannot read file");
    let mut input = File::open(path).map_err(|_| unreadable())?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 65536];
    loop {
        match input.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => hasher.update(&buffer[..count]),
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(_) => return Err(unreadable()),
        }
    }
    let mut result = String::with_capacity(64);
    for byte in hasher.finalize() {
        let _ = write!(result, "{byte:02x}");
    }
    Ok(result)
}
