//! Finishing marks for the grass bank, woodland and village material set.
//! Work in the original 16x16 tiles. The world, hands, items, recipes and
//! debris all see the same palette. No new layer or block identifiers.

use super::{FxHashMap, N, Tile, hu, tex};

fn shift(pixel: &mut [u8; 4], rgb: [i8; 3]) {
    for (channel, step) in pixel.iter_mut().zip(rgb) {
        *channel = channel.saturating_add_signed(step);
    }
}

fn mark(tile: &mut Tile, x: usize, y: usize, step: i8) {
    shift(&mut tile[y * N + x], [step; 3]);
}

fn turf(tile: &mut Tile) {
    // A broken fringe of paired blades over the dark lip, two tufts whose
    // roots curl into the earth, and a small, warm stone in the soil.
    for (x, length) in [(2, 2), (6, 1), (11, 3), (14, 1)] {
        let base = (0..8)
            .find(|y| {
                let p = tile[y * N + x];
                p[0] > p[1]
            })
            .unwrap_or(4);
        for y in base..base + length {
            tile[y * N + x] = if y + 1 == base + length { [73, 104, 45, 255] } else { [88, 125, 53, 255] };
            shift(&mut tile[y * N + x - 1], [-9, -8, -5]);
        }
        mark(tile, x, base + length, -19);
        if length > 1 {
            tile[(base + length + 1) * N + x] = [161, 119, 79, 255];
            mark(tile, x + 1, base + length + 2, 13);
        }
    }
    tile[12 * N + 7] = [159, 133, 105, 255];
    tile[12 * N + 8] = [144, 118, 91, 255];
    mark(tile, 8, 13, -18);
}

fn timber(tile: &mut Tile, spruce: bool) {
    // Narrow, pointed growth rings run round the branch scar. Give the
    // left ridge light and carry the split above and below the knot.
    let (x, y) = if spruce { (10, 5) } else { (4, 9) };
    for (dx, dy, shade) in [
        (0, -4, -12),
        (0, -3, -22),
        (-1, -2, -16),
        (1, -2, -9),
        (-2, -1, 13),
        (-1, -1, -20),
        (0, -1, 10),
        (1, -1, -13),
        (-2, 0, 14),
        (-1, 0, -21),
        (0, 0, -32),
        (1, 0, -12),
        (-2, 1, 9),
        (-1, 1, -13),
        (0, 1, -9),
        (1, 1, -14),
        (0, 2, -19),
        (1, 2, 8),
        (0, 3, -9),
    ] {
        mark(tile, (x + dx) as usize, (y + dy) as usize, shade);
    }
}

fn boards(tile: &mut Tile, spruce: bool) {
    // Keep the existing butt joints. End grain carries short splits and
    // a return highlight that dies out before the next board.
    for board in 0..4 {
        let y = board * 4 + 1;
        let joint = (0..N).min_by_key(|x| tile[y * N + x][0]).unwrap();
        let length = if (board % 2 == 0) ^ spruce { 3 } else { 1 };
        for step in 1..=length {
            let x = (joint + N - step) % N;
            mark(tile, x, y + 1, -13 + 3 * step as i8);
            mark(tile, x, y, 8 - 2 * step as i8);
        }
        let x = (joint + 2) % N;
        mark(tile, x, y, -20);
        mark(tile, x, y + 1, 9);
        mark(tile, joint, y - 1, 9);
    }
}

fn stone(tile: &mut Tile, seed: u32) {
    // A chipped edge is lighter on the exposed face and warmer on its
    // return. Leave the straight mortar seams exactly where they were.
    let base = *tile;
    for y in 1..N - 1 {
        for x in 1..N - 1 {
            let i = y * N + x;
            let c = base[i][0];
            let rim = c.saturating_sub(base[i - N][0]);
            let tooth = hu(seed, x, y, 73);
            if rim > 16 && tooth & 3 == 0 {
                shift(&mut tile[i], [13, 13, 10]);
                shift(&mut tile[i + N], [-7, -6, -4]);
            } else if c > 95 && tooth & 15 == 1 {
                shift(&mut tile[i], [-11, -10, -7]);
                shift(&mut tile[i - 1], [4, 5, 6]);
            }
        }
    }
}

pub(super) fn finish(tiles: &mut FxHashMap<u16, Tile>) {
    turf(tiles.get_mut(&tex::GRASS_SIDE).unwrap());
    for (bark, plank, spruce) in [(tex::LOG_SIDE, tex::PLANKS, false), (tex::SPRUCE_LOG_SIDE, tex::SPRUCE_PLANKS, true)]
    {
        timber(tiles.get_mut(&bark).unwrap(), spruce);
        boards(tiles.get_mut(&plank).unwrap(), spruce);
    }
    for layer in [tex::COBBLESTONE, tex::STONE_BRICKS, tex::MOSSY_STONE_BRICKS, tex::CRACKED_STONE_BRICKS] {
        stone(tiles.get_mut(&layer).unwrap(), u32::from(layer));
    }
    // A paired light edge beside each small canopy opening. Keep exactly
    // the authored holes, including where the tile repeats.
    for layer in [tex::LEAVES, tex::SPRUCE_LEAVES, tex::BIRCH_LEAVES] {
        let tile = tiles.get_mut(&layer).unwrap();
        for y in 0..N {
            for x in 0..N {
                let p = y * N + x;
                if tile[p][3] != 0 && tile[((y + 1) % N) * N + x][3] == 0 {
                    shift(&mut tile[p], [7, 9, 3]);
                }
            }
        }
    }
}
