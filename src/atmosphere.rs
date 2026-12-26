//! Java 26.3's fog, sky colours and clouds (v0.18 Track 8), as plain data
//! and functions the renderer and tests share.
//!
//! Java keeps these in environment attributes: the dimension type sets a
//! base value, the biomes around the camera override it (blended with
//! `GaussianSampler` weights), the dimension's day timeline multiplies it,
//! and the rain and thunder layers modify it (`EnvironmentAttributeSystem`).
//! `FogRenderer` then picks the first applicable fog environment (lava,
//! powder snow, blindness, darkness, water, atmospheric) for distances and
//! colour. Shaders fog each vertex by the larger of a linear environmental
//! fog on spherical distance and a linear render-distance fog on cylindrical
//! distance (`fog.glsl`). `tests/fixtures/java/26.3/atmosphere.json`, from
//! `tools/extract_java_atmosphere_fixtures.py`, holds Java's numbers and
//! `tests/atmosphere.rs` checks these tables and results against it.
//!
//! Colours here are sRGB values in 0..1, as Java's floats carry them; Java
//! blends them without linearising, and so does this module. [`linear`]
//! converts one for the sRGB render target.
//!
//! Nothing here touches gameplay light: spawning and detection read the
//! world's light levels, never these colours or distances.

use crate::world::biome::Biome;
use crate::world::nether_biome::NetherBiome;
use crate::world::terrain::Dimension;

pub mod clouds;

/// An sRGB colour, 0..1 per channel.
pub type Rgb = [f32; 3];
/// An sRGB colour with alpha, `[r, g, b, a]`.
pub type Rgba = [f32; 4];

/// `0xRRGGBB` as sRGB floats (Java's `ARGB.vector3fFromRGB24`).
pub const fn rgb(hex: u32) -> Rgb {
    [((hex >> 16) & 255) as f32 / 255.0, ((hex >> 8) & 255) as f32 / 255.0, (hex & 255) as f32 / 255.0]
}

/// `0xAARRGGBB` as sRGB floats with alpha.
pub const fn argb(hex: u32) -> Rgba {
    let [r, g, b] = rgb(hex);
    [r, g, b, (hex >> 24) as f32 / 255.0]
}

/// An sRGB colour as the linear value the sRGB target encodes back to it,
/// with the exact sRGB transfer function (the target's own), so a colour
/// drawn unchanged shows Java's value byte for byte. The shaders' fog and
/// sky blends invert it exactly (`to_srgb`/`from_srgb`).
pub fn linear(c: Rgb) -> Rgb {
    c.map(|v| {
        let v = v.max(0.0);
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    })
}

/// What the sRGB target stores for a linear colour (its encode).
pub fn encode(c: Rgb) -> Rgb {
    c.map(|v| {
        let v = v.max(0.0);
        if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
    })
}

/// The bytes on screen for a pixel drawn in fog colour `c` (an sRGB value):
/// through [`linear`] to the renderer and the target's encode back.
pub fn screen_rgb8(c: Rgb) -> [u8; 3] {
    encode(linear(c)).map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn lerp(t: f32, a: f32, b: f32) -> f32 {
    a + (b - a) * t
}

fn lerp3(t: f32, a: Rgb, b: Rgb) -> Rgb {
    std::array::from_fn(|i| lerp(t, a[i], b[i]))
}

fn lerp4(t: f32, a: Rgba, b: Rgba) -> Rgba {
    std::array::from_fn(|i| lerp(t, a[i], b[i]))
}

fn mul3(a: Rgb, b: Rgb) -> Rgb {
    std::array::from_fn(|i| a[i] * b[i])
}

fn mul4(a: Rgba, b: Rgba) -> Rgba {
    std::array::from_fn(|i| a[i] * b[i])
}

/// Java's `ARGB.greyscale` weights.
fn grey(c: Rgb) -> f32 {
    c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11
}

/// `ColorModifier.BLEND_TO_GRAY`: toward the colour's grey times `brightness`.
fn blend_to_gray(c: Rgb, brightness: f32, factor: f32) -> Rgb {
    lerp3(factor, c, [grey(c) * brightness; 3])
}

fn blend_to_gray4(c: Rgba, brightness: f32, factor: f32) -> Rgba {
    let [r, g, b] = blend_to_gray([c[0], c[1], c[2]], brightness, factor);
    [r, g, b, c[3]]
}

// ------------------------------------------------------------------ biomes

/// A biome's visual attributes; `None` keeps the dimension's value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BiomeVisuals {
    pub sky_color: Option<u32>,
    pub fog_color: Option<u32>,
    pub water_fog_color: Option<u32>,
    /// `visual/water_fog_end_distance` multiplier (swamps 0.85).
    pub water_fog_end_multiplier: f32,
    /// `has_precipitation`: rain fog is halved where it never rains.
    pub precipitation: bool,
}

