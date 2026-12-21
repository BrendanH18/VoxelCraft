// Java 26.3's fog.glsl: spherical and cylindrical distance, and the larger
// of the environmental and render-distance fogs, blended in sRGB as Java
// blends it (exact sRGB, matching the fog colour's conversion).
fn fog_distances(rel: vec3<f32>) -> vec3<f32> {
    let horizontal = length(rel.xz);
    return vec3<f32>(length(rel), max(horizontal, abs(rel.y)), horizontal);
}
fn linear_fog(d: f32, start: f32, end: f32) -> f32 {
    if d <= start { return 0.0; }
    if d >= end { return 1.0; }
    return (d - start) / (end - start);
}
fn distance_fog(d: vec3<f32>) -> f32 {
    let edge = linear_fog(d.y, g.fog.z, g.fog.w);
    if g.sky_light.w <= 0.0 { return edge; }
    // At altitude the last tenth of the disc can look like a line
    // across a lake. Haze the outer third without moving the visibility
    // limit. Use horizontal distance so the ground below stays clear.
    let haze = smoothstep(0.62 * g.fog.w, g.fog.w, d.z);
    return mix(edge, max(edge, haze), g.sky_light.w);
}

fn fog_value(d: vec3<f32>) -> f32 {
    return max(linear_fog(d.x, g.fog.x, g.fog.y), distance_fog(d));
}

fn flat_fog(color: vec3<f32>, d: vec3<f32>) -> vec3<f32> {
    let f = fog_value(d);
    if f <= 0.0 { return color; }
    if f >= 1.0 { return g.fog_color.rgb; }
    return from_srgb(mix(to_srgb(color), g.fog_srgb.rgb, f));
}

// v1.0 Track 2: the fog colour's encode is a per-frame constant (g.fog_srgb),
// and a fully fogged fragment is the fog colour itself.
// v1.9 Track 8: Java 26.4's terrain.fsh. With Improved Fog (g.fog_srgb.w),
// the render-distance fog and the last tenth of the environmental fog take
// the fragment toward the sky behind it (`sky_background` in the view
// direction, what Java samples from the sky target at the pixel) rather
// than the flat fog colour. `rel` is the camera-relative position.
const ENVIRONMENTAL_BACKGROUND_BLEND_START: f32 = 0.9;
fn apply_fog(color: vec3<f32>, d: vec3<f32>, rel: vec3<f32>) -> vec3<f32> {
    if g.stages.w >= 1.0 { return detailed_fog(color, d, rel); }
    if g.stages.w > 0.0 { return mix(java_fog(color, d, rel), detailed_fog(color, d, rel), g.stages.w); }
    return java_fog(color, d, rel);
}

fn java_fog(color: vec3<f32>, d: vec3<f32>, rel: vec3<f32>) -> vec3<f32> {
    if g.fog_srgb.w > 0.5 {
        let environmental = linear_fog(d.x, g.fog.x, g.fog.y);
        let render_distance = distance_fog(d);
        let background_fog =
            max(smoothstep(ENVIRONMENTAL_BACKGROUND_BLEND_START, 1.0, environmental), render_distance);
        if background_fog > 0.0 {
            let fog = max(environmental, render_distance);
            let background = to_srgb(sky_background(normalize(rel)));
            let target_color = mix(g.fog_srgb.rgb, background, background_fog);
            return from_srgb(mix(to_srgb(color), target_color, fog));
        }
    }
    return flat_fog(color, d);
}

// Match the terrain background through the extra high-altitude
// transition. Retain the flat object fog in ordinary reference views.
fn object_fog(color: vec3<f32>, d: vec3<f32>, rel: vec3<f32>) -> vec3<f32> {
    if g.sky_light.w > 0.0 || g.stages.w > 0.0 { return apply_fog(color, d, rel); }
    return flat_fog(color, d);
}

// Detailed Sky's air (sky_common.wgsl). Java's two fogs still decide where
// things vanish. Between, the Overworld gains a thin haze that takes the
// sky's colour on that side, and mist over low ground at dawn.
fn detailed_fog(color: vec3<f32>, d: vec3<f32>, rel: vec3<f32>) -> vec3<f32> {
    let environmental = linear_fog(d.x, g.fog.x, g.fog.y);
    let edge = distance_fog(d);
    var fog = max(environmental, edge);
    if g.environment.x < 0.5 {
        let reach = d.x / 400.0;
        // Volumetric fog (mist.wgsl) holds the dawn mist near the eye.
        let held = select(0.0, min(d.x, min(select(48.0, 96.0, g.levels.z > 1.5), min(g.fog.y, g.fog.w))),
            g.levels.z > 0.0 && g.shadows.w == 0.0);
        let mist = dawn_mist(d.x, rel.y) - g.extra[EXTRA_LIGHT].w * dawn_mist(held, rel.y * held / max(d.x, 1e-3));
        fog = 1.0 - (1.0 - fog) * exp(-reach * sqrt(reach) - mist);
    }
    if fog <= 0.0 { return color; }
    // With Improved Fog off the edge fades to the horizon, not the sky.
    let improved = g.fog_srgb.w > 0.5;
    var toward = select(vec3<f32>(rel.x, min(rel.y, 0.0), rel.z), rel, improved);
    // Straight up, every side of the horizon is as near.
    if all(toward == vec3<f32>(0.0)) { toward.x = 1.0; }
    var target_color = air_color(toward);
    let background_fog =
        select(0.0, max(smoothstep(ENVIRONMENTAL_BACKGROUND_BLEND_START, 1.0, environmental), edge), improved);
    if background_fog > 0.0 {
        target_color = mix(target_color, detailed_sky(normalize(rel)), background_fog);
    }
    return root_mix(max(color, vec3<f32>(0.0)), target_color, fog);
}

// Optical depth of a mist that thins upward by half every six blocks, from
// the eye to a point `rise` blocks higher and `far` blocks away.
fn dawn_mist(far: f32, rise: f32) -> f32 {
    let thick = g.end_flash.y;
    if thick <= 0.0 { return 0.0; }
    let from_eye = clamp(g.end_flash.x, -4.0, 320.0) * 0.1155;
    let to_point = clamp(g.end_flash.x + rise, -4.0, 320.0) * 0.1155;
    let climb = to_point - from_eye;
    let ends = exp(-vec2<f32>(from_eye, to_point));
    let mean = select((ends.x - ends.y) / climb, ends.x, abs(climb) < 0.01);
    return thick * 0.0075 * far * mean;
}
