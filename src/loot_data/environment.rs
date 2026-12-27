//! Java 26.4.1 EnvironmentAttributeCheck and the float environment_attribute
//! provider. Decode the attribute's value codec once, then read the same
//! dimension, biome, clock and weather layers for both consumers.
use std::sync::{Arc, LazyLock};

use serde_json::Value;

use super::condition::Input;
use super::{Ctx, Env, json_bool, short_id};
use crate::atmosphere::{self, Local, Rgb, Rgba, Weather};
use crate::commands::parse::Particle;
use crate::entity::villager::Activity;
use crate::world::custom_dimension::{AmbientSounds, BackgroundMusic, BedRule, Gameplay, Visuals, expected_color};
use crate::world::terrain::{Biome, Dimension};

/// EnvironmentAttributeReader uses the registry default if a positional
/// attribute has no ORIGIN. Even here non-positional attributes read the
/// current level. Biome lookup is lazy and samples one block, without the
/// camera's spatial interpolation.
struct Sample<'a> {
    env: &'a dyn Env,
    level: Option<Dimension>,
    pos: Option<glam::IVec3>,
    time: i64,
    ticks: u32,
    day: i64,
    weather: Weather,
}

impl<'a> Sample<'a> {
    fn new(ctx: &Ctx<'a>, positional: bool) -> Self {
        let pos = ctx.origin.map(|p| p.floor().as_ivec3());
        let level = if positional && pos.is_none() { None } else { ctx.env.level() };
        let time = ctx.env.clock("minecraft:overworld").unwrap_or(0);
        let weather =
            if level.is_some_and(Dimension::can_have_weather) { ctx.env.weather() } else { Weather::default() };
        Self {
            env: ctx.env,
            level,
            pos,
            time,
            ticks: time.rem_euclid(24000) as u32,
            day: time.div_euclid(24000),
            weather,
        }
    }

    fn biome(&self) -> Option<Biome> {
        self.level?;
        Biome::from_name(&self.env.biome(self.pos?)?)
    }

    fn gameplay(&self) -> &'static Gameplay {
        static DEFAULT: Gameplay = Gameplay::new(None);
        self.level.map_or(&DEFAULT, Dimension::gameplay)
    }

    fn visuals(&self) -> &'static Visuals {
        static DEFAULT: LazyLock<Visuals> = LazyLock::new(Visuals::default);
        self.level.map_or(&*DEFAULT, Dimension::visuals)
    }

    fn local(&self) -> Local {
        if let (Some(d), Some(biome)) = (self.level, self.biome()) {
            let biome = biome.nether().map_or_else(|| atmosphere::overworld_biome(biome), atmosphere::nether_biome);
            Local::resolve(atmosphere::dimension(d), biome)
        } else {
            let v = self.visuals();
            Local { sky: v.sky_color, fog: v.fog_color, water_fog: v.water_fog_color, water_fog_end_multiplier: 1.0 }
        }
    }

    fn light(&self) -> (f32, Rgb) {
        self.level.map_or_else(
            || (self.visuals().sky_light_factor, self.visuals().sky_light_color),
            |d| atmosphere::sky_light_attributes(d, self.ticks.into(), self.weather),
        )
    }

    fn fog(&self) -> (Rgb, Rgba) {
        self.level.map_or_else(
            || (self.visuals().fog_color, self.visuals().sunrise),
            |d| atmosphere::fog_attributes(d, self.ticks.into(), self.weather, self.local().fog),
        )
    }

    fn particles_match(&self, expected: &[(Particle, f32)]) -> bool {
        use crate::particles::Kind;
        use crate::world::nether_biome::Ambient;
        let base = &self.visuals().particles;
        let Some((ambient, chance)) = self.biome().and_then(Biome::nether).and_then(|b| b.ambient()) else {
            return expected == base;
        };
        let kind = match ambient {
            Ambient::Ash => Kind::Ash,
            Ambient::WhiteAsh => Kind::WhiteAsh,
            Ambient::CrimsonSpore => Kind::CrimsonSpore,
            Ambient::WarpedSpore => Kind::WarpedSpore,
        };
        expected.strip_prefix(base.as_slice()) == Some(&[(Particle::Plain(kind), chance)])
    }
}

