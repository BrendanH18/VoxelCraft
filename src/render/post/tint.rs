//! Coloured shadows (`coloredShadows`, round 2, T8): sunlight that passed
//! through stained glass, ice and other clear blocks takes their colour.
//! Runs after ambient occlusion and before contact shadows, which take
//! account of it, and reads each pixel's sun share from the early copy of
//! the opaque colour's alpha (`material_sun`). Multiplies into the HDR
//! image. Needs the sun maps: render/sun.rs draws the view's tint map over
//! the nearest map's square, and this reads it (shaders/tint.wgsl).
//!
//! Two passes. The tint map, the nearest map's size (1280 texels square
//! at Medium, 1536 at High, a 16-bit float each), is drawn only when the
//! nearest map's grid moves or the translucent terrain in it changes, from
//! the faces of that terrain turned to the light. Then one pass at full
//! size: two reads of the opaque copies and four of the tint map a pixel.
//! Pixels with no direct light, the sky and everything past the nearest
//! map's 37 blocks stop after two reads.

use super::{FORMAT, Kit, Phase, Recording, Stage, contact};

/// The passes `draw` and the tint map record at most, for the GPU timer
/// (`super::PASSES`).
pub(super) const PASSES: u32 = 2;

pub(super) struct Tint {
    /// Made for the first view with sun maps: a device without comparison
    /// samplers has none and couldn't compile sun.wgsl.
    pipeline: Option<wgpu::RenderPipeline>,
    /// Each view's tint map in group 1, by the map's name.
    groups: Vec<Option<(u64, wgpu::BindGroup)>>,
}

impl Tint {
    pub fn new(_kit: &Kit) -> Self {
        Self { pipeline: None, groups: Vec::new() }
    }

    /// Drop the view-sized images and keep the pipelines.
    pub fn release(&mut self, closed: super::ClosedViews) {
        closed.release(&mut self.groups);
    }

    /// The view's tint map in group 1, as both of fullscreen.wgsl's images.
    pub fn group(&mut self, kit: &Kit, slot: usize, (id, map): (u64, &wgpu::TextureView)) -> &wgpu::BindGroup {
        if self.groups.len() <= slot {
            self.groups.resize_with(slot + 1, || None);
        }
        let group = &mut self.groups[slot];
        if group.as_ref().is_none_or(|(named, _)| *named != id) {
            *group = Some((id, kit.bind(map, map)));
        }
        &group.as_ref().unwrap().1
    }

    pub fn draw(&mut self, encoder: &mut Recording, stage: &Stage<'_>, map: (u64, &wgpu::TextureView)) {
        if self.pipeline.is_none() {
            let pipeline =
                stage.kit.pipeline("coloured shadows", contact::WGSL, "fs_tint", FORMAT, Some(contact::multiply()));
            self.pipeline = Some(pipeline);
        }
        let group = self.group(stage.kit, stage.slot, map).clone();
        let mut pass = stage.pass(encoder, Phase::Tint, stage.color, wgpu::LoadOp::Load);
        pass.set_bind_group(1, &group, &[]);
        pass.set_pipeline(self.pipeline.as_ref().unwrap());
        pass.draw(0..3, 0..1);
    }
}
