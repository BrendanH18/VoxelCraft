//! What round 2 of the Enhanced effects needs from the game each frame,
//! beyond the rest of [`FrameParams`](super::FrameParams): one part per
//! track, each defined in the track's own module. The app fills them in
//! `app/look.rs`, one function per track. The renderer reads them only
//! for an Enhanced view, where each track's `track_inputs` turns its part
//! into its two `Globals::extra` slots.

/// T1: temporal smoothing, Render Scale and motion blur.
pub use super::post::temporal::Inputs as Temporal;

/// T2: screen reflections.
pub use super::post::reflections::Inputs as Reflections;

/// T3: flowing water, lava and heat haze.
pub use super::post::haze::Inputs as Water;

/// T4: volumetric clouds and the night sky.
pub use super::post::clouds::Inputs as Sky;

/// T5: the camera.
pub use super::post::exposure::Inputs as Camera;

/// T6: dynamic lights, volumetric fog and particles.
pub use super::lights::Inputs as Lights;

/// T7: surfaces.
pub use super::surface::{Inputs as Surfaces, Weathering};

/// T8: contact and coloured shadows.
pub use super::post::contact::Inputs as Shadows;

/// Every track's inputs. All default until the app fills them.
#[derive(Clone, Debug, Default)]
pub struct Look {
    pub temporal: Temporal,

    pub reflections: Reflections,

    pub water: Water,

    pub sky: Sky,

    pub camera: Camera,

    pub lights: Lights,

    pub surfaces: Surfaces,

    pub shadows: Shadows,
}
