//! v1.14 Track 11: the phantom on Java 26.4.1's `PhantomModel` (64 × 64):
//! a flat body, wings and tail of two joints each, and `PhantomEyesLayer`'s
//! eyes, drawn at full brightness even while it is invisible.

use super::super::rig::{Bone, MODEL_ROOT, ROOT, Rig, bone, jtex, jtexg};
use super::*;

const ZERO: [f32; 3] = [0.0; 3];
const TAIL: usize = 1;
const LEFT_WING: usize = 3;
const RIGHT_WING: usize = 5;
const HEAD: usize = 7;

static P_BODY: &[Cuboid] = &[jtex([-3.0, -2.0, -8.0], [5.0, 3.0, 9.0], [0, 8])];
static P_TAIL_BASE: &[Cuboid] = &[jtex([-2.0, 0.0, 0.0], [3.0, 2.0, 6.0], [3, 20])];
static P_TAIL_TIP: &[Cuboid] = &[jtex([-1.0, 0.0, 0.0], [1.0, 1.0, 6.0], [4, 29])];
static P_LEFT_BASE: &[Cuboid] = &[jtex(ZERO, [6.0, 2.0, 9.0], [23, 12])];
static P_LEFT_TIP: &[Cuboid] = &[jtex(ZERO, [13.0, 1.0, 9.0], [16, 24])];
static P_RIGHT_BASE: &[Cuboid] = &[jtex([-6.0, 0.0, 0.0], [6.0, 2.0, 9.0], [23, 12]).mirrored()];
static P_RIGHT_TIP: &[Cuboid] = &[jtex([-13.0, 0.0, 0.0], [13.0, 1.0, 9.0], [16, 24]).mirrored()];
static P_HEAD: &[Cuboid] = &[jtex([-4.0, -2.0, -5.0], [7.0, 3.0, 5.0], [0, 0])];
/// `PhantomEyesLayer` draws the model again with `phantom_eyes`, which is
/// clear but for the eyes; here only the head, a hair larger.
pub(in crate::entity::model) static EYE_BOXES: &[Cuboid] = &[jtexg([-4.0, -2.0, -5.0], [7.0, 3.0, 5.0], 0.02, [0, 0])];

pub(in crate::entity::model) static BONES: &[Bone] = &[
    bone(P_BODY, ROOT, ZERO, [-0.1, 0.0, 0.0]),
    bone(P_TAIL_BASE, 0, [0.0, -2.0, 1.0], ZERO),
    bone(P_TAIL_TIP, 1, [0.0, 0.5, 6.0], ZERO),
    bone(P_LEFT_BASE, 0, [2.0, -2.0, -8.0], [0.0, 0.0, 0.1]),
    bone(P_LEFT_TIP, 3, [6.0, 0.0, 0.0], [0.0, 0.0, 0.1]),
    bone(P_RIGHT_BASE, 0, [-3.0, -2.0, -8.0], [0.0, 0.0, -0.1]),
    bone(P_RIGHT_TIP, 5, [-6.0, 0.0, 0.0], [0.0, 0.0, -0.1]),
    bone(P_HEAD, 0, [0.0, 1.0, -7.0], [0.2, 0.0, 0.0]),
    bone(EYE_BOXES, HEAD as u8, ZERO, ZERO),
];

/// `PhantomModel.setupAnim`: both joints of each wing beat
/// `cos(flapTime * 7.448 degrees) * 16 degrees`, both of the tail's droop
/// `5 + cos(2 * flapTime * ..) * 5` degrees; `flapTime` is its age plus
/// three ticks for each entity id (here its uid, kept small for the
/// float). `PhantomRenderer` sets the model 1.3125 blocks lower and 0.1875
/// back, and pitches all of it with its flight.
pub(in crate::entity::model) fn pose(m: &Mob, time: f32) -> Parts {
    let mut r = Rig::new(BONES);
    r.at[MODEL_ROOT] = [0.0, 21.0, 3.0];
    let flap_time = (m.uid % 4096) as f32 * 3.0 + age_ticks(time);
    let anim = (flap_time * 7.448_451).to_radians();
    let flap = anim.cos() * 16f32.to_radians();
    let droop = -(5.0 + (anim * 2.0).cos() * 5.0).to_radians();
    for joint in 0..2 {
        r.z_rot(LEFT_WING + joint, flap);
        r.z_rot(RIGHT_WING + joint, -flap);
        r.x_rot(TAIL + joint, droop);
    }
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(skins::PHANTOM));
    if let Some(i) = find(&p, EYE_BOXES) {
        p.data[i].skin = skins::Skin::one(skins::PHANTOM_EYES);
    }
    p.turn_about(Vec3::ZERO, Quat::from_rotation_x(head_x(m)));
    p
}

