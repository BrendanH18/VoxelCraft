// Light a surface gives off beyond its lit texel, in linear HDR, so it
// blooms: glowstone, lava, lit lamps, eyes. `layer` is a block texture
// layer (NO_LAYER for a skin or paint), `block` the block light on the
// surface, 0 to 1. Called only with Bloom on (g.stages.y). Return 0 for a
// surface that only reflects light.
const NO_LAYER: u32 = 0xFFFFFFFFu;
fn emission(layer: u32, albedo: vec3<f32>, block: f32) -> vec3<f32> {
    return vec3<f32>(0.0);
}

// The same for a texel the world's light does not reach: a mob's eyes, a
// beam, a flame. Its ordinary colour is already drawn at full light.
fn own_light(albedo: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(0.0);
}
