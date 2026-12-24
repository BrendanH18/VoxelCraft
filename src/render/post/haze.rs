//! Heat haze and the view under water (round 2, T3): the air shimmers over
//! lava and fire and in the Nether's heat, and under water the world takes
//! the water's colour, the sun's caustics play on the ground below the
//! surface, light falls in rays and everything wobbles a little.
//!
//! After the translucent world, the stage copies the HDR image and draws it
//! back in a full-size pass that bends, colours and lights it (`fs_heat`
//! or `fs_water`). One smaller pass before that finds what it needs:
//!
//! - Out of water, with Heat Haze on, a quarter-size pass finds the hot
//!   things below each place on screen: 9 taps of the image and the depth
//!   (`fs_mask`). Lava, fire, campfires and torches are hot where their
//!   colour is past display white, which only what gives light reaches
//!   with Bloom on; with Bloom off, a hot colour is told by its hue alone.
//! - In water, with Water Detail on and the sun's maps drawn, a half-size
//!   pass marches the light that falls through the surface: 12 steps on
//!   Medium and 20 on High, staggered over 2 x 2 pixels, which the full-size
//!   pass averages away with 9 depth-aware reads (`fs_rays`).
//!
//! Heat Haze (`heatHaze`) turns on the bending, both the haze and the
//! wobble under water, and Distortion Effects (Accessibility) scales it.
//! Water Detail (`waterDetail`) turns on the rest of the view under water.

use voxelcraft::atmosphere::Medium;

use super::super::{EXTRA_WATER, FrameParams, Globals, Quality};
use super::{Kit, Phase, Recording, Stage};

/// The heat haze, the wobble and the view under water.
pub(super) const WGSL: &str = view_shader!("passes", "scene", "fullscreen", "sun_off", "waves", "haze");
/// The same with the sun's maps, and the rays that need them.
pub(super) const LIT_WGSL: &str = view_shader!("passes", "scene", "fullscreen", "sun", "waves", "haze", "haze_rays");
/// The mask or the rays, then the full-size pass.
pub(super) const PASSES: u32 = 2;

/// Light or heat, and the distance it lies at.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;

/// What the stage needs from the game.
#[derive(Clone, Debug, Default)]
pub struct Inputs {
    /// Distortion Effects (Accessibility), 0 to 1.
    pub distortion: f32,
    /// Blocks from the eye up to the surface of the water it is in, when
    /// water reaches up from the eye to open air not far above.
    pub surface: Option<f32>,
    /// The sky's light just over that surface, 0 to 1.
    pub daylight: f32,
    /// The biome's water colour at the eye, `0xRRGGBB` in sRGB.
    pub water: u32,
}

/// What the stage draws for a view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    /// Out of water: the air shimmers over what is hot.
    Heat,
    /// The eye is in water, and rays fall through the surface over it.
    Water { rays: bool },
}

/// Heat Haze draws only if Distortion Effects leaves it any strength.
fn bends(p: &FrameParams) -> bool {
    p.effects.heat_haze && p.look.water.distortion > 0.0
}

/// What to draw, or nothing. `shining`: the sun's maps are drawn.
pub(super) fn mode(p: &FrameParams, shining: bool) -> Option<Mode> {
    match p.medium {
        Medium::Water => {
            let detail = p.effects.water != Quality::Off;
            let rays = detail && shining && p.look.water.surface.is_some();
            (detail || bends(p)).then_some(Mode::Water { rays })
        }
        Medium::Air => bends(p).then_some(Mode::Heat),
        // In lava or powder snow the fog hides everything near.
        Medium::Lava | Medium::PowderSnow => None,
    }
}

/// `EXTRA_WATER`: x the bend (0 with Heat Haze off), y whether the eye is
/// in water, z the blocks up to its surface (0 for none), w the daylight
/// there; then the water's colour in linear light and the eye's height
/// less multiples of 128.
pub(super) fn track_inputs(p: &FrameParams, globals: &mut Globals) {
    let w = &p.look.water;
    let water = p.medium == Medium::Water;
    let bend = if bends(p) { w.distortion.min(1.0) } else { 0.0 };
    let surface = w.surface.filter(|_| water).unwrap_or(0.0);
    let [r, g, b] = voxelcraft::world::biome_tint::rgb(w.water).map(linear);
    let slots = globals.extra_slots(EXTRA_WATER);
    slots[0] = [bend, f32::from(water), surface, if water { w.daylight } else { 0.0 }];
    slots[1] = [r, g, b, p.camera.y.rem_euclid(128.0) as f32];
}

