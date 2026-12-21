// Eye adaptation (round 2, T5), the stage in post/exposure.rs. Two passes:
//
// - fs_measure: the log of the HDR image's brightness, averaged over each
//   cell of a 16 x 9 grid from 8 x 8 filtered reads.
// - fs_adapt: two texels. The first weighs the cells toward the middle of
//   the view, works out the exposure the view wants and eases the last one
//   toward it: `exposure_now` is the stops the resolve adds. The second
//   keeps the eye's block and dimension, so a teleport, a cut or a new
//   dimension starts afresh.

// Keep in step with post/exposure.rs.
const CELLS: vec2<u32> = vec2<u32>(16u, 9u);
const READS: u32 = 8u;

// Daylight keeps its exposure: at the default Brightness, a view whose log2
// brightness is within DEAD stops of REFERENCE, from a shaded valley
// (2^-4.9 of white) to open sky (2^-0.7), stays as it is. Only a view darker
// or brighter than that moves, by LIFT or DIM of the stops past it, at most
// to the renderer's cap and down to FLOOR.
const REFERENCE: f32 = -2.8;
const DEAD: f32 = 2.1;
const LIFT: f32 = 0.45;
const DIM: f32 = 0.35;
const FLOOR: f32 = -0.2;
// Seconds the eye takes to follow: quick into the light, slow into the dark.
const INTO_LIGHT: f32 = 0.45;
const INTO_DARK: f32 = 2.4;

@fragment
fn fs_measure(in: Full) -> @location(0) vec4<f32> {
    let cell = floor(in.position.xy);
    var sum = 0.0;
    for (var j = 0u; j < READS; j++) {
        for (var i = 0u; i < READS; i++) {
            let at = (cell + (vec2<f32>(f32(i), f32(j)) + 0.5) / f32(READS)) / vec2<f32>(CELLS);
            let c = textureSampleLevel(image, mirror_read, at, 0.0).rgb;
            sum += log2(clamp(luma(c), 1.0 / 1024.0, 32.0));
        }
    }
    return vec4<f32>(sum / f32(READS * READS), 0.0, 0.0, 1.0);
}

// The most stops the renderer allows now (0 in Darkness or Blindness).
fn exposure_cap() -> f32 {
    return log2(max(g.extra[EXTRA_CAMERA].x, 1.0));
}

// The stops to add for a view whose log2 brightness averages `measured`.
fn exposure_target(measured: f32) -> f32 {
    // The Brightness option lifts dark views; they keep that lift.
    let reference = REFERENCE + log2((1.0 + 0.8 * clamp(g.effects.y, 0.0, 1.0)) / 1.4);
    let stops = reference - measured;
    let past = sign(stops) * max(abs(stops) - DEAD, 0.0);
    return clamp(past * select(DIM, LIFT, past > 0.0), FLOOR, exposure_cap());
}

// The eye's block and dimension, and 1.
fn place() -> vec4<f32> {
    let packed = g.extra[EXTRA_CAMERA].y;
    let x = floor(packed / 1024.0);
    return vec4<f32>(x, packed - 1024.0 * x, g.environment.x + 1.0, 0.0);
}

// The eye left the block it was in by more than a run or a fall would take
// it in one frame, or changed dimension.
fn moved_far(then: vec4<f32>) -> bool {
    let now = place();
    let d = abs(now.xy - then.xy);
    let wrapped = min(d, vec2<f32>(1021.0) - d);
    return now.z != then.z || max(wrapped.x, wrapped.y) > 24.0;
}

@fragment
fn fs_adapt(in: Full) -> @location(0) vec4<f32> {
    let last = textureLoad(second, vec2<i32>(0, 0), 0);
    let then = textureLoad(second, vec2<i32>(1, 0), 0);
    var sum = 0.0;
    var weights = 0.0;
    for (var y = 0u; y < CELLS.y; y++) {
        for (var x = 0u; x < CELLS.x; x++) {
            let at = (vec2<f32>(f32(x), f32(y)) + 0.5) / vec2<f32>(CELLS);
            let d = 2.0 * (at - 0.5) * vec2<f32>(aspect(), 1.0);
            let w = 0.2 + exp(-2.5 * dot(d, d));
            sum += w * textureLoad(image, vec2<i32>(i32(x), i32(y)), 0).r;
            weights += w;
        }
    }
    let wanted = exposure_target(sum / weights);
    let was = last.x + then.w;
    var dt = seconds_since(last.yzw);
    if moved_far(then) { dt = -1.0; }
    // A cap that falls (Darkness starting) applies at once, not eased.
    let now = min(mix(was, wanted, ease(dt, select(INTO_LIGHT, INTO_DARK, wanted > was))), exposure_cap());
    let parts = split_fine(now);
    if in.position.x > 1.0 {
        return vec4<f32>(place().xyz, parts.y);
    }
    return vec4<f32>(parts.x, clock());
}

// The stops eye adaptation adds now, from its 2 x 1 image.
fn exposure_now(adapted: texture_2d<f32>) -> f32 {
    return textureLoad(adapted, vec2<i32>(0, 0), 0).x + textureLoad(adapted, vec2<i32>(1, 0), 0).w;
}
