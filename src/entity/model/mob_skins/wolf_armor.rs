//! v1.14 Track 12: wolf armour as Java 26.4.1's `WolfArmorLayer` draws it:
//! `AdultWolfModel` again with every box grown by 0.2
//! (`ModelLayers.WOLF_ARMOR`), in `wolf_body/armadillo_scute`, the dyed
//! `armadillo_scute_overlay` over that once it is dyed, and the crack
//! texture of how worn it is (`Crackiness.WOLF_ARMOR`).

use std::f32::consts::{FRAC_PI_2, PI};

use super::super::rig::{Bone, ROOT, bone, jtexg};
use super::brush::blotch;
use super::*;
use skins::{Face, land_air as la};

const G: f32 = 0.2;
const ZERO: [f32; 3] = [0.0; 3];
const REAL_HEAD: usize = 1;
const BODY: usize = 2;
const MANE: usize = 3;
const REAL_TAIL: usize = 9;

const LEG: Cuboid = jtexg([0.0, 0.0, -1.0], [2.0, 8.0, 2.0], G, [0, 18]);

/// `AdultWolfModel.createBodyLayer(new CubeDeformation(0.2F))`'s parts, in
/// the wolf's own order, so its pose dresses them (`Rig::on`).
pub(in crate::entity::model) static BONES: &[Bone] = &[
    bone(&[], ROOT, [-1.0, 13.5, -7.0], ZERO),
    bone(
        &[
            jtexg([-2.0, -3.0, -2.0], [6.0, 6.0, 4.0], G, [0, 0]),
            jtexg([-2.0, -5.0, 0.0], [2.0, 2.0, 1.0], G, [16, 14]),
            jtexg([2.0, -5.0, 0.0], [2.0, 2.0, 1.0], G, [16, 14]),
            jtexg([-0.5, -0.001, -5.0], [3.0, 3.0, 4.0], G, [0, 10]),
        ],
        0,
        ZERO,
        ZERO,
    ),
    bone(&[jtexg([-3.0, -2.0, -3.0], [6.0, 9.0, 6.0], G, [18, 14])], ROOT, [0.0, 14.0, 2.0], [FRAC_PI_2, 0.0, 0.0]),
    bone(&[jtexg([-3.0, -3.0, -3.0], [8.0, 6.0, 7.0], G, [21, 0])], ROOT, [-1.0, 14.0, -3.0], [FRAC_PI_2, 0.0, 0.0]),
    bone(&[LEG.mirrored()], ROOT, [-2.5, 16.0, 7.0], ZERO),
    bone(&[LEG], ROOT, [0.5, 16.0, 7.0], ZERO),
    bone(&[LEG.mirrored()], ROOT, [-2.5, 16.0, -4.0], ZERO),
    bone(&[LEG], ROOT, [0.5, 16.0, -4.0], ZERO),
    bone(&[], ROOT, [-1.0, 12.0, 8.0], [PI / 5.0, 0.0, 0.0]),
    bone(&[jtexg([0.0, 0.0, -1.0], [2.0, 8.0, 2.0], G, [9, 18])], 8, ZERO, ZERO),
];

/// The layers of the armour `m` wears, or `None` without any.
pub(in crate::entity::model) fn skin(m: &Mob) -> Option<skins::Skin> {
    let stack = m.wolf_armor.as_ref()?.armor?;
    let dyed = crate::entity::wolf_armor::color(stack).is_some();
    let cracks = Tex::from(crate::entity::wolf_armor::cracks(stack.damage));
    Some(skins::Skin::layers(&[
        Some(la::WOLF_ARMOR),
        dyed.then_some(la::WOLF_ARMOR_OVERLAY),
        (cracks > 0).then(|| la::WOLF_ARMOR_CRACKS + cracks - 1),
    ]))
}

/// The dye over the armour, or white.
pub(in crate::entity::model) fn dye(m: &Mob) -> Rgb {
    let stack = m.wolf_armor.as_ref().and_then(|s| s.armor);
    stack.and_then(crate::entity::wolf_armor::color).unwrap_or([255; 3])
}

// ---------------------------------------------------------------- art

const SCUTE: Rgb = [172, 108, 92];
const EDGE: Rgb = [214, 156, 132];
const SEAM: Rgb = [112, 64, 58];
const STRAP: Rgb = [178, 138, 92];
const STRAP_DARK: Rgb = [128, 92, 60];
const BUCKLE: Rgb = [226, 210, 178];
const DYE: Rgb = [226, 226, 226];
const DYE_DARK: Rgb = [176, 176, 176];
const CRACK: Rgb = [66, 40, 40];
const CRACK_EDGE: Rgb = [108, 68, 62];

