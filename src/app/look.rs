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

/// T5: the camera.
fn camera(_game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Camera {
    Default::default()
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

/// T8: contact and coloured shadows.
fn shadows(_game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Shadows {
    Default::default()
}
