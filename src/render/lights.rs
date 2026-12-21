//! Dynamic lights, volumetric fog, lamp halos and particles (round 2, T6).
//!
//! Dynamic lights (`dynamicLights`) are up to [`MAX`] lights near the
//! camera, such as a held torch, dropped light sources, lamps and fire. The
//! world shaders add them where they apply block light, through
//! `dynamic_light` in lights.wgsl (lights_off.wgsl on devices without the
//! effects). Their positions and colours go in `Globals::lights`.
//!
//! Nothing yet: `dynamic_light` gives no light and the lights stay zero.
//! Volumetric fog's stage is `post/mist.rs`.

use super::{EXTRA_LIGHT, FrameParams, Globals};

/// The lights `Globals::lights` holds, two vec4s each: the position
/// relative to the camera and the radius in blocks, then the linear colour
/// and the intensity. `MAX_LIGHTS` in globals.wgsl.
pub(super) const MAX: usize = 8;

/// T6's inputs: dynamic lights, volumetric fog and lamp halos, and
/// particles. The app fills them in `app/look.rs`
/// (`FrameParams::look.lights`).
#[derive(Clone, Debug, Default)]
pub struct Inputs {}

/// Fills this track's two `Globals::extra` slots and `Globals::lights`
/// from its inputs, for an Enhanced view (`post::inputs`). Nothing yet.
pub(super) fn track_inputs(p: &FrameParams, globals: &mut Globals) {
    let Inputs {} = &p.look.lights;
    let _slots = globals.extra_slots(EXTRA_LIGHT);
}
