//! Procedural background music, independent of the desktop/audio device.
//!
//! Java's client scheduler is expressed in 20 Hz ticks. Compositions are
//! original seeded scores; no Minecraft melodies, recordings or assets are
//! used. See `docs/music.md` for parity details and integration hooks.

#[cfg(feature = "client")]
#[path = "music/pack.rs"]
pub mod pack;
#[path = "music/stream.rs"]
mod stream;
#[path = "music/synth.rs"]
mod synth;

pub use stream::{MusicReader, MusicStream};
pub use synth::Composition;

use crate::world::structure::Rng;
use crate::world::terrain::{Biome, Dimension};

pub const RATE: u32 = 24_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Situation {
    Menu,
    Creative,
    Game,
    Underwater,
    NetherWastes,
    CrimsonForest,
    WarpedForest,
    SoulSandValley,
    BasaltDeltas,
    End,
    Dragon,
    Credits,
    Forest,
    Jungle,
    Swamp,
    Desert,
    Badlands,
    Mountains,
    Snowy,
}

impl Situation {
    pub const ALL: [Self; 19] = [
        Self::Menu,
        Self::Creative,
        Self::Game,
        Self::Underwater,
        Self::NetherWastes,
        Self::CrimsonForest,
        Self::WarpedForest,
        Self::SoulSandValley,
        Self::BasaltDeltas,
        Self::End,
        Self::Dragon,
        Self::Credits,
        Self::Forest,
        Self::Jungle,
        Self::Swamp,
        Self::Desert,
        Self::Badlands,
        Self::Mountains,
        Self::Snowy,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Menu => "menu",
            Self::Creative => "creative",
            Self::Game => "game",
            Self::Underwater => "underwater",
            Self::NetherWastes => "nether_wastes",
            Self::CrimsonForest => "crimson_forest",
            Self::WarpedForest => "warped_forest",
            Self::SoulSandValley => "soul_sand_valley",
            Self::BasaltDeltas => "basalt_deltas",
            Self::End => "end",
            Self::Dragon => "dragon",
            Self::Credits => "credits",
            Self::Forest => "forest",
            Self::Jungle => "jungle",
            Self::Swamp => "swamp",
            Self::Desert => "desert",
            Self::Badlands => "badlands",
            Self::Mountains => "mountains",
            Self::Snowy => "snowy",
        }
    }

    /// Java Musics/createGameMusic constants (inclusive tick ranges).
    pub fn rules(self) -> Rules {
        match self {
            Self::Menu => Rules { min: 20, max: 600, replace: true },
            Self::Credits | Self::Dragon => Rules { min: 0, max: 0, replace: true },
            Self::End => Rules { min: 6000, max: 24000, replace: true },
            _ => Rules { min: 12000, max: 24000, replace: false },
        }
    }

    fn overworld(self) -> bool {
        matches!(
            self,
            Self::Creative
                | Self::Game
                | Self::Underwater
                | Self::Forest
                | Self::Jungle
                | Self::Swamp
                | Self::Desert
                | Self::Badlands
                | Self::Mountains
                | Self::Snowy
        )
    }

    /// Java's `NetherBiomes` background music for each Nether biome.
    pub fn nether(biome: crate::world::nether_biome::NetherBiome) -> Self {
        use crate::world::nether_biome::NetherBiome;
        match biome {
            NetherBiome::NetherWastes => Self::NetherWastes,
            NetherBiome::CrimsonForest => Self::CrimsonForest,
            NetherBiome::WarpedForest => Self::WarpedForest,
            NetherBiome::SoulSandValley => Self::SoulSandValley,
            NetherBiome::BasaltDeltas => Self::BasaltDeltas,
        }
    }
}

