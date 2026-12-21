// hue.wgsl on a device without room for the effects' images.
fn block_hue(rel: vec3<f32>, normal: vec3<f32>, sky: f32, block: f32) -> vec3<f32> { return vec3<f32>(1.0); }
fn actor_hue(rel: vec3<f32>, normal: vec3<f32>, sky: f32, block: f32) -> vec3<f32> { return vec3<f32>(1.0); }
fn hue_lamp_at(rel: vec3<f32>, normal: vec3<f32>) -> bool { return false; }
