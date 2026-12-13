// Conservative spatial smoothing for the finished world. Only mix across
// a step in a high-contrast contour. A straight pixel boundary (including
// a one-pixel rail), a right angle and an isolated dot stay sharp.
@group(0) @binding(0) var world: texture_2d<f32>;
@group(0) @binding(1) var<uniform> rect: vec4<i32>;
@group(0) @binding(2) var depths: texture_depth_2d;

@vertex
fn fullscreen(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corners = array(vec2(-1., -1.), vec2(3., -1.), vec2(-1., 3.));
    return vec4(corners[index], 0., 1.);
}

fn sample_world(p: vec2<i32>) -> vec3<f32> {
    return textureLoad(world, clamp(p, rect.xy, rect.zw), 0).rgb;
}

fn depth(p: vec2<i32>) -> f32 {
    return textureLoad(depths, clamp(p, rect.xy, rect.zw), 0);
}

// Projected depth is affine across one planar face. Reject steps in the
// artwork, even on a receding wall, by comparing with the local slope.
// A zero on just one side marks a silhouette against the sky.
fn silhouette(p: vec2<i32>, z: f32, dir: vec2<i32>) -> bool {
    let other = depth(p + dir);
    let gap = abs(z - other);
    if gap <= max(z, other) * 0.001 { return false; }
    if min(z, other) == 0. { return true; }
    let slope = min(abs(z - depth(p - dir)), abs(other - depth(p + 2 * dir)));
    return gap > 1.5 * slope;
}

// Detect edges perceptually but combine colours in linear light.
fn intensity(c: vec3<f32>) -> f32 {
    return sqrt(dot(c, vec3(0.2126, 0.7152, 0.0722)));
}

@fragment
fn smooth_edges(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pixel.xy);
    let dx = vec2<i32>(1, 0);
    let dy = vec2<i32>(0, 1);
    let c = sample_world(p);
    let base = vec4(c, 1.);
    let l = sample_world(p - dx);
    let r = sample_world(p + dx);
    let t = sample_world(p - dy);
    let b = sample_world(p + dy);
    let mid = intensity(c);
    let sides = vec4(intensity(l), intensity(r), intensity(t), intensity(b));
    let delta = abs(sides - vec4(mid));
    let peak = max(max(delta.x, delta.y), max(delta.z, delta.w));
    if peak < max(0.092, mid * 0.17) { return base; }

    let across = delta > vec4(0.58 * peak);
    if (across.x && across.y) || (across.z && across.w) { return base; }
    let horizontal = across.x || across.y;
    let vertical = across.z || across.w;
    let x = select(dx, -dx, across.x);
    let y = select(dy, -dy, across.z);
    let cx = select(r, l, across.x);
    let cy = select(b, t, across.z);
    let adjacent = select(cy, cx, horizontal);
    let direction = sign(intensity(adjacent) - mid);
    let limit = peak * 0.5;
    if horizontal && vertical {
        // At a step both neighbours across the edge belong to the same
        // surface. The diagonal that joins them should agree. The two
        // tangents distinguish a staircase from a square texel corner.
        if (intensity(cy) - mid) * direction < limit { return base; }
        if (intensity(sample_world(p + x + y)) - mid) * direction < limit { return base; }
        let a = (intensity(sample_world(p + x - y)) - mid) * direction;
        let d = (intensity(sample_world(p - x + y)) - mid) * direction;
        if min(a, d) >= limit { return base; }
        let z = depth(p);
        if !silhouette(p, z, x) || !silhouette(p, z, y) { return base; }
        let weight = select(0.24, 0.135, max(a, d) < limit);
        return vec4(mix(c, (cx + cy) * 0.5, weight), 1.);
    }

    // The pixel next to a step sees the other surface along one axis
    // and only one of the two neighbouring diagonals on that side.
    let normal = select(y, x, horizontal);
    let tangent = select(dx, dy, horizontal);
    let a = (intensity(sample_world(p + normal + tangent)) - mid) * direction;
    let d = (intensity(sample_world(p + normal - tangent)) - mid) * direction;
    if (a < limit) == (d < limit) { return base; }
    let far = select(-tangent, tangent, a < limit);
    if (intensity(sample_world(p + 2 * normal + far)) - mid) * direction < limit { return base; }
    if !silhouette(p, depth(p), normal) { return base; }
    return vec4(mix(c, adjacent, 0.085), 1.);
}
