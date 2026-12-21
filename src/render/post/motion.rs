//! Motion blur (`motionBlur`, round 2, T1): blurs the world along the way
//! each pixel moved since the last frame, after depth of field and before
//! the hands.
//!
//! It draws nothing yet: `draw` records no pass and [`PASSES`] is 0. Its
//! shader is `shaders/motion.wgsl`; give it `pub(super) const WGSL` and a line in
//! `stage_shaders_parse_and_validate` when it gets code.

use super::{Kit, Recording, Stage};

/// The passes `draw` records at most, for the GPU timer (`super::PASSES`).
pub(super) const PASSES: u32 = 0;

pub(super) struct Motion {}

impl Motion {
    pub fn new(_kit: &Kit) -> Self {
        Self {}
    }

    /// Drop the view-sized images and keep the pipelines.
    pub fn release(&mut self) {}

    pub fn draw(&mut self, _encoder: &mut Recording, _stage: &Stage<'_>) {}
}
