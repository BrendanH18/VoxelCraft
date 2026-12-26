//! Immutable, checked level rules. A type supplies neither a level key nor
//! a generator. Java 26.4.1 sources and boundaries are in the verification note.
mod gameplay;
mod monster_light;
pub(super) mod pack_tags;

use serde_json::Value;

use super::{Dimension, Visuals};
use crate::datapack::bare;
use crate::world::block::Block;
pub use gameplay::{BedRule, Gameplay};
use monster_light::LightTest;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clock {
    Overworld,
    End,
}

#[derive(Debug, PartialEq)]
pub struct DimensionType {
    /// Visual family only. In particular `skybox: none` implies no lava,
    /// spawn or lighting behaviour.
    pub environment: Dimension,
    pub min_y: i32,
    pub max_y: i32,
    pub logical_height: i32,
    pub scale: f64,
    pub has_ceiling: bool,
    pub has_skylight: bool,
    pub has_ender_dragon_fight: bool,
    pub has_fixed_time: bool,
    pub ambient_light: f32,
    pub ambient_light_color: [f32; 3],
    pub sky_light_factor: f32,
    pub visual: Visuals,
    pub default_clock: Option<Clock>,
    pub gameplay: Gameplay,
    timelines: Timelines,
    infiniburn: Infiniburn,
    monster_spawn_block_light_limit: u8,
    monster_spawn_light_level: LightTest,
}

fn integer(v: &Value, key: &str, min: i32, max: i32) -> Result<i32, String> {
    v[key]
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .filter(|n| (min..=max).contains(n))
        .ok_or_else(|| format!("{key}: expected an integer in {min}..={max}"))
}

fn boolean(v: &Value, key: &str, default: Option<bool>) -> Result<bool, String> {
    v.get(key).map_or(default, Value::as_bool).ok_or_else(|| format!("{key}: expected a boolean"))
}

fn float(v: &Value) -> Result<f32, String> {
    v.as_f64().map(|n| n as f32).filter(|n| n.is_finite()).ok_or_else(|| "expected a finite number".into())
}

impl DimensionType {
    pub(super) fn parse(v: &Value) -> Result<Self, String> {
        if let Some(id) = v.as_str() {
            return Self::builtin(bare(id));
        }
        let object = v.as_object().ok_or("expected a dimension type id or object")?;
        // Older packs put environment attributes at the top level. Silently
        // accepting those keys would give the level different gameplay.
        for key in object.keys() {
            if !matches!(
                key.as_str(),
                "min_y"
                    | "height"
                    | "logical_height"
                    | "coordinate_scale"
                    | "has_ceiling"
                    | "has_skylight"
                    | "has_ender_dragon_fight"
                    | "has_fixed_time"
                    | "ambient_light"
                    | "infiniburn"
                    | "monster_spawn_block_light_limit"
                    | "monster_spawn_light_level"
                    | "skybox"
                    | "cardinal_light"
                    | "attributes"
                    | "timelines"
                    | "default_clock"
            ) {
                return Err(format!("unsupported dimension type field {key:?} (expected Java 26.4.1)"));
            }
        }
        let min_y = integer(v, "min_y", -2032, 2031)?;
        let height = integer(v, "height", 16, 4064)?;
        let max_y = min_y + height;
        if min_y % 16 != 0 || height % 16 != 0 || max_y > 2032 {
            return Err("min_y and height must be multiples of 16 and their sum at most 2032".into());
        }
        // DimensionType uses a single-precision lower endpoint promoted
        // to a double in its coordinate scale codec.
        let scale = v["coordinate_scale"]
            .as_f64()
            .filter(|x| (f64::from(1e-5f32)..=3e7).contains(x))
            .ok_or("coordinate_scale: expected a number in 0.00001..=30000000")?;
        let environment = match v.get("skybox").map(Value::as_str) {
            None | Some(Some("overworld")) => Dimension::Overworld,
            Some(Some("none")) => Dimension::Nether,
            Some(Some("end")) => Dimension::End,
            _ => return Err("skybox: expected overworld, none or end".into()),
        };
        if v.get("cardinal_light").is_some_and(|c| !matches!(c.as_str(), Some("default" | "nether"))) {
            return Err("cardinal_light: expected default or nether".into());
        }
        let default_clock = match v.get("default_clock") {
            None => None,
            Some(id) => Some(match id.as_str().map(bare) {
                Some("overworld") => Clock::Overworld,
                Some("the_end") => Clock::End,
                _ => return Err(format!("unsupported default_clock {id}")),
            }),
        };
        let gameplay = Gameplay::parse(v.get("attributes"))?;
        let visual = Visuals::parse(v)?;
        Ok(Self {
            environment,
            min_y,
            max_y,
            scale,
            default_clock,
            gameplay,
            logical_height: integer(v, "logical_height", 0, height)?,
            has_ceiling: boolean(v, "has_ceiling", None)?,
            has_skylight: boolean(v, "has_skylight", None)?,
            has_ender_dragon_fight: boolean(v, "has_ender_dragon_fight", None)?,
            has_fixed_time: boolean(v, "has_fixed_time", Some(false))?,
            ambient_light: float(&v["ambient_light"]).map_err(|e| format!("ambient_light: {e}"))?,
            ambient_light_color: visual.ambient_light_color,
            sky_light_factor: visual.sky_light_factor,
            visual,
            timelines: Timelines::parse(v.get("timelines"))?,
            infiniburn: Infiniburn::parse(&v["infiniburn"])?,
            monster_spawn_block_light_limit: integer(v, "monster_spawn_block_light_limit", 0, 15)? as u8,
            monster_spawn_light_level: LightTest::parse(&v["monster_spawn_light_level"])
                .map_err(|e| format!("monster_spawn_light_level: {e}"))?,
        })
    }

