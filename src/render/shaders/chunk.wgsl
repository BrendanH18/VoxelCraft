// Chunk terrain shader. Quads are 16-byte records in a storage buffer (see
// src/mesh.rs; 12 bytes before v1.2 Track 9) that the vertex shader expands
// into corners (vertex pulling): with the shared quad index buffer and
// base_vertex = first quad * 4, vertex_index / 4 is the quad and
// vertex_index % 4 the corner. The per-draw instance attributes are the
// chunk origin relative to the camera, its world origin and where its
// biome colour palette starts in the page.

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
    // x: sky fog end, y: cloud fog end, zw: the sky occluder's angles.
    fog_ends: vec4<f32>,
    // rgb: sRGB visual/sky_light_color (Java's gamma-space lightmap).
    sky_light: vec4<f32>,
    sunrise: vec4<f32>,
    cloud_color: vec4<f32>,
    // rgb: the fog colour, sRGB-encoded on the CPU (to_srgb(fog_color));
    // w: 1 with Improved Fog (v1.9 Track 8).
    fog_srgb: vec4<f32>,
    // v1.0 R15b: x: the lightmap's `BlockFactor` (1.4 plus the flicker),
    // y: a Wither boss bar's world darkening.
    lightmap: vec4<f32>,
    // rgb: `visual/block_light_tint` (#FFD88C).
    block_tint: vec4<f32>,
    // The End's flash, for `sky_background` (sky_common.wgsl).
    end_flash: vec4<f32>,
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
// v1.0 Track 2: the fog colour's encode is a per-frame constant (g.fog_srgb),
// and a fully fogged fragment is the fog colour itself.
// v1.9 Track 8: Java 26.4's terrain.fsh. With Improved Fog (g.fog_srgb.w),
// the render-distance fog and the last tenth of the environmental fog take
// the fragment toward the sky behind it (`sky_background` in the view
// direction, what Java samples from the sky target at the pixel) rather
// than the flat fog colour. `rel` is the camera-relative position.
const ENVIRONMENTAL_BACKGROUND_BLEND_START: f32 = 0.9;
fn apply_fog(color: vec3<f32>, d: vec2<f32>, rel: vec3<f32>) -> vec3<f32> {
    if g.fog_srgb.w > 0.5 {
        let environmental = linear_fog(d.x, g.fog.x, g.fog.y);
        let render_distance = linear_fog(d.y, g.fog.z, g.fog.w);
        let background_fog =
            max(smoothstep(ENVIRONMENTAL_BACKGROUND_BLEND_START, 1.0, environmental), render_distance);
        if background_fog > 0.0 {
            let fog = max(environmental, render_distance);
            let background = to_srgb(sky_background(normalize(rel)));
            let target_color = mix(g.fog_srgb.rgb, background, background_fog);
            return from_srgb(mix(to_srgb(color), target_color, fog));
        }
    }
    let f = fog_value(d);
    if f <= 0.0 { return color; }
    if f >= 1.0 { return g.fog_color.rgb; }
    return from_srgb(mix(to_srgb(color), g.fog_srgb.rgb, f));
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

fn sample_block_grad(uv: vec2<f32>, layer_in: u32, dx: vec2<f32>, dy: vec2<f32>) -> vec4<f32> {
    let layer = saw_frame(layer_in);
    if !BLOCK_PAGING { return textureSampleGrad(blocks, blocks_sampler, uv, layer, dx, dy); }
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

@group(2) @binding(0) var<storage, read> quads: array<u32>;
// v1.0 second gap round R6: Java's baked model faces (src/mesh/java_uv.rs's
// `gpu_words`), 12 words a face: per vertex x | y << 16 and z | u << 16
// (i16 positions in 1/4096 block, u16 UVs in 1/4096 of the texture), then
// v and, on the first vertex, the shade face in bits 16-18.
@group(0) @binding(1) var<storage, read> model_faces: array<u32>;

fn java_face_vertex(face: u32, k: u32) -> vec3<f32> {
    let a = model_faces[face * 12u + k * 3u];
    let b = model_faces[face * 12u + k * 3u + 1u];
    return vec3<f32>(f32(bitcast<i32>(a << 16u) >> 16u), f32(bitcast<i32>(a) >> 16u), f32(bitcast<i32>(b << 16u) >> 16u)) / 4096.0;
}

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) layer: u32,
    @location(2) shade: f32,
    // Spherical and cylindrical distance, for the fog.
    @location(3) dist: vec2<f32>,
    // x: sky light, y: block light (0..1), interpolated for smooth lighting.
    @location(4) light: vec2<f32>,
    @location(5) rel: vec3<f32>,
    @location(6) @interpolate(flat) normal: vec3<f32>,
    // v1.0 R15b: the corner's lightmap colour in Java's gamma space
    // (terrain.vsh's `sample_lightmap`), interpolated across the face as
    // Java's vertex colour is, and Enhanced graphics' sun-facing tint.
    @location(7) lightmap: vec3<f32>,
    @location(8) sun_tint: vec3<f32>,
    // v1.0 final track F3: a normal quad's chunk origin in world blocks and,
    // in w, its random variant group (bits 0-3) and face (bits 4-6); `local`
    // is the chunk-local position, so the fragment finds its cell.
    @location(9) @interpolate(flat) variant: vec4<i32>,
    @location(10) local: vec3<f32>,
    // v1.2 Track 9: the biome tint (`tint_of`): rgb the block's colour
    // over the reference's luma (sRGB), w which texels it tints.
    @location(11) @interpolate(flat) tint: vec4<f32>,
};

