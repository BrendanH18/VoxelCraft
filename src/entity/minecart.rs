//! Minecarts: Java's per-tick rail motion (straight, sloped and curved
//! tracks, 8 m/s cap, friction, derailing) plus chest, hopper and TNT carts.
//!
//! Velocity is stored in blocks per game tick, matching `AbstractMinecart`.
//! One [`Minecart::step`] is one 50 ms tick.

use glam::{DVec3, IVec3};

use super::flags::Flag;
use super::projectile::ProjectileHit;
use super::trident::Owner;
use crate::inventory::{Stack, stack_from_str, stack_to_string};
use crate::item::Item;
use crate::physics::{self, BlockSource, Shape};
use crate::simulation::damage::{Cause, DamageTag, DamageType};
use crate::world::World;
use crate::world::block::{Block, RailShape};
use crate::world::rails::{self, RailKind};

pub mod boat;
pub mod look;
pub mod spawner;

/// Java's rideable minecart: 0.98 wide, 0.7 tall.
pub const SHAPE: Shape = Shape::new(0.49, 0.7);
/// Blocks per tick. 0.4 × 20 = 8 m/s.
const MAX_SPEED: f64 = 0.4;
/// Java `OldMinecartBehavior.getMaxSpeed`: half speed while the cart is in water.
const WATER_MAX_SPEED: f64 = 0.2;
/// Java `AbstractMinecart.WATER_SLOWDOWN_FACTOR` (a float), applied to the natural slowdown.
const WATER_SLOWDOWN: f64 = 0.95f32 as f64;
/// `AbstractMinecart.getAirDrag`, off the rails and in the air.
const AIR_DRAG: f64 = 0.95f32 as f64;
/// `AbstractMinecart.getDefaultGravity`: 0.04, or 0.005 in water.
const GRAVITY: f64 = 0.04;
const WATER_GRAVITY: f64 = 0.005;
const SLOPE: f64 = 0.0078125;
/// `EntityTypes.MINECART` (and every other minecart):
/// `passengerAttachments(0.1875F)`, the point above the cart's feet a
/// passenger's vehicle attachment sits on.
const SEAT: f64 = 0.1875;
/// `AbstractMinecart.LOWERED_PASSENGER_ATTACHMENT`: villagers and wandering
/// traders sit on the cart's feet instead.
const LOWERED_SEAT: f64 = 0.0;
/// `MinecartFurnace.FUEL_TICKS_PER_ITEM`: ticks of fuel one coal or charcoal adds.
pub const FUEL_PER_ITEM: u16 = 3600;
/// `MinecartFurnace.MAX_FUEL_TICKS`: fuel is refused past this.
pub const MAX_FUEL: u16 = 32000;
/// `MinecartFurnace.getMaxSpeed`: the furnace cart's share of the normal
/// cap on land and in water.
const FURNACE_SPEED_LAND: f64 = 0.5;
const FURNACE_SPEED_WATER: f64 = 0.75;
/// `AbstractMinecart.push`: the contact push scale (`0.1F * 0.5`).
const CONTACT_PUSH: f64 = 0.1f32 as f64 * 0.5;
/// `AbstractMinecart.pushOtherMinecart`: carts push only when their line
/// meets the pushed cart's facing within this cosine.
const ALIGNMENT: f64 = 0.8f32 as f64;
/// `OldMinecartBehavior.pushAndPickupEntities`: the cart's box grows this
/// much sideways to find what it touches.
const REACH: f64 = 0.2f32 as f64;

/// v1.0 Track 7: what a rider does to the vehicle this tick: a minecart's
/// push (blocks a tick) and a boat's keys.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RiderInput {
    pub push: DVec3,
    pub keys: boat::Keys,
}

