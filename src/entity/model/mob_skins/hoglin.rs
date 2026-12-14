//! v1.12 Track 3: the hoglin and zoglin on Java 26.4's `HoglinModel`
//! (128 × 64), with the mane a flat plane of bristles along the back, and
//! their young on `BabyHoglinModel` (64 × 64). `HoglinModel.setupAnim`:
//! the ears flop with the walk, the head looks round and butts up over
//! the 10-tick attack (a baby's head also dropping 2.5 pixels, Java's
//! `head.y += 2.5`), and the legs swing `cos(pos) * 1.2 * speed`.

use std::f32::consts::PI;

use super::super::rig::{Bone, ROOT, Rig, bone, jtex, jtexg};
use super::*;
use skins::Face;

const ZERO: [f32; 3] = [0.0; 3];
const EAR: f32 = PI * 2.0 / 9.0;

// The adult's bones.
const BODY: usize = 0;
const MANE: usize = 1;
const HEAD: usize = 2;
const RIGHT_EAR: usize = 3;
const LEFT_EAR: usize = 4;
const RIGHT_HORN: usize = 5;
const LEFT_HORN: usize = 6;
const RIGHT_FRONT_LEG: usize = 7;
const LEFT_FRONT_LEG: usize = 8;
const RIGHT_HIND_LEG: usize = 9;
const LEFT_HIND_LEG: usize = 10;

static H_BODY: &[Cuboid] = &[jtex([-8.0, -7.0, -13.0], [16.0, 14.0, 26.0], [1, 1])];
static H_MANE: &[Cuboid] = &[jtexg([0.0, 0.0, -9.0], [0.0, 10.0, 19.0], 0.001, [90, 33])];
static H_HEAD: &[Cuboid] = &[jtex([-7.0, -3.0, -19.0], [14.0, 6.0, 19.0], [61, 1])];
static H_RIGHT_EAR: &[Cuboid] = &[jtex([-6.0, -1.0, -2.0], [6.0, 1.0, 4.0], [1, 1])];
static H_LEFT_EAR: &[Cuboid] = &[jtex([0.0, -1.0, -2.0], [6.0, 1.0, 4.0], [1, 6])];
static H_RIGHT_HORN: &[Cuboid] = &[jtex([-1.0, -11.0, -1.0], [2.0, 11.0, 2.0], [10, 13])];
static H_LEFT_HORN: &[Cuboid] = &[jtex([-1.0, -11.0, -1.0], [2.0, 11.0, 2.0], [1, 13])];
static H_RIGHT_FRONT_LEG: &[Cuboid] = &[jtex([-3.0, 0.0, -3.0], [6.0, 14.0, 6.0], [66, 42])];
static H_LEFT_FRONT_LEG: &[Cuboid] = &[jtex([-3.0, 0.0, -3.0], [6.0, 14.0, 6.0], [41, 42])];
static H_RIGHT_HIND_LEG: &[Cuboid] = &[jtex([-2.5, 0.0, -2.5], [5.0, 11.0, 5.0], [21, 45])];
static H_LEFT_HIND_LEG: &[Cuboid] = &[jtex([-2.5, 0.0, -2.5], [5.0, 11.0, 5.0], [0, 45])];

pub(in crate::entity::model) static HOGLIN_BONES: &[Bone] = &[
    bone(H_BODY, ROOT, [0.0, 7.0, 0.0], ZERO),
    bone(H_MANE, BODY as u8, [0.0, -14.0, -7.0], ZERO),
    bone(H_HEAD, ROOT, [0.0, 2.0, -12.0], [0.872_664_63, 0.0, 0.0]),
    bone(H_RIGHT_EAR, HEAD as u8, [-6.0, -2.0, -3.0], [0.0, 0.0, -EAR]),
    bone(H_LEFT_EAR, HEAD as u8, [6.0, -2.0, -3.0], [0.0, 0.0, EAR]),
    bone(H_RIGHT_HORN, HEAD as u8, [-7.0, 2.0, -12.0], ZERO),
    bone(H_LEFT_HORN, HEAD as u8, [7.0, 2.0, -12.0], ZERO),
    bone(H_RIGHT_FRONT_LEG, ROOT, [-4.0, 10.0, -8.5], ZERO),
    bone(H_LEFT_FRONT_LEG, ROOT, [4.0, 10.0, -8.5], ZERO),
    bone(H_RIGHT_HIND_LEG, ROOT, [-5.0, 13.0, 10.0], ZERO),
    bone(H_LEFT_HIND_LEG, ROOT, [5.0, 13.0, 10.0], ZERO),
];

