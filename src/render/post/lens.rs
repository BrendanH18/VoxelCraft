//! Lens flare (`lensFlare`, round 2, T5): glare, a ring and ghosts from the
//! sun, or faintly the moon, and a very slight vignette.
//!
//! One pass of one pixel: how much of the disc shows, from 16 reads of the
//! opaque depth and the image over it, eased over a tenth of a second. Each
//! split-screen view keeps a pair and draws into one while reading the
//! other. The resolve draws the flare itself (`lens_flare` in lens.wgsl):
//! six ghosts, a glow, a ring and a starburst, worked out at each pixel with
//! no reads, and only while some of the disc shows.

use super::{FORMAT, Kit, Phase, Recording, Stage};

pub(super) const WGSL: &str = view_shader!("passes", "scene", "fullscreen", "camera", "lens");

/// The passes `draw` records at most, for the GPU timer (`super::PASSES`).
pub(super) const PASSES: u32 = 1;

struct View {
    states: [wgpu::TextureView; 2],
    /// The state drawn last.
    last: usize,
}

pub(super) struct Lens {
    seen: wgpu::RenderPipeline,
    views: Vec<Option<View>>,
}

impl Lens {
    pub fn new(kit: &Kit) -> Self {
        Self { seen: kit.pipeline("lens flare", WGSL, "fs_sun", FORMAT, None), views: Vec::new() }
    }

    /// Drop the images; the next view starts from what it sees.
    pub fn release(&mut self, closed: super::ClosedViews) {
        closed.release(&mut self.views);
    }

    /// How much of the sun or moon the view sees, for the resolve: a 1 x 1
    /// image.
    pub fn draw(&mut self, encoder: &mut Recording, stage: &Stage<'_>) -> &wgpu::TextureView {
        let view = super::view_images(
            &mut self.views,
            stage.slot,
            |_| true,
            || View { states: [0, 1].map(|_| stage.kit.image("lens flare", [1, 1], FORMAT)), last: 0 },
        );
        let next = 1 - view.last;
        let images = stage.kit.bind(stage.color, &view.states[view.last]);
        let mut pass =
            stage.pass(encoder, Phase::Lens, &view.states[next], wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
        pass.set_bind_group(1, &images, &[]);
        pass.set_pipeline(&self.seen);
        pass.draw(0..3, 0..1);
        drop(pass);
        view.last = next;
        &view.states[next]
    }
}
