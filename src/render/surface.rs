//! Surfaces, round 2 (T7): parallax, materials on mobs, block models and
//! ice, wetness by biome, and snow, all under Surface Detail
//! (`surfaceDetail`, `Globals::detail.y`). The shader side is surface.wgsl,
//! surface_common.wgsl and the material parts of entity.wgsl and
//! block_model.wgsl; this holds the track's inputs. The surface shaders'
//! tests are in `surfaces.rs`.
//!
//! The weather a surface sees comes in two parts. [`Weathering`] eases how
//! wet open ground is and how white snowfall has made it toward the
//! weather, over seconds. Where each falls comes from the biomes' snow
//! lines on a coarse grid round the eye ([`Inputs::cells`]): 5 x 5 cells
//! of 32 blocks, aligned to the world, which the shader blends between.

use glam::DVec3;

use super::{EXTRA_SURFACES, FrameParams, Globals};

/// A weather cell's side in blocks (`WEATHER_CELL` in surface_common.wgsl).
pub const CELL: f64 = 32.0;
/// Cells across the grid, the eye's in the middle.
pub const SPAN: usize = 5;
/// A cell's code: 0 to 59 snows from height 64.5 + 4 code up and rains
/// below it, then these (as surface_common.wgsl has them).
pub const SNOW_EVERYWHERE: u8 = 60;
pub const RAIN_ONLY: u8 = 61;
pub const DRY: u8 = 62;

/// T7's inputs. The app fills them in `app/look.rs`
/// (`FrameParams::look.surfaces`).
#[derive(Clone, Debug)]
pub struct Inputs {
    /// How wet open surfaces are where it rains, 0 to 1.
    pub wet: f32,
    /// How white open ground is where it snows, 0 to 1.
    pub snow: f32,
    /// The eye's height in blocks.
    pub eye_y: f32,
    /// The cells' codes, rows of increasing z with x increasing along each.
    pub cells: [u8; SPAN * SPAN],
}

impl Default for Inputs {
    fn default() -> Self {
        Inputs { wet: 0.0, snow: 0.0, eye_y: 0.0, cells: [DRY; SPAN * SPAN] }
    }
}

impl Inputs {
    /// The inputs for an eye at `camera` under `weathering`, with
    /// `snow_line` a column's line (`World::snow_line_at`: `i16::MAX` in a
    /// dry biome, `i16::MIN` where it always snows, `None` unloaded).
    pub fn new(weathering: &Weathering, camera: DVec3, snow_line: impl Fn(i32, i32) -> Option<i16>) -> Self {
        Inputs { wet: weathering.wet, snow: weathering.snow, eye_y: camera.y as f32, cells: cells(camera, snow_line) }
    }

    /// The two `Globals::extra` slots, as surface_common.wgsl reads them:
    /// [0].x the wet and snow amounts in 6 bits each and the last cell's
    /// code above them, [0].y the eye's height, then four 6-bit codes in
    /// each of the other six floats. Every whole number stays below 2^24,
    /// so a float holds it exactly.
    fn pack(&self) -> [[f32; 4]; 2] {
        let amount = |v: f32| (v.clamp(0.0, 1.0) * 63.0).round() as u32;
        let last = SPAN * SPAN - 1;
        let head = amount(self.wet) | amount(self.snow) << 6 | u32::from(self.cells[last] & 63) << 12;
        let mut words = [0u32; 6];
        for (n, &code) in self.cells[..last].iter().enumerate() {
            words[n / 4] |= u32::from(code & 63) << (6 * (n % 4));
        }
        let [a, b, c, d, e, f] = words.map(|w| w as f32);
        [[head as f32, self.eye_y, a, b], [c, d, e, f]]
    }
}

/// The code of a snow line (see [`Inputs::new`]).
pub fn code(line: i16) -> u8 {
    match line {
        i16::MAX => DRY,
        i16::MIN => SNOW_EVERYWHERE,
        line if line > 300 => RAIN_ONLY,
        // The first code whose height is at or above the line.
        line => ((f64::from(line) - 64.5) / 4.0).ceil().clamp(0.0, 59.0) as u8,
    }
}

/// The cell the eye is in, as the shader works it out from the eye's place
/// in its 128 blocks (`Globals::environment.zw`, a float).
fn eye_cell(at: f64) -> i64 {
    let within = at.rem_euclid(128.0) as f32;
    let block = ((at - f64::from(within)) / 128.0).round() as i64;
    block * 4 + (within / CELL as f32).floor() as i64
}

