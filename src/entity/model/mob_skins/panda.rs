//! v1.14 Track 12: the panda on Java 26.4.1's `PandaModel` (64 × 64) and
//! the cub on `BabyPandaModel` (64 × 64), textured by gene, posed by
//! `PandaModel.setupAnim` (with the cub's `animateSitting`) and
//! `PandaRenderer.setupRotations`: sitting back, eating, sneezing, shaking
//! its head, hiding from thunder, lying on its back and rolling over. What
//! it eats is a real item in its paws (`PandaHoldsItemLayer`).

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

use super::super::rig::{Bone, ROOT, Rig, bone, jtex};
use super::brush::{blotch, ink, pelt};
use super::*;
use crate::entity::mob_anim::lerp;
use skins::{Face, land_air as la};

const ZERO: [f32; 3] = [0.0; 3];

/// The parts `setupAnim` moves: right hind, left hind, right front and left
/// front are the legs.
struct Ids {
    head: usize,
    body: usize,
}
const LEGS: [usize; 4] = [2, 3, 4, 5];

const LEG: &[Cuboid] = &[jtex([-3.0, 0.0, -3.0], [6.0, 9.0, 6.0], [40, 0])];

/// `PandaModel.createBodyLayer`: head, body, right and left hind legs,
/// right and left front legs.
pub(in crate::entity::model) static ADULT: &[Bone] = &[
    bone(
        &[
            jtex([-6.5, -5.0, -4.0], [13.0, 10.0, 9.0], [0, 6]),
            jtex([-3.5, 0.0, -6.0], [7.0, 5.0, 2.0], [45, 16]),
            jtex([3.5, -8.0, -1.0], [5.0, 4.0, 1.0], [52, 25]),
            jtex([-8.5, -8.0, -1.0], [5.0, 4.0, 1.0], [52, 25]),
        ],
        ROOT,
        [0.0, 11.5, -17.0],
        ZERO,
    ),
    bone(&[jtex([-9.5, -13.0, -6.5], [19.0, 26.0, 13.0], [0, 25])], ROOT, [0.0, 10.0, 0.0], [FRAC_PI_2, 0.0, 0.0]),
    bone(LEG, ROOT, [-5.5, 15.0, 9.0], ZERO),
    bone(LEG, ROOT, [5.5, 15.0, 9.0], ZERO),
    bone(LEG, ROOT, [-5.5, 15.0, -9.0], ZERO),
    bone(LEG, ROOT, [5.5, 15.0, -9.0], ZERO),
];
const ADULT_IDS: Ids = Ids { head: 0, body: 1 };

const CUB_LEG: [f32; 3] = [-1.5, 0.0, -1.5];
const CUB_LEG_SIZE: [f32; 3] = [3.0, 2.0, 3.0];

/// `BabyPandaModel.createBodyLayer`: body, head, the legs as the adult's.
pub(in crate::entity::model) static BABY: &[Bone] = &[
    bone(&[jtex([-4.5, -3.5, -5.5], [9.0, 7.0, 11.0], [0, 11])], ROOT, [0.0, 18.5, 2.5], ZERO),
    bone(
        &[
            jtex([-3.5, -3.0, -5.0], [7.0, 6.0, 5.0], [0, 0]),
            jtex([-2.0, 1.0, -6.0], [4.0, 2.0, 1.0], [24, 6]),
            jtex([-4.5, -4.0, -3.5], [3.0, 3.0, 1.0], [24, 0]),
            jtex([1.5, -4.0, -3.5], [3.0, 3.0, 1.0], [33, 0]),
        ],
        ROOT,
        [0.0, 19.0, -3.0],
        ZERO,
    ),
    bone(&[jtex(CUB_LEG, CUB_LEG_SIZE, [0, 34])], ROOT, [-3.0, 22.0, 6.5], ZERO),
    bone(&[jtex(CUB_LEG, CUB_LEG_SIZE, [12, 34])], ROOT, [3.0, 22.0, 6.5], ZERO),
    bone(&[jtex(CUB_LEG, CUB_LEG_SIZE, [0, 29])], ROOT, [-3.0, 22.0, -1.5], ZERO),
    bone(&[jtex(CUB_LEG, CUB_LEG_SIZE, [12, 29])], ROOT, [3.0, 22.0, -1.5], ZERO),
];
const BABY_IDS: Ids = Ids { head: 1, body: 0 };