/// `EntityType.Builder.ridingOffset` (Java 26.3 `EntityTypes`): a mob's
/// vehicle attachment is the negative of it.
pub fn riding_offset(kind: super::MobKind) -> f64 {
    use super::MobKind as K;
    match kind {
        K::Allay | K::Vex => 0.04f32 as f64,
        K::Ghast | K::HappyGhast => 0.5,
        K::Giant => -3.75,
        K::Phantom => -0.125,
        K::WitherSkeleton => -0.875,
        K::Evoker | K::Illusioner | K::Pillager | K::Vindicator => -0.6f32 as f64,
        K::Bogged
        | K::Drowned
        | K::Frostbite
        | K::Husk
        | K::Parched
        | K::Piglin
        | K::PiglinBrute
        | K::Skeleton
        | K::Stray
        | K::Zombie
        | K::ZombieVillager
        | K::ZombifiedPiglin => -0.7f32 as f64,
        _ => 0.0,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CartKind {
    Rideable,
    Chest,
    Hopper,
    Tnt,
    Boat {
        wood: u8,
        chest: bool,
    },
    /// A cushion (Java 26.3 `Cushion`, a block-attached entity one rides
    /// sitting): it never moves, and breaks into its item when hit, pushed
    /// or left without anything under it (`colour_blocks::cushion`).
    Cushion {
        colour: u8,
    },
    /// v0.17 Track D1: Java's `MinecartFurnace`, pushed along by burning coal.
    Furnace,
    /// v1.5 Track 4: Java's `MinecartCommandBlock`, which runs its command
    /// on a powered activator rail.
    CommandBlock,
    /// A command-only cage, with the ordinary minecart as pick and drop.
    Spawner,
}

impl CartKind {
    pub fn boat(self) -> Option<(u8, bool)> {
        if let Self::Boat { wood, chest } = self { Some((wood, chest)) } else { None }
    }
    /// The `DyeColor` index of a cushion.
    pub fn cushion(self) -> Option<u8> {
        if let Self::Cushion { colour } = self { Some(colour) } else { None }
    }
    fn code(self) -> u8 {
        match self {
            Self::Rideable => 0,
            Self::Chest => 1,
            Self::Hopper => 2,
            Self::Tnt => 3,
            // v0.16 Track D: the poplar boats take 40 and 41, after the cushions.
            Self::Boat { wood: 10, chest } => 40 + chest as u8,
            Self::Boat { wood, chest } => 4 + wood + if chest { 10 } else { 0 },
            Self::Cushion { colour } => 24 + colour,
            // v0.17 Track D1: after the poplar boats.
            Self::Furnace => 42,
            // v1.5 Track 4.
            Self::CommandBlock => 43,
            Self::Spawner => 44,
        }
    }
    pub fn seats(self) -> usize {
        match self {
            Self::Rideable | Self::Cushion { .. } => 1,
            Self::Boat { chest, .. } => {
                if chest {
                    1
                } else {
                    2
                }
            }
            _ => 0,
        }
    }
    fn from_u8(v: u8) -> Option<Self> {
        Some(match v {
            0 => Self::Rideable,
            1 => Self::Chest,
            2 => Self::Hopper,
            3 => Self::Tnt,
            4..=23 => Self::Boat { wood: (v - 4) % 10, chest: v >= 14 },
            24..=39 => Self::Cushion { colour: v - 24 },
            40 | 41 => Self::Boat { wood: 10, chest: v == 41 },
            42 => Self::Furnace,
            43 => Self::CommandBlock,
            44 => Self::Spawner,
            _ => return None,
        })
    }

    pub fn item(self) -> Item {
        match self {
            Self::Rideable | Self::Spawner => Item::MINECART,
            Self::Chest => Item::CHEST_MINECART,
            Self::Hopper => Item::HOPPER_MINECART,
            Self::Tnt => Item::TNT_MINECART,
            Self::Furnace => Item::FURNACE_MINECART,
            Self::CommandBlock => Item::COMMAND_BLOCK_MINECART,
            Self::Boat { wood, chest } => Item::boat(wood, chest),
            Self::Cushion { colour } => Item::cushion(crate::color::DyeColor::ALL[colour as usize]),
        }
    }

    pub fn from_item(item: Item) -> Option<Self> {
        if let Some(c) = item.cushion_color() {
            return Some(Self::Cushion { colour: c as u8 });
        }
        if let Some((wood, chest)) = item.boat_of() {
            return Some(Self::Boat { wood, chest });
        }
        Some(match item {
            Item::MINECART => Self::Rideable,
            Item::CHEST_MINECART => Self::Chest,
            Item::HOPPER_MINECART => Self::Hopper,
            Item::TNT_MINECART => Self::Tnt,
            Item::FURNACE_MINECART => Self::Furnace,
            Item::COMMAND_BLOCK_MINECART => Self::CommandBlock,
            _ => return None,
        })
    }

    /// A minecart on rails (Java `AbstractMinecart`), not a boat or a cushion.
    pub fn is_minecart(self) -> bool {
        self.boat().is_none() && self.cushion().is_none()
    }

    fn slots(self) -> usize {
        match self {
            Self::Chest | Self::Boat { chest: true, .. } => 27,
            Self::Hopper => 5,
            _ => 0,
        }
    }
}

/// Java 26.4.1 MinecartTNT.primeFuse and hurtServer both construct
/// explosion(cart, source.getEntity()). The DamageSource holds that entity
/// even if it dies before the fuse runs out (for example a creeper).
fn cart_blast_source(source: Cause, projectile: Option<ProjectileHit>, mobs: &[super::Mob]) -> Cause {
    // Another cart (or a block of TNT) already supplied the explosion
    // source. A chain can outlive the mob that started it.
    if source.tnt && source.kind == DamageType::PlayerExplosion {
        return source;
    }
    let by = crate::simulation::death_message::attacker(source);
    let text = match by {
        // AbstractArrow.onHitEntity and DamageSources.fireball use the
        // projectile itself when it has no owner. That still selects
        // player_explosion, but awards no living entity the kill.
        None => match projectile {
            None => return Cause::TNT,
            Some(ProjectileHit::Arrow { spectral: false, .. }) => "was blown up by Arrow",
            Some(ProjectileHit::Arrow { spectral: true, .. }) => "was blown up by Spectral Arrow",
            Some(ProjectileHit::SmallFireball) => "was blown up by Small Fireball",
        },
        Some(Owner::Player(_)) => Cause::PLAYER_EXPLOSION.text,
        Some(Owner::Mob(uid)) => {
            let fallback =
                if source.kind == DamageType::PlayerExplosion { source.text } else { "was blown up by a mob" };
            mobs.iter().find(|m| m.uid == uid).map_or(fallback, |m| super::crystal::blown_up_by(m.kind))
        }
    };
    Cause { tnt: true, by, text, ..Cause::PLAYER_EXPLOSION }
}

pub struct Minecart {
    /// v1.4 Track 5: command tags (`Entity.tags`), saved beside the record.
    pub tags: super::tags::Tags,
    pub map_data: super::flags::MapData,
    /// v1.6 Track 5: the score holder name (`getStringUUID`), given when a
    /// command first needs it ([`super::holder`]).
    pub uuid: super::holder::Uuid,
    pub id: u32,
    pub kind: CartKind,
    /// Bottom centre.
    pub pos: DVec3,
    pub previous_pos: DVec3,
    /// Blocks per tick.
    pub vel: DVec3,
    pub yaw: f32,
    /// v1.14 Track 19: the last tick's (`yRotO`), and how it lies on its
    /// rails this frame ([`look`]); neither is saved.
    pub previous_yaw: f32,
    pub rail: Option<look::RailPose>,
    /// v1.14 Track 19: the block a command set in it, saved as a tagged
    /// field when it has one.
    pub display: look::Display,
    pub(crate) flipped: bool,
    pub(crate) on_ground: bool,
    /// Player riding this cart, if any. Mobs store the cart id themselves.
    pub rider: Option<super::PlayerId>,
    pub second_rider: Option<super::PlayerId>,
    pub paddle: f32,
    underwater_ticks: u16,
    pub slots: [Option<Stack>; 27],
    /// TNT fuse in game ticks. `None` until an activator rail or damage ignites it.
    pub fuse: Option<u16>,
    /// MinecartTNT.ignitionSource. Only the live cart keeps it, even when
    /// a command edits its fuse. addAdditionalSaveData omits it.
    pub(super) ignition_source: Option<Cause>,
    /// Base strength and multiplier for the speed contribution to a TNT blast.
    pub(crate) explosion_power: f32,
    pub(crate) explosion_speed_factor: f32,
    /// Hopper cart on a powered activator rail.
    pub disabled: bool,
    /// Accumulated vehicle damage. Breaks above 40 and decays by 1 each tick.
    pub(crate) damage: f32,
    /// v1.14 Track 13: ticks a hit rocks it for, and which way first
    /// (`VehicleEntity.DATA_ID_HURT`, `DATA_ID_HURTDIR`; not saved).
    pub(crate) hurt_time: u8,
    pub(crate) hurt_back: bool,
    /// Powered activator rail this tick: drop the rider.
    pub eject: bool,
    fall_distance: f64,
    /// Ticks since a cushion last checked that it survives
    /// (`BlockAttachedEntity.ticksSinceLastCheck`).
    check_ticks: u16,
    /// A furnace cart's fuel in ticks (`MinecartFurnace.fuel`); it is lit
    /// while any is left.
    pub fuel: u16,
    /// A furnace cart's push in blocks per tick (`MinecartFurnace.push`):
    /// away from whoever fuelled it, then turned along the track.
    pub push: DVec3,
    /// Speed for a fall, crash or fuse explosion within tick_carts.
    /// Keep the real fuse intact: only a primed blast spares the track.
    pending_blast: Option<f64>,
    /// v1.0 Track 7: a boat's `AbstractBoat` state (never saved, as in Java).
    pub boat: boat::State,
    /// The controlling player's keys for this tick's boat step.
    pub boat_keys: Option<boat::Keys>,
    /// v1.1 Track 2 (FOO-04a): the boxes a boat collides with this tick
    /// (`AbstractBoat.canVehicleCollide`), filled by `tick_minecarts` before
    /// it moves. Not saved.
    pub(crate) solid_entities: Vec<crate::physics::EntityBox>,
    /// v1.1 Track 2: slid down honey this step, for the slide's effects.
    /// Not saved.
    pub(crate) honey_sliding: bool,
    /// Players and mobs aboard at the last tick (boat seats depend on it).
    pub passengers: u8,
    /// v1.0 Track 6: a boat's lead (`AbstractBoat implements Leashable`),
    /// saved after the riders.
    pub leash: Option<super::leash::Leash>,
    /// The saved holder to look up on the first leash tick in a new level.
    pub(super) portal_leash: Option<super::portal_travel::PortalLeash>,
    /// Ticks the lead's holder has been missing; never saved.
    pub(crate) leash_wait: u16,
    /// `LeashData.angularMomentum`; never saved.
    pub(crate) leash_spin: f64,
    /// R11b: where this boat's rope runs to (its holder's rope hold), for
    /// drawing; never saved.
    pub leash_pos: Option<DVec3>,
    pub rope: super::leash::RopeEnd,
    /// v1.0 final Track F2: ticks until it can use a portal again
    /// (`Entity.portalCooldown`; not saved).
    pub portal_cooldown: u16,
    /// v1.3 Track 4 (BLD-01d): sampled world skylight and block light (0..1)
    /// for cushions (`CushionRenderer`) and, since v1.14, boats (Track 13)
    /// and minecarts (Track 19).
    pub sky_light: f32,
    pub block_light: f32,
    /// v1.5 Track 4: a command block minecart's `BaseCommandBlock`, saved
    /// as a tagged last field ([`Minecart::serialize`]).
    pub command_block: crate::world::command_block::Base,
    /// `tickCount` and `lastActivated` (`MinecartCommandBlock`; not saved).
    age: u32,
    last_activated: u32,
    /// `activateMinecart` ran the command this tick: the command pass
    /// runs it ([`super::Entities::take_command_carts`]).
    pub command_due: bool,
    pub cage: Option<Box<spawner::Cage>>,
}

impl Minecart {
    /// v1.0 final F9: `CollisionContext.of(cart)`, Java 26.3's
    /// `EntityCollisionContext` for minecarts and boats alike (its
    /// `MinecartCollisionContext` serves only the experimental minecart
    /// movement): scaffolding holds a cart only from above and powder snow
    /// only once it has fallen more than 2.5 blocks.
    pub fn collision_context(&self) -> physics::CollisionContext {
        physics::CollisionContext::entity(self.pos.y, self.fall_distance, false)
    }

    /// Sample world sky and block light for a cushion at its seat probe, for
    /// a boat at its eyes (`Entity.getLightProbePosition`: 0.5625 up) and
    /// for a minecart at its own, 0.85 of its 0.7 up.
    pub fn sample_light(&mut self, world: &World) {
        let up = match self.kind {
            CartKind::Boat { .. } => 0.5625,
            CartKind::Cushion { .. } => 0.125,
            _ => 0.7 * 0.85,
        };
        let probe = self.pos + DVec3::Y * up;
        self.sky_light = super::sky_light(world, probe);
        self.block_light = world.block_light(probe.floor().as_ivec3()) as f32 / 15.0;
    }

    pub fn new(id: u32, kind: CartKind, pos: DVec3) -> Self {
        Self {
            tags: Default::default(),
            map_data: Default::default(),
            uuid: Default::default(),
            portal_cooldown: 0,
            sky_light: 1.0,
            block_light: 0.0,
            id,
            kind,
            pos,
            previous_pos: pos,
            vel: DVec3::ZERO,
            yaw: 0.0,
            previous_yaw: 0.0,
            rail: None,
            display: Default::default(),
            flipped: false,
            on_ground: false,
            rider: None,
            second_rider: None,
            paddle: 0.0,
            underwater_ticks: 0,
            slots: [None; 27],
            fuse: None,
            ignition_source: None,
            explosion_power: 4.,
            explosion_speed_factor: 1.,
            disabled: false,
            damage: 0.0,
            hurt_time: 0,
            hurt_back: false,
            eject: false,
            fall_distance: 0.0,
            check_ticks: 0,
            fuel: 0,
            push: DVec3::ZERO,
            pending_blast: None,
            boat: boat::State::default(),
            boat_keys: None,
            solid_entities: Vec::new(),
            honey_sliding: false,
            passengers: 0,
            leash: None,
            portal_leash: None,
            leash_wait: 0,
            leash_spin: 0.0,
            leash_pos: None,
            rope: Default::default(),
            command_block: Default::default(),
            age: 0,
            last_activated: 0,
            command_due: false,
            cage: (kind == CartKind::Spawner).then(Box::default),
        }
    }

    /// A furnace cart with fuel left (`MinecartFurnace.hasFuel`): it smokes
    /// and its furnace shows lit.
    pub fn has_fuel(&self) -> bool {
        self.kind == CartKind::Furnace && self.fuel > 0
    }

    /// `MinecartFurnace.addFuel`: coal or charcoal adds 3600 ticks unless
    /// that would pass 32000, and pushes the cart away from `from` (the
    /// fuelling player's feet). Returns whether the item was used.
    pub fn add_fuel(&mut self, from: DVec3, item: Item) -> bool {
        if self.kind != CartKind::Furnace || !is_furnace_fuel(item) || self.fuel + FUEL_PER_ITEM > MAX_FUEL {
            return false;
        }
        self.fuel += FUEL_PER_ITEM;
        self.push = (self.pos - from).with_y(0.0);
        true
    }

    /// MinecartTNT.tick runs after movement. A positive fuse counts down,
    /// including to zero. A fuse already at zero explodes on this tick.
    fn tick_fuse(&mut self) {
        if let Some(fuse) = &mut self.fuse {
            if *fuse == 0 {
                self.pending_blast.get_or_insert(self.vel.with_y(0.0).length());
            } else {
                *fuse -= 1;
            }
        }
    }

    /// `getMaxSpeed`: Java's 0.4 blocks a tick (0.2 in water), halved for a
    /// furnace cart on land and three quarters of it in water.
    fn max_speed(&self, in_water: bool) -> f64 {
        let base = if in_water { WATER_MAX_SPEED } else { MAX_SPEED };
        match self.kind {
            CartKind::Furnace if in_water => base * FURNACE_SPEED_WATER,
            CartKind::Furnace => base * FURNACE_SPEED_LAND,
            _ => base,
        }
    }

    pub fn aabb(&self) -> (DVec3, DVec3) {
        self.shape().aabb(self.pos)
    }

    pub fn shape(&self) -> Shape {
        if self.kind.cushion().is_some() {
            return crate::world::colour_blocks::cushion::SHAPE;
        }
        if self.kind.boat().is_some() { Shape::new(0.6875, 0.5625) } else { SHAPE }
    }
    pub fn seat_for(&self, player: super::PlayerId) -> Option<DVec3> {
        let index = if self.rider == Some(player) {
            0
        } else if self.second_rider == Some(player) {
            1
        } else {
            return None;
        };
        Some(self.passenger_seat(index))
    }
    pub fn passenger_seat(&self, index: usize) -> DVec3 {
        if self.kind.cushion().is_some() {
            return crate::world::colour_blocks::cushion::seat(self.pos);
        }
        if self.kind.boat().is_some() {
            // A player's feet: the attachment point less its own 0.6.
            let count = usize::from(self.passengers).max(index + 1);
            self.pos + self.boat_attachment(index, count, false) - DVec3::Y * boat::PLAYER_ATTACHMENT
        } else {
            // v1.0 Track 7b: `Entity.positionRider` puts a player's feet at
            // the cart's attachment point less the player's own vehicle
            // attachment (`Avatar.DEFAULT_VEHICLE_ATTACHMENT`, 0.6): 0.4125
            // under the cart's feet. The camera follows the rider's eyes.
            self.pos + DVec3::Y * (SEAT - boat::PLAYER_ATTACHMENT)
        }
    }
    pub fn occupied(&self) -> bool {
        self.rider.is_some() || self.second_rider.is_some()
    }

    /// Boat attachments depend on the number of direct riders, including
    /// before the first tick after loading. Return the first mob's index.
    pub(super) fn update_seats(&mut self, mobs: usize) -> usize {
        let players = usize::from(self.rider.is_some()) + usize::from(self.second_rider.is_some());
        self.passengers = (players + mobs).min(255) as u8;
        players
    }

    pub fn slot_count(&self) -> usize {
        self.kind.slots()
    }

    /// Java container comparator output for a chest or hopper cart.
    pub fn comparator_signal(&self) -> u8 {
        let n = self.slot_count();
        if n == 0 {
            return 0;
        }
        let mut fullness = 0.0f64;
        let mut nonempty = false;
        for stack in self.slots[..n].iter().flatten() {
            fullness += stack.count as f64 / stack.max() as f64;
            nonempty = true;
        }
        ((fullness / n as f64 * 14.0).floor() as u8 + u8::from(nonempty)).min(15)
    }

    /// `VehicleEntity.hurtServer`: a hit for `damage` adds ten times it,
    /// and past 40 the vehicle breaks. Creative breaks it at once.
    pub fn hurt_by(&mut self, creative: bool, damage: f32) -> Option<Item> {
        if !creative && self.map_data.has(Flag::Invulnerable) {
            return None;
        }
        self.hurt_after_check(creative, damage)
    }

    fn hurt_after_check(&mut self, creative: bool, damage: f32) -> Option<Item> {
        // `BlockAttachedEntity.hurtServer`: any hit breaks a cushion.
        if self.kind.cushion().is_some() {
            return Some(self.kind.item());
        }
        self.take_hit(damage);
        (creative || self.damage > 40.0).then(|| self.kind.item())
    }

    /// `VehicleEntity.hurtServer`: ten times the `damage`, and ten ticks of
    /// rocking, the other way round from the last hit's.
    fn take_hit(&mut self, damage: f32) {
        self.damage += damage * 10.0;
        self.hurt_time = 10;
        self.hurt_back = !self.hurt_back;
    }

    /// The feet of mob passenger `index`: the vehicle's attachment point
    /// less the mob's own vehicle attachment (`EntityType.ridingOffset`,
    /// scaled with a baby).
    pub fn mob_seat(&self, index: usize, mob: &super::Mob) -> DVec3 {
        if self.kind.cushion().is_some() {
            return self.passenger_seat(index);
        }
        let scale = if mob.baby { 0.5 } else { 1.0 };
        let attach = -riding_offset(mob.kind) * scale;
        if self.kind.boat().is_none() {
            // `AbstractMinecart.getPassengerAttachmentPoint`.
            let lowered = matches!(mob.kind, super::MobKind::Villager | super::MobKind::WanderingTrader);
            let seat = if lowered { LOWERED_SEAT } else { SEAT };
            return self.pos + DVec3::Y * (seat - attach);
        }
        let count = usize::from(self.passengers).max(index + 1);
        self.pos + self.boat_attachment(index, count, mob.kind.is_java_animal()) - DVec3::Y * attach
    }

    /// `AbstractBoat.clampRotation` for a mob aboard: it faces the boat's
    /// way, or sideways when an animal fills the last seat.
    pub fn boat_mob_yaw(&self, mob: &super::Mob) -> Option<f32> {
        self.kind.boat()?;
        let full = usize::from(self.passengers) >= self.kind.seats();
        let turn =
            if mob.kind.is_breedable() && full { if mob.uid.is_multiple_of(2) { 90.0f32 } else { 270.0 } } else { 0.0 };
        Some(self.yaw + turn.to_radians())
    }

    pub fn step(&mut self, world: &World, passenger: DVec3, mob_passenger: bool) {
        if !world.is_loaded(self.pos.floor().as_ivec3()) {
            return;
        }
        if self.kind.cushion().is_some() {
            // Cushions don't move; `tick_minecarts` checks what holds them.
            self.check_ticks = self.check_ticks.saturating_add(1);
            return;
        }
        self.age = self.age.wrapping_add(1);
        self.damage = (self.damage - 1.0).max(0.0);
        self.hurt_time = self.hurt_time.saturating_sub(1);
        self.eject = false;
        if self.kind.boat().is_some() {
            let keys = self.boat_keys.take();
            self.step_boat(world, keys);
            return;
        }
        // `isInWater` counts a waterlogged block's water too, so a cart on a
        // wet rail is in water.
        let in_water = physics::touches_block(world, self.pos, SHAPE, Block::holds_water);
        if !self.map_data.has(Flag::NoGravity) {
            self.vel.y -= if in_water { WATER_GRAVITY } else { GRAVITY };
        }
        let on_rail = rail_cell(world, self.pos);
        if let Some((cell, block)) = on_rail {
            self.fall_distance = 0.0;
            self.move_along(world, cell, block, passenger, mob_passenger, in_water);
            self.on_ground = false;
        } else {
            self.come_off(world, in_water);
        }
        // v1.0 R15b (ENV-01a): `OldMinecartBehavior.tick`'s
        // `applyEffectsFromBlocks` after the move: a bubble column lifts or
        // drags the cart with `Entity`'s caps and clears its fall.
        let (min, max) = SHAPE.aabb(self.pos);
        if let Some(dy) = crate::world::bubble::apply(|p| world.get_block(p), min, max, self.vel.y) {
            self.vel.y = dy;
            self.fall_distance = 0.0;
        }
        let dx = self.previous_pos.x - self.pos.x;
        let dz = self.previous_pos.z - self.pos.z;
        if dx * dx + dz * dz > 0.001 {
            let mut yaw = dz.atan2(dx) as f32;
            if self.flipped {
                yaw += std::f32::consts::PI;
            }
            let turn = wrap_radians(yaw - self.yaw);
            if turn < -2.967 || turn >= 2.967 {
                yaw += std::f32::consts::PI;
                self.flipped = !self.flipped;
            }
            self.yaw = yaw;
        }
        // `MinecartFurnace.tick`, after the move: burn a tick of fuel, and
        // stop pushing once it runs out.
        if self.kind == CartKind::Furnace {
            self.fuel = self.fuel.saturating_sub(1);
            if self.fuel == 0 {
                self.push = DVec3::ZERO;
            }
        }
        if self.kind == CartKind::Tnt {
            self.tick_fuse();
        }
    }

    fn move_along(
        &mut self,
        world: &World,
        cell: IVec3,
        block: Block,
        passenger: DVec3,
        mob_passenger: bool,
        in_water: bool,
    ) {
        let max_speed = self.max_speed(in_water);
        let slope = if in_water { SLOPE * 0.2 } else { SLOPE };
        let shape = block.rail_shape().unwrap_or(RailShape::NorthSouth);
        let kind = rails::kind(block);
        let powered = kind == Some(RailKind::Powered) && rails::is_powered(block);
        let mut brake = kind == Some(RailKind::Powered) && !rails::is_powered(block);
        let activator = kind == Some(RailKind::Activator) && rails::is_powered(block);
        if self.kind == CartKind::Hopper && kind == Some(RailKind::Activator) {
            self.disabled = activator;
        }
        if activator && (self.rider.is_some() || mob_passenger) {
            self.eject = true;
        }
        // v1.14 Track 19: `Minecart.activateMinecart` rocks a plain cart as
        // a hit does, over and over while it stands there.
        if activator && self.kind == CartKind::Rideable && self.hurt_time == 0 {
            self.hurt_back = !self.hurt_back;
            self.hurt_time = 10;
            self.damage = 50.0;
        }
        if self.kind == CartKind::Tnt && activator && self.fuse.is_none() {
            self.fuse = Some(80);
        }
        // v1.5 Track 4: `MinecartCommandBlock.activateMinecart`: on a
        // powered activator rail, at most once every `ACTIVATION_DELAY` (4)
        // ticks.
        if self.kind == CartKind::CommandBlock && activator && self.age.wrapping_sub(self.last_activated) >= 4 {
            self.command_due = true;
            self.last_activated = self.age;
        }
        let mut y = cell.y as f64;
        match shape {
            RailShape::AscendingEast => {
                self.vel.x -= slope;
                y += 1.0;
            }
            RailShape::AscendingWest => {
                self.vel.x += slope;
                y += 1.0;
            }
            RailShape::AscendingNorth => {
                self.vel.z += slope;
                y += 1.0;
            }
            RailShape::AscendingSouth => {
                self.vel.z -= slope;
                y += 1.0;
            }
            _ => {}
        }
        let (e0, e1) = shape.exits();
        let mut dx = (e1.x - e0.x) as f64;
        let mut dz = (e1.z - e0.z) as f64;
        let span = (dx * dx + dz * dz).sqrt().max(1e-6);
        if self.vel.x * dx + self.vel.z * dz < 0.0 {
            dx = -dx;
            dz = -dz;
        }
        let horiz = self.vel.x.hypot(self.vel.z).min(2.0);
        self.vel.x = horiz * dx / span;
        self.vel.z = horiz * dz / span;
        let pushing = passenger.x * passenger.x + passenger.z * passenger.z;
        if pushing > 1.0e-4 && self.vel.x * self.vel.x + self.vel.z * self.vel.z < 0.01 {
            self.vel.x += passenger.x * 0.1;
            self.vel.z += passenger.z * 0.1;
            brake = false;
        }
        if brake {
            let speed = self.vel.x.hypot(self.vel.z);
            if speed < 0.03 {
                self.vel = DVec3::ZERO;
            } else {
                self.vel.x *= 0.5;
                self.vel.z *= 0.5;
                self.vel.y = 0.0;
            }
        }
        let (x0, z0, lx, lz) = segment(cell, e0, e1);
        let t = if lx == 0.0 {
            self.pos.z - cell.z as f64
        } else if lz == 0.0 {
            self.pos.x - cell.x as f64
        } else {
            ((self.pos.x - x0) * lx + (self.pos.z - z0) * lz) * 2.0
        };
        let before = rail_point(world, self.pos);
        self.pos.x = x0 + lx * t;
        self.pos.y = y;
        self.pos.z = z0 + lz * t;
        let scale = if self.rider.is_some() || mob_passenger { 0.75 } else { 1.0 };
        let delta = DVec3::new(
            (scale * self.vel.x).clamp(-max_speed, max_speed),
            0.0,
            (scale * self.vel.z).clamp(-max_speed, max_speed),
        );
        let mut velocity = self.vel * 20.0;
        let speed = self.vel.x.hypot(self.vel.z);
        let context = Some(self.collision_context());
        // v1.0 round 2 R1: cobwebs and powder snow (`makeStuckInBlock`).
        let (min, max) = self.aabb();
        let delta = match physics::stuck_multiplier(world, min, max, None) {
            Some(stuck) => {
                self.vel = DVec3::ZERO;
                velocity = DVec3::ZERO;
                delta * stuck
            }
            None => delta,
        };
        let hit =
            physics::move_box_with(world, &mut self.pos, &mut velocity, delta, SHAPE, context, &self.solid_entities);
        if self.kind == CartKind::Tnt && hit.horizontal && speed >= 0.1 {
            self.pending_blast = Some(speed);
        }
        self.vel = velocity / 20.0;
        let fx = self.pos.x.floor() as i32 - cell.x;
        let fz = self.pos.z.floor() as i32 - cell.z;
        if e0.y != 0 && fx == e0.x && fz == e0.z {
            self.pos.y += e0.y as f64;
        } else if e1.y != 0 && fx == e1.x && fz == e1.z {
            self.pos.y += e1.y as f64;
        }
        self.vel = self.natural_slowdown(self.vel, mob_passenger, in_water);
        if let Some(snapped) = rail_point(world, self.pos) {
            if let Some(from) = before {
                let dh = (from.y - snapped.y) * 0.05;
                let speed = self.vel.x.hypot(self.vel.z);
                if speed > 0.0 {
                    let scale = (speed + dh) / speed;
                    self.vel.x *= scale;
                    self.vel.z *= scale;
                }
            }
            self.pos.y = snapped.y;
        }
        let nx = self.pos.x.floor() as i32;
        let nz = self.pos.z.floor() as i32;
        if nx != cell.x || nz != cell.z {
            let speed = self.vel.x.hypot(self.vel.z);
            self.vel.x = speed * (nx - cell.x) as f64;
            self.vel.z = speed * (nz - cell.z) as f64;
        }
        if powered {
            let speed = self.vel.x.hypot(self.vel.z);
            if speed > 0.01 {
                self.vel.x += self.vel.x / speed * 0.06;
                self.vel.z += self.vel.z / speed * 0.06;
            } else if matches!(shape, RailShape::EastWest | RailShape::NorthSouth) {
                let (vx, vz) = nudge(world, cell, shape);
                self.vel.x = vx;
                self.vel.z = vz;
            }
        }
    }

    /// Java `AbstractMinecart.getMotionDirection`: the horizontal axis the cart rolls along,
    /// as a unit step (the clockwise neighbour of the yaw direction, opposite when flipped).
    fn motion_direction(&self) -> IVec3 {
        // `Direction.fromYRot` over south, west, north, east; yaw is a Java-style y rotation.
        const AROUND: [IVec3; 4] = [IVec3::Z, IVec3::NEG_X, IVec3::NEG_Z, IVec3::X];
        let quadrant = ((self.yaw.to_degrees() as f64 / 90.0 + 0.5).floor() as i64).rem_euclid(4) as usize;
        let clockwise = AROUND[(quadrant + 1) % 4];
        if self.flipped { AROUND[(quadrant + 3) % 4] } else { clockwise }
    }

    /// Java `AbstractMinecart.getDismountLocationForPassenger` for a standing, crouching or
    /// swimming player: the first of the eight cells around the cart (sideways first), at
    /// the heights 0, +1, -1 (0, +1 swimming), whose floor is valid and whose box is free.
    pub(super) fn dismount_position(&self, world: &World) -> DVec3 {
        // A cushion keeps `Entity.getDismountLocationForPassenger`: its
        // centre, at the top of its box.
        if self.kind.cushion().is_some() {
            return DVec3::new(self.pos.x, self.aabb().1.y, self.pos.z);
        }
        let motion = self.motion_direction();
        let clockwise = IVec3::new(-motion.z, 0, motion.x);
        let offsets = [
            clockwise,
            -clockwise,
            -motion + clockwise,
            -motion - clockwise,
            motion + clockwise,
            motion - clockwise,
            -motion,
            motion,
        ];
        let cell = self.pos.floor().as_ivec3();
        let player_half = crate::player::SHAPE.half_width;
        // Standing, crouching, swimming: height and the cell rows tried for each.
        let poses: [(f64, &[i32]); 3] = [(1.8, &[0, 1, -1]), (1.5, &[0, 1, -1]), (0.6, &[0, 1])];
        for (height, rows) in poses {
            let shape = Shape::new(player_half, height);
            for &dy in rows {
                for offset in offsets {
                    let at = cell + IVec3::new(offset.x, dy, offset.z);
                    let floor = match physics::collision_top(world, at) {
                        Some(top) => top,
                        None => match physics::collision_top(world, at - IVec3::Y) {
                            Some(below) if below >= 1.0 => below - 1.0,
                            _ => continue,
                        },
                    };
                    if floor >= 1.0 {
                        continue;
                    }
                    let pos = DVec3::new(at.x as f64 + 0.5, at.y as f64 + floor, at.z as f64 + 0.5);
                    if crate::world::dismount::can_dismount_to(world, pos, shape) {
                        return pos;
                    }
                }
            }
        }
        DVec3::new(self.pos.x, self.aabb().1.y, self.pos.z)
    }

    /// `applyNaturalSlowdown` once a tick on the rails. A chest or hopper
    /// cart slows less the fuller it is (in floats, as
    /// `AbstractMinecartContainer`); a furnace cart first adds its push,
    /// turned along the track (`MinecartFurnace`).
    fn natural_slowdown(&mut self, vel: DVec3, mob_passenger: bool, in_water: bool) -> DVec3 {
        if self.slot_count() > 0 {
            let mut drag = 0.98f32 + (15 - self.comparator_signal()) as f32 * 0.001f32;
            if in_water {
                drag *= 0.95f32;
            }
            let drag = f64::from(drag);
            return DVec3::new(vel.x * drag, 0.0, vel.z * drag);
        }
        let mut vel = vel;
        if self.kind == CartKind::Furnace {
            if self.push.length_squared() > 1.0e-7 {
                self.push = push_along(self.push, vel);
                vel = DVec3::new(vel.x * 0.8, 0.0, vel.z * 0.8) + self.push;
                if in_water {
                    vel *= 0.1;
                }
            } else {
                vel = DVec3::new(vel.x * 0.98, 0.0, vel.z * 0.98);
            }
        }
        let drag = if self.rider.is_some() || self.second_rider.is_some() || mob_passenger { 0.997 } else { 0.96 };
        let mut out = DVec3::new(vel.x * drag, 0.0, vel.z * drag);
        if in_water {
            out *= WATER_SLOWDOWN;
        }
        out
    }

    fn come_off(&mut self, world: &World, in_water: bool) {
        let max_speed = self.max_speed(in_water);
        self.vel.x = self.vel.x.clamp(-max_speed, max_speed);
        self.vel.z = self.vel.z.clamp(-max_speed, max_speed);
        if self.on_ground {
            self.vel *= 0.5;
        }
        let mut vel = self.vel * 20.0;
        let from_y = self.pos.y;
        let speed = self.vel.x.hypot(self.vel.z);
        let context = Some(self.collision_context());
        // v1.0 round 2 R1: cobwebs and powder snow (`makeStuckInBlock`).
        let mut delta = self.vel;
        let (min, max) = self.aabb();
        if let Some(stuck) = physics::stuck_multiplier(world, min, max, None) {
            delta *= stuck;
            self.vel = DVec3::ZERO;
            vel = DVec3::ZERO;
        }
        let hit = physics::move_box_with(world, &mut self.pos, &mut vel, delta, SHAPE, context, &self.solid_entities);
        self.fall_distance += (from_y - self.pos.y).max(0.0);
        if self.kind == CartKind::Tnt {
            if hit.on_ground && self.fall_distance >= 3.0 {
                self.pending_blast = Some(self.fall_distance / 10.0);
            } else if hit.horizontal && speed >= 0.1 {
                self.pending_blast = Some(speed);
            }
        }
        if hit.on_ground {
            self.fall_distance = 0.0;
        }
        self.vel = vel / 20.0;
        self.on_ground = hit.on_ground;
        if !hit.on_ground {
            self.vel *= AIR_DRAG;
        }
        // v1.1 Track 2 (PLY-02c): honey's side slows its fall.
        if let Some(slide) = physics::honey_slide(world, self.pos, SHAPE, hit.on_ground, self.vel) {
            self.vel = slide;
            self.fall_distance = 0.0;
            self.honey_sliding = true;
        }
    }

    /// Comma-separated fields for the level file and LAN. Type-specific
    /// state follows the fifteen common fields.
    pub fn serialize(&self) -> String {
        self.serialize_with(true)
    }

    /// v1.5: the record a LAN snapshot carries, without a command block
    /// minecart's command and output (guests get those only in the edit
    /// screen's data), so a long command can't crowd the snapshot.
    pub fn serialize_for_lan(&self) -> String {
        self.map_data.for_guest(self.uuid, self.serialize_with(false))
    }

    fn serialize_with(&self, save: bool) -> String {
        let slots: Vec<_> = self.slots.iter().map(|s| stack_to_string(*s)).collect();
        let furnace = if self.kind == CartKind::Furnace {
            format!(",{},{},{}", self.fuel, self.push.x, self.push.z)
        } else {
            String::new()
        };
        let leash = match self.leash {
            Some(l) if self.kind.boat().is_some() => format!(",{}", super::leash::leash_code(l)),
            _ => String::new(),
        };
        // R9: Java's `PortalCooldown`, a tagged last field while it runs.
        let cooldown = if save { super::portal_travel::cooldown_field(self.portal_cooldown) } else { String::new() };
        // v1.5 Track 4: a command block minecart's Java tags, as hex JSON.
        let command = if save && self.kind == CartKind::CommandBlock {
            command_field(&self.command_block)
        } else {
            String::new()
        };
        // v1.14 Track 19: a guest is sent it beside the record.
        let display = if save { self.display_field() } else { String::new() };
        let mut data = self.map_data;
        if !save {
            data.flags = if self.kind.is_minecart() { data.flags.with_local_sounds() } else { data.flags.visual() };
        }
        let flags = data.field();
        let cage = self.cage.as_deref().map_or_else(String::new, |c| c.field());
        let blast = if self.kind == CartKind::Tnt && (self.explosion_power != 4. || self.explosion_speed_factor != 1.) {
            format!(",{},{}", self.explosion_power, self.explosion_speed_factor)
        } else {
            String::new()
        };
        format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}{furnace}{leash}{cage}{blast}{command}{display}{cooldown}{flags}",
            self.id,
            self.kind.code(),
            self.pos.x,
            self.pos.y,
            self.pos.z,
            self.vel.x,
            self.vel.y,
            self.vel.z,
            self.yaw,
            u8::from(self.flipped),
            u8::from(self.disabled),
            self.fuse.map(|f| f as i32).unwrap_or(-1),
            self.rider.map(|id| id.0 as i64).unwrap_or(-1),
            slots.join("|"),
            self.second_rider.map(|id| id.0 as i64).unwrap_or(-1),
        )
    }

    pub fn deserialize(text: &str) -> Option<Self> {
        let mut fields: Vec<&str> = text.split(',').collect();
        let uuid = super::flags::MapData::take_outline(&mut fields);
        let data = super::flags::MapData::take_field(&mut fields);
        let cooldown = super::portal_travel::take_cooldown_field(&mut fields).unwrap_or(0);
        let display = look::take_display_field(&mut fields);
        let command = take_command_field(&mut fields);
        let mut parts = fields.into_iter();
        let id: u32 = parts.next()?.parse().ok()?;
        let kind = CartKind::from_u8(parts.next()?.parse().ok()?)?;
        let pos = DVec3::new(parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
        let vel = DVec3::new(parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
        if !pos.is_finite() || !vel.is_finite() {
            return None;
        }
        let yaw: f32 = parts.next()?.parse().ok()?;
        if !yaw.is_finite() {
            return None;
        }
        let flipped = parts.next()? == "1";
        let disabled = parts.next()? == "1";
        let fuse: i32 = parts.next()?.parse().ok()?;
        let rider: i64 = parts.next()?.parse().ok()?;
        if !(-1..=u32::MAX as i64).contains(&rider) {
            return None;
        }
        let slot_text = parts.next()?;
        let second: i64 = parts.next().unwrap_or("-1").parse().ok()?;
        if !(-1..=u32::MAX as i64).contains(&second) {
            return None;
        }
        // The older records end here. Use each kind's defaults for missing fields.
        let mut cart = Self::new(id, kind, pos);
        match parts.next() {
            Some(code) if kind == CartKind::Spawner => {
                cart.cage = Some(Box::new(spawner::Cage::parse(code)?));
            }
            Some(power) if kind == CartKind::Tnt => {
                cart.explosion_power = power.parse().ok()?;
                cart.explosion_speed_factor = parts.next()?.parse().ok()?;
                if !(0.0..=128.).contains(&cart.explosion_power) || !(0.0..=128.).contains(&cart.explosion_speed_factor)
                {
                    return None;
                }
            }
            // A boat's lead (v1.0 Track 6); older saves have none.
            Some(code) if kind.boat().is_some() => {
                cart.leash = Some(super::leash::leash_from_code(code)?);
            }
            Some(fuel) if kind == CartKind::Furnace => {
                let fuel: u16 = fuel.parse().ok()?;
                let push = DVec3::new(parts.next()?.parse().ok()?, 0.0, parts.next()?.parse().ok()?);
                if fuel > MAX_FUEL || !push.is_finite() {
                    return None;
                }
                cart.fuel = fuel;
                cart.push = push;
            }
            Some(_) => return None,
            None => {}
        }
        if parts.next().is_some() {
            return None;
        }
        cart.map_data = data;
        cart.uuid = uuid;
        cart.portal_cooldown = cooldown;
        if kind == CartKind::CommandBlock {
            cart.command_block = command.unwrap_or_default();
        }
        cart.load_display(display);
        cart.second_rider = (second >= 0).then_some(super::PlayerId(second as u32));
        cart.vel = vel;
        (cart.yaw, cart.previous_yaw) = (yaw, yaw);
        cart.flipped = flipped;
        cart.disabled = disabled;
        if !(-1..=u16::MAX as i32).contains(&fuse) {
            return None;
        }
        cart.fuse = (fuse >= 0).then_some(fuse as u16);
        cart.rider = (rider >= 0).then_some(super::PlayerId(rider as u32));
        if slot_text.split('|').count() != 27 {
            return None;
        }
        for (i, piece) in slot_text.split('|').enumerate() {
            cart.slots[i] = stack_from_str(piece)?;
        }
        Some(cart)
    }
}

/// v1.5 Track 4: a command block minecart's `BaseCommandBlock` as a tagged
/// field (`,cb=` and the hex of its JSON, so no comma or semicolon of the
/// command reaches the record).
fn command_field(base: &crate::world::command_block::Base) -> String {
    let mut map = serde_json::Map::new();
    base.save(&mut map);
    let text = serde_json::Value::Object(map).to_string();
    let hex: String = text.bytes().map(|b| format!("{b:02x}")).collect();
    format!(",cb={hex}")
}

/// Splits a [`command_field`] off the end of a record's fields.
fn take_command_field(fields: &mut Vec<&str>) -> Option<crate::world::command_block::Base> {
    let hex = fields.last()?.strip_prefix("cb=")?;
    let bytes: Option<Vec<u8>> =
        (0..hex.len()).step_by(2).map(|i| hex.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect();
    let value: serde_json::Value = serde_json::from_slice(&bytes?).ok()?;
    fields.pop();
    Some(crate::world::command_block::Base::load(&value))
}

/// v0.17 Track D1: the minecart sounds. `Rolling` is
/// `entity.minecart.riding`, heard from every moving cart
/// (`MinecartSoundInstance`); `Inside` and `InsideUnderwater` are
/// `entity.minecart.inside` and its underwater form, heard only by the
/// cart's rider, without distance falloff (`RidingMinecartSoundInstance`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    Rolling,
    Inside,
    InsideUnderwater,
}

impl Cue {
    pub const ALL: [Cue; 3] = [Cue::Rolling, Cue::Inside, Cue::InsideUnderwater];
}

/// `MinecartSoundInstance.tick`: the rolling sound's volume for a cart's
/// horizontal speed in blocks per tick, `lerp(clamp(speed, 0, 0.5), 0,
/// 0.7)`, silent below 0.01. Its pitch stays 1: the class keeps its own
/// `pitch` field, which shadows the one the sound engine reads.
pub fn rolling_volume(speed: f64) -> f32 {
    let speed = speed as f32;
    if speed >= 0.01 { speed.clamp(0.0, 0.5) * 0.7 } else { 0.0 }
}

/// `RidingEntitySoundInstance.tick` as `LocalPlayer.startRiding` sets it up
/// for a minecart: `clampedLerp(speed, 0, 0.75)`, silent below 0.01.
pub fn inside_volume(speed: f64) -> f32 {
    let speed = speed as f32;
    if speed >= 0.01 { speed.clamp(0.0, 1.0) * 0.75 } else { 0.0 }
}

/// `MinecartFurnace.calculateNewPushAlong`: once both the push and the
/// motion are big enough, the push turns to the motion's line, keeping its
/// length (`Vec3.projectedOn`, then `normalize().scale(length)`).
fn push_along(push: DVec3, vel: DVec3) -> DVec3 {
    if push.with_y(0.0).length_squared() > 1.0e-4 && vel.with_y(0.0).length_squared() > 0.001 {
        let projected = vel * (push.dot(vel) / vel.length_squared());
        java_normalize(projected) * push.length()
    } else {
        push
    }
}

/// `Vec3.normalize`: zero below a length of 1e-5.
fn java_normalize(v: DVec3) -> DVec3 {
    let length = v.length();
    if length < 1.0e-5 { DVec3::ZERO } else { v / length }
}

/// Coal and charcoal (`#furnace_minecart_fuel`).
pub fn is_furnace_fuel(item: Item) -> bool {
    if let Some(v) = crate::datapack::game_tags::item(crate::datapack::game_tags::ItemTag::FurnaceMinecartFuel, item) {
        return v;
    }
    item == Item::COAL || item == Item::CHARCOAL
}

fn wrap_radians(v: f32) -> f32 {
    let mut a = v % std::f32::consts::TAU;
    if a < -std::f32::consts::PI {
        a += std::f32::consts::TAU;
    } else if a >= std::f32::consts::PI {
        a -= std::f32::consts::TAU;
    }
    a
}

fn segment(cell: IVec3, e0: IVec3, e1: IVec3) -> (f64, f64, f64, f64) {
    let x0 = cell.x as f64 + 0.5 + e0.x as f64 * 0.5;
    let z0 = cell.z as f64 + 0.5 + e0.z as f64 * 0.5;
    let x1 = cell.x as f64 + 0.5 + e1.x as f64 * 0.5;
    let z1 = cell.z as f64 + 0.5 + e1.z as f64 * 0.5;
    (x0, z0, x1 - x0, z1 - z0)
}

/// Java `getPos`: the point on the rail curve under a world position.
fn rail_point(world: &World, pos: DVec3) -> Option<DVec3> {
    let (cell, block) = rail_cell(world, pos)?;
    let shape = block.rail_shape()?;
    let (e0, e1) = shape.exits();
    let (x0, z0, lx, lz) = segment(cell, e0, e1);
    let mut y0 = cell.y as f64 + 0.0625 + e0.y as f64 * 0.5;
    let y1 = cell.y as f64 + 0.0625 + e1.y as f64 * 0.5;
    let ly = (y1 - y0) * 2.0;
    let t = if lx == 0.0 {
        pos.z - cell.z as f64
    } else if lz == 0.0 {
        pos.x - cell.x as f64
    } else {
        ((pos.x - x0) * lx + (pos.z - z0) * lz) * 2.0
    };
    let mut y = y0 + ly * t;
    if ly < 0.0 {
        y += 1.0;
    } else if ly > 0.0 {
        y += 0.5;
    }
    y0 = y;
    Some(DVec3::new(x0 + lx * t, y0, z0 + lz * t))
}

/// The rail in this cell, or one below when the cart is raised on a slope.
pub fn rail_cell(world: &World, pos: DVec3) -> Option<(IVec3, Block)> {
    let mut cell = pos.floor().as_ivec3();
    if world.get_block(cell - IVec3::Y).is_some_and(Block::in_rails_tag) {
        cell.y -= 1;
    }
    let block = world.get_block(cell)?;
    (block.is_rail() && block.in_rails_tag()).then_some((cell, block))
}

fn nudge(world: &World, cell: IVec3, shape: RailShape) -> (f64, f64) {
    let solid = |d: IVec3| world.get_block(cell + d).is_some_and(|b| b.is_opaque());
    match shape {
        RailShape::EastWest if solid(IVec3::NEG_X) => (0.02, 0.0),
        RailShape::EastWest if solid(IVec3::X) => (-0.02, 0.0),
        RailShape::NorthSouth if solid(IVec3::NEG_Z) => (0.0, 0.02),
        RailShape::NorthSouth if solid(IVec3::Z) => (0.0, -0.02),
        _ => (0.0, 0.0),
    }
}

/// Limit entity use/attack reach to the first selected block's actual outline.
pub fn interaction_reach(world: &World, eye: DVec3, dir: DVec3, reach: f64) -> f64 {
    world.entity_pick_reach(eye, dir, reach)
}

/// Push two carts apart the way `AbstractMinecart.push` does, once per pair.
pub fn push_pair(a: &mut Minecart, b: &mut Minecart) {
    let dx = b.pos.x - a.pos.x;
    let dz = b.pos.z - a.pos.z;
    let dist2 = dx * dx + dz * dz;
    if dist2 < 1.0e-4 {
        return;
    }
    let (min_a, max_a) = a.aabb();
    let (min_b, max_b) = b.aabb();
    if max_a.x + 0.2 < min_b.x || max_b.x + 0.2 < min_a.x || max_a.z + 0.2 < min_b.z || max_b.z + 0.2 < min_a.z {
        return;
    }
    if max_a.y < min_b.y || max_b.y < min_a.y {
        return;
    }
    let dist = dist2.sqrt();
    let scale = (1.0 / dist).min(1.0) * 0.05;
    let (nx, nz) = (dx / dist * scale, dz / dist * scale);
    let mx = (b.vel.x + a.vel.x) * 0.5;
    let mz = (b.vel.z + a.vel.z) * 0.5;
    a.vel.x = a.vel.x * 0.2 + (mx - nx);
    a.vel.z = a.vel.z * 0.2 + (mz - nz);
    b.vel.x = b.vel.x * 0.2 + (mx + nx);
    b.vel.z = b.vel.z * 0.2 + (mz + nz);
}

impl super::Entities {
    /// Using a cart item succeeds only on a rail, including its slope height.
    pub fn place_cart(&mut self, world: &World, kind: CartKind, cell: IVec3) -> Option<u32> {
        // Cushions go on top faces (`colour_blocks::cushion::placement`).
        if kind.cushion().is_some() {
            return None;
        }
        if kind.boat().is_some() {
            let block = world.get_block(cell)?;
            let pos = cell.as_dvec3() + DVec3::new(0.5, if block.is_water() { 0.45 } else { 0.0 }, 0.5);
            if physics::overlaps_solid(world, pos, Shape::new(0.6875, 0.5625)) {
                return None;
            }
            let id = self.spawn_cart(kind, pos);
            if let Some(boat) = self.cart_mut(id) {
                boat.sample_light(world);
            }
            return Some(id);
        }
        let block = world.get_block(cell).filter(|b| b.in_rails_tag())?;
        let height = if block.rail_shape().is_some_and(|shape| shape.is_ascending()) { 0.5 } else { 0.0 };
        Some(self.spawn_cart(kind, cell.as_dvec3() + DVec3::new(0.5, 0.0625 + height, 0.5)))
    }

    /// v1.0 final F5: spawns each generation 7 mineshaft chest minecart
    /// once, when its rail cell ticks (`MineShaftCorridor.createChest`
    /// adds a `MinecartChest` at the cell's centre with the
    /// `abandoned_mineshaft` table). The cell joins the saved
    /// `villager_births` receipts, so a cart broken or ridden away never
    /// respawns when its unedited chunk generates again. The contents are
    /// rolled at spawn rather than when the cart is first opened.
    pub(super) fn populate_mineshaft_carts<W: super::MobWorld + ?Sized>(&mut self, world: &W) {
        let mut due = Vec::new();
        // R8c: with their chunk (`MineShaftCorridor.createChest` runs in
        // `postProcess`).
        let with_chunk = world.structure_entities_with_chunk();
        let ready = |p: IVec3| if with_chunk { world.loaded(p) } else { world.entity_ticking(p) };
        world.mineshaft_carts(&mut |p, seed| {
            if !self.villager_births.contains(&p) && ready(p) {
                due.push((p, seed));
            }
        });
        for (p, seed) in due {
            self.villager_births.insert(p);
            let id = self.spawn_cart(CartKind::Chest, p.as_dvec3() + DVec3::new(0.5, 0.0625, 0.5));
            let chest = crate::world::mineshaft::loot(seed);
            if let Some(cart) = self.cart_mut(id) {
                cart.slots = chest.slots;
            }
        }
    }

    /// v1.10 Track 8: spawns each generation 12 campsite cushion once, as
    /// its chunk arrives (Java's template entities come with the
    /// structure). Like mineshaft carts, the cell joins the saved
    /// `villager_births` receipts, so a cushion broken or taken never
    /// returns when its unedited chunk generates again.
    pub(super) fn populate_camp_cushions<W: super::MobWorld + ?Sized>(&mut self, world: &W) {
        let mut due = Vec::new();
        world.camp_cushions(&mut |p, colour, lift| {
            if !self.villager_births.contains(&p) && world.loaded(p) {
                due.push((p, colour, lift));
            }
        });
        for (p, colour, lift) in due {
            self.villager_births.insert(p);
            self.spawn_cart(CartKind::Cushion { colour }, p.as_dvec3() + DVec3::new(0.5, lift, 0.5));
        }
    }

    pub fn spawn_cart(&mut self, kind: CartKind, pos: DVec3) -> u32 {
        let id = self.next_cart;
        self.next_cart = self.next_cart.saturating_add(1);
        self.minecarts.push(Minecart::new(id, kind, pos));
        id
    }

    pub fn cart_mut(&mut self, id: u32) -> Option<&mut Minecart> {
        self.minecarts.iter_mut().find(|c| c.id == id)
    }

    /// v1.5 Track 4: the command block minecarts an activator rail set off
    /// since the last call, by place in [`Entities::minecarts`] (the
    /// command pass's `Key::Cart`).
    pub fn take_command_carts(&mut self) -> Vec<usize> {
        let mut due = Vec::new();
        for (i, cart) in self.minecarts.iter_mut().enumerate() {
            if std::mem::take(&mut cart.command_due) {
                due.push(i);
            }
        }
        due
    }

    pub fn cart(&self, id: u32) -> Option<&Minecart> {
        self.minecarts.iter().find(|c| c.id == id)
    }

    /// Mount `player` on the cart under the crosshair. `None` if nothing rideable was hit.
    pub fn mount_cart(&mut self, eye: DVec3, dir: DVec3, reach: f64, player: super::PlayerId) -> Option<u32> {
        let i = self.cart_ray(eye, dir, reach)?;
        self.mount_cart_at(i, player)
    }

    pub(crate) fn mount_cart_at(&mut self, i: usize, player: super::PlayerId) -> Option<u32> {
        let cart = &mut self.minecarts[i];
        let mobs = self.mobs.iter().filter(|m| m.alive() && m.riding == Some(cart.id)).count();
        let players = usize::from(cart.rider.is_some()) + usize::from(cart.second_rider.is_some());
        if players + mobs >= cart.kind.seats() || cart.fuse.is_some() {
            return None;
        }
        if cart.rider.is_none() {
            cart.rider = Some(player);
        } else {
            cart.second_rider = Some(player);
        }
        Some(cart.id)
    }

    /// Chest or hopper cart under the crosshair, with its slot count.
    pub fn cart_container(&self, eye: DVec3, dir: DVec3, reach: f64) -> Option<(u32, usize)> {
        let cart = &self.minecarts[self.cart_ray(eye, dir, reach)?];
        let n = cart.slot_count();
        (n > 0).then_some((cart.id, n))
    }

    pub fn cart_ray(&self, eye: DVec3, dir: DVec3, reach: f64) -> Option<usize> {
        self.cart_hit(eye, dir, reach).map(|(i, _)| i)
    }

    pub(super) fn cart_hit(&self, eye: DVec3, dir: DVec3, reach: f64) -> Option<(usize, f64)> {
        let dir = dir.normalize_or_zero();
        if dir == DVec3::ZERO {
            return None;
        }
        self.minecarts
            .iter()
            .enumerate()
            // R15c: a rider's pick skips its own vehicle.
            .filter(|(_, c)| self.rider_pick != Some(c.id))
            .filter_map(|(i, c)| {
                let (min, max) = c.aabb();
                physics::ray_aabb(eye, dir, min, max).filter(|t| *t <= reach).map(|t| (i, t))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Punch the cart under the crosshair. A broken cart becomes its item.
    pub fn hurt_cart(&mut self, eye: DVec3, dir: DVec3, reach: f64, creative: bool) -> bool {
        self.hurt_cart_by(eye, dir, reach, creative, 1.0)
    }

    /// [`Entities::hurt_cart`] with the attack's `damage` (Java adds ten
    /// times it to the vehicle's damage).
    pub fn hurt_cart_by(&mut self, eye: DVec3, dir: DVec3, reach: f64, creative: bool, damage: f32) -> bool {
        self.hurt_cart_as(eye, dir, reach, creative, damage, None)
    }

    /// Keep the attacking session's identity if its blow lights a moving TNT cart.
    pub(crate) fn hurt_cart_as(
        &mut self,
        eye: DVec3,
        dir: DVec3,
        reach: f64,
        creative: bool,
        damage: f32,
        player: Option<super::PlayerId>,
    ) -> bool {
        let Some(i) = self.cart_ray(eye, dir, reach) else { return false };
        if !creative && self.minecarts[i].map_data.has(Flag::Invulnerable) {
            return false;
        }
        let cause = Cause { by: player.map(Owner::Player), creative_player: creative, ..Cause::PLAYER_ATTACK };
        self.hit_cart(i, damage, cause, None);
        true
    }

    /// v1.0 Track 9: the vehicle stores players have open now, one id per
    /// viewer. Each viewer gone from a chest boat or chest minecart posts
    /// `container_close` at it (`AbstractChestBoat.stopOpen`,
    /// `MinecartChest.stopOpen`; opening is posted by the use).
    pub fn set_vehicle_viewers(&mut self, mut open: Vec<u32>) {
        open.sort_unstable();
        let mut old = std::mem::replace(&mut self.vehicle_viewers, open.clone());
        for id in open {
            if let Some(i) = old.iter().position(|&o| o == id) {
                old.swap_remove(i);
            }
        }
        for id in old {
            if let Some(c) = self.cart(id)
                && matches!(c.kind, CartKind::Chest | CartKind::Boat { chest: true, .. })
            {
                let (pos, none) = (c.pos, crate::world::vibration::EventSource::NONE);
                self.sculk.post(pos, crate::world::vibration::GameEvent::ContainerClose, none, None);
            }
        }
    }

    /// An arrow or fireball hit cart `id` (`VehicleEntity.hurtServer`, with
    /// `MinecartTNT.hurtServer` for a burning arrow on a TNT cart).
    /// Only a burning arrow supplies the speed for an immediate explosion.
    /// Other burning projectiles prime a short fuse (`shouldSourceDestroy`).
    pub(super) fn shoot_cart(
        &mut self,
        id: u32,
        damage: f32,
        cause: Cause,
        projectile: Option<ProjectileHit>,
    ) -> Option<super::EntityEvent> {
        let i = self.minecarts.iter().position(|c| c.id == id)?;
        let cart = &self.minecarts[i];
        // MinecartTNT.hurtServer tries the arrow's immediate blast before
        // VehicleEntity checks damage. With explosions off an unlit cart
        // survives that attempt, so the burning hit can still light it.
        if cart.kind == CartKind::Tnt
            && let Some(ProjectileHit::Arrow { burning: true, motion, .. }) = projectile
            && (self.tnt_explodes || cart.fuse.is_some())
        {
            // hurtServer supplies its own source even if another hit lit the
            // fuse. Remove the cart now, before another hit or cart tick.
            let source = cart_blast_source(cause, projectile, &self.mobs);
            return self.detonate_cart(i, motion.length() / 20.0, source);
        }
        if !cause.creative_player && cart.map_data.has(Flag::Invulnerable) {
            return None;
        }
        if projectile.is_some() {
            // VehicleEntity.hurtServer only posts damage for a surviving target.
            use crate::world::vibration::{EventSource, GameEvent};
            let player = super::saved_projectiles::player_of(cause.by);
            let source = player.map_or(EventSource::NONE, |id| EventSource::player(id, false));
            self.sculk.post(cart.pos, GameEvent::EntityDamage, source, None);
        }
        self.hit_cart(i, damage, cause, projectile);
        None
    }

    /// Java 26.4.1 MinecartTNT.explode. The position, speed and whether
    /// the cart was primed all belong to the instant it detonates.
    fn detonate_cart(&mut self, i: usize, speed: f64, cause: Cause) -> Option<super::EntityEvent> {
        let cart = self.minecarts.swap_remove(i);
        self.clear_cart(cart.id);
        if !self.tnt_explodes {
            return None;
        }
        let power = (f64::from(cart.explosion_power)
            + f64::from(cart.explosion_speed_factor) * self.rng.next_f64() * 1.5 * speed.min(5.0))
            as f32;
        Some(super::EntityEvent::CartExplosion {
            center: cart.pos,
            power,
            spares_rails: cart.fuse.is_some(),
            cause,
            credit_player: matches!(cause.by, Some(Owner::Player(_))),
        })
    }

    /// A physical hit removes a broken vehicle immediately. Commands use
    /// `damage_cart` directly and defer removal to keep selector indices valid.
    fn hit_cart(&mut self, i: usize, damage: f32, cause: Cause, projectile: Option<ProjectileHit>) -> bool {
        if !self.damage_cart(i, damage, cause, projectile) {
            return false;
        }
        let id = self.minecarts.swap_remove(i).id;
        self.clear_cart(id);
        true
    }

    /// Java 26.4.1 VehicleEntity.hurtServer checks accumulated damage first.
    /// Speed only matters in MinecartTNT.destroy. Fire and explosions force
    /// that call even on a light hit, and even from a Creative player.
    pub(super) fn damage_cart(
        &mut self,
        i: usize,
        damage: f32,
        cause: Cause,
        projectile: Option<ProjectileHit>,
    ) -> bool {
        let cart = &mut self.minecarts[i];
        if cart.pending_blast.is_some() {
            // Already detonated. A second hit can't turn the queued blast into a drop.
            return false;
        }
        let creative = cause.creative_player;
        let broken = cart.hurt_after_check(creative, damage).is_some();
        let ignites_tnt = match projectile {
            Some(shot) => shot.burning(),
            None => cause.is(DamageTag::IsFire) || cause.is(DamageTag::IsExplosion),
        };
        if cart.kind == CartKind::Tnt
            && (ignites_tnt || broken && !creative && cart.vel.with_y(0.0).length_squared() >= f64::from(0.01_f32))
        {
            if cart.fuse.is_none() {
                self.prime_damaged_cart(i, cause, projectile);
            }
            return false;
        }
        if broken {
            let (item, pos) = (cart.kind.item(), cart.pos);
            self.release_cart(i, item, pos, !creative);
        }
        broken
    }

    /// MinecartTNT.destroy writes the short fuse even when `tnt_explodes`
    /// suppresses primeFuse's sound and the eventual explosion.
    fn prime_damaged_cart(&mut self, i: usize, cause: Cause, projectile: Option<ProjectileHit>) {
        let cart = &mut self.minecarts[i];
        if self.tnt_explodes && cart.ignition_source.is_none() {
            cart.ignition_source = Some(cart_blast_source(cause, projectile, &self.mobs));
        }
        cart.fuse = Some((self.rng.next_int(20) + self.rng.next_int(20)) as u16);
        self.cart_fuse_sound(i);
    }

    fn cart_fuse_sound(&mut self, i: usize) {
        let cart = &self.minecarts[i];
        if self.tnt_explodes && !cart.map_data.has(Flag::Silent) {
            self.pending_sounds.push(super::EntityEvent::Sound { sound: super::MobSound::Fuse, pos: cart.pos });
        }
    }

    fn drop_cart(&mut self, index: usize, item: Item, pos: DVec3, drop_item: bool) {
        self.release_cart(index, item, pos, drop_item);
        self.minecarts.swap_remove(index);
    }

    fn release_cart(&mut self, index: usize, item: Item, pos: DVec3, drop_item: bool) {
        let cart = &mut self.minecarts[index];
        // R4: `Cushion.dropItem` plays `CUSHION_BREAK` and shows its wool
        // breaking, whatever broke it and whether it drops.
        if let Some(colour) = cart.kind.cushion() {
            // v1.14 Track 8: `showBreakingParticles`, two thirds up it.
            let (min, max) = cart.aabb();
            let size = max - min;
            let dye = crate::color::DyeColor::ALL[usize::from(colour.min(15))];
            self.particles.push(crate::particles::Request::Blocks {
                pos: cart.pos + DVec3::Y * (size.y * 2.0 / 3.0),
                block: Block::wool(dye),
                count: 10,
                spread: size / 4.0,
                speed: 0.05,
            });
            if !cart.map_data.has(Flag::Silent) {
                let sound = super::MobSound::CushionBroken(colour);
                self.pending_sounds.push(super::EntityEvent::Sound { sound, pos });
            }
        }
        // `AbstractBoat.remove`: a destroyed boat drops its lead.
        let lead = cart.leash.take().map(|_| cart.pos);
        let item = if cart.kind == CartKind::CommandBlock { Item::MINECART } else { item };
        let name = cart.map_data.name;
        let contents = std::mem::take(&mut cart.slots);
        if let Some(at) = lead.filter(|_| self.entity_drops) {
            self.scatter(Stack::new(Item::LEAD, 1), at);
        }
        if !self.entity_drops {
            return;
        }
        for stack in contents.into_iter().flatten() {
            self.items.push(super::ItemEntity::new(stack, pos + DVec3::Y * 0.2, DVec3::ZERO, 0.5, &mut self.rng));
        }
        if drop_item {
            self.items.push(super::ItemEntity::new(
                Stack { name, ..Stack::new(item, 1) },
                pos + DVec3::Y * 0.2,
                DVec3::ZERO,
                0.5,
                &mut self.rng,
            ));
        }
    }

    /// `BlockAttachedEntity.tick`: every hundred ticks a cushion checks that
    /// something holds it up and that no fire burns in it
    /// (`Cushion.destroyIfInFire`), and breaks into its item if not.
    fn check_cushions(&mut self, world: &World) {
        use crate::world::colour_blocks::cushion;
        let mut i = 0;
        while i < self.minecarts.len() {
            let cart = &mut self.minecarts[i];
            if cart.kind.cushion().is_some() && cart.check_ticks > 100 {
                cart.check_ticks = 0;
                if !cushion::survives(world, cart.pos) || cushion::in_fire(world, cart.pos) {
                    let (id, item, pos) = (cart.id, cart.kind.item(), cart.pos);
                    self.drop_cart(i, item, pos, true);
                    self.clear_cart(id);
                    continue;
                }
            }
            i += 1;
        }
    }

    /// `Cushion.destroyIfInFire`, which `CushionItem.useOn` runs on a cushion
    /// it has just placed: fire or lava breaks it into its item.
    pub fn burn_cushion(&mut self, world: &World, id: u32) -> bool {
        let Some(i) = self.minecarts.iter().position(|c| c.id == id && c.kind.cushion().is_some()) else {
            return false;
        };
        let cart = &self.minecarts[i];
        if !crate::world::colour_blocks::cushion::in_fire(world, cart.pos) {
            return false;
        }
        let (item, pos) = (cart.kind.item(), cart.pos);
        self.drop_cart(i, item, pos, true);
        self.clear_cart(id);
        true
    }

    #[cfg(test)]
    pub(crate) fn clear_cart_for_test(&mut self, id: u32) {
        self.clear_cart(id);
    }

    pub(super) fn clear_cart(&mut self, id: u32) {
        for mob in &mut self.mobs {
            if mob.riding == Some(id) {
                mob.riding = None;
            }
        }
        // R11c: `Leashable.tickLeash` drops a lead whose holder died
        // (`!isAlive()`) at once, with its item: a destroyed boat's tied mobs
        // and boats lose theirs now, not after the missing holder's wait.
        let tied = super::leash::Leash::Boat(id);
        for i in 0..self.mobs.len() {
            if self.mobs[i].leash == Some(tied) {
                self.drop_leash(i, true);
            }
        }
        for j in 0..self.minecarts.len() {
            if self.minecarts[j].leash == Some(tied) {
                self.drop_boat_leash(j, true);
            }
        }
    }

    pub fn dismount(&mut self, world: &World, player: super::PlayerId) -> Option<DVec3> {
        // `Entity.removeVehicle`: `entity_dismount` at the vehicle, from the rider.
        let source = crate::world::vibration::EventSource::player(player, false);
        let event = crate::world::vibration::GameEvent::EntityDismount;
        let mount = self.mount_for_player(player).and_then(|id| self.vehicle_pos(id));
        if let Some(pos) = self.dismount_animal(world, player) {
            if let Some(at) = mount {
                self.sculk.post(at, event, source, None);
            }
            return Some(pos);
        }
        let cart = self.minecarts.iter_mut().find(|c| c.seat_for(player).is_some())?;
        if cart.rider == Some(player) {
            cart.rider = cart.second_rider.take();
        } else {
            cart.second_rider = None;
        }
        let (at, pos) = (cart.pos, cart.dismount_position(world));
        self.sculk.post(at, event, source, None);
        Some(pos)
    }

    /// A walking player's contact with carts and boats, before they tick.
    /// Returns the push the player gets back, in blocks per tick.
    ///
    /// A minecart the player's box touches takes `AbstractMinecart.push`
    /// (the player's `LivingEntity.pushEntities`): it moves away and the
    /// player gets a quarter of that push back. A moving rideable cart also
    /// shoves a player within its reach (`pushAndPickupEntities`, the
    /// generic `Entity.push`). Boats keep the earlier contact push.
    pub fn push_carts(&mut self, feet: DVec3, shape: Shape) -> DVec3 {
        let (min, max) = shape.aabb(feet);
        let mut back = DVec3::ZERO;
        for i in 0..self.minecarts.len() {
            let cart = &self.minecarts[i];
            // Cushions aren't pushable (`Entity.isPushable`).
            if cart.kind.cushion().is_some() {
                continue;
            }
            if !cart.kind.is_minecart() {
                let cart = &mut self.minecarts[i];
                if near_cart(feet, shape.half_width, cart.pos) {
                    let delta = (cart.pos - feet).with_y(0.0);
                    let dist = delta.length();
                    if dist >= 0.01 {
                        cart.vel += delta / dist * (1.0 / dist).min(1.0) * 0.05;
                    }
                }
                continue;
            }
            let (cmin, cmax) = cart.aabb();
            let reach = DVec3::new(REACH, 0.0, REACH);
            let shoves = cart.kind == CartKind::Rideable
                && cart.vel.with_y(0.0).length_squared() >= 0.01
                && boxes_meet(min, max, cmin - reach, cmax + reach);
            let carrying = self.carrying(i);
            let cart = &mut self.minecarts[i];
            if boxes_meet(min, max, cmin, cmax)
                && let Some(d) = contact_push(cart.pos, feet)
            {
                cart.vel -= d;
                back += d / 4.0;
            }
            if shoves && let Some(d) = super::mob_index::java_push(feet, cart.pos) {
                let d = d / 20.0;
                back += d;
                if !carrying {
                    cart.vel -= d;
                }
            }
        }
        back
    }

    /// Cart `i` carries a player or a mob (`Entity.isVehicle`).
    fn carrying(&self, i: usize) -> bool {
        let cart = &self.minecarts[i];
        cart.occupied() || self.mobs.iter().any(|m| m.alive() && m.riding == Some(cart.id))
    }

    /// Mobs touching minecarts push them (`LivingEntity.pushEntities`, then
    /// `AbstractMinecart.push`): the cart moves away and the mob gets a
    /// quarter of the push back.
    fn mobs_push_carts(&mut self, world: &World) {
        for i in 0..self.minecarts.len() {
            let cart = &self.minecarts[i];
            if !world.is_entity_ticking(cart.pos.floor().as_ivec3()) || cart.kind.cushion().is_some() {
                continue;
            }
            let (id, at) = (cart.id, cart.pos);
            let mut near = Vec::new();
            self.mob_index.visit(at, MOB_REACH, |j| near.push(j));
            near.sort_unstable();
            for j in near {
                let m = &self.mobs[j];
                if !world.is_entity_ticking(m.pos.floor().as_ivec3())
                    || !m.alive()
                    || m.riding.is_some()
                    || !mob_pushable(m)
                {
                    continue;
                }
                let cart = &self.minecarts[i];
                if !cart.kind.is_minecart() {
                    // R10 (MOB-02a): the mob's `pushEntities` meets the boat
                    // (`AbstractBoat.push`, below).
                    let ((min, max), (cmin, cmax)) = (m.aabb(), cart.aabb());
                    if boxes_meet(min, max, cmin, cmax) {
                        self.boat_push_mob(i, j);
                    }
                    continue;
                }
                let ((min, max), (cmin, cmax)) = (m.aabb(), cart.aabb());
                if m.riding == Some(id) || !boxes_meet(min, max, cmin, cmax) {
                    continue;
                }
                if let Some(d) = contact_push(cart.pos, m.pos) {
                    self.minecarts[i].vel -= d;
                    self.mobs[j].vel += d / 4.0 * 20.0;
                }
            }
        }
    }

    /// R10 (MOB-02a): `AbstractBoat.push(mob)`: a mob whose feet are no
    /// higher than the boat's bottom gets `Entity.push` with it, 0.05 blocks a
    /// tick along the larger axis' square root: the mob moves away (callers
    /// pass only pushable mobs, [`mob_pushable`]) and so does the boat,
    /// unless it carries someone (`isVehicle`).
    fn boat_push_mob(&mut self, i: usize, j: usize) {
        let (cart, m) = (&self.minecarts[i], &self.mobs[j]);
        if m.pos.y > cart.pos.y || m.riding == Some(cart.id) {
            return;
        }
        let Some(v) = super::mob_index::java_push(m.pos, cart.pos) else { return };
        if !self.carrying(i) {
            self.minecarts[i].vel -= v / 20.0;
        }
        self.mobs[j].vel += v;
    }

    /// `OldMinecartBehavior.pushAndPickupEntities` for minecart `i` after
    /// its move. A rideable cart moving at least 0.1 blocks a tick takes in
    /// the first mob its reach touches while it carries nothing (never an
    /// iron golem) and shoves the rest; every minecart pushes the other
    /// minecarts it reaches, each through their `AbstractMinecart.push`.
    fn push_and_pickup(&mut self, i: usize) {
        let reach = DVec3::new(REACH, 0.0, REACH);
        let (min, max) = self.minecarts[i].aabb();
        let (min, max) = (min - reach, max + reach);
        let (id, at) = (self.minecarts[i].id, self.minecarts[i].pos);
        if self.minecarts[i].kind == CartKind::Rideable && self.minecarts[i].vel.with_y(0.0).length_squared() >= 0.01 {
            let mut carrying = self.carrying(i);
            let mut near = Vec::new();
            self.mob_index.visit(at, MOB_REACH, |j| near.push(j));
            near.sort_unstable();
            for j in near {
                let m = &self.mobs[j];
                let (mmin, mmax) = m.aabb();
                if !m.alive() || m.dying.is_some() || m.riding == Some(id) || !mob_pushable(m) {
                    continue;
                }
                if !boxes_meet(min, max, mmin, mmax) {
                    continue;
                }
                if m.kind != super::MobKind::IronGolem && !carrying && m.riding.is_none() {
                    carrying = true;
                    let seat = self.minecarts[i].mob_seat(0, &self.mobs[j]);
                    self.drop_leash(j, true);
                    let m = &mut self.mobs[j];
                    m.riding = Some(id);
                    m.persistent = true;
                    m.pos = seat;
                    m.vel = DVec3::ZERO;
                } else if let Some(d) = super::mob_index::java_push(m.pos, at) {
                    self.mobs[j].vel += d;
                    if !carrying {
                        self.minecarts[i].vel -= d / 20.0;
                    }
                }
            }
        }
        for j in 0..self.minecarts.len() {
            if j == i || !self.minecarts[j].kind.is_minecart() {
                continue;
            }
            let (omin, omax) = self.minecarts[j].aabb();
            if boxes_meet(min, max, omin, omax) {
                let (other, this) = pair_mut(&mut self.minecarts, j, i);
                push_cart(other, this);
            }
        }
    }

    /// v1.0 R15b: `LilyPadBlock.entityInside`: a boat breaks every lily pad
    /// its box (less 1.0E-5) meets, with drops (`destroyBlock(pos, true,
    /// boat)`), posting `block_destroy` from the boat (its controlling
    /// player, for shriekers).
    fn boat_breaks_lily_pads(&mut self, world: &mut World, i: usize) {
        use crate::world::overworld_blocks::LILY_PAD;
        let (min, max) = self.minecarts[i].aabb();
        let eps = DVec3::splat(1.0e-5);
        let (min, max) = (min + eps, max - eps);
        // The pad's shape: the cell's bottom 1.5 sixteenths.
        let pad_top = 1.5 / 16.0;
        let source = crate::world::vibration::EventSource { player: self.minecarts[i].rider, ..Default::default() };
        for y in min.y.floor() as i32..=max.y.floor() as i32 {
            for z in min.z.floor() as i32..=max.z.floor() as i32 {
                for x in min.x.floor() as i32..=max.x.floor() as i32 {
                    let cell = IVec3::new(x, y, z);
                    if world.get_block(cell) != Some(LILY_PAD) || min.y >= f64::from(y) + pad_top {
                        continue;
                    }
                    world.spill_block(cell, LILY_PAD);
                    if world.set_block(cell, Block::AIR) {
                        let destroy = crate::world::vibration::GameEvent::BlockDestroy;
                        world.emit_block_event(cell, destroy, source, Some(LILY_PAD));
                    }
                }
            }
        }
    }

    /// v1.0 R15b: `LocalPlayer.rideTick`'s `handsBusy`: `player` controls
    /// a boat (its first passenger) and holds a movement key.
    pub fn hands_busy(&self, player: super::PlayerId, input: &crate::player::MoveInput) -> bool {
        (input.forward != 0.0 || input.right != 0.0)
            && self.minecarts.iter().any(|c| c.rider == Some(player) && c.kind.boat().is_some())
    }

    /// Advance every cart one game tick. `wish` is each rider's blocks-per-tick
    /// push and movement keys.
    pub fn tick_minecarts(&mut self, world: &mut World, wish: &[(super::PlayerId, RiderInput)]) {
        self.tick_carts(world, wish, false);
    }

    /// v1.14: [`Entities::tick_minecarts`] in a game that may be `frozen`:
    /// then only those with a player aboard move, and mobs push none
    /// (`TickRateManager.isEntityFrozen`). The rails under the others keep
    /// what a comparator reads there, as their own ticks wait too.
    pub fn tick_carts(&mut self, world: &mut World, wish: &[(super::PlayerId, RiderInput)], frozen: bool) {
        let held = |c: &Minecart| frozen && !c.occupied();
        if self.minecarts.is_empty() {
            if !frozen {
                world.refresh_cart_signals([]);
            }
            return;
        }
        self.mob_index.rebuild(&self.mobs);
        if !frozen {
            self.mobs_push_carts(world);
        }
        let mut riders: Vec<(u32, usize)> = self
            .mobs
            .iter()
            .enumerate()
            .filter(|(_, m)| m.alive())
            .filter_map(|(j, m)| m.riding.map(|id| (id, j)))
            .collect();
        riders.sort_unstable();
        let mut signals = Vec::new();
        let mut command_signals = Vec::new();
        let n = self.minecarts.len();
        for i in 0..n {
            self.minecarts[i].previous_pos = self.minecarts[i].pos;
            self.minecarts[i].previous_yaw = self.minecarts[i].yaw;
            if held(&self.minecarts[i]) || !world.is_entity_ticking(self.minecarts[i].pos.floor().as_ivec3()) {
                self.minecarts[i].sample_light(world);
                continue;
            }
            let passenger = self.minecarts[i].rider.and_then(|id| wish.iter().find(|w| w.0 == id).map(|w| w.1));
            let id = self.minecarts[i].id;
            let mob_passenger = !riders_of(&riders, id).is_empty();
            self.minecarts[i].previous_pos = self.minecarts[i].pos;
            // v1.0 Track 7: a boat steers by its controlling player's keys.
            self.minecarts[i].boat_keys = passenger.map(|p| p.keys);
            // v1.1 Track 2 (FOO-04a): what the boat collides with. v1.2
            // Track 4 (PLY-02c): a minecart too (`AbstractMinecart.canCollideWith`
            // is the same `canVehicleCollide`), on the rails and off them.
            if self.minecarts[i].kind.cushion().is_none() {
                let mut boxes = std::mem::take(&mut self.minecarts[i].solid_entities);
                self.boat_solids(i, &mut boxes);
                self.minecarts[i].solid_entities = boxes;
            }
            let primed = self.minecarts[i].fuse.is_some();
            self.minecarts[i].step(world, passenger.map_or(DVec3::ZERO, |p| p.push), mob_passenger);
            self.minecarts[i].sample_light(world);
            if std::mem::take(&mut self.minecarts[i].honey_sliding) {
                let pos = self.minecarts[i].pos;
                self.honey_slide_effects(pos);
            }
            if self.minecarts[i].kind.boat().is_some() {
                self.boat_breaks_lily_pads(world, i);
            }
            // AbstractMinecart.move applies the destination's block effects
            // before checking the fall. MinecartTNT.tick checks wall hits
            // later still. Fire and lava damage can thus prime a cart on
            // the very tick it crashes, even with tnt_explodes disabled.
            if !primed && self.minecarts[i].kind == CartKind::Tnt {
                let cart = &mut self.minecarts[i];
                if !cart.map_data.has(Flag::Invulnerable)
                    && physics::touches_block(world, cart.pos, SHAPE, |b| b.is_fire() || b.is_lava())
                {
                    self.prime_damaged_cart(i, Cause::IN_FIRE, None);
                    self.minecarts[i].tick_fuse();
                } else if !self.tnt_explodes {
                    // An activator rail or impact alone leaves it unlit.
                    cart.fuse = None;
                    cart.pending_blast = None;
                } else if cart.fuse.is_some() {
                    self.cart_fuse_sound(i);
                }
            }
            let cart = &self.minecarts[i];
            if let Some(water) = cart.boat.stroke
                && !cart.map_data.has(Flag::Silent)
            {
                self.pending_sounds
                    .push(super::EntityEvent::Sound { sound: super::MobSound::BoatPaddle(water), pos: cart.pos });
            }
            // v1.0 second gap round R15 (ENV-01a, AUT-01b): over a bubble
            // column, one time in 100 per `onAboveBubbleColumn` call, the
            // splash sound and Java's `splash` game event from the
            // controlling passenger.
            for _ in 0..cart.boat.splash_rolls {
                if self.rng.next_int(100) == 0 {
                    let cart = &self.minecarts[i];
                    let (pos, rider) = (cart.pos, cart.rider);
                    if !cart.map_data.has(Flag::Silent) {
                        self.pending_sounds.push(super::EntityEvent::Sound { sound: super::MobSound::BoatSplash, pos });
                    }
                    // v1.0 R15b: with it, one `SPLASH` at (x + r, y + 0.7, z + r).
                    let at = pos + DVec3::new(f64::from(self.rng.next_f32()), 0.7, f64::from(self.rng.next_f32()));
                    self.particles.push(crate::particles::Request::Burst(crate::particles::Burst::new(
                        crate::particles::Kind::Splash,
                        at,
                        1,
                    )));
                    let source = rider.map_or(crate::world::vibration::EventSource::NONE, |id| {
                        crate::world::vibration::EventSource::player(id, false)
                    });
                    self.sculk.post(pos, crate::world::vibration::GameEvent::Splash, source, None);
                }
            }

            if self.minecarts[i].eject {
                self.minecarts[i].rider = None;
                for mob in &mut self.mobs {
                    if mob.riding == Some(id) {
                        mob.riding = None;
                    }
                }
                let start = riders.partition_point(|&(r, _)| r < id);
                let end = riders.partition_point(|&(r, _)| r <= id);
                riders.drain(start..end);
            }
            let cart = &self.minecarts[i];
            // v1.6 Track 5: a command block minecart's success count, before
            // any container cart (`DetectorRailBlock.getAnalogOutputSignal`).
            let command = cart.kind == CartKind::CommandBlock;
            if cart.slot_count() > 0 || command {
                // Detector comparators use the same entity search box as the
                // rail's occupancy test, even when a cart straddles two cells.
                let (min, max) = cart.aabb();
                let lo = min.floor().as_ivec3();
                let hi = max.floor().as_ivec3();
                for y in lo.y..=hi.y {
                    for z in lo.z..=hi.z {
                        for x in lo.x..=hi.x {
                            let p = IVec3::new(x, y, z);
                            if world.get_block(p).and_then(rails::kind) != Some(RailKind::Detector) {
                                continue;
                            }
                            let origin = p.as_dvec3();
                            if min.cmplt(origin + rails::DETECTOR_BOX.1).all()
                                && max.cmpgt(origin + rails::DETECTOR_BOX.0).all()
                            {
                                if command {
                                    let count = cart.command_block.success_count.clamp(0, 15) as u8;
                                    command_signals.push((p, count));
                                } else {
                                    signals.push((p, cart.comparator_signal()));
                                }
                            }
                        }
                    }
                }
            }
            let player_passengers = self.minecarts[i].update_seats(riders_of(&riders, id).len());
            for (offset, &(_, j)) in riders_of(&riders, id).iter().enumerate() {
                let mob = &mut self.mobs[j];
                let passenger_index = player_passengers + offset;
                let seat = self.minecarts[i].mob_seat(passenger_index, mob);
                // v1.8 Track 2: `AbstractBoat.positionRider` leaves a
                // mob a pack put in `#can_turn_in_boats` facing its own way.
                let turns =
                    crate::datapack::game_tags::entity(crate::datapack::game_tags::EntityTag::CanTurnInBoats, mob.kind)
                        == Some(true);
                if !turns && let Some(yaw) = self.minecarts[i].boat_mob_yaw(mob) {
                    mob.yaw = yaw;
                }
                mob.pos = seat;
                mob.previous_pos = seat;
                mob.vel = DVec3::ZERO;
                mob.on_ground = true;
            }
            if self.minecarts[i].kind.is_minecart() {
                // Minecart pickup adds only minecart riders, which boat pickup skips.
                self.push_and_pickup(i);
            }
        }
        if !frozen {
            world.refresh_cart_signals(command_signals.into_iter().chain(signals));
        }
        // Boats pick up small nearby mobs even while stationary; chest boats
        // have one seat. Java adds none while a player steers
        // (`addNewPassengers` needs a controller that isn't a player).
        let mut unindexed = None;
        for c in 0..self.minecarts.len() {
            let cart = &self.minecarts[c];
            if held(cart) || cart.fuse.is_some() || cart.kind.boat().is_none() || cart.rider.is_some() {
                continue;
            }
            let players = usize::from(cart.rider.is_some()) + usize::from(cart.second_rider.is_some());
            let taken = riders_of(&riders, cart.id).len();
            let free = cart.kind.seats().saturating_sub(players + taken);
            if free == 0 {
                continue;
            }
            let mut candidates = Vec::new();
            self.mob_index.visit(cart.pos, 0.7 + cart.shape().half_width + 1.2, |j| candidates.push(j));
            if unindexed.is_none() {
                unindexed = Some(
                    self.mobs
                        .iter()
                        .enumerate()
                        .filter(|(_, m)| {
                            m.alive()
                                && (!m.simulation_active
                                    || m.villager.as_ref().is_some_and(|villager| !villager.active))
                        })
                        .map(|(j, _)| j)
                        .collect::<Vec<_>>(),
                );
            }
            candidates.extend(unindexed.as_ref().unwrap().iter().copied());
            candidates.sort_unstable();
            candidates.dedup();
            let picked: Vec<usize> = candidates
                .into_iter()
                .filter(|&j| {
                    let m = &self.mobs[j];
                    m.alive()
                        && m.riding.is_none()
                        && m.dying.is_none()
                        && m.shape().half_width < cart.shape().half_width
                        && near_cart(m.pos, m.shape().half_width, cart.pos)
                        // v1.8 Track 2: a mob a pack put in
                        // `#cannot_be_pushed_onto_boats` stays out.
                        && crate::datapack::game_tags::entity(
                            crate::datapack::game_tags::EntityTag::CannotBePushedOntoBoats,
                            m.kind,
                        ) != Some(true)
                })
                .take(free)
                .collect();
            for (offset, j) in picked.into_iter().enumerate() {
                // `Mob.startRiding` drops a lead.
                self.drop_leash(j, true);
                let cart = &self.minecarts[c];
                let seat = cart.mob_seat(players + taken + offset, &self.mobs[j]);
                let mob = &mut self.mobs[j];
                mob.riding = Some(cart.id);
                mob.persistent = true;
                mob.pos = seat;
                mob.vel = DVec3::ZERO;
            }
        }
        // R10 (MOB-02a): every boat pushes the mobs its box grown 0.2
        // across (and 0.01 less tall) meets and doesn't take aboard
        // (`AbstractBoat.tick`, then `push`).
        for c in 0..self.minecarts.len() {
            let cart = &self.minecarts[c];
            if held(cart) || cart.kind.boat().is_none() || !world.is_entity_ticking(cart.pos.floor().as_ivec3()) {
                continue;
            }
            let (cmin, cmax) = cart.aabb();
            let grow = DVec3::new(0.2, -0.01, 0.2);
            let (cmin, cmax) = (cmin - grow, cmax + grow);
            let mut near = Vec::new();
            self.mob_index.visit(cart.pos, MOB_REACH, |j| near.push(j));
            near.sort_unstable();
            for j in near {
                let m = &self.mobs[j];
                let (min, max) = m.aabb();
                if m.alive() && m.riding.is_none() && mob_pushable(m) && boxes_meet(min, max, cmin, cmax) {
                    self.boat_push_mob(c, j);
                }
            }
        }
        let n = self.minecarts.len();
        for i in 0..n {
            for j in i + 1..n {
                let (left, right) = self.minecarts.split_at_mut(j);
                // Minecarts push each other in `push_and_pickup`; boats
                // keep this exchange.
                if !(held(&left[i]) && held(&right[0]))
                    && left[i].kind.cushion().is_none()
                    && right[0].kind.cushion().is_none()
                    && (left[i].kind.boat().is_some() || right[0].kind.boat().is_some())
                {
                    push_pair(&mut left[i], &mut right[0]);
                }
            }
        }
        if !frozen {
            self.check_cushions(world);
        }
        // v1.10 Track 5 (UX-02): `doWaterSplashEffect` for a cart or boat
        // that moved into water. A boat's rider (any living one: its
        // `getControllingPassenger`) lends it their movement at 0.9, which
        // riding zeroes, so a ridden boat splashes silently; a minecart
        // has no controlling passenger.
        let mut splashes = Vec::new();
        for c in &self.minecarts {
            let boat = c.kind.boat().is_some();
            let (width, height) = if boat { (1.375, 0.5625) } else { (0.98, 0.7) };
            if c.pos != c.previous_pos
                && !super::water_splash::in_water(&*world, c.previous_pos, width, height)
                && super::water_splash::in_water(&*world, c.pos, width, height)
            {
                let ridden =
                    boat && (c.rider.is_some() || self.mobs.iter().any(|m| m.riding == Some(c.id) && m.alive()));
                let top = super::water_splash::splash_top(&*world, c.pos, width, height);
                let movement = if ridden { DVec3::ZERO } else { c.pos - c.previous_pos };
                let volume =
                    if c.map_data.has(Flag::Silent) { 0.0 } else { super::water_splash::splash_speed(movement, 0.2) };
                splashes.push((c.pos, width, movement, top, volume, c.rider));
            }
        }
        for (pos, width, movement, top, volume, rider) in splashes {
            let mut sounds = Vec::new();
            self.water_splash(pos, width, movement, top, volume, false, &mut sounds);
            self.pending_sounds.extend(sounds);
            let source = rider.map_or(crate::world::vibration::EventSource::NONE, |id| {
                crate::world::vibration::EventSource::player(id, false)
            });
            self.sculk.post(pos, crate::world::vibration::GameEvent::Splash, source, None);
        }
        // A lit TNT cart explodes and is gone.
        let mut i = 0;
        while i < self.minecarts.len() {
            // `AbstractMinecart.tick` and `AbstractBoat`'s `Entity.baseTick`:
            // `checkBelowWorld` discards a vehicle, dropping nothing.
            let held = held(&self.minecarts[i]);
            let void = !held && physics::below_world(world, self.minecarts[i].pos);
            // v1.14 Track 3: `applyEffectsFromBlocks`, which a boat runs
            // twice a tick (`AbstractBoat.tick`) and so does a cart
            // (`AbstractMinecart.move` and `OldMinecartBehavior.tick`). Each
            // time a cactus's 1 damage counts ten towards the 40 that break
            // a vehicle (`VehicleEntity.hurtServer`).
            let (min, max) = self.minecarts[i].aabb();
            let pricked = !held
                && !self.minecarts[i].map_data.has(Flag::Invulnerable)
                && self.minecarts[i].kind.cushion().is_none()
                && !void
                && crate::world::hazards::touching(world, min, max).cactus;
            if pricked && (0..2).any(|_| self.hit_cart(i, 1.0, Cause::CACTUS, None)) {
                continue;
            }
            // `VehicleEntity.destroy`: a boat past 40 damage drops its own
            // item (Java 26.3 has no planks-and-sticks break) and, from a
            // chest boat, its contents (`chestVehicleDestroyed`).
            if self.minecarts[i].kind.boat().is_some() && self.minecarts[i].damage > 40.0 && !void {
                let (id, item, pos) = (self.minecarts[i].id, self.minecarts[i].kind.item(), self.minecarts[i].pos);
                self.drop_cart(i, item, pos, true);
                self.clear_cart(id);
                continue;
            }
            if !held && let Some(speed) = self.minecarts[i].pending_blast {
                let cause = self.minecarts[i].ignition_source.unwrap_or(Cause::TNT);
                if let Some(blast) = self.detonate_cart(i, speed, cause) {
                    self.pending_sounds.push(blast);
                }
                continue;
            }
            if void {
                let id = self.minecarts.swap_remove(i).id;
                self.clear_cart(id);
                continue;
            }
            i += 1;
        }
    }

    pub(super) fn blast_carts<W: BlockSource + ?Sized>(
        &mut self,
        world: &W,
        center: DVec3,
        power: f32,
        cause: Cause,
        indirect: Option<Owner>,
        source: crate::world::vibration::EventSource,
    ) {
        use crate::world::vibration::{EventSource, GameEvent};
        // VehicleEntity.ignoreExplosion checks the indirect source. A TNT
        // cart can deal a mob's damage without being owned by that mob.
        if matches!(indirect, Some(Owner::Mob(_))) && !self.villager_griefing {
            return;
        }
        let mut i = 0;
        while i < self.minecarts.len() {
            let cart = &self.minecarts[i];
            let distance = cart.pos.distance(center);
            if distance > f64::from(power) * 2.0 {
                i += 1;
                continue;
            }
            let (min, max) = cart.aabb();
            let exposure = crate::world::explosion::seen_percent(world, center, min, max);
            let Some((damage, push)) = super::explosion_damage(power, distance, exposure) else {
                i += 1;
                continue;
            };
            let vehicle = cart.kind.cushion().is_none();
            if !cart.map_data.has(Flag::Invulnerable) {
                let pos = cart.pos;
                if vehicle && cart.pending_blast.is_none() {
                    self.sculk.post(pos, GameEvent::EntityDamage, source, None);
                }
                if self.hit_cart(i, damage, cause, None) {
                    // Entity.kill posts from the removed vehicle or cushion
                    // itself, after ejecting any controlling passenger.
                    self.sculk.post(pos, GameEvent::EntityDie, EventSource::NONE, None);
                    continue;
                }
            }
            // ServerExplosion pushes from the centre towards the eyes,
            // even when invulnerability prevented the damage. These
            // vehicles already store their velocity in blocks per tick.
            if vehicle && push > 0.0 {
                let cart = &mut self.minecarts[i];
                let eye = if cart.kind.boat().is_some() { boat::HEIGHT } else { f64::from(0.7_f32 * 0.85) };
                cart.vel += (cart.pos + DVec3::Y * eye - center).normalize_or_zero() * push;
            }
            i += 1;
        }
    }

    /// Carts and boats for the level file, those in unloaded chunks included.
    pub fn minecarts_to_string(&self) -> String {
        let stored = self.storage.chunks();
        let carts = self.minecarts.iter().chain(stored.iter().flat_map(|c| &c.minecarts));
        carts.map(Minecart::serialize).collect::<Vec<_>>().join(";")
    }

    pub fn load_minecarts(&mut self, text: &str) {
        self.load_tagged_minecarts(text, &[], &[]);
    }

    /// v1.4 Track 5: [`Entities::load_minecarts`] with each record's tags
    /// (and v1.6 Track 5: UUIDs).
    pub(super) fn load_tagged_minecarts(
        &mut self,
        text: &str,
        tags: &[super::tags::Tags],
        uuids: &[super::holder::Uuid],
    ) {
        for (i, piece) in text.split(';').filter(|s| !s.is_empty()).enumerate() {
            if let Some(mut cart) = Minecart::deserialize(piece) {
                cart.tags = tags.get(i).copied().unwrap_or_default();
                cart.uuid = uuids.get(i).copied().unwrap_or_default();
                self.next_cart = self.next_cart.max(cart.id.saturating_add(1));
                self.minecarts.push(cart);
            }
        }
    }

    /// Refresh world sky/block light for every loaded cushion and boat (called after
    /// save reload before the first mesh build).
    pub fn sample_cushion_lights(&mut self, world: &World) {
        for cart in &mut self.minecarts {
            cart.sample_light(world);
        }
    }

    /// Reattach a saved rider once that player exists.
    pub fn claim_rider(&self, player: super::PlayerId) -> Option<u32> {
        self.minecarts.iter().find(|c| c.seat_for(player).is_some()).map(|c| c.id)
    }
}

/// How far from a cart to look for mobs that could touch it: the cart's
/// half width and reach plus the widest mob's half width.
const MOB_REACH: f64 = 4.0;

/// `AABB.intersects`: the boxes overlap with some volume.
fn boxes_meet(min: DVec3, max: DVec3, omin: DVec3, omax: DVec3) -> bool {
    min.cmplt(omax).all() && max.cmpgt(omin).all()
}

/// `LivingEntity.isPushable` for the mobs carts meet: not a bat, not a
/// mount carrying someone (`AbstractHorse.isPushable`) and, since v1.1
/// Track 2, not on a ladder or vine (`onClimbable`).
pub(super) fn mob_pushable(m: &super::Mob) -> bool {
    m.kind != super::MobKind::Bat
        && !m.climbing
        && m.mount.as_ref().is_none_or(|s| s.rider.is_none() && s.passenger.is_none())
}

/// `AbstractMinecart.push`'s contact push on a cart at `cart` from
/// something at `from`, in blocks per tick, pointing from the cart to it:
/// the cart takes the opposite. `None` closer than 0.01 blocks.
fn contact_push(cart: DVec3, from: DVec3) -> Option<DVec3> {
    let (mut x, mut z) = (from.x - cart.x, from.z - cart.z);
    let d = x * x + z * z;
    if d < f64::from(1.0e-4f32) {
        return None;
    }
    let d = d.sqrt();
    x /= d;
    z /= d;
    let pow = (1.0 / d).min(1.0);
    Some(DVec3::new(x * pow * CONTACT_PUSH, 0.0, z * pow * CONTACT_PUSH))
}

/// `AbstractMinecart.push(other)` run on minecart `this`, then
/// `pushOtherMinecart`: nothing unless the line between the carts lies
/// within about 37 degrees of `this` cart's facing (its yaw, as Java's
/// `yRot`). A furnace cart keeps 95% of its speed and hands the other its
/// own; otherwise both keep a fifth of their speed and share the average.
fn push_cart(this: &mut Minecart, other: &mut Minecart) {
    let Some(d) = contact_push(this.pos, other.pos) else { return };
    let line = java_normalize((other.pos - this.pos).with_y(0.0));
    let facing = java_normalize(DVec3::new(f64::from(this.yaw.cos()), 0.0, f64::from(this.yaw.sin())));
    if line.dot(facing).abs() < ALIGNMENT {
        return;
    }
    let (mine, theirs) = (this.vel, other.vel);
    let keep = |v: DVec3, k: f64| DVec3::new(v.x * k, v.y, v.z * k);
    match (this.kind == CartKind::Furnace, other.kind == CartKind::Furnace) {
        (false, true) => {
            this.vel = keep(mine, 0.2) + DVec3::new(theirs.x - d.x, 0.0, theirs.z - d.z);
            other.vel = keep(theirs, 0.95);
        }
        (true, false) => {
            other.vel = keep(theirs, 0.2) + DVec3::new(mine.x + d.x, 0.0, mine.z + d.z);
            this.vel = keep(mine, 0.95);
        }
        _ => {
            let (x, z) = ((theirs.x + mine.x) / 2.0, (theirs.z + mine.z) / 2.0);
            this.vel = keep(mine, 0.2) + DVec3::new(x - d.x, 0.0, z - d.z);
            other.vel = keep(theirs, 0.2) + DVec3::new(x + d.x, 0.0, z + d.z);
        }
    }
}

/// Two distinct elements of `v`, mutably.
fn pair_mut<T>(v: &mut [T], a: usize, b: usize) -> (&mut T, &mut T) {
    assert_ne!(a, b);
    if a < b {
        let (left, right) = v.split_at_mut(b);
        (&mut left[a], &mut right[0])
    } else {
        let (left, right) = v.split_at_mut(a);
        (&mut right[0], &mut left[b])
    }
}

fn near_cart(feet: DVec3, half: f64, cart: DVec3) -> bool {
    let d = feet - cart;
    d.x.abs() < 0.7 + half && d.z.abs() < 0.7 + half && d.y.abs() < 1.2
}

fn riders_of(riders: &[(u32, usize)], id: u32) -> &[(u32, usize)] {
    let start = riders.partition_point(|&(r, _)| r < id);
    let end = riders.partition_point(|&(r, _)| r <= id);
    &riders[start..end]
}

/// `HopperBlockEntity.addItem` into a cart. Each slot takes what it can
/// in order, including an empty slot before a later matching stack.
pub fn insert_slots(slots: &mut [Option<Stack>], mut stack: Stack) -> Option<Stack> {
    for cell in slots {
        if stack.count == 0 {
            return None;
        }
        match cell {
            None => {
                let n = stack.count.min(stack.max());
                *cell = Some(Stack { count: n, ..stack });
                stack.count -= n;
            }
            Some(have) if have.stacks_with(&stack) => {
                let n = have.max().saturating_sub(have.count).min(stack.count);
                have.count += n;
                stack.count -= n;
            }
            Some(_) => {}
        }
    }
    (stack.count > 0).then_some(stack)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block::Block;
    use crate::world::chunk::ChunkData;
    use crate::world::terrain::Generator;
    use std::sync::Arc;

    /// Rails holding generation 7 mineshaft chest minecarts.
    struct Shaft(Vec<(IVec3, u64)>);

    impl BlockSource for Shaft {
        fn block(&self, p: IVec3) -> Option<Block> {
            Some(if p.y < 0 { Block::PLANKS } else { Block::AIR })
        }
    }

    impl super::super::MobWorld for Shaft {
        fn loaded(&self, _: IVec3) -> bool {
            true
        }
        fn surface(&self, _: i32, _: i32) -> Option<i32> {
            Some(-1)
        }
        fn exposed(&self, _: IVec3) -> bool {
            false
        }
        fn mineshaft_carts(&self, visit: &mut dyn FnMut(IVec3, u64)) {
            for &(p, seed) in &self.0 {
                visit(p, seed)
            }
        }
    }

    /// `MineShaftCorridor.createChest`: one chest minecart per cell, at
    /// its centre, filled from `abandoned_mineshaft`, saved with the level
    /// and never spawned twice, even after a reload.
    #[test]
    fn mineshaft_chest_minecarts_spawn_once_with_their_loot_and_stay_saved() {
        let w = Shaft(vec![(IVec3::new(3, 0, 5), 11), (IVec3::new(9, 0, 5), 12)]);
        let mut e = super::super::Entities::new(7);
        e.populate_mineshaft_carts(&w);
        assert_eq!(e.minecarts.len(), 2);
        let cart = &e.minecarts[0];
        assert_eq!(cart.kind, CartKind::Chest);
        assert_eq!((cart.pos.x, cart.pos.z), (3.5, 5.5));
        assert_eq!(cart.slots, crate::world::mineshaft::loot(11).slots);
        assert!(cart.slots.iter().any(Option::is_some), "the abandoned_mineshaft table always rolls something");
        e.populate_mineshaft_carts(&w);
        assert_eq!(e.minecarts.len(), 2, "a cart's cell spawns it once");
        let saved = e.minecarts_to_string();
        let mut reloaded = super::super::Entities::new(7);
        reloaded.load_minecarts(&saved);
        assert_eq!(reloaded.minecarts.len(), 2);
        assert_eq!(reloaded.minecarts[0].slots, e.minecarts[0].slots);
        reloaded.load_villagers(&e.villagers_to_string());
        reloaded.minecarts.clear();
        reloaded.populate_mineshaft_carts(&w);
        assert!(reloaded.minecarts.is_empty(), "a reloaded world respawned its mineshaft carts");
    }

    struct Campsite(Vec<(IVec3, u8, f64)>);

    impl BlockSource for Campsite {
        fn block(&self, p: IVec3) -> Option<Block> {
            Some(if p.y < 0 { Block::DIRT } else { Block::AIR })
        }
    }

    impl super::super::MobWorld for Campsite {
        fn loaded(&self, _: IVec3) -> bool {
            true
        }
        fn surface(&self, _: i32, _: i32) -> Option<i32> {
            Some(-1)
        }
        fn exposed(&self, _: IVec3) -> bool {
            false
        }
        fn camp_cushions(&self, visit: &mut dyn FnMut(IVec3, u8, f64)) {
            for &(p, colour, lift) in &self.0 {
                visit(p, colour, lift)
            }
        }
    }

    /// v1.10 Track 8: a generation 12 campsite's cushions spawn once each,
    /// of their colour, centred in their cell at its height, and a reloaded
    /// world never brings them back.
    #[test]
    fn campsite_cushions_spawn_once_and_stay_saved() {
        let w = Campsite(vec![(IVec3::new(3, -1, 5), 14, 0.9375), (IVec3::new(6, 0, 2), 4, 0.0)]);
        let mut e = super::super::Entities::new(7);
        e.populate_camp_cushions(&w);
        assert_eq!(e.minecarts.len(), 2);
        let red = e.minecarts.iter().find(|c| c.kind == CartKind::Cushion { colour: 14 }).expect("the red cushion");
        assert_eq!(red.pos, DVec3::new(3.5, -1.0 + 0.9375, 5.5));
        let yellow = e.minecarts.iter().find(|c| c.kind == CartKind::Cushion { colour: 4 }).expect("the yellow one");
        assert_eq!(yellow.pos, DVec3::new(6.5, 0.0, 2.5));
        e.populate_camp_cushions(&w);
        assert_eq!(e.minecarts.len(), 2, "a cushion's cell spawns it once");
        let mut reloaded = super::super::Entities::new(7);
        reloaded.load_minecarts(&e.minecarts_to_string());
        assert_eq!(reloaded.minecarts.len(), 2);
        reloaded.load_villagers(&e.villagers_to_string());
        reloaded.minecarts.clear();
        reloaded.populate_camp_cushions(&w);
        assert!(reloaded.minecarts.is_empty(), "a reloaded world respawned its campsite cushions");
    }

    fn world() -> World {
        let mut w = World::new_headless(Arc::new(Generator::new(3)), Default::default(), 2);
        w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        w
    }

    fn track(w: &mut World, z: i32, n: i32) {
        for x in 0..n {
            let p = IVec3::new(x, 140, z);
            w.set_block(p - IVec3::Y, Block::STONE);
            w.set_block(p, Block::RAIL);
        }
    }

    #[test]
    fn old_cart_save_still_loads_and_full_width_player_ids_roundtrip() {
        let mut c = Minecart::new(1, CartKind::Rideable, DVec3::new(3., 140., 3.));
        let old = c.serialize().split(',').take(14).collect::<Vec<_>>().join(",");
        assert!(Minecart::deserialize(&old).is_some());
        c.rider = Some(super::super::PlayerId(u32::MAX));
        assert_eq!(Minecart::deserialize(&c.serialize()).unwrap().rider, c.rider);
    }
    #[test]
    fn minecart_passengers_sit_at_javas_attachment_point() {
        use super::super::{Mob, MobKind, PlayerId};
        let at = DVec3::new(3.5, 140.0, 3.5);
        for kind in [CartKind::Rideable, CartKind::Furnace, CartKind::Chest] {
            let mut c = Minecart::new(1, kind, at);
            c.rider = Some(PlayerId::HOST);
            // `passengerAttachments(0.1875F)` less the player's 0.6
            // (`Avatar.DEFAULT_VEHICLE_ATTACHMENT`): the feet 0.4125 under
            // the cart's, so standing eyes (1.62) are 1.2075 over them.
            let seat = c.seat_for(PlayerId::HOST).unwrap();
            assert!((seat - DVec3::new(3.5, 140.0 - 0.4125, 3.5)).length() < 1e-12, "{kind:?} {seat}");
            assert!((seat.y + 1.62 - (at.y + 1.2075)).abs() < 1e-12);
        }
        let c = Minecart::new(1, CartKind::Rideable, at);
        // A mob's own vehicle attachment is `-ridingOffset`: a zombie's
        // (-0.7) sinks it 0.7 under the point, halved for a baby.
        let mut zombie = Mob::new(MobKind::Zombie, at, 0.0);
        assert!((c.mob_seat(0, &zombie).y - (140.0 + 0.1875 - 0.7f32 as f64)).abs() < 1e-12);
        zombie.baby = true;
        assert!((c.mob_seat(0, &zombie).y - (140.0 + 0.1875 - 0.35)).abs() < 1e-7);
        // Most mobs ride on the point itself.
        assert_eq!(c.mob_seat(0, &Mob::new(MobKind::Pig, at, 0.0)).y, 140.1875);
        // `LOWERED_PASSENGER_ATTACHMENT`: villagers and wandering traders
        // sit on the cart's feet.
        assert_eq!(c.mob_seat(0, &Mob::new(MobKind::Villager, at, 0.0)).y, 140.0);
        assert_eq!(c.mob_seat(0, &Mob::new(MobKind::WanderingTrader, at, 0.0)).y, 140.0);
    }

    /// v1.0 final F9: carts and boats collide through Java's
    /// `EntityCollisionContext`: neither walks on powder snow, so a short
    /// drop sinks them to the stone under it, and a long one rests on the
    /// 0.9 falling shape for the tick it lands.
    #[test]
    fn carts_and_boats_sink_through_powder_snow_unless_they_fall_far() {
        let base = IVec3::new(8, 140, 8);
        for kind in [CartKind::Rideable, CartKind::Boat { wood: 0, chest: false }] {
            let mut w = world();
            w.set_block(base - IVec3::Y, Block::STONE);
            w.set_block(base, crate::world::scaffolding::POWDER_SNOW);
            let drop = |w: &mut World, from: f64| {
                let mut e = super::super::Entities::new(1);
                e.minecarts.push(Minecart::new(7, kind, base.as_dvec3() + DVec3::new(0.5, from, 0.5)));
                let mut ys = Vec::new();
                for _ in 0..60 {
                    e.tick_minecarts(w, &[]);
                    ys.push(e.minecarts[0].pos.y - base.y as f64);
                }
                ys
            };
            let short = drop(&mut w, 1.2);
            assert!(short.last().unwrap().abs() < 1e-4, "{kind:?} sinks to the stone: {short:?}");
            let long = drop(&mut w, 6.0);
            let rested = long.iter().any(|&y| (y - f64::from(0.9_f32)).abs() < 1e-4);
            assert!(rested, "{kind:?} rests on the falling shape: {long:?}");
            assert!(long.last().unwrap().abs() < 1e-4, "{kind:?} then sinks: {long:?}");
        }
    }

    #[test]
    fn boats_that_fall_below_the_world_are_removed_like_carts() {
        let mut w = world();
        let mut e = super::super::Entities::new(1);
        e.minecarts.push(Minecart::new(7, CartKind::Boat { wood: 0, chest: true }, DVec3::new(5., -129., 5.)));
        e.minecarts.push(Minecart::new(8, CartKind::Rideable, DVec3::new(9., -129., 9.)));
        e.tick_minecarts(&mut w, &[]);
        assert!(e.minecarts.is_empty(), "both vehicles are gone");
        assert!(e.items.is_empty(), "nothing drops into the void");
    }

    #[test]
    fn java_26_3_boats_survive_hard_landings_with_riders_and_cargo() {
        let mut w = world();
        for x in 0..16 {
            for z in 0..16 {
                w.set_block(IVec3::new(x, 139, z), Block::STONE);
            }
        }
        for wood in [0, 9] {
            for chest in [false, true] {
                let mut boat = Minecart::new(1, CartKind::Boat { wood, chest }, DVec3::new(5., 158., 5.));
                boat.rider = Some(super::super::PlayerId::HOST);
                boat.slots[0] = chest.then(|| Stack::new(Item::DIAMOND, 3));
                for _ in 0..200 {
                    boat.step(&w, DVec3::ZERO, false);
                    if boat.on_ground {
                        break;
                    }
                }
                assert!(boat.on_ground && boat.pos.y < 141., "landed from eighteen blocks");
                assert_eq!(boat.damage, 0.);
                assert_eq!(boat.fall_distance, 0.);
                assert_eq!(boat.rider, Some(super::super::PlayerId::HOST));
                let loaded = Minecart::deserialize(&boat.serialize()).unwrap();
                assert_eq!(loaded.slots[0], chest.then(|| Stack::new(Item::DIAMOND, 3)));
                assert_eq!(loaded.kind, boat.kind);
            }
        }
    }

    #[test]
    fn blue_ice_retains_more_boat_momentum_than_packed_ice_or_land() {
        let mut w = world();
        let mut speeds = Vec::new();
        for block in [Block::STONE, crate::world::gadgets::PACKED_ICE, crate::world::overworld_blocks::BLUE_ICE] {
            for x in 0..16 {
                for z in 0..16 {
                    w.set_block(IVec3::new(x, 139, z), block);
                }
            }
            let mut c = Minecart::new(1, CartKind::Boat { wood: 0, chest: false }, DVec3::new(5., 140., 5.));
            c.on_ground = true;
            c.vel.x = 0.1;
            c.step(&w, DVec3::ZERO, false);
            speeds.push(c.vel.x);
        }
        // `getGroundFriction`: stone's 0.6, packed ice's 0.98 and blue
        // ice's 0.989 (as floats), applied once by `floatBoat`.
        assert!((speeds[0] - 0.1 * 0.6f32 as f64).abs() < 1e-12, "{speeds:?}");
        assert!((speeds[1] - 0.1 * 0.98f32 as f64).abs() < 1e-12);
        assert!((speeds[2] - 0.1 * 0.989f32 as f64).abs() < 1e-12);
    }

    #[test]
    fn boats_have_two_seats_and_chest_boats_one_with_twenty_seven_slots() {
        for wood in 0..10 {
            for chest in [false, true] {
                let kind = CartKind::Boat { wood, chest };
                assert_eq!(CartKind::from_item(kind.item()), Some(kind));
                assert_eq!(CartKind::from_u8(kind.code()), Some(kind));
                assert_eq!(kind.seats(), if chest { 1 } else { 2 });
                let mut c = Minecart::new(1, kind, DVec3::new(3., 140., 3.));
                c.rider = Some(super::super::PlayerId::HOST);
                if !chest {
                    c.second_rider = Some(super::super::PlayerId(2));
                }
                c.slots[0] = chest.then(|| Stack::new(Item::DIAMOND, 3));
                let loaded = Minecart::deserialize(&c.serialize()).unwrap();
                assert_eq!(loaded.serialize(), c.serialize());
                assert_eq!(c.slot_count(), if chest { 27 } else { 0 });
            }
        }
    }

    #[test]
    fn boat_pickup_preserves_mob_index_order_and_includes_unindexed_mobs() {
        use super::super::{Mob, MobKind};
        let mut w = world();
        let mut e = super::super::Entities::new(1);
        let cart_id = 7;
        e.minecarts.push(Minecart::new(cart_id, CartKind::Boat { wood: 0, chest: false }, DVec3::new(3.5, 140.0, 3.5)));
        for (j, simulation_active) in [false, true, true].into_iter().enumerate() {
            let mut mob = Mob::new(MobKind::Chicken, DVec3::new(3.5 + j as f64 * 0.1, 140.0, 3.5), 0.0);
            mob.simulation_active = simulation_active;
            e.mobs.push(mob);
        }

        e.tick_minecarts(&mut w, &[]);

        assert_eq!(e.mobs[0].riding, Some(cart_id));
        assert_eq!(e.mobs[1].riding, Some(cart_id));
        assert_eq!(e.mobs[2].riding, None);
    }

    #[test]
    fn boat_floats_and_paddles_then_coasts_on_water() {
        let mut w = world();
        for x in 0..16 {
            for z in 0..16 {
                w.set_block(IVec3::new(x, 140, z), Block::WATER);
            }
        }
        let mut c = Minecart::new(1, CartKind::Boat { wood: 0, chest: false }, DVec3::new(3., 140.45, 3.));
        c.rider = Some(super::super::PlayerId::HOST);
        for _ in 0..30 {
            // Forward: the boat faces +x (yaw 0).
            c.boat_keys = Some(boat::Keys { up: true, ..Default::default() });
            c.step(&w, DVec3::ZERO, false);
        }
        assert!(c.pos.x > 5. && c.pos.y > 140.5 && c.pos.y < 141., "{:?}", c.pos);
        let before = c.vel.x;
        c.step(&w, DVec3::ZERO, false);
        assert!(c.vel.x > 0. && c.vel.x < before);
    }

    #[test]
    fn boats_ride_up_bubble_columns_and_are_dragged_under_by_magma_ones() {
        use crate::world::bubble::{DOWN, UP};
        for (column, rises) in [(UP, true), (DOWN, false)] {
            let mut w = world();
            for x in 0..16 {
                for z in 0..16 {
                    for y in 130..160 {
                        w.set_block(IVec3::new(x, y, z), Block::WATER);
                    }
                }
            }
            for y in 130..160 {
                w.edit(IVec3::new(3, y, 3), column, false);
            }
            let mut c = Minecart::new(1, CartKind::Boat { wood: 0, chest: false }, DVec3::new(3.5, 145.0, 3.5));
            for _ in 0..40 {
                c.step(&w, DVec3::ZERO, false);
            }
            assert_eq!(c.pos.y > 145.5, rises, "{column:?}: {}", c.pos.y);
        }
    }

    /// v1.0 R15b (ENV-01a): a minecart off its rails in a bubble column is
    /// lifted (up to 0.7 a tick inside, 1.8 at the top) or dragged under
    /// (down to 0.3) by `Entity`'s capped handlers after its move, and its
    /// fall resets; a cart in still water sinks.
    #[test]
    fn minecarts_ride_bubble_columns_like_any_entity() {
        use crate::world::bubble::{DOWN, UP};
        for (column, rises) in [(Some(UP), true), (Some(DOWN), false), (None, false)] {
            let mut w = world();
            for x in 0..16 {
                for z in 0..16 {
                    for y in 130..160 {
                        w.set_block(IVec3::new(x, y, z), Block::WATER);
                    }
                }
            }
            if let Some(column) = column {
                for y in 130..160 {
                    w.edit(IVec3::new(3, y, 3), column, false);
                }
            }
            let mut c = Minecart::new(1, CartKind::Rideable, DVec3::new(3.5, 145.0, 3.5));
            let mut fastest: f64 = 0.0;
            for _ in 0..20 {
                c.step(&w, DVec3::ZERO, false);
                fastest = fastest.max(c.vel.y.abs());
            }
            assert_eq!(c.pos.y > 145.5, rises, "{column:?}: {}", c.pos.y);
            if let Some(column) = column {
                let cap = if column == UP { 0.7 } else { 0.3 };
                assert!(fastest <= cap + 0.05, "{column:?}: {fastest}");
                assert_eq!(c.fall_distance, 0.0);
            }
        }
    }

    fn arrow_hit(burning: bool, speed: f64) -> Option<ProjectileHit> {
        Some(ProjectileHit::Arrow { spectral: false, burning, motion: DVec3::X * speed })
    }

    #[test]
    fn arrows_wear_boats_down_break_cushions_and_set_off_tnt_carts_when_burning() {
        let mut e = super::super::Entities::new(1);
        let boat = e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, DVec3::new(3., 140., 3.));
        // `VehicleEntity.hurtServer`: damage * 10 adds up, and past 40 it breaks.
        e.shoot_cart(boat, 2.0, Cause::ARROW, arrow_hit(false, 20.));
        assert!(e.cart(boat).is_some_and(|c| c.damage == 20.0));
        e.shoot_cart(boat, 3.0, Cause::ARROW, arrow_hit(false, 20.));
        assert!(e.cart(boat).is_none());
        assert_eq!(e.items.len(), 1);
        // A creative player's arrow removes it without a drop.
        let boat = e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, DVec3::new(3., 140., 3.));
        e.shoot_cart(boat, 1.0, Cause { creative_player: true, ..Cause::ARROW }, arrow_hit(false, 20.));
        assert!(e.cart(boat).is_none() && e.items.len() == 1);
        // `MinecartTNT.hurtServer`: a burning arrow sets it off.
        let tnt = e.spawn_cart(CartKind::Tnt, DVec3::new(3., 140., 3.));
        let shot = e.shoot_cart(tnt, 1.0, Cause::ARROW, arrow_hit(true, 60.));
        assert!(matches!(shot, Some(super::super::EntityEvent::CartExplosion { spares_rails: false, .. })));
        assert!(e.cart(tnt).is_none());
        // v1.14 Track 8: `Cushion.showBreakingParticles`, ten bits of its
        // own wool two thirds up it.
        let at = DVec3::new(3., 140., 3.);
        let cushion = e.spawn_cart(CartKind::Cushion { colour: 14 }, at);
        let height = e.cart(cushion).map(|c| c.aabb().1.y - 140.0).unwrap();
        e.particles.drain().for_each(drop);
        e.shoot_cart(cushion, 1.0, Cause::ARROW, arrow_hit(false, 20.));
        assert!(e.cart(cushion).is_none());
        match e.particles.drain().collect::<Vec<_>>()[..] {
            [crate::particles::Request::Blocks { pos, block, count: 10, speed: 0.05, .. }] => {
                assert_eq!(block, Block::wool(crate::color::DyeColor::Red));
                assert!((pos - at - DVec3::Y * (height * 2.0 / 3.0)).length() < 1e-9, "{pos}");
            }
            ref other => panic!("{other:?}"),
        }
    }

    #[test]
    fn boat_cannot_mount_third_player_and_dismount_keeps_other_rider() {
        let mut e = super::super::Entities::new(1);
        let mut w = world();
        let id = e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, DVec3::new(3., 140., 3.));
        let eye = DVec3::new(3., 140.3, 1.);
        for player in [super::super::PlayerId(1), super::super::PlayerId(2)] {
            assert_eq!(e.mount_cart(eye, DVec3::Z, 5., player), Some(id));
        }
        assert_eq!(e.mount_cart(eye, DVec3::Z, 5., super::super::PlayerId(3)), None);
        assert!(e.dismount(&w, super::super::PlayerId(1)).is_some());
        assert_eq!(e.cart(id).unwrap().rider, Some(super::super::PlayerId(2)));
        e.tick_minecarts(&mut w, &[]);
    }

    #[test]
    fn chorus_fruit_dismounts_a_boat_rider_before_teleporting() {
        // `TeleportRandomlyConsumeEffect` calls `stopRiding` first, so the
        // seat can't pull the player back.
        let mut e = super::super::Entities::new(1);
        let mut w = world();
        for x in 0..16 {
            for z in 0..16 {
                w.set_block(IVec3::new(x, 139, z), Block::STONE);
            }
        }
        let player = super::super::PlayerId(3);
        let id = e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, DVec3::new(8., 140., 8.));
        assert_eq!(e.mount_cart(DVec3::new(8., 140.3, 6.), DVec3::Z, 5., player), Some(id));
        let mut s = crate::session::PlayerSession::new(player, DVec3::new(8., 140., 8.));
        s.player.vehicle = Some(id);
        s.chorus_teleport(&w, &mut e);
        assert_eq!(s.player.vehicle, None);
        assert_eq!(e.cart(id).unwrap().rider, None);
    }

    #[test]
    fn straight_rail_keeps_speed_under_the_cap_and_friction_slows_it() {
        let mut w = world();
        track(&mut w, 0, 16);
        w.tick_redstone();
        let mut cart = Minecart::new(1, CartKind::Rideable, DVec3::new(1.5, 140.0, 0.5));
        cart.vel.x = 0.5;
        let before = cart.vel.x;
        cart.step(&w, DVec3::ZERO, false);
        let moved = cart.pos.x - 1.5;
        assert!(moved <= MAX_SPEED + 1e-6, "displacement {moved}");
        assert!(cart.vel.x < before, "friction");
        assert!((cart.pos.z - 0.5).abs() < 1e-6, "snapped to the rail");
        assert!(cart.pos.y > 140.0 && cart.pos.y < 141.0);
    }

    #[test]
    fn carts_in_water_move_at_half_speed_and_slow_down_more_like_java() {
        // Java OldMinecartBehavior: max speed 0.2 and the 0.95 water slowdown while in water.
        let mut w = world();
        track(&mut w, 0, 8);
        w.tick_redstone();
        let start = DVec3::new(1.5, 140.4, 0.5);
        let mut dry = Minecart::new(1, CartKind::Rideable, start);
        dry.vel.x = 0.35;
        dry.step(&w, DVec3::ZERO, false);
        w.set_block(IVec3::new(1, 141, 0), Block::WATER);
        let mut wet = Minecart::new(2, CartKind::Rideable, start);
        wet.vel.x = 0.35;
        wet.step(&w, DVec3::ZERO, false);
        assert!(dry.pos.x - start.x > 0.3, "dry displacement {}", dry.pos.x - start.x);
        assert!(wet.pos.x - start.x <= WATER_MAX_SPEED + 1e-6, "wet displacement {}", wet.pos.x - start.x);
        assert!((wet.vel.x / dry.vel.x - WATER_SLOWDOWN).abs() < 1e-9, "{} vs {}", wet.vel.x, dry.vel.x);
    }

    #[test]
    fn dismounting_prefers_the_cart_sides_and_a_valid_floor_like_java() {
        let mut w = world();
        track(&mut w, 8, 8);
        for x in 0..8 {
            for z in 6..11 {
                w.set_block(IVec3::new(x, 139, z), Block::STONE);
            }
        }
        // A cart rolling east (yaw pi, as `step` derives it): sideways is +z (south) first.
        let mut cart = Minecart::new(1, CartKind::Rideable, DVec3::new(3.5, 140.0625, 8.5));
        cart.yaw = std::f32::consts::PI;
        assert_eq!(cart.motion_direction(), IVec3::X);
        assert_eq!(cart.dismount_position(&w), DVec3::new(3.5, 140.0, 9.5));
        cart.flipped = true;
        assert_eq!(cart.motion_direction(), IVec3::NEG_X);
        assert_eq!(cart.dismount_position(&w), DVec3::new(3.5, 140.0, 7.5));
        cart.flipped = false;
        // A wall to the south pushes the player to the north side.
        w.set_block(IVec3::new(3, 140, 9), Block::STONE);
        w.set_block(IVec3::new(3, 141, 9), Block::STONE);
        assert_eq!(cart.dismount_position(&w), DVec3::new(3.5, 140.0, 7.5));
        // Java tries every side at one height before the next height, so a free level cell
        // on the north side beats stepping up onto the one-block ledge to the south.
        w.set_block(IVec3::new(3, 141, 9), Block::AIR);
        assert_eq!(cart.dismount_position(&w), DVec3::new(3.5, 140.0, 7.5));
    }

    #[test]
    fn a_slope_adds_downhill_speed() {
        let mut w = world();
        // Rail at x=2 climbs east onto the rail at x=3,y=141.
        for x in 0..3 {
            let p = IVec3::new(x, 140, 0);
            w.set_block(p - IVec3::Y, Block::STONE);
            w.set_block(p, Block::RAIL);
        }
        w.set_block(IVec3::new(3, 140, 0), Block::STONE);
        w.set_block(IVec3::new(3, 141, 0) - IVec3::Y, Block::STONE);
        w.set_block(IVec3::new(2, 140, 0), Block::RAIL);
        w.set_block(IVec3::new(3, 141, 0), Block::RAIL);
        w.tick_redstone();
        let mut cart = Minecart::new(1, CartKind::Rideable, DVec3::new(2.5, 140.1, 0.5));
        cart.step(&w, DVec3::ZERO, false);
        assert!(cart.vel.x < 0.0, "the low end is west, vel {}", cart.vel.x);
    }

    #[test]
    fn powered_rail_boosts_and_unpowered_brakes() {
        let mut w = world();
        let p = IVec3::new(4, 140, 0);
        w.set_block(p - IVec3::Y, Block::STONE);
        w.set_block(p - IVec3::Y, crate::world::redstone_blocks::REDSTONE_BLOCK);
        w.set_block(p, rails::special(RailKind::Powered, RailShape::EastWest, false));
        w.tick_redstone();
        assert!(rails::is_powered(w.get_block(p).unwrap()), "redstone block powers the rail");
        let mut cart = Minecart::new(1, CartKind::Rideable, DVec3::new(4.5, 140.05, 0.5));
        cart.vel.x = 0.05;
        cart.step(&w, DVec3::ZERO, false);
        assert!(cart.vel.x > 0.05, "boost {}", cart.vel.x);

        w.set_block(p - IVec3::Y, Block::STONE);
        w.tick_redstone();
        let mut slow = Minecart::new(2, CartKind::Rideable, DVec3::new(4.5, 140.05, 0.5));
        slow.vel.x = 0.2;
        slow.step(&w, DVec3::ZERO, false);
        assert!(slow.vel.x < 0.12, "brake {}", slow.vel.x);
    }

    #[test]
    fn carts_exchange_momentum_and_saves_round_trip() {
        let mut a = Minecart::new(1, CartKind::Rideable, DVec3::new(0.0, 0.0, 0.0));
        let mut b = Minecart::new(2, CartKind::Chest, DVec3::new(0.4, 0.0, 0.0));
        a.vel.x = 0.3;
        a.slots[0] = Some(Stack::new(Item::DIAMOND, 3));
        b.kind = CartKind::Chest;
        push_pair(&mut a, &mut b);
        assert!(b.vel.x > 0.05 && a.vel.x < 0.3);
        let saved = a.serialize();
        let loaded = Minecart::deserialize(&saved).unwrap();
        assert_eq!(loaded.id, 1);
        assert_eq!(loaded.vel.x, a.vel.x);
        assert_eq!(loaded.slots[0], a.slots[0]);
    }

    #[test]
    fn moving_tnt_cart_takes_the_full_hit_before_rolling_a_short_fuse() {
        let pos = DVec3::new(4.5, 140., 4.5);
        let eye = pos + DVec3::new(0., 0.3, -2.);
        for seed in 1..=16 {
            let mut e = super::super::Entities::new(seed);
            let id = e.spawn_cart(CartKind::Tnt, pos);
            e.cart_mut(id).unwrap().vel = DVec3::X * 0.1;
            for hit in 1..=4 {
                assert!(e.hurt_cart(eye, DVec3::Z, 3., false));
                let c = e.cart(id).unwrap();
                assert_eq!(c.fuse, None, "hit {hit} is at or under 40");
                assert_eq!((c.damage, c.hurt_time, c.hurt_back), (10. * hit as f32, 10, hit % 2 != 0));
            }
            // 26.4.1 MinecartTNT.destroy rolls twice, only on the first breaking hit.
            let mut rolls = e.rng.clone();
            let expected = Some((rolls.next_int(20) + rolls.next_int(20)) as u16);
            assert!(e.hurt_cart(eye, DVec3::Z, 3., false));
            let c = e.cart(id).unwrap();
            assert_eq!((c.fuse, c.damage, c.hurt_back), (expected, 50., true));
            assert_eq!(Minecart::deserialize(&c.serialize()).unwrap().fuse, expected);
            assert!(e.hurt_cart(eye, DVec3::Z, 3., false));
            let c = e.cart(id).unwrap();
            assert_eq!((c.fuse, c.damage, c.hurt_back), (expected, 60., false));
            assert!(e.items.is_empty());
        }
    }

    #[test]
    fn slow_tnt_carts_drop_even_when_lit_and_creative_discards_a_moving_one() {
        let pos = DVec3::new(4.5, 140., 4.5);
        let eye = pos + DVec3::new(0., 0.3, -2.);
        let named = Stack::new(Item::TNT_MINECART, 1).with_name("Express").unwrap();
        for fuse in [None, Some(30)] {
            let mut e = super::super::Entities::new(1);
            let id = e.spawn_cart(CartKind::Tnt, pos);
            let c = e.cart_mut(id).unwrap();
            c.fuse = fuse;
            c.vel = DVec3::new(0.099, -0.4, 0.);
            c.map_data.name = named.name;
            assert!(e.hurt_cart_by(eye, DVec3::Z, 3., false, 5.));
            assert!(e.cart(id).is_none());
            assert_eq!(e.items.len(), 1);
            assert_eq!(e.items[0].stack, named);
        }
        let mut e = super::super::Entities::new(1);
        let id = e.spawn_cart(CartKind::Tnt, pos);
        let c = e.cart_mut(id).unwrap();
        c.vel.z = 0.3;
        c.map_data.flags.set(Flag::Invulnerable, true);
        assert!(!e.hurt_cart_by(eye, DVec3::Z, 3., false, 5.));
        assert_eq!(e.cart(id).unwrap().fuse, None);
        assert!(e.hurt_cart(eye, DVec3::Z, 3., true));
        assert!(e.cart(id).is_none() && e.items.is_empty() && e.pending_sounds.is_empty());
    }

    #[test]
    fn blasts_rock_boats_and_carts_and_add_to_earlier_damage() {
        let w = world();
        let pos = DVec3::new(8.5, 140., 8.5);
        let eye = pos + DVec3::new(0., 0.3, -2.);
        // Exactly on the outer edge, ExplosionDamageCalculator deals one damage.
        let center = pos + DVec3::X * 4.;
        for kind in [CartKind::Chest, CartKind::Boat { wood: 0, chest: true }] {
            for drops in [false, true] {
                let mut e = super::super::Entities::new(7);
                e.entity_drops = drops;
                let id = e.spawn_cart(kind, pos);
                let cargo = Stack::new(Item::DIAMOND, 3);
                e.cart_mut(id).unwrap().slots[0] = Some(cargo);
                assert!(e.hurt_cart_by(eye, DVec3::Z, 3., false, 3.));
                e.explode(&w, center, 2.);
                let c = e.cart(id).unwrap();
                assert_eq!((c.damage, c.hurt_time, c.hurt_back), (40., 10, false), "{kind:?}");
                let mut row = serde_json::json!({});
                c.write_boat_look(&mut row);
                assert_eq!(row["hurt"], serde_json::json!([10, false, 40.0]));
                assert!(e.items.is_empty());
                let c = e.cart_mut(id).unwrap();
                c.step(&w, DVec3::ZERO, false);
                assert_eq!((c.damage, c.hurt_time), (39., 9));
                let center = c.pos + DVec3::X * 4.;
                e.explode(&w, center, 2.);
                assert!(e.cart(id).is_none(), "the second blast takes {kind:?} over 40");
                assert_eq!(e.items.len(), if drops { 2 } else { 0 });
                if drops {
                    assert!(e.items.iter().any(|i| i.stack == cargo));
                    assert!(e.items.iter().any(|i| i.stack == Stack::new(kind.item(), 1)));
                }
            }
        }
    }

    #[test]
    fn wither_blasts_obey_griefing_and_invulnerability_only_stops_damage() {
        use crate::world::vibration::{EventSource, GameEvent};
        let w = world();
        let pos = DVec3::new(8.5, 140., 8.5);
        let center = pos - DVec3::Z;
        let mut e = super::super::Entities::new(7);
        let boat = e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, pos);
        let cart = e.spawn_cart(CartKind::Rideable, pos);
        let tnt = e.spawn_cart(CartKind::Tnt, pos);
        e.cart_mut(cart).unwrap().map_data.flags.set(Flag::Invulnerable, true);
        e.spawn_wither(center, 0.);
        let uid = e.mobs.last().unwrap().uid;
        let source = e.wither_blast_source(2., Some(uid));
        e.wither_blast_mobs_by(&w, center, 2., false, source, &mut Vec::new());
        assert!(e.minecarts.iter().all(|c| c.vel == DVec3::ZERO && c.hurt_time == 0));
        assert_eq!(e.cart(tnt).unwrap().ignition_source, None);
        assert!(e.sculk.events.is_empty());
        e.wither_blast_mobs_by(&w, center, 2., true, source, &mut Vec::new());
        assert_eq!(e.cart(tnt).unwrap().ignition_source.unwrap().by, Some(Owner::Mob(uid)));
        assert!(e.cart(boat).is_none());
        assert_eq!(
            e.sculk.events,
            [
                (pos, GameEvent::EntityDamage, EventSource::mob(uid), None),
                (pos, GameEvent::EntityDie, EventSource::NONE, None),
                (pos, GameEvent::EntityDamage, EventSource::mob(uid), None),
            ]
        );
        let c = e.cart(cart).unwrap();
        assert_eq!((c.damage, c.hurt_time), (0., 0));
        assert!((c.vel.length() - 0.75).abs() < 1e-8 && c.vel.z > 0. && c.vel.y > 0.);
    }

    #[test]
    fn a_blast_only_posts_a_cushions_death_and_skips_a_detonated_cart() {
        use crate::entity::PlayerId;
        use crate::world::vibration::{EventSource, GameEvent};
        let w = world();
        let pos = DVec3::new(8.5, 140., 8.5);
        let mut e = super::super::Entities::new(7);
        let tnt = e.spawn_cart(CartKind::Tnt, pos + DVec3::X);
        e.cart_mut(tnt).unwrap().pending_blast = Some(0.);
        let cushion = e.spawn_cart(CartKind::Cushion { colour: 0 }, pos);
        e.explode_by(&w, pos, 2., (true, true), Some(Owner::Player(PlayerId(6))));
        assert!(e.cart(cushion).is_none());
        assert_eq!(e.cart(tnt).unwrap().pending_blast, Some(0.));
        assert_eq!(e.sculk.events, [(pos, GameEvent::EntityDie, EventSource::NONE, None)]);
    }

    #[test]
    fn a_blast_rocks_and_pushes_only_eligible_vehicles_and_does_not_restart_a_fuse() {
        use crate::entity::{Entities, PlayerId};
        use crate::world::vibration::GameEvent;
        let mut w = world();
        let pos = DVec3::new(8.5, 140., 8.5);
        let center = pos - DVec3::X * 3.75;
        let mut e = Entities::new(7);
        e.villager_griefing = false;
        let id = e.spawn_cart(CartKind::Tnt, pos);
        e.explode_by(&w, center, 2., (false, false), Some(Owner::Mob(3)));
        let c = e.cart(id).unwrap();
        assert_eq!((c.fuse, c.damage, c.vel), (None, 0., DVec3::ZERO));
        assert!(e.sculk.events.is_empty());
        let by = PlayerId(7);
        e.explode_by(&w, center, 2., (true, true), Some(Owner::Player(by)));
        let c = e.cart(id).unwrap();
        let fuse = c.fuse.expect("a weak blast is enough");
        assert_eq!((c.hurt_back, c.hurt_time), (true, 10));
        assert!((c.vel.length() - 0.0625).abs() < 1e-8 && c.vel.x > 0. && c.vel.y > 0.);
        assert!(matches!(e.sculk.events.as_slice(), [(_, GameEvent::EntityDamage, s, _)] if s.player == Some(by)));
        e.explode(&w, center, 2.);
        let c = e.cart(id).unwrap();
        assert_eq!((c.fuse, c.hurt_back), (Some(fuse), false));
        assert_eq!(e.pending_sounds.len(), 1, "only the first ignition plays a sound");
        assert!(e.items.is_empty());
        e.cart_mut(id).unwrap().fuse = Some(0);
        let (cause, credit, _) = detonate(&mut e, &mut w);
        assert_eq!((cause.by, credit), (Some(Owner::Player(by)), true));
    }

    fn detonate(e: &mut super::super::Entities, w: &mut World) -> (Cause, bool, bool) {
        e.tick_minecarts(w, &[]);
        let mut blasts = e.pending_sounds.drain(..).filter_map(|ev| match ev {
            super::super::EntityEvent::CartExplosion { cause, credit_player, spares_rails, .. } => {
                Some((cause, credit_player, spares_rails))
            }
            _ => None,
        });
        let blast = blasts.next().expect("a TNT minecart exploded");
        assert!(blasts.next().is_none());
        blast
    }

    /// MinecartTNT.hurtServer explodes with the burning arrow's source
    /// immediately, even when carts already ticked before the arrow.
    #[test]
    fn a_burning_arrow_takes_blast_credit_even_on_a_lit_tnt_cart() {
        use crate::entity::{Arrow, BlastOrigin, Ctx, Entities, EntityEvent, MobKind, PlayerId, Target};
        let mut w = world();
        let at = DVec3::new(8.5, 140., 8.5);
        w.set_block(at.floor().as_ivec3() - IVec3::Y, Block::STONE);
        let from = at + DVec3::new(-1.25, 0.35, 0.);
        let shooter = PlayerId(31);
        let ctx = Ctx::overworld(vec![Target::new(shooter, at + DVec3::Z * 6., true)], 0.);
        for (expected, spectral, primed) in [
            (Some(Owner::Player(shooter)), false, true),
            (Some(Owner::Mob(11)), false, true),
            (None, false, true),
            (None, true, false),
        ] {
            let mut e = Entities::new(3);
            let id = e.spawn_cart(CartKind::Tnt, at);
            let first = Some(Owner::Player(PlayerId(7)));
            if primed {
                e.shoot_cart(id, 1., Cause::BLAZE_FIREBALL.by(first), Some(ProjectileHit::SmallFireball));
            }
            e.tick_minecarts(&mut w, &[]);
            let impact_pos = e.cart(id).unwrap().pos;
            let mut arrow = match expected {
                Some(Owner::Player(player)) => {
                    let mut arrow = Arrow::shot(from, DVec3::X, 1., true);
                    arrow.owner = Some(player);
                    arrow
                }
                Some(Owner::Mob(uid)) => {
                    e.spawn(MobKind::Skeleton, at - DVec3::X * 4.);
                    e.mobs[0].uid = uid;
                    Arrow::mob_shot(from, DVec3::X * 40., Cause::ARROW, uid)
                }
                None => Arrow::dispensed(from, DVec3::X * 40.),
            };
            arrow.spectral = spectral;
            arrow.fire = 100;
            e.arrows.push(arrow);
            let events = e.update(0.05, &w, &ctx);
            assert!(e.cart(id).is_none());
            let (cause, credit, spared) = events
                .into_iter()
                .find_map(|ev| match ev {
                    EntityEvent::CartExplosion { center, cause, credit_player, spares_rails, .. } => {
                        assert_eq!(center, impact_pos);
                        Some((cause, credit_player, spares_rails))
                    }
                    _ => None,
                })
                .expect("burning arrow detonates during the projectile update");
            assert_eq!((cause.by, credit, spared), (expected, expected == Some(Owner::Player(shooter)), primed));
            assert!(cause.tnt);
            assert_eq!(cause.kind, DamageType::PlayerExplosion);
            if expected.is_none() {
                assert_eq!(
                    cause.text,
                    if spectral { "was blown up by Spectral Arrow" } else { "was blown up by Arrow" }
                );
                e.spawn(MobKind::Cow, at + DVec3::X);
                e.explode_from(&w, impact_pos, 4., (credit, true), cause, BlastOrigin::Cart { spares_rails: spared });
                let victim = &e.mobs[0];
                assert!(!victim.alive() && victim.killed_by().is_none() && e.orbs.is_empty());
                let striker = victim.last_striker.unwrap();
                assert_eq!((striker.damage, striker.attacker), ("player_explosion", None));
            }
        }
    }

    #[test]
    fn a_second_burning_arrow_cannot_change_a_tnt_carts_blast_or_leave_a_fuse_to_save() {
        use crate::entity::{Ctx, Entities, EntityEvent, PlayerId, projectile::Struck};
        let mut w = world();
        let p = IVec3::new(8, 140, 8);
        w.set_block(p - IVec3::Y, crate::world::redstone_blocks::REDSTONE_BLOCK);
        w.set_block(p, rails::special(RailKind::Activator, RailShape::EastWest, true));
        let mut e = Entities::new(3);
        let id = e.place_cart(&w, CartKind::Tnt, p).unwrap();
        let c = e.cart_mut(id).unwrap();
        c.vel = DVec3::X * 0.4;
        let at = c.pos;
        let shot = |player, velocity| EntityEvent::EntityShot {
            struck: Struck::Cart(id),
            pos: at - DVec3::X * 0.49,
            damage: 1.,
            projectile: ProjectileHit::Arrow { burning: true, spectral: false, motion: velocity },
            owner: Some(Owner::Player(PlayerId(player))),
        };
        // Five blocks per second (0.25/tick), slower than the cart and
        // the second shot. MinecartTNT.hurtServer uses full arrow motion.
        let mut events = [shot(7, DVec3::new(3., -4., 0.)), shot(8, DVec3::X * 120.)];
        let expected = (4. + e.rng.clone().next_f64() * 1.5 * 0.25) as f32;
        e.apply_entity_shots(&mut events, &Ctx::overworld(vec![], 0.));
        let EntityEvent::CartExplosion { center, power, spares_rails, cause, .. } = events[0] else {
            panic!("missing immediate blast");
        };
        assert_eq!((center, power, spares_rails), (at, expected, false));
        assert_eq!(cause.by, Some(Owner::Player(PlayerId(7))));
        assert!(!matches!(events[1], EntityEvent::CartExplosion { .. }));
        let mut props = Default::default();
        e.save_props(&mut props);
        let mut loaded = Entities::new(3);
        loaded.load_props(&props);
        for entities in [&mut e, &mut loaded] {
            assert!(entities.cart(id).is_none());
            entities.tick_minecarts(&mut w, &[]);
            assert!(entities.pending_sounds.is_empty() && entities.items.is_empty());
        }
    }

    #[test]
    fn a_fireball_lit_cart_remembers_its_blaze_and_can_chain_without_mob_griefing() {
        use crate::entity::{BlastOrigin, Ctx, Entities, MobKind, fireball::Fireball};
        let mut w = world();
        let at = DVec3::new(8.5, 140., 8.5);
        let mut e = Entities::new(3);
        e.spawn(MobKind::Blaze, at - DVec3::X * 4.);
        e.ensure_mob_ids();
        let by = Some(Owner::Mob(e.mobs[0].uid));
        let id = e.spawn_cart(CartKind::Tnt, at);
        let mut fireball = Fireball::new(at + DVec3::new(-0.6, 0.35, 0.), DVec3::X);
        fireball.owner = by;
        e.fireballs.push(fireball);
        e.update(0.05, &w, &Ctx::overworld(vec![], 0.));
        let c = e.cart_mut(id).unwrap();
        assert!(c.fuse.is_some_and(|f| f <= 38) && c.pending_blast.is_none());
        c.fuse = Some(0);
        e.mobs.clear();
        let (cause, credit, _) = detonate(&mut e, &mut w);
        assert_eq!((cause.by, cause.text, credit), (by, "was blown up by a blaze", false));

        // ServerExplosion.hurtEntities passes the explicit DamageSource
        // to another cart. The indirect source for ignoreExplosion is null.
        e.villager_griefing = false;
        let id = e.spawn_cart(CartKind::Tnt, at + DVec3::X);
        let origin = BlastOrigin::Cart { spares_rails: true };
        e.explode_from(&w, at, 4., (credit, true), cause, origin);
        let cart = e.cart(id).unwrap();
        assert!(cart.fuse.is_some());
        assert_eq!(cart.ignition_source, Some(cause));
    }

    #[test]
    fn cart_blast_credits_the_player_and_names_the_cart_as_the_direct_killer() {
        use crate::entity::{BlastOrigin, Entities, MobKind, PlayerId, loot_context::Direct};
        let w = world();
        let at = DVec3::new(8.5, 140., 8.5);
        let mut e = Entities::new(3);
        let player = PlayerId(31);
        let by = Some(Owner::Player(player));
        let id = e.spawn_cart(CartKind::Tnt, at);
        e.explode_from(&w, at, 2., (true, true), Cause::PLAYER_EXPLOSION.naming(player), BlastOrigin::Ordinary);
        let cause = e.cart(id).unwrap().ignition_source.unwrap();
        assert_eq!(cause.by, by, "an End crystal names the player even though it has no owner");
        assert_eq!(cart_blast_source(Cause::TNT.by(by), None, &[]), cause);
        e.minecarts.clear();
        e.spawn(MobKind::Cow, at + DVec3::X);
        e.explode_from(&w, at, 4., (true, true), cause, BlastOrigin::Cart { spares_rails: true });
        let victim = &e.mobs[0];
        assert!(!victim.alive() && !e.orbs.is_empty());
        assert_eq!(victim.last_cause, Some(cause));
        let (credited, blow) = victim.killed_by().unwrap();
        assert_eq!((credited, blow.damage, blow.direct), (player, "player_explosion", "tnt minecart"));
        let striker = victim.last_striker.unwrap();
        assert_eq!(striker.attacker, by);
        assert!(matches!(striker.direct, Some(Direct::Projectile("tnt minecart", _))));
    }

    #[test]
    fn tnt_carts_detonate_only_with_tnt_explodes() {
        let mut w = world();
        track(&mut w, 0, 5);
        for explodes in [true, false] {
            let mut e = super::super::Entities::new(3);
            e.tnt_explodes = explodes;
            let id = e.place_cart(&w, CartKind::Tnt, IVec3::new(2, 140, 0)).unwrap();
            e.cart_mut(id).unwrap().fuse = Some(0);
            e.tick_minecarts(&mut w, &[]);
            assert_eq!(blasts(&mut e).len(), usize::from(explodes), "tnt_explodes = {explodes}");
            assert!(e.minecarts.is_empty(), "a primed cart is gone either way (`MinecartTNT.explode`)");
        }
    }

    /// The TNT cart blasts queued this tick: (centre, whether rails are spared).
    fn blasts(e: &mut super::super::Entities) -> Vec<(DVec3, bool)> {
        std::mem::take(&mut e.pending_sounds)
            .into_iter()
            .filter_map(|ev| match ev {
                super::super::EntityEvent::CartExplosion { center, spares_rails, .. } => Some((center, spares_rails)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn only_a_primed_tnt_carts_blast_spares_rails() {
        let mut w = world();
        for x in 0..12 {
            w.set_block(IVec3::new(x, 139, 0), Block::STONE);
            w.set_block(IVec3::new(x, 140, 0), Block::rail(RailShape::EastWest));
        }
        w.set_block(IVec3::new(12, 140, 0), Block::STONE);
        // The fuse ran out: primed, so the blast spares the track.
        let mut e = super::super::Entities::new(3);
        let id = e.place_cart(&w, CartKind::Tnt, IVec3::new(2, 140, 0)).unwrap();
        e.cart_mut(id).unwrap().fuse = Some(1);
        e.tick_minecarts(&mut w, &[]);
        assert_eq!(e.cart(id).unwrap().fuse, Some(0));
        assert!(blasts(&mut e).is_empty());
        e.tick_minecarts(&mut w, &[]);
        let at = e.minecarts.is_empty().then(|| blasts(&mut e));
        assert_eq!(at.map(|b| b.iter().map(|&(_, s)| s).collect::<Vec<_>>()), Some(vec![true]));
        // Unprimed and driven into a wall: it goes off at once, rails and all.
        let mut e = super::super::Entities::new(3);
        let id = e.place_cart(&w, CartKind::Tnt, IVec3::new(9, 140, 0)).unwrap();
        e.cart_mut(id).unwrap().vel = DVec3::new(0.4, 0.0, 0.0);
        let mut found = Vec::new();
        for _ in 0..20 {
            e.tick_minecarts(&mut w, &[]);
            found.extend(blasts(&mut e));
        }
        assert_eq!(found.len(), 1, "one blast: {found:?}");
        assert!(!found[0].1, "an unprimed cart's blast breaks rails");
        // The blast is centred on the cart's feet (`MinecartTNT.explode` at its position).
        assert!((found[0].0.y - 140.0625).abs() < 0.01, "{:?}", found[0].0);
    }

    #[test]
    fn burning_fireballs_break_carts_and_prime_tnt_carts_with_a_random_fuse() {
        let mut w = world();
        track(&mut w, 0, 6);
        let mut e = super::super::Entities::new(3);
        let rideable = e.place_cart(&w, CartKind::Rideable, IVec3::new(1, 140, 0)).unwrap();
        let tnt = e.place_cart(&w, CartKind::Tnt, IVec3::new(4, 140, 0)).unwrap();
        // A blaze fireball's 5 damage breaks a cart into its item.
        let fireball = Some(ProjectileHit::SmallFireball);
        e.shoot_cart(rideable, 5.0, Cause::UNATTRIBUTED_FIREBALL, fireball);
        assert!(e.cart(rideable).is_none());
        assert!(e.items.iter().any(|i| i.stack.item == Item::MINECART));
        // A burning non-arrow projectile primes a TNT cart instead (`destroy`).
        e.shoot_cart(tnt, 0.5, Cause::UNATTRIBUTED_FIREBALL, fireball);
        let cause = e.cart(tnt).unwrap().ignition_source.unwrap();
        assert_eq!(
            (cause.kind, cause.by, cause.text),
            (DamageType::PlayerExplosion, None, "was blown up by Small Fireball")
        );
        let fuse = e.cart(tnt).and_then(|c| c.fuse).expect("primed, not exploded or dropped");
        assert!(fuse < 39, "nextInt(20) + nextInt(20): {fuse}");
        assert!(blasts(&mut e).is_empty());
        e.tick_minecarts(&mut w, &[]);
        assert!(!e.items.iter().any(|i| i.stack.item == Item::TNT_MINECART));
    }

    #[test]
    fn furnace_carts_and_their_fuel_round_trip_and_others_keep_fifteen_fields() {
        let mut c = Minecart::new(9, CartKind::Furnace, DVec3::new(1.5, 140.0625, 0.5));
        assert_eq!(c.serialize().split(',').count(), 18);
        assert!(c.add_fuel(DVec3::new(0.25, 140.0, 0.5), Item::CHARCOAL));
        let copy = Minecart::deserialize(&c.serialize()).unwrap();
        assert_eq!((copy.kind, copy.fuel, copy.push), (CartKind::Furnace, FUEL_PER_ITEM, DVec3::new(1.25, 0.0, 0.0)));
        // Extra fields on any other cart, or too much fuel, are refused.
        let chest = Minecart::new(3, CartKind::Chest, DVec3::ZERO).serialize();
        assert!(Minecart::deserialize(&format!("{chest},1,0,0")).is_none());
        let full = c.serialize().replacen(&format!(",{FUEL_PER_ITEM},"), &format!(",{},", MAX_FUEL + 1), 1);
        assert!(Minecart::deserialize(&full).is_none());
    }

    #[test]
    fn disabling_tnt_explodes_stops_rail_ignition_but_damage_fuses_fizzle() {
        let mut w = world();
        let p = IVec3::new(8, 140, 8);
        w.set_block(p - IVec3::Y, crate::world::redstone_blocks::REDSTONE_BLOCK);
        w.set_block(p, rails::special(RailKind::Activator, RailShape::NorthSouth, true));
        let mut e = super::super::Entities::new(3);
        e.tnt_explodes = false;
        let id = e.place_cart(&w, CartKind::Tnt, p).unwrap();
        e.tick_minecarts(&mut w, &[]);
        assert_eq!(e.cart(id).unwrap().fuse, None, "a powered rail cannot light the cart");
        // In 26.4.1 destroy writes the short fuse *after* primeFuse returns.
        e.explode(&w, e.cart(id).unwrap().pos + DVec3::X * 4., 2.);
        assert!(e.cart(id).unwrap().fuse.is_some_and(|ticks| ticks <= 38));
        for _ in 0..40 {
            e.tick_minecarts(&mut w, &[]);
        }
        assert!(e.cart(id).is_none());
        assert!(e.pending_sounds.is_empty() && e.items.is_empty(), "no ignition sound, blast or drop");

        let id = e.place_cart(&w, CartKind::Tnt, p).unwrap();
        e.tick_minecarts(&mut w, &[]);
        e.tnt_explodes = true;
        e.tick_minecarts(&mut w, &[]);
        assert_eq!(e.cart(id).unwrap().fuse, Some(79), "still on the powered rail");
        e.tnt_explodes = false;
        e.tick_minecarts(&mut w, &[]);
        assert_eq!(e.cart(id).unwrap().fuse, Some(78), "a lit fuse keeps counting down");
        assert_eq!(e.pending_sounds.len(), 1);
    }

    #[test]
    fn a_burning_arrow_lights_an_unprimed_cart_even_when_its_immediate_blast_is_disabled() {
        let mut e = super::super::Entities::new(7);
        e.tnt_explodes = false;
        let id = e.spawn_cart(CartKind::Tnt, DVec3::new(8.5, 140., 8.5));
        let hit = Cause::ARROW.by(Some(Owner::Player(super::super::PlayerId(7))));
        assert!(e.shoot_cart(id, 1., hit, arrow_hit(true, 20.)).is_none());
        let c = e.cart(id).unwrap();
        assert!(c.fuse.is_some_and(|f| f <= 38) && c.pending_blast.is_none());
        assert_eq!(c.ignition_source, None, "primeFuse was suppressed");
        // A second burning arrow hits a primed cart. The attempted
        // explosion discards it even though the rule suppresses the blast.
        assert!(e.shoot_cart(id, 1., hit, arrow_hit(true, 20.)).is_none());
        assert!(e.cart(id).is_none() && e.pending_sounds.is_empty() && e.items.is_empty());
    }

    #[test]
    fn fire_and_lava_prime_a_tnt_cart_before_a_simultaneous_fall_or_wall_hit() {
        let p = IVec3::new(8, 140, 8);
        for hazard in [Block::AIR, Block::FIRE, Block::LAVA] {
            let mut w = world();
            w.set_block(p - IVec3::Y, Block::STONE);
            w.set_block(p + IVec3::X, Block::STONE);
            w.set_block(p, hazard);
            for (fall, explodes) in [(true, false), (false, false), (true, true), (false, true)] {
                let mut e = super::super::Entities::new(7);
                e.tnt_explodes = explodes;
                let at = p.as_dvec3() + DVec3::new(0.5, if fall { 1.1 } else { 0.1 }, 0.5);
                let id = e.spawn_cart(CartKind::Tnt, at);
                let cart = e.cart_mut(id).unwrap();
                if fall {
                    cart.fall_distance = 3.;
                    cart.vel = DVec3::NEG_Y * 1.25;
                } else {
                    cart.vel = DVec3::X * 0.4;
                }
                e.tick_minecarts(&mut w, &[]);
                let primed = hazard != Block::AIR;
                let result = blasts(&mut e);
                assert_eq!(result.len(), usize::from(explodes), "{hazard:?}, fall={fall}");
                if let Some((_, spares)) = result.first() {
                    assert_eq!(*spares, primed);
                }
                assert_eq!(e.cart(id).is_none(), explodes || primed, "{hazard:?}, fall={fall}");
                assert!(e.items.is_empty());
            }
        }
    }

    #[test]
    fn broken_boats_and_carts_drop_their_items_only_with_entity_drops() {
        let mut w = world();
        let pos = DVec3::new(2.5, 141.0, 0.5);
        for drops in [true, false] {
            let mut e = super::super::Entities::new(3);
            e.entity_drops = drops;
            // A chest cart: the cart and what it held.
            let id = e.spawn_cart(CartKind::Chest, pos);
            e.cart_mut(id).unwrap().slots[0] = Some(Stack::new(Item::STICK, 3));
            e.drop_cart(0, Item::CHEST_MINECART, pos, true);
            assert_eq!(e.items.len(), if drops { 2 } else { 0 }, "cart item and contents, entity_drops = {drops}");
            // A boat broken by damage drops its own item (`VehicleEntity.destroy`).
            let id = e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, pos);
            e.cart_mut(id).unwrap().damage = 45.0;
            e.items.clear();
            e.tick_minecarts(&mut w, &[]);
            assert!(e.minecarts.is_empty(), "the boat is destroyed either way");
            assert_eq!(!e.items.is_empty(), drops, "boat drops, entity_drops = {drops}");
            if drops {
                assert_eq!(e.items.len(), 1);
                assert_eq!(e.items[0].stack.item, CartKind::Boat { wood: 0, chest: false }.item());
            }
        }
    }

    /// v1.9 Track 6: Java 26.4's `chestVehicleRemoved`: `/kill` spills a
    /// chest cart's contents only with `entity_drops` on.
    #[test]
    fn a_killed_chest_cart_spills_only_with_entity_drops() {
        let pos = DVec3::new(2.5, 141.0, 0.5);
        for drops in [true, false] {
            let mut e = super::super::Entities::new(3);
            e.entity_drops = drops;
            let id = e.spawn_cart(CartKind::Chest, pos);
            e.cart_mut(id).unwrap().slots[0] = Some(Stack::new(Item::STICK, 3));
            e.remove_targets(vec![super::super::targets::Key::Cart(0)]);
            assert!(e.minecarts.is_empty());
            assert_eq!(e.items.len(), usize::from(drops), "entity_drops = {drops}");
        }
    }

    #[test]
    fn derailed_cart_falls() {
        let w = world();
        let mut cart = Minecart::new(1, CartKind::Rideable, DVec3::new(2.5, 150.0, 2.5));
        let y = cart.pos.y;
        cart.step(&w, DVec3::ZERO, false);
        assert!(cart.pos.y < y);
    }
    #[test]
    fn curves_turn_motion_and_activators_eject_disable_and_prime() {
        let mut w = world();
        let p = IVec3::new(8, 140, 8);
        w.set_block(p - IVec3::Y, Block::STONE);
        w.set_block(p, Block::rail(RailShape::SouthEast));
        let mut c = Minecart::new(1, CartKind::Rideable, p.as_dvec3() + DVec3::new(0.5, 0.1, 0.9));
        c.vel.z = -0.2;
        c.step(&w, DVec3::ZERO, false);
        assert!(c.vel.x > 0.0 && c.vel.z < 0.0);
        // R15c: a powered rail keeps its power only with a signal
        // (`BaseRailBlock.onPlace` runs `updateState`).
        w.set_block(p - IVec3::Y, crate::world::redstone_blocks::REDSTONE_BLOCK);
        w.set_block(p, rails::special(RailKind::Activator, RailShape::NorthSouth, true));
        for kind in [CartKind::Rideable, CartKind::Hopper, CartKind::Tnt] {
            let mut c = Minecart::new(1, kind, p.as_dvec3() + DVec3::new(0.5, 0.1, 0.5));
            c.rider = (kind == CartKind::Rideable).then_some(super::super::PlayerId::HOST);
            c.step(&w, DVec3::ZERO, false);
            match kind {
                CartKind::Rideable => assert!(c.eject),
                CartKind::Hopper => assert!(c.disabled),
                CartKind::Tnt => assert_eq!(c.fuse, Some(79), "the rail's 80-tick fuse ticks after movement"),
                _ => unreachable!(),
            }
        }
    }
    #[test]
    fn placement_requires_rail_and_variant_saves_preserve_contents_and_rider() {
        let mut w = world();
        let mut e = super::super::Entities::new(3);
        let p = IVec3::new(8, 140, 8);
        assert!(e.place_cart(&w, CartKind::Chest, p).is_none());
        w.set_block(p - IVec3::Y, Block::STONE);
        w.set_block(p, Block::RAIL);
        for kind in [CartKind::Rideable, CartKind::Chest, CartKind::Hopper, CartKind::Tnt] {
            let id = e.place_cart(&w, kind, p).unwrap();
            let cart = e.cart_mut(id).unwrap();
            if cart.slot_count() > 0 {
                cart.slots[0] = Some(Stack::new(Item::DIAMOND, 31).with_name("Cargo").unwrap());
                assert!(cart.comparator_signal() > 0);
            }
            if kind == CartKind::Rideable {
                cart.rider = Some(super::super::PlayerId::HOST);
            }
            if kind == CartKind::Tnt {
                cart.fuse = Some(39);
            }
            if kind == CartKind::Hopper {
                cart.disabled = true;
            }
        }
        let text = e.minecarts_to_string();
        let mut loaded = super::super::Entities::new(3);
        loaded.load_minecarts(&text);
        assert_eq!(loaded.minecarts_to_string(), text);
        assert!(loaded.claim_rider(super::super::PlayerId::HOST).is_some());
        assert!(Minecart::deserialize("garbage").is_none());
    }
    #[test]
    fn walls_block_cart_interactions_and_explosions_prime_tnt() {
        let mut w = world();
        let eye = DVec3::new(4.5, 140.4, 6.5);
        w.set_block(IVec3::new(4, 140, 8), Block::STONE);
        let mut e = super::super::Entities::new(3);
        let id = e.spawn_cart(CartKind::Tnt, DVec3::new(4.5, 140.0, 10.5));
        let reach = interaction_reach(&w, eye, DVec3::Z, 6.0);
        assert!(e.cart_ray(eye, DVec3::Z, reach).is_none());
        e.explode(&w, eye + DVec3::Z * 4.0, 4.0);
        assert!(e.cart(id).unwrap().fuse.is_some());
    }
    #[test]
    fn detector_comparators_find_straddling_containers_and_use_the_first_cart() {
        let mut w = world();
        let p = IVec3::new(8, 140, 8);
        for q in [p, p + IVec3::X] {
            w.set_block(q - IVec3::Y, Block::STONE);
            w.set_block(q, rails::special(RailKind::Detector, RailShape::EastWest, false));
        }
        w.tick_redstone();
        let mut e = super::super::Entities::new(1);
        let pos = p.as_dvec3() + DVec3::new(0.99, 0.0625, 0.5);
        e.minecarts.push(Minecart::new(1, CartKind::Rideable, pos));
        let mut first = Minecart::new(2, CartKind::Chest, pos);
        first.slots[0] = Some(Stack::new(Item::DIAMOND, 1));
        e.minecarts.push(first);
        let mut full = Minecart::new(3, CartKind::Chest, pos);
        full.slots.fill(Some(Stack::new(Item::DIAMOND, 64)));
        e.minecarts.push(full);
        e.tick_minecarts(&mut w, &[]);
        w.redstone_contacts([], &e);
        w.tick_redstone();
        assert_eq!(w.container_signal(p), Some(1));
        assert_eq!(w.container_signal(p + IVec3::X), Some(1));
        // A cart above the detector's 0.8-high search box is not a contact.
        e.minecarts.truncate(1);
        e.minecarts[0].pos.y = p.y as f64 + 0.81;
        w.redstone_contacts([], &e);
        for _ in 0..21 {
            w.tick_redstone();
        }
        assert_eq!(w.container_signal(p), Some(0));
    }

    /// v1.6 Track 5: `DetectorRailBlock.getAnalogOutputSignal` reads a
    /// command block minecart's success count, ahead of any container cart.
    #[test]
    fn detector_comparators_read_command_block_minecarts() {
        let mut w = world();
        let p = IVec3::new(8, 140, 8);
        w.set_block(p - IVec3::Y, Block::STONE);
        w.set_block(p, rails::special(RailKind::Detector, RailShape::EastWest, false));
        w.tick_redstone();
        let mut e = super::super::Entities::new(1);
        let pos = p.as_dvec3() + DVec3::new(0.5, 0.0625, 0.5);
        let mut chest = Minecart::new(1, CartKind::Chest, pos);
        chest.slots[0] = Some(Stack::new(Item::DIAMOND, 64));
        e.minecarts.push(chest);
        let mut command = Minecart::new(2, CartKind::CommandBlock, pos);
        command.command_block.success_count = 3;
        e.minecarts.push(command);
        e.tick_minecarts(&mut w, &[]);
        w.redstone_contacts([], &e);
        w.tick_redstone();
        assert_eq!(w.container_signal(p), Some(3), "the command block cart's count, not the chest's");
        // A count past 15 is a full signal.
        e.minecarts[1].command_block.success_count = 40;
        e.tick_minecarts(&mut w, &[]);
        assert_eq!(w.container_signal(p), Some(15));
        e.minecarts.remove(0);
        e.minecarts[0].command_block.success_count = 0;
        e.tick_minecarts(&mut w, &[]);
        assert_eq!(w.container_signal(p), Some(0));
    }

    #[test]
    fn fire_lights_a_tnt_cart_with_javas_random_fuse() {
        let mut w = world();
        let p = IVec3::new(8, 140, 8);
        w.set_block(p - IVec3::Y, Block::STONE);
        w.set_block(p, Block::LAVA);
        let mut entities = crate::entity::Entities::new(5);
        let id = entities.spawn_cart(CartKind::Tnt, p.as_dvec3() + DVec3::new(0.5, 0.1, 0.5));
        let mut fuses = std::collections::BTreeSet::new();
        for _ in 0..30 {
            entities.cart_mut(id).unwrap().fuse = None;
            entities.tick_minecarts(&mut w, &[]);
            let fuse = entities.cart(id).and_then(|c| c.fuse).expect("lava lights the cart");
            assert!(fuse <= 38, "nextInt(20) + nextInt(20) is at most 38, got {fuse}");
            fuses.insert(fuse);
        }
        assert!(fuses.len() > 3, "fuses vary: {fuses:?}");
    }

    #[test]
    fn hopper_activation_latches_until_an_unpowered_activator_and_unloaded_fuses_pause() {
        let mut w = world();
        let p = IVec3::new(8, 140, 8);
        // R15c: powered by the block under it (`BaseRailBlock.onPlace`).
        w.set_block(p - IVec3::Y, crate::world::redstone_blocks::REDSTONE_BLOCK);
        let mut c = Minecart::new(1, CartKind::Hopper, p.as_dvec3() + DVec3::new(0.5, 0.1, 0.5));
        w.set_block(p, rails::special(RailKind::Activator, RailShape::NorthSouth, true));
        c.step(&w, DVec3::ZERO, false);
        assert!(c.disabled);
        w.set_block(p, Block::RAIL);
        c.step(&w, DVec3::ZERO, false);
        assert!(c.disabled);
        w.set_block(p - IVec3::Y, Block::STONE);
        w.set_block(p, rails::ACTIVATOR_RAIL);
        c.step(&w, DVec3::ZERO, false);
        assert!(!c.disabled);
        let mut t = Minecart::new(2, CartKind::Tnt, DVec3::new(400.0, 140.0, 400.0));
        t.fuse = Some(30);
        t.step(&w, DVec3::ZERO, false);
        assert_eq!(t.fuse, Some(30));
    }

    #[test]
    fn cushion_samples_world_light_instead_of_fixed_vehicle_light() {
        let mut w = world();
        for cx in -1..=1 {
            for cz in -1..=1 {
                for cy in -2..=9 {
                    if cx != 0 || cy != 4 || cz != 0 {
                        w.insert_chunk(IVec3::new(cx, cy, cz), Arc::new(ChunkData::Uniform(Block::AIR)), false);
                    }
                }
            }
        }
        let floor = IVec3::new(8, 140, 8);
        // Build an enclosed dark stone room around the cushion.
        for dx in -2i32..=2 {
            for dy in 0i32..=4 {
                for dz in -2i32..=2 {
                    let shell = dx.abs() == 2 || dz.abs() == 2 || dy == 0 || dy == 4;
                    w.set_block(floor + IVec3::new(dx, dy, dz), if shell { Block::STONE } else { Block::AIR });
                }
            }
        }
        w.settle_light_for_ticks();
        let mut entities = crate::entity::Entities::new(1);
        // v1.14 Track 13: a boat is as dark as its place from the start.
        let boat = CartKind::Boat { wood: 0, chest: false };
        let id = entities.place_cart(&w, boat, floor + IVec3::Y).expect("boat placed");
        assert!(entities.cart(id).unwrap().sky_light < 0.2);
        entities.minecarts.clear();
        let id = entities
            .place_cushion(0, (floor + IVec3::Y).as_dvec3() + DVec3::new(0.5, 0.0, 0.5), 0.0)
            .expect("cushion placed");
        entities.tick_minecarts(&mut w, &[]);
        let c = entities.cart(id).unwrap();
        assert!(c.sky_light < 0.2, "enclosed cushion should be dark, got sky_light={}", c.sky_light);
        assert!(c.block_light < 0.1, "unlit cushion should have no block light, got {}", c.block_light);
        // Place a torch beside it and confirm block_light rises.
        w.set_block(floor + IVec3::new(1, 1, 0), Block::TORCH);
        w.settle_light_for_ticks();
        entities.tick_minecarts(&mut w, &[]);
        let c = entities.cart(id).unwrap();
        assert!(c.block_light > 0.7, "torch beside cushion should light it, got block_light={}", c.block_light);
    }
}