/// One biome's row: id, sky, fog and water fog colours, water fog end
/// multiplier and precipitation.
pub type BiomeRow = (&'static str, Option<u32>, Option<u32>, Option<u32>, f32, bool);

/// Every Java 26.3 biome's visual attributes, by id, and Java 26.4's ice
/// caves (v1.9 Track 5). Generated from the fixtures; `tests/atmosphere.rs`
/// checks they still match (the ice caves against
/// `fixtures/java/26.4/ice_caves.json`).
pub const BIOMES: [BiomeRow; 68] = [
    ("badlands", Some(0x6EB1FF), None, None, 1.0, false),
    ("bamboo_jungle", Some(0x77A8FF), None, None, 1.0, true),
    ("basalt_deltas", None, Some(0x685F70), None, 1.0, false),
    ("beach", Some(0x78A7FF), None, None, 1.0, true),
    ("birch_forest", Some(0x7AA5FF), None, None, 1.0, true),
    ("cherry_grove", Some(0x7BA4FF), None, Some(0x5DB7EF), 1.0, true),
    ("cold_ocean", Some(0x7BA4FF), None, None, 1.0, true),
    ("crimson_forest", None, Some(0x330303), None, 1.0, false),
    ("dappled_forest", Some(0x7CA3FF), Some(0xCCD8E2), Some(0x375154), 1.0, true),
    ("dark_forest", Some(0x79A6FF), None, None, 1.0, true),
    ("deep_cold_ocean", Some(0x7BA4FF), None, None, 1.0, true),
    ("deep_dark", Some(0x78A7FF), None, None, 1.0, true),
    ("deep_frozen_ocean", Some(0x7BA4FF), None, None, 1.0, true),
    ("deep_lukewarm_ocean", Some(0x7BA4FF), None, Some(0x041633), 1.0, true),
    ("deep_ocean", Some(0x7BA4FF), None, None, 1.0, true),
    ("desert", Some(0x6EB1FF), None, None, 1.0, false),
    ("dripstone_caves", Some(0x78A7FF), None, None, 1.0, true),
    ("end_barrens", None, None, None, 1.0, false),
    ("end_highlands", None, None, None, 1.0, false),
    ("end_midlands", None, None, None, 1.0, false),
    ("eroded_badlands", Some(0x6EB1FF), None, None, 1.0, false),
    ("flower_forest", Some(0x79A6FF), None, None, 1.0, true),
    ("forest", Some(0x79A6FF), None, None, 1.0, true),
    ("frozen_ocean", Some(0x7FA1FF), None, None, 1.0, true),
    ("frozen_peaks", Some(0x859DFF), None, None, 1.0, true),
    ("frozen_river", Some(0x7FA1FF), None, None, 1.0, true),
    ("grove", Some(0x81A0FF), None, None, 1.0, true),
    ("ice_caves", Some(0x7FA1FF), Some(0x14559B), Some(0x14559B), 1.0, true),
    ("ice_spikes", Some(0x7FA1FF), None, None, 1.0, true),
    ("jagged_peaks", Some(0x859DFF), None, None, 1.0, true),
    ("jungle", Some(0x77A8FF), None, None, 1.0, true),
    ("lukewarm_ocean", Some(0x7BA4FF), None, Some(0x041633), 1.0, true),
    ("lush_caves", Some(0x7BA4FF), None, None, 1.0, true),
    ("mangrove_swamp", Some(0x78A7FF), Some(0xC0D8FF), Some(0x4D7A60), 0.85, true),
    ("meadow", Some(0x7BA4FF), None, None, 1.0, true),
    ("mushroom_fields", Some(0x77A8FF), None, None, 1.0, true),
    ("nether_wastes", None, Some(0x330808), None, 1.0, false),
    ("ocean", Some(0x7BA4FF), None, None, 1.0, true),
    ("old_growth_birch_forest", Some(0x7AA5FF), None, None, 1.0, true),
    ("old_growth_pine_taiga", Some(0x7CA3FF), None, None, 1.0, true),
    ("old_growth_spruce_taiga", Some(0x7DA3FF), None, None, 1.0, true),
    ("pale_garden", Some(0xB9B9B9), Some(0x817770), Some(0x556980), 1.0, true),
    ("plains", Some(0x78A7FF), None, None, 1.0, true),
    ("river", Some(0x7BA4FF), None, None, 1.0, true),
    ("savanna", Some(0x6EB1FF), None, None, 1.0, false),
    ("savanna_plateau", Some(0x6EB1FF), None, None, 1.0, false),
    ("small_end_islands", None, None, None, 1.0, false),
    ("snowy_beach", Some(0x7FA1FF), None, None, 1.0, true),
    ("snowy_plains", Some(0x7FA1FF), None, None, 1.0, true),
    ("snowy_slopes", Some(0x829FFF), None, None, 1.0, true),
    ("snowy_taiga", Some(0x839EFF), None, None, 1.0, true),
    ("soul_sand_valley", None, Some(0x1B4745), None, 1.0, false),
    ("sparse_jungle", Some(0x77A8FF), None, None, 1.0, true),
    ("stony_peaks", Some(0x76A8FF), None, None, 1.0, true),
    ("stony_shore", Some(0x7DA2FF), None, None, 1.0, true),
    ("sulfur_caves", Some(0x78A7FF), Some(0x8CB831), Some(0x17543C), 1.0, true),
    ("sunflower_plains", Some(0x78A7FF), None, None, 1.0, true),
    ("swamp", Some(0x78A7FF), None, Some(0x232317), 0.85, true),
    ("taiga", Some(0x7DA3FF), None, None, 1.0, true),
    ("the_end", None, None, None, 1.0, false),
    ("the_void", Some(0x7BA4FF), None, None, 1.0, false),
    ("warm_ocean", Some(0x7BA4FF), None, Some(0x041F33), 1.0, true),
    ("warped_forest", None, Some(0x1A051A), None, 1.0, false),
    ("windswept_forest", Some(0x7DA2FF), None, None, 1.0, true),
    ("windswept_gravelly_hills", Some(0x7DA2FF), None, None, 1.0, true),
    ("windswept_hills", Some(0x7DA2FF), None, None, 1.0, true),
    ("windswept_savanna", Some(0x6EB1FF), None, None, 1.0, false),
    ("wooded_badlands", Some(0x6EB1FF), None, None, 1.0, false),
];

/// A Java biome's visual attributes by id, or none for an unknown id.
pub fn biome_visuals(id: &str) -> Option<BiomeVisuals> {
    BIOMES.iter().find(|b| b.0 == id).map(|&(_, sky, fog, water, multiplier, precipitation)| BiomeVisuals {
        sky_color: sky,
        fog_color: fog,
        water_fog_color: water,
        water_fog_end_multiplier: multiplier,
        precipitation,
    })
}

/// The visual attributes of a biome of the Overworld.
pub fn overworld_biome(biome: Biome) -> BiomeVisuals {
    // v1.14 Track 15: Java 26.4.1's End biomes carry the End's sky and fog
    // themselves, and so take them along. In the End the dimension has them
    // here.
    if biome.is_end() {
        let end = dimension(Dimension::End);
        return BiomeVisuals {
            sky_color: Some(end.sky_color),
            fog_color: Some(end.fog_color),
            ..biome_visuals(biome.name()).expect("an End biome")
        };
    }
    biome_visuals(biome.name()).unwrap_or(BiomeVisuals {
        sky_color: None,
        fog_color: None,
        water_fog_color: None,
        water_fog_end_multiplier: 1.0,
        precipitation: true,
    })
}

/// A Nether biome's visual attributes (its fog colour; no precipitation).
pub fn nether_biome(biome: NetherBiome) -> BiomeVisuals {
    BiomeVisuals {
        sky_color: None,
        fog_color: Some(biome.fog_rgb()),
        water_fog_color: None,
        water_fog_end_multiplier: 1.0,
        precipitation: false,
    }
}

// -------------------------------------------------------------- dimensions

/// A dimension type's visual attributes over the defaults
/// (`EnvironmentAttributes`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DimensionVisuals {
    pub sky_color: u32,
    pub fog_color: u32,
    /// `visual/cloud_color` (ARGB); alpha 0 means no clouds.
    pub cloud_color: u32,
    pub cloud_height: f32,
    pub fog_start: f32,
    pub fog_end: f32,
    /// Has the day timeline, independently of weather.
    pub day: bool,
    /// Lowest block y (void darkness starts [`void_darkness_range`] above it).
    pub min_y: f32,
    /// v1.9 Track 8: `visual/has_sky_occluder` (Java 26.4), the fog-coloured
    /// band the Overworld sky fades into below the horizon.
    pub has_sky_occluder: bool,
    // Keep floating-point overrides intact for the spatial sampler. The
    // packed colours above are the public palette used by older callers.
    visual: &'static crate::world::custom_dimension::Visuals,
}

/// Attribute defaults (`EnvironmentAttributes`).
pub const DEFAULT_FOG_START: f32 = 0.0;
pub const DEFAULT_FOG_END: f32 = 1024.0;
pub const SKY_FOG_END: f32 = 512.0;
pub const CLOUD_FOG_END: f32 = 2048.0;
pub const WATER_FOG_START: f32 = -8.0;
pub const WATER_FOG_END: f32 = 96.0;
pub const WATER_FOG_COLOR: u32 = 0x050533;
pub const CLOUD_HEIGHT: f32 = 192.33;
/// `ClientLevelData.voidDarknessOnsetRange`: how far over the bottom of a
/// dimension its air starts to darken. A Superflat world's land is that low.
pub const fn void_darkness_range(flat: bool) -> f32 {
    if flat { 1.0 } else { 32.0 }
}

