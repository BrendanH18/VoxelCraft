//! v1.14 Track 0: what a world is besides its seed and generation: its type
//! (Java's `world_preset` registry), what a flat world is made of and which
//! structures it has.
//!
//! A world's options are chosen once, when it is created. Chunks nobody has
//! changed aren't saved, so the options are as much part of the world as its
//! seed: they are kept in `level.txt` for good ([`WorldOptions::to_props`]),
//! sent to every guest ([`WorldOptions::to_text`]) and held by every
//! [`super::terrain::Generator`]. A default world has none of it written
//! down, so its files stay what they were.
//!
//! Everything is written by name in the shape of Java's own data: the type as
//! the Overworld generator of a `world_preset`
//! (`{"type":"minecraft:flat","settings":{…}}`), a flat world's settings as
//! `FlatLevelGeneratorSettings.CODEC` has them, and a flat preset as the text
//! its screen shares ([`flat`]).

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::biome::Biome;
use super::nether_biome::NetherBiome;
use super::terrain::Dimension;

pub mod flat;

pub use flat::{FlatPreset, FlatSettings, Layer};

/// The `level.txt` key of the world's type (absent: Default).
pub const TYPE_KEY: &str = "world_type";
/// The `level.txt` key of the Generate Structures switch (absent: on).
pub const STRUCTURES_KEY: &str = "generate_structures";
/// The `level.txt` key of the bonus chest (absent: none was asked for).
pub const BONUS_CHEST_KEY: &str = "bonus_chest";
/// The most bytes of a world's options as text ([`WorldOptions::to_text`]),
/// which has to fit a text of a LAN packet.
pub const MAX_TEXT: usize = 60_000;

/// `Identifier.tryParse`: the namespace and path of an id (`minecraft`
/// without one), or `None` for a text that is no id.
fn split_id(id: &str) -> Option<(&str, &str)> {
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
    let namespace = if namespace.is_empty() { "minecraft" } else { namespace };
    let plain = |c: char| matches!(c, 'a'..='z' | '0'..='9' | '_' | '-' | '.');
    (namespace.chars().all(plain) && path.chars().all(|c| plain(c) || c == '/')).then_some((namespace, path))
}

/// The name of one of Java's own ids, without `minecraft:`.
fn java_name(id: &str) -> Option<&str> {
    split_id(id).filter(|(namespace, _)| *namespace == "minecraft").map(|(_, path)| path)
}

macro_rules! structure_sets {
    ($($variant:ident $name:literal),* $(,)?) => {
        /// One of Java's structure sets (`worldgen/structure_set`): the
        /// structures that share a placement. Its number is never saved.
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        #[repr(u8)]
        pub enum StructureSet {
            $($variant),*
        }

        impl StructureSet {
            pub const ALL: [Self; [$(Self::$variant),*].len()] = [$(Self::$variant),*];

            /// Java's id, without `minecraft:`.
            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name),*
                }
            }
        }
    };
}

structure_sets! {
    AbandonedCamp "abandoned_camp",
    AncientCities "ancient_cities",
    BuriedTreasures "buried_treasures",
    DesertPyramids "desert_pyramids",
    EndCities "end_cities",
    Igloos "igloos",
    JungleTemples "jungle_temples",
    Mineshafts "mineshafts",
    NetherComplexes "nether_complexes",
    NetherFossils "nether_fossils",
    OceanMonuments "ocean_monuments",
    OceanRuins "ocean_ruins",
    PillagerOutposts "pillager_outposts",
    RuinedPortals "ruined_portals",
    Shipwrecks "shipwrecks",
    Strongholds "strongholds",
    SwampHuts "swamp_huts",
    TrailRuins "trail_ruins",
    TrialChambers "trial_chambers",
    Villages "villages",
    WoodlandMansions "woodland_mansions",
}

impl StructureSet {
    /// The set of an id, with or without `minecraft:`.
    pub fn parse(id: &str) -> Option<Self> {
        let name = java_name(id)?;
        Self::ALL.into_iter().find(|s| s.name() == name)
    }
}

/// Some of the [`StructureSet`]s, a bit each.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct StructureSets(u32);

impl StructureSets {
    pub const NONE: Self = Self(0);
    pub const ALL: Self = Self((1 << StructureSet::ALL.len()) - 1);

    pub const fn of(sets: &[StructureSet]) -> Self {
        let (mut bits, mut i) = (0, 0);
        while i < sets.len() {
            bits |= 1 << sets[i] as u32;
            i += 1;
        }
        Self(bits)
    }

    pub const fn contains(self, set: StructureSet) -> bool {
        self.0 & (1 << set as u32) != 0
    }

