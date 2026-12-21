//! Surfaces, round 2 (T7): parallax, materials on mobs, block models and
//! ice, wetness by biome, and snow, all under Surface Detail
//! (`surfaceDetail`, `Globals::detail.y`). The shader side is surface.wgsl
//! and materials.wgsl; this holds the track's inputs. The surface shaders'
//! tests are in `surfaces.rs`.
//!
//! Nothing yet.

use super::{EXTRA_SURFACES, FrameParams, Globals};

/// T7's inputs. The app fills them in `app/look.rs`
/// (`FrameParams::look.surfaces`).
#[derive(Clone, Debug, Default)]
pub struct Inputs {}

/// Fills this track's two `Globals::extra` slots from its inputs, for an
/// Enhanced view (`post::inputs`). Nothing yet.
pub(super) fn track_inputs(p: &FrameParams, globals: &mut Globals) {
    let Inputs {} = &p.look.surfaces;
    let _slots = globals.extra_slots(EXTRA_SURFACES);
}
