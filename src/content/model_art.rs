//! v1.0 second gap round R6: the textures of the Java block models the game
//! now draws whole from the jar's baked faces (`mesh::java_uv`'s `JFace`),
//! original art laid out where Java's model UVs sample each texture: the
//! grindstone's pivot, wheel rim and wheel side, the lectern's base, front,
//! sides and top, the stonecutter's saw, the campfire's logs (unlit, lit,
//! soul-lit), the candle's wick, the brewing stand and its base, the flower
//! pot, the cauldron's inside, iron and copper chains, copper lightning rods,
//! the piston's side, the observer's side and top, and the pumpkin and
//! melon stems by age and attached.
//!
//! Layers 4096..[`TEX_END`] (R6's reservation, 4096-4223): only baked Java
//! faces (plane code 30, which carries a thirteenth layer bit) and item
//! views name them.

/// The first layer.
pub const TEX: u16 = 4096;
pub const GRINDSTONE_PIVOT: u16 = TEX;
pub const GRINDSTONE_ROUND: u16 = TEX + 1;
pub const GRINDSTONE_SIDE: u16 = TEX + 2;
pub const LECTERN_BASE: u16 = TEX + 3;
pub const LECTERN_FRONT: u16 = TEX + 4;
pub const LECTERN_SIDES: u16 = TEX + 5;
pub const LECTERN_TOP: u16 = TEX + 6;
pub const STONECUTTER_SAW: u16 = TEX + 7;
pub const CAMPFIRE_LOG: u16 = TEX + 8;
pub const CAMPFIRE_LOG_LIT: u16 = TEX + 9;
pub const SOUL_CAMPFIRE_LOG_LIT: u16 = TEX + 10;
pub const CANDLE_WICK: u16 = TEX + 11;
pub const CANDLE_WICK_LIT: u16 = TEX + 12;
pub const BREWING_STAND: u16 = TEX + 13;
pub const BREWING_STAND_BASE: u16 = TEX + 14;
pub const FLOWER_POT: u16 = TEX + 15;
pub const CAULDRON_INNER: u16 = TEX + 16;
/// Iron chains, then copper chains by oxidation stage (4).
pub const CHAIN: u16 = TEX + 17;
pub const COPPER_CHAIN: u16 = TEX + 18;
/// Copper lightning rods by oxidation stage (4), then a powered rod.
pub const LIGHTNING_ROD: u16 = TEX + 22;
pub const LIGHTNING_ROD_ON: u16 = TEX + 26;
pub const PISTON_SIDE: u16 = TEX + 27;
pub const OBSERVER_SIDE: u16 = TEX + 28;
pub const OBSERVER_TOP: u16 = TEX + 29;
/// Pumpkin and melon stems by age (8), Java's age tint applied.
pub const STEM: u16 = TEX + 30;
/// An attached stem's lower part and its bent upper stem (Java's attached
/// tint).
pub const ATTACHED_STEM_LOWER: u16 = TEX + 38;
pub const ATTACHED_STEM: u16 = TEX + 39;
/// The piston's back and the face inside an extended piston.
pub const PISTON_BOTTOM: u16 = TEX + 40;
pub const PISTON_INNER: u16 = TEX + 41;
/// The lever's handle (Java's `lever` texture's columns 7-8, rows 6-15).
pub const LEVER: u16 = TEX + 42;
pub const TEX_END: u16 = TEX + 43;
const _: () = assert!(TEX_END <= 4224, "R6's reservation is 4096-4223");

/// Java's stem tint by age (`StemBlock`'s colour: red `age * 32`, green
/// `255 - age * 8`, blue `age * 4`) and the attached stem's (#E0C71C).
pub const fn stem_tint(age: u8) -> [u8; 3] {
    let a = age as u16;
    [(a * 32) as u8, (255 - a * 8) as u8, (a * 4) as u8]
}
const ATTACHED_TINT: [u8; 3] = [224, 199, 28];

/// The copper stages' colours: unaffected, exposed, weathered, oxidized.
const COPPER: [[u8; 3]; 4] = [[196, 110, 76], [162, 120, 100], [96, 150, 112], [80, 160, 140]];

