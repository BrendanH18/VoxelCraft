//! Motion blur (`motionBlur`, round 2, T1): blurs the world along the way
//! each pixel moved since the last frame, after depth of field and before
//! the hands, so neither they nor the interface blur.
//!
//! The way comes from the opaque depth and `Globals::prev_view_proj`, so
//! only the camera's own movement blurs: turning, walking, bobbing. Its
//! length is what the camera covers in half a frame at 60 FPS, whatever the
//! frame rate, up to 16 pixels at 1080 lines on Medium and 32 on High,
//! with 8 and 16 reads. A still or paused camera, a cut and a menu's blur
//! draw nothing: `post/temporal.rs` decides and fills the uniforms.

use super::{FORMAT, Kit, Phase, Recording, Stage};

pub(super) const WGSL: &str = view_shader!("passes", "scene", "fullscreen", "motion");
/// The blur, after a copy of the view's image.
pub(super) const PASSES: u32 = 1;

/// A copy of one view's image, which the blur reads.
struct Copied {
    image: wgpu::TextureView,
    size: [u32; 2],
}

pub(super) struct Motion {
    pipeline: Option<wgpu::RenderPipeline>,
    views: Vec<Option<Copied>>,
}

impl Motion {
    pub fn new(_kit: &Kit) -> Self {
        Self { pipeline: None, views: Vec::new() }
    }

    /// Drop the view-sized images and keep the pipelines.
    pub fn release(&mut self, closed: super::ClosedViews) {
        closed.release(&mut self.views);
    }

    pub fn draw(&mut self, encoder: &mut Recording, stage: &Stage<'_>) {
        if self.views.len() <= stage.slot {
            self.views.resize_with(stage.slot + 1, || None);
        }
        let copy = &mut self.views[stage.slot];
        if copy.as_ref().is_none_or(|c| c.size != stage.size) {
            *copy = Some(Copied { image: stage.kit.image("motion blur", stage.size, FORMAT), size: stage.size });
        }
        let copy = &copy.as_ref().unwrap().image;
        super::copy(encoder, stage.color, copy);
        let pipeline =
            self.pipeline.get_or_insert_with(|| stage.kit.pipeline("motion blur", WGSL, "fs_motion", FORMAT, None));
        let group = stage.kit.bind(copy, copy);
        let mut pass = stage.pass(encoder, Phase::Motion, stage.color, wgpu::LoadOp::Load);
        pass.set_bind_group(1, &group, &[]);
        pass.set_pipeline(pipeline);
        pass.draw(0..3, 0..1);
    }
}
