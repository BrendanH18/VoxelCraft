//! v1.13 Track 5: what the entities tell the mods and ask them.
//!
//! Entities are added and taken away in hundreds of places, straight in
//! their lists, so `entity.spawned` and `entity.removed` come from comparing
//! the lists with what the mods were told last ([`Entities::tell_mods`]).
//! That is done only while a mod listens, around everything that brings
//! entities in or takes them out without their beginning or ending (chunks,
//! portals, a rider's vehicle), and at the end of each tick.

use glam::{DVec3, IVec3};
use rustc_hash::FxHashMap;
use serde_json::{Value, json};

use super::dragon::{self, Dragon};
use super::holder::Uuid;
use super::sculk_events::Sculk;
use super::targets::Key;
use super::trident::Owner;
use super::{Entities, EntityEvent, Mob, MobKind, PlayerId};
use crate::inventory::{Inventory, Stack};
use crate::mods::events::{Event, block_json, level_name, place_json, pos_json};
use crate::mods::hurt::{Gate, Told, Victim};
use crate::mods::{Mods, values::item_json};
use crate::world::block::Block;
use crate::world::terrain::Dimension;
use crate::world::vibration::{EntityRef, EventSource};

/// A new UUID. It comes from the system and not from the game's random
/// numbers, which a mod that listens must not disturb.
fn new_uuid() -> Uuid {
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let half = |salt: u64| {
        let mut h = std::hash::RandomState::new().build_hasher();
        h.write_u64(n);
        h.write_u64(salt);
        h.finish()
    };
    Uuid::random(half(1), half(2))
}

/// An entity the mods know of.
struct Known {
    /// What it was when `kind` was written, for a mob that turns into
    /// another where it stands.
    mob: Option<MobKind>,
    kind: String,
    pos: DVec3,
    round: u32,
}

/// The entities of a level the mods know of.
#[derive(Default)]
pub(super) struct Census {
    known: FxHashMap<Uuid, Known>,
    round: u32,
}

impl Mods {
    /// Whether anything mods hear names the mobs of a level.
    fn wants_mobs(&self) -> bool {
        const NAMING: [Event; 7] = [
            Event::EntitySpawned,
            Event::EntityRemoved,
            Event::PlayerDied,
            Event::ProjectileHit,
            Event::PlayerAttack,
            Event::EntityUsed,
            Event::Explosion,
        ];
        self.is_on() && (self.wants_hurt() || NAMING.iter().any(|&e| self.wants(e) || self.wants_before(e)))
    }
}

/// An entity's type as mods read it.
fn type_id(entities: &Entities, key: Key) -> String {
    if let Key::Mob(i) = key
        && let Some(id) = entities.mobs.get(i).and_then(Mob::custom_id)
    {
        return id.to_owned();
    }
    format!("minecraft:{}", entities.target_type(key))
}

impl Entities {
    /// The entity's UUID, given to it now if it has none; `None` for a key
    /// that names nothing.
    pub fn give_uuid(&mut self, key: Key) -> Option<Uuid> {
        let uuid = self.target_uuid_mut(key)?;
        if !uuid.is_some() {
            *uuid = new_uuid();
        }
        Some(*uuid)
    }

    /// Tells the mods which entities came and went since the last call.
    /// `loaded` says that they only came with or left with their chunk,
    /// their level or their rider. The first call of a level finds what was
    /// there before anybody listened.
    pub fn tell_mods(&mut self, loaded: bool) {
        if !self.mods.is_on() {
            return;
        }
        let level = self.dimension;
        self.sculk.mods = self.mods.wants(Event::ProjectileHit).then(|| (self.mods.clone(), level));
        if !self.mods.wants_mobs() {
            self.told = None;
            return;
        }
        if self.mods.wants_hurt() {
            for m in &mut self.mobs {
                m.meet_mods(&self.mods, level);
            }
            if let Some(d) = self.fight.as_mut().and_then(|f| f.dragon.as_mut()) {
                d.meet_mods(&self.mods, level);
            }
        }
        self.tell_mob_deaths();
        for i in 0..self.mobs.len() {
            self.give_uuid(Key::Mob(i));
        }
        self.give_uuid(Key::Dragon);
        let dragon = self.target_uuid(Key::Dragon).map(|uuid| (dragon::DRAGON_UID, uuid));
        // A mob gets its number in its first update.
        let mobs = self.mobs.iter().filter(|m| m.uid != 0).map(|m| (m.uid, m.uuid));
        self.mods.set_mobs(level, mobs.chain(dragon));
        if self.mods.wants(Event::EntitySpawned) || self.mods.wants(Event::EntityRemoved) {
            self.compare_entities(level, loaded);
        } else {
            self.told = None;
        }
    }