// v1.2 Track 9 (owner decision 12): a palette entry's kind (bits 24-31:
// 1 grass, 2 foliage, 3 dry foliage, 4 water) and Java's colour. Java
// multiplies a grey texture by the colour; the game's tinted art is painted
// in the plains' colours (grass #91BD59, foliage #77AB2F, dry foliage
// #A37546) and the default water #3F76E4 (`biome_tint::TintKind::reference`),
// so a texel's grey is its luma over the reference's (`biome_tint::tinted`).
// rgb: the colour over the reference's luma, w: 0 untinted, 1 green
// texels only (grass and foliage art with untinted parts), 2 every texel
// (dry foliage), 3 blue texels only (water, and not a cauldron's rim).
fn tint_of(entry: u32) -> vec4<f32> {
    // Rec. 601 luma of the four references.
    var ref_luma = array<f32, 4>(
        (0.299 * 145.0 + 0.587 * 189.0 + 0.114 * 89.0) / 255.0,
        (0.299 * 119.0 + 0.587 * 171.0 + 0.114 * 47.0) / 255.0,
        (0.299 * 163.0 + 0.587 * 117.0 + 0.114 * 70.0) / 255.0,
        (0.299 * 63.0 + 0.587 * 118.0 + 0.114 * 228.0) / 255.0);
    let kind = entry >> 24u;
    let c = vec3<f32>(f32((entry >> 16u) & 255u), f32((entry >> 8u) & 255u), f32(entry & 255u)) / 255.0;
    var mode = 1.0;
    if kind == 3u {
        mode = 2.0;
    } else if kind == 4u {
        mode = 3.0;
    }
    return vec4<f32>(c / ref_luma[(kind - 1u) & 3u], mode);
}
fn apply_tint(c: vec3<f32>, t: vec4<f32>) -> vec3<f32> {
    if t.w == 0.0 || (t.w == 1.0 && !(c.g > c.r && c.g >= c.b)) || (t.w == 3.0 && !(c.b > c.r && c.b > c.g)) {
        return c;
    }
    let s = to_srgb(c);
    return from_srgb(t.rgb * dot(s, vec3<f32>(0.299, 0.587, 0.114)));
}

// Reserved detail coordinate 31 is the half-sixteenth frogspawn height.
fn detail_coord(value:u32)->f32 {
    return select(f32(value),1.5,value==31u)/16.0;
}

// v1.0 gap track 6f: a model face's depth code (plane code 29, its AO
// bits 0-4): 0-16 sixteenths, 17 Java's inset plane at 0.001 and 18 at
// 15.999.
fn model_depth(code: u32) -> f32 {
    if code == 17u {
        return 0.001 / 16.0;
    }
    if code == 18u {
        return 15.999 / 16.0;
    }
    return f32(code) / 16.0;
}

// v1.0 gap track 6c: a fine quad's coordinate codes (bamboo): bounds 0-7
// and, for the plane, 8 more (8/16), in sixteenths.
fn fine_coord(code: u32) -> f32 {
    var table = array<f32, 9>(0.0, 0.8, 6.5, 7.0, 9.0, 9.5, 15.2, 16.0, 8.0);
    return table[min(code, 8u)] / 16.0;
}

// v1.0 gap track 6c: Java's model offset (`BlockBehaviour.OffsetType`,
// see src/world/offset.rs) of a block in world column (x, z), for offset
// kind 1 (XZ, up to 1/4), 2 (XZ, up to 1/8), 3 (XYZ, down to 1/5) or 4
// (XYZ, down to 1/10). Only bits 16-27 of `Mth.getSeed`'s 64-bit result
// are read, and the low bits of a product depend only on the low bits of
// its factors, so 32-bit arithmetic gives Java's exact seed.
fn block_offset(kind: u32, x: i32, z: i32) -> vec3<f32> {
    if kind == 0u {
        return vec3<f32>(0.0);
    }
    let s = (bitcast<u32>(x) * 3129871u) ^ (bitcast<u32>(z) * 116129781u);
    let seed = (s * s * 42317861u + s * 11u) >> 16u;
    let max_h = select(0.25, 0.125, kind == 2u);
    let ox = clamp((f32(seed & 15u) / 15.0 - 0.5) * 0.5, -max_h, max_h);
    let oz = clamp((f32((seed >> 8u) & 15u) / 15.0 - 0.5) * 0.5, -max_h, max_h);
    var oy = 0.0;
    if kind >= 3u {
        oy = (f32((seed >> 4u) & 15u) / 15.0 - 1.0) * select(0.2, 0.1, kind == 4u);
    }
    return vec3<f32>(ox, oy, oz);
}

// v1.0 gap track 6d: Java's default face UVs (`FaceBakery`, a face's
// texture upright and unmirrored seen from outside) as planar coordinates,
// so merged quads tile: east (1 - z, 1 - y), west (z, 1 - y), up (x, z),
// down (x, 1 - z), south (x, 1 - y), north (1 - x, 1 - y).
fn face_uv(face: u32, p: vec3<f32>) -> vec2<f32> {
    switch face {
        case 0u: { return vec2<f32>(-p.z, -p.y); }
        case 1u: { return vec2<f32>(p.z, -p.y); }
        case 2u: { return p.xz; }
        case 3u: { return vec2<f32>(p.x, -p.z); }
        case 4u: { return vec2<f32>(p.x, -p.y); }
        default: { return vec2<f32>(-p.x, -p.y); }
    }
}

