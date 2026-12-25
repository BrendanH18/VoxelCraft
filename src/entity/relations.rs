//! v1.6 Track 2: the relations `/execute on` follows from one entity to
//! others (Java 26.3 `ExecuteCommand.createRelationOperations`): its
//! vehicle, passengers and controlling passenger, the holder of its lead,
//! its owner, where it came from, its target and its last attacker.
//!
//! Java asks each entity through an interface (`OwnableEntity`,
//! `Leashable`, `Targeting`, `Attackable`, `TraceableEntity`); here each
//! answer comes from the state the engine keeps for that kind. What the
//! engine doesn't keep has no answer, as listed in the v1.6 Track 2 record.

use super::leash::Leash;
use super::mob::goals::Foe;
use super::mounts::MOB_VEHICLE;
use super::passing::Passing;
use super::targets::Key;
use super::trident::Owner;
use super::{Entities, Mob, PlayerId};

mod references;
pub(crate) use references::Reference;
pub(super) use references::RemovedMobs;

/// `/execute on`'s relations, as Java names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Attacker,
    Controller,
    Leasher,
    Origin,
    Owner,
    Passengers,
    Target,
    Vehicle,
}

impl Relation {
    pub const ALL: [Relation; 8] = [
        Relation::Attacker,
        Relation::Controller,
        Relation::Leasher,
        Relation::Origin,
        Relation::Owner,
        Relation::Passengers,
        Relation::Target,
        Relation::Vehicle,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Relation::Attacker => "attacker",
            Relation::Controller => "controller",
            Relation::Leasher => "leasher",
            Relation::Origin => "origin",
            Relation::Owner => "owner",
            Relation::Passengers => "passengers",
            Relation::Target => "target",
            Relation::Vehicle => "vehicle",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.name() == name)
    }
}

/// An entity a relation leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Related {
    Player(PlayerId),
    /// The player named by a saved interaction, if present in that level.
    Profile(super::holder::Uuid),
    Entity(Key),
}

/// `LivingEntity.lastHurtByMob`'s memory (`getLastHurtByMob` forgets it
/// after 100 ticks).
const HURT_BY_MEMORY: u32 = 100;

impl Entities {
    /// `TraceableEntity.getOwner`. NBT and `execute on origin` refer to the
    /// same actor, including a stack's thrower rather than its pickup owner.
    fn origin(&self, key: Key) -> Option<Owner> {
        use super::projectile::owner_of;
        let mob = |id| (id != 0).then_some(Owner::Mob(id));
        match key {
            Key::Arrow(i) => owner_of(self.arrows[i].owner, self.arrows[i].shooter),
            Key::Trident(i) => self.tridents[i].owner,
            Key::Tnt(i) => self.tnt[i].owner,
            Key::Item(i) => self.items[i].thrower,
            Key::Passing(Passing::Thrown(i)) => owner_of(self.thrown[i].owner, self.thrown[i].shooter),
            Key::Passing(Passing::Fireball(i)) => self.fireballs[i].owner,
            Key::Passing(Passing::Potion(i)) => owner_of(self.potions[i].owner, self.potions[i].thrower),
            Key::Passing(Passing::Pearl(i)) => self.pearls[i].owner.map(Owner::Player),
            Key::Passing(Passing::Rocket(i)) => owner_of(self.fireworks[i].owner, self.fireworks[i].shooter),
            Key::Passing(Passing::Fangs(i)) => mob(self.fangs[i].owner),
            Key::Passing(Passing::Bullet(i)) => mob(self.shulker_bullets[i].owner),
            Key::Passing(Passing::Skull(i)) => self.wither_skulls[i].owner.map(Owner::Mob),
            Key::Passing(Passing::Cloud(i)) => self.clouds[i].owner.map(Owner::Player),
            _ => None,
        }
    }

