// Depth of field (round 2, T5), the stage in post/focus.rs. Three passes,
// before the hands:
//
// - fs_focus (1 x 1): how far the crosshair looks, from five depths at the
//   middle of the view, as diopters (1 / blocks, 0 for the sky). It eases
//   there over a fifth of a second.
// - fs_gather (half size): each pixel gathers a fixed set of reads from the
//   view, in a disc on Medium and a hexagon on High, where bright reads
//   count more, as a lens's bokeh. A read counts where its own blur reaches
//   this pixel. One farther than this pixel counts with at most twice this
//   pixel's blur, so a sharp thing in front never smears over what is
//   behind it, while a blurred thing in front still spreads over what is in
//   focus (Gustafsson's gather, 2018). Alpha says how far that spread came.
// - fs_merge: over the view, as much blur as the pixel's own distance asks
//   for, or as reaches it from in front.
//
// Blur is measured in pixels of a 1080-line view and scales with the view.
// Focus runs after temporal smoothing has brought the image to the view's
// full size, so its pixels are full-size ones (`lines` is the full height),
// while depth is read at the drawn size (`g.screen.zw`).

// For each level: blur per diopter away from the focus, the most blur, and
// how many diopters either side of the focus stay sharp. Medium keeps
// ordinary play sharp from about half to twice the distance looked at, past
// a few blocks.
fn aperture() -> vec3<f32> {
    if g.camera.z > 1.5 {
        return vec3<f32>(24.0, 11.0, 0.03);
    }
    return vec3<f32>(16.0, 6.5, 0.04);
}

// Reads a pixel gathers: Medium, High.
const READS_MEDIUM: u32 = 24u;
const READS_HIGH: u32 = 56u;
const GOLDEN_ANGLE: f32 = 2.39996323;

// Diopters at a place in the view, from the opaque depth.
fn diopters_at(uv: vec2<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(scene_depth));
    let depth = depth_at(vec2<i32>(uv * size));
    if depth <= 0.0 {
        return 0.0;
    }
    return 1.0 / max(distance(position_at(uv, depth), eye_at()), 0.05);
}

// Blur in pixels of a view `lines` high for something at `diopters` with the
// focus at `focus`: positive behind the focus, negative in front.
fn blur_of(diopters: f32, focus: f32, lines: f32) -> f32 {
    let a = aperture();
    let off = focus - diopters;
    let past = sign(off) * max(abs(off) - a.z, 0.0);
    return clamp(past * a.x, -a.y, a.y) * lines / 1080.0;
}

@fragment
fn fs_focus(in: Full) -> @location(0) vec4<f32> {
    let step = vec2<f32>(0.012 / aspect(), 0.012);
    var sum = 2.0 * diopters_at(vec2<f32>(0.5));
    sum += diopters_at(vec2<f32>(0.5) + vec2<f32>(step.x, 0.0));
    sum += diopters_at(vec2<f32>(0.5) - vec2<f32>(step.x, 0.0));
    sum += diopters_at(vec2<f32>(0.5) + vec2<f32>(0.0, step.y));
    sum += diopters_at(vec2<f32>(0.5) - vec2<f32>(0.0, step.y));
    let last = textureLoad(image, vec2<i32>(0, 0), 0);
    return state(mix(last.x, sum / 6.0, ease(seconds_since(last.yzw), 0.2)));
}

// The focus fs_focus left in `second`.
fn focus_now() -> f32 {
    return textureLoad(second, vec2<i32>(0, 0), 0).x;
}

// A disc's edge stretched to a hexagon, flat sides up and down.
fn hexagon(angle: f32) -> f32 {
    let sector = angle - 1.0471976 * floor(angle / 1.0471976) - 0.5235988;
    return 0.8660254 / cos(sector);
}

@fragment
fn fs_gather(in: Full) -> @location(0) vec4<f32> {
    let focus = focus_now();
    let high = g.camera.z > 1.5;
    let reads = select(READS_MEDIUM, READS_HIGH, high);
    // In half-size pixels, which are two of the view's. `image` is the
    // full-size view.
    let full = vec2<f32>(textureDimensions(image));
    let most = aperture().y * full.y / 1080.0 * 0.5;
    let texel = 2.0 / full;
    let here = diopters_at(in.uv);
    let size = abs(blur_of(here, focus, full.y)) * 0.5;
    var color = textureSampleLevel(image, mirror_read, in.uv, 0.0).rgb;
    var total = 1.0;
    var spread = 0.0;
    for (var i = 0u; i < reads; i++) {
        let r = most * sqrt((f32(i) + 0.5) / f32(reads));
        let angle = f32(i) * GOLDEN_ANGLE;
        var o = vec2<f32>(cos(angle), sin(angle)) * r;
        if high {
            o *= hexagon(angle - 6.2831853 * floor(angle / 6.2831853));
        }
        let at = in.uv + o * texel;
        let there = diopters_at(at);
        var reach = abs(blur_of(there, focus, full.y)) * 0.5;
        if there < here {
            reach = min(reach, 2.0 * size);
        }
        let counts = smoothstep(r - 0.5, r + 0.5, reach);
        let c = textureSampleLevel(image, mirror_read, at, 0.0).rgb;
        var w = 1.0;
        if high {
            w = 1.0 + min(3.0 * max(luma(c) - 0.9, 0.0), 6.0);
        }
        color += w * mix(color / total, c, counts);
        total += w;
        if there > here + 0.005 {
            spread = max(spread, counts * r);
        }
    }
    return vec4<f32>(color / total, spread);
}

@fragment
fn fs_merge(in: Full) -> @location(0) vec4<f32> {
    let blur = textureSampleLevel(image, mirror_read, in.uv, 0.0);
    // `image` is the half-size gather here.
    let lines = 2.0 * f32(textureDimensions(image).y);
    let own = abs(blur_of(diopters_at(in.uv), focus_now(), lines));
    // Spread is in half-size pixels.
    let amount = max(smoothstep(0.4, 1.4, own), smoothstep(0.3, 0.8, blur.a));
    return vec4<f32>(blur.rgb, amount);
}
