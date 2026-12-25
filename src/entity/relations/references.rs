//! Java 26.4.1 `EntityReference` keeps a UUID even when its entity is
//! unloaded. A mob uid is only a shortcut for the local simulation. It
//! must never be looked up against another level's list.

use rustc_hash::{FxHashMap, FxHashSet};

use super::{Entities, Key, Owner, Passing, PlayerId};
use crate::entity::holder::{Uuid, new_uuid};
use crate::world::World;

/// Mobs discarded in one pass. A conversion reuses a vehicle number, but
/// no projectile should follow that number to the replacement. Batch the
/// work so even a group converting together visits the live shots once.
#[derive(Default)]
#[must_use = "detach the old mob references before the shots tick"]
pub(in crate::entity) struct RemovedMobs(FxHashMap<u32, Uuid>);

impl RemovedMobs {
    pub(in crate::entity) fn record(&mut self, uid: u32, id: Uuid) {
        if uid != 0 {
            self.0.entry(uid).or_insert(id);
        }
    }

    pub(in crate::entity) fn detach(mut self, e: &mut Entities) {
        if self.0.is_empty() {
            return;
        }
        for reference in e.mob_references() {
            let Some(Owner::Mob(uid)) = reference.actor(e) else { continue };
            let Some(old) = self.0.get_mut(&uid) else { continue };
            let id = reference.uuid(e);
            // A saved UUID is authoritative. For numeric-only shots
            // allocate one identity for the departing mob, only if used.
            if !id.is_some() && !old.is_some() {
                *old = new_uuid();
            }
            reference.set(e, if id.is_some() { id } else { *old }, None);
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Reference {
    Origin(Key),
    BulletTarget(usize),
    Pickup(usize),
    // Mount NBT has a separate legacy-name codec. Only the live player
    // lookup is shared with the projectile and pickup paths.
    MountOwner(usize),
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
            Self::Origin(_) | Self::Pickup(_) | Self::MountOwner(_) => "Owner",
        }
    }

    pub(crate) fn actor(self, e: &Entities) -> Option<Owner> {
        match self {
            Self::Origin(key) => e.origin(key),
            Self::BulletTarget(i) => e.shulker_bullets[i].target_entity(),
            Self::Pickup(i) => e.items[i].owner.map(Owner::Player),
            Self::MountOwner(i) => e.mobs[i].mount.as_ref()?.owner.map(Owner::Player),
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
            Self::MountOwner(i) => e.mobs[i].mount.as_ref().and_then(|s| s.owner_uuid).unwrap_or_default(),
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
            Self::MountOwner(i) => {
                if let Some(mount) = &mut e.mobs[i].mount {
                    mount.owner = crate::entity::saved_projectiles::player_of(actor);
                }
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
    /// References that can point at either a player or a mob. Snapshot
    /// just the lengths so the caller can update them in place.
    fn shared_references(&self) -> impl Iterator<Item = Reference> + use<> {
        type List = (usize, fn(usize) -> Key);
        let lists: [List; 8] = [
            (self.arrows.len(), Key::Arrow),
            (self.tridents.len(), Key::Trident),
            (self.items.len(), Key::Item),
            (self.tnt.len(), Key::Tnt),
            (self.thrown.len(), |i| Key::Passing(Passing::Thrown(i))),
            (self.potions.len(), |i| Key::Passing(Passing::Potion(i))),
            (self.fireballs.len(), |i| Key::Passing(Passing::Fireball(i))),
            (self.fireworks.len(), |i| Key::Passing(Passing::Rocket(i))),
        ];
        lists
            .into_iter()
            .flat_map(|(len, key)| (0..len).map(key).map(Reference::Origin))
            .chain((0..self.shulker_bullets.len()).map(Reference::BulletTarget))
    }

    fn mob_references(&self) -> impl Iterator<Item = Reference> + use<> {
        self.shared_references()
            .chain((0..self.wither_skulls.len()).map(|i| Reference::Origin(Key::Passing(Passing::Skull(i)))))
            .chain((0..self.shulker_bullets.len()).map(|i| Reference::Origin(Key::Passing(Passing::Bullet(i)))))
            .chain((0..self.fangs.len()).map(|i| Reference::Origin(Key::Passing(Passing::Fangs(i)))))
    }

    /// The server supplies the players currently in loaded levels, including
    /// other dimensions. A UUID is authoritative even if the saved player
    /// number now belongs to someone else. Native bullet targets start
    /// with just a player number and need a UUID to survive level changes.
    pub fn refresh_player_references(&mut self, players: impl IntoIterator<Item = (Uuid, PlayerId)>) {
        let references = self
            .shared_references()
            .chain((0..self.items.len()).map(Reference::Pickup))
            .chain((0..self.mobs.len()).map(Reference::MountOwner))
            .chain((0..self.pearls.len()).map(|i| Reference::Origin(Key::Passing(Passing::Pearl(i)))))
            .chain((0..self.clouds.len()).map(|i| Reference::Origin(Key::Passing(Passing::Cloud(i)))));
        self.bind_players(references, players.into_iter());
    }

    /// ThrownTrident.playerTouch tests whether the owner is present. The
    /// other players can touch a trident before the level's entity tick.
    pub fn refresh_trident_owners(&mut self, players: impl Iterator<Item = (Uuid, PlayerId)>) {
        let tridents = (0..self.tridents.len()).map(|i| Reference::Origin(Key::Trident(i)));
        self.bind_players(tridents, players);
    }

    fn bind_players(
        &mut self,
        references: impl Iterator<Item = Reference>,
        players: impl Iterator<Item = (Uuid, PlayerId)>,
    ) {
        let by_uuid = std::cell::LazyCell::new(|| players.collect::<FxHashMap<_, _>>());
        let by_number =
            std::cell::LazyCell::new(|| by_uuid.iter().map(|(&id, &number)| (number, id)).collect::<FxHashMap<_, _>>());
        for reference in references {
            let id = reference.uuid(self);
            if !id.is_some() {
                if let Reference::BulletTarget(i) = reference
                    && let Some(Owner::Player(number)) = reference.actor(self)
                    && let Some(&id) = by_number.get(&number)
                {
                    self.shulker_bullets[i].target_uuid = id;
                }
                continue;
            }
            let actor = reference.actor(self);
            if matches!(actor, Some(Owner::Mob(_))) {
                continue;
            }
            let player = by_uuid.get(&id).copied().map(Owner::Player);
            if actor != player {
                reference.set(self, id, player);
            }
        }
    }

    /// The local entity list can change up until the bullet tick. Borrow
    /// only the rest of the loaded entities from the world and other levels.
    pub(in crate::entity) fn other_bullet_targets<'a>(
        world: &World,
        others: impl Iterator<Item = (&'a Entities, &'a World)>,
    ) -> impl Iterator<Item = Uuid> {
        world.falling_blocks().iter().map(|f| f.identity.uuid).chain(others.flat_map(|(e, w)| {
            e.command_targets(0)
                .filter_map(move |k| e.target_uuid(k))
                .chain(w.falling_blocks().iter().map(|f| f.identity.uuid))
        }))
    }

    /// Java 26.4.1 ShulkerBullet.tick forgets an unresolved Target on
    /// the first running tick. A remote entity or one the local steering
    /// code can't follow is still a valid target. Check all missing UUIDs
    /// together, visiting only live lists, and only when needed.
    pub(in crate::entity) fn forget_missing_bullet_targets<W: crate::entity::MobWorld + ?Sized>(
        &mut self,
        dt: f64,
        world: &W,
        others: &mut dyn Iterator<Item = Uuid>,
    ) {
        let unresolved = |b: &crate::entity::shulker::Bullet| {
            b.target_uuid.is_some() && b.target_entity().is_none() && b.will_tick(dt, world)
        };
        let mut missing =
            self.shulker_bullets.iter().filter(|b| unresolved(b)).map(|b| b.target_uuid).collect::<FxHashSet<_>>();
        if missing.is_empty() {
            return;
        }
        for id in self.command_targets(0).filter_map(|k| self.target_uuid(k)).chain(others) {
            if missing.remove(&id) && missing.is_empty() {
                return;
            }
        }
        for b in &mut self.shulker_bullets {
            if missing.contains(&b.target_uuid) && unresolved(b) {
                b.target_uuid = Uuid::default();
            }
        }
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

    /// A loaded mob can return under a new uid. EntityReference tests
    /// removal, not health. A dying owner is still present, and the
    /// bullet's steering separately checks whether a target is alive.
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
                    .filter(|(_, m)| m.uuid.is_some())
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
                destination.mobs.iter().position(|m| m.uuid == id).map(|i| {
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
