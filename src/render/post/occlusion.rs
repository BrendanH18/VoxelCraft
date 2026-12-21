//! Ambient occlusion from the opaque depth, multiplied into the HDR image
//! before anything translucent draws. Leaves the sky (depth 0) alone, and
//! whatever is brighter than the display.
//!
//! Three passes: the search and a 4 × 4 average at half size, then a
//! depth-aware upsample. Medium reads the depth 12 times a half-size pixel
//! in two directions, High 30 times in three. With the 10 reads for the
//! surface's slope and colour, the average and the upsample, that is about
//! 12 reads for each pixel of the view at Medium and 16 at High.

use super::{FORMAT, Kit, Phase, Recording, Stage};

pub(super) const WGSL: &str = view_shader!("passes", "scene", "fullscreen", "occlusion");
/// The search, the average and the upsample.
pub(super) const PASSES: u32 = 3;

/// One view's half-size images: what the search found, then its average.
struct Images {
    found: wgpu::TextureView,
    soft: wgpu::TextureView,
    size: [u32; 2],
}

pub(super) struct Occlusion {
    search: wgpu::RenderPipeline,
    soften: wgpu::RenderPipeline,
    apply: wgpu::RenderPipeline,
    views: Vec<Images>,
}

impl Occlusion {
    pub fn new(kit: &Kit) -> Self {
        let keep = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let multiply = wgpu::BlendState {
            color: wgpu::BlendComponent { dst_factor: wgpu::BlendFactor::Src, ..keep },
            alpha: keep,
        };
        Self {
            search: kit.pipeline("occlusion", WGSL, "fs_occlusion", FORMAT, None),
            soften: kit.pipeline("occlusion average", WGSL, "fs_soften", FORMAT, None),
            apply: kit.pipeline("occlusion over the world", WGSL, "fs_apply", FORMAT, Some(multiply)),
            views: Vec::new(),
        }
    }

    pub fn release(&mut self) {
        self.views.clear();
    }

    pub fn draw(&mut self, encoder: &mut Recording, stage: &Stage<'_>) {
        // Rounded up, so an odd last row or column has a texel of its own.
        let size = stage.size.map(|v| v.div_ceil(2));
        let make = || Images {
            found: stage.kit.image("occlusion", size, FORMAT),
            soft: stage.kit.image("occlusion average", size, FORMAT),
            size,
        };
        if stage.slot >= self.views.len() {
            self.views.push(make());
        } else if self.views[stage.slot].size != size {
            self.views[stage.slot] = make();
        }
        let images = &self.views[stage.slot];
        let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        for (pipeline, input, target, load) in [
            (&self.search, stage.color, &images.found, clear),
            (&self.soften, &images.found, &images.soft, clear),
            (&self.apply, &images.soft, stage.color, wgpu::LoadOp::Load),
        ] {
            let images = stage.kit.bind(input, input);
            let mut pass = stage.pass(encoder, Phase::Occlusion, target, load);
            pass.set_bind_group(1, &images, &[]);
            pass.set_pipeline(pipeline);
            pass.draw(0..3, 0..1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::WGSL;
    use glam::Vec3;
    use std::f32::consts::{FRAC_PI_2, PI};

    /// `fs_occlusion`'s search from a floor, seen from `view`, with a wall
    /// rising from the point itself when `wall` is set.
    fn open(view: Vec3, wall: bool) -> f32 {
        const SLICES: usize = 64;
        let normal = Vec3::Y;
        let right = view.any_orthonormal_vector();
        let up = view.cross(right);
        let mut open = 0.0;
        for i in 0..SLICES {
            let angle = (i as f32 + 0.5) * PI / SLICES as f32;
            let tangent = right * angle.cos() + up * angle.sin();
            let axis = tangent.cross(view).normalize();
            let within = normal - axis * normal.dot(axis);
            let weight = within.length().max(1e-4);
            let lean = (within.dot(view) / weight).clamp(-1.0, 1.0).acos() * tangent.dot(within).signum();
            let mut level = [(lean + FRAC_PI_2).cos(), (lean - FRAC_PI_2).cos()];
            for (side, level) in level.iter_mut().enumerate().filter(|_| wall) {
                let outward = if side == 0 { tangent } else { -tangent };
                // The first direction from the view down to the floor that
                // runs into the wall at x = 0.
                let hit = (1..2000)
                    .map(|k| k as f32 * PI / 2000.0)
                    .find(|h| (view * h.cos() + outward * h.sin()).x < 0.0)
                    .filter(|h| (view * h.cos() + outward * h.sin()).y > 0.0);
                *level = hit.map_or(*level, |h| level.max(h.cos()));
            }
            let low = lean + (-level[1].acos() - lean).max(-FRAC_PI_2);
            let top = lean + (level[0].acos() - lean).min(FRAC_PI_2);
            let part = (2.0 * lean.cos() + 2.0 * (low + top) * lean.sin()
                - (2.0 * low - lean).cos()
                - (2.0 * top - lean).cos())
                / 4.0;
            open += weight * part;
        }
        open / SLICES as f32
    }

    /// Open ground is never shaded, and the foot of a wall is half closed,
    /// from any angle: the shade doesn't change as the camera moves.
    #[test]
    fn shade_depends_on_the_surroundings_alone() {
        for part in [
            "2.0 * cos(lean) + 2.0 * (low + top) * sin(lean) - cos(2.0 * low - lean) - cos(2.0 * top - lean)",
            "lean + max(-arc_cosine(level.y) - lean, -HALF_PI)",
            "lean + min(arc_cosine(level.x) - lean, HALF_PI)",
        ] {
            assert!(WGSL.contains(part), "{part}");
        }
        for view in [Vec3::Y, Vec3::new(0.3, 1.0, 0.2), Vec3::new(0.8, 0.6, 0.5), Vec3::new(1.0, 0.15, 0.1)] {
            let view = view.normalize();
            assert!((open(view, false) - 1.0).abs() < 0.01, "open ground from {view}");
            assert!((open(view, true) - 0.5).abs() < 0.01, "a wall's foot from {view}");
        }
    }

    /// A 4 × 4 tile holds sixteen directions, each with one of four
    /// distances, so `fs_soften`'s average of any tile is the same pattern.
    #[test]
    fn a_tile_looks_in_every_direction_once() {
        assert!(WGSL.contains("(((cell.x + cell.y) & 3) << 2u) + (cell.x & 3)"));
        for corner in [(0, 0), (1, 0), (2, 3), (7, 5)] {
            let mut turns: Vec<i32> = (0..16)
                .map(|i| (corner.0 + i % 4, corner.1 + i / 4))
                .map(|(x, y)| (((x + y) & 3) << 2) + (x & 3))
                .collect();
            turns.sort_unstable();
            assert!(turns.into_iter().eq(0..16));
        }
    }
}
