//! Screen reflections (`screenReflections`, round 2, T2) on glossy opaque
//! blocks and wet ground. Runs right after the colour copy, before anything
//! translucent: it reads both copies and the material code the opaque pass
//! wrote in the colour copy's alpha (`materials.wgsl`), and adds to the HDR
//! image.
//!
//! Four passes, all over the view: the trace, two blurs at the trace's size
//! and the add at full size. Medium traces at half size, 20 steps out to 40
//! blocks and four more to refine a crossing; High at full size, 32 steps out
//! to 80 blocks and six to refine. Each traced pixel reads 8 depths for its
//! normal. The blurs read 5 texels, 5 depths and 5 codes a texel, but only
//! for rough classes, and the add reads 4 of each and 4 codes on Medium (1 on
//! High), 8 depths for the normal and one gather of codes. Pixels without a
//! glossy class stop after one or two reads.

use super::super::{EXTRA_REFLECTIONS, FrameParams, Globals, Quality};
use super::{FORMAT, Kit, Phase, Recording, Stage};

pub(super) const WGSL: &str =
    view_shader!("passes", "scene", "fullscreen", "sky_common", "color", "fog", "materials", "reflections");
/// The trace, two blurs and the add.
pub(super) const PASSES: u32 = 4;

/// Per level, Medium then High, as `settings()` in reflections.wgsl reads
/// them: steps along a ray, its longest reach in blocks, steps to refine a
/// crossing, and the trace's share of the view.
const SETTINGS: [[f32; 4]; 2] = [[20.0, 40.0, 4.0, 0.5], [32.0, 80.0, 6.0, 1.0]];

/// T2's inputs: screen reflections. The app fills them in
/// `app/look.rs` (`FrameParams::look.reflections`). The stage needs nothing
/// but the settings and the opaque world.
#[derive(Clone, Debug, Default)]
pub struct Inputs {}

/// Fills this track's two `Globals::extra` slots, for an Enhanced view
/// (`post::inputs`): the level's `SETTINGS`, then nothing.
pub(super) fn track_inputs(p: &FrameParams, globals: &mut Globals) {
    let Inputs {} = &p.look.reflections;
    globals.extra_slots(EXTRA_REFLECTIONS)[0] = settings(p.effects.screen_reflections);
}

fn settings(level: Quality) -> [f32; 4] {
    match level {
        Quality::Off => [0.0; 4],
        Quality::Medium => SETTINGS[0],
        Quality::High => SETTINGS[1],
    }
}

/// The trace's size for a view: half, with a column or row for an odd
/// pixel, on Medium.
fn trace_size(level: Quality, size: [u32; 2]) -> [u32; 2] {
    match level {
        Quality::High => size,
        _ => size.map(|n| n.div_ceil(2).max(1)),
    }
}

/// One view's images at the trace's size: the trace, which the second blur
/// draws into again, and the first blur.
struct Images {
    size: [u32; 2],
    views: [wgpu::TextureView; 2],
    read: [wgpu::BindGroup; 2],
}

pub(super) struct Reflections {
    /// The trace, blur across, blur down.
    passes: [wgpu::RenderPipeline; 3],
    apply: wgpu::RenderPipeline,
    /// The trace reads no image, but the layout has two.
    none: wgpu::BindGroup,
    unused: wgpu::TextureView,
    views: Vec<Option<Images>>,
}

