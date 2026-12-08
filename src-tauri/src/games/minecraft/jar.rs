//! What a mod's jar or a pack's zip says about itself.

use super::game::Loader;
use serde_json::Value;
use std::io::{Cursor, Read, Seek};
use zip::ZipArchive;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Info {
    /// The mod's id; empty for a pack or a jar Strata cannot read.
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub authors: Vec<String>,
    pub website: Option<String>,
    /// The loader it is made for; None for a pack or a jar Strata cannot read.
    pub loader: Option<Loader>,
    /// Mod ids it needs, other than Minecraft, Java and the loader.
    pub depends: Vec<String>,
    /// Other mod ids it counts as, including those of the jars it carries.
    pub provides: Vec<String>,
}

/// Ids that name the game, Java or a loader rather than a mod.
const PLATFORM: [&str; 7] = ["minecraft", "java", "fabricloader", "fabric-loader", "quilt_loader", "neoforge", "forge"];

fn entry<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str) -> Option<String> {
    let mut f = zip.by_name(name).ok()?;
    let mut s = String::new();
    f.read_to_string(&mut s).ok()?;
    Some(s)
}

fn entry_bytes<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str) -> Option<Vec<u8>> {
    let mut f = zip.by_name(name).ok()?;
    let mut b = Vec::new();
    f.read_to_end(&mut b).ok()?;
    Some(b)
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

/// A person as Fabric writes one: a name, or an object with a name.
fn person(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string).or_else(|| v.get("name").and_then(Value::as_str).map(str::to_string))
}

/// Minecraft text: a string, a component with `text` and `extra`, or a list of them. Formatting
/// codes (`§a`) are dropped.
pub fn plain_text(v: &Value) -> String {
    fn walk(v: &Value, out: &mut String) {
        match v {
            Value::String(s) => out.push_str(s),
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            Value::Object(o) => {
                if let Some(t) = o.get("text") {
                    walk(t, out);
                }
                if let Some(e) = o.get("extra") {
                    walk(e, out);
                }
            }
            _ => {}
        }
    }
    let mut raw = String::new();
    walk(v, &mut raw);
    let mut out = String::new();
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            chars.next();
        } else {
            out.push(c);
        }
    }
    out.trim().to_string()
}

fn ids(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(str::to_string).or_else(|| x.get("id").and_then(Value::as_str).map(str::to_string))).collect(),
        Some(Value::Object(o)) => o.keys().cloned().collect(),
        _ => Vec::new(),
    }
}

fn not_platform(ids: Vec<String>) -> Vec<String> {
    ids.into_iter().filter(|i| !PLATFORM.contains(&i.as_str())).collect()
}

/// The ids of the Fabric or Quilt jars a jar carries inside it.
fn nested<R: Read + Seek>(zip: &mut ZipArchive<R>, paths: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for p in paths {
        let Some(bytes) = entry_bytes(zip, p) else { continue };
        let Ok(mut inner) = ZipArchive::new(Cursor::new(bytes)) else { continue };
        if let Some(i) = fabric(&mut inner).or_else(|| quilt(&mut inner)) {
            out.push(i.id);
            out.extend(i.provides);
        }
    }
    out
}

fn fabric<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Option<Info> {
    let v: Value = serde_json::from_str(&entry(zip, "fabric.mod.json")?).ok()?;
    let jars: Vec<String> = v.get("jars").and_then(Value::as_array).map(|a| a.iter().filter_map(|j| j.get("file").and_then(Value::as_str).map(str::to_string)).collect()).unwrap_or_default();
    let mut provides = ids(v.get("provides"));
    provides.extend(nested(zip, &jars));
    let id = text(&v["id"]);
    Some(Info {
        name: Some(text(&v["name"])).filter(|n| !n.is_empty()).unwrap_or_else(|| id.clone()),
        id,
        version: text(&v["version"]),
        description: text(&v["description"]),
        authors: v.get("authors").and_then(Value::as_array).map(|a| a.iter().filter_map(person).collect()).unwrap_or_default(),
        website: v.pointer("/contact/homepage").or_else(|| v.pointer("/contact/sources")).and_then(Value::as_str).map(str::to_string),
        loader: Some(Loader::Fabric),
        depends: not_platform(ids(v.get("depends"))),
        provides,
    })
}

fn quilt<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Option<Info> {
    let v: Value = serde_json::from_str(&entry(zip, "quilt.mod.json")?).ok()?;
    let q = v.get("quilt_loader")?;
    let jars: Vec<String> = q.get("jars").and_then(Value::as_array).map(|a| a.iter().filter_map(|j| j.as_str().map(str::to_string)).collect()).unwrap_or_default();
    let required: Vec<String> = q
        .get("depends")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter(|d| !d.get("optional").and_then(Value::as_bool).unwrap_or(false)).filter_map(|d| d.as_str().or_else(|| d.get("id").and_then(Value::as_str)).map(str::to_string)).collect())
        .unwrap_or_default();
    let mut provides = ids(q.get("provides"));
    provides.extend(nested(zip, &jars));
    let id = text(&q["id"]);
    let meta = q.get("metadata").cloned().unwrap_or_default();
    Some(Info {
        name: Some(text(&meta["name"])).filter(|n| !n.is_empty()).unwrap_or_else(|| id.clone()),
        id,
        version: text(&q["version"]),
        description: text(&meta["description"]),
        authors: meta.get("contributors").and_then(Value::as_object).map(|o| o.keys().cloned().collect()).unwrap_or_default(),
        website: meta.pointer("/contact/homepage").or_else(|| meta.pointer("/contact/sources")).and_then(Value::as_str).map(str::to_string),
        loader: Some(Loader::Quilt),
        depends: not_platform(required.into_iter().map(|d| d.split(':').next_back().unwrap_or_default().to_string()).collect()),
        provides,
    })
}

