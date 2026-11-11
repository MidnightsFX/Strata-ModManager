use std::path::PathBuf;

fn main() {
    let target = std::env::var("TARGET").unwrap_or_default();
    if target.contains("windows-msvc") {
        // steam_api64.dll is only needed by the Steam worker process (`--steam-worker`).
        // Delay-loading it lets the app start, and show a clear message, even without the DLL.
        println!("cargo:rustc-link-arg=/DELAYLOAD:steam_api64.dll");
        // Test builds never call Steam, so there is nothing to delay-load (LNK4199).
        println!("cargo:rustc-link-arg=/IGNORE:4199");
        println!("cargo:rustc-link-lib=delayimp");

        // Put the DLL next to the built exe so `cargo run` / `tauri dev` find it. Installed
        // builds get it through `bundle.resources` in tauri.conf.json.
        let dll = PathBuf::from("redist").join("steam_api64.dll");
        println!("cargo:rerun-if-changed={}", dll.display());
        if let Some(profile_dir) = std::env::var_os("OUT_DIR").map(PathBuf::from).and_then(|p| p.ancestors().nth(3).map(PathBuf::from)) {
            let _ = std::fs::copy(&dll, profile_dir.join("steam_api64.dll"));
        }
    }
    tauri_build::build()
}
