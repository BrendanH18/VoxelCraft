// The finished opaque world, for passes that draw over it. Bind
// `view::Bindings::scene`. In every other pass these are 1 x 1 stand-ins,
// so test `has_scene()` before using a sample.
@group(0) @binding(7) var scene_image: texture_2d<f32>;
@group(0) @binding(8) var scene_depth: texture_depth_2d;

const EFFECTS: bool = true;

fn has_scene() -> bool {
    return textureDimensions(scene_depth).x > 1u;
}

// Reversed infinite depth at a pixel of this view, 0 for the sky.
fn depth_at(pixel: vec2<i32>) -> f32 {
    let size = vec2<i32>(textureDimensions(scene_depth));
    return textureLoad(scene_depth, clamp(pixel, vec2<i32>(0), size - 1), 0);
}

// The camera-relative position of a pixel at that depth. Hold on to the
// clip-space w to divide once. `uv` runs from 0 to 1 across the view.
fn position_at(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let ndc = vec2<f32>(2.0 * uv.x - 1.0, 1.0 - 2.0 * uv.y);
    let p = g.inv_view_proj * vec4<f32>(ndc, max(depth, 1e-7), 1.0);
    return p.xyz / p.w;
}

// Where the lines through all pixels meet, from the same place as
// `position_at`. View Bobbing moves it up to a tenth of a block away.
fn eye_at() -> vec3<f32> {
    let p = g.inv_view_proj[2];
    return p.xyz / p.w;
}

// Opaque world colour in linear light, possibly above 1.
fn scene_color(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(scene_image, mirror_read, uv, 0.0).rgb;
}
