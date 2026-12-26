//! Eye adaptation (`eyeAdaptation`, round 2, T5): measures the view's
//! brightness after the hands and eases each view's exposure toward it, for
//! the resolve. Also the camera track's inputs, its two `Globals::extra`
//! slots and colour grading's choice of white balance, contrast and
//! saturation (docs/graphics.md, Camera).
//!
//! Two passes, whatever the level. The first reads the HDR image 64 times
//! in each cell of a 16 x 9 grid (9,216 filtered reads in all); the second,
//! a 2 x 1 image, weighs the 144 cells and eases. Each split-screen view
//! keeps its own pair of 2 x 1 images and draws into one while reading the
//! other, so nothing is read back.

use super::super::{EXTRA_CAMERA, FrameParams, Globals};
use super::{FORMAT, Kit, Phase, Quality, Recording, Stage};
use crate::world::terrain::Dimension;
use voxelcraft::atmosphere::Medium;

pub(super) const WGSL: &str = view_shader!("passes", "scene", "fullscreen", "camera", "exposure");

/// The passes `draw` records at most, for the GPU timer (`super::PASSES`).
pub(super) const PASSES: u32 = 2;

/// The measuring grid, as `CELLS` in exposure.wgsl.
const CELLS: [u32; 2] = [16, 9];

/// The eye's block wraps at this many blocks in `Globals::extra`, which
/// a half float holds exactly. A prime, so a teleport by a round number of
/// blocks still shows.
const PLACE_WRAP: f64 = 1021.0;

/// T5's inputs: what the camera needs from the game beyond the rest of
/// [`FrameParams`]. The app fills them in `app/look.rs`
/// (`FrameParams::look.camera`).
#[derive(Clone, Debug, Default)]
pub struct Inputs {
    /// Blindness at the eye, 0 to 1 (it fades over its last second).
    pub blindness: f32,
    /// The sky light at the eye's block, 0 to 1 (15).
    pub sky_light: f32,
    /// The thunderstorm, 0 to 1.
    pub thunder: f32,
    /// How much of the land round the eye is swamp, desert or snow, each
    /// 0 to 1 ([`Inputs::add_biome`]).
    pub swamp: f32,
    pub desert: f32,
    pub snowy: f32,
}

impl Inputs {
    /// Adds `weight` of the biome with Java id `id` to the moods colour
    /// grading reads. The weights the app adds should sum to 1.
    pub fn add_biome(&mut self, id: &str, weight: f32) {
        let [swamp, desert, snowy] = mood(id);
        self.swamp += weight * swamp;
        self.desert += weight * desert;
        self.snowy += weight * snowy;
    }
}

/// A biome's share of each mood: swamp, desert (and its warm, dry kin),
/// snow.
fn mood(id: &str) -> [f32; 3] {
    match id {
        "swamp" | "mangrove_swamp" => [1.0, 0.0, 0.0],
        "desert" | "badlands" | "eroded_badlands" | "wooded_badlands" => [0.0, 1.0, 0.0],
        "savanna" | "savanna_plateau" | "windswept_savanna" => [0.0, 0.5, 0.0],
        "ice_spikes" | "grove" | "jagged_peaks" | "ice_caves" => [0.0, 0.0, 1.0],
        _ if id.starts_with("snowy_") || id.starts_with("frozen_") || id == "deep_frozen_ocean" => [0.0, 0.0, 1.0],
        _ => [0.0; 3],
    }
}

/// Fills this track's two `Globals::extra` slots, for an Enhanced view
/// (`post::inputs`); camera.wgsl lists them.
pub(super) fn track_inputs(p: &FrameParams, globals: &mut Globals) {
    let inputs = &p.look.camera;
    let grade = Grade::of(p, inputs);
    let [r, g, b] = grade.balance;
    *globals.extra_slots(EXTRA_CAMERA) =
        [[cap(p, inputs), place(p.camera), flare(p, inputs), grade.saturation], [r, g, b, grade.contrast]];
}

/// The most eye adaptation may brighten the view. A cave may brighten half
/// as much again. Outdoors at night and in storms the dark is Java's own and
/// stays nearly so, and Darkness and Blindness keep all of theirs.
fn cap(p: &FrameParams, inputs: &Inputs) -> f32 {
    let mut cap = match p.dimension.environment() {
        Dimension::Overworld | Dimension::Custom(_) => 1.5,
        Dimension::Nether => 1.3,
        Dimension::End => 1.25,
    };
    if p.dimension.environment() == Dimension::Overworld {
        let gloom = ((1.0 - p.daylight) / 0.75).clamp(0.0, 1.0);
        cap = lerp(cap, 1.12, gloom * inputs.sky_light.clamp(0.0, 1.0));
    }
    lerp(cap, 1.0, p.darkness.blend.max(inputs.blindness).clamp(0.0, 1.0))
}

