//! v1.14 Track 11: the guardian and elder guardian on Java 26.4.1's
//! `GuardianModel` (64 × 64): the head that is their whole body, the eye
//! that follows what they watch, three tail joints and twelve spikes. The
//! elder is the same model 2.35 times the size in its own texture.

use std::f32::consts::PI;

use super::super::mob_anim_lerp as lerp;
use super::super::rig::{Bone, ROOT, Rig, bone, jtex};
use super::*;

const ZERO: [f32; 3] = [0.0; 3];

/// The 12 × 12 × 16 core with its four side plates: Java's 16-pixel cube
/// with cut edges.
static G_HEAD: &[Cuboid] = &[
    jtex([-6.0, 10.0, -8.0], [12.0, 12.0, 16.0], [0, 0]),
    jtex([-8.0, 10.0, -6.0], [2.0, 12.0, 12.0], [0, 28]),
    jtex([6.0, 10.0, -6.0], [2.0, 12.0, 12.0], [0, 28]).mirrored(),
    jtex([-6.0, 8.0, -6.0], [12.0, 2.0, 12.0], [16, 40]),
    jtex([-6.0, 22.0, -6.0], [12.0, 2.0, 12.0], [16, 40]),
];
/// The eye, which `aquatic::track_eye` slides toward what it watches.
pub(in crate::entity::model) static EYE: &[Cuboid] = &[jtex([-1.0, 15.0, 0.0], [2.0, 2.0, 1.0], [8, 0])];
static G_TAIL_0: &[Cuboid] = &[jtex([-2.0, 14.0, 7.0], [4.0, 4.0, 8.0], [40, 0])];
static G_TAIL_1: &[Cuboid] = &[jtex([0.0, 14.0, 0.0], [3.0, 3.0, 7.0], [0, 54])];
static G_TAIL_2: &[Cuboid] =
    &[jtex([0.0, 14.0, 0.0], [2.0, 2.0, 6.0], [41, 32]), jtex([1.0, 10.5, 3.0], [1.0, 9.0, 9.0], [25, 19])];
static G_SPIKE: &[Cuboid] = &[jtex([-1.0, -4.5, -1.0], [2.0, 9.0, 2.0], [0, 0])];

/// `GuardianModel`'s `SPIKE_X/Y/Z` and `SPIKE_X/Y/Z_ROT` (turns of pi): one
/// spike on each edge of the body.
const SPIKE_AT: [[f32; 3]; 12] = [
    [0.0, -8.0, 8.0],
    [0.0, -8.0, -8.0],
    [8.0, -8.0, 0.0],
    [-8.0, -8.0, 0.0],
    [-8.0, 0.0, -8.0],
    [8.0, 0.0, -8.0],
    [8.0, 0.0, 8.0],
    [-8.0, 0.0, 8.0],
    [0.0, 8.0, 8.0],
    [0.0, 8.0, -8.0],
    [8.0, 8.0, 0.0],
    [-8.0, 8.0, 0.0],
];
const SPIKE_ROT: [[f32; 3]; 12] = [
    [1.75, 0.0, 0.0],
    [0.25, 0.0, 0.0],
    [0.0, 0.0, 0.25],
    [0.0, 0.0, 1.75],
    [0.5, 0.25, 0.0],
    [0.5, 1.75, 0.0],
    [0.5, 1.25, 0.0],
    [0.5, 0.75, 0.0],
    [1.25, 0.0, 0.0],
    [0.75, 0.0, 0.0],
    [0.0, 0.0, 0.75],
    [0.0, 0.0, 1.25],
];
const HEAD: usize = 0;
const TAIL: usize = 2;
const SPIKE: usize = 5;

