// Directional light is a visual adjustment to the sky component only.
// All lighting and emission values remain in the ordinary lightmap.
// The sun casts by day and the moon by night. See render/sun.rs.
@group(0) @binding(2) var sun_depth: texture_depth_2d;
@group(0) @binding(3) var sun_compare: sampler_comparison;
@group(0) @binding(6) var actor_depth: texture_depth_2d;

// Blocks of depth in the nearest map, and the part of any map's depth that
// lies toward the light from its receivers, less some slack.
const SUN_DEPTH: f32 = 208.0;
const SUN_TOWARD: f32 = 0.71;

// The share of a fragment's light that comes straight from the sun or the
// moon past the maps' shadow, for `material_alpha` (contact and coloured
// shadows take it away or colour it). `sunlight` sets it the first time a
// fragment asks, for the fragment's own point: surface.wgsl asks again past
// a leaf crown afterwards, and that answer is not the leaf's.
var<private> sun_direct: f32 = -1.0;

fn sun_record(share: f32) {
    if sun_direct < 0.0 { sun_direct = share; }
}

// The colour of the light the sun share is of, over its luma: the sun's
// warmth against the sky's blue, as `sunlight` shades it halfway through its
// incidence. Contact and coloured shadows take it away or colour it.
const SUN_SHAPE: vec3<f32> = vec3<f32>(1.22, 0.976, 0.60);

// The part of `all`, a fragment's finished colour, that its sun share is
// of: `lit` is the same colour before light of its own (emission) was added.
fn sun_share(lit: vec3<f32>, all: vec3<f32>) -> f32 {
    let luma = vec3<f32>(0.2126, 0.7152, 0.0722);
    return max(sun_direct, 0.0) * clamp(dot(lit, luma) / max(dot(all, luma), 1e-6), 0.0, 1.0);
}

// The way to the body that casts.
fn sun_caster() -> vec3<f32> {
    return select(g.sun.xyz, -g.sun.xyz, g.sun.y < 0.0);
}

// How much the nearest map shades here. Only it has moving casters.
fn sun_fade(rel: vec3<f32>) -> f32 {
    return g.shadows.x * (1.0 - smoothstep(g.shadow_extent.y, g.shadow_extent.z, length(rel)));
}

// A point in the nearest map: place in the image and depth.
fn sun_near(rel: vec3<f32>) -> vec3<f32> {
    return (g.sun_matrix * vec4<f32>(rel, 1.0)).xyz;
}

// The same in farther map 1 or 2. It may have been drawn for a slightly
// earlier light, which is a small turn about z, the orbit's axis.
fn sun_far(rel: vec3<f32>, map: u32) -> vec3<f32> {
    let c = g.cascades[map];
    let turned = rel + c.w * vec3<f32>(rel.y, -rel.x, 0.0) - 0.5 * c.w * c.w * vec3<f32>(rel.xy, 0.0);
    return (g.sun_matrix * vec4<f32>(turned, 0.0)).xyz * g.cascades[0][map - 1u] + c.xyz;
}

// The farthest map in use, or 0.
fn sun_last() -> u32 {
    return select(select(0u, 1u, g.cascades[0].x > 0.0), 2u, g.cascades[0].y > 0.0);
}

fn sun_tap(at: vec2<f32>, z: f32) -> f32 {
    return textureSampleCompareLevel(sun_depth, sun_compare, at, z);
}

// Four bilinear taps, about two texels wide.
fn sun_box(at: vec3<f32>) -> f32 {
    let t = 0.63 * g.cascades[0].zw;
    let z = at.z - 0.00004;
    return 0.25 * (sun_tap(at.xy + vec2<f32>(-t.x, -t.y), z) + sun_tap(at.xy + vec2<f32>(-t.x, t.y), z)
        + sun_tap(at.xy + vec2<f32>(t.x, -t.y), z) + sun_tap(at.xy + vec2<f32>(t.x, t.y), z));
}

// A nearer map ends some way toward the light. The farthest has the hills
// beyond that, and only those count here: its depth is moved past the rest.
fn sun_beyond(rel: vec3<f32>, scale: f32) -> f32 {
    let last = sun_last();
    if last == 0u || sun_caster().y > 0.75 { return 1.0; }
    let at = sun_far(rel, last);
    return sun_tap(at.xy, at.z - SUN_TOWARD * g.cascades[0][last - 1u] / scale);
}