pub fn dimension(d: Dimension) -> DimensionVisuals {
    let visual = d.visuals();
    let pack = |rgba: Rgba| {
        let [r, g, b, a] = rgba.map(|x| (x * 255.0).round() as u8);
        u32::from_be_bytes([a, r, g, b])
    };
    let color = |[r, g, b]: Rgb| pack([r, g, b, 0.0]);
    DimensionVisuals {
        sky_color: color(visual.sky_color),
        fog_color: color(visual.fog_color),
        cloud_color: pack(visual.cloud_color),
        cloud_height: visual.cloud_height,
        fog_start: visual.fog_start,
        fog_end: visual.fog_end,
        day: d.has_day_timeline(),
        min_y: d.min_y() as f32,
        has_sky_occluder: visual.has_sky_occluder && d.skybox() == Dimension::Overworld,
        visual,
    }
}

// ----------------------------------------------------------- day timeline

/// The Overworld day timeline's period.
pub const DAY_TICKS: f64 = 24000.0;

/// `visual/fog_color` multipliers (`timeline/day.json`).
pub const DAY_FOG: [(u32, u32); 4] = [(133, 0xFFFFFF), (11867, 0xFFFFFF), (13670, 0x0F0F16), (22330, 0x0F0F16)];
/// `visual/sky_color` multipliers.
pub const DAY_SKY: [(u32, u32); 4] = [(133, 0xFFFFFF), (11867, 0xFFFFFF), (13670, 0x000000), (22330, 0x000000)];
/// `visual/cloud_color` multipliers (ARGB).
pub const DAY_CLOUD: [(u32, u32); 4] =
    [(133, 0xFFFFFFFF), (11867, 0xFFFFFFFF), (13670, 0xFF191926), (22330, 0xFF191926)];
/// `visual/sky_light_color` multipliers.
pub const DAY_SKY_LIGHT_COLOR: [(u32, u32); 4] =
    [(730, 0xFFFFFF), (11270, 0xFFFFFF), (13140, 0x7A7AFF), (22860, 0x7A7AFF)];
/// `visual/sky_light_factor` multipliers.
pub const DAY_SKY_LIGHT_FACTOR: [(u32, f32); 4] = [(730, 1.0), (11270, 1.0), (13140, 0.24), (22860, 0.24)];
/// `visual/sunrise_sunset_color` (ARGB, overriding the default transparent black).
pub const DAY_SUNRISE: [(u32, u32); 32] = [
    (71, 0x5FEFA333),
    (310, 0x29F5BA33),
    (565, 0x06FBD433),
    (730, 0x00FFE533),
    (11270, 0x00FFE533),
    (11397, 0x04FCD833),
    (11522, 0x0FF9CB33),
    (11690, 0x29F5BA33),
    (11929, 0x5FEFA333),
    (12243, 0xB1E78733),
    (12358, 0xCCE47E33),
    (12512, 0xE9E07233),
    (12613, 0xF6DD6B33),
    (12732, 0xFEDA6333),
    (12841, 0xFED75C33),
    (13035, 0xECD25133),
    (13252, 0xC1CC4733),
    (13775, 0x36BE3733),
    (13888, 0x1FBB3533),
    (14039, 0x09B73333),
    (14192, 0x00B33333),
    (21807, 0x00B23333),
    (21961, 0x09B73333),
    (22112, 0x1FBB3533),
    (22225, 0x36BE3733),
    (22748, 0xC1CC4733),
    (22965, 0xECD25133),
    (23159, 0xFED75C33),
    (23272, 0xFEDA6333),
    (23488, 0xE9E07233),
    (23642, 0xCCE47E33),
    (23757, 0xB1E78733),
];

/// `KeyframeTrackSampler.sample` for a looping linear track: the segment
/// containing `ticks` (wrapped into the period), lerped.
pub fn sample<T: Copy>(keys: &[(u32, T)], ticks: f64, lerp: impl Fn(f32, T, T) -> T) -> T {
    let t = ticks.rem_euclid(DAY_TICKS);
    let n = keys.len();
    let (first, last) = (keys[0], keys[n - 1]);
    // Segments: last-period -> first, each pair, last -> first+period.
    let segment = |from: (f64, T), to: (f64, T)| {
        if t <= from.0 {
            from.1
        } else if t >= to.0 {
            to.1
        } else {
            lerp(((t - from.0) / (to.0 - from.0)) as f32, from.1, to.1)
        }
    };
    if t < f64::from(first.0) {
        return segment((f64::from(last.0) - DAY_TICKS, last.1), (f64::from(first.0), first.1));
    }
    for pair in keys.windows(2) {
        if t < f64::from(pair[1].0) {
            return segment((f64::from(pair[0].0), pair[0].1), (f64::from(pair[1].0), pair[1].1));
        }
    }
    segment((f64::from(last.0), last.1), (f64::from(first.0) + DAY_TICKS, first.1))
}

fn day_rgb<const N: usize>(keys: &[(u32, u32); N], ticks: f64) -> Rgb {
    sample(&keys.map(|(t, c)| (t, rgb(c))), ticks, lerp3)
}

fn day_argb<const N: usize>(keys: &[(u32, u32); N], ticks: f64) -> Rgba {
    sample(&keys.map(|(t, c)| (t, argb(c))), ticks, lerp4)
}

// ----------------------------------------------------------------- weather

/// Rain and thunder levels as Java's `Level.getRainLevel` and
/// `getThunderLevel` give them (thunder is already scaled by rain).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Weather {
    pub rain: f32,
    pub thunder: f32,
}

impl Weather {
    /// `WeatherAttributes`' layer: rain at (rain - thunder), then thunder.
    fn apply<T: Copy>(
        self,
        value: T,
        rain: impl Fn(T) -> T,
        thunder: impl Fn(T) -> T,
        lerp: impl Fn(f32, T, T) -> T,
    ) -> T {
        let rain_level = self.rain - self.thunder;
        let mut v = value;
        if rain_level > 0.0 {
            v = lerp(rain_level, v, rain(v));
        }
        if self.thunder > 0.0 {
            v = lerp(self.thunder, v, thunder(v));
        }
        v
    }

    pub fn sky(self, c: Rgb) -> Rgb {
        self.apply(c, |c| blend_to_gray(c, 0.6, 0.75), |c| blend_to_gray(c, 0.24, 0.94), lerp3)
    }

    pub fn fog(self, c: Rgb) -> Rgb {
        self.apply(c, |c| mul3(c, [0.5, 0.5, 0.6]), |c| mul3(c, [0.25, 0.25, 0.3]), lerp3)
    }

    pub fn cloud(self, c: Rgba) -> Rgba {
        self.apply(c, |c| blend_to_gray4(c, 0.24, 0.5), |c| blend_to_gray4(c, 0.095, 0.94), lerp4)
    }

    pub fn sunrise(self, c: Rgba) -> Rgba {
        self.apply(c, |c| mul4(c, [0.5, 0.5, 0.6, 1.0]), |c| mul4(c, [0.25, 0.25, 0.3, 1.0]), lerp4)
    }

    /// `visual/sky_light_factor`: alpha-blended toward 0.24.
    pub fn sky_light_factor(self, f: f32) -> f32 {
        self.apply(f, |f| lerp(0.3125, f, 0.24), |f| lerp(0.527_343_75, f, 0.24), lerp)
    }

    /// `visual/sky_light_color`: alpha-blended toward the night colour.
    pub fn sky_light_color(self, c: Rgb) -> Rgb {
        let night = rgb(0x7A7AFF);
        self.apply(c, |c| lerp3(0.3125, c, night), |c| lerp3(0.527_343_75, c, night), lerp3)
    }

