//! v1.14 Track 12: the cat and ocelot on Java 26.4.1's `AdultFelineModel`
//! (64 × 32) and `BabyFelineModel` (32 × 32), textured: the eleven cats,
//! the ocelot, their young, and `CatCollarLayer`'s collar, which is a
//! second layer over the coat that takes its dye. The poses are
//! `adult_feline`'s and `baby_rigs::feline`'s.

use std::f32::consts::FRAC_PI_2;

use super::super::rig::{Bone, ROOT, bone, jtex};
use super::brush::{ink, pelt};
use super::*;
use skins::{Face, land_air as la};

const ZERO: [f32; 3] = [0.0; 3];

const HIND: &[Cuboid] = &[jtex([-1.0, 0.0, 1.0], [2.0, 6.0, 2.0], [8, 13])];
const FRONT: &[Cuboid] = &[jtex([-1.0, 0.0, 0.0], [2.0, 10.0, 2.0], [40, 0])];

/// `AdultFelineModel.createBodyMesh` (cats are drawn through
/// `CAT_TRANSFORMER`'s 0.8).
pub(in crate::entity::model) static ADULT: &[Bone] = &[
    bone(
        &[
            jtex([-2.5, -2.0, -3.0], [5.0, 4.0, 5.0], [0, 0]),
            jtex([-1.5, -0.001, -4.0], [3.0, 2.0, 2.0], [0, 24]),
            jtex([-2.0, -3.0, 0.0], [1.0, 1.0, 2.0], [0, 10]),
            jtex([1.0, -3.0, 0.0], [1.0, 1.0, 2.0], [6, 10]),
        ],
        ROOT,
        [0.0, 15.0, -9.0],
        ZERO,
    ),
    bone(&[jtex([-2.0, 3.0, -8.0], [4.0, 16.0, 6.0], [20, 0])], ROOT, [0.0, 12.0, -10.0], [FRAC_PI_2, 0.0, 0.0]),
    bone(&[jtex([-0.5, 0.0, 0.0], [1.0, 8.0, 1.0], [0, 15])], ROOT, [0.0, 15.0, 8.0], [0.9, 0.0, 0.0]),
    bone(&[super::super::rig::jtexg([-0.5, 0.0, 0.0], [1.0, 8.0, 1.0], -0.02, [4, 15])], ROOT, [0.0, 20.0, 14.0], ZERO),
    bone(HIND, ROOT, [1.1, 18.0, 5.0], ZERO),
    bone(HIND, ROOT, [-1.1, 18.0, 5.0], ZERO),
    bone(FRONT, ROOT, [1.2, 14.1, -5.0], ZERO),
    bone(FRONT, ROOT, [-1.2, 14.1, -5.0], ZERO),
];

const LEG: [f32; 3] = [-0.5, 0.0, -1.0];
const LEG_SIZE: [f32; 3] = [1.0, 2.0, 2.0];

/// `BabyFelineModel.createBodyLayer`.
pub(in crate::entity::model) static BABY: &[Bone] = &[
    bone(
        &[
            jtex([-2.5, -3.0, -2.875], [5.0, 4.0, 4.0], [0, 0]),
            jtex([-2.0, -4.0, -0.875], [1.0, 1.0, 2.0], [18, 0]),
            jtex([1.0, -4.0, -0.875], [1.0, 1.0, 2.0], [24, 0]),
            jtex([-1.5, -1.0, -3.875], [3.0, 2.0, 1.0], [18, 3]),
        ],
        ROOT,
        [0.0, 20.0, -3.125],
        ZERO,
    ),
    bone(&[jtex(LEG, LEG_SIZE, [18, 18])], ROOT, [1.0, 22.0, -1.5], ZERO),
    bone(&[jtex(LEG, LEG_SIZE, [12, 18])], ROOT, [-1.0, 22.0, -1.5], ZERO),
    bone(&[jtex(LEG, LEG_SIZE, [18, 22])], ROOT, [1.0, 22.0, 2.5], ZERO),
    bone(&[jtex([-2.0, -1.5, -3.5], [4.0, 3.0, 7.0], [0, 8])], ROOT, [0.0, 20.5, 0.5], ZERO),
    bone(&[jtex(LEG, LEG_SIZE, [12, 22])], ROOT, [-1.0, 22.0, 2.5], ZERO),
    bone(
        &[jtex([-0.5, -0.107, 0.0849], [1.0, 1.0, 5.0], [0, 18])],
        ROOT,
        [0.0, 19.107, 3.9151],
        [-0.567_232, 0.0, 0.0],
    ),
];

