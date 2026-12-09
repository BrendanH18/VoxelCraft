// Mob box models, camera-relative. Plain boxes arrive as instances and
// `vs_box` expands each into its six faces; textured, translucent and flat
// geometry arrives as vertices already transformed on the CPU (`vs_main`).
// Lighting matches the terrain shader (sky light x daylight, face shading,
// fog).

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
// v1.0 final track F3: fire's second texture, as chunk.wgsl's
// `fire_1_color` decodes it (a flame is always fire's colours).
fn fire_1_color(texel: vec4<f32>, channel: u32) -> vec4<f32> {
    let v = clamp(texel[channel], 0.0, 1.0);
    let e = select(1.055 * pow(v, 1.0 / 2.4) - 0.055, v * 12.92, v <= 0.0031308) * 255.0;
    if e < 127.5 {
        return vec4<f32>(0.0);
    }
    let h = clamp((round(e) - 128.0) / 127.0, 0.0, 1.0);
    let c = vec3<f32>(255.0, 75.0 + 180.0 * h, 15.0 + 105.0 * h * h);
    return vec4<f32>(from_srgb(round(c) / 255.0), 1.0);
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
@group(1) @binding(0) var blocks: texture_2d_array<f32>;
@group(1) @binding(1) var blocks_sampler: sampler;
@group(1) @binding(2) var items: texture_2d_array<f32>;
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
@group(2) @binding(0) var skin: texture_2d_array<f32>;
// v1.2 Track 10: the mob atlas (`entity::model::skins`), read a texel at a
// time as Java's entity textures are (no filtering, no mipmaps).
@group(2) @binding(1) var mob_atlas: texture_2d<f32>;
const NO_SKIN: u32 = 0xffffffffu;

// v1.2 Track 10: `ModelPart.Cube`'s texture net (`skins::skin_uv`): the
// texel of the point at fractions `t` along this game's x, y and z of a
// box on face `face` (-X, +X, -Y, +Y, -Z, +Z), from `texOffs` and the
// `addBox` size (net.xyz; net.w: mirrored). -X shows Java's west, +X east
// (swapped when mirrored), -Y up, +Y down, -Z south and +Z north.
fn skin_uv(face: u32, t: vec3<f32>, net: vec4<f32>, offs: vec2<f32>) -> vec2<f32> {
    let w = net.x;
    let h = net.y;
    let d = net.z;
    let mirror = net.w > 0.5;
    let fx = select(t.x, 1.0 - t.x, mirror);
    let fy = 1.0 - t.y;
    let fz = 1.0 - t.z;
    let u1 = offs.x + d;
    let u2 = u1 + w;
    let v1 = offs.y + d;
    var f = face;
    if mirror && face < 2u {
        f = 1u - face;
    }
    switch f {
        case 0u: { return vec2<f32>(u1 - fz * d, v1 + fy * h); }
        case 1u: { return vec2<f32>(u2 + fz * d, v1 + fy * h); }
        case 2u: { return vec2<f32>(u2 + fx * w, v1 - fz * d); }
        case 3u: { return vec2<f32>(u1 + fx * w, offs.y + t.z * d); }
        case 4u: { return vec2<f32>(u2 + d + w - fx * w, v1 + fy * h); }
        default: { return vec2<f32>(u1 + fx * w, v1 + fy * h); }
    }
}

// The texel at `uv` of a box's layered textures (each layer's atlas
// origin `x | y << 16`, bottom first): the last layer with an opaque
// texel there wins, as Java's cutout layers drawn over one another do.
// A flat-path vertex (no layers) carries its atlas texel itself.
fn skin_texel(uv: vec2<f32>, skins: vec4<u32>) -> vec4<f32> {
    let local = vec2<i32>(floor(uv));
    if skins.x == NO_SKIN {
        return textureLoad(mob_atlas, local, 0);
    }
    var out = vec4<f32>(0.0);
    for (var i = 0u; i < 4u; i++) {
        let s = skins[i];
        if s == NO_SKIN {
            break;
        }
        let texel = textureLoad(mob_atlas, local + vec2<i32>(i32(s & 0xffffu), i32(s >> 16u)), 0);
        // `entityCutout`'s threshold.
        if texel.a >= 0.1 {
            out = texel;
        }
    }
    return out;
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

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    // x: sky light, y: face shade, z: hurt, w: emissive
    @location(2) light: vec4<f32>,
    @location(3) dist: vec2<f32>,
    @location(5) rel: vec3<f32>,
    @location(4) torch: f32,
    @location(6) @interpolate(flat) material: u32,
    @location(7) @interpolate(flat) layer: u32,
    // v1.2 Track 10: a textured box's layers' atlas origins (`NO_SKIN`: none).
    @location(8) @interpolate(flat) skins: vec4<u32>,
};

@vertex
fn vs_main(
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) light: vec4<f32>,
    @location(4) torch: vec4<f32>,
) -> VsOut {
    var out: VsOut;
    out.torch = torch.x;
    out.material = u32(round(torch.y * 255.0));
    out.layer = u32(round(torch.z * 255.0)) + u32(round(torch.w * 255.0)) * 256u;
    out.clip = g.view_proj * vec4<f32>(pos, 1.0);
    out.uv = uv;
    out.color = color;
    out.light = light;
    out.dist = fog_distances(pos);
    out.rel = pos;
    out.skins = vec4<u32>(NO_SKIN);
    return out;
}