/// Only FLOAT and ANGLE_DEGREES have a float conversion. No 26.4.1
/// registered attribute has an integer conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Number {
    SkyLight,
    TurtleHatch,
    CatGift,
    SurfaceSlime,
    CreatureSpawn,
    MusicVolume,
    FogStart,
    FogEnd,
    SkyFogEnd,
    CloudFogEnd,
    WaterFogStart,
    WaterFogEnd,
    CloudHeight,
    SunAngle,
    MoonAngle,
    StarAngle,
    StarBrightness,
    SkyLightFactor,
}

impl Number {
    pub(super) fn parse(name: &str) -> Result<Self, String> {
        Ok(match short_id(name) {
            "gameplay/sky_light_level" => Self::SkyLight,
            "gameplay/turtle_egg_hatch_chance" => Self::TurtleHatch,
            "gameplay/cat_waking_up_gift_chance" => Self::CatGift,
            "gameplay/surface_slime_spawn_chance" => Self::SurfaceSlime,
            "gameplay/creature_world_gen_spawn_probability" => Self::CreatureSpawn,
            "audio/music_volume" => Self::MusicVolume,
            "visual/fog_start_distance" => Self::FogStart,
            "visual/fog_end_distance" => Self::FogEnd,
            "visual/sky_fog_end_distance" => Self::SkyFogEnd,
            "visual/cloud_fog_end_distance" => Self::CloudFogEnd,
            "visual/water_fog_start_distance" => Self::WaterFogStart,
            "visual/water_fog_end_distance" => Self::WaterFogEnd,
            "visual/cloud_height" => Self::CloudHeight,
            "visual/sun_angle" => Self::SunAngle,
            "visual/moon_angle" => Self::MoonAngle,
            "visual/star_angle" => Self::StarAngle,
            "visual/star_brightness" => Self::StarBrightness,
            "visual/sky_light_factor" => Self::SkyLightFactor,
            _ => return Err(format!("Unknown or non-numeric environment attribute {name}")),
        })
    }

    fn decode(self, v: &Value) -> Result<f32, String> {
        let x = v.as_f64().ok_or("Expected a number")? as f32;
        let (min, max) = match self {
            Self::SkyLight => (0.0, 15.0),
            Self::CreatureSpawn => (0.0, 0.9999999),
            Self::TurtleHatch
            | Self::CatGift
            | Self::SurfaceSlime
            | Self::MusicVolume
            | Self::StarBrightness
            | Self::SkyLightFactor => (0.0, 1.0),
            Self::FogEnd | Self::SkyFogEnd | Self::CloudFogEnd | Self::WaterFogEnd => (0.0, f32::MAX),
            _ => (f32::MIN, f32::MAX),
        };
        if (min..=max).contains(&x) { Ok(x) } else { Err(format!("Out of range environment attribute value {v}")) }
    }

    pub(super) fn positional(self) -> bool {
        !matches!(self, Self::SkyLight)
    }

    pub(super) fn get(self, ctx: &Ctx<'_>) -> f32 {
        self.sample(&Sample::new(ctx, self.positional()))
    }

