//! v1.9 Track 7: Java 26.4's `block_sound_set` registry and its
//! `#sounds_wooden` tag.
//!
//! 26.4 moved a block's sounds out of the code's `SoundType` constants
//! into data: each block names a set (`BlockBehaviour.Properties.sound`,
//! still in code), and each set (`BlockSoundSet`) is a data pack file with
//! a volume (1e-5 to 10, default 1), a pitch (1e-5 to 2, default 1) and an
//! optional break, step, place, hit and fall sound event. A pack therefore
//! changes how every block of a set sounds, never which set a block has.
//!
//! The game keeps its 26.3 table of which `SoundType` each block has
//! (`tests/fixtures/java/26.3/sounds.json`); every 26.3 type is a 26.4 set
//! of the same name in lower case (`sound_type_sets` in
//! `tests/fixtures/java/26.4/packs_commands.json`, extracted by
//! `tools/extract_java_pack_command_fixtures.py`). The sets only 26.4
//! blocks use (the ice and icicle sets, `chiseled_soulshale`, ...) belong
//! to the tracks that add those blocks.
//!
//! Only sets a pack changes are kept (the built-in ones are the game's own
//! table, which the audio plays unchanged): [`changed`] answers for them.
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicPtr, Ordering};

use serde_json::Value;

/// A `BlockSoundSet`, its sound events without the `minecraft:` namespace
/// (another namespace stays), in the order break, place, step, hit, fall.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundSet {
    pub volume: f32,
    pub pitch: f32,
    pub events: [Option<String>; 5],
}

/// The JSON fields of [`SoundSet::events`], in its order.
pub const EVENT_FIELDS: [&str; 5] = ["break_sound", "place_sound", "step_sound", "hit_sound", "fall_sound"];

/// `ExtraCodecs.floatRange`'s check, with its message.
fn ranged(v: &Value, key: &str, max: f32) -> Result<f32, String> {
    match v.get(key) {
        None => Ok(1.0),
        Some(n) => {
            let n = n.as_f64().ok_or_else(|| format!("{key}: not a number: {n}"))? as f32;
            if (1.0e-5..=max).contains(&n) {
                Ok(n)
            } else {
                Err(format!("{key}: Value {n} outside of range [1.0E-5:{max:?}]"))
            }
        }
    }
}

/// `SoundEvent.CODEC`: a sound event id, or an inline event
/// (`{"sound_id": ..., "range": ...}`), whose id stands for it here.
fn event(v: &Value) -> Result<String, String> {
    let id = match v {
        Value::String(s) => s.as_str(),
        Value::Object(o) => o.get("sound_id").and_then(Value::as_str).ok_or("sound event: no sound_id")?,
        _ => return Err(format!("sound event: {v}")),
    };
    let ok = id.split_once(':').map_or(id, |(_, path)| path);
    if ok.is_empty() || !ok.chars().all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_' | '-' | '.' | '/')) {
        return Err(format!("sound event: bad id {id:?}"));
    }
    Ok(super::bare(id).to_string())
}

impl SoundSet {
    /// `BlockSoundSet.DIRECT_CODEC`.
    pub fn parse(v: &Value) -> Result<SoundSet, String> {
        if !v.is_object() {
            return Err(format!("not an object: {v}"));
        }
        let mut events: [Option<String>; 5] = Default::default();
        for (slot, field) in events.iter_mut().zip(EVENT_FIELDS) {
            if let Some(e) = v.get(field) {
                *slot = Some(event(e).map_err(|e| format!("{field}: {e}"))?);
            }
        }
        Ok(SoundSet { volume: ranged(v, "volume", 10.0)?, pitch: ranged(v, "pitch", 2.0)?, events })
    }
}

struct Builtin {
    sets: BTreeMap<String, SoundSet>,
    /// 26.3 `SoundType` constant name to 26.4 set.
    by_type: BTreeMap<String, String>,
}

