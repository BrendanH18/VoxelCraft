// Only used for an indirect frame. Load at the exact pixel centre, with
// no filtering across the boundary between split-screen views.
@group(0) @binding(0) var frame: texture_2d<f32>;

@vertex
fn fullscreen(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corners = array(vec2(-1., -1.), vec2(3., -1.), vec2(-1., 3.));
    return vec4(corners[index], 0., 1.);
}

@fragment
fn linear(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4(textureLoad(frame, vec2<i32>(pixel.xy), 0).rgb, 1.);
}

// On plain Unorm surfaces the attachment does not encode sRGB for us.
@fragment
fn encoded(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    let rgb = textureLoad(frame, vec2<i32>(pixel.xy), 0).rgb;
    return vec4(select(1.055 * pow(rgb, vec3(1. / 2.4)) - 0.055,
                       12.92 * rgb, rgb <= vec3(0.0031308)), 1.);
}
