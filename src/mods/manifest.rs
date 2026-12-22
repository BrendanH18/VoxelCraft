//! `mod.json`: what a mod says about itself, checked before anything else of
//! it is read. Unknown keys are ignored, so later versions can add some.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde_json::{Map, Value};

use super::limits;
use super::package::safe_path;

/// `major.minor.patch`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let mut parts = text.split('.').map(|p| {
            let digits = !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
            digits.then(|| p.parse().ok()).flatten()
        });
        let version = Version { major: parts.next()??, minor: parts.next()??, patch: parts.next()?? };
        parts.next().is_none().then_some(version)
    }

    /// Whether this version does for a mod that `requires` `least`: no older,
    /// and of the same major version.
    pub fn satisfies(self, least: Version) -> bool {
        self.major == least.major && self >= least
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// A checked `mod.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: Version,
    pub description: String,
    pub authors: Vec<String>,
    pub license: String,
    pub homepage: String,
    /// The package's path of its server and client code.
    pub server: Option<String>,
    pub client: Option<String>,
    /// The mods it needs, each with the lowest version it accepts.
    pub requires: BTreeMap<String, Version>,
    /// The mods it loads after when they are there.
    pub after: BTreeSet<String>,
    /// The memory limit of each of its instances.
    pub memory_mib: u32,
}

/// Whether `id` names a mod: `[a-z][a-z0-9_]{1,31}`, not one of the game's
/// own namespaces and nothing Windows keeps for its devices, as the mod's
/// data is saved in a file of that name.
pub fn valid_id(id: &str) -> bool {
    (2..=32).contains(&id.len())
        && id.as_bytes()[0].is_ascii_lowercase()
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        && !matches!(id, "minecraft" | "voxelcraft" | "mod" | "con" | "prn" | "aux" | "nul")
        && !["com", "lpt"]
            .iter()
            .any(|port| id.strip_prefix(port).is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit()))
}

fn text(map: &Map<String, Value>, key: &str, most: usize) -> Result<Option<String>, String> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.chars().count() > most => {
            Err(format!("mod.json: \"{key}\" is longer than {most} characters"))
        }
        // Names reach the log and the menus, which are read line by line.
        Some(Value::String(s)) if s.chars().any(|c| c.is_control() && c != '\n') => {
            Err(format!("mod.json: \"{key}\" has control characters"))
        }
        Some(Value::String(s)) => Ok(Some(s.replace('\n', " ").trim().to_owned())),
        Some(_) => Err(format!("mod.json: \"{key}\" must be text")),
    }
}

fn list<'a>(map: &'a Map<String, Value>, key: &str) -> Result<Vec<&'a str>, String> {
    let wrong = || format!("mod.json: \"{key}\" must be a list of text");
    let entries = match map.get(key) {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(entries)) => entries,
        Some(_) => return Err(wrong()),
    };
    if entries.len() > limits::MANIFEST_LIST {
        return Err(format!("mod.json: \"{key}\" has more than {} entries", limits::MANIFEST_LIST));
    }
    entries.iter().map(|e| e.as_str().ok_or_else(wrong)).collect()
}

fn code(map: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    let Some(path) = text(map, key, limits::PATH_BYTES)? else { return Ok(None) };
    safe_path(&path).map_err(|e| format!("mod.json: \"{key}\" {e}"))?;
    if !path.ends_with(".wasm") {
        return Err(format!("mod.json: \"{key}\" must name a .wasm file"));
    }
    Ok(Some(path))
}

