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
    // T1: temporal smoothing (g.levels.w) and motion blur (g.camera.y).

    // T2: screen reflections (g.levels.x).

    on = on || (g.look.y > 0.0 && g.extra[EXTRA_WATER].x > 0.0); // T3: heat haze (g.look.y) bends the view.

    // T4: volumetric clouds (g.levels.y).

    // T5: eye adaptation, depth of field, lens flare (g.camera.xzw), colour grading (g.look.x).

    // T6: dynamic lights, particle detail (g.switches.xy), volumetric fog (g.levels.z).

    // T7 adds nothing: its work is under surface detail (g.detail.y).

    // T8: contact and coloured shadows (g.switches.zw).

    return on;
}

@fragment
fn fs_resolve(in: Full) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy - g.screen.xy);
    var color = textureLoad(image, pixel, 0).rgb;
    if g.stages.y > 0.5 {
        color += GLOW * textureSampleLevel(second, mirror_read, in.uv, 0.0).rgb - GIVEN * glowing(color);
    }
    color = tone(color * g.grade.x);
    if any_effect() { color = dither(color, vec2<f32>(pixel)); }
    return vec4<f32>(color, 1.0);
}
