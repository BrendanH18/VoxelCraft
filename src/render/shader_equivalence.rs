//! v1.0 Track 2: the chunk shader's cheaper fog gives the same pixels, and
//! v1.0 R15b: every lit shader's lightmap is Java 26.3's. These tests
//! mirror the shaders in `f32` (the mirror is checked against each
//! shader's text):
//!
//! - **Lightmap.** Java's `Lightmap` renders `lightmap.fsh` into a 16 × 16
//!   RGBA8 texture, and `terrain.vsh`, `block.vsh`, `entity.vsh`,
//!   `particle.vsh` and the weather pass sample it per vertex with linear
//!   filtering at `sample_lightmap.glsl`'s coordinates. The shaders work out
//!   the texels they read (`lightmap_texel`, rounded to 8 bits) and blend
//!   them as the filter does (`sample_lightmap`); the chunk shader does it
//!   per corner and interpolates the colour, as Java's vertex colour is.
//! - **Fog colour.** v0.18 encoded the constant fog colour to sRGB on every
//!   fragment (three `pow`s); v1.0 encodes it once per frame on the CPU
//!   (`Globals::fog_srgb`), and returns the fog colour itself where the fog
//!   is total.

use glam::Vec3;
use voxelcraft::atmosphere;

const SHADER: &str = super::CHUNK_WGSL;
/// Every shader that samples the lightmap.
const LIT_SHADERS: [(&str, &str); 5] = [
    ("chunk.wgsl", super::CHUNK_WGSL),
    ("block_model.wgsl", super::MODEL_WGSL),
    ("entity.wgsl", super::ENTITY_WGSL),
    ("particles.wgsl", super::PARTICLES_WGSL),
    ("weather.wgsl", super::WEATHER_WGSL),
];

/// `LightmapRenderState`: the uniforms the lightmap reads.
#[derive(Clone, Copy)]
struct Uniforms {
    /// `g.params.z`: `SkyFactor`.
    sky_factor: f32,
    /// `g.lightmap.x`: `BlockFactor`, 1.4 plus the flicker.
    block_factor: f32,
    /// `g.lightmap.y`: `BossOverlayWorldDarkeningFactor`.
    boss: f32,
    block_tint: Vec3,
    sky_light: Vec3,
    ambient: Vec3,
    night_vision_color: Vec3,
    night_vision: f32,
    brightness: f32,
    /// `g.effects.z`: Darkness's lightmap scale.
    darkness: f32,
}

const TINT: Vec3 = Vec3::new(1.0, 216.0 / 255.0, 140.0 / 255.0);

fn to_srgb(c: Vec3) -> Vec3 {
    let f = |x: f32| {
        let x = x.max(0.0);
        if x <= 0.003_130_8 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 }
    };
    Vec3::new(f(c.x), f(c.y), f(c.z))
}

fn from_srgb(c: Vec3) -> Vec3 {
    let f = |x: f32| {
        let x = x.max(0.0);
        if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
    };
    Vec3::new(f(c.x), f(c.y), f(c.z))
}

/// The shaders' `lightmap_texel`, line for line.
fn lightmap_texel(u: &Uniforms, block: f32, sky: f32) -> Vec3 {
    let brightness = |l: f32| l / (4.0 - 3.0 * l);
    let (block_level, sky_level) = (block / 15.0, sky / 15.0);
    let block_brightness = brightness(block_level) * u.block_factor;
    let sky_brightness = brightness(sky_level) * u.sky_factor;
    let mut color = u.ambient.max(u.night_vision_color * u.night_vision);
    color += u.sky_light * sky_brightness;
    let p = (2.0 * block_level - 1.0) * (2.0 * block_level - 1.0);
    color += u.block_tint.lerp(Vec3::ONE, 0.9 * p) * block_brightness;
    color = color.lerp(color * Vec3::new(0.7, 0.6, 0.6), u.boss);
    let c = (color - Vec3::splat(u.darkness)).clamp(Vec3::ZERO, Vec3::ONE);
    let peak = c.x.max(c.y).max(c.z.max(1e-4));
    let inverted = 1.0 - peak;
    let curved = c * ((1.0 - inverted * inverted * inverted * inverted) / peak);
    (c.lerp(curved, u.brightness) * 255.0).round() / 255.0
}

