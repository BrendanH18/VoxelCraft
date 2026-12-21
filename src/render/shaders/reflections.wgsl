// Screen reflections (round 2, T2; post/reflections.rs, docs/graphics.md).
//
// Surface Detail mirrors the sky on glossy blocks and wet ground. The opaque
// pass leaves each such pixel's class in the colour copy's alpha, with how
// much of its reflection became that sky (materials.wgsl). This stage traces
// the reflected ray through the opaque depth, and where it meets something on
// screen it puts that in place of the sky. Where the ray finds nothing, the
// sky Surface Detail drew stays: it is the fallback, and since Surface Detail
// gives a surface the sky only where its sky light reaches, a cave never
// mirrors daylight.
//
// 1. `fs_trace`, at half size on Medium and full size on High: the position
//    and the face's normal from the depth, then a march along the reflected
//    ray in screen space, with steps that grow from the surface out, a
//    binary search of the crossing and a test of how far behind the surface
//    found there the ray has gone. Premultiplied: the colour found, and how
//    much to trust it. A rough class turns its ray within a cone, one of 16
//    ways over 4 x 4 pixels.
// 2. `fs_across`, `fs_down`: five reads each on the same surface, which
//    average the 16 ways a rough ray turns. Sharp classes keep their own.
// 3. `fs_apply`, at full size: the world found, by the class's share of the
//    view, in place of the sky's part of it, through the pixel's fog. Added
//    to the HDR image; it may take light away.
//
// Reversed infinite depth is near / distance, so its inverse along a line on
// the screen is linear, and the march interpolates `1 / w` with the pixel.

// What the level traces (post/reflections.rs, `SETTINGS`): steps, the longest
// ray in blocks, steps to refine a crossing, and the trace's share of the
// view.
fn settings() -> vec4<f32> {
    return g.extra[EXTRA_REFLECTIONS];
}

// Full-size pixels for one of the trace's.
fn trace_scale() -> i32 {
    return select(1, 2, settings().w < 0.75);
}

fn traced(kind: u32) -> bool {
    return kind != MATERIAL_NONE;
}

fn near_plane() -> f32 {
    return g.view_proj[3].z;
}

// The camera-relative position of a full-size pixel at that depth, without
// losing precision far away.
fn place_at(pixel: vec2<f32>, depth: f32, size: vec2<f32>) -> vec3<f32> {
    let ndc = vec2<f32>(2.0, -2.0) * (pixel + 0.5) / size + vec2<f32>(-1.0, 1.0);
    let near = near_plane();
    let z = near / max(depth, 1e-7);
    return (g.inv_view_proj * vec4<f32>(ndc * z, near, z)).xyz;
}

// The step to the neighbour along `step` that continues this surface: the
// side whose depth runs on most evenly.
fn along(pixel: vec2<i32>, step: vec2<i32>, depth: f32, rel: vec3<f32>, size: vec2<f32>) -> vec3<f32> {
    let a = depth_at(pixel - step);
    let b = depth_at(pixel + step);
    let before = select(abs(2.0 * a - depth_at(pixel - 2 * step) - depth), 1e9, a <= 0.0);
    let after = select(abs(2.0 * b - depth_at(pixel + 2 * step) - depth), 1e9, b <= 0.0);
    if before < after {
        return rel - place_at(vec2<f32>(pixel - step), a, size);
    }
    return place_at(vec2<f32>(pixel + step), max(b, 1e-7), size) - rel;
}

// The face's normal at a full-size pixel, toward the eye. Glossy classes
// are only noted on block faces (`material_note`), so it is the nearest axis.
fn face_normal(pixel: vec2<i32>, depth: f32, rel: vec3<f32>, size: vec2<f32>) -> vec3<f32> {
    var n = cross(along(pixel, vec2<i32>(0, 1), depth, rel, size), along(pixel, vec2<i32>(1, 0), depth, rel, size));
    if dot(n, eye_at() - rel) < 0.0 { n = -n; }
    let m = abs(n);
    if m.y >= m.x && m.y >= m.z { return vec3<f32>(0.0, sign(n.y), 0.0); }
    if m.x >= m.z { return vec3<f32>(sign(n.x), 0.0, 0.0); }
    return vec3<f32>(0.0, 0.0, sign(n.z));
}

