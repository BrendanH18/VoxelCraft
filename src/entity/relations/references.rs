//! Java 26.4.1 `EntityReference` keeps a UUID even when its entity is
//! unloaded. A mob uid is only a shortcut for the local simulation. It
//! must never be looked up against another level's list.

use rustc_hash::FxHashMap;

use super::{Entities, Key, Owner, Passing};
use crate::entity::holder::{Uuid, new_uuid};

#[derive(Clone, Copy)]
pub(crate) enum Reference {
    Origin(Key),
    BulletTarget(usize),
    Pickup(usize),
}

impl Reference {
    /// One traceable object and, on two kinds, a second independent UUID.
    pub(crate) fn of(key: Key) -> impl Iterator<Item = Self> {
        let traceable = matches!(
            key,
            Key::Arrow(_)
                | Key::Trident(_)
                | Key::Item(_)
                | Key::Tnt(_)
                | Key::Passing(
                    Passing::Thrown(_)
                        | Passing::Potion(_)
                        | Passing::Pearl(_)
                        | Passing::Fireball(_)
                        | Passing::Skull(_)
                        | Passing::Bullet(_)
                        | Passing::Rocket(_)
                        | Passing::DragonBall(_)
                        | Passing::Fangs(_)
                        | Passing::Cloud(_)
                )
        );
        let other = match key {
            Key::Item(i) => Some(Self::Pickup(i)),
            Key::Passing(Passing::Bullet(i)) => Some(Self::BulletTarget(i)),
            _ => None,
        };
        traceable.then_some(Self::Origin(key)).into_iter().chain(other)
    }

    pub(crate) fn field(self) -> &'static str {
        match self {
            Self::Origin(Key::Tnt(_)) => "owner",
            Self::Origin(Key::Item(_)) => "Thrower",
            Self::BulletTarget(_) => "Target",
            Self::Origin(_) | Self::Pickup(_) => "Owner",
        }
    }

    pub(crate) fn actor(self, e: &Entities) -> Option<Owner> {
        match self {
            Self::Origin(key) => e.origin(key),
            Self::BulletTarget(i) => e.shulker_bullets[i].target_entity(),
            Self::Pickup(i) => e.items[i].owner.map(Owner::Player),
        }
    }

    pub(crate) fn uuid(self, e: &Entities) -> Uuid {
        match self {
            Self::Origin(Key::Arrow(i)) => e.arrows[i].origin_uuid,
            Self::Origin(Key::Trident(i)) => e.tridents[i].origin_uuid,
            Self::Origin(Key::Item(i)) => e.items[i].origin_uuid,
            Self::Origin(Key::Tnt(i)) => e.tnt[i].origin_uuid,
            Self::Origin(Key::Passing(p)) => e.object_fields(p).map(|(id, _)| id.origin_uuid).unwrap_or_default(),
            Self::Origin(_) => Uuid::default(),
            Self::BulletTarget(i) => e.shulker_bullets[i].target_uuid,
            Self::Pickup(i) => e.items[i].pickup_uuid,
        }
    }

    pub(crate) fn set(self, e: &mut Entities, id: Uuid, actor: Option<Owner>) {
        match self {
            Self::Origin(key) => {
                e.set_origin(key, actor);
                match key {
                    Key::Arrow(i) => e.arrows[i].origin_uuid = id,
                    Key::Trident(i) => e.tridents[i].origin_uuid = id,
                    Key::Item(i) => e.items[i].origin_uuid = id,
                    Key::Tnt(i) => e.tnt[i].origin_uuid = id,
                    Key::Passing(p) => {
                        if let Some((identity, _)) = e.object_fields_mut(p) {
                            identity.origin_uuid = id;
                        }
                        if let Passing::DragonBall(i) = p {
                            e.wild_dragons.fireballs[i].bind_owner(e.fight.as_ref(), &e.wild_dragons.dragons);
                        }
                    }
                    _ => {}
                }
            }
            Self::BulletTarget(i) => {
                let bullet = &mut e.shulker_bullets[i];
                bullet.target_uuid = id;
                bullet.retarget(actor);
            }
            Self::Pickup(i) => {
                e.items[i].pickup_uuid = id;
                e.items[i].owner = crate::entity::saved_projectiles::player_of(actor);
            }
        }
    }

    /// Give a natural shooter's numeric reference a persistent identity.
    /// Commands look up a single uid. Batches share an index.
    pub(crate) fn capture(self, e: &mut Entities, lookup: impl FnOnce(&Entities, u32) -> Option<usize>) {
        if let Some(Owner::Mob(uid)) = self.actor(e)
            && uid != 0
            && !self.uuid(e).is_some()
            && let Some(i) = lookup(e, uid)
        {
            if !e.mobs[i].uuid.is_some() {
                e.mobs[i].uuid = new_uuid();
            }
            let id = e.mobs[i].uuid;
            self.set(e, id, Some(Owner::Mob(uid)));
        }
    }
}

