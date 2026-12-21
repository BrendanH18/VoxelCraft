// Temporal smoothing and Render Scale's upscaling (round 2, T1), the stage in
// post/temporal.rs.
//
// The world arrives in `image` at Render Scale's share of the view, and with
// temporal smoothing each frame's world passes are drawn a sub-pixel apart.
// fs_resolve blends this frame into the history (`second`, the view's full
// size) and fs_sharpen gives the result its texel edges back. Without
// temporal smoothing fs_upscale brings the frame to full size by itself.
//
// g.extra[EXTRA_TEMPORAL]: xy this frame's jitter in NDC, which every world
// pass's view_proj carries; z 1 when the history starts over; w how much
// fs_sharpen or fs_upscale sharpens.
// g.extra[EXTRA_TEMPORAL + 1]: x and y the most frames the history holds
// standing still and moving; z and w motion blur's (motion.wgsl).

// The opaque depth the history was drawn with, at the drawn size.
@group(1) @binding(2) var past_depth: texture_depth_2d;

fn peak(c: vec3<f32>) -> f32 {
    return max(c.r, max(c.g, c.b));
}

// Light the display can show blends as it is, so edges and texels mix as a
// finer picture would. Above white it is squeezed under 2, so one hot texel
// can't flicker or ring. `unsquash` undoes it.
fn squash(c: vec3<f32>) -> vec3<f32> {
    let k = clamp(c, vec3<f32>(0.0), vec3<f32>(60000.0));
    let m = peak(k);
    if m <= 1.0 { return k; }
    return k * ((2.0 - 1.0 / m) / m);
}

fn unsquash(c: vec3<f32>) -> vec3<f32> {
    let k = max(c, vec3<f32>(0.0));
    let f = peak(k);
    if f <= 1.0 { return k; }
    return k / (f * max(2.0 - f, 1.0 / 60000.0));
}

fn to_ycocg(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(dot(c, vec3<f32>(0.25, 0.5, 0.25)), dot(c, vec3<f32>(0.5, 0.0, -0.5)), dot(c, vec3<f32>(-0.25, 0.5, -0.25)));
}

fn from_ycocg(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(c.x + c.y - c.z, c.x + c.z, c.x - c.y - c.z);
}

fn drawn_color(p: vec2<i32>) -> vec3<f32> {
    return to_ycocg(squash(textureLoad(image, p, 0).rgb));
}

// Toward the box's middle until `h` is inside it (Playdead 2016).
fn clip_box(h: vec3<f32>, lo: vec3<f32>, hi: vec3<f32>) -> vec3<f32> {
    let middle = 0.5 * (hi + lo);
    let reach = max(0.5 * (hi - lo), vec3<f32>(1e-5));
    let away = h - middle;
    let units = abs(away / reach);
    let most = max(units.x, max(units.y, units.z));
    return select(h, middle + away / most, most > 1.0);
}

// Catmull-Rom weights for the four texels round a point `f` past the second.
struct Cubic {
    w0: vec2<f32>,
    w12: vec2<f32>,
    w3: vec2<f32>,
    // Where one bilinear read gives the middle two in their share.
    t0: vec2<f32>,
    t12: vec2<f32>,
    t3: vec2<f32>,
};

fn cubic(uv: vec2<f32>, size: vec2<f32>) -> Cubic {
    let p = uv * size - 0.5;
    let base = floor(p);
    let f = p - base;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    return Cubic(w0, w12, w3, (base - 0.5) / size, (base + 0.5 + w2 / w12) / size, (base + 2.5) / size);
}

fn read(t: texture_2d<f32>, uv: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(t, mirror_read, uv, 0.0);
}

// The history at `uv`, sharp enough to keep texels through many frames:
// Catmull-Rom from five bilinear reads on Medium, nine on High. Alpha is the
// frames it holds, from the middle read.
fn history_at(uv: vec2<f32>, high: bool) -> vec4<f32> {
    let k = cubic(uv, vec2<f32>(textureDimensions(second)));
    let middle = read(second, k.t12);
    var sum = middle.rgb * (k.w12.x * k.w12.y);
    var weight = k.w12.x * k.w12.y;
    var sides = array<vec4<f32>, 4>(
        vec4<f32>(k.t12.x, k.t0.y, k.w12.x * k.w0.y, 0.0),
        vec4<f32>(k.t0.x, k.t12.y, k.w0.x * k.w12.y, 0.0),
        vec4<f32>(k.t3.x, k.t12.y, k.w3.x * k.w12.y, 0.0),
        vec4<f32>(k.t12.x, k.t3.y, k.w12.x * k.w3.y, 0.0),
    );
    for (var i = 0; i < 4; i += 1) {
        sum += read(second, sides[i].xy).rgb * sides[i].z;
        weight += sides[i].z;
    }
    if high {
        var corners = array<vec4<f32>, 4>(
            vec4<f32>(k.t0.x, k.t0.y, k.w0.x * k.w0.y, 0.0),
            vec4<f32>(k.t3.x, k.t0.y, k.w3.x * k.w0.y, 0.0),
            vec4<f32>(k.t0.x, k.t3.y, k.w0.x * k.w3.y, 0.0),
            vec4<f32>(k.t3.x, k.t3.y, k.w3.x * k.w3.y, 0.0),
        );
        for (var i = 0; i < 4; i += 1) {
            sum += read(second, corners[i].xy).rgb * corners[i].z;
            weight += corners[i].z;
        }
    }
    return vec4<f32>(sum / weight, middle.a);
}