// ---------------------------------------------------------------- art

const NIGHT: Rgb = [66, 80, 132];
const NIGHT_DARK: Rgb = [44, 54, 98];
const NIGHT_PALE: Rgb = [104, 120, 170];
const FINGER: Rgb = [152, 164, 196];
const MEMBRANE: Rgb = [84, 82, 142];
const MEMBRANE_DARK: Rgb = [60, 58, 112];
const TOOTH: Rgb = [214, 216, 200];
const EYE: Rgb = [104, 176, 84];
const EYE_GLOW: Rgb = [170, 255, 104];
const EYE_CORE: Rgb = [232, 255, 186];

/// Two slanted eyes across the head's front, two texels each.
fn eye(at: &At) -> bool {
    at.bone >= HEAD && at.front() && at.row() == 1 && at.inset() <= 1
}

/// How far back the wing reaches at `out` texels from the body side, a
/// ragged edge between its fingers.
fn trailing(out: i32) -> i32 {
    [9, 9, 8, 7, 9, 8, 7, 6, 8, 7, 6, 5, 5, 6, 5, 4, 3, 3, 2][(out as usize).min(18)]
}

/// The night-blue ray: a pale spine and wing fingers over dusky membranes
/// that end in tatters, paler below.
fn texel(at: &At) -> Option<Rgba> {
    let (row, depth, col) = (at.row(), at.depth(), at.col());
    let c = match at.bone {
        0 => {
            if at.top() && col == 2 {
                if depth % 3 == 2 { NIGHT_PALE } else { FINGER }
            } else if at.bottom() || at.side() && row == 2 {
                if at.bottom() && depth % 3 == 1 { MEMBRANE_DARK } else { MEMBRANE }
            } else if at.front() || at.back() {
                NIGHT_DARK
            } else {
                NIGHT
            }
        }
        // The tail, ringed.
        1 | 2 => {
            if at.bottom() {
                MEMBRANE
            } else if depth % 2 == 1 {
                NIGHT_DARK
            } else {
                NIGHT
            }
        }
        LEFT_WING..=6 => {
            let tip = at.bone == LEFT_WING + 1 || at.bone == RIGHT_WING + 1;
            let across = if at.bone < RIGHT_WING { col } else { at.size.x.round() as i32 - 1 - col };
            let out = across + if tip { 6 } else { 0 };
            if at.back() && tip {
                return None;
            }
            if at.top() || at.bottom() {
                if tip && depth >= trailing(out) {
                    return None;
                }
                // The leading edge and three fingers fanning back from it.
                let finger = depth == 0 || [3, 8, 13].iter().any(|&f| out == f + depth / 3);
                match (finger, at.top()) {
                    (true, true) => FINGER,
                    (true, false) => NIGHT_PALE,
                    (false, true) if tip => mix(NIGHT, MEMBRANE, 0.5),
                    (false, true) => NIGHT,
                    (false, false) => MEMBRANE,
                }
            } else if at.front() {
                NIGHT_PALE
            } else {
                NIGHT_DARK
            }
        }
        _ => {
            if eye(at) {
                return Some(shade(EYE, 1.0));
            }
            if at.front() && row == 2 {
                // A wide jagged mouth.
                if col % 2 == 1 { TOOTH } else { [26, 30, 58] }
            } else if at.top() && at.inset() == 3 {
                NIGHT_PALE
            } else if at.bottom() {
                MEMBRANE
            } else if at.front() && row == 0 {
                NIGHT_DARK
            } else {
                NIGHT
            }
        }
    };
    Some(speckle(c, at, 0.08))
}

fn eyes_texel(at: &At) -> Option<Rgba> {
    (at.bone > HEAD && eye(at)).then(|| shade(if at.inset() == 1 { EYE_CORE } else { EYE_GLOW }, 1.0))
}

