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
/// The end of R6's layers; R6b's follow (4139-4351, R6's unused layers and
/// the 128 the integrator added).
pub const R6_END: u16 = TEX + 43;
/// v1.0 second gap round R6b: the stonecutter saw's second and third frames
/// (Java's `stonecutter_saw` runs three frames of a tick each; the first is
/// [`STONECUTTER_SAW`]).
pub const SAW_FRAMES: u16 = R6_END;
/// v1.0 second gap round R6b: each colour's seven bed textures in
/// [`DyeColor`](crate::color::DyeColor) order ([`bed_layer`]), then the
/// shared `bed_down` and `bed_head_north`.
pub const BED: u16 = SAW_FRAMES + 2;
pub const BED_DOWN: u16 = BED + 16 * 7;
pub const BED_HEAD_NORTH: u16 = BED_DOWN + 1;
/// v1.0 second gap round R6b: UX-01's explicit-UV families, original art
/// where Java's models sample each texture: the scaffolding's side and
/// bottom, the end portal frame's eye, the heavy core, the sea pickle, the
/// turtle egg (plain, slightly and very cracked), the tripwire hook and the
/// string, the big dripleaf's side and tip, the small dripleaf's side, leaf
/// and stems (top, bottom), and the hanging mangrove propagule.
pub const SCAFFOLD_SIDE: u16 = BED_HEAD_NORTH + 1;
pub const SCAFFOLD_BOTTOM: u16 = SCAFFOLD_SIDE + 1;
pub const FRAME_EYE: u16 = SCAFFOLD_SIDE + 2;
pub const HEAVY_CORE: u16 = SCAFFOLD_SIDE + 3;
pub const SEA_PICKLE: u16 = SCAFFOLD_SIDE + 4;
pub const TURTLE_EGG: u16 = SCAFFOLD_SIDE + 5;
pub const TRIPWIRE_HOOK: u16 = SCAFFOLD_SIDE + 8;
pub const TRIPWIRE: u16 = SCAFFOLD_SIDE + 9;
pub const DRIPLEAF_SIDE: u16 = SCAFFOLD_SIDE + 10;
pub const DRIPLEAF_TIP: u16 = SCAFFOLD_SIDE + 11;
pub const SMALL_DRIPLEAF_SIDE: u16 = SCAFFOLD_SIDE + 12;
pub const SMALL_DRIPLEAF_LEAF: u16 = SCAFFOLD_SIDE + 13;
pub const SMALL_DRIPLEAF_STEM_TOP: u16 = SCAFFOLD_SIDE + 14;
pub const SMALL_DRIPLEAF_STEM_BOTTOM: u16 = SCAFFOLD_SIDE + 15;
pub const PROPAGULE_HANGING: u16 = SCAFFOLD_SIDE + 16;
/// v1.0 second gap round R6b: 26.3's sign textures (`<wood>_sign`,
/// `<wood>_hanging_sign`) for each of the thirteen woods in
/// `world::wood::Kind` order, standing then hanging ([`sign_layer`]), laid
/// out as the sign models sample them (Java's are 32 × 32; these are the
/// game's 16).
pub const SIGNS: u16 = SCAFFOLD_SIDE + 17;
/// v1.0 second gap round R6b: the vault's top while it ejects
/// (`vault_top_ejecting`, `_ominous`): the game's top with its slot lit.
pub const VAULT_TOP_EJECTING: u16 = SIGNS + 26;
pub const TEX_END: u16 = VAULT_TOP_EJECTING + 2;

/// The layer of a wood's sign (`hanging` for the hanging sign's).
pub const fn sign_layer(wood: u8, hanging: bool) -> u16 {
    SIGNS + wood as u16 * 2 + hanging as u16
}

