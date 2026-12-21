//! Depth of field (`depthOfField`, round 2, T5): blurs what lies far from
//! the distance the player looks at, before motion blur and the hands.
//!
//! Three passes. The focus (1 x 1) reads five depths at the middle of the
//! view and eases over a fifth of a second; each split-screen view keeps a
//! pair and draws into one while reading the other. The gather runs at half
//! size: 24 reads of the colour and the depth a pixel on Medium, in a disc,
//! and 56 on High, in a hexagon that favours bright reads, so lamps and the
//! sun open into bokeh. The merge blends the blur over the full-size image
//! by each pixel's own distance, with one depth read and one filtered
//! colour read. At 1080 lines Medium blurs up to 6.5 pixels and High 11.

use super::{FORMAT, Kit, Phase, Recording, Stage};

pub(super) const WGSL: &str = view_shader!("passes", "scene", "fullscreen", "camera", "focus");

/// The focus, the gather and the merge.
pub(super) const PASSES: u32 = 3;

struct View {
    /// The gather's half-size image.
    blur: wgpu::TextureView,
    size: [u32; 2],
    states: [wgpu::TextureView; 2],
    /// The state drawn last.
    last: usize,
}

pub(super) struct Focus {
    focus: wgpu::RenderPipeline,
    gather: wgpu::RenderPipeline,
    merge: wgpu::RenderPipeline,
    views: Vec<View>,
}

impl Focus {
    pub fn new(kit: &Kit) -> Self {
        // Over the view by the merge's alpha, keeping the view's own alpha.
        let over = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
        Self {
            focus: kit.pipeline("focus", WGSL, "fs_focus", FORMAT, None),
            gather: kit.pipeline("focus blur", WGSL, "fs_gather", FORMAT, None),
            merge: kit.pipeline("focus merge", WGSL, "fs_merge", FORMAT, Some(over)),
            views: Vec::new(),
        }
    }

    /// Drop the view-sized images and keep the pipelines.
    pub fn release(&mut self) {
        self.views.clear();
    }

    pub fn draw(&mut self, encoder: &mut Recording, stage: &Stage<'_>) {
        let size = half(stage.size);
        let make = || View {
            blur: stage.kit.image("focus blur", size, FORMAT),
            size,
            states: [0, 1].map(|_| stage.kit.image("focus", [1, 1], FORMAT)),
            last: 0,
        };
        if stage.slot >= self.views.len() {
            self.views.resize_with(stage.slot + 1, make);
        } else if self.views[stage.slot].size != size {
            // A new size keeps the focus.
            let view = &mut self.views[stage.slot];
            (view.blur, view.size) = (stage.kit.image("focus blur", size, FORMAT), size);
        }
        let view = &mut self.views[stage.slot];
        let next = 1 - view.last;
        let (last, now) = (&view.states[view.last], &view.states[next]);
        let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        for (pipeline, images, target, load) in [
            (&self.focus, stage.kit.bind(last, last), now, clear),
            (&self.gather, stage.kit.bind(stage.color, now), &view.blur, clear),
            (&self.merge, stage.kit.bind(&view.blur, now), stage.color, wgpu::LoadOp::Load),
        ] {
            let mut pass = stage.pass(encoder, Phase::Focus, target, load);
            pass.set_bind_group(1, &images, &[]);
            pass.set_pipeline(pipeline);
            pass.draw(0..3, 0..1);
        }
        view.last = next;
    }
}

/// Half of a view, with a column or row for an odd pixel.
fn half(size: [u32; 2]) -> [u32; 2] {
    size.map(|n| n.div_ceil(2).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_size_covers_every_pixel() {
        assert_eq!(half([1920, 1080]), [960, 540]);
        assert_eq!(half([1281, 1]), [641, 1]);
    }

    /// The gather's reads fill its disc evenly, nearest first, so a pixel
    /// with a little blur still has reads inside it, and High's hexagon
    /// stays inside the disc and reaches its corners.
    #[test]
    fn the_reads_fill_the_lens() {
        let golden = 2.399_963_2_f64;
        for (reads, name) in [(24, "READS_MEDIUM: u32 = 24u"), (56, "READS_HIGH: u32 = 56u")] {
            assert!(WGSL.contains(name));
            let radius = |i: u32| ((f64::from(i) + 0.5) / f64::from(reads)).sqrt();
            assert!((1..reads).all(|i| radius(i) > radius(i - 1)));
            // A blur of a quarter of the most still gathers a few reads.
            assert!((0..reads).filter(|&i| radius(i) < 0.25 + 0.5 / 6.5).count() >= 2);
            // Each quarter of the disc gets its share.
            let mut quarters = [0; 4];
            for i in 0..reads {
                let angle = (f64::from(i) * golden).rem_euclid(std::f64::consts::TAU);
                quarters[(angle / std::f64::consts::FRAC_PI_2) as usize] += 1;
            }
            assert!(quarters.iter().all(|&q| q >= reads / 4 - 2), "{quarters:?}");
        }
        assert!(WGSL.contains("const GOLDEN_ANGLE: f32 = 2.39996323;"));
        // `hexagon` in focus.wgsl.
        let hexagon = |angle: f64| {
            let sixth = std::f64::consts::FRAC_PI_3;
            let sector = angle - sixth * (angle / sixth).floor() - sixth / 2.0;
            (sixth / 2.0).cos() / sector.cos()
        };
        for step in 0..=360 {
            let h = hexagon(f64::from(step).to_radians());
            assert!((0.866..=1.0 + 1e-9).contains(&h), "{step}: {h}");
        }
        assert!((hexagon(0.0) - 1.0).abs() < 1e-9 && (hexagon(std::f64::consts::FRAC_PI_2) - 0.866).abs() < 1e-3);
    }
}
