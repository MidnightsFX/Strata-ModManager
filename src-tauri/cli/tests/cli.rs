use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Run {
    code: i32,
    stdout: String,
    stderr: String,
}

impl Run {
    fn json(&self) -> Value {
        serde_json::from_str(&self.stdout).unwrap_or_else(|e| panic!("not JSON ({e}): {}", self.stdout))
    }
}

fn cli(data: &Path, args: &[&str]) -> Run {
    cli_with(data, args, "")
}

fn cli_with(data: &Path, args: &[&str], stdin: &str) -> Run {
    let mut child = Command::new(env!("CARGO_BIN_EXE_strata-cli"))
        .arg("--data-dir")
        .arg(data)
        .args(args)
        .env_remove("STRATA_GAME")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // A command that reads no stdin may have closed it.
    let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
    let out = child.wait_with_output().unwrap();
    Run { code: out.status.code().unwrap_or(-1), stdout: String::from_utf8_lossy(&out.stdout).into(), stderr: String::from_utf8_lossy(&out.stderr).into() }
}

/// A data folder where Conan's game folder is an empty one beside it, so nothing reaches a real
/// install.
fn data(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("strata-cli-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let game = root.join("conan-game");
    fs::create_dir_all(&game).unwrap();
    fs::create_dir_all(root.join("data/conan")).unwrap();
    let settings = serde_json::json!({ "gameDir": game.display().to_string() });
    fs::write(root.join("data/conan/settings.json"), settings.to_string()).unwrap();
    root
}

#[test]
fn wrong_arguments_exit_with_2() {
    let root = data("usage");
    let d = root.join("data");
    let r = cli(&d, &["-g", "nope", "list"]);
    assert_eq!(r.code, 2, "{}", r.stderr);
    assert!(r.stderr.contains("does not know the game nope"), "{}", r.stderr);
    assert_eq!(cli(&d, &["install"]).code, 2);
    assert_eq!(cli(&d, &["-g", "conan", "source", "disable", "modrinth"]).code, 2);
    let r = cli(&d, &["-g", "valheim", "sort"]);
    assert_eq!(r.code, 2, "Valheim has no load order: {}", r.stderr);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn games_lists_them_all() {
    let root = data("games");
    let r = cli(&root.join("data"), &["--json", "games"]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    let ids: Vec<String> = r.json().as_array().unwrap().iter().map(|g| g["id"].as_str().unwrap().to_string()).collect();
    for id in ["valheim", "vrising", "hades2", "grounded2", "minecraft", "skyrimse", "skyrim", "rimworld", "conan"] {
        assert!(ids.iter().any(|i| i == id), "{id} missing from {ids:?}");
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn profiles_round_trip() {
    let root = data("profiles");
    let d = root.join("data");
    let c = |args: &[&str]| cli(&d, &[&["-g", "conan"], args].concat());

    let r = c(&["list"]);
    assert_eq!(r.code, 1, "a game without profiles has nothing to list: {}", r.stderr);
    assert!(r.stderr.contains("profile create"), "{}", r.stderr);

    let r = c(&["--json", "profile", "create", "One", "--use"]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert_eq!(r.json()["id"], "one");
    assert!(d.join("conan/changed").is_file(), "an open window is told");
    assert_eq!(c(&["profile", "create", "Two"]).code, 0);

    let list = c(&["--json", "profile", "list"]).json();
    assert_eq!(list["active"], "one");
    assert_eq!(list["profiles"].as_array().unwrap().len(), 2);

    let r = c(&["profile", "delete", "One", "--yes"]);
    assert_eq!(r.code, 1, "the profile in use stays: {}", r.stderr);
    let r = c(&["profile", "delete", "two"]);
    assert_eq!(r.code, 3, "nobody to ask: {}", r.stderr);
    assert!(r.stderr.contains("--yes"), "{}", r.stderr);
    assert_eq!(c(&["profile", "delete", "two", "--yes"]).code, 0);
    assert_eq!(c(&["profile", "rename", "One", "Main"]).code, 0);
    assert_eq!(c(&["-p", "main", "--json", "profile", "show"]).json()["profile"]["name"], "Main");

    let r = c(&["--json", "list"]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(r.json()["mods"].as_array().unwrap().iter().all(|m| m["enabled"] == false), "a new profile has no mod on");
    let r = c(&["--json", "sort"]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert_eq!(r.json()["saved"], false, "nothing to move in an empty list");
    let r = c(&["remove", "nothing"]);
    assert_eq!(r.code, 1, "{}", r.stderr);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_shared_profile_comes_back() {
    let root = data("share");
    let d = root.join("data");
    let c = |args: &[&str]| cli(&d, &[&["-g", "conan"], args].concat());
    assert_eq!(c(&["profile", "create", "Our server", "--use"]).code, 0);

    let r = c(&["profile", "share"]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    let code = r.stdout.trim().to_string();
    assert!(code.starts_with("STRATA1-"), "{code}");
    assert_eq!(c(&["--json", "profile", "share", "--settings", "none"]).json()["code"], code.as_str(), "it has no settings");
    let file = root.join("Our server.strata").display().to_string();
    let r = c(&["profile", "share", "--out", &file]);
    assert_eq!((r.code, r.stdout.as_str()), (0, ""), "{}", r.stderr);

    let r = c(&["--json", "profile", "import", &code]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert_eq!(r.json()["name"], "Our server 2", "the code's name, which a profile has already");
    let r = c(&["--json", "profile", "import", &file, "--name", "From the file"]);
    assert_eq!(r.json()["name"], "From the file", "{}", r.stderr);
    let r = cli_with(&d, &["-g", "conan", "--json", "profile", "import", "-", "--name", "Piped"], &format!("Join us: {code}\n"));
    assert_eq!(r.json()["name"], "Piped", "{}", r.stderr);

    let r = cli(&d, &["-g", "minecraft", "profile", "import", &code]);
    assert_eq!(r.code, 1, "{}", r.stderr);
    assert!(r.stderr.contains("is for Conan Exiles"), "{}", r.stderr);
    assert_eq!(c(&["profile", "import", "nonsense"]).code, 2);
    let r = c(&["profile", "import", &code[..code.len() - 6]]);
    assert!(r.code == 1 && r.stderr.contains("incomplete"), "{}", r.stderr);
    assert_eq!(c(&["--json", "profile", "list"]).json()["profiles"].as_array().unwrap().len(), 4, "nothing is left of the ones that failed");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn sources_turn_off_and_on() {
    let root = data("sources");
    let d = root.join("data");
    assert_eq!(cli(&d, &["-g", "conan", "source", "disable", "workshop"]).code, 0);
    let list = cli(&d, &["-g", "conan", "--json", "source", "list"]).json();
    assert_eq!(list[0]["on"], false);
    let r = cli(&d, &["-g", "conan", "search", "x"]);
    assert_eq!(r.code, 1, "{}", r.stderr);
    assert!(r.stderr.contains("turned off"), "{}", r.stderr);
    assert_eq!(cli(&d, &["-g", "conan", "source", "enable", "workshop"]).code, 0);
    assert_eq!(cli(&d, &["-g", "conan", "--json", "source", "list"]).json()[0]["on"], true);
    let _ = fs::remove_dir_all(root);
}