fn builtin_data() -> &'static Builtin {
    static BUILTIN: OnceLock<Builtin> = OnceLock::new();
    BUILTIN.get_or_init(|| {
        let fixture: Value =
            serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/packs_commands.min.json"))).expect("fixture");
        let sets = fixture["block_sound_sets"]
            .as_object()
            .expect("block_sound_sets")
            .iter()
            .filter(|(_, s)| s.is_object())
            .map(|(name, s)| {
                // The fixture writes the fields without `_sound`.
                let events = ["break", "place", "step", "hit", "fall"]
                    .map(|k| s.get(k).and_then(Value::as_str).map(|e| super::bare(e).to_string()));
                let number = |k: &str| s[k].as_f64().unwrap_or(1.0) as f32;
                (name.clone(), SoundSet { volume: number("volume"), pitch: number("pitch"), events })
            })
            .collect();
        let by_type = fixture["sound_type_sets"]
            .as_object()
            .expect("sound_type_sets")
            .iter()
            .filter_map(|(t, s)| Some((t.clone(), s.as_str()?.to_string())))
            .collect();
        Builtin { sets, by_type }
    })
}

/// Java 26.4's built-in set of that name.
pub fn builtin(name: &str) -> Option<&'static SoundSet> {
    builtin_data().sets.get(name)
}

/// Every built-in set's name.
pub fn builtin_names() -> impl Iterator<Item = &'static str> {
    builtin_data().sets.keys().map(String::as_str)
}

/// The 26.4 set a 26.3 `SoundType` constant (`"WOOD"`, `"AMETHYST"`)
/// became, `None` for `EMPTY` (a block with no sounds). The sound types
/// 26.4 added (`"BRITTLE_ICE"`, `"FIRE"`) are their sets' names in capitals
/// (v1.9 integration).
pub fn set_of_sound_type(sound_type: &str) -> Option<&'static str> {
    let data = builtin_data();
    if let Some(set) = data.by_type.get(sound_type) {
        return Some(set.as_str());
    }
    data.sets.get_key_value(sound_type.to_ascii_lowercase().as_str()).map(|(name, _)| name.as_str())
}

struct Changed {
    sets: BTreeMap<String, SoundSet>,
}

static CHANGED: AtomicPtr<Changed> = AtomicPtr::new(std::ptr::null_mut());

/// A set as the installed packs changed it; `None` when it is the built-in
/// one (or no pack has it).
pub fn changed(name: &str) -> Option<&'static SoundSet> {
    // SAFETY: null or a value `rebuild` leaked, never freed or written
    // after it is stored.
    let changed = unsafe { CHANGED.load(Ordering::Acquire).as_ref() }?;
    changed.sets.get(name)
}

/// Every changed set, for a LAN guest ([`lan_payload`]).
fn changed_all() -> Option<&'static BTreeMap<String, SoundSet>> {
    // SAFETY: as in `changed`.
    unsafe { CHANGED.load(Ordering::Acquire).as_ref() }.map(|c| &c.sets)
}

fn store(sets: BTreeMap<String, SoundSet>) {
    let leaked: *mut Changed =
        if sets.is_empty() { std::ptr::null_mut() } else { Box::leak(Box::new(Changed { sets })) };
    CHANGED.store(leaked, Ordering::Release);
}

/// Rebuilds the changed sets from the installed packs (every install calls
/// it; `None` is the built-in data). Returns the files that fail to parse,
/// which leave the built-in set standing.
pub fn rebuild(packs: Option<&super::DataPacks>) -> Vec<String> {
    let mut problems = Vec::new();
    let mut sets = BTreeMap::new();
    if let Some(packs) = packs {
        for (id, bytes) in packs.files("block_sound_set") {
            let parsed =
                serde_json::from_slice::<Value>(&bytes).map_err(|e| e.to_string()).and_then(|v| SoundSet::parse(&v));
            match parsed {
                Ok(set) => {
                    let name = super::bare(&id).to_string();
                    if builtin(&name) != Some(&set) {
                        sets.insert(name, set);
                    }
                }
                Err(e) => problems.push(format!("block_sound_set {id}: {e}")),
            }
        }
    }
    store(sets);
    problems
}

