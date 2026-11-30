//! v1.0 second gap round R6: the adult armadillo and sniffer on Java 26.3's
//! own part trees (`AdultArmadilloModel`, `SnifferModel`), so their keyframe
//! walks and states move each part as Java's do rather than swinging this
//! game's legs on a phase. Each is a [`Rig`]: Java's pivots, rotations and
//! box proportions, with this game's own colours, patterns and details
//! (eyes, bands, moss and flowers) in the palettes the adults had. No
//! Mojang geometry file, texture or UV is used.

use super::keyframes::{Anim, Pos, Rot, Scale, c, ch, l};
use super::rig::{Bone, ROOT, Rig, bone, face, jbox, jboxg};
use super::*;

const EYE: Rgb = [28, 26, 24];
const GLINT: Rgb = [228, 226, 218];

// ---------------------------------------------------------------- armadillo

pub(super) mod armadillo {
    use super::*;

    pub const BODY: usize = 0;
    pub const TAIL: usize = 1;
    pub const HEAD: usize = 2;
    pub const RIGHT_EAR: usize = 4;
    pub const LEFT_EAR: usize = 6;
    pub const RIGHT_HIND_LEG: usize = 8;
    pub const LEFT_HIND_LEG: usize = 9;
    pub const RIGHT_FRONT_LEG: usize = 10;
    pub const LEFT_FRONT_LEG: usize = 11;
    pub const CUBE: usize = 12;

    include!("keyframe_defs/armadillo.rs");

    const SHELL: Rgb = [181, 132, 117];
    const UNDER: Rgb = [195, 145, 126];
    const BAND: Rgb = [136, 94, 84];
    const SKIN: Rgb = [190, 140, 119];
    const LEG: &[Cuboid] = &[
        jbox([-1.0, 0.0, -1.0], [2.0, 3.0, 2.0], [152, 102, 89], 16),
        face([-1.0, 1.0], [2.4, 3.0], -1.0, 0.05, [210, 186, 153]),
    ];
    static BONES: &[Bone] = &[
        // `body`: the shell (a 0.3 deformation over the body's own box),
        // with this game's bands round it.
        bone(
            &[
                jbox([-4.0, -7.0, -10.0], [8.0, 8.0, 12.0], UNDER, 18),
                jboxg([-4.0, -7.0, -10.0], [8.0, 8.0, 12.0], 0.3, SHELL, 20).with(Pattern::Mottle),
                jbox([-4.4, -7.4, -7.0], [8.8, 7.0, 0.7], BAND, 15),
                jbox([-4.4, -7.4, -4.5], [8.8, 7.0, 0.7], BAND, 15),
                jbox([-4.4, -7.4, -2.0], [8.8, 7.0, 0.7], BAND, 15),
            ],
            ROOT,
            [0.0, 21.0, 4.0],
            [0.0; 3],
        ),
        bone(
            &[jbox([-0.5, -0.0865, 0.0933], [1.0, 6.0, 1.0], [167, 113, 97], 18)],
            BODY as u8,
            [0.0, -3.0, 1.0],
            [0.5061, 0.0, 0.0],
        ),
        bone(&[], BODY as u8, [0.0, -2.0, -11.0], [0.0; 3]),
        bone(
            &[
                jbox([-1.5, -1.0, -1.0], [3.0, 5.0, 2.0], SKIN, 18),
                jbox([-1.55, 0.2, -0.6], [0.05, 0.6, 0.6], EYE, 0),
                jbox([1.5, 0.2, -0.6], [0.05, 0.6, 0.6], EYE, 0),
                face([-0.5, 0.5], [3.2, 4.0], -1.0, 0.05, [92, 60, 52]),
            ],
            HEAD as u8,
            [0.0; 3],
            [-std::f32::consts::FRAC_PI_8, 0.0, 0.0],
        ),
        bone(&[], HEAD as u8, [-1.0, -1.0, 0.0], [0.0; 3]),
        bone(
            &[
                jbox([-2.0, -3.0, -0.15], [2.0, 5.0, 0.3], [176, 126, 108], 16),
                face([-1.6, -0.4], [-2.4, 1.2], -0.15, 0.05, [214, 150, 140]),
            ],
            RIGHT_EAR as u8,
            [-0.5, 0.0, -0.6],
            [0.1886, -0.3864, -0.0718],
        ),
        bone(&[], HEAD as u8, [1.0, -2.0, 0.0], [0.0; 3]),
        bone(
            &[
                jbox([0.0, -3.0, -0.15], [2.0, 5.0, 0.3], [176, 126, 108], 16),
                face([0.4, 1.6], [-2.4, 1.2], -0.15, 0.05, [214, 150, 140]),
            ],
            LEFT_EAR as u8,
            [0.5, 1.0, -0.6],
            [0.1886, 0.3864, 0.0718],
        ),
        bone(LEG, ROOT, [-2.0, 21.0, 4.0], [0.0; 3]),
        bone(LEG, ROOT, [2.0, 21.0, 4.0], [0.0; 3]),
        bone(LEG, ROOT, [-2.0, 21.0, -4.0], [0.0; 3]),
        bone(LEG, ROOT, [2.0, 21.0, -4.0], [0.0; 3]),
        // `cube`: the rolled-up ball, banded.
        bone(
            &[
                jbox([-5.0, -10.0, -6.0], [10.0, 10.0, 10.0], [174, 122, 108], 18).with(Pattern::Mottle),
                jbox([-5.1, -9.6, -3.4], [10.2, 9.2, 0.6], BAND, 12),
                jbox([-5.1, -9.6, -0.6], [10.2, 9.2, 0.6], BAND, 12),
            ],
            ROOT,
            [0.0, 24.0, 0.0],
            [0.0; 3],
        ),
    ];

