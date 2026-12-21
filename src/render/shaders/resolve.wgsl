// The last world pass: linear HDR to the frame's 8-bit sRGB image. A colour
// the display can show leaves exactly as the world shaders made it, so with
// every effect off the picture is the old frame, bit for bit. Only light
// above the display's white is compressed. It burns the way a flame does:
// deep orange turns gold and then pale as it gets brighter, a blue lamp
// turns cyan, and a pure red one stays red.
const HEAT: f32 = 0.6;
// How strongly the bloom image's light scatters over the picture, and how
// much of its own a lamp gives up for that, so a lava sea keeps its texture
// under the light its neighbours add while its shore glows.
const GLOW: f32 = 2.0;
const GIVEN: f32 = 0.8;

fn tone(color: vec3<f32>) -> vec3<f32> {
    let peak = max(color.r, max(color.g, color.b));
    if peak <= 1.0 { return color; }
    return 1.0 - pow(max(1.0 - color / peak, vec3<f32>(0.0)), vec3<f32>(1.0 + HEAT * (peak - 1.0)));
}

// Less than half a step of the 8-bit image, so a flat colour the image can
// hold keeps its level and one between two levels mixes them. Skies and dark
// fog then have no bands. The pattern is fixed to the pixels (interleaved
// gradient noise, Jimenez 2014) and the same in every frame.
const DITHER: f32 = 0.88;
fn dither(color: vec3<f32>, pixel: vec2<f32>) -> vec3<f32> {
    let noise = fract(52.9829189 * fract(dot(pixel, vec2<f32>(0.06711056, 0.00583715)))) - 0.5;
    // Linear light for one step: the slope of the sRGB curve, near enough.
    let step = max(2.05 * sqrt(max(color, vec3<f32>(0.0))) - 0.05, vec3<f32>(0.0774)) / 255.0;
    return color + DITHER * noise * step;
}

// With every effect off the frame stays as it was before there were any.
// Round 2's effects count once they draw something: until then one that is
// on by default must not start the dither on a frame without it. Each track
// replaces its own comment below with its test, as `on = on || ...;`, and
// leaves the blank lines, so no two tracks change the same lines.
fn any_effect() -> bool {
    var on = any(g.stages > vec4<f32>(0.0)) || any(g.detail > vec4<f32>(0.0));
    on = on || g.levels.w > 0.0 || g.camera.y > 0.0 || g.look.z < 1.0; // T1, with Render Scale

    on = on || g.levels.x > 0.0;

    on = on || (g.look.y > 0.0 && g.extra[EXTRA_WATER].x > 0.0); // T3: heat haze (g.look.y) bends the view.

    // T4: volumetric clouds (g.levels.y).
    on = on || g.levels.y > 0.0;

    on = on || any(g.camera.xzw > vec3<f32>(0.0)) || g.look.x > 0.0;

    on = on || g.switches.x > 0.5 || g.switches.y > 0.5 || g.levels.z > 0.0;

    // T7 adds nothing: its work is under surface detail (g.detail.y).

    on = on || g.switches.z > 0.0 || g.switches.w > 0.0;

    return on;
}

// Colour grading (round 2, T5), before the tone curve: the white balance
// post/exposure.rs chose for the hour, the weather, the biome and the
// dimension, a gentle S-curve on brightness that holds black, PIVOT and
// white, eases off in the deep shade so night and caves stay readable, and
// leaves light past white alone, a film's cool shade and warm light, and the
// saturation it chose.
//
// The square root of the brightness the S-curve turns about: 0.12, a little
// below middle grey, about where an ordinary daylit view averages, so the
// curve adds contrast without darkening the view.
const PIVOT: f32 = 0.35;

fn graded(color: vec3<f32>) -> vec3<f32> {
    let a = g.extra[EXTRA_CAMERA];
    let b = g.extra[EXTRA_CAMERA + 1u];
    let balanced = max(color * b.rgb, vec3<f32>(0.0));
    let y = luma(balanced);
    if y <= 0.0 {
        return balanced;
    }
    let p = sqrt(min(y, 1.0));
    // Zero at black, PIVOT and white, with a slope of 1 + contrast at PIVOT.
    let s = (p - PIVOT) * p * (1.0 - p) / (PIVOT * (1.0 - PIVOT));
    let curved = p + b.w * smoothstep(0.0, 0.3, p) * s;
    let lit = select(curved * curved, y, y >= 1.0);
    let split = 1.0 + 0.3 * b.w * (p - PIVOT) * vec3<f32>(1.0, 0.0, -1.0);
    return max(mix(vec3<f32>(lit), balanced * (lit / y) * split, a.w), vec3<f32>(0.0));
}

// T5's inputs: eye adaptation's 2 x 1 image and lens flare's 1 x 1, or a
// black stand-in while each is off.
@group(1) @binding(2) var adapted: texture_2d<f32>;
@group(1) @binding(3) var flare_seen: texture_2d<f32>;

@fragment
fn fs_resolve(in: Full) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy - g.screen.xy);
    var color = textureLoad(image, pixel, 0).rgb;
    if g.stages.y > 0.5 {
        color += GLOW * textureSampleLevel(second, mirror_read, in.uv, 0.0).rgb - GIVEN * glowing(color);
    }
    var exposure = g.grade.x;
    if g.camera.w > 0.5 {
        color += lens_flare(in.uv, textureLoad(flare_seen, vec2<i32>(0, 0), 0).x);
        exposure *= vignette(in.uv);
    }
    if g.camera.x > 0.5 {
        exposure *= exp2(exposure_now(adapted));
    }
    color *= exposure;
    if g.look.x > 0.5 {
        color = graded(color);
    }
    color = tone(color);
    if any_effect() { color = dither(color, vec2<f32>(pixel)); }
    return vec4<f32>(color, 1.0);
}
