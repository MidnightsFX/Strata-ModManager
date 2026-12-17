use std::path::PathBuf;

fn main() {
    let target = std::env::var("TARGET").unwrap_or_default();
    if target.contains("windows-msvc") {
        // Like the app (see its build.rs): only the `--steam-worker` process needs steam_api64.dll.
        println!("cargo:rustc-link-arg=/DELAYLOAD:steam_api64.dll");
        println!("cargo:rustc-link-arg=/IGNORE:4199");
        println!("cargo:rustc-link-lib=delayimp");

        let dll = PathBuf::from("..").join("redist").join("steam_api64.dll");
        println!("cargo:rerun-if-changed={}", dll.display());
        if let Some(profile_dir) = std::env::var_os("OUT_DIR").map(PathBuf::from).and_then(|p| p.ancestors().nth(3).map(PathBuf::from)) {
            let _ = std::fs::copy(&dll, profile_dir.join("steam_api64.dll"));
        }
    }
}
