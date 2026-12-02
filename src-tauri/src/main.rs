// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // The app starts itself with this flag to talk to Steam in a short-lived process.
    if args.get(1).map(String::as_str) == Some("--steam-worker") {
        std::process::exit(smm_lib::steam_worker(&args[2..]));
    }
    // And with this one to stop a dedicated server the way Ctrl+C would.
    if args.get(1).map(String::as_str) == Some("--send-ctrl-c") {
        std::process::exit(smm_lib::send_ctrl_c(args.get(2).and_then(|p| p.parse().ok()).unwrap_or(0)));
    }
    smm_lib::run()
}
