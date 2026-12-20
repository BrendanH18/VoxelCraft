//! Ambient occlusion from the opaque depth, multiplied into the HDR image
//! before anything translucent draws. Leave the sky (depth 0) alone.

use super::{Kit, Recording, Stage};

pub(super) const WGSL: &str = view_shader!("passes", "scene", "fullscreen", "occlusion");

pub(super) struct Occlusion;

impl Occlusion {
    pub fn new(_: &Kit) -> Self {
        Self
    }

    pub fn release(&mut self) {}

    pub fn draw(&mut self, _: &mut Recording, _: &Stage<'_>) {}
}
