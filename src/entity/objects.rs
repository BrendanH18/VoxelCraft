//! Entities outside the mob and minecart registries which commands can
//! create. Use the same lists that gameplay ticks, renders and saves.

use glam::{DVec3, IVec3};

use super::decor::{Decor, Kind as DecorKind};
use super::flags::{Flag, MapData};
use super::minecart::CartKind;
use super::passing::Passing;
use super::targets::Key;
use super::thrown::{Kind as Missile, Thrown};
use super::{Arrow, Entities, ItemEntity, XpOrb};
use crate::inventory::Stack;
use crate::potion::Potion;
use crate::simulation::damage::{Cause, DamageTag};
use crate::world::World;
use crate::world::block::Block;

/// Tags identify a group, the lazily assigned UUID identifies a single
/// score holder even when another projectile is removed from its list.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Identity {
    pub tags: super::tags::Tags,
    pub uuid: super::holder::Uuid,
    pub map_data: MapData,
    /// The UUID behind a traceable object's local owner, even while
    /// that owner is in another level or unloaded.
    pub(crate) origin_uuid: super::holder::Uuid,
}

/// A command keeps its selection by list index until the last operation
/// finishes. Damage may create drops now but removals have to wait.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Damage {
    Ignored,
    Applied,
    Remove,
    /// ArmorStand.hurtServer kills the entity but returns false.
    Killed,
}

impl Identity {
    pub(crate) fn silent(&self) -> bool {
        self.map_data.has(Flag::Silent)
    }

    pub(crate) fn no_gravity(&self) -> bool {
        self.map_data.has(Flag::NoGravity)
    }

    pub(super) fn save(self) -> serde_json::Value {
        if self == Self::default() {
            return serde_json::Value::Null;
        }
        let mut record =
            serde_json::json!({"tags": super::tags::save(self.tags), "uuid": super::holder::save(self.uuid)});
        self.map_data.write(&mut record);
        self.origin_uuid.write_reference(&mut record, "origin_uuid");
        record
    }

    pub(super) fn load(v: &serde_json::Value) -> Self {
        Self {
            tags: super::tags::saved(v),
            uuid: super::holder::saved(v),
            map_data: MapData::read(v),
            origin_uuid: super::holder::Uuid::read_reference(v, "origin_uuid"),
        }
    }

    /// LAN looks omit command tags and include a scoreboard UUID only for
    /// outlines. Numeric rows keep their original prefix and optional age.
    pub(crate) fn with_look(&self, mut row: serde_json::Value) -> serde_json::Value {
        if self.map_data != MapData::default() {
            if let Some(columns) = row.as_array_mut() {
                let mut look = serde_json::Value::Null;
                self.map_data.write_look(self.uuid, &mut look);
                columns.push(look);
            } else {
                self.map_data.write_look(self.uuid, &mut row);
            }
        }
        row
    }

    pub(crate) fn from_look(row: &serde_json::Value) -> Self {
        let v = row.as_array().and_then(|a| a.last()).unwrap_or(row);
        if !v.is_object() {
            return Self::default();
        }
        Self { uuid: super::holder::saved(v), map_data: MapData::read(v), ..Self::default() }
    }
}

/// The constructor chosen by the entity id. In particular, which type a
/// projectile is does not depend on the stack it is drawn as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Object {
    Item,
    Orb,
    Tnt,
    Crystal,
    Decor(DecorKind),
    Vehicle(CartKind),
    Arrow { spectral: bool },
    Trident,
    Thrown(Missile),
    Potion { lingering: bool },
    Pearl,
    Eye,
    Rocket,
    Fireball { large: bool },
    Skull,
    DragonBall,
    Bullet,
    Fangs,
    Cloud,
    Spawner,
    Falling,
    Dragon,
    Knot,
}

