// Ambient occlusion from the finished opaque depth (post/occlusion.rs).
//
// 1. `fs_occlusion`, at half size: for a few screen directions through the
//    pixel, find how high the nearby surfaces rise on either side and
//    integrate the open part of the hemisphere (GTAO, Jimenez et al. 2016).
// 2. `fs_soften`, at half size: a 4 x 4 average over the pixel's own plane.
//    Every pixel of a 4 x 4 tile looks in different directions, so the
//    average has seen all of them and the pattern is gone.
// 3. `fs_apply`, at full size: the four nearest results on the pixel's own
//    plane, multiplied into the colour.
//
// Reversed infinite depth is near / distance. It is linear across the
// screen on a plane, so a pixel's neighbour on the same surface can be
// predicted from its slope, however steep the view. Images hold one over
// the distance rather than the distance for the same reason.

// How far a surface can shade another, in blocks.
const REACH: f32 = 1.3;
// The same in pixels at most, as a part of the view's height.
const REACH_ON_SCREEN: f32 = 0.11;
// How much of its light a fully enclosed corner loses.
const STRENGTH: f32 = 0.9;
// What a surface on the block grid counts for. The mesher already shades
// corners between whole blocks, so those only need a little more. Anything
// off the grid (mobs, stairs, fences, models) has no shade of its own.
const ON_GRID: f32 = 0.6;

const HALF_PI: f32 = 1.5707963;

fn arc_cosine(x: f32) -> f32 {
    let a = abs(x);
    let r = (HALF_PI - 0.156583 * a) * sqrt(max(1.0 - a, 0.0));
    return select(2.0 * HALF_PI - r, r, x >= 0.0);
}

fn near_plane() -> f32 {
    return g.view_proj[3].z;
}

// The camera-relative position at a point of the screen (normalized device
// coordinates) and depth, without losing precision far away.
fn place(ndc: vec2<f32>, depth: f32) -> vec3<f32> {
    let near = near_plane();
    let z = near / depth;
    return (g.inv_view_proj * vec4<f32>(ndc * z, near, z)).xyz;
}

fn to_ndc(pixel: vec2<f32>, size: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(2.0, -2.0) * (pixel + 0.5) / size + vec2<f32>(-1.0, 1.0);
}

// The depth's change over one pixel along `step`, from the side that
// continues this pixel's surface.
fn slope(pixel: vec2<i32>, step: vec2<i32>, depth: f32) -> f32 {
    let a = depth_at(pixel - step);
    let b = depth_at(pixel + step);
    let before = abs(2.0 * a - depth_at(pixel - 2 * step) - depth);
    let after = abs(2.0 * b - depth_at(pixel + 2 * step) - depth);
    return select(b - depth, depth - a, before < after);
}

// 1 unless the point is on a plane between blocks.
fn off_grid(rel: vec3<f32>, distance: f32) -> f32 {
    let cell = fract(rel + g.hue.xyz);
    let gap = min(cell, 1.0 - cell);
    let nearest = min(gap.x, min(gap.y, gap.z));
    return select(1.0, ON_GRID, nearest < 0.004 + 0.0004 * distance);
}