impl Entities {
    /// The lists that use mob uids. Snapshot only the lengths, so the
    /// caller can update the references without collecting entity keys.
    fn mob_references(&self) -> impl Iterator<Item = Reference> + use<> {
        type List = (usize, fn(usize) -> Key);
        let lists: [List; 11] = [
            (self.arrows.len(), Key::Arrow),
            (self.tridents.len(), Key::Trident),
            (self.items.len(), Key::Item),
            (self.tnt.len(), Key::Tnt),
            (self.thrown.len(), |i| Key::Passing(Passing::Thrown(i))),
            (self.potions.len(), |i| Key::Passing(Passing::Potion(i))),
            (self.fireballs.len(), |i| Key::Passing(Passing::Fireball(i))),
            (self.wither_skulls.len(), |i| Key::Passing(Passing::Skull(i))),
            (self.shulker_bullets.len(), |i| Key::Passing(Passing::Bullet(i))),
            (self.fireworks.len(), |i| Key::Passing(Passing::Rocket(i))),
            (self.fangs.len(), |i| Key::Passing(Passing::Fangs(i))),
        ];
        lists
            .into_iter()
            .flat_map(|(len, key)| (0..len).map(key).map(Reference::Origin))
            .chain((0..self.shulker_bullets.len()).map(Reference::BulletTarget))
    }

    /// Capture native shots and old saves while their shooter is still
    /// here. Build the index only on demand, never walk stored chunks.
    pub(in crate::entity) fn capture_mob_references(&mut self) {
        if self.mobs.is_empty() {
            return;
        }
        let mut by_uid = None;
        for reference in self.mob_references() {
            reference.capture(self, |e, uid| {
                let index = by_uid.get_or_insert_with(|| {
                    e.mobs
                        .iter()
                        .enumerate()
                        .filter(|(_, m)| m.uid != 0)
                        .map(|(i, m)| (m.uid, i))
                        .collect::<FxHashMap<_, _>>()
                });
                index.get(&uid).copied()
            });
        }
    }

    /// A loaded mob can return under a new uid. A list of shots and
    /// their targets shares one index of the active mobs.
    pub(in crate::entity) fn refresh_mob_references(&mut self) {
        let mut by_uuid = None;
        for reference in self.mob_references() {
            let id = reference.uuid(self);
            if !id.is_some() {
                continue;
            }
            let actor = reference.actor(self);
            if matches!(actor, Some(Owner::Player(_))) {
                continue;
            }
            let index = by_uuid.get_or_insert_with(|| {
                self.mobs
                    .iter()
                    .enumerate()
                    .filter(|(_, m)| m.uuid.is_some() && m.alive())
                    .map(|(i, m)| (m.uuid, i))
                    .collect::<FxHashMap<_, _>>()
            });
            let local = index.get(&id).map(|&i| {
                if self.mobs[i].uid == 0 {
                    self.ensure_mob_ids();
                }
                Owner::Mob(self.mobs[i].uid)
            });
            if local != actor {
                reference.set(self, id, local);
            }
        }
    }

    /// Even a legacy portal batch without a UUID must drop its foreign
    /// uid. Player ids are global and need no translation.
    pub(in crate::entity) fn rebind_travelling_mob_ids(&mut self, destination: &mut Entities) {
        for reference in self.mob_references() {
            let actor = reference.actor(self);
            if matches!(actor, Some(Owner::Player(_))) {
                continue;
            }
            let id = reference.uuid(self);
            let local = if id.is_some() {
                destination.mobs.iter().position(|m| m.uuid == id && m.alive()).map(|i| {
                    if destination.mobs[i].uid == 0 {
                        destination.ensure_mob_ids();
                    }
                    Owner::Mob(destination.mobs[i].uid)
                })
            } else {
                None
            };
            if actor != local {
                reference.set(self, id, local);
            }
        }
    }
}
