use crate::logic::checksum::file_sha256;
use crate::logic::error::{Error, Result};
use crate::logic::file_ops::reject_config_link;
use crate::logic::release_info::{MAX_UPDATE_BYTES, ReleaseInfo, json_unsigned, parse_version};
use crate::platform::update_process::{
    UpdateProcess, current_process_id, launch_update_process, maximum_update_process_id,
    release_update_process, running_update_target, stop_update_process, update_process_wait,
    watch_update_parent,
};
use crate::platform::{config_dir, show_fatal_error};

pub const UPDATES_DIR: &str = "updates-rust";
use serde_json::{Value, json};
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Default)]
pub struct UpdateInstallJob {
    pub target: PathBuf,
    pub staged: PathBuf,
    pub release: ReleaseInfo,
    pub parent: u64,
}

fn appended(path: &Path, suffix: &str) -> PathBuf {
    let mut value = path.as_os_str().to_owned();
    value.push(suffix);
    PathBuf::from(value)
}

fn backup_path(target: &Path) -> PathBuf {
    appended(target, ".update-old")
}

fn staged_path(target: &Path) -> PathBuf {
    appended(target, ".update-new")
}

fn text(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| Error::other("Update path is not valid Unicode"))
}

fn is_regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_file())
}

fn is_directory(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_dir())
}

fn entry_exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn write_text(path: &Path, value: &str) -> Result<()> {
    File::create(path)
        .and_then(|mut file| file.write_all(value.as_bytes()))
        .map_err(|_| Error::other(format!("Cannot write updater state: {}", path.display())))
}

fn copy_contents(mut input: File, mut output: File, destination: &Path) -> io::Result<()> {
    io::copy(&mut input, &mut output)?;
    output.flush()?;
    drop(output);
    fs::set_permissions(destination, input.metadata()?.permissions())
}

fn copy_new(source: &Path, destination: &Path) -> Result<()> {
    let input = File::open(source)?;
    let output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)?;
    if let Err(error) = copy_contents(input, output, destination) {
        let _ = fs::remove_file(destination);
        return Err(error.into());
    }
    Ok(())
}

fn verify(path: &Path, release: &ReleaseInfo) -> Result<()> {
    let verified = is_regular_file(path)
        && !release.digest.is_empty()
        && fs::metadata(path)?.len() == release.size
        && file_sha256(path)? == release.digest;
    if !verified {
        return Err(Error::other("Update file failed verification"));
    }
    Ok(())
}

fn wait_ready(path: &Path, process: &UpdateProcess, seconds: u64, active: &dyn Fn() -> bool) -> Result<bool> {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        if !active() || update_process_wait(process, 0)? {
            return Ok(false);
        }
        if path.is_file() {
            return Ok(true);
        }
        std::thread::sleep(Duration::from_millis(50));
        if Instant::now() >= deadline {
            return Ok(false);
        }
    }
}

fn updates_root() -> Result<Option<PathBuf>> {
    let root = config_dir().join(UPDATES_DIR);
    reject_config_link(&root)?;
    Ok(is_directory(&root).then_some(root))
}

fn job_text<'a>(data: &'a Value, key: &str) -> Result<&'a str> {
    data.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| Error::other(format!("Updater job field {key} must be a string")))
}

fn job_number(data: &Value, key: &str, maximum: u64) -> Result<u64> {
    let value = data
        .get(key)
        .ok_or_else(|| Error::other(format!("Updater job field {key} is missing")))?;
    json_unsigned(value, maximum)
}

pub fn parse_update_install_job(body: &str) -> Result<UpdateInstallJob> {
    let data: Value = serde_json::from_str(body)?;
    let target = PathBuf::from(job_text(&data, "target")?);
    let staged = PathBuf::from(job_text(&data, "staged")?);
    if !target.is_absolute() || staged != staged_path(&target) {
        return Err(Error::other("Invalid updater paths"));
    }
    let digest = job_text(&data, "digest")?.to_string();
    let size = job_number(&data, "size", MAX_UPDATE_BYTES)?;
    let parent = job_number(&data, "parent", maximum_update_process_id())?;
    if size == 0 || parent == 0 {
        return Err(Error::other("Invalid updater size or parent"));
    }
    Ok(UpdateInstallJob {
        target,
        staged,
        release: ReleaseInfo {
            digest,
            size,
            ..ReleaseInfo::default()
        },
        parent,
    })
}

fn completed_helper(marker: &Path) -> Option<String> {
    let bytes = fs::read(marker).ok()?;
    let line = bytes.split(|byte| *byte == b'\n').next()?;
    let name = std::str::from_utf8(line).ok()?;
    let plain = Path::new(name).file_name() == Some(OsStr::new(name));
    (plain && name != "completed").then(|| name.to_string())
}

