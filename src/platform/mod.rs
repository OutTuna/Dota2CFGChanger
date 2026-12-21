pub mod update_process;

#[cfg(any(windows, target_os = "linux"))]
use std::path::Path;
use std::path::PathBuf;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FontPaths {
    pub regular: String,
    pub bold: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderChoice {
    Picked(String),
    Cancelled,
    Unavailable,
}

#[cfg(windows)]
const FATAL_ERROR_TITLE: &str = "Dota 2 CFG Changer";
#[cfg(windows)]
const REGISTRY_KEY: &str = "Software\\OutTuna\\Dota2CFGChanger";
#[cfg(windows)]
const REGISTRY_KEY_OVERRIDE: &str = "DOTAMANAGER_REGISTRY_KEY";
#[cfg(windows)]
const REGISTRY_VALUE: &str = "Settings";
#[cfg(windows)]
const MAX_REGISTRY_BYTES: u32 = 131072;
#[cfg(windows)]
const MAX_REGISTRY_UNITS: usize = 65536;

fn current_dir() -> PathBuf {
    std::env::current_dir().unwrap_or_default()
}

pub fn exe_dir() -> PathBuf {
    #[cfg(windows)]
    {
        std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(Path::to_path_buf))
            .unwrap_or_else(current_dir)
    }
    #[cfg(target_os = "linux")]
    {
        std::fs::read_link("/proc/self/exe")
            .ok()
            .filter(|path| !path.as_os_str().is_empty())
            .and_then(|path| path.parent().map(Path::to_path_buf))
            .unwrap_or_else(current_dir)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        current_dir()
    }
}

fn config_root() -> PathBuf {
    #[cfg(windows)]
    {
        match std::env::var_os("APPDATA") {
            Some(appdata) => PathBuf::from(appdata).join("DotaManager"),
            None => exe_dir(),
        }
    }
    #[cfg(not(windows))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|value| !value.is_empty()) {
            PathBuf::from(xdg).join("DotaManager")
        } else if let Some(home) = std::env::var_os("HOME") {
            PathBuf::from(home).join(".config").join("DotaManager")
        } else {
            exe_dir()
        }
    }
}

pub fn config_dir() -> PathBuf {
    let dir = config_root();
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[cfg(windows)]
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16()
        .take_while(|unit| *unit != 0)
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(windows)]
fn pick_folder(title: &str) -> Option<String> {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
        CoInitializeEx, CoTaskMemFree,
    };
    use windows::Win32::UI::Shell::{
        FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
    };
    use windows::core::PCWSTR;

    let title = wide(title);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let options = dialog.GetOptions().unwrap_or_default();
        let _ = dialog.SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM);
        let _ = dialog.SetTitle(PCWSTR(title.as_ptr()));
        dialog.Show(None).ok()?;
        let item = dialog.GetResult().ok()?;
        let path = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let text = String::from_utf16_lossy(path.as_wide());
        CoTaskMemFree(Some(path.as_ptr().cast()));
        Some(text)
    }
}

#[cfg(target_os = "linux")]
fn pick_folder(title: &str) -> FolderChoice {
    use std::process::{Command, Stdio};

    let title_option = format!("--title={title}");
    let commands: [(&str, Vec<&str>); 4] = [
        ("zenity", vec!["--file-selection", "--directory", &title_option]),
        ("kdialog", vec!["--getexistingdirectory", "--title", title]),
        ("qarma", vec!["--file-selection", "--directory", &title_option]),
        ("yad", vec!["--file", "--directory", &title_option]),
    ];
    let mut found = false;
    for (program, arguments) in commands {
        let Ok(output) = Command::new(program)
            .args(arguments)
            .stdin(Stdio::inherit())
            .stderr(Stdio::null())
            .output()
        else {
            continue;
        };
        let text = String::from_utf8_lossy(&output.stdout);
        let result = text.trim_end_matches(['\n', '\r']);
        if output.status.success() && !result.is_empty() {
            return FolderChoice::Picked(result.to_string());
        }
        let code = output.status.code();
        if code == Some(127) {
            continue;
        }
        found = true;
        if code.is_some_and(|code| code <= 1) {
            return FolderChoice::Cancelled;
        }
    }
    if found {
        FolderChoice::Cancelled
    } else {
        FolderChoice::Unavailable
    }
}