    fn compare_entities(&mut self, level: Dimension, loaded: bool) {
        let first = self.told.is_none();
        let mut told = self.told.take().unwrap_or_default();
        told.round = told.round.wrapping_add(1);
        let keys: Vec<Key> = self.targets().collect();
        for key in keys {
            let Some(uuid) = self.give_uuid(key) else { continue };
            let Some(pos) = self.target_placement(key).map(|p| p.pos) else { continue };
            let mob = if let Key::Mob(i) = key { self.mobs.get(i).map(|m| m.kind) } else { None };
            if let Some(known) = told.known.get_mut(&uuid) {
                (known.pos, known.round) = (pos, told.round);
                if known.mob != mob {
                    (known.mob, known.kind) = (mob, type_id(self, key));
                }
                continue;
            }
            let known = Known { mob, kind: type_id(self, key), pos, round: told.round };
            self.mods.post(Event::EntitySpawned, || entity_fields(level, uuid, &known, loaded || first));
            told.known.insert(uuid, known);
        }
        let (mods, round) = (&self.mods, told.round);
        told.known.retain(|&uuid, known| {
            if known.round != round {
                mods.post(Event::EntityRemoved, || entity_fields(level, uuid, known, loaded));
            }
            known.round == round
        });
        self.told = Some(told);
    }

    /// Something that names an entity to the mods: its UUID and type.
    pub(crate) fn entity_json(&mut self, key: Key) -> (Value, Value) {
        let Some(uuid) = self.give_uuid(key) else { return (Value::Null, Value::Null) };
        (uuid.to_string().into(), type_id(self, key).into())
    }

    /// `entity.died` for the mobs that died since the last call, once each
    /// and before what they dropped is told of.
    pub(super) fn tell_mob_deaths(&mut self) {
        if !self.mods.wants(Event::EntityDied) {
            return;
        }
        for i in 0..self.mobs.len() {
            let m = &self.mobs[i];
            let told = m.death_told || m.gate.as_ref().is_some_and(|g| g.died);
            if m.dying.is_none() || m.health > 0.0 || told {
                continue;
            }
            self.tell_mob_death(m);
            if let Some(g) = &mut self.mobs[i].gate {
                g.died = true;
            }
        }
    }

    fn tell_mob_death(&self, m: &Mob) {
        self.mods.post(Event::EntityDied, || {
            let last = m.gate.as_ref().and_then(|g| g.last).or(m.last_cause.map(Told::from));
            let told = last.unwrap_or(Told::new("generic", None));
            // `getKillCredit`: a player who hit it shortly before it fell.
            let credit = || m.killed_by().map(|(p, _)| p).or(m.killer).map(Owner::Player);
            died_fields(&self.mods, self.dimension, m.victim(), told, told.by.or_else(credit))
        });
    }

    /// `entity.died` for the End fight's dragon.
    pub(super) fn tell_dragon_death(&self, d: &Dragon) {
        self.mods.post(Event::EntityDied, || {
            let told = d.gate.as_ref().and_then(|g| g.last).unwrap_or(Told::new("generic", None));
            let killer = d.slain.and_then(|(by, credit)| by.or(credit)).map(Owner::Player);
            died_fields(&self.mods, self.dimension, d.victim(), told, told.by.or(killer))
        });
    }

    /// Whether anybody listens to items being picked up.
    fn wants_pickups(mods: &Mods) -> bool {
        mods.wants(Event::ItemPickedUp) || mods.wants_before(Event::ItemPickedUp)
    }