    /// The sets, in the order of their names.
    pub fn iter(self) -> impl Iterator<Item = StructureSet> {
        StructureSet::ALL.into_iter().filter(move |&s| self.contains(s))
    }
}

/// A biome by its Java id. A Single Biome or flat world may name any of
/// Java's biomes, and the game keeps them in different types (the
/// Overworld's, the Nether's, and the End's five by name alone), so this
/// holds the name and [`BiomeName::overworld`] and [`BiomeName::nether`]
/// give the type where there is one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BiomeName(&'static str);

impl BiomeName {
    pub const PLAINS: Self = Self("plains");

    /// The biome of an id, with or without `minecraft:`; `None` if Java has
    /// no such biome.
    pub fn parse(id: &str) -> Option<Self> {
        super::biome_edits::intern(java_name(id)?).map(Self)
    }

    /// Every biome of Java's registry.
    pub fn all() -> impl Iterator<Item = Self> {
        crate::commands::run::biomes().map(Self)
    }

    /// The id without `minecraft:`.
    pub fn name(self) -> &'static str {
        self.0
    }

    /// The full id.
    pub fn id(self) -> String {
        format!("minecraft:{}", self.0)
    }

    pub fn overworld(self) -> Option<Biome> {
        Biome::ALL.into_iter().find(|b| b.name() == self.0)
    }

    pub fn nether(self) -> Option<NetherBiome> {
        NetherBiome::ALL.into_iter().find(|b| b.name() == self.0)
    }

    /// Whether the Overworld can generate as this biome alone. Track 15 adds
    /// the Nether's and the End's here as it teaches the generator them.
    pub fn generates_in_overworld(self) -> bool {
        self.overworld().is_some()
    }
}

impl From<Biome> for BiomeName {
    fn from(b: Biome) -> Self {
        Self(b.name())
    }
}

/// A world's type: Java's world presets, with what Customize sets.
#[derive(Clone, PartialEq, Debug, Default)]
pub enum WorldKind {
    #[default]
    Default,
    LargeBiomes,
    Amplified,
    /// `single_biome_surface`: one biome at every place and depth.
    SingleBiome(BiomeName),
    Flat(FlatSettings),
    /// `debug_all_block_states`.
    Debug,
}

impl WorldKind {
    /// The world preset of an id as Java registers it, with its own
    /// settings; `None` for any other id. `flat_all_dimensions`, a preset of
    /// Java's that no screen offers, isn't one here: only an Overworld can be
    /// flat.
    pub fn preset(id: &str) -> Option<Self> {
        Some(match java_name(id)? {
            "normal" => Self::Default,
            "large_biomes" => Self::LargeBiomes,
            "amplified" => Self::Amplified,
            "single_biome_surface" => Self::SingleBiome(BiomeName::PLAINS),
            "flat" => Self::Flat(FlatSettings::default()),
            "debug_all_block_states" => Self::Debug,
            _ => return None,
        })
    }