    fn sample(self, s: &Sample<'_>) -> f32 {
        let ticks = s.ticks;
        match self {
            Self::SkyLight => s.level.map_or_else(
                || s.gameplay().sky_light_level,
                |d| {
                    crate::simulation::lighting::SpawnLight::sky_light_level(
                        d,
                        ticks,
                        s.weather.rain,
                        s.weather.thunder,
                    )
                },
            ),
            Self::TurtleHatch => {
                s.level.map_or_else(|| s.gameplay().turtle_egg_hatch_chance, |d| d.turtle_hatch_chance(ticks))
            }
            Self::CatGift => {
                s.level.map_or_else(|| s.gameplay().cat_waking_up_gift_chance, |d| d.cat_gift_chance(ticks))
            }
            Self::SurfaceSlime => {
                let base = s.gameplay().surface_slime_spawn_chance;
                if s.level.is_some_and(Dimension::has_moon_timeline) {
                    base.max([0.5, 0.375, 0.25, 0.125, 0., 0.125, 0.25, 0.375][s.day.rem_euclid(8) as usize])
                } else {
                    base
                }
            }
            Self::CreatureSpawn => match s.biome() {
                Some(Biome::Badlands | Biome::ErodedBadlands) => 0.03,
                Some(Biome::WoodedBadlands) => 0.04,
                Some(Biome::IceSpikes | Biome::SnowyPlains) => 0.07,
                _ => 0.1,
            },
            Self::MusicVolume => {
                if s.biome() == Some(Biome::PaleGarden) {
                    0.
                } else {
                    s.visuals().music_volume.clamp(0., 1.)
                }
            }
            Self::FogStart => s.visuals().fog_start,
            Self::FogEnd => s.visuals().fog_end,
            Self::SkyFogEnd => s.visuals().sky_fog_end,
            Self::CloudFogEnd => s.visuals().cloud_fog_end,
            Self::WaterFogStart => s.visuals().water_fog_start,
            Self::WaterFogEnd => s.visuals().water_fog_end * s.local().water_fog_end_multiplier,
            Self::CloudHeight => s.visuals().cloud_height,
            Self::SunAngle => s.level.map_or_else(|| s.visuals().sun_angle, |d| d.visual_sun_angle(ticks)),
            Self::MoonAngle | Self::StarAngle => {
                let moon = self == Self::MoonAngle;
                if let Some(d) = s.level.filter(|d| d.has_day_timeline()) {
                    d.visual_sun_angle(ticks) + if moon { 180. } else { 0. }
                } else if moon {
                    s.visuals().moon_angle
                } else {
                    s.visuals().star_angle
                }
            }
            Self::StarBrightness => s.level.map_or_else(
                || s.visuals().star_brightness,
                |d| atmosphere::celestials(d, ticks, s.day, s.weather).brightness,
            ),
            Self::SkyLightFactor => s.light().0,
        }
    }
}

/// Keep decoded compound values out of the ordinary condition path.
#[derive(Clone, Debug, PartialEq)]
pub struct Check(Expected);

#[derive(Clone, Debug, PartialEq)]
enum Expected {
    Number(Number, f32),
    FastLava(bool),
    CanStartRaid(bool),
    Evaporates(bool),
    RespawnAnchor(bool),
    NetherPortal(bool),
    FireBurnout(bool),
    PiglinsZombify(bool),
    SnowGolemMelts(bool),
    CreakingActive(bool),
    Eyeblossom(Option<bool>),
    BeesStay(bool),
    MonstersBurn(bool),
    Patrol(bool),
    Bed(bool, BedRule),
    Villager(bool, Option<Activity>),
    NaturalSpawns,
    Firefly(bool),
    Occluder(bool),
    MoonPhase(u8),
    Fog(Rgb),
    WaterFog(Rgb),
    Sky(Rgb),
    Sunrise(Rgba),
    Clouds(Rgba),
    BlockLight(Rgb),
    SkyLight(Rgb),
    NightVision(Rgb),
    AmbientLight(Rgb),
    Dripstone(Particle),
    Particles(Vec<(Particle, f32)>),
    AmbientSounds(Arc<AmbientSounds>),
    Music(BackgroundMusic),
}

