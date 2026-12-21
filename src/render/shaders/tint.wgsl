// Coloured shadows (round 2, T8), the stage in post/tint.rs, and the light
// past clear blocks that contact shadows (contact.wgsl) take account of.
//
// `image` is the view's tint map (render/sun.rs, tint_map.wgsl): over the
// nearest sun map's square, texel for texel, rgb what sunlight keeps past
// stained glass, ice, water and the other clear blocks, alpha the depth of
// the clear face nearest the light less TINT_EYE. A pixel past such a face
// keeps that much of its sun share (`material_sun`). Shade the sun maps
// already cast has no share left, so it isn't darkened twice. Past the
// nearest map's reach the light is plain.

// render::sun's TOWARD / (TOWARD + BEHIND), as in tint_map.wgsl.
const TINT_EYE: f32 = 0.7692308;
// How far past a clear face, in the map's depth, a point must lie to be in
// its light: about 0.15 blocks of the 208 the map holds.
const TINT_BIAS: f32 = 0.0007;

// What sunlight keeps at a point of the nearest map (`sun_near`): four
// texels, filtered, each counting only if the point lies past its face.
// All of it without a tint map (a 1 by 1 image).
fn tint_at(at: vec3<f32>) -> vec3<f32> {
    let size = vec2<i32>(textureDimensions(image));
    if size.x < 2 { return vec3<f32>(1.0); }
    let texel = at.xy / g.cascades[0].zw - 0.5;
    let base = floor(texel);
    let f = texel - base;
    let z = at.z - TINT_EYE - TINT_BIAS;
    var kept = vec3<f32>(0.0);
    for (var i = 0; i < 4; i++) {
        let o = vec2<i32>(i & 1, i >> 1u);
        let t = textureLoad(image, clamp(vec2<i32>(base) + o, vec2<i32>(0), size - 1), 0);
        let w = mix(1.0 - f.x, f.x, f32(o.x)) * mix(1.0 - f.y, f.y, f32(o.y));
        kept += w * select(vec3<f32>(1.0), t.rgb, z > t.a);
    }
    return kept;
}

// The light a pixel at `rel` keeps past clear blocks, plain where the
// nearest map fades out.
fn tint_kept(rel: vec3<f32>) -> vec3<f32> {
    let reach = 1.0 - smoothstep(g.shadow_extent.y, g.shadow_extent.z, length(rel));
    if reach <= 0.0 { return vec3<f32>(1.0); }
    return mix(vec3<f32>(1.0), tint_at(sun_near(rel)), reach);
}

// The share of each channel of a pixel's light that comes straight from
// the sun, from the share its alpha holds.
fn tint_direct(share: f32) -> vec3<f32> {
    return min(share * SUN_SHAPE, vec3<f32>(1.0));
}

// What is left of a pixel's light: 1 in the open, its direct light
// coloured past clear blocks.
@fragment
fn fs_tint(in: Full) -> @location(0) vec4<f32> {
    let none = vec4<f32>(1.0);
    let pixel = vec2<i32>(in.position.xy);
    let depth = depth_at(pixel);
    if depth <= 0.0 { return none; }
    let share = material_sun(textureLoad(scene_image, pixel, 0).a);
    if share <= 0.0 { return none; }
    let size = vec2<f32>(textureDimensions(scene_depth));
    let kept = tint_kept(contact_place(contact_ndc(vec2<f32>(pixel), size), depth));
    return vec4<f32>(vec3<f32>(1.0) - tint_direct(share) * (vec3<f32>(1.0) - kept), 1.0);
}
