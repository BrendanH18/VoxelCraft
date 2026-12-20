// The glow round light brighter than the display (post/bloom.rs).
//
// `fs_bright` keeps the light above the display's white at half size,
// `fs_down` halves it again and again, and `fs_up` blends each image back
// into the one twice its size. All are fixed, linear filters whose weights
// add up to 1, so the glow holds its strength and doesn't crawl as a lamp
// moves across the pixels.

// How much of each image comes from the next, wider one.
const SPREAD: f32 = 0.7;

fn source(uv: vec2<f32>) -> vec3<f32> {
    return glowing(textureSampleLevel(image, mirror_read, uv, 0.0).rgb);
}

// Four overlapping boxes round a fifth (Jimenez 2014): 13 reads. Wide enough
// that a moving point never falls between them.
@fragment
fn fs_bright(in: Full) -> @location(0) vec4<f32> {
    let t = 1.0 / vec2<f32>(textureDimensions(image));
    var sum = 0.125 * source(in.uv);
    for (var i = 0; i < 4; i++) {
        let corner = vec2<f32>(f32((i & 1) * 2 - 1), f32((i >> 1u) * 2 - 1));
        let side = select(vec2<f32>(corner.x, 0.0), vec2<f32>(0.0, corner.x), i > 1);
        sum += 0.125 * source(in.uv + corner * t);
        sum += 0.0625 * source(in.uv + 2.0 * side * t);
        sum += 0.03125 * source(in.uv + 2.0 * corner * t);
    }
    return vec4<f32>(sum, 1.0);
}

@fragment
fn fs_down(in: Full) -> @location(0) vec4<f32> {
    let t = 1.0 / vec2<f32>(textureDimensions(image));
    var sum = 0.125 * textureSampleLevel(image, mirror_read, in.uv, 0.0).rgb;
    for (var i = 0; i < 4; i++) {
        let corner = vec2<f32>(f32((i & 1) * 2 - 1), f32((i >> 1u) * 2 - 1));
        let side = select(vec2<f32>(corner.x, 0.0), vec2<f32>(0.0, corner.x), i > 1);
        sum += 0.125 * textureSampleLevel(image, mirror_read, in.uv + corner * t, 0.0).rgb;
        sum += 0.0625 * textureSampleLevel(image, mirror_read, in.uv + 2.0 * side * t, 0.0).rgb;
        sum += 0.03125 * textureSampleLevel(image, mirror_read, in.uv + 2.0 * corner * t, 0.0).rgb;
    }
    return vec4<f32>(sum, 1.0);
}

// A 3 x 3 tent. The pipeline blends by alpha, which splits the light
// between this image and the one it draws over.
@fragment
fn fs_up(in: Full) -> @location(0) vec4<f32> {
    let t = 1.0 / vec2<f32>(textureDimensions(image));
    var sum = 0.25 * textureSampleLevel(image, mirror_read, in.uv, 0.0).rgb;
    for (var i = 0; i < 4; i++) {
        let corner = vec2<f32>(f32((i & 1) * 2 - 1), f32((i >> 1u) * 2 - 1));
        let side = select(vec2<f32>(corner.x, 0.0), vec2<f32>(0.0, corner.x), i > 1);
        sum += 0.0625 * textureSampleLevel(image, mirror_read, in.uv + corner * t, 0.0).rgb;
        sum += 0.125 * textureSampleLevel(image, mirror_read, in.uv + side * t, 0.0).rgb;
    }
    return vec4<f32>(sum, SPREAD);
}