/// The shaders' `sample_lightmap`.
fn sample_lightmap(u: &Uniforms, block: f32, sky: f32) -> Vec3 {
    let (b, s) = (block.clamp(0.0, 15.0), sky.clamp(0.0, 15.0));
    let (b0, s0) = (b.floor(), s.floor());
    let (fb, fs) = (b - b0, s - s0);
    let mut c = lightmap_texel(u, b0, s0);
    if fb > 0.0 || fs > 0.0 {
        let (b1, s1) = ((b0 + 1.0).min(15.0), (s0 + 1.0).min(15.0));
        c = c
            .lerp(lightmap_texel(u, b1, s0), fb)
            .lerp(lightmap_texel(u, b0, s1).lerp(lightmap_texel(u, b1, s1), fb), fs);
    }
    c
}

/// Java 26.3's `lightmap.fsh` for the texel at `(x, y)` of the 16 × 16
/// texture, in its own order, stored as `RGBA8_UNORM`.
fn java_texel(u: &Uniforms, x: usize, y: usize) -> [u8; 3] {
    let get_brightness = |level: f32| level / (4.0 - 3.0 * level);
    let tex = |i: usize| (i as f32 + 0.5) / 16.0;
    let block_level = (tex(x) * 16.0).floor() / 15.0;
    let sky_level = (tex(y) * 16.0).floor() / 15.0;
    let block_brightness = get_brightness(block_level) * u.block_factor;
    let sky_brightness = get_brightness(sky_level) * u.sky_factor;
    let night_vision_color = u.night_vision_color * u.night_vision;
    let mut color = u.ambient.max(night_vision_color);
    color += u.sky_light * sky_brightness;
    let parabolic = (2.0 * block_level - 1.0) * (2.0 * block_level - 1.0);
    let block_light_color = u.block_tint.lerp(Vec3::ONE, 0.9 * parabolic);
    color += block_light_color * block_brightness;
    color = color.lerp(color * Vec3::new(0.7, 0.6, 0.6), u.boss);
    color -= Vec3::splat(u.darkness);
    color = color.clamp(Vec3::ZERO, Vec3::ONE);
    let max = color.x.max(color.y).max(color.z);
    let not_gamma = color * ((1.0 - (1.0 - max).powi(4)) / max);
    let out = if max > 0.0 { color.lerp(not_gamma, u.brightness) } else { color };
    out.to_array().map(|v| (v * 255.0).round() as u8)
}

/// `texture(lightMap, clamp(uv / 256.0 + 0.5 / 16.0, 0.5 / 16.0, 15.5 / 16.0))`
/// with `FilterMode.LINEAR` on the texture `java_texel` fills, for `UV2`
/// (block, sky) in sixteenths of a level.
fn java_sample(u: &Uniforms, uv: (i32, i32)) -> Vec3 {
    let coord = |v: i32| (v as f32 / 256.0 + 0.5 / 16.0).clamp(0.5 / 16.0, 15.5 / 16.0) * 16.0 - 0.5;
    let (x, y) = (coord(uv.0), coord(uv.1));
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(15), (y0 + 1).min(15));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let t = |x, y| Vec3::from(java_texel(u, x, y).map(|v| v as f32 / 255.0));
    t(x0, y0).lerp(t(x1, y0), fx).lerp(t(x0, y1).lerp(t(x1, y1), fx), fy)
}