    /// `ArmadilloModel.setupAnim` on `AdultArmadilloModel`'s parts: the
    /// head looks (yaw within 32.5 degrees, pitch -22.5 to 25) and the walk
    /// keyframes run (`applyWalk(pos, speed, 16.5, 2.5)`) unless it hides in
    /// its shell (`ArmadilloState.shouldHideInShell`: rolling after 5 ticks,
    /// scared, unrolling for its first 26), when the ball (`cube`) shows,
    /// the body's own boxes, the hind legs and the tail don't, and the head
    /// and front legs stay where the keyframes tuck them: the roll-up while
    /// it rolls, the roll-out while it unrolls and, scared, the peek.
    pub fn pose(m: &Mob, alpha: f32) -> Parts {
        use crate::entity::armadillo as a;
        let mut r = Rig::new(BONES);
        let s = m.armadillo.as_ref();
        let (state, ticks) = s.map_or((a::IDLE, 0), |s| (s.pose, s.pose_ticks));
        let hidden = match state {
            a::ROLLING => ticks > 5,
            a::SCARED => true,
            a::UNROLLING => ticks < 26,
            _ => false,
        };
        r.skip[BODY] = hidden;
        r.shown[LEFT_HIND_LEG] = !hidden;
        r.shown[RIGHT_HIND_LEG] = !hidden;
        r.shown[TAIL] = !hidden;
        r.shown[CUBE] = hidden;
        if !hidden {
            r.x_rot(HEAD, (-m.head_pitch.to_degrees()).clamp(-22.5, 25.0).to_radians());
            r.y_rot(HEAD, m.head_yaw.to_degrees().clamp(-32.5, 32.5).to_radians());
            ARMADILLO_WALK.apply_walk(&mut r, m.limb_phase, m.limb_amp, 16.5, 2.5);
        }
        let t = f32::from(ticks) + alpha;
        match state {
            a::ROLLING => ARMADILLO_ROLL_UP.apply(&mut r, t),
            a::UNROLLING => ARMADILLO_ROLL_OUT.apply(&mut r, t),
            a::SCARED => {
                let peek = s.map_or(0, |s| s.peeking);
                let t = if peek > 0 { f32::from(50 - peek.min(50)) + alpha } else { 50.0 };
                ARMADILLO_PEEK.apply(&mut r, t);
            }
            _ => {}
        }
        r.parts()
    }
}

// ---------------------------------------------------------------- sniffer

pub(super) mod sniffer {
    use super::*;

    const BODY: usize = 1;
    const HEAD: usize = 2;
    const LEFT_EAR: usize = 3;
    const RIGHT_EAR: usize = 4;
    const NOSE: usize = 5;
    #[allow(dead_code)]
    const LOWER_BEAK: usize = 6;
    const RIGHT_FRONT_LEG: usize = 7;
    const RIGHT_MID_LEG: usize = 8;
    const RIGHT_HIND_LEG: usize = 9;
    const LEFT_FRONT_LEG: usize = 10;
    const LEFT_MID_LEG: usize = 11;
    const LEFT_HIND_LEG: usize = 12;

    include!("keyframe_defs/sniffer.rs");

