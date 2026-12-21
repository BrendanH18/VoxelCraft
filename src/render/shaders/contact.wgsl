// Contact shadows (round 2, T8), the stage in post/contact.rs.
//
// A short march toward the sun or the moon through the opaque depth, from
// every pixel that still has direct light: its sun share, which the world
// shaders wrote into the opaque copy's alpha (`material_sun`) after the sun
// maps' own shadow. Where the march passes just behind something, the
// pixel loses that light, the way a sun map would take it. The maps are
// cached and coarse, so this adds what they miss: grass, flowers, the foot
// of a post or a wall, mobs' feet, and plants that wave in the wind.
//
// The march starts from the middle of the receiver's texel and its steps
// are staggered by a hash of that texel, so a shadow keeps to the art's
// 16-texel grid and stays where it is as the camera moves.
//
// Coloured shadows (tint.wgsl) run first. Where they coloured a pixel's
// direct light, this takes away what is left of it, so a pixel both under
// stained glass and in a contact shadow loses its direct light once.

// Steps a pixel takes, and blocks from the surface to the first and last:
// evenly, about a texel apart, so a blade of grass a texel wide is met by
// a step wherever the camera is, rather than by chance.
const CONTACT_STEPS: i32 = 14;
const CONTACT_START: f32 = 0.04;
const CONTACT_REACH: f32 = 0.6;
// How deep a thing is taken to be behind its front, in blocks: about a
// fence post. Thinner things count anyway; deeper ones end there.
const CONTACT_THICK: f32 = 0.4;
// Steps that must pass behind something for the whole shadow. A thin
// plant's edge can fall either side of a step as the camera moves a
// fraction of a pixel; it then changes the shadow by this part, not all.
const CONTACT_HITS: f32 = 4.0;
// Blocks from the eye where the shadows fade out.
const CONTACT_FADE: vec2<f32> = vec2<f32>(22.0, 36.0);

fn contact_near() -> f32 {
    return g.view_proj[3].z;
}

fn contact_ndc(pixel: vec2<f32>, size: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(2.0, -2.0) * (pixel + 0.5) / size + vec2<f32>(-1.0, 1.0);
}

// The camera-relative position at a point of the view and its depth.
fn contact_place(ndc: vec2<f32>, depth: f32) -> vec3<f32> {
    let near = contact_near();
    let z = near / depth;
    return (g.inv_view_proj * vec4<f32>(ndc * z, near, z)).xyz;
}

// The neighbour across `step` on the pixel's own surface: of the two, the
// one nearer its depth, so an edge doesn't bend the normal.
fn contact_side(pixel: vec2<i32>, step: vec2<i32>, depth: f32, size: vec2<f32>) -> vec3<f32> {
    let a = depth_at(pixel - step);
    let b = depth_at(pixel + step);
    let ahead = abs(b - depth) <= abs(a - depth);
    let at = select(pixel - step, pixel + step, ahead);
    let other = select(a, b, ahead);
    let gap = contact_place(contact_ndc(vec2<f32>(at), size), max(other, 1e-7))
        - contact_place(contact_ndc(vec2<f32>(pixel), size), depth);
    return select(-gap, gap, ahead);
}

fn contact_hash(cell: vec3<f32>) -> f32 {
    let p = fract(cell * vec3<f32>(0.1031, 0.1030, 0.0973));
    let q = p + dot(p, p.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

// What is left of a pixel's light: 1 where nothing is near, less the sun's
// share where something stands between it and the light.
@fragment
fn fs_contact(in: Full) -> @location(0) vec4<f32> {
    let none = vec4<f32>(1.0);
    let pixel = vec2<i32>(in.position.xy);
    let depth = depth_at(pixel);
    if depth <= 0.0 { return none; }
    let share = material_sun(textureLoad(scene_image, pixel, 0).a);
    if share <= 0.0 { return none; }
    let size = vec2<f32>(textureDimensions(scene_depth));
    let rel = contact_place(contact_ndc(vec2<f32>(pixel), size), depth);
    let fade = 1.0 - smoothstep(CONTACT_FADE.x, CONTACT_FADE.y, length(rel));
    if fade <= 0.0 { return none; }

    // The surface's normal toward the eye, the side the march leaves from.
    var normal = normalize(cross(contact_side(pixel, vec2<i32>(1, 0), depth, size),
                                 contact_side(pixel, vec2<i32>(0, 1), depth, size)));
    if dot(normal, rel) > 0.0 { normal = -normal; }
    let light = sun_caster();

    // On a face of the block grid, start from the middle of the texel.
    let world = rel + g.hue.xyz;
    let axis = abs(normal);
    var start = rel;
    var texel = floor(world * 16.0);
    if max(axis.x, max(axis.y, axis.z)) > 0.95 {
        let snapped = (texel + 0.5) / 16.0 - g.hue.xyz;
        let keep = select(vec3<f32>(0.0), vec3<f32>(1.0), axis > vec3<f32>(0.95));
        start = mix(snapped, rel, keep);
        texel = mix(texel, vec3<f32>(0.0), keep);
    }
    start += normal * (0.01 + 0.0015 * length(rel));
    let jitter = contact_hash(texel + 0.5);

    let near = contact_near();
    let origin = g.view_proj * vec4<f32>(start, 1.0);
    let along = g.view_proj * vec4<f32>(light, 0.0);
    var lost = 0.0;
    for (var i = 0; i < CONTACT_STEPS; i++) {
        let f = (f32(i) + jitter) / f32(CONTACT_STEPS);
        let t = CONTACT_START + (CONTACT_REACH - CONTACT_START) * f;
        let clip = origin + along * t;
        if clip.w <= near { break; }
        let ndc = clip.xy / clip.w;
        if any(abs(ndc) >= vec2<f32>(1.0)) { break; }
        let at = vec2<i32>(floor((vec2<f32>(ndc.x, -ndc.y) * 0.5 + 0.5) * size));
        let other = depth_at(at);
        if other <= 0.0 { continue; }
        // Both along the view's axis: the ray's point and the surface
        // the view sees there.
        let behind = clip.w - near / other;
        let slack = 0.02 + 0.004 * clip.w;
        if behind > slack && behind < CONTACT_THICK + slack {
            // A long way to what casts it, the shadow thins out.
            lost += (1.0 - smoothstep(0.55 * CONTACT_REACH, CONTACT_REACH, t)) / CONTACT_HITS;
            if lost >= 1.0 { break; }
        }
    }
    lost = min(lost, 1.0);
    if lost <= 0.0 { return none; }
    var direct = tint_direct(share);
    if g.switches.w > 0.0 {
        // Coloured shadows ran first and coloured the direct light: take
        // away what is left of it, its share of the pixel's light now.
        let through = direct * tint_kept(rel);
        direct = through / max(vec3<f32>(1.0) - direct + through, vec3<f32>(1e-4));
    }
    return vec4<f32>(vec3<f32>(1.0) - direct * (lost * fade), 1.0);
}
