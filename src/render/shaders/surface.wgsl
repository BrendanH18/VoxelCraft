// Enhanced materials and wind for terrain. Classic and the passes without
// the effects keep every value they are given.

// Moves a vertex of a plant or leaf. `world` is the block's world cell,
// `height` how far above the cell's floor the vertex is. Called with Waving
// Plants on, for the world and mirror passes. Faces that meet must move
// alike: use only the position, the cell and the layer.
fn sway(rel: vec3<f32>, world: vec3<i32>, layer: u32, height: f32) -> vec3<f32> {
    return vec3<f32>(0.0);
}

struct Surface {
    // Bent by the texture's relief, or the face's own normal.
    normal: vec3<f32>,
    albedo: vec3<f32>,
    // Added after lighting and before fog: highlights and glow.
    added: vec3<f32>,
};

// The material at a fragment of an opaque or cutout face. `dx` and `dy` are
// the texture coordinates' derivatives. `albedo` has its biome colour and
// cracks. Called only with Surface Detail on (g.detail.y).
fn surface_detail(in: VsOut, albedo: vec3<f32>, uv: vec2<f32>, layer: u32, dx: vec2<f32>, dy: vec2<f32>) -> Surface {
    return Surface(in.normal, albedo, vec3<f32>(0.0));
}
