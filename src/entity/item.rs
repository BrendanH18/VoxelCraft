//! Dropped items: stacks lying in the world, like Minecraft's item
//! entities. They fall, slide to a stop, float up in water, burn in lava/fire,
//! merge with matching stacks nearby, and despawn after five minutes in
//! loaded chunks. The game picks them up when the player walks over them.

use glam::{DVec3, IVec3};

use super::{MobWorld, PlayerId, Rng, holder::Uuid, trident::Owner};
use crate::inventory::{Stack, stack_from_str, stack_to_string};
use crate::physics::{self, Shape};

/// Seconds a dropped item lasts (Minecraft's 6000 ticks).
pub const LIFETIME: f32 = 300.0;
/// Seconds before a block or loot drop can be picked up.
pub const PICKUP_DELAY: f32 = 0.5;
/// Seconds before an item the player threw can be picked back up.
pub const THROWN_PICKUP_DELAY: f32 = 2.0;
/// Blocks per second squared (Minecraft's 0.04 per tick²).
const GRAVITY: f64 = 16.0;
pub(crate) const SHAPE: Shape = Shape::new(0.125, 0.25);
/// Matching stacks closer than this merge.
const MERGE_DIST: f64 = 0.75;

/// A numeric ID suffices for older saves and advancement rewards. An
/// explicit NBT Owner needs the profile of the player touching the item.
#[derive(Clone, Copy)]
pub struct Picker {
    pub(super) id: PlayerId,
    profile: Uuid,
}

impl From<PlayerId> for Picker {
    fn from(id: PlayerId) -> Self {
        Self { id, profile: Uuid::default() }
    }
}

