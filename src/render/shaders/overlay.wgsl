// Block selection outline (world space) and 2D HUD (screen space).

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
const PAGE_LAYERS: u32 = 8192u;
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
    let local = layer % PAGE_LAYERS;
    switch layer / PAGE_LAYERS {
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
fn sample_block_level(uv: vec2<f32>, layer_in: u32) -> vec4<f32> {
    let layer = saw_frame(layer_in);
    if !BLOCK_PAGING { return textureSampleLevel(blocks, blocks_sampler, uv, layer, 0.0); }
    let local = layer % PAGE_LAYERS;
    switch layer / PAGE_LAYERS {
        case 1u: { return textureSampleLevel(blocks_1, blocks_sampler, uv, local, 0.0); }
        case 2u: { return textureSampleLevel(blocks_2, blocks_sampler, uv, local, 0.0); }
        case 3u: { return textureSampleLevel(blocks_3, blocks_sampler, uv, local, 0.0); }
        case 4u: { return textureSampleLevel(blocks_4, blocks_sampler, uv, local, 0.0); }
        case 5u: { return textureSampleLevel(blocks_5, blocks_sampler, uv, local, 0.0); }
        case 6u: { return textureSampleLevel(blocks_6, blocks_sampler, uv, local, 0.0); }
        case 7u: { return textureSampleLevel(blocks_7, blocks_sampler, uv, local, 0.0); }
        default: { return textureSampleLevel(blocks, blocks_sampler, uv, local, 0.0); }
    }
}

// Item icons, addressed as layers from 8192 on (see `tex::ITEM_BASE`).
@group(1) @binding(2) var items: texture_2d_array<f32>;
// v1.1 Track 7: the 32 × 32 page (the signs' textures), addressed as
// layers from 16384 on (see `tex::BIG_BASE`).
@group(1) @binding(10) var big: texture_2d_array<f32>;
const BIG_BASE: i32 = 16384;
@group(2) @binding(0) var font: texture_2d<f32>;
// v0.18 Track 7: the UI image atlas (wordmark, world icons).
@group(2) @binding(1) var ui_images: texture_2d<f32>;

@vertex
fn vs_line(@location(0) pos: vec3<f32>) -> @builtin(position) vec4<f32> {
    var clip = g.view_proj * vec4<f32>(pos, 1.0);
    // Reverse-Z bias without displacing a thin edge sideways.
    clip.z *= 1.0005;
    return clip;
}

@fragment
fn fs_line() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, 0.7);
}

struct UiOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) layer: f32,
    @location(2) color: vec4<f32>,
};

@vertex
fn vs_ui(
    @builtin(instance_index) instance: u32,
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) layer: f32,
    @location(3) color: vec4<f32>,
) -> UiOut {
    var out: UiOut;
    out.clip = vec4<f32>(pos, 0.0, 1.0);
    out.uv = uv;
    // Only the portrait draw (first instance 1) has its image bound.
    // A stale or dropped request must not reveal the general UI atlas.
    if layer < -3.5 && layer > -4.5 && instance == 0u { out.clip = vec4(2., 2., 0., 1.); }
    out.layer = layer;
    out.color = color;
    return out;
}

// v1.0 R17b: specialized at startup (`ui_shader`). True when the UI draws
// into a non-sRGB view of the frame, so its colours and their blending are
// sRGB values, as Java's GUI blends them; false on an adapter that can't
// give the frame a second view format, where the UI draws on the sRGB view
// and blends in linear light.
const SRGB_UI: bool = false;

// The sRGB transfer function and its inverse, per channel.
fn encode_srgb(c: vec3<f32>) -> vec3<f32> {
    let v = max(c, vec3<f32>(0.0));
    return select(1.055 * pow(v, vec3<f32>(1.0 / 2.4)) - 0.055, v * 12.92, v <= vec3<f32>(0.0031308));
}
fn decode_srgb(c: vec3<f32>) -> vec3<f32> {
    let v = max(c, vec3<f32>(0.0));
    return select(pow((v + 0.055) / 1.055, vec3<f32>(2.4)), v / 12.92, v <= vec3<f32>(0.04045));
}

