//! Java entity references in object NBT. A UUID can name an entity the
//! current level's simulation cannot see, including an unloaded owner.

use super::{Key, Passing, Server, Target, changed};
use crate::entity::holder::Uuid;
use crate::entity::relations::Reference;
use crate::entity::trident::Owner;
use crate::nbt::{Compound, Tag};

fn uuid_tag(id: Uuid) -> Tag {
    Tag::IntArray(id.ints().to_vec())
}

fn uuid(tag: &Tag) -> Option<Uuid> {
    match tag {
        Tag::String(s) => Uuid::parse(s),
        _ => crate::entity::display::uuid(tag).filter(|id| id.is_some()),
    }
}

impl Server<'_> {
    /// ServerLevel.tryAddFreshEntityWithPassengers checks the destination
    /// level's entity manager, including objects owned by the world.
    pub(in crate::commands) fn summon_uuid(
        &self,
        level: usize,
        nbt: Option<&Compound>,
    ) -> Result<Option<Uuid>, String> {
        let id = nbt.and_then(|n| n.get("UUID")).and_then(uuid);
        if let Some(id) = id
            && (self.find_live_uuid(level, id).is_some()
                || self.players.iter().enumerate().any(|(i, p)| {
                    self.in_level(Target::Player(i), self.levels[level].dimension) && p.session.profile_uuid == id
                }))
        {
            return Err("Unable to summon entity due to duplicate UUIDs".into());
        }
        Ok(id)
    }

    fn actor_uuid(&self, l: usize, actor: Owner) -> Option<Uuid> {
        match actor {
            Owner::Player(id) => self.players.iter().find(|p| p.session.id == id).map(|p| p.session.profile_uuid),
            Owner::Mob(uid) => {
                let m = self.levels[l].entities.mobs.iter().find(|m| m.uid == uid)?;
                m.uuid.is_some().then_some(m.uuid)
            }
        }
    }

    /// `ServerLevel.getEntityInAnyDimension` prefers the referring
    /// entity's level, then the other loaded levels in server order.
    fn reference_target(&self, level: usize, id: Uuid) -> Option<Target> {
        let here = |l: usize| {
            let player = self.players.iter().enumerate().find(|(i, p)| {
                self.in_level(Target::Player(*i), self.levels[l].dimension) && p.session.profile_uuid == id
            });
            player.map(|(i, _)| Target::Player(i)).or_else(|| self.find_live_uuid(l, id).map(|k| Target::Entity(l, k)))
        };
        here(level).or_else(|| self.levels_in_order().filter(|(l, _)| *l != level).find_map(|(l, _)| here(l)))
    }

    /// TNT, fangs and clouds ask for a LivingEntity. Other projectiles
    /// and item throwers accept any entity, even another projectile.
    pub(in crate::commands) fn referenced_origin(&self, l: usize, key: Key, id: Uuid) -> Option<Target> {
        if matches!(key, Key::Tnt(_) | Key::Passing(Passing::Fangs(_) | Passing::Cloud(_))) {
            self.referenced_living(l, id)
        } else {
            self.reference_target(l, id)
        }
    }

    /// OwnableEntity.getOwner uses the same cross-level LivingEntity
    /// lookup, even when the owner is another mob.
    pub(in crate::commands) fn referenced_living(&self, l: usize, id: Uuid) -> Option<Target> {
        let target = self.reference_target(l, id)?;
        if let Target::Entity(level, k) = target {
            use crate::entity::decor::Kind;
            match k {
                Key::Mob(_) | Key::Dragon | Key::Passing(Passing::Dragon(_)) => {}
                Key::Decor(i) if matches!(self.levels[level].entities.decor[i].kind, Kind::Stand | Kind::Mannequin) => {
                }
                _ => return None,
            }
        }
        Some(target)
    }

    fn actor(&mut self, l: usize, target: Target) -> Option<Owner> {
        let i = match target {
            Target::Player(i) => return Some(Owner::Player(self.players[i].session.id)),
            Target::Entity(level, Key::Mob(i)) if level == l && self.alive(target) => i,
            _ => return None,
        };
        let e = &mut *self.levels[l].entities;
        // Newly summoned mobs can still have the shared placeholder uid
        // until their first tick. Never save that as a projectile owner.
        if e.mobs[i].uid == 0 {
            e.ensure_mob_ids();
        }
        Some(Owner::Mob(e.mobs[i].uid))
    }

    /// A natural projectile can still have only a numeric shooter until
    /// the first tick or command that needs its UUID.
    pub(in crate::commands) fn ensure_reference_uuids(&mut self, l: usize, key: Key) {
        for reference in Reference::of(key) {
            reference.capture(self.levels[l].entities, |e, uid| e.mobs.iter().position(|m| m.uid == uid));
        }
    }

    pub(in crate::commands) fn write_references(&self, t: Target, out: &mut Compound) {
        let (l, key) = match t {
            Target::Player(i) => {
                // Server::new fills missing profiles from the offline name.
                // Use the same identity for NBT, live references and pickup.
                out.put("UUID", uuid_tag(self.players[i].session.profile_uuid));
                return;
            }
            Target::Entity(l, key) => (l, key),
        };
        let level = &self.levels[l];
        let e = &*level.entities;
        if let Some(id) = level.target_uuid(key).filter(|u| u.is_some()) {
            out.put("UUID", uuid_tag(id));
        }
        for reference in Reference::of(key) {
            let id = reference.uuid(e);
            if let Some(id) =
                id.is_some().then_some(id).or_else(|| reference.actor(e).and_then(|o| self.actor_uuid(l, o)))
            {
                out.put(reference.field(), uuid_tag(id));
            }
        }
        // Java 26.4.1 Projectile.addAdditionalSaveData omits false
        // and writes true even when the owner is absent.
        let left_owner = match key {
            Key::Trident(i) => e.tridents[i].left_owner,
            Key::Passing(Passing::Potion(i)) => e.potions[i].left_owner,
            Key::Passing(Passing::Rocket(i)) => e.fireworks[i].left_owner,
            Key::Passing(Passing::Fireball(i)) => e.fireballs[i].left_owner,
            _ => false,
        };
        if left_owner {
            out.put("LeftOwner", Tag::bool(true));
        }
    }

    pub(in crate::commands) fn apply_references(&mut self, l: usize, key: Key, old: &Compound, new: &Compound) {
        for reference in Reference::of(key) {
            let field = reference.field();
            if changed(old, new, field) {
                let id = new.get(field).and_then(uuid);
                let target = id.and_then(|id| self.reference_target(l, id));
                let actor = target.and_then(|t| self.actor(l, t));
                reference.set(self.levels[l].entities, id.unwrap_or_default(), actor);
            }
        }
        let e = &mut *self.levels[l].entities;
        let left_owner = match key {
            Key::Trident(i) => &mut e.tridents[i].left_owner,
            Key::Passing(Passing::Potion(i)) => &mut e.potions[i].left_owner,
            Key::Passing(Passing::Rocket(i)) => &mut e.fireworks[i].left_owner,
            Key::Passing(Passing::Fireball(i)) => &mut e.fireballs[i].left_owner,
            _ => return,
        };
        if changed(old, new, "LeftOwner") {
            *left_owner = new.boolean("LeftOwner").unwrap_or(false);
        }
    }
}