/// v1.7 Track 4 (DEF-05): Java 26.3's music sound events (`SoundEvents`),
/// which resource packs change in `sounds.json`. [`Context::java_event`]
/// names the one Java's `MusicManager` would play.
pub const EVENTS: [&str; 32] = [
    "music.menu",
    "music.creative",
    "music.game",
    "music.under_water",
    "music.nether.nether_wastes",
    "music.nether.crimson_forest",
    "music.nether.warped_forest",
    "music.nether.soul_sand_valley",
    "music.nether.basalt_deltas",
    "music.end",
    "music.dragon",
    "music.credits",
    "music.overworld.badlands",
    "music.overworld.bamboo_jungle",
    "music.overworld.cherry_grove",
    "music.overworld.deep_dark",
    "music.overworld.desert",
    "music.overworld.dripstone_caves",
    "music.overworld.flower_forest",
    "music.overworld.forest",
    "music.overworld.frozen_peaks",
    "music.overworld.grove",
    "music.overworld.jagged_peaks",
    "music.overworld.jungle",
    "music.overworld.lush_caves",
    "music.overworld.meadow",
    "music.overworld.old_growth_taiga",
    "music.overworld.snowy_slopes",
    "music.overworld.sparse_jungle",
    "music.overworld.stony_peaks",
    "music.overworld.sulfur_caves",
    "music.overworld.swamp",
];

/// The index of `event` in [`EVENTS`].
pub fn event_index(event: &str) -> usize {
    EVENTS.iter().position(|e| *e == event).unwrap_or(2)
}

/// An Overworld biome's own music (`OverworldBiomes`' `BACKGROUND_MUSIC`
/// attribute, Java 26.3, and 26.4's ice caves), or `None` where the dimension's game or creative
/// music plays.
pub fn biome_music(biome: Biome) -> Option<&'static str> {
    let name = biome.name();
    Some(match name {
        "old_growth_pine_taiga" | "old_growth_spruce_taiga" => "music.overworld.old_growth_taiga",
        "swamp" | "mangrove_swamp" => "music.overworld.swamp",
        // Java 26.4's ice caves play the sulfur caves' music (v1.9 Track 5).
        "ice_caves" => "music.overworld.sulfur_caves",
        "badlands" | "wooded_badlands" | "eroded_badlands" => "music.overworld.badlands",
        "forest" | "birch_forest" | "old_growth_birch_forest" | "dark_forest" | "dappled_forest" => {
            "music.overworld.forest"
        }
        _ => return EVENTS.iter().copied().find(|e| e.strip_prefix("music.overworld.") == Some(name)),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    pub min: u32,
    pub max: u32,
    pub replace: bool,
}

/// An existing sound event and the scheduling rules supplied by its
/// environment attribute. Several events share a VoxelCraft situation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Track {
    pub event: &'static str,
    pub rules: Rules,
}

/// One coherent request for the music worker. The event selects a resource
/// pack entry, the situation selects the existing VoxelCraft fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Selection {
    situation: Situation,
    track: Track,
    custom: bool,
}

impl Selection {
    fn builtin(context: Context, situation: Situation) -> Self {
        Self {
            situation,
            track: Track { event: context.java_event(situation), rules: situation.rules() },
            custom: false,
        }
    }
}

impl Track {
    /// All accepted events come from EVENTS. Some Java biomes share one
    /// VoxelCraft situation while keeping separate pack overrides.
    fn situation(self) -> Situation {
        match self.event {
            "music.menu" => Situation::Menu,
            "music.creative" => Situation::Creative,
            "music.under_water" => Situation::Underwater,
            "music.end" => Situation::End,
            "music.dragon" => Situation::Dragon,
            "music.credits" => Situation::Credits,
            "music.overworld.old_growth_taiga" => Situation::Forest,
            event => {
                if let Some(nether) =
                    event.strip_prefix("music.nether.").and_then(crate::world::nether_biome::NetherBiome::from_name)
                {
                    return Situation::nether(nether);
                }
                let Some(biome) = event.strip_prefix("music.overworld.").and_then(Biome::from_name) else {
                    return Situation::Game;
                };
                Context { title: false, biome, ..Context::default() }.select(None)
            }
        }
    }
}

/// Primary player's situation. Split-screen shares this selection and one
/// stream, just as it shares the device.
#[derive(Clone, Copy, Debug)]
pub struct Context {
    pub title: bool,
    pub credits: bool,
    pub dimension: Dimension,
    pub creative: bool,
    pub underwater: bool,
    pub biome: Biome,
    pub nether: Situation,
    pub dragon: bool,
}

