//! v1.14 Track 11: the silverfish on Java 26.4.1's `SilverfishModel`
//! (64 × 32): seven plated segments, head first, and three brushes of hair
//! standing out of them.

use std::f32::consts::PI;

use super::super::rig::{Bone, ROOT, Rig, bone, jtex};
use super::*;

const ZERO: [f32; 3] = [0.0; 3];

/// `BODY_SIZES` and `BODY_TEXS`.
const SIZES: [[f32; 3]; 7] = [
    [3.0, 2.0, 2.0],
    [4.0, 3.0, 2.0],
    [6.0, 4.0, 3.0],
    [3.0, 3.0, 3.0],
    [2.0, 2.0, 3.0],
    [2.0, 1.0, 2.0],
    [1.0, 1.0, 2.0],
];
const TEXS: [[i16; 2]; 7] = [[0, 0], [0, 4], [0, 9], [0, 16], [0, 22], [11, 0], [13, 4]];
/// Where each segment's middle lies (`createBodyLayer`'s running
/// `placement`).
const PLACES: [f32; 7] = [-3.5, -1.5, 1.0, 4.0, 7.0, 9.5, 11.5];

const fn segment(i: usize) -> Cuboid {
    let [w, _, d] = SIZES[i];
    jtex([-w / 2.0, 0.0, -d / 2.0], SIZES[i], TEXS[i])
}
static S_0: &[Cuboid] = &[segment(0)];
static S_1: &[Cuboid] = &[segment(1)];
static S_2: &[Cuboid] = &[segment(2)];
static S_3: &[Cuboid] = &[segment(3)];
static S_4: &[Cuboid] = &[segment(4)];
static S_5: &[Cuboid] = &[segment(5)];
static S_6: &[Cuboid] = &[segment(6)];
const fn at(boxes: &'static [Cuboid], i: usize) -> Bone {
    bone(boxes, ROOT, [0.0, 24.0 - SIZES[i][1], PLACES[i]], ZERO)
}
static HAIR_0: &[Cuboid] = &[jtex([-5.0, 0.0, -1.5], [10.0, 8.0, 3.0], [20, 0])];
static HAIR_1: &[Cuboid] = &[jtex([-3.0, 0.0, -1.5], [6.0, 4.0, 3.0], [20, 11])];
static HAIR_2: &[Cuboid] = &[jtex([-3.0, 0.0, -1.5], [6.0, 5.0, 2.0], [20, 18])];

pub(in crate::entity::model) static BONES: &[Bone] = &[
    at(S_0, 0),
    at(S_1, 1),
    at(S_2, 2),
    at(S_3, 3),
    at(S_4, 4),
    at(S_5, 5),
    at(S_6, 6),
    bone(HAIR_0, ROOT, [0.0, 16.0, PLACES[2]], ZERO),
    bone(HAIR_1, ROOT, [0.0, 20.0, PLACES[4]], ZERO),
    bone(HAIR_2, ROOT, [0.0, 19.0, PLACES[1]], ZERO),
];

/// `SilverfishModel.setupAnim`: segment i turns `cos(age * 0.9 + i * 0.15
/// pi) * pi * 0.05 * (1 + |i - 2|)` and slides `sin(..) * pi * 0.2 * |i -
/// 2|` pixels sideways; the hair goes with the segment it stands on (the
/// widest one's only turns).
pub(in crate::entity::model) fn pose(time: f32) -> Parts {
    let mut r = Rig::new(BONES);
    let age = age_ticks(time);
    for i in 0..7 {
        let (phase, k) = (age * 0.9 + i as f32 * 0.15 * PI, (i as f32 - 2.0).abs());
        r.rot[i][1] = phase.cos() * PI * 0.05 * (1.0 + k);
        r.at[i][0] = phase.sin() * PI * 0.2 * k;
    }
    for (hair, on) in [(7, 2), (8, 4), (9, 1)] {
        r.rot[hair][1] = r.rot[on][1];
        if hair != 7 {
            r.at[hair][0] = r.at[on][0];
        }
    }
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(skins::SILVERFISH));
    p
}

// ---------------------------------------------------------------- art

const PLATE: Rgb = [142, 146, 152];
const PLATE_LIGHT: Rgb = [178, 182, 186];
const PLATE_DARK: Rgb = [98, 102, 110];
const JOINT: Rgb = [70, 72, 82];
const EYE: Rgb = [22, 20, 26];
const BRISTLE: Rgb = [120, 124, 132];

