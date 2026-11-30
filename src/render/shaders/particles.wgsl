struct Globals {
    view_proj: mat4x4<f32>, inv_view_proj: mat4x4<f32>, fog_color: vec4<f32>,
    zenith_color: vec4<f32>, sun: vec4<f32>, params: vec4<f32>, clouds: vec4<f32>,
    environment: vec4<f32>, effects: vec4<f32>, ambient: vec4<f32>,
    fog: vec4<f32>, fog_ends: vec4<f32>, sky_light: vec4<f32>, sunrise: vec4<f32>,
    cloud_color: vec4<f32>, fog_srgb: vec4<f32>,
    // v1.0 R15b: x: the lightmap's `BlockFactor`, y: a Wither boss bar's
    // world darkening; rgb: `visual/block_light_tint`.
    lightmap: vec4<f32>, block_tint: vec4<f32>,
};
struct Axes { right: vec4<f32>, up: vec4<f32> };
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
@group(1) @binding(0) var blocks: texture_2d_array<f32>;
@group(1) @binding(2) var items: texture_2d_array<f32>;
@group(1) @binding(1) var block_sampler: sampler;
// Extra pages on adapters that cap texture arrays (see `block_shader`).
@group(1) @binding(3) var blocks_1: texture_2d_array<f32>;
@group(1) @binding(4) var blocks_2: texture_2d_array<f32>;
@group(1) @binding(5) var blocks_3: texture_2d_array<f32>;
@group(1) @binding(6) var blocks_4: texture_2d_array<f32>;
@group(1) @binding(7) var blocks_5: texture_2d_array<f32>;
@group(1) @binding(8) var blocks_6: texture_2d_array<f32>;
@group(1) @binding(9) var blocks_7: texture_2d_array<f32>;
const BLOCK_PAGING: bool = false;
const PAGE_SHIFT: u32 = 8u;
fn sample_block(uv: vec2<f32>, layer: u32) -> vec4<f32> {
    if !BLOCK_PAGING { return textureSample(blocks, block_sampler, uv, layer); }
    let dx = dpdx(uv);
    let dy = dpdy(uv);
    let local = layer & ((1u << PAGE_SHIFT) - 1u);
    switch layer >> PAGE_SHIFT {
        case 1u: { return textureSampleGrad(blocks_1, block_sampler, uv, local, dx, dy); }
        case 2u: { return textureSampleGrad(blocks_2, block_sampler, uv, local, dx, dy); }
        case 3u: { return textureSampleGrad(blocks_3, block_sampler, uv, local, dx, dy); }
        case 4u: { return textureSampleGrad(blocks_4, block_sampler, uv, local, dx, dy); }
        case 5u: { return textureSampleGrad(blocks_5, block_sampler, uv, local, dx, dy); }
        case 6u: { return textureSampleGrad(blocks_6, block_sampler, uv, local, dx, dy); }
        case 7u: { return textureSampleGrad(blocks_7, block_sampler, uv, local, dx, dy); }
        default: { return textureSampleGrad(blocks, block_sampler, uv, local, dx, dy); }
    }
}
@group(2) @binding(0) var sprites: texture_2d_array<f32>;
@group(2) @binding(1) var sprite_sampler: sampler;
@group(2) @binding(2) var<uniform> axes: Axes;
struct Output {
    @builtin(position) clip: vec4<f32>, @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>, @location(2) @interpolate(flat) light: vec4<f32>,
    @location(3) dist: vec2<f32>,
};
@vertex fn vs_main(
    @builtin(vertex_index) vertex: u32, @location(0) center: vec3<f32>,
    @location(1) size: f32, @location(2) uv: vec4<f32>, @location(3) color: vec4<f32>,
    @location(4) light: vec4<f32>, @location(5) roll: vec4<f32>,
) -> Output {
    let corners = array<vec2<f32>, 6>(vec2<f32>(0., 1.), vec2<f32>(1., 1.), vec2<f32>(1., 0.), vec2<f32>(1., 0.), vec2<f32>(0., 0.), vec2<f32>(0., 1.));
    let c = corners[vertex];
    // R16b: the quad's roll (`SingleQuadParticle.roll`) in the view plane.
    let off = vec2<f32>((c.x * 2. - 1.) * size, (1. - c.y * 2.) * size);
    let cr = cos(roll.x); let sr = sin(roll.x);
    let turned = vec2<f32>(off.x * cr - off.y * sr, off.x * sr + off.y * cr);
    let pos = center + axes.right.xyz * turned.x + axes.up.xyz * turned.y;
    var out: Output;
    out.clip = g.view_proj * vec4<f32>(pos, 1.);
    out.uv = mix(uv.xy, uv.zw, c);
    out.color = color; out.light = light; out.dist = fog_distances(center);
    return out;
}
// v1.0 gap Track 5c: night vision is lightmap.fsh's ambient term, the
// brighter of the ambient colour and `visual/night_vision_color` (#999999)
// times its strength (g.effects.x), as in chunk.wgsl.
fn ambient_light() -> vec3<f32> {
    return max(g.ambient.rgb, vec3<f32>(153. / 255. * g.effects.x));
}
// Darkness (g.effects.z) comes off before the clamp; Brightness (Java's
// gamma, g.effects.y) curves it, as in chunk.wgsl.
fn lightmap(raw: vec3<f32>) -> vec3<f32> {
    let c = clamp(raw - vec3<f32>(g.effects.z), vec3<f32>(0.), vec3<f32>(1.));
    let top = max(max(c.r, c.g), max(c.b, 1e-4));
    let inv = 1. - top;
    return mix(c, c * ((1. - inv * inv * inv * inv) / top), g.effects.y);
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

@fragment fn fs_main(in: Output) -> @location(0) vec4<f32> {
    var texel: vec4<f32>;
    // light.w: 0 sprite, 1 block, 4 item icon (v1.0 gap Track 2g); +2 emissive.
    if in.light.w > 3.5 {
        texel = textureSampleLevel(items, block_sampler, in.uv, i32(in.light.z), 0.);
    } else if (in.light.w % 2.) > 0.5 {
        texel = sample_block(in.uv, u32(in.light.z));
    } else {
        texel = textureSampleLevel(sprites, sprite_sampler, in.uv, i32(in.light.z), 0.);
    }
    if texel.a * in.color.a < 0.1 { discard; }
    // Dither fractional ambient-effect alpha, keeping the unified depth-writing pass.
    let screen = vec2<u32>(in.clip.xy);
    let threshold = f32((screen.x & 3u) * 4u + (screen.y & 3u)) / 16.;
    if in.color.a < threshold { discard; }
    // v1.0 R15b: particle.vsh's `sample_lightmap` at the particle's light;
    // full-bright particles read `FULL_BRIGHT`'s texel (block and sky 15).
    var light = in.light.xy * 15.;
    if (in.light.w % 4.) > 1.5 { light = vec2<f32>(15.); }
    let lit = from_srgb(sample_lightmap(light.y, light.x));
    let base = texel.rgb * pow(in.color.rgb, vec3<f32>(2.2)) * lit;
    return vec4<f32>(apply_fog(base, in.dist), 1.);
}