    /// The id of the world preset, without `minecraft:`.
    pub fn preset_name(&self) -> &'static str {
        match self {
            Self::Default => "normal",
            Self::LargeBiomes => "large_biomes",
            Self::Amplified => "amplified",
            Self::SingleBiome(_) => "single_biome_surface",
            Self::Flat(_) => "flat",
            Self::Debug => "debug_all_block_states",
        }
    }

    /// The Overworld's generator as Java's world presets write it.
    pub fn to_json(&self) -> Value {
        let noise = |source: Value, settings: &str| json!({"biome_source": source, "settings": settings, "type": "minecraft:noise"});
        let climate = || json!({"preset": "minecraft:overworld", "type": "minecraft:multi_noise"});
        match self {
            Self::Default => noise(climate(), "minecraft:overworld"),
            Self::LargeBiomes => noise(climate(), "minecraft:large_biomes"),
            Self::Amplified => noise(climate(), "minecraft:amplified"),
            Self::SingleBiome(b) => noise(json!({"biome": b.id(), "type": "minecraft:fixed"}), "minecraft:overworld"),
            Self::Flat(settings) => json!({"settings": settings.to_json(), "type": "minecraft:flat"}),
            Self::Debug => json!({"type": "minecraft:debug"}),
        }
    }

    /// Reads [`WorldKind::to_json`]'s form. The error says what isn't as
    /// Java's presets have it: a world made from settings read wrongly would
    /// have the wrong land for good.
    pub fn from_json(v: &Value) -> Result<Self, String> {
        let text = |v: &Value, key: &str| {
            let id = v.get(key).and_then(Value::as_str).ok_or_else(|| format!("no {key} in {}", short(v)))?;
            Ok::<_, String>(java_name(id).ok_or_else(|| format!("unknown {key} {id:?}"))?.to_owned())
        };
        let kind = text(v, "type")?;
        match kind.as_str() {
            "debug" => {
                only_keys(v, &["type"])?;
                return Ok(Self::Debug);
            }
            "flat" => {
                only_keys(v, &["settings", "type"])?;
                let settings = v.get("settings").ok_or("no settings for the flat world")?;
                return Ok(Self::Flat(FlatSettings::from_json(settings)?));
            }
            "noise" => only_keys(v, &["biome_source", "settings", "type"])?,
            _ => return Err(format!("unknown type {kind:?}")),
        }
        let source = v.get("biome_source").ok_or("no biome_source")?;
        let settings = text(v, "settings")?;
        let climate = text(source, "type")?;
        if climate == "multi_noise" {
            only_keys(source, &["preset", "type"])?;
        }
        match (climate.as_str(), settings.as_str()) {
            ("fixed", "overworld") => {
                only_keys(source, &["biome", "type"])?;
                let id = source.get("biome").and_then(Value::as_str).ok_or("no biome")?;
                Ok(Self::SingleBiome(BiomeName::parse(id).ok_or_else(|| format!("unknown biome {id:?}"))?))
            }
            ("multi_noise", _) if text(source, "preset")? != "overworld" => Err("unknown biome_source preset".into()),
            ("multi_noise", "overworld") => Ok(Self::Default),
            ("multi_noise", "large_biomes") => Ok(Self::LargeBiomes),
            ("multi_noise", "amplified") => Ok(Self::Amplified),
            (source, settings) => Err(format!("unknown biome_source {source:?} with settings {settings:?}")),
        }
    }
}

/// Refuses an object with other keys than `known`. This version wouldn't
/// write them again, so what a later one says with them would be lost at the
/// next save, and the land with it.
fn only_keys(v: &Value, known: &[&str]) -> Result<(), String> {
    let other = v.as_object().into_iter().flat_map(Map::keys).find(|k| !known.contains(&k.as_str()));
    other.map_or(Ok(()), |k| Err(format!("unknown key {k:?}")))
}

/// The start of a JSON value, for a message.
fn short(v: &Value) -> String {
    start(&v.to_string(), 60)
}