/// The coat and, on a tame cat, the collar over it.
pub(in crate::entity::model) fn skin(m: &Mob, baby: bool) -> skins::Skin {
    let a = m.animal.as_deref();
    let coat = match (m.kind == MobKind::Cat, baby) {
        (true, false) => la::CAT + Tex::from(a.map_or(0, |a| a.variant)) % la::CATS,
        (true, true) => la::CAT_BABY + Tex::from(a.map_or(0, |a| a.variant)) % la::CATS,
        (false, false) => la::OCELOT,
        (false, true) => la::OCELOT_BABY,
    };
    let tame = m.kind == MobKind::Cat && a.is_some_and(|a| a.owner.is_some());
    let collar = if baby { la::CAT_COLLAR_BABY } else { la::CAT_COLLAR };
    skins::Skin::layers(&[Some(coat), tame.then_some(collar)])
}

// ---------------------------------------------------------------- art

/// How a coat's markings lie.
#[derive(Clone, Copy, PartialEq)]
enum Marks {
    Plain,
    /// Bars down the flanks, rings on the legs and tail, a striped brow.
    Tabby,
    /// White muzzle, chest, belly and paws.
    Tuxedo,
    /// A dark face, ears, legs and tail; `blaze`: a pale stripe up the
    /// face and pale paws.
    Points {
        blaze: bool,
    },
    /// Big patches in two colours on white.
    Calico,
    /// Coloured over the back, brow and tail, white below.
    Mantle,
    /// Dark rosettes on the flanks.
    Spots,
}

struct Coat {
    base: Rgb,
    /// The markings' colour, and calico's second.
    dark: Rgb,
    /// Muzzle, chest and belly.
    pale: Rgb,
    eye: Rgb,
    nose: Rgb,
    marks: Marks,
}

const fn coat(base: Rgb, dark: Rgb, pale: Rgb, eye: Rgb, nose: Rgb, marks: Marks) -> Coat {
    Coat { base, dark, pale, eye, nose, marks }
}

const PINK: Rgb = [222, 138, 142];
const PUPIL: Rgb = [22, 20, 24];

/// In [`la::CAT`]'s order, then the ocelot.
static COATS: [Coat; 12] = [
    coat([33, 30, 40], [22, 20, 28], [46, 42, 56], [236, 170, 48], [74, 58, 68], Marks::Plain),
    coat([151, 118, 82], [88, 63, 44], [216, 194, 160], [168, 190, 74], [196, 118, 104], Marks::Tabby),
    coat([42, 39, 47], [30, 28, 34], [240, 237, 231], [196, 204, 82], PINK, Marks::Tuxedo),
    coat([226, 142, 66], [186, 98, 38], [250, 222, 180], [126, 176, 84], PINK, Marks::Tabby),
    coat([234, 219, 195], [86, 66, 60], [246, 236, 218], [82, 158, 226], [58, 44, 44], Marks::Points { blaze: false }),
    coat([134, 143, 160], [112, 120, 138], [160, 168, 184], [224, 146, 48], [90, 92, 108], Marks::Plain),
    coat([222, 134, 60], [66, 50, 48], [244, 240, 232], [182, 178, 74], PINK, Marks::Calico),
    coat([242, 226, 200], [218, 178, 134], [250, 242, 226], [96, 156, 208], [214, 130, 122], Marks::Mantle),
    coat([238, 230, 220], [142, 122, 114], [250, 246, 240], [78, 146, 220], PINK, Marks::Points { blaze: true }),
    coat([246, 244, 242], [226, 222, 224], [252, 251, 250], [98, 178, 206], PINK, Marks::Plain),
    coat([126, 124, 134], [98, 96, 108], [244, 242, 240], [142, 186, 88], PINK, Marks::Mantle),
    coat([226, 178, 92], [104, 66, 36], [248, 228, 182], [108, 184, 84], [150, 84, 70], Marks::Spots),
];

/// What a box is to the art.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Piece {
    Head,
    Muzzle,
    Ear,
    Body,
    Leg,
    Tail,
    /// The adult's second tail joint, which ends in the tip.
    TailTip,
}

fn limb(at: &At, baby: bool) -> Piece {
    use Piece::*;
    match (baby, at.bone, at.cube) {
        (_, 0, 0) => Head,
        (false, 0, 1) | (true, 0, 3) => Muzzle,
        (_, 0, _) => Ear,
        (false, 1, _) | (true, 4, _) => Body,
        (false, 2, _) => Tail,
        (false, 3, _) => TailTip,
        (true, 6, _) => Tail,
        _ => Leg,
    }
}

/// The face: irises outside, pupils in, one row under the brow.
const EYES: [&str; 2] = ["     ", "ip pi"];
/// The flat-faced persian's nose and mouth, on the head itself.
const FLAT: [&str; 4] = ["     ", "ip pi", "  n  ", "  m  "];