// One vertex of a box instance (`BoxInstance` in entity/model.rs, whose
// `vertex` mirrors this): 36 per box, faces in -X, +X, -Y, +Y, -Z, +Z order,
// each two triangles wound counter-clockwise seen from outside.
@vertex
fn vs_box(
    @builtin(vertex_index) index: u32,
    // Rows of the affine map from box space to camera-relative blocks.
    @location(0) row0: vec4<f32>,
    @location(1) row1: vec4<f32>,
    @location(2) row2: vec4<f32>,
    // Box corners; w: the face-noise offsets along a face's two axes.
    @location(3) lo: vec4<f32>,
    @location(4) hi: vec4<f32>,
    @location(5) color: vec4<f32>,
    // x: sky light, y: block light, z: hurt, w: emissive
    @location(6) light: vec4<f32>,
    // Face shades: -X, +X, -Y, +Y, then -Z, +Z.
    @location(7) shade_xy: vec4<f32>,
    @location(8) shade_z: vec4<f32>,
) -> VsOut {
    let face = index / 6u;
    let corner = index % 6u;
    let axis = face / 2u;
    let positive = (face & 1u) == 1u;
    // Corner parameters along the face's two in-plane axes, one bit per
    // corner: (0,0) (1,0) (1,1) (0,0) (1,1) (0,1) on a + face and
    // (0,0) (1,1) (1,0) (0,0) (0,1) (1,1) on a - face.
    let a = f32((select(38u, 22u, positive) >> corner) & 1u);
    let b = f32((select(50u, 52u, positive) >> corner) & 1u);
    let size = hi.xyz - lo.xyz;
    let along = select(lo.xyz, hi.xyz, positive);
    var p: vec3<f32>;
    var face_uv: vec2<f32>;
    var shade: f32;
    if axis == 0u {
        p = vec3<f32>(along.x, lo.y + size.y * a, lo.z + size.z * b);
        face_uv = p.yz;
        shade = select(shade_xy.x, shade_xy.y, positive);
    } else if axis == 1u {
        p = vec3<f32>(lo.x + size.x * b, along.y, lo.z + size.z * a);
        face_uv = p.zx;
        shade = select(shade_xy.z, shade_xy.w, positive);
    } else {
        p = vec3<f32>(lo.x + size.x * a, lo.y + size.y * b, along.z);
        face_uv = p.xy;
        shade = select(shade_z.x, shade_z.y, positive);
    }
    let pos = vec3<f32>(dot(row0.xyz, p) + row0.w, dot(row1.xyz, p) + row1.w, dot(row2.xyz, p) + row2.w);
    var out: VsOut;
    out.torch = light.y;
    // v0.18 Track 6: a box's material pattern (byte 6 of its shades) draws
    // from block layer 1279 + pattern as material 6. v1.9 Track 4: pattern
    // 11, the frostbite's frost crust, is layer 5617 (`model::FROST_TEX`).
    let pattern = u32(round(shade_z.z * 255.0));
    out.material = select(0u, 6u, pattern > 0u);
    out.layer = select(0u, select(1279u + pattern, 5617u, pattern == 11u), pattern > 0u);
    out.clip = g.view_proj * vec4<f32>(pos, 1.0);
    out.uv = face_uv + vec2<f32>(lo.w + f32(axis) * 31.0 + f32(face & 1u) * 17.0, hi.w);
    out.color = color;
    out.light = vec4<f32>(light.x, shade, light.z, light.w);
    out.dist = fog_distances(pos);
    out.rel = pos;
    out.skins = vec4<u32>(NO_SKIN);
    return out;
}

