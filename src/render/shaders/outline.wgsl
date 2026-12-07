// v0.15 Track D: the Glowing outline, drawn after the world without depth,
// so it shows through walls.
//
// v1.0 R2: Java 26.3's `entity_outline` post chain, folded into this one
// pass. The mask is Java's `entity_outline` target: the glowing entities
// drawn in their outline colour (v1.6 Track 5: `getTeamColor`, white for an
// entity on no team) at full alpha. Then:
// 1. `entity_sobel`: alpha `clamp(sum of |centre - neighbour| over the four
//    neighbours, 0, 1)` and colour `0.2 * sum of colour * alpha` over the
//    centre and its four neighbours;
// 2. `entity_outline_box_blur` across, radius 2: bilinear samples at -1.5
//    and 0.5 texels and half of the one at 2, so the colour is the mean of
//    five texels and the alpha half their sum, clamped by the RGBA8 target;
// 3. the same blur down, then `ENTITY_OUTLINE_BLIT`'s
//    `SRC_ALPHA, ONE_MINUS_SRC_ALPHA` blend over the frame (the pipeline's).
// The outline covers a band either side of the silhouette's edge.

@group(0) @binding(0) var mask: texture_2d<f32>;

struct FullOut {
    @builtin(position) pos: vec4<f32>,
};

@vertex
fn vs_full(@builtin(vertex_index) index: u32) -> FullOut {
    let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    var out: FullOut;
    out.pos = vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
    return out;
}

// The blur reaches two texels each way and the Sobel step one more.
const SPAN: i32 = 3;
const SIDE: i32 = 7;

fn at(x: i32, y: i32) -> i32 {
    return (y + SPAN) * SIDE + (x + SPAN);
}

// Java's targets hold sRGB values; the frame's view decodes them.
fn to_linear(x: vec3<f32>) -> vec3<f32> {
    return select(pow((x + 0.055) / 1.055, vec3<f32>(2.4)), x / 12.92, x <= vec3<f32>(0.04045));
}

@fragment
fn fs_outline(in: FullOut) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(mask));
    let p = vec2<i32>(floor(in.pos.xy));
    // The mask round the pixel, clamped to the edge as Java's targets are:
    // v1.6 Track 5: each texel's outline colour (the entity's team colour)
    // and its coverage in `w`.
    var m: array<vec4<f32>, 49>;
    var seen = 0.0;
    for (var y = -SPAN; y <= SPAN; y++) {
        for (var x = -SPAN; x <= SPAN; x++) {
            let q = clamp(p + vec2<i32>(x, y), vec2<i32>(0), size - 1);
            let t = textureLoad(mask, q, 0);
            let a = select(0.0, 1.0, t.a > 0.5);
            m[at(x, y)] = vec4<f32>(t.rgb * a, a);
            seen = max(seen, a);
        }
    }
    if seen < 0.5 {
        discard;
    }
    var alpha = 0.0;
    var colour = vec3<f32>(0.0);
    for (var y = -2; y <= 2; y++) {
        // One texel of the horizontal blur's output.
        var row_alpha = 0.0;
        var row_colour = vec3<f32>(0.0);
        for (var x = -2; x <= 2; x++) {
            let c = m[at(x, y)];
            let l = m[at(x - 1, y)];
            let r = m[at(x + 1, y)];
            let u = m[at(x, y - 1)];
            let d = m[at(x, y + 1)];
            row_alpha += min(abs(c.w - l.w) + abs(c.w - r.w) + abs(c.w - u.w) + abs(c.w - d.w), 1.0);
            // `colour * alpha`, premultiplied when the mask was read.
            row_colour += 0.2 * (c.rgb + l.rgb + r.rgb + u.rgb + d.rgb);
        }
        alpha += min(0.5 * row_alpha, 1.0);
        colour += row_colour / 5.0;
    }
    alpha = min(0.5 * alpha, 1.0);
    if alpha <= 0.0 {
        discard;
    }
    return vec4<f32>(to_linear(min(colour / 5.0, vec3<f32>(1.0))), alpha);
}
