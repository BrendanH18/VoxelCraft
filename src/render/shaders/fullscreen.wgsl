// One triangle over the whole target, for the post passes. Group 0 is the
// scene group (globals, sun maps, scene copies). Group 1 holds the two
// images a pass was given.
@group(1) @binding(0) var image: texture_2d<f32>;
@group(1) @binding(1) var second: texture_2d<f32>;

struct Full {
    @builtin(position) position: vec4<f32>,
    // 0 to 1 across the target, y down.
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> Full {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return Full(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}

// The part of a pixel's light that glows. It starts softly at KNEE_START and
// counts in full from 2 * KNEE above it; a white block in full sun stays
// under it. No pixel gives more than LIMIT, so one hot texel can't flash.
const KNEE_START: f32 = 1.06;
const KNEE: f32 = 0.2;
const LIMIT: f32 = 5.0;
fn glowing(color: vec3<f32>) -> vec3<f32> {
    let c = clamp(color, vec3<f32>(0.0), vec3<f32>(LIMIT));
    let peak = max(c.r, max(c.g, c.b));
    let soft = clamp(peak - KNEE_START, 0.0, 2.0 * KNEE);
    let over = max(soft * soft / (4.0 * KNEE), peak - KNEE_START - KNEE);
    return c * (over / max(peak, 1e-4));
}
