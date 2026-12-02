// Free-standing textured blocks (see src/render/block_model.rs): lit like
// entities, with the terrain's light curve, face shading and fog.

struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    fog_color: vec4<f32>,
    zenith_color: vec4<f32>,
    sun: vec4<f32>,
    // x: fog start, y: fog end, z: daylight (skylight multiplier), w: unused
    params: vec4<f32>,
    clouds: vec4<f32>,
    environment: vec4<f32>,
    // x: night vision strength 0..1, y: Brightness (less Darkness's blend),
    // z: Darkness's pulsing lightmap scale.
    effects: vec4<f32>,
    // rgb: visual/ambient_light_color; w: use the skyless dimension lightmap.
    ambient: vec4<f32>,
    // Java's fog: environmental start/end (spherical), render-distance start/end (cylindrical).
    fog: vec4<f32>,
    // x: sky fog end, y: cloud fog end.
    fog_ends: vec4<f32>,
    // rgb: sRGB visual/sky_light_color (Java's gamma-space lightmap).
    sky_light: vec4<f32>,
    sunrise: vec4<f32>,
    cloud_color: vec4<f32>,
    fog_srgb: vec4<f32>,
    // v1.0 R15b: x: the lightmap's `BlockFactor` (1.4 plus the flicker),
    // y: a Wither boss bar's world darkening.
    lightmap: vec4<f32>,
    // rgb: `visual/block_light_tint` (#FFD88C).
    block_tint: vec4<f32>,
};

@group(0) @binding(0) var<uniform> g: Globals;

// The exact sRGB transfer the target encodes with, so a colour taken
// from linear to sRGB and back is unchanged and a fully fogged pixel
// shows Java's fog colour byte for byte.
fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3<f32>(0.0));
    return select(1.055 * pow(x, vec3<f32>(1.0 / 2.4)) - 0.055, x * 12.92, x <= vec3<f32>(0.0031308));
}
fn from_srgb(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3<f32>(0.0));
    return select(pow((x + 0.055) / 1.055, vec3<f32>(2.4)), x / 12.92, x <= vec3<f32>(0.04045));
}
// Java 26.3's fog.glsl: spherical and cylindrical distance, and the larger
// of the environmental and render-distance fogs, blended in sRGB as Java
// blends it (exact sRGB, matching the fog colour's conversion).
fn fog_distances(rel: vec3<f32>) -> vec2<f32> {
    return vec2<f32>(length(rel), max(length(rel.xz), abs(rel.y)));
}
fn linear_fog(d: f32, start: f32, end: f32) -> f32 {
    if d <= start { return 0.0; }
    if d >= end { return 1.0; }
    return (d - start) / (end - start);
}
fn fog_value(d: vec2<f32>) -> f32 {
    return max(linear_fog(d.x, g.fog.x, g.fog.y), linear_fog(d.y, g.fog.z, g.fog.w));
}
fn apply_fog(color: vec3<f32>, d: vec2<f32>) -> vec3<f32> {
    let f = fog_value(d);
    if f <= 0.0 { return color; }
    return from_srgb(mix(to_srgb(color), to_srgb(g.fog_color.rgb), f));
}

// v1.0 gap Track 5c: lightmap.fsh's ambient term, added before sky and
// block light: the dimension's `visual/ambient_light_color`, or Night
// Vision's `visual/night_vision_color` (#999999, in every dimension) times
// its strength (g.effects.x), whichever is brighter.
const NIGHT_VISION_COLOR: f32 = 153.0 / 255.0;
fn ambient_light() -> vec3<f32> {
    return max(g.ambient.rgb, vec3<f32>(NIGHT_VISION_COLOR * g.effects.x));
}
// The lightmap of an unclamped light sum, as lightmap.fsh finishes it:
// Darkness's pulsing `DarknessScale` (g.effects.z) comes off before the
// clamp, then the Brightness option (lowered by Darkness's blend on the
// CPU) clamps and curves it.
fn lightmap(raw: vec3<f32>) -> vec3<f32> {
    return brightness(raw - vec3<f32>(g.effects.z));
}

