//! What a Superflat world is made of (`FlatLevelGeneratorSettings`): its
//! JSON, the text its presets are shared as (`PresetFlatWorldScreen`) and
//! Java's own presets.
//!
//! Java reads settings leniently in one place: a server uses what is left of
//! a `generator-settings` with mistakes in it and logs them
//! (`resultOrPartial`), which [`FlatSettings::read`] gives. A saved world or
//! a guest takes only settings without any ([`FlatSettings::from_json`]).

use std::sync::OnceLock;

use serde_json::{Value, json};

use super::{BiomeName, StructureSet, StructureSets, only_keys, split_id};
use crate::world::block::Block;

/// `DimensionType.Y_SIZE`: the most blocks all layers have together.
pub const MAX_HEIGHT: i32 = 4064;
/// The most layers the game keeps. Java has no limit; the text box of its
/// screen holds about 300, and no world is higher than 384 blocks.
pub const MAX_LAYERS: usize = 512;

/// `FlatLayerInfo`: some blocks of one kind, of its default state.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Layer {
    pub block: Block,
    /// 0 to [`MAX_HEIGHT`].
    pub height: u16,
}

impl Layer {
    pub fn new(height: u16, block: Block) -> Self {
        Self { block, height }
    }

    /// The block's full id.
    pub fn id(self) -> String {
        full(crate::commands::blocks::java_id(self.block))
    }
}

/// `toString`: `2*minecraft:dirt`.
impl std::fmt::Display for Layer {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        if self.height != 1 {
            write!(f, "{}*", self.height)?;
        }
        f.write_str(&self.id())
    }
}

fn full(id: &str) -> String {
    if id.contains(':') { id.to_owned() } else { format!("minecraft:{id}") }
}

/// The block of an id, as `BuiltInRegistries.BLOCK` looks it up: Java's ids
/// and the mods', not the game's own names, which its commands take as well.
fn block(id: &str) -> Result<Block, String> {
    let (namespace, path) = split_id(id).ok_or_else(|| format!("Not a valid resource location: {id}"))?;
    let id = format!("{namespace}:{path}");
    let known = namespace != "minecraft" || crate::java_registry::registry_names()["blocks"].get(path).is_some();
    known
        .then(|| crate::commands::blocks::state_codec(&Value::String(id.clone()), "block").ok())
        .flatten()
        .ok_or_else(|| format!("Unknown registry key in ResourceKey[minecraft:root / minecraft:block]: {id}"))
}

/// `FlatLevelGeneratorSettings`.
#[derive(Clone, PartialEq, Debug)]
pub struct FlatSettings {
    /// From the bottom of the world up; at most [`MAX_LAYERS`], together at
    /// most [`MAX_HEIGHT`] high.
    pub layers: Vec<Layer>,
    pub biome: BiomeName,
    /// Lava lakes, in the ground and on it.
    pub lakes: bool,
    /// The biome's own features (`decoration`).
    pub features: bool,
    /// `structure_overrides`: the structure sets of the world, or `None` for
    /// every one.
    pub structures: Option<StructureSets>,
}

/// `getDefault`.
impl Default for FlatSettings {
    fn default() -> Self {
        Self {
            layers: vec![Layer::new(1, Block::BEDROCK), Layer::new(2, Block::DIRT), Layer::new(1, Block::GRASS)],
            biome: BiomeName::PLAINS,
            lakes: false,
            features: false,
            structures: Some(StructureSets::of(&[StructureSet::Strongholds, StructureSet::Villages])),
        }
    }
}

/// What Java's codec makes of some settings: the settings, or what it can
/// keep of them, and what is wrong.
#[derive(Debug, Default)]
pub struct Reading {
    pub settings: Option<FlatSettings>,
    /// The codec's errors.
    pub errors: Vec<String>,
    /// Values Java passes over without an error.
    pub ignored: Vec<String>,
}