/// What the armour is made of at a texel, if anything: plates over the
/// back, the brow and the shins, straps under the belly and round the head
/// and legs.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Piece {
    /// A scute's rim, its face, and the seam behind it.
    Edge,
    Plate,
    Seam,
    Strap,
    Buckle,
}

fn piece(at: &At, c: &Cuboid) -> Option<Piece> {
    use Piece::*;
    let (face, col, row) = net_face(c, at.texel);
    // Scutes overlap down the body from the shoulders.
    let plates = |along: i32, across: i32| {
        let along = along + i32::from(across % 3 == 0);
        match along % 3 {
            0 => Edge,
            1 => Plate,
            _ => Seam,
        }
    };
    match at.bone {
        REAL_HEAD if at.cube == 0 => match face {
            // A cap over the skull with a strap under the jaw.
            Face::Down => Some(if row == 3 { Edge } else { plates(row + 1, col) }),
            Face::North => match (row, col) {
                (0, _) => Some(Edge),
                (1, 2 | 3) => Some(Plate),
                _ => None,
            },
            Face::South => (row < 3).then(|| plates(row, col)),
            Face::West | Face::East => {
                let back = if face == Face::West { 3 - col } else { col };
                match (row, back) {
                    (0, _) => Some(Edge),
                    (1, 1..) => Some(Plate),
                    (2, 2..) => Some(Seam),
                    (3.., 2) => Some(if row == 4 { Buckle } else { Strap }),
                    _ => None,
                }
            }
            Face::Up => None,
        },
        BODY | MANE => {
            let depth = at.size.z.round() as i32;
            let (down, along) = (at.row(), at.depth());
            if at.top() {
                Some(plates(along, at.col()))
            } else if at.side() {
                let hem = if at.bone == BODY { 4 } else { 5 } - i32::from(along % 3 == 2);
                if down < hem {
                    Some(if down == hem - 1 { Edge } else { plates(along, down) })
                } else if along == depth / 2 {
                    Some(if down == hem { Buckle } else { Strap })
                } else {
                    None
                }
            } else if at.bottom() {
                (along == depth / 2).then_some(Strap)
            } else {
                // The rump, and the mane's own back edge.
                (at.back() && down < 2).then_some(if down == 1 { Edge } else { Plate })
            }
        }
        REAL_TAIL => None,
        4..=7 => match (row, face) {
            (_, Face::Up | Face::Down) => None,
            (1, _) => Some(Strap),
            (2, Face::North) => Some(Edge),
            (3, Face::North) => Some(Plate),
            (2, Face::West | Face::East) if at.depth() == 0 => Some(Plate),
            _ => None,
        },
        _ => None,
    }
}

/// Paints the scutes, the dyed overlay (in greys its dye tints) or one of
/// the three crack stages.
pub(super) fn paint(t: Tex, img: &mut Image) {
    paint_bones(img, BONES, |at| {
        let what = piece(at, &BONES[at.bone].boxes[at.cube])?;
        let plate = matches!(what, Piece::Edge | Piece::Plate | Piece::Seam);
        match t {
            la::WOLF_ARMOR => {
                let c = match what {
                    Piece::Edge => EDGE,
                    Piece::Plate => SCUTE,
                    Piece::Seam => SEAM,
                    Piece::Strap if at.texel[0] % 2 == 0 => STRAP_DARK,
                    Piece::Strap => STRAP,
                    Piece::Buckle => BUCKLE,
                };
                Some(speckle(c, at, 0.06))
            }
            la::WOLF_ARMOR_OVERLAY => match what {
                Piece::Plate => Some(speckle(DYE, at, 0.05)),
                Piece::Edge if at.top() || at.side() => Some(speckle(DYE, at, 0.03)),
                Piece::Seam if at.top() => Some(speckle(DYE_DARK, at, 0.05)),
                _ => None,
            },
            _ => {
                // Cracks run along the level lines of a smooth noise, wider
                // and more of them at each stage.
                let stage = t - la::WOLF_ARMOR_CRACKS;
                let line = (blotch(at.p, 2.7, 0xC2A6) - 0.52).abs();
                let more = (blotch(at.p, 2.1, 0xC2A7) - 0.5).abs();
                let (a, b) = [(0.035, 0.0), (0.07, 0.035), (0.10, 0.085)][usize::from(stage)];
                if !plate || line >= a && more >= b {
                    return None;
                }
                Some(speckle(if line < a * 0.6 || more < b * 0.6 { CRACK } else { CRACK_EDGE }, at, 0.05))
            }
        }
    });
}
