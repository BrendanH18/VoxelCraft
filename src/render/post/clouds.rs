//! Volumetric clouds (`volumetricClouds`, round 2, T4): clouds with depth,
//! as one full-screen pass right after the translucent world, which still
//! draws the flat layer (`render/clouds.rs`). Reads the depth copy and
//! blends over the HDR image.
//!
//! It draws nothing yet: `draw` records no pass and [`PASSES`] is 0. Its
//! shader is `shaders/volumetric_clouds.wgsl`; give it `pub(super) const WGSL` and a line in
//! `stage_shaders_parse_and_validate` when it gets code.

use super::super::{EXTRA_SKY, FrameParams, Globals};
use super::{Kit, Recording, Stage};

/// The passes `draw` records at most, for the GPU timer (`super::PASSES`).
pub(super) const PASSES: u32 = 0;

/// T4's inputs: volumetric clouds, rainbows, shooting stars, the moon's
/// phase and lightning in the clouds. The app fills them in
/// `app/look.rs` (`FrameParams::look.sky`).
#[derive(Clone, Debug, Default)]
pub struct Inputs {}

/// Fills this track's two `Globals::extra` slots from its inputs, for
/// an Enhanced view (`post::inputs`). Nothing yet.
pub(super) fn track_inputs(p: &FrameParams, globals: &mut Globals) {
    let Inputs {} = &p.look.sky;
    let _slots = globals.extra_slots(EXTRA_SKY);
}

pub(super) struct Clouds {}

impl Clouds {
    pub fn new(_kit: &Kit) -> Self {
        Self {}
    }

    /// Drop the view-sized images and keep the pipelines.
    pub fn release(&mut self) {}

    pub fn draw(&mut self, _encoder: &mut Recording, _stage: &Stage<'_>) {}
}