    /// `AtmosphericFogEnvironment.applyWeatherDarken`, applied to the sky
    /// colour again before it tints the fog.
    fn darken(self, c: Rgb) -> Rgb {
        let mut c = c;
        if self.rain > 0.0 {
            let (rg, b) = (1.0 - self.rain * 0.5, 1.0 - self.rain * 0.4);
            c = [c[0] * rg, c[1] * rg, c[2] * b];
        }
        if self.thunder > 0.0 {
            c = c.map(|v| v * (1.0 - self.thunder * 0.5));
        }
        c
    }
}

// --------------------------------------------------------------- the sky

/// The camera's blended biome values: sky, fog and water fog colours and
/// the water fog end multiplier, each already resolved against the
/// dimension (a biome without the attribute contributes the dimension's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Local {
    pub sky: Rgb,
    pub fog: Rgb,
    pub water_fog: Rgb,
    pub water_fog_end_multiplier: f32,
}

impl Local {
    /// One biome's values over its dimension's.
    pub fn resolve(d: DimensionVisuals, b: BiomeVisuals) -> Self {
        Self {
            sky: b.sky_color.map_or(d.visual.sky_color, rgb),
            fog: b.fog_color.map_or(d.visual.fog_color, rgb),
            water_fog: b.water_fog_color.map_or(d.visual.water_fog_color, rgb),
            water_fog_end_multiplier: b.water_fog_end_multiplier,
        }
    }
}

/// Java's spatial blend of biome attributes: the 6 x 6 quart columns
/// around `(camera - 2) / 4` with weights 1, 4, 6, 4, 1
/// (`CubicSampler.gaussianSampleVec3`), kept until the camera crosses into another quart.
#[derive(Default)]
pub struct Sampler {
    cell: Option<(i32, i32)>,
    values: Vec<Local>,
}

impl Sampler {
    const KERNEL: [f64; 7] = [0.0, 1.0, 4.0, 6.0, 4.0, 1.0, 0.0];

    /// `local(qx, qz)` gives a quart column's resolved values.
    pub fn sample(&mut self, x: f64, z: f64, local: impl Fn(i32, i32) -> Local) -> Local {
        let (px, pz) = ((x - 2.0) * 0.25, (z - 2.0) * 0.25);
        let cell = (px.floor() as i32, pz.floor() as i32);
        if self.cell != Some(cell) || self.values.len() != 36 {
            self.cell = Some(cell);
            self.values = (0..36).map(|i| local(cell.0 - 2 + (i % 6), cell.1 - 2 + (i / 6))).collect();
        }
        let (fx, fz) = (px - f64::from(cell.0), pz - f64::from(cell.1));
        let weight = |f: f64, l: usize| Self::KERNEL[l + 1] + (Self::KERNEL[l] - Self::KERNEL[l + 1]) * f;
        let (mut total, mut sum) = (0.0f64, [0.0f64; 10]);
        for (i, v) in self.values.iter().enumerate() {
            let w = weight(fx, i % 6) * weight(fz, i / 6);
            total += w;
            let flat = [
                v.sky[0],
                v.sky[1],
                v.sky[2],
                v.fog[0],
                v.fog[1],
                v.fog[2],
                v.water_fog[0],
                v.water_fog[1],
                v.water_fog[2],
                v.water_fog_end_multiplier,
            ];
            for (s, f) in sum.iter_mut().zip(flat) {
                *s += f64::from(f) * w;
            }
        }
        let s = sum.map(|v| (v / total) as f32);
        Local {
            sky: [s[0], s[1], s[2]],
            fog: [s[3], s[4], s[5]],
            water_fog: [s[6], s[7], s[8]],
            water_fog_end_multiplier: s[9],
        }
    }
}

/// What the eye is inside (`Camera.getFluidInCamera`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Medium {
    #[default]
    Air,
    Water,
    Lava,
    PowderSnow,
}

/// Everything about the camera Java's fog reads.
#[derive(Clone, Copy, Debug)]
pub struct Eye {
    pub dimension: Dimension,
    /// The world is a Superflat one (in every dimension).
    pub flat: bool,
    /// Blended biome values at the camera.
    pub local: Local,
    /// The biome at the camera block has precipitation.
    pub precipitation: bool,
    /// Day timeline ticks (0 sunrise, 6000 noon).
    pub day_ticks: f64,
    pub weather: Weather,
    /// A lightning flash is lighting the sky (and Hide Sky Flashes is off).
    pub sky_flash: bool,
    /// Render distance in blocks (Java's chunks x 16).
    pub render_distance: f32,
    /// Cloud Distance in Java chunks.
    pub cloud_range: u32,
    /// Sky light at the camera block, 0..15 (rain fog needs open sky).
    pub sky_light: u8,
    pub camera_y: f32,
    /// The camera's horizontal look direction's x (east) component.
    pub forward_x: f32,
    pub medium: Medium,
    pub spectator: bool,
    pub fire_resistance: bool,
    /// Blindness ticks left (`None` without the effect; `u32::MAX` infinite).
    pub blindness: Option<u32>,
    /// Darkness's blend factor 0..1 (`None` without the effect).
    pub darkness: Option<f32>,
    /// Night vision scale 0..1 (0 without the effect, or with Darkness).
    pub night_vision: f32,
    /// `LocalPlayer.getWaterVision`, 0..1.
    pub water_vision: f32,
    /// v1.0 R15b: `GameRenderer.bossOverlayWorldDarkening` (a Wither's
    /// boss bar), 0..1 ([`LightmapClock::boss_darkening`]).
    pub boss_darkening: f32,
}

/// The fog for one eye, as `FogData` plus the sky colours the sky shader
/// needs. Colours are sRGB.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fog {
    pub color: Rgb,
    /// The sky's colour overhead (black below the horizon in the Nether
    /// and End, which draw no sky).
    pub sky: Rgb,
    /// Sunrise/sunset glow colour and strength.
    pub sunrise: Rgba,
    pub environmental_start: f32,
    pub environmental_end: f32,
    pub render_distance_start: f32,
    pub render_distance_end: f32,
    pub sky_end: f32,
    pub cloud_end: f32,
    /// v1.9 Track 8: the sky occluder's start and end angles in degrees
    /// above the horizon ([`sky_occluder`]); `None` where the dimension
    /// has none.
    pub sky_occluder: Option<[f32; 2]>,
}

/// v1.9 Track 8: Java 26.4's sky occluder angles (`SkyRenderer.extractRenderState`):
/// the occluder is opaque below `end` degrees and clear above `start`.
/// Java tests the player's eye against the level's minimum y; VoxelCraft
/// passes the camera's y.
pub fn sky_occluder(eye: &Eye) -> Option<[f32; 2]> {
    let d = dimension(eye.dimension);
    if !d.has_sky_occluder {
        None
    } else if eye.camera_y < d.min_y {
        Some([15.0, 10.0])
    } else if eye.medium == Medium::Water {
        Some([40.0, 20.0])
    } else {
        Some([-1.0, -8.0])
    }
}

impl Fog {
    /// `fog.glsl`'s `total_fog_value` for a camera-relative position.
    pub fn value(&self, rel: [f32; 3]) -> f32 {
        let linear = |d: f32, start: f32, end: f32| {
            if d <= start {
                0.0
            } else if d >= end {
                1.0
            } else {
                (d - start) / (end - start)
            }
        };
        let spherical = (rel[0] * rel[0] + rel[1] * rel[1] + rel[2] * rel[2]).sqrt();
        let cylindrical = (rel[0] * rel[0] + rel[2] * rel[2]).sqrt().max(rel[1].abs());
        linear(spherical, self.environmental_start, self.environmental_end).max(linear(
            cylindrical,
            self.render_distance_start,
            self.render_distance_end,
        ))
    }

