//! The definitions in `tests/fixtures/modpack-definitions.json`, a file Strata Mod Host keeps an
//! identical copy of and runs through its own checks.

use super::{conan::Conan, grounded2, hades2, minecraft::Minecraft, rimworld::RimWorld, skyrim, valheim, vrising};
use crate::modpack::code::Shared;
use crate::modpack::engine::check_for;
use crate::modpack::{check, Definition, PackMod};
use crate::sources::check_url;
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
    check_as(community, &d)?;
    // Codes for every game: the same mods come back, and the game still takes them.
    let shared = Shared { definition: Definition { config: vec![], ..d.clone() }, ..Default::default() };
    let keys = |d: &Definition| d.mods.iter().map(PackMod::key).collect::<Vec<_>>();
    // A code comes from anyone, so its sources must have addresses a user could add.
    if d.sources.iter().all(|s| check_url(&s.listing_url).is_ok() && check_url(&s.api_base).is_ok()) {
        let back = Shared::from_code(&shared.to_code()?)?.definition;
        check_as(community, &back)?;
        assert_eq!(keys(&back), keys(&d));
    }
    Ok(keys(&d))
}

fn check_as(community: &str, d: &Definition) -> Result<(), String> {
    match community {
        "valheim" => check_for(&valheim::game(), d),
        "v-rising" => check_for(&vrising::game(), d),
        "hades-ii" => check_for(&hades2::game(), d),
        "skyrim" => check_for(&skyrim::PACKS_LE, d),
        "skyrim-special-edition" => check_for(&skyrim::PACKS_SE, d),
        "grounded-2" => check_for(&grounded2::PACKS, d),
        "conan-exiles" => check_for(&Conan, d),
        "rimworld" => check_for(&RimWorld, d),
        "minecraft" => check_for(&Minecraft, d),
        other => check(d, other, |_| true),
    }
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