/// What the sRGB target stores, as bytes.
fn bytes(c: Vec3) -> [u8; 3] {
    to_srgb(c).to_array().map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// The shader lines the mirror copies, so a change to one shows up here.
#[test]
fn the_mirror_follows_the_shaders() {
    for (name, shader) in LIT_SHADERS {
        for line in [
            "let block_brightness = light_brightness(block_level) * g.lightmap.x;",
            "let sky_brightness = light_brightness(sky_level) * g.params.z;",
            "color += g.sky_light.rgb * sky_brightness;",
            "color += mix(g.block_tint.rgb, vec3<f32>(1.0), 0.9 * p) * block_brightness;",
            "color = mix(color, color * vec3<f32>(0.7, 0.6, 0.6), g.lightmap.y);",
            "return round(lightmap(color) * 255.0) / 255.0;",
            "c = mix(mix(c, lightmap_texel(b1, s0), fb), mix(lightmap_texel(b0, s1), lightmap_texel(b1, s1), fb), fs);",
            "lightmap: vec4<f32>",
            "block_tint: vec4<f32>",
        ] {
            assert!(shader.contains(line), "{name} no longer has: {line}");
        }
    }
    for line in [
        "night_vision_color: vec4<f32>",
        "return max(g.ambient.rgb, g.night_vision_color.rgb * g.effects.x);",
        "return brightness(raw - vec3<f32>(g.effects.z));",
        "out.lightmap = sample_lightmap(block_level, sky_level);",
        "let light = from_srgb(in.lightmap) * in.shade * in.sun_tint;",
        "if f >= 1.0 { return g.fog_color.rgb; }",
        "return from_srgb(mix(to_srgb(color), g.fog_srgb.rgb, f));",
    ] {
        assert!(SHADER.contains(line), "chunk.wgsl no longer has: {line}");
    }
}

fn settings() -> Vec<Uniforms> {
    let mut out = Vec::new();
    // (SkyFactor, sky colour, ambient): Overworld noon, night, dusk with an
    // End flash's worth; the Nether; the End.
    let dimensions = [
        (1.0, Vec3::ONE, Vec3::splat(10.0 / 255.0)),
        (0.24, Vec3::new(0.478, 0.478, 1.0), Vec3::splat(10.0 / 255.0)),
        (0.6, Vec3::new(0.8, 0.8, 1.0), Vec3::splat(10.0 / 255.0)),
        (0.0, Vec3::new(122.0, 122.0, 255.0) / 255.0, Vec3::new(48.0, 40.0, 33.0) / 255.0),
        (0.0, Vec3::new(172.0, 96.0, 205.0) / 255.0, Vec3::new(63.0, 71.0, 63.0) / 255.0),
        (0.7, Vec3::new(172.0, 96.0, 205.0) / 255.0, Vec3::new(63.0, 71.0, 63.0) / 255.0),
    ];
    for (sky_factor, sky_light, ambient) in dimensions {
        for block_factor in [1.4, 1.33, 1.47] {
            for boss in [0.0, 0.35, 1.0] {
                for (night_vision, brightness, darkness) in
                    [(0.0, 0.0, 0.0), (0.0, 0.5, 0.0), (1.0, 1.0, 0.0), (0.4, 0.0, 0.0), (0.0, 0.2, 0.3)]
                {
                    out.push(Uniforms {
                        sky_factor,
                        block_factor,
                        boss,
                        block_tint: TINT,
                        sky_light,
                        ambient,
                        night_vision_color: Vec3::splat(153.0 / 255.0),
                        night_vision,
                        brightness,
                        darkness,
                    });
                }
            }
        }
    }
    out
}

/// Every texel the shaders work out against Java's texture, byte for byte,
/// in every dimension and through the flicker, a Wither's darkening, night
/// vision, the Brightness and Darkness. Rounding the f32 sum the same way
/// can still land a tie on the other side; at most one byte, rarely.
#[test]
fn the_shaders_texels_are_javas_lightmap() {
    let (mut compared, mut differing) = (0u64, 0u64);
    for u in settings() {
        for block in 0..16 {
            for sky in 0..16 {
                let shader = lightmap_texel(&u, block as f32, sky as f32).to_array().map(|v| (v * 255.0).round() as u8);
                let java = java_texel(&u, block, sky);
                for c in 0..3 {
                    assert!(shader[c].abs_diff(java[c]) <= 1, "block {block} sky {sky}: {shader:?} {java:?}");
                }
                compared += 1;
                differing += u64::from(shader != java);
            }
        }
    }
    eprintln!("lightmap: {compared} texels, {differing} a byte off");
    assert!(differing * 1000 < compared, "{differing} of {compared}");
}

/// `sample_lightmap` against Java's linear sampling of its texture at
/// every `UV2` the game can pass: whole levels (a corner's or an
/// entity's) read their texel, and the sixteenths between levels (a
/// portal particle's brightening) blend as the filter does.
#[test]
fn sampling_is_javas_linear_filter() {
    for u in settings().into_iter().step_by(7) {
        for block in 0..=240 {
            for sky in (0..=240).step_by(4) {
                let ours = sample_lightmap(&u, block as f32 / 16.0, sky as f32 / 16.0);
                let java = java_sample(&u, (block, sky));
                assert!(
                    (ours - java).abs().max_element() <= 1.0 / 255.0 + 1e-6,
                    "uv ({block}, {sky}): {ours} against {java}"
                );
                if block % 16 == 0 && sky % 16 == 0 {
                    assert_eq!(ours, lightmap_texel(&u, (block / 16) as f32, (sky / 16) as f32));
                }
            }
        }
    }
}

/// Darkness and night vision against `lightmap.fsh`: at Darkness's peak
/// dim corners go black while daylight beside a torch stays bright; full
/// night vision lifts an unlit block to #999999 before the Brightness, 0.4
/// of it to 0.24, and leaves daylight alone; a Wither's darkening takes
/// (0.7, 0.6, 0.6) of the light before the clamp.
#[test]
fn darkness_night_vision_and_the_wither_follow_lightmap_fsh() {
    let base = Uniforms {
        sky_factor: 1.0,
        block_factor: 1.4,
        boss: 0.0,
        block_tint: TINT,
        sky_light: Vec3::ONE,
        ambient: Vec3::ZERO,
        night_vision_color: Vec3::splat(153.0 / 255.0),
        night_vision: 0.0,
        brightness: 0.0,
        darkness: 0.0,
    };
    let peak = Uniforms { darkness: 0.45, ..base };
    assert_eq!(lightmap_texel(&peak, 0.0, 4.0), Vec3::ZERO);
    assert_eq!(lightmap_texel(&peak, 15.0, 15.0), Vec3::ONE);
    let dark = Uniforms { night_vision: 1.0, sky_factor: 0.0, ..base };
    assert_eq!(lightmap_texel(&dark, 0.0, 0.0), Vec3::splat(153.0 / 255.0));
    let custom = Uniforms { night_vision_color: Vec3::Y, block_tint: Vec3::Z, ..dark };
    assert_eq!(lightmap_texel(&custom, 0.0, 0.0), Vec3::Y);
    let color = lightmap_texel(&custom, 7.0, 0.0);
    assert_eq!(color.to_array().map(|v| (v * 255.0).round() as u8), java_texel(&custom, 7, 0));
    let low = Uniforms { night_vision: 0.4, ..dark };
    assert_eq!(lightmap_texel(&low, 0.0, 0.0), Vec3::splat(61.0 / 255.0));
    let day = Uniforms { night_vision: 1.0, ..base };
    assert_eq!(lightmap_texel(&day, 0.0, 15.0), lightmap_texel(&base, 0.0, 15.0));
    let wither = Uniforms { boss: 1.0, ..base };
    let darkened = lightmap_texel(&wither, 0.0, 15.0);
    assert!((darkened - Vec3::new(0.7, 0.6, 0.6)).abs().max_element() <= 0.5 / 255.0 + 1e-6, "{darkened}");
}

/// The fog blend with the colour encoded once on the CPU, and the total
/// fog's shortcut, against the per-fragment encode, over fog colours the
/// atmosphere produces, surface colours and fog amounts.
#[test]
fn the_fog_blend_is_the_same_with_the_fog_colour_encoded_once() {
    let (mut compared, mut differing, mut worst) = (0u64, 0u64, 0f32);
    let mut worst_encode = 0f32;
    for fr in (0..=255).step_by(15) {
        for fg in (0..=255).step_by(17) {
            for fb in (0..=255).step_by(51) {
                // The game hands the renderer the fog colour in linear.
                let srgb = [fr as f32 / 255.0, fg as f32 / 255.0, fb as f32 / 255.0];
                let fog = Vec3::from(atmosphere::linear(srgb));
                let encoded = Vec3::from(atmosphere::encode(fog.to_array()));
                worst_encode = worst_encode.max((encoded - to_srgb(fog)).abs().max_element());
                for c in [0.0, 0.002, 0.03, 0.2, 0.55, 0.9, 1.0] {
                    let color = Vec3::new(c, (c * 0.7 + 0.1).min(1.0), c * c);
                    for f in [0.001, 0.05, 0.25, 0.5, 0.8, 0.999, 1.0] {
                        let old = from_srgb(to_srgb(color).lerp(to_srgb(fog), f));
                        let new = if f >= 1.0 { fog } else { from_srgb(to_srgb(color).lerp(encoded, f)) };
                        compared += 1;
                        worst = worst.max((old - new).abs().max_element());
                        differing += u64::from(bytes(old) != bytes(new));
                    }
                }
            }
        }
    }
    eprintln!(
        "fog: {compared} fragments, {differing} with another byte, largest linear difference {worst:e}, \
         largest encode difference {worst_encode:e}"
    );
    assert_eq!(differing, 0, "{differing} of {compared} fragments changed (largest difference {worst:e})");
    assert!(worst < 1e-5 && worst_encode < 1e-6, "{worst} {worst_encode}");
}

/// v1.0 gap track 6c: `chunk.wgsl`'s `block_offset` in 32-bit arithmetic,
/// as written there.
fn shader_block_offset(kind: u32, x: i32, z: i32) -> Vec3 {
    if kind == 0 {
        return Vec3::ZERO;
    }
    let s = (x as u32).wrapping_mul(3_129_871) ^ (z as u32).wrapping_mul(116_129_781);
    let seed = s.wrapping_mul(s).wrapping_mul(42_317_861).wrapping_add(s.wrapping_mul(11)) >> 16;
    let max_h = if kind == 2 { 0.125 } else { 0.25 };
    let ox = ((((seed & 15) as f32) / 15.0 - 0.5) * 0.5).clamp(-max_h, max_h);
    let oz = (((((seed >> 8) & 15) as f32) / 15.0 - 0.5) * 0.5).clamp(-max_h, max_h);
    let oy = if kind >= 3 { (((seed >> 4) & 15) as f32 / 15.0 - 1.0) * if kind == 4 { 0.1 } else { 0.2 } } else { 0.0 };
    Vec3::new(ox, oy, oz)
}

#[test]
fn the_shaders_model_offset_is_javas() {
    use crate::world::offset::{Kind, offset_of};
    for line in [
        "let s = (bitcast<u32>(x) * 3129871u) ^ (bitcast<u32>(z) * 116129781u);",
        "let seed = (s * s * 42317861u + s * 11u) >> 16u;",
        "let max_h = select(0.25, 0.125, kind == 2u);",
        "oy = (f32((seed >> 4u) & 15u) / 15.0 - 1.0) * select(0.2, 0.1, kind == 4u);",
    ] {
        assert!(SHADER.contains(line), "chunk.wgsl changed: {line}");
    }
    let kinds = [Kind::Xz, Kind::XzSpeleothem, Kind::Xyz, Kind::XyzSmallDripleaf];
    for x in (-3_000_000..3_000_000).step_by(99_991).chain(-300..300) {
        for z in (-3_000_000..3_000_000).step_by(199_999).chain(-40..40) {
            for kind in kinds {
                let java = offset_of(kind, x, z).as_vec3();
                let shader = shader_block_offset(kind as u32, x, z);
                assert!((java - shader).abs().max_element() < 1e-6, "{kind:?} at {x} {z}: {java} {shader}");
            }
        }
    }
}
