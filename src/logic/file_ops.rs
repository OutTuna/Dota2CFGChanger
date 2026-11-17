use crate::logic::checksum::file_sha256;
use crate::logic::error::{Error, Result};
use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;
use std::fs::{self, File, Metadata};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConfigEntry {
    pub directory: bool,
    pub size: u64,
    pub digest: String,
}

pub type ConfigTree = BTreeMap<PathBuf, ConfigEntry>;

pub(crate) fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

pub(crate) fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut value = path.as_os_str().to_owned();
    value.push(suffix);
    PathBuf::from(value)
}

pub(crate) fn parent_of(path: &Path) -> &Path {
    path.parent().unwrap_or(path)
}

fn found(result: io::Result<Metadata>) -> Result<Option<Metadata>> {
    match result {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn link_status(path: &Path) -> Result<Option<Metadata>> {
    found(fs::symlink_metadata(path))
}

pub(crate) fn target_status(path: &Path) -> Result<Option<Metadata>> {
    found(fs::metadata(path))
}

pub(crate) fn create_directory(path: &Path) -> Result<bool> {
    match fs::create_dir(path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == ErrorKind::AlreadyExists && path.is_dir() => Ok(false),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn remove_all(path: &Path) -> io::Result<()> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => return Ok(()),
        Err(error) => return Err(error),
    };
    if metadata.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

#[cfg(unix)]
fn create_like(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let mode = fs::metadata(from)?.permissions().mode();
    fs::DirBuilder::new().mode(mode).create(to)
}

#[cfg(not(unix))]
fn create_like(_from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir(to)
}

pub(crate) fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    if link_status(to)?.is_none() {
        create_like(from, to)?;
    }
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = to.join(entry.file_name());
        if kind.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), &target)?;
        } else {
            return Err(Error::key("symlink"));
        }
    }
    Ok(())
}

fn lexically_normal(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => match result.components().next_back() {
                Some(Component::Normal(_)) => {
                    result.pop();
                }
                Some(Component::RootDir) => {}
                _ => result.push(".."),
            },
            other => result.push(other),
        }
    }
    if result.as_os_str().is_empty() && !path.as_os_str().is_empty() {
        result.push(".");
    }
    result
}

#[cfg(windows)]
fn plain_path(path: PathBuf) -> PathBuf {
    use std::path::Prefix;
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return path;
    };
    let mut head = match prefix.kind() {
        Prefix::VerbatimDisk(letter) => PathBuf::from(format!("{}:", char::from(letter))),
        Prefix::VerbatimUNC(server, share) => {
            let mut value = OsString::from(r"\\");
            value.push(server);
            value.push(r"\");
            value.push(share);
            PathBuf::from(value)
        }
        _ => return path,
    };
    head.push(parts.as_path());
    head
}

#[cfg(not(windows))]
fn plain_path(path: PathBuf) -> PathBuf {
    path
}

fn canonical(path: &Path) -> Result<PathBuf> {
    Ok(plain_path(fs::canonicalize(path)?))
}

pub fn weakly_canonical(path: &Path) -> Result<PathBuf> {
    if target_status(path)?.is_some() {
        return canonical(path);
    }
    let mut existing = PathBuf::new();
    let mut rest = PathBuf::new();
    let mut missing = false;
    for component in path.components() {
        if !missing {
            let candidate = existing.join(component);
            if target_status(&candidate)?.is_some() {
                existing = candidate;
                continue;
            }
            missing = true;
        }
        rest.push(component);
    }
    if !existing.as_os_str().is_empty() {
        existing = canonical(&existing)?;
    }
    Ok(lexically_normal(&existing.join(rest)))
}

#[cfg(not(windows))]
fn expand_home(path: &str) -> Result<OsString> {
    if path != "~" && !path.starts_with("~/") {
        return Ok(OsString::from(path));
    }
    let mut value = env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .ok_or_else(|| Error::key("home_missing"))?;
    value.push(&path[1..]);
    Ok(value)
}

#[cfg(windows)]
fn expand_home(path: &str) -> Result<OsString> {
    Ok(OsString::from(path))
}

pub fn normalize_user_path(path: &str) -> Result<String> {
    if path.is_empty() {
        return Ok(String::new());
    }
    let absolute = std::path::absolute(expand_home(path)?)?;
    Ok(path_text(&lexically_normal(&absolute)))
}

#[cfg(windows)]
fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    text.encode_wide().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn registry_steam_path() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let key = wide("Software\\Valve\\Steam".as_ref());
    let name = wide("SteamPath".as_ref());
    let mut buffer = vec![0u16; 32768];
    let mut bytes = (buffer.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status != 0 {
        return None;
    }
    let length = buffer.iter().position(|&unit| unit == 0).unwrap_or(buffer.len());
    Some(PathBuf::from(OsString::from_wide(&buffer[..length])))
}

