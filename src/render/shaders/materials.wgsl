// The HDR image's alpha from the opaque world pass (round 2, T2;
// docs/graphics.md): how a pixel mirrors the view, for screen reflections,
// which read it from the opaque copy (`scene_image`). Every fragment the
// opaque pass keeps writes `material_alpha`: terrain (`shaded` in
// chunk.wgsl), actors (entity.wgsl's `fs_main`), block models and hands
// (block_model.wgsl's `fs_main`), solid particles and the sky.
//
// 1.0 is plain: nothing to reflect. It must stay so. The same shaders draw
// in Classic, into the frame on a device without the effects, into the
// inventory portrait (whose alpha is its coverage) and, in entity.wgsl,
// the blended actors (whose alpha is a blend factor), so return exactly
// 1.0 unless g.levels.x > 0 and g.shadows.w is 0 (the world pass). T2
// defines the other values.
//
// `mirror` is the share of light the surface reflects, 0 to 1, and `rough`
// how far it spreads it, 0 sharp to 1 dull.
fn material_alpha(mirror: f32, rough: f32) -> f32 {
    return 1.0;
}
