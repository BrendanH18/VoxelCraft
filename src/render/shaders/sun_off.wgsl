// sun.wgsl on a device without comparison samplers.
fn sun_fade(rel: vec3<f32>) -> f32 { return 0.0; }
fn sunlight(rel: vec3<f32>, normal: vec3<f32>, sky: f32, block: f32) -> vec3<f32> {
    return vec3<f32>(1.0);
}
fn sun_share(lit: vec3<f32>, all: vec3<f32>) -> f32 { return 0.0; }
