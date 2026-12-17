pub mod archive;
pub mod common;
pub mod context;
pub mod files;
pub mod formats;
pub mod games;
pub mod modpack;
pub mod net;
pub mod secrets;
pub mod settings;
pub mod sources;
pub mod steam;
pub mod util;

/// Runs the helper process the core starts from its own program, if `args` asks for one, and
/// gives its exit code. Every program built on the core must call this first: the core restarts
/// `current_exe()` with `--steam-worker` to talk to Steam in a short-lived process, and with
/// `--send-ctrl-c <pid>` to stop a dedicated server the way Ctrl+C would.
pub fn helper_main(args: &[String]) -> Option<i32> {
    match args.get(1).map(String::as_str) {
        Some("--steam-worker") => Some(steam::client::worker_main(&args[2..])),
        Some("--send-ctrl-c") => Some(common::process::send_ctrl_c(args.get(2).and_then(|p| p.parse().ok()).unwrap_or(0))),
        _ => None,
    }
}