/// The woods' plank and stripped-log colours, in `world::wood::Kind`
/// order (oak, spruce, birch, jungle, acacia, dark oak, mangrove, cherry,
/// pale oak, bamboo, crimson, warped, poplar).
const WOOD: [([u8; 3], [u8; 3]); 13] = [
    ([168, 134, 82], [178, 144, 88]),
    ([114, 84, 48], [124, 94, 56]),
    ([196, 178, 122], [204, 186, 130]),
    ([160, 114, 80], [170, 126, 84]),
    ([168, 90, 50], [176, 96, 58]),
    ([74, 52, 30], [86, 62, 38]),
    ([118, 54, 48], [124, 60, 52]),
    ([226, 178, 172], [222, 168, 160]),
    ([226, 216, 206], [232, 224, 214]),
    ([196, 172, 92], [200, 180, 96]),
    ([104, 46, 70], [126, 58, 86]),
    ([44, 104, 98], [58, 126, 116]),
    ([180, 166, 128], [190, 176, 136]),
];
const _: () = assert!(TEX_END <= 4352, "R6's and R6b's reservation is 4096-4351");

/// A bed texture that differs by colour (Java's `<colour>_bed_head_up`,
/// `_head_west`, `_head_east`, `_foot_up`, `_foot_south`, `_foot_west`,
/// `_foot_east`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BedFace {
    Up,
    South,
    West,
    East,
}

/// The layer of a colour's bed texture (the head has no south texture; it
/// answers with the shared head end).
pub const fn bed_layer(colour: u8, head: bool, face: BedFace) -> u16 {
    let k = match (head, face) {
        (true, BedFace::Up) => 0,
        (true, BedFace::West) => 1,
        (true, BedFace::East) => 2,
        (true, BedFace::South) => return BED_HEAD_NORTH,
        (false, BedFace::Up) => 3,
        (false, BedFace::South) => 4,
        (false, BedFace::West) => 5,
        (false, BedFace::East) => 6,
    };
    BED + colour as u16 * 7 + k
}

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
    if (BED..=BED_HEAD_NORTH).contains(&layer) {
        return bed_pixel(layer, x, y, g);
    }
    if (VAULT_TOP_EJECTING..TEX_END).contains(&layer) {
        // The game's top (`world::trial`'s layer 5 of each set of seven),
        // the middle lit in the vault's accent.
        let ominous = layer > VAULT_TOP_EJECTING;
        let top = crate::world::trial::vault_top_layer(ominous);
        let lit = (5..=10).contains(&x) && (5..=10).contains(&y);
        return if lit {
            let c = if ominous { [120, 230, 236] } else { [255, 214, 120] };
            shade(c, g * if x == 5 || x == 10 || y == 5 || y == 10 { 0.85 } else { 1.05 })
        } else {
            crate::world::trial::pixel(top, x, y)
        };
    }
    if (SIGNS..VAULT_TOP_EJECTING).contains(&layer) {
        return sign_pixel(layer, x, y, g);
    }
    if (SCAFFOLD_SIDE..SIGNS).contains(&layer) {
        return family_pixel(layer, x, y, g);
    }
    if (SAW_FRAMES..SAW_FRAMES + 2).contains(&layer) {
        return saw_pixel(1 + usize::from(layer - SAW_FRAMES), x, y, g);
    }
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
        STONECUTTER_SAW => saw_pixel(0, x, y, g),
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

/// The stonecutter's saw, frame `frame` of three (Java's `stonecutter_saw`,
/// a tick each): the top of a toothed disc standing out of the cutter
/// (columns 1-14, rows 9-15), its teeth stepping one texel round the rim a
/// frame and the hub's spokes turning with them.
fn saw_pixel(frame: usize, x: usize, y: usize, g: f32) -> [u8; 4] {
    if !(1..=14).contains(&x) || y < 9 {
        return CLEAR;
    }
    let (dx, dy) = (x as f32 - 7.5, y as f32 - 16.0);
    let r = (dx * dx + dy * dy).sqrt();
    if r > 7.4 {
        return CLEAR;
    }
    let tooth = r > 6.2 && (x + y + frame).is_multiple_of(3);
    if r > 6.2 && !tooth {
        return CLEAR;
    }
    let spoke = (2.0..5.0).contains(&r) && (x + 2 * y + frame * 2).is_multiple_of(6);
    shade(
        [186, 188, 192],
        g * if tooth {
            0.8
        } else if r < 2.0 {
            0.7
        } else if spoke {
            0.86
        } else {
            1.0
        },
    )
}