/// The eased amounts `PandaRenderer.extractRenderState` reads.
struct Amounts {
    sit: f32,
    back: f32,
    /// The head's and legs' part of a roll (a cub's stays 0) and the whole
    /// panda's turn, `rollCounter` with the partial tick.
    roll: f32,
    roll_time: f32,
}

fn amounts(m: &Mob, alpha: f32, baby: bool) -> Amounts {
    let a = &m.anim;
    let rolling = m.panda.as_ref().map_or(0, |s| s.rolling);
    Amounts {
        sit: lerp(alpha, a.o_sit, a.sit),
        back: lerp(alpha, a.o_back, a.back),
        roll: if baby { 0.0 } else { lerp(alpha, a.o_tumble, a.tumble) },
        roll_time: if rolling > 0 { f32::from(rolling) + alpha } else { 0.0 },
    }
}

/// `PandaRenderer.setupRotations` after the body's yaw: where the whole
/// panda is put (pixels from its feet) and turned. A roll is four quarter
/// turns of 8 ticks, each a tick's pause at its end; sitting tips it back;
/// lying turns it over.
fn turns(m: &Mob, time: f32, a: &Amounts, baby: bool) -> (Vec3, Quat) {
    let mut at = Vec3::ZERO;
    let mut rot = Quat::IDENTITY;
    // Java's pose stack: each step is applied inside the ones before it.
    // Its frame is this one turned half about y, so its x turns change
    // sign and its z moves too.
    let mut shift = |v: Vec3, rot: &Quat| at += *rot * v;
    let up = |y: f32| Vec3::Y * y * 16.0;
    let tip = |degrees: f32| Quat::from_rotation_x(-degrees.to_radians());
    if a.roll_time > 0.0 {
        let quarter = (a.roll_time / 8.0).floor();
        let y = if baby { 0.3 } else { 0.8 };
        if quarter < 4.0 {
            let tick = (a.roll_time - quarter * 8.0).floor();
            let part = a.roll_time.fract();
            // The next tick's angle, unless that belongs to the next
            // quarter (`getAngle`).
            let step = if tick + 1.0 < 8.0 { tick + part } else { tick };
            let turned = step / 7.0;
            let angle = quarter * 90.0 + turned * 90.0;
            let lift = match quarter as i32 {
                0 => (y + 0.2) * turned,
                1 => y + 0.2 + (y - 0.2) * turned,
                2 => y + y * (1.0 - turned),
                _ => y * (1.0 - turned),
            };
            shift(up(lift), &rot);
            rot *= tip(-angle);
        }
    }
    let pitch = head_x(m).to_degrees();
    if a.sit > 0.0 {
        shift(up(0.8 * a.sit), &rot);
        rot *= tip(pitch + 90.0 * a.sit);
        shift(up(-a.sit), &rot);
        if m.panda.as_ref().is_some_and(|s| s.scared) {
            rot *= Quat::from_rotation_y(((age_ticks(time) * 1.25).cos() * PI * 0.05).to_radians());
            if baby {
                shift(Vec3::new(0.0, 0.8, -0.55) * 16.0, &rot);
            }
        }
    }
    if a.back > 0.0 {
        shift(up(if baby { 0.5 } else { 1.3 } * a.back), &rot);
        rot *= tip(pitch + 180.0 * a.back);
    }
    (at, rot)
}