/// Boats and rafts below use the ids of their items.
const TYPES: &[(&str, Object)] = &[
    ("area_effect_cloud", Object::Cloud),
    ("armor_stand", Object::Decor(DecorKind::Stand)),
    ("arrow", Object::Arrow { spectral: false }),
    ("breeze_wind_charge", Object::Thrown(Missile::BreezeWindCharge)),
    ("cushion", Object::Vehicle(CartKind::Cushion { colour: 0 })),
    ("dragon_fireball", Object::DragonBall),
    ("egg", Object::Thrown(Missile::Egg)),
    ("end_crystal", Object::Crystal),
    ("ender_dragon", Object::Dragon),
    ("ender_pearl", Object::Pearl),
    ("evoker_fangs", Object::Fangs),
    ("experience_bottle", Object::Thrown(Missile::ExperienceBottle)),
    ("experience_orb", Object::Orb),
    ("eye_of_ender", Object::Eye),
    ("falling_block", Object::Falling),
    ("fireball", Object::Fireball { large: true }),
    ("firework_rocket", Object::Rocket),
    ("glow_item_frame", Object::Decor(DecorKind::Frame { glow: true })),
    ("ice_ball", Object::Thrown(Missile::IceBall)),
    ("item", Object::Item),
    ("item_frame", Object::Decor(DecorKind::Frame { glow: false })),
    ("leash_knot", Object::Knot),
    ("lingering_potion", Object::Potion { lingering: true }),
    ("llama_spit", Object::Thrown(Missile::LlamaSpit)),
    ("mannequin", Object::Decor(DecorKind::Mannequin)),
    ("ominous_item_spawner", Object::Spawner),
    ("painting", Object::Decor(DecorKind::Painting(0))),
    ("shulker_bullet", Object::Bullet),
    ("small_fireball", Object::Fireball { large: false }),
    ("snowball", Object::Thrown(Missile::Snowball)),
    ("spectral_arrow", Object::Arrow { spectral: true }),
    ("splash_potion", Object::Potion { lingering: false }),
    ("tnt", Object::Tnt),
    ("trident", Object::Trident),
    ("wind_charge", Object::Thrown(Missile::WindCharge)),
    ("wither_skull", Object::Skull),
];

fn boats() -> impl Iterator<Item = (String, Object)> {
    (0..=10).flat_map(|wood| {
        [false, true].map(|chest| {
            let kind = CartKind::Boat { wood, chest };
            (crate::content::advanced_tooltip::java_id(&Stack::new(kind.item(), 1)), Object::Vehicle(kind))
        })
    })
}

impl Object {
    pub(crate) fn ids() -> impl Iterator<Item = String> {
        TYPES.iter().map(|&(id, _)| id.to_owned()).chain(boats().map(|(id, _)| id))
    }

    pub(crate) fn from_id(id: &str) -> Option<Self> {
        if id.ends_with("_boat") || id.ends_with("_raft") {
            return boats().find(|(name, _)| name == id).map(|(_, kind)| kind);
        }
        TYPES.iter().find(|(name, _)| *name == id).map(|&(_, kind)| kind)
    }
}

/// Java's leash knot is an entity even before a lead is attached. A lead
/// otherwise identifies its knot by the fence cell.
#[derive(Clone, Copy, Debug)]
pub struct Knot {
    pub cell: IVec3,
    pub identity: Identity,
    pub portal_cooldown: u16,
    pub tied: bool,
    pub(super) watch: u32,
}

impl Knot {
    pub(super) fn new(cell: IVec3) -> Self {
        Self {
            cell,
            identity: Default::default(),
            portal_cooldown: 0,
            tied: false,
            watch: super::targets::next_watch(),
        }
    }
}

/// New entries only append. A command may still be holding a selection
/// of older entries by index.
fn push<T>(list: &mut Vec<T>, entity: T, key: fn(usize) -> Passing) -> Key {
    list.push(entity);
    Key::Passing(key(list.len() - 1))
}

