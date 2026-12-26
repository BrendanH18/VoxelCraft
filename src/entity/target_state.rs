//! v1.13 Track 6: more of what Java's `Entity` answers about any entity
//! ([`super::targets`]), for the mods' `entity` operations: its motion,
//! whether it stands, its health and age, and leaving the level without dying.

use glam::DVec3;

use super::targets::Key;
use super::{Entities, dragon};

impl Entities {
    /// `Entity.getDeltaMovement`, in blocks a tick; `None` for what never
    /// moves by itself or keeps its motion to itself (decorations, End
    /// crystals and the dragon).
    pub fn target_velocity(&self, key: Key) -> Option<DVec3> {
        Some(match key {
            Key::Mob(i) => self.mobs.get(i)?.vel / 20.0,
            Key::Item(i) => self.items.get(i)?.vel / 20.0,
            Key::Orb(i) => self.orbs.get(i)?.vel / 20.0,
            Key::Cart(i) => self.minecarts.get(i)?.vel,
            Key::Arrow(i) => self.arrows.get(i)?.vel / 20.0,
            Key::Trident(i) => self.tridents.get(i)?.vel,
            Key::Tnt(i) => self.tnt.get(i)?.vel / 20.0,
            Key::Display(i) => self.displays.get(i)?.motion,
            Key::Passing(which) => return self.object_motion(which),
            Key::Decor(i) => self.decor.get(i).filter(|e| !e.is_hanging())?.vel,
            Key::Crystal(_) | Key::Dragon => return None,
        })
    }

    /// `Entity.setDeltaMovement`, in blocks a tick; `false` for what
    /// [`Self::target_velocity`] has no motion of.
    pub fn set_target_velocity(&mut self, key: Key, vel: DVec3) -> bool {
        let slot = match key {
            Key::Mob(i) => self.mobs.get_mut(i).map(|e| (&mut e.vel, 20.0)),
            Key::Item(i) => self.items.get_mut(i).map(|e| (&mut e.vel, 20.0)),
            Key::Orb(i) => self.orbs.get_mut(i).map(|e| (&mut e.vel, 20.0)),
            Key::Cart(i) => self.minecarts.get_mut(i).map(|e| (&mut e.vel, 1.0)),
            Key::Arrow(i) => self.arrows.get_mut(i).map(|e| (&mut e.vel, 20.0)),
            Key::Trident(i) => self.tridents.get_mut(i).map(|e| (&mut e.vel, 1.0)),
            Key::Tnt(i) => self.tnt.get_mut(i).map(|e| (&mut e.vel, 20.0)),
            Key::Display(i) => self.displays.get_mut(i).map(|e| (&mut e.motion, 1.0)),
            Key::Passing(which) => return self.set_object_motion(which, vel).is_some(),
            Key::Decor(i) => self.decor.get_mut(i).filter(|e| !e.is_hanging()).map(|e| (&mut e.vel, 1.0)),
            Key::Crystal(_) | Key::Dragon => None,
        };
        let Some((slot, scale)) = slot else { return false };
        *slot = vel * scale;
        // So a push upwards isn't taken for standing.
        if let Key::Mob(i) = key
            && vel.y > 0.0
        {
            self.mobs[i].on_ground = false;
        }
        true
    }

    /// `Entity.onGround`, where the game keeps it between ticks.
    pub fn target_on_ground(&self, key: Key) -> Option<bool> {
        match key {
            Key::Mob(i) => self.mobs.get(i).map(|m| m.on_ground),
            Key::Cart(i) => self.minecarts.get(i).map(|c| c.on_ground),
            Key::Display(i) => self.displays.get(i).map(|e| e.on_ground),
            _ => None,
        }
    }

    /// `LivingEntity.getHealth` and `getMaxHealth`.
    pub fn target_health(&self, key: Key) -> Option<(f32, f32)> {
        match key {
            Key::Mob(i) => self.mobs.get(i).map(|m| (m.health, m.max_health())),
            Key::Decor(i) => {
                self.decor.get(i).filter(|d| !d.is_hanging()).map(|d| (d.health, super::decor::STAND_HEALTH))
            }
            Key::Passing(super::passing::Passing::Dragon(i)) => {
                Some((self.wild_dragons.dragons.get(i)?.dragon.health, dragon::MAX_HEALTH))
            }
            Key::Dragon => {
                let d = self.fight.as_ref()?.dragon.as_ref()?;
                Some((d.health, dragon::MAX_HEALTH))
            }
            _ => None,
        }
    }

    /// Java's `Age`: an animal's or villager's, below 0 while it is a baby;
    /// a dropped item's or orb's ticks since it appeared.
    pub fn target_age(&self, key: Key) -> Option<i32> {
        match key {
            Key::Mob(i) => self.mobs.get(i).filter(|m| crate::commands::entity_nbt::ageable(m.kind)).map(|m| m.age),
            Key::Item(i) => self.items.get(i).map(|e| (e.age * 20.0).round() as i32),
            Key::Orb(i) => self.orbs.get(i).map(|e| (e.age * 20.0).round() as i32),
            _ => None,
        }
    }

    /// `Entity.discard` for a mob: it leaves the level without dying, so it
    /// drops nothing. Its place goes to the last mob of the list.
    pub(super) fn discard_mob(&mut self, i: usize, removed: &mut super::relations::RemovedMobs) {
        if i < self.mobs.len() {
            let gone = self.mobs.swap_remove(i);
            removed.record(gone.uid, gone.uuid);
            self.depart(&gone);
        }
    }
}
