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

/// The Enhanced effects of the 2026-12-20 overhaul and its second round
/// ([docs/graphics.md]). One value travels from the settings to the
/// shaders, so a new effect is one field here, one row in `Effects::KEYS`,
/// one in `session_options!` (app/settings.rs) and one menu button.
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
    // Round 2 (2026-12-21). Each draws nothing until its track fills it in.
    /// Polished blocks and wet ground reflect the view (T2).
    pub screen_reflections: Quality,
    /// Clouds with depth (T4).
    pub volumetric_clouds: Quality,
    /// Fog that lamps and the sun light (T6).
    pub volumetric_fog: Quality,
    /// Light from carried, dropped and burning things (T6).
    pub dynamic_lights: bool,
    /// Glowing, soft and lit particles (T6).
    pub particles: bool,
    /// Small shadows where things meet (T8).
    pub contact_shadows: bool,
    /// Sunlight tinted by stained glass and other clear blocks (T8).
    pub colored_shadows: bool,
    /// Rippling air over lava and fire, and the view under water (T3).
    pub heat_haze: bool,
    /// Exposure that follows the scene's brightness (T5).
    pub eye_adaptation: bool,
    /// Temporal anti-aliasing, which Render Scale upscales through (T1).
    pub temporal: Quality,
    /// The camera's preferences, which no preset changes ([`Effects::CAMERA`]).
    pub motion_blur: Quality,
    pub depth_of_field: Quality,
    pub lens_flare: bool,
    pub color_grading: Quality,
}

impl Default for Effects {
    fn default() -> Self {
        let medium = Quality::Medium;
        Self {
            screen_reflections: medium,
            volumetric_clouds: medium,
            volumetric_fog: medium,
            temporal: Quality::Off,
            motion_blur: Quality::Off,
            depth_of_field: Quality::Off,
            lens_flare: false,
            color_grading: Quality::Off,
            ..Self::all(medium)
        }
    }
}

/// The Enhanced Effects list's first button: every effect but the camera's
/// at once. It isn't saved; the effects it sets are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Off,
    Default,
    High,
}

impl Preset {
    pub const ALL: [Self; 3] = [Self::Off, Self::Default, Self::High];

    pub fn caption(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Default => "Default",
            Self::High => "High",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Default,
            Self::Default => Self::High,
            Self::High => Self::Off,
        }
    }

    fn effects(self) -> Effects {
        match self {
            Self::Off => Effects::all(Quality::Off),
            Self::Default => Effects::default(),
            Self::High => Effects::all(Quality::High),
        }
    }
}

impl Effects {
    /// The names in `options.txt` and `--graphics-effects`, in menu order.
    pub const KEYS: [&'static str; 22] = [
        "ambientOcclusion",
        "bloom",
        "lightShafts",
        "waterDetail",
        "surfaceDetail",
        "detailedSky",
        "wavingPlants",
        "coloredLight",
        "screenReflections",
        "volumetricClouds",
        "volumetricFog",
        "dynamicLights",
        "particleDetail",
        "contactShadows",
        "coloredShadows",
        "heatHaze",
        "eyeAdaptation",
        "temporalSmoothing",
        "motionBlur",
        "depthOfField",
        "lensFlare",
        "colorGrading",
    ];