// v1.0 gap track 6e: Java's explicit face UVs (src/mesh/java_uv.rs): the
// planar UVs under one of the square's eight symmetries, as (u, v) rows
// (identity, mirror u, mirror v, half turn, transpose, the quarter turns,
// anti-transpose), then offset by whole texels.
fn java_uv(uv: vec2<f32>, m: u32, offset: u32) -> vec2<f32> {
    var rows = array<vec4<f32>, 8>(
        vec4<f32>(1.0, 0.0, 0.0, 1.0), vec4<f32>(-1.0, 0.0, 0.0, 1.0),
        vec4<f32>(1.0, 0.0, 0.0, -1.0), vec4<f32>(-1.0, 0.0, 0.0, -1.0),
        vec4<f32>(0.0, 1.0, 1.0, 0.0), vec4<f32>(0.0, -1.0, 1.0, 0.0),
        vec4<f32>(0.0, 1.0, -1.0, 0.0), vec4<f32>(0.0, -1.0, -1.0, 0.0));
    var offsets = array<vec2<f32>, 8>(
        vec2<f32>(0.0, 0.0), vec2<f32>(3.0, 0.0), vec2<f32>(13.0, 0.0), vec2<f32>(0.0, 3.0),
        vec2<f32>(0.0, 13.0), vec2<f32>(0.0, 7.0), vec2<f32>(0.0, 9.0), vec2<f32>(1.0, 0.0));
    let r = rows[m & 7u];
    return vec2<f32>(r.x * uv.x + r.y * uv.y, r.z * uv.x + r.w * uv.y) + offsets[offset & 7u] / 16.0;
}

// v1.0 final track F3: Java's random block model variants
// (src/mesh/variants.rs). 64-bit integers as (low, high) words.
fn mul_wide(a: u32, b: u32) -> vec2<u32> {
    let a0 = a & 0xFFFFu;
    let a1 = a >> 16u;
    let b0 = b & 0xFFFFu;
    let b1 = b >> 16u;
    let p00 = a0 * b0;
    let p01 = a0 * b1;
    let p10 = a1 * b0;
    let mid = (p00 >> 16u) + (p01 & 0xFFFFu) + (p10 & 0xFFFFu);
    return vec2<u32>((p00 & 0xFFFFu) | (mid << 16u), a1 * b1 + (p01 >> 16u) + (p10 >> 16u) + (mid >> 16u));
}
fn mul64(a: vec2<u32>, b: vec2<u32>) -> vec2<u32> {
    let p = mul_wide(a.x, b.x);
    return vec2<u32>(p.x, p.y + a.x * b.y + a.y * b.x);
}
fn add64(a: vec2<u32>, b: vec2<u32>) -> vec2<u32> {
    let lo = a.x + b.x;
    return vec2<u32>(lo, a.y + b.y + select(0u, 1u, lo < a.x));
}
fn widen(i: i32) -> vec2<u32> {
    return vec2<u32>(bitcast<u32>(i), select(0u, 0xFFFFFFFFu, i < 0));
}
// Java's pick out of 2^bits equal variants at `cell`: `Mth.getSeed`, a
// `SingleThreadedRandomSource` seeded with it (the 48-bit LCG) and
// `nextInt`, whose power-of-two bound takes the top bits of one step.
fn java_seeded(cell: vec3<i32>) -> vec2<u32> {
    let s = widen(bitcast<i32>(bitcast<u32>(cell.x) * 3129871u)) ^ mul64(widen(cell.z), vec2<u32>(116129781u, 0u))
        ^ widen(cell.y);
    let t = add64(mul64(mul64(s, s), vec2<u32>(42317861u, 0u)), mul64(s, vec2<u32>(11u, 0u)));
    // The seed's low 48 bits (t >> 16), xor the multiplier 0x5DEECE66D.
    return vec2<u32>(((t.x >> 16u) | (t.y << 16u)) ^ 0xDEECE66Du, ((t.y >> 16u) & 0xFFFFu) ^ 5u);
}
// One step of the LCG (48 bits, the high word's low 16).
fn java_step(state: vec2<u32>) -> vec2<u32> {
    let n = add64(mul64(state, vec2<u32>(0xDEECE66Du, 5u)), vec2<u32>(11u, 0u));
    return vec2<u32>(n.x, n.y & 0xFFFFu);
}
fn java_variant(cell: vec3<i32>, bits: u32) -> u32 {
    return java_step(java_seeded(cell)).y >> (16u - bits);
}
// Fire's floor model out of two (`fire_floor0` with `fire_0`, `fire_floor1`
// with `fire_1`): `MultiPartModel` draws a `nextLong` and reseeds with it.
fn java_fire_floor(cell: vec3<i32>) -> u32 {
    let s1 = java_step(java_seeded(cell));
    let s2 = java_step(s1);
    let upper = (s1.x >> 16u) | (s1.y << 16u);
    let lower = (s2.x >> 16u) | (s2.y << 16u);
    let part = add64(vec2<u32>(0u, upper), widen(bitcast<i32>(lower)));
    return java_step(vec2<u32>(part.x ^ 0xDEECE66Du, (part.y ^ 5u) & 0xFFFFu)).y >> 15u;
}
// v1.0 final track F3: fire's second texture (src/render/fire_1_textures.rs):
// frame f is channel f % 3 of layer FIRE_1 + f / 3, its sRGB byte 0 where
// see-through, else 128 + heat * 127, coloured by fire's or soul fire's ramp.
const FIRE_1: u32 = 4088u;
fn fire_1_color(texel: vec4<f32>, channel: u32, soul: bool) -> vec4<f32> {
    let v = clamp(texel[channel], 0.0, 1.0);
    let e = select(1.055 * pow(v, 1.0 / 2.4) - 0.055, v * 12.92, v <= 0.0031308) * 255.0;
    if e < 127.5 {
        return vec4<f32>(0.0);
    }
    let h = clamp((round(e) - 128.0) / 127.0, 0.0, 1.0);
    var c = vec3<f32>(255.0, 75.0 + 180.0 * h, 15.0 + 105.0 * h * h);
    if soul {
        c = vec3<f32>(40.0 + 120.0 * h * h, 170.0 + 85.0 * h, 215.0 + 40.0 * h);
    }
    return vec4<f32>(from_srgb(round(c) / 255.0), 1.0);
}
// Each group's variants (src/mesh/variants.rs's `GROUPS`): per face (+X,
// -X, +Y, -Y, +Z, -Z) the symmetry of `java_uv`, 3 bits each.
fn variant_symmetry(group: u32, index: u32, face: u32) -> u32 {
    var turned = array<u32, 4>(0x0u, 0xB80u, 0x6C0u, 0xD40u);
    var mirrored = array<u32, 4>(0x0u, 0x9249u, 0x6C0u, 0x9489u);
    var netherrack = array<u32, 16>(
        0x0u, 0x1862Eu, 0x1B01Bu, 0x180F5u, 0xB80u, 0x2ED83u, 0x1BB9Bu, 0x35B43u,
        0x6C0u, 0x30F5u, 0x1B6DBu, 0x362Eu, 0xD40u, 0x35B58u, 0x1BD5Bu, 0x2ED98u);
    var packed = netherrack[index & 15u];
    if group == 1u {
        packed = turned[index & 3u];
    } else if group == 2u {
        packed = mirrored[index & 3u];
    }
    return (packed >> (3u * face)) & 7u;
}