    /// Asks the mods about every item player `id` at `feet` is about to take
    /// into `inventory` (what fits of it), and holds the refused ones back
    /// until [`Entities::release_refused_items`]. Returns whether any is.
    pub fn refuse_pickups(&mut self, id: PlayerId, feet: DVec3, inventory: &Inventory) -> bool {
        if !self.mods.wants_before(Event::ItemPickedUp) {
            return false;
        }
        let (mut room, mut any) = (inventory.clone(), false);
        for item in &mut self.items {
            if item.pickup_delay > 0.0 || !item.touches_player(feet) || item.owner.is_some_and(|o| o != id) {
                continue;
            }
            let before = room.clone();
            let fits = item.stack.count - room.add_stack(item.stack);
            if fits == 0 {
                continue;
            }
            if !item.uuid.is_some() {
                item.uuid = new_uuid();
            }
            let lying = PickUp { stack: Stack { count: fits, ..item.stack }, uuid: item.uuid, pos: item.pos };
            if self.mods.ask(Event::ItemPickedUp, || lying.fields(&self.mods, self.dimension, id)) {
                (item.pickup_delay, room, any) = (REFUSED, before, true);
            }
        }
        any
    }

    pub fn release_refused_items(&mut self) {
        for item in self.items.iter_mut().filter(|i| i.pickup_delay == REFUSED) {
            item.pickup_delay = 0.0;
        }
    }

    /// Player `id` took `count` of a dropped item.
    pub(super) fn tell_pickup(mods: &Mods, level: Dimension, id: PlayerId, item: &mut super::ItemEntity, count: u8) {
        if !mods.wants(Event::ItemPickedUp) {
            return;
        }
        if !item.uuid.is_some() {
            item.uuid = new_uuid();
        }
        let lying = PickUp { stack: Stack { count, ..item.stack }, uuid: item.uuid, pos: item.pos };
        mods.post(Event::ItemPickedUp, || lying.fields(mods, level, id));
    }

    /// [`Entities::collect_tridents`] into `inventory`, as far as the mods
    /// let player `id` have them.
    pub fn take_tridents(
        &mut self,
        id: PlayerId,
        feet: DVec3,
        shape: crate::physics::Shape,
        creative: bool,
        inventory: &mut Inventory,
    ) -> bool {
        if !Self::wants_pickups(&self.mods) {
            return self.collect_tridents(id, feet, shape, creative, |stack| inventory.add_stack(stack) == 0);
        }
        let (mods, level) = (self.mods.clone(), self.dimension);
        let _by = mods.acting_player(id);
        for t in self.tridents.iter_mut().filter(|t| !t.uuid.is_some()) {
            t.uuid = new_uuid();
        }
        self.collect_tridents_by(id, feet, shape, creative, |t, stack| {
            let lying = PickUp { stack, uuid: t.uuid, pos: t.pos };
            take_projectile(&mods, level, id, &lying, inventory)
        })
    }

    /// [`Entities::collect_arrow_stacks`] for player `id` with `inventory`,
    /// as far as the mods let them. An arrow that finds no room falls to the
    /// ground as an item, which isn't picking it up.
    pub fn take_arrow_stacks(&mut self, id: PlayerId, feet: DVec3, inventory: &Inventory) -> Vec<Stack> {
        if !Self::wants_pickups(&self.mods) {
            return self.collect_arrow_stacks(feet);
        }
        let (mods, level, mut room) = (self.mods.clone(), self.dimension, inventory.clone());
        let _by = mods.acting_player(id);
        for a in self.arrows.iter_mut().filter(|a| !a.uuid.is_some()) {
            a.uuid = new_uuid();
        }
        self.collect_arrows_by(feet, |a, stack| {
            let lying = PickUp { stack, uuid: a.uuid, pos: a.pos };
            if room.clone().add_stack(stack) > 0 {
                return !mods.ask(Event::ItemPickedUp, || lying.fields(&mods, level, id));
            }
            take_projectile(&mods, level, id, &lying, &mut room)
        })
    }
}

