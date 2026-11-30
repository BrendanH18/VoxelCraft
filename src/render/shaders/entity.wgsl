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
fn sample_block(uv: vec2<f32>, layer: u32) -> vec4<f32> {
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
    // from block layer 1279 + pattern as material 6.
    let pattern = u32(round(shade_z.z * 255.0));
    out.material = select(0u, 6u, pattern > 0u);
    out.layer = select(0u, 1279u + pattern, pattern > 0u);
    out.clip = g.view_proj * vec4<f32>(pos, 1.0);
    out.uv = face_uv + vec2<f32>(lo.w + f32(axis) * 31.0 + f32(face & 1u) * 17.0, hi.w);
    out.color = color;
    out.light = vec4<f32>(light.x, shade, light.z, light.w);
    out.dist = fog_distances(pos);
    out.rel = pos;
    return out;
}

fn hash2(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(123.34, 456.21));
    let r = q + dot(q, q + 45.32);
    return fract(r.x * r.y);
}

// Same curve as terrain: dim levels fall off quickly.
fn curve(l: f32) -> f32 {
    return l / (4.0 - 3.0 * l);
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
    // Moonlight takes its blue from `visual/sky_light_color` (overworld_light).
    let tint = select(warm, vec3<f32>(1.0), moon);
    let diffuse = max(dot(normal, dir), 0.0);
    return mix(tint * (0.62 + 0.38 * diffuse), vec3<f32>(0.85), g.params.w);
}

// v0.18 Track 8: Java 26.3's lightmap (`lightmap.fsh`) for the Overworld,
// in Java's gamma space: the dimension's ambient colour, plus sky light
// (the brightness curve times `visual/sky_light_factor` and
// `visual/sky_light_color`, blue at night), plus block light
// (`visual/block_light_tint` #FFD88C mixed toward white by
// 0.9 * (2l - 1)^2, times the curve and Java's block factor 1.4), clamped,
// with night vision and the Brightness option; then converted once for the
// sRGB target. Face and corner shading and VoxelCraft's sun-facing tint stay
// outside the conversion (the tint weighted by the sky's share), so fully
// sunlit faces look as before while shade, night and torch-lit interiors
// take Java's darkness and warmth.
fn overworld_light(sky_level: f32, block_level: f32, normal: vec3<f32>, shade: f32) -> vec3<f32> {
    let sky = (sky_level / (4.0 - 3.0 * sky_level)) * g.params.z * g.sky_light.rgb;
    let p = (2.0 * block_level - 1.0) * (2.0 * block_level - 1.0);
    let hue = mix(vec3<f32>(1.0, 0.847, 0.549), vec3<f32>(1.0), 0.9 * p);
    let block = hue * (block_level / (4.0 - 3.0 * block_level)) * 1.4;
    let raw = ambient_light() + sky + block;
    let s = max(max(sky.r, sky.g), sky.b);
    let b = max(max(block.r, block.g), block.b);
    let share = clamp(s / max(s + b, 1e-4), 0.0, 1.0);
    let sun = mix(vec3<f32>(1.0), daylight_tint(normal), share);
    return from_srgb(lightmap(raw)) * shade * sun;
}

// v1.0 gap Track 7b: `overworld_light`'s light-map colour alone, with no
// face shade or sun-facing tint: what Java's hurt overlay red is lit by.
fn overworld_light_map(sky_level: f32, block_level: f32) -> vec3<f32> {
    let sky = (sky_level / (4.0 - 3.0 * sky_level)) * g.params.z * g.sky_light.rgb;
    let p = (2.0 * block_level - 1.0) * (2.0 * block_level - 1.0);
    let hue = mix(vec3<f32>(1.0, 0.847, 0.549), vec3<f32>(1.0), 0.9 * p);
    let block = hue * (block_level / (4.0 - 3.0 * block_level)) * 1.4;
    let raw = ambient_light() + sky + block;
    return from_srgb(lightmap(raw));
}

// Java 26.3 adds the environment ambient colour to sky and block light.
// The Overworld retains its existing daylight presentation in this scoped fix.
fn dimension_light(sky: vec3<f32>, torch: vec3<f32>) -> vec3<f32> {
    if g.ambient.w > 0.0 {
        // Unclamped: `lightmap` clamps it after Darkness, as Java does.
        return ambient_light() + sky + torch;
    }
    // The Overworld's ambient #0a0a0a (about 0.04), or night vision's.
    return max(sky, torch) * 0.96 + max(ambient_light(), vec3<f32>(0.04));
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
        let tex = textureLoad(skin, texel, 0, 0);
        if tex.a < 0.5 { discard; }
        base = tex.rgb;
    } else if in.material == 3u {
        // Armor sheet. Vertex colour is the leather dye (white for the rest).
        let tex = textureLoad(skin, texel, i32(in.layer), 0);
        if tex.a < 0.5 { discard; }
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

    // Sky light scaled by daylight, or warm torch light, whichever is brighter.
    let sky = curve(in.light.x) * g.params.z * daylight_tint(normal);
    let torch = curve(in.torch) * vec3<f32>(1.0, 0.86, 0.66);
    var shaded = lightmap(dimension_light(sky, torch)) * in.light.y;
    if g.ambient.w <= 0.0 {
        shaded = overworld_light(in.light.x, in.torch, normal, in.light.y);
    }
    let lit = mix(shaded, vec3<f32>(1.0), in.light.w);
    var c = base * lit;
    // Hurt (v1.0 gap Track 7): Java's `OverlayTexture` red row is
    // (255, 0, 0) at alpha 0xB2, and entity.fsh mixes it in sRGB over the
    // face-shaded texel before the light map: `mix(red, texel * shade,
    // 178 / 255) * light`. Track 7b: the red takes the light map's colour
    // alone; the texel keeps all of this game's face lighting (the shade
    // and the sun-facing tint, `lit` over the light map's colour).
    if in.light.z > 0.0 {
        var light = lightmap(dimension_light(vec3<f32>(curve(in.light.x) * g.params.z), torch));
        if g.ambient.w <= 0.0 {
            light = overworld_light_map(in.light.x, in.torch);
        }
        light = mix(light, vec3<f32>(1.0), in.light.w);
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
// into a one-channel mask that `outline.wgsl` traces round. Skin and armor
// cutouts keep their holes so the outline hugs the drawn silhouette.
@fragment
fn fs_mask(in: VsOut) -> @location(0) vec4<f32> {
    let texel = clamp(vec2<i32>(floor(in.uv)), vec2<i32>(0), vec2<i32>(63));
    if in.material == 1u {
        if textureLoad(skin, texel, 0, 0).a < 0.5 { discard; }
    } else if in.material == 3u {
        if textureLoad(skin, texel, i32(in.layer), 0).a < 0.5 { discard; }
    }
    return vec4<f32>(1.0, 1.0, 1.0, 1.0);
}
