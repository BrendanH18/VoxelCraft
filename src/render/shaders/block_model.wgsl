// Free-standing blocks and items (see src/render/block_model.rs).
// The view supplies the block and model lighting for inline types.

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
fn block_grad(uv: vec2<f32>, layer_in: u32, dx: vec2<f32>, dy: vec2<f32>) -> vec4<f32> {
    let layer = saw_frame(layer_in);
    if !BLOCK_PAGING { return textureSampleGrad(blocks, blocks_sampler, uv, layer, dx, dy); }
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

// Item icons, addressed as layers from 8192 on (see `tex::ITEM_BASE`; v1.0
// second gap round R6 moved it from 4096 for block layers 4096 and up).
@group(1) @binding(2) var items: texture_2d_array<f32>;
// v1.1 Track 7: the 32 × 32 page (the signs' textures), addressed as
// layers from 16384 on (see `tex::BIG_BASE`).
@group(1) @binding(10) var big: texture_2d_array<f32>;
const BIG_BASE: u32 = 16384u;
// BlockVertex::layer carries the texture in its low half. FaceLight
// uses the next three bits (0 item, 1..6 baked direction, 7 model).
const TEXTURE_MASK: u32 = 0xffffu;
const DIFFUSE: u32 = 7u;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) layer: u32,
    // x: sky light, y: face shade, z: torch light
    @location(2) light: vec3<f32>,
    @location(3) dist: vec3<f32>,
    @location(4) rel: vec3<f32>,
    @location(5) tint: vec3<f32>,
    @location(6) @interpolate(flat) hand: u32,
    // v1.14 Track 19: 1 for none, 0 for the red of something hurt, else
    // the share of the block's own colour kept under white.
    @location(7) @interpolate(flat) overlay: f32,
};

// v1.14 Track 19: `OverlayTexture` over a block an entity shows, as
// entity.wgsl mixes it: in sRGB over the face-shaded texel, before the
// light map. `shade` is the face's, which the light brings again.
fn overlaid(c: vec3<f32>, shade: f32, overlay: f32) -> vec3<f32> {
    if overlay > 0.999 { return c; }
    let white = overlay > 0.001;
    let over = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(1.0), white);
    let keep = select(178.0 / 255.0, overlay, white);
    return from_srgb(mix(over, to_srgb(c * shade), keep)) / max(shade, 1e-3);
}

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
    out.hand = 0u;
    out.overlay = tint.a;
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
    var out = transform(pos, uv, layer, light, tint);
    if g.ambient.w > 0.5 && g.shadows.w != PASS_PORTRAIT {
        let face = (layer >> 16u) & 7u;
        if face == DIFFUSE {
            out.light.y = -1.0;
        } else if face > 0u {
            out.light.y = inline_face_shades()[face - 1u];
        }
    }
    return out;
}

// The hand viewport reserves the upper half of reversed depth. Keep
// relative depth within the model and pin only geometry crossing the
// near plane during a swing.
@vertex
fn vs_hand(
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) layer: u32,
    @location(3) light: vec3<f32>,
    @location(4) tint: vec4<f32>,
) -> VsOut {
    var out = transform(pos, uv, layer, light, tint);
    // Temporal smoothing's jitter is for the world: the hands hold still.
    out.clip = vec4<f32>(out.clip.xy - g.extra[EXTRA_TEMPORAL].xy * out.clip.w, out.clip.zw);
    out.clip.z = min(out.clip.z, out.clip.w);
    out.dist = vec3<f32>(0.0);
    out.hand = 1u;
    return out;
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
    // The sun share of the colour (`sun_share` in sun.wgsl), 0 for hands.
    sun: f32,
}