/// The (Neo)Forge mods a jar carries in `META-INF/jarjar`.
fn jarjar<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Vec<Info> {
    let Some(v) = entry(zip, "META-INF/jarjar/metadata.json").and_then(|s| serde_json::from_str::<Value>(&s).ok()) else { return Vec::new() };
    let paths: Vec<String> = v["jars"].as_array().map(|a| a.iter().filter_map(|j| j["path"].as_str().map(str::to_string)).collect()).unwrap_or_default();
    paths.iter().filter_map(|p| forge(&mut ZipArchive::new(Cursor::new(entry_bytes(zip, p)?)).ok()?)).collect()
}

fn ids_of(mods: Vec<Info>) -> Vec<String> {
    mods.into_iter().flat_map(|m| std::iter::once(m.id).chain(m.provides)).collect()
}

/// The first `[[mods]]` table and the required dependencies of a `mods.toml`, read line by line:
/// the files keep to a few plain keys.
fn forge<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Option<Info> {
    let mut carried = jarjar(zip);
    let (text, loader) = match entry(zip, "META-INF/neoforge.mods.toml").map(|t| (t, Loader::NeoForge)).or_else(|| entry(zip, "META-INF/mods.toml").map(|t| (t, Loader::Forge))) {
        Some(found) => found,
        // A jar with no mod of its own that carries one, such as MezzConfig's NeoForge jar, loads as
        // that mod.
        None if !carried.is_empty() => {
            let mut first = carried.remove(0);
            first.provides.extend(ids_of(carried));
            return Some(first);
        }
        None => return None,
    };
    let mut info = Info { loader: Some(loader), provides: ids_of(carried), ..Default::default() };
    let (mut table, mut mods_seen) = (String::new(), 0);
    let (mut dep, mut dep_required) = (None::<String>, false);
    let finish_dep = |dep: &mut Option<String>, required: bool, info: &mut Info| {
        if let Some(d) = dep.take() {
            if required && !PLATFORM.contains(&d.as_str()) {
                info.depends.push(d);
            }
        }
    };
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let l = line.trim();
        if l.starts_with('#') {
            continue;
        }
        if l.starts_with('[') {
            finish_dep(&mut dep, dep_required, &mut info);
            table = l.split('#').next().unwrap_or_default().trim().trim_matches(['[', ']']).trim().to_string();
            if table == "mods" {
                mods_seen += 1;
            }
            dep_required = false;
            continue;
        }
        let Some((k, v)) = l.split_once('=') else { continue };
        let k = k.trim();
        let mut v = v.trim().to_string();
        if v.starts_with("'''") || v.starts_with("\"\"\"") {
            let q = &v[..3].to_string();
            let mut body = v[3..].to_string();
            while !body.contains(q.as_str()) {
                let Some(next) = lines.next() else { break };
                body.push('\n');
                body.push_str(next);
            }
            v = body.split(q.as_str()).next().unwrap_or_default().to_string();
        } else {
            v = v.split(" #").next().unwrap_or_default().trim().trim_matches(['"', '\'']).to_string();
        }
        if table == "mods" && mods_seen == 1 {
            match k {
                "modId" => info.id = v,
                "displayName" => info.name = v,
                "version" => info.version = v,
                "description" => info.description = v.trim().to_string(),
                "authors" => info.authors = v.split(',').map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect(),
                "displayURL" => info.website = Some(v),
                _ => {}
            }
        } else if table.starts_with("dependencies.") {
            match k {
                "modId" => dep = Some(v),
                "mandatory" => dep_required = v == "true",
                "type" => dep_required = v == "required",
                _ => {}
            }
        }
    }
    finish_dep(&mut dep, dep_required, &mut info);
    if info.version.contains("${") {
        info.version = entry(zip, "META-INF/MANIFEST.MF")
            .and_then(|m| m.lines().find_map(|l| l.strip_prefix("Implementation-Version:").map(|v| v.trim().to_string())))
            .unwrap_or_default();
    }
    if info.name.is_empty() {
        info.name = info.id.clone();
    }
    (!info.id.is_empty()).then_some(info)
}

/// A mod jar's own description of itself; an empty `Info` when it has none Strata reads.
pub fn read_jar(bytes: impl Read + Seek) -> Info {
    let Ok(mut zip) = ZipArchive::new(bytes) else { return Info::default() };
    fabric(&mut zip).or_else(|| quilt(&mut zip)).or_else(|| forge(&mut zip)).unwrap_or_default()
}