// One of 16 places in the unit disc for a texel of the trace: a golden-angle
// spiral, in the order shafts.wgsl staggers its starts, so the two blurs'
// five reads each weigh all 16 alike.
fn cone(cell: vec2<i32>) -> vec2<f32> {
    let x = u32(cell.x) & 3u;
    let y = u32(cell.y) & 3u;
    let d = x ^ y;
    let i = f32(((d & 1u) << 3u) | ((y & 1u) << 2u) | (d & 2u) | (y >> 1u));
    let r = sqrt((i + 0.5) / 16.0);
    let a = i * 2.3999632;
    return r * vec2<f32>(cos(a), sin(a));
}

// How far behind the surface it finds a ray may be and still have hit it,
// in blocks: a little more than a fence's thickness, and more far away,
// where the steps are long.
fn thickness(distance: f32) -> f32 {
    return 0.4 + 0.03 * distance;
}

// The opaque world along the ray from `rel`, premultiplied by how much to
// trust it: 0 where the ray leaves the picture, passes behind everything or
// gets too long.
fn march(rel: vec3<f32>, normal: vec3<f32>, dir: vec3<f32>) -> vec4<f32> {
    let s = settings();
    let steps = i32(s.x);
    let size = vec2<f32>(textureDimensions(scene_depth));
    let near = near_plane();
    let start = rel + normal * (0.004 + 0.0015 * length(rel));
    let c0 = g.view_proj * vec4<f32>(start, 1.0);
    let cd = g.view_proj * vec4<f32>(dir, 0.0);
    var reach = s.y;
    // Toward the eye the ray must stay in front of it.
    if cd.w < 0.0 { reach = min(reach, (c0.w - 2.0 * near) / -cd.w); }
    if reach < 0.25 { return vec4<f32>(0.0); }
    let c1 = c0 + cd * reach;
    let a = c0.xy / c0.w;
    var b = c1.xy / c1.w;
    let ka = 1.0 / c0.w;
    var kb = 1.0 / c1.w;
    // Only as far as the picture's border.
    let d = b - a;
    var keep = 1.0;
    for (var i = 0; i < 2; i++) {
        if b[i] > 1.0 { keep = min(keep, (1.0 - a[i]) / d[i]); }
        if b[i] < -1.0 { keep = min(keep, (-1.0 - a[i]) / d[i]); }
    }
    keep = max(keep, 0.0);
    b = a + d * keep;
    kb = mix(ka, kb, keep);
    let pa = (a * vec2<f32>(0.5, -0.5) + 0.5) * size;
    let pb = (b * vec2<f32>(0.5, -0.5) + 0.5) * size;
    if length(pb - pa) < 1.5 { return vec4<f32>(0.0); }
    let top = vec2<i32>(size) - 1;
    var last = 0.0;
    var front = true;
    for (var i = 1; i <= steps; i++) {
        // Steps grow with the square, from under a pixel to a few dozen.
        let u = f32(i * i) / f32(steps * steps);
        let k = mix(ka, kb, u);
        let scene = depth_at(clamp(vec2<i32>(mix(pa, pb, u)), vec2<i32>(0), top)) / near;
        if scene > k {
            var lo = select(u, last, front);
            var hi = u;
            for (var j = 0; j < i32(s.z); j++) {
                let mid = 0.5 * (lo + hi);
                let at = depth_at(clamp(vec2<i32>(mix(pa, pb, mid)), vec2<i32>(0), top)) / near;
                if at > mix(ka, kb, mid) { hi = mid; } else { lo = mid; }
            }
            let p = mix(pa, pb, hi);
            let pixel = clamp(vec2<i32>(p), vec2<i32>(0), top);
            let found = depth_at(pixel) / near;
            let gap = 1.0 / mix(ka, kb, hi) - 1.0 / found;
            if gap < thickness(1.0 / found) {
                let hit = place_at(vec2<f32>(pixel), found * near, size);
                // Nothing under the mirror's own plane can show in it.
                if dot(hit - rel, normal) > 0.0 {
                    let uv = p / size;
                    let edge = min(min(uv.x, uv.y), min(1.0 - uv.x, 1.0 - uv.y));
                    let trust = smoothstep(0.0, 0.06, edge) * (1.0 - smoothstep(0.7 * s.y, s.y, length(hit - rel)));
                    return vec4<f32>(textureSampleLevel(scene_image, mirror_read, uv, 0.0).rgb, 1.0) * trust;
                }
            }
            front = false;
        } else {
            front = true;
        }
        last = u;
    }
    return vec4<f32>(0.0);
}