// A texel of an sRGB texture (sampled as linear light) as its sRGB value,
// so tints multiply sRGB values as Java's do.
fn texel(c: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(encode_srgb(c.rgb), c.a);
}

// A UI fragment worked out in sRGB values, as its target takes it. On the
// sRGB fallback, which blends linear light, a translucent fragment imitates
// Java's sRGB blend as `style::veil` did before v1.0 R17b: the alpha is
// raised so black darkens as Java's does (it keeps `1 - a` of the sRGB
// value behind, `(1 - a)^2.2` of its light), and the colour picked so the
// result over mid grey is Java's.
fn ui_target(c: vec4<f32>) -> vec4<f32> {
    if SRGB_UI {
        return c;
    }
    let a = clamp(c.a, 0.0, 1.0);
    if a <= 0.0 || a >= 1.0 {
        return vec4<f32>(decode_srgb(c.rgb), a);
    }
    let la = 1.0 - pow(1.0 - a, 2.2);
    let mid = decode_srgb(vec3<f32>(0.5));
    let java = decode_srgb(c.rgb * a + vec3<f32>(0.5 * (1.0 - a)));
    return vec4<f32>(clamp((java - mid * (1.0 - la)) / la, vec3<f32>(0.0), vec3<f32>(1.0)), la);
}

@fragment
fn fs_ui(in: UiOut) -> @location(0) vec4<f32> {
    // v1.14 Track 7: the pipeline blends premultiplied colour, so one draw
    // can hold both what covers the frame by its alpha and, at layer -5,
    // what only adds light to it (`GuiPipeline.NAUSEA_OVERLAY`).
    if in.layer < -4.5 {
        let light = in.color.rgb * in.color.a;
        if SRGB_UI { return vec4<f32>(light, 0.0); }
        return vec4<f32>(decode_srgb(light), 0.0);
    }
    let c = ui_fragment(in);
    return vec4<f32>(c.rgb * c.a, c.a);
}

fn ui_fragment(in: UiOut) -> vec4<f32> {
    // layer -3: UI image, -2: font glyph, -1: flat colour, >= 0: tinted block texture,
    // >= 8192: tinted item icon, >= 16384: the 32 × 32 page (v1.1 Track 7).
    // A negative alpha fills the texture's shape with the colour instead
    // (the enchantment glint). Vertex colours are sRGB values with Java's
    // alpha.
    if in.layer >= 0.0 && in.color.a < 0.0 {
        let layer = i32(in.layer + 0.5);
        var a = 0.0;
        if layer >= BIG_BASE {
            a = textureSampleLevel(big, blocks_sampler, in.uv, layer - BIG_BASE, 0.0).a;
        } else if layer >= 8192 {
            a = icon_level(in.uv, u32(layer - 8192)).a;
        } else {
            a = sample_block_level(in.uv, u32(layer)).a;
        }
        return ui_target(vec4<f32>(in.color.rgb, -in.color.a * a));
    }
    if in.layer < -3.5 {
        // Offscreen actor and item passes blend into transparent black.
        // Convert back to straight alpha before GUI composition.
        let p = textureSampleLevel(ui_images, blocks_sampler, in.uv, 0.0);
        return ui_target(texel(vec4<f32>(p.rgb / max(p.a, 1.0e-5), p.a)));
    }
    if in.layer < -2.5 {
        return ui_target(texel(textureSampleLevel(ui_images, blocks_sampler, in.uv, 0.0)) * in.color);
    }
    if in.layer < -1.5 {
        let coverage = textureSampleLevel(font, blocks_sampler, in.uv, 0.0).r;
        return ui_target(vec4<f32>(in.color.rgb, in.color.a * coverage));
    }
    if in.layer < 0.0 {
        return ui_target(in.color);
    }
    let layer = i32(in.layer + 0.5);
    if layer >= BIG_BASE {
        return ui_target(texel(textureSampleLevel(big, blocks_sampler, in.uv, layer - BIG_BASE, 0.0)) * in.color);
    }
    if layer >= 8192 {
        return ui_target(texel(icon_level(in.uv, u32(layer - 8192))) * in.color);
    }
    return ui_target(texel(sample_block_level(in.uv, u32(layer))) * in.color);
}