// The baby's bones.
const B_BODY: usize = 0;
const B_HEAD: usize = 1;
const B_RIGHT_EAR: usize = 2;
const B_LEFT_EAR: usize = 3;
const B_RIGHT_HIND_LEG: usize = 4;

/// The body, then the mane.
static B_BODY_BOXES: &[Cuboid] = &[
    jtexg([-4.0, -14.0, -7.0], [8.0, 8.0, 14.0], 0.02, [0, 16]),
    jtexg([0.0, -18.0, -8.0], [0.0, 6.0, 11.0], 0.02, [24, 39]),
];
/// The head, then the right and left tusks.
static B_HEAD_BOXES: &[Cuboid] = &[
    jtex([-5.0, -2.2605, -10.547], [10.0, 4.0, 12.0], [0, 0]),
    jtex([-7.0, -4.0981, -8.4879], [2.0, 5.0, 2.0], [44, 29]),
    jtex([5.0, -4.0981, -8.4879], [2.0, 5.0, 2.0], [52, 29]),
];
static B_RIGHT_EAR_BOX: &[Cuboid] = &[jtex([-5.1, -0.5, -2.0], [6.0, 1.0, 4.0], [32, 5])];
static B_LEFT_EAR_BOX: &[Cuboid] = &[jtex([-0.9, -0.5, -2.0], [6.0, 1.0, 4.0], [32, 0]).mirrored()];
const fn baby_leg(uv: [i16; 2]) -> Cuboid {
    jtex([-1.5, 0.0, -1.5], [3.0, 6.0, 3.0], uv)
}
static B_RIGHT_HIND: &[Cuboid] = &[baby_leg([0, 47])];
static B_LEFT_HIND: &[Cuboid] = &[baby_leg([12, 47])];
static B_RIGHT_FRONT: &[Cuboid] = &[baby_leg([0, 38])];
static B_LEFT_FRONT: &[Cuboid] = &[baby_leg([12, 38])];

pub(in crate::entity::model) static BABY_HOGLIN_BONES: &[Bone] = &[
    bone(B_BODY_BOXES, ROOT, [0.0, 24.0, 0.0], ZERO),
    bone(B_HEAD_BOXES, ROOT, [0.0, 13.0, -7.0], [0.8727, 0.0, 0.0]),
    bone(B_RIGHT_EAR_BOX, B_HEAD as u8, [-5.0, -1.0, -1.5], [0.0, 0.0, -0.8727]),
    bone(B_LEFT_EAR_BOX, B_HEAD as u8, [5.0, -1.0, -1.5], [0.0, 0.0, 0.8727]),
    bone(B_RIGHT_HIND, ROOT, [-2.5, 18.0, 4.5], ZERO),
    bone(B_LEFT_HIND, ROOT, [2.5, 18.0, 4.5], ZERO),
    bone(B_RIGHT_FRONT, ROOT, [-2.5, 18.0, -4.5], ZERO),
    bone(B_LEFT_FRONT, ROOT, [2.5, 18.0, -4.5], ZERO),
];