@fragment
fn fs_trace(in: Full) -> @location(0) vec4<f32> {
    let cell = vec2<i32>(in.position.xy);
    let size = vec2<f32>(textureDimensions(scene_depth));
    let pixel = min(cell * trace_scale(), vec2<i32>(size) - 1);
    let depth = depth_at(pixel);
    if depth <= 0.0 { return vec4<f32>(0.0); }
    let kind = material_class(textureLoad(scene_image, pixel, 0).a);
    if !traced(kind) { return vec4<f32>(0.0); }
    let rel = place_at(vec2<f32>(pixel), depth, size);
    let normal = face_normal(pixel, depth, rel, size);
    let view = normalize(rel - eye_at());
    var dir = reflect(view, normal);
    let rough = material_roughness(kind);
    if rough > 0.0 {
        let side = normalize(cross(dir, select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(dir.y) > 0.9)));
        let turn = cone(cell) * (0.55 * rough);
        dir = normalize(dir + side * turn.x + cross(dir, side) * turn.y);
        // Never into the surface.
        dir -= normal * min(dot(dir, normal) - 0.02, 0.0);
        dir = normalize(dir);
    }
    // A ray back toward the eye would meet the far side of what it finds.
    return march(rel, normal, dir) * smoothstep(-0.5, -0.1, dot(dir, view));
}

// Five reads along `step` on the same surface, for a rough class.
fn blurred(cell: vec2<i32>, step: vec2<i32>) -> vec4<f32> {
    let here = textureLoad(image, cell, 0);
    let scale = trace_scale();
    let top = vec2<i32>(textureDimensions(scene_depth)) - 1;
    let pixel = min(cell * scale, top);
    let kind = material_class(textureLoad(scene_image, pixel, 0).a);
    if !traced(kind) || material_roughness(kind) <= 0.0 { return here; }
    let depth = depth_at(pixel);
    let last = vec2<i32>(textureDimensions(image)) - 1;
    var sum = vec4<f32>(0.0);
    var weight = 0.0;
    for (var i = -2; i <= 2; i++) {
        let at = clamp(cell + step * i, vec2<i32>(0), last);
        let source = min(at * scale, top);
        let same = select(0.0, 1.0, material_class(textureLoad(scene_image, source, 0).a) == kind);
        let w = select(1.0, 0.5, abs(i) == 2) * same * (1.0 - smoothstep(0.02, 0.06, abs(depth_at(source) - depth) / depth));
        sum += textureLoad(image, at, 0) * w;
        weight += w;
    }
    return sum / max(weight, 1e-4);
}

@fragment
fn fs_across(in: Full) -> @location(0) vec4<f32> {
    return blurred(vec2<i32>(in.position.xy), vec2<i32>(1, 0));
}

@fragment
fn fs_down(in: Full) -> @location(0) vec4<f32> {
    return blurred(vec2<i32>(in.position.xy), vec2<i32>(0, 1));
}

// The traced world at a full-size pixel: its own texel on High; on Medium the
// half-size texels round it that saw the same surface.
fn found_at(pixel: vec2<i32>, depth: f32, kind: u32) -> vec4<f32> {
    if trace_scale() == 1 { return textureLoad(image, pixel, 0); }
    let first = pixel / 2;
    let between = 0.5 * vec2<f32>(pixel - 2 * first);
    let last = vec2<i32>(textureDimensions(image)) - 1;
    let top = vec2<i32>(textureDimensions(scene_depth)) - 1;
    var sum = vec4<f32>(0.0);
    var weight = 0.0;
    for (var i = 0; i < 4; i++) {
        let corner = vec2<i32>(i & 1, i >> 1);
        let at = min(first + corner, last);
        let source = min(at * 2, top);
        let near = mix(1.0 - between, between, vec2<f32>(corner));
        let same = select(0.0, 1.0, material_class(textureLoad(scene_image, source, 0).a) == kind);
        let w = (near.x * near.y + 0.01) * same * (1.0 - smoothstep(0.01, 0.04, abs(depth_at(source) - depth) / depth));
        sum += textureLoad(image, at, 0) * w;
        weight += w;
    }
    if weight <= 0.0 { return textureLoad(image, min(first, last), 0); }
    return sum / weight;
}