/// The first `most` characters of a text.
fn start(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

/// A world's options (`WorldOptions` and the Overworld of `WorldDimensions`,
/// without the seed).
#[derive(Clone, PartialEq, Debug)]
pub struct WorldOptions {
    pub kind: WorldKind,
    /// `generate_structures`.
    pub structures: bool,
}

impl Default for WorldOptions {
    fn default() -> Self {
        Self { kind: WorldKind::Default, structures: true }
    }
}

impl WorldOptions {
    pub fn new(kind: WorldKind) -> Self {
        Self { kind, ..Self::default() }
    }

    /// Java's `isFlat`, which holds in every dimension of the world.
    pub fn is_flat(&self) -> bool {
        matches!(self.kind, WorldKind::Flat(_))
    }

    /// The settings of `dimension`'s flat land; only an Overworld is flat.
    pub fn flat(&self, dimension: Dimension) -> Option<&FlatSettings> {
        match &self.kind {
            WorldKind::Flat(settings) if dimension == Dimension::Overworld => Some(settings),
            _ => None,
        }
    }

    /// The structure sets that may generate in `dimension`: none with the
    /// switch off (`ChunkGeneratorStructureState` is asked for nothing), a
    /// flat Overworld's own choice (`FlatLevelSource.createState`), else all.
    /// No structure stands in The Void, which `createForFlat` leaves out.
    pub fn structure_sets(&self, dimension: Dimension) -> StructureSets {
        // `DebugLevelSource.applyBiomeDecoration` builds none of them.
        let debug = self.kind == WorldKind::Debug && dimension == Dimension::Overworld;
        if !self.structures || debug {
            return StructureSets::NONE;
        }
        match self.flat(dimension) {
            Some(f) if f.biome.name() == "the_void" => StructureSets::NONE,
            Some(f) => f.structures.unwrap_or(StructureSets::ALL),
            None => StructureSets::ALL,
        }
    }

    /// Whether the game can generate this world. The error is for the player.
    pub fn check(&self) -> Result<(), String> {
        let biome = match &self.kind {
            WorldKind::SingleBiome(b) => Some(*b),
            WorldKind::Flat(settings) => {
                settings.check()?;
                Some(settings.biome)
            }
            _ => None,
        };
        if let Some(b) = biome.filter(|b| !b.generates_in_overworld()) {
            return Err(format!("this version can't generate an Overworld of the biome {}", b.id()));
        }
        // Block names of a mod can be long.
        if self.to_text().len() > MAX_TEXT {
            return Err("its flat world settings are too long".into());
        }
        Ok(())
    }

    /// Writes the options into a level file's properties. What is as in a
    /// default world has no line.
    pub fn to_props(&self, props: &mut BTreeMap<String, String>) {
        props.remove(TYPE_KEY);
        props.remove(STRUCTURES_KEY);
        if self.kind != WorldKind::Default {
            props.insert(TYPE_KEY.into(), self.kind.to_json().to_string());
        }
        if !self.structures {
            props.insert(STRUCTURES_KEY.into(), "false".into());
        }
    }

    /// The options a level file's properties hold. A world whose options
    /// can't be read must not be opened: its unexplored land would come out
    /// as another world's.
    pub fn from_props(props: &BTreeMap<String, String>) -> Result<Self, String> {
        let kind = match props.get(TYPE_KEY) {
            Some(text) => read_text(text, WorldKind::from_json).map_err(|e| format!("{TYPE_KEY}: {e}"))?,
            None => WorldKind::Default,
        };
        let structures = match props.get(STRUCTURES_KEY).map(String::as_str) {
            None | Some("true") => true,
            Some("false") => false,
            Some(other) => return Err(format!("{STRUCTURES_KEY}: {other:?} is neither true nor false")),
        };
        let options = Self { kind, structures };
        options.check().map_err(|e| format!("{TYPE_KEY}: {e}"))?;
        Ok(options)
    }

    /// The options as one text, for a guest; empty for a default world.
    pub fn to_text(&self) -> String {
        if *self == Self::default() {
            return String::new();
        }
        let mut out = Map::new();
        out.insert("generate_structures".into(), self.structures.into());
        out.insert("generator".into(), self.kind.to_json());
        Value::Object(out).to_string()
    }

    /// Reads [`WorldOptions::to_text`]'s form, refusing what this game can't
    /// generate.
    pub fn from_text(text: &str) -> Result<Self, String> {
        if text.is_empty() {
            return Ok(Self::default());
        }
        let options = read_text(text, |v| {
            only_keys(v, &["generate_structures", "generator"])?;
            Ok(Self {
                kind: WorldKind::from_json(v.get("generator").ok_or("no generator")?)?,
                structures: v.get("generate_structures").and_then(Value::as_bool).ok_or("no generate_structures")?,
            })
        })?;
        options.check()?;
        Ok(options)
    }
}

/// The most characters of what is wrong with a text, which a screen shows.
const MAX_ERROR: usize = 200;

/// `read` of a bounded JSON text. The error is bounded too: it quotes the
/// text, and a host's can be all mistakes.
fn read_text<T>(text: &str, read: impl FnOnce(&Value) -> Result<T, String>) -> Result<T, String> {
    if text.len() > MAX_TEXT {
        return Err("too long".into());
    }
    let value = serde_json::from_str(text).map_err(|e| format!("not JSON ({e})"))?;
    read(&value).map_err(|e| start(&e, MAX_ERROR))
}

/// The bonus chest of a world (`WorldOptions.generateBonusChest`). Java
/// places it while it creates the world; here a world can be left before its
/// spawn's chunks are there, so it stays `Pending` until it stands.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum BonusChest {
    #[default]
    Off,
    Pending,
    /// It was placed: kept so that Re-Create can ask for one again.
    Placed,
}

impl BonusChest {
    /// What a new world starts with.
    pub fn asked(yes: bool) -> Self {
        if yes { Self::Pending } else { Self::Off }
    }

    /// Whether the world was made with one.
    pub fn wanted(self) -> bool {
        self != Self::Off
    }

    /// Any other text than a pending chest's counts as placed: a second
    /// chest would be worse than none.
    pub fn from_props(props: &BTreeMap<String, String>) -> Self {
        match props.get(BONUS_CHEST_KEY).map(String::as_str) {
            None => Self::Off,
            Some("pending") => Self::Pending,
            Some(_) => Self::Placed,
        }
    }

    pub fn to_props(self, props: &mut BTreeMap<String, String>) {
        match self {
            Self::Off => props.remove(BONUS_CHEST_KEY),
            Self::Pending => props.insert(BONUS_CHEST_KEY.into(), "pending".into()),
            Self::Placed => props.insert(BONUS_CHEST_KEY.into(), "placed".into()),
        };
    }
}

#[cfg(test)]
mod tests;
