//! strata-cli against the real mod sites, on a data folder of its own. They download mods, so they
//! only run when asked: `cargo test -p strata-cli --test live -- --ignored`.

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn cli(data: &Path, args: &[&str]) -> (i32, Value, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_strata-cli"))
        .arg("--data-dir")
        .arg(data)
        .arg("--json")
        .args(args)
        .env_remove("STRATA_GAME")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    (out.status.code().unwrap_or(-1), serde_json::from_str(&stdout).unwrap_or(Value::Null), String::from_utf8_lossy(&out.stderr).into())
}

fn ok(data: &Path, args: &[&str]) -> Value {
    let (code, v, err) = cli(data, args);
    assert_eq!(code, 0, "{args:?} failed: {err}");
    v
}

fn root(name: &str) -> PathBuf {
    let r = std::env::temp_dir().join(format!("strata-cli-live-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&r);
    fs::create_dir_all(&r).unwrap();
    r
}

fn with<'a>(game: &'a str, args: &[&'a str]) -> Vec<&'a str> {
    [&["-g", game], args].concat()
}

fn keys(list: &Value) -> Vec<String> {
    list["mods"].as_array().unwrap().iter().map(|m| m["fetch"]["id"].as_str().unwrap_or_default().to_string()).collect()
}

#[test]
#[ignore]
fn valheim() {
    let r = root("valheim");
    let d = r.join("data");

    let found = ok(&d, &with("valheim", &["search", "jotunn", "-n", "5", "--source", "thunderstore"]));
    assert!(found[0]["mods"].as_array().unwrap().iter().any(|m| m["fetch"]["id"] == "ValheimModding-Jotunn"));
    assert_eq!(ok(&d, &with("valheim", &["info", "https://thunderstore.io/c/valheim/p/ValheimModding/Jotunn/"]))["name"], "Jotunn");

    ok(&d, &with("valheim", &["profile", "create", "Live", "--use"]));
    let (code, _, err) = cli(&d, &with("valheim", &["install", "RandyKnapp-EpicLoot"]));
    assert_eq!(code, 3, "more than one mod asks first: {err}");
    let done = ok(&d, &with("valheim", &["-y", "install", "RandyKnapp-EpicLoot", "ValheimModding-Jotunn@2.20.0"]));
    assert!(done["errors"].as_array().unwrap().is_empty(), "{done}");
    let have = keys(&ok(&d, &with("valheim", &["list"])));
    for id in ["RandyKnapp-EpicLoot", "ValheimModding-Jotunn", "ValheimModding-JsonDotNET"] {
        assert!(have.iter().any(|k| k == id), "{id} missing from {have:?}");
    }
    let updates = ok(&d, &with("valheim", &["update", "--dry-run"]));
    assert!(updates["plan"]["items"].as_array().unwrap().iter().any(|i| i["fullName"] == "ValheimModding-Jotunn"), "{updates}");

    ok(&d, &with("valheim", &["disable", "EpicLoot"]));
    let list = ok(&d, &with("valheim", &["list", "--on"]));
    assert!(!keys(&list).iter().any(|k| k == "RandyKnapp-EpicLoot"));
    ok(&d, &with("valheim", &["enable", "thunderstore:RandyKnapp-EpicLoot"]));
    ok(&d, &with("valheim", &["-y", "remove", "EpicLoot"]));

    let file = r.join("live.r2z");
    ok(&d, &with("valheim", &["profile", "export", "--out", file.to_str().unwrap()]));
    let imported = ok(&d, &with("valheim", &["profile", "import", file.to_str().unwrap(), "--name", "Imported"]));
    assert_eq!(imported["name"], "Imported");
    ok(&d, &with("valheim", &["-y", "profile", "delete", "Imported"]));

    let files = r.join("files");
    ok(&d, &with("valheim", &["download", "ValheimModding-Jotunn@2.20.0", "--to", files.to_str().unwrap()]));
    assert!(files.join("ValheimModding-Jotunn-2.20.0.zip").is_file());
    let _ = fs::remove_dir_all(r);
}

#[test]
#[ignore]
fn minecraft() {
    let r = root("minecraft");
    let d = r.join("data");
    fs::create_dir_all(d.join("minecraft")).unwrap();
    fs::create_dir_all(r.join("dotminecraft")).unwrap();
    let settings = serde_json::json!({ "minecraftDir": r.join("dotminecraft"), "launcherPath": r.join("launcher.exe") });
    fs::write(d.join("minecraft/settings.json"), settings.to_string()).unwrap();

    ok(&d, &with("minecraft", &["profile", "create", "Live", "--use", "--set", "setup.version=1.21.1", "--set", "setup.loader=fabric"]));
    let done = ok(&d, &with("minecraft", &["-y", "install", "https://modrinth.com/mod/sodium", "modrinth:lithium"]));
    assert!(done["errors"].as_array().unwrap().is_empty(), "{done}");
    let names: Vec<String> = ok(&d, &with("minecraft", &["list"]))["mods"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap().to_string()).collect();
    assert!(names.iter().any(|n| n == "Sodium") && names.iter().any(|n| n == "Lithium"), "{names:?}");
    ok(&d, &with("minecraft", &["-y", "remove", "lithium"]));
    ok(&d, &with("minecraft", &["profile", "create", "Other"]));
    ok(&d, &with("minecraft", &["profile", "use", "Other"]));
    ok(&d, &with("minecraft", &["-y", "profile", "delete", "Live"]));
    let _ = fs::remove_dir_all(r);
}