/// The eye's block, packed as camera.wgsl reads it: below 2^24, so the
/// uniform holds it exactly.
fn place(camera: glam::DVec3) -> f32 {
    let wrap = |v: f64| v.floor().rem_euclid(PLACE_WRAP) as f32;
    wrap(camera.x) * 1024.0 + wrap(camera.z)
}

/// Lens flare's strength: it fades in rain and under Blindness and
/// Darkness, and is gone under water, lava or powder snow and in the
/// Nether and the End.
fn flare(p: &FrameParams, inputs: &Inputs) -> f32 {
    if p.dimension.environment() != Dimension::Overworld || p.medium != Medium::Air {
        return 0.0;
    }
    let clear = (1.0 - p.rain.max(inputs.thunder)).clamp(0.0, 1.0);
    clear * clear * (1.0 - p.darkness.blend.max(inputs.blindness)).clamp(0.0, 1.0)
}

/// Colour grading's choice for a view: a white balance with the luminance
/// of white, the S-curve's contrast, and saturation.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Grade {
    balance: [f32; 3],
    contrast: f32,
    saturation: f32,
}

impl Grade {
    /// No change: what Off gives, and where the shader isn't asked.
    const NONE: Self = Self { balance: [1.0; 3], contrast: 0.0, saturation: 1.0 };