#[cfg(target_os = "macos")]
fn pick_folder(title: &str) -> FolderChoice {
    use std::process::{Command, Stdio};

    let Ok(output) = Command::new("osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "POSIX path of (choose folder with prompt (item 1 of argv))",
            "-e",
            "end run",
            title,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return FolderChoice::Unavailable;
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let result = text.trim_end_matches(['\n', '\r']);
    if output.status.success() && !result.is_empty() {
        FolderChoice::Picked(result.to_string())
    } else {
        FolderChoice::Cancelled
    }
}

pub fn browse_for_folder(title: &str) -> FolderChoice {
    #[cfg(windows)]
    {
        match pick_folder(title) {
            Some(path) if !path.is_empty() => FolderChoice::Picked(path),
            _ => FolderChoice::Cancelled,
        }
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        pick_folder(title)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = title;
        FolderChoice::Cancelled
    }
}

#[cfg(any(windows, target_os = "linux"))]
fn find_first_existing(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .find(|path| path.is_file())
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(target_os = "linux")]
fn collect_fonts(folder: &Path, fonts: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            collect_fonts(&path, fonts);
        } else if path.is_file() {
            fonts.push(path);
        }
    }
}

#[cfg(target_os = "linux")]
fn find_linux_fonts() -> FontPaths {
    const FAMILIES: [(&str, &str); 12] = [
        ("JetBrainsMono-Regular.ttf", "JetBrainsMono-Bold.ttf"),
        ("JetBrainsMonoNL-Regular.ttf", "JetBrainsMonoNL-Bold.ttf"),
        (
            "JetBrainsMonoNerdFontMono-Regular.ttf",
            "JetBrainsMonoNerdFontMono-Bold.ttf",
        ),
        (
            "JetBrainsMonoNerdFont-Regular.ttf",
            "JetBrainsMonoNerdFont-Bold.ttf",
        ),
        ("DejaVuSans.ttf", "DejaVuSans-Bold.ttf"),
        ("LiberationSans-Regular.ttf", "LiberationSans-Bold.ttf"),
        ("NotoSans-Regular.ttf", "NotoSans-Bold.ttf"),
        ("AdwaitaSans-Regular.ttf", "AdwaitaSans-Bold.ttf"),
        ("OpenSans-Regular.ttf", "OpenSans-Bold.ttf"),
        ("Roboto-Regular.ttf", "Roboto-Bold.ttf"),
        ("Ubuntu-R.ttf", "Ubuntu-B.ttf"),
        ("FreeSans.ttf", "FreeSansBold.ttf"),
    ];
    let home = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute());
    let mut roots = Vec::new();
    if let Some(data) = data {
        roots.push(data.join("fonts"));
    } else if let Some(home) = &home {
        roots.push(home.join(".local/share/fonts"));
    }
    if let Some(home) = &home {
        roots.push(home.join(".fonts"));
    }
    roots.push(PathBuf::from("/usr/local/share/fonts"));
    roots.push(PathBuf::from("/usr/share/fonts"));
    roots.push(PathBuf::from("/run/current-system/sw/share/X11/fonts"));
    let mut fonts = Vec::new();
    for root in &roots {
        collect_fonts(root, &mut fonts);
    }
    for (regular, bold) in FAMILIES {
        let Some(font) = fonts
            .iter()
            .find(|font| font.file_name().is_some_and(|name| name == regular))
        else {
            continue;
        };
        let regular_path = font.to_string_lossy().into_owned();
        let bold_path = find_first_existing(&[font.with_file_name(bold)]);
        return FontPaths {
            bold: if bold_path.is_empty() {
                regular_path.clone()
            } else {
                bold_path
            },
            regular: regular_path,
        };
    }
    FontPaths::default()
}

pub fn find_font_paths() -> FontPaths {
    #[cfg(target_os = "linux")]
    {
        find_linux_fonts()
    }
    #[cfg(windows)]
    {
        let windows = std::env::var_os("WINDIR")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("C:\\Windows"));
        let folder = windows.join("Fonts");
        FontPaths {
            regular: find_first_existing(&[
                folder.join("arial.ttf"),
                folder.join("segoeui.ttf"),
                folder.join("tahoma.ttf"),
            ]),
            bold: find_first_existing(&[
                folder.join("arialbd.ttf"),
                folder.join("segoeuib.ttf"),
                folder.join("arial.ttf"),
            ]),
        }
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        FontPaths::default()
    }
}