impl Default for Context {
    fn default() -> Self {
        Self {
            title: true,
            credits: false,
            dimension: Dimension::Overworld,
            creative: false,
            underwater: false,
            biome: Biome::Plains,
            nether: Situation::NetherWastes,
            dragon: false,
        }
    }
}

impl Context {
    /// The unselected attribute, also used for loot comparisons. A biome
    /// replaces the whole object, including any absent choices.
    pub(crate) fn background_music(self) -> crate::world::custom_dimension::BackgroundMusic {
        use crate::world::custom_dimension::BackgroundMusic;
        let track = |event| Some(Track { event, rules: Situation::Game.rules() });
        if self.biome == Biome::PaleGarden {
            return BackgroundMusic::default();
        }
        if let Some(biome) = self.biome.nether() {
            return BackgroundMusic {
                default: track(self.builtin_event(Situation::nether(biome))),
                ..Default::default()
            };
        }
        if let Some(event) = biome_music(self.biome) {
            return BackgroundMusic { default: track(event), ..Default::default() };
        }
        if self.biome.is_river()
            || (self.biome.is_ocean() && !matches!(self.biome, Biome::FrozenOcean | Biome::DeepFrozenOcean))
        {
            return BackgroundMusic {
                default: track("music.game"),
                creative: track("music.creative"),
                underwater: track("music.under_water"),
            };
        }
        self.dimension.visuals().background_music
    }

    fn dimension_track(self) -> Option<Track> {
        self.background_music().select(self.creative, self.underwater)
    }

    fn selection(self) -> Option<Selection> {
        // Minecraft.getSituationalMusic gates boss music on the End's
        // actual level key. A custom "end" skybox uses its attributes.
        if matches!(self.dimension, Dimension::Custom(_)) && !self.title && !self.credits {
            return self.dimension_track().map(|track| Selection { situation: track.situation(), track, custom: true });
        }
        Some(Selection::builtin(self, self.select(None)))
    }

    /// The complete music attribute after the biome and screen choices.
    /// A missing event lets the current track finish without starting another.
    pub fn track(self) -> Option<Track> {
        self.selection().map(|s| s.track)
    }

    /// The gain chosen by the player's environment, separate from the slider.
    pub fn music_volume(self) -> f32 {
        if self.title || self.credits {
            1.0
        } else if self.biome == Biome::PaleGarden {
            0.0
        } else {
            self.dimension.visuals().music_volume
        }
    }