fn cat_texel(which: usize, at: &At, c: &Cuboid, baby: bool) -> Option<Rgba> {
    let s = &COATS[which];
    let limb = limb(at, baby);
    let (face, col, row) = net_face(c, at.texel);
    let persian = which == 7;
    if limb == Piece::Muzzle {
        // The persian has no muzzle, and none has a back to it.
        if persian || !baby && face == Face::South {
            return None;
        }
        if face == Face::North && col == 1 {
            return Some(speckle(if row == 0 { s.nose } else { mix(s.pale, s.dark, 0.45) }, at, 0.03));
        }
        let c = if s.marks == (Marks::Points { blaze: false }) { s.dark } else { s.pale };
        return Some(pelt(c, at, 0.05));
    }
    if limb == Piece::Head && face == Face::North {
        let art: &[&str] = if persian { &FLAT } else { &EYES };
        match ink(art, col, row) {
            b'i' => return Some(speckle(s.eye, at, 0.02)),
            b'p' => return Some(speckle(PUPIL, at, 0.02)),
            b'n' => return Some(speckle(s.nose, at, 0.02)),
            b'm' => return Some(speckle(mix(s.pale, s.dark, 0.5), at, 0.02)),
            _ => {}
        }
    }
    if limb == Piece::Ear && at.front() {
        // Inside the ear.
        return Some(speckle(mix(s.base, PINK, if which == 0 { 0.25 } else { 0.6 }), at, 0.03));
    }
    // How far down the tail joint the texel lies, root to tip.
    let along = match face {
        _ if baby => at.depth(),
        Face::Down => 0,
        Face::Up => 7,
        _ => row,
    };
    Some(pelt(marking(s, limb, at, which, baby, along), at, 0.10))
}

/// The coat's colour at a texel, markings and all.
fn marking(s: &Coat, limb: Piece, at: &At, which: usize, baby: bool, along: i32) -> Rgb {
    let depth = at.depth();
    let (row, inset) = (at.row(), at.inset());
    let rows = at.size.y.round() as i32;
    let below = limb == Piece::Body && (at.bottom() || at.n.y.abs() < 0.5 && row >= rows - 1);
    let paw = limb == Piece::Leg && (at.bottom() || row >= rows - if baby { 1 } else { 2 });
    let chest = limb == Piece::Body && at.front();
    let jaw = limb == Piece::Head && !at.top() && row >= 3;
    match s.marks {
        Marks::Plain => {
            if below || chest || jaw {
                mix(s.base, s.pale, 0.7)
            } else if limb == Piece::TailTip && along >= 6 || at.top() && limb == Piece::Head && inset == 2 {
                s.dark
            } else {
                s.base
            }
        }
        Marks::Tabby | Marks::Spots if below || jaw => s.pale,
        Marks::Tabby => {
            let bar = match limb {
                Piece::Body if at.top() => {
                    let spine = inset >= 1;
                    spine && depth % 4 != 3 || !spine && depth % 3 == 1
                }
                // Bars that lean back as they run down.
                Piece::Body if at.side() => (depth + row / 2) % 3 == 1 && row < rows - 1,
                Piece::Head if at.top() => inset != 1 && depth < 4,
                Piece::Head if at.front() => row == 0 && inset != 1,
                Piece::Head if at.side() => row == 1 && depth > 0 || row == 2 && depth > 2,
                Piece::Leg => !paw && row % 3 == 1,
                Piece::Tail => along % 3 == 1,
                Piece::TailTip => along % 3 == 1 || along >= 7,
                Piece::Ear => true,
                _ => false,
            };
            if bar { s.dark } else { s.base }
        }
        Marks::Tuxedo => {
            if below || chest || paw || jaw || limb == Piece::Head && at.front() && inset >= 1 && row >= 2 {
                s.pale
            } else {
                s.base
            }
        }
        Marks::Points { blaze } => match limb {
            Piece::Ear | Piece::Tail | Piece::TailTip => s.dark,
            Piece::Leg if blaze && paw => s.pale,
            Piece::Leg => {
                let up = 1.0 - (row as f32 + 0.5) / rows as f32;
                mix(s.dark, s.base, if blaze { up * 1.3 + 0.3 } else { up * 1.1 - 0.15 })
            }
            Piece::Head if at.front() => {
                if blaze && inset == 2 {
                    s.pale
                } else if row == 0 && !blaze {
                    mix(s.dark, s.base, 0.35)
                } else {
                    s.dark
                }
            }
            Piece::Head if at.side() && depth == 0 && row >= 1 => mix(s.dark, s.base, 0.4),
            Piece::Head if at.top() && depth == 0 && !blaze => mix(s.dark, s.base, 0.7),
            Piece::Body if at.back() => mix(s.base, s.dark, 0.35),
            _ if below || chest => s.pale,
            _ => s.base,
        },
        Marks::Calico => {
            if below || paw || chest || jaw {
                return s.pale;
            }
            if limb == Piece::Head {
                // One dark ear side, one orange.
                return match () {
                    () if at.front() && (row >= 2 || inset == 2) => s.pale,
                    () if at.p.x > 0.0 => s.dark,
                    () => s.base,
                };
            }
            match limb {
                Piece::Ear => return if at.p.x > 0.0 { s.dark } else { s.base },
                Piece::Tail => return if along < 3 { s.base } else { s.dark },
                Piece::TailTip => return s.dark,
                _ => {}
            }
            let q = at.p / if baby { 0.6 } else { 1.0 };
            let orange = super::brush::blotch(q, 4.3, 0xCA11);
            let black = super::brush::blotch(q + Vec3::splat(40.0), 4.0, 0xCA12);
            if orange > 0.56 {
                s.base
            } else if black > 0.55 {
                s.dark
            } else {
                s.pale
            }
        }
        Marks::Mantle => {
            let crown = limb == Piece::Head && (at.top() || row == 0 || at.side() && row <= 1);
            let mask = which == 7 && limb == Piece::Head && at.front();
            let saddle = limb == Piece::Body
                && (at.top() || at.side() && row <= 2 + (hash(depth, 3, 0x9A7) > 0.5) as i32 || at.back() && row <= 3);
            let tail = matches!(limb, Piece::Tail | Piece::TailTip);
            if which == 7 {
                // The persian is cream all over, warmer about the face,
                // ears, tail and feet.
                return if mask || limb == Piece::Ear || paw || limb == Piece::TailTip {
                    mix(s.base, s.dark, if mask && row >= 2 && inset >= 1 { 0.35 } else { 0.7 })
                } else if below || chest {
                    s.pale
                } else {
                    s.base
                };
            }
            if crown || saddle || tail || limb == Piece::Ear {
                let stripe = (limb == Piece::Body && at.top() && depth % 4 == 1)
                    || (tail && along % 3 == 1)
                    || (crown && at.top() && inset != 1);
                if stripe { s.dark } else { s.base }
            } else {
                s.pale
            }
        }
        Marks::Spots => {
            let spot = match limb {
                Piece::Body if at.top() => inset >= 1 && depth % 3 != 2,
                Piece::Body if at.side() => {
                    let shift = if row % 4 < 2 { 0 } else { 2 };
                    row % 2 == 1 && (depth + shift) % 4 < 2 && hash(depth / 2, row, 0x0CE1) > 0.12
                }
                Piece::Leg => !paw && (row + at.col() + depth) % 3 == 1,
                Piece::Tail => along % 2 == 1,
                Piece::TailTip => along % 2 == 1 || along >= 6,
                Piece::Head if at.top() => inset != 2 && depth % 2 == 0,
                Piece::Head if at.front() => row == 0 && inset == 1,
                Piece::Head if at.side() => row == 2 && depth % 2 == 1,
                Piece::Ear => !at.top(),
                _ => false,
            };
            if spot { s.dark } else { s.base }
        }
    }
}