const fn spike(i: usize) -> Bone {
    let r = SPIKE_ROT[i];
    bone(
        G_SPIKE,
        HEAD as u8,
        [SPIKE_AT[i][0], 16.0 + SPIKE_AT[i][1], SPIKE_AT[i][2]],
        [r[0] * PI, r[1] * PI, r[2] * PI],
    )
}
/// The head at the model's origin; the eye, tail and spikes its children.
pub(in crate::entity::model) static BONES: &[Bone] = &[
    bone(G_HEAD, ROOT, ZERO, ZERO),
    bone(EYE, 0, [0.0, 0.0, -8.25], ZERO),
    bone(G_TAIL_0, 0, ZERO, ZERO),
    bone(G_TAIL_1, 2, [-1.5, 0.5, 14.0], ZERO),
    bone(G_TAIL_2, 3, [0.5, 0.5, 6.0], ZERO),
    spike(0),
    spike(1),
    spike(2),
    spike(3),
    spike(4),
    spike(5),
    spike(6),
    spike(7),
    spike(8),
    spike(9),
    spike(10),
    spike(11),
];

/// `GuardianModel.setupAnim`: the head (the whole body) turns and pitches
/// with the guardian's look about the model's origin (v1.0 second gap
/// round R6); the tail's three joints swing `sin(tail) * pi` times 0.05,
/// 0.1 and 0.15, each on the last (v1.0 gap Track 7c); the twelve spikes
/// stand out by `1 + cos(ageInTicks * 1.5 + i) / 100` less the withdrawal
/// `(1 - spikes) * 0.55` (`Guardian.aiStep`'s client state: drawn in while
/// it swims, flickering out of water).
pub(in crate::entity::model) fn pose(m: &Mob, age: f32, alpha: f32) -> Parts {
    let a = &m.anim;
    let swim = lerp(alpha, a.o_tail, a.tail).sin() * PI;
    let withdrawal = (1.0 - lerp(alpha, a.o_spikes, a.spikes)) * 0.55;
    let mut r = Rig::new(BONES);
    r.look(HEAD, m);
    for (i, k) in [0.05, 0.1, 0.15].into_iter().enumerate() {
        r.y_rot(TAIL + i, swim * k);
    }
    for (i, at) in SPIKE_AT.iter().enumerate() {
        let out = 1.0 + (age * 1.5 + i as f32).cos() * 0.01 - withdrawal;
        r.at[SPIKE + i] = [at[0] * out, 16.0 + at[1] * out, at[2] * out];
    }
    let mut p = r.parts();
    let elder = m.kind == MobKind::ElderGuardian;
    p.skin_all(skins::Skin::one(if elder { skins::GUARDIAN_ELDER } else { skins::GUARDIAN }));
    p
}

// ---------------------------------------------------------------- art

/// One guardian's colours.
struct Hide {
    plate: Rgb,
    light: Rgb,
    seam: Rgb,
    spike: Rgb,
    spike_dark: Rgb,
    fin: Rgb,
    socket: Rgb,
    lid: Rgb,
    iris: Rgb,
}
const GUARDIAN: Hide = Hide {
    plate: [92, 138, 128],
    light: [126, 170, 154],
    seam: [52, 84, 82],
    spike: [240, 124, 44],
    spike_dark: [178, 70, 30],
    fin: [222, 158, 72],
    socket: [226, 220, 190],
    lid: [70, 104, 98],
    iris: [172, 50, 44],
};
const ELDER: Hide = Hide {
    plate: [186, 182, 160],
    light: [214, 210, 188],
    seam: [126, 118, 108],
    spike: [92, 92, 158],
    spike_dark: [46, 46, 98],
    fin: [154, 136, 106],
    socket: [238, 232, 210],
    lid: [148, 134, 122],
    iris: [150, 44, 92],
};

/// Overlapping round scales over a plate, `u` across and `v` down it.
fn scale(h: &Hide, u: i32, v: i32) -> Rgb {
    let row = v.div_euclid(3);
    let (x, y) = ((u + (row & 1) * 2).rem_euclid(4), v.rem_euclid(3));
    match (x, y) {
        (0, 2) | (3, 2) | (0, 1) => h.seam,
        (1 | 2, 0) => h.light,
        (_, 2) => mix(h.plate, h.seam, 0.35),
        _ => h.plate,
    }
}