/// `BlockSoundSetTags.SOUNDS_WOODEN` (`AbstractHorse.playStepSound`'s
/// `entity.horse.step_wood`): whether a set is in the installed packs'
/// tag (the built-in one when no pack is installed).
pub fn wooden(set: &str) -> bool {
    let builtin = || super::active::builtin_tag("block_sound_set", "sounds_wooden");
    let ids = match super::active::active() {
        Some(a) => a.tag("block_sound_set", "sounds_wooden").or_else(builtin),
        None => builtin(),
    };
    ids.is_some_and(|ids| ids.iter().any(|i| i == set))
}

/// v1.9 Track 7 (LAN tag 42): the host's changed sets, so a guest's block
/// sounds follow the host's packs (`{}` when none changed).
pub fn lan_payload() -> Value {
    let mut out = serde_json::Map::new();
    for (name, set) in changed_all().into_iter().flatten() {
        let mut v = serde_json::json!({ "volume": set.volume, "pitch": set.pitch });
        for (field, e) in EVENT_FIELDS.iter().zip(&set.events) {
            if let Some(e) = e {
                v[*field] = Value::String(e.clone());
            }
        }
        out.insert(name.clone(), v);
    }
    Value::Object(out)
}

/// A LAN guest takes its host's [`lan_payload`] in place of its own
/// changed sets; entries that fail to parse are dropped.
pub fn apply_lan_payload(v: &Value) {
    let sets = v
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(name, s)| Some((name.clone(), SoundSet::parse(s).ok()?)))
        .filter(|(name, s)| builtin(name) != Some(s))
        .collect();
    store(sets);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_sets_parse_as_java_writes_them() {
        assert_eq!(builtin_names().count(), 138);
        let wood = builtin("wood").unwrap();
        assert_eq!((wood.volume, wood.pitch), (1.0, 1.0));
        assert_eq!(wood.events[0].as_deref(), Some("block.wood.break"));
        assert_eq!(builtin("fire").unwrap().events[0].as_deref(), Some("block.fire.extinguish"));
        assert_eq!(set_of_sound_type("WOOD"), Some("wood"));
        assert_eq!(set_of_sound_type("AMETHYST"), Some("amethyst_block"));
        assert_eq!(set_of_sound_type("EMPTY"), None);
        // v1.9 integration: the sound types 26.4 added.
        assert_eq!(set_of_sound_type("BRITTLE_ICE"), Some("brittle_ice"));
        assert_eq!(set_of_sound_type("PACKED_ICE"), Some("packed_ice"));
        assert_eq!(set_of_sound_type("FIRE"), Some("fire"));
        assert_eq!(set_of_sound_type("NO_SUCH_TYPE"), None);
        for name in builtin_data().by_type.values() {
            assert!(builtin(name).is_some(), "{name} is a 26.4 set");
        }
    }

    #[test]
    fn a_set_parses_by_javas_codec() {
        let v = serde_json::json!({
            "pitch": 1.5,
            "break_sound": "minecraft:block.stone.break",
            "fall_sound": {"sound_id": "minecraft:block.wool.fall"}
        });
        let set = SoundSet::parse(&v).unwrap();
        assert_eq!((set.volume, set.pitch), (1.0, 1.5));
        assert_eq!(set.events[0].as_deref(), Some("block.stone.break"));
        assert_eq!(set.events[2], None, "no step sound");
        assert_eq!(set.events[4].as_deref(), Some("block.wool.fall"));
        assert!(SoundSet::parse(&serde_json::json!({"volume": 11})).unwrap_err().contains("outside of range"));
        assert!(SoundSet::parse(&serde_json::json!({"pitch": 0})).is_err());
        assert!(SoundSet::parse(&serde_json::json!({"step_sound": "Bad Id"})).is_err());
        assert!(SoundSet::parse(&serde_json::json!([])).is_err());
    }
}
