#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    std::process::exit(dotamanager::ui::run(arguments));
}
