//! One custom mob's file, `content/mobs/<name>.json`: read, checked and
//! turned into a [`Definition`]. The file is a stranger's, so every field is
//! checked and every refusal says which field is wrong and what it may be.
//! Keys this version doesn't know are ignored (docs/mods.md).

use std::fmt;
use std::sync::{Arc, OnceLock};

use serde_json::{Map, Value};

use crate::entity::MobKind;
use crate::entity::category::MobCategory;

/// The largest definition file (docs/mods.md's content file limit).
pub const MAX_FILE: usize = 64 * 1024;
/// The longest name a definition may show.
pub const MAX_NAME: usize = 64;
/// The longest resource id (a texture's or a loot table's).
pub const MAX_ID: usize = 256;
/// The most biomes and biome tags one spawn rule may list.
pub const MAX_BIOMES: usize = 64;
/// `max_health`'s range (Java's `RangedAttribute`).
pub const HEALTH: (f64, f64) = (1.0, 1024.0);
/// `attack_damage`'s range (Java's `RangedAttribute`).
pub const ATTACK: (f64, f64) = (0.0, 2048.0);
/// `movement_speed`. Java allows 1024, at which a mob crosses a world in a
/// tick; a zombie's is 0.23 and a horse's at most 0.34.
pub const SPEED: (f64, f64) = (0.0, 1.0);
/// `follow_range`. Java allows 2048; a path search grows with it, so a
/// definition stops a little past the ghast's 100, Java's longest.
pub const FOLLOW_RANGE: (f64, f64) = (1.0, 128.0);
/// A spawn entry's weight (Java's heaviest is the zombie's 95 to 100).
pub const WEIGHT: (u64, u64) = (1, 1000);
/// A spawn group's size (Java's largest herd is 8).
pub const GROUP: (u64, u64) = (1, 16);

/// The creative tabs an egg can go on, Java's `CreativeModeTabs` ids.
pub const TABS: [&str; 10] = [
    "building_blocks",
    "colored_blocks",
    "natural_blocks",
    "functional_blocks",
    "redstone_blocks",
    "tools_and_utilities",
    "combat",
    "food_and_drinks",
    "ingredients",
    "spawn_eggs",
];

/// A custom mob: a named variant of one of the game's own mobs. A field that
/// is `None` keeps the base's.
#[derive(Clone, Debug, PartialEq)]
pub struct Definition {
    /// `mod_id:file_name`.
    pub id: String,
    /// The name shown where the base's would be ("Ember Wolf").
    pub name: String,
    pub base: MobKind,
    /// The texture's resource id, without `textures/` or `.png`.
    pub texture: Option<String>,
    pub health: Option<f32>,
    pub attack: Option<f64>,
    pub speed: Option<f64>,
    pub follow_range: Option<f64>,
    /// A data pack loot table's id.
    pub loot_table: Option<String>,
    pub fire_immune: Option<bool>,
    pub burns_in_daylight: Option<bool>,
    pub spawn: Option<Spawn>,
    pub egg: Option<Egg>,
    /// What other parts of the game attached to it.
    pub(super) links: Links,
}

/// Every number is finite ([`number`]), so each value equals itself.
impl Eq for Definition {}

/// The item its egg became ([`super::eggs`]) and its textures, the adult's
/// and the baby's ([`super::textures`]); each is set once.
#[derive(Clone, Debug, Default)]
pub(super) struct Links {
    pub egg: OnceLock<crate::item::Item>,
    pub sheets: [Arc<OnceLock<super::textures::Sheet>>; 2],
}

/// Links are not part of what a file says.
impl PartialEq for Links {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// Where and how a custom mob spawns by itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Spawn {
    pub biomes: Vec<BiomeRef>,
    pub weight: u32,
    pub min: u32,
    pub max: u32,
}

/// A biome or a biome tag, in the form the game's tag table takes: the
/// `minecraft` namespace left out, any other kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BiomeRef {
    Biome(&'static str),
    Tag(String),
}

/// Its spawn egg.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Egg {
    /// The creative tab, one of [`TABS`].
    pub tab: &'static str,
    /// The egg's two colours; the base mob's egg's when the file has none.
    pub colors: Option<[[u8; 3]; 2]>,
}

/// Why a definition was refused: the mob it was for and what is wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub id: String,
    pub reason: String,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.id, self.reason)
    }
}

impl std::error::Error for Refused {}

type Field<T> = Result<T, String>;

/// Whether `id` can be a mod's id (docs/mods.md).
pub fn valid_mod_id(id: &str) -> bool {
    let mut c = id.bytes();
    c.next().is_some_and(|b| b.is_ascii_lowercase())
        && (2..=32).contains(&id.len())
        && c.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        && !matches!(id, "minecraft" | "voxelcraft" | "mod")
}