// r: how closed the surroundings are, 0 to about 1. g: one over the
// distance, 0 for the sky. ba: g's change per pixel of the view.
@fragment
fn fs_occlusion(in: Full) -> @location(0) vec4<f32> {
    let cell = vec2<i32>(in.position.xy);
    let pixel = cell * 2;
    let depth = depth_at(pixel);
    if depth <= 0.0 { return vec4<f32>(0.0); }
    let near = near_plane();
    let distance = near / depth;
    let change = vec2<f32>(slope(pixel, vec2<i32>(1, 0), depth), slope(pixel, vec2<i32>(0, 1), depth));
    let surface = vec3<f32>(depth, change) / near;

    let size = vec2<f32>(textureDimensions(scene_depth));
    let wanted = REACH / (distance * g.effects.w);
    // Under a few pixels there's nothing left to look at.
    let visible = smoothstep(5.0, 13.0, wanted);
    // Light the surface gives off itself isn't shaded.
    let color = textureLoad(image, min(pixel, vec2<i32>(textureDimensions(image)) - 1), 0).rgb;
    let lit = 1.0 - smoothstep(1.0, 1.35, max(color.r, max(color.g, color.b)));
    if visible * lit <= 0.0 { return vec4<f32>(0.0, surface); }
    let radius = min(wanted, REACH_ON_SCREEN * size.y);
    let reach = radius * distance * g.effects.w;

    let here = to_ndc(vec2<f32>(pixel), size);
    let origin = place(here, depth);
    let across = place(here + vec2<f32>(2.0 / size.x, 0.0), max(depth + change.x, 0.1 * depth)) - origin;
    let down = place(here - vec2<f32>(0.0, 2.0 / size.y), max(depth + change.y, 0.1 * depth)) - origin;
    let view = normalize(near * g.inv_view_proj[2].xyz - origin);
    var normal = normalize(cross(down, across));
    if dot(normal, view) < 0.0 { normal = -normal; }

    let high = g.stages.x > 1.5;
    let slices = select(2, 3, high);
    let steps = select(3, 5, high);
    // Sixteen directions and four distances over a 4 x 4 tile.
    let turn = f32((((cell.x + cell.y) & 3) << 2u) + (cell.x & 3)) / 16.0;
    let shift = (f32((cell.y - cell.x) & 3) + 0.5) / 4.0;
    var open = 0.0;
    for (var i = 0; i < slices; i++) {
        let angle = (f32(i) + turn) * 2.0 * HALF_PI / f32(slices);
        let along = vec2<f32>(cos(angle), sin(angle));
        // The slice holds the view direction and `along`.
        let ahead = g.inv_view_proj[0].xyz * (along.x / size.x) - g.inv_view_proj[1].xyz * (along.y / size.y);
        let tangent = ahead - dot(ahead, view) * view;
        let axis = normalize(cross(tangent, view));
        let within = normal - axis * dot(normal, axis);
        let weight = max(length(within), 1e-4);
        let lean = arc_cosine(clamp(dot(within, view) / weight, -1.0, 1.0)) * sign(dot(tangent, within));
        let flat_level = vec2<f32>(cos(lean + HALF_PI), cos(lean - HALF_PI));
        var level = flat_level;
        for (var k = 0; k < steps; k++) {
            let t = (f32(k) + shift) / f32(steps);
            let offset = vec2<i32>(round(along * max(t * t * radius, 1.5)));
            for (var side = 0; side < 2; side++) {
                let at = pixel + select(-offset, offset, side == 0);
                if any(at < vec2<i32>(0)) || any(at >= vec2<i32>(size)) { continue; }
                let other = textureLoad(scene_depth, at, 0);
                if other <= 0.0 { continue; }
                let point = place(to_ndc(vec2<f32>(at), size), other);
                let gap = point - origin;
                let length_ = max(length(gap), 1e-5);
                let count = clamp((1.0 - length_ / reach) / 0.6, 0.0, 1.0) * off_grid(point, distance);
                level[side] = max(level[side], mix(flat_level[side], dot(gap, view) / length_, count));
            }
        }
        let low = lean + max(-arc_cosine(level.y) - lean, -HALF_PI);
        let top = lean + min(arc_cosine(level.x) - lean, HALF_PI);
        let part = (2.0 * cos(lean) + 2.0 * (low + top) * sin(lean) - cos(2.0 * low - lean) - cos(2.0 * top - lean)) / 4.0;
        open += weight * part;
    }
    return vec4<f32>((1.0 - open / f32(slices)) * visible * lit, surface);
}

