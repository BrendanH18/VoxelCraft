// The camera's shared pieces (round 2, T5): eye adaptation, depth of field,
// lens flare and the resolve's colour grading read them.
//
// g.extra[EXTRA_CAMERA], from post/exposure.rs (`track_inputs`):
//   x: the most eye adaptation may brighten the view, 1 to 1.5;
//   y: the eye's block, (x mod 1021) * 1024 + (z mod 1021), to tell a
//      teleport from a step;
//   z: lens flare's strength, 0 in rain, under water and in the Nether and End;
//   w: colour grading's saturation.
// g.extra[EXTRA_CAMERA + 1]: rgb colour grading's white balance, w its
//   contrast.
//
// Each stage keeps what it eases toward over time in a small image of its
// own, with the clock it last did so at. The clock is g.sun.w (seconds,
// wrapping at an hour) as whole seconds mod 900, which a half float holds
// exactly and which divides the hour, then the fraction in 1/1024ths and
// what is left. A new image is zero, which no clock gives but a held one.

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// v in two parts a half float keeps exactly: v to 1/1024 and the rest. Each
// part survives the image's rounding, however the device rounds.
fn split_fine(v: f32) -> vec2<f32> {
    let coarse = floor(v * 1024.0) / 1024.0;
    return vec2<f32>(coarse, v - coarse);
}

fn clock() -> vec3<f32> {
    let t = g.sun.w;
    let whole = floor(t);
    return vec3<f32>(whole - 900.0 * floor(whole / 900.0), split_fine(t - whole));
}

// Seconds from a stored clock to now: negative for a new image.
fn seconds_since(then: vec3<f32>) -> f32 {
    // The slot changed level, or this is a new image.
    if g.look.w > 0.5 || then.x + then.y + then.z == 0.0 { return -1.0; }
    let now = clock();
    var whole = now.x - then.x;
    if whole < 0.0 { whole += 900.0; }
    return whole + (now.y - then.y) + (now.z - then.z);
}

// How far toward its target a value that eases with time constant `tau`
// seconds moves after `dt`. A new image, or one not drawn for two seconds,
// starts at the target. A clock that stood still (a held capture, or the same
// frame drawn twice) moves a fifth of the way, so a held capture settles in a
// few frames.
fn ease(dt: f32, tau: f32) -> f32 {
    if dt < 0.0 || dt > 2.0 { return 1.0; }
    if dt == 0.0 { return 0.2; }
    return 1.0 - exp(-dt / tau);
}

// A 1 x 1 state: a value and the clock.
fn state(value: f32) -> vec4<f32> {
    return vec4<f32>(value, clock());
}

// Where a direction from the eye lands in this view: uv from 0 to 1, y
// down, and z > 0 in front of the eye.
fn screen_of(dir: vec3<f32>) -> vec3<f32> {
    let clip = g.view_proj * vec4<f32>(dir, 0.0);
    let ndc = clip.xy / max(abs(clip.w), 1e-6);
    return vec3<f32>(0.5 + 0.5 * ndc.x, 0.5 - 0.5 * ndc.y, clip.w);
}

// The view's width over its height.
fn aspect() -> f32 {
    return g.screen.z / max(g.screen.w, 1.0);
}