fn model_texel(in: VsOut) -> vec4<f32> {
    let layer = in.layer & TEXTURE_MASK;
    // The hands are drawn at the view's full size.
    let dx = dpdx(in.uv) * select(texel_scale(), 1.0, in.hand != 0u);
    let dy = dpdy(in.uv) * select(texel_scale(), 1.0, in.hand != 0u);
    if layer >= BIG_BASE {
        return textureSampleGrad(big, blocks_sampler, in.uv, layer - BIG_BASE, dx, dy);
    }
    if layer >= 8192u { return icon_grad(in.uv, layer - 8192u, dx, dy); }
    return block_grad(in.uv, layer, dx, dy);
}

@fragment
fn fs_shadow(in: VsOut) {
    if model_texel(in).a < 0.5 { discard; }
}

// The mask copy carries the owning entity's team RGB in light.
@fragment
fn fs_mask(in: VsOut) -> @location(0) vec4<f32> {
    if model_texel(in).a < 0.5 { discard; }
    return vec4<f32>(in.light, 1.0);
}

fn shade_fragment(in: VsOut) -> Shaded {
    let area_normal = cross(dpdx(in.rel), dpdy(in.rel));
    let length_sq = dot(area_normal, area_normal);
    var face_normal = vec3<f32>(0.0, 1.0, 0.0);
    if length_sq > 1e-20 {
        face_normal = area_normal * inverseSqrt(length_sq);
    }
    let normal = select(face_normal, -face_normal, dot(face_normal, -in.rel) < 0.0);
    let tex = model_texel(in);
    let shade = visible_shade(in.light.y, normal);
    let base = overlaid(tex.rgb * in.tint, shade, in.overlay);
    // v1.0 R15b: the lightmap at the model's light (block.vsh's
    // `sample_lightmap`), converted once for the sRGB target, times the
    // face shade and the sun-facing tint.
    let sky_level = in.light.x * 15.0;
    let block_level = in.light.z * 15.0;
    let sun = sunlight(select(in.rel, vec3<f32>(0.0), in.hand != 0u),
                       select(normal, g.sun.xyz, in.hand != 0u), in.light.x, in.light.z);
    let lit = from_srgb(sample_lightmap(block_level, sky_level)) * shade * sun_tint(block_level, sky_level, normal)
        * sun;
    var c = base * select(lit, vec3<f32>(shade), g.shadows.w == PASS_PORTRAIT);
    var hue = vec3<f32>(1.0);
    if g.detail.w > 0.5 && g.shadows.w != PASS_PORTRAIT {
        hue = block_hue(select(in.rel, vec3<f32>(0.0), in.hand != 0u), normal, in.light.x, in.light.z);
        c *= hue;
    }
    let sunny = select(c, vec3<f32>(0.0), in.hand != 0u);
    if g.switches.x > 0.5 && g.shadows.w != PASS_PORTRAIT {
        c += base
            * dynamic_light(select(in.rel, vec3<f32>(0.0), in.hand != 0u), normal, in.light.x, in.light.z);
    }
    if g.detail.y > 0.5 && g.shadows.w != PASS_PORTRAIT && in.hand == 0u {
        // Surface Detail: rain and highlights by the block's family (a
        // sign's wood, an item's none).
        let layer = in.layer & TEXTURE_MASK;
        var family = MATTE;
        if layer >= BIG_BASE {
            family = WOODEN;
        } else if layer < 8192u {
            family = surface_kind(layer) & 15u;
        }
        // `sun` and `hue` were found at the model itself, as `hand` is 0.
        c = actor_surface(c, base, normal, in.rel, in.light.xz, sun.r, family_gloss(family),
                          FAMILY_BODY[family].y, hue);
    }
    if g.stages.y > 0.5 {
        c += emission(in.layer & TEXTURE_MASK, base, in.light.z);
    }
    if (in.layer & GLINT_FLAG) != 0u {
        c = c + glint(in.uv);
    }
    var out: Shaded;
    out.color = object_fog(c, in.dist, in.rel);
    out.alpha = tex.a;
    out.sun = sun_share(sunny, c);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let s = shade_fragment(in);
    if s.alpha < 0.5 {
        discard;
    }
    return vec4<f32>(s.color, material_alpha(0.0, 1.0, s.sun));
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