/// The pick-up delay of an item a mod just refused a player: it holds the
/// item back for the rest of that player's turn.
const REFUSED: f32 = f32::MIN_POSITIVE;

/// Puts an arrow or a trident that fits into `inventory`, unless a mod says
/// no. Returns whether it is there now.
fn take_projectile(mods: &Mods, level: Dimension, id: PlayerId, lying: &PickUp, inventory: &mut Inventory) -> bool {
    if inventory.clone().add_stack(lying.stack) > 0 || mods.ask(Event::ItemPickedUp, || lying.fields(mods, level, id)) {
        return false;
    }
    inventory.add_stack(lying.stack);
    mods.post(Event::ItemPickedUp, || lying.fields(mods, level, id));
    true
}

/// An item that lies in the world, or a projectile that turns into one.
struct PickUp {
    stack: Stack,
    uuid: Uuid,
    pos: DVec3,
}

impl PickUp {
    fn fields(&self, mods: &Mods, level: Dimension, id: PlayerId) -> Value {
        json!({
            "level": level_name(level),
            "pos": place_json(self.pos),
            "player": mods.player_json(id),
            "item": item_json(Some(&self.stack)),
            "entity": self.uuid.to_string(),
        })
    }
}

fn entity_fields(level: Dimension, uuid: Uuid, known: &Known, loaded: bool) -> Value {
    json!({
        "level": level_name(level),
        "pos": place_json(known.pos),
        "entity": uuid.to_string(),
        "type": known.kind,
        "loaded": loaded,
    })
}

/// The fields of `entity.died`.
pub(crate) fn died_fields(mods: &Mods, level: Dimension, victim: Victim, told: Told, killer: Option<Owner>) -> Value {
    json!({
        "level": level_name(level),
        "pos": place_json(victim.pos),
        "entity": victim.uuid,
        "type": victim.kind,
        "cause": format!("minecraft:{}", told.cause),
        "killer": mods.owner_json(level, killer),
    })
}

/// What being hit changed before the hit itself: a potion or a burning
/// arrow names its thrower first.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Unhurt {
    player_hit_left: f32,
    hurt_by: Option<(super::mob::goals::Foe, u32)>,
    hurt_by_mob_ticks: u32,
    last_player: Option<PlayerId>,
}

/// A mob's way to the mods: the [`Gate`] and what it knew before the hit.
#[derive(Clone, Debug)]
pub(crate) struct MobGate {
    gate: Gate,
    unhurt: Option<Unhurt>,
    /// The last hit that landed, for its death.
    pub last: Option<Told>,
    /// Its death was told.
    died: bool,
}

impl MobGate {
    fn meet(slot: &mut Option<Box<MobGate>>, mods: &Mods, level: Dimension) {
        if slot.as_ref().is_none_or(|g| g.gate.level() != level) {
            *slot = Some(Box::new(MobGate { gate: Gate::new(mods, level), unhurt: None, last: None, died: false }));
        }
    }
}

impl Mob {
    /// Lets the mob ask and tell the mods about its hits, while one listens.
    pub(super) fn meet_mods(&mut self, mods: &Mods, level: Dimension) {
        if !mods.wants_hurt() {
            return;
        }
        if !self.uuid.is_some() {
            self.uuid = new_uuid();
        }
        MobGate::meet(&mut self.gate, mods, level);
    }

    /// `/kill`: it can't be refused, and it is what the mob dies of.
    pub(super) fn note_kill(&mut self, mods: &Mods, level: Dimension) {
        self.meet_mods(mods, level);
        self.end_hit();
        if let Some(g) = &mut self.gate {
            g.last = Some(Told::new("generic_kill", None));
        }
    }

    /// Says what the next hit is, for code that hurts a mob without a
    /// damage type of its own or looks first whether the hit would land.
    #[inline]
    pub(super) fn expect_hit(&mut self, cause: &'static str, by: Option<Owner>) {
        if let Some(g) = &mut self.gate {
            g.gate.expected = Some(Told::new(cause, by));
        }
    }