impl FlatSettings {
    /// The blocks of the layers from the bottom of the world up, one each.
    pub fn blocks(&self) -> impl Iterator<Item = Block> + '_ {
        self.layers.iter().flat_map(|l| std::iter::repeat_n(l.block, usize::from(l.height)))
    }

    /// `voidGen`: nothing but air.
    pub fn is_void(&self) -> bool {
        self.blocks().all(|b| b == Block::AIR)
    }

    pub(super) fn check(&self) -> Result<(), String> {
        if self.layers.len() > MAX_LAYERS {
            return Err(format!("more than {MAX_LAYERS} flat layers"));
        }
        if self.layers.iter().map(|l| i32::from(l.height)).sum::<i32>() > MAX_HEIGHT {
            return Err(format!("Sum of layer heights is > {MAX_HEIGHT}"));
        }
        Ok(())
    }

    /// As Java's codec writes them.
    pub fn to_json(&self) -> Value {
        let layers: Vec<Value> = self.layers.iter().map(|l| json!({"block": l.id(), "height": l.height})).collect();
        let mut out = json!({
            "biome": self.biome.id(),
            "features": self.features,
            "lakes": self.lakes,
            "layers": layers,
        });
        if let Some(sets) = self.structures {
            let mut ids: Vec<Value> = sets.iter().map(|s| Value::String(full(s.name()))).collect();
            // `ExtraCodecs.compactListCodec`: a single set stands alone.
            out["structure_overrides"] = if ids.len() == 1 { ids.remove(0) } else { Value::Array(ids) };
        }
        out
    }

    /// Settings with no mistake and no key this version doesn't know, or the
    /// first thing that is wrong.
    pub fn from_json(v: &Value) -> Result<Self, String> {
        only_keys(v, &["biome", "features", "lakes", "layers", "structure_overrides"])?;
        for layer in v.get("layers").and_then(Value::as_array).into_iter().flatten() {
            only_keys(layer, &["block", "height"])?;
        }
        let Reading { settings, errors, ignored } = Self::read(v);
        match errors.into_iter().chain(ignored).next() {
            Some(e) => Err(e),
            None => settings.ok_or_else(|| "no settings".into()),
        }
    }

    /// `FlatLevelGeneratorSettings.CODEC` with `resultOrPartial`.
    pub fn read(v: &Value) -> Reading {
        let mut errors = Vec::new();
        let mut ignored = Vec::new();
        let layers = match v.get("layers") {
            Some(Value::Array(layers)) => layers,
            Some(other) => {
                errors.push(format!("Not a json array: {other}"));
                return Reading { errors, ..Default::default() };
            }
            None => {
                errors.push(format!("No key layers in MapLike[{v}]"));
                return Reading { errors, ..Default::default() };
            }
        };
        if layers.len() > MAX_LAYERS {
            errors.push(format!("more than {MAX_LAYERS} flat layers"));
        }
        let mut kept: Vec<Layer> = Vec::new();
        for layer in layers.iter().take(MAX_LAYERS) {
            match read_layer(layer) {
                Ok(l) => kept.push(l),
                Err(e) => errors.push(e),
            }
        }
        // Java keeps layers past the limit in what it goes on with, and
        // they end above any world: they are cut here.
        let mut left = MAX_HEIGHT as u16;
        if kept.iter().map(|l| i32::from(l.height)).sum::<i32>() > MAX_HEIGHT {
            errors.push(format!("Sum of layer heights is > {MAX_HEIGHT}"));
        }
        for l in &mut kept {
            l.height = l.height.min(left);
            left -= l.height;
        }
        let mut flag = |key: &str| match v.get(key) {
            None => false,
            Some(Value::Bool(b)) => *b,
            Some(other) => {
                errors.push(format!("Not a boolean: {other}"));
                false
            }
        };
        let (lakes, features) = (flag("lakes"), flag("features"));
        let biome = v.get("biome").map(|b| (b, b.as_str().and_then(BiomeName::parse)));
        if let Some((id, None)) = biome {
            ignored.push(format!("unknown biome {id}"));
        }
        let structures = match v.get("structure_overrides").map(read_structures) {
            Some(Err(e)) => {
                ignored.push(e);
                None
            }
            Some(Ok(sets)) => Some(sets),
            None => None,
        };
        let biome = biome.and_then(|(_, b)| b).unwrap_or(BiomeName::PLAINS);
        Reading { settings: Some(Self { layers: kept, biome, lakes, features, structures }), errors, ignored }
    }

    /// `save`: the layers and the biome, as the preset screen shares them.
    /// The lakes, features and structures aren't in it.
    pub fn to_text(&self) -> String {
        let layers: Vec<String> = self.layers.iter().map(Layer::to_string).collect();
        format!("{};{}", layers.join(","), self.biome.id())
    }

    /// `fromString`: the settings of a shared text. The lakes, features and
    /// structures stay as in `self`, the settings being edited, which the
    /// text says nothing about. A mistake in the layers gives Java's default
    /// settings, one in the biome gives Plains.
    pub fn with_text(&self, text: &str) -> Self {
        let mut parts = text.split(';');
        let layers = text_layers(parts.next().unwrap_or(""));
        if layers.is_empty() {
            return Self::default();
        }
        let biome = parts.next().map_or(BiomeName::PLAINS, |id| {
            BiomeName::parse(id).unwrap_or_else(|| {
                log::warn!("Invalid biome: {id}");
                BiomeName::PLAINS
            })
        });
        Self { layers, biome, ..self.clone() }
    }
}

