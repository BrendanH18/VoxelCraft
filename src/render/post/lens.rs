//! Lens flare (`lensFlare`, round 2, T5): glare and rings from the sun and
//! bright lamps, after the exposure is measured and before the resolve.
//!
//! It draws nothing yet: `draw` records no pass and [`PASSES`] is 0. Its
//! shader is `shaders/lens.wgsl`; give it `pub(super) const WGSL` and a line in
//! `stage_shaders_parse_and_validate` when it gets code.

use super::{Kit, Recording, Stage};

/// The passes `draw` records at most, for the GPU timer (`super::PASSES`).
pub(super) const PASSES: u32 = 0;

pub(super) struct Lens {}

impl Lens {
    pub fn new(_kit: &Kit) -> Self {
        Self {}
    }

    /// Drop the view-sized images and keep the pipelines.
    pub fn release(&mut self) {}

    pub fn draw(&mut self, _encoder: &mut Recording, _stage: &Stage<'_>) {}
}
