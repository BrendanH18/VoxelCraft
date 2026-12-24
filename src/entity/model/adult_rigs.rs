//! v1.0 second gap round R6: the adult armadillo and sniffer on Java 26.3's
//! own part trees (`AdultArmadilloModel`, `SnifferModel`), so their keyframe
//! walks and states move each part as Java's do rather than swinging this
//! game's legs on a phase. v1.14 Track 12: their parts, boxes and textures
//! are `mob_skins::armadillo`'s and `mob_skins::sniffer`'s.

use super::keyframes::{Anim, Pos, Rot, Scale, c, ch, l};
use super::rig::Rig;
use super::*;

// ---------------------------------------------------------------- armadillo

pub(super) mod armadillo {
    use super::super::mob_skins::armadillo as art;
    use super::*;

    pub const BODY: usize = 0;
    pub const TAIL: usize = 1;
    pub const HEAD: usize = 2;
    pub const RIGHT_HIND_LEG: usize = 8;
    pub const LEFT_HIND_LEG: usize = 9;
    pub const RIGHT_FRONT_LEG: usize = 10;
    pub const LEFT_FRONT_LEG: usize = 11;
    pub const CUBE: usize = 12;

    include!("keyframe_defs/armadillo.rs");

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
        let mut r = Rig::new(art::ADULT);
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
        let mut p = r.parts();
        p.skin_all(skins::Skin::one(skins::land_air::ARMADILLO));
        p
    }
}

// ---------------------------------------------------------------- sniffer

pub(super) mod sniffer {
    use super::super::mob_skins::sniffer as art;
    use super::*;

    const BODY: usize = 1;
    const HEAD: usize = 2;
    const LEFT_EAR: usize = 3;
    const RIGHT_EAR: usize = 4;
    const NOSE: usize = 5;
    const RIGHT_FRONT_LEG: usize = 7;
    const RIGHT_MID_LEG: usize = 8;
    const RIGHT_HIND_LEG: usize = 9;
    const LEFT_FRONT_LEG: usize = 10;
    const LEFT_MID_LEG: usize = 11;
    const LEFT_HIND_LEG: usize = 12;

    include!("keyframe_defs/sniffer.rs");

    /// `SnifferModel.setupAnim`: the head looks (`xRot`, `yRot`), the walk
    /// keyframes run on the walk, the searching walk while it searches
    /// (`applyWalk(pos, speed, 9, 100)`), and the digging, long sniff,
    /// standing up, happy and scenting keyframes from the time in its
    /// state, each added to the pose.
    pub fn pose(m: &Mob, alpha: f32) -> Parts {
        use crate::entity::sniffer as s;
        let mut r = Rig::new(art::ADULT);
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
        let mut p = r.parts();
        p.skin_all(skins::Skin::one(skins::land_air::SNIFFER));
        p
    }
}
