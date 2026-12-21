//! Screen reflections (`screenReflections`, round 2, T2) on glossy opaque
//! blocks and wet ground. Runs right after the colour copy, before anything
//! translucent: it reads both copies, the material code the opaque pass
//! wrote in the colour copy's alpha (`materials.wgsl`), and adds to the HDR
//! image.
//!
//! It draws nothing yet: `draw` records no pass and [`PASSES`] is 0. Its
//! shader is `shaders/reflections.wgsl`; give it `pub(super) const WGSL` and a line in
//! `stage_shaders_parse_and_validate` when it gets code.

use super::super::{EXTRA_REFLECTIONS, FrameParams, Globals};
use super::{Kit, Recording, Stage};

/// The passes `draw` records at most, for the GPU timer (`super::PASSES`).
pub(super) const PASSES: u32 = 0;

/// T2's inputs: screen reflections. The app fills them in
/// `app/look.rs` (`FrameParams::look.reflections`).
#[derive(Clone, Debug, Default)]
pub struct Inputs {}

/// Fills this track's two `Globals::extra` slots from its inputs, for
/// an Enhanced view (`post::inputs`). Nothing yet.
pub(super) fn track_inputs(p: &FrameParams, globals: &mut Globals) {
    let Inputs {} = &p.look.reflections;
    let _slots = globals.extra_slots(EXTRA_REFLECTIONS);
}

pub(super) struct Reflections {}

impl Reflections {
    pub fn new(_kit: &Kit) -> Self {
        Self {}
    }

    /// Drop the view-sized images and keep the pipelines.
    pub fn release(&mut self) {}

    pub fn draw(&mut self, _encoder: &mut Recording, _stage: &Stage<'_>) {}
}
