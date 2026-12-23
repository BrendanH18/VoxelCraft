//! v1.14 Track 5: riders leave a mount that goes under water (Java 26.4.1
//! `LivingEntity.baseTick`).
//!
//! A living passenger whose eyes are in water, and not in a bubble column,
//! stops riding a vehicle that `dismountsUnderwater()`: one whose type is in
//! `#dismounts_underwater`. Boats, minecarts, nautili, skeleton horses and
//! camel husks aren't in it, so their riders stay. The rider's game mode
//! doesn't matter, and nothing keeps it from mounting again.
//!
//! A pack's tag decides for mobs. One that lists a boat or a minecart
//! changes nothing here: this game's carts have no entity type of their own
//! in the tag tables.

use super::{Entities, MobKind, MobWorld, PlayerId};
use crate::datapack::game_tags::{self, EntityTag};
use crate::player::Player;
use crate::world::World;

/// `Entity.dismountsUnderwater` for a mob of `kind`.
pub fn dismounts(kind: MobKind) -> bool {
    game_tags::entity(EntityTag::DismountsUnderwater, kind).unwrap_or(matches!(
        kind,
        MobKind::Camel
            | MobKind::Chicken
            | MobKind::Donkey
            | MobKind::HappyGhast
            | MobKind::Horse
            | MobKind::Llama
            | MobKind::Mule
            | MobKind::Pig
            | MobKind::Ravager
            | MobKind::Spider
            | MobKind::Strider
            | MobKind::TraderLlama
            | MobKind::ZombieHorse
    ))
}

impl Entities {
    /// Whether the water takes `player`, whose id is `id`, off its mount
    /// this tick: by its eyes on the seat, where it may be on its way to.
    pub fn rider_sinks(&self, world: &World, player: &Player, id: PlayerId) -> bool {
        let Some(vehicle) = player.vehicle else { return false };
        if !self.mount(vehicle).is_some_and(|m| dismounts(m.kind)) {
            return false;
        }
        let Some(seat) = self.mount_seat(vehicle, id) else { return false };
        let eye = seat + (player.eye() - player.pos);
        Player::eye_in_water(world, eye)
            && !world.get_block(eye.floor().as_ivec3()).is_some_and(crate::world::bubble::is_column)
    }

    /// The same for mobs that ride: a jockey's spider, chicken or horse
    /// that dives leaves its rider at the top of its box
    /// (`Entity.getDismountLocationForPassenger`).
    pub(super) fn drop_sunken_riders<W: MobWorld + ?Sized>(&mut self, world: &W) {
        for i in 0..self.mobs.len() {
            let m = &self.mobs[i];
            let Some(vehicle) = m.riding else { continue };
            if !m.alive() || !m.simulation_active || !m.fluid_contact(world, false).eye_in_water {
                continue;
            }
            if world.block(m.look_eye().floor().as_ivec3()).is_some_and(crate::world::bubble::is_column) {
                continue;
            }
            let Some(v) = self.mount(vehicle).filter(|v| dismounts(v.kind)) else { continue };
            let (at, spot) = (v.pos, super::passengers::dismount(v));
            let source = super::warden::mob_source(m);
            let m = &mut self.mobs[i];
            m.riding = None;
            m.pos = spot;
            self.sculk.post(at, crate::world::vibration::GameEvent::EntityDismount, source, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The built-in list is Java 26.4.1's `#dismounts_underwater`.
    #[test]
    fn the_built_in_mounts_are_javas() {
        let java = crate::commands::tags::builtin_values("entity_type", EntityTag::DismountsUnderwater.name());
        for kind in MobKind::ALL {
            let id = super::super::draw_distance::java_name(kind);
            assert_eq!(dismounts(kind), java.contains(&id.as_str()), "{id}");
        }
    }
}
