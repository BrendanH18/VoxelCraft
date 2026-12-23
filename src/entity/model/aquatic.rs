//! The guardians: a compact, animated original model authored in sixteenths
//! of a block. (v1.14 Track 13: the other water mobs are textured, in
//! `water_mobs`.)
use super::*;
/// v1.0 second gap round R6: `GuardianModel`'s head (the whole body): the
/// 12 × 12 × 16 core with its four side plates (Java's 16-pixel cube with
/// cut edges), on which this game's eye socket, lid and seams are drawn.
const GUARD_BODY: Rgb = [105, 138, 129];
const GUARD_HEAD: &[Cuboid] = &[
    rig::jbox([-6.0, 10.0, -8.0], [12.0, 12.0, 16.0], GUARD_BODY, 35),
    rig::jbox([-8.0, 10.0, -6.0], [2.0, 12.0, 12.0], GUARD_BODY, 35),
    rig::jbox([6.0, 10.0, -6.0], [2.0, 12.0, 12.0], GUARD_BODY, 35),
    rig::jbox([-6.0, 8.0, -6.0], [12.0, 2.0, 12.0], GUARD_BODY, 35),
    rig::jbox([-6.0, 22.0, -6.0], [12.0, 2.0, 12.0], GUARD_BODY, 35),
    // v0.18 Track 6: the cream eye socket, a lid over it and plate seams
    // round the body, on Java's front (z -8) and sides.
    rig::face([-4.0, 4.0], [13.0, 19.0], -8.0, 0.2, [214, 212, 177]),
    rig::face([-4.0, 4.0], [12.4, 13.0], -8.0, 0.25, [214, 150, 80]),
    rig::jbox([-6.05, 11.5, -8.05], [12.1, 0.5, 16.1], [70, 96, 90], 0),
    rig::jbox([-6.05, 19.5, -8.05], [12.1, 0.5, 16.1], [70, 96, 90], 0),
];
/// v1.0 gap Track 7c: the iris and pupil on their own part, which
/// [`track_eye`] slides toward what the guardian watches. v1.0 second gap
/// round R6: Java's 2 × 2 × 1 eye (`eye`, at z -8.25 in the head).
pub(super) static GUARD_EYE: &[Cuboid] = &[
    rig::jbox([-1.0, 15.0, 0.0], [2.0, 2.0, 1.0], [164, 60, 48], 0),
    rig::face([-0.5, 0.5], [15.4, 16.6], 0.0, 0.05, [26, 27, 24]),
];
/// v1.0 gap Track 7c: `GuardianModel`'s three tail joints (4, 3 and 2
/// pixels thick; 8, 7 and 6 long, the last with its fin). v1.0 second gap
/// round R6: on Java's own body, from Java's pivots (`tail0` at the back
/// of the body, z 7).
const GUARD_TAIL_COLOUR: Rgb = [95, 126, 113];
const GUARD_TAIL_0: &[Cuboid] = &[rig::jbox([-2.0, 14.0, 7.0], [4.0, 4.0, 8.0], GUARD_TAIL_COLOUR, 25)];
const GUARD_TAIL_1: &[Cuboid] = &[rig::jbox([0.0, 14.0, 0.0], [3.0, 3.0, 7.0], GUARD_TAIL_COLOUR, 25)];
const GUARD_TAIL_2: &[Cuboid] = &[
    rig::jbox([0.0, 14.0, 0.0], [2.0, 2.0, 6.0], GUARD_TAIL_COLOUR, 25),
    rig::jbox([1.0, 10.5, 3.0], [1.0, 9.0, 9.0], [215, 161, 64], 16),
];
/// v1.0 gap Track 7c: `GuardianModel`'s twelve spikes, one on each edge of
/// the body, at Java's `SPIKE_X/Y/Z` and `SPIKE_X/Y/Z_ROT` (turns of pi).
const GUARD_SPIKE: &[Cuboid] = &[rig::jbox([-1.0, -4.5, -1.0], [2.0, 9.0, 2.0], [236, 190, 86], 8)];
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
/// v1.0 second gap round R6: `GuardianModel`'s part tree: the head (the
/// body) at the model's origin, the eye, the three tail joints and the
/// twelve spikes its children.
const GUARD_HEAD_BONE: usize = 0;
const GUARD_TAIL_BONE: usize = 2;
const GUARD_SPIKE_BONE: usize = 5;
static GUARDIAN_BONES: &[rig::Bone] = &{
    const fn spike(i: usize) -> rig::Bone {
        let r = SPIKE_ROT[i];
        let pi = std::f32::consts::PI;
        rig::bone(
            GUARD_SPIKE,
            0,
            [SPIKE_AT[i][0], 16.0 + SPIKE_AT[i][1], SPIKE_AT[i][2]],
            [r[0] * pi, r[1] * pi, r[2] * pi],
        )
    }
    [
        rig::bone(GUARD_HEAD, rig::ROOT, [0.0; 3], [0.0; 3]),
        rig::bone(GUARD_EYE, 0, [0.0, 0.0, -8.25], [0.0; 3]),
        rig::bone(GUARD_TAIL_0, 0, [0.0; 3], [0.0; 3]),
        rig::bone(GUARD_TAIL_1, 2, [-1.5, 0.5, 14.0], [0.0; 3]),
        rig::bone(GUARD_TAIL_2, 3, [0.5, 0.5, 6.0], [0.0; 3]),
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
    ]
};
pub(super) fn pose(m: &Mob, time: f32, alpha: f32) -> Parts {
    use crate::entity::mob_anim::lerp;
    let age = age_ticks(time);
    match m.kind {
        MobKind::Guardian | MobKind::ElderGuardian => {
            // `GuardianModel`: the head (the whole body) turns and pitches
            // with the guardian's look about the model's origin (v1.0
            // second gap round R6); the tail's three joints swing `sin(tail)
            // * pi` times 0.05, 0.1 and 0.15, each on the last (v1.0 gap
            // Track 7c); the twelve spikes stand out by `1 + cos(ageInTicks
            // * 1.5 + i) / 100` less the withdrawal `(1 - spikes) * 0.55`
            // (`Guardian.aiStep`'s client state: drawn in while it swims,
            // flickering out of water). The eye is placed by `track_eye`.
            let a = &m.anim;
            let swim = lerp(alpha, a.o_tail, a.tail).sin() * PI;
            let withdrawal = (1.0 - lerp(alpha, a.o_spikes, a.spikes)) * 0.55;
            let mut r = rig::Rig::new(GUARDIAN_BONES);
            // `head.yRot` and `head.xRot` (Java's pitch is positive down).
            r.rot[GUARD_HEAD_BONE] = [-m.head_pitch, m.head_yaw, 0.0];
            for (i, k) in [0.05, 0.1, 0.15].into_iter().enumerate() {
                r.y_rot(GUARD_TAIL_BONE + i, swim * k);
            }
            for (i, at) in SPIKE_AT.iter().enumerate() {
                let out = 1.0 + (age * 1.5 + i as f32).cos() * 0.01 - withdrawal;
                r.at[GUARD_SPIKE_BONE + i] = [at[0] * out, 16.0 + at[1] * out, at[2] * out];
            }
            r.parts()
        }
        _ => Parts::new(),
    }
}
/// v1.0 gap Track 7c: `GuardianModel`'s eye on what the guardian watches
/// (`GuardianRenderer.getEntityToLookAt`: its attack target, else the
/// viewer): up to two pixels toward the side it is on (the square root
/// of the sine of its bearing from the guardian's heading, twice) and a
/// pixel down when it is below the eye.
pub(super) fn track_eye(m: &Mob, camera: DVec3, parts: &mut Parts) {
    if !matches!(m.kind, MobKind::Guardian | MobKind::ElderGuardian) {
        return;
    }
    let Some(eye) = parts.iter().position(|p| std::ptr::eq(p.boxes, GUARD_EYE)) else { return };
    let from = m.pos + DVec3::Y * m.shape().height * 0.5;
    let target = m.aquatic.as_ref().and_then(|a| a.beam).unwrap_or(camera);
    let down = if target.y - from.y > 0.0 { 0.0 } else { 1.0 };
    // `viewVector` flattened, and the bearing turned a quarter round.
    let view = DVec3::new(f64::from(m.yaw.cos()), 0.0, f64::from(m.yaw.sin())) * f64::from(m.head_pitch.cos());
    let d = (from - target).with_y(0.0).normalize_or_zero();
    let dot = (view.x * d.z - view.z * d.x) as f32;
    let side = dot.abs().sqrt() * 2.0 * dot.signum();
    // `eye.x` and `eye.y` in the head's frame (Java's y runs down).
    let p = &mut parts.data[eye];
    p.pivot += p.rot * Vec3::new(side, -down, 0.0);
}

pub(super) fn beam_segment(m: &Mob) -> Option<(DVec3, DVec3)> {
    let a = m.aquatic.as_ref()?;
    let end = a.beam.filter(|_| a.charge > 0.0)?;
    Some((m.pos + DVec3::Y * m.shape().height * 0.5, end))
}

pub(super) fn beam(m: &Mob, camera: DVec3, out: &mut EntityMesh) {
    let Some((start, end)) = beam_segment(m) else { return };
    let delta = (end - start).as_vec3();
    let length = delta.length();
    if length < 0.01 {
        return;
    }
    let rot = Quat::from_rotation_arc(Vec3::Z, delta / length);
    let origin = (start - camera).as_vec3();
    let c = cube([-0.025, -0.025, 0.0], [0.025, 0.025, length], [220, 110, 65], 0);
    push_cuboid(out, &c, &|p| origin + rot * p, rot, ([255, 0, 0, 255], 255), ([255.0; 3], 0.0), 0.0);
}