pub fn show_fatal_error(detail: &str) {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
        use windows::core::PCWSTR;

        let text = wide(detail);
        let title = wide(FATAL_ERROR_TITLE);
        unsafe {
            MessageBoxW(
                None,
                PCWSTR(text.as_ptr()),
                PCWSTR(title.as_ptr()),
                MB_OK | MB_ICONERROR,
            );
        }
    }
    #[cfg(not(windows))]
    {
        use std::process::Command;

        eprintln!("Dota 2 CFG Changer: {detail}");
        let zenity = Command::new("zenity")
            .arg("--error")
            .arg(format!("--text={detail}"))
            .spawn();
        if zenity.is_err() {
            let _ = Command::new("kdialog").arg("--error").arg(detail).spawn();
        }
    }
}

pub fn open_external(value: &str) -> bool {
    if value.is_empty() {
        return false;
    }
    #[cfg(windows)]
    {
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use windows::core::{PCWSTR, w};

        let target = wide(value);
        let instance = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                PCWSTR(target.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        instance.0 as isize > 32
    }
    #[cfg(not(windows))]
    {
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        match std::process::Command::new(opener).arg(value).spawn() {
            Ok(mut child) => std::thread::Builder::new()
                .spawn(move || {
                    let _ = child.wait();
                })
                .is_ok(),
            Err(_) => false,
        }
    }
}

#[cfg(windows)]
fn registry_key() -> Vec<u16> {
    match std::env::var(REGISTRY_KEY_OVERRIDE) {
        Ok(key) if !key.is_empty() => wide(&key),
        _ => wide(REGISTRY_KEY),
    }
}

#[cfg(windows)]
pub fn read_registry_settings() -> String {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
        RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    let subkey = registry_key();
    let name = wide(REGISTRY_VALUE);
    let unit = std::mem::size_of::<u16>() as u32;
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            None,
            KEY_QUERY_VALUE,
            &mut key,
        ) != ERROR_SUCCESS
        {
            return String::new();
        }
        let mut kind = REG_VALUE_TYPE::default();
        let mut size = 0u32;
        let result = RegQueryValueExW(
            key,
            PCWSTR(name.as_ptr()),
            None,
            Some(&mut kind),
            None,
            Some(&mut size),
        );
        if result != ERROR_SUCCESS
            || kind != REG_SZ
            || size < unit
            || size > MAX_REGISTRY_BYTES
            || !size.is_multiple_of(unit)
        {
            let _ = RegCloseKey(key);
            return String::new();
        }
        let mut value = vec![0u16; (size / unit) as usize + 1];
        let result = RegQueryValueExW(
            key,
            PCWSTR(name.as_ptr()),
            None,
            Some(&mut kind),
            Some(value.as_mut_ptr().cast()),
            Some(&mut size),
        );
        let _ = RegCloseKey(key);
        if result != ERROR_SUCCESS || kind != REG_SZ {
            return String::new();
        }
        let length = value.iter().position(|unit| *unit == 0).unwrap_or(value.len());
        String::from_utf16(&value[..length]).unwrap_or_default()
    }
}

#[cfg(windows)]
pub fn write_registry_settings(settings: &str) -> bool {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
        RegCreateKeyExW, RegSetValueExW,
    };
    use windows::core::PCWSTR;

    let value = wide(settings);
    if value.len() <= 1 || value.len() > MAX_REGISTRY_UNITS {
        return false;
    }
    let bytes: Vec<u8> = value.iter().flat_map(|unit| unit.to_le_bytes()).collect();
    let subkey = registry_key();
    let name = wide(REGISTRY_VALUE);
    unsafe {
        let mut key = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        ) != ERROR_SUCCESS
        {
            return false;
        }
        let result = RegSetValueExW(key, PCWSTR(name.as_ptr()), None, REG_SZ, Some(&bytes));
        let _ = RegCloseKey(key);
        result == ERROR_SUCCESS
    }
}