// v1.2 Track 10: one vertex of a textured box (`SkinnedBox` in
// entity/model/skins.rs, whose `vertex` mirrors this): the box placed as
// `vs_box` places it, its UV from Java's texture net, drawn without culling
// (`entityCutoutNoCull`) so the inside shows through cut-outs.
@vertex
fn vs_skinned(
    @builtin(vertex_index) index: u32,
    @location(0) row0: vec4<f32>,
    @location(1) row1: vec4<f32>,
    @location(2) row2: vec4<f32>,
    // Box corners; w: `texOffs` u and v.
    @location(3) lo: vec4<f32>,
    @location(4) hi: vec4<f32>,
    // The `addBox` size; w: mirrored.
    @location(5) net: vec4<f32>,
    @location(6) skins: vec4<u32>,
    @location(7) color: vec4<f32>,
    @location(8) light: vec4<f32>,
    @location(9) shade_xy: vec4<f32>,
    @location(10) shade_z: vec4<f32>,
) -> VsOut {
    let face = index / 6u;
    let corner = index % 6u;
    let axis = face / 2u;
    let positive = (face & 1u) == 1u;
    let a = f32((select(38u, 22u, positive) >> corner) & 1u);
    let b = f32((select(50u, 52u, positive) >> corner) & 1u);
    let side = select(0.0, 1.0, positive);
    var t: vec3<f32>;
    var shade: f32;
    if axis == 0u {
        t = vec3<f32>(side, a, b);
        shade = select(shade_xy.x, shade_xy.y, positive);
    } else if axis == 1u {
        t = vec3<f32>(b, side, a);
        shade = select(shade_xy.z, shade_xy.w, positive);
    } else {
        t = vec3<f32>(a, b, side);
        shade = select(shade_z.x, shade_z.y, positive);
    }
    let p = lo.xyz + (hi.xyz - lo.xyz) * t;
    let pos = vec3<f32>(dot(row0.xyz, p) + row0.w, dot(row1.xyz, p) + row1.w, dot(row2.xyz, p) + row2.w);
    var out: VsOut;
    out.torch = light.y;
    out.material = 11u;
    out.layer = 0u;
    out.clip = g.view_proj * vec4<f32>(pos, 1.0);
    out.uv = skin_uv(face, t, net, vec2<f32>(lo.w, hi.w));
    out.color = color;
    out.light = vec4<f32>(light.x, shade, light.z, light.w);
    out.dist = fog_distances(pos);
    out.rel = pos;
    out.skins = skins;
    return out;
}