    /// [`Mob::expect_hit`] with the strength the hit will have.
    #[inline]
    pub(super) fn expect_hit_of(&mut self, amount: f32, cause: &'static str, by: Option<Owner>) {
        if let Some(g) = &mut self.gate {
            g.gate.expected = Some(Told { amount: Some(amount), ..Told::new(cause, by) });
        }
    }

    fn victim(&self) -> Victim {
        let kind = match self.custom_id() {
            Some(id) => id.to_owned(),
            None => format!("minecraft:{}", super::draw_distance::java_name(self.kind)),
        };
        Victim { uuid: self.uuid.to_string(), kind, pos: self.pos }
    }

    /// The hit being dealt, from all that is known of it.
    pub(super) fn hit_told(&self, attacked: bool) -> Told {
        if let Some(told) = self.gate.as_ref().and_then(|g| g.gate.expected) {
            return told;
        }
        let of_cause = self.hit_cause.map(Told::from);
        let player = self.hit_player.map(Owner::Player);
        let striker = self.striker.as_ref();
        let cause = of_cause.map(|t| t.cause).or(self.blow.map(|b| b.damage)).or(striker.map(|s| s.damage)).unwrap_or(
            match (player, attacked) {
                (Some(_), _) => "player_attack",
                (None, true) => "mob_attack",
                (None, false) => "generic",
            },
        );
        let by = of_cause.and_then(|t| t.by).or(player).or(striker.and_then(|s| s.attacker));
        Told::new(cause, by)
    }

    /// Whether a mod refuses a hit of `amount` that would land.
    #[inline]
    pub(super) fn mods_refuse_hit(&self, amount: f32, attacked: bool) -> bool {
        self.gate.as_ref().is_some_and(|g| g.gate.refuses(amount, self.hit_told(attacked), || self.victim()))
    }

    /// Whether the hit of `amount` being dealt doesn't land. One that a mod
    /// refused leaves nothing behind of what its attacker already changed.
    pub(super) fn turns_hit_away(&mut self, amount: f32, attacked: bool) -> bool {
        let lands = !self.refuses_hit_itself(amount);
        if lands && !self.mods_refuse_hit(amount, attacked) {
            return false;
        }
        if lands {
            self.forget_refused_hit();
        }
        self.end_hit();
        true
    }

    /// Whether a mod refuses a hit that would land, asked by code that does
    /// more than the hit before it deals it. What it answers holds for the
    /// hit that follows.
    pub(super) fn refused_by_mods(&mut self, amount: f32, cause: &'static str, by: Option<Owner>) -> bool {
        if self.gate.is_none() || self.refuses_hit_itself(amount) {
            return false;
        }
        self.expect_hit(cause, by);
        self.mods_refuse_hit(amount, true) && self.turns_hit_away(amount, true)
    }

    /// Notes what a hit's attacker changes before the hit itself.
    #[inline]
    pub(super) fn note_unhurt(&mut self) {
        if self.gate.is_none() {
            return;
        }
        let last_player = self.illager.as_ref().and_then(|s| s.raider.last_player);
        let unhurt = Unhurt {
            player_hit_left: self.player_hit_left,
            hurt_by: self.hurt_by,
            hurt_by_mob_ticks: self.hurt_by_mob_ticks,
            last_player,
        };
        if let Some(g) = &mut self.gate {
            g.unhurt.get_or_insert(unhurt);
        }
    }

    fn forget_refused_hit(&mut self) {
        (self.hit_player, self.striker, self.hit_cause) = (None, None, None);
        let Some(u) = self.gate.as_mut().and_then(|g| g.unhurt.take()) else { return };
        self.player_hit_left = u.player_hit_left;
        self.hurt_by = u.hurt_by;
        self.hurt_by_mob_ticks = u.hurt_by_mob_ticks;
        if let Some(s) = &mut self.illager {
            s.raider.last_player = u.last_player;
        }
    }

    /// A new tick, or the hit is over.
    #[inline]
    pub(super) fn end_hit(&mut self) {
        if let Some(g) = &mut self.gate {
            (g.gate.expected, g.unhurt) = (None, None);
        }
    }