impl Entities {
    /// `/damage` uses the same health, frame drops, rocking and queued
    /// crystal blasts as a physical hit.
    pub(crate) fn damage_object(&mut self, key: Key, amount: f32, cause: Cause) -> Damage {
        use super::decor::Effect;
        use super::trident::Owner;
        let creative = cause.creative_player;
        if !creative
            && !cause.is(DamageTag::BypassesInvulnerability)
            && self.target_map_data(key).is_some_and(|(d, _)| d.has(super::flags::Flag::Invulnerable))
        {
            return Damage::Ignored;
        }
        let result = |alive| if alive { Damage::Applied } else { Damage::Remove };
        let blast = cause.is(DamageTag::IsExplosion);
        match key {
            Key::Item(i) if self.items[i].stack.hurt_by(cause.kind) => result(self.items[i].hurt_after_check(amount)),
            Key::Orb(i) => result(self.orbs[i].hurt_after_check(amount)),
            Key::Decor(i) => match self.damage_decor(i, creative, amount, cause) {
                Effect::Refused => Damage::Ignored,
                Effect::Broken(super::decor::Kind::Stand) if cause.is(DamageTag::BypassesInvulnerability) => {
                    Damage::Killed
                }
                Effect::Broken(_) => Damage::Remove,
                _ => Damage::Applied,
            },
            Key::Cart(i) => result(!self.damage_cart(i, amount, blast || cause.is(DamageTag::IsFire), creative)),
            Key::Crystal(i) => {
                use super::crystal::Blow;
                let hit = match cause.by {
                    _ if blast => Blow::Explosion,
                    Some(Owner::Player(id)) => Blow::Player { id, creative },
                    Some(Owner::Mob(id)) => {
                        self.mobs.iter().find(|m| m.uid == id).map_or(Blow::Other, |m| Blow::Mob(m.kind))
                    }
                    None => Blow::Other,
                };
                self.crystals.hit_after_check(self.crystals.list[i].id, hit);
                Damage::Applied
            }
            Key::Dragon | Key::Passing(Passing::Dragon(_)) => {
                use super::dragon::{Blow, Hit, Part, Targets};
                let hit = match key {
                    Key::Passing(Passing::Dragon(i)) => Hit::Wild(self.wild_dragons.dragons[i].id, Part::Body),
                    _ => Hit::Dragon(Part::Body),
                };
                let player = super::saved_projectiles::player_of(cause.by);
                let mut blow = if player.is_some() { Blow::melee(amount) } else { Blow::mob(amount) };
                blow.explosion = blast;
                blow.creative = creative;
                let mut targets =
                    Targets { fight: self.fight.as_mut(), wild: &mut self.wild_dragons, crystals: &mut self.crystals };
                if targets.strike(hit, blow.of(cause.kind.id()), player) { Damage::Applied } else { Damage::Ignored }
            }
            Key::Passing(Passing::Knot(_)) => Damage::Remove,
            Key::Passing(Passing::Bullet(i)) => {
                self.hurt_bullet(i);
                Damage::Remove
            }
            _ => Damage::Ignored,
        }
    }