    /// The farthest a vertex can still show through the fog: Java draws
    /// nothing past this, so culling there changes nothing.
    pub fn end(&self) -> f32 {
        self.environmental_end.min(self.render_distance_end * std::f32::consts::SQRT_2)
    }
}

/// The smoothed rain fog (`AtmosphericFogEnvironment.rainFogMultiplier`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RainFog(pub f32);

impl RainFog {
    /// Moves toward this eye's target over `ticks` game ticks.
    pub fn update(&mut self, eye: &Eye, ticks: f32) {
        let open = ((f32::from(eye.sky_light) - 8.0) / 7.0).clamp(0.0, 1.0);
        let target = eye.weather_layer().rain * open * if eye.precipitation { 1.0 } else { 0.5 };
        self.0 += (target - self.0) * (ticks * 0.2).min(1.0);
    }
}

impl Eye {
    fn weather_layer(&self) -> Weather {
        if self.dimension.can_have_weather() { self.weather } else { Weather::default() }
    }

    fn lightning(&self) -> bool {
        self.sky_flash && self.dimension.can_have_weather()
    }
}

/// The sky colour overhead (`visual/sky_color` through its layers), with a
/// lightning flash lerped in.
pub fn sky_color(eye: &Eye) -> Rgb {
    let mut sky = eye.local.sky;
    if eye.dimension.has_day_timeline() {
        sky = mul3(sky, day_rgb(&DAY_SKY, eye.day_ticks));
    }
    let sky = eye.weather_layer().sky(sky);
    if eye.lightning() { lerp3(0.22, sky, [0.8, 0.8, 1.0]) } else { sky }
}

/// `visual/sky_light_factor` and `visual/sky_light_color` for the lightmap.
pub fn sky_light(eye: &Eye) -> (f32, Rgb) {
    let visual = eye.dimension.visuals();
    let (mut factor, mut color) = (visual.sky_light_factor, visual.sky_light_color);
    if eye.dimension.has_day_timeline() {
        factor *= sample(&DAY_SKY_LIGHT_FACTOR, eye.day_ticks, lerp);
        color = mul3(color, day_rgb(&DAY_SKY_LIGHT_COLOR, eye.day_ticks));
    }
    let weather = eye.weather_layer();
    factor = if eye.lightning() { 1.0 } else { weather.sky_light_factor(factor).clamp(0.0, 1.0) };
    (factor, weather.sky_light_color(color))
}

/// The cloud colour (`visual/cloud_color` through its layers). Alpha 0 means
/// Java draws no clouds.
pub fn cloud_color(eye: &Eye) -> Rgba {
    let mut color = eye.dimension.visuals().cloud_color;
    if eye.dimension.has_day_timeline() {
        color = mul4(color, day_argb(&DAY_CLOUD, eye.day_ticks));
    }
    eye.weather_layer().cloud(color)
}

/// Independent rotations for the Overworld skybox. The star rotation is
/// the direction of its north pole in the same plane as the sun and moon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Celestials {
    pub sun: [f32; 3],
    pub moon: [f32; 3],
    pub phase: u8,
    pub stars: [f32; 2],
    pub brightness: f32,
}

/// The day timeline overrides the three angles but only raises the star
/// brightness. The moon timeline sets just the phase.
pub fn celestials(d: Dimension, ticks: u32, day: i64, weather: Weather) -> Celestials {
    const STARS: [(u32, f32); 12] = [
        (92, 0.037),
        (627, 0.0),
        (11373, 0.0),
        (11732, 0.016),
        (11959, 0.044),
        (12399, 0.143),
        (12729, 0.258),
        (13228, 0.5),
        (22772, 0.5),
        (23032, 0.364),
        (23356, 0.225),
        (23758, 0.101),
    ];
    let v = d.visuals();
    let sun = d.visual_sun_angle(ticks);
    let mut brightness = v.star_brightness;
    let (moon, stars) = if d.has_day_timeline() {
        brightness = brightness.max(sample(&STARS, f64::from(ticks), lerp));
        (sun + 180.0, sun)
    } else {
        (v.moon_angle, v.star_angle)
    };
    if d.can_have_weather() {
        brightness = weather.apply(brightness, |_| 0.0, |_| 0.0, lerp);
    }
    let direction = |degrees: f32| {
        let (s, c) = degrees.to_radians().sin_cos();
        [-s, c, 0.0]
    };
    let [x, y, _] = direction(stars);
    Celestials {
        sun: direction(sun),
        moon: direction(moon),
        phase: d.visual_moon_phase(day),
        stars: [x, y],
        brightness: brightness.clamp(0.0, 1.0),
    }
}