pub(super) fn paint(t: Tex, img: &mut Image) {
    if t == skins::PHANTOM_EYES {
        paint_bones(img, BONES, eyes_texel);
    } else {
        paint_bones(img, BONES, texel);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_nets, opaque};
    use super::*;
    use crate::entity::model::skins::Face;
    use glam::DVec3;

    /// `PhantomModel.createBodyLayer`'s numbers.
    #[test]
    fn the_phantom_is_java_s_textured_model() {
        let head = ([-4.0, -2.0, -5.0], [7.0, 3.0, 5.0], [0, 0]);
        assert_nets(
            BONES,
            &[
                ([-3.0, -2.0, -8.0], [5.0, 3.0, 9.0], [0, 8]),
                ([-2.0, 0.0, 0.0], [3.0, 2.0, 6.0], [3, 20]),
                ([-1.0, 0.0, 0.0], [1.0, 1.0, 6.0], [4, 29]),
                ([0.0; 3], [6.0, 2.0, 9.0], [23, 12]),
                ([0.0; 3], [13.0, 1.0, 9.0], [16, 24]),
                ([-6.0, 0.0, 0.0], [6.0, 2.0, 9.0], [23, 12]),
                ([-13.0, 0.0, 0.0], [13.0, 1.0, 9.0], [16, 24]),
                head,
                head,
            ],
        );
        assert!(P_RIGHT_BASE[0].tex.unwrap().mirror && P_RIGHT_TIP[0].tex.unwrap().mirror);
        assert!(!P_LEFT_BASE[0].tex.unwrap().mirror && !P_LEFT_TIP[0].tex.unwrap().mirror);
    }

    /// Both wings beat together, the tips twice as far; the whole phantom
    /// tips up as it climbs; the eyes ride the head in their own texture.
    #[test]
    fn the_phantom_beats_its_wings_and_pitches_with_its_flight() {
        let mut m = Mob::new(MobKind::Phantom, DVec3::ZERO, 0.0);
        m.uid = 0;
        // Age 0: `cos(0) * 16` degrees down (Java's +z turn drops the left wing).
        let p = pose(&m, 0.0);
        let level = |i: usize, out: Vec3| (p[i].rot * out).normalize().y.asin().to_degrees();
        let (left, right) = (level(LEFT_WING, Vec3::X), level(RIGHT_WING, Vec3::NEG_X));
        assert!((left - right).abs() < 1e-3 && (left + 16.0).abs() < 0.5, "{left} {right}");
        assert!((level(LEFT_WING + 1, Vec3::X) + 32.0).abs() < 0.5, "the tip turns again on the base");
        // Its middle is 3 pixels up and 3 back (`translate(0, 1.3125, 0.1875)`).
        assert!((p[0].pivot - Vec3::new(0.0, 3.0, -3.0)).length() < 1e-4, "{}", p[0].pivot);
        assert_eq!(p[HEAD + 1].skin, skins::Skin::one(skins::PHANTOM_EYES));
        m.head_pitch = 0.5;
        let up = pose(&m, 0.0);
        assert!((up[0].rot * Vec3::Z).y > (p[0].rot * Vec3::Z).y + 0.4, "nose up as it climbs");
    }

    #[test]
    fn its_wings_end_in_tatters_and_only_its_eyes_glow() {
        let all = [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South];
        for face in all {
            for c in [P_BODY, P_TAIL_BASE, P_TAIL_TIP, P_LEFT_BASE, P_HEAD] {
                assert_eq!(opaque(skins::PHANTOM, &c[0], face), 1.0, "{face:?}");
            }
            let tip = opaque(skins::PHANTOM, &P_LEFT_TIP[0], face);
            match face {
                Face::Down | Face::Up => assert!((0.4..0.8).contains(&tip), "{face:?} {tip}"),
                Face::South => assert_eq!(tip, 0.0),
                _ => assert_eq!(tip, 1.0, "{face:?}"),
            }
            let eyes = opaque(skins::PHANTOM_EYES, &P_HEAD[0], face);
            assert_eq!(eyes, if face == Face::North { 4.0 / 21.0 } else { 0.0 }, "{face:?}");
            assert_eq!(opaque(skins::PHANTOM_EYES, &P_BODY[0], face), 0.0);
        }
    }
}
