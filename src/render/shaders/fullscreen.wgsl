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