/// `FogRenderer.setupFog` and `computeFogColor` for `eye`, with the rain
/// fog state already updated.
pub fn fog(eye: &Eye, rain_fog: RainFog) -> Fog {
    let d = dimension(eye.dimension);
    let rd = eye.render_distance;
    let chunks = (rd / 16.0).floor();
    let sky = sky_color(eye);
    let mut sunrise = [0.0; 4];
    let weather = eye.weather_layer();

    // Colour source: the first applicable environment that provides one.
    let base = match eye.medium {
        Medium::Lava => rgb(0x991900),
        Medium::PowderSnow => rgb(0x9FBBCC),
        Medium::Water => eye.local.water_fog,
        Medium::Air => {
            let mut fog = eye.local.fog;
            sunrise = d.visual.sunrise;
            if d.day {
                fog = mul3(fog, day_rgb(&DAY_FOG, eye.day_ticks));
                sunrise = day_argb(&DAY_SUNRISE, eye.day_ticks);
            }
            sunrise = weather.sunrise(sunrise);
            fog = weather.fog(fog);
            if chunks >= 4.0 {
                // The sun sets in the west (-x) after noon and rises in the east.
                let sin = if d.day { day_sun_angle_sin(eye.day_ticks) } else { d.visual.sun_angle.to_radians().sin() };
                let sun_x = if sin > 0.0 { -1.0 } else { 1.0 };
                let facing = eye.forward_x * sun_x;
                if facing > 0.0 && sunrise[3] > 0.0 {
                    fog = lerp3(facing * sunrise[3], fog, [sunrise[0], sunrise[1], sunrise[2]]);
                }
            }
            let dark_sky = weather.darken(sky);
            let sky_fog_end = (d.visual.sky_fog_end / 16.0).min(chunks);
            let mix = 1.0 - lerp((sky_fog_end / 32.0).clamp(0.0, 1.0), 0.25, 1.0).powf(0.25);
            lerp3(mix, fog, dark_sky)
        }
    };
    // Void darkness, then the darkness-modifying effect (Blindness first).
    let void = void_darkness_range(eye.flat);
    let mut darkness = ((void + d.min_y - eye.camera_y) / void).clamp(0.0, 1.0);
    if let Some(ticks) = eye.blindness {
        darkness = if ticks <= 19 { (ticks as f32 / 20.0).max(darkness) } else { 1.0 };
    } else if let Some(blend) = eye.darkness {
        darkness = blend.max(darkness);
    }
    let mut color = base;
    if darkness > 0.0 && !matches!(eye.medium, Medium::Lava | Medium::PowderSnow) {
        let b = (1.0 - darkness) * (1.0 - darkness);
        color = color.map(|c| c * b);
    }
    // v1.0 R15b: `darkenWorldAmount`, a Wither's boss bar.
    if eye.boss_darkening > 0.0 {
        let a = eye.boss_darkening;
        color =
            [lerp(a, color[0], color[0] * 0.7), lerp(a, color[1], color[1] * 0.6), lerp(a, color[2], color[2] * 0.6)];
    }
    let brighten = match eye.medium {
        Medium::Water => eye.water_vision,
        _ => eye.night_vision,
    };
    if color.iter().all(|&c| c != 0.0) {
        let scale = 1.0 / color[0].max(color[1]).max(color[2]);
        color = color.map(|c| lerp(brighten, c, c * scale));
    }

    // Distances: the first applicable environment.
    let (start, end, sky_end, cloud_end);
    let spectator_fog = |near_end: f32| if eye.spectator { (-8.0, rd * 0.5) } else { (0.0, near_end) };
    match eye.medium {
        Medium::Lava => {
            (start, end) = if eye.spectator {
                (-8.0, rd * 0.5)
            } else if eye.fire_resistance {
                (0.0, 5.0)
            } else {
                (0.25, 1.0)
            };
            (sky_end, cloud_end) = (end, end);
        }
        Medium::PowderSnow => {
            (start, end) = spectator_fog(2.0);
            (sky_end, cloud_end) = (end, end);
        }
        _ if eye.blindness.is_some() || eye.darkness.is_some() => {
            // Blindness and Darkness take the distances whatever the fluid.
            (start, end, sky_end, cloud_end) = if let Some(ticks) = eye.blindness {
                let dist = if ticks == u32::MAX { 5.0 } else { lerp((ticks as f32 / 20.0).min(1.0), rd, 5.0) };
                (dist * 0.25, dist, dist * 0.8, dist * 0.8)
            } else {
                let dist = lerp(eye.darkness.unwrap_or(0.0), rd, 15.0);
                (dist * 0.75, dist, dist, dist)
            };
        }
        Medium::Water => {
            start = d.visual.water_fog_start;
            end = d.visual.water_fog_end * eye.local.water_fog_end_multiplier * eye.water_vision.max(0.25);
            (sky_end, cloud_end) = (end, end);
        }
        Medium::Air => {
            start = d.fog_start - 160.0 * rain_fog.0;
            end = (d.fog_end.min(96.0)).max(d.fog_end - 256.0 * rain_fog.0);
            sky_end = rd.min(d.visual.sky_fog_end);
            cloud_end = (eye.cloud_range as f32 * 16.0).min(d.visual.cloud_fog_end);
        }
    }
    let span = (rd / 10.0).clamp(4.0, 64.0);
    Fog {
        color,
        sky,
        sunrise,
        environmental_start: start,
        environmental_end: end,
        render_distance_start: rd - span,
        render_distance_end: rd,
        sky_end,
        cloud_end,
        sky_occluder: sky_occluder(eye),
    }
}

/// The sign of `sin(visual/sun_angle)`: the day timeline turns the sun from
/// 0 degrees at noon through 360, so it is positive from noon to midnight.
fn day_sun_angle_sin(ticks: f64) -> f32 {
    let t = ticks.rem_euclid(DAY_TICKS);
    if (6000.0..18000.0).contains(&t) { 1.0 } else { -1.0 }
}

/// v1.0 R15b: the client state behind Java 26.3's lightmap that isn't an
/// environment attribute: `LightmapRenderStateExtractor.blockLightFlicker`
/// and `GameRenderer.bossOverlayWorldDarkening`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LightmapClock {
    flicker: f32,
    boss: f32,
    boss_before: f32,
}

impl LightmapClock {
    /// One client tick. `LightmapRenderStateExtractor.tick` adds
    /// `(nextFloat - nextFloat) * nextFloat * nextFloat * 0.1` from its own
    /// unseeded random to the flicker and keeps 0.9 of it; `GameRenderer.tick`
    /// eases the darkening up by 0.05 while a darkening boss bar shows
    /// (`BossHealthOverlay.shouldDarkenScreen`: the Wither's), down by
    /// 0.0125 after.
    pub fn tick(&mut self, mut next_float: impl FnMut() -> f32, darken: bool) {
        let (a, b, c, d) = (next_float(), next_float(), next_float(), next_float());
        self.flicker += (a - b) * c * d * 0.1;
        self.flicker *= 0.9;
        self.boss_before = self.boss;
        if darken {
            self.boss = (self.boss + 0.05).min(1.0);
        } else if self.boss > 0.0 {
            self.boss -= 0.0125;
        }
    }

    /// `LightmapRenderState.blockFactor`: 1.4 plus the flicker.
    pub fn block_factor(&self) -> f32 {
        self.flicker + 1.4
    }

    /// `bossOverlayWorldDarkening(partial)`, the lightmap's and the fog's.
    pub fn boss_darkening(&self, partial: f32) -> f32 {
        lerp(partial, self.boss_before, self.boss)
    }
}

/// v1.0 R15b (ENV-05): Java 26.3's `EndFlashState`: every 600 ticks of the
/// End's clock a flash, its offset (0 to 200 ticks into the interval),
/// length (100 to 380, within the interval) and direction drawn from a
/// random seeded by the interval's number; its intensity rises and falls
/// as `sin` over the flash. It lights the End's sky (`SkyRenderer`) and
/// adds to the lightmap's `SkyFactor` (`LightmapRenderStateExtractor`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EndFlash {
    seed: i64,
    offset: i32,
    duration: i32,
    intensity: f32,
    old: f32,
    /// Degrees, as `xAngle` and `yAngle`.
    x_angle: f32,
    y_angle: f32,
}

impl EndFlash {
    /// `EndFlashState.tick(clockTime)`.
    pub fn tick(&mut self, clock: i64) {
        let seed = clock / 600;
        if seed != self.seed {
            let mut r = crate::enchant::JavaRandom::new(seed);
            r.next_float();
            self.offset = r.next_bounded(201);
            self.duration = r.next_bounded(380.min(600 - self.offset) - 100 + 1) + 100;
            self.x_angle = r.next_float() * 70.0 - 60.0;
            self.y_angle = r.next_float() * 360.0 - 180.0;
            self.seed = seed;
        }
        self.old = self.intensity;
        let t = clock % 600;
        self.intensity = if t >= i64::from(self.offset) && t <= i64::from(self.offset + self.duration) {
            // `Mth.sin` of a float angle (0 / 0 only before the first
            // interval's draw, where the table's index is 0).
            let angle = (t - i64::from(self.offset)) as f32 * std::f32::consts::PI / self.duration as f32;
            let angle = if angle.is_nan() { 0.0 } else { angle };
            crate::knockback::mth_sin(f64::from(angle))
        } else {
            0.0
        };
    }

    /// `getIntensity(partialTicks)`.
    pub fn intensity(&self, partial: f32) -> f32 {
        lerp(partial, self.old, self.intensity)
    }

    /// `flashStartedThisTick`.
    pub fn started(&self) -> bool {
        self.intensity > 0.0 && self.old <= 0.0
    }

    /// R16c: `Vec3.directionFromRotation(xAngle, yAngle)`, the way
    /// `DirectionalSoundInstance` places the flash's sound from the camera.
    pub fn sound_direction(&self) -> [f32; 3] {
        let yaw = (-self.y_angle).to_radians() - std::f32::consts::PI;
        let pitch = (-self.x_angle).to_radians();
        let (f, g) = (yaw.cos(), yaw.sin());
        let (h, i) = (-pitch.cos(), pitch.sin());
        [g * h, i, f * h]
    }