impl Check {
    pub(super) fn parse(name: &str, v: &Value, input: Input) -> Result<Self, String> {
        use Expected::*;
        let key = short_id(name);
        // NbtOps.getBooleanValue reads any numeric tag as nonzero. JsonOps
        // requires a boolean. Apply that rule only to Codec.BOOL fields.
        let read_bool = match input {
            Input::Json => Value::as_bool,
            Input::Nbt => json_bool,
        };
        let boolean = || read_bool(v).ok_or_else(|| format!("{name} expects a boolean"));
        let expected = match key {
            "gameplay/fast_lava" => FastLava(boolean()?),
            "gameplay/can_start_raid" => CanStartRaid(boolean()?),
            "gameplay/water_evaporates" => Evaporates(boolean()?),
            "gameplay/respawn_anchor_works" => RespawnAnchor(boolean()?),
            "gameplay/nether_portal_spawns_piglin" => NetherPortal(boolean()?),
            "gameplay/increased_fire_burnout" => FireBurnout(boolean()?),
            "gameplay/piglins_zombify" => PiglinsZombify(boolean()?),
            "gameplay/snow_golem_melts" => SnowGolemMelts(boolean()?),
            "gameplay/creaking_active" => CreakingActive(boolean()?),
            "gameplay/eyeblossom_open" => Eyeblossom(match v.as_str() {
                Some("default") => None,
                Some("true") => Some(true),
                Some("false") => Some(false),
                _ => Some(boolean()?),
            }),
            "gameplay/bees_stay_in_hive" => BeesStay(boolean()?),
            "gameplay/monsters_burn" => MonstersBurn(boolean()?),
            "gameplay/can_pillager_patrol_spawn" => Patrol(boolean()?),
            "gameplay/bed_rule" | "gameplay/straw_bed_rule" => {
                Bed(key == "gameplay/straw_bed_rule", BedRule::parse(v, read_bool)?)
            }
            "gameplay/villager_activity" | "gameplay/baby_villager_activity" => {
                Villager(key == "gameplay/baby_villager_activity", activity(v)?)
            }
            "gameplay/natural_mob_spawns" => {
                validate_spawns(v)?;
                NaturalSpawns
            }
            "audio/firefly_bush_sounds" => Firefly(boolean()?),
            "visual/has_sky_occluder" => Occluder(boolean()?),
            "visual/fog_color" => Fog(expected_color(v)?),
            "visual/water_fog_color" => WaterFog(expected_color(v)?),
            "visual/sky_color" => Sky(expected_color(v)?),
            "visual/sunrise_sunset_color" => Sunrise(expected_color(v)?),
            "visual/cloud_color" => Clouds(expected_color(v)?),
            "visual/block_light_tint" => BlockLight(expected_color(v)?),
            "visual/sky_light_color" => SkyLight(expected_color(v)?),
            "visual/night_vision_color" => NightVision(expected_color(v)?),
            "visual/ambient_light_color" => AmbientLight(expected_color(v)?),
            _ => {
                if let Ok(number) = self::Number::parse(name) {
                    Number(number, number.decode(v)?)
                } else {
                    // The value codec is shared with dimension overrides,
                    // but an attribute modifier is not itself a value.
                    if v.get("modifier").is_some() {
                        return Err(format!("Expected a value for {name}"));
                    }
                    if key == "audio/background_music" {
                        return Ok(Self(Music(BackgroundMusic::parse(v, read_bool)?)));
                    }
                    let mut parsed = Visuals::default();
                    parsed.set(key, v)?;
                    match key {
                        "visual/moon_phase" => MoonPhase(parsed.moon_phase),
                        "visual/default_dripstone_particle" => Dripstone(parsed.dripstone),
                        "visual/ambient_particles" => Particles(parsed.particles),
                        "audio/ambient_sounds" => AmbientSounds(Arc::new(parsed.ambient_sounds)),
                        _ => return Err(format!("Unknown environment attribute {name}")),
                    }
                }
            }
        };
        Ok(Self(expected))
    }

    pub(super) fn positional(&self) -> bool {
        match &self.0 {
            Expected::FastLava(_) => false,
            Expected::Number(number, _) => number.positional(),
            _ => true,
        }
    }

