use std::env;

fn main() {
    println!("cargo:rerun-if-env-changed=APP_VERSION");
    println!("cargo:rerun-if-env-changed=APP_RELEASE_CHANNEL");
    let raw = env::var("APP_VERSION").unwrap_or_else(|_| "0.0".to_string());
    let version = raw.strip_prefix('v').unwrap_or(&raw).to_string();
    let parts: Vec<&str> = version.split('.').collect();
    let valid = (2..=4).contains(&parts.len())
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()));
    if !valid {
        panic!("APP_VERSION must include major and minor components, e.g. v1.13");
    }
    let channel = env::var("APP_RELEASE_CHANNEL").unwrap_or_else(|_| "stable".to_string());
    if channel != "stable" && channel != "alpha" {
        panic!("APP_RELEASE_CHANNEL must be stable or alpha");
    }
    println!("cargo:rustc-env=DOTA_APP_VERSION={version}");
    println!("cargo:rustc-env=DOTA_RELEASE_CHANNEL={channel}");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_windows_resources(&version, &parts);
    }
}

fn embed_windows_resources(version: &str, parts: &[&str]) {
    let icon = "resources/icons/Icon.ico";
    let manifest = "resources/windows/app.manifest";
    println!("cargo:rerun-if-changed={icon}");
    println!("cargo:rerun-if-changed={manifest}");
    let component = |index: usize| -> u64 {
        u64::from(
            parts[index]
                .parse::<u16>()
                .expect("APP_VERSION components must fit in 16 bits"),
        )
    };
    let numeric = component(0) << 48 | component(1) << 32;
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon(icon)
        .set_manifest_file(manifest)
        .set_language(0x0409)
        .set_version_info(winresource::VersionInfo::FILEVERSION, numeric)
        .set_version_info(winresource::VersionInfo::PRODUCTVERSION, numeric)
        .set("CompanyName", "OutTuna")
        .set(
            "FileDescription",
            "Dota 2 Config Manager -- переносит конфиги Dota 2 между Steam-аккаунтами",
        )
        .set("FileVersion", version)
        .set("InternalName", "DotaManager")
        .set("OriginalFilename", "DotaManager-Rust.exe")
        .set("ProductName", "Dota 2 Config Manager")
        .set("ProductVersion", version)
        .set("LegalCopyright", "OutTuna");
    resource.compile().expect("Windows resources must compile");
}