fn texel(h: &Hide, at: &At) -> Option<Rgba> {
    let (row, depth, col, inset) = (at.row(), at.depth(), at.col(), at.inset());
    let c = match (at.bone, at.cube) {
        (0, 0) => {
            // What the plates cover stays clear, as Java's does.
            if !(at.front() || at.back()) && (2..14).contains(&depth) {
                return None;
            }
            if at.front() {
                // One great eye: the white in a dark lid.
                let (x, y) = (inset, row.min(11 - row));
                match (x, y) {
                    (4..=5, 3..) | (3, 4..) => h.socket,
                    (2, 5) => h.socket,
                    (3..=5, 2) | (2..=3, 3) | (2, 4) | (1, 4..=5) => h.lid,
                    _ => scale(h, col, row),
                }
            } else if at.back() {
                if (4..=7).contains(&col) && (4..=7).contains(&row) { h.seam } else { scale(h, col, row) }
            } else {
                mix(h.plate, h.seam, 0.5)
            }
        }
        (0, _) => {
            let (u, v, rim) = if at.side() {
                (depth, row, depth.min(11 - depth).min(row.min(11 - row)))
            } else if at.top() || at.bottom() {
                (col, depth, inset.min(depth.min(11 - depth)))
            } else {
                (col, row, 0)
            };
            // The right plate's inner face, which only the core sees.
            if at.side() && at.cube <= 2 && (at.n.x > 0.0) == (at.cube == 1) {
                return None;
            }
            if rim == 0 { h.seam } else { scale(h, u, v) }
        }
        (1, _) => {
            // A pupil with a glint.
            return Some(if row == 0 && col == 0 {
                shade(mix(h.iris, [255; 3], 0.45), 1.0)
            } else {
                shade(h.iris, if row == 1 { 0.55 } else { 0.9 })
            });
        }
        (4, 1) => {
            // The tail fin's rays, on one side of a flat box.
            if !at.side() || at.n.x > 0.0 {
                return None;
            }
            let (z, y) = (depth, (row - 4).abs());
            if y > (z + 3).min(4) || z == 8 && y % 2 == 1 || z == 0 && y > 2 {
                return None;
            }
            if y == 0 || y == z / 2 + 1 { mix(h.fin, h.seam, 0.6) } else { h.fin }
        }
        (2..=4, _) => {
            if depth % 3 == 2 {
                h.seam
            } else if at.top() {
                h.light
            } else {
                h.plate
            }
        }
        _ => unreachable!("spikes paint by their net"),
    };
    Some(speckle(c, at, 0.07))
}

/// A spike, dark at the root and pale at its point (both ends of the
/// box: half of it is inside the body).
fn spike_texel(h: &Hide, at: &At) -> Option<Rgba> {
    use skins::Face;
    let (face, _, y) = net_face(&G_SPIKE[0], at.texel);
    let c = match face {
        Face::Down | Face::Up => mix(h.spike, [255; 3], 0.45),
        _ => match y.min(8 - y) {
            0 => mix(h.spike, [255; 3], 0.25),
            1 | 2 => h.spike,
            _ => h.spike_dark,
        },
    };
    Some(speckle(c, at, 0.06))
}

pub(super) fn paint(t: Tex, img: &mut Image) {
    let h = if t == skins::GUARDIAN_ELDER { &ELDER } else { &GUARDIAN };
    paint_bones(img, BONES, |at| if at.bone >= SPIKE { spike_texel(h, at) } else { texel(h, at) });
}