// The Brightness option (Java's gamma, g.effects.y): lightmap.fsh moves each
// clamped light level toward its `notGamma` curve, which lifts dark levels.
fn brightness(lit: vec3<f32>) -> vec3<f32> {
    let c = clamp(lit, vec3<f32>(0.0), vec3<f32>(1.0));
    let peak = max(max(c.r, c.g), max(c.b, 1e-4));
    let inverted = 1.0 - peak;
    let curved = c * ((1.0 - inverted * inverted * inverted * inverted) / peak);
    return mix(c, curved, g.effects.y);
}
// v1.0 R15b: Java 26.3's lightmap (`Lightmap`, `lightmap.fsh`), a 16 x 16
// RGBA8 texture of every block and sky light level rebuilt each frame from
// `LightmapRenderState`: the ambient colour (or night vision's), plus sky
// light (the curve times `SkyFactor` and `visual/sky_light_color`), plus
// block light (`visual/block_light_tint` mixed toward white by
// 0.9 (2l - 1)^2, times the curve and `BlockFactor`, 1.4 plus the flicker),
// darkened by a Wither's boss bar, less Darkness's pulse, clamped and
// curved by Brightness. `lightmap_texel` is one texel in Java's gamma
// space, rounded to the texture's 8 bits.
fn light_brightness(level: f32) -> f32 {
    return level / (4.0 - 3.0 * level);
}
fn lightmap_texel(block: f32, sky: f32) -> vec3<f32> {
    let block_level = block / 15.0;
    let sky_level = sky / 15.0;
    let block_brightness = light_brightness(block_level) * g.lightmap.x;
    let sky_brightness = light_brightness(sky_level) * g.params.z;
    var color = ambient_light();
    color += g.sky_light.rgb * sky_brightness;
    let p = (2.0 * block_level - 1.0) * (2.0 * block_level - 1.0);
    color += mix(g.block_tint.rgb, vec3<f32>(1.0), 0.9 * p) * block_brightness;
    color = mix(color, color * vec3<f32>(0.7, 0.6, 0.6), g.lightmap.y);
    return round(lightmap(color) * 255.0) / 255.0;
}
// `sample_lightmap.glsl` for block and sky levels 0..15 (Java's UV2 / 16):
// the texture's linear filter blends the four nearest texels, clamped to
// its edge texels. Whole levels read one texel.
fn sample_lightmap(block: f32, sky: f32) -> vec3<f32> {
    let b = clamp(block, 0.0, 15.0);
    let s = clamp(sky, 0.0, 15.0);
    let b0 = floor(b);
    let s0 = floor(s);
    let fb = b - b0;
    let fs = s - s0;
    var c = lightmap_texel(b0, s0);
    if fb > 0.0 || fs > 0.0 {
        let b1 = min(b0 + 1.0, 15.0);
        let s1 = min(s0 + 1.0, 15.0);
        c = mix(mix(c, lightmap_texel(b1, s0), fb), mix(lightmap_texel(b0, s1), lightmap_texel(b1, s1), fb), fs);
    }
    return c;
}
@group(1) @binding(0) var blocks: texture_2d_array<f32>;
@group(1) @binding(1) var blocks_sampler: sampler;
@group(1) @binding(3) var blocks_1: texture_2d_array<f32>;
@group(1) @binding(4) var blocks_2: texture_2d_array<f32>;
@group(1) @binding(5) var blocks_3: texture_2d_array<f32>;
@group(1) @binding(6) var blocks_4: texture_2d_array<f32>;
@group(1) @binding(7) var blocks_5: texture_2d_array<f32>;
@group(1) @binding(8) var blocks_6: texture_2d_array<f32>;
@group(1) @binding(9) var blocks_7: texture_2d_array<f32>;
// Specialized at startup: one array when supported, portable pages otherwise.
const BLOCK_PAGING: bool = false;
const PAGE_SHIFT: u32 = 8u;
// v1.0 second gap round R6b: Java's `stonecutter_saw` runs three frames of
// a tick each (`frametime` 1, no interpolation): the first is the saw's
// layer, the others SAW_FRAMES and the layer after (`content::model_art`).
const STONECUTTER_SAW: u32 = 4103u;
const SAW_FRAMES: u32 = 4139u;
fn saw_frame(layer: u32) -> u32 {
    if layer != STONECUTTER_SAW {
        return layer;
    }
    let frame = u32(g.sun.w * 20.0) % 3u;
    return select(SAW_FRAMES + frame - 1u, STONECUTTER_SAW, frame == 0u);
}
fn sample_block(uv: vec2<f32>, layer_in: u32) -> vec4<f32> {
    let layer = saw_frame(layer_in);
    if !BLOCK_PAGING { return textureSample(blocks, blocks_sampler, uv, layer); }
    let dx = dpdx(uv);
    let dy = dpdy(uv);
    let local = layer & ((1u << PAGE_SHIFT) - 1u);
    switch layer >> PAGE_SHIFT {
        case 1u: { return textureSampleGrad(blocks_1, blocks_sampler, uv, local, dx, dy); }
        case 2u: { return textureSampleGrad(blocks_2, blocks_sampler, uv, local, dx, dy); }
        case 3u: { return textureSampleGrad(blocks_3, blocks_sampler, uv, local, dx, dy); }
        case 4u: { return textureSampleGrad(blocks_4, blocks_sampler, uv, local, dx, dy); }
        case 5u: { return textureSampleGrad(blocks_5, blocks_sampler, uv, local, dx, dy); }
        case 6u: { return textureSampleGrad(blocks_6, blocks_sampler, uv, local, dx, dy); }
        case 7u: { return textureSampleGrad(blocks_7, blocks_sampler, uv, local, dx, dy); }
        default: { return textureSampleGrad(blocks, blocks_sampler, uv, local, dx, dy); }
    }
}


