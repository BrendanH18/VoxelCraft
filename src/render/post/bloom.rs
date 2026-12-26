//! The glow round bright light. Draws its own chain of smaller images and
//! gives the resolve the one to add.
//!
//! The largest image is half the view's size, so a pixel of the view pays
//! for a third of a pixel of the chain each way: about 4 reads down and 3
//! up, whatever the number of levels.

use super::{FORMAT, Kit, Phase, Quality, Recording, Stage};

pub(super) const WGSL: &str = view_shader!("passes", "scene", "fullscreen", "bloom");

/// The most images in a chain.
const LEVELS: u32 = 7;
/// A pass down to each image and one back up from all but the smallest.
pub(super) const PASSES: u32 = 2 * LEVELS - 1;

/// The chain's image sizes, largest first. The number of halvings follows
/// the view's height, so the glow covers the same part of the picture at
/// any resolution: at 1080 lines Medium has 5 levels and High 7.
fn chain([width, height]: [u32; 2], quality: Quality) -> Vec<[u32; 2]> {
    let smallest = if quality == Quality::High { 10 } else { 40 };
    let mut sizes = vec![[width.div_ceil(2), height.div_ceil(2)]];
    while (sizes.len() as u32) < LEVELS {
        let [w, h] = *sizes.last().unwrap();
        if h / 2 < smallest * 3 / 4 || w < 2 {
            break;
        }
        sizes.push([w.div_ceil(2), h.div_ceil(2)]);
    }
    sizes
}

struct View {
    images: Vec<wgpu::TextureView>,
    size: [u32; 2],
    quality: Quality,
}

pub(super) struct Bloom {
    bright: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    up: wgpu::RenderPipeline,
    views: Vec<Option<View>>,
}

impl Bloom {
    pub fn new(kit: &Kit) -> Self {
        Self {
            bright: kit.pipeline("bloom source", WGSL, "fs_bright", FORMAT, None),
            down: kit.pipeline("bloom down", WGSL, "fs_down", FORMAT, None),
            up: kit.pipeline("bloom up", WGSL, "fs_up", FORMAT, Some(wgpu::BlendState::ALPHA_BLENDING)),
            views: Vec::new(),
        }
    }

    pub fn release(&mut self, closed: super::ClosedViews) {
        closed.release(&mut self.views);
    }

