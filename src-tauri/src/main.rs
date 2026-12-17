// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = strata_core::helper_main(&args) {
        std::process::exit(code);
    }
    strata_lib::run()
}
