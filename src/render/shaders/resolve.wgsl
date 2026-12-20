// The last world pass: linear HDR to the frame's 8-bit sRGB image. A colour
// the display can show leaves exactly as the world shaders made it, so
// block art, fog and the Java palette keep their values. Brighter light
// keeps its hue and turns white the farther past the display it goes.
const DESATURATION: f32 = 0.35;

fn tone(color: vec3<f32>) -> vec3<f32> {
    let peak = max(color.r, max(color.g, color.b));
    if peak <= 1.0 { return color; }
    let white = 1.0 - 1.0 / (DESATURATION * (peak - 1.0) + 1.0);
    return mix(color / peak, vec3<f32>(1.0), white);
}

@fragment
fn fs_resolve(in: Full) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy - g.screen.xy);
    return vec4<f32>(tone(textureLoad(image, pixel, 0).rgb), 1.0);
}