fn grain(layer: u16, x: usize, y: usize) -> f32 {
    crate::world::noise::hash_f(x as i32, y as i32, layer as i32, 0x7A) * 0.12 + 0.94
}

fn shade(c: [u8; 3], f: f32) -> [u8; 4] {
    let c = c.map(|v| (f32::from(v) * f).clamp(0.0, 255.0) as u8);
    [c[0], c[1], c[2], 255]
}

const CLEAR: [u8; 4] = [0; 4];

/// A texel of one of [`TEX`]'s layers (x across, y down, 0..16).
pub fn pixel(layer: u16, x: usize, y: usize) -> [u8; 4] {
    let g = grain(layer, x, y);
    let stone = [122, 122, 122];
    let oak = [168, 134, 82];
    let dark_oak = [74, 52, 30];
    match layer {
        GRINDSTONE_PIVOT => {
            // East and west (0..6 square), north and south (6..8), up and
            // down (8..10): dark wood held in an iron band.
            if x >= 10 || y >= 6 {
                return CLEAR;
            }
            let band = if x < 6 { x == 0 || x == 5 || y == 0 || y == 5 } else { y == 0 || y == 5 };
            if band { shade([92, 92, 96], g) } else { shade(dark_oak, g * if x == 2 && y == 2 { 1.3 } else { 1.0 }) }
        }
        GRINDSTONE_ROUND => {
            // The wheel's rim (0..8 across, 0..12 down): coarse stone with
            // grinding grooves across.
            if x >= 8 || y >= 12 {
                return CLEAR;
            }
            let groove = y.is_multiple_of(3);
            shade([150, 146, 140], g * if groove { 0.82 } else { 1.0 })
        }
        GRINDSTONE_SIDE => {
            // The wheel's flat side (0..12 square): a stone disc with a
            // darker ring and the axle's socket.
            if x >= 12 || y >= 12 {
                return CLEAR;
            }
            let (dx, dy) = (x as f32 - 5.5, y as f32 - 5.5);
            let r = (dx * dx + dy * dy).sqrt();
            let f = if r < 1.6 {
                0.55
            } else if (4.0..5.0).contains(&r) {
                0.8
            } else if r >= 5.6 {
                0.9
            } else {
                1.05
            };
            shade([150, 146, 140], g * f)
        }
        LECTERN_BASE => {
            // The plinth's top boards, framed; rows 6-7 and 14-15 also make
            // its edges.
            let edge = x == 0 || x == 15 || y == 0 || y == 15 || y == 6 || y == 7 || y == 14;
            let seam = y % 4 == 3;
            shade(
                oak,
                g * if edge {
                    0.78
                } else if seam {
                    0.86
                } else {
                    1.0
                },
            )
        }
        LECTERN_FRONT => {
            // Left half (0..8 by 0..13): the post's front, a carved panel;
            // right half (8..16 by 3..16): its back, plain boards.
            if x < 8 {
                if y >= 13 {
                    return CLEAR;
                }
                let frame = x == 0 || x == 7 || y == 0 || y == 12;
                let inset = (2..=5).contains(&x) && (2..=10).contains(&y);
                shade(
                    oak,
                    g * if frame {
                        0.8
                    } else if inset {
                        0.9
                    } else {
                        1.02
                    },
                )
            } else {
                if y < 3 {
                    return CLEAR;
                }
                shade(oak, g * if x % 4 == 3 { 0.86 } else { 0.96 })
            }
        }
        LECTERN_SIDES => {
            // Rows 0-3: the book board's front lip; 4-7: its side edges;
            // 8-15 (columns 2-14, turned on the post): the post's sides.
            match y {
                0..=3 => shade(oak, g * if y == 0 || y == 3 { 0.8 } else { 0.95 }),
                4..=7 => shade(oak, g * if y == 7 { 0.78 } else { 0.9 }),
                _ => shade(oak, g * if x % 4 == 1 { 0.85 } else { 0.98 }),
            }
        }
        LECTERN_TOP => {
            // The sloping board, rows 1-13: boards framed, a ledge at the low
            // end (row 13) for the book.
            let frame = x == 0 || x == 15 || y <= 1;
            let ledge = y >= 12;
            shade(
                oak,
                g * if ledge {
                    0.72
                } else if frame {
                    0.82
                } else if y % 4 == 1 {
                    0.9
                } else {
                    1.04
                },
            )
        }
        STONECUTTER_SAW => {
            // The blade (columns 1-14, rows 9-15): the top of a toothed disc
            // standing out of the cutter.
            if !(1..=14).contains(&x) || y < 9 {
                return CLEAR;
            }
            let (dx, dy) = (x as f32 - 7.5, y as f32 - 16.0);
            let r = (dx * dx + dy * dy).sqrt();
            if r > 7.4 {
                return CLEAR;
            }
            let tooth = r > 6.2 && (x + y).is_multiple_of(2);
            if r > 6.2 && !tooth {
                return CLEAR;
            }
            shade(
                [186, 188, 192],
                g * if tooth {
                    0.8
                } else if r < 2.0 {
                    0.7
                } else {
                    1.0
                },
            )
        }
        CAMPFIRE_LOG | CAMPFIRE_LOG_LIT | SOUL_CAMPFIRE_LOG_LIT => {
            let lit = layer != CAMPFIRE_LOG;
            let glow = if layer == SOUL_CAMPFIRE_LOG_LIT { [90, 210, 230] } else { [250, 150, 40] };
            let bark = [96, 70, 44];
            let crack = lit && crate::world::noise::hash_f(x as i32 / 2, y as i32, 41, 0x7B) > 0.72;
            match y {
                // Rows 0-4: the logs' bark lengthwise.
                0..=4 if crack => shade(glow, g),
                0..=4 => shade(bark, g * if y == 0 || y == 4 { 0.8 } else { 1.0 }),
                // Rows 4-7, columns 0-3: a log's cut end, ringed.
                5..=7 if x < 4 => {
                    let ring = (x as i32 - 2).abs().max((y as i32 - 5).abs()) == 1;
                    shade([150, 116, 72], g * if ring { 0.8 } else { 1.0 })
                }
                // Rows 5-7 elsewhere: the upper logs' undersides.
                5..=7 if lit => shade(glow, g * 0.9),
                5..=7 => shade(bark, g * 0.85),
                // Rows 8-13: the bed of ash (glowing embers when lit); 15
                // its edge.
                8..=13 | 15 => {
                    let ember = lit && crate::world::noise::hash_f(x as i32, y as i32, 43, 0x7C) > 0.6;
                    if ember { shade(glow, g) } else { shade([82, 80, 78], g) }
                }
                _ => shade([82, 80, 78], g * 0.9),
            }
        }
        CANDLE_WICK | CANDLE_WICK_LIT => {
            // The wick at (0, 5) (Java's candle texture's wick texel), lit
            // orange at the tip.
            if x == 0 && y == 5 {
                if layer == CANDLE_WICK_LIT { shade([255, 186, 70], 1.0) } else { shade([44, 38, 34], 1.0) }
            } else {
                CLEAR
            }
        }
        BREWING_STAND => {
            // The rod (columns 7-8, rows 2-15, its ends at 7-8), and two
            // arms: the left half a full bottle hanging, the right an empty
            // one (the game's stands always show them empty).
            let rod = (7..=8).contains(&x) && y >= 2;
            if rod {
                return shade([96, 84, 62], g * if x == 7 { 1.1 } else { 0.9 });
            }
            let arm = y == 3 && (2..=13).contains(&x);
            if arm {
                return shade([70, 70, 74], g);
            }
            let bottle_x = if x < 8 { 1..=5 } else { 10..=14 };
            let neck = y == 8 && (if x < 8 { 3..=3 } else { 12..=12 }).contains(&x);
            if neck || (bottle_x.contains(&x) && (9..=15).contains(&y)) {
                let edge = neck || y == 15 || x == 1 || x == 5 || x == 10 || x == 14;
                return if edge {
                    shade([196, 214, 222], g)
                } else if x < 8 && y >= 11 {
                    shade([170, 60, 120], g)
                } else {
                    CLEAR
                };
            }
            CLEAR
        }
        BREWING_STAND_BASE => {
            // The three plates' tops and their edges (rows 14-15).
            let edge = y >= 14;
            shade([108, 104, 100], g * if edge { 0.75 } else { 1.0 })
        }
        FLOWER_POT => {
            // Rows 10-15, columns 5-10: the pot's sides; rows 5-10: its rim
            // seen from above; rows 12-15 of columns 6-9 its floor.
            let terracotta = [150, 78, 54];
            if (5..=10).contains(&x) && (5..=15).contains(&y) {
                let rim = y == 10;
                shade(
                    terracotta,
                    g * if rim {
                        1.15
                    } else if y >= 14 {
                        0.85
                    } else {
                        1.0
                    },
                )
            } else {
                CLEAR
            }
        }
        CAULDRON_INNER => {
            // The inside walls and floor: dark iron, a seam every 8 texels.
            let seam = x.is_multiple_of(8) || y.is_multiple_of(8);
            shade([46, 46, 50], g * if seam { 0.8 } else { 1.0 })
        }
        _ if (CHAIN..COPPER_CHAIN + 4).contains(&layer) => {
            // Columns 0-2: links seen flat (rings), 3-5: links edge-on,
            // alternating every four rows down the chain.
            let c = if layer == CHAIN { [72, 76, 86] } else { COPPER[usize::from(layer - COPPER_CHAIN)] };
            let flat = (y / 4).is_multiple_of(2);
            let on = match x {
                0..=2 if flat => !(x == 1 && !y.is_multiple_of(4) && y % 4 != 3),
                3..=5 if !flat => x == 4,
                _ => false,
            };
            if on { shade(c, g * if x == 0 || x == 3 { 1.15 } else { 1.0 }) } else { CLEAR }
        }
        _ if (LIGHTNING_ROD..=LIGHTNING_ROD_ON).contains(&layer) => {
            // The tip (0..4 square) and the rod (columns 0-1, rows 4-15).
            let c =
                if layer == LIGHTNING_ROD_ON { [255, 236, 210] } else { COPPER[usize::from(layer - LIGHTNING_ROD)] };
            if x < 4 && y < 4 {
                shade(
                    c,
                    g * if x == 0 || y == 0 {
                        1.2
                    } else if x == 3 || y == 3 {
                        0.8
                    } else {
                        1.0
                    },
                )
            } else if x < 2 && y >= 4 {
                shade(c, g * if x == 0 { 1.15 } else { 0.85 })
            } else {
                CLEAR
            }
        }
        PISTON_SIDE => {
            // Rows 0-3: the head's wooden plate; 4-15: the stone body with
            // its iron frame and the slot the arm runs in.
            if y < 4 {
                shade(
                    oak,
                    g * if y == 3 {
                        0.75
                    } else if x % 4 == 3 {
                        0.88
                    } else {
                        1.0
                    },
                )
            } else {
                let frame = x == 0 || x == 15 || y == 15 || y == 4;
                let slot = (6..=9).contains(&x) && (5..=11).contains(&y);
                shade(
                    stone,
                    g * if frame {
                        0.7
                    } else if slot {
                        0.55
                    } else {
                        1.0
                    },
                )
            }
        }
        PISTON_BOTTOM => {
            // Stone framed in iron, a round plug in the middle.
            let frame = x == 0 || x == 15 || y == 0 || y == 15;
            let (dx, dy) = (x as f32 - 7.5, y as f32 - 7.5);
            let plug = dx * dx + dy * dy < 9.0;
            shade(
                stone,
                g * if frame {
                    0.7
                } else if plug {
                    0.8
                } else {
                    1.0
                },
            )
        }
        PISTON_INNER => {
            // The extended piston's front: the arm's socket, a dark square
            // in the stone.
            let socket = (5..=10).contains(&x) && (5..=10).contains(&y);
            let frame = x == 0 || x == 15 || y == 0 || y == 15;
            shade(
                stone,
                g * if socket {
                    0.45
                } else if frame {
                    0.7
                } else {
                    0.95
                },
            )
        }
        LEVER => {
            // The handle down columns 7-8 from row 6, its end (rows 6-7)
            // the top's lighter wood.
            if (7..=8).contains(&x) && y >= 6 {
                shade(
                    oak,
                    g * if y <= 7 {
                        1.1
                    } else if x == 7 {
                        0.95
                    } else {
                        0.8
                    },
                )
            } else {
                CLEAR
            }
        }
        OBSERVER_SIDE => {
            // Stone framed in darker stone with a groove down the middle.
            let frame = x == 0 || x == 15 || y == 0 || y == 15;
            let groove = (7..=8).contains(&x) && (2..=13).contains(&y);
            shade(
                [110, 110, 110],
                g * if frame {
                    0.7
                } else if groove {
                    0.6
                } else {
                    1.0
                },
            )
        }
        OBSERVER_TOP => {
            // A groove arrow pointing to row 15 (the face toward the front,
            // as Java's up face maps it upside down).
            let frame = x == 0 || x == 15 || y == 0 || y == 15;
            let shaft = (7..=8).contains(&x) && (2..=12).contains(&y);
            let head = (10..=13).contains(&y) && x + 13 >= 7 + y && x + y <= 21;
            shade(
                [110, 110, 110],
                g * if frame {
                    0.7
                } else if shaft || head {
                    0.6
                } else {
                    1.0
                },
            )
        }
        _ if (STEM..=ATTACHED_STEM_LOWER).contains(&layer) => {
            // The stalk down the middle from the top row (Java shows rows
            // 0 to the age's height), leaves paired at rows 3, 7 and 11.
            let tint = if layer == ATTACHED_STEM_LOWER { ATTACHED_TINT } else { stem_tint((layer - STEM) as u8) };
            let stalk = (7..=8).contains(&x);
            let leaf = [3usize, 7, 11].iter().any(|&r| {
                (y == r && (5..=10).contains(&x))
                    || (y == r + 1 && (4..=11).contains(&x) && !stalk && (x == 4 || x == 11))
            });
            if stalk || leaf { tinted(tint, g * if x == 7 { 1.0 } else { 0.85 }) } else { CLEAR }
        }
        ATTACHED_STEM => {
            // Columns 0-8: the stalk from the bottom middle bending over to
            // the fruit on the left.
            let path_x = |row: usize| -> usize {
                match row {
                    0..=3 => 0,
                    4..=6 => 1 + (row - 4) * 2,
                    7..=9 => 6,
                    _ => 7,
                }
            };
            let px = path_x(y);
            if x <= 8 && (x == px || x == px + 1 || (y <= 3 && x <= 1)) { tinted(ATTACHED_TINT, g) } else { CLEAR }
        }
        _ => CLEAR,
    }
}

