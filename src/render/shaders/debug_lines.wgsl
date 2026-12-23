// v1.14 Track 9: the debug shapes' lines (hitboxes, chunk borders and the
// debug crosshair). Each line is a ribbon turned to the eye, as wide in
// pixels as Java's `rendertype_lines` draws it.

struct Output {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
};

// How far before the eye a line is cut, so it never runs through it.
const NEAR: f32 = 0.05;
// `VIEW_SHRINK`: lines lie a little before the surface they are on.
const SHRINK: f32 = 1.0 - 1.0 / 256.0;

fn depth(p: vec3<f32>) -> f32 {
    return (g.view_proj * vec4<f32>(p, 1.0)).w;
}

@vertex fn vs_main(
    @builtin(vertex_index) index: u32,
    @location(0) start: vec3<f32>,
    @location(1) width: f32,
    @location(2) end: vec3<f32>,
    @location(3) color: vec4<f32>,
) -> Output {
    var out: Output;
    out.color = color;
    // Two triangles: which end, and which side of the line.
    let at_end = index == 1u || index == 3u || index == 4u;
    let right = index == 2u || index == 4u || index == 5u;

    let d0 = depth(start);
    let d1 = depth(end);
    if d0 < NEAR && d1 < NEAR {
        out.clip = vec4<f32>(0.0);
        return out;
    }
    // A line with no length is a point: a square as big as it is wide.
    let point = all(start == end);
    var along = vec3<f32>(0.0, 1.0, 0.0);
    if !point { along = normalize(end - start); }
    var p = start;
    if at_end { p = end; }
    if d0 < NEAR && !at_end { p = mix(start, end, (NEAR - d0) / (d1 - d0)); }
    if d1 < NEAR && at_end { p = mix(end, start, (NEAR - d1) / (d0 - d1)); }

    let half = 0.5 * width * g.effects.w * depth(p);
    let across = cross(along, p);
    let side = across / max(length(across), 1e-6);
    if right { p += side * half; } else { p -= side * half; }
    if point {
        if at_end { p += along * half; } else { p -= along * half; }
    }
    out.clip = g.view_proj * vec4<f32>(p * SHRINK, 1.0);
    return out;
}

@fragment fn fs_main(in: Output) -> @location(0) vec4<f32> {
    return in.color;
}