/// Slate plates, lit along the back and dark where one tucks under the
/// next, with beady eyes; the hair a row of separate bristles.
fn texel(at: &At) -> Option<Rgba> {
    if at.bone >= 7 {
        // One plane of each box: bristles standing a texel or two out of the
        // plate the plane cuts through, which is `on` and rests on its foot.
        if !(at.front() || (at.back() && at.bone != 9)) {
            return None;
        }
        let on = SIZES[[2, 4, 1][at.bone - 7]].map(|v| v as i32);
        let up = at.size.y.round() as i32 - 1 - at.row();
        let start = (at.size.x.round() as i32 - on[0]) / 2;
        let (past, above) = (start - at.inset(), up - on[1] + 1);
        let (one, far) = match (past > 0, above > 0) {
            (false, true) => (at.inset() == start + i32::from(on[0] > 4)).then_some((0, above))?,
            (true, false) => (up % 2 == 1).then_some((up, past))?,
            (true, true) => (past == above).then_some((20, above))?,
            _ => return None,
        };
        let long = 1 + (hash(one, i32::from(at.f.x > 0.5), 0x5F2 + at.bone as u32) + 0.6) as i32;
        if far > long {
            return None;
        }
        return Some(speckle(if far == 1 { BRISTLE } else { PLATE_LIGHT }, at, 0.06));
    }
    if at.bone == 0 && at.front() && at.row() == 0 && at.inset() == 0 {
        return Some(shade(EYE, 1.0));
    }
    let (row, depth) = (at.row(), at.depth());
    let c = if at.bottom() {
        JOINT
    } else if at.front() || at.back() {
        if at.row() == 0 { PLATE_LIGHT } else { mix(PLATE, JOINT, 0.35) }
    } else if depth == at.size.z.round() as i32 - 1 {
        PLATE_DARK
    } else if at.top() {
        // A pale ridge along the middle of the back.
        if at.inset() >= (at.size.x as i32 - 1) / 2 { PLATE_LIGHT } else { PLATE }
    } else {
        mix(PLATE, PLATE_DARK, row as f32 / at.size.y)
    };
    Some(speckle(c, at, 0.07))
}

pub(super) fn paint(img: &mut Image) {
    paint_bones(img, BONES, texel);
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_nets, opaque};
    use super::*;
    use crate::entity::model::skins::Face;

    /// `SilverfishModel.createBodyLayer`'s numbers.
    #[test]
    fn the_silverfish_is_java_s_textured_model() {
        let mut java: Vec<_> =
            (0..7).map(|i| ([-SIZES[i][0] / 2.0, 0.0, -SIZES[i][2] / 2.0], SIZES[i], TEXS[i])).collect();
        java.extend([
            ([-5.0, 0.0, -1.5], [10.0, 8.0, 3.0], [20, 0]),
            ([-3.0, 0.0, -1.5], [6.0, 4.0, 3.0], [20, 11]),
            ([-3.0, 0.0, -1.5], [6.0, 5.0, 2.0], [20, 18]),
        ]);
        assert_nets(BONES, &java);
        // The segments touch end to end, head first, on the ground.
        let p = pose(0.0);
        for (i, w) in SIZES.windows(2).enumerate() {
            assert!((PLACES[i + 1] - PLACES[i] - (w[0][2] + w[1][2]) / 2.0).abs() < 1e-6);
        }
        for (part, size) in p.iter().zip(SIZES) {
            assert!((part.pivot.y - size[1]).abs() < 1e-5, "it lies on the ground");
        }
        assert!(p[0].pivot.z > p[6].pivot.z);
    }

    /// The body wriggles more toward its ends; its hair follows it.
    #[test]
    fn it_wriggles_with_its_hair() {
        let p = pose(0.3);
        let q = pose(0.45);
        assert!(p[6].pivot.x != q[6].pivot.x && p[2].pivot.x == 0.0 && q[2].pivot.x == 0.0);
        for (hair, on) in [(7, 2), (8, 4), (9, 1)] {
            assert!((p[hair].rot.dot(p[on].rot)).abs() > 1.0 - 1e-6);
            assert!((p[hair].pivot.x - p[on].pivot.x).abs() < 1e-5);
        }
    }

    /// Plates are solid; the hair shows between gaps, on Java's faces.
    #[test]
    fn plates_are_solid_and_hair_is_not() {
        for face in [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South] {
            for s in [S_0, S_2, S_6] {
                assert_eq!(opaque(skins::SILVERFISH, &s[0], face), 1.0, "{face:?}");
            }
            for (c, drawn) in [
                (HAIR_0, matches!(face, Face::North | Face::South)),
                (HAIR_1, matches!(face, Face::North | Face::South)),
                (HAIR_2, face == Face::North),
            ] {
                let k = opaque(skins::SILVERFISH, &c[0], face);
                if drawn { assert!((0.05..0.5).contains(&k), "{face:?} {k}") } else { assert_eq!(k, 0.0, "{face:?}") }
            }
        }
    }
}