/// `PandaRenderer.getTextureLocation`: the gene it shows.
fn texture(m: &Mob, baby: bool) -> Tex {
    let gene = m.panda.as_ref().map_or(0, |s| s.variant() as Tex);
    gene + if baby { la::PANDA_BABY } else { la::PANDA }
}

/// `PandaModel.setupAnim` (a `QuadrupedModel`), the cub's with
/// `BabyPandaModel.animateSitting`, turned as [`turns`] says.
pub(in crate::entity::model) fn panda(m: &Mob, time: f32, alpha: f32, baby: bool) -> Parts {
    let (bones, ids) = if baby { (BABY, BABY_IDS) } else { (ADULT, ADULT_IDS) };
    let mut r = Rig::new(bones);
    let age = age_ticks(time);
    let [rh, lh, rf, lf] = LEGS;
    let Ids { head, body } = ids;
    r.look(head, m);
    r.quadruped_walk(m, LEGS, motion::LEG_SWING);
    let a = amounts(m, alpha, baby);
    let s = m.panda.as_deref();
    if s.is_some_and(|s| s.unhappy > 0) {
        r.y_rot(head, 0.35 * (0.6 * age).sin());
        r.z_rot(head, 0.35 * (0.6 * age).sin());
        r.x_rot(rf, -0.75 * (0.3 * age).sin());
        r.x_rot(lf, 0.75 * (0.3 * age).sin());
    }
    match s.map_or(0, |s| s.sneezing) {
        t @ 1..=14 => r.x_rot(head, -FRAC_PI_4 * f32::from(t) / 14.0),
        15..=19 => r.x_rot(head, -FRAC_PI_4),
        _ => {}
    }
    if a.sit > 0.0 {
        if baby {
            r.rot[body][0] = rot_lerp(a.sit, r.rot[body][0], PI / 18.0);
            r.at[body][2] = lerp(a.sit, r.at[body][2], -1.5);
            r.at[head][2] = lerp(a.sit, r.at[head][2], -11.5);
            r.at[head][1] = lerp(a.sit, r.at[head][1], 17.5);
            for (legs, z) in [([rf, lf], -5.0), ([rh, lh], 3.0)] {
                for leg in legs {
                    r.at[leg][2] = lerp(a.sit, r.at[leg][2], z);
                }
            }
        } else {
            r.rot[body][0] = rot_lerp(a.sit, r.rot[body][0], 1.740_796_3);
            r.rot[head][0] = rot_lerp(a.sit, r.rot[head][0], FRAC_PI_2);
        }
        r.z_rot(rf, -0.270_796_42);
        r.z_rot(lf, 0.270_796_42);
        r.z_rot(rh, 0.570_796_4);
        r.z_rot(lh, -0.570_796_4);
        let bob = 0.2 * (age * 0.6).sin();
        if s.is_some_and(|s| s.eating > 0) {
            r.x_rot(head, FRAC_PI_2 + bob);
            r.x_rot(rf, -0.4 - bob);
            r.x_rot(lf, -0.4 - bob);
        }
        if s.is_some_and(|s| s.scared) {
            r.x_rot(head, 2.170_796_4);
            r.x_rot(rf, -0.9);
            r.x_rot(lf, -0.9);
        }
    }
    if a.back > 0.0 {
        let (hind, front) = (0.6 * (age * 0.15).sin(), 0.3 * (age * 0.25).sin());
        r.x_rot(rh, -hind);
        r.x_rot(lh, hind);
        r.x_rot(rf, front);
        r.x_rot(lf, -front);
        r.rot[head][0] = rot_lerp(a.back, r.rot[head][0], FRAC_PI_2);
    }
    if a.roll > 0.0 {
        r.rot[head][0] = rot_lerp(a.roll, r.rot[head][0], 2.056_194_5);
        let kick = 0.5 * (age * 0.5).sin();
        r.x_rot(rh, -kick);
        r.x_rot(lh, kick);
        r.x_rot(rf, kick);
        r.x_rot(lf, -kick);
    }
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(texture(m, baby)));
    let (at, rot) = turns(m, time, &a, baby);
    p.transform(at, rot);
    p
}