fn remove_completed_installers() -> Result<()> {
    let Some(root) = updates_root()? else {
        return Ok(());
    };
    for entry in fs::read_dir(root)? {
        let folder = entry?.path();
        let named = folder
            .file_name()
            .and_then(OsStr::to_str)
            .is_some_and(|name| name.starts_with("installer-"));
        if !named || !is_directory(&folder) {
            continue;
        }
        reject_config_link(&folder)?;
        let marker = folder.join("completed");
        if !is_regular_file(&marker) {
            continue;
        }
        let Some(helper) = completed_helper(&marker) else {
            continue;
        };
        if remove_if_present(&folder.join(helper)).is_ok() {
            let _ = fs::remove_dir_all(&folder);
        }
    }
    Ok(())
}

pub fn cleanup_update_installers() {
    let _ = remove_completed_installers();
}

fn outdated_download(folder: &Path, current: &str) -> bool {
    if !is_directory(folder) || reject_config_link(folder).is_err() {
        return false;
    }
    let Some(name) = folder.file_name().and_then(OsStr::to_str) else {
        return false;
    };
    matches!(
        (parse_version(name), parse_version(current)),
        (Ok(cached), Ok(running)) if cached <= running
    )
}

fn remove_outdated_downloads(current: &str) -> Result<()> {
    let Some(root) = updates_root()? else {
        return Ok(());
    };
    for entry in fs::read_dir(root)? {
        let folder = entry?.path();
        if outdated_download(&folder, current) {
            let _ = fs::remove_dir_all(&folder);
        }
    }
    Ok(())
}

pub fn cleanup_update_downloads(current: &str) {
    let _ = remove_outdated_downloads(current);
}

fn install_staged(staged: &Path, target: &Path, launch: &dyn Fn() -> Result<bool>) -> Result<()> {
    fs::rename(staged, target)?;
    if !launch()? {
        return Err(Error::other("New application did not confirm startup"));
    }
    Ok(())
}

fn replace_executable(
    staged: &Path,
    target: &Path,
    release: &ReleaseInfo,
    launch: &dyn Fn() -> Result<bool>,
) -> Result<()> {
    verify(staged, release)?;
    if !is_regular_file(target) || same_file::is_same_file(staged, target)? {
        return Err(Error::other("Invalid application path"));
    }
    let backup = backup_path(target);
    if entry_exists(&backup)? {
        return Err(Error::other(format!(
            "An earlier update backup must be resolved: {}",
            backup.display()
        )));
    }
    fs::rename(target, &backup)?;
    if let Err(error) = install_staged(staged, target, launch) {
        let restored = remove_if_present(target).and_then(|()| fs::rename(&backup, target));
        return Err(Error::other(match restored {
            Ok(()) => format!("{error}; previous application restored"),
            Err(_) => format!(
                "{error}; recovery failed, old application preserved at {}",
                backup.display()
            ),
        }));
    }
    let _ = fs::remove_file(&backup);
    Ok(())
}

pub fn replace_update_executable(
    staged: &Path,
    target: &Path,
    release: &ReleaseInfo,
    launch: &dyn Fn() -> bool,
) -> Result<()> {
    replace_executable(staged, target, release, &|| Ok(launch()))
}

#[derive(Default)]
struct Staging {
    staged_created: bool,
    process: UpdateProcess,
}

fn stage_and_launch(
    downloaded: &Path,
    release: &ReleaseInfo,
    active: &dyn Fn() -> bool,
    target: &Path,
    folder: &Path,
    staging: &mut Staging,
) -> Result<()> {
    let staged = &staged_path(target);
    let helper = folder.join(
        target
            .file_name()
            .ok_or_else(|| Error::other("Invalid application path"))?,
    );
    let job = folder.join("job.json");
    copy_new(downloaded, staged)?;
    staging.staged_created = true;
    fs::set_permissions(staged, fs::metadata(target)?.permissions())?;
    verify(staged, release)?;
    copy_new(target, &helper)?;
    let data = json!({
        "parent": current_process_id(),
        "target": text(target)?,
        "staged": text(staged)?,
        "digest": release.digest,
        "size": release.size,
    });
    write_text(&job, &data.to_string())?;
    if !active() {
        return Err(Error::other("Update installation cancelled"));
    }
    staging.process =
        launch_update_process(&helper, &["--apply-update".to_string(), text(&job)?.to_string()])?;
    if !wait_ready(&folder.join("ready"), &staging.process, 15, active)? {
        return Err(Error::other(
            "Updater did not become ready; the running application was kept",
        ));
    }
    release_update_process(&mut staging.process);
    Ok(())
}

