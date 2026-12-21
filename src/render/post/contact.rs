//! Contact shadows (`contactShadows`, round 2, T8): short, sharp shadows
//! where small things meet surfaces, marched through the opaque depth
//! toward the sun. Runs after ambient occlusion, before the colour copy, so
//! it may read only the depth copy (`scene_depth`): `scene_image` still
//! holds an older frame. Multiplies into the HDR image.
//!
//! It draws nothing yet: `draw` records no pass and [`PASSES`] is 0. Its
//! shader is `shaders/contact.wgsl`; give it `pub(super) const WGSL` and a line in
//! `stage_shaders_parse_and_validate` when it gets code.

use super::super::{EXTRA_SHADOWS, FrameParams, Globals, sun};
use super::{Kit, Recording, Stage};

/// The passes `draw` records at most, for the GPU timer (`super::PASSES`).
pub(super) const PASSES: u32 = 0;

/// T8's inputs: contact shadows, coloured shadows and moonlight by the
/// moon's phase. The app fills them in
/// `app/look.rs` (`FrameParams::look.shadows`).
#[derive(Clone, Debug, Default)]
pub struct Inputs {
    /// The moon's phase, 0 (full) to 7, as Java counts it from the day:
    /// `day_count.rem_euclid(8)`. Moon shadows follow it
    /// ([`sun::moon_light`]).
    pub moon_phase: u8,
}

/// Fills this track's two `Globals::extra` slots from its inputs, for
/// an Enhanced view (`post::inputs`): x of the first is how brightly the
/// moon lights the world, 0 to 1, and y its phase.
pub(super) fn track_inputs(p: &FrameParams, globals: &mut Globals) {
    *globals.extra_slots(EXTRA_SHADOWS) = slots(&p.look.shadows);
}

fn slots(inputs: &Inputs) -> [[f32; 4]; 2] {
    let phase = inputs.moon_phase % 8;
    [[sun::moon_light(phase), f32::from(phase), 0.0, 0.0], [0.0; 4]]
}

pub(super) struct Contact {}

impl Contact {
    pub fn new(_kit: &Kit) -> Self {
        Self {}
    }

    /// Drop the view-sized images and keep the pipelines.
    pub fn release(&mut self) {}

    pub fn draw(&mut self, _encoder: &mut Recording, _stage: &Stage<'_>) {}
}

#[cfg(test)]
mod tests {
    /// The moon's light and phase reach the shaders in this track's slots.
    #[test]
    fn the_slots_hold_the_moons_light_and_phase() {
        let slots = |moon_phase| super::slots(&super::Inputs { moon_phase });
        assert_eq!(slots(0), [[1.0, 0.0, 0.0, 0.0], [0.0; 4]]);
        assert_eq!(slots(12)[0], [super::sun::moon_light(4), 4.0, 0.0, 0.0]);
        assert!(slots(4)[0][0] < 0.1);
        assert_eq!(super::super::super::look::Look::default().shadows.moon_phase, 0, "a full moon until the app says");
    }
}