/// The hoglin or zoglin (`baby`: its baby model), posed.
pub(in crate::entity::model) fn hoglin(m: &Mob, baby: bool) -> Parts {
    let zoglin = m.kind == MobKind::Zoglin;
    let (bones, head, [right_ear, left_ear], [rf, lf, rh, lh]) = if baby {
        (BABY_HOGLIN_BONES, B_HEAD, [B_RIGHT_EAR, B_LEFT_EAR], [6, 7, 4, 5])
    } else {
        (HOGLIN_BONES, HEAD, [RIGHT_EAR, LEFT_EAR], [RIGHT_FRONT_LEG, LEFT_FRONT_LEG, RIGHT_HIND_LEG, LEFT_HIND_LEG])
    };
    let mut r = Rig::new(bones);
    let (pos, speed) = (m.limb_phase, m.limb_amp);
    r.z_rot(right_ear, -EAR - speed * pos.sin());
    r.z_rot(left_ear, EAR + speed * pos.sin());
    r.y_rot(head, m.head_yaw);
    // `attackAnimationRemainingTicks` counts the 10-tick attack down.
    let ticks = (m.attack_anim / motion::TICK).round();
    let butt = 1.0 - (10.0 - 2.0 * ticks).abs() / 10.0;
    r.x_rot(head, 0.872_664_63 + (-PI / 9.0 - 0.872_664_63) * butt);
    if baby {
        r.at[head][1] += butt * 2.5;
    }
    let front = pos.cos() * 1.2 * speed;
    let other = (pos + PI).cos() * 1.2 * speed;
    r.x_rot(rf, front);
    r.x_rot(lf, other);
    r.x_rot(rh, other);
    r.x_rot(lh, front);
    if zoglin && !baby {
        // The zoglin's mane is clear.
        r.shown[MANE] = false;
    }
    let mut p = r.parts();
    let t = match (zoglin, baby) {
        (false, false) => skins::HOGLIN,
        (true, false) => skins::ZOGLIN,
        (false, true) => skins::HOGLIN_BABY,
        (true, true) => skins::ZOGLIN_BABY,
    };
    p.skin_all(skins::Skin::one(t));
    p
}

// ---------------------------------------------------------------- art

struct Hide {
    fur: Rgb,
    dark: Rgb,
    belly: Rgb,
    snout: Rgb,
    eye: Rgb,
    mane: Option<Rgb>,
    rot: Option<Rgb>,
}

const HOGLIN: Hide = Hide {
    fur: [188, 120, 94],
    dark: [148, 88, 66],
    belly: [208, 152, 128],
    snout: [216, 152, 134],
    eye: [36, 24, 22],
    mane: Some([92, 56, 36]),
    rot: None,
};
const ZOGLIN: Hide = Hide {
    fur: [222, 178, 168],
    dark: [192, 140, 134],
    belly: [234, 200, 190],
    snout: [198, 112, 116],
    eye: [214, 40, 44],
    mane: None,
    rot: Some([152, 72, 78]),
};
const TUSK: Rgb = [240, 230, 204];
const HOOF: Rgb = [66, 48, 40];
const NOSTRIL: Rgb = [110, 56, 52];

/// How many texels are clear at the top of each column of the adult's mane
/// (front to back), and the baby's: a ragged crest, 133 of 190 and 40 of
/// 66 texels painted on each face.
const MANE_GAPS: [i32; 19] = [3, 1, 4, 2, 5, 3, 1, 4, 2, 5, 3, 1, 4, 2, 5, 3, 1, 4, 4];
const BABY_MANE_GAPS: [i32; 11] = [2, 3, 2, 3, 2, 3, 2, 3, 2, 2, 2];

/// The zoglin's right hind leg is rotted part way up, more on its inner
/// side: of each face's texels counted up from the bottom row, how many
/// are left (outer, front, inner, back), and whether its top is.
const ZOGLIN_LEG: ([i32; 4], bool) = ([48, 31, 16, 19], false);
const ZOGLIN_BABY_LEG: ([i32; 4], bool) = ([15, 12, 9, 9], true);

/// Whether a rotted leg's texel is left.
fn rotted_leg(at: &At, (left, top): ([i32; 4], bool)) -> bool {
    if at.top() {
        return top;
    }
    if at.bottom() {
        return true;
    }
    let n = if at.n.x < -0.5 {
        left[0]
    } else if at.front() {
        left[1]
    } else if at.n.x > 0.5 {
        left[2]
    } else {
        left[3]
    };
    from_bottom(at) < n
}