    /// Summoning skips placement, launch, damage attribution, and random
    /// velocity. The command applies NBT over these constructor defaults.
    pub(crate) fn spawn_object(
        &mut self,
        world: &mut World,
        what: Object,
        pos: DVec3,
        stack: Option<Stack>,
        state: Option<Block>,
    ) -> Result<Key, String> {
        let cell = pos.floor().as_ivec3();
        let yaw = super::portal_travel::yaw_of_java(0.0);
        Ok(match what {
            Object::Item => {
                let item = stack.ok_or("Unable to summon item without a valid Item stack")?;
                let mut e = ItemEntity::new(item, pos, DVec3::ZERO, 0.0, &mut self.rng);
                e.yaw = yaw;
                self.items.push(e);
                Key::Item(self.items.len() - 1)
            }
            Object::Orb => {
                let mut orb = XpOrb::new(0, pos, &mut self.rng);
                orb.id = self.fresh_orb_id();
                orb.yaw = yaw;
                orb.vel = DVec3::ZERO;
                self.orbs.push(orb);
                Key::Orb(self.orbs.len() - 1)
            }
            Object::Vehicle(kind) => {
                self.spawn_cart(kind, pos);
                let i = self.minecarts.len() - 1;
                let cart = &mut self.minecarts[i];
                (cart.yaw, cart.previous_yaw) = (yaw, yaw);
                Key::Cart(i)
            }
            Object::Tnt => {
                self.tnt.push(super::tnt::PrimedTnt::new(pos, DVec3::ZERO, super::tnt::FUSE));
                Key::Tnt(self.tnt.len() - 1)
            }
            Object::Crystal => {
                self.crystals.spawn(pos, None, true, false);
                Key::Crystal(self.crystals.list.len() - 1)
            }
            Object::Decor(kind) => {
                let facing = match kind {
                    DecorKind::Stand | DecorKind::Mannequin => IVec3::Y,
                    DecorKind::Frame { .. } => IVec3::NEG_Y,
                    DecorKind::Painting(_) => IVec3::Z,
                };
                let mut d = Decor::new(kind, cell, facing);
                (d.pos, d.previous_pos) = (pos, pos);
                self.decor.push(d);
                Key::Decor(self.decor.len() - 1)
            }
            Object::Arrow { spectral } => {
                let mut arrow = Arrow::dispensed(pos, DVec3::ZERO);
                arrow.pickup = false;
                arrow.spectral = spectral;
                arrow.java_base = Some(2.0);
                arrow.dir = glam::Vec3::Z;
                self.arrows.push(arrow);
                Key::Arrow(self.arrows.len() - 1)
            }
            Object::Trident => {
                use super::trident::{Pickup, Trident};
                let item = Stack::new(crate::weapons::TRIDENT, 1);
                let mut t = Trident::new(item, pos, DVec3::ZERO, None, Pickup::Disallowed);
                t.dir = glam::Vec3::Z;
                self.tridents.push(t);
                Key::Trident(self.tridents.len() - 1)
            }
            Object::Thrown(kind) => {
                let centre = if kind.is_wind() { pos } else { pos + DVec3::Y * (kind.size() / 2.0) };
                push(&mut self.thrown, Thrown::stationary(kind, centre), Passing::Thrown)
            }
            Object::Potion { lingering } => {
                let mut p = super::potion::ThrownPotion::new(Potion::WATER, None, pos, DVec3::ZERO);
                p.lingering = lingering;
                push(&mut self.potions, p, Passing::Potion)
            }
            Object::Pearl => push(&mut self.pearls, super::pearl::Pearl::unowned(pos), Passing::Pearl),
            Object::Eye => push(&mut self.eyes, super::eye::EnderEye::unsteered(pos), Passing::Eye),
            Object::Rocket => {
                let stack = Stack::new(crate::content::fireworks::FIREWORK_ROCKET, 1);
                let mut rocket = super::firework::Rocket::new(pos, &stack, None, &mut self.rng);
                rocket.lifetime = 0;
                rocket.vel = DVec3::ZERO;
                push(&mut self.fireworks, rocket, Passing::Rocket)
            }
            Object::Fireball { large } => {
                let ball = super::fireball::Fireball::stationary(pos, large);
                push(&mut self.fireballs, ball, Passing::Fireball)
            }
            Object::Skull => {
                let mut skull = super::wither::Skull::new(pos, DVec3::ZERO, false, None);
                skull.motion = DVec3::ZERO;
                push(&mut self.wither_skulls, skull, Passing::Skull)
            }
            Object::Bullet => push(&mut self.shulker_bullets, super::shulker::Bullet::untargeted(pos), Passing::Bullet),
            Object::DragonBall => {
                let ball = super::dragon::DragonFireball::new(pos, DVec3::ZERO);
                push(&mut self.wild_dragons.fireballs, ball, Passing::DragonBall)
            }
            Object::Fangs => push(&mut self.fangs, super::illager::Fang::new(pos, 0., 0, 0), Passing::Fangs),
            Object::Cloud => push(&mut self.clouds, super::lingering::Cloud::summoned(pos), Passing::Cloud),
            Object::Spawner => {
                let item = stack.ok_or("Unable to summon ominous_item_spawner without a valid item stack")?;
                let spawner = super::trial::ItemSpawner {
                    pos,
                    item,
                    age: 0,
                    lifetime: 0,
                    identity: Default::default(),
                    portal_cooldown: 0,
                };
                push(&mut self.item_spawners, spawner, Passing::Spawner)
            }
            Object::Falling => {
                let i = world.summon_falling(pos, state.unwrap_or(Block::SAND));
                Key::Passing(Passing::Falling(i))
            }
            Object::Dragon => {
                self.wild_dragons.spawn(pos, 0.);
                Key::Passing(Passing::Dragon(self.wild_dragons.dragons.len() - 1))
            }
            Object::Knot => {
                let knot = Knot::new(cell);
                push(&mut self.knots, knot, Passing::Knot)
            }
        })
    }
}

impl Entities {
    /// Falling blocks live in World. Wild dragons already have the same
    /// command fields as the dragon in the fight.
    pub(super) fn object_fields(&self, which: Passing) -> Option<(&Identity, u16)> {
        use Passing::*;
        match which {
            Fireball(i) => self.fireballs.get(i).map(|e| (&e.identity, e.portal_cooldown)),
            Bullet(i) => self.shulker_bullets.get(i).map(|e| (&e.identity, e.portal_cooldown)),
            Thrown(i) => self.thrown.get(i).map(|e| (&e.identity, e.portal_cooldown)),
            Pearl(i) => self.pearls.get(i).map(|e| (&e.identity, e.portal_cooldown)),
            Eye(i) => self.eyes.get(i).map(|e| (&e.identity, e.portal_cooldown)),
            Potion(i) => self.potions.get(i).map(|e| (&e.identity, e.portal_cooldown)),
            Rocket(i) => self.fireworks.get(i).map(|e| (&e.identity, e.portal_cooldown)),
            Skull(i) => self.wither_skulls.get(i).map(|e| (&e.identity, e.portal_cooldown)),
            DragonBall(i) => self.wild_dragons.fireballs.get(i).map(|e| (&e.identity, e.portal_cooldown)),
            Fangs(i) => self.fangs.get(i).map(|e| (&e.identity, e.portal_cooldown)),
            Cloud(i) => self.clouds.get(i).map(|e| (&e.identity, e.portal_cooldown)),
            Spawner(i) => self.item_spawners.get(i).map(|e| (&e.identity, e.portal_cooldown)),
            Bolt(i) => self.lightning.get(i).map(|e| (&e.identity, e.portal_cooldown)),
            Knot(i) => self.knots.get(i).map(|e| (&e.identity, e.portal_cooldown)),
            Dragon(_) | Falling(_) => None,
        }
    }

