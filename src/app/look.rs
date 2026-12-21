//! What round 2 of the Enhanced effects needs from the game each frame
//! ([`FrameParams::look`]), one function per track. The host's view and
//! each split-screen view call [`Game::look`] once the rest of their
//! parameters are set. Each track fills only its own function; the
//! renderer reads the result only for an Enhanced view.

use voxelcraft::session::PlayerSession;

use super::Game;
use crate::render::{FrameParams, look};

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
fn temporal(_game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Temporal {
    Default::default()
}

/// T2: screen reflections.
fn reflections(_game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Reflections {
    Default::default()
}

/// T3: flowing water, lava and heat haze.
fn water(_game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Water {
    Default::default()
}

/// T4: volumetric clouds and the night sky.
fn sky(_game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Sky {
    Default::default()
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

/// T7: surfaces.
fn surfaces(_game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Surfaces {
    Default::default()
}

/// T8: contact and coloured shadows.
fn shadows(_game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Shadows {
    Default::default()
}