/// Whether `name` can be a definition's name: its file's, without `.json`.
pub fn valid_name(name: &str) -> bool {
    (1..=64).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// `namespace:path` in Java's `Identifier` characters, with no way out of a
/// folder. The namespace is required, since a mod's file means its own.
fn resource_id(key: &str, v: &Value) -> Field<String> {
    let text = v.as_str().ok_or_else(|| format!("`{key}` must be text like \"my_mod:entity/my_mob\""))?;
    let ok = text.len() <= MAX_ID
        && text.split_once(':').is_some_and(|(ns, path)| {
            let ns_ok = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.');
            !ns.is_empty()
                && ns.bytes().all(ns_ok)
                && !matches!(ns, "." | "..")
                && path.bytes().all(|b| ns_ok(b) || b == b'/')
                && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
        });
    if ok { Ok(text.to_string()) } else { Err(format!("`{key}` must be an id like \"my_mod:entity/my_mob\"")) }
}

fn number(m: &Map<String, Value>, key: &str, (lo, hi): (f64, f64)) -> Field<Option<f64>> {
    match m.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => match v.as_f64().filter(|n| n.is_finite() && (lo..=hi).contains(n)) {
            Some(n) => Ok(Some(n)),
            None => Err(format!("`{key}` must be a number from {lo} to {hi}")),
        },
    }
}

fn flag(m: &Map<String, Value>, key: &str) -> Field<Option<bool>> {
    match m.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(format!("`{key}` must be true or false")),
    }
}

fn section<'a>(m: &'a Map<String, Value>, key: &str) -> Field<Option<&'a Map<String, Value>>> {
    match m.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(o)) => Ok(Some(o)),
        Some(_) => Err(format!("`{key}` must be an object, in braces")),
    }
}

/// Why a mob can't be a custom mob's base, or `None` when it can.
///
/// The two bosses are refused: the ender dragon isn't an ordinary mob here
/// (its parts, path and crystals belong to the End's fight), and the wither's
/// health sets its shield, its boss bar and its attacks.
fn refused_base(name: &str) -> Option<&'static str> {
    Some(match name {
        "ender_dragon" => "the ender dragon is the End fight's boss, not an ordinary mob",
        "wither" => "the wither's health runs its boss fight, so it can't be changed",
        "player" => "a player is not a mob",
        _ => return None,
    })
}

fn base(m: &Map<String, Value>) -> Field<MobKind> {
    let text = m
        .get("base")
        .ok_or("`base` is missing: name the mob this one is made from, like \"minecraft:wolf\"")?
        .as_str()
        .ok_or("`base` must be text like \"minecraft:wolf\"")?;
    let name = text.strip_prefix("minecraft:").unwrap_or(text);
    if let Some(why) = refused_base(name) {
        return Err(format!("`base` can't be \"{name}\": {why}"));
    }
    // `from_name` also takes spaces, which an id can't have.
    let kind = MobKind::from_name(name).filter(|_| valid_name(name));
    kind.ok_or_else(|| format!("`base` must be one of the game's own mobs, and \"{}\" isn't", shown(text)))
}

/// A stranger's text as an error quotes it: short and on one line.
fn shown(text: &str) -> String {
    let mut s: String = text.chars().filter(|c| !c.is_control()).take(48).collect();
    if s.len() < text.len() {
        s.push('…');
    }
    s
}

fn whole(v: &Value, key: &str, (lo, hi): (u64, u64)) -> Field<u32> {
    v.as_u64()
        .filter(|n| (lo..=hi).contains(n))
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| format!("`{key}` must be a whole number from {lo} to {hi}"))
}

fn biome(v: &Value) -> Field<BiomeRef> {
    let text = v
        .as_str()
        .ok_or("`spawn.biomes` must list biomes like \"minecraft:plains\" or tags like \"#minecraft:is_nether\"")?;
    let (tag, id) = match text.strip_prefix('#') {
        Some(id) => (true, id),
        None => (false, text),
    };
    let bare = id.strip_prefix("minecraft:").unwrap_or(id);
    if tag {
        // A tag can come from a data pack read later, so only its form is
        // checked; one that never appears holds no biome.
        let full = if bare.contains(':') { bare.to_string() } else { format!("minecraft:{bare}") };
        resource_id("spawn.biomes", &Value::String(full))
            .map_err(|_| format!("`spawn.biomes` has a bad tag \"{}\"", shown(text)))?;
        return Ok(BiomeRef::Tag(bare.to_string()));
    }
    crate::commands::run::biomes()
        .find(|b| *b == bare)
        .map(BiomeRef::Biome)
        .ok_or_else(|| format!("`spawn.biomes` names no biome of the game: \"{}\"", shown(text)))
}

fn spawn(m: &Map<String, Value>, kind: MobKind) -> Field<Option<Spawn>> {
    let Some(s) = section(m, "spawn")? else { return Ok(None) };
    if kind.category() == MobCategory::Misc {
        return Err(format!(
            "`spawn` can't be used with this base: Java never spawns a {} by itself",
            kind.name().replace('_', " ")
        ));
    }
    let list = s.get("biomes").and_then(Value::as_array).ok_or("`spawn.biomes` must be a list of biomes")?;
    if list.is_empty() || list.len() > MAX_BIOMES {
        return Err(format!("`spawn.biomes` must list 1 to {MAX_BIOMES} biomes or tags"));
    }
    let biomes = list.iter().map(biome).collect::<Field<Vec<_>>>()?;
    let weight = whole(s.get("weight").unwrap_or(&Value::Null), "spawn.weight", WEIGHT)?;
    let (min, max) = match s.get("group") {
        None | Some(Value::Null) => (1, 1),
        Some(Value::Array(g)) if g.len() == 2 => {
            (whole(&g[0], "spawn.group", GROUP)?, whole(&g[1], "spawn.group", GROUP)?)
        }
        Some(_) => return Err("`spawn.group` must be two whole numbers, like [1, 3]".into()),
    };
    if min > max {
        return Err("`spawn.group` must have its smaller number first".into());
    }
    Ok(Some(Spawn { biomes, weight, min, max }))
}