    /// How the camera should look is a matter of taste, so presets leave
    /// these alone.
    pub const CAMERA: [&'static str; 4] = ["motionBlur", "depthOfField", "lensFlare", "colorGrading"];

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
            screen_reflections: level,
            volumetric_clouds: level,
            volumetric_fog: level,
            dynamic_lights: on,
            particles: on,
            contact_shadows: on,
            colored_shadows: on,
            heat_haze: on,
            eye_adaptation: on,
            temporal: level,
            motion_blur: level,
            depth_of_field: level,
            lens_flare: on,
            color_grading: level,
        }
    }

    /// The effect behind a key with levels.
    fn level_mut(&mut self, key: &str) -> Option<&mut Quality> {
        Some(match key {
            "ambientOcclusion" => &mut self.ambient_occlusion,
            "bloom" => &mut self.bloom,
            "lightShafts" => &mut self.light_shafts,
            "waterDetail" => &mut self.water,
            "surfaceDetail" => &mut self.surfaces,
            "screenReflections" => &mut self.screen_reflections,
            "volumetricClouds" => &mut self.volumetric_clouds,
            "volumetricFog" => &mut self.volumetric_fog,
            "temporalSmoothing" => &mut self.temporal,
            "motionBlur" => &mut self.motion_blur,
            "depthOfField" => &mut self.depth_of_field,
            "colorGrading" => &mut self.color_grading,
            _ => return None,
        })
    }

    /// The effect behind a key that is on or off.
    fn switch_mut(&mut self, key: &str) -> Option<&mut bool> {
        Some(match key {
            "detailedSky" => &mut self.sky,
            "wavingPlants" => &mut self.foliage,
            "coloredLight" => &mut self.colored_light,
            "dynamicLights" => &mut self.dynamic_lights,
            "particleDetail" => &mut self.particles,
            "contactShadows" => &mut self.contact_shadows,
            "coloredShadows" => &mut self.colored_shadows,
            "heatHaze" => &mut self.heat_haze,
            "eyeAdaptation" => &mut self.eye_adaptation,
            "lensFlare" => &mut self.lens_flare,
            _ => return None,
        })
    }

    /// The value of `KEYS[i]`, as it is written to a file.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        let mut copy = *self;
        if let Some(level) = copy.level_mut(key) {
            return Some(level.name());
        }
        copy.switch_mut(key).map(|&mut on| if on { "on" } else { "off" })
    }

    /// Sets one effect by name. False, and no change, when either the name
    /// or the value is unknown.
    pub fn set(&mut self, key: &str, value: &str) -> bool {
        if let Some(level) = self.level_mut(key) {
            return Quality::parse(value).map(|q| *level = q).is_some();
        }
        let switch = match value {
            "on" => Some(true),
            "off" => Some(false),
            _ => None,
        };
        match (self.switch_mut(key), switch) {
            (Some(flag), Some(on)) => {
                *flag = on;
                true
            }
            _ => false,
        }
    }

    /// These choices with `preset`'s for every effect but the camera's.
    pub fn with_preset(mut self, preset: Preset) -> Self {
        let from = preset.effects();
        for key in Self::KEYS.into_iter().filter(|key| !Self::CAMERA.contains(key)) {
            self.set(key, from.get(key).unwrap_or_default());
        }
        self
    }

    /// The preset these choices match, if any: "Custom" in the menu.
    pub fn preset(&self) -> Option<Preset> {
        Preset::ALL.into_iter().find(|&preset| self.with_preset(preset) == *self)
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
        for (key, value) in
            [("bloom", "on"), ("wavingPlants", "high"), ("glitter", "on"), ("bloom", ""), ("lensFlare", "medium")]
        {
            assert!(!e.set(key, value), "{key}={value}");
        }
        assert_eq!(e, Effects::default());
        assert_eq!(e.get("glitter"), None);
        // Every key names its own field.
        for key in Effects::KEYS {
            let mut one = Effects::all(Quality::Off);
            assert!(one.set(key, "high") || one.set(key, "on"), "{key}");
            let changed = Effects::KEYS.iter().filter(|&&k| one.get(k) != Effects::all(Quality::Off).get(k)).count();
            assert_eq!(changed, 1, "{key}");
        }
    }

    /// The first eight keep Medium and on, round 2's effects that cost
    /// little start on, and the ones that change the picture's character
    /// start off.
    #[test]
    fn the_defaults_follow_the_settings_table() {
        let e = Effects::default();
        let values: Vec<_> = Effects::KEYS.iter().map(|&k| e.get(k).unwrap()).collect();
        assert_eq!(
            values,
            [
                "medium", "medium", "medium", "medium", "medium", "on", "on", "on", "medium", "medium", "medium", "on",
                "on", "on", "on", "on", "on", "off", "off", "off", "off", "off",
            ]
        );
    }

    #[test]
    fn the_command_line_takes_a_level_then_exceptions() {
        assert_eq!(Effects::parse("off"), Ok(Effects::all(Quality::Off)));
        assert_eq!(Effects::parse("high"), Ok(Effects::all(Quality::High)));
        let only = Effects::parse("off, bloom=high,wavingPlants=on").unwrap();
        assert_eq!(only, Effects { bloom: Quality::High, foliage: true, ..Effects::all(Quality::Off) });
        assert_eq!(Effects::parse("bloom=off").unwrap(), Effects { bloom: Quality::Off, ..Default::default() });
        assert_eq!(
            Effects::parse("temporalSmoothing=high,lensFlare=on").unwrap(),
            Effects { temporal: Quality::High, lens_flare: true, ..Default::default() }
        );
        for bad in ["", "max", "bloom", "bloom=max", "bloom=off,high", "glitter=on"] {
            assert!(Effects::parse(bad).unwrap_err().contains("ambientOcclusion"), "{bad}");
        }
    }

    /// Off, Default and High set every effect but the camera's four, which
    /// keep the player's choice, and a mixture matches no preset.
    #[test]
    fn presets_leave_the_camera_alone() {
        let camera = Effects {
            motion_blur: Quality::High,
            depth_of_field: Quality::Medium,
            lens_flare: true,
            color_grading: Quality::High,
            ..Effects::default()
        };
        assert_eq!(camera.preset(), Some(Preset::Default));
        assert_eq!(Effects::default().preset(), Some(Preset::Default));
        let mut e = camera;
        for preset in [Preset::High, Preset::Off, Preset::Default] {
            e = e.with_preset(e.preset().unwrap().next());
            assert_eq!(e.preset(), Some(preset));
            for key in Effects::CAMERA {
                assert_eq!(e.get(key), camera.get(key), "{preset:?} changed {key}");
            }
        }
        let high = camera.with_preset(Preset::High);
        assert_eq!(high, Effects { depth_of_field: Quality::Medium, ..Effects::all(Quality::High) });
        assert_eq!(high.temporal, Quality::High);
        assert_eq!(camera.with_preset(Preset::Off).ambient_occlusion, Quality::Off);
        assert!(!camera.with_preset(Preset::Off).dynamic_lights);
        assert_eq!(Effects { bloom: Quality::High, ..Effects::default() }.preset(), None);
        assert_eq!(Effects { temporal: Quality::Medium, ..Effects::all(Quality::High) }.preset(), None);
    }
}