    /// v1.7 Track 4: the sound event Java plays for `situation` here
    /// (`BackgroundMusic.select`: underwater music, then a biome's own,
    /// then creative or game music).
    pub fn java_event(self, situation: Situation) -> &'static str {
        if matches!(self.dimension, Dimension::Custom(_))
            && !self.title
            && !self.credits
            && let Some(track) = self.dimension_track()
            && track.situation() == situation
        {
            return track.event;
        }
        self.builtin_event(situation)
    }

    fn builtin_event(self, situation: Situation) -> &'static str {
        match situation {
            Situation::Menu => "music.menu",
            Situation::Credits => "music.credits",
            Situation::Dragon => "music.dragon",
            Situation::End => "music.end",
            Situation::Underwater => "music.under_water",
            Situation::NetherWastes => "music.nether.nether_wastes",
            Situation::CrimsonForest => "music.nether.crimson_forest",
            Situation::WarpedForest => "music.nether.warped_forest",
            Situation::SoulSandValley => "music.nether.soul_sand_valley",
            Situation::BasaltDeltas => "music.nether.basalt_deltas",
            _ => biome_music(self.biome).unwrap_or(if self.creative { "music.creative" } else { "music.game" }),
        }
    }

    /// The existing VoxelCraft situation. Use [Self::track] when silence
    /// and the exact event matter, including the music worker.
    pub fn select(self, current: Option<Situation>) -> Situation {
        if self.credits {
            return Situation::Credits;
        }
        if self.title {
            return Situation::Menu;
        }
        if matches!(self.dimension, Dimension::Custom(_)) {
            return self.dimension_track().map_or_else(|| current.unwrap_or(Situation::Game), Track::situation);
        }
        match self.dimension {
            Dimension::End => {
                if self.dragon {
                    Situation::Dragon
                } else {
                    Situation::End
                }
            }
            Dimension::Nether => self.nether,
            Dimension::Overworld | Dimension::Custom(_) => {
                if current == Some(Situation::Underwater) || (self.underwater && self.biome.is_ocean()) {
                    return Situation::Underwater;
                }
                // A Nether biome's music has no other for creative players.
                if let Some(nether) = self.biome.nether() {
                    return Situation::nether(nether);
                }
                if self.creative {
                    return Situation::Creative;
                }
                match self.biome {
                    b if b.is_forest() || b.is_taiga() => Situation::Forest,
                    b if b.is_jungle() => Situation::Jungle,
                    b if b.is_swamp() => Situation::Swamp,
                    Biome::Desert => Situation::Desert,
                    b if b.is_badlands() => Situation::Badlands,
                    b if b.is_mountain() || b.is_peak() => Situation::Mountains,
                    b if b.is_cold() && !b.is_ocean() && !b.is_river() => Situation::Snowy,
                    _ => Situation::Game,
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Start(Situation),
    Stop,
    Replace(Situation),
}

/// Java MusicInfo: a nullable selection and its situational volume. This is
/// independent of the Music slider. A silent biome uses `(None, 0.0)`.
#[derive(Clone, Copy, Debug)]
pub struct MusicInfo {
    pub music: Option<Situation>,
    pub volume: f32,
}

/// Java MusicManager delay/replacement state. A caller reports completion
/// when the rendered track actually ends, rather than using a wall timer.
pub struct Manager {
    pub current: Option<Situation>,
    pub delay: u32,
    pub gain: f32,
    rng: Rng,
}

impl Manager {
    pub fn new(seed: u64) -> Self {
        Self { current: None, delay: 100, gain: 1.0, rng: Rng(seed) }
    }

    pub fn tick_info(&mut self, info: MusicInfo, finished: bool) -> Action {
        self.tick_request(info, finished, None)
    }

    /// Attribute requests compare the actual event for replacement. The
    /// built-in scheduler has a situation-only public API.
    fn tick_request(&mut self, info: MusicInfo, finished: bool, request: Option<(Rules, bool)>) -> Action {
        let volume = info.volume.clamp(0.0, 1.0);
        if self.current.is_some() && self.gain != volume {
            self.gain = stream::fade_gain(self.gain, volume);
            if self.gain <= 1e-4 {
                self.current = None;
                self.delay = self.delay.saturating_add(100);
                return Action::Stop;
            }
        }
        let Some(desired) = info.music else {
            self.delay = self.delay.max(100);
            return Action::None;
        };
        let action = self.schedule(desired, finished, request);
        if matches!(action, Action::Start(_) | Action::Replace(_)) {
            self.gain = volume;
        }
        action
    }

    pub fn tick(&mut self, desired: Situation, finished: bool) -> Action {
        self.schedule(desired, finished, None)
    }

    fn schedule(&mut self, desired: Situation, finished: bool, request: Option<(Rules, bool)>) -> Action {
        // Java 26.4.1 counts the current tick in a pack's delay. Preserve
        // the existing full-tick convention of the built-in situations.
        let last_tick = u32::from(request.is_some());
        let (rules, changed) = request.unwrap_or_else(|| (desired.rules(), self.current != Some(desired)));
        let replaced = self.current.is_some() && changed && rules.replace;
        if replaced {
            self.current = None;
            self.delay = self.rng.range(0, rules.min / 2);
        } else if finished && self.current.take().is_some() {
            self.delay = self.delay.min(self.rng.range(rules.min, rules.max));
        }
        self.delay = self.delay.min(rules.max);
        if self.current.is_none() {
            if self.delay <= last_tick {
                self.current = Some(desired);
                self.delay = u32::MAX;
                return if replaced { Action::Replace(desired) } else { Action::Start(desired) };
            }
            self.delay -= 1;
        }
        if replaced { Action::Stop } else { Action::None }
    }
}

#[cfg(test)]
#[path = "music/tests.rs"]
mod tests;