fn hash2(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(123.34, 456.21));
    let r = q + dot(q, q + 45.32);
    return fract(r.x * r.y);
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

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let area_normal = cross(dpdx(in.rel), dpdy(in.rel));
    let length_sq = dot(area_normal, area_normal);
    var face_normal = vec3<f32>(0.0, 1.0, 0.0);
    if length_sq > 1e-20 {
        face_normal = area_normal * inverseSqrt(length_sq);
    }
    let normal = select(face_normal, -face_normal, dot(face_normal, -in.rel) < 0.0);
    // Per-texel brightness noise gives the flat colours a pixel-art texture.
    let n = hash2(floor(in.uv) + 0.5) - 0.5;
    // Colours are authored in sRGB, like the block textures.
    var base = pow(in.color.rgb, vec3<f32>(2.2)) * (1.0 + n * in.color.a);

    // Held blocks and item icons share the terrain bind group. Both are
    // sampled up front so derivatives stay in uniform control flow.
    // Patterned boxes (material 6) sample one texel per model pixel.
    let block_uv = select(in.uv, in.uv / 16.0, in.material == 6u);
    // v1.0 final track F3: a flame's `fire_1` quad (material 7) names its
    // packed layer in bits 0-11 and the frame's channel in bits 12-13.
    let block_layer = select(min(in.layer, 8191u), in.layer & 4095u, in.material == 7u);
    let held_block = sample_block(block_uv, block_layer);
    let held_icon = textureSample(items, blocks_sampler, in.uv, max(in.layer, 8192u) - 8192u);
    let texel = clamp(vec2<i32>(floor(in.uv)), vec2<i32>(0), vec2<i32>(63));
    // v0.18 Track 6: a ground shadow (`entity/shadow.rs`). The uv runs 0..1
    // across the shadow's diameter; alpha is the piece's strength. The disc
    // is drawn on a 16-step pixel grid with a soft rim, black, fogged out.
    if in.material == 5u {
        let cell = (floor(in.uv * 16.0) + 0.5) / 16.0;
        let d = length(cell - vec2<f32>(0.5)) * 2.0;
        let disc = 1.0 - smoothstep(0.55, 1.0, d);
        // Faded by Track 8's fog (Java's spherical and cylindrical distances).
        let fog = fog_value(in.dist);
        // Java blends in gamma space, darkening the on-screen colour by
        // (1 - a); this target blends in linear light, where that is (1 - a)^2.2.
        let a = disc * in.color.a * (1.0 - fog);
        return vec4<f32>(0.0, 0.0, 0.0, 1.0 - pow(1.0 - a, 2.2));
    }
    if in.material == 1u {
        // v1.5 Track 6 (DEF-04): the player's skin layer (0, the default).
        let tex = textureLoad(skin, texel, i32(in.layer), 0);
        if tex.a < 0.5 { discard; }
        base = tex.rgb;
    } else if in.material == 3u {
        // Armor sheet. Vertex colour is the leather dye (white for the rest).
        let tex = textureLoad(skin, texel, i32(in.layer), 0);
        if tex.a < 0.5 { discard; }
        base = tex.rgb * pow(in.color.rgb, vec3<f32>(2.2));
    } else if in.material == 11u {
        // v1.2 Track 10: a textured box's layers from the mob atlas,
        // tinted by the vertex colour (white for none).
        let tex = skin_texel(in.uv, in.skins);
        if tex.a < 0.1 { discard; }
        base = tex.rgb * pow(in.color.rgb, vec3<f32>(2.2));
    } else if in.material == 6u {
        // v0.18 Track 6: the pattern is a grey modulation, neutral at linear 0.5.
        base = pow(in.color.rgb, vec3<f32>(2.2)) * held_block.rgb * 2.0;
    } else if in.material == 7u {
        let tex = fire_1_color(held_block, (in.layer >> 12u) & 3u);
        if tex.a < 0.5 { discard; }
        base = tex.rgb;
    } else if in.material == 2u || in.material == 8u || in.material == 10u {
        // Block layers are below tex::ITEM_BASE (8192); icons are at and above it.
        // v1.0 second gap round R8b: material 8 is a beam's glow, the block
        // atlas blended at the vertex alpha (`BeaconRenderer`'s glow quads).
        // v1.0 second gap round R8c: material 10 is a beam's solid part, the
        // block atlas as material 2.
        let tex = select(held_block, held_icon, in.layer >= 8192u);
        if tex.a < 0.5 { discard; }
        // Vertex colour is the item's `minecraft:dye` tint (white for the
        // rest), authored in sRGB like the armor sheet's.
        base = tex.rgb * pow(in.color.rgb, vec3<f32>(2.2));
    }

    // v1.0 R15b: the lightmap at the entity's light (entity.vsh's
    // `sample_lightmap`), converted once for the sRGB target, times the
    // face shade and the sun-facing tint.
    let sky_level = in.light.x * 15.0;
    let block_level = in.torch * 15.0;
    let light_map = from_srgb(sample_lightmap(block_level, sky_level));
    let shaded = light_map * in.light.y * sun_tint(block_level, sky_level, normal);
    let lit = mix(shaded, vec3<f32>(1.0), in.light.w);
    var c = base * lit;
    // Hurt (v1.0 gap Track 7): Java's `OverlayTexture` red row is
    // (255, 0, 0) at alpha 0xB2, and entity.fsh mixes it in sRGB over the
    // face-shaded texel before the light map: `mix(red, texel * shade,
    // 178 / 255) * light`. Track 7b: the red takes the light map's colour
    // alone; the texel keeps all of this game's face lighting (the shade
    // and the sun-facing tint, `lit` over the light map's colour).
    if in.light.z > 0.0 {
        let light = mix(light_map, vec3<f32>(1.0), in.light.w);
        let face = lit / max(light, vec3<f32>(1e-3));
        let red = from_srgb(mix(vec3<f32>(1.0, 0.0, 0.0), to_srgb(base * face), 178.0 / 255.0));
        c = mix(c, red * light, in.light.z);
    }
    // Enchantment glint: a scrolling band, cheap enough to stay in this pass.
    if in.material == 3u && in.color.a > 0.5 {
        let stripe = abs(fract(in.uv.x * 0.11 - in.uv.y * 0.11 + g.sun.w * 0.35) - 0.5);
        c += vec3<f32>(0.55, 0.42, 0.9) * smoothstep(0.40, 0.50, 0.5 - stripe);
    }
    // Material 4 (slime shell) is drawn blended; everything else is opaque
    // (shadows, material 5, returned above).
    var alpha = select(1.0, 0.62, in.material == 4u);
    if in.material == 8u {
        alpha = in.color.a;
    }
    // v1.0 second gap round R8b: material 9, a model faded to the alpha in
    // its layer byte (the elder guardian's curse).
    if in.material == 9u {
        alpha = f32(in.layer & 255u) / 255.0;
    }
    // v1.0 second gap round R8c: a beam (materials 8 and 10) is fogged by
    // each fragment's own view depth, as `rendertype_beacon_beam.fsh` does
    // (`1.0 / gl_FragCoord.w` for both distances): its quads run hundreds of
    // blocks up and down, so distances interpolated from their far corners
    // would fog all of it.
    let beam = in.material == 8u || in.material == 10u;
    let depth = (g.view_proj * vec4<f32>(in.rel, 1.0)).w;
    return vec4<f32>(apply_fog(c, select(in.dist, vec2<f32>(depth), beam)), alpha);
}

// v0.15 Track D: Glowing. Glowing entities are drawn again, without depth,
// into a mask that `outline.wgsl` traces round. Skin and armor cutouts keep
// their holes so the outline hugs the drawn silhouette. v1.6 Track 5: the
// mask keeps the outline's colour (the team colour, which the glow copies
// carry as their vertex colour) at full alpha, as Java's
// `OutlineBufferSource` draws each entity in `getTeamColor`.
@fragment
fn fs_mask(in: VsOut) -> @location(0) vec4<f32> {
    let texel = clamp(vec2<i32>(floor(in.uv)), vec2<i32>(0), vec2<i32>(63));
    if in.material == 1u {
        if textureLoad(skin, texel, i32(in.layer), 0).a < 0.5 { discard; }
    } else if in.material == 3u {
        if textureLoad(skin, texel, i32(in.layer), 0).a < 0.5 { discard; }
    } else if in.material == 11u {
        if skin_texel(in.uv, in.skins).a < 0.1 { discard; }
    }
    return vec4<f32>(in.color.rgb, 1.0);
}