/// `guardian_beam` (32 × 32), greys the beam's colour tints: on the left a
/// strip that tiles from top to bottom, a bright core with pulses running
/// along it and two strands winding round it; on the right, one over the
/// other, the two flares at its end.
pub(super) fn paint_beam(img: &mut Image) {
    let grey = |k: f32| {
        let k = k.clamp(0.0, 255.0) as u8;
        [k, k, k, 255]
    };
    for y in 0..32 {
        // One turn in the strip: at 80 rows a block, two and a half.
        let phase = y as f32 / 32.0 * 2.0 * PI;
        let pulse = if y % 16 < 5 { 18.0 } else { 0.0 };
        for x in 0..16 {
            let strand = |shift: f32| (x as f32 - 7.5 - (phase + shift).sin() * 6.2).abs();
            let (near, far) = (strand(0.0), strand(PI));
            let core = (x as f32 - 7.5).abs();
            let c = if near < 1.4 {
                Some(252.0 - near * 24.0)
            } else if core < 3.0 {
                Some(230.0 - core * core * 7.0 + pulse)
            } else if far < 1.4 {
                Some(196.0 - far * 24.0)
            } else {
                None
            };
            if let Some(k) = c {
                img.set(x, y, grey(k));
            }
        }
    }
    for flare in 0..2 {
        for y in 0..16 {
            for x in 0..16 {
                let (dx, dy) = (x as f32 - 7.5, y as f32 - 7.5);
                let r = dx.hypot(dy);
                // Eight rays, turned half a ray in the second.
                let ray = (dy.atan2(dx) * 4.0 + flare as f32 * PI).cos();
                if r < 3.2 + 4.3 * ray.max(0.0) {
                    img.set(16 + x, flare * 16 + y, grey(255.0 - r * 15.0));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_nets, opaque};
    use super::*;
    use crate::entity::model::skins::Face;
    use glam::DVec3;

    /// `GuardianModel.createBodyLayer`'s numbers.
    #[test]
    fn the_guardians_are_java_s_textured_model() {
        let mut java = vec![
            ([-6.0, 10.0, -8.0], [12.0, 12.0, 16.0], [0, 0]),
            ([-8.0, 10.0, -6.0], [2.0, 12.0, 12.0], [0, 28]),
            ([6.0, 10.0, -6.0], [2.0, 12.0, 12.0], [0, 28]),
            ([-6.0, 8.0, -6.0], [12.0, 2.0, 12.0], [16, 40]),
            ([-6.0, 22.0, -6.0], [12.0, 2.0, 12.0], [16, 40]),
            ([-1.0, 15.0, 0.0], [2.0, 2.0, 1.0], [8, 0]),
            ([-2.0, 14.0, 7.0], [4.0, 4.0, 8.0], [40, 0]),
            ([0.0, 14.0, 0.0], [3.0, 3.0, 7.0], [0, 54]),
            ([0.0, 14.0, 0.0], [2.0, 2.0, 6.0], [41, 32]),
            ([1.0, 10.5, 3.0], [1.0, 9.0, 9.0], [25, 19]),
        ];
        java.extend([([-1.0, -4.5, -1.0], [2.0, 9.0, 2.0], [0, 0]); 12]);
        assert_nets(BONES, &java);
        assert!(G_HEAD[2].tex.unwrap().mirror && !G_HEAD[1].tex.unwrap().mirror);
        for (kind, skin) in [(MobKind::Guardian, skins::GUARDIAN), (MobKind::ElderGuardian, skins::GUARDIAN_ELDER)] {
            let p = pose(&Mob::new(kind, DVec3::ZERO, 0.0), 0.0, 1.0);
            assert_eq!(p.len(), 17);
            assert!(p.iter().all(|p| p.skin == skins::Skin::one(skin)), "{kind:?}");
        }
    }

    /// The net is clear only where Java's is: under the plates, between
    /// the fin's rays and on its blank side.
    #[test]
    fn the_guardians_are_solid_but_for_their_fins() {
        for t in [skins::GUARDIAN, skins::GUARDIAN_ELDER] {
            for face in [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South] {
                let core = opaque(t, &G_HEAD[0], face);
                let flat = matches!(face, Face::North | Face::South);
                // Java's core keeps a quarter of each covered face; the
                // eye's and a spike's nets lie in this one's corner.
                assert!(if flat { core == 1.0 } else { (0.2..0.4).contains(&core) }, "{face:?} {core}");
                for c in [&G_HEAD[3], &EYE[0], &G_TAIL_0[0], &G_TAIL_1[0], &G_TAIL_2[0], &G_SPIKE[0]] {
                    assert_eq!(opaque(t, c, face), 1.0, "{face:?}");
                }
                let fin = opaque(t, &G_TAIL_2[1], face);
                if face == Face::West { assert!((0.6..0.95).contains(&fin), "{fin}") } else { assert_eq!(fin, 0.0) }
            }
            assert_eq!(opaque(t, &G_HEAD[1], Face::West), 1.0);
            assert_eq!(opaque(t, &G_HEAD[1], Face::East), 0.0);
        }
    }
}