/// `PandaHoldsItemLayer`: the item a sitting panda eats, held between its
/// paws in the model's own frame (0.1 to the side, 1.4 down, 0.6 forward,
/// bobbing as it chews), in the item's `ground` display.
#[allow(clippy::too_many_arguments)]
pub(in crate::entity::model) fn held(
    out: &mut EntityMesh,
    m: &Mob,
    time: f32,
    alpha: f32,
    origin: Vec3,
    body: Quat,
    scale: f32,
    light: ([u8; 4], u8),
) {
    use glam::Mat4;
    let Some(s) = m.panda.as_deref() else { return };
    let Some(stack) = m.animal.as_ref().and_then(|a| a.mouth) else { return };
    if !s.sitting || s.scared {
        return;
    }
    let (mut y, mut z) = (1.4, -0.6);
    if s.eating > 0 {
        let chew = (age_ticks(time) * 0.6).sin();
        z -= 0.2 * chew + 0.2;
        y -= 0.09 * chew;
    }
    let baby = m.is_baby();
    let (at, rot) = turns(m, time, &amounts(m, alpha, baby), baby);
    let paws = Mat4::from_translation(origin)
        * Mat4::from_quat(body)
        * Mat4::from_scale(Vec3::splat(scale / 16.0))
        * Mat4::from_translation(at)
        * Mat4::from_quat(rot)
        // Java's model frame: down from 24.016 pixels above the feet.
        * Mat4::from_translation(Vec3::Y * 24.016)
        * Mat4::from_rotation_x(PI)
        * Mat4::from_scale(Vec3::splat(16.0))
        * Mat4::from_translation(Vec3::new(0.1, y, z));
    let view = crate::resource_pack::models::View::new(
        crate::resource_pack::models::DisplayContext::Ground,
        crate::resource_pack::models::Holder::Living,
    )
    .of("panda");
    let _view = crate::resource_pack::models::enter(view);
    let display = crate::content::item_display::drawn(&stack);
    out.push_held(HeldItemModel {
        stack,
        transform: paws * crate::content::item_display::Context::Ground.matrix(&display),
        sky_light: f32::from(light.0[0]) / 255.0,
        block_light: f32::from(light.1) / 255.0,
        block: None,
        icon: None,
        tint: None,
        view,
    });
}

// ---------------------------------------------------------------- art

const WHITE: Rgb = [244, 242, 236];
const SHADE: Rgb = [218, 217, 212];
const BLACK: Rgb = [40, 38, 46];
const CREAM: Rgb = [240, 226, 200];
const TAN: Rgb = [216, 196, 164];
const BROWN: Rgb = [128, 84, 54];
const NOSE: Rgb = [34, 28, 34];
const GLINT: Rgb = [250, 250, 246];
const TONGUE: Rgb = [236, 128, 142];
const SNOT: Rgb = [158, 208, 116];
const TEAR: Rgb = [134, 188, 224];
const RED: Rgb = [196, 60, 52];