// Item icons, addressed as layers from 8192 on (see `tex::ITEM_BASE`; v1.0
// second gap round R6 moved it from 4096 for block layers 4096 and up).
@group(1) @binding(2) var items: texture_2d_array<f32>;
// v1.1 Track 7: the 32 × 32 page (the signs' textures), addressed as
// layers from 16384 on (see `tex::BIG_BASE`).
@group(1) @binding(10) var big: texture_2d_array<f32>;
const BIG_BASE: u32 = 16384u;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) layer: u32,
    // x: sky light, y: face shade, z: torch light
    @location(2) light: vec3<f32>,
    @location(3) dist: vec2<f32>,
    @location(4) rel: vec3<f32>,
    @location(5) tint: vec3<f32>,
};

fn transform(pos: vec3<f32>, uv: vec2<f32>, layer: u32, light: vec3<f32>, tint: vec4<f32>) -> VsOut {
    var out: VsOut;
    out.clip = g.view_proj * vec4<f32>(pos, 1.0);
    out.uv = uv;
    out.layer = layer;
    out.light = light;
    // Tints (an item's `minecraft:dye` colour) are authored in sRGB.
    out.tint = pow(tint.rgb, vec3<f32>(2.2));
    out.dist = fog_distances(pos);
    out.rel = pos;
    return out;
}

@vertex
fn vs_main(
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) layer: u32,
    @location(3) light: vec3<f32>,
    @location(4) tint: vec4<f32>,
) -> VsOut {
    return transform(pos, uv, layer, light, tint);
}

// The first-person hand: like `vs_main`, but with depth pulled into the
// nearest quarter of the (reversed) range, so it's always in front of the
// world, which never comes within 0.18 of the eye.
@vertex
fn vs_hand(
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) layer: u32,
    @location(3) light: vec3<f32>,
    @location(4) tint: vec4<f32>,
) -> VsOut {
    var out = transform(pos, uv, layer, light, tint);
    let depth = out.clip.z / out.clip.w;
    out.clip.z = out.clip.w * (0.75 + 0.25 * clamp(depth * 4.0, 0.0, 1.0));
    out.dist = vec2<f32>(0.0);
    return out;
}

// Directional skylight; caves retain their block lighting and dimensions
// without a sun keep their steady ambient illumination.
fn daylight_tint(normal: vec3<f32>) -> vec3<f32> {
    if g.environment.x > 0.5 {
        return vec3<f32>(1.0);
    }
    if g.environment.y < 0.5 {
        return vec3<f32>(1.0);
    }
    let moon = g.sun.y < 0.0;
    let dir = select(g.sun.xyz, -g.sun.xyz, moon);
    let elevation = abs(dir.y);
    let dusk = 1.0 - smoothstep(0.05, 0.45, elevation);
    let warm = mix(vec3<f32>(1.0), vec3<f32>(1.12, 0.80, 0.58), dusk);
    // Moonlight takes its blue from `visual/sky_light_color` (the lightmap).
    let tint = select(warm, vec3<f32>(1.0), moon);
    let diffuse = max(dot(normal, dir), 0.0);
    return mix(tint * (0.62 + 0.38 * diffuse), vec3<f32>(0.85), g.params.w);
}