// How far a sample is from the plane `surface` describes, as a part of the
// distance; 1 on it and 0 a `LAYER` away.
const LAYER: f32 = 0.02;
fn same_plane(surface: vec3<f32>, offset: vec2<f32>, inverse: vec4<f32>, x: vec4<f32>, y: vec4<f32>) -> vec4<f32> {
    let expected = surface.x + surface.y * (offset.x + x) + surface.z * (offset.y + y);
    return clamp(1.5 - abs(inverse - expected) / (LAYER * surface.x), vec4<f32>(0.0), vec4<f32>(1.0));
}

// textureGather's four texels: (0, 1), (1, 1), (1, 0), (0, 0).
const GATHER_X: vec4<f32> = vec4<f32>(0.0, 1.0, 1.0, 0.0);
const GATHER_Y: vec4<f32> = vec4<f32>(1.0, 1.0, 0.0, 0.0);

@fragment
fn fs_soften(in: Full) -> @location(0) vec4<f32> {
    let cell = vec2<i32>(in.position.xy);
    let here = textureLoad(image, cell, 0);
    if here.g <= 0.0 { return vec4<f32>(0.0); }
    let texel = 1.0 / vec2<f32>(textureDimensions(image));
    var sum = here.r * 1e-3;
    var weight = 1e-3;
    for (var y = 0; y < 2; y++) {
        for (var x = 0; x < 2; x++) {
            // The corner between four texels: -2..-1 or 0..1 on each axis.
            let first = vec2<f32>(f32(2 * x - 2), f32(2 * y - 2));
            let uv = (vec2<f32>(cell) + first + 1.0) * texel;
            let closed = textureGather(0, image, mirror_read, uv);
            let inverse = textureGather(1, image, mirror_read, uv);
            let w = same_plane(here.gba, 2.0 * first, inverse, 2.0 * GATHER_X, 2.0 * GATHER_Y);
            sum += dot(closed, w);
            weight += dot(w, vec4<f32>(1.0));
        }
    }
    return vec4<f32>(sum / weight, here.gba);
}

@fragment
fn fs_apply(in: Full) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let depth = depth_at(pixel);
    if depth <= 0.0 { return vec4<f32>(1.0); }
    // Half-size texel n was worked out at pixel 2n, so an even pixel has
    // its own and an odd one lies between two.
    let first = pixel / 2;
    let between = 0.5 * vec2<f32>(pixel - 2 * first);
    let uv = (vec2<f32>(first) + 1.0) / vec2<f32>(textureDimensions(image));
    let closed = textureGather(0, image, mirror_read, uv);
    let inverse = textureGather(1, image, mirror_read, uv);
    let near = near_plane();
    let surface = vec3<f32>(depth / near, textureLoad(image, first, 0).ba);
    let bilinear = mix(vec4<f32>(1.0 - between.x), vec4<f32>(between.x), GATHER_X)
        * mix(vec4<f32>(1.0 - between.y), vec4<f32>(between.y), GATHER_Y);
    // A pixel whose own texels are all on another surface takes any
    // neighbour on its surface, and failing that the plain average.
    let w = (bilinear + 0.02) * (same_plane(surface, -2.0 * between, inverse, 2.0 * GATHER_X, 2.0 * GATHER_Y) + 1e-3);
    let shut = clamp(dot(closed, w) / dot(w, vec4<f32>(1.0)), 0.0, 1.0);

    let rel = place(to_ndc(vec2<f32>(pixel), vec2<f32>(textureDimensions(scene_depth))), depth);
    let horizontal = length(rel.xz);
    let fog = max(smoothstep(g.fog.x, max(g.fog.y, g.fog.x + 0.01), length(rel)),
        smoothstep(g.fog.z, max(g.fog.w, g.fog.z + 0.01), max(horizontal, abs(rel.y))));
    let shade = STRENGTH * (1.0 - pow(1.0 - shut, 1.8)) * (1.0 - fog);
    return vec4<f32>(vec3<f32>(1.0 - shade), 1.0);
}