/// The bed textures, laid out as Java's `template_bed_head` and
/// `template_bed_foot` sample them: the mattress's top on the whole up
/// texture (the head's north rows its sheet and pillow, then the turned
/// sheet and the blanket), its sides on rows 7-12 of the side and end
/// textures (row 12 the frame) and the legs on rows 13-15; `bed_down` the
/// frame's boards underneath. Original art in the colour's dye.
fn bed_pixel(layer: u16, x: usize, y: usize, g: f32) -> [u8; 4] {
    const SHEET: [u8; 3] = [236, 232, 222];
    const PILLOW: [u8; 3] = [246, 244, 238];
    const FRAME: [u8; 3] = [150, 110, 68];
    const LEG: [u8; 3] = [112, 80, 48];
    if layer == BED_DOWN {
        // Boards across, a seam every four rows, the frame round them.
        let edge = x == 0 || x == 15 || y == 0 || y == 15;
        return shade(
            FRAME,
            g * if edge {
                0.78
            } else if y % 4 == 3 {
                0.86
            } else {
                0.96
            },
        );
    }
    // Which texture: the head's up, west, east, the foot's up, south,
    // west, east, or the shared head end.
    let (colour, k) = if layer == BED_HEAD_NORTH { (0, 7) } else { (usize::from(layer - BED) / 7, (layer - BED) % 7) };
    let rgb = crate::color::DyeColor::ALL[colour].rgb();
    // The blanket: quilted on the diagonal, darker where it drapes.
    let blanket = |x: usize, y: usize, f: f32| {
        let quilt = (x + y).is_multiple_of(6) || (x + 16 - y % 16).is_multiple_of(6);
        shade(rgb, g * f * if quilt { 0.9 } else { 1.0 })
    };
    match k {
        // The tops.
        0 => match y {
            0 => shade(SHEET, g * 0.86),
            1..=5 if (2..=13).contains(&x) => {
                let rim = x == 2 || x == 13 || y == 1 || y == 5;
                shade(PILLOW, g * if rim { 0.9 } else { 1.0 })
            }
            1..=6 => shade(SHEET, g * if x == 0 || x == 15 { 0.9 } else { 1.0 }),
            7 => shade(PILLOW, g),
            8 => blanket(x, y, 1.12),
            _ => blanket(x, y, if x == 0 || x == 15 { 0.84 } else { 1.0 }),
        },
        3 => blanket(
            x,
            y + 16,
            if y == 15 {
                0.78
            } else if x == 0 || x == 15 {
                0.84
            } else {
                1.0
            },
        ),
        // The sides and ends: nothing above the mattress.
        _ => match y {
            0..=6 => CLEAR,
            12 => shade(FRAME, g * if x % 4 == 3 { 0.85 } else { 1.0 }),
            13..=15 => shade(LEG, g * if x.is_multiple_of(3) { 0.85 } else { 1.0 }),
            _ => {
                // The head's sides show the sheet at the head end (west: u
                // from the north, east: u to the north), the shared end
                // the sheet and pillow across.
                let sheet = match k {
                    1 => x < 7,
                    2 => x >= 9,
                    7 => true,
                    _ => false,
                };
                if sheet {
                    let pillow = k == 7 && y <= 8 && (2..=13).contains(&x);
                    shade(
                        if pillow { PILLOW } else { SHEET },
                        g * match y {
                            7 => 1.0,
                            11 => 0.8,
                            _ => 0.92,
                        },
                    )
                } else {
                    match y {
                        11 => shade(SHEET, g * 0.8),
                        10 => blanket(x, y, 0.74),
                        _ => blanket(x, y, if y == 7 { 1.0 } else { 0.88 }),
                    }
                }
            }
        },
    }
}

