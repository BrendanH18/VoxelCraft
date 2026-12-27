//! A mob's stab against a player, resolved when the game reaches the
//! player's shield, hurt cooldown and mod hooks.

use glam::DVec3;

use super::{Stabbed, hurt_push};
use crate::enchant::Enchantment;
use crate::entity::{Entities, EntityEvent, PlayerId, trident::Owner};
use crate::inventory::Stack;
use crate::knockback::{Hit, Push};
use crate::session::events::Blow;
use crate::simulation::damage::Cause;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MobSpearHit {
    pub player: PlayerId,
    pub damage: Option<f32>,
    pub cause: Cause,
    /// From player to attacker at contact, even without a hurt push.
    pub toward: DVec3,
    /// Both explicit facing pushes are independent of the damage result.
    pub pushes: [Option<Push>; 2],
    pub dismount: bool,
    pub fire: f32,
    /// Use tick when the attacker's response needs the damage result.
    pub pending: Option<u32>,
}

impl MobSpearHit {
    /// Only the damage source's default push, suppressed by #no_knockback.
    pub fn hit(self) -> Hit {
        Hit { pushes: [hurt_push(self.cause, self.toward, DVec3::ZERO), None], ..Hit::default() }
    }
}

impl Entities {
    /// A push with no before hook already slowed the mob before moving.
    /// A veto (`None`) allows another contact next tick.
    pub fn finish_player_stab(&mut self, stab: MobSpearHit, landed: Option<bool>) {
        let (Some(used), Some(Owner::Mob(uid))) = (stab.pending, stab.cause.by) else { return };
        let Some(mob) = self.mobs.iter_mut().find(|m| m.uid == uid) else { return };
        let Some(landed) = landed else {
            if let Some(charge) = &mut mob.spear_use {
                charge.stabbed.retain(|&entry| entry != (Stabbed::Player(stab.player), used));
            }
            return;
        };
        for _ in stab.pushes.into_iter().flatten() {
            mob.vel = crate::knockback::slow_attacker(mob.vel);
        }
        if landed || stab.pushes[0].is_some() || stab.dismount {
            mob.attack_anim = 0.35;
        }
    }

    /// One successful Thorns roll. The wearer owns the damage and any
    /// kill. This is a damage source, so it can't trigger another attack.
    pub(crate) fn player_thorns(&mut self, attacker: u32, wearer: PlayerId, from: DVec3, held: Option<Stack>) {
        let Some(i) = self.mobs.iter().position(|m| m.uid == attacker && m.alive()) else { return };
        let mob = &mut self.mobs[i];
        let cause = Cause::THORNS.by(Some(Owner::Player(wearer)));
        let previous = mob.hit_cause.replace(cause);
        let (pos, health, full) = (mob.pos, mob.health, mob.full_hit());
        let source = mob.hit_player.take();
        let blow = mob.blow.replace(Blow { weapon: held, ..Blow::new(cause.kind.id(), "player") });
        let striker = mob.striker.take();
        let damage = self.rng.range(1., 5.);
        let (killed, landed) = self.hurt_by_player(i, damage, &[hurt_push(cause, from, pos), None], wearer);
        let mob = &mut self.mobs[i];
        (mob.hit_cause, mob.hit_player, mob.blow, mob.striker) = (previous, source, blow, striker);
        if !landed {
            return;
        }
        if full && !mob.silent() {
            self.pending_sounds.push(EntityEvent::Sound {
                sound: crate::entity::MobSound::Event(crate::event_cues::Cue::ThornsHit),
                pos,
            });
        }
        if mob.health < health {
            self.player_hurt_mob(i, wearer, killed.is_some());
        }
        if let Some(kind) = killed {
            let looting = held.map_or(0, |s| s.active_enchants().level(Enchantment::Looting));
            self.drop_loot_with_fire(kind, pos, looting, self.mobs[i].burning, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Mob, MobKind, equipment::Slot};
    use crate::item::{ArmorMaterial, ArmorPiece, Item};

    #[test]
    fn player_thorns_respects_the_spear_wielders_armor_and_protection() {
        let mut e = Entities::new(4);
        let mut mob = Mob::new(MobKind::Zombie, DVec3::ZERO, 0.);
        let mut chest = Stack::new(Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Diamond), 1);
        chest.enchants.set(Enchantment::Protection, 4);
        mob.set_worn(Slot::Chest, Some(chest));
        e.mobs.push(mob);
        e.ensure_mob_ids();
        let wearer = PlayerId(9);
        let damage = e.rng.clone().range(1., 5.);
        let after_armor = crate::simulation::survival::armor_reduce(damage, 8, 2.);
        let uid = e.mobs[0].uid;
        e.player_thorns(uid, wearer, DVec3::X, None);
        let m = &e.mobs[0];
        assert_eq!(m.health, 20. - after_armor * (1. - 4. / 25.));
        assert_eq!(m.last_cause, Some(Cause::THORNS.by(Some(Owner::Player(wearer)))));
        assert!(m.vel.x < 0.);
        assert_eq!(m.worn(Slot::Chest), Some(&chest));
        assert!(matches!(
            e.pending_sounds.as_slice(),
            [EntityEvent::Sound { sound: crate::entity::MobSound::Event(crate::event_cues::Cue::ThornsHit), .. }]
        ));
    }

    #[test]
    fn offhand_thorns_credits_the_player_and_their_selected_hand() {
        let mut e = Entities::new(5);
        let mut zombie = Mob::new(MobKind::Zombie, DVec3::ZERO, 0.);
        zombie.health = 0.5;
        e.mobs.push(zombie);
        e.ensure_mob_ids();
        let uid = e.mobs[0].uid;
        let mut player = crate::session::PlayerSession::new(PlayerId(9), DVec3::X);
        let mut held = Stack::new(Item::STICK, 1);
        held.enchants.set(Enchantment::Looting, 7);
        player.inventory.slots[3] = Some(held);
        let mut book = Stack::new(Item::ENCHANTED_BOOK, 1);
        book.enchants.set(Enchantment::Thorns, 7);
        player.inventory.offhand = Some(book);
        player.mob_stab_effects(uid, 0., 3, &mut e);
        assert_eq!(e.mobs[0].health, 0.5, "stored enchantments do nothing");
        let mut shield = Stack::new(Item::SHIELD, 1);
        shield.enchants.set(Enchantment::Thorns, 7);
        player.inventory.offhand = Some(shield);
        player.mob_stab_effects(uid, 0., 3, &mut e);
        assert_eq!(player.inventory.offhand.unwrap().damage, 2);
        assert!(!e.mobs[0].alive() && !e.orbs.is_empty());
        let (killer, blow) = e.mobs[0].killed_by().unwrap();
        assert_eq!((killer, blow.damage, blow.weapon), (player.id, "thorns", Some(held)));
    }
}