/// The grid's codes round the eye: in each cell, the code most of five
/// columns there give (its middle and four quarter points; the middle wins
/// a tie). Cells with no loaded column take the eye's code.
pub fn cells(camera: DVec3, snow_line: impl Fn(i32, i32) -> Option<i16>) -> [u8; SPAN * SPAN] {
    let eye = snow_line(camera.x.floor() as i32, camera.z.floor() as i32).map_or(DRY, code);
    let (cx, cz) = (eye_cell(camera.x), eye_cell(camera.z));
    let half = (SPAN / 2) as i64;
    let mut out = [eye; SPAN * SPAN];
    for (n, cell) in out.iter_mut().enumerate() {
        let x0 = ((cx - half + (n % SPAN) as i64) * CELL as i64) as i32;
        let z0 = ((cz - half + (n / SPAN) as i64) * CELL as i64) as i32;
        // Each code seen and how often, in the order first seen.
        let mut seen = [(0u8, 0u8); 5];
        let mut kinds = 0;
        for (dx, dz) in [(16, 16), (8, 8), (24, 8), (8, 24), (24, 24)] {
            let Some(line) = snow_line(x0.saturating_add(dx), z0.saturating_add(dz)) else { continue };
            let c = code(line);
            match seen[..kinds].iter_mut().find(|(k, _)| *k == c) {
                Some((_, count)) => *count += 1,
                None => {
                    seen[kinds] = (c, 1);
                    kinds += 1;
                }
            }
        }
        // `max_by_key` keeps the last of equals, so look from the end.
        if let Some(&(c, _)) = seen[..kinds].iter().rev().max_by_key(|(_, count)| *count) {
            *cell = c;
        }
    }
    out
}

/// How wet open ground is and how white snowfall has made it, eased toward
/// the weather: rain soaks the ground in seconds and it dries over most of
/// a minute; snow settles over most of a minute and melts more slowly
/// still. Visual only, never saved: a world loads with the ground as the
/// weather has it. The app updates it each game tick.
#[derive(Clone, Copy, Debug, Default)]
pub struct Weathering {
    pub wet: f32,
    pub snow: f32,
    started: bool,
}

impl Weathering {
    /// Seconds from dry to soaked, and back.
    pub const WETTING: f32 = 6.0;
    pub const DRYING: f32 = 45.0;
    /// Seconds from bare to white, and back.
    pub const SETTLING: f32 = 40.0;
    pub const MELTING: f32 = 60.0;

    /// `dt` seconds of weather falling at `level` (Java's rain level, 0
    /// to 1, 0 where the dimension has no weather).
    pub fn update(&mut self, dt: f32, level: f32) {
        let level = level.clamp(0.0, 1.0);
        if !self.started {
            *self = Weathering { wet: level, snow: level, started: true };
            return;
        }
        let ease = |now: f32, up: f32, down: f32| {
            if level > now { (now + dt / up).min(level) } else { (now - dt / down).max(level) }
        };
        self.wet = ease(self.wet, Self::WETTING, Self::DRYING);
        self.snow = ease(self.snow, Self::SETTLING, Self::MELTING);
    }
}

