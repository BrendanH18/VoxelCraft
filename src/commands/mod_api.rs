//! v1.13 Track 6: the commands' own work for the mods' `world` and `entity`
//! operations (`src/mods/ops`): `/setblock`, `/fill`, `/data`, `/summon`,
//! `/teleport`, `/damage`, `/effect`, `/attribute`, `/tag` and `/ride`
//! without their parsing and without a word to anybody. What changes players'
//! screens goes out as [`Output`]s, as a command's does.
//!
//! The operations check the arguments. These functions take places that are
//! loaded and [`Target`]s that exist, and still refuse what the command
//! refuses.

use glam::{DVec3, IVec3};

pub(crate) use super::blocks::{BlockTest, FillMode};
pub(crate) use super::parse::Heightmap;
use super::{Output, Server, Target, block_nbt, blocks, data::Accessor, run};
use crate::agent::command::EffectChange;
use crate::entity::attributes::{Attributes, Def, Holder};
use crate::entity::custom::Summoned;
use crate::entity::item::ItemEntity;
use crate::entity::passing::Passing;
use crate::entity::relations::{Related, Relation};
use crate::entity::tags::Tags;
use crate::entity::targets::Key;
use crate::entity::trident::Owner;
use crate::inventory::Stack;
use crate::mods::limits;
use crate::nbt::Compound;
use crate::simulation::damage::DamageType;
use crate::world::World;
use crate::world::block::Block;
use crate::world::terrain::Dimension;

/// `ItemEntity.setNeverPickUp`'s delay.
pub(crate) const NEVER: i32 = 32_767;

/// How `/setblock` and `/fill` write.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Write {
    pub mode: FillMode,
    pub strict: bool,
}

/// What an attribute of an entity is.
pub(crate) struct AttributeView {
    pub value: f64,
    pub base: f64,
    pub default: f64,
}

/// Whether the terrain at `p`'s column and height is in.
pub(crate) fn is_loaded(world: &World, p: IVec3) -> bool {
    blocks::chunk_loaded(world, p)
}

/// Whether every chunk of the box is in.
pub(crate) fn box_loaded(world: &World, a: IVec3, b: IVec3) -> bool {
    blocks::area_loaded(world, a, b)
}

/// `Level.getHeight`: the y over the highest block `map` counts.
pub(crate) fn column_top(world: &World, map: Heightmap, cell: IVec3) -> i32 {
    run::column_top(world, map, cell)
}

/// Whether a block of this state can be placed with data.
pub(crate) fn takes_data(block: Block) -> bool {
    block_nbt::accepts_input(block)
}

/// Whether the entity type tag `tag` is one, and whether it holds `kind`.
pub(crate) fn knows_type_tag(tag: &str) -> bool {
    super::tags::known("entity_type", tag)
}

pub(crate) fn in_type_tag(tag: &str, kind: &str) -> bool {
    super::tags::tagged("entity_type", tag, kind)
}

