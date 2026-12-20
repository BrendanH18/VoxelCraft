// The last world pass: linear HDR to the frame's 8-bit sRGB image. Colours
// below the shoulder leave exactly as the world shaders made them, so block
// art, fog and the Java palette keep their values. Only light brighter than
// the display rolls off toward white. After Khronos' PBR Neutral curve,
// without its toe: the world's darks are already the lightmap's.
const SHOULDER: f32 = 0.80;
const DESATURATION: f32 = 0.15;

fn tone(color: vec3<f32>) -> vec3<f32> {
    let peak = max(color.r, max(color.g, color.b));
    if peak < SHOULDER { return color; }
    let d = 1.0 - SHOULDER;
    let rolled = 1.0 - d * d / (peak + d - SHOULDER);
    let scaled = color * (rolled / peak);
    let white = 1.0 - 1.0 / (DESATURATION * (peak - rolled) + 1.0);
    return mix(scaled, vec3<f32>(rolled), white);
}

@fragment
fn fs_resolve(in: Full) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy - g.screen.xy);
    return vec4<f32>(tone(textureLoad(image, pixel, 0).rgb), 1.0);
}
