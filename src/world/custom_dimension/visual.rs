//! Client environment attributes of a dimension type. Resolve the constant
//! layer once, before publishing the level. Biomes, the selected timelines
//! and then weather still act on that value as the player moves.
mod attribute;
mod sound;

use std::sync::LazyLock;

use serde_json::Value;

use super::Dimension;
use crate::atmosphere::{self, Rgb, Rgba, argb, rgb};
use crate::commands::{display, parse::Particle};
use crate::datapack::bare;
use crate::particles::Kind;
pub(crate) use attribute::expected_color;
use attribute::{Entry, unit};
pub(crate) use sound::{AmbientSounds, BackgroundMusic};

/// Decode once. Ambient ticks can sample this list 1,334 times.
fn provider(v: &Value) -> Result<Particle, String> {
    let id = bare(v["type"].as_str().ok_or("expected a particle object with a type")?);
    display::particle_options(id, Some(v))
}
#[derive(Debug, PartialEq)]
pub struct Visuals {
    /// Named built-in types keep their preset. An inline type, including
    /// one with no attributes, starts from the attribute registry defaults.
    pub inline: bool,
    pub nether_cardinal_light: bool,
    pub fog_color: Rgb,
    pub fog_start: f32,
    pub fog_end: f32,
    pub sky_fog_end: f32,
    pub cloud_fog_end: f32,
    pub water_fog_color: Rgb,
    pub water_fog_start: f32,
    pub water_fog_end: f32,
    pub sky_color: Rgb,
    pub sunrise: Rgba,
    pub cloud_color: Rgba,
    pub cloud_height: f32,
    pub sun_angle: f32,
    pub moon_angle: f32,
    pub star_angle: f32,
    pub moon_phase: u8,
    pub star_brightness: f32,
    pub has_sky_occluder: bool,
    pub block_light_tint: Rgb,
    pub sky_light_color: Rgb,
    pub sky_light_factor: f32,
    pub night_vision_color: Rgb,
    pub ambient_light_color: Rgb,
    pub dripstone: Particle,
    pub particles: Vec<(Particle, f32)>,
    pub ambient_sounds: AmbientSounds,
    pub background_music: BackgroundMusic,
    pub music_volume: f32,
    pub firefly_bush_sounds: bool,
}

impl Default for Visuals {
    fn default() -> Self {
        Self {
            inline: false,
            nether_cardinal_light: false,
            fog_color: [0.0; 3],
            fog_start: atmosphere::DEFAULT_FOG_START,
            fog_end: atmosphere::DEFAULT_FOG_END,
            sky_fog_end: atmosphere::SKY_FOG_END,
            cloud_fog_end: atmosphere::CLOUD_FOG_END,
            water_fog_color: rgb(atmosphere::WATER_FOG_COLOR),
            water_fog_start: atmosphere::WATER_FOG_START,
            water_fog_end: atmosphere::WATER_FOG_END,
            sky_color: [0.0; 3],
            sunrise: [0.0; 4],
            cloud_color: [0.0; 4],
            cloud_height: atmosphere::CLOUD_HEIGHT,
            sun_angle: 0.0,
            moon_angle: 0.0,
            star_angle: 0.0,
            moon_phase: 0,
            star_brightness: 0.0,
            has_sky_occluder: false,
            block_light_tint: rgb(0xffd88c),
            sky_light_color: [1.0; 3],
            sky_light_factor: 1.0,
            night_vision_color: rgb(0x999999),
            ambient_light_color: [0.0; 3],
            dripstone: Particle::Plain(Kind::WaterDrip),
            particles: Vec::new(),
            ambient_sounds: Default::default(),
            background_music: Default::default(),
            music_volume: 1.0,
            firefly_bush_sounds: false,
        }
    }
}

impl Visuals {
    fn builtin(d: Dimension) -> Self {
        let mut v = Self {
            ambient_light_color: d.ambient_light_color(),
            sky_light_factor: d.visual_sky_light_factor(),
            background_music: BackgroundMusic::builtin(d),
            ambient_sounds: AmbientSounds::builtin(d),
            ..Self::default()
        };
        match d {
            Dimension::Overworld => {
                v.sky_color = rgb(0x78a7ff);
                v.fog_color = rgb(0xc0d8ff);
                v.cloud_color = argb(0xccffffff);
                v.has_sky_occluder = true;
            }
            Dimension::Nether => {
                v.nether_cardinal_light = true;
                v.fog_start = 10.0;
                v.fog_end = 96.0;
                v.sky_light_color = rgb(0x7a7aff);
                v.dripstone = Particle::Plain(Kind::LavaDrip);
            }
            Dimension::End => {
                v.fog_color = rgb(0x181318);
                v.sky_light_color = rgb(0xac60cd);
            }
            Dimension::Custom(_) => unreachable!("presets are built-in"),
        }
        v
    }

    /// Read the entire type. The type parser owns skybox selection,
    /// timelines, clocks and the gameplay attributes.
    pub fn parse(v: &Value) -> Result<Self, String> {
        let nether_cardinal_light = match v.get("cardinal_light") {
            None => false,
            Some(x) if x == "default" => false,
            Some(x) if x == "nether" => true,
            _ => return Err("cardinal_light must be default or nether".into()),
        };
        let mut out = Self { inline: true, nether_cardinal_light, ..Self::default() };
        if let Some(attributes) = v.get("attributes") {
            let map = attributes.as_object().ok_or("attributes must be an object")?;
            for (key, value) in map {
                let name = bare(key);
                if name.starts_with("visual/") || name.starts_with("audio/") {
                    if name != key && map.contains_key(name) {
                        return Err(format!("duplicate attribute {key}"));
                    }
                    out.set(name, value).map_err(|e| format!("attributes.{key}: {e}"))?;
                }
            }
        }
        Ok(out)
    }