impl Server<'_> {
    /// Runs a command's code as if it were the first of its line, and keeps
    /// its feedback to itself.
    fn quietly<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let spent = std::mem::replace(&mut self.spent, 0);
        let silent = std::mem::replace(&mut self.exec.silent, true);
        let r = f(self);
        (self.spent, self.exec.silent) = (spent, silent);
        r
    }

    // ---- Blocks ---------------------------------------------------------------

    /// `/setblock`: whether anything changed.
    pub(crate) fn mod_set_block(
        &mut self,
        level: usize,
        p: IVec3,
        block: Block,
        data: Option<&Compound>,
        write: Write,
    ) -> Result<bool, String> {
        self.quietly(|s| {
            let p = s.loaded_cell(level, p)?;
            if let Some(data) = data {
                block_nbt::check_input(block, data)?;
            }
            Ok(s.change_block(level, p, block, data, write.mode, write.strict))
        })
    }

    /// `/fill`: how many blocks changed.
    pub(crate) fn mod_fill(
        &mut self,
        level: usize,
        corners: [IVec3; 2],
        block: Block,
        filter: Option<&BlockTest>,
        write: Write,
    ) -> Result<i32, String> {
        self.quietly(|s| {
            let corners = [s.loaded_cell(level, corners[0])?, s.loaded_cell(level, corners[1])?];
            s.fill_blocks(level, corners, block, write.mode, filter, write.strict)
        })
    }

    /// `/data merge block`, with the merged data: whether the block's data
    /// is another now.
    pub(crate) fn mod_set_block_data(
        &mut self,
        level: usize,
        p: IVec3,
        old: &Compound,
        new: Compound,
    ) -> Result<bool, String> {
        self.quietly(|s| s.set_data(&Accessor::Block(level, p), old, new))?;
        Ok(block_nbt::block_data(self.levels[level].world, p).as_ref() != Some(old))
    }

    /// `new ItemEntity(level, x, y, z, stack)`, with a velocity in blocks a
    /// second or up 0.2 and up to 0.1 sideways a tick, and the seconds until
    /// it can be picked up.
    pub(super) fn pop_item(
        &mut self,
        level: usize,
        at: DVec3,
        stack: Stack,
        vel: Option<DVec3>,
        pickup_delay: f32,
    ) -> Target {
        let mut sideways = || f64::from(self.rng.next_f32()) * 4.0 - 2.0;
        let vel = vel.unwrap_or_else(|| DVec3::new(sideways(), 4.0, sideways()));
        let item = ItemEntity::new(stack, at, vel, pickup_delay, &mut self.rng);
        let items = &mut self.levels[level].entities.items;
        items.push(item);
        Target::Entity(level, Key::Item(items.len() - 1))
    }

    /// `/loot spawn` with one stack; the velocity is in blocks a tick, and
    /// [`NEVER`] ticks is for good.
    pub(crate) fn mod_drop(
        &mut self,
        level: usize,
        at: DVec3,
        stack: Stack,
        vel: Option<DVec3>,
        pickup_ticks: i32,
    ) -> Target {
        let delay = if pickup_ticks == NEVER { f32::INFINITY } else { pickup_ticks as f32 / 20.0 };
        self.pop_item(level, at, stack, vel.map(|v| v * 20.0), delay)
    }

    // ---- Entities -------------------------------------------------------------

    /// `/summon`: the new entity, or `None` for lightning. With data that
    /// doesn't load there is no entity.
    pub(crate) fn mod_summon(
        &mut self,
        level: usize,
        pos: DVec3,
        mob: Option<Summoned>,
        data: Option<&Compound>,
        rotation: Option<[f64; 2]>,
    ) -> Result<Option<Target>, String> {
        self.quietly(|s| {
            let before = s.levels[level].entities.mobs.len();
            let new = match s.summon_at(level, pos, mob, data) {
                Ok((_, new)) => new,
                Err(e) => {
                    s.levels[level].entities.mobs.truncate(before);
                    return Err(e);
                }
            };
            s.levels[level].entities.ensure_mob_ids();
            if let (Some(t), Some(rotation)) = (new, rotation) {
                s.rotate(t, rotation);
            }
            Ok(new)
        })
    }

    /// `Entity.discard`, which no command does to a mob: it leaves the level
    /// without dying. Who rides it is on foot. While a command runs it only
    /// stops to [exist](Server::exists) and is taken out when the command is
    /// done, since the command holds entities by their place. Otherwise any
    /// [`Target`] of the level may name another entity afterwards.
    pub(crate) fn mod_remove(&mut self, t: Target) {
        let Target::Entity(l, key) = t else { return };
        for rider in self.levels[l].entities.related(key, Relation::Passengers) {
            let Related::Player(id) = rider else { continue };
            if let Some(i) = self.players.iter().position(|p| p.session.id == id) {
                self.players[i].session.stop_riding(self.levels[l].entities);
                self.outputs.push(Output::Moved(id));
            }
        }
        self.removed.insert((l, key));
        self.finish();
    }

    /// `/teleport`.
    pub(crate) fn mod_teleport(
        &mut self,
        t: Target,
        to: Dimension,
        pos: DVec3,
        rotation: Option<[f64; 2]>,
    ) -> Result<(), String> {
        self.quietly(|s| s.move_to(t, to, pos, rotation))
    }

    /// `Entity.getDeltaMovement` in blocks a tick, where the game keeps it.
    pub(crate) fn mod_velocity(&self, t: Target) -> Option<DVec3> {
        match t {
            Target::Player(i) => Some(self.players[i].session.player.vel / 20.0),
            Target::Entity(l, Key::Passing(Passing::Falling(i))) => {
                Some(self.levels[l].world.falling_blocks().get(i)?.motion() / 20.0)
            }
            Target::Entity(l, k) => self.levels[l].entities.target_velocity(k),
        }
    }

    /// `Entity.setDeltaMovement`; `false` where the game keeps none. A
    /// player's reaches a guest with their next position, as a blast's push
    /// does.
    pub(crate) fn mod_set_velocity(&mut self, t: Target, vel: DVec3) -> bool {
        match t {
            Target::Player(i) => {
                let player = &mut self.players[i].session.player;
                player.vel = vel * 20.0;
                if vel.y > 0.0 {
                    player.on_ground = false;
                }
                true
            }
            Target::Entity(l, Key::Passing(Passing::Falling(i))) => {
                let Some(block) = self.levels[l].world.falling_mut(i) else { return false };
                block.set_motion(vel * 20.0);
                true
            }
            Target::Entity(l, k) => self.levels[l].entities.set_target_velocity(k, vel),
        }
    }

    /// `/damage`: whether it took any.
    pub(crate) fn mod_hurt(&mut self, t: Target, amount: f32, kind: DamageType, by: Option<Target>) -> bool {
        let by = by.and_then(|by| self.damage_owner(by, self.dimension_of(t)));
        self.quietly(|s| s.hurt(t, amount, run::cause(kind, by)))
    }

    /// What looking for everything a blast can reach costs a mod, and the
    /// lines the blast is seen by (`ServerExplosion.getSeenPercent`): one to
    /// every half block of everything near it.
    pub fn blast_fuel(&self, level: Dimension, pos: DVec3, power: f64) -> u64 {
        let Some(l) = self.level_of(level) else { return 0 };
        let players = (0..self.players.len()).map(Target::Player).filter(|&t| self.in_level(t, level));
        let all = players.chain(self.levels[l].entities.targets().map(|k| Target::Entity(l, k)));
        let (mut seen, mut lines) = (0, 0.0);
        for at in all.map(|t| self.placement(t)) {
            seen += 1;
            let away = at.pos.distance(pos);
            if away <= 2.0 * power {
                lines += (2.0 * (at.aabb.1 - at.aabb.0) + 2.0).element_product() * away;
            }
        }
        // Once when it is asked for and once when it goes off.
        2 * seen * limits::SCAN_FUEL + (lines * limits::EXPLODE_LINE_FUEL as f64) as u64
    }

    /// Resolve an attacker for a hit or blast in the affected level.
    /// Player IDs span the server, but each level numbers its own mobs.
    pub(crate) fn damage_owner(&mut self, by: Target, level: Dimension) -> Option<Owner> {
        match by {
            Target::Player(i) => Some(Owner::Player(self.players[i].session.id)),
            Target::Entity(l, Key::Mob(i)) => {
                let entities = &mut *self.levels[l].entities;
                if entities.mobs.get(i)?.uid == 0 {
                    entities.ensure_mob_ids();
                }
                let uid = entities.mobs[i].uid;
                let destination = self.level_of(level)?;
                if destination == l {
                    return Some(Owner::Mob(uid));
                }
                let attacker = self.levels[l].entities.attacker(uid)?;
                self.levels[destination].entities.remote_attacker(attacker).map(Owner::Mob)
            }
            Target::Entity(..) => None,
        }
    }

    /// `LivingEntity.heal`: the new health; `None` for what isn't living or
    /// is dead.
    pub(crate) fn mod_heal(&mut self, t: Target, amount: f32) -> Option<f32> {
        if !self.alive(t) {
            return None;
        }
        let (health, most) = match t {
            Target::Player(i) => {
                let v = &mut self.players[i].session.vitals;
                let most = v.max_health();
                (&mut v.health, most)
            }
            Target::Entity(l, k) => {
                let m = self.levels[l].entities.target_mob(k)?;
                let most = m.max_health();
                (&mut m.health, most)
            }
        };
        // `setHealth`: never less than it had.
        *health = (*health + amount).min(most).max(*health);
        Some(*health)
    }

    /// `LivingEntity.getHealth` and `getMaxHealth`.
    pub(crate) fn mod_health(&self, t: Target) -> Option<(f32, f32)> {
        match t {
            Target::Player(i) => {
                let v = &self.players[i].session.vitals;
                Some((v.health, v.max_health()))
            }
            Target::Entity(l, k) => self.levels[l].entities.target_health(k),
        }
    }

    /// `/data get entity`.
    pub(crate) fn mod_entity_data(&self, t: Target) -> Compound {
        self.entity_data(t)
    }

    /// `/data merge entity`, with the merged data: whether the entity's data
    /// is another now.
    pub(crate) fn mod_set_entity_data(&mut self, t: Target, old: &Compound, new: Compound) -> Result<bool, String> {
        self.quietly(|s| s.set_data(&Accessor::Entity(t), old, new))?;
        Ok(self.entity_data(t) != *old)
    }

    /// `/effect` with one effect: whether it took.
    pub(crate) fn mod_effect(&mut self, t: Target, change: EffectChange) -> bool {
        self.quietly(|s| s.effect_one(t, change))
    }

    /// `/tag`: the entity's tags, to add to or take from.
    pub(crate) fn mod_tags(&mut self, t: Target) -> Option<&mut Tags> {
        self.tags_mut(t)
    }

    // ---- Attributes -----------------------------------------------------------

    /// `/attribute … get`; `None` for what has no such attribute.
    pub(crate) fn mod_attribute(&self, t: Target, d: &Def) -> Option<AttributeView> {
        let default = self.attribute_holder(t).as_ref().and_then(|h: &Holder| h.default_base(d))?;
        let base = self.attributes_of(t).map_or(default, |a| a.base(d, default));
        Some(AttributeView { value: self.attribute_value(t, d, default), base, default })
    }

    /// The bases and modifiers commands gave the entity.
    pub(crate) fn mod_attributes(&self, t: Target) -> Option<&Attributes> {
        self.attributes_of(t)
    }

    /// `/attribute … base set|reset` and `modifier add|remove`.
    pub(crate) fn mod_change_attributes(&mut self, t: Target, f: impl FnOnce(&mut Attributes)) {
        self.change_attributes(t, |a| {
            f(a);
            true
        });
    }

    // ---- Riding ---------------------------------------------------------------

    pub(crate) fn mod_vehicle(&self, t: Target) -> Option<Target> {
        self.vehicle_of(t).filter(|v| self.exists(*v))
    }

    /// `Entity.getPassengers`; a player has none.
    pub(crate) fn mod_passengers(&self, t: Target) -> Vec<Target> {
        let Target::Entity(l, key) = t else { return Vec::new() };
        let riders = self.levels[l].entities.related(key, Relation::Passengers).into_iter();
        riders
            .filter_map(|r| match r {
                Related::Entity(k) => Some(Target::Entity(l, k)),
                Related::Player(id) => self.players.iter().position(|p| p.session.id == id).map(Target::Player),
                Related::Profile(_) => None, // An interaction takes no passengers.
            })
            .filter(|t| self.exists(*t))
            .collect()
    }

    /// `/ride … mount`.
    pub(crate) fn mod_mount(&mut self, t: Target, vehicle: Target) -> Result<(), String> {
        self.quietly(|s| s.mount(t, vehicle))
    }

    /// `/ride … dismount`: whether it rode anything.
    pub(crate) fn mod_dismount(&mut self, t: Target) -> bool {
        let rides = self.vehicle_of(t).is_some();
        if rides {
            self.quietly(|s| s.dismount(t));
        }
        rides
    }

    /// Whether `t` is alive and can be seen and hit by others.
    pub(crate) fn mod_can_be_hit(&self, t: Target) -> bool {
        match t {
            Target::Player(i) => self.alive(t) && self.players[i].session.mode != crate::rules::GameMode::Spectator,
            Target::Entity(l, Key::Display(i)) => {
                self.levels[l].entities.displays.get(i).is_some_and(|e| e.interaction().is_some())
            }
            Target::Entity(_, k) => {
                self.alive(t) && matches!(k, Key::Mob(_) | Key::Cart(_) | Key::Decor(_) | Key::Crystal(_) | Key::Dragon)
            }
        }
    }
}
