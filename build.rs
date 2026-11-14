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
}
