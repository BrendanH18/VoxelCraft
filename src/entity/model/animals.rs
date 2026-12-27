//! Original box models, in sixteenths of a block. Shared animation state is
//! read directly, keeping the entity pass allocation-free per mob.
use super::*;
pub(super) const COLLAR: [u8; 3] = [255, 0, 254];
pub(super) fn pose(m: &Mob, time: f32, alpha: f32) -> Parts {
    match m.kind {
        // v1.0 gap Track 7e: `AdultFoxModel` and its states.
        MobKind::Fox => super::fox_model::adult(m, time, alpha),
        // v1.5 Track 1: `AdultWolfModel`, textured with its coat.
        MobKind::Wolf => super::wolf::adult(m),
        MobKind::Rabbit => super::rigged::rabbit::pose(m, alpha),
        _ => Parts::new(),
    }
}

pub(super) fn colour(m: &Mob, c: &mut Cuboid) {
    let Some(a) = m.animal.as_ref() else { return };
    if c.color == COLLAR {
        c.color = a.collar.rgb();
    }
}
