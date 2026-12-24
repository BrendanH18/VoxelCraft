// v1.14 Track 9: the world as a creeper, an enderman or a spider sees it,
// for a spectator looking through one's eyes. The colours and the spider's
// eyes are where Java 26.4.1's `creeper`, `invert` and `spider` post
// effects have them; one pass does the work of each effect's last ones.
// Group 1 is the spider's alone: the same view, blurred a little and a lot.

@group(0) @binding(0) var seen: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;
@group(1) @binding(0) var soft: texture_2d<f32>;
@group(1) @binding(1) var softer: texture_2d<f32>;

// `spectator_view::Params`, which the blur shader reads as its own.
struct View {
    dir: vec2<f32>,
    radius: f32,
    // 1 where the targets hold linear light rather than sRGB values.
    linear_light: f32,
    // The view's rectangle in texels: min x, min y, max x, max y.
    rect: vec4<f32>,
};

@group(0) @binding(2) var<uniform> view: View;

const LUMA: vec3<f32> = vec3<f32>(0.3, 0.59, 0.11);

@vertex
fn vs_view(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
}

// The effects work on sRGB values.
fn encoded(c: vec3<f32>) -> vec3<f32> {
    if view.linear_light < 0.5 {
        return c;
    }
    return select(1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055, c * 12.92, c <= vec3<f32>(0.0031308));
}

fn written(c: vec3<f32>) -> vec4<f32> {
    let v = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    if view.linear_light < 0.5 {
        return vec4<f32>(v, 1.0);
    }
    return vec4<f32>(select(pow((v + 0.055) / 1.055, vec3<f32>(2.4)), v / 12.92, v <= vec3<f32>(0.04045)), 1.0);
}

fn saturated(c: vec3<f32>, by: f32) -> vec3<f32> {
    let luma = dot(c, LUMA);
    return clamp(luma + (c - luma) * by, vec3<f32>(0.0), vec3<f32>(1.0));
}

const MOSAIC: f32 = 4.0;
const LEVELS: f32 = 16.0;

// Green alone, in sixteen steps and squares of four pixels.
@fragment
fn fs_creeper(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    // The squares start in the view's lower left corner.
    let corner = view.rect.xw;
    let square = floor(abs(pos.xy - corner) / MOSAIC) * MOSAIC;
    let texel = vec2<i32>(i32(corner.x + square.x), i32(corner.y - square.y) - 1);
    let bright = dot(encoded(textureLoad(seen, texel, 0).rgb), LUMA);
    let green = saturated(vec3<f32>(0.0, bright, 0.0), 1.8);
    return written(saturated(floor(green * LEVELS) / LEVELS, 1.5));
}

@fragment
fn fs_invert(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let c = encoded(textureLoad(seen, vec2<i32>(pos.xy), 0).rgb);
    return written(mix(c, 1.0 - c, 0.8));
}

// One of the spider's eyes: a turned and shrunken copy of the view, which
// fades out between `inner` and `outer` (left, bottom, right, top).
struct Eye {
    scale: vec2<f32>,
    offset: vec2<f32>,
    turn: f32,
    outer: vec4<f32>,
    inner: vec4<f32>,
};

const EIGHTH: f32 = 0.78539816;

// The main eye, then the outer pair and the upper pair of small ones.
fn eye(i: u32) -> Eye {
    let whole = vec4<f32>(0.0, 0.0, 1.0, 1.0);
    let slit = vec4<f32>(0.21, 0.0, 0.79, 1.0);
    let small = vec4<f32>(0.31, 0.1, 0.69, 0.9);
    switch i {
        case 0u: { return Eye(vec2<f32>(1.25, 2.0), vec2<f32>(-0.125, -0.1), 0.0, whole, vec4<f32>(0.1, 0.1, 0.9, 0.9)); }
        case 1u: { return Eye(vec2<f32>(2.35, 4.2), vec2<f32>(-1.1, -1.5), -EIGHTH, slit, small); }
        case 2u: { return Eye(vec2<f32>(2.35, 4.2), vec2<f32>(0.45, -4.45), EIGHTH, slit, small); }
        case 3u: { return Eye(vec2<f32>(2.35, 2.35), vec2<f32>(-0.385, -1.29), 0.0, whole, small); }
        default: { return Eye(vec2<f32>(2.35, 2.35), vec2<f32>(-0.965, -1.29), 0.0, whole, small); }
    }
}

// Where `at` (from the view's lower left corner) is in the eye's copy.
fn in_eye(e: Eye, at: vec2<f32>) -> vec2<f32> {
    let c = cos(e.turn);
    let s = sin(e.turn);
    return vec2<f32>(at.x * c - at.y * s, at.y * c + at.x * s) * e.scale + e.offset;
}

// A colour of the view, `at` from its lower left corner.
fn sample_view(source: texture_2d<f32>, at: vec2<f32>) -> vec3<f32> {
    let span = view.rect.zw - view.rect.xy;
    let p = view.rect.xy + vec2<f32>(at.x, 1.0 - at.y) * span;
    let q = clamp(p, view.rect.xy + 0.5, view.rect.zw - 0.5);
    return encoded(textureSampleLevel(source, linear_sampler, q / vec2<f32>(textureDimensions(source)), 0.0).rgb);
}

@fragment
fn fs_spider(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let down = (pos.xy - view.rect.xy) / (view.rect.zw - view.rect.xy);
    let at = vec2<f32>(down.x, 1.0 - down.y);
    var color = sample_view(softer, at);
    for (var i = 0u; i < 5u; i++) {
        let e = eye(i);
        let p = in_eye(e, at);
        let near = clamp((p - e.outer.xy) / (e.inner.xy - e.outer.xy), vec2<f32>(0.0), vec2<f32>(1.0));
        let far = clamp((e.outer.zw - p) / (e.outer.zw - e.inner.zw), vec2<f32>(0.0), vec2<f32>(1.0));
        let shown = near.x * near.y * far.x * far.y;
        if shown <= 0.0 {
            continue;
        }
        if i == 0u {
            color = mix(color, sample_view(seen, p), shown);
        } else {
            color = mix(color, sample_view(soft, p), shown);
        }
    }
    return written(color * vec3<f32>(1.0, 0.8, 0.8));
}