// VoxelCraft's Enhanced graphics: the sun-facing tint, weighted by the
// sky's share of the light; none in Classic, the Nether and the End.
// Outside the lightmap (a VoxelCraft addition Java doesn't have).
fn sun_tint(block: f32, sky: f32, normal: vec3<f32>) -> vec3<f32> {
    if g.environment.x > 0.5 || g.environment.y < 0.5 {
        return vec3<f32>(1.0);
    }
    let sky_c = light_brightness(sky / 15.0) * g.params.z * g.sky_light.rgb;
    let bl = block / 15.0;
    let p = (2.0 * bl - 1.0) * (2.0 * bl - 1.0);
    let block_c = mix(g.block_tint.rgb, vec3<f32>(1.0), 0.9 * p) * light_brightness(bl) * g.lightmap.x;
    let s = max(max(sky_c.r, sky_c.g), sky_c.b);
    let b = max(max(block_c.r, block_c.g), block_c.b);
    let share = clamp(s / max(s + b, 1e-4), 0.0, 1.0);
    return mix(vec3<f32>(1.0), daylight_tint(normal), share);
}

// v1.0 gap track 6b: the enchantment glint (`ItemStack.hasFoil`), added
// over a flagged vertex's colour. Java scrolls its glint texture along two
// periods (110 s and 30 s of `millis * glintSpeed 0.5 * 8`, so 27.5 s and
// 7.5 s), turned 10 degrees; this original pattern drifts two soft purple
// streaks on those periods instead of sampling Java's texture.
const GLINT_FLAG: u32 = 0x80000000u;
fn glint(uv: vec2<f32>) -> vec3<f32> {
    let t = g.sun.w;
    let a = uv.x * 0.985 + uv.y * 0.174;
    let b = uv.y * 0.985 - uv.x * 0.174;
    let s1 = 0.5 + 0.5 * sin(6.2832 * (a * 0.7 - t / 27.5) + b * 2.0);
    let s2 = 0.5 + 0.5 * sin(6.2832 * (a * 1.3 + b * 0.6 + t / 7.5));
    let streak = pow(s1, 6.0) * 0.55 + pow(s2, 8.0) * 0.45;
    return vec3<f32>(0.5, 0.25, 0.8) * (0.16 + streak * 0.7);
}

struct Shaded {
    color: vec3<f32>,
    alpha: f32,
}

fn shade_fragment(in: VsOut) -> Shaded {
    let area_normal = cross(dpdx(in.rel), dpdy(in.rel));
    let length_sq = dot(area_normal, area_normal);
    var face_normal = vec3<f32>(0.0, 1.0, 0.0);
    if length_sq > 1e-20 {
        face_normal = area_normal * inverseSqrt(length_sq);
    }
    let normal = select(face_normal, -face_normal, dot(face_normal, -in.rel) < 0.0);
    let layer = in.layer & ~GLINT_FLAG;
    // Every array is sampled so derivatives stay in uniform control flow.
    let block = sample_block(in.uv, min(layer, 8191u));
    let icon = textureSample(items, blocks_sampler, in.uv, max(layer, 8192u) - 8192u);
    let big_texel = textureSample(big, blocks_sampler, in.uv, max(layer, BIG_BASE) - BIG_BASE);
    let tex = select(select(block, icon, layer >= 8192u), big_texel, layer >= BIG_BASE);
    // v1.0 R15b: the lightmap at the model's light (block.vsh's
    // `sample_lightmap`), converted once for the sRGB target, times the
    // face shade and the sun-facing tint.
    let sky_level = in.light.x * 15.0;
    let block_level = in.light.z * 15.0;
    let lit = from_srgb(sample_lightmap(block_level, sky_level)) * in.light.y * sun_tint(block_level, sky_level, normal);
    var c = tex.rgb * in.tint * lit;
    if (in.layer & GLINT_FLAG) != 0u {
        c = c + glint(in.uv);
    }
    var out: Shaded;
    out.color = apply_fog(c, in.dist);
    out.alpha = tex.a;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let s = shade_fragment(in);
    if s.alpha < 0.5 {
        discard;
    }
    return vec4<f32>(s.color, 1.0);
}

// v1.0 gap track 6b: translucent items (stained glass), blended.
@fragment
fn fs_translucent(in: VsOut) -> @location(0) vec4<f32> {
    let s = shade_fragment(in);
    if s.alpha < 0.004 {
        discard;
    }
    return vec4<f32>(s.color, s.alpha);
}