/// Each gene's face, over the muzzle that covers the lower five rows of
/// the middle seven columns: `b` the patches, `e` an eye's shine inside
/// them, `l` a lid, `s` a grey brow, `t` a tear, `r` an angry eye.
const FACES: [[&str; 10]; 7] = [
    // Normal: patches slanting down and out.
    ["", "", "  bbb   bbb  ", " bbeb   bebb ", " bbbb   bbbb ", " bb       bb ", "", "", "", ""],
    // Lazy: heavy lids over a slit of the patch.
    ["", "", "   bb   bb   ", "  lll   lll  ", " bbbb   bbbb ", " bb       bb ", "", "", "", ""],
    // Worried: patches falling away outside, brows up in the middle.
    [
        "",
        "    s   s    ",
        "  ss     ss  ",
        " bbbb   bbbb ",
        " bebb   bbeb ",
        " bbb     bbb ",
        " bb       bb ",
        " b         b ",
        "",
        "",
    ],
    // Playful: round and wide.
    ["", "   bb   bb   ", "  bbbb bbbb  ", "  bebb bbeb  ", "  bbbb bbbb  ", "", "", "", "", ""],
    // Brown: as normal.
    ["", "", "  bbb   bbb  ", " bbeb   bebb ", " bbbb   bbbb ", " bb       bb ", "", "", "", ""],
    // Weak: small patches, running eyes.
    [
        "",
        "",
        "  bbb   bbb  ",
        "  beb   beb  ",
        "  bbb   bbb  ",
        "  t       t  ",
        "  t       t  ",
        "  t       t  ",
        "",
        "",
    ],
    // Aggressive: brows pressed down over the nose.
    ["", " bb       bb ", " bbbb   bbbb ", "  bbbb bbbb  ", "   brb brb   ", "", "", "", "", ""],
];
/// The muzzle's front: `n` nose, `m` mouth, `p` tongue, `g` snot.
const MUZZLES: [[&str; 5]; 7] = [
    ["  nnn  ", "   n   ", "   m   ", " mm mm ", ""],
    ["  nnn  ", "   n   ", "       ", " mmmmm ", ""],
    ["  nnn  ", "   n   ", "       ", "  mmm  ", " m   m "],
    ["  nnn  ", "   n   ", " m   m ", "  mmm  ", "   p   "],
    ["  nnn  ", "   n   ", "   m   ", " mm mm ", ""],
    ["  nnn  ", "  gng  ", "  g    ", "  gmm  ", ""],
    ["  nnn  ", "   n   ", "  mmm  ", " m   m ", ""],
];
const CUB_FACES: [[&str; 6]; 7] = [
    ["", " bb bb ", "beb beb", "bb   bb", "", ""],
    ["", " bb bb ", "bll llb", "bb   bb", "", ""],
    ["  s s  ", "sbb bbs", "beb beb", "bb   bb", "b     b", ""],
    [" bb bb ", "bbb bbb", "beb beb", "bb   bb", "", ""],
    ["", " bb bb ", "beb beb", "bb   bb", "", ""],
    ["", " bb bb ", "beb beb", "bb   bb", "tt   tt", "t     t"],
    ["b     b", "bbb bbb", " br rb ", " b   b ", "", ""],
];

