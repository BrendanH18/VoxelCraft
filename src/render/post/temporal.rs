//! Temporal smoothing (`temporalSmoothing`, round 2, T1) and Render Scale's
//! upscaling: each view's history, reprojected with `Globals::prev_view_proj`,
//! after Edge Smoothing's place in the order. While it is on, Edge
//! Smoothing's filter is to be skipped (see `draw_effects`).
//!
//! It draws nothing yet: `draw` records no pass and [`PASSES`] is 0. Its
//! shader is `shaders/temporal.wgsl`; give it `pub(super) const WGSL` and a line in
//! `stage_shaders_parse_and_validate` when it gets code.

use super::super::{EXTRA_TEMPORAL, FrameParams, Globals};
use super::{Kit, Recording, Stage};

/// The passes `draw` records at most, for the GPU timer (`super::PASSES`).
pub(super) const PASSES: u32 = 0;

/// T1's inputs: temporal smoothing, Render Scale and motion blur. The app fills them in
/// `app/look.rs` (`FrameParams::look.temporal`).
#[derive(Clone, Debug, Default)]
pub struct Inputs {}

/// Fills this track's two `Globals::extra` slots from its inputs, for
/// an Enhanced view (`post::inputs`). Nothing yet.
pub(super) fn track_inputs(p: &FrameParams, globals: &mut Globals) {
    let Inputs {} = &p.look.temporal;
    let _slots = globals.extra_slots(EXTRA_TEMPORAL);
}

pub(super) struct Temporal {}

impl Temporal {
    pub fn new(_kit: &Kit) -> Self {
        Self {}
    }

    /// Drop the view-sized images and keep the pipelines.
    pub fn release(&mut self) {}

    pub fn draw(&mut self, _encoder: &mut Recording, _stage: &Stage<'_>) {}
}