    fn set_origin(&mut self, key: Key, origin: Option<Owner>) {
        use super::saved_projectiles::{mob_of, player_of};
        let (player, mob) = (player_of(origin), mob_of(origin));
        match key {
            Key::Arrow(i) => {
                let a = &mut self.arrows[i];
                (a.owner, a.shooter, a.from_player) = (player, mob, player.is_some());
            }
            Key::Trident(i) => self.tridents[i].owner = origin,
            Key::Tnt(i) => self.tnt[i].owner = origin,
            Key::Item(i) => self.items[i].thrower = origin,
            Key::Passing(Passing::Thrown(i)) => {
                let t = &mut self.thrown[i];
                (t.owner, t.shooter) = (player, mob);
            }
            Key::Passing(Passing::Fireball(i)) => self.fireballs[i].owner = origin,
            Key::Passing(Passing::Potion(i)) => {
                let p = &mut self.potions[i];
                (p.owner, p.thrower) = (player, mob);
            }
            Key::Passing(Passing::Pearl(i)) => self.pearls[i].owner = player,
            Key::Passing(Passing::Rocket(i)) => {
                let r = &mut self.fireworks[i];
                (r.owner, r.shooter) = (player, mob);
            }
            Key::Passing(Passing::Fangs(i)) => self.fangs[i].owner = mob.unwrap_or(0),
            Key::Passing(Passing::Bullet(i)) => self.shulker_bullets[i].owner = mob.unwrap_or(0),
            Key::Passing(Passing::Skull(i)) => self.wither_skulls[i].owner = mob,
            Key::Passing(Passing::Cloud(i)) => self.clouds[i].owner = player,
            _ => {}
        }
    }

    /// The loaded mob with this uid.
    fn mob_by_uid(&self, uid: u32) -> Option<Key> {
        self.mobs.iter().position(|m| m.uid == uid && m.alive()).map(Key::Mob)
    }

    /// The entity a vehicle id names: a cart or boat by its id, or a mob
    /// by its uid with [`MOB_VEHICLE`] set.
    pub fn vehicle_key(&self, vehicle: u32) -> Option<Key> {
        if vehicle & MOB_VEHICLE != 0 {
            self.mob_by_uid(vehicle & !MOB_VEHICLE)
        } else {
            self.minecarts.iter().position(|c| c.id == vehicle).map(Key::Cart)
        }
    }

    fn related_foe(&self, foe: Foe) -> Option<Related> {
        match foe {
            Foe::Player(id) => Some(Related::Player(id)),
            Foe::Mob(uid) => self.mob_by_uid(uid).map(Related::Entity),
        }
    }

    fn owner(&self, owner: Owner) -> Option<Related> {
        match owner {
            Owner::Player(id) => Some(Related::Player(id)),
            // TraceableEntity.getOwner rejects removed entities. A dying
            // shooter is still the origin until its death animation ends.
            Owner::Mob(0) => None,
            Owner::Mob(uid) => self.mobs.iter().position(|m| m.uid == uid).map(|i| Related::Entity(Key::Mob(i))),
        }
    }

    fn leasher(&self, leash: Option<Leash>) -> Option<Related> {
        match leash? {
            Leash::Player(id) => Some(Related::Player(id)),
            Leash::Mob(uid) => self.mob_by_uid(uid).map(Related::Entity),
            Leash::Boat(id) => self.vehicle_key(id).map(Related::Entity),
            // The knot on a fence is no entity here.
            Leash::Fence(_) => None,
        }
    }

    /// `Entity.getPassengers`, the first being the one in front.
    fn passengers(&self, key: Key) -> Vec<Related> {
        let (players, id): (Vec<PlayerId>, u32) = match key {
            Key::Mob(i) => {
                let m = &self.mobs[i];
                (m.player_riders().collect(), MOB_VEHICLE | m.uid)
            }
            Key::Cart(i) => {
                let c = &self.minecarts[i];
                ([c.rider, c.second_rider].into_iter().flatten().collect(), c.id)
            }
            _ => return Vec::new(),
        };
        let mobs = self.mobs.iter().enumerate().filter(|(_, m)| m.alive() && m.riding == Some(id));
        players.into_iter().map(Related::Player).chain(mobs.map(|(i, _)| Related::Entity(Key::Mob(i)))).collect()
    }