    const HIDE: Rgb = [124, 63, 43];
    const MOSS: Rgb = [70, 108, 42];
    const HEAD_HIDE: Rgb = [133, 72, 48];
    const LEG: &[Cuboid] = &[jbox([-3.5, -1.0, -4.0], [7.0, 10.0, 8.0], [75, 49, 34], 20)];
    static BONES: &[Bone] = &[
        // `bone`, which carries everything.
        bone(&[], ROOT, [0.0, 5.0, 0.0], [0.0; 3]),
        // `body`: the hide, the moss over its back (Java's second, 0.5
        // deformed layer), a few flowers in the moss.
        bone(
            &[
                jbox([-12.5, -14.0, -20.0], [25.0, 29.0, 40.0], HIDE, 35),
                jboxg([-12.5, -14.0, -20.0], [25.0, 9.0, 40.0], 0.5, MOSS, 45),
                jbox([-6.0, -15.1, -4.0], [1.0, 0.6, 1.0], [214, 96, 150], 0),
                jbox([3.0, -15.1, 2.0], [1.0, 0.6, 1.0], [236, 206, 70], 0),
                jbox([-1.0, -15.1, 9.0], [1.0, 0.6, 1.0], [214, 96, 150], 0),
            ],
            0,
            [0.0; 3],
            [0.0; 3],
        ),
        bone(
            &[
                jbox([-6.5, -7.5, -11.5], [13.0, 18.0, 11.0], HEAD_HIDE, 30),
                jbox([-6.6, -3.0, -9.5], [0.1, 2.0, 2.5], EYE, 0),
                jbox([6.5, -3.0, -9.5], [0.1, 2.0, 2.5], EYE, 0),
                jbox([-6.65, -2.8, -9.3], [0.05, 0.6, 0.6], GLINT, 0),
                jbox([6.6, -2.8, -9.3], [0.05, 0.6, 0.6], GLINT, 0),
            ],
            BODY as u8,
            [0.0, 6.5, -19.48],
            [0.0; 3],
        ),
        bone(&[jbox([0.0, 0.0, -3.0], [1.0, 19.0, 7.0], HEAD_HIDE, 26)], HEAD as u8, [6.51, -7.5, -4.51], [0.0; 3]),
        bone(&[jbox([-1.0, 0.0, -3.0], [1.0, 19.0, 7.0], HEAD_HIDE, 26)], HEAD as u8, [-6.51, -7.5, -4.51], [0.0; 3]),
        bone(
            &[
                jbox([-6.5, -2.0, -9.0], [13.0, 2.0, 9.0], [204, 171, 75], 30),
                face([-5.0, -2.0], [-1.6, -0.6], -9.0, 0.1, [65, 49, 33]),
                face([2.0, 5.0], [-1.6, -0.6], -9.0, 0.1, [65, 49, 33]),
            ],
            HEAD as u8,
            [0.0, -4.5, -11.5],
            [0.0; 3],
        ),
        bone(
            &[
                jbox([-6.5, -7.0, -8.0], [13.0, 12.0, 9.0], [190, 156, 66], 30),
                face([-6.5, 6.5], [-6.6, -6.2], -8.0, 0.05, [120, 90, 40]),
                face([-2.5, -1.0], [-6.2, -5.6], -8.0, 0.1, [236, 230, 210]),
                face([1.0, 2.5], [-6.2, -5.6], -8.0, 0.1, [236, 230, 210]),
            ],
            HEAD as u8,
            [0.0, 2.5, -12.5],
            [0.0; 3],
        ),
        bone(LEG, 0, [-7.5, 10.0, -15.0], [0.0; 3]),
        bone(LEG, 0, [-7.5, 10.0, 0.0], [0.0; 3]),
        bone(LEG, 0, [-7.5, 10.0, 15.0], [0.0; 3]),
        bone(LEG, 0, [7.5, 10.0, -15.0], [0.0; 3]),
        bone(LEG, 0, [7.5, 10.0, 0.0], [0.0; 3]),
        bone(LEG, 0, [7.5, 10.0, 15.0], [0.0; 3]),
    ];

    /// `SnifferModel.setupAnim`: the head looks (`xRot`, `yRot`), the walk
    /// keyframes run on the walk, the searching walk while it searches
    /// (`applyWalk(pos, speed, 9, 100)`), and the digging, long sniff,
    /// standing up, happy and scenting keyframes from the time in its
    /// state, each added to the pose.
    pub fn pose(m: &Mob, alpha: f32) -> Parts {
        use crate::entity::sniffer as s;
        let mut r = Rig::new(BONES);
        r.x_rot(HEAD, -m.head_pitch);
        r.y_rot(HEAD, m.head_yaw);
        let (state, elapsed) = m.sniffer.as_ref().map_or((s::IDLE, 0), |s| (s.pose, s.elapsed));
        let walk = if state == s::SEARCHING { &SNIFFER_SNIFF_SEARCH } else { &SNIFFER_WALK };
        walk.apply_walk(&mut r, m.limb_phase, m.limb_amp, 9.0, 100.0);
        let t = f32::from(elapsed) + alpha;
        match state {
            s::DIGGING => SNIFFER_DIG.apply(&mut r, t),
            s::SNIFFING => SNIFFER_LONGSNIFF.apply(&mut r, t),
            s::RISING => SNIFFER_STAND_UP.apply(&mut r, t),
            s::HAPPY => SNIFFER_HAPPY.apply(&mut r, t),
            s::SCENTING => SNIFFER_SNIFFSNIFF.apply(&mut r, t),
            _ => {}
        }
        r.parts()
    }
}
