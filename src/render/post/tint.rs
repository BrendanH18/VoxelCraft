//! Coloured shadows (`coloredShadows`, round 2, T8): sunlight that passed
//! through stained glass, ice and other clear blocks takes their colour.
//! Runs after contact shadows, before the colour copy, so it may read only
//! the depth copy. Multiplies into the HDR image.
//!
//! It draws nothing yet: `draw` records no pass and [`PASSES`] is 0. Its
//! shader is `shaders/tint.wgsl`; give it `pub(super) const WGSL` and a line in
//! `stage_shaders_parse_and_validate` when it gets code.

use super::{Kit, Recording, Stage};

/// The passes `draw` records at most, for the GPU timer (`super::PASSES`).
pub(super) const PASSES: u32 = 0;

pub(super) struct Tint {}

impl Tint {
    pub fn new(_kit: &Kit) -> Self {
        Self {}
    }

    /// Drop the view-sized images and keep the pipelines.
    pub fn release(&mut self) {}

    pub fn draw(&mut self, _encoder: &mut Recording, _stage: &Stage<'_>) {}
}
