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

/// T3: flowing water, lava and heat haze. Distortion Effects, the water's
/// colour at the eye and, for an eye in water, how far up the surface is
/// (through water to the first cell open to the air, at most
/// [`SURFACE_REACH`] blocks up) and the sky's light over it.
fn water(game: &Game, params: &FrameParams, _player: &PlayerSession) -> look::Water {
    use crate::world::block::Fluid;
    use voxelcraft::world::biome_tint::TintKind;
    let eye = params.camera;
    let cell = eye.floor().as_ivec3();
    let mut water = look::Water {
        distortion: game.settings.distortion,
        water: game.world.biome_tint(cell.x, cell.z, TintKind::Water).unwrap_or(TintKind::Water.reference()),
        ..Default::default()
    };
    if params.medium != voxelcraft::atmosphere::Medium::Water {
        return water;
    }
    for y in 0..SURFACE_REACH {
        let p = cell + glam::IVec3::Y * y;
        let Some(b) = game.world.get_block(p) else { break };
        if b.fluid() == Some(Fluid::Water) || b.is_waterlogged() {
            continue;
        }
        if y > 0 && !b.is_solid() {
            // A source's surface lies 2/16 under its cell's top, and so
            // does that of a waterlogged block.
            let top = game.world.get_block(p - glam::IVec3::Y).filter(|b| b.is_fluid()).map_or(2, |b| b.fluid_drop());
            water.surface = Some((f64::from(p.y) - f64::from(top) / 16.0 - eye.y) as f32);
            water.daylight = game.world.sky_light(p).map_or(0.0, |l| f32::from(l) / 15.0);
        }
        break;
    }
    water
}

/// How far up [`water`] looks for the surface.
const SURFACE_REACH: i32 = 48;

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

/// T7: surfaces.
fn surfaces(_game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Surfaces {
    Default::default()
}

/// T8: contact and coloured shadows.
fn shadows(_game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Shadows {
    Default::default()
}
