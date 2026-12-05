use crate::logic::error::{Error, Result};
use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub struct UpdateProcess {
    pub id: u64,
    pub handle: usize,
}

#[cfg(windows)]
mod native {
    use super::UpdateProcess;
    use crate::logic::error::{Error, Result};
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::ptr;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_FAILED, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{
        CREATE_NO_WINDOW, CreateProcessW, OpenProcess, PROCESS_INFORMATION, PROCESS_SYNCHRONIZE,
        STARTUPINFOW, TerminateProcess, WaitForSingleObject,
    };

    fn quote(value: &OsStr, command: &mut Vec<u16>) {
        const QUOTE: u16 = b'"' as u16;
        const SLASH: u16 = b'\\' as u16;
        command.push(QUOTE);
        let mut slashes = 0usize;
        for unit in value.encode_wide() {
            if unit == SLASH {
                slashes += 1;
                continue;
            }
            let escapes = if unit == QUOTE { slashes * 2 + 1 } else { slashes };
            command.extend(std::iter::repeat_n(SLASH, escapes));
            slashes = 0;
            command.push(unit);
        }
        command.extend(std::iter::repeat_n(SLASH, slashes * 2));
        command.push(QUOTE);
    }

    fn wide(value: &OsStr) -> Vec<u16> {
        value.encode_wide().chain(std::iter::once(0)).collect()
    }

    fn plain_path(path: PathBuf) -> PathBuf {
        let Some(text) = path.to_str() else {
            return path;
        };
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        match text.strip_prefix(r"\\?\") {
            Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
            _ => path,
        }
    }

    pub fn running_update_target() -> Result<PathBuf> {
        let failed = |_| Error::other("Cannot locate running executable");
        let path = std::env::current_exe().map_err(failed)?;
        Ok(plain_path(std::fs::canonicalize(path).map_err(failed)?))
    }

    pub fn maximum_update_process_id() -> u64 {
        u64::from(u32::MAX)
    }

    pub fn watch_update_parent(id: u64) -> Result<UpdateProcess> {
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, id as u32) };
        if handle.is_null() {
            return Err(Error::other("Cannot wait for the running application"));
        }
        Ok(UpdateProcess {
            id,
            handle: handle as usize,
        })
    }

    pub fn launch_update_process(executable: &Path, arguments: &[String]) -> Result<UpdateProcess> {
        let mut command = Vec::new();
        quote(executable.as_os_str(), &mut command);
        for argument in arguments {
            command.push(u16::from(b' '));
            quote(OsStr::new(argument), &mut command);
        }
        command.push(0);
        let application = wide(executable.as_os_str());
        let folder = executable
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(|parent| wide(parent.as_os_str()));
        let mut startup: STARTUPINFOW = unsafe { std::mem::zeroed() };
        startup.cb = size_of::<STARTUPINFOW>() as u32;
        let mut process: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
        let created = unsafe {
            CreateProcessW(
                application.as_ptr(),
                command.as_mut_ptr(),
                ptr::null(),
                ptr::null(),
                0,
                CREATE_NO_WINDOW,
                ptr::null(),
                folder.as_ref().map_or(ptr::null(), |folder| folder.as_ptr()),
                &startup,
                &mut process,
            )
        };
        if created == 0 {
            let code = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
            return Err(Error::other(format!(
                "Cannot start updater or application (Windows error {code})"
            )));
        }
        unsafe { CloseHandle(process.hThread) };
        Ok(UpdateProcess {
            id: u64::from(process.dwProcessId),
            handle: process.hProcess as usize,
        })
    }

    pub fn update_process_wait(process: &UpdateProcess, milliseconds: u32) -> Result<bool> {
        let result = unsafe { WaitForSingleObject(process.handle as HANDLE, milliseconds) };
        if result == WAIT_FAILED {
            return Err(Error::other("Cannot check updater process"));
        }
        Ok(result == WAIT_OBJECT_0)
    }

    pub fn terminate(process: &UpdateProcess) {
        unsafe { TerminateProcess(process.handle as HANDLE, 1) };
    }

    pub fn close(process: &UpdateProcess) {
        if process.handle != 0 {
            unsafe { CloseHandle(process.handle as HANDLE) };
        }
    }
}

#[cfg(unix)]
mod native {
    use super::UpdateProcess;
    use crate::logic::error::{Error, Result};
    use std::os::unix::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::{Duration, Instant};