/// `FlatLayerInfo.CODEC`.
fn read_layer(v: &Value) -> Result<Layer, String> {
    let get = |key: &str| v.get(key).ok_or_else(|| format!("No key {key} in MapLike[{v}]"));
    let height = get("height")?;
    // `Number.intValue`: towards zero.
    let height = height.as_f64().ok_or_else(|| format!("Not a number: {height}"))? as i32;
    if !(0..=MAX_HEIGHT).contains(&height) {
        return Err(format!("Value {height} outside of range [0:{MAX_HEIGHT}]"));
    }
    let id = get("block")?;
    let block = block(id.as_str().ok_or_else(|| format!("Not a string: {id}"))?)?;
    Ok(Layer { block, height: height as u16 })
}

/// `RegistryCodecs.holderSet`: an id or a list of them. Java's data has no
/// tags of structure sets, so none is known.
fn read_structures(v: &Value) -> Result<StructureSets, String> {
    let ids = match v {
        Value::Array(ids) => ids.as_slice(),
        one => std::slice::from_ref(one),
    };
    let sets: Option<Vec<StructureSet>> = ids.iter().map(|id| StructureSet::parse(id.as_str()?)).collect();
    Ok(StructureSets::of(&sets.ok_or_else(|| format!("unknown structure_overrides {v}"))?))
}

/// `getLayersInfoFromString`: empty if any part is wrong.
fn text_layers(text: &str) -> Vec<Layer> {
    let mut out = Vec::new();
    let mut first_free = 0;
    // Java's `String.split` drops the empty parts at the end, but keeps the
    // one of an empty text.
    let text = if text.is_empty() { text } else { text.trim_end_matches(',') };
    if text.is_empty() {
        return out;
    }
    for part in text.split(',') {
        let layer = match text_layer(part, first_free) {
            Ok(layer) => layer,
            Err(e) => {
                log::error!("Error while parsing flat world string => {e}");
                return Vec::new();
            }
        };
        // Nothing fits over the highest block: Java checks what follows and
        // leaves it out.
        if first_free < MAX_HEIGHT && out.len() < MAX_LAYERS {
            first_free += i32::from(layer.height);
            out.push(layer);
        }
    }
    out
}

