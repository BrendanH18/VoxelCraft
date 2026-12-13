//! Coverage-preserving terrain mips. Compute box filters from the unmodified
//! previous level. Only adjust the copy for the GPU. Otherwise an early
//! decision about a one-pixel twig propagates all the way down the chain.

use super::{Rgba, tex};
use crate::mesh::material::Coverage;
use std::sync::LazyLock;

#[derive(Clone, Copy, Default)]
pub(super) struct Policy {
    cutout: bool,
    frame: bool,
    linear: bool,
    covered: usize,
}

impl Policy {
    pub(super) fn new(layer: u16, built_in: bool, pixels: &[Rgba]) -> Self {
        // Fire 1 is a packed height field. Its bytes are data, not radiance.
        if layer >= tex::ITEM_BASE || (tex::FIRE_1..tex::FIRE_1_END).contains(&layer) {
            return Self::default();
        }
        let alpha = Coverage::pixels(pixels);
        let continuous =
            matches!(layer, tex::WATER | tex::ICE | tex::PORTAL | tex::HONEY_TOP | tex::HONEY_BOTTOM | tex::HONEY_SIDE)
                || (tex::STAINED_GLASS..tex::STAINED_GLASS + 16).contains(&layer);
        let cutout = alpha == Coverage::Cutout && !continuous;
        Self {
            cutout,
            frame: built_in && layer == tex::GLASS,
            linear: cutout || continuous || alpha == Coverage::Blend,
            covered: if cutout { pixels.iter().filter(|p| p[3] >= 128).count() } else { 0 },
        }
    }

    /// Average in linear light at an alpha edge. Transparent black carries
    /// zero weight. Keep exact byte averages for masks and legacy opaque art.
    pub(super) fn downsample(self, px: [Rgba; 4]) -> Rgba {
        let a: u32 = px.iter().map(|p| u32::from(p[3])).sum();
        if a == 0 {
            return [0; 4];
        }
        let mut out = [0u8; 4];
        for (c, o) in out.iter_mut().take(3).enumerate() {
            if self.linear {
                let w: u32 = px.iter().map(|p| DECODE[p[c] as usize] * u32::from(p[3])).sum();
                *o = ENCODE[((w + a / 2) / a) as usize];
            } else {
                let w: u32 = px.iter().map(|p| u32::from(p[c]) * u32::from(p[3])).sum();
                *o = (w / a) as u8;
            }
        }
        out[3] = (a / 4) as u8;
        out
    }

    pub(super) fn finish(self, full: usize, side: usize, rgba: &mut [u8], order: &mut Vec<usize>) {
        if !self.cutout {
            return;
        }
        // At one texel only the majority survives. A distant leaf canopy
        // remains a silhouette, while an isolated blade fades out.
        let area = full * full;
        let target = (self.covered * side * side + area / 2) / area;
        order.clear();
        order.extend((0..side * side).filter(|i| rgba[i * 4 + 3] != 0));
        // Ties on the original clear frame favour its top and left edge.
        // This gives a connected grid at 8x8 and corner glints at 4x4.
        // For other art disperse ties over the tile rather than erasing rows.
        order.sort_unstable_by_key(|&i| {
            let (x, y) = (i % side, i / side);
            let line = self.frame && (x == 0 || y == 0);
            let coverage = rgba[i * 4 + 3];
            let spread = (i as u32).wrapping_mul(0x9E37_79B9);
            (std::cmp::Reverse(coverage), !line, spread)
        });
        // Leave some headroom on both sides of the alpha test for trilinear
        // interpolation, retaining the strength of already solid texels.
        for (rank, &i) in order.iter().enumerate() {
            let alpha = &mut rgba[i * 4 + 3];
            *alpha = if rank < target { (*alpha).max(176) } else { (*alpha).min(80) };
        }
    }
}

const MAX: usize = 4095;
static DECODE: LazyLock<[u32; 256]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let v = i as f32 / 255.0;
        let linear = if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        (linear * MAX as f32).round() as u32
    })
});
static ENCODE: LazyLock<[u8; MAX + 1]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let v = i as f32 / MAX as f32;
        let srgb = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (srgb * 255.0).round() as u8
    })
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::textures::layer_mips;

    fn counts(layer: u16) -> Vec<usize> {
        layer_mips(layer, None, 16)
            .iter()
            .map(|m| m.as_chunks::<4>().0.iter().filter(|p| p[3] >= 128).count())
            .collect()
    }

    #[test]
    fn the_distance_tiles_retain_the_original_coverage_to_the_nearest_texel() {
        for layer in [
            tex::GLASS,
            tex::LEAVES,
            tex::BIRCH_LEAVES,
            tex::TALL_GRASS,
            tex::POPPY,
            tex::DEAD_BUSH,
            tex::LADDER,
            tex::IRON_BARS,
        ] {
            let levels = counts(layer);
            println!("layer {layer}: {levels:?}");
            for (i, n) in levels.iter().enumerate() {
                let side = 16 >> i;
                assert_eq!(*n, (levels[0] * side * side + 128) / 256, "layer {layer} at {side}");
            }
        }
        assert_eq!(counts(tex::GLASS), [70, 18, 4, 1, 0]);
        assert_eq!(counts(tex::LEAVES), [228, 57, 14, 4, 1]);
    }

    #[test]
    fn blend_alpha_is_continuous_and_pack_frames_use_their_own_shape() {
        let pixels: Vec<Rgba> = (0..1024).map(|i| [80, 120, 180, if i % 2 == 0 { 20 } else { 80 }]).collect();
        let mips = layer_mips(tex::GLASS, Some(&pixels), 32);
        assert_eq!(mips[0], pixels.concat());
        for level in &mips[1..] {
            assert!(level.as_chunks::<4>().0.iter().all(|p| p[3] == 50));
        }
        let mask: Vec<Rgba> = (0..1024).map(|i| [90, 150, 168, if i % 32 < 8 { 255 } else { 0 }]).collect();
        let mips = layer_mips(tex::GLASS, Some(&mask), 32);
        for (i, level) in mips.iter().enumerate().take(4) {
            let side = 32 >> i;
            for (j, p) in level.as_chunks::<4>().0.iter().enumerate() {
                assert_eq!(p[3] >= 128, j % side < side / 4);
            }
        }
        let blend = layer_mips(tex::STAINED_GLASS, None, 16);
        assert!(blend.last().unwrap()[3] > 128 && blend.last().unwrap()[3] < 255);
    }

    #[test]
    fn filtered_edges_average_radiance_without_a_dark_fringe() {
        let policy = Policy::new(tex::LEAVES, true, &[[0; 4], [255; 4]]);
        let p = policy.downsample([[255; 4], [0, 0, 0, 255], [0; 4], [0; 4]]);
        assert_eq!(p, [188, 188, 188, 127]);
        assert_eq!(policy.downsample([[255; 4], [0; 4], [0; 4], [0; 4]]), [255, 255, 255, 63]);
    }
}