    pub(super) fn object_fields_mut(&mut self, which: Passing) -> Option<(&mut Identity, &mut u16)> {
        use Passing::*;
        match which {
            Fireball(i) => self.fireballs.get_mut(i).map(|e| (&mut e.identity, &mut e.portal_cooldown)),
            Bullet(i) => self.shulker_bullets.get_mut(i).map(|e| (&mut e.identity, &mut e.portal_cooldown)),
            Thrown(i) => self.thrown.get_mut(i).map(|e| (&mut e.identity, &mut e.portal_cooldown)),
            Pearl(i) => self.pearls.get_mut(i).map(|e| (&mut e.identity, &mut e.portal_cooldown)),
            Eye(i) => self.eyes.get_mut(i).map(|e| (&mut e.identity, &mut e.portal_cooldown)),
            Potion(i) => self.potions.get_mut(i).map(|e| (&mut e.identity, &mut e.portal_cooldown)),
            Rocket(i) => self.fireworks.get_mut(i).map(|e| (&mut e.identity, &mut e.portal_cooldown)),
            Skull(i) => self.wither_skulls.get_mut(i).map(|e| (&mut e.identity, &mut e.portal_cooldown)),
            DragonBall(i) => self.wild_dragons.fireballs.get_mut(i).map(|e| (&mut e.identity, &mut e.portal_cooldown)),
            Fangs(i) => self.fangs.get_mut(i).map(|e| (&mut e.identity, &mut e.portal_cooldown)),
            Cloud(i) => self.clouds.get_mut(i).map(|e| (&mut e.identity, &mut e.portal_cooldown)),
            Spawner(i) => self.item_spawners.get_mut(i).map(|e| (&mut e.identity, &mut e.portal_cooldown)),
            Bolt(i) => self.lightning.get_mut(i).map(|e| (&mut e.identity, &mut e.portal_cooldown)),
            Knot(i) => self.knots.get_mut(i).map(|e| (&mut e.identity, &mut e.portal_cooldown)),
            Dragon(_) | Falling(_) => None,
        }
    }

    pub(super) fn move_object(&mut self, which: Passing, pos: DVec3, rotation: Option<[f64; 2]>) -> Option<()> {
        use Passing::*;
        let place = |p: &mut DVec3, prev: &mut DVec3| (*p, *prev) = (pos, pos);
        match which {
            Fireball(i) => {
                let e = self.fireballs.get_mut(i)?;
                e.pos = pos + DVec3::Y * (e.size() / 2.);
                e.previous_pos = e.pos;
            }
            Bullet(i) => {
                let e = self.shulker_bullets.get_mut(i)?;
                place(&mut e.pos, &mut e.previous_pos);
            }
            Thrown(i) => {
                let e = self.thrown.get_mut(i)?;
                e.pos = if e.kind.is_wind() { pos } else { pos + DVec3::Y * (e.kind.size() / 2.) };
                e.previous_pos = e.pos;
            }
            Dragon(i) => {
                let d = &mut self.wild_dragons.dragons.get_mut(i)?.dragon;
                place(&mut d.pos, &mut d.previous_pos);
                d.place_parts();
            }
            Pearl(i) => {
                let e = self.pearls.get_mut(i)?;
                place(&mut e.pos, &mut e.previous_pos);
            }
            Eye(i) => {
                let e = self.eyes.get_mut(i)?;
                place(&mut e.pos, &mut e.previous_pos);
            }
            Potion(i) => {
                let e = self.potions.get_mut(i)?;
                place(&mut e.pos, &mut e.previous_pos);
            }
            Rocket(i) => {
                let e = self.fireworks.get_mut(i)?;
                place(&mut e.pos, &mut e.previous_pos);
            }
            Skull(i) => {
                let e = self.wither_skulls.get_mut(i)?;
                place(&mut e.pos, &mut e.previous_pos);
            }
            DragonBall(i) => {
                let e = self.wild_dragons.fireballs.get_mut(i)?;
                place(&mut e.pos, &mut e.previous_pos);
            }
            Fangs(i) => self.fangs.get_mut(i)?.pos = pos,
            Cloud(i) => self.clouds.get_mut(i)?.pos = pos,
            Spawner(i) => self.item_spawners.get_mut(i)?.pos = pos,
            Bolt(i) => self.lightning.get_mut(i)?.pos = pos,
            Knot(i) => self.knots.get_mut(i)?.cell = pos.floor().as_ivec3(),
            Falling(_) => return None,
        }
        if let Some(rotation) = rotation {
            self.rotate_target(Key::Passing(which), rotation);
        }
        Some(())
    }

