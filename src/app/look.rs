//! What round 2 of the Enhanced effects needs from the game each frame
//! ([`FrameParams::look`]), one function per track. The host's view and
//! each split-screen view call [`Game::look`] once the rest of their
//! parameters are set. Each track fills only its own function; the
//! renderer reads the result only for an Enhanced view.

use glam::IVec3;
use voxelcraft::session::PlayerSession;

use super::Game;
use crate::render::{FrameParams, look};
use crate::world::terrain::Dimension;

impl Game {
    /// Every track's inputs for a view of `player`, after `params` has the
    /// view's camera and atmosphere.
    pub(super) fn look(&self, params: &FrameParams, player: &PlayerSession) -> look::Look {
        look::Look {
            temporal: temporal(self, params, player),

            reflections: reflections(self, params, player),

            water: water(self, params, player),

            sky: sky(self, params, player),

            camera: camera(self, params, player),

            lights: lights(self, params, player),

            surfaces: surfaces(self, params, player),

            shadows: shadows(self, params, player),
        }
    }
}

/// T1: temporal smoothing, Render Scale and motion blur.
fn temporal(game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Temporal {
    let shared = game.agents.host.is_some() || game.lan.host.is_some() || game.lan.client.is_some();
    look::Temporal { paused: super::pauses_simulation(game.menu.pauses(), shared) }
}

/// T2: screen reflections.
fn reflections(_game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Reflections {
    Default::default()
}

/// T3: flowing water, lava and heat haze.
fn water(_game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Water {
    Default::default()
}

/// T4: volumetric clouds and the night sky: the moon's phase, how wet the
/// air still is after rain, how much of the land round the eye is cold and
/// the nearest lightning bolt. All of them belong to the Overworld's sky.
fn sky(game: &Game, params: &FrameParams, _player: &PlayerSession) -> look::Sky {
    if params.dimension != Dimension::Overworld {
        return Default::default();
    }
    let mut memory = game.sky_memory.get();
    let rain = game.weather.rain_level();
    let wet = memory.wetness(game.clock.ticks(), rain);
    let cell = params.camera.floor().as_ivec3();
    let cell = IVec3::new(cell.x, cell.y.clamp(SURFACE.0, SURFACE.1), cell.z);
    // Rain that fell as rain, where it falls at all.
    let rainbow = if wet > 0.0 {
        let here = game.world.biome_at(cell);
        if here.is_dry() || here.is_cold() { 0.0 } else { rainbow(wet, rain) }
    } else {
        0.0
    };
    // The aurora shows only in the dark; the sun is well down by then.
    let snowy = if params.sun_dir.y < 0.2 { memory.snowy(cell, |p| game.world.biome_at(p).is_cold()) } else { 0.0 };
    game.sky_memory.set(memory);
    let bolt = if game.settings.hide_lightning_flashes {
        None
    } else {
        game.mobs
            .entities
            .lightning
            .iter()
            .filter(|b| b.visible())
            .map(|b| b.pos - params.camera)
            .min_by(|a, b| (a.x * a.x + a.z * a.z).total_cmp(&(b.x * b.x + b.z * b.z)))
            .map(|d| [d.x as f32, d.z as f32])
    };
    look::Sky { moon_phase: game.day_count.rem_euclid(8) as u8, rainbow, snowy, bolt }
}

/// The ticks the air takes to dry after rain. The rainbow holds for the
/// first two thirds of them and fades over the rest.
const DRYING_TICKS: f32 = 2400.0;

/// The heights the land's biomes are read between: the eye's, kept near
/// the surface so caves and the sky above don't count.
const SURFACE: (i32, i32) = (63, 160);

/// Where the land's cold share is read round the eye, 48 blocks each way.
const AROUND: [(i32, i32); 5] = [(0, 0), (48, 0), (-48, 0), (0, 48), (0, -48)];

/// What the sky remembers between frames: how wet the air is, and the
/// cold share of the land round the last 16-block cell it was read in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct SkyMemory {
    tick: u64,
    wet: f32,
    snowy_at: Option<IVec3>,
    snowy: f32,
}

impl SkyMemory {
    /// Wet through while it rains (Java's `isRaining`, above 0.2), then
    /// drying over [`DRYING_TICKS`] of game time.
    fn wetness(&mut self, tick: u64, rain: f32) -> f32 {
        let since = tick.saturating_sub(self.tick) as f32;
        self.tick = tick;
        self.wet = if rain > 0.2 { 1.0 } else { (self.wet - since / DRYING_TICKS).max(0.0) };
        self.wet
    }

    /// The share of [`AROUND`] that is cold, read again only when the eye
    /// moves to another 16-block cell.
    fn snowy(&mut self, cell: IVec3, cold: impl Fn(IVec3) -> bool) -> f32 {
        let key = cell >> 4;
        if self.snowy_at != Some(key) {
            let count = AROUND.iter().filter(|(x, z)| cold(cell + IVec3::new(*x, 0, *z))).count();
            self.snowy = count as f32 / AROUND.len() as f32;
            self.snowy_at = Some(key);
        }
        self.snowy
    }
}

/// The bow's strength: while the air is wet and once the rain has all
/// but stopped.
fn rainbow(wet: f32, rain: f32) -> f32 {
    smoothstep(0.0, 0.35, wet) * (1.0 - smoothstep(0.02, 0.3, rain))
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// T5: the camera: Blindness, the sky light and thunder at the eye, and
/// colour grading's moods round it.
fn camera(game: &Game, params: &FrameParams, player: &PlayerSession) -> look::Camera {
    use crate::world::terrain::Dimension;
    use voxelcraft::simulation::effects::Effect;
    let mut camera = look::Camera::default();
    if !params.enhanced_graphics {
        return camera;
    }
    // Java's Blindness fog fades over its last second.
    let blind = player.vitals.effects.get(Effect::Blindness);
    camera.blindness = blind.map_or(0.0, |e| (e.ticks as f32 / 20.0).min(1.0));
    let eye = params.camera.floor().as_ivec3();
    camera.sky_light = game.world.sky_light(eye).map_or(1.0, |l| f32::from(l) / 15.0);
    if params.dimension == Dimension::Overworld {
        camera.thunder = game.weather.thunder_level();
        if params.effects.color_grading != crate::render::Quality::Off {
            moods(game, params.camera, &mut camera);
        }
    }
    camera
}

/// The biomes round the eye for colour grading: nine on a 12-block grid
/// fixed to the world, weighed by a quadratic B-spline of the eye's place,
/// so the mood turns smoothly as the eye moves and nine lookups do.
fn moods(game: &Game, camera: glam::DVec3, inputs: &mut look::Camera) {
    const STEP: f64 = 12.0;
    let middle = (camera / STEP).round();
    let spline = |f: f64| [0.5 * (0.5 - f).powi(2), 0.75 - f * f, 0.5 * (0.5 + f).powi(2)];
    let (wx, wz) = (spline(camera.x / STEP - middle.x), spline(camera.z / STEP - middle.z));
    for (i, wx) in wx.into_iter().enumerate() {
        for (j, wz) in wz.into_iter().enumerate() {
            let x = (middle.x + i as f64 - 1.0) * STEP;
            let z = (middle.z + j as f64 - 1.0) * STEP;
            let at = glam::IVec3::new(x as i32, camera.y.floor() as i32, z as i32);
            inputs.add_biome(game.world.biome_at(at).name(), (wx * wz) as f32);
        }
    }
}

/// T6: dynamic lights, volumetric fog and particles.
fn lights(_game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Lights {
    Default::default()
}

/// T7: surfaces: how wet and snowy the weather has made open ground, and
/// where it rains and snows round the eye.
fn surfaces(game: &Game, params: &FrameParams, _player: &PlayerSession) -> look::Surfaces {
    if !params.dimension.has_sky() {
        return Default::default();
    }
    look::Surfaces::new(&game.weathering, params.camera, |x, z| game.world.snow_line_at(x, z))
}

/// T8: contact and coloured shadows, and the moon's phase for its light:
/// Java's count from the day, as `moon_brightness` in mobs.rs has it.
fn shadows(game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Shadows {
    look::Shadows { moon_phase: game.day_count.rem_euclid(8) as u8 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The air stays wet through the rain and dries over two minutes of
    /// game time after it; the bow shows only once the rain has stopped.
    #[test]
    fn the_air_dries_after_rain() {
        let mut memory = SkyMemory::default();
        assert_eq!(memory.wetness(10, 0.0), 0.0);
        assert_eq!(memory.wetness(20, 1.0), 1.0);
        assert_eq!(rainbow(1.0, 1.0), 0.0, "no bow in the rain");
        assert_eq!(memory.wetness(1220, 0.0), 0.5);
        assert_eq!(rainbow(memory.wet, 0.0), 1.0);
        // A second look in the same tick (split screen) changes nothing.
        assert_eq!(memory.wetness(1220, 0.0), 0.5);
        assert!(rainbow(memory.wetness(2100, 0.0), 0.0) < 0.5);
        assert_eq!(memory.wetness(2500, 0.0), 0.0);
        assert_eq!(memory.wetness(9000, 0.0), 0.0);
        assert_eq!(rainbow(0.0, 0.0), 0.0);
        // Rain coming back wets it through again; a clock that went back
        // (a world loaded again) doesn't make the air wetter.
        assert_eq!(memory.wetness(9010, 0.5), 1.0);
        assert_eq!(memory.wetness(100, 0.0), 1.0);
    }

    /// The cold share is a count of the five places round the eye, read
    /// once a 16-block cell.
    #[test]
    fn the_cold_share_is_read_once_a_cell() {
        let mut memory = SkyMemory::default();
        let reads = std::cell::Cell::new(0);
        let cold = |p: IVec3| {
            reads.set(reads.get() + 1);
            p.x < 0
        };
        assert_eq!(memory.snowy(IVec3::new(8, 70, 8), cold), 0.2);
        assert_eq!(reads.get(), 5);
        assert_eq!(memory.snowy(IVec3::new(15, 75, 0), cold), 0.2);
        assert_eq!(reads.get(), 5, "the same cell");
        assert_eq!(memory.snowy(IVec3::new(-30, 70, 8), cold), 0.8);
        assert_eq!(reads.get(), 10);
    }
}