    /// `Entity.getControllingPassenger`.
    fn controller(&self, key: Key) -> Option<Related> {
        let first = self.passengers(key).into_iter().next()?;
        match key {
            // `AbstractHorse`, `Pig`, `Strider`, `HappyGhast` and the
            // nautili: a player in the saddle who can steer.
            Key::Mob(i) => match (&self.mobs[i].mount, first) {
                (Some(s), Related::Player(_)) => s.controlled().then_some(first),
                // `Mob.getControllingPassenger`: a mob riding in front.
                (_, Related::Entity(Key::Mob(_))) => Some(first),
                _ => None,
            },
            // `AbstractBoat`: any living passenger in front. Minecarts
            // have none.
            Key::Cart(i) => self.minecarts[i].kind.boat().map(|_| first),
            _ => None,
        }
    }

    /// `Targeting.getTarget` for the kinds that keep one.
    fn mob_target(m: &Mob) -> Option<Foe> {
        use super::mob::JavaGoals;
        if let Some(t) = m.hostile_target() {
            return Some(t);
        }
        if let Some(t) = m.goals.wolf.as_ref().and_then(|w| w.target) {
            return Some(t);
        }
        if let Some(t) = m.goals.llama.as_ref().and_then(|l| l.target) {
            return Some(t);
        }
        if let Some(JavaGoals::Bee(b)) = m.java_goals.as_deref()
            && let Some(t) = b.target
        {
            return Some(t);
        }
        m.chase_target.map(Foe::Player)
    }

    /// What `rel` leads to from the entity `key` (an empty list when it
    /// leads nowhere).
    pub fn related(&self, key: Key, rel: Relation) -> Vec<Related> {
        let one = |r: Option<Related>| r.into_iter().collect();
        match rel {
            Relation::Passengers => self.passengers(key),
            Relation::Controller => one(self.controller(key)),
            Relation::Vehicle => match key {
                Key::Mob(i) => one(self.mobs[i].riding.and_then(|v| self.vehicle_key(v)).map(Related::Entity)),
                _ => Vec::new(),
            },
            Relation::Leasher => match key {
                Key::Mob(i) => one(self.leasher(self.mobs[i].leash)),
                Key::Cart(i) => one(self.leasher(self.minecarts[i].leash)),
                _ => Vec::new(),
            },
            // `OwnableEntity`: tamed animals and the horse family.
            Relation::Owner => match key {
                Key::Mob(i) => {
                    let m = &self.mobs[i];
                    let owner = m.animal.as_ref().and_then(|a| a.owner).or(m.mount.as_ref().and_then(|s| s.owner));
                    one(m
                        .mount
                        .as_ref()
                        .and_then(|s| s.owner_uuid)
                        .map(Related::Profile)
                        .or_else(|| owner.map(Related::Player)))
                }
                _ => Vec::new(),
            },
            Relation::Origin => one(self.origin(key).and_then(|o| self.owner(o))),
            Relation::Target => match key {
                Key::Mob(i) => one(Self::mob_target(&self.mobs[i]).and_then(|f| self.related_foe(f))),
                Key::Display(i) => {
                    one(self.displays[i].interaction().and_then(|e| e.interaction).map(|a| Related::Profile(a.player)))
                }
                _ => Vec::new(),
            },
            // `LivingEntity.getLastAttacker`: `getLastHurtByMob`.
            Relation::Attacker => match key {
                Key::Display(i) => {
                    one(self.displays[i].interaction().and_then(|e| e.attack).map(|a| Related::Profile(a.player)))
                }
                Key::Mob(i) => {
                    let m = &self.mobs[i];
                    let recent = m.hurt_by.filter(|_| m.hurt_by_mob_ticks <= HURT_BY_MEMORY);
                    one(recent.and_then(|(f, _)| self.related_foe(f)))
                }
                _ => Vec::new(),
            },
        }
    }

    /// What `rel` leads to from a player riding `vehicle`: only the vehicle
    /// (players carry no passengers, wear no lead and have no owner here).
    pub fn player_related(&self, vehicle: Option<u32>, rel: Relation) -> Vec<Related> {
        match rel {
            Relation::Vehicle => vehicle.and_then(|v| self.vehicle_key(v)).map(Related::Entity).into_iter().collect(),
            _ => Vec::new(),
        }
    }
}