    /// Java motion is in blocks per tick. Some projectile systems keep
    /// that unit and others integrate in seconds.
    pub(super) fn object_motion(&self, which: Passing) -> Option<DVec3> {
        use Passing::*;
        Some(match which {
            Fireball(i) => self.fireballs.get(i)?.vel / 20.,
            Bullet(i) => self.shulker_bullets.get(i)?.vel,
            Thrown(i) => self.thrown.get(i)?.vel / 20.,
            Pearl(i) => self.pearls.get(i)?.vel / 20.,
            Eye(i) => self.eyes.get(i)?.vel,
            Potion(i) => self.potions.get(i)?.vel / 20.,
            Rocket(i) => self.fireworks.get(i)?.vel,
            Skull(i) => self.wither_skulls.get(i)?.motion,
            DragonBall(i) => self.wild_dragons.fireballs.get(i)?.motion(),
            _ => return None,
        })
    }

    pub(super) fn set_object_motion(&mut self, which: Passing, motion: DVec3) -> Option<()> {
        use Passing::*;
        match which {
            Fireball(i) => self.fireballs.get_mut(i)?.set_motion(motion),
            Bullet(i) => self.shulker_bullets.get_mut(i)?.vel = motion,
            Thrown(i) => self.thrown.get_mut(i)?.vel = motion * 20.,
            Pearl(i) => self.pearls.get_mut(i)?.vel = motion * 20.,
            Eye(i) => self.eyes.get_mut(i)?.vel = motion,
            Potion(i) => self.potions.get_mut(i)?.vel = motion * 20.,
            Rocket(i) => self.fireworks.get_mut(i)?.vel = motion,
            Skull(i) => self.wither_skulls.get_mut(i)?.motion = motion,
            DragonBall(i) => self.wild_dragons.fireballs.get_mut(i)?.set_motion(motion),
            _ => return None,
        }
        Some(())
    }

    pub(super) fn remove_object(&mut self, which: Passing) {
        use Passing::*;
        fn remove<T>(list: &mut Vec<T>, i: usize) {
            if i < list.len() {
                list.remove(i);
            }
        }
        match which {
            Fireball(i) => remove(&mut self.fireballs, i),
            Bullet(i) => remove(&mut self.shulker_bullets, i),
            Thrown(i) => remove(&mut self.thrown, i),
            Dragon(i) => remove(&mut self.wild_dragons.dragons, i),
            Pearl(i) => remove(&mut self.pearls, i),
            Eye(i) => remove(&mut self.eyes, i),
            Potion(i) => remove(&mut self.potions, i),
            Rocket(i) => remove(&mut self.fireworks, i),
            Skull(i) => remove(&mut self.wither_skulls, i),
            DragonBall(i) => remove(&mut self.wild_dragons.fireballs, i),
            Fangs(i) => remove(&mut self.fangs, i),
            Cloud(i) => remove(&mut self.clouds, i),
            Spawner(i) => remove(&mut self.item_spawners, i),
            Bolt(i) => remove(&mut self.lightning, i),
            Knot(i) => {
                if let Some(knot) = self.knots.get(i) {
                    let cell = knot.cell;
                    if self.knots.iter().enumerate().any(|(other, k)| other != i && k.cell == cell) {
                        self.knots.remove(i);
                    } else {
                        // Keep the knot's Silent flag while dropping the leads.
                        self.break_fence_knot(cell);
                    }
                }
            }
            Falling(_) => {}
        }
    }
}
