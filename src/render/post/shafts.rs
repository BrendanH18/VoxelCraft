//! Sun and moon light in the air: march the sun maps up to the opaque depth
//! and add the result to the HDR image.
//!
//! Four passes. The march runs at half size, 12 steps on Medium and 24 on
//! High, with two map taps a step. Its start is staggered over 4 x 4 pixels,
//! which two blur passes of five reads each average away again. The last
//! pass takes four reads a full-size pixel to bring the light up to size
//! without carrying it over the edge of anything nearer.

use super::{Kit, Phase, Recording, Stage};

pub(super) const WGSL: &str = view_shader!("passes", "scene", "fullscreen", "sun", "shafts");
/// The march, two blurs and the add.
pub(super) const PASSES: u32 = 4;

/// Light, and the distance it was gathered over.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;

struct Images {
    size: [u32; 2],
    /// The march and the second blur draw into the first, the other blur
    /// into the second.
    views: [wgpu::TextureView; 2],
    read: [wgpu::BindGroup; 2],
}

struct Pipelines {
    /// March, blur across, blur down.
    halves: [wgpu::RenderPipeline; 3],
    add: wgpu::RenderPipeline,
}

impl Pipelines {
    fn new(kit: &Kit) -> Self {
        let add = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let blend = Some(wgpu::BlendState { color: add, alpha: add });
        Self {
            halves: ["fs_march", "fs_across", "fs_down"].map(|fs| kit.pipeline("shafts", WGSL, fs, FORMAT, None)),
            add: kit.pipeline("shafts", WGSL, "fs_add", super::FORMAT, blend),
        }
    }
}

pub(super) struct Shafts {
    /// Made for the first view with sun maps. A device without comparison
    /// samplers has none and couldn't compile these.
    pipelines: Option<Pipelines>,
    /// The march reads no image, but the layout has two.
    none: wgpu::BindGroup,
    unused: wgpu::TextureView,
    views: Vec<Option<Images>>,
}

impl Shafts {
    pub fn new(kit: &Kit) -> Self {
        let unused = kit.image("no shafts", [1, 1], FORMAT);
        Self { pipelines: None, none: kit.bind(&unused, &unused), unused, views: Vec::new() }
    }

    pub fn release(&mut self, closed: super::ClosedViews) {
        closed.release(&mut self.views);
    }

    pub fn draw(&mut self, encoder: &mut Recording, stage: &Stage<'_>) {
        if self.views.len() <= stage.slot {
            self.views.resize_with(stage.slot + 1, || None);
        }
        let size = half(stage.size);
        let images = &mut self.views[stage.slot];
        if images.as_ref().is_none_or(|i| i.size != size) {
            let views = ["shafts", "shafts, blurred"].map(|label| stage.kit.image(label, size, FORMAT));
            let read = [0, 1].map(|i| stage.kit.bind(&views[i], &self.unused));
            *images = Some(Images { size, views, read });
        }
        let Images { views, read, .. } = images.as_ref().unwrap();
        let pipelines = self.pipelines.get_or_insert_with(|| Pipelines::new(stage.kit));
        let steps = [(&self.none, &views[0]), (&read[0], &views[1]), (&read[1], &views[0])];
        for (pipeline, (from, to)) in pipelines.halves.iter().zip(steps) {
            let mut pass = stage.pass(encoder, Phase::Shafts, to, wgpu::LoadOp::Clear(wgpu::Color::BLACK));
            pass.set_bind_group(1, from, &[]);
            pass.set_pipeline(pipeline);
            pass.draw(0..3, 0..1);
        }
        let mut pass = stage.pass(encoder, Phase::Shafts, stage.color, wgpu::LoadOp::Load);
        pass.set_bind_group(1, &read[0], &[]);
        pass.set_pipeline(&pipelines.add);
        pass.draw(0..3, 0..1);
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
        assert_eq!(half([1280, 720]), [640, 360]);
        assert_eq!(half([1281, 1]), [641, 1]);
    }

    /// The two blur passes weigh each place in the order's period alike, so
    /// the stagger can't show as a pattern.
    #[test]
    fn the_blur_averages_the_stagger_away() {
        // `order` in shafts.wgsl.
        let order = |x: u32, y: u32| {
            let d = x ^ y;
            ((d & 1) << 3) | ((y & 1) << 2) | (d & 2) | (y >> 1)
        };
        let mut seen: Vec<_> = (0..16).map(|i| order(i & 3, i >> 2)).collect();
        seen.sort_unstable();
        assert_eq!(seen, (0..16).collect::<Vec<_>>());
        let weights = [(-2, 0.5), (-1, 1.0), (0, 1.0), (1, 1.0), (2, 0.5)];
        for start in 0..16 {
            let mut sum = 0.0;
            for (dx, a) in weights {
                for (dy, b) in weights {
                    let [x, y] = [start % 4 + dx, start / 4 + dy].map(|n: i32| n.rem_euclid(4) as u32);
                    sum += a * b * f64::from(order(x, y));
                }
            }
            assert_eq!(sum / 16.0, 7.5);
        }
    }
}
