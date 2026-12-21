// The HDR image's alpha from the opaque world pass (round 2, T2;
// docs/graphics.md): how a pixel mirrors the view, for screen reflections,
// and how much of its light is direct sun, for contact and coloured
// shadows, which read it from the opaque copy (`scene_image`). Every
// fragment the opaque pass keeps writes `material_alpha`: terrain (`shaded`
// in chunk.wgsl), actors (entity.wgsl's `fs_main`), block models and hands
// (block_model.wgsl's `fs_main`), solid particles and the sky.
//
// 1.0 is plain: nothing to reflect, no sun to take away. Otherwise the
// alpha is 2 + a code, a whole number up to 2045 (an f16 holds whole
// numbers exactly to 2048). Bits 0 to 5 are T2's material, bits 6 to 9 the
// sun share, 0 to 15, and bit 10 is reserved.
//
// It must stay 1.0 in Classic, on a device without the effects, in the
// inventory portrait (whose alpha is its coverage) and for entity.wgsl's
// blended actors (whose alpha is a blend factor), so a code is written only
// in the world pass (g.shadows.w is 0) of an Enhanced view with screen
// reflections, contact shadows or coloured shadows on.
//
// `mirror` is the share of light the surface reflects, 0 to 1, and `rough`
// how far it spreads it, 0 sharp to 1 dull. `sun` is the share of the
// pixel's light that comes straight from the sun or moon past the sun
// maps' shadow (`sun_share` in sun.wgsl), 0 to 1.
fn material_alpha(mirror: f32, rough: f32, sun: f32) -> f32 {
    let wanted = g.levels.x > 0.0 || g.switches.z > 0.0 || g.switches.w > 0.0;
    if !wanted || g.shadows.w != 0.0 { return 1.0; }
    let share = u32(round(clamp(sun, 0.0, 1.0) * 15.0));
    return 2.0 + f32(share << 6u);
}

// The code in an opaque alpha, 0 for a plain pixel.
fn material_code(alpha: f32) -> u32 {
    if alpha < 1.5 { return 0u; }
    return u32(round(alpha - 2.0));
}

// The sun share an opaque alpha holds, 0 to 1.
fn material_sun(alpha: f32) -> f32 {
    return f32((material_code(alpha) >> 6u) & 15u) / 15.0;
}