/// UX-01's families (R6b), each drawn only where Java's models sample it
/// (`tools/extract_java_model_uvs.py`'s rows; the rest stays clear).
fn family_pixel(layer: u16, x: usize, y: usize, g: f32) -> [u8; 4] {
    let inside = |x0: usize, y0: usize, x1: usize, y1: usize| (x0..x1).contains(&x) && (y0..y1).contains(&y);
    let bamboo = [196, 172, 92];
    let leaf = [78, 140, 46];
    match layer {
        SCAFFOLD_SIDE => {
            // The poles down columns 0-1 and 14-15 (a node every five
            // rows), and the beams' faces in rows 0-3 between them.
            if !(2..14).contains(&x) {
                shade(
                    bamboo,
                    g * if y % 5 == 4 {
                        0.78
                    } else if x == 0 || x == 15 {
                        0.9
                    } else {
                        1.0
                    },
                )
            } else if y < 4 {
                shade(bamboo, g * if y == 0 || y == 2 { 1.0 } else { 0.84 })
            } else {
                CLEAR
            }
        }
        SCAFFOLD_BOTTOM => {
            // The poles' cut ends in the corners, the beams' undersides
            // along the edges.
            let edge = !(2..14).contains(&x) || !(2..14).contains(&y);
            if !edge {
                return CLEAR;
            }
            let corner = !(2..14).contains(&x) && !(2..14).contains(&y);
            shade(bamboo, g * if corner { 1.12 } else { 0.86 })
        }
        FRAME_EYE => {
            // The eye's top (4-11 square): a green iris round a dark pupil;
            // its sides (rows 0-2 of columns 4-11).
            if inside(4, 4, 12, 12) {
                let (dx, dy) = (x as f32 - 7.5, y as f32 - 7.5);
                let r = (dx * dx + dy * dy).sqrt();
                if r < 1.6 {
                    shade([16, 32, 28], 1.0)
                } else if r < 3.2 {
                    shade([40, 120, 96], g)
                } else {
                    shade([24, 76, 64], g)
                }
            } else if inside(4, 0, 12, 3) {
                shade([30, 96, 80], g * if y == 0 { 1.15 } else { 0.9 })
            } else {
                CLEAR
            }
        }
        HEAVY_CORE => {
            // Top (0-7 square), bottom (8-15 by 0-7), sides (0-7 by 8-15):
            // dark riveted iron with a cold blue seam.
            if y >= 8 && x >= 8 {
                return CLEAR;
            }
            let (lx, ly) = (x % 8, y % 8);
            let rivet = (lx == 1 || lx == 6) && (ly == 1 || ly == 6);
            let seam = y >= 8 && ly == 3;
            let rim = lx == 0 || lx == 7 || ly == 0 || ly == 7;
            if seam {
                shade([70, 110, 150], g)
            } else {
                shade(
                    [62, 64, 70],
                    g * if rivet {
                        1.4
                    } else if rim {
                        0.78
                    } else {
                        1.0
                    },
                )
            }
        }
        SEA_PICKLE => {
            // The body's four sides (rows 5-11), its top (4-7 by 1-4) and
            // inner cap (8-11 by 1-4), and the tufts on top (1-2 and 13-14
            // by 0-4).
            let body = [92, 132, 48];
            if (5..12).contains(&y) {
                shade(
                    body,
                    g * if x.is_multiple_of(4) {
                        0.78
                    } else if x % 4 == 2 {
                        1.08
                    } else {
                        1.0
                    },
                )
            } else if inside(4, 1, 8, 5) {
                shade(body, g * if inside(5, 2, 7, 4) { 1.12 } else { 0.9 })
            } else if inside(8, 1, 12, 5) {
                shade(body, g * 0.8)
            } else if inside(1, 0, 3, 5) || inside(13, 0, 15, 5) {
                shade([150, 190, 72], g * if y < 2 { 1.15 } else { 0.95 })
            } else {
                CLEAR
            }
        }
        _ if (TURTLE_EGG..TURTLE_EGG + 3).contains(&layer) => {
            // Each egg's top and sides (Java's four eggs' regions): cream
            // speckled green, cracked by the stage.
            let regions = [
                (0, 0, 4, 4),
                (1, 4, 5, 11),
                (6, 7, 10, 11),
                (10, 10, 14, 15),
                (5, 0, 8, 3),
                (8, 3, 11, 7),
                (0, 11, 4, 15),
                (4, 11, 8, 15),
            ];
            if !regions.iter().any(|&(x0, y0, x1, y1)| inside(x0, y0, x1, y1)) {
                return CLEAR;
            }
            let stage = usize::from(layer - TURTLE_EGG);
            let spot = crate::world::noise::hash_f(x as i32, y as i32, 61, 0x7D) > 0.78;
            let crack = stage > 0 && (x * 3 + y * 5).is_multiple_of(9 - stage * 3);
            if crack {
                shade([92, 84, 64], g)
            } else if spot {
                shade([118, 168, 96], g)
            } else {
                shade([228, 224, 196], g)
            }
        }
        TRIPWIRE_HOOK => {
            // The ring (5-10 by 3-8): iron round an open middle.
            if !inside(5, 3, 11, 9) {
                return CLEAR;
            }
            let ring = x == 5 || x == 10 || y == 3 || y == 8;
            if ring { shade([164, 164, 172], g * if y == 3 { 1.12 } else { 1.0 }) } else { CLEAR }
        }
        TRIPWIRE => {
            // The string's two forms across the width: rows 4-5 loose,
            // rows 6-7 hooked up (taut, a shade darker).
            match y {
                4 | 5 => shade([224, 224, 220], g * if y == 5 { 0.88 } else { 1.0 }),
                6 | 7 => shade([196, 196, 204], g * if y == 7 { 0.88 } else { 1.0 }),
                _ => CLEAR,
            }
        }
        DRIPLEAF_SIDE | DRIPLEAF_TIP => {
            // The leaf's rim (rows 0-3): its edge, the tip curling down.
            if y >= 4 {
                return CLEAR;
            }
            let curl = layer == DRIPLEAF_TIP && y == 3 && (x + 1) % 4 < 2;
            if layer == DRIPLEAF_TIP && y == 3 && !curl {
                return CLEAR;
            }
            shade(leaf, g * if y == 0 { 1.12 } else { 0.86 })
        }
        SMALL_DRIPLEAF_SIDE => {
            if y == 0 && x < 8 {
                shade(leaf, g * 0.9)
            } else {
                CLEAR
            }
        }
        SMALL_DRIPLEAF_LEAF => {
            // A leaf filling the 8-texel square from its stalk corner,
            // a vein along the diagonal.
            if x >= 8 || y >= 8 || x + y > 12 {
                return CLEAR;
            }
            shade(
                leaf,
                g * if x == y {
                    0.8
                } else if x + y >= 11 {
                    0.9
                } else {
                    1.06
                },
            )
        }
        SMALL_DRIPLEAF_STEM_TOP | SMALL_DRIPLEAF_STEM_BOTTOM => {
            // The stalk down the middle (the top's ends under the leaves).
            let end = if layer == SMALL_DRIPLEAF_STEM_TOP { 14 } else { 16 };
            if (7..=8).contains(&x) && y < end {
                shade([90, 128, 52], g * if x == 7 { 1.0 } else { 0.84 })
            } else {
                CLEAR
            }
        }
        PROPAGULE_HANGING => {
            // Column 0-1: the stalk and its pod down the rows Java's ages
            // sample; 6-9 by 3-4: the small leaves.
            if x < 2 && y < 16 {
                let c = if y < 3 { [96, 150, 60] } else { [120, 120, 56] };
                shade(c, g * if x == 0 { 1.0 } else { 0.86 })
            } else if inside(6, 3, 10, 5) {
                shade([104, 156, 64], g)
            } else {
                CLEAR
            }
        }
        _ => CLEAR,
    }
}