    /// The way to the flash's sprite: `SkyRenderer.renderEndFlash` turns
    /// a quad 100 blocks up by `-90 - xAngle` about x, then
    /// `180 - yAngle` about y.
    pub fn direction(&self) -> [f32; 3] {
        let a = (-90.0 - self.x_angle).to_radians();
        let b = (180.0 - self.y_angle).to_radians();
        // Up, about +x by `a`, then about +y by `b` (JOML's right-handed turns).
        let (y, z) = (a.cos(), a.sin());
        [z * b.sin(), y, z * b.cos()]
    }
}

/// `LocalPlayer.getWaterVision` from the ticks spent under water.
pub fn water_vision(ticks: u32) -> f32 {
    if ticks >= 600 {
        return 1.0;
    }
    let t = ticks as f32;
    let a = (t / 100.0).clamp(0.0, 1.0);
    let b = if t < 100.0 { 0.0 } else { ((t - 100.0) / 500.0).clamp(0.0, 1.0) };
    a * 0.6 + b * 0.4
}

/// One tick of `LocalPlayer.waterVisionTime`: up 1 under water (10 for a
/// spectator), down 10 out of it, within 0..600.
pub fn water_vision_tick(ticks: u32, eye_in_water: bool, spectator: bool) -> u32 {
    if eye_in_water { (ticks + if spectator { 10 } else { 1 }).min(600) } else { ticks.saturating_sub(10) }
}

// ----------------------------------------------------------------- options

/// Java's Clouds option (`CloudStatus`, saved as `renderClouds`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Clouds {
    Off,
    Fast,
    #[default]
    Fancy,
}

impl Clouds {
    pub const ALL: [Clouds; 3] = [Clouds::Off, Clouds::Fast, Clouds::Fancy];

    /// The button's caption.
    pub fn caption(self) -> &'static str {
        match self {
            Clouds::Off => "OFF",
            Clouds::Fast => "Fast",
            Clouds::Fancy => "Fancy",
        }
    }

    /// `options.txt` value (Java's legacy names).
    pub fn saved(self) -> &'static str {
        match self {
            Clouds::Off => "false",
            Clouds::Fast => "fast",
            Clouds::Fancy => "true",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.saved() == text)
    }

    /// The next value the button cycles to.
    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % 3]
    }
}

/// Cloud Distance's range and default, in Java chunks. The default is 64,
/// what a fresh Java 26.3 client shows: the option's own default is 128,
/// but the client applies its graphics preset at startup and the default
/// Fancy preset sets 64 (`GraphicsPreset.apply`; v1.0 Track 2).
pub const CLOUD_RANGE: (u32, u32) = (2, 128);
pub const DEFAULT_CLOUD_RANGE: u32 = 64;

/// How many ticks a lightning bolt flashes the sky (`setSkyFlashTime(2)`).
pub const SKY_FLASH_TICKS: u32 = 2;

#[cfg(test)]
mod tests {
    use super::*;

    fn eye() -> Eye {
        Eye {
            dimension: Dimension::Overworld,
            flat: false,
            local: Local::resolve(dimension(Dimension::Overworld), overworld_biome(Biome::Plains)),
            precipitation: true,
            day_ticks: 6000.0,
            weather: Weather::default(),
            sky_flash: false,
            render_distance: 256.0,
            cloud_range: 128,
            sky_light: 15,
            camera_y: 100.0,
            forward_x: 0.0,
            medium: Medium::Air,
            spectator: false,
            fire_resistance: false,
            blindness: None,
            darkness: None,
            night_vision: 0.0,
            water_vision: 0.0,
            boss_darkening: 0.0,
        }
    }

    #[test]
    fn inline_fog_water_clouds_and_biome_override_use_the_camera_layer() {
        use crate::world::custom_dimension::Visuals;
        let level = Visuals::test_level(serde_json::json!({"attributes":{
            "visual/fog_color":"#204060", "visual/sky_color":"#4080ff",
            "visual/fog_start_distance":-4.0, "visual/fog_end_distance":36.0,
            "visual/sky_fog_end_distance":48.0, "visual/cloud_fog_end_distance":64.0,
            "visual/cloud_color":"#7f804020","visual/cloud_height":123.5,
            "visual/sunrise_sunset_color":"#7faa1144","visual/sun_angle":90,
            "visual/water_fog_color":[0.1,0.2,0.3],"visual/water_fog_start_distance":-16,
            "visual/water_fog_end_distance":44,"visual/has_sky_occluder":true
        }}));
        let base = dimension(level);
        assert_eq!(base.cloud_height, 123.5);
        let plains = Local::resolve(base, overworld_biome(Biome::Plains));
        assert_eq!(plains.sky, rgb(0x78a7ff));
        assert_eq!(plains.fog, rgb(0x204060));
        let nether = Local::resolve(base, nether_biome(NetherBiome::NetherWastes));
        assert_eq!(nether.sky, rgb(0x4080ff));
        assert_eq!(nether.fog, rgb(0x330808));
        let end = Local::resolve(base, overworld_biome(Biome::TheEnd));
        assert_eq!(end.fog, rgb(0x181318));
        assert_eq!(end.sky, [0.0; 3]);
        let mut e = Eye { dimension: level, local: plains, ..eye() };
        let air = fog(&e, RainFog::default());
        assert_eq!(air.sky_occluder, Some([-1.0, -8.0]));
        assert_eq!((air.environmental_start, air.environmental_end), (-4.0, 36.0));
        assert_eq!((air.sky_end, air.cloud_end), (48.0, 64.0));
        assert_eq!(cloud_color(&e), argb(0x7f804020));
        assert_eq!(air.sunrise, argb(0x7faa1144));
        e.forward_x = -1.0;
        assert!(fog(&e, RainFog::default()).color[0] > air.color[0]);
        e.medium = Medium::Water;
        let water = fog(&e, RainFog::default());
        assert_eq!(water.color, [0.1, 0.2, 0.3]);
        assert_eq!((water.environmental_start, water.environmental_end), (-16.0, 11.0));
        e.local = Local::resolve(base, overworld_biome(Biome::Swamp));
        assert_eq!(fog(&e, RainFog::default()).environmental_end, 11.0 * 0.85);
    }

    #[test]
    fn sky_light_uses_timeline_then_weather_even_with_an_end_skybox() {
        use crate::world::custom_dimension::Visuals;
        use serde_json::json;
        let level = |ceiling, timelines: serde_json::Value| {
            Visuals::test_level(json!({
                "skybox":"end","timelines":timelines,"has_ceiling":ceiling,"attributes":{
                    "visual/sky_light_factor":{"modifier":"multiply","argument":2},
                    "visual/sky_light_color":"#80ff00","visual/has_sky_occluder":true
                }
            }))
        };
        let mut e = Eye { dimension: level(false, json!(["day"])), day_ticks: 18000.0, ..eye() };
        assert!(e.dimension.can_have_weather());
        assert!(!e.dimension.has_sun());
        assert_eq!(sky_occluder(&e), None);
        let color = mul3(rgb(0x80ff00), rgb(0x7a7aff));
        assert_eq!(sky_light(&e), (0.48, color));
        e.weather = Weather { rain: 1.0, thunder: 0.0 };
        assert_eq!(sky_light(&e), (e.weather.sky_light_factor(0.48), e.weather.sky_light_color(color)));
        e.sky_flash = true;
        assert_eq!(sky_light(&e).0, 1.0);
        e.dimension = level(true, json!(["day"]));
        assert_eq!(sky_light(&e), (0.48, color));
        e.dimension = level(false, json!([]));
        e.sky_flash = false;
        assert_eq!(sky_light(&e), (1.0, e.weather.sky_light_color(rgb(0x80ff00))));
    }