    pub(crate) fn set(&mut self, name: &str, value: &Value) -> Result<(), String> {
        let e = Entry::read(value)?;
        match name {
            "visual/fog_color" => self.fog_color = e.rgb(self.fog_color)?,
            "visual/fog_start_distance" => self.fog_start = e.float(self.fog_start)?,
            "visual/fog_end_distance" => self.fog_end = e.distance(self.fog_end)?,
            "visual/sky_fog_end_distance" => self.sky_fog_end = e.distance(self.sky_fog_end)?,
            "visual/cloud_fog_end_distance" => self.cloud_fog_end = e.distance(self.cloud_fog_end)?,
            "visual/water_fog_color" => self.water_fog_color = e.rgb(self.water_fog_color)?,
            "visual/water_fog_start_distance" => self.water_fog_start = e.float(self.water_fog_start)?,
            "visual/water_fog_end_distance" => self.water_fog_end = e.distance(self.water_fog_end)?,
            "visual/sky_color" => self.sky_color = e.rgb(self.sky_color)?,
            "visual/sunrise_sunset_color" => self.sunrise = e.rgba(self.sunrise)?,
            "visual/cloud_color" => self.cloud_color = e.rgba(self.cloud_color)?,
            "visual/cloud_height" => self.cloud_height = e.float(self.cloud_height)?,
            "visual/sun_angle" => self.sun_angle = e.float(self.sun_angle)?,
            "visual/moon_angle" => self.moon_angle = e.float(self.moon_angle)?,
            "visual/star_angle" => self.star_angle = e.float(self.star_angle)?,
            "visual/moon_phase" => {
                const PHASES: [&str; 8] = [
                    "full_moon",
                    "waning_gibbous",
                    "third_quarter",
                    "waning_crescent",
                    "new_moon",
                    "waxing_crescent",
                    "first_quarter",
                    "waxing_gibbous",
                ];
                let phase = e.value()?;
                self.moon_phase = PHASES.iter().position(|p| phase == *p).ok_or("unknown moon phase")? as u8;
            }
            "visual/star_brightness" => self.star_brightness = e.unit(self.star_brightness)?,
            "visual/has_sky_occluder" => self.has_sky_occluder = e.boolean(self.has_sky_occluder)?,
            "visual/block_light_tint" => self.block_light_tint = e.rgb(self.block_light_tint)?,
            "visual/sky_light_color" => self.sky_light_color = e.rgb(self.sky_light_color)?,
            "visual/sky_light_factor" => self.sky_light_factor = e.unit(self.sky_light_factor)?,
            "visual/night_vision_color" => self.night_vision_color = e.rgb(self.night_vision_color)?,
            "visual/ambient_light_color" => self.ambient_light_color = e.rgb(self.ambient_light_color)?,
            "visual/default_dripstone_particle" => self.dripstone = provider(e.value()?)?,
            "visual/ambient_particles" => {
                // Dimension lists append to the empty registry default.
                let particles = e.list()?;
                if particles.len() > 8 {
                    return Err("at most 8 ambient particles per dimension type".into());
                }
                for p in particles {
                    self.particles.push((provider(&p["particle"])?, unit(&p["probability"])?));
                }
            }
            "audio/ambient_sounds" => self.ambient_sounds = AmbientSounds::parse(e.value()?)?,
            "audio/background_music" => self.background_music = BackgroundMusic::parse(e.value()?, Value::as_bool)?,
            "audio/music_volume" => self.music_volume = e.unit(self.music_volume)?.clamp(0.0, 1.0),
            "audio/firefly_bush_sounds" => self.firefly_bush_sounds = e.boolean(self.firefly_bush_sounds)?,
            _ => return Err("unknown environment attribute".into()),
        }
        Ok(())
    }
}

impl Dimension {
    /// The skybox family, independent of the generator, skylight and weather.
    pub fn skybox(self) -> Self {
        self.environment()
    }

    /// The skybox selects the sun and moon independently of the weather.
    pub fn has_sun(self) -> bool {
        self.skybox() == Self::Overworld
    }

    /// Constant appearance and sound layer. Named types share their preset
    /// even when attached to a generator from another dimension.
    pub fn visuals(self) -> &'static Visuals {
        static PRESETS: LazyLock<[Visuals; 3]> = LazyLock::new(|| Dimension::BUILTINS.map(Visuals::builtin));
        if let Self::Custom(d) = self {
            let visual = &d.definition().rules.visual;
            if visual.inline {
                return visual;
            }
        }
        &PRESETS[usize::from(self.environment().builtin_code().expect("built-in environment"))]
    }

    /// The day timeline overrides each angle, even with a fixed default clock.
    pub fn visual_sun_angle(self, ticks: u32) -> f32 {
        if self.has_day_timeline() { crate::simulation::lighting::sun_angle(ticks) } else { self.visuals().sun_angle }
    }

    /// The day timeline turns on firefly sounds at night. It is an OR
    /// modifier, so a true dimension value also works in daylight.
    pub fn firefly_bush_sounds(self, ticks: u32) -> bool {
        self.visuals().firefly_bush_sounds || (self.has_day_timeline() && (12600..23401).contains(&(ticks % 24000)))
    }

    /// The moon's phase has its own timeline, independent of the day's angles.
    pub fn visual_moon_phase(self, day: i64) -> u8 {
        if self.has_moon_timeline() { day.rem_euclid(8) as u8 } else { self.visuals().moon_phase }
    }
}

#[cfg(test)]
mod tests;