#[cfg(windows)]
fn steam_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(steam) = registry_steam_path() {
        candidates.push(steam.join("userdata"));
    }
    let program_files = env::var_os("ProgramFiles(x86)")
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| OsString::from("C:\\Program Files (x86)"));
    candidates.push(PathBuf::from(program_files).join("Steam").join("userdata"));
    candidates
}

#[cfg(not(windows))]
fn steam_candidates() -> Vec<PathBuf> {
    let Some(home) = env::var_os("HOME").filter(|value| !value.is_empty()) else {
        return Vec::new();
    };
    let home = PathBuf::from(home);
    let mut candidates = Vec::new();
    if let Some(data) = env::var_os("XDG_DATA_HOME").filter(|value| !value.is_empty()) {
        let data = PathBuf::from(data);
        if data.is_absolute() {
            candidates.push(data.join("Steam/userdata"));
        }
    }
    candidates.push(home.join(".local/share/Steam/userdata"));
    candidates.push(home.join(".steam/steam/userdata"));
    candidates.push(home.join(".steam/root/userdata"));
    candidates.push(home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam/userdata"));
    candidates
}

pub fn default_steam_userdata() -> String {
    let candidates = steam_candidates();
    candidates
        .iter()
        .find(|candidate| candidate.is_dir())
        .or(candidates.first())
        .map(|candidate| path_text(candidate))
        .unwrap_or_default()
}

#[cfg(windows)]
fn replace_file(from: &Path, to: &Path) -> Result<()> {
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };
    let source = wide(from.as_os_str());
    let target = wide(to.as_os_str());
    let moved = unsafe {
        MoveFileExW(
            source.as_ptr(),
            target.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if moved == 0 {
        return Err(Error::other(format!(
            "Cannot replace saved file: {}",
            io::Error::last_os_error()
        )));
    }
    Ok(())
}

#[cfg(not(windows))]
fn replace_file(from: &Path, to: &Path) -> Result<()> {
    Ok(fs::rename(from, to)?)
}

pub fn write_file_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or_default();
    let temporary = with_suffix(
        path,
        &format!(
            ".tmp-{stamp}-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::SeqCst) + 1
        ),
    );
    let written = (|| -> Result<()> {
        let mut output = File::create(&temporary)?;
        output.write_all(bytes)?;
        drop(output);
        replace_file(&temporary, path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

#[cfg(windows)]
fn same_component(left: Component, right: Component) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};
    let left: Vec<u16> = left.as_os_str().encode_wide().collect();
    let right: Vec<u16> = right.as_os_str().encode_wide().collect();
    let compared = unsafe {
        CompareStringOrdinal(
            left.as_ptr(),
            left.len() as i32,
            right.as_ptr(),
            right.len() as i32,
            1,
        )
    };
    compared == CSTR_EQUAL
}

#[cfg(not(windows))]
fn same_component(left: Component, right: Component) -> bool {
    left == right
}

pub fn config_path_contains(parent: &Path, child: &Path) -> bool {
    let mut inner = child.components();
    parent.components().all(|outer| {
        inner
            .next()
            .is_some_and(|component| same_component(outer, component))
    })
}

#[cfg(windows)]
fn is_link(metadata: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_type().is_symlink() || metadata.file_attributes() & 0x400 != 0
}

#[cfg(not(windows))]
fn is_link(metadata: &Metadata) -> bool {
    metadata.file_type().is_symlink()
}

pub fn reject_config_link(path: &Path) -> Result<()> {
    match link_status(path)? {
        Some(metadata) if is_link(&metadata) => Err(Error::key("symlink")),
        _ => Ok(()),
    }
}

pub fn inspect_config_tree(path: &Path) -> Result<ConfigTree> {
    reject_config_link(path)?;
    reject_config_link(parent_of(path))?;
    if !link_status(path)?.is_some_and(|metadata| metadata.is_dir()) {
        return Err(Error::key("source_invalid"));
    }
    let mut result = ConfigTree::new();
    let mut pending = vec![path.to_path_buf()];
    while let Some(folder) = pending.pop() {
        for entry in fs::read_dir(&folder)? {
            let full = entry?.path();
            let metadata = match link_status(&full)? {
                Some(metadata) if !is_link(&metadata) => metadata,
                _ => return Err(Error::key("symlink")),
            };
            let relative = full
                .strip_prefix(path)
                .map_err(|error| Error::other(error.to_string()))?
                .to_path_buf();
            let mut value = ConfigEntry {
                directory: metadata.is_dir(),
                ..ConfigEntry::default()
            };
            if value.directory {
                pending.push(full);
            } else {
                if !metadata.is_file() {
                    return Err(Error::key("symlink"));
                }
                value.size = metadata.len();
                value.digest = file_sha256(&full)
                    .map_err(|error| Error::other(format!("{error}: {}", full.display())))?;
            }
            result.insert(relative, value);
        }
    }
    Ok(result)
}

fn unreadable(_: io::Error) -> Error {
    Error::key("source_invalid")
}

fn fill(input: &mut File, buffer: &mut [u8]) -> io::Result<usize> {
    let mut total = 0;
    while total < buffer.len() {
        match input.read(&mut buffer[total..]) {
            Ok(0) => break,
            Ok(count) => total += count,
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(total)
}

pub fn config_files_equal(left: &Path, right: &Path) -> Result<bool> {
    if fs::metadata(left)?.len() != fs::metadata(right)?.len() {
        return Ok(false);
    }
    let mut first = File::open(left).map_err(unreadable)?;
    let mut second = File::open(right).map_err(unreadable)?;
    let mut x = vec![0u8; 65536];
    let mut y = vec![0u8; 65536];
    loop {
        let a = fill(&mut first, &mut x).map_err(unreadable)?;
        let b = fill(&mut second, &mut y).map_err(unreadable)?;
        if a != b || x[..a] != y[..b] {
            return Ok(false);
        }
        if a < x.len() {
            return Ok(true);
        }
    }
}

pub fn require_config_space(folder: &Path, bytes: u64) -> Result<()> {
    let mut existing = std::path::absolute(folder)?;
    while target_status(&existing)?.is_none() {
        match existing.parent() {
            Some(parent) => existing = parent.to_path_buf(),
            None => break,
        }
    }
    if fs4::available_space(&existing)? < bytes {
        return Err(Error::key("space_insufficient"));
    }
    Ok(())
}

struct Lock(PathBuf);

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.0);
    }
}

pub fn replace_config_directory(
    source: &Path,
    destination: &Path,
    before_replace: Option<&dyn Fn() -> Result<()>>,
) -> Result<PathBuf> {
    if !target_status(source)?.is_some_and(|metadata| metadata.is_dir()) {
        return Err(Error::key("source_invalid"));
    }
    let src = weakly_canonical(source)?;
    let dst = weakly_canonical(destination)?;
    if config_path_contains(&src, &dst) || config_path_contains(&dst, &src) {
        return Err(Error::key("overlap"));
    }
    reject_config_link(source)?;
    reject_config_link(parent_of(source))?;
    reject_config_link(destination)?;
    reject_config_link(parent_of(destination))?;

    let lock_path = with_suffix(&dst, ".dotamanager_lock");
    if !create_directory(&lock_path)? {
        return Err(Error::key("operation_locked"));
    }
    let _lock = Lock(lock_path);
    let temp = with_suffix(destination, ".dotamanager_tmp");
    let backup = with_suffix(destination, ".dotamanager_backup");
    if link_status(&temp)?.is_some() || link_status(&backup)?.is_some() {
        return Err(Error::config("previous_copy", path_text(destination)));
    }
    let before = inspect_config_tree(source)?;
    let existed = link_status(destination)?.is_some();
    let previous = if existed {
        inspect_config_tree(destination)?
    } else {
        ConfigTree::new()
    };
    let mut bytes = 0u64;
    for item in before.values() {
        bytes = bytes
            .checked_add(item.size)
            .ok_or_else(|| Error::key("space_insufficient"))?;
    }
    require_config_space(parent_of(destination), bytes)?;
    if let Some(callback) = before_replace {
        callback()?;
    }
    let mut saved = false;
    let mut temp_created = false;
    let outcome = (|| -> Result<()> {
        let changed = || Error::key("config_changed");
        if !create_directory(&temp)? {
            return Err(Error::config("previous_copy", path_text(destination)));
        }
        temp_created = true;
        copy_tree(source, &temp)?;
        let staged = inspect_config_tree(&temp)?;
        if staged.len() != before.len() || inspect_config_tree(source)? != before {
            return Err(changed());
        }
        for (name, item) in &before {
            if staged.get(name) != Some(item)
                || (!item.directory && !config_files_equal(&source.join(name), &temp.join(name))?)
            {
                return Err(changed());
            }
        }
        if inspect_config_tree(source)? != before
            || existed != link_status(destination)?.is_some()
            || (existed && inspect_config_tree(destination)? != previous)
        {
            return Err(changed());
        }
        if existed {
            fs::rename(destination, &backup)?;
            saved = true;
        }
        fs::rename(&temp, destination)?;
        Ok(())
    })();
    if let Err(error) = outcome {
        if saved && fs::rename(&backup, destination).is_err() {
            return Err(Error::config("restore_failed", path_text(&backup)));
        }
        if temp_created && remove_all(&temp).is_err() {
            return Err(Error::config("staging_cleanup_failed", path_text(&temp)));
        }
        return Err(error);
    }
    if saved && remove_all(&backup).is_err() {
        return Ok(backup);
    }
    Ok(PathBuf::new())
}