/// A resource pack's description, from its `pack.mcmeta`.
pub fn read_pack(bytes: impl Read + Seek) -> Info {
    let Ok(mut zip) = ZipArchive::new(bytes) else { return Info::default() };
    let v: Option<Value> = entry(&mut zip, "pack.mcmeta").and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok());
    Info { description: v.map(|v| plain_text(&v["pack"]["description"])).unwrap_or_default(), ..Default::default() }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    pub fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, body) in files {
            w.start_file(*name, SimpleFileOptions::default()).unwrap();
            w.write_all(body).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn reads_fabric_with_its_nested_jars() {
        let inner = zip_of(&[("fabric.mod.json", br#"{"id":"fabric-api-base","version":"0.4"}"#)]);
        let jar = zip_of(&[
            (
                "fabric.mod.json",
                br#"{"id":"fabric-api","name":"Fabric API","version":"0.119.4","authors":["FabricMC",{"name":"modmuss"}],
                   "depends":{"fabricloader":">=0.16","minecraft":"~1.21.4","cloth-config":"*"},"jars":[{"file":"META-INF/jars/base.jar"}]}"#,
            ),
            ("META-INF/jars/base.jar", &inner),
        ]);
        let i = read_jar(Cursor::new(jar));
        assert_eq!((i.id.as_str(), i.name.as_str(), i.loader), ("fabric-api", "Fabric API", Some(Loader::Fabric)));
        assert_eq!(i.authors, ["FabricMC", "modmuss"]);
        assert_eq!(i.depends, ["cloth-config"]);
        assert_eq!(i.provides, ["fabric-api-base"]);
    }

    #[test]
    fn reads_quilt_and_neoforge() {
        let q = zip_of(&[("quilt.mod.json", br#"{"quilt_loader":{"id":"qsl","version":"1.0","metadata":{"name":"QSL","contributors":{"Ennui":"Owner"}},"depends":["quilt_loader",{"id":"minecraft"},{"id":"extra","optional":true},"needed"]}}"#)]);
        let i = read_jar(Cursor::new(q));
        assert_eq!((i.name.as_str(), i.loader, i.depends.clone()), ("QSL", Some(Loader::Quilt), vec!["needed".to_string()]));

        let toml = br#"modLoader="javafml"
[[mods]] #mandatory
# The modid of the mod
modId="jei" # the id
version="${file.jarVersion}"
displayName="Just Enough Items"
description='''
Shows items
'''
[[dependencies.jei]]
modId="neoforge"
type="required"
[[dependencies.jei]]
modId="architectury"
type="required"
[[dependencies.jei]]
modId="optional_one"
type="optional"
"#;
        let n = zip_of(&[("META-INF/neoforge.mods.toml", toml), ("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\r\nImplementation-Version: 19.21\r\n")]);
        let i = read_jar(Cursor::new(n));
        assert_eq!((i.id.as_str(), i.name.as_str(), i.version.as_str(), i.description.as_str()), ("jei", "Just Enough Items", "19.21", "Shows items"));
        assert_eq!((i.loader, i.depends.clone()), (Some(Loader::NeoForge), vec!["architectury".to_string()]));
    }

    #[test]
    fn reads_the_mods_a_forge_jar_carries() {
        let toml = |id: &str| format!("[[mods]]
modId=\"{id}\"
version=\"0.7.1\"
displayName=\"{id} mod\"
").into_bytes();
        let meta = br#"{"jars":[{"path":"META-INF/jarjar/inner.jar"},{"path":"META-INF/jarjar/lib.jar"}]}"#;
        let inner = zip_of(&[("META-INF/neoforge.mods.toml", &toml("mezz_config"))]);
        let lib = zip_of(&[("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0
")]);
        let wrapper = zip_of(&[("META-INF/jarjar/metadata.json", meta), ("META-INF/jarjar/inner.jar", &inner), ("META-INF/jarjar/lib.jar", &lib)]);
        let i = read_jar(Cursor::new(wrapper.clone()));
        assert_eq!((i.id.as_str(), i.name.as_str(), i.loader), ("mezz_config", "mezz_config mod", Some(Loader::NeoForge)));

        let outer = zip_of(&[("META-INF/mods.toml", &toml("jei")), ("META-INF/jarjar/metadata.json", br#"{"jars":[{"path":"META-INF/jarjar/w.jar"}]}"#), ("META-INF/jarjar/w.jar", &wrapper)]);
        let i = read_jar(Cursor::new(outer));
        assert_eq!((i.id.as_str(), i.loader, i.provides.clone()), ("jei", Some(Loader::Forge), vec!["mezz_config".to_string()]));
    }

    #[test]
    fn reads_pack_descriptions_without_formatting() {
        let p = zip_of(&[("pack.mcmeta", r#"{"pack":{"pack_format":46,"description":[{"text":"§6Faithful "},{"text":"32x","extra":[" pack"]}]}}"#.as_bytes())]);
        assert_eq!(read_pack(Cursor::new(p)).description, "Faithful 32x pack");
        assert_eq!(read_jar(Cursor::new(b"not a zip".to_vec())), Info::default());
    }
}