// High, nearest map: twelve taps over a disc that widens with the distance
// to what casts, so a post is sharp at its foot and a roof's edge is soft.
// The pattern is fixed to the map and so to the world.
fn sun_soft(at: vec3<f32>, normal: vec3<f32>, cosine: f32) -> f32 {
    let texel = g.cascades[0].zw;
    let width = g.shadow_extent.x;
    // Follow the receiver's own plane: depth per texel along each axis.
    let slope = (g.sun_matrix * vec4<f32>(normal, 0.0)).xy / texel
        * (width * width / (SUN_DEPTH * max(cosine, 0.18)));
    let base = at.z - 0.00004;
    let here = at.xy / texel;
    // The golden angle.
    let spin = mat2x2<f32>(-0.7373688, 0.6754903, -0.6754903, -0.7373688);
    var dir = vec2<f32>(1.0, 0.0);
    var gap = 0.0;
    var found = 0.0;
    for (var i = 0; i < 8; i += 1) {
        let o = dir * (5.0 * sqrt((f32(i) + 0.5) / 8.0));
        let z = base + dot(slope, o);
        let d = textureLoad(sun_depth, vec2<i32>(floor(here + o)), 0);
        if d < z - 0.0003 {
            gap += z - d;
            found += 1.0;
        }
        dir = spin * dir;
    }
    let radius = clamp(gap / max(found, 1.0) * SUN_DEPTH * 0.022 / width, 1.0, 5.0);
    var lit = 0.0;
    for (var i = 0; i < 12; i += 1) {
        let o = dir * (radius * sqrt((f32(i) + 0.5) / 12.0));
        lit += sun_tap(at.xy + o * texel, base + dot(slope, o));
        dir = spin * dir;
    }
    return lit / 12.0;
}

// How lit the farther maps have a point, with the bias for a texel of 1.
fn sun_distant(rel: vec3<f32>, bias: vec3<f32>, distance: f32) -> f32 {
    let last = sun_last();
    if last == 0u { return 1.0; }
    let scale = g.cascades[0];
    let end = g.cascades[3].y;
    let inner = select(0.0, 1.0 - smoothstep(0.8 * end, end, distance), last == 2u);
    var lit = 1.0;
    if inner < 1.0 {
        lit = sun_box(sun_far(rel + bias / scale[last - 1u], last));
    }
    if inner > 0.0 {
        let middle = min(sun_box(sun_far(rel + bias / scale.x, 1u)), sun_beyond(rel, scale.x));
        lit = mix(lit, middle, inner);
    }
    return lit;
}

fn sunlight(rel: vec3<f32>, normal: vec3<f32>, sky: f32, block: f32) -> vec3<f32> {
    let one = vec3<f32>(1.0);
    if g.shadows.x <= 0.0 {
        sun_record(0.0);
        return one;
    }
    let distance = length(rel);
    let weight = g.shadows.x * (1.0 - smoothstep(g.cascades[3].z, g.shadow_extent.w, distance))
        * smoothstep(0.48, 0.95, sky) * (1.0 - smoothstep(0.35, 1.0, block));
    if weight <= 0.001 {
        sun_record(0.0);
        return one;
    }
    let caster = sun_caster();
    let cosine = dot(normal, caster);
    let facing = select(-normal, normal, cosine >= 0.0);
    // Bias in texels, so changing resolution also tightens contact.
    let bias = (facing * 1.28 + caster * 0.35) * g.shadow_extent.x;
    let near = 1.0 - smoothstep(g.shadow_extent.y, g.shadow_extent.z, distance);
    var lit = 1.0;
    if near < 1.0 {
        lit = sun_distant(rel, bias, distance);
    }
    if near > 0.0 {
        let at = sun_near(rel + bias);
        let soft = g.cascades[0].y > 0.0;
        var close = 1.0;
        if soft { close = sun_soft(at, facing, abs(cosine)); } else { close = sun_box(at); }
        if g.shadows.z > 0.5 {
            // Filter the current poses separately. Static terrain stays in
            // its own map, so moving an actor requires no depth copy. The
            // nearest map is the image's first tile and the actors' all of
            // theirs.
            let here = at.xy * (vec2<f32>(g.shadows.y) / g.cascades[0].zw);
            let t = g.shadows.y * select(0.63, 1.1, soft);
            let z = at.z - 0.00004;
            close = min(close, 0.5 * (
                textureSampleCompareLevel(actor_depth, sun_compare, here + vec2<f32>(-0.55 * t, t), z) +
                textureSampleCompareLevel(actor_depth, sun_compare, here + vec2<f32>(0.55 * t, -t), z)));
        }
        close = min(close, sun_beyond(rel, 1.0));
        lit = mix(lit, close, near);
    }
    // The lightmap and sun_tint already provide directional lighting.
    // Only occlusion fades with range. A fully lit pixel has gain 1
    // everywhere, including at the edge of the shadow map.
    let incidence = smoothstep(0.0, 0.42, cosine);
    let shade = mix(vec3<f32>(0.69, 0.76, 0.88), vec3<f32>(0.40, 0.51, 0.67), incidence);
    let gain = mix(one, shade, (1.0 - lit) * weight);
    // What a full shadow here would take away of what is left.
    let luma = vec3<f32>(0.2126, 0.7152, 0.0722);
    sun_record(dot((one - shade) * (lit * weight), luma) / dot(gain, luma));
    return gain;
}
