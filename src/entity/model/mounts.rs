//! The strider's saddle, a coloured box over its body. (v1.12 Track 4: the
//! horses, donkeys, mules, undead horses and llamas, with their saddles,
//! armor, chests, markings, carpets and decor, are drawn by their
//! textured models in [`super::mob_skins::equine`] and
//! [`super::mob_skins::llama`].)
use super::{Cuboid, Mob, Parts, cube, part};
use glam::Quat;

const STRIDER_SADDLE: &[Cuboid] = &[cube([-6.3, 26., -6.3], [6.3, 27.5, 6.3], [132, 72, 36], 16)];

/// A saddled strider's saddle.
pub(super) fn equipment(m: &Mob, p: &mut Parts) {
    if m.mount.as_ref().is_some_and(|s| s.saddled()) {
        p.push(part(STRIDER_SADDLE, [0.; 3], Quat::IDENTITY));
    }
}
