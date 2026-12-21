//! Contact shadows (`contactShadows`, round 2, T8): short, sharp shadows
//! where small things meet surfaces, marched through the opaque depth
//! toward the sun. Runs after ambient occlusion, before the colour copy, so
//! it may read only the depth copy (`scene_depth`): `scene_image` still
//! holds an older frame. Multiplies into the HDR image.
//!
//! It draws nothing yet: `draw` records no pass and [`PASSES`] is 0. Its
//! shader is `shaders/contact.wgsl`; give it `pub(super) const WGSL` and a line in
//! `stage_shaders_parse_and_validate` when it gets code.

use super::super::{EXTRA_SHADOWS, FrameParams, Globals};
use super::{Kit, Recording, Stage};

/// The passes `draw` records at most, for the GPU timer (`super::PASSES`).
pub(super) const PASSES: u32 = 0;

/// T8's inputs: contact shadows, coloured shadows and moonlight by the
/// moon's phase. The app fills them in
/// `app/look.rs` (`FrameParams::look.shadows`).
#[derive(Clone, Debug, Default)]
pub struct Inputs {}

/// Fills this track's two `Globals::extra` slots from its inputs, for
/// an Enhanced view (`post::inputs`). Nothing yet.
pub(super) fn track_inputs(p: &FrameParams, globals: &mut Globals) {
    let Inputs {} = &p.look.shadows;
    let _slots = globals.extra_slots(EXTRA_SHADOWS);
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