impl Manifest {
    pub fn parse(bytes: &[u8]) -> Result<Manifest, String> {
        if bytes.len() > limits::MANIFEST_BYTES {
            return Err(format!("mod.json is larger than {} KiB", limits::MANIFEST_BYTES >> 10));
        }
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
        let value: Value = serde_json::from_slice(bytes).map_err(|e| format!("mod.json isn't valid JSON: {e}"))?;
        let Value::Object(map) = value else { return Err("mod.json must hold an object".into()) };
        // First, as a later API may change what the rest means.
        match map.get("api").and_then(Value::as_i64) {
            Some(api) if api == i64::from(limits::API) => {}
            Some(api) => {
                return Err(format!("it was made for mod API {api}, and this game has API {}", limits::API));
            }
            None => return Err("mod.json: \"api\" must be a whole number".into()),
        }
        let id = text(&map, "id", limits::NAME_CHARS)?.ok_or("mod.json has no \"id\"")?;
        if !valid_id(&id) {
            return Err(format!(
                "mod.json: \"{id}\" can't be a mod's id (2 to 32 lowercase letters, digits and underscores, \
                 starting with a letter)"
            ));
        }
        let version = text(&map, "version", limits::NAME_CHARS)?.ok_or("mod.json has no \"version\"")?;
        let version = Version::parse(&version)
            .ok_or_else(|| format!("mod.json: the version \"{version}\" isn't major.minor.patch, such as 1.2.0"))?;
        let mut authors = Vec::new();
        for author in list(&map, "authors")? {
            if author.chars().count() > limits::NAME_CHARS || author.chars().any(char::is_control) {
                return Err(format!("mod.json: an author is longer than {} characters", limits::NAME_CHARS));
            }
            authors.push(author.to_owned());
        }
        let mut requires = BTreeMap::new();
        match map.get("requires") {
            None | Some(Value::Null) => {}
            Some(Value::Object(entries)) if entries.len() <= limits::MANIFEST_LIST => {
                for (other, least) in entries {
                    let least = least.as_str().and_then(Version::parse);
                    let (true, Some(least)) = (valid_id(other), least) else {
                        return Err("mod.json: \"requires\" must give mod ids and versions such as 1.0.0".into());
                    };
                    requires.insert(other.clone(), least);
                }
            }
            Some(_) => return Err("mod.json: \"requires\" must give mod ids and versions such as 1.0.0".into()),
        }
        let mut after = BTreeSet::new();
        for other in list(&map, "after")? {
            if !valid_id(other) {
                return Err("mod.json: \"after\" must list mod ids".into());
            }
            after.insert(other.to_owned());
        }
        if requires.contains_key(&id) || after.contains(&id) {
            return Err("mod.json: it can't require or load after itself".into());
        }
        let memory_mib = match map.get("memory_mib") {
            None | Some(Value::Null) => limits::MEMORY_MIB,
            Some(v) => match v.as_u64() {
                Some(mib) if (1..=u64::from(limits::MEMORY_MIB_MOST)).contains(&mib) => mib as u32,
                _ => return Err(format!("mod.json: \"memory_mib\" must be 1 to {}", limits::MEMORY_MIB_MOST)),
            },
        };
        let optional = |key, most| text(&map, key, most).map(Option::unwrap_or_default);
        Ok(Manifest {
            name: text(&map, "name", limits::NAME_CHARS)?.filter(|n| !n.is_empty()).unwrap_or_else(|| id.clone()),
            id,
            version,
            description: optional("description", limits::DESCRIPTION_CHARS)?,
            authors,
            license: optional("license", limits::NAME_CHARS)?,
            homepage: optional("homepage", limits::DESCRIPTION_CHARS)?,
            server: code(&map, "server")?,
            client: code(&map, "client")?,
            requires,
            after,
            memory_mib,
        })
    }
}

/// A mod a world has been saved with: an entry of `level.txt`'s `mods`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldMod {
    pub id: String,
    pub name: String,
    pub version: Version,
    /// The world was saved again without it (`"missing": true`), and may
    /// still hold what it made. The rule is in [`world`](super::world).
    pub missing: bool,
    /// The player said not to ask about it again (`"ask": false`).
    pub settled: bool,
}

/// The key in `level.txt`, written only when the world has had mods.
pub const WORLD_KEY: &str = "mods";

/// `level.txt`'s `mods` for these mods. What the world had besides is kept
/// too: [`world::record`](super::world::record) writes both.
pub fn world_record<'a>(mods: impl IntoIterator<Item = &'a Manifest>) -> String {
    Value::Array(mods.into_iter().map(|m| record_entry(&m.id, &m.name, m.version)).collect()).to_string()
}

pub(super) fn record_entry(id: &str, name: &str, version: Version) -> Value {
    serde_json::json!({"id": id, "name": name, "version": version.to_string()})
}