// v1.9 Track 1: the diagonal a plain detail quad turns to (`mesh.rs`'s
// `flip_corners`), from its AO (word 1), light (word 2) and quarter light
// and darkest corners (word 3): the darker diagonal is split.
fn corner_brightness(w1: u32, w2: u32, w3: u32, c: u32) -> u32 {
    let a = select(((w1 >> (8u + 2u * c)) & 3u) + 1u, 0u, ((w3 >> (28u + c)) & 1u) == 1u);
    let q = w3 >> (4u * c);
    return a * 64u + ((w2 >> (8u * c)) & 15u) * 4u + (q & 3u) + ((w2 >> (8u * c + 4u)) & 15u) * 4u + ((q >> 2u) & 3u);
}
fn detail_flip(w1: u32, w2: u32, w3: u32) -> u32 {
    let even = corner_brightness(w1, w2, w3, 0u) + corner_brightness(w1, w2, w3, 2u);
    let odd = corner_brightness(w1, w2, w3, 1u) + corner_brightness(w1, w2, w3, 3u);
    return select(0u, 1u, even < odd);
}

@vertex
fn vs_main(
    @builtin(vertex_index) vi: u32,
    @location(1) offset: vec3<f32>,
    @location(2) origin: vec3<i32>,
    @location(3) tints: u32,
) -> VsOut {
    let q = (vi >> 2u) * 4u;
    let w0 = quads[q];
    let w1 = quads[q + 1u];
    let w2 = quads[q + 2u];
    let w3 = quads[q + 3u];
    let face = (w0 >> 18u) & 7u;
    let size = vec2<u32>(((w0 >> 21u) & 31u) + 1u, ((w0 >> 26u) & 31u) + 1u);
    let detail = (w1 & 0x80000000u) != 0u;
    // v1.0 gap track 6c: a detail quad with a cross's face code is a fine
    // quad (bamboo), its own face in bits 21-23.
    let fine = face >= 6u && detail;
    let real_face = select(face, (w0 >> 21u) & 7u, fine);
    let leaf = fine && ((w0 >> 28u) & 1u) == 1u;

    // Corners are (0,0), (w,0), (w,h), (0,h) in the face's (u, v) plane.
    // Negative faces run in reverse for winding; `flip` rotates by one so
    // the index pattern's diagonal becomes the other one.
    var order = array<u32, 4>(0u, 1u, 2u, 3u);
    // v1.0 second gap round R6: plane code 30, a baked Java face whose
    // vertices are stored counter-clockwise seen from the front.
    let java_face = detail && face < 6u && ((w1 >> 26u) & 31u) == 30u;
    if (real_face & 1u) == 1u && real_face < 6u && !java_face {
        order = array<u32, 4>(0u, 3u, 2u, 1u);
    }
    // v1.9 Track 1: a plain detail quad (a box face, rail or frogspawn:
    // not a model face, code 29, nor a baked Java face, code 30) keeps its
    // layer bit 12 in word 0 bit 31, so its diagonal is worked out here.
    let detail_code = (w1 >> 26u) & 31u;
    let plain_detail = detail && face < 6u && detail_code != 29u && detail_code != 30u;
    let flip = select(w0 >> 31u, detail_flip(w1, w2, w3), plain_detail);
    let c = order[((vi & 3u) + flip) & 3u];
    var ao = (w1 >> (8u + 2u * c)) & 3u;
    var light = (w2 >> (8u * c)) & 255u;
    let coord_mask = select(63u, 31u, detail);
    let base = vec3<u32>(w0 & coord_mask, (w0 >> 6u) & coord_mask, (w0 >> 12u) & coord_mask);
    let column = vec2<i32>(origin.x + i32(base.x), origin.z + i32(base.z));

    var local: vec3<f32>;
    var uv: vec2<f32>;
    var uv_m = 0u;
    var uv_offset = 0u;
    // v1.0 gap track 6f: a model face (plane code 29) is lit flat, its one
    // light in w2's low byte and its UV offset in texels in bits 8-15.
    var model_face = false;
    var model_shift = vec2<f32>(0.0);
    var java_shade = 0u;
    var java_back = false;
    if java_face {
        // The face's index in the table: word 0 bits 21-29, word 1 bits 16-24.
        let id = ((w0 >> 21u) & 511u) | (((w1 >> 16u) & 511u) << 9u);
        let p = java_face_vertex(id, c);
        let b = model_faces[id * 12u + c * 3u + 1u];
        let v = model_faces[id * 12u + c * 3u + 2u];
        local = vec3<f32>(base) + p;
        uv = vec2<f32>(f32(b >> 16u), f32(v & 0xFFFFu)) / 4096.0;
        java_shade = (model_faces[id * 12u + 2u] >> 16u) & 7u;
        // Turned faces are drawn in the double-sided cross pass: drop the
        // face when its back is toward the camera, as Java's culling does.
        let p0 = java_face_vertex(id, 0u);
        let n = cross(java_face_vertex(id, 1u) - p0, java_face_vertex(id, 2u) - p0);
        java_back = dot(offset + vec3<f32>(base) + p0, n) >= 0.0;
    } else if fine {
        // Fine quad: bounds and plane as codes ([`fine_coord`]), moved by
        // the stalk's offset. A leaf plane stretches its whole texture over
        // its 0.8 to 15.2 (Java's UVs 0 to 16).
        let d = real_face >> 1u;
        let u = (d + 1u) % 3u;
        let v = (d + 2u) % 3u;
        let lo = vec2<f32>(fine_coord((w1 >> 16u) & 7u), fine_coord((w1 >> 22u) & 7u));
        let hi = vec2<f32>(fine_coord((w1 >> 19u) & 7u), fine_coord((w1 >> 25u) & 7u));
        let at_u = c == 1u || c == 2u;
        let at_v = c >= 2u;
        var p = vec3<f32>(base);
        p[d] += fine_coord((w0 >> 24u) & 15u);
        var t = p;
        p[u] += select(lo.x, hi.x, at_u);
        p[v] += select(lo.y, hi.y, at_v);
        t[u] += select(select(lo.x, hi.x, at_u), select(0.0, 1.0, at_u), leaf);
        t[v] += select(select(lo.y, hi.y, at_v), select(0.0, 1.0, at_v), leaf);
        local = p + block_offset(1u, column.x, column.y);
        uv = face_uv(real_face, t);
        if !leaf {
            // v1.0 gap track 6d: a stalk face samples Java's stalk model's
            // part of the texture (`bamboo1_age0` to `bamboo4_age1`): the
            // sides a column 3 texels apart by the model (bits 29-30), as
            // wide as the stalk; the top the square at (13, 0), the bottom
            // the one at (13, 4). Each starts at the face's lowest UV.
            var c0 = vec3<f32>(0.0);
            var c1 = vec3<f32>(0.0);
            c0[u] = lo.x;
            c0[v] = lo.y;
            c1[u] = hi.x;
            c1[v] = hi.y;
            let low = min(face_uv(real_face, c0), face_uv(real_face, c1));
            let at = vec3<f32>(t) - vec3<f32>(base);
            var start = vec2<f32>(f32((w0 >> 29u) & 3u) * 3.0 / 16.0, 0.0);
            if real_face == 2u {
                start = vec2<f32>(13.0 / 16.0, 0.0);
            } else if real_face == 3u {
                start = vec2<f32>(13.0 / 16.0, 4.0 / 16.0);
            }
            uv = start + face_uv(real_face, at) - low;
        }
    } else if face >= 6u {
        // Cross-shaped block: a unit diagonal plane through the cell, (0,0)
        // to (1,1) in xz for face 6 and (1,0) to (0,1) for face 7.
        let t = select(0u, 1u, c == 1u || c == 2u);
        let up = select(0u, 1u, c >= 2u);
        let across = select(t, 1u - t, face == 7u);
        // Bits 21-23: a cross on its side (wall amethyst buds), along x
        // (1) or z (2), pointing the negative way with bit 23.
        let axis = (w0 >> 21u) & 3u;
        let along = select(up, 1u - up, ((w0 >> 23u) & 1u) == 1u);
        var corner = base + vec3<u32>(across, up, t);
        if axis == 1u {
            corner = base + vec3<u32>(along, across, t);
        } else if axis == 2u {
            corner = base + vec3<u32>(across, t, along);
        }
        // v1.0 second gap round R6b: Java's `cross` and `tinted_cross`
        // planes run from 0.8 to 15.2 turned 45 degrees and rescaled, so an
        // upright cross spans 0.05 to 0.95 of the cell.
        var spread = vec3<f32>(corner);
        if axis == 0u {
            spread = vec3<f32>(base) + vec3<f32>(0.05 + 0.9 * f32(across), f32(up), 0.05 + 0.9 * f32(t));
        }
        // v1.0 gap track 6c: word 0 bits 24-26 name the plant's offset kind.
        local = spread + block_offset((w0 >> 24u) & 7u, column.x, column.y);
        uv = vec2<f32>(f32(t), f32(1u - up));
    } else {
        let d = face >> 1u;
        let u = (d + 1u) % 3u;
        let v = (d + 2u) % 3u;
        if (w1 >> 31u) == 1u {
            // Detail quad (shaped blocks): part of the cell `base`, bounds
            // and plane offset in 1/16 block. Upper bounds of 16 are stored
            // as 0.
            let lo = vec2<u32>((w0 >> 21u) & 15u, (w0 >> 26u) & 15u);
            let hi_raw = vec2<u32>((w1 >> 16u) & 15u, (w1 >> 21u) & 15u);
            let hi = select(hi_raw, vec2<u32>(16u), hi_raw == vec2<u32>(0u));
            // v1.0 gap track 6e: plane codes 17-24 put the face on the
            // cell's edge with Java's UV symmetry (code - 17), 25-28 are a
            // rail sloping at 1/16; the bounds' three spare bits hold the
            // edge face's offset or another face's symmetry (and a model
            // face's, code 29).
            let code = (w1 >> 26u) & 31u;
            let spare = ((w0 >> 25u) & 1u) | (((w1 >> 20u) & 1u) << 1u) | (((w1 >> 25u) & 1u) << 2u);
            let edge_op = code >= 17u && code <= 24u;
            let slope = code >= 25u && code <= 28u;
            // v1.0 gap track 6f: plane code 29 is a face of a Java model
            // drawn without ambient occlusion (bars, hoppers, end rods): its
            // AO bits hold the depth code, the spare bits its symmetry and
            // w2 its light and texel offset.
            let model = code == 29u;
            let model_bits = (w1 >> 8u) & 31u;
            let tag = code - 8u;
            uv_m = select(spare, code - 17u, edge_op);
            uv_offset = select(0u, spare, edge_op);
            var depth = detail_coord(code);
            if edge_op {
                depth = select(0.0, 1.0, (face & 1u) == 0u);
            } else if slope {
                depth = 1.0 / 16.0;
            } else if model {
                depth = model_depth(model_bits);
                ao = 3u;
                light = w2 & 255u;
                model_face = true;
                model_shift = vec2<f32>(f32((w2 >> 8u) & 15u), f32((w2 >> 12u) & 15u)) / 16.0;
            }
            var p = vec3<f32>(base);
            p[d] += depth;
            p[u] += detail_coord(select(lo.x, hi.x, c == 1u || c == 2u));
            p[v] += detail_coord(select(lo.y, hi.y, c >= 2u));
            if slope {
                switch tag {
                    case 17u: { p.y += p.x - f32(base.x); }
                    case 18u: { p.y += 1.0 - (p.x - f32(base.x)); }
                    case 19u: { p.y += 1.0 - (p.z - f32(base.z)); }
                    default: { p.y += p.z - f32(base.z); }
                }
            }
            local = p;
        } else {
            var corner = base;
            if c == 1u || c == 2u {
                corner[u] += size.x;
            }
            if c >= 2u {
                corner[v] += size.y;
            }

            // Water surfaces: lower the quad's upper edge (never the bottom face).
            var top = base.y;
            if u == 1u {
                top += size.x;
            } else if v == 1u {
                top += size.y;
            }
            var drop = 0.0;
            if face != 3u && corner.y == top {
                drop = f32((w1 >> 16u) & 31u) / 16.0;
            }
            local = vec3<f32>(corner) - vec3<f32>(0.0, drop, 0.0);
        }

        // Planar UVs from the chunk-local position: merged quads tile the texture.
        uv = java_uv(face_uv(face, local), uv_m, uv_offset) + model_shift;
    }

    var face_shade = array<f32, 8>(0.8, 0.8, 1.0, 0.55, 0.68, 0.68, 0.9, 0.9);
    var ao_curve = array<f32, 4>(0.42, 0.62, 0.82, 1.0);
    // v1.2 Track 9: Java's darkest corner (all four cells at 0.2), word 3.
    if ((w3 >> (28u + c)) & 1u) == 1u {
        ao_curve[0] = 0.22;
    }

    let rel = offset + local;
    var out: VsOut;
    out.clip = g.view_proj * vec4<f32>(rel, 1.0);
    if java_back {
        // Every corner at one point beyond the far plane: nothing drawn.
        out.clip = vec4<f32>(0.0, 0.0, 2.0, 1.0);
    }
    out.uv = uv;
    let layer_high = select((w1 >> 21u) & 15u,
        ((w0 >> 5u) & 1u) | (((w0 >> 11u) & 1u) << 1u) | (((w0 >> 17u) & 1u) << 2u) | (((w0 >> 30u) & 1u) << 3u),
        detail);
    let fine_high = ((w0 >> 5u) & 1u) | (((w0 >> 11u) & 1u) << 1u) | (((w0 >> 17u) & 1u) << 2u) | (((w0 >> 18u) & 1u) << 3u);
    out.layer = (w1 & 255u) | (select(layer_high, fine_high, fine) << 8u);
    if java_face {
        // Layer bit 12 (word 1 bit 25): the layers from 4096.
        out.layer |= ((w1 >> 25u) & 1u) << 12u;
    }
    if plain_detail {
        // v1.9 Track 1: a plain detail quad's layer bit 12 (word 0 bit 31).
        out.layer |= (w0 >> 31u) << 12u;
    }
    if !detail {
        // v1.0 second gap round R7c: a normal or cross quad's layer bit 12
        // (word 1 bit 29), the dappled forest's tinted layers.
        out.layer |= ((w1 >> 29u) & 1u) << 12u;
    }
    // A bamboo leaf is shaded as a face up (`shade_direction_override`);
    // a baked Java face by its own shade face.
    let shade_face = select(select(real_face, 2u, leaf), java_shade, java_face);
    out.shade = face_shade[shade_face] * ao_curve[ao];
    out.dist = fog_distances(rel);
    out.rel = rel;
    var normals = array<vec3<f32>, 8>(
        vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(-1.0, 0.0, 0.0),
        vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(0.0, -1.0, 0.0),
        vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(0.0, 0.0, -1.0),
        vec3<f32>(-0.707, 0.0, 0.707), vec3<f32>(0.707, 0.0, 0.707));
    out.normal = normals[shade_face];
    // v1.0 final track F3: a normal quad's variant group (word 1 bits 25-26).
    let group = select((w1 >> 25u) & 3u, 0u, detail || face >= 6u);
    // A fire cross's texture: bit 8 picks `fire_1` (Java's floor model).
    let is_fire = face >= 6u && !detail && (out.layer == 89u || out.layer == 1300u);
    var second = 0u;
    if is_fire {
        second = java_fire_floor(origin + vec3<i32>(base)) << 8u;
    }
    out.variant = vec4<i32>(origin, i32(group | (face << 4u) | second));
    out.local = local;
    // v1.2 Track 9 (owner decision 8): Java's quarter light levels, word 3.
    let quarters = (w3 >> (4u * c)) & 15u;
    let sky_level = f32(light & 15u) + f32(quarters & 3u) / 4.0;
    let block_level = f32(light >> 4u) + f32(quarters >> 2u) / 4.0;
    out.light = vec2<f32>(sky_level, block_level) / 15.0;
    let tint = (w3 >> 16u) & 0xFFFu;
    out.tint = vec4<f32>(0.0);
    if tint != 0u {
        out.tint = tint_of(quads[tints + tint - 1u]);
    }
    out.lightmap = sample_lightmap(block_level, sky_level);
    out.sun_tint = sun_tint(block_level, sky_level, out.normal);
    return out;
}