    fn builtin(id: &str) -> Result<Self, String> {
        let d = match id {
            "overworld" | "overworld_caves" => Dimension::Overworld,
            "the_nether" => Dimension::Nether,
            "the_end" => Dimension::End,
            _ => return Err(format!("unknown dimension type {id:?}")),
        };
        Ok(Self {
            environment: d,
            min_y: d.min_y(),
            max_y: d.max_y(),
            logical_height: d.logical_height(),
            scale: d.coordinate_scale(),
            has_ceiling: d.has_ceiling() || id == "overworld_caves",
            has_skylight: d.has_skylight(),
            has_ender_dragon_fight: d.has_ender_dragon_fight(),
            has_fixed_time: d.has_fixed_time(),
            ambient_light: d.ambient_light(),
            ambient_light_color: d.ambient_light_color(),
            sky_light_factor: d.visual_sky_light_factor(),
            visual: Visuals::default(),
            default_clock: d.default_clock(),
            gameplay: d.gameplay().clone(),
            timelines: d.timelines(),
            infiniburn: Infiniburn::Builtin(d),
            monster_spawn_block_light_limit: d.monster_spawn_block_light_limit(),
            monster_spawn_light_level: LightTest::builtin(d),
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Timelines {
    day: bool,
    moon: bool,
    early_game: bool,
    villagers: bool,
}

impl Timelines {
    const OVERWORLD: Self = Self { day: true, moon: true, early_game: true, villagers: true };
    const UNIVERSAL: Self = Self { day: false, moon: false, early_game: false, villagers: true };

    fn parse(v: Option<&Value>) -> Result<Self, String> {
        let mut out = Self::default();
        let Some(v) = v else { return Ok(out) };
        if let Some(tag) = v.as_str().and_then(|s| s.strip_prefix('#')) {
            return match bare(tag) {
                "in_overworld" => Ok(Self::OVERWORLD),
                "in_end" | "in_nether" | "universal" => Ok(Self::UNIVERSAL),
                _ => Err(format!("unsupported timelines tag #{tag}")),
            };
        }
        for id in v.as_array().map_or(std::slice::from_ref(v), Vec::as_slice) {
            match id.as_str().map(bare) {
                Some("day") => out.day = true,
                Some("moon") => out.moon = true,
                Some("early_game") => out.early_game = true,
                Some("villager_schedule") => out.villagers = true,
                _ => return Err(format!("unsupported timelines entry {id}")),
            }
        }
        Ok(out)
    }
}

impl Dimension {
    pub fn default_clock(self) -> Option<Clock> {
        match self {
            Self::Overworld => Some(Clock::Overworld),
            Self::End => Some(Clock::End),
            Self::Nether => None,
            Self::Custom(d) => d.definition().rules.default_clock,
        }
    }

    /// `logical_height` can be zero. In that case there is no y value
    /// inside the level at which a chorus teleport could land.
    pub(crate) fn chorus_bounds(self) -> Option<(f64, f64)> {
        let height = self.logical_height();
        (height > 0).then(|| (f64::from(self.min_y()), f64::from(self.min_y() + height - 1)))
    }

    pub fn has_fixed_time(self) -> bool {
        match self {
            Self::Custom(d) => d.definition().rules.has_fixed_time,
            _ => self != Self::Overworld,
        }
    }

    pub fn has_ender_dragon_fight(self) -> bool {
        match self {
            Self::Custom(d) => d.definition().rules.has_ender_dragon_fight,
            _ => self == Self::End,
        }
    }

    fn timelines(self) -> Timelines {
        match self {
            Self::Overworld => Timelines::OVERWORLD,
            Self::Nether | Self::End => Timelines::UNIVERSAL,
            Self::Custom(d) => d.definition().rules.timelines,
        }
    }

    pub fn has_day_timeline(self) -> bool {
        self.timelines().day
    }

    pub fn has_early_game_timeline(self) -> bool {
        self.timelines().early_game
    }

    pub fn has_moon_timeline(self) -> bool {
        self.timelines().moon
    }

    pub fn monster_spawn_block_light_limit(self) -> u8 {
        match self {
            Self::Custom(d) => d.definition().rules.monster_spawn_block_light_limit,
            Self::Nether => 15,
            _ => 0,
        }
    }

    pub fn monster_spawn_light_level(self, rng: &mut crate::entity::Rng) -> u8 {
        match self {
            Self::Custom(d) => d.definition().rules.monster_spawn_light_level.sample(rng),
            _ => LightTest::builtin(self).sample(rng),
        }
    }
}

/// The three standard tags have a precomputed table for pack overrides.
/// An explicit set names blocks, including every state of each block.
#[derive(Debug, PartialEq)]
enum Infiniburn {
    Builtin(Dimension),
    Tag(String),
    Blocks(Vec<String>),
}

fn known_block(id: &str) -> bool {
    crate::java_registry::registry_names()["blocks"].get(id).is_some_and(Value::is_string)
        || crate::mods::content::find_block(id).is_some()
}

impl Infiniburn {
    fn parse(v: &Value) -> Result<Self, String> {
        if let Some(raw) = v.as_str().and_then(|s| s.strip_prefix('#')) {
            if crate::datapack::files::full_id(raw).is_none() {
                return Err(format!("infiniburn: invalid block tag #{raw}"));
            }
            let tag = bare(raw);
            let d = match tag {
                "infiniburn_overworld" => Dimension::Overworld,
                "infiniburn_nether" => Dimension::Nether,
                "infiniburn_end" => Dimension::End,
                _ if crate::datapack::active::builtin_tag("block", tag).is_some() => return Ok(Self::Tag(tag.into())),
                _ => return Err(format!("unsupported infiniburn block tag #{tag}")),
            };
            return Ok(Self::Builtin(d));
        }
        let mut blocks = Vec::new();
        for id in v.as_array().map_or(std::slice::from_ref(v), Vec::as_slice) {
            let raw = id.as_str().ok_or("infiniburn: expected a block id, list or #tag")?;
            let id = bare(raw);
            if crate::datapack::files::full_id(raw).is_none() || !known_block(id) {
                return Err(format!("unknown infiniburn block {id:?}"));
            }
            blocks.push(id.to_owned());
        }
        blocks.sort_unstable();
        blocks.dedup();
        Ok(Self::Blocks(blocks))
    }
}

impl Dimension {
    pub(crate) fn infiniburn(self, below: Block) -> bool {
        let tag = match self {
            Self::Custom(d) => match &d.definition().rules.infiniburn {
                Infiniburn::Builtin(tag) => *tag,
                Infiniburn::Tag(id) => return crate::commands::tags::block_tagged(id, below),
                Infiniburn::Blocks(blocks) => {
                    return crate::commands::blocks::state_java_id(below)
                        .is_some_and(|id| blocks.binary_search_by(|name| name.as_str().cmp(id)).is_ok());
                }
            },
            _ => self,
        };
        crate::datapack::game_tags::infiniburn(below, tag).unwrap_or_else(|| {
            below == Block::NETHERRACK || below == Block::MAGMA || (below == Block::BEDROCK && tag == Self::End)
        })
    }
}

#[cfg(test)]
mod tests;