    pub(super) fn test(&self, ctx: &Ctx<'_>) -> bool {
        use Expected::*;
        let s = Sample::new(ctx, self.positional());
        let d = s.level;
        let g = s.gameplay();
        let tick = s.ticks;
        let day = d.is_some_and(Dimension::has_day_timeline);
        match &self.0 {
            // Java Float.equals distinguishes negative zero.
            Number(number, x) => number.sample(&s).to_bits() == x.to_bits(),
            FastLava(x) => *x == g.fast_lava,
            CanStartRaid(x) => *x == g.can_start_raid,
            Evaporates(x) => *x == g.water_evaporates,
            RespawnAnchor(x) => *x == g.respawn_anchor_works,
            NetherPortal(x) => *x == g.nether_portal_spawns_piglin,
            FireBurnout(x) => *x == (g.increased_fire_burnout || s.biome().is_some_and(Biome::increased_fire_burnout)),
            PiglinsZombify(x) => *x == g.piglins_zombify,
            SnowGolemMelts(x) => *x == (g.snow_golem_melts || s.biome().is_some_and(Biome::snow_golem_melts)),
            CreakingActive(x) => *x == (g.creaking_active || day && crate::world::eyeblossom::open_at(tick)),
            Eyeblossom(x) => *x == if day { Some(crate::world::eyeblossom::open_at(tick)) } else { g.eyeblossom_open },
            BeesStay(x) => {
                *x == (s.weather.rain > 0.
                    || s.weather.thunder > 0.
                    || d.is_some_and(|d| crate::world::bees::rest_time(d, tick)))
            }
            MonstersBurn(x) => *x == d.is_some_and(|d| d.monsters_burn(tick)),
            Patrol(x) => {
                *x == (g.can_pillager_patrol_spawn
                    && (!d.is_some_and(Dimension::has_early_game_timeline)
                        || s.time >= crate::entity::raid::PATROL_START_TICKS)
                    && s.biome() != Some(Biome::MushroomFields))
            }
            Bed(straw, rule) => rule == if *straw { &g.straw_bed_rule } else { &g.bed_rule },
            Villager(baby, x) => *x == Some(d.map_or(Activity::Idle, |d| d.villager_activity(tick, *baby))),
            // MobSpawnSettings is a class with Object.equals in 26.4.1.
            // A separately decoded object cannot be the registry instance.
            NaturalSpawns => false,
            Firefly(x) => *x == d.is_some_and(|d| d.firefly_bush_sounds(tick)),
            Occluder(x) => *x == s.visuals().has_sky_occluder,
            MoonPhase(x) => *x == d.map_or(0, |d| d.visual_moon_phase(s.day)),
            Fog(x) => same_color(*x, s.fog().0),
            WaterFog(x) => same_color(*x, s.local().water_fog),
            Sky(x) => same_color(
                *x,
                d.map_or_else(
                    || s.visuals().sky_color,
                    |d| atmosphere::sky_attribute(d, tick.into(), s.weather, s.local().sky),
                ),
            ),
            Sunrise(x) => same_color(*x, s.fog().1),
            Clouds(x) => same_color(
                *x,
                d.map_or_else(|| s.visuals().cloud_color, |d| atmosphere::cloud_attribute(d, tick.into(), s.weather)),
            ),
            BlockLight(x) => same_color(*x, s.visuals().block_light_tint),
            SkyLight(x) => same_color(*x, s.light().1),
            NightVision(x) => same_color(*x, s.visuals().night_vision_color),
            AmbientLight(x) => same_color(*x, s.visuals().ambient_light_color),
            Dripstone(x) => *x == s.visuals().dripstone,
            Particles(expected) => s.particles_match(expected),
            AmbientSounds(x) => x.as_ref() == s.visuals().ambient_sounds.in_biome(s.biome().and_then(Biome::nether)),
            Music(x) => {
                *x == match (d, s.biome()) {
                    (Some(dimension), Some(biome)) => {
                        crate::music::Context { dimension, biome, ..Default::default() }.background_music()
                    }
                    _ => s.visuals().background_music,
                }
            }
        }
    }
}

fn same_color<const N: usize>(a: [f32; N], b: [f32; N]) -> bool {
    a.map(f32::to_bits) == b.map(f32::to_bits)
}

fn validate_spawns(v: &Value) -> Result<(), String> {
    // MobSpawnSettings promotes partially decoded weighted lists. Only
    // the enclosing maps, categories and spawn costs must decode fully.
    for (category, list) in v["spawns_by_category"].as_object().ok_or("Expected spawns_by_category map")? {
        if !matches!(
            category.as_str(),
            "monster"
                | "creature"
                | "ambient"
                | "axolotls"
                | "underground_water_creature"
                | "water_creature"
                | "water_ambient"
                | "misc"
        ) || !list.is_array()
        {
            return Err(format!("Invalid spawns for category {category}"));
        }
    }
    for (id, cost) in v["spawn_costs"].as_object().ok_or("Expected spawn_costs map")? {
        if !crate::world::debug_world::entity_types().any(|e| e == short_id(id))
            || !cost["energy_budget"].is_number()
            || !cost["charge"].is_number()
        {
            return Err(format!("Invalid spawn cost for {id}"));
        }
    }
    Ok(())
}

fn activity(v: &Value) -> Result<Option<Activity>, String> {
    Ok(match short_id(v.as_str().ok_or("Expected an activity id")?) {
        "idle" => Some(Activity::Idle),
        "work" => Some(Activity::Work),
        "meet" => Some(Activity::Meet),
        "play" => Some(Activity::Play),
        "rest" => Some(Activity::Rest),
        // Other registered activities never appear in a villager schedule.
        "core" | "panic" | "raid" | "pre_raid" | "hide" | "fight" | "celebrate" | "admire_item" | "avoid" | "ride"
        | "play_dead" | "long_jump" | "ram" | "tongue" | "swim" | "lay_spawn" | "sniff" | "investigate" | "roar"
        | "emerge" | "dig" => None,
        _ => return Err(format!("Unknown activity {v}")),
    })
}
