//! Heat haze and the view under water (`heatHaze`, round 2, T3): bends the
//! finished world over lava and fire, and below the water's surface, after
//! the air's light and before smoothing. It must copy the HDR image before
//! drawing it bent, since a pass can't read its own target.
//!
//! It draws nothing yet: `draw` records no pass and [`PASSES`] is 0. Its
//! shader is `shaders/haze.wgsl`; give it `pub(super) const WGSL` and a line in
//! `stage_shaders_parse_and_validate` when it gets code.

use super::super::{EXTRA_WATER, FrameParams, Globals};
use super::{Kit, Recording, Stage};

/// The passes `draw` records at most, for the GPU timer (`super::PASSES`).
pub(super) const PASSES: u32 = 0;

/// T3's inputs: flowing water, falls, the view under water, the lava
/// surface and heat haze. The app fills them in
/// `app/look.rs` (`FrameParams::look.water`).
#[derive(Clone, Debug, Default)]
pub struct Inputs {}

/// Fills this track's two `Globals::extra` slots from its inputs, for
/// an Enhanced view (`post::inputs`). Nothing yet.
pub(super) fn track_inputs(p: &FrameParams, globals: &mut Globals) {
    let Inputs {} = &p.look.water;
    let _slots = globals.extra_slots(EXTRA_WATER);
}

pub(super) struct Haze {}

impl Haze {
    pub fn new(_kit: &Kit) -> Self {
        Self {}
    }

    /// Drop the view-sized images and keep the pipelines.
    pub fn release(&mut self) {}

    pub fn draw(&mut self, _encoder: &mut Recording, _stage: &Stage<'_>) {}
}
