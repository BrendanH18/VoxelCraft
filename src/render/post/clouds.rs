//! Volumetric clouds (`volumetricClouds`, round 2, T4): clouds with depth,
//! as one full-screen pass right after the translucent world, which still
//! draws the flat layer (`render/clouds.rs`). Reads the depth copy and
//! blends over the HDR image.
//!
//! It draws nothing yet: `draw` records no pass and [`PASSES`] is 0. Its
//! shader is `shaders/volumetric_clouds.wgsl`; give it `pub(super) const WGSL` and a line in
//! `stage_shaders_parse_and_validate` when it gets code.

use super::super::{EXTRA_SKY, FrameParams, Globals};
use super::{Kit, Recording, Stage};

/// The passes `draw` records at most, for the GPU timer (`super::PASSES`).
pub(super) const PASSES: u32 = 0;

/// T4's inputs: the moon's phase, rainbows, the aurora and lightning in
/// the sky. The app fills them in `app/look.rs` (`FrameParams::look.sky`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inputs {
    /// Java's moon phase, 0 for a full moon to 4 for a new one and on to 7
    /// (`visual/moon_phase`, the day count modulo 8).
    pub moon_phase: u8,
    /// How strong a rainbow is, 0 to 1: the air is still wet after rain
    /// and the rain itself has passed.
    pub rainbow: f32,
    /// The share of cold, snowy land round the eye, 0 to 1, for the aurora.
    pub snowy: f32,
    /// The nearest lightning bolt that shows, camera-relative x and z.
    pub bolt: Option<[f32; 2]>,
}

/// Fills this track's two `Globals::extra` slots from its inputs, for an
/// Enhanced view (`post::inputs`).
pub(super) fn track_inputs(p: &FrameParams, globals: &mut Globals) {
    let Inputs { moon_phase, rainbow, snowy, bolt } = &p.look.sky;
    let [bolt_x, bolt_z] = bolt.unwrap_or([0.0; 2]);
    let slots = globals.extra_slots(EXTRA_SKY);
    slots[0] = [0.0, 0.0, 0.0, f32::from(moon_phase % 8)];
    slots[1] = [rainbow.clamp(0.0, 1.0), snowy.clamp(0.0, 1.0), bolt_x, bolt_z];
}

pub(super) struct Clouds {}

impl Clouds {
    pub fn new(_kit: &Kit) -> Self {
        Self {}
    }

    /// Drop the view-sized images and keep the pipelines.
    pub fn release(&mut self) {}

    pub fn draw(&mut self, _encoder: &mut Recording, _stage: &Stage<'_>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `sky_scatter` in sky_common.wgsl.
    fn sky_scatter(p: [i32; 3]) -> [f32; 3] {
        let mut v = p.map(|c| (c as u32).wrapping_mul(1664525).wrapping_add(1013904223));
        let mix = |v: &mut [u32; 3]| {
            v[0] = v[0].wrapping_add(v[1].wrapping_mul(v[2]));
            v[1] = v[1].wrapping_add(v[2].wrapping_mul(v[0]));
            v[2] = v[2].wrapping_add(v[0].wrapping_mul(v[1]));
        };
        mix(&mut v);
        v = v.map(|c| c ^ (c >> 16));
        mix(&mut v);
        v.map(|c| (c >> 8) as f32 / 16777215.0)
    }

    /// The moon's brightness is Java's for its phase, the table
    /// `app/mobs.rs` gives the mobs, and the night sky's changes all vanish
    /// at the full moon.
    #[test]
    fn the_moon_follows_javas_phases() {
        let sky = include_str!("../shaders/sky_common.wgsl");
        assert!(sky.contains("return abs(g.extra[EXTRA_SKY].w - 4.0) * 0.25;"));
        let java = [1.0, 0.75, 0.5, 0.25, 0.0, 0.25, 0.5, 0.75];
        for (phase, want) in java.into_iter().enumerate() {
            assert_eq!((phase as f32 - 4.0).abs() * 0.25, want, "phase {phase}");
        }
        for full in [
            "let moonless = night * 0.38 * (1.0 - moon_bright());",
            "* (1.0 + 0.25 * (1.0 - bright));",
            "let phase = 1.0 - 0.985 * (1.0 - moon_lit(cell));",
        ] {
            assert!(sky.contains(full), "{full}");
        }
        assert!(include_str!("../shaders/clouds.wgsl").contains("* (1.0 - 0.95 * (1.0 - moon_bright()));"));
    }

    /// Shooting stars are rare, come round with the clock's hour and end
    /// inside their own 4-second slot, so none is cut short or doubled.
    #[test]
    fn shooting_stars_keep_to_their_slots() {
        let sky = include_str!("../shaders/sky_common.wgsl");
        for line in [
            "let slot = floor(g.sun.w * 0.25);",
            "let pick = sky_scatter(vec3<i32>(id, 4099, 77));",
            "if pick.x >= 0.09 { return vec3<f32>(0.0); }",
            "let shape = sky_scatter(vec3<i32>(id, 4099, 78));",
            "let life = 0.45 + 0.55 * shape.x;",
            "let age = (g.sun.w - slot * 4.0 - pick.y * (3.9 - life)) / life;",
        ] {
            assert!(sky.contains(line), "{line}");
        }
        let mut count = 0;
        for id in 0..900 {
            let pick = sky_scatter([id, 4099, 77]);
            if pick[0] >= 0.09 {
                continue;
            }
            count += 1;
            let life = 0.45 + 0.55 * sky_scatter([id, 4099, 78])[0];
            let start = pick[1] * (3.9 - life);
            assert!(start >= 0.0 && start + life <= 3.9 + 1e-5, "slot {id}");
        }
        // About one every 37 seconds of the night sky's hour.
        assert_eq!(count, 97);
        // The scene that shows one (`shooting-star` in tools/capture_scenes.json).
        let id = 23;
        let pick = sky_scatter([id, 4099, 77]);
        let life = 0.45 + 0.55 * sky_scatter([id, 4099, 78])[0];
        let age = (94.36 - id as f32 * 4.0 - pick[1] * (3.9 - life)) / life;
        assert!(pick[0] < 0.09 && (0.2..0.8).contains(&age), "{age}");
    }

    /// The moon's phase and the sky's inputs reach their slots.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_sky_inputs_reach_their_slots() {
        use super::super::super::surface_tests::scene;
        use bytemuck::Zeroable;
        let mut p = scene();
        p.look.sky = Inputs { moon_phase: 11, rainbow: 2.0, snowy: 0.5, bolt: Some([-30.0, 12.5]) };
        let mut g = Globals::zeroed();
        track_inputs(&p, &mut g);
        assert_eq!(g.extra[EXTRA_SKY][3], 3.0, "phases wrap at eight");
        assert_eq!(g.extra[EXTRA_SKY + 1], [1.0, 0.5, -30.0, 12.5]);
        let mut others = g.extra;
        others[EXTRA_SKY] = [0.0; 4];
        others[EXTRA_SKY + 1] = [0.0; 4];
        assert!(others.iter().all(|s| *s == [0.0; 4]), "only T4's slots");
    }
}