/// `#rrggbb`.
fn color(v: &Value) -> Option<[u8; 3]> {
    let hex = v.as_str()?.strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let n = u32::from_str_radix(hex, 16).ok()?;
    let [_, r, g, b] = n.to_be_bytes();
    Some([r, g, b])
}

fn egg(m: &Map<String, Value>) -> Field<Option<Egg>> {
    let Some(e) = section(m, "egg")? else { return Ok(None) };
    let tab = match e.get("tab") {
        None | Some(Value::Null) => "spawn_eggs",
        Some(v) => v
            .as_str()
            .and_then(|t| TABS.into_iter().find(|tab| *tab == t.strip_prefix("minecraft:").unwrap_or(t)))
            .ok_or_else(|| format!("`egg.tab` must be one of {}", TABS.join(", ")))?,
    };
    let colors = match e.get("colors") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_array()
                .filter(|a| a.len() == 2)
                .and_then(|a| Some([color(&a[0])?, color(&a[1])?]))
                .ok_or("`egg.colors` must be two colours, like [\"#3a1a10\", \"#ff8a2a\"]")?,
        ),
    };
    Ok(Some(Egg { tab, colors }))
}

fn display_name(m: &Map<String, Value>) -> Field<String> {
    let text = m
        .get("name")
        .ok_or("`name` is missing: write the name players see, like \"Ember Wolf\"")?
        .as_str()
        .ok_or("`name` must be text")?
        .trim();
    let ok = !text.is_empty() && text.chars().count() <= MAX_NAME && !text.chars().any(|c| c.is_control() || c == '§');
    if ok {
        Ok(text.to_string())
    } else {
        Err(format!("`name` must be 1 to {MAX_NAME} characters on one line, with no formatting codes"))
    }
}

/// Whether a base moves at a pace of its own, which no attribute sets: Java's
/// `Bat`, `Phantom`, `Vex` and `Squid` steer with constants, and a shulker
/// doesn't walk.
pub fn fixed_pace(kind: MobKind) -> bool {
    use MobKind as K;
    matches!(kind, K::Bat | K::Phantom | K::Vex | K::Squid | K::GlowSquid | K::Shulker)
}

impl Definition {
    /// Reads `json`, the file of the mob `name` in the mod `mod_id`.
    pub fn parse(mod_id: &str, name: &str, json: &str) -> Result<Definition, Refused> {
        let id = format!("{}:{}", shown(mod_id), shown(name));
        Self::read(mod_id, name, json).map_err(|reason| Refused { id, reason })
    }

    fn read(mod_id: &str, name: &str, json: &str) -> Field<Definition> {
        if !valid_mod_id(mod_id) {
            return Err("the mod's id must be 2 to 32 of a-z, 0-9 and _, starting with a letter".into());
        }
        if !valid_name(name) {
            return Err("the file's name must be 1 to 64 of a-z, 0-9 and _".into());
        }
        if json.len() > MAX_FILE {
            return Err(format!("the file is larger than {} KiB", MAX_FILE / 1024));
        }
        // serde_json stops at 128 levels of nesting, so a deep file is an
        // error here and not a stack overflow.
        let v: Value = serde_json::from_str(json).map_err(|e| format!("the file isn't valid JSON: {e}"))?;
        let m = v.as_object().ok_or("the file must hold one object, in braces")?;
        let kind = base(m)?;
        let speed = number(m, "speed", SPEED)?;
        if speed.is_some() && fixed_pace(kind) {
            return Err(format!(
                "`speed` can't be used with this base: a {} moves at a pace of its own",
                kind.name().replace('_', " ")
            ));
        }
        let resource = |key: &str| match m.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => resource_id(key, v).map(Some),
        };
        Ok(Definition {
            id: format!("{mod_id}:{name}"),
            name: display_name(m)?,
            base: kind,
            texture: resource("texture")?,
            health: number(m, "health", HEALTH)?.map(|h| h as f32),
            attack: number(m, "attack", ATTACK)?,
            speed,
            follow_range: number(m, "follow_range", FOLLOW_RANGE)?,
            loot_table: resource("loot_table")?,
            fire_immune: flag(m, "fire_immune")?,
            burns_in_daylight: flag(m, "burns_in_daylight")?,
            spawn: spawn(m, kind)?,
            egg: egg(m)?,
            links: Links::default(),
        })
    }

    /// The mod it belongs to.
    pub fn mod_id(&self) -> &str {
        self.id.split_once(':').map_or("", |(m, _)| m)
    }
}
