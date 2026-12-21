//! Eye adaptation (`eyeAdaptation`, round 2, T5): measures the view's
//! brightness after bloom and eases each view's exposure toward it, for the
//! resolve (`Globals::grade.x` is today's fixed exposure).
//!
//! It draws nothing yet: `draw` records no pass and [`PASSES`] is 0. Its
//! shader is `shaders/exposure.wgsl`; give it `pub(super) const WGSL` and a line in
//! `stage_shaders_parse_and_validate` when it gets code.

use super::super::{EXTRA_CAMERA, FrameParams, Globals};
use super::{Kit, Recording, Stage};

/// The passes `draw` records at most, for the GPU timer (`super::PASSES`).
pub(super) const PASSES: u32 = 0;

/// T5's inputs: eye adaptation, depth of field, lens flare and colour
/// grading. The app fills them in
/// `app/look.rs` (`FrameParams::look.camera`).
#[derive(Clone, Debug, Default)]
pub struct Inputs {}

/// Fills this track's two `Globals::extra` slots from its inputs, for
/// an Enhanced view (`post::inputs`). Nothing yet.
pub(super) fn track_inputs(p: &FrameParams, globals: &mut Globals) {
    let Inputs {} = &p.look.camera;
    let _slots = globals.extra_slots(EXTRA_CAMERA);
}

pub(super) struct Exposure {}

impl Exposure {
    pub fn new(_kit: &Kit) -> Self {
        Self {}
    }

    /// Drop the view-sized images and keep the pipelines.
    pub fn release(&mut self) {}

    pub fn draw(&mut self, _encoder: &mut Recording, _stage: &Stage<'_>) {}
}