    pub fn draw(&mut self, encoder: &mut Recording, stage: &Stage<'_>) -> Option<&wgpu::TextureView> {
        let quality = stage.effects.bloom;
        let make = || View {
            images: chain(stage.size, quality).into_iter().map(|size| stage.kit.image("bloom", size, FORMAT)).collect(),
            size: stage.size,
            quality,
        };
        let fits = |v: &View| v.size == stage.size && v.quality == quality;
        let images = &super::view_images(&mut self.views, stage.slot, fits, make).images;
        let mut step = |pipeline, from: &wgpu::TextureView, to, load| {
            let images = stage.kit.bind(from, from);
            let mut pass = stage.pass(encoder, Phase::Bloom, to, load);
            pass.set_bind_group(1, &images, &[]);
            pass.set_pipeline(pipeline);
            pass.draw(0..3, 0..1);
        };
        let clear = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
        step(&self.bright, stage.color, &images[0], clear);
        for pair in images.windows(2) {
            step(&self.down, &pair[0], &pair[1], clear);
        }
        for pair in images.windows(2).rev() {
            step(&self.up, &pair[1], &pair[0], wgpu::LoadOp::Load);
        }
        images.first()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Medium's chain has 5 levels at 1080 lines and High's 7, one more for
    /// each doubling of the view below the limit, and never an empty image.
    #[test]
    fn the_chain_follows_the_view() {
        let levels = |size, quality| chain(size, quality).len();
        assert_eq!((levels([1920, 1080], Quality::Medium), levels([1920, 1080], Quality::High)), (5, 7));
        assert_eq!((levels([1280, 720], Quality::Medium), levels([960, 540], Quality::Medium)), (4, 4));
        assert_eq!(levels([3840, 2160], Quality::Medium), 6);
        for size in [[1, 1], [1, 900], [1600, 1], [641, 361], [7680, 4320]] {
            for quality in [Quality::Medium, Quality::High] {
                let sizes = chain(size, quality);
                assert!(sizes.len() as u32 <= LEVELS);
                assert!(sizes.iter().all(|s| s[0] > 0 && s[1] > 0), "{size:?}");
                assert!(sizes.windows(2).all(|p| p[1][0] <= p[0][0] && p[1][1] <= p[0][1]));
            }
        }
    }

    /// The resolve's dither never moves a colour the 8-bit image can hold to
    /// another level, even after the HDR image has rounded it, and still
    /// spreads a colour between two levels over most of the gap.
    #[test]
    fn dither_keeps_every_level() {
        let shader = super::super::RESOLVE_WGSL;
        for line in [
            "const DITHER: f32 = 0.88;",
            "max(2.05 * sqrt(max(color, vec3<f32>(0.0))) - 0.05, vec3<f32>(0.0774)) / 255.0",
            "color + DITHER * noise * step",
        ] {
            assert!(shader.contains(line), "{line}");
        }
        let decode = |v: f64| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        let encode = |l: f64| if l <= 0.0031308 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
        for level in 1..255 {
            let exact = decode(f64::from(level) / 255.0);
            let step = (2.05 * exact.sqrt() - 0.05).max(0.0774) / 255.0;
            for side in [-1.0, 1.0] {
                // A half float holds 11 significant bits.
                let moved = exact * (1.0 + side / 2048.0) + side * 0.5 * 0.88 * step;
                let off = (encode(moved.max(0.0)) * 255.0 - f64::from(level)).abs();
                assert!((0.3..0.5).contains(&off), "level {level}: {off}");
            }
        }
    }

    /// The block layers glow.wgsl's `lamp` names.
    fn lamps() -> std::collections::BTreeSet<u16> {
        let shader = include_str!("../shaders/glow.wgsl");
        let cases = shader.lines().map(str::trim).filter_map(|l| l.strip_prefix("case "));
        cases
            .flat_map(|l| l.split(':').next().unwrap().split(','))
            .map(|n| n.trim().trim_end_matches('u').parse().unwrap())
            .collect()
    }

    /// Every visible block bright enough to read by shines from at least one of its
    /// layers, and nothing that gives no light is drawn with a lamp's.
    #[test]
    fn lamps_are_the_blocks_that_give_light() {
        use crate::world::block::{Block, RenderKind, STATE_CAPACITY};
        let lamps = lamps();
        assert!(lamps.len() > 30);
        let (mut dark, mut stray) = (Vec::new(), Vec::new());
        for block in (1..STATE_CAPACITY).map(|id| Block(id as u16)).filter(|b| b.canonical() == *b) {
            let tex = block.info().tex;
            // The map maker's light illuminates neighbours without a
            // surface of its own. Its marker must not become a lamp.
            if block.is_light() {
                assert_eq!(block.kind(), RenderKind::Undrawn);
                assert!(tex.iter().all(|t| !lamps.contains(t)));
                continue;
            }
            // Candles have a model whose wick shines, not a face.
            let wick = block.name().ends_with("candle") && lamps.contains(&4108);
            if block.emission() >= 10 && !wick && !tex.iter().any(|t| lamps.contains(t)) {
                dark.push(block.name());
            }
            if block.emission() == 0 && !block.name().is_empty() {
                stray.extend(tex.iter().filter(|t| lamps.contains(t)).map(|t| (block.name(), *t)));
            }
        }
        dark.dedup();
        stray.dedup();
        assert!(dark.is_empty() && stray.is_empty(), "without a glow: {dark:?}; shared with a dark block: {stray:?}");
    }

    /// The lamps round 2 checked by name glow too, the dimmer ones
    /// included: furnaces, campfires, candles and the redstone torch from
    /// their layers, and lit redstone ore, which draws the unlit ore's
    /// layers, from `redstone_ore`, which Surface Detail asks.
    #[test]
    fn the_named_lamps_glow() {
        use crate::world::block::{Block, STATE_CAPACITY, tex};
        let lamps = lamps();
        let shader = include_str!("../shaders/glow.wgsl");
        let ores = format!("return layer == {}u || layer == {}u;", tex::REDSTONE_ORE, tex::DEEPSLATE_REDSTONE_ORE);
        assert!(shader.contains(&ores), "redstone_ore names other layers than {ores}");
        let named = [
            "lit furnace",
            "smoker",
            "blast furnace",
            "campfire",
            "soul campfire",
            "redstone torch",
            "candle",
            "redstone ore",
            "deepslate redstone ore",
        ];
        for name in named {
            let lit: Vec<Block> = (1..STATE_CAPACITY)
                .map(|id| Block(id as u16))
                .filter(|b| b.name() == name && b.emission() > 0)
                .collect();
            assert!(!lit.is_empty(), "no lit {name}");
            for block in lit {
                let tex = block.info().tex;
                let glows = tex.iter().any(|t| lamps.contains(t))
                    || (name.ends_with("candle") && lamps.contains(&4108))
                    || (name.ends_with("redstone ore")
                        && tex.iter().all(|t| [tex::REDSTONE_ORE, tex::DEEPSLATE_REDSTONE_ORE].contains(t)));
                assert!(glows, "{name} ({}) has no glow", block.0);
            }
        }
    }

    /// Every filter's weights add up to 1, so a glow keeps its strength.
    #[test]
    fn the_filters_keep_the_light() {
        assert_eq!(0.125 + 4.0 * (0.125 + 0.0625 + 0.03125), 1.0);
        assert_eq!(0.25 + 4.0 * (0.0625 + 0.125), 1.0);
        for weight in ["0.125 * source(in.uv)", "0.0625 * source(", "0.03125 * source("] {
            assert!(WGSL.contains(weight));
        }
    }
}