    /// A hit landed: `amount` before armour, `dealt` what it took.
    pub(super) fn tell_hit(&mut self, told: Told, amount: f32, dealt: f32) {
        self.end_hit();
        if let Some(g) = &mut self.gate {
            g.last = Some(told);
        }
        if let Some(g) = &self.gate {
            g.gate.landed(told.amount.unwrap_or(amount), dealt, told, || self.victim());
        }
    }
}

impl Dragon {
    pub(super) fn meet_mods(&mut self, mods: &Mods, level: Dimension) {
        if !self.uuid.is_some() {
            self.uuid = new_uuid();
        }
        MobGate::meet(&mut self.gate, mods, level);
    }

    fn victim(&self) -> Victim {
        Victim { uuid: self.uuid.to_string(), kind: "minecraft:ender_dragon".into(), pos: self.pos }
    }

    pub(super) fn note_kill(&mut self) {
        if let Some(g) = &mut self.gate {
            g.last = Some(Told::new("generic_kill", None));
        }
    }

    fn told(blow: dragon::Blow) -> Told {
        Told::new(blow.cause, blow.by.map(Owner::Player))
    }

    /// Whether a mod refuses `blow`, which would hurt the dragon.
    pub(super) fn mods_refuse_blow(&self, blow: dragon::Blow) -> bool {
        self.gate.as_ref().is_some_and(|g| g.gate.refuses(blow.damage, Self::told(blow), || self.victim()))
    }

    /// `blow` took `dealt` from the dragon.
    pub(super) fn tell_blow(&mut self, blow: dragon::Blow, dealt: f32) {
        if let Some(g) = &mut self.gate {
            g.last = Some(Self::told(blow));
        }
        if let Some(g) = &self.gate {
            g.gate.landed(blow.damage, dealt, Self::told(blow), || self.victim());
        }
    }
}

impl EntityEvent {
    fn on(self, who: Option<Owner>) -> EntityEvent {
        match self {
            EntityEvent::ProjectileLanded { pos, .. } => EntityEvent::ProjectileLanded { pos, on: who },
            other => other,
        }
    }

    /// Names the mob a projectile landed on. One without a number yet has
    /// no name.
    pub(super) fn on_mob(self, m: &Mob) -> EntityEvent {
        self.on((m.uid != 0).then_some(Owner::Mob(m.uid)))
    }

    pub(super) fn on_player(self, id: PlayerId) -> EntityEvent {
        self.on(Some(Owner::Player(id)))
    }

    pub(super) fn on_boss(self, hit: dragon::Hit) -> EntityEvent {
        self.on(matches!(hit, dragon::Hit::Dragon(_)).then_some(dragon::DRAGON_OWNER))
    }
}

impl Sculk {
    /// Which projectile moves now, for [`Sculk::tell_hit`].
    #[inline]
    pub(super) fn flies(&mut self, kind: &'static str, uuid: Uuid) {
        (self.flying, self.met) = ((kind, uuid), None);
    }

    /// The UUID of a projectile that has one in Java too, given to it now if
    /// the mods will want it.
    #[inline]
    pub(super) fn name_projectile(&self, uuid: &mut Uuid) -> Uuid {
        if self.mods.is_some() && !uuid.is_some() {
            *uuid = new_uuid();
        }
        *uuid
    }

    /// Keeps which block the projectile in flight met, from the events of
    /// its update.
    #[inline]
    pub(super) fn note_block_met(&mut self, events: &[EntityEvent], from: usize) {
        if self.mods.is_some() {
            self.met = events.iter().skip(from).rev().find_map(|e| match e {
                EntityEvent::ProjectileBlockHit { cell, pos, .. } => Some((*cell, *pos)),
                _ => None,
            });
        }
    }