// The share of the class's reflection the world pass gave the sky, averaged
// over the four pixels from this one, as their dither was meant to be.
fn sky_share(pixel: vec2<i32>, kind: u32) -> f32 {
    let size = vec2<f32>(textureDimensions(scene_image));
    let alphas = textureGather(3, scene_image, mirror_read, (vec2<f32>(pixel) + 1.0) / size);
    var sum = 0.0;
    var count = 0.0;
    for (var i = 0; i < 4; i++) {
        if material_class(alphas[i]) == kind {
            sum += material_sky(alphas[i]);
            count += 1.0;
        }
    }
    return sum / max(count, 1.0);
}

// The sky's colour in direction `dir`: chunk.wgsl's `sky_at`, which Surface
// Detail mirrors. A test keeps the two the same.
fn sky_at(dir: vec3<f32>) -> vec3<f32> {
    if g.stages.w >= 1.0 { return air_color(dir * 1024.0); }
    var fogged = 1.0;
    if dir.y > 1e-4 {
        let end = max(g.fog_ends.x, 1.0);
        let spherical = 16.0 / dir.y;
        let horizontal = spherical * sqrt(max(1.0 - dir.y * dir.y, 0.0));
        fogged = select(clamp(spherical / end, 0.0, 1.0), 1.0, horizontal >= end);
    }
    let java = from_srgb(mix(to_srgb(g.zenith_color.rgb), to_srgb(g.fog_color.rgb), fogged));
    if g.stages.w <= 0.0 { return java; }
    return mix(java, air_color(dir * 1024.0), g.stages.w);
}

// What a metal or gem does to what it mirrors: its own colour, from `own`,
// the pixel's, at the art's brightness (`colored` in surface_detail).
fn tinted(light: vec3<f32>, own: vec3<f32>, colored: f32) -> vec3<f32> {
    if colored <= 0.0 { return light; }
    let grey = vec3<f32>(1.5 * dot(light, vec3<f32>(0.3, 0.59, 0.11)));
    let hue = own / max(max(own.r, own.g), max(own.b, 1e-4));
    return mix(light, grey, colored) * mix(vec3<f32>(1.0), hue * 1.2, colored);
}

@fragment
fn fs_apply(in: Full) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let base = textureLoad(scene_image, pixel, 0);
    let kind = material_class(base.a);
    if !traced(kind) { discard; }
    let depth = depth_at(pixel);
    if depth <= 0.0 { discard; }
    let found = found_at(pixel, depth, kind);
    if found.a < 0.002 { discard; }
    let size = vec2<f32>(textureDimensions(scene_depth));
    let rel = place_at(vec2<f32>(pixel), depth, size);
    let normal = face_normal(pixel, depth, rel, size);
    let to_eye = normalize(eye_at() - rel);
    let share = material_share(kind, dot(normal, to_eye), normal.y);
    if share <= 0.0 { discard; }
    // What Surface Detail mirrored: `image * tint` in surface_detail, without
    // rain's rings or a lamp's light on wet ground, which stay.
    let away = reflect(-to_eye, normal);
    let sky = sky_at(vec3<f32>(away.x, abs(away.y), away.z)) * mix(0.3, 1.0, smoothstep(-0.2, 0.15, away.y));
    let colored = material_tint(kind);
    let world = tinted(found.rgb / found.a, base.rgb, colored);
    let given = sky_share(pixel, kind);
    // The rest of the reflection is the surface's own colour, which the
    // world now covers.
    let change = world - given * tinted(sky, base.rgb, colored) - (1.0 - given) * base.rgb;
    let clear = 1.0 - fog_value(fog_distances(rel));
    return vec4<f32>(max(found.a * share * clear * change, -base.rgb), 0.0);
}