    const APPIMAGE_VARIABLES: [&str; 6] = [
        "APPIMAGE",
        "APPDIR",
        "OWD",
        "ARGV0",
        "LD_LIBRARY_PATH",
        "APPIMAGE_EXTRACT_AND_RUN",
    ];

    #[cfg(target_os = "linux")]
    pub fn running_update_target() -> Result<PathBuf> {
        let appimage = std::env::var_os("APPIMAGE")
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                Error::other(
                    "Automatic installation requires an AppImage; use the release page for this build",
                )
            })?;
        let path = std::fs::canonicalize(appimage)?;
        if !path.is_file() {
            return Err(Error::other("Cannot locate running AppImage"));
        }
        Ok(path)
    }

    #[cfg(not(target_os = "linux"))]
    pub fn running_update_target() -> Result<PathBuf> {
        Err(Error::other(
            "Automatic installation is supported on Windows and Linux AppImage builds",
        ))
    }

    pub fn maximum_update_process_id() -> u64 {
        libc::pid_t::MAX as u64
    }

    fn errno() -> i32 {
        std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
    }

    pub fn watch_update_parent(id: u64) -> Result<UpdateProcess> {
        if unsafe { libc::kill(id as libc::pid_t, 0) } != 0 {
            return Err(Error::other("Cannot find the running application"));
        }
        Ok(UpdateProcess { id, handle: 0 })
    }

    pub fn launch_update_process(executable: &Path, arguments: &[String]) -> Result<UpdateProcess> {
        let mut command = Command::new(executable);
        command.args(arguments).process_group(0);
        for name in APPIMAGE_VARIABLES {
            command.env_remove(name);
        }
        command.env("APPIMAGE_EXTRACT_AND_RUN", "1");
        let child = command.spawn().map_err(|error| {
            Error::other(format!(
                "Cannot start updater or application (error {})",
                error.raw_os_error().unwrap_or(0)
            ))
        })?;
        Ok(UpdateProcess {
            id: u64::from(child.id()),
            handle: 1,
        })
    }

    pub fn update_process_wait(process: &UpdateProcess, milliseconds: u32) -> Result<bool> {
        let id = process.id as libc::pid_t;
        let deadline = Instant::now() + Duration::from_millis(u64::from(milliseconds));
        loop {
            if process.handle != 0 {
                let mut status = 0;
                let result = unsafe { libc::waitpid(id, &mut status, libc::WNOHANG) };
                if result > 0 || (result < 0 && errno() == libc::ECHILD) {
                    return Ok(true);
                }
            }
            if unsafe { libc::kill(id, 0) } != 0 && errno() == libc::ESRCH {
                return Ok(true);
            }
            if milliseconds == 0 {
                return Ok(false);
            }
            std::thread::sleep(Duration::from_millis(25));
            if Instant::now() >= deadline {
                return Ok(false);
            }
        }
    }

    pub fn terminate(process: &UpdateProcess) {
        if process.id != 0 {
            unsafe { libc::kill(-(process.id as libc::pid_t), libc::SIGKILL) };
        }
    }

    pub fn close(_process: &UpdateProcess) {}
}

pub fn running_update_target() -> Result<PathBuf> {
    native::running_update_target()
}

pub fn current_process_id() -> u64 {
    u64::from(std::process::id())
}

pub fn maximum_update_process_id() -> u64 {
    native::maximum_update_process_id()
}

pub fn watch_update_parent(id: u64) -> Result<UpdateProcess> {
    if id == 0 || id > maximum_update_process_id() || id == current_process_id() {
        return Err(Error::other("Invalid updater parent process"));
    }
    native::watch_update_parent(id)
}

pub fn launch_update_process(executable: &Path, arguments: &[String]) -> Result<UpdateProcess> {
    native::launch_update_process(executable, arguments)
}

pub fn update_process_wait(process: &UpdateProcess, milliseconds: u32) -> Result<bool> {
    native::update_process_wait(process, milliseconds)
}

pub fn update_process_exited(process: &UpdateProcess, milliseconds: u32) -> bool {
    update_process_wait(process, milliseconds).unwrap_or(false)
}

pub fn stop_update_process(process: &UpdateProcess) {
    native::terminate(process);
    update_process_exited(process, 5000);
}

pub fn release_update_process(process: &mut UpdateProcess) {
    native::close(process);
    *process = UpdateProcess::default();
}