// Lightmap brightness curve (Java 26.3 lightmap.fsh).
fn curve(l: vec2<f32>) -> vec2<f32> {
    return l / (4.0 - 3.0 * l);
}

// The corner colours, converted once for the sRGB target, times face and
// corner shade and the sun-facing tint.
fn lighting(in: VsOut) -> vec3<f32> {
    return from_srgb(in.lightmap) * in.shade * in.sun_tint;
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

// The sky's colour in direction `dir`, as sky.wgsl draws it: Java's sky
// plane 16 blocks up, fogged toward the horizon by distance up to the sky
// fog end, in sRGB.
fn sky_at(dir: vec3<f32>) -> vec3<f32> {
    var fogged = 1.0;
    if dir.y > 1e-4 {
        let end = max(g.fog_ends.x, 1.0);
        let spherical = 16.0 / dir.y;
        let horizontal = spherical * sqrt(max(1.0 - dir.y * dir.y, 0.0));
        fogged = select(clamp(spherical / end, 0.0, 1.0), 1.0, horizontal >= end);
    }
    return from_srgb(mix(to_srgb(g.zenith_color.rgb), to_srgb(g.fog_color.rgb), fogged));
}

// v1.0 final track F3: the texture of an opaque face, its cell's UVs
// turned or mirrored by Java's random model variant (`java_variant`).
// Sampled with the planar UVs' gradients, turned alike, so the mip level
// stays smooth across the cells' edges.
fn sample_opaque(in: VsOut) -> vec4<f32> {
    let dx = dpdx(in.uv);
    let dy = dpdy(in.uv);
    let group = u32(in.variant.w) & 15u;
    var m = 0u;
    if group != 0u {
        let face = (u32(in.variant.w) >> 4u) & 7u;
        var normals = array<vec3<f32>, 6>(
            vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(-1.0, 0.0, 0.0),
            vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(0.0, -1.0, 0.0),
            vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(0.0, 0.0, -1.0));
        let cell = in.variant.xyz + vec3<i32>(floor(in.local - normals[face] * 0.5));
        m = variant_symmetry(group, java_variant(cell, select(2u, 4u, group == 3u)), face);
    }
    var rows = array<vec4<f32>, 8>(
        vec4<f32>(1.0, 0.0, 0.0, 1.0), vec4<f32>(-1.0, 0.0, 0.0, 1.0),
        vec4<f32>(1.0, 0.0, 0.0, -1.0), vec4<f32>(-1.0, 0.0, 0.0, -1.0),
        vec4<f32>(0.0, 1.0, 1.0, 0.0), vec4<f32>(0.0, -1.0, 1.0, 0.0),
        vec4<f32>(0.0, 1.0, -1.0, 0.0), vec4<f32>(0.0, -1.0, -1.0, 0.0));
    let r = rows[m];
    let turn = mat2x2<f32>(vec2<f32>(r.x, r.z), vec2<f32>(r.y, r.w));
    return sample_block_grad(turn * in.uv, in.layer, turn * dx, turn * dy);
}

@fragment
fn fs_opaque(in: VsOut) -> @location(0) vec4<f32> {
    var tex = sample_opaque(in);
    tex = vec4<f32>(apply_tint(tex.rgb, in.tint), tex.a);
    return vec4<f32>(apply_fog(tex.rgb * lighting(in), in.dist, in.rel), 1.0);
}

@fragment
fn fs_cutout(in: VsOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    // Fire occupies layers 89..95 (soul fire 1300..1306) and animates entirely on the GPU.
    // v1.0 final track F3: or Java's second texture, packed in FIRE_1.
    let soul = in.layer == 1300u;
    let fire = in.layer == 89u || soul;
    // v1.0 second gap round R6b: Java draws a cross plane's two sides as
    // faces of their own, neither mirrored; the game's one double-sided
    // quad turns u round on its back.
    let cross_back = !front && !fire && ((in.variant.w >> 4) & 7) >= 6;
    let uv = select(in.uv, vec2<f32>(1.0 - in.uv.x, in.uv.y), cross_back);
    let frame = u32(g.sun.w * 10.0) % 7u;
    let second = fire && ((u32(in.variant.w) >> 8u) & 1u) == 1u;
    let fire_layer = select(select(89u, 1300u, soul) + frame, FIRE_1 + frame / 3u, second);
    let layer = select(in.layer, fire_layer, fire);
    var tex = sample_block(uv, layer);
    if second {
        tex = fire_1_color(tex, frame % 3u, soul);
    }
    if tex.a < 0.5 {
        discard;
    }
    tex = vec4<f32>(apply_tint(tex.rgb, in.tint), tex.a);
    return vec4<f32>(apply_fog(tex.rgb * select(lighting(in), vec3<f32>(1.0), fire), in.dist, in.rel), 1.0);
}

// v1.0 gap Track 5c: the Nether portal's animated texture. Java's
// `nether_portal.png` runs 32 frames of one tick each (its `.mcmeta` sets no
// frame time); the game's single original layer moves on the same clock as
// two copies scrolled diagonally opposite ways, a texel every second frame,
// so the swirl churns and repeats every 32 ticks. The layer is on the first
// texture page with or without paging, so the second copy samples it there.
const PORTAL_LAYER: u32 = 81u;
fn portal_step() -> f32 {
    return f32((u32(g.sun.w * 20.0) % 32u) / 2u) / 16.0;
}

@fragment
fn fs_translucent(in: VsOut) -> @location(0) vec4<f32> {
    let portal = in.layer == PORTAL_LAYER;
    let step = portal_step();
    let dx = dpdx(in.uv);
    let dy = dpdy(in.uv);
    var tex = sample_block(in.uv + select(vec2<f32>(0.0), vec2<f32>(step, step), portal), in.layer);
    if portal {
        let other = textureSampleGrad(blocks, blocks_sampler, in.uv + vec2<f32>(-step, step), PORTAL_LAYER, dx, dy);
        tex = (tex + other) * 0.5;
    }
    var color = apply_tint(tex.rgb, in.tint) * lighting(in);
    var alpha = tex.a;
    if g.environment.y > 0.5 && in.layer == 5u && in.normal.y > 0.5 && in.rel.y < 0.0 {
        // Analytic normals keep greedy quad edges joined. Spatial periods
        // divide the camera wrap; temporal periods divide the time wrap.
        // Sampled per texel (16 per block), so the ripples' highlights
        // keep the block art's pixel grid instead of smooth bands.
        let p = (floor((in.rel.xz + g.environment.zw) * 16.0) + 0.5) / 16.0;
        let t = g.sun.w;
        let a = dot(p, vec2<f32>(0.785398, 0.392699)) + t * 1.047198;
        let b = dot(p, vec2<f32>(-0.392699, 0.785398)) + t * 0.628319;
        let c = dot(p, vec2<f32>(0.196350, 0.196350)) - t * 0.418879;
        let slope = 0.12 * cos(a) * vec2<f32>(0.785398, 0.392699)
            + 0.07 * cos(b) * vec2<f32>(-0.392699, 0.785398)
            + 0.10 * cos(c) * vec2<f32>(0.196350, 0.196350);
        let normal = normalize(vec3<f32>(-slope.x, 1.0, -slope.y));
        let view = normalize(-in.rel);
        let reflected = reflect(-view, normal);
        let fresnel = 0.02 + 0.98 * pow(1.0 - max(dot(normal, view), 0.0), 5.0);
        let access = curve(in.light).x;
        // Reflect the analytic sky, not scene geometry. Underground water
        // gets no sky reflection; underwater and side faces keep base shading.
        let reflection = sky_at(reflected);
        color = mix(color, reflection, fresnel * access);
        if g.environment.x < 0.5 {
            let moon = g.sun.y < 0.0;
            let dir = select(g.sun.xyz, -g.sun.xyz, moon);
            let glint = pow(max(dot(reflected, dir), 0.0), 180.0);
            let glow = select(vec3<f32>(1.0, 0.82, 0.55), vec3<f32>(0.5, 0.65, 1.0), moon);
            color += glow * glint * access * (1.0 - g.params.w) * 0.7;
        }
        alpha = mix(alpha, 0.92, fresnel * access);
    }
    return vec4<f32>(apply_fog(color, in.dist, in.rel), alpha);
}
