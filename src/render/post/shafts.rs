//! Sun and moon light in the air: march the sun maps up to the opaque depth
//! and add the result to the HDR image.

use super::{Kit, Recording, Stage};

pub(super) const WGSL: &str = view_shader!("passes", "scene", "fullscreen", "sun", "shafts");

pub(super) struct Shafts;

impl Shafts {
    pub fn new(_: &Kit) -> Self {
        Self
    }

    pub fn release(&mut self) {}

    pub fn draw(&mut self, _: &mut Recording, _: &Stage<'_>) {}
}