pub fn prepare_update_install(
    downloaded: &Path,
    release: &ReleaseInfo,
    active: &dyn Fn() -> bool,
) -> Result<()> {
    cleanup_update_installers();
    verify(downloaded, release)?;
    let target = running_update_target()?;
    let staged = staged_path(&target);
    if entry_exists(&staged)? || entry_exists(&backup_path(&target))? {
        return Err(Error::other(format!(
            "An earlier update file must be resolved beside {}",
            target.display()
        )));
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let folder = config_dir()
        .join(UPDATES_DIR)
        .join(format!("installer-{}-{stamp}", current_process_id()));
    fs::create_dir_all(&folder)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o700))?;
    }
    let mut staging = Staging::default();
    let launched = stage_and_launch(downloaded, release, active, &target, &folder, &mut staging);
    if launched.is_err() {
        if staging.process.id != 0 {
            stop_update_process(&staging.process);
            release_update_process(&mut staging.process);
        }
        if staging.staged_created {
            let _ = fs::remove_file(&staged);
        }
        let _ = fs::remove_dir_all(&folder);
    }
    launched
}

fn confirm_started(target: &Path, ack: &Path) -> Result<bool> {
    let mut process =
        launch_update_process(target, &["--update-started".to_string(), text(ack)?.to_string()])?;
    let confirmed = wait_ready(ack, &process, 20, &|| true).and_then(|started| {
        if started {
            Ok(!update_process_wait(&process, 1000)?)
        } else {
            Ok(false)
        }
    });
    if !matches!(confirmed, Ok(true)) {
        stop_update_process(&process);
    }
    release_update_process(&mut process);
    confirmed
}

fn mark_completed(job: &Path, folder: &Path, target: &Path) -> Option<()> {
    let named = job.file_name() == Some(OsStr::new("job.json"))
        && folder.file_name()?.to_str()?.starts_with("installer-");
    let root = fs::canonicalize(folder.parent()?).ok()?;
    if named && root == fs::canonicalize(config_dir().join(UPDATES_DIR)).ok()? {
        write_text(&folder.join("completed"), target.file_name()?.to_str()?).ok()?;
        cleanup_update_installers();
    }
    Some(())
}

fn apply_update(
    job: &Path,
    folder: &Path,
    target: &mut PathBuf,
    parent: &mut UpdateProcess,
    application_closed: &mut bool,
) -> Result<()> {
    let body = fs::read_to_string(job).map_err(|_| Error::other("Cannot read updater job"))?;
    let data = parse_update_install_job(&body)?;
    target.clone_from(&data.target);
    verify(&data.staged, &data.release)?;
    *parent = watch_update_parent(data.parent)?;
    write_text(&folder.join("ready"), "ready")?;
    if !update_process_wait(parent, 60000)? {
        return Err(Error::other("Application did not close; update not installed"));
    }
    release_update_process(parent);
    *application_closed = true;
    let ack = folder.join("started");
    replace_executable(&data.staged, &data.target, &data.release, &|| {
        confirm_started(&data.target, &ack)
    })?;
    let _ = fs::remove_file(job);
    let _ = fs::remove_file(folder.join("ready"));
    let _ = fs::remove_file(&ack);
    let _ = mark_completed(job, folder, &data.target);
    Ok(())
}

fn report_failure(folder: &Path, target: &Path, application_closed: bool, detail: &str) -> Result<bool> {
    let log = folder.join("error.txt");
    write_text(&log, detail)?;
    let restart = application_closed
        && !target.as_os_str().is_empty()
        && target.is_file()
        && !backup_path(target).try_exists()?;
    if restart {
        let mut process =
            launch_update_process(target, &["--update-error".to_string(), text(&log)?.to_string()])?;
        release_update_process(&mut process);
    }
    Ok(restart)
}

pub fn update_helper_dispatch(arguments: &[String]) -> Option<i32> {
    if arguments.len() != 3 || arguments[1] != "--apply-update" {
        return None;
    }
    let job = PathBuf::from(&arguments[2]);
    let folder = job.parent().unwrap_or(Path::new("")).to_path_buf();
    let mut target = PathBuf::new();
    let mut parent = UpdateProcess::default();
    let mut application_closed = false;
    let applied = apply_update(&job, &folder, &mut target, &mut parent, &mut application_closed);
    let Err(error) = applied else {
        return Some(0);
    };
    let detail = error.to_string();
    release_update_process(&mut parent);
    if !matches!(
        report_failure(&folder, &target, application_closed, &detail),
        Ok(true)
    ) {
        show_fatal_error(&detail);
    }
    Some(1)
}

pub fn update_install_confirm_started(arguments: &[String]) {
    if arguments.len() == 3 && arguments[1] == "--update-started" {
        let _ = write_text(Path::new(&arguments[2]), "started");
    }
}

pub fn update_install_startup_error(arguments: &[String]) -> String {
    if arguments.len() != 3 || arguments[1] != "--update-error" {
        return String::new();
    }
    fs::read(&arguments[2])
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}