/// `getLayerInfoFromString`: the layer of `3*minecraft:stone` over
/// `first_free` others, cut at the limit.
fn text_layer(part: &str, first_free: i32) -> Result<Layer, String> {
    let (height, id) = match part.split_once('*') {
        Some((n, id)) => (n.parse::<i32>().map_err(|_| format!("For input string: {n:?}"))?.max(0), id),
        None => (1, part),
    };
    let height = height.min(MAX_HEIGHT - first_free) as u16;
    Ok(Layer { block: block(id).map_err(|_| format!("Unknown block, {id}"))?, height })
}

/// `FlatLevelGeneratorPreset`: one of the presets of the Superflat screen.
#[derive(Debug)]
pub struct FlatPreset {
    /// Java's id without `minecraft:`; its name is the translation
    /// `flat_world_preset.minecraft.<id>`.
    pub id: &'static str,
    /// The item shown beside it (Java's id). The game has no barrier, the
    /// one of The Void.
    pub icon: &'static str,
    pub settings: FlatSettings,
}

/// Java's flat presets, in the order of the tag `visible`
/// (`FlatLevelGeneratorPresets`).
pub fn presets() -> &'static [FlatPreset] {
    static PRESETS: OnceLock<Vec<FlatPreset>> = OnceLock::new();
    PRESETS.get_or_init(|| {
        use StructureSet::*;
        const LAKES: u8 = 1;
        const FEATURES: u8 = 2;
        let preset = |id, icon, biome, flags: u8, structures: &[StructureSet], layers: &[(u16, &str)]| FlatPreset {
            id,
            icon,
            settings: FlatSettings {
                layers: layers.iter().map(|&(n, id)| Layer::new(n, block(id).expect("a preset's block"))).collect(),
                biome: BiomeName::parse(biome).expect("a preset's biome"),
                lakes: flags & LAKES != 0,
                features: flags & FEATURES != 0,
                structures: Some(StructureSets::of(structures)),
            },
        };
        vec![
            preset(
                "classic_flat",
                "grass_block",
                "plains",
                0,
                &[Villages],
                &[(1, "bedrock"), (2, "dirt"), (1, "grass_block")],
            ),
            preset(
                "tunnelers_dream",
                "stone",
                "windswept_hills",
                FEATURES,
                &[Mineshafts, Strongholds],
                &[(1, "bedrock"), (230, "stone"), (5, "dirt"), (1, "grass_block")],
            ),
            preset(
                "water_world",
                "water_bucket",
                "deep_ocean",
                0,
                &[OceanRuins, Shipwrecks, OceanMonuments],
                &[(1, "bedrock"), (64, "deepslate"), (5, "stone"), (5, "dirt"), (5, "gravel"), (90, "water")],
            ),
            preset(
                "overworld",
                "short_grass",
                "plains",
                LAKES | FEATURES,
                &[Villages, Mineshafts, PillagerOutposts, RuinedPortals, Strongholds],
                &[(1, "bedrock"), (59, "stone"), (3, "dirt"), (1, "grass_block")],
            ),
            preset(
                "snowy_kingdom",
                "snow",
                "snowy_plains",
                0,
                &[Villages, Igloos],
                &[(1, "bedrock"), (59, "stone"), (3, "dirt"), (1, "grass_block"), (1, "snow")],
            ),
            preset(
                "bottomless_pit",
                "feather",
                "plains",
                0,
                &[Villages],
                &[(2, "cobblestone"), (3, "dirt"), (1, "grass_block")],
            ),
            preset(
                "desert",
                "sand",
                "desert",
                FEATURES,
                &[Villages, DesertPyramids, Mineshafts, Strongholds],
                &[(1, "bedrock"), (3, "stone"), (52, "sandstone"), (8, "sand")],
            ),
            preset("redstone_ready", "redstone", "desert", 0, &[], &[(1, "bedrock"), (3, "stone"), (116, "sandstone")]),
            preset("the_void", "barrier", "the_void", FEATURES, &[], &[(1, "air")]),
        ]
    })
}

/// The preset of an id, with or without `minecraft:`.
pub fn preset(id: &str) -> Option<&'static FlatPreset> {
    let name = super::java_name(id)?;
    presets().iter().find(|p| p.id == name)
}