/// Java's stems are a grey texture multiplied by their tint; here the tint
/// is applied to a mid grey with the grain.
fn tinted(tint: [u8; 3], f: f32) -> [u8; 4] {
    shade(tint.map(|v| (u16::from(v) * 200 / 255) as u8), f)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every layer draws something, and each region Java's models sample
    /// for a solid part is opaque.
    #[test]
    fn model_art_layers_draw_their_javas_regions() {
        for layer in TEX..TEX_END {
            assert!((0..256).any(|i| pixel(layer, i % 16, i / 16)[3] == 255), "layer {layer} is empty");
        }
        // The grindstone's wheel side, the lectern's post front, the
        // lightning rod's tip and rod, the chain's first link.
        for (layer, x, y) in [
            (GRINDSTONE_SIDE, 5, 5),
            (LECTERN_FRONT, 3, 6),
            (LECTERN_FRONT, 12, 10),
            (LIGHTNING_ROD, 2, 2),
            (LIGHTNING_ROD, 1, 10),
            (CHAIN, 0, 1),
            (FLOWER_POT, 7, 12),
            (CANDLE_WICK, 0, 5),
            (BREWING_STAND, 7, 10),
            (PISTON_SIDE, 3, 1),
        ] {
            assert_eq!(pixel(layer, x, y)[3], 255, "layer {layer} at ({x}, {y})");
        }
    }
}
