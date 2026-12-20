// The colour of nearby block light. Levels stay the world's own: this only
// turns the lightmap's warm white toward the colour of the block that gives
// the light. Bound in the world, mirror and scene groups.
@group(0) @binding(9) var hue_volume: texture_3d<f32>;

// Multiplies a surface's light. `sky` and `block` are its levels, 0 to 1:
// a surface the sky lights more than the block keeps more of its own. 1
// leaves it alone. Called only with Coloured Light on (g.detail.w).
fn block_hue(rel: vec3<f32>, normal: vec3<f32>, sky: f32, block: f32) -> vec3<f32> {
    return vec3<f32>(1.0);
}