    fn of(p: &FrameParams, inputs: &Inputs) -> Self {
        let strength = match p.effects.color_grading {
            Quality::Off => return Self::NONE,
            Quality::Medium => 0.6,
            Quality::High => 1.0,
        };
        // A film's look everywhere: a little contrast and colour.
        let mut tint = glam::Vec3::ZERO;
        let mut contrast = 0.11;
        let mut saturation = 0.08;
        match p.dimension.environment() {
            Dimension::Overworld | Dimension::Custom(_) => {
                let sun = p.sun_dir.normalize_or_zero().y;
                let day = smoothstep(-0.05, 0.25, sun);
                // Low sun on either side of the horizon, and the night.
                let golden = (1.0 - smoothstep(0.04, 0.32, sun)) * smoothstep(-0.14, -0.01, sun);
                let night = (1.0 - smoothstep(-0.22, -0.02, sun)) * (1.0 - p.night_vision.clamp(0.0, 1.0));
                tint += golden * glam::vec3(0.10, 0.025, -0.11);
                tint += night * glam::vec3(-0.07, -0.01, 0.09);
                saturation -= 0.12 * night;
                contrast -= 0.05 * night;
                let storm = p.rain.max(inputs.thunder).clamp(0.0, 1.0);
                tint += storm * glam::vec3(-0.03, -0.005, 0.035);
                saturation -= 0.26 * storm;
                contrast -= 0.05 * storm + 0.04 * inputs.thunder;
                // The land's own mood shows most by day.
                let land = 0.4 + 0.6 * day;
                let (swamp, desert, snowy) = (inputs.swamp * land, inputs.desert * land, inputs.snowy * land);
                tint += swamp * glam::vec3(-0.05, 0.065, -0.08);
                tint += desert * glam::vec3(0.08, 0.025, -0.09);
                tint += snowy * glam::vec3(-0.065, -0.005, 0.095);
                saturation += 0.03 * desert - 0.08 * swamp - 0.05 * snowy;
                contrast += 0.03 * desert;
            }
            Dimension::Nether => {
                tint += glam::vec3(0.09, 0.0, -0.09);
                contrast += 0.04;
                saturation += 0.04;
            }
            Dimension::End => {
                tint += glam::vec3(0.04, -0.06, 0.09);
                saturation -= 0.03;
            }
        }
        // Under water the water's own colour leads.
        if p.medium != Medium::Air {
            tint *= 0.5;
        }
        let balance = glam::Vec3::ONE + strength * tint;
        let white = balance.dot(glam::vec3(0.2126, 0.7152, 0.0722));
        Self {
            balance: (balance / white).to_array(),
            contrast: strength * contrast.max(0.0),
            saturation: 1.0 + strength * saturation,
        }
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// One view's images: the measuring grid and the two states.
struct View {
    cells: wgpu::TextureView,
    states: [wgpu::TextureView; 2],
    /// The state drawn last.
    last: usize,
}

pub(super) struct Exposure {
    measure: wgpu::RenderPipeline,
    adapt: wgpu::RenderPipeline,
    views: Vec<Option<View>>,
}

impl Exposure {
    pub fn new(kit: &Kit) -> Self {
        Self {
            measure: kit.pipeline("exposure measure", WGSL, "fs_measure", FORMAT, None),
            adapt: kit.pipeline("exposure adapt", WGSL, "fs_adapt", FORMAT, None),
            views: Vec::new(),
        }
    }

    /// Drop the images; the next view starts at the exposure it wants.
    pub fn release(&mut self, closed: super::ClosedViews) {
        closed.release(&mut self.views);
    }

    /// Measures the view and eases its exposure; returns the 2 x 1 image
    /// the resolve reads it from (`exposure_now` in exposure.wgsl).
    pub fn draw(&mut self, encoder: &mut Recording, stage: &Stage<'_>) -> &wgpu::TextureView {
        let view = super::view_images(
            &mut self.views,
            stage.slot,
            |_| true,
            || View {
                cells: stage.kit.image("exposure cells", CELLS, FORMAT),
                states: [0, 1].map(|_| stage.kit.image("exposure", [2, 1], FORMAT)),
                last: 0,
            },
        );
        let next = 1 - view.last;
        let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        for (pipeline, images, target) in [
            (&self.measure, stage.kit.bind(stage.color, stage.color), &view.cells),
            (&self.adapt, stage.kit.bind(&view.cells, &view.states[view.last]), &view.states[next]),
        ] {
            let mut pass = stage.pass(encoder, Phase::Exposure, target, clear);
            pass.set_bind_group(1, &images, &[]);
            pass.set_pipeline(pipeline);
            pass.draw(0..3, 0..1);
        }
        view.last = next;
        &view.states[next]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shader's constants are the renderer's.
    #[test]
    fn the_shader_measures_the_same_grid() {
        assert!(WGSL.contains(&format!("vec2<u32>({}u, {}u)", CELLS[0], CELLS[1])));
        assert!(WGSL.contains("vec2<f32>(1021.0)") && PLACE_WRAP == 1021.0);
    }

    /// The eye's block packs into an f32 exactly and unpacks as the shader
    /// unpacks it, for any place in the world.
    #[test]
    fn the_place_survives_the_uniform() {
        for (x, z) in [(0.5, 0.5), (-0.2, 3.7), (29_999_999.9, -29_999_999.9), (1020.99, 1021.0), (-1021.5, 4084.0)] {
            let packed = place(glam::dvec3(x, 64.0, z));
            assert!(packed < (1u32 << 24) as f32 && packed >= 0.0);
            let ux = (packed / 1024.0).floor();
            let uz = packed - 1024.0 * ux;
            assert_eq!(ux, (x.floor().rem_euclid(1021.0)) as f32, "{x}");
            assert_eq!(uz, (z.floor().rem_euclid(1021.0)) as f32, "{z}");
            assert!(ux < 2048.0 && uz < 2048.0, "a half float holds both");
        }
    }

    /// The clock the states keep wraps with `g.sun.w`, and its parts are
    /// exact in a half float.
    #[test]
    fn the_clock_wraps_with_the_time() {
        let camera = include_str!("../shaders/camera.wgsl");
        assert!(camera.contains("whole - 900.0 * floor(whole / 900.0)"));
        assert!(include_str!("../mod.rs").contains("p.time % 3600.0"));
        assert_eq!(3600 % 900, 0);
        // Whole seconds below 900, and fractions in 1/1024ths.
        // A half float has 11 significant bits.
        let half_exact = |v: f32| {
            let step = 2f32.powi((v.abs().max(1e-30).log2().floor() as i32 - 10).max(-24));
            v.abs() < 65504.0 && (v / step).fract() == 0.0
        };
        assert!(!half_exact(2049.0) && !half_exact(1.0 + 1.0 / 4096.0));
        assert!((0..900).all(|s| half_exact(s as f32)));
        assert!((0..1024).all(|k| half_exact(k as f32 / 1024.0)));
        // Exposure's stops in 1/1024ths, from -2 to 2.
        assert!((-2048..2048).all(|k| half_exact(k as f32 / 1024.0)));
    }

    /// Every biome a mood names is a Java biome.
    #[test]
    fn moods_name_real_biomes() {
        let ids: Vec<_> = voxelcraft::atmosphere::BIOMES.iter().map(|b| b.0).collect();
        let named: Vec<_> = ids.iter().filter(|id| mood(id) != [0.0; 3]).collect();
        assert_eq!(named.len(), 21, "{named:?}");
        for literal in ["swamp", "mangrove_swamp", "desert", "badlands", "savanna", "ice_spikes", "grove", "ice_caves"]
        {
            assert!(ids.contains(&literal), "{literal}");
        }
    }

    // `surface_tests::scene` is Linux only.
    #[cfg(target_os = "linux")]
    mod frames {
        use super::super::*;

        fn params() -> FrameParams {
            let mut p = super::super::super::super::surface_tests::scene();
            p.effects.color_grading = Quality::High;
            p.sun_dir = glam::Vec3::Y;
            p.daylight = 1.0;
            p
        }

        fn luma([r, g, b]: [f32; 3]) -> f32 {
            0.2126 * r + 0.7152 * g + 0.0722 * b
        }

        /// Only Darkness, Blindness and the night outdoors hold the view dark.
        #[test]
        fn the_cap_keeps_java_dark() {
            let mut p = params();
            let mut inputs = Inputs { sky_light: 1.0, ..Default::default() };
            assert_eq!(cap(&p, &inputs), 1.5);
            p.daylight = 0.2;
            assert!((cap(&p, &inputs) - 1.12).abs() < 1e-6, "outdoors at night");
            inputs.sky_light = 0.0;
            assert_eq!(cap(&p, &inputs), 1.5, "a cave at night is a cave");
            inputs.blindness = 1.0;
            assert_eq!(cap(&p, &inputs), 1.0);
            inputs.blindness = 0.0;
            p.darkness.blend = 1.0;
            assert_eq!(cap(&p, &inputs), 1.0);
            p.darkness.blend = 0.0;
            p.dimension = Dimension::Nether;
            assert_eq!(cap(&p, &inputs), 1.3);
        }

        /// Lens flare fades in rain, under water and out of the Overworld.
        #[test]
        fn the_flare_fades() {
            let mut p = params();
            let inputs = Inputs::default();
            assert_eq!(flare(&p, &inputs), 1.0);
            p.rain = 1.0;
            assert_eq!(flare(&p, &inputs), 0.0);
            p.rain = 0.5;
            assert!((flare(&p, &inputs) - 0.25).abs() < 1e-6);
            p.rain = 0.0;
            p.medium = Medium::Water;
            assert_eq!(flare(&p, &inputs), 0.0);
            p.medium = Medium::Air;
            for dimension in [Dimension::Nether, Dimension::End] {
                p.dimension = dimension;
                assert_eq!(flare(&p, &inputs), 0.0);
            }
        }

        /// Off changes nothing; every choice keeps white's brightness and stays
        /// gentle.
        #[test]
        fn grading_is_gentle_and_off_is_nothing() {
            let mut p = params();
            p.effects.color_grading = Quality::Off;
            assert_eq!(Grade::of(&p, &Inputs::default()), Grade::NONE);
            for quality in [Quality::Medium, Quality::High] {
                p.effects.color_grading = quality;
                for dimension in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
                    p.dimension = dimension;
                    for sun in [-1.0, -0.1, 0.0, 0.1, 1.0] {
                        p.sun_dir = glam::vec3(0.0, sun, 1.0);
                        for rain in [0.0, 1.0] {
                            p.rain = rain;
                            let inputs =
                                Inputs { thunder: rain, swamp: 0.5, desert: 0.3, snowy: 0.2, ..Default::default() };
                            let grade = Grade::of(&p, &inputs);
                            assert!((luma(grade.balance) - 1.0).abs() < 1e-5);
                            assert!(grade.balance.iter().all(|c| (0.8..1.2).contains(c)), "{grade:?}");
                            assert!((0.0..=0.16).contains(&grade.contrast), "{grade:?}");
                            assert!((0.6..1.15).contains(&grade.saturation), "{grade:?}");
                        }
                    }
                }
            }
        }

        /// Each mood leans the way its name says.
        #[test]
        fn moods_lean_their_way() {
            let p = params();
            let warmth = |p: &FrameParams, inputs: &Inputs| {
                let [r, _, b] = Grade::of(p, inputs).balance;
                r - b
            };
            let green = |inputs: &Inputs| {
                let [r, g, b] = Grade::of(&p, inputs).balance;
                g - (r + b) / 2.0
            };
            let noon = Inputs::default();
            let base = warmth(&p, &noon);
            let mut desert = Inputs::default();
            desert.add_biome("desert", 1.0);
            let mut snowy = Inputs::default();
            snowy.add_biome("snowy_plains", 1.0);
            let mut swamp = Inputs::default();
            swamp.add_biome("mangrove_swamp", 1.0);
            assert!(warmth(&p, &desert) > base + 0.1);
            assert!(warmth(&p, &snowy) < base - 0.08);
            assert!(green(&swamp) > green(&noon) + 0.05);
            let mut golden = params();
            golden.sun_dir = glam::vec3(1.0, 0.05, 0.0);
            assert!(warmth(&golden, &noon) > base + 0.15);
            let mut night = params();
            night.sun_dir = glam::vec3(1.0, -0.8, 0.0);
            assert!(warmth(&night, &noon) < base - 0.1);
            let mut storm = params();
            storm.rain = 1.0;
            assert!(Grade::of(&storm, &noon).saturation < Grade::of(&p, &noon).saturation - 0.2);
            let mut nether = params();
            nether.dimension = Dimension::Nether;
            assert!(warmth(&nether, &noon) > base + 0.1);
            let mut end = params();
            end.dimension = Dimension::End;
            let [r, g, b] = Grade::of(&end, &noon).balance;
            assert!(b > g + 0.1 && r > g, "violet");
        }
    }
}