    /// v1.0 R15b: `LightmapRenderStateExtractor.tick`'s flicker and
    /// `GameRenderer.tick`'s boss-bar darkening, and `FogRenderer`'s
    /// `darkenWorldAmount` on the fog colour.
    #[test]
    fn the_lightmap_clock_flickers_and_a_wither_darkens_the_world() {
        let mut c = LightmapClock::default();
        assert_eq!(c.block_factor(), 1.4);
        // (0.75 - 0.25) * 0.5 * 0.5 * 0.1 = 0.0125, kept at 0.9.
        let mut draws = [0.75f32, 0.25, 0.5, 0.5].into_iter().cycle();
        c.tick(|| draws.next().unwrap(), true);
        assert!((c.block_factor() - (1.4 + 0.0125 * 0.9)).abs() < 1e-6);
        assert!((c.boss_darkening(1.0) - 0.05).abs() < 1e-6);
        assert!((c.boss_darkening(0.5) - 0.025).abs() < 1e-6);
        for _ in 0..30 {
            c.tick(|| 0.5, true);
        }
        assert_eq!(c.boss_darkening(1.0), 1.0);
        c.tick(|| 0.5, false);
        assert!((c.boss_darkening(1.0) - 0.9875).abs() < 1e-6);
        // The flicker decays toward nothing while the draws cancel.
        for _ in 0..200 {
            c.tick(|| 0.5, false);
        }
        assert!((c.block_factor() - 1.4).abs() < 1e-6);
        assert!(c.boss_darkening(1.0) <= 0.0);

        let clear = fog(&eye(), RainFog(0.0)).color;
        let dark = fog(&Eye { boss_darkening: 1.0, ..eye() }, RainFog(0.0)).color;
        let want = [clear[0] * 0.7, clear[1] * 0.6, clear[2] * 0.6];
        assert!((0..3).all(|i| (dark[i] - want[i]).abs() < 1e-6), "{dark:?} {clear:?}");
    }

    /// v1.0 R15b (ENV-05): `EndFlashState`: nothing in the first interval
    /// (its seed 0 never draws), then one flash in every 600 ticks, starting
    /// 0 to 200 ticks in and lasting 100 to 380, rising and falling as
    /// `sin`; its direction is a unit vector above the horizon's -60 degrees.
    #[test]
    fn end_flashes_come_once_every_600_ticks() {
        let mut f = EndFlash::default();
        for t in 0..600 {
            f.tick(t);
            assert_eq!(f.intensity(1.0), 0.0, "{t}");
        }
        for interval in 1..20i64 {
            let (mut starts, mut lit, mut peak) = (0, 0, 0.0f32);
            for t in interval * 600..(interval + 1) * 600 {
                f.tick(t);
                starts += i32::from(f.started());
                let i = f.intensity(1.0);
                assert!((-1.0e-6..=1.0).contains(&i), "{t}: {i}");
                lit += i32::from(i > 1.0e-6);
                peak = peak.max(i);
            }
            assert_eq!(starts, 1, "interval {interval}");
            assert!((98..=380).contains(&lit), "interval {interval}: {lit}");
            assert!(peak > 0.99, "{peak}");
            let [x, y, z] = f.direction();
            assert!(((x * x + y * y + z * z).sqrt() - 1.0).abs() < 1e-5);
        }
        // The draws depend on the clock alone.
        let (mut a, mut b) = (EndFlash::default(), EndFlash::default());
        a.tick(12_345);
        b.tick(12_000);
        b.tick(12_345);
        assert_eq!(a.direction(), b.direction());
    }

    #[test]
    fn a_clear_noon_fogs_from_the_camera_to_1024_blocks_and_the_last_tenth_of_the_view() {
        let f = fog(&eye(), RainFog(0.0));
        assert_eq!((f.environmental_start, f.environmental_end), (0.0, 1024.0));
        assert_eq!((f.render_distance_start, f.render_distance_end), (230.4, 256.0));
        assert_eq!((f.sky_end, f.cloud_end), (256.0, 2048.0));
        assert!((f.value([100.0, 0.0, 0.0]) - 100.0 / 1024.0).abs() < 1e-6);
        assert_eq!(f.value([0.0, 0.0, 256.0]), 1.0);
    }

    /// v1.9 Track 8: Java 26.4's `SkyRenderer.extractRenderState` occluder
    /// angles: below the world first, then underwater, else just under the
    /// horizon; the Nether and End have none (`visual/has_sky_occluder`).
    #[test]
    fn the_sky_occluder_follows_javas_angles() {
        let mut e = eye();
        assert_eq!(sky_occluder(&e), Some([-1.0, -8.0]));
        assert_eq!(fog(&e, RainFog(0.0)).sky_occluder, Some([-1.0, -8.0]));
        e.medium = Medium::Water;
        assert_eq!(sky_occluder(&e), Some([40.0, 20.0]));
        e.camera_y = -64.5;
        assert_eq!(sky_occluder(&e), Some([15.0, 10.0]));
        e.medium = Medium::Air;
        e.camera_y = -64.0;
        assert_eq!(sky_occluder(&e), Some([-1.0, -8.0]));
        for d in [Dimension::Nether, Dimension::End] {
            e.dimension = d;
            e.camera_y = -100.0;
            assert_eq!(sky_occluder(&e), None);
            assert!(!dimension(d).has_sky_occluder);
        }
        assert!(dimension(Dimension::Overworld).has_sky_occluder);
    }

    #[test]
    fn the_timeline_loops_through_midnight() {
        // From 13670 to 22330 the fog multiplier holds the night value, then
        // ramps up across midnight's wrap to the day value at 133.
        assert_eq!(day_rgb(&DAY_FOG, 20000.0), rgb(0x0F0F16));
        assert_eq!(
            day_rgb(&DAY_FOG, 0.0),
            lerp3((24000.0 - 22330.0) / (24133.0 - 22330.0), rgb(0x0F0F16), rgb(0xFFFFFF))
        );
        assert_eq!(day_rgb(&DAY_FOG, 6000.0), [1.0; 3]);
    }

    #[test]
    fn rain_fog_closes_in_only_under_open_sky() {
        let mut e = eye();
        e.weather = Weather { rain: 1.0, thunder: 0.0 };
        let mut rain = RainFog::default();
        for _ in 0..200 {
            rain.update(&e, 1.0);
        }
        let f = fog(&e, rain);
        assert!((f.environmental_start + 160.0).abs() < 1e-3 && (f.environmental_end - 768.0).abs() < 1e-2);
        e.sky_light = 8;
        let mut covered = RainFog::default();
        covered.update(&e, 1000.0);
        assert_eq!(covered.0, 0.0);
    }

    #[test]
    fn clouds_cycle_off_fast_fancy() {
        assert_eq!(Clouds::default(), Clouds::Fancy);
        assert_eq!(Clouds::Fancy.next(), Clouds::Off);
        for c in Clouds::ALL {
            assert_eq!(Clouds::parse(c.saved()), Some(c));
        }
    }
}