/// Fills this track's two `Globals::extra` slots from its inputs, for an
/// Enhanced view (`post::inputs`).
pub(super) fn track_inputs(p: &FrameParams, globals: &mut Globals) {
    *globals.extra_slots(EXTRA_SURFACES) = p.look.surfaces.pack();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// surface_common.wgsl's `weather_code`, on the packed floats.
    fn shader_code(slots: &[[f32; 4]; 2], n: usize) -> u8 {
        if n == 24 {
            return ((slots[0][0] as u32 >> 12) & 63) as u8;
        }
        let word = n / 4 + 2;
        ((slots[word / 4][word % 4] as u32 >> (6 * (n % 4))) & 63) as u8
    }

    #[test]
    fn the_shader_reads_back_what_is_packed() {
        let common = include_str!("shaders/surface_common.wgsl");
        for line in [
            "const WEATHER_CELL: f32 = 32.0;",
            "const SNOW_EVERYWHERE: u32 = 60u;",
            "const RAIN_ONLY: u32 = 61u;",
            "const DRY: u32 = 62u;",
            "if n == 24u { return (u32(g.extra[EXTRA_SURFACES].x) >> 12u) & 63u; }",
            "let word = n / 4u + 2u;",
            "return (u32(g.extra[EXTRA_SURFACES + word / 4u][word % 4u]) >> (6u * (n % 4u))) & 63u;",
            "let amount = vec2<f32>(f32(packed & 63u), f32((packed >> 6u) & 63u)) / 63.0;",
            "let y = rel.y + g.extra[EXTRA_SURFACES].y;",
            "if code == SNOW_EVERYWHERE || y >= 64.5 + 4.0 * f32(code) { return vec2<f32>(0.0, 1.0); }",
        ] {
            assert!(common.contains(line), "surface_common.wgsl no longer has: {line}");
        }
        let mut cells = [0u8; 25];
        for (n, c) in cells.iter_mut().enumerate() {
            *c = [DRY, RAIN_ONLY, SNOW_EVERYWHERE, 0, 14, 59][n % 6];
        }
        let inputs = Inputs { wet: 0.5, snow: 1.0, eye_y: 71.5, cells };
        let slots = inputs.pack();
        for (n, &c) in cells.iter().enumerate() {
            assert_eq!(shader_code(&slots, n), c, "cell {n}");
        }
        let head = slots[0][0] as u32;
        assert_eq!((head & 63, (head >> 6) & 63), (32, 63));
        assert_eq!(slots[0][1], 71.5);
        for v in slots.iter().flatten() {
            assert!(*v < (1 << 24) as f32 && v.fract() == 0.0 || *v == 71.5);
        }
        // Nothing falls on a view whose inputs were never filled.
        assert_eq!(Inputs::default().pack()[0][0] as u32 & 4095, 0);
    }

    #[test]
    fn snow_lines_take_the_first_height_at_or_above_them() {
        assert_eq!(code(i16::MAX), DRY);
        assert_eq!(code(i16::MIN), SNOW_EVERYWHERE);
        assert_eq!(code(600), RAIN_ONLY);
        assert_eq!(code(20), 0);
        // Java's 0.2, 0.25 and 0.3 biomes snow from 120, 160 and 200.
        for line in [120i16, 160, 200, 80, 300] {
            let c = code(line);
            let height = 64.5 + 4.0 * f32::from(c);
            assert!(height >= f32::from(line) && height - 4.0 < f32::from(line), "{line}: {c}");
        }
    }

    /// The cells the CPU fills are the cells the shader's blend reads.
    #[test]
    fn the_grid_lines_up_with_the_world() {
        for camera in [0.5, -0.25, 31.99, 32.01, 127.999, -128.001, 4096.3, -100_000.7, 1.0e6 + 0.125] {
            let c = eye_cell(camera);
            let within = (camera.rem_euclid(128.0) as f32) % CELL as f32;
            for offset in [-70.3f64, -40.0, -5.5, 0.0, 9.25, 33.0, 66.6] {
                let world = camera + offset;
                // The shader: s = (rel + m) / 32 + 1.5, cells from grid index 0.
                let q = (offset as f32 + within) / CELL as f32 + 2.0;
                if (q - q.round()).abs() < 1e-3 || !(0.0..5.0).contains(&q) {
                    continue;
                }
                assert_eq!(c - 2 + q.floor() as i64, (world / CELL).floor() as i64, "{camera} {offset}");
            }
        }
    }

    #[test]
    fn a_cell_is_what_most_of_it_is() {
        // Snow west of x = 50 and desert east of it, nothing loaded at
        // z = -40 and north of it.
        let line = |x: i32, z: i32| (z > -40).then_some(if x < 50 { i16::MIN } else { i16::MAX });
        let grid = cells(DVec3::new(10.0, 70.0, 10.0), line);
        // The eye's cell is (0, 0); the grid starts at cell -2.
        let at = |i: i64, j: i64| grid[((j + 2) * 5 + (i + 2)) as usize];
        assert_eq!(at(0, 0), SNOW_EVERYWHERE);
        assert_eq!(at(1, 0), SNOW_EVERYWHERE, "three of x 40, 48, 56, 40, 56 are west of 50");
        assert_eq!(at(2, 0), DRY);
        assert_eq!(at(-2, 2), SNOW_EVERYWHERE);
        assert_eq!(at(2, -1), DRY);
        // Row -2 (z -64 to -32) samples z -48, -56 and -40: none loaded,
        // so its cells take the eye's code.
        assert_eq!(at(2, -2), SNOW_EVERYWHERE);
        let none = cells(DVec3::new(10.0, 70.0, 10.0), |_, _| None);
        assert!(none.iter().all(|&c| c == DRY));
    }

    #[test]
    fn rain_soaks_fast_and_snow_settles_slowly() {
        let mut w = Weathering::default();
        w.update(0.05, 0.0);
        assert_eq!((w.wet, w.snow), (0.0, 0.0), "a world loads as its weather is");
        fn steps(w: &mut Weathering, seconds: f32, level: f32) {
            for _ in 0..(seconds * 20.0).round() as usize {
                w.update(0.05, level);
            }
        }
        steps(&mut w, Weathering::WETTING, 1.0);
        assert!((w.wet - 1.0).abs() < 1e-4 && (w.snow - Weathering::WETTING / Weathering::SETTLING).abs() < 1e-3);
        steps(&mut w, Weathering::SETTLING, 1.0);
        assert!((w.snow - 1.0).abs() < 1e-4);
        steps(&mut w, Weathering::DRYING / 2.0, 0.0);
        assert!((w.wet - 0.5).abs() < 1e-3, "{}", w.wet);
        assert!(w.snow > 0.6, "snow melts more slowly than the ground dries");
        steps(&mut w, Weathering::MELTING, 0.0);
        assert_eq!((w.wet, w.snow), (0.0, 0.0));
        let mut loaded = Weathering::default();
        loaded.update(0.05, 0.8);
        assert_eq!((loaded.wet, loaded.snow), (0.8, 0.8), "a world that loads in rain is already wet");
    }
}