    /// `projectile.hit` for one that ended at `pos`, on the way `heading`.
    /// `struck` is the block the vibration names, if it found one.
    #[inline]
    pub(super) fn tell_landing<W: crate::physics::BlockSource + ?Sized>(
        &mut self,
        world: &W,
        pos: DVec3,
        heading: DVec3,
        struck: Option<(IVec3, Block)>,
        source: EventSource,
    ) {
        if self.mods.is_none() {
            return;
        }
        let there = |c: IVec3| world.block(c).map(|b| (c, b));
        if let Some((cell, at)) = self.met.take() {
            return self.tell_hit(at, there(cell), None, source);
        }
        // Most stop short of the block they were about to enter.
        let step = heading.normalize_or_zero() * 0.1;
        let ahead = || {
            let cells = (1..=10).map(|i| (pos + step * f64::from(i)).floor().as_ivec3());
            cells.filter_map(there).find(|(_, b)| b.stops_flight())
        };
        self.tell_hit(pos, struck.or_else(ahead), None, source);
    }

    /// `projectile.hit`: the projectile in flight met a block, or an entity.
    #[inline]
    pub(super) fn tell_hit(
        &self,
        pos: DVec3,
        block: Option<(IVec3, Block)>,
        entity: Option<Owner>,
        source: EventSource,
    ) {
        let Some((mods, level)) = &self.mods else { return };
        mods.post(Event::ProjectileHit, || {
            let (kind, uuid) = self.flying;
            let owner = source.projectile_owner.or(source.entity).map(|e| match e {
                EntityRef::Player(id) => Owner::Player(id),
                EntityRef::Mob(uid) => Owner::Mob(uid),
            });
            json!({
                "level": level_name(*level),
                "pos": place_json(pos),
                "projectile": if uuid.is_some() { uuid.to_string().into() } else { Value::Null },
                "type": format!("minecraft:{kind}"),
                "owner": mods.owner_json(*level, owner),
                "block": block.map(|(_, b)| block_json(b)),
                "block_pos": block.map(|(cell, _)| pos_json(cell)),
                "entity": mods.owner_json(*level, entity),
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_uuids_are_all_different_and_look_like_javas() {
        let mut seen = std::collections::HashSet::new();
        for _ in 0..10_000 {
            let u = new_uuid();
            assert!(seen.insert(u));
            assert_eq!((u.0 >> 76) & 0xF, 4, "version 4");
            assert_eq!((u.0 >> 62) & 0b11, 0b10, "the IETF variant");
        }
    }

    #[test]
    fn the_dragon_can_be_spared_and_its_hits_and_death_are_told() {
        use crate::entity::dragon::{Blow, Fight, Hit, Part};
        use crate::mods::tests::{Folder, heard, support::recorder};
        for refused in [false, true] {
            let f = Folder::new(if refused { "dragon-spared" } else { "dragon-hurt" });
            let events = json!({"events": ["before.entity.hurt", "entity.hurt", "entity.died"]});
            f.code("recorder", &recorder(events, if refused { r#"{"cancel":true}"# } else { "" }));
            let mods = f.start();
            mods.set_players(std::iter::once((PlayerId::HOST, "Ann", Dimension::End)));
            let mut e = Entities::new(5);
            (e.mods, e.dimension) = (mods.clone(), Dimension::End);
            e.fight = Some(Fight::new(&crate::world::end::EndGen::new(7)));
            e.tell_mods(false);
            let health = |e: &Entities| e.fight.as_ref().unwrap().dragon.as_ref().unwrap().health;
            let before = health(&e);
            let blow = Blow { by: Some(PlayerId::HOST), ..Blow::melee(12.0) };
            assert_eq!(e.fight.as_mut().unwrap().strike(Hit::Dragon(Part::Head), blow), !refused);
            mods.deliver(None);
            let told = heard(&mods, "recorder");
            assert_eq!(
                (&told[0]["event"], &told[0]["type"], &told[0]["cause"], &told[0]["amount"], &told[0]["level"]),
                (
                    &json!("before.entity.hurt"),
                    &json!("minecraft:ender_dragon"),
                    &json!("minecraft:player_attack"),
                    &json!(12.0),
                    &json!("minecraft:the_end")
                )
            );
            assert_eq!(told[0]["attacker"], mods.player_json(PlayerId::HOST));
            if refused {
                assert_eq!((told.len(), health(&e)), (1, before));
                continue;
            }
            assert_eq!(told[1]["event"], "entity.hurt");
            assert_eq!(told[1]["dealt"].as_f64(), Some(f64::from(before - health(&e))));
            assert!(e.kill_target(Key::Dragon));
            e.count_kills();
            e.count_kills();
            mods.deliver(None);
            let told = heard(&mods, "recorder").split_off(2);
            assert_eq!(told.len(), 1, "{told:?}");
            assert_eq!(
                (&told[0]["event"], &told[0]["cause"]),
                (&json!("entity.died"), &json!("minecraft:generic_kill"))
            );
        }
    }

    /// Twenty seconds of fights and shots on flat ground, written down.
    fn play(mods: Option<&Mods>) -> Vec<String> {
        use crate::entity::{Arrow, Ctx, Target};
        let world = crate::physics::test_util::Grid::flat(10);
        let mut e = Entities::new(11);
        if let Some(mods) = mods {
            e.mods = mods.clone();
            let host = (PlayerId::HOST, "Ann", Dimension::Overworld);
            mods.set_players(std::iter::once(host));
        }
        let at = |x: f64, z: f64| DVec3::new(x + 0.5, 11.0, z + 0.5);
        for i in 0..6 {
            let x = f64::from(i) * 2.0;
            e.spawn(MobKind::Zombie, at(x, 6.0));
            e.spawn(MobKind::Skeleton, at(x, 9.0));
            e.spawn(MobKind::Villager, at(x, 3.0));
            e.spawn(MobKind::Chicken, at(x, 1.0));
        }
        e.spawn(MobKind::IronGolem, at(5.0, 5.0));
        e.prime_tnt(IVec3::new(5, 11, 12), false, None);
        let ctx = Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::DAY,
            players: vec![Target::new(PlayerId::HOST, at(3.0, -4.0), false)],
            daylight: 0.0,
            spawning: false,
            raining: false,
            dimension: Dimension::Overworld,
        };
        let mut log = Vec::new();
        for tick in 0..400 {
            if tick % 40 == 0 {
                e.arrows.push(Arrow::shot(at(0.0, 1.0), DVec3::X, 1.0, true));
                e.throw(Stack::new(crate::item::Item::BONE, 2), at(3.0, 3.0), DVec3::X);
            }
            let events = e.update(0.05, &world, &ctx);
            e.tell_mods(false);
            log.push(format!("{events:?}"));
        }
        log.extend(e.mobs.iter().map(|m| format!("{:?} {} {} {} {}", m.kind, m.pos, m.vel, m.health, m.yaw)));
        log.extend(e.items.iter().map(|i| format!("{:?} {} {}", i.stack, i.pos, i.age)));
        log.push(format!("{:?} {}", e.arrows.iter().map(|a| a.pos).collect::<Vec<_>>(), e.rng.range(0.0, 1.0)));
        log
    }

    #[test]
    fn a_mod_that_only_listens_changes_nothing() {
        use crate::mods::tests::support::recorder;
        let all: Vec<String> = Event::ALL
            .iter()
            .filter(|e| **e != Event::Timer && e.heard_by(crate::mods::Side::Server))
            .flat_map(|e| [Some(e.name().to_owned()), e.has_before().then(|| format!("before.{}", e.name()))])
            .flatten()
            .collect();
        let f = crate::mods::tests::Folder::new("only-listens");
        f.code("recorder", &recorder(json!({"events": all, "blocks": ["minecraft:stone"]}), ""));
        let mods = f.start();
        assert!(mods.is_running("recorder") && mods.wants_hurt());
        let (without, with) = (play(None), play(Some(&mods)));
        for (i, (a, b)) in without.iter().zip(&with).enumerate() {
            assert_eq!(a, b, "line {i}");
        }
        assert_eq!(without.len(), with.len());
        mods.deliver(None);
        let heard = crate::mods::tests::heard(&mods, "recorder");
        for name in
            ["entity.spawned", "entity.removed", "before.entity.hurt", "entity.hurt", "entity.died", "projectile.hit"]
        {
            assert!(heard.iter().any(|e| e["event"] == name), "{name} was heard");
        }
    }
}
