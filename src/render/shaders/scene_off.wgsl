// scene.wgsl on a device without room for the effects' images.
const EFFECTS: bool = false;
fn has_scene() -> bool { return false; }
fn depth_at(pixel: vec2<i32>) -> f32 { return 0.0; }
fn position_at(uv: vec2<f32>, depth: f32) -> vec3<f32> { return vec3<f32>(0.0); }
fn eye_at() -> vec3<f32> { return vec3<f32>(0.0); }
fn scene_color(uv: vec2<f32>) -> vec3<f32> { return vec3<f32>(0.0); }