impl From<&crate::session::PlayerSession> for Picker {
    fn from(session: &crate::session::PlayerSession) -> Self {
        Self { id: session.id, profile: session.profile_uuid }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemEntity {
    /// v1.4 Track 5: command tags (`Entity.tags`), saved beside the record.
    pub tags: super::tags::Tags,
    pub map_data: super::flags::MapData,
    /// v1.6 Track 5: the score holder name (`getStringUUID`), given when a
    /// command first needs it ([`super::holder`]).
    pub uuid: super::holder::Uuid,
    pub stack: Stack,
    /// Bottom centre.
    pub pos: DVec3,
    /// Position at the start of the last simulation step, for rendering.
    pub previous_pos: DVec3,
    pub vel: DVec3,
    /// Seconds since dropped (only counts in loaded chunks).
    pub age: f32,
    /// Seconds until it can be picked up.
    pub pickup_delay: f32,
    /// Random phase for the spin and bob.
    pub phase: f32,
    /// Java's `ItemEntity.health`: explosions take it, and at 0 the item is gone.
    pub health: i32,
    /// v1.0 final F7: Java's `fallDistance` (`Entity.checkFallDamage`),
    /// which powder snow reads; not saved.
    pub fall_distance: f64,
    /// v1.0 final Track F2: ticks until it can use a portal again
    /// (`Entity.portalCooldown`; saved since R9).
    pub portal_cooldown: u16,
    /// R9: Java's `yRot`, random from the constructor
    /// (`setYRot(random.nextFloat() * 360)`), which a trip through an End
    /// portal or a turned Nether portal turns the motion by. VoxelCraft
    /// radians.
    pub yaw: f32,
    /// v1.4: Java's `thrower`: the player who dropped it, or the allay that
    /// gave it.
    pub thrower: Option<super::trident::Owner>,
    pub(super) origin_uuid: Uuid,
    /// v1.8 Track 1: Java's `ItemEntity.target` (saved as `Owner`): the
    /// only player who may pick it up, as an advancement reward that didn't
    /// fit its player's inventory is (`AdvancementRewards.grant`). Items
    /// only merge with items of the same owner. Saved as a keyed `,own=`
    /// field.
    pub owner: Option<super::PlayerId>,
    /// A UUID set through item NBT still restricts pickup when it doesn't
    /// identify a known player. It is independent of the thrower.
    pub(crate) pickup_uuid: Uuid,
}

/// R9: a random yaw for a new item or orb (Java draws it from the entity's
/// own random, so any uniform draw is Java's; this one comes from the spin
/// phase's bits rather than the shared random, whose sequence stays as it
/// was).
pub(super) fn random_yaw(phase: f32) -> f32 {
    let mut s = u64::from(phase.to_bits()) ^ 0x5E_ED0F_1ADE;
    let r = crate::world::noise::splitmix64(&mut s);
    (r >> 40) as f32 / (1u64 << 24) as f32 * std::f32::consts::TAU
}

/// The key of [`ItemEntity::owner`]'s field in a saved record.
const OWNER_KEY: &str = "own=";

/// Health of a fresh dropped item (`ItemEntity.health`).
pub const HEALTH: i32 = 5;

/// `ItemEntity.INFINITE_LIFETIME`, in the seconds used by the simulation.
const FOREVER: f32 = i16::MIN as f32 / 20.;

impl ItemEntity {
    /// Create a fresh dropped stack with pickup delay in seconds and coincident interpolation positions.
    pub fn new(stack: Stack, pos: DVec3, vel: DVec3, pickup_delay: f32, rng: &mut Rng) -> Self {
        Self {
            tags: Default::default(),
            map_data: Default::default(),
            uuid: Default::default(),
            portal_cooldown: 0,
            stack,
            pos,
            previous_pos: pos,
            vel,
            age: 0.0,
            pickup_delay,
            phase: rng.range(0.0, std::f32::consts::TAU),
            health: HEALTH,
            fall_distance: 0.0,
            yaw: 0.0,
            thrower: None,
            origin_uuid: Uuid::default(),
            owner: None,
            pickup_uuid: Uuid::default(),
        }
        .with_random_yaw()
    }

    fn with_random_yaw(mut self) -> Self {
        self.yaw = random_yaw(self.phase);
        self
    }

    /// v1.0 final F7: `CollisionContext.of(item)`: scaffolding holds an
    /// item up only from above, powder snow only once it has fallen more
    /// than 2.5 blocks.
    pub fn collision_context(&self) -> physics::CollisionContext {
        physics::CollisionContext::entity(self.pos.y, self.fall_distance, false)
    }

    /// The item's box, for explosions' line of sight.
    pub fn aabb(&self) -> (DVec3, DVec3) {
        SHAPE.aabb(self.pos)
    }

    /// Eye height of Java's 0.25 x 0.25 item (`EntityDimensions`: 0.85 of it).
    pub const EYE: f64 = 0.25 * 0.85;

    /// `ItemEntity.hurtServer`: health drops by `amount` (Java keeps whole
    /// points, truncated); returns false once it is gone. The caller asks
    /// first whether the stack is hurt by it at all (`ItemStack::hurt_by`).
    pub fn hurt(&mut self, amount: f32) -> bool {
        if self.map_data.has(super::flags::Flag::Invulnerable) {
            return true;
        }
        self.hurt_after_check(amount)
    }

    /// The command path already checked the damage source, including
    /// bypass damage and attacks by Creative players.
    pub(super) fn hurt_after_check(&mut self, amount: f32) -> bool {
        self.health = (self.health as f32 - amount) as i32;
        self.health > 0
    }

    /// Steps physics; returns `false` when the item is gone (burnt, pricked
    /// to bits by a cactus, expired or under the world).
    pub fn update<W: MobWorld + ?Sized>(&mut self, dt: f64, world: &W) -> bool {
        self.update_among(dt, world, &[])
    }

    /// [`ItemEntity::update`] among entities: v1.2 Track 4 (PLY-02c), its
    /// move stops at `solids`, the boxes of the entities it collides with
    /// (`Entities::collidable_boxes`: boats, living shulkers, still happy
    /// ghasts), as `Entity.collide`'s entity colliders.
    pub fn update_among<W: MobWorld + ?Sized>(&mut self, dt: f64, world: &W, solids: &[physics::EntityBox]) -> bool {
        let dtf = dt as f32;
        if self.age != FOREVER {
            self.age += dtf;
        }
        self.pickup_delay = (self.pickup_delay - dtf).max(0.0);
        // v1.14 Track 3: `Entity.checkBelowWorld` discards it.
        if self.age >= LIFETIME
            || physics::below_world(world, self.pos)
            || (!self.map_data.has(super::flags::Flag::Invulnerable)
                && self.stack.hurt_by(crate::simulation::damage::DamageType::InFire)
                && physics::touches_block(world, self.pos, SHAPE, |b| b.is_lava() || b.is_fire()))
        {
            return false;
        }
        if physics::is_fluid_at(world, self.pos + DVec3::Y * 0.1) {
            // Bob up to the surface and drift slowly, unless a bubble column
            // (`BubbleColumnBlock.entityInside`) carries the item instead.
            let (min, max) = SHAPE.aabb(self.pos);
            match crate::world::bubble::apply(|p| world.block(p), min, max, self.vel.y / 20.0) {
                Some(dy) => self.vel.y += (dy * 20.0 - self.vel.y) * (dt * 20.0).min(1.0),
                None => self.vel.y = (self.vel.y + 10.0 * dt).min(1.2),
            }
            let drag = (1.0 - 3.0 * dt).max(0.0);
            self.vel.x *= drag;
            self.vel.z *= drag;
        } else {
            if !self.map_data.has(super::flags::Flag::NoGravity) {
                self.vel.y -= GRAVITY * dt;
            }
            // Air drag: Minecraft's 0.98 per tick.
            self.vel *= 0.98f64.powf(dt * 20.0);
        }
        // Items that end up inside a block (a block placed on them, sand
        // landing) are pushed up out of it, like Minecraft.
        // v1.0 final F7: `noCollision(this, box)` takes the item's own
        // context, so scaffolding it is inside doesn't push it out.
        let context = Some(self.collision_context());
        if physics::overlaps_solid_context(world, self.pos, SHAPE, context) {
            self.pos.y = self.pos.y.floor() + 1.0;
            self.vel = DVec3::ZERO;
            self.fall_distance = 0.0;
            return true;
        }
        let mut delta = self.vel * dt;
        // v1.0 round 2 R1: cobwebs and powder snow (`makeStuckInBlock`).
        let (min, max) = SHAPE.aabb(self.pos);
        if let Some(stuck) = physics::stuck_multiplier(world, min, max, None) {
            delta *= stuck;
            self.vel = DVec3::ZERO;
        }
        let falling = self.vel.y;
        let start_y = self.pos.y;
        let hit = physics::move_box_with(world, &mut self.pos, &mut self.vel, delta, SHAPE, context, solids);
        self.fall_distance = fallen(self.fall_distance, hit.on_ground, start_y, self.pos.y);
        // v1.1 Track 2 (PLY-02c): honey's side slows its fall
        // (`HoneyBlock.entityInside`, every entity).
        if let Some(slide) = physics::honey_slide(world, self.pos, SHAPE, hit.on_ground, self.vel / 20.0) {
            self.vel = slide * 20.0;
            self.fall_distance = 0.0;
        }
        if hit.on_ground {
            let below = world.block(below_pos(self.pos));
            // `Entity.restituteMovementAfterCollisions`: slime blocks and beds
            // throw a falling item back up at 0.8 of their restitution, once
            // it falls faster than one tick of gravity (0.04 a tick).
            let restitution = crate::player::bounciness(below) * 0.8_f32 as f64;
            if restitution > 0.0 && -falling > GRAVITY / 20.0 {
                self.vel.y = -falling * restitution;
            }
            // `SlimeBlock.stepOn`: a nearly level item is slowed to
            // `0.4 + |dy| * 0.2` a tick.
            let dy = self.vel.y.abs() / 20.0;
            if below == Some(crate::world::stone_blocks::SLIME_BLOCK) && dy < 0.1 {
                let k = (0.4 + dy * 0.2).powf(dt * 20.0);
                self.vel.x *= k;
                self.vel.z *= k;
            }
            // `ItemEntity.tick`: the block's friction times 0.98 a tick.
            let f = (crate::player::friction(below) as f64 * 0.98).powf(dt * 20.0);
            self.vel.x *= f;
            self.vel.z *= f;
        }
        // v1.14 Track 3: a cactus takes 1 of its 5 health every tick.
        let (min, max) = SHAPE.aabb(self.pos);
        !crate::world::hazards::touching(world, min, max).cactus
            || !self.stack.hurt_by(crate::simulation::damage::DamageType::Cactus)
            || self.hurt(1.0)
    }

    /// Whether the player's box (feet at `player`, 0.6 x 1.8) grown by
    /// Minecraft's pickup margin touches this item.
    pub fn touches_player(&self, player: DVec3) -> bool {
        let (min, max) = SHAPE.aabb(self.pos);
        let (pmin, pmax) = Shape::new(0.3 + 1.0, 1.8 + 0.5).aabb(player - DVec3::Y * 0.5);
        min.cmplt(pmax).all() && max.cmpgt(pmin).all()
    }

    pub(super) fn allows_pickup(&self, player: Option<Picker>) -> bool {
        // ItemEntity.playerTouch compares the UUID itself, even before the
        // first entity tick after a join, chunk load or dimension change.
        if self.pickup_uuid.is_some() {
            return player.is_some_and(|p| p.profile == self.pickup_uuid);
        }
        self.owner.is_none_or(|id| player.is_some_and(|p| p.id == id))
    }

    /// `x,y,z,age,stack` for the level file, then `,health` once hurt
    /// (older builds read the first five fields). R9: then `,health,yaw`
    /// (Java's `Rotation`, degrees), then `,pc=<ticks>` while its portal
    /// cooldown runs. v1.8 Track 1: `,own=<player>` before that for an
    /// item only one player may pick up ([`ItemEntity::owner`]). The optional
    /// pickup delay in ticks and the thrower precede the owner and cooldown.
    pub fn serialize(&self) -> String {
        let tail = format!(",{},{:.2}", self.health, crate::knockback::java_yaw_degrees(self.yaw));
        let delay = if self.pickup_delay > 0. {
            format!(",delay={}", (self.pickup_delay * 20.).round() as i16)
        } else {
            String::new()
        };
        let by = match self.thrower {
            Some(Owner::Player(id)) => format!(",by=p{}", id.0),
            Some(Owner::Mob(id)) => format!(",by=m{id}"),
            None => String::new(),
        };
        let owner = self.owner.map_or(String::new(), |o| format!(",{OWNER_KEY}{}", o.0));
        let mut references = String::new();
        for (key, id) in [("origin_uuid", self.origin_uuid), ("pickup_uuid", self.pickup_uuid)] {
            if id.is_some() {
                use std::fmt::Write;
                let _ = write!(references, ",{key}={id}");
            }
        }
        let cooldown = super::portal_travel::cooldown_field(self.portal_cooldown);
        let flags = self.map_data.field();
        format!("{}{tail}{references}{delay}{by}{owner}{cooldown}{flags}", self.appearance())
    }

    // The original five fields describe the rotating stack. Keep server
    // IDs, ownership, health and pickup rules in level records alone.
    fn appearance(&self) -> String {
        let p = self.pos;
        format!(
            "{:.3},{:.3},{:.3},{:.*},{}",
            p.x,
            p.y,
            p.z,
            super::saved_motion::age_precision(self.age),
            self.age,
            stack_to_string(Some(self.stack))
        )
    }

    pub fn serialize_for_lan(&self) -> String {
        let data = self.map_data.visual();
        data.for_guest(self.uuid, self.appearance() + &data.field())
    }

    pub fn deserialize(text: &str, rng: &mut Rng) -> Option<Self> {
        let mut fields: Vec<&str> = text.split(',').collect();
        let uuid = super::flags::MapData::take_outline(&mut fields);
        let data = super::flags::MapData::take_field(&mut fields);
        let cooldown = super::portal_travel::take_cooldown_field(&mut fields).unwrap_or(0);
        let owner = match fields.last().and_then(|f| f.strip_prefix(OWNER_KEY)) {
            Some(id) => {
                let id = id.parse().ok()?;
                fields.pop();
                Some(super::PlayerId(id))
            }
            None => None,
        };
        let thrower = if let Some(by) = fields.last().and_then(|f| f.strip_prefix("by=")) {
            let owner = match by.as_bytes().first()? {
                b'p' => Owner::Player(super::PlayerId(by[1..].parse().ok()?)),
                b'm' => Owner::Mob(by[1..].parse().ok()?),
                _ => return None,
            };
            fields.pop();
            Some(owner)
        } else {
            None
        };
        let delay = if let Some(ticks) = fields.last().and_then(|f| f.strip_prefix("delay=")) {
            let ticks: i16 = ticks.parse().ok()?;
            fields.pop();
            if ticks == i16::MAX { f32::INFINITY } else { f32::from(ticks) / 20. }
        } else {
            0.
        };
        let mut reference = |key: &str| {
            let id = Uuid::parse(fields.last()?.strip_prefix(key)?);
            fields.pop();
            id
        };
        let pickup_uuid = reference("pickup_uuid=").unwrap_or_default();
        let origin_uuid = reference("origin_uuid=").unwrap_or_default();
        let mut f = fields.into_iter();
        let mut num = || f.next()?.parse::<f64>().ok();
        let pos = DVec3::new(num()?, num()?, num()?);
        let age = num()? as f32;
        let stack = stack_from_str(f.next()?)??;
        let mut item = Self::new(stack, pos, DVec3::ZERO, delay, rng);
        item.map_data = data;
        item.uuid = uuid;
        item.age = age;
        item.portal_cooldown = cooldown;
        item.owner = owner;
        item.thrower = thrower;
        item.pickup_uuid = pickup_uuid;
        item.origin_uuid = origin_uuid;
        if let Some(health) = f.next() {
            item.health = i32::from(health.parse::<i16>().ok()?);
        }
        // Older records have no yaw: the fresh random one stands.
        if let Some(yaw) = f.next() {
            let degrees: f32 = yaw.parse().ok().filter(|y: &f32| y.is_finite())?;
            item.yaw = super::portal_travel::yaw_of_java(degrees);
        }
        Some(item)
    }
}

/// `Entity.getBlockPosBelowThatAffectsMyMovement`: the block half a block
/// under the feet, whose friction and bounce act on the entity.
pub(super) fn below_pos(feet: DVec3) -> IVec3 {
    (feet - DVec3::Y * 0.500001).floor().as_ivec3()
}

/// Merges matching stacks lying close together (the older item absorbs the
/// younger), as long as the result fits in one stack.
pub fn merge(items: &mut Vec<ItemEntity>) {
    merge_active(items, |_| true);
}

pub(super) fn merge_active(items: &mut Vec<ItemEntity>, active: impl Fn(DVec3) -> bool) {
    let mut i = 0;
    while i < items.len() {
        if !active(items[i].pos) {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < items.len() {
            let (a, b) = (&items[i], &items[j]);
            if !active(b.pos) {
                j += 1;
                continue;
            }
            // `ItemEntity.tryToMerge`: only with the same `target`.
            let fits = a.pickup_uuid == b.pickup_uuid
                && (a.pickup_uuid.is_some() || a.owner == b.owner)
                && a.age != FOREVER
                && b.age != FOREVER
                && a.pickup_delay.is_finite()
                && b.pickup_delay.is_finite()
                && a.stack.stacks_with(&b.stack)
                && a.stack.count as u16 + b.stack.count as u16 <= a.stack.max() as u16;
            if fits && a.pos.distance_squared(b.pos) < MERGE_DIST * MERGE_DIST {
                let b = items.swap_remove(j);
                let a = &mut items[i];
                a.stack.count += b.stack.count;
                a.age = a.age.min(b.age);
                a.pickup_delay = a.pickup_delay.max(b.pickup_delay);
                continue;
            }
            j += 1;
        }
        i += 1;
    }
}

/// The random pop a block drop gets when it appears at the centre of `cell`.
pub fn block_drop(stack: Stack, cell: IVec3, rng: &mut Rng) -> ItemEntity {
    let pos = cell.as_dvec3() + DVec3::new(rng.range(0.25, 0.75) as f64, 0.25, rng.range(0.25, 0.75) as f64);
    let vel = DVec3::new(rng.range(-2.0, 2.0) as f64, 4.0, rng.range(-2.0, 2.0) as f64);
    ItemEntity::new(stack, pos, vel, PICKUP_DELAY, rng)
}

/// `Entity.checkFallDamage`'s fall distance after a move from `start_y` to
/// `end_y`: falling adds up, landing resets it. On powder snow this gives
/// Java's one tick of rest: a fall of more than 2.5 blocks lands on the
/// 0.9 shape, which resets it, and the entity sinks in on the next tick.
pub(crate) fn fallen(fall_distance: f64, on_ground: bool, start_y: f64, end_y: f64) -> f64 {
    if on_ground {
        0.0
    } else if end_y < start_y {
        fall_distance + (start_y - end_y)
    } else {
        fall_distance
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::Item;
    use crate::physics::test_util::Grid;
    use crate::world::block::Block;

    fn settle(item: &mut ItemEntity, world: &Grid, secs: f64) -> bool {
        (0..(secs * 60.0) as usize).all(|_| item.update(1.0 / 60.0, world))
    }

    /// v1.1 Track 2 (PLY-02c): a dropped item falling down a honey block's
    /// side slides (`HoneyBlock.entityInside` handles every entity): it
    /// falls at honey's slide speed, not freely, and its fall resets.
    #[test]
    fn items_slide_down_honey() {
        let mut world = Grid::flat(0);
        for y in 0..12 {
            world.set(IVec3::new(0, y, 0), Block::HONEY_BLOCK);
        }
        let drop = |x: f64| {
            let mut item = ItemEntity::new(
                Stack::new(Block::DIRT, 1),
                DVec3::new(x, 11.0, 0.5),
                DVec3::ZERO,
                0.0,
                &mut Rng::new(1),
            );
            for _ in 0..20 {
                item.update(0.05, &world);
            }
            item
        };
        let slid = drop(1.08);
        let free = drop(2.5);
        assert!(slid.pos.y > free.pos.y + 3.0, "{} vs {}", slid.pos.y, free.pos.y);
        assert!((slid.vel.y / 20.0 - (-0.13 * f64::from(0.98_f32))).abs() < 0.03, "{}", slid.vel.y / 20.0);
        assert_eq!(slid.fall_distance, 0.0);
    }

    #[test]
    fn items_bounce_on_slime_at_four_fifths_and_slide_on_ice() {
        // `Entity.getBlockBounciness`: 0.8 of the block's restitution for non-living entities.
        let bounce = |block: Block| {
            let mut world = Grid::flat(10);
            world.set(IVec3::new(0, 9, 0), block);
            let mut item = ItemEntity::new(
                Stack::new(Block::DIRT, 1),
                DVec3::new(0.5, 15.0, 0.5),
                DVec3::ZERO,
                0.0,
                &mut Rng::new(1),
            );
            let (mut landed, mut peak) = (false, f64::MIN);
            for _ in 0..180 {
                item.update(1.0 / 60.0, &world);
                landed |= item.vel.y > 0.0;
                if landed {
                    peak = peak.max(item.pos.y);
                }
            }
            if landed { peak - 10.0 } else { 0.0 }
        };
        // Java's ticks (gravity 0.04, drag 0.98, restitution 0.8) bounce a
        // 5-block fall back up about 2.1 blocks.
        let slime = bounce(crate::world::stone_blocks::SLIME_BLOCK);
        assert!((1.9..2.4).contains(&slime), "{slime}");
        assert_eq!(bounce(Block::STONE), 0.0);
        // Ice keeps a sliding item going much further than stone.
        let slide = |block: Block| {
            let mut world = Grid::flat(10);
            for x in -1..40 {
                world.set(IVec3::new(x, 9, 0), block);
            }
            let mut item = ItemEntity::new(
                Stack::new(Block::DIRT, 1),
                DVec3::new(0.5, 10.0, 0.5),
                DVec3::X * 4.0,
                0.0,
                &mut Rng::new(1),
            );
            settle(&mut item, &world, 3.0);
            item.pos.x
        };
        assert!(slide(Block::ICE) > 2.0 * slide(Block::STONE));
    }

    #[test]
    fn drops_fall_slide_to_a_stop_and_expire() {
        let world = Grid::flat(10);
        let mut rng = Rng::new(1);
        let mut item = block_drop(Stack::new(Block::DIRT, 1), IVec3::new(0, 10, 0), &mut rng);
        assert!(settle(&mut item, &world, 3.0));
        assert!((item.pos.y - 10.0).abs() < 1e-3, "rests on the floor: {:?}", item.pos);
        assert!(item.vel.length() < 0.01, "stopped: {:?}", item.vel);
        let hop = (item.pos - DVec3::new(0.5, 10.0, 0.5)).length();
        assert!(hop < 1.6, "only a small hop: {:?}", item.pos);
        assert_eq!(item.pickup_delay, 0.0);
        item.age = LIFETIME - 0.5;
        assert!(!settle(&mut item, &world, 1.0), "despawns after five minutes");
    }

    #[test]
    fn netherite_items_survive_fire_and_lava_but_still_expire() {
        let mut world = Grid::flat(0);
        let mut rng = Rng::new(31);
        for hazard in [Block::LAVA, Block::FIRE] {
            world.set(IVec3::ZERO, hazard);
            for material in [
                Block::ANCIENT_DEBRIS.into(),
                Item::NETHERITE_SCRAP,
                Item::NETHERITE_INGOT,
                Block::NETHERITE_BLOCK.into(),
                Item::tool(crate::item::ToolKind::Sword, crate::item::Tier::Netherite),
                Item::armor(crate::item::ArmorPiece::Helmet, crate::item::ArmorMaterial::Netherite),
                Item::NETHERITE_UPGRADE,
                Item::GOLD_INGOT,
            ] {
                let mut item = ItemEntity::new(Stack::new(material, 1), DVec3::splat(0.5), DVec3::ZERO, 0.0, &mut rng);
                let resistant = !matches!(material, Item::GOLD_INGOT | Item::NETHERITE_UPGRADE);
                assert_eq!(item.update(0.05, &world), resistant);
                if resistant {
                    item.age = LIFETIME;
                    assert!(!item.update(0.05, &world), "fire resistance does not prevent despawning");
                }
            }
        }
    }

    /// v1.14 Track 6: `ItemEntity.fireImmune` and `hurtServer` ask the stack
    /// (`ItemStack.canBeHurtBy`), so its own `damage_resistant` counts.
    #[test]
    fn a_stacks_own_damage_resistant_saves_it_from_fire() {
        let mut world = Grid::flat(0);
        world.set(IVec3::ZERO, Block::LAVA);
        let mut rng = Rng::new(31);
        for (text, survives) in [
            ("stick[damage_resistant={types:\"#minecraft:is_fire\"}]", true),
            ("stick[damage_resistant={types:\"#minecraft:is_explosion\"}]", false),
            ("netherite_ingot[!damage_resistant]", false),
            ("stick", false),
        ] {
            let stack = crate::agent::item_argument::parse(text).unwrap();
            let mut item = ItemEntity::new(stack, DVec3::splat(0.5), DVec3::ZERO, 0.0, &mut rng);
            assert_eq!(item.update(0.05, &world), survives, "{text}");
        }
    }

    #[test]
    fn netherite_items_float_to_the_lava_surface() {
        let mut world = Grid::flat(0);
        for x in -2..=2 {
            for z in -2..=2 {
                for y in 0..5 {
                    world.set(IVec3::new(x, y, z), Block::LAVA);
                }
            }
        }
        let mut rng = Rng::new(4);
        for material in [
            Block::ANCIENT_DEBRIS.into(),
            Item::NETHERITE_SCRAP,
            Item::NETHERITE_INGOT,
            Block::NETHERITE_BLOCK.into(),
            Item::tool(crate::item::ToolKind::Pickaxe, crate::item::Tier::Netherite),
            Item::armor(crate::item::ArmorPiece::Boots, crate::item::ArmorMaterial::Netherite),
        ] {
            let mut item =
                ItemEntity::new(Stack::new(material, 1), DVec3::new(0.5, 1.0, 0.5), DVec3::ZERO, 0.0, &mut rng);
            assert!(settle(&mut item, &world, 5.0));
            assert!(item.pos.y > 4.0 && item.pos.y < 5.5, "floats near the lava surface: {:?}", item.pos);
        }
    }

    #[test]
    fn items_float_burn_and_get_pushed_out_of_blocks() {
        let mut world = Grid::flat(0);
        for x in -2..=2 {
            for z in -2..=2 {
                for y in 0..5 {
                    world.set(IVec3::new(x, y, z), Block::WATER);
                }
                world.set(IVec3::new(x, 0, z + 10), Block::LAVA);
            }
        }
        let mut rng = Rng::new(2);
        let mut item =
            ItemEntity::new(Stack::new(Item::STICK, 1), DVec3::new(0.5, 1.0, 0.5), DVec3::ZERO, 0.0, &mut rng);
        settle(&mut item, &world, 3.0);
        assert!(item.pos.y > 4.0 && item.pos.y < 5.5, "floats near the surface: {:?}", item.pos);

        let mut item =
            ItemEntity::new(Stack::new(Item::STICK, 1), DVec3::new(0.5, 3.0, 10.5), DVec3::ZERO, 0.0, &mut rng);
        assert!(!settle(&mut item, &world, 2.0), "burns in lava");
        world.set(IVec3::new(0, 10, 0), crate::world::block::Block::FIRE);
        let mut item =
            ItemEntity::new(Stack::new(Item::COAL, 1), DVec3::new(0.5, 10.1, 0.5), DVec3::ZERO, 0.0, &mut rng);
        assert!(!item.update(0.05, &world), "burns in fire");

        let mut world = Grid::flat(10);
        world.set(IVec3::new(0, 10, 0), Block::STONE);
        let mut item =
            ItemEntity::new(Stack::new(Item::STICK, 1), DVec3::new(0.5, 10.2, 0.5), DVec3::ZERO, 0.0, &mut rng);
        settle(&mut item, &world, 1.0);
        assert!((item.pos.y - 11.0).abs() < 1e-3, "pushed on top: {:?}", item.pos);
    }

    #[test]
    fn matching_stacks_merge_up_to_a_full_stack() {
        let mut rng = Rng::new(3);
        let at = |stack, x: f64, rng: &mut Rng| ItemEntity::new(stack, DVec3::new(x, 10.0, 0.0), DVec3::ZERO, 0.0, rng);
        let mut items = vec![
            at(Stack::new(Block::DIRT, 40), 0.0, &mut rng),
            at(Stack::new(Block::DIRT, 20), 0.3, &mut rng),
            at(Stack::new(Block::DIRT, 10), 0.5, &mut rng),
            at(Stack::new(Block::STONE, 1), 0.2, &mut rng),
            at(Stack::new(Block::DIRT, 1), 5.0, &mut rng),
        ];
        merge(&mut items);
        let mut counts: Vec<(Item, u8)> = items.iter().map(|i| (i.stack.item, i.stack.count)).collect();
        counts.sort_by_key(|&(i, n)| (i.0, n));
        let dirt = Item::from_block(Block::DIRT);
        // 40 + 20 = 60; the 10 doesn't fit on top, the far one stays apart.
        assert_eq!(counts, [(Item::from_block(Block::STONE), 1), (dirt, 1), (dirt, 10), (dirt, 60)]);
    }

    #[test]
    fn pickup_range_and_saving() {
        let mut rng = Rng::new(4);
        let item = ItemEntity::new(Stack::new(Item::COAL, 3), DVec3::new(1.2, 10.0, 0.0), DVec3::ZERO, 0.0, &mut rng);
        assert!(item.touches_player(DVec3::new(0.0, 10.0, 0.0)));
        assert!(item.touches_player(DVec3::new(0.0, 10.5, 0.0)), "half a block above");
        assert!(!item.touches_player(DVec3::new(0.0, 11.0, 0.0)), "a full block above");
        assert!(!item.touches_player(DVec3::new(-1.5, 10.0, 0.0)));
        assert!(!item.touches_player(DVec3::new(0.0, 13.0, 0.0)));

        let text = item.serialize();
        let back = ItemEntity::deserialize(&text, &mut rng).unwrap();
        assert_eq!((back.stack, back.age), (item.stack, item.age));
        assert!(back.pos.distance(item.pos) < 1e-3);
        assert!(ItemEntity::deserialize("1,2,3", &mut rng).is_none());
    }

    #[test]
    fn bubble_columns_lift_and_sink_items() {
        use crate::world::bubble::{DOWN, UP};
        let mut rng = Rng::new(3);
        for (column, rises) in [(UP, true), (DOWN, false)] {
            let mut world = Grid::flat(0);
            for y in 0..30 {
                world.set(IVec3::new(0, y, 0), column);
                for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, -1), (1, -1), (-1, 1)] {
                    world.set(IVec3::new(dx, y, dz), Block::WATER);
                }
            }
            let mut item =
                ItemEntity::new(Stack::new(Item::STICK, 1), DVec3::new(0.5, 10.5, 0.5), DVec3::ZERO, 0.0, &mut rng);
            settle(&mut item, &world, 1.0);
            // Plain water only bobs near the surface (y ~ 30); the up column
            // gets there much sooner and the down column drives the item to the floor.
            assert_eq!(item.pos.y > 14.0, rises, "{column:?}: {:?}", item.pos);
        }
    }
}