/// A texel of the head's net (the head is turned at rest, so its faces come
/// from the net): the snout's front with its nostrils, eyes on the sides
/// near the front, a pale jaw.
fn head_texel(hide: &Hide, c: &Cuboid, at: &At, baby: bool) -> Rgb {
    let (face, col, row) = net_face(c, at.texel);
    let [w, _, d] = c.tex.unwrap().size.map(|v| v as i32);
    match face {
        Face::North => {
            let nostril = if baby {
                row == 1 && (col == 3 || col == w - 4)
            } else {
                (2..=3).contains(&row) && (col == 4 || col == 5 || col == w - 5 || col == w - 6)
            };
            if nostril {
                NOSTRIL
            } else if row == if baby { 3 } else { 5 } {
                mix(hide.snout, NOSTRIL, 0.3)
            } else {
                hide.snout
            }
        }
        Face::West | Face::East => {
            let from_front = if face == Face::West { d - 1 - col } else { col };
            let eye = if baby {
                row == 1 && (3..=4).contains(&from_front)
            } else {
                row == 1 && (5..=6).contains(&from_front)
            };
            if eye {
                hide.eye
            } else if from_front < 2 {
                hide.snout
            } else {
                hide.fur
            }
        }
        Face::Up => hide.belly,
        _ => {
            // The crown, darker down its middle.
            if (w / 2 - 2..w / 2 + 2).contains(&col) { hide.dark } else { hide.fur }
        }
    }
}

fn hoglin_texel(t: Tex, at: &At) -> Option<Rgba> {
    let baby = matches!(t, skins::HOGLIN_BABY | skins::ZOGLIN_BABY);
    let zoglin = matches!(t, skins::ZOGLIN | skins::ZOGLIN_BABY);
    let hide = if zoglin { &ZOGLIN } else { &HOGLIN };
    let bones = if baby { BABY_HOGLIN_BONES } else { HOGLIN_BONES };
    let c = &bones[at.bone].boxes[at.cube];
    // Rot shows through a zoglin's hide in patches.
    let rotten = hide.rot.filter(|_| hash(at.texel[0] / 3, at.texel[1] / 2, 0x206) > 0.8);
    let fur = |at: &At| {
        let k = hash(at.texel[0], at.texel[1] / 3 + at.texel[0] * 5, 0xB0A);
        rotten.unwrap_or(if k > 0.85 { hide.dark } else { hide.fur })
    };
    let colour = match (baby, at.bone, at.cube) {
        (false, MANE, _) | (true, B_BODY, 1) => {
            let mane = hide.mane?;
            let gap = if baby { BABY_MANE_GAPS[at.depth() as usize] } else { MANE_GAPS[at.depth() as usize] };
            if at.row() < gap {
                return None;
            }
            mix(mane, [40, 24, 16], hash(at.depth(), at.row(), 0x3A1) * 0.4)
        }
        (false, BODY, _) | (true, B_BODY, _) => {
            if at.bottom() {
                hide.belly
            } else if at.top() && (at.inset() >= at.size.x as i32 / 2 - 2) {
                // A darker stripe down the spine.
                rotten.unwrap_or(hide.dark)
            } else {
                fur(at)
            }
        }
        (false, HEAD, _) | (true, B_HEAD, 0) => head_texel(hide, c, at, baby),
        (false, RIGHT_HORN | LEFT_HORN, _) | (true, B_HEAD, _) => {
            // The tusks curve up from the jaw, paler at their tips.
            let (_, _, row) = net_face(c, at.texel);
            mix(TUSK, [176, 150, 120], row as f32 / c.tex.unwrap().size[1] * 0.6)
        }
        (false, RIGHT_EAR | LEFT_EAR, _) | (true, B_RIGHT_EAR | B_LEFT_EAR, _) => {
            let (face, _, _) = net_face(c, at.texel);
            if face == Face::Up { mix(hide.snout, hide.fur, 0.4) } else { hide.fur }
        }
        _ => {
            // The legs.
            let (rotted, leg) = if baby { (ZOGLIN_BABY_LEG, B_RIGHT_HIND_LEG) } else { (ZOGLIN_LEG, RIGHT_HIND_LEG) };
            if zoglin && at.bone == leg && !rotted_leg(at, rotted) {
                return None;
            }
            let hoof = if baby { 1 } else { 2 };
            if at.bottom() || at.row() >= at.size.y as i32 - hoof { HOOF } else { fur(at) }
        }
    };
    Some(speckle(colour, at, 0.07))
}