/// A sign texture, where 26.3's sign models sample it. Standing: the
/// board's front (0-11 by 1-6) and back (0-11 by 8-13), its edges (column
/// 12) and its top and bottom rows (0 and 14), the post down columns 14-15.
/// Hanging: the board's front (1-7 by 8-12) and back (9-15 by 8-12), edges
/// and top and bottom, the chains (10-15 by 0-6) and the wall bar (0-9 by
/// 0-6).
fn sign_pixel(layer: u16, x: usize, y: usize, g: f32) -> [u8; 4] {
    let i = usize::from(layer - SIGNS);
    let (planks, stripped) = WOOD[i / 2];
    let board = |c: [u8; 3], frame: bool| {
        let f = if frame {
            0.78
        } else if y.is_multiple_of(3) {
            0.9
        } else {
            1.0
        };
        shade(c, g * f)
    };
    if i.is_multiple_of(2) {
        match (x, y) {
            (14..=15, _) => shade(planks, g * if x == 14 { 0.74 } else { 0.66 }),
            (0..=11, 1..=6) | (0..=11, 8..=13) => {
                board(planks, x == 0 || x == 11 || y == 1 || y == 6 || y == 8 || y == 13)
            }
            (12, 1..=6) | (12, 8..=13) | (0..=11, 0) | (0..=11, 14) => shade(planks, g * 0.8),
            _ => CLEAR,
        }
    } else {
        let chain = [72, 76, 86];
        match (x, y) {
            (1..=7, 8..=12) | (9..=15, 8..=12) => {
                board(stripped, x == 1 || x == 7 || x == 9 || x == 15 || y == 8 || y == 12)
            }
            (0, 8..=12) | (8, 8..=12) | (1..=7, 7) | (1..=7, 13) => shade(stripped, g * 0.8),
            (10..=15, 0..=6) => {
                if (x + y).is_multiple_of(2) {
                    shade(chain, g * 1.1)
                } else {
                    shade(chain, g * 0.8)
                }
            }
            (0..=9, 0..=6) => shade(stripped, g * if y < 2 { 1.05 } else { 0.86 }),
            _ => CLEAR,
        }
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
        // The saw's frames differ.
        let frame = |l: u16| (0..256).map(|i| pixel(l, i % 16, i / 16)).collect::<Vec<_>>();
        assert!(frame(STONECUTTER_SAW) != frame(SAW_FRAMES) && frame(SAW_FRAMES) != frame(SAW_FRAMES + 1));
        // Beds: every texel Java's bed models sample is opaque (the tops
        // whole, the sides and ends from row 7), nothing above row 7 of a
        // side, and each colour's blanket its own.
        for colour in 0..16u8 {
            for head in [false, true] {
                for face in [BedFace::Up, BedFace::South, BedFace::West, BedFace::East] {
                    let l = bed_layer(colour, head, face);
                    let from = if face == BedFace::Up { 0 } else { 7 };
                    for y in 0..16 {
                        for x in 0..16 {
                            assert_eq!(pixel(l, x, y)[3] == 255, y >= from, "bed layer {l} at ({x}, {y})");
                        }
                    }
                }
            }
        }
        assert_ne!(pixel(bed_layer(14, false, BedFace::Up), 5, 5), pixel(bed_layer(11, false, BedFace::Up), 5, 5));
        assert!((0..256).all(|i| pixel(BED_DOWN, i % 16, i / 16)[3] == 255));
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