/// An sRGB channel in linear light.
fn linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

struct Images {
    size: [u32; 2],
    /// The HDR image as the translucent world left it.
    copy: wgpu::TextureView,
    /// The rays, at half size.
    rays: wgpu::TextureView,
    /// The heat, at a quarter.
    heat: wgpu::TextureView,
    /// Group 1 of the full-size pass, with the rays, with the heat and
    /// with neither; the last is the mask's group too.
    with_rays: wgpu::BindGroup,
    with_heat: wgpu::BindGroup,
    alone: wgpu::BindGroup,
}

struct Pipelines {
    mask: wgpu::RenderPipeline,
    heat: wgpu::RenderPipeline,
    water: wgpu::RenderPipeline,
    /// Only with the sun's maps.
    rays: Option<wgpu::RenderPipeline>,
}

impl Pipelines {
    fn new(kit: &Kit, lit: bool) -> Self {
        let wgsl = if lit { LIT_WGSL } else { WGSL };
        Self {
            mask: kit.pipeline("heat haze", wgsl, "fs_mask", FORMAT, None),
            heat: kit.pipeline("heat haze", wgsl, "fs_heat", super::FORMAT, None),
            water: kit.pipeline("under water", wgsl, "fs_water", super::FORMAT, None),
            rays: lit.then(|| kit.pipeline("under water", wgsl, "fs_rays", FORMAT, None)),
        }
    }
}

pub(super) struct Haze {
    /// Made for the first view that needs each. A device without
    /// comparison samplers never makes the lit ones.
    lit: Option<Pipelines>,
    unlit: Option<Pipelines>,
    /// The rays' march reads no image, but the layout has two.
    none: wgpu::BindGroup,
    black: wgpu::TextureView,
    views: Vec<Option<Images>>,
}

impl Haze {
    pub fn new(kit: &Kit) -> Self {
        // wgpu clears an image before its first read.
        let black = kit.image("no haze", [1, 1], FORMAT);
        Self { lit: None, unlit: None, none: kit.bind(&black, &black), black, views: Vec::new() }
    }

    pub fn release(&mut self, closed: super::ClosedViews) {
        closed.release(&mut self.views);
    }

    pub fn draw(&mut self, encoder: &mut Recording, stage: &Stage<'_>, mode: Mode, shining: bool) {
        if self.views.len() <= stage.slot {
            self.views.resize_with(stage.slot + 1, || None);
        }
        let images = &mut self.views[stage.slot];
        if images.as_ref().is_none_or(|i| i.size != stage.size) {
            let kit = stage.kit;
            let copy = kit.image("haze source", stage.size, super::FORMAT);
            let rays = kit.image("rays under water", scaled(stage.size, 2), FORMAT);
            let heat = kit.image("heat", scaled(stage.size, 4), FORMAT);
            *images = Some(Images {
                size: stage.size,
                with_rays: kit.bind(&copy, &rays),
                with_heat: kit.bind(&copy, &heat),
                alone: kit.bind(&copy, &self.black),
                copy,
                rays,
                heat,
            });
        }
        let images = images.as_ref().unwrap();
        let pipelines = match shining {
            true => self.lit.get_or_insert_with(|| Pipelines::new(stage.kit, true)),
            false => self.unlit.get_or_insert_with(|| Pipelines::new(stage.kit, false)),
        };
        super::copy(encoder, stage.color, &images.copy);
        let (low, group, last) = match mode {
            Mode::Heat => (Some((&pipelines.mask, &images.alone, &images.heat)), &images.with_heat, &pipelines.heat),
            Mode::Water { rays: true } if pipelines.rays.is_some() => {
                let rays = pipelines.rays.as_ref().unwrap();
                (Some((rays, &self.none, &images.rays)), &images.with_rays, &pipelines.water)
            }
            Mode::Water { .. } => (None, &images.alone, &pipelines.water),
        };
        if let Some((pipeline, from, to)) = low {
            let mut pass = stage.pass(encoder, Phase::Haze, to, wgpu::LoadOp::Clear(wgpu::Color::BLACK));
            pass.set_bind_group(1, from, &[]);
            pass.set_pipeline(pipeline);
            pass.draw(0..3, 0..1);
        }
        let mut pass = stage.pass(encoder, Phase::Haze, stage.color, wgpu::LoadOp::Load);
        pass.set_bind_group(1, group, &[]);
        pass.set_pipeline(last);
        pass.draw(0..3, 0..1);
    }
}

