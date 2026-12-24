// Coloured shadows' tint map (render/sun.rs, round 2, T8): the clear faces
// of the terrain, drawn from the sun or the moon over the nearest sun map's
// square, texel for texel. The target multiplies in the light each face
// lets through and keeps in alpha the least depth, that of the clear face
// nearest the light, less TINT_MAP_EYE (post/tint.rs reads it). Only faces
// turned to the light count, so a block or a pane colours its light once.
//
// No sun.wgsl here: a device without comparison samplers builds this
// shader without it, and never draws the map.

// How much water, ice, slime, honey and the other clear blocks colour the
// light, next to glass, stained or tinted, which colours it fully.
const TINT_MAP_LIGHT: f32 = 0.4;
// render::sun's TOWARD / (TOWARD + BEHIND), the eye's depth in the map: a
// half float holds the depths near zero most finely.
const TINT_MAP_EYE: f32 = 0.7692308;

// The light that passes a texel of colour `color` and cover `alpha`: its
// hue, as much as it covers, and darker as the texel is.
fn tint_through(color: vec3<f32>, alpha: f32, strength: f32) -> vec3<f32> {
    let peak = max(color.r, max(color.g, color.b));
    let hue = color / max(peak, 1e-4);
    let cover = clamp(alpha, 0.0, 1.0) * strength;
    return mix(vec3<f32>(1.0), hue, cover) * (1.0 - 0.75 * cover * (1.0 - peak));
}

@fragment
fn fs_tint_map(in: VsOut) -> @location(0) vec4<f32> {
    let light = select(g.sun.xyz, g.moon.xyz, g.sun.y < 0.0);
    if dot(in.normal, light) <= 0.0 || in.layer == PORTAL_LAYER { discard; }
    let depth = in.clip.z - TINT_MAP_EYE;
    // Lava stops the light.
    if in.layer == 46u { return vec4<f32>(vec3<f32>(0.0), depth); }
    let glass = surface_kind(in.layer) % 16u == CERAMIC && in.layer != 5u;
    // Glass keeps its art, the frame and the streaks, at the art's own
    // 16 texels a block. The rest colour the light evenly: their mean.
    var texel = sample_block(in.uv, in.layer);
    if !glass { texel = sample_block_grad(in.uv, in.layer, vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0)); }
    let color = apply_tint(texel.rgb, in.tint);
    return vec4<f32>(tint_through(color, texel.a, select(TINT_MAP_LIGHT, 1.0, glass)), depth);
}
