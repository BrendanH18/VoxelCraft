//! The audio attributes name existing sound events. No data pack supplies
//! samples here. Music choices use the same event table as resource packs.
use serde_json::Value;

use super::Dimension;
use crate::commands::sound::NamedSound;
use crate::music::{EVENTS, Rules, Situation, Track};
use crate::world::nether_biome::NetherBiome;

fn event(v: &Value) -> Result<String, String> {
    if v.get("range").is_some() {
        return Err("fixed-range sound events aren't supported here".into());
    }
    let name = v.get("sound_id").unwrap_or(v).as_str().ok_or("expected a sound event id")?;
    NamedSound::new(name, 0).checked()
}

fn ticks(v: &Value) -> Result<u32, String> {
    v.as_u64()
        .filter(|n| *n <= i32::MAX as u64)
        .map(|n| n as u32)
        .ok_or_else(|| "expected a non-negative integer".into())
}

#[derive(Debug, PartialEq)]
pub struct Mood {
    pub sound: String,
    pub tick_delay: u32,
    pub extent: i32,
    pub offset: f64,
}

impl Mood {
    fn cave(sound: String) -> Self {
        Self { sound, tick_delay: 6000, extent: 8, offset: 2.0 }
    }

    fn parse(v: &Value) -> Result<Self, String> {
        let tick_delay = ticks(&v["tick_delay"])?;
        let extent = ticks(&v["block_search_extent"])? as i32;
        if tick_delay == 0 || extent > i32::MAX / 2 {
            return Err("mood needs a positive tick_delay and representable block search span".into());
        }
        let offset = v["offset"].as_f64().filter(|n| (*n as f32).is_finite()).ok_or("invalid mood offset")?;
        Ok(Self { sound: event(&v["sound"])?, tick_delay, extent, offset })
    }
}

#[derive(Default, Debug, PartialEq)]
pub struct AmbientSounds {
    pub loop_event: Option<String>,
    pub mood: Option<Mood>,
    pub additions: Vec<(String, f64)>,
}

impl AmbientSounds {
    pub(super) fn parse(v: &Value) -> Result<Self, String> {
        let map = v.as_object().ok_or("expected an ambient sounds object")?;
        let loop_event = map.get("loop").map(event).transpose()?;
        let mood = map.get("mood").map(Mood::parse).transpose()?;
        let mut additions = Vec::new();
        if let Some(value) = map.get("additions") {
            // ExtraCodecs.compactListCodec accepts a singleton object too.
            let list = value.as_array().map_or_else(|| std::slice::from_ref(value), Vec::as_slice);
            if list.len() > 16 {
                return Err("at most 16 ambient additions per dimension type".into());
            }
            for addition in list {
                let chance = addition["tick_chance"]
                    .as_f64()
                    .filter(|n| (0.0..=1.0).contains(n))
                    .ok_or("expected tick_chance from 0 to 1")?;
                additions.push((event(&addition["sound"])?, chance));
            }
        }
        Ok(Self { loop_event, mood, additions })
    }

    pub(super) fn builtin(d: Dimension) -> Self {
        let mood = (d != Dimension::Nether).then(|| Mood::cave("ambient.cave".to_owned()));
        Self { mood, ..Self::default() }
    }

    /// The five Nether biomes replace this whole attribute, including in
    /// a fixed-biome dimension whose skybox or terrain belongs elsewhere.
    pub fn in_biome(&self, biome: Option<NetherBiome>) -> &Self {
        use std::sync::LazyLock;
        static NETHER: LazyLock<[AmbientSounds; 5]> = LazyLock::new(|| {
            NetherBiome::ALL.map(|b| {
                let id = b.name();
                AmbientSounds {
                    loop_event: Some(format!("ambient.{id}.loop")),
                    mood: Some(Mood::cave(format!("ambient.{id}.mood"))),
                    additions: vec![(format!("ambient.{id}.additions"), 0.0111)],
                }
            })
        });
        match biome {
            Some(biome) => &NETHER[biome as usize],
            None => self,
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct BackgroundMusic {
    pub default: Option<Track>,
    pub creative: Option<Track>,
    pub underwater: Option<Track>,
}

impl BackgroundMusic {
    pub(crate) fn parse(v: &Value, read_bool: fn(&Value) -> Option<bool>) -> Result<Self, String> {
        let map = v.as_object().ok_or("expected a background music object")?;
        let track = |value: &Value| -> Result<Track, String> {
            let id = event(&value["sound"])?;
            let event = EVENTS
                .iter()
                .copied()
                .find(|name| *name == id)
                .ok_or_else(|| format!("unsupported music event {id:?}"))?;
            let min = ticks(&value["min_delay"])?;
            let max = ticks(&value["max_delay"])?;
            if min > max {
                return Err("min_delay exceeds max_delay".into());
            }
            let replace = match value.get("replace_current_music") {
                Some(x) => read_bool(x).ok_or("replace_current_music must be a boolean")?,
                None => false,
            };
            Ok(Track { event, rules: Rules { min, max, replace } })
        };
        Ok(Self {
            default: map.get("default").map(track).transpose()?,
            creative: map.get("creative").map(track).transpose()?,
            underwater: map.get("underwater").map(track).transpose()?,
        })
    }

    pub(super) fn builtin(d: Dimension) -> Self {
        let mut music = Self::default();
        if d == Dimension::Overworld {
            music.default = Some(Track { event: "music.game", rules: Situation::Game.rules() });
            music.creative = Some(Track { event: "music.creative", rules: Situation::Creative.rules() });
        } else if d == Dimension::End {
            music.default = Some(Track { event: "music.end", rules: Situation::End.rules() });
        }
        music
    }

    pub fn select(&self, creative: bool, underwater: bool) -> Option<Track> {
        if underwater && self.underwater.is_some() {
            self.underwater
        } else if creative && self.creative.is_some() {
            self.creative
        } else {
            self.default
        }
    }
}
