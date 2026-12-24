//! Java entity references in object NBT. The simulation keeps player ids
//! and mob uids, never a list index. UUIDs are the command boundary.

use super::{Key, Passing, Server, Target, changed};
use crate::entity::holder::Uuid;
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

fn origin_field(key: Key) -> &'static str {
    match key {
        Key::Tnt(_) => "owner",
        Key::Item(_) => "Thrower",
        _ => "Owner",
    }
}

impl Server<'_> {
    fn player_uuid(&self, i: usize) -> Option<Uuid> {
        Uuid::parse(&crate::commands::offline_uuid(&self.players[i].name))
    }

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
                    self.in_level(Target::Player(i), self.levels[level].dimension)
                        && (p.session.profile_uuid == id || self.player_uuid(i) == Some(id))
                }))
        {
            return Err("Unable to summon entity due to duplicate UUIDs".into());
        }
        Ok(id)
    }

    fn actor_uuid(&self, l: usize, actor: Owner) -> Option<Uuid> {
        match actor {
            Owner::Player(id) => self.player_uuid(self.players.iter().position(|p| p.session.id == id)?),
            Owner::Mob(uid) => {
                let m = self.levels[l].entities.mobs.iter().find(|m| m.uid == uid)?;
                m.uuid.is_some().then_some(m.uuid)
            }
        }
    }

    fn actor(&mut self, l: usize, tag: &Tag) -> Option<Owner> {
        let id = uuid(tag)?;
        if let Some(i) = (0..self.players.len()).find(|&i| self.player_uuid(i) == Some(id)) {
            return Some(Owner::Player(self.players[i].session.id));
        }
        let e = &mut *self.levels[l].entities;
        let i = e.mobs.iter().position(|m| m.uuid == id && m.alive())?;
        // Newly summoned mobs can still have the shared placeholder uid
        // until their first tick. Never save that as a projectile owner.
        if e.mobs[i].uid == 0 {
            e.ensure_mob_ids();
        }
        Some(Owner::Mob(e.mobs[i].uid))
    }

    pub(in crate::commands) fn write_references(&self, t: Target, out: &mut Compound) {
        let (l, key) = match t {
            Target::Player(i) => {
                if let Some(id) = self.player_uuid(i) {
                    out.put("UUID", uuid_tag(id));
                }
                return;
            }
            Target::Entity(l, key) => (l, key),
        };
        let level = &self.levels[l];
        let e = &*level.entities;
        if let Some(id) = level.target_uuid(key).filter(|u| u.is_some()) {
            out.put("UUID", uuid_tag(id));
        }
        if let Some(id) = e.origin(key).and_then(|o| self.actor_uuid(l, o)) {
            out.put(origin_field(key), uuid_tag(id));
        }
        match key {
            Key::Item(i) => {
                if let Some(id) = e.items[i].owner.and_then(|p| self.actor_uuid(l, Owner::Player(p))) {
                    out.put("Owner", uuid_tag(id));
                }
            }
            Key::Passing(Passing::Bullet(i)) => {
                if let Some(id) = e.shulker_bullets[i].target_entity().and_then(|o| self.actor_uuid(l, o)) {
                    out.put("Target", uuid_tag(id));
                }
            }
            Key::Trident(i) if e.tridents[i].left_owner => {
                out.put("LeftOwner", Tag::bool(true));
            }
            Key::Passing(Passing::Potion(i)) if e.potions[i].left_owner => {
                out.put("LeftOwner", Tag::bool(true));
            }
            _ => {}
        }
    }

    pub(in crate::commands) fn apply_references(&mut self, l: usize, key: Key, old: &Compound, new: &Compound) {
        let field = origin_field(key);
        if changed(old, new, field) {
            let owner = new.get(field).and_then(|tag| self.actor(l, tag));
            self.levels[l].entities.set_origin(key, owner);
        }
        match key {
            Key::Item(i) if changed(old, new, "Owner") => {
                self.levels[l].entities.items[i].owner = match new.get("Owner").and_then(|tag| self.actor(l, tag)) {
                    Some(Owner::Player(id)) => Some(id),
                    _ => None,
                };
            }
            Key::Passing(Passing::Bullet(i)) if changed(old, new, "Target") => {
                let target = new.get("Target").and_then(|tag| self.actor(l, tag));
                self.levels[l].entities.shulker_bullets[i].retarget(target);
            }
            Key::Trident(i) if changed(old, new, "LeftOwner") => {
                self.levels[l].entities.tridents[i].left_owner = new.boolean("LeftOwner").unwrap_or(false);
            }
            Key::Passing(Passing::Potion(i)) if changed(old, new, "LeftOwner") => {
                self.levels[l].entities.potions[i].left_owner = new.boolean("LeftOwner").unwrap_or(false);
            }
            _ => {}
        }
    }
}
