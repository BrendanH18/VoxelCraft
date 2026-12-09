//! v1.9 Track 1: original art for Java 26.4's ice, snow brick, calcite and
//! chiseled soulshale blocks (`world::ice_calcite::t`, layers 5489..5499),
//! drawn with the material generator's helpers. Nothing is copied: each
//! tile is a palette-index grid built from integer maths, so it is the same
//! on every platform.
//!
//! - Packed ice bricks: running-bond 8 x 4 bricks of opaque blue ice.
//! - Chiseled packed ice: one bevelled block with a carved square motif.
//! - Snow bricks: large 8 x 8 bricks of packed snow.
//! - Calcite pillar: a fluted side (turned for pillars lying down) and an
//!   end ringed like the quartz pillar's.
//! - Polished calcite: one smooth bevelled block; its slab side is split
//!   into two courses at the half.
//! - Polished calcite bricks: 8 x 8 bricks in the polished shades.
//! - Chiseled soulshale: a dark blue-green stone carved with a soul motif
//!   whose grooves glow a pale soul blue.

use super::{
    CALCITE, Grid, N, Tile, bevel, carve, cracks, masonry_grid, paint, polished_grid, polished_palette, ramp,
    smooth_grid, square_ring, transpose,
};
use crate::world::ice_calcite::t;

/// Opaque packed ice: deep joint, shade, three faces, frosty light.
const PACKED_ICE: [u8; 3] = [146, 182, 240];
/// Snow: the same whites as the snow block, a little greyer in the joints.
const SNOW: [u8; 3] = [234, 240, 247];
/// Polished calcite: a smooth off-white.
const POLISHED_CALCITE: [u8; 3] = [222, 224, 218];
/// Soulshale: a dark blue-green stone.
const SOULSHALE: [u8; 3] = [62, 88, 92];
/// The glow in its grooves.
const SOUL: [u8; 3] = [118, 222, 226];

fn ice_palette() -> [[u8; 3]; 6] {
    ramp(PACKED_ICE, [640, 820, 950, 1000, 1040, 1150])
}

fn snow_palette() -> [[u8; 3]; 6] {
    ramp(SNOW, [880, 940, 975, 990, 1005, 1030])
}

fn packed_ice_bricks() -> Grid {
    let mut g = masonry_grid(5489, 8, 4, 4);
    cracks(&mut g, 5489, 1, 1);
    g
}

fn chiseled_packed_ice() -> Grid {
    let mut g = smooth_grid(5490, 20);
    bevel(&mut g);
    // A square groove inside the bevel, and a smaller one around a raised
    // centre.
    carve(&mut g, 1, |x, y| x < N - 1 && y < N - 1 && matches!(square_ring(x, y), 5 | 2));
    g
}

fn snow_bricks() -> Grid {
    masonry_grid(5491, 8, 8, 4)
}

/// Fluted calcite: grooves every fourth column, the column between lit on
/// its left edge.
fn calcite_pillar_side() -> Grid {
    let mut g = smooth_grid(5492, 16);
    carve(&mut g, 1, |x, _| x % 4 == 0);
    g
}

fn calcite_pillar_top() -> Grid {
    let mut g = smooth_grid(5494, 16);
    carve(&mut g, 1, |x, y| matches!(square_ring(x, y), 7 | 4 | 1));
    g
}

fn polished_calcite() -> Grid {
    polished_grid(5495, N)
}

/// Polished calcite cut in two courses: a joint along the half's lower edge
/// and the upper course's light just under it.
fn polished_calcite_slab_side() -> Grid {
    let mut g = polished_grid(5496, N);
    for (y, row) in g.iter_mut().enumerate() {
        for (x, c) in row.iter_mut().enumerate() {
            if y == N / 2 - 1 && x < N - 1 {
                *c = 1;
            } else if y == N / 2 && x < N - 1 && x > 0 {
                *c = 5;
            }
        }
    }
    g
}

fn polished_calcite_bricks() -> Grid {
    masonry_grid(5497, 8, 8, 4)
}

/// A carved face: a bevelled block, a square groove and a diamond around a
/// centre stud. Indices 0-5 are the stone's shades, 6 the groove's glow.
fn chiseled_soulshale() -> Grid {
    let mut g = smooth_grid(5498, 32);
    bevel(&mut g);
    for (y, row) in g.iter_mut().enumerate() {
        for (x, c) in row.iter_mut().enumerate() {
            if x == N - 1 || y == N - 1 {
                continue;
            }
            let diamond = x.abs_diff(7) + y.abs_diff(7);
            if square_ring(x, y) == 5 || diamond == 4 {
                *c = 6;
            } else if (square_ring(x, y) == 4 && (x == 3 || y == 3)) || (diamond == 5 && (x < 7 || y < 7)) {
                // The groove's upper and left walls stay in shade.
                *c = 1;
            } else if diamond == 0 {
                *c = 5;
            }
        }
    }
    g
}

fn soulshale_palette() -> [[u8; 3]; 7] {
    let p = ramp(SOULSHALE, [620, 800, 940, 1000, 1060, 1220]);
    [p[0], p[1], p[2], p[3], p[4], p[5], SOUL]
}

/// Draws every layer of the track.
pub(super) fn build(put: &mut impl FnMut(u16, Tile)) {
    let ice = ice_palette();
    put(t::PACKED_ICE_BRICKS, paint(&packed_ice_bricks(), &ice));
    put(t::CHISELED_PACKED_ICE, paint(&chiseled_packed_ice(), &ice));
    put(t::SNOW_BRICKS, paint(&snow_bricks(), &snow_palette()));
    let calcite = CALCITE.palette;
    let side = calcite_pillar_side();
    put(t::CALCITE_PILLAR_SIDE, paint(&side, calcite));
    put(t::CALCITE_PILLAR_SIDE_TURNED, paint(&transpose(&side), calcite));
    put(t::CALCITE_PILLAR_TOP, paint(&calcite_pillar_top(), calcite));
    let polished = polished_palette(POLISHED_CALCITE);
    put(t::POLISHED_CALCITE, paint(&polished_calcite(), &polished));
    put(t::POLISHED_CALCITE_SLAB_SIDE, paint(&polished_calcite_slab_side(), &polished));
    put(t::POLISHED_CALCITE_BRICKS, paint(&polished_calcite_bricks(), &polished));
    put(t::CHISELED_SOULSHALE, paint(&chiseled_soulshale(), &soulshale_palette()));
}

/// The layers [`build`] draws, in order.
#[cfg(test)]
pub(super) fn layers() -> Vec<u16> {
    (t::FIRST..t::END).collect()
}