/// A view divided by `n`, with a column or row for any pixels left over.
fn scaled(size: [u32; 2], n: u32) -> [u32; 2] {
    size.map(|s| s.div_ceil(n).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_low_images_cover_every_pixel() {
        assert_eq!(scaled([1280, 720], 2), [640, 360]);
        assert_eq!(scaled([1281, 721], 4), [321, 181]);
        assert_eq!(scaled([1, 1], 4), [1, 1]);
    }

    #[test]
    fn linear_light_matches_the_srgb_curve() {
        assert_eq!(linear(0.0), 0.0);
        assert!((linear(1.0) - 1.0).abs() < 1e-6);
        assert!((linear(0.5) - 0.214_041).abs() < 1e-5);
    }

    // `surface_tests::scene` is Linux only.
    #[cfg(target_os = "linux")]
    fn params(medium: Medium, heat_haze: bool, water: Quality, distortion: f32) -> FrameParams {
        let mut p = crate::render::surface_tests::scene();
        p.medium = medium;
        p.effects.heat_haze = heat_haze;
        p.effects.water = water;
        p.look.water = Inputs { distortion, surface: Some(3.5), daylight: 0.8, water: 0x3F76E4 };
        p.camera = glam::DVec3::new(10.0, -300.25, 4.0);
        p
    }

    #[cfg(target_os = "linux")]
    /// Heat Haze bends; Water Detail colours and lights the view under
    /// water; Distortion Effects at 0 leaves no bend.
    #[test]
    fn each_setting_draws_only_its_part() {
        use Medium::{Air, Lava, Water};
        let m = |p: &FrameParams, shining| mode(p, shining);
        assert_eq!(m(&params(Air, true, Quality::Medium, 1.0), true), Some(Mode::Heat));
        assert_eq!(m(&params(Air, true, Quality::Medium, 0.0), true), None);
        assert_eq!(m(&params(Air, false, Quality::High, 1.0), true), None);
        assert_eq!(m(&params(Lava, true, Quality::High, 1.0), true), None);
        assert_eq!(m(&params(Water, false, Quality::Medium, 1.0), true), Some(Mode::Water { rays: true }));
        assert_eq!(m(&params(Water, false, Quality::Medium, 1.0), false), Some(Mode::Water { rays: false }));
        assert_eq!(m(&params(Water, true, Quality::Off, 1.0), true), Some(Mode::Water { rays: false }));
        assert_eq!(m(&params(Water, false, Quality::Off, 1.0), true), None);
        let mut roofed = params(Water, true, Quality::High, 1.0);
        roofed.look.water.surface = None;
        assert_eq!(m(&roofed, true), Some(Mode::Water { rays: false }));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_inputs_fill_their_two_slots() {
        use bytemuck::Zeroable;
        let mut globals = Globals::zeroed();
        track_inputs(&params(Medium::Water, true, Quality::Medium, 0.6), &mut globals);
        let [first, second] = globals.extra[EXTRA_WATER..EXTRA_WATER + 2] else { unreachable!() };
        assert_eq!(first, [0.6, 1.0, 3.5, 0.8]);
        let expected = [0x3Fu8, 0x76, 0xE4].map(|c| linear(f32::from(c) / 255.0));
        assert_eq!(second[..3], expected);
        assert_eq!(second[3], 83.75);
        // Out of water there is no surface or daylight, and Heat Haze off
        // has no bend.
        let mut globals = Globals::zeroed();
        track_inputs(&params(Medium::Air, false, Quality::Medium, 1.0), &mut globals);
        assert_eq!(globals.extra[EXTRA_WATER], [0.0; 4]);
        // Every other slot stays as it was.
        assert!(
            globals
                .extra
                .iter()
                .enumerate()
                .all(|(i, s)| (EXTRA_WATER..EXTRA_WATER + 2).contains(&i) || *s == [0.0; 4])
        );
    }
}