impl Reflections {
    pub fn new(kit: &Kit) -> Self {
        let add = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        // The opaque copy keeps the material code; the live image keeps its
        // own alpha too.
        let keep = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, ..add };
        let unused = kit.image("no reflections", [1, 1], FORMAT);
        Self {
            passes: ["fs_trace", "fs_across", "fs_down"].map(|fs| kit.pipeline("reflections", WGSL, fs, FORMAT, None)),
            apply: kit.pipeline(
                "reflections",
                WGSL,
                "fs_apply",
                FORMAT,
                Some(wgpu::BlendState { color: add, alpha: keep }),
            ),
            none: kit.bind(&unused, &unused),
            unused,
            views: Vec::new(),
        }
    }

    /// Drop the view-sized images and keep the pipelines.
    pub fn release(&mut self, closed: super::ClosedViews) {
        closed.release(&mut self.views);
    }

    pub fn draw(&mut self, encoder: &mut Recording, stage: &Stage<'_>) {
        if self.views.len() <= stage.slot {
            self.views.resize_with(stage.slot + 1, || None);
        }
        let size = trace_size(stage.effects.screen_reflections, stage.size);
        let images = &mut self.views[stage.slot];
        if images.as_ref().is_none_or(|i| i.size != size) {
            let views = ["reflections", "reflections, blurred"].map(|label| stage.kit.image(label, size, FORMAT));
            let read = [0, 1].map(|i| stage.kit.bind(&views[i], &self.unused));
            *images = Some(Images { size, views, read });
        }
        let Images { views, read, .. } = images.as_ref().unwrap();
        let steps = [(&self.none, &views[0]), (&read[0], &views[1]), (&read[1], &views[0])];
        for (pipeline, (from, to)) in self.passes.iter().zip(steps) {
            let mut pass = stage.pass(encoder, Phase::Reflections, to, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
            pass.set_bind_group(1, from, &[]);
            pass.set_pipeline(pipeline);
            pass.draw(0..3, 0..1);
        }
        let mut pass = stage.pass(encoder, Phase::Reflections, stage.color, wgpu::LoadOp::Load);
        pass.set_bind_group(1, &read[0], &[]);
        pass.set_pipeline(&self.apply);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MATERIALS: &str = include_str!("../shaders/materials.wgsl");
    const SURFACE: &str = include_str!("../shaders/surface_common.wgsl");
    const SHADER: &str = include_str!("../shaders/reflections.wgsl");
    const CHUNK: &str = include_str!("../shaders/chunk.wgsl");

    /// The numbers inside `vec4<f32>(...)` of the line that ends with
    /// `// {comment}` in `text`.
    fn row(text: &str, comment: &str) -> [f32; 4] {
        let line = text
            .lines()
            .find(|l| l.trim_end().ends_with(&format!("// {comment}")))
            .unwrap_or_else(|| panic!("no row for {comment}"));
        let inside = line.split("vec4<f32>(").nth(1).unwrap().split(')').next().unwrap();
        let v: Vec<f32> = inside.split(',').map(|n| n.trim().parse().unwrap()).collect();
        v.try_into().unwrap()
    }

    /// `family_gloss`'s return for a family in surface_common.wgsl.
    fn gloss(family: &str) -> [f32; 4] {
        let case = SURFACE.split(&format!("case {family}: {{ return vec4<f32>(")).nth(1).unwrap();
        let v: Vec<f32> = case.split(')').next().unwrap().split(',').map(|n| n.trim().parse().unwrap()).collect();
        v.try_into().unwrap()
    }

    /// The share of the view each dry class mirrors is the one Surface
    /// Detail gives the sky on that family, or the world would come in
    /// stronger or weaker than the sky it takes the place of. A change to
    /// `family_gloss` must be copied into `MATERIAL_CLASSES`.
    #[test]
    fn dry_classes_mirror_as_surface_detail_does() {
        for (family, class) in
            [("POLISHED", "polished"), ("CERAMIC", "ceramic"), ("METAL", "metal"), ("GEM", "gem"), ("ICY", "ice")]
        {
            let [sharp, strength, facing, colored] = gloss(family);
            let [f0, grazing, _, tint] = row(MATERIALS, class);
            let expected = (1.0 - facing) * (2.0 * strength).min(1.0) * 0.5;
            assert!((f0 - facing).abs() < 1e-6, "{family} faces the viewer with {facing}, not {f0}");
            assert!((grazing - expected).abs() < 0.0015, "{family} gains {expected} toward grazing, not {grazing}");
            assert_eq!(tint, colored, "{family}'s colour");
            assert!(sharp > 1.0);
        }
    }

    /// A wet class stands for a family's FAMILY_BODY.z, so every family that
    /// rain wets has a level near its own.
    #[test]
    fn every_wet_family_has_a_level() {
        let levels: Vec<f32> = MATERIALS
            .split("const MATERIAL_WETNESS = vec4<f32>(")
            .nth(1)
            .unwrap()
            .split(')')
            .next()
            .unwrap()
            .split(',')
            .map(|n| n.trim().parse().unwrap())
            .collect();
        for family in ["matte", "ground", "polished", "ceramic", "metal", "gem", "ice", "ore", "wood", "turf"] {
            let wet = row(SURFACE, family)[2];
            let nearest = levels.iter().map(|l| (l - wet).abs()).fold(f32::MAX, f32::min);
            assert!(nearest < 0.1, "{family} is wet {wet}, {nearest} from a level");
        }
    }

    /// The stage mirrors the sky chunk.wgsl's `sky_at` gives Surface Detail.
    #[test]
    fn the_sky_is_the_one_surface_detail_mirrors() {
        let body = |text: &str| {
            let from = text.find("fn sky_at(dir: vec3<f32>) -> vec3<f32> {").unwrap();
            let end = text[from..].find("\n}\n").unwrap();
            text[from..from + end].to_string()
        };
        assert_eq!(body(SHADER), body(CHUNK));
    }

    /// The material code fits f16's exact integers and the classes and the
    /// sky's thirds fit their bits, below T8's sun share.
    #[test]
    fn the_code_fits_its_bits() {
        assert!(MATERIALS.contains("material_noted = kind | (thirds << 4u);"));
        assert!(MATERIALS.contains("code |= u32(clamp(round(sun * 15.0), 0.0, 15.0)) << 6u;"));
        assert!(MATERIALS.contains("const MATERIAL_GENERIC: u32 = 13u;"));
        // The largest code: generic class 15, three thirds of sky, full sun.
        let most = 15 | 3 << 4 | 15 << 6;
        assert!(most < 1 << 10);
        // f16 has 11 significant bits: 2.0 + code is exact up to 2048.
        assert!(2.0 + f32::from(most as u16) < 2048.0);
    }

    /// The 16 ways a rough ray turns are each one place of a 4 x 4 tile,
    /// so the blurs, which weigh a period of four alike, see each once.
    #[test]
    fn a_tile_turns_every_way_once() {
        assert!(SHADER.contains("let i = f32(((d & 1u) << 3u) | ((y & 1u) << 2u) | (d & 2u) | (y >> 1u));"));
        let order = |x: u32, y: u32| {
            let d = x ^ y;
            ((d & 1) << 3) | ((y & 1) << 2) | (d & 2) | (y >> 1)
        };
        let mut seen: Vec<_> = (0..16).map(|i| order(i & 3, i >> 2)).collect();
        seen.sort_unstable();
        assert_eq!(seen, (0..16).collect::<Vec<_>>());
    }

    #[test]
    fn levels_fill_the_slots_and_off_leaves_them_zero() {
        assert_eq!(settings(Quality::Off), [0.0; 4]);
        let [medium, high] = SETTINGS;
        assert_eq!(settings(Quality::Medium), medium);
        assert_eq!(settings(Quality::High), high);
        // Medium traces at half size; High at full size, with more, longer
        // and finer steps. The shader takes the counts as whole numbers.
        assert_eq!(medium[3], 0.5);
        assert_eq!(high[3], 1.0);
        assert!(high[0] > medium[0] && high[1] > medium[1] && high[2] > medium[2]);
        for n in [medium[0], medium[2], high[0], high[2]] {
            assert_eq!(n.fract(), 0.0);
        }
        assert_eq!(trace_size(Quality::Medium, [1281, 720]), [641, 360]);
        assert_eq!(trace_size(Quality::High, [1281, 720]), [1281, 720]);
    }
}
