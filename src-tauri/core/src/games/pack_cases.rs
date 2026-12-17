//! The definitions in `tests/fixtures/modpack-definitions.json`, a file Strata Mod Host keeps an
//! identical copy of and runs through its own checks.

use super::{conan::Conan, minecraft::Minecraft, rimworld::RimWorld, valheim::Valheim};
use crate::modpack::engine::check_for;
use crate::modpack::{check, Definition, PackMod};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct Cases {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    community: String,
    definition: Value,
    /// Whether the server takes it.
    valid: bool,
    /// Whether Strata reads it, where that differs: Strata leaves to the server the rules that
    /// keep nothing it applies safe, and a game may refuse settings files the server takes.
    strata_reads: Option<bool>,
    keys: Option<Vec<String>>,
}

fn read(community: &str, definition: Value) -> Result<Vec<String>, String> {
    let d: Definition = serde_json::from_value(definition).map_err(|e| e.to_string())?;
    match community {
        "valheim" => check_for(&Valheim, &d),
        "conan-exiles" => check_for(&Conan, &d),
        "rimworld" => check_for(&RimWorld, &d),
        "minecraft" => check_for(&Minecraft, &d),
        other => check(&d, other, |_| true),
    }?;
    Ok(d.mods.iter().map(PackMod::key).collect())
}

#[test]
fn shared_definition_cases() {
    let file: Cases = serde_json::from_str(include_str!("../../tests/fixtures/modpack-definitions.json")).unwrap();
    for c in file.cases {
        match read(&c.community, c.definition) {
            Ok(keys) => {
                assert!(c.strata_reads.unwrap_or(c.valid), "{}: read", c.name);
                if c.valid {
                    assert_eq!(Some(keys), c.keys, "{}", c.name);
                }
            }
            Err(e) => assert!(!c.strata_reads.unwrap_or(c.valid), "{}: {e}", c.name),
        }
    }
}