/// Paints a hoglin's or zoglin's texture.
pub(super) fn paint(t: Tex, img: &mut Image) {
    let bones = if matches!(t, skins::HOGLIN_BABY | skins::ZOGLIN_BABY) { BABY_HOGLIN_BONES } else { HOGLIN_BONES };
    paint_bones(img, bones, |at| hoglin_texel(t, at));
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_nets, opaque};
    use super::*;
    use glam::DVec3;

    /// The hoglin and its baby are Java's models box by box with their
    /// nets.
    #[test]
    fn hoglins_are_java_s_textured_models() {
        assert_nets(
            HOGLIN_BONES,
            &[
                ([-8.0, -7.0, -13.0], [16.0, 14.0, 26.0], [1, 1]),
                ([0.0, 0.0, -9.0], [0.0, 10.0, 19.0], [90, 33]),
                ([-7.0, -3.0, -19.0], [14.0, 6.0, 19.0], [61, 1]),
                ([-6.0, -1.0, -2.0], [6.0, 1.0, 4.0], [1, 1]),
                ([0.0, -1.0, -2.0], [6.0, 1.0, 4.0], [1, 6]),
                ([-1.0, -11.0, -1.0], [2.0, 11.0, 2.0], [10, 13]),
                ([-1.0, -11.0, -1.0], [2.0, 11.0, 2.0], [1, 13]),
                ([-3.0, 0.0, -3.0], [6.0, 14.0, 6.0], [66, 42]),
                ([-3.0, 0.0, -3.0], [6.0, 14.0, 6.0], [41, 42]),
                ([-2.5, 0.0, -2.5], [5.0, 11.0, 5.0], [21, 45]),
                ([-2.5, 0.0, -2.5], [5.0, 11.0, 5.0], [0, 45]),
            ],
        );
        let leg = [3.0, 6.0, 3.0];
        assert_nets(
            BABY_HOGLIN_BONES,
            &[
                ([-4.0, -14.0, -7.0], [8.0, 8.0, 14.0], [0, 16]),
                ([0.0, -18.0, -8.0], [0.0, 6.0, 11.0], [24, 39]),
                ([-5.0, -2.2605, -10.547], [10.0, 4.0, 12.0], [0, 0]),
                ([-7.0, -4.0981, -8.4879], [2.0, 5.0, 2.0], [44, 29]),
                ([5.0, -4.0981, -8.4879], [2.0, 5.0, 2.0], [52, 29]),
                ([-5.1, -0.5, -2.0], [6.0, 1.0, 4.0], [32, 5]),
                ([-0.9, -0.5, -2.0], [6.0, 1.0, 4.0], [32, 0]),
                ([-1.5, 0.0, -1.5], leg, [0, 47]),
                ([-1.5, 0.0, -1.5], leg, [12, 47]),
                ([-1.5, 0.0, -1.5], leg, [0, 38]),
                ([-1.5, 0.0, -1.5], leg, [12, 38]),
            ],
        );
        assert!(B_LEFT_EAR_BOX[0].tex.unwrap().mirror);
    }

    /// The head hangs 50 degrees down and butts up to 20 above level over
    /// the attack (a baby's dropping 2.5 pixels as it does); each kind
    /// wears its texture; the legs stand on the ground.
    #[test]
    fn hoglins_butt_and_wear_their_textures() {
        let mut m = Mob::new(MobKind::Hoglin, DVec3::ZERO, 0.0);
        let rest = hoglin(&m, false);
        let snout = |p: &Parts, i: usize| p[i].rot * Vec3::Z;
        assert!(snout(&rest, HEAD).y < -0.7, "{}", snout(&rest, HEAD));
        m.attack_anim = 5.0 * motion::TICK;
        let butting = hoglin(&m, false);
        assert!(snout(&butting, HEAD).y > 0.3, "{}", snout(&butting, HEAD));
        assert_eq!(rest[0].skin, skins::Skin::one(skins::HOGLIN));
        let baby_rest = hoglin(&Mob::new(MobKind::Hoglin, DVec3::ZERO, 0.0), true);
        let baby_butting = hoglin(&m, true);
        assert!((baby_butting[B_HEAD].pivot.y - baby_rest[B_HEAD].pivot.y + 2.5).abs() < 1e-4);
        assert_eq!(baby_rest[0].skin, skins::Skin::one(skins::HOGLIN_BABY));
        let zoglin = hoglin(&Mob::new(MobKind::Zoglin, DVec3::ZERO, 0.0), false);
        assert_eq!(zoglin.len(), 10, "no mane");
        assert_eq!(zoglin[0].skin, skins::Skin::one(skins::ZOGLIN));
        assert_eq!(
            hoglin(&Mob::new(MobKind::Zoglin, DVec3::ZERO, 0.0), true)[0].skin,
            skins::Skin::one(skins::ZOGLIN_BABY)
        );
        // The hooves reach the ground: the legs' pivots plus their lengths.
        assert!((rest[RIGHT_FRONT_LEG].pivot.y - 14.0).abs() < 1e-4);
        assert!((rest[RIGHT_HIND_LEG].pivot.y - 11.0).abs() < 1e-4);
    }

    /// The textures are clear where Java's are: the hoglins' manes ragged,
    /// the zoglins' gone and their right hind legs rotted part way.
    #[test]
    fn hoglin_textures_are_clear_where_java_s_are() {
        let all = [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South];
        for face in all {
            for c in [H_BODY, H_HEAD, H_RIGHT_EAR, H_LEFT_HORN, H_RIGHT_HIND_LEG, H_LEFT_FRONT_LEG] {
                assert_eq!(opaque(skins::HOGLIN, &c[0], face), 1.0, "{face:?}");
            }
            assert_eq!(opaque(skins::ZOGLIN, &H_MANE[0], face), 0.0);
            assert_eq!(opaque(skins::ZOGLIN_BABY, &B_BODY_BOXES[1], face), 0.0);
            for c in [B_HEAD_BOXES, B_RIGHT_EAR_BOX, B_LEFT_FRONT] {
                for cube in c {
                    assert_eq!(opaque(skins::HOGLIN_BABY, cube, face), 1.0, "{face:?}");
                }
            }
        }
        for face in [Face::West, Face::East] {
            assert_eq!(opaque(skins::HOGLIN, &H_MANE[0], face), 133.0 / 190.0);
            assert_eq!(opaque(skins::HOGLIN_BABY, &B_BODY_BOXES[1], face), 40.0 / 66.0);
        }
        for (face, want) in [
            (Face::Down, 0.0),
            (Face::Up, 1.0),
            (Face::West, 48.0 / 55.0),
            (Face::North, 31.0 / 55.0),
            (Face::East, 16.0 / 55.0),
            (Face::South, 19.0 / 55.0),
        ] {
            assert_eq!(opaque(skins::ZOGLIN, &H_RIGHT_HIND_LEG[0], face), want, "{face:?}");
        }
        for (face, want) in [(Face::West, 15.0), (Face::North, 12.0), (Face::East, 9.0), (Face::South, 9.0)] {
            assert_eq!(opaque(skins::ZOGLIN_BABY, &B_RIGHT_HIND[0], face), want / 18.0, "{face:?}");
        }
    }
}