// The farthest and nearest reversed depth the history was drawn with in the
// 3 × 3 round `uv`: the range last frame's jitter and a sub-pixel move can
// explain, so slopes and silhouettes keep their history and a mob that
// walked away doesn't leave its old colour behind. The 3 × 3 matches this
// frame's: a 2 × 2 leans to one side and dropped the history along every
// edge on the other, which then showed each frame's raw sample.
fn past_range(uv: vec2<f32>) -> vec2<f32> {
    let size = vec2<i32>(textureDimensions(past_depth));
    let middle = vec2<i32>(floor(uv * vec2<f32>(size)));
    var range = vec2<f32>(1.0, 0.0);
    for (var i = 0; i < 9; i += 1) {
        let q = clamp(middle + vec2<i32>(i % 3 - 1, i / 3 - 1), vec2<i32>(0), size - 1);
        let d = textureLoad(past_depth, q, 0);
        range = vec2<f32>(min(range.x, d), max(range.y, d));
    }
    return range;
}

// Whether `expected`, a point's reversed depth last frame, was in `range`.
fn within(range: vec2<f32>, expected: vec4<f32>) -> bool {
    let d = expected.z / expected.w;
    return expected.w > 0.0 && d <= range.y * 1.03 + 1e-6 && d >= range.x * 0.97 - 1e-6;
}

@fragment
fn fs_resolve(in: Full) -> @location(0) vec4<f32> {
    let high = g.levels.w > 1.5;
    let drawn = vec2<i32>(textureDimensions(image));
    let size = vec2<f32>(drawn);
    let full = vec2<f32>(textureDimensions(second));
    let jitter = g.extra[EXTRA_TEMPORAL].xy;
    // Drawn pixel q saw the world at q + 0.5 + shift, in drawn pixels, y down.
    let shift = vec2<f32>(-0.5, 0.5) * jitter * size;
    let at = in.uv * size;
    let near = clamp(vec2<i32>(floor(at - shift)), vec2<i32>(0), drawn - 1);

    // The 3 × 3 round this frame's nearest sample bounds what the history
    // may be. Its nearest depth carries this pixel the way the nearest thing
    // moved, so an edge keeps its history (Karis 2014). Medium reads the
    // depth in a cross.
    var lo = vec3<f32>(1e9);
    var hi = vec3<f32>(-1e9);
    var depth = 0.0;
    var own = 0.0;
    for (var i = 0; i < 9; i += 1) {
        let o = vec2<i32>(i % 3 - 1, i / 3 - 1);
        let q = clamp(near + o, vec2<i32>(0), drawn - 1);
        let c = drawn_color(q);
        lo = min(lo, c);
        hi = max(hi, c);
        if high || o.x == 0 || o.y == 0 {
            let d = textureLoad(scene_depth, q, 0);
            depth = max(depth, d);
            own = select(own, d, i == 4);
        }
    }
    let current = drawn_color(near);
    // Below 100 % a drawn sample counts by how near it fell to this pixel's
    // middle, in pixels of the view.
    let scale = size / full;
    let upscaling = any(scale < vec2<f32>(0.999));
    let off = (vec2<f32>(near) + 0.5 + shift - at) / scale;
    let weight = select(1.0, exp(-2.0 * dot(off, off)), upscaling);

    // Where this pixel's point was in the last frame. The jittered inverse
    // takes the jitter back out.
    let ndc = vec2<f32>(2.0 * in.uv.x - 1.0, 1.0 - 2.0 * in.uv.y) + jitter;
    let point = g.inv_view_proj * vec4<f32>(ndc, max(depth, 1e-7), 1.0);
    let past = g.prev_view_proj * point;
    let past_uv = past.xy / max(past.w, 1e-9) * vec2<f32>(0.5, -0.5) + 0.5;
    var trust = g.extra[EXTRA_TEMPORAL].z < 0.5 && past.w > 0.0;
    trust = trust && all(past_uv > vec2<f32>(0.0)) && all(past_uv < vec2<f32>(1.0));
    // This pixel's own depth may match where the nearest round it doesn't:
    // at a silhouette last frame's samples may have missed the near side.
    let range = past_range(past_uv);
    let itself = g.prev_view_proj * (g.inv_view_proj * vec4<f32>(ndc, max(own, 1e-7), 1.0));
    trust = trust && (within(range, past) || within(range, itself));

    var total = weight;
    var color = current * weight;
    if trust {
        let history = history_at(past_uv, high);
        // Both levels clip to the 3 × 3's extremes. A clip to their spread
        // round the mean, tighter, made still edges flicker on High.
        let clipped = clip_box(to_ycocg(squash(history.rgb)), lo, hi);
        // Less history while the view moves, and where the history and this
        // frame disagree in brightness, so a change shows within frames.
        let moved = length((in.uv - past_uv) * full);
        let most = mix(g.extra[EXTRA_TEMPORAL + 1].x, g.extra[EXTRA_TEMPORAL + 1].y, clamp(0.5 * moved, 0.0, 1.0));
        let agree = 1.0 - abs(clipped.x - current.x) / max(max(clipped.x, current.x), 0.2);
        let kept = min(history.a, mix(0.5, 1.0, agree * agree) * most - weight);
        total += max(kept, 0.0);
        color += clipped * max(kept, 0.0);
    }
    let frames = total;
    if upscaling {
        // A pixel with no history and no sample near it takes this frame's
        // bilinear picture.
        let spread = to_ycocg(squash(textureSampleLevel(image, mirror_read, (at - shift) / size, 0.0).rgb));
        color += spread * 0.05;
        total += 0.05;
    }
    return vec4<f32>(unsquash(from_ycocg(color / total)), frames);
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// Steepens a soft step by the difference from its four neighbours, but never
// past them, so it can't ring or halo. It sharpens most where the cross's
// contrast is low, and leaves a strong edge, already crisp, mostly alone.
fn sharpen(c: vec3<f32>, n: vec3<f32>, s: vec3<f32>, e: vec3<f32>, w: vec3<f32>, amount: f32) -> vec3<f32> {
    let lo = min(c, min(min(n, s), min(e, w)));
    let hi = max(c, max(max(n, s), max(e, w)));
    let contrast = (luma(hi) - luma(lo)) / (luma(hi) + luma(lo) + 0.05);
    let k = amount * mix(1.0, 0.4, smoothstep(0.2, 0.8, contrast));
    return clamp(c + k * (c - 0.25 * (n + s + e + w)), lo, hi);
}

@fragment
fn fs_sharpen(in: Full) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let edge = vec2<i32>(textureDimensions(image)) - 1;
    let c = squash(textureLoad(image, pixel, 0).rgb);
    let n = squash(textureLoad(image, clamp(pixel - vec2<i32>(0, 1), vec2<i32>(0), edge), 0).rgb);
    let s = squash(textureLoad(image, clamp(pixel + vec2<i32>(0, 1), vec2<i32>(0), edge), 0).rgb);
    let e = squash(textureLoad(image, clamp(pixel + vec2<i32>(1, 0), vec2<i32>(0), edge), 0).rgb);
    let w = squash(textureLoad(image, clamp(pixel - vec2<i32>(1, 0), vec2<i32>(0), edge), 0).rgb);
    return vec4<f32>(unsquash(sharpen(c, n, s, e, w, g.extra[EXTRA_TEMPORAL].w)), 1.0);
}

