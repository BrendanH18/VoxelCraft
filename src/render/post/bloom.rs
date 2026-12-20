//! The glow round bright light. Draws its own chain of smaller images and
//! gives the resolve the one to add.

use super::{Kit, Recording, Stage};

pub(super) const WGSL: &str = view_shader!("passes", "scene", "fullscreen", "bloom");

pub(super) struct Bloom;

impl Bloom {
    pub fn new(_: &Kit) -> Self {
        Self
    }

    pub fn release(&mut self) {}

    pub fn draw(&mut self, _: &mut Recording, _: &Stage<'_>) -> Option<&wgpu::TextureView> {
        None
    }
}
