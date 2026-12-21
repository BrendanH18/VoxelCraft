// Patterns water draws in two places: on the ground seen through the
// surface (water.wgsl, in the terrain shader) and on the ground and in the
// water seen from below (haze.wgsl). `p` is a place in the world with the
// camera's 128-block wrap, so every cycle count fits 128 blocks and every
// turn count the clock's hour. A test reads them from this file.

const TAU: f32 = 6.2831853;

// A drifting sine for the caustics, with whole cycles and turns like
// `swell`.
fn drift(p: vec2<f32>, cycles: vec2<f32>, turns: f32, bend: f32) -> f32 {
    return sin(fract(dot(p, cycles / 128.0) + fract(g.sun.w * turns / 3600.0)) * TAU + bend);
}

// Light the waves gather on the ground: two nets of thin lines, brightest
// where they meet. About 0 on average and 1 at a knot.
//
// `detailed_water` puts it on the ground it looks down at, and the view
// under water (haze.wgsl) on the ground below the surface over the eye.
// `p` is the texel's place in the world, moved along the sun to the surface.
fn caustics(p: vec2<f32>) -> f32 {
    let x = drift(p, vec2<f32>(17.0, 23.0), 420.0, 0.0);
    let z = drift(p, vec2<f32>(-27.0, 14.0), -510.0, 0.0);
    let left = 1.1 * z - 1.3 * x;
    let right = 1.1 * z + 1.3 * x;
    let a = drift(p, vec2<f32>(41.0, 19.0), 360.0, right)
        + drift(p, vec2<f32>(-23.0, 43.0), -430.0, left)
        + drift(p, vec2<f32>(-29.0, -37.0), 300.0, left);
    let b = drift(p, vec2<f32>(37.0, -29.0), -330.0, right + 1.7)
        + drift(p, vec2<f32>(47.0, 24.0), 400.0, right + 1.7)
        + drift(p, vec2<f32>(-11.0, -53.0), 280.0, left + 1.7);
    let line = max(1.0 - 0.7 * min(abs(a), abs(b)), 0.0);
    let knot = max(1.0 - sqrt(0.5 * (a * a + b * b)), 0.0);
    return 0.6 * line * line * line * line + 0.7 * knot * knot - 0.22;
}