// Render Scale without temporal smoothing: Catmull-Rom from this frame's 4 ×
// 4, held inside the 2 × 2 round the point so an edge doesn't ring, then
// pushed away from the bilinear picture inside that range.
@fragment
fn fs_upscale(in: Full) -> @location(0) vec4<f32> {
    let drawn = vec2<i32>(textureDimensions(image));
    let size = vec2<f32>(drawn);
    let k = cubic(in.uv, size);
    var xs = array<vec2<f32>, 3>(vec2<f32>(k.t0.x, k.w0.x), vec2<f32>(k.t12.x, k.w12.x), vec2<f32>(k.t3.x, k.w3.x));
    var ys = array<vec2<f32>, 3>(vec2<f32>(k.t0.y, k.w0.y), vec2<f32>(k.t12.y, k.w12.y), vec2<f32>(k.t3.y, k.w3.y));
    var sum = vec3<f32>(0.0);
    var weight = 0.0;
    for (var j = 0; j < 3; j += 1) {
        for (var i = 0; i < 3; i += 1) {
            let w = xs[i].y * ys[j].y;
            sum += read(image, vec2<f32>(xs[i].x, ys[j].x)).rgb * w;
            weight += w;
        }
    }
    let p = in.uv * size - 0.5;
    let base = vec2<i32>(floor(p));
    let f = p - floor(p);
    let a = squash(textureLoad(image, clamp(base, vec2<i32>(0), drawn - 1), 0).rgb);
    let b = squash(textureLoad(image, clamp(base + vec2<i32>(1, 0), vec2<i32>(0), drawn - 1), 0).rgb);
    let c = squash(textureLoad(image, clamp(base + vec2<i32>(0, 1), vec2<i32>(0), drawn - 1), 0).rgb);
    let d = squash(textureLoad(image, clamp(base + vec2<i32>(1, 1), vec2<i32>(0), drawn - 1), 0).rgb);
    let lo = min(min(a, b), min(c, d));
    let hi = max(max(a, b), max(c, d));
    let soft = mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
    let sharp = clamp(squash(sum / weight), lo, hi);
    let amount = g.extra[EXTRA_TEMPORAL].w;
    return vec4<f32>(unsquash(clamp(sharp + amount * (sharp - soft), lo, hi)), 1.0);
}