/// Reads `level.txt`'s `mods`. Entries that aren't one, and a second one
/// for the same mod, are skipped. The file may come from anywhere, so names
/// are held to what a manifest allows.
pub fn read_world_record(text: &str) -> Vec<WorldMod> {
    let Ok(Value::Array(entries)) = serde_json::from_str(text) else { return Vec::new() };
    let one = |e: &Value| {
        let id = e["id"].as_str().filter(|id| valid_id(id))?.to_owned();
        let name = e["name"].as_str().unwrap_or_default();
        let name: String = name.chars().filter(|c| !c.is_control()).take(limits::NAME_CHARS).collect();
        Some(WorldMod {
            version: Version::parse(e["version"].as_str()?)?,
            name: if name.trim().is_empty() { id.clone() } else { name },
            id,
            missing: e["missing"] == true,
            settled: e["ask"] == false,
        })
    };
    let mut seen = BTreeSet::new();
    let mods = entries.iter().filter_map(one).filter(|m| seen.insert(m.id.clone()));
    mods.take(limits::WORLD_MODS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse(value: Value) -> Result<Manifest, String> {
        Manifest::parse(value.to_string().as_bytes())
    }

    #[test]
    fn a_full_manifest_reads_and_a_small_one_gets_defaults() {
        let full = parse(json!({
            "id": "lucky_blocks", "name": "Lucky Blocks", "version": "1.2.0", "api": 1,
            "description": "Break one\nand see.", "authors": ["Someone"], "license": "MIT",
            "homepage": "https://example.com", "server": "server.wasm", "client": "code/client.wasm",
            "requires": {"some_library": "1.0.0"}, "after": ["other_mod"], "memory_mib": 128,
            "a_later_key": [1, 2]
        }))
        .unwrap();
        assert_eq!(full.version.to_string(), "1.2.0");
        assert_eq!(full.description, "Break one and see.");
        assert_eq!(full.requires["some_library"], Version { major: 1, minor: 0, patch: 0 });
        assert_eq!(full.memory_mib, 128);
        let small = parse(json!({"id": "ab", "version": "0.0.1", "api": 1})).unwrap();
        assert_eq!((small.name.as_str(), small.memory_mib), ("ab", limits::MEMORY_MIB));
        assert!(small.server.is_none() && small.client.is_none());
    }

    #[test]
    fn wrong_manifests_say_why() {
        let good = json!({"id": "good", "version": "1.0.0", "api": 1});
        let with = |key: &str, value: Value| {
            let mut m = good.clone();
            m[key] = value;
            parse(m).unwrap_err()
        };
        assert_eq!(with("api", json!(2)), "it was made for mod API 2, and this game has API 1");
        assert!(with("api", json!("1")).contains("\"api\""));
        for id in ["a", "Upper", "1abc", "mod", "minecraft", "voxelcraft", "has-dash", "ünicode", &"a".repeat(33)] {
            assert!(with("id", json!(id)).contains("can't be a mod's id"), "{id}");
        }
        for id in ["con", "prn", "aux", "nul", "com1", "lpt9"] {
            assert!(with("id", json!(id)).contains("can't be a mod's id"), "{id}");
        }
        assert!(["cone", "com", "com10", "lpt_1", "null"].into_iter().all(valid_id));
        for version in ["1", "1.0", "1.0.0.0", "1.0.x", "1..0", "+1.0.0", "99999999999.0.0", "-1.0.0"] {
            assert!(with("version", json!(version)).contains("major.minor.patch"), "{version}");
        }
        for path in ["../x.wasm", "/x.wasm", "a//b.wasm", "c:\\x.wasm", "a/./b.wasm", "server.txt"] {
            assert!(with("server", json!(path)).contains("\"server\""), "{path}");
        }
        assert!(with("requires", json!({"good": "1.0.0"})).contains("itself"));
        assert!(with("after", json!(["good"])).contains("itself"));
        assert!(with("requires", json!({"other": 1})).contains("requires"));
        assert!(with("memory_mib", json!(257)).contains("1 to 256"));
        assert!(with("memory_mib", json!(0)).contains("1 to 256"));
        assert!(with("name", json!("x".repeat(65))).contains("longer"));
        assert!(with("name", json!("a\u{1b}[31m")).contains("control"));
        assert!(Manifest::parse(b"[]").unwrap_err().contains("object"));
        assert!(Manifest::parse(b"{").unwrap_err().contains("JSON"));
        assert!(Manifest::parse(&vec![b' '; limits::MANIFEST_BYTES + 1]).unwrap_err().contains("64 KiB"));
        // Nesting past what the parser follows is an error, not a crash.
        assert!(Manifest::parse("[".repeat(60_000).as_bytes()).unwrap_err().contains("JSON"));
    }

    #[test]
    fn versions_satisfy_within_a_major_version() {
        let v = |t| Version::parse(t).unwrap();
        assert!(v("1.2.0").satisfies(v("1.0.5")) && v("1.0.5").satisfies(v("1.0.5")));
        assert!(!v("1.0.4").satisfies(v("1.0.5")) && !v("2.0.0").satisfies(v("1.0.5")));
    }

    #[test]
    fn a_world_record_reads_back_and_skips_damage() {
        let m = parse(json!({"id": "good", "name": "A = b", "version": "1.0.0", "api": 1})).unwrap();
        let text = world_record([&m]);
        assert!(!text.contains('\n'));
        assert_eq!(
            read_world_record(&text),
            [WorldMod { id: "good".into(), name: "A = b".into(), version: m.version, missing: false, settled: false }]
        );
        assert!(read_world_record("nonsense").is_empty());
        assert!(read_world_record(r#"[{"id":"../x","version":"1.0.0"},{"id":"ok"},4]"#).is_empty());
    }
}
