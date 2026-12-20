//! Enhanced controls are independent of the Classic/Enhanced switch. A
//! temporary switch to Classic or a hardware limit must not erase a choice.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    Off,
    #[default]
    Medium,
    High,
}

impl Quality {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "off" => Some(Self::Off),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    pub fn caption(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }

    /// The shaders' level: 0 off, 1 Medium, 2 High.
    pub fn level(self) -> f32 {
        self as u8 as f32
    }

    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Medium,
            Self::Medium => Self::High,
            Self::High => Self::Off,
        }
    }
}

/// The Enhanced effects of the 2026-12-20 overhaul ([docs/graphics.md]).
/// One value travels from the settings to the shaders, so a new effect is
/// one field here, one row in `Effects::KEYS`, one in `session_options!`
/// (app/settings.rs) and one menu button.
///
/// [docs/graphics.md]: ../../docs/graphics.md
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Effects {
    pub ambient_occlusion: Quality,
    pub bloom: Quality,
    pub light_shafts: Quality,
    /// Refraction, absorption, foam, caustics and moving waves.
    pub water: Quality,
    /// Relief, gloss and rain on the built-in materials.
    pub surfaces: Quality,
    pub sky: bool,
    pub foliage: bool,
    pub colored_light: bool,
}

impl Default for Effects {
    fn default() -> Self {
        Self::all(Quality::Medium)
    }
}

impl Effects {
    /// The names in `options.txt` and `--graphics-effects`, in menu order.
    pub const KEYS: [&'static str; 8] = [
        "ambientOcclusion",
        "bloom",
        "lightShafts",
        "waterDetail",
        "surfaceDetail",
        "detailedSky",
        "wavingPlants",
        "coloredLight",
    ];

    pub const fn all(level: Quality) -> Self {
        let on = !matches!(level, Quality::Off);
        Self {
            ambient_occlusion: level,
            bloom: level,
            light_shafts: level,
            water: level,
            surfaces: level,
            sky: on,
            foliage: on,
            colored_light: on,
        }
    }

    /// The value of `KEYS[i]`, as it is written to a file.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        let on = |v: bool| if v { "on" } else { "off" };
        Some(match key {
            "ambientOcclusion" => self.ambient_occlusion.name(),
            "bloom" => self.bloom.name(),
            "lightShafts" => self.light_shafts.name(),
            "waterDetail" => self.water.name(),
            "surfaceDetail" => self.surfaces.name(),
            "detailedSky" => on(self.sky),
            "wavingPlants" => on(self.foliage),
            "coloredLight" => on(self.colored_light),
            _ => return None,
        })
    }

    /// Sets one effect by name. False, and no change, when either the name
    /// or the value is unknown.
    pub fn set(&mut self, key: &str, value: &str) -> bool {
        let switch = match value {
            "on" => Some(true),
            "off" => Some(false),
            _ => None,
        };
        let level = match key {
            "ambientOcclusion" => &mut self.ambient_occlusion,
            "bloom" => &mut self.bloom,
            "lightShafts" => &mut self.light_shafts,
            "waterDetail" => &mut self.water,
            "surfaceDetail" => &mut self.surfaces,
            _ => {
                let flag = match key {
                    "detailedSky" => &mut self.sky,
                    "wavingPlants" => &mut self.foliage,
                    "coloredLight" => &mut self.colored_light,
                    _ => return false,
                };
                return switch.map(|on| *flag = on).is_some();
            }
        };
        Quality::parse(value).map(|q| *level = q).is_some()
    }

    /// `--graphics-effects`: a level for all of them (`off`, `medium`, `high`), then
    /// any number of `name=value`, separated by commas.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut effects = Self::default();
        for (i, part) in text.split(',').map(str::trim).enumerate() {
            match (part.split_once('='), Quality::parse(part)) {
                (None, Some(level)) if i == 0 => effects = Self::all(level),
                (Some((key, value)), _) if effects.set(key, value) => {}
                _ => {
                    return Err(format!(
                        "--graphics-effects: {part:?} is not off, medium, high or NAME=VALUE with a name from {}",
                        Self::KEYS.join(", ")
                    ));
                }
            }
        }
        Ok(effects)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_effect_round_trips_by_name() {
        for level in [Quality::Off, Quality::Medium, Quality::High] {
            let from = Effects::all(level);
            let mut to = Effects::all(if level == Quality::Off { Quality::High } else { Quality::Off });
            for key in Effects::KEYS {
                assert!(to.set(key, from.get(key).unwrap()), "{key}");
            }
            assert_eq!(to, from);
        }
        let mut e = Effects::default();
        for (key, value) in [("bloom", "on"), ("wavingPlants", "high"), ("glitter", "on"), ("bloom", "")] {
            assert!(!e.set(key, value), "{key}={value}");
        }
        assert_eq!(e, Effects::default());
        assert_eq!(e.get("glitter"), None);
    }

    #[test]
    fn the_command_line_takes_a_level_then_exceptions() {
        assert_eq!(Effects::parse("off"), Ok(Effects::all(Quality::Off)));
        let only = Effects::parse("off, bloom=high,wavingPlants=on").unwrap();
        assert_eq!(only, Effects { bloom: Quality::High, foliage: true, ..Effects::all(Quality::Off) });
        assert_eq!(Effects::parse("bloom=off").unwrap(), Effects { bloom: Quality::Off, ..Default::default() });
        for bad in ["", "max", "bloom", "bloom=max", "bloom=off,high", "glitter=on"] {
            assert!(Effects::parse(bad).unwrap_err().contains("ambientOcclusion"), "{bad}");
        }
    }
}