/// The collar, in greys the dye tints: a band round the neck end of the
/// body, darker underneath, with a bell at the throat.
fn collar_texel(at: &At, c: &Cuboid, baby: bool) -> Option<Rgba> {
    if limb(at, baby) != Piece::Body {
        return None;
    }
    let (_, col, _) = net_face(c, at.texel);
    if at.front() {
        let row = at.row();
        let bell = if baby { row == 2 && (1..=2).contains(&col) } else { row >= 4 && (1..=2).contains(&col) };
        return bell.then(|| speckle(if row % 2 == 0 { [255; 3] } else { [206; 3] }, at, 0.02));
    }
    (!at.back() && at.depth() == 0).then(|| speckle(if at.bottom() { [196; 3] } else { [232; 3] }, at, 0.05))
}

/// Paints a cat, an ocelot, their young or a collar.
pub(super) fn paint(t: Tex, img: &mut Image) {
    let (which, baby) = match t {
        la::CAT_COLLAR | la::CAT_COLLAR_BABY => {
            let baby = t == la::CAT_COLLAR_BABY;
            let bones = if baby { BABY } else { ADULT };
            return paint_bones(img, bones, |at| collar_texel(at, &bones[at.bone].boxes[at.cube], baby));
        }
        la::OCELOT => (11, false),
        la::OCELOT_BABY => (11, true),
        t if t < la::CAT_BABY => (usize::from(t - la::CAT), false),
        t => (usize::from(t - la::CAT_BABY), true),
    };
    let bones = if baby { BABY } else { ADULT };
    paint_bones(img, bones, |at| cat_texel(which, at, &bones[at.bone].boxes[at.cube], baby));
}
