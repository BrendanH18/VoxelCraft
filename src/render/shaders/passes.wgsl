
// Globals.shadows.w, set by render::view.
const PASS_CASTER: f32 = 1.0;
const PASS_REFLECTION: f32 = 2.0;
const PASS_PORTRAIT: f32 = 3.0;

// Linear filter, clamped to the edge. Every view binds it.
@group(0) @binding(5) var mirror_read: sampler;