fn panda_texel(gene: usize, baby: bool, at: &At, c: &Cuboid) -> Rgba {
    let (face, col, row) = net_face(c, at.texel);
    let brown = gene == 4;
    let (pale, shade, dark) = if brown { (CREAM, TAN, BROWN) } else { (WHITE, SHADE, BLACK) };
    let ids = if baby { BABY_IDS } else { ADULT_IDS };
    let mut colour = if blotch(at.p, 2.4, 0xBA2D) > 0.68 { mix(pale, shade, 0.6) } else { pale };
    if at.bone == ids.head {
        match at.cube {
            0 if face == Face::North => {
                let art: &[&str] = if baby { &CUB_FACES[gene] } else { &FACES[gene] };
                match ink(art, col, row) {
                    b'b' => colour = dark,
                    b'e' => return speckle(GLINT, at, 0.0),
                    b'l' => colour = mix(dark, pale, 0.42),
                    b's' => colour = mix(shade, dark, 0.35),
                    b't' => return speckle(TEAR, at, 0.02),
                    b'r' => return speckle(RED, at, 0.0),
                    _ => {}
                }
            }
            0 => {
                if at.bottom() {
                    colour = shade;
                }
            }
            1 => {
                let art: &[&str] = if baby { &[" nn ", " mm "] } else { &MUZZLES[gene] };
                let on = if face == Face::North { ink(art, col, row) } else { b' ' };
                // The nose runs back onto the muzzle's top.
                let bridge = at.top() && at.depth() == 0 && at.inset() >= if baby { 1 } else { 2 };
                match on {
                    b'n' => return speckle(NOSE, at, 0.03),
                    b'm' if baby && gene == 3 && col == 1 => return speckle(TONGUE, at, 0.0),
                    b'm' if baby && gene == 5 && col == 2 => return speckle(SNOT, at, 0.0),
                    b'm' => colour = mix(pale, NOSE, if baby { 0.3 } else { 0.55 }),
                    b'p' => return speckle(TONGUE, at, 0.0),
                    b'g' => return speckle(SNOT, at, 0.03),
                    _ if bridge => return speckle(NOSE, at, 0.03),
                    _ => colour = mix(pale, shade, 0.4),
                }
            }
            // Round ears, a little lighter inside.
            _ => {
                colour = if at.front() && row >= 1 && at.inset() >= 1 { mix(dark, pale, 0.16) } else { dark };
            }
        }
    } else if at.bone == ids.body {
        // The black yoke over the shoulders, its edges uneven, and a tail
        // on the rump.
        // Its back edge wanders more than the one behind the head.
        let depth = at.depth() as f32;
        let ragged = blotch(at.p, 2.0, 0xBA2E) - 0.5;
        let yoke = if baby { 0.5..3.6 + ragged * 1.6 } else { 1.6 + ragged..8.6 + ragged * 2.6 };
        let tail = at.back() && {
            let (w, h) = if baby { (1, 1) } else { (2, 3) };
            let middle = at.size.x.round() as i32 / 2;
            (at.col() - middle).abs() <= w && (1..=h).contains(&at.row())
        };
        if tail {
            colour = mix(pale, [255; 3], 0.6);
        } else if yoke.contains(&depth) {
            colour = dark;
        } else if at.bottom() || at.back() && at.row() >= at.size.y.round() as i32 - 3 {
            colour = shade;
        }
    } else {
        colour = if at.bottom() { mix(dark, pale, 0.14) } else { dark };
        if !baby && at.front() && at.row() == 8 && at.col() % 2 == 1 {
            colour = mix(dark, pale, 0.3);
        }
    }
    pelt(colour, at, 0.10)
}

/// Paints a panda or a cub of any gene.
pub(super) fn paint(t: Tex, img: &mut Image) {
    let baby = t >= la::PANDA_BABY;
    let gene = usize::from(t - if baby { la::PANDA_BABY } else { la::PANDA });
    let bones = if baby { BABY } else { ADULT };
    paint_bones(img, bones, |at| Some(panda_texel(gene, baby, at, &bones[at.bone].boxes[at.cube])));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An eye's shine reads as an eye only with its dark patch round it:
    /// beside the pale fur, or against the muzzle that covers the face's
    /// lower middle, it is a notch in the patch. The grown panda's face has
    /// room for the patch at the shine's corners too.
    #[test]
    fn an_eye_s_shine_is_inside_its_patch() {
        // The columns and first row the muzzle stands in front of.
        let adult = FACES.iter().map(|f| (&f[..], 3..=9, 5));
        let cub = CUB_FACES.iter().map(|f| (&f[..], 2..=4, 4));
        for (which, (art, across, down)) in adult.chain(cub).enumerate() {
            let at = |col: i32, row: i32| if across.contains(&col) && row >= down { b'#' } else { ink(art, col, row) };
            for row in 0..art.len() as i32 {
                for (col, _) in art[row as usize].bytes().enumerate().filter(|(_, c)| *c == b'e') {
                    let col = col as i32;
                    for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                        let near = at(col + dx, row + dy);
                        assert_eq!(near as char, 'b', "face {which}, beside the eye at {col}, {row}");
                    }
                    for (dx, dy) in [(1, 1), (-1, 1), (1, -1), (-1, -1)] {
                        let bare = at(col + dx, row + dy) == b' ';
                        assert!(which >= FACES.len() || !bare, "face {which}, the eye's corner at {col}, {row}");
                    }
                }
            }
        }
    }
}
