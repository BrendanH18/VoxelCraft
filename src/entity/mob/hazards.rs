//! v1.0 Track 5: what the environment does to an ordinary mob's body, as
//! Java 26.3's `LivingEntity` and `Mob` do it.
//!
//! - Fall damage (`Entity.checkFallDamage`, `LivingEntity.causeFallDamage`
//!   and `calculateFallDamage`): the distance fallen out of water, reset in
//!   water, on climbable blocks, under Slow Falling and in a cobweb, is
//!   `floor((distance + 1e-6 - safe_fall_distance) * modifier)` on landing,
//!   where the safe distance is 3 (5 for foxes) plus the Jump Boost level
//!   and the landing block's `fallOn` sets the modifier (hay and honey 0.2,
//!   slime none, powder snow no call at all). Goats take 10 less, frogs 5.
//!   Mobs in `#fall_damage_immune` take none. It lands as `minecraft:fall`
//!   damage, which bypasses armor points but not Protection or Feather
//!   Falling (`getDamageAfterMagicAbsorb`).
//! - v1.0 gap Track 1: an upward pointed dripstone tip adds 2.5 blocks and
//!   doubles it as `minecraft:stalagmite` damage
//!   (`PointedDripstoneBlock.fallOn`); a creeper's landing adds to its fuse
//!   (`Creeper.causeFallDamage`); the fall distance is saved
//!   (`fall_distance`).
//! - Fire and lava hurt as `in_fire`, `lava` and `on_fire`, so worn armor
//!   reduces the first two and Protection and Fire Protection all three.
//! - Cobwebs (`WebBlock.entityInside`, `Entity.makeStuckInBlock`): a mob
//!   inside one moves (0.25, 0.05, 0.25) of its motion, or (0.5, 0.25, 0.5)
//!   under Weaving, its motion stops and its fall is forgotten. Spiders
//!   (`Spider.makeStuckInBlock`) and the Wither aren't held. v1.14 Track 3:
//!   a sweet berry bush does the same with (0.8, 0.75, 0.8), but not to
//!   foxes and bees.
//! - v1.14 Track 3: the void, a suffocating block round the eyes, and the
//!   blocks that hurt by touch (`world::hazards`; [`Mob::touch_hazards`]).
//! - Sun protection (`Mob.burnUndead`): an undead mob with anything on its
//!   head doesn't catch fire in daylight; on each sun-burn tick a damageable
//!   helmet takes 0 or 1 points instead, through Unbreaking, and breaks at
//!   full damage.
//!
//! Java's `Mob` doesn't override `hurtArmor`, so worn humanoid armor never
//! wears from damage (only players', horse armor and wolf armor do).

use glam::DVec3;

use super::{Mob, MobKind};
use crate::physics::{self, BlockSource};
use crate::simulation::damage::Cause;
use crate::world::block::Block;

/// `#minecraft:fall_damage_immune`.
pub fn fall_damage_immune(kind: MobKind) -> bool {
    // v1.7 Track 2: a pack's `#fall_damage_immune`.
    if let Some(v) = crate::datapack::game_tags::entity(crate::datapack::game_tags::EntityTag::FallDamageImmune, kind) {
        return v;
    }
    matches!(
        kind,
        MobKind::CopperGolem
            | MobKind::IronGolem
            | MobKind::SnowGolem
            | MobKind::Shulker
            | MobKind::Allay
            | MobKind::Bat
            | MobKind::Bee
            | MobKind::Blaze
            | MobKind::Cat
            | MobKind::Chicken
            | MobKind::Ghast
            | MobKind::HappyGhast
            | MobKind::Phantom
            | MobKind::MagmaCube
            | MobKind::Ocelot
            | MobKind::Parrot
            | MobKind::Wither
            | MobKind::Breeze
    )
}

/// The `SAFE_FALL_DISTANCE` attribute's base: 3, and `Fox`'s 5.
pub fn safe_fall_distance(kind: MobKind) -> f64 {
    if kind == MobKind::Fox { 5.0 } else { 3.0 }
}

/// What the landing block's `fallOn` hands `causeFallDamage`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landing {
    /// How much of the distance fallen counts.
    pub share: f64,
    /// Blocks added to it.
    pub extra: f64,
    /// The `damageModifier`.
    pub modifier: f32,
    /// The damage type: `fall`, or `stalagmite` on a dripstone tip.
    pub cause: Cause,
}

impl Landing {
    /// The `fallDistance` a fall of `distance` blocks is handed on as.
    pub fn fallen(&self, distance: f64) -> f64 {
        distance * self.share + self.extra
    }
}

/// `Block.fallOn` for a mob landing on `below`: `causeFallDamage(distance,
/// 1, fall)`, half the distance on a bed or a shelf mushroom, with
/// `HayBlock`'s and `HoneyBlock`'s 0.2, `SlimeBlock`'s 0 (a mob never
/// sneaks), `PointedDripstoneBlock`'s `distance + 2.5`, 2 and `stalagmite`
/// on an upward tip; `PowderSnowBlock` calls nothing (only a sound), which
/// is `None`.
pub fn landing(below: Option<Block>) -> Option<Landing> {
    let share = f64::from(1.0 - crate::player::fall_distance_reduction(below));
    let fall = |modifier| Some(Landing { share, extra: 0.0, modifier, cause: Cause::FALL });
    match below {
        Some(b) if b == crate::world::scaffolding::POWDER_SNOW => None,
        Some(b) if b == crate::world::stone_blocks::SLIME_BLOCK => fall(0.0),
        Some(b) if b.base() == Block::HAY_BALE || b == Block::HONEY_BLOCK => fall(0.2),
        Some(b) if crate::world::speleothem::stalagmite_tip(b) => Some(Landing {
            share,
            extra: crate::world::speleothem::STALAGMITE_FALL_EXTRA,
            modifier: crate::world::speleothem::STALAGMITE_FALL_MULTIPLIER,
            cause: Cause::STALAGMITE,
        }),
        _ => fall(1.0),
    }
}

/// `Creeper.causeFallDamage`: a landing creeper's swell grows by
/// `(int) (fallDistance * 1.5)` ticks (the distance `fallOn` passed, so a
/// dripstone's extra 2.5 counts), then is held to `maxSwell - 5`, which
/// also cuts back a swell already past it. Returns the fuse in seconds.
pub fn creeper_fall_fuse(fuse: f32, distance: f64) -> f32 {
    const TPS: f32 = 20.0;
    let swell = fuse + ((distance * 1.5) as i32) as f32 / TPS;
    swell.min(super::FUSE_TIME - 5.0 / TPS)
}

/// `LivingEntity.calculateFallDamage` (with `Goat`'s 10 less and `Frog`'s
/// 5 less).
pub fn fall_damage(kind: MobKind, distance: f64, modifier: f32, jump_boost: u32) -> f32 {
    if fall_damage_immune(kind) {
        return 0.0;
    }
    let power = distance + 1.0e-6 - safe_fall_distance(kind) - f64::from(jump_boost);
    let mut damage = (power * f64::from(modifier)).floor() as i32;
    match kind {
        MobKind::Goat => damage -= 10,
        MobKind::Frog => damage -= 5,
        _ => {}
    }
    damage.max(0) as f32
}

/// v1.14 Track 8: `LivingEntity.calculateFallPower` in whole blocks, none
/// for a fall within the `safe` distance.
pub(super) fn landing_power(distance: f64, safe: f64) -> u16 {
    (distance + 1.0e-6 - safe).clamp(0.0, 1000.0) as u16
}

impl Mob {
    /// Its `SAFE_FALL_DISTANCE`, with Jump Boost's and `/attribute`'s changes.
    pub(super) fn safe_fall(&self) -> f64 {
        self.changed_attribute("safe_fall_distance").unwrap_or_else(|| {
            let base = if super::super::mounts::equine(self.kind) {
                super::equine::SAFE_FALL
            } else {
                safe_fall_distance(self.kind)
            };
            base + f64::from(self.effects.jump_boost())
        })
    }

    /// v1.8 Track 6: [`fall_damage`] with `/attribute`'s changes to
    /// `safe_fall_distance` and `fall_damage_multiplier`.
    pub(crate) fn fall_damage(&self, distance: f64, modifier: f32) -> f32 {
        let jump_boost = self.effects.jump_boost();
        let safe = self.changed_attribute("safe_fall_distance");
        let multiplier = self.changed_attribute("fall_damage_multiplier");
        if safe.is_none() && multiplier.is_none() {
            return fall_damage(self.kind, distance, modifier, jump_boost);
        }
        if fall_damage_immune(self.kind) {
            return 0.0;
        }
        let safe = safe.unwrap_or(safe_fall_distance(self.kind) + f64::from(jump_boost));
        let power = distance + 1.0e-6 - safe;
        let mut damage = (power * f64::from(modifier) * multiplier.unwrap_or(1.0)).floor() as i32;
        match self.kind {
            MobKind::Goat => damage -= 10,
            MobKind::Frog => damage -= 5,
            _ => {}
        }
        damage.max(0) as f32
    }
}

/// `WebBlock.entityInside`'s speed multiplier.
pub fn web_multiplier(weaving: bool) -> DVec3 {
    if weaving {
        DVec3::from_array(crate::simulation::effects::WEAVING_WEB_SPEED)
    } else {
        DVec3::new(0.25, 0.05_f32 as f64, 0.25)
    }
}

fn berry_bush(b: Block) -> bool {
    crate::world::overworld_blocks::berry_age(b).is_some()
}

/// `SweetBerryBushBlock.entityInside`'s speed multiplier.
const BUSH_MULTIPLIER: DVec3 = DVec3::new(0.8_f32 as f64, 0.75, 0.8_f32 as f64);

impl Mob {
    /// Damage of a known type: armor, Protection and the type's own
    /// protection enchantments see it.
    pub(crate) fn damage_from(&mut self, amount: f32, cause: Cause, rng: &mut super::Rng) -> bool {
        self.hit_cause = Some(cause);
        let killed = self.damage(amount, None, rng);
        self.hit_cause = None;
        killed
    }

    /// v1.14 Track 3: `LivingEntity.isSleeping`: a villager in bed, or a fox
    /// (`Fox.isSleeping`).
    fn asleep(&self) -> bool {
        self.villager.as_ref().is_some_and(|v| v.sleeping) || self.animal.as_ref().is_some_and(|a| a.sleeping)
    }

    /// `Cat.isSteppingCarefully` and `Ocelot`'s: while they crouch (stalking,
    /// or shy of a player with food).
    fn steps_carefully(&self) -> bool {
        self.feline_pose().0
    }

    /// v1.14 Track 3: what the world does to a living body after the tick's
    /// move, `moved` from where the tick began. `LivingEntity.baseTick`
    /// checks the void (`onBelowWorld`, 4) and a block round the eyes
    /// (`isInWall`, 1); `Entity.applyEffectsFromBlocks` then steps on a
    /// magma block and meets cacti, berry bushes and campfires. The hurt
    /// cooldown spaces them all.
    pub(super) fn touch_hazards<W: BlockSource + ?Sized>(&mut self, world: &W, moved: DVec3, rng: &mut super::Rng) {
        use crate::simulation::effects::Effect;
        use crate::world::hazards;
        if !self.alive() {
            return;
        }
        self.settle_size(world);
        // A block or the void angers nobody (`setLastHurtByMob` has no mob).
        let provoked = self.provoked;
        if physics::below_world(world, self.pos) {
            self.damage_from(crate::simulation::survival::VOID_DAMAGE, Cause::OUT_OF_WORLD, rng);
        }
        // `Vex.isAffectedByBlocks`, and its `noPhysics` for `isInWall`.
        if self.kind == MobKind::Vex {
            return;
        }
        let shape = self.shape();
        if self.alive() && !self.asleep() && hazards::in_wall(world, self.look_eye(), shape.half_width * 2.0) {
            self.damage_from(1.0, Cause::IN_WALL, rng);
        }
        let fire_proof = self.fire_immune()
            || self.effects.has(Effect::FireResistance)
            || crate::enchant::armor_level(&self.worn_stacks(), crate::enchant::Enchantment::FrostWalker) > 0;
        if self.alive()
            && self.on_ground
            && self.riding.is_none()
            && !fire_proof
            && !self.steps_carefully()
            && hazards::hot_floor(world, self.on_pos_legacy(world))
        {
            self.touch_hurt(1.0, Cause::HOT_FLOOR, rng);
        }
        let (min, max) = shape.aabb(self.pos);
        let contact = hazards::touching(world, min, max);
        if contact != hazards::Contact::default() {
            if contact.cactus && self.alive() {
                self.touch_hurt(1.0, Cause::CACTUS, rng);
            }
            // A passenger's own tick moves it nowhere.
            let moved = if self.riding.is_some() { 0.0 } else { moved.x.abs().max(moved.z.abs()) };
            if contact.berries
                && self.alive()
                && !matches!(self.kind, MobKind::Fox | MobKind::Bee)
                && hazards::pricks(moved)
            {
                self.touch_hurt(1.0, Cause::SWEET_BERRY_BUSH, rng);
            }
            if contact.campfire > 0.0 && self.alive() && !fire_proof {
                self.damage_from(contact.campfire, Cause::CAMPFIRE, rng);
            }
        }
        self.provoked = provoked;
    }

    /// A block's hit, which a sulfur cube holding a block shrugs off
    /// (`#sulfur_cube_with_block_immune_to`).
    fn touch_hurt(&mut self, amount: f32, cause: Cause, rng: &mut super::Rng) {
        if !self.sulfur_shrugs_off(cause.kind) {
            self.damage_from(amount, cause, rng);
        }
    }

    /// `Entity.makeStuckInBlock`: the hold on this move of the cobweb or
    /// berry bush the mob is inside, if any. Spiders pass through webs
    /// (`Spider.makeStuckInBlock`), foxes and bees through bushes
    /// (`SweetBerryBushBlock.entityInside`), the Wither through both.
    pub(super) fn stuck_hold<W: BlockSource + ?Sized>(&self, world: &W) -> Option<DVec3> {
        let inside = |test: fn(Block) -> bool| physics::touches_block(world, self.pos, self.shape(), test);
        if self.kind == MobKind::Wither || !inside(|b| b == Block::COBWEB || berry_bush(b)) {
            return None;
        }
        if !matches!(self.kind, MobKind::Spider | MobKind::CaveSpider) && inside(|b| b == Block::COBWEB) {
            return Some(web_multiplier(self.effects.has(crate::simulation::effects::Effect::Weaving)));
        }
        (!matches!(self.kind, MobKind::Fox | MobKind::Bee) && inside(berry_bush)).then_some(BUSH_MULTIPLIER)
    }

    /// `checkFallDamage` after a move from `from_y`: the fall grows, resets
    /// where Java resets it, and a landing queues its damage for the tick
    /// (see [`Mob::take_fall`]).
    pub(super) fn track_fall<W: BlockSource + ?Sized>(&mut self, world: &W, from_y: f64, landed: bool) {
        // Walking mobs neither fall nor carry a fall: no block lookups.
        if self.fall_distance == 0.0 && from_y <= self.pos.y {
            return;
        }
        let climbing = world.block(self.pos.floor().as_ivec3()).is_some_and(Block::is_climbable);
        let slow_falling = self.effects.has(crate::simulation::effects::Effect::SlowFalling) && self.vel.y < 0.0;
        // `LivingEntity.checkFallDamage` updates the fluid contact first, and
        // `Entity.move` clips a fast move against water: a fall through or
        // into water is forgotten.
        let column = self.pos.floor().as_ivec3();
        let through_water =
            (column.y..=from_y.floor() as i32).any(|y| world.block(column.with_y(y)).is_some_and(Block::holds_water));
        if self.in_water || through_water || climbing || slow_falling {
            self.fall_distance = 0.0;
        } else {
            // v1.14 Track 3: `applyEffectsFromBlocks` asks the blocks the
            // mob is in before it adds the move: a cobweb or a berry bush
            // forgets the fall down to it.
            if self.fall_distance > 0.0 && self.stuck_hold(world).is_some() {
                self.fall_distance = 0.0;
            }
            self.fall_distance += (from_y - self.pos.y).max(0.0);
        }
        // v1.9 Track 6: Java 26.4's `getFallDistanceMultiplier`, 0.5 in lava
        // (the lava the mob touched where the move began), after the move's
        // descent and before the landing. Mobs never halved it before (26.3's
        // `baseTick` did, ahead of the move).
        if self.fall_distance > 0.0 {
            let start = DVec3::new(self.pos.x, from_y, self.pos.z);
            if physics::touches_block(world, start, self.shape(), Block::is_lava) {
                self.fall_distance *= 0.5;
            }
        }
        if landed {
            let distance = std::mem::take(&mut self.fall_distance);
            let below = world.block(super::super::item::below_pos(self.pos));
            self.land_after_fall(below, distance);
        }
    }

    /// `Entity.checkFallDamage` for the ordinary and wolf fall trackers.
    /// Both queue the hit for `take_fall`, including the landing block's cause.
    pub(in crate::entity) fn land_after_fall(&mut self, below: Option<Block>, distance: f64) {
        self.note_landing(below, distance);
        if distance > 0.0
            && let Some(l) = landing(below)
        {
            let fallen = l.fallen(distance);
            let damage = self.fall_damage(fallen, l.modifier);
            if damage > 0.0 {
                self.pending_fall += damage;
                self.pending_fall_cause = l.cause;
            }
            if self.kind == MobKind::Creeper {
                self.fuse = creeper_fall_fuse(self.fuse, fallen);
            }
        }
    }

    /// R11: a landing after `distance` blocks on farmland (`fallOn`), and
    /// v1.14 Track 8 the dust it throws up.
    pub(crate) fn note_landing(&mut self, below: Option<Block>, distance: f64) {
        self.landing_power = landing_power(distance, self.safe_fall());
        if distance > 0.0 && below.is_some_and(Block::is_farmland) {
            self.trample = Some((super::super::item::below_pos(self.pos), distance));
        }
    }

    /// The fall damage the last moves queued, as `minecraft:fall` (or
    /// `minecraft:stalagmite`) damage.
    pub(crate) fn take_fall(&mut self, rng: &mut super::Rng) -> bool {
        let damage = std::mem::take(&mut self.pending_fall);
        let cause = std::mem::replace(&mut self.pending_fall_cause, Cause::FALL);
        damage > 0.0 && self.damage_from(damage, cause, rng)
    }

    /// The fall distance Java saves as `fall_distance`: the one of whichever
    /// tracker moves this mob (a mount's, a wolf's, a frog's or the
    /// ordinary one).
    pub fn saved_fall_distance(&self) -> f64 {
        if let Some(s) = &self.mount {
            s.fall_distance
        } else if let Some(s) = &self.wolf_armor {
            s.fall_distance()
        } else if let Some(s) = &self.frog {
            s.fall_distance
        } else {
            self.fall_distance
        }
    }

    /// Restores [`Mob::saved_fall_distance`]: a mob saved mid-fall lands
    /// with the whole fall after a reload.
    pub fn restore_fall_distance(&mut self, distance: f64) {
        let distance = if distance.is_finite() { distance.max(0.0) } else { 0.0 };
        if let Some(s) = &mut self.mount {
            s.fall_distance = distance;
        } else if let Some(s) = &mut self.wolf_armor {
            s.set_fall_distance(distance);
        } else if let Some(s) = &mut self.frog {
            s.fall_distance = distance;
        } else {
            self.fall_distance = distance;
        }
    }

    /// The dimension attribute enables the attempt. Java tests the local
    /// light at eye height, then actual sky exposure and the wet/cold states.
    pub(super) fn burns_outside<W: super::MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &super::Ctx,
        head: glam::IVec3,
        rng: &mut super::Rng,
    ) -> bool {
        if ctx.dimension.builtin_code().is_some() {
            // Preserve the existing sunlight check and helmet RNG on built-in levels.
            return ctx.daylight > super::BURN_DAYLIGHT
                && !ctx.raining
                && !self.in_water
                && world.exposed(head)
                && !(self.alive() && self.sun_blocked(ctx.daylight, rng));
        }
        let active = world.day_ticks().map_or_else(
            || {
                ctx.dimension.gameplay().monsters_burn
                    || (ctx.dimension.has_day_timeline() && ctx.daylight > super::BURN_DAYLIGHT)
            },
            |ticks| ctx.dimension.monsters_burn(ticks),
        );
        if !active || !self.alive() || !ctx.dimension.has_skylight() {
            return false;
        }
        let eye = self.look_eye().floor().as_ivec3();
        let brightness = self.light_magic_value(world, ctx);
        brightness > 0.5
            && rng.next_f32() * 30.0 < (brightness - 0.4) * 2.0
            && !self.in_water
            // `Entity.isInRain` checks both feet and the top of the box.
            && !world.rains_on(self.pos.floor().as_ivec3())
            && !world.rains_on((self.pos + glam::DVec3::Y * self.shape().height).floor().as_ivec3())
            && !self.was_in_powder_snow
            && !self.in_powder_snow(world)
            && world.sky_light_level(eye) == Some(15)
            && !self.wear_sun_blocker(rng)
    }

    /// `Mob.burnUndead`'s sun blocker: on a sun-burn tick (`isSunBurnTick`'s
    /// chance at `brightness`, drawn here), the head item takes
    /// `nextInt(2)` points (through Unbreaking) and breaks at full damage.
    /// Returns whether something on the head kept the sun off.
    pub(super) fn sun_blocked(&mut self, brightness: f32, rng: &mut super::Rng) -> bool {
        use super::super::equipment::Slot;
        if self.equipment.get(Slot::Head).is_none() {
            return false;
        }
        if rng.next_f32() * 30.0 < (brightness - 0.4) * 2.0 {
            self.wear_sun_blocker(rng);
        }
        true
    }

    fn wear_sun_blocker(&mut self, rng: &mut super::Rng) -> bool {
        use super::super::equipment::Slot;
        let Some(head) = self.equipment.get(Slot::Head).copied() else { return false };
        if let Some(max) = head.durability() {
            let points = rng.next_int(2) as u16;
            let worn = (0..points).filter(|_| crate::enchant::wears(head.enchants, true, rng.next_f32())).count();
            let mut head = head;
            head.damage = head.damage.saturating_add(worn as u16);
            self.equipment.set(Slot::Head, (head.damage < max).then_some(head));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn javas_fall_damage_formula_and_tag() {
        // 3 blocks are safe; each further block is one point.
        assert_eq!(fall_damage(MobKind::Zombie, 3.0, 1.0, 0), 0.0);
        assert_eq!(fall_damage(MobKind::Zombie, 3.999, 1.0, 0), 0.0);
        assert_eq!(fall_damage(MobKind::Zombie, 4.0, 1.0, 0), 1.0);
        assert_eq!(fall_damage(MobKind::Zombie, 23.5, 1.0, 0), 20.0);
        assert_eq!(fall_damage(MobKind::Zombie, 23.5, 1.0, 2), 18.0);
        assert_eq!(fall_damage(MobKind::Zombie, 23.0, 0.2, 0), 4.0);
        assert_eq!(fall_damage(MobKind::Zombie, 23.0, 0.5, 0), 10.0);
        assert_eq!(fall_damage(MobKind::Zombie, 23.0, 0.0, 0), 0.0);
        assert_eq!(fall_damage(MobKind::Fox, 6.0, 1.0, 0), 1.0);
        assert_eq!(fall_damage(MobKind::Goat, 14.0, 1.0, 0), 1.0);
        for kind in [MobKind::IronGolem, MobKind::Cat, MobKind::Chicken, MobKind::Breeze, MobKind::Wither] {
            assert_eq!(fall_damage(kind, 100.0, 1.0, 0), 0.0, "{kind:?}");
        }
        let modifier = |b| landing(Some(b)).unwrap().modifier;
        assert_eq!(modifier(Block::HAY_BALE), 0.2);
        assert_eq!(modifier(Block::STONE), 1.0);
        assert_eq!(modifier(crate::world::stone_blocks::SLIME_BLOCK), 0.0);
        // `Blocks.BED` and `SHELF_MUSHROOM`: `fallDistanceReduction(0.5F)`,
        // which the straw bed hasn't.
        let counts = |b| landing(Some(b)).unwrap().fallen(20.0);
        assert_eq!(counts(Block::colored_bed(crate::color::DyeColor::Lime, false)), 10.0);
        assert_eq!(counts(crate::world::gen5_blocks::shelf_mushroom(crate::world::block::Facing::North, 0)), 10.0);
        assert_eq!(counts(Block(crate::world::colour_blocks::STRAW_BED_ORIGIN)), 20.0);
        assert_eq!(counts(Block::STONE), 20.0);
    }

    /// `Cat.isSteppingCarefully` and `Ocelot.isSteppingCarefully`: one that
    /// crouches to stalk its prey doesn't burn on magma.
    #[test]
    fn a_stalking_cat_steps_carefully_over_magma() {
        let mut world = Grid::flat(0);
        world.set(glam::IVec3::new(0, -1, 0), Block::MAGMA);
        for kind in [MobKind::Cat, MobKind::Ocelot] {
            for crouching in [true, false] {
                let mut m = Mob::new(kind, DVec3::new(0.5, 0.0, 0.5), 0.0);
                (m.on_ground, m.feline_mut().crouching) = (true, crouching);
                let full = m.health;
                m.touch_hazards(&world, DVec3::ZERO, &mut Rng::new(1));
                assert_eq!(m.health, if crouching { full } else { full - 1.0 }, "{kind:?}, crouching {crouching}");
            }
        }
    }

    use crate::entity::{Rng, equipment::Slot};
    use crate::inventory::Stack;
    use crate::item::{ArmorMaterial, ArmorPiece, Item};
    use crate::physics::test_util::Grid;

    fn armored(pieces: &[(ArmorPiece, Option<(crate::enchant::Enchantment, u8)>)]) -> Mob {
        let mut m = Mob::new(MobKind::Zombie, DVec3::new(0.5, 1.0, 0.5), 0.0);
        for &(piece, enchant) in pieces {
            let mut stack = Stack::new(Item::armor(piece, ArmorMaterial::Diamond), 1);
            if let Some((e, level)) = enchant {
                stack.enchants.set(e, level);
            }
            m.equipment.set(Slot::of_piece(piece), Some(stack));
        }
        m
    }

    fn near(a: f32, b: f32, what: &str) {
        assert!((a - b).abs() < 1e-4, "{what}: {a} vs {b}");
    }

    const FULL: [ArmorPiece; 4] = [ArmorPiece::Helmet, ArmorPiece::Chestplate, ArmorPiece::Leggings, ArmorPiece::Boots];

    /// `getDamageAfterArmorAbsorb` then `getDamageAfterMagicAbsorb` for the
    /// environment's damage types, on a zombie in diamond armor.
    #[test]
    fn worn_armor_and_protection_reduce_fire_lava_and_falls() {
        let mut rng = Rng::new(3);
        // Lava (armor applies): 20 points and 8 toughness leave 4 * 0.24.
        let mut m = armored(&FULL.map(|p| (p, None)));
        m.damage_from(4.0, Cause::LAVA, &mut rng);
        near(m.health, 20.0 - 0.96, "lava through diamond armor");
        let mut bare = Mob::new(MobKind::Zombie, DVec3::ZERO, 0.0);
        bare.damage_from(4.0, Cause::LAVA, &mut rng);
        near(bare.health, 16.0, "bare lava");
        // In fire: the same armor formula.
        let mut m = armored(&FULL.map(|p| (p, None)));
        m.damage_from(1.0, Cause::IN_FIRE, &mut rng);
        near(m.health, 20.0 - (1.0 - 19.75 / 25.0), "in fire: armor fraction 20 - 1/4");
        // Burning bypasses armor; Fire Protection IV (8) still counts.
        use crate::enchant::Enchantment as E;
        let mut m = armored(&[(ArmorPiece::Chestplate, Some((E::FireProtection, 4)))]);
        m.damage_from(1.0, Cause::ON_FIRE, &mut rng);
        near(m.health, 20.0 - 0.68, "on fire with Fire Protection IV");
        // Falls bypass armor; Feather Falling IV (12) and Protection IV (4)
        // take 16 of 25.
        let mut m = armored(&[
            (ArmorPiece::Boots, Some((E::FeatherFalling, 4))),
            (ArmorPiece::Helmet, Some((E::Protection, 4))),
        ]);
        m.pending_fall = 10.0;
        m.take_fall(&mut rng);
        near(m.health, 20.0 - 10.0 * 9.0 / 25.0, "fall with Feather Falling IV and Protection IV");
        let mut m = armored(&FULL.map(|p| (p, None)));
        m.pending_fall = 10.0;
        m.take_fall(&mut rng);
        near(m.health, 10.0, "armor points don't soften a fall");
        // Fire Protection doesn't help against a fall.
        let mut m = armored(&[(ArmorPiece::Boots, Some((E::FireProtection, 4)))]);
        m.pending_fall = 10.0;
        m.take_fall(&mut rng);
        near(m.health, 10.0, "Fire Protection and falls");
        // Worn armor doesn't wear from any of it (`Mob` has no `hurtArmor`).
        assert!(Slot::ALL.iter().all(|&s| m.equipment.get(s).is_none_or(|s| s.damage == 0)));
    }

    #[test]
    fn falls_are_measured_from_the_physics_and_soften_on_hay() {
        let world = Grid::flat(1);
        let mut m = Mob::new(MobKind::Zombie, DVec3::new(0.5, 25.5, 0.5), 0.0);
        for _ in 0..200 {
            m.physics_step(0.05, &world, None, 0.0);
        }
        assert!(m.on_ground);
        // Mob collision rests 1e-5 above the floor, so start half a block up.
        assert_eq!(m.pending_fall, 21.0, "24.5 blocks less the safe 3");
        let mut hay = Grid::flat(1);
        hay.set(glam::IVec3::new(0, 0, 0), Block::HAY_BALE);
        let mut m = Mob::new(MobKind::Zombie, DVec3::new(0.5, 25.5, 0.5), 0.0);
        for _ in 0..200 {
            m.physics_step(0.05, &hay, None, 0.0);
        }
        assert_eq!(m.pending_fall, 4.0, "floor(21.5 * 0.2)");
        // In water the fall is forgotten.
        let mut wet = Grid::flat(1);
        for y in 1..3 {
            wet.set(glam::IVec3::new(0, y, 0), Block::WATER);
        }
        let mut m = Mob::new(MobKind::Zombie, DVec3::new(0.5, 25.5, 0.5), 0.0);
        for _ in 0..200 {
            m.physics_step(0.05, &wet, None, 0.0);
        }
        assert_eq!(m.pending_fall, 0.0);
        let mut golem = Mob::new(MobKind::IronGolem, DVec3::new(0.5, 25.5, 0.5), 0.0);
        for _ in 0..200 {
            golem.physics_step(0.05, &world, None, 0.0);
        }
        assert_eq!(golem.pending_fall, 0.0, "fall_damage_immune");
    }

    /// v1.0 gap Track 1: `PointedDripstoneBlock.fallOn`: landing on an
    /// upward tip adds 2.5 blocks and doubles the damage, as `stalagmite`
    /// damage; a downward or merged tip and a sulfur spike don't.
    #[test]
    fn upward_dripstone_tips_double_a_fall_as_stalagmite_damage() {
        use crate::world::overworld_blocks::{Thickness, pointed_dripstone};
        let tip = pointed_dripstone(false, Thickness::Tip);
        let l = landing(Some(tip)).unwrap();
        assert_eq!((l.extra, l.modifier, l.cause), (2.5, 2.0, Cause::STALAGMITE));
        assert_eq!(landing(Some(tip.with_water(true))).unwrap().cause, Cause::STALAGMITE, "waterlogged");
        for other in [
            pointed_dripstone(true, Thickness::Tip),
            pointed_dripstone(false, Thickness::TipMerge),
            pointed_dripstone(false, Thickness::Frustum),
            crate::world::gen5_blocks::SULFUR_SPIKE,
            Block::STONE,
        ] {
            assert_eq!(
                landing(Some(other)).unwrap(),
                Landing { share: 1.0, extra: 0.0, modifier: 1.0, cause: Cause::FALL }
            );
        }
        assert_eq!(landing(Some(crate::world::scaffolding::POWDER_SNOW)), None, "powder snow calls nothing");
        // A zombie dropped from 25.5 onto a tip whose top is 11/16 up.
        let mut world = Grid::flat(1);
        world.set(glam::IVec3::new(0, 1, 0), tip);
        let mut m = Mob::new(MobKind::Zombie, DVec3::new(0.5, 25.5, 0.5), 0.0);
        for _ in 0..200 {
            m.physics_step(0.05, &world, None, 0.0);
        }
        assert!(m.on_ground && (m.pos.y - (1.0 + 11.0 / 16.0)).abs() < 1e-3, "{}", m.pos.y);
        assert_eq!(m.pending_fall, ((25.5 - 1.6875 + 2.5 - 3.0) * 2.0f64).floor() as f32);
        assert_eq!(m.pending_fall_cause, Cause::STALAGMITE);
        let mut rng = Rng::new(1);
        assert!(m.take_fall(&mut rng), "46 damage kills a zombie");
        assert_eq!(m.pending_fall_cause, Cause::FALL, "the cause is spent with the damage");
    }

    /// `Creeper.causeFallDamage`: `swell += (int) (fallDistance * 1.5)`,
    /// held to `maxSwell - 5`; the fuse isn't lit by it and burns down.
    #[test]
    fn a_creepers_fall_adds_to_its_fuse() {
        assert_eq!(creeper_fall_fuse(0.0, 10.0), 15.0 / 20.0);
        assert_eq!(creeper_fall_fuse(0.0, 3.3), 4.0 / 20.0, "(int) 4.95");
        assert_eq!(creeper_fall_fuse(0.0, 40.0), 25.0 / 20.0, "maxSwell - 5");
        assert_eq!(creeper_fall_fuse(1.4, 0.5), 1.25, "a swell past it is cut back");
        let world = Grid::flat(1);
        let mut m = Mob::new(MobKind::Creeper, DVec3::new(0.5, 11.5, 0.5), 0.0);
        for _ in 0..100 {
            m.physics_step(0.05, &world, None, 0.0);
        }
        // 10.5 blocks less collision's 1e-5: (int) 15.74 = 15 ticks.
        assert_eq!(m.fuse, 15.0 / 20.0);
        assert!(!m.swelling);
        assert_eq!(m.pending_fall, 7.0);
        // Onto a dripstone tip the extra 2.5 counts: 21.3125 * 1.5.
        let mut world = Grid::flat(1);
        world.set(
            glam::IVec3::new(0, 1, 0),
            crate::world::overworld_blocks::pointed_dripstone(false, crate::world::overworld_blocks::Thickness::Tip),
        );
        let mut m = Mob::new(MobKind::Creeper, DVec3::new(0.5, 20.5, 0.5), 0.0);
        for _ in 0..200 {
            m.physics_step(0.05, &world, None, 0.0);
        }
        assert_eq!(m.fuse, 25.0 / 20.0, "31 ticks, held to 25");
        // Powder snow doesn't call `causeFallDamage`: no swell.
        let mut snow = Grid::flat(1);
        snow.set(glam::IVec3::new(0, 0, 0), crate::world::scaffolding::POWDER_SNOW);
        let mut m = Mob::new(MobKind::Creeper, DVec3::new(0.5, 1.0, 0.5), 0.0);
        m.restore_fall_distance(10.0);
        m.on_ground = false;
        m.track_fall(&snow, m.pos.y, true);
        assert_eq!((m.fuse, m.pending_fall), (0.0, 0.0));
    }

    /// Java saves `fall_distance`: a mob saved mid-fall lands with the whole
    /// fall after a reload; one at rest writes nothing.
    #[test]
    fn a_mobs_fall_distance_is_saved_and_loaded() {
        use crate::entity::nether::{load_mob, save_mob};
        let mut m = Mob::new(MobKind::Zombie, DVec3::new(0.5, 30.0, 0.5), 0.0);
        assert!(save_mob(&m).get("fall_distance").is_none(), "older records stay as they were");
        m.fall_distance = 12.25;
        let saved = save_mob(&m);
        assert_eq!(saved["fall_distance"], 12.25);
        let mut back = load_mob(&saved).unwrap();
        assert_eq!(back.saved_fall_distance(), 12.25);
        // It lands with the whole fall: 12.25 + 29 blocks.
        let world = Grid::flat(1);
        for _ in 0..200 {
            back.physics_step(0.05, &world, None, 0.0);
        }
        assert_eq!(back.pending_fall, (12.25f64 + 29.0 - 3.0).floor() as f32);
        // Wolves, frogs and mounts keep their own trackers.
        for kind in [MobKind::Wolf, MobKind::Frog, MobKind::Horse] {
            let mut m = Mob::new(kind, DVec3::new(0.5, 30.0, 0.5), 0.0);
            m.restore_fall_distance(7.5);
            assert_eq!(m.fall_distance, 0.0, "{kind:?}");
            let back = load_mob(&save_mob(&m)).unwrap();
            assert_eq!(back.saved_fall_distance(), 7.5, "{kind:?}");
        }
        // Villagers and golems save through their own records.
        let mut e = crate::entity::Entities::new(1);
        e.spawn(MobKind::Villager, DVec3::new(0.5, 30.0, 0.5));
        e.mobs[0].restore_fall_distance(4.5);
        let text = e.villagers_to_string();
        let mut loaded = crate::entity::Entities::new(1);
        loaded.load_villagers(&text);
        assert_eq!(loaded.mobs[0].saved_fall_distance(), 4.5);
        // Nonsense loads as no fall.
        let mut bad = save_mob(&Mob::new(MobKind::Zombie, DVec3::ZERO, 0.0));
        bad["fall_distance"] = serde_json::json!(-3.0);
        assert_eq!(load_mob(&bad).unwrap().saved_fall_distance(), 0.0);
    }

    /// `WebBlock.entityInside`: cobwebs hold walking mobs, less under
    /// Weaving, and spiders walk through.
    #[test]
    fn cobwebs_slow_mobs_and_weaving_frees_them_halfway() {
        let mut world = Grid::flat(1);
        for x in -1..12 {
            world.set(glam::IVec3::new(x, 1, 0), Block::COBWEB);
            world.set(glam::IVec3::new(x, 2, 0), Block::COBWEB);
        }
        let walk = |kind: MobKind, weaving: bool, world: &Grid| {
            let mut m = Mob::new(kind, DVec3::new(0.5, 1.0, 0.5), 0.0);
            if weaving {
                m.effects.add(crate::simulation::effects::Effect::Weaving, 0, 600);
            }
            for _ in 0..40 {
                m.physics_step(0.05, world, Some(DVec3::X), 4.0);
            }
            m.pos.x - 0.5
        };
        let open = walk(MobKind::Zombie, false, &Grid::flat(1));
        let held = walk(MobKind::Zombie, false, &world);
        let weaving = walk(MobKind::Zombie, true, &world);
        assert!(held > 0.0 && held < open * 0.2, "held {held} of {open}");
        assert!(weaving > held * 1.5 && weaving < open * 0.5, "weaving {weaving}, held {held}");
        let spider = walk(MobKind::Spider, false, &world);
        let free = walk(MobKind::Spider, false, &Grid::flat(1));
        assert!((spider - free).abs() < 1e-9, "spiders ignore cobwebs");
        // A web breaks a fall.
        let mut m = Mob::new(MobKind::Zombie, DVec3::new(0.5, 30.0, 0.5), 0.0);
        for _ in 0..400 {
            m.physics_step(0.05, &world, None, 0.0);
        }
        assert_eq!(m.pending_fall, 0.0, "the fall ends in the web");
    }

    #[test]
    fn custom_undead_need_the_burn_attribute_light_and_dry_exposure() {
        use crate::entity::Ctx;
        use crate::simulation::lighting::SpawnLight;
        use crate::world::{custom_dimension::Registry, world_type::WorldKind};
        use serde_json::json;

        let dimension = |burn, sky| {
            let stem = json!({"test:burn":{
                "generator":WorldKind::Default.to_json(),
                "type":{
                    "has_skylight":sky, "has_ceiling":false, "has_ender_dragon_fight":false,
                    "min_y":-64, "height":384, "logical_height":384, "coordinate_scale":1,
                    "infiniburn":[], "ambient_light":0,
                    "monster_spawn_block_light_limit":0, "monster_spawn_light_level":7,
                    "attributes":{"gameplay/monsters_burn":burn}
                }
            }});
            Registry::from_text(&stem.to_string()).unwrap().custom()[0]
        };
        let mut world = Grid::flat(1);
        let mut c =
            Ctx { spawn_light: SpawnLight::DAY, dimension: dimension(true, true), ..Ctx::overworld(vec![], 0.0) };
        let mut mob = Mob::new(MobKind::Zombie, DVec3::new(0.5, 1.0, 0.5), 0.0);
        let burns = |world: &Grid, c: &Ctx, mob: &mut Mob| {
            let mut rng = Rng::new(4);
            (0..500).any(|_| mob.burns_outside(world, c, glam::IVec3::Y * 2, &mut rng))
        };
        assert!(burns(&world, &c, &mut mob));
        c.dimension = dimension(false, true);
        assert!(!burns(&world, &c, &mut mob));
        c.dimension = dimension(true, false);
        assert!(!burns(&world, &c, &mut mob));
        c.dimension = dimension(true, true);
        c.spawn_light = SpawnLight::NIGHT;
        assert!(!burns(&world, &c, &mut mob));
        c.spawn_light = SpawnLight::DAY;
        mob.in_water = true;
        assert!(!burns(&world, &c, &mut mob));
        mob.in_water = false;
        mob.was_in_powder_snow = true;
        assert!(!burns(&world, &c, &mut mob));
        mob.was_in_powder_snow = false;
        world.set(glam::IVec3::Y, crate::world::scaffolding::POWDER_SNOW);
        assert!(!burns(&world, &c, &mut mob));
    }

    /// Java 26.4.1: `Mob.burnUndead` only ignites. `Entity.baseTick` deals
    /// the same one point of on-fire damage in sunlight and in shade.
    #[test]
    fn sunlight_uses_ordinary_burning_damage() {
        let world = Grid::flat(1);
        let mut m = Mob::new(MobKind::Zombie, DVec3::new(0.5, 1.0, 0.5), 0.0);
        let mut rng = Rng::new(42);
        let mut events = Vec::new();
        for (daylight, health) in [(1.0, 19.0), (1.0, 18.0), (0.0, 17.0)] {
            let ctx = crate::entity::Ctx::overworld(vec![], daylight);
            for _ in 0..20 {
                m.update(0.05, &world, &ctx, &mut rng, &mut events);
            }
            assert!(m.burning);
            assert_eq!(m.health, health);
        }
    }

    /// `Mob.burnUndead`: a helmet keeps the sun off and wears instead.
    #[test]
    fn a_helmet_takes_the_sun_instead_of_the_zombie() {
        let mut rng = Rng::new(9);
        let mut bare = Mob::new(MobKind::Zombie, DVec3::ZERO, 0.0);
        assert!(!bare.sun_blocked(1.0, &mut rng));
        let mut m = armored(&[(ArmorPiece::Helmet, None)]);
        let mut wears = 0;
        for _ in 0..2000 {
            assert!(m.sun_blocked(1.0, &mut rng));
            wears = m.equipment.get(Slot::Head).map_or(wears, |s| s.damage);
        }
        // About 2000 * 0.04 sun-burn ticks, half of them wearing a point.
        assert!((20..70).contains(&wears), "{wears}");
        // A helmet at its last point breaks and the zombie burns again.
        let mut m = armored(&[(ArmorPiece::Helmet, None)]);
        let max = Item::armor(ArmorPiece::Helmet, ArmorMaterial::Diamond).durability().unwrap();
        m.equipment.get_mut(Slot::Head).unwrap().damage = max - 1;
        while m.equipment.get(Slot::Head).is_some() {
            m.sun_blocked(1.0, &mut rng);
        }
        assert!(!m.sun_blocked(1.0, &mut rng));
    }

    /// R11 (FOO-02): a mob landing on farmland after a fall reports it
    /// (`FarmlandBlock.fallOn`, which the world applies under `mobGriefing`
    /// with the 0.512 cubic-block size); a walk onto it doesn't.
    #[test]
    fn mobs_landing_on_farmland_report_the_fall() {
        use crate::entity::{Ctx, Entities, EntityEvent, PlayerId, Target};
        use crate::physics::test_util::Grid;
        let mut w = Grid::flat(0);
        for x in -3..=3 {
            for z in -3..=3 {
                w.set(glam::IVec3::new(x, -1, z), Block::FARMLAND);
            }
        }
        let c = Ctx::overworld(vec![Target::new(PlayerId(1), DVec3::new(30.5, 0.0, 0.5), true)], 1.0);
        let mut e = Entities::new(4);
        e.spawn(MobKind::Cow, DVec3::new(0.5, 3.0, 0.5));
        let mut landed = None;
        for _ in 0..40 {
            for ev in e.update(0.05, &w, &c) {
                if let EntityEvent::MobTrample { cell, fall, width, height } = ev {
                    landed = Some((cell, fall, width, height));
                }
            }
        }
        let (cell, fall, width, height) = landed.expect("the cow's landing on farmland");
        assert_eq!(cell, glam::IVec3::new(0, -1, 0));
        assert!((2.5..=3.1).contains(&fall), "{fall}");
        assert!((width - 0.9).abs() < 1e-5 && (height - 1.4).abs() < 1e-5);
        // Standing on it afterwards reports nothing more.
        for _ in 0..20 {
            assert!(!e.update(0.05, &w, &c).iter().any(|ev| matches!(ev, EntityEvent::MobTrample { .. })));
        }
    }

    #[test]
    fn fall_damage_immune_matches_the_java_tag() {
        let f: serde_json::Value =
            serde_json::from_str(include_str!("../../../tests/fixtures/java/26.3/new_mobs.json")).unwrap();
        let tag: Vec<&str> = f["tags"]["entity_type"]["fall_damage_immune"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().trim_start_matches("minecraft:"))
            .collect();
        for kind in MobKind::ALL {
            let id = kind.name().replace(' ', "_");
            assert_eq!(fall_damage_immune(kind), tag.contains(&id.as_str()), "{id}");
        }
    }

    /// v1.9 Track 6: Java 26.4 halves a mob's fall in lava after each
    /// move's descent: ten blocks, then one through lava, is (10 + 1) / 2.
    #[test]
    fn lava_halves_a_mobs_fall_after_the_move() {
        let mut pool = Grid::flat(1);
        pool.set(glam::IVec3::new(0, 5, 0), Block::LAVA);
        let mut m = Mob::new(MobKind::Zombie, DVec3::new(0.5, 4.5, 0.5), 0.0);
        m.restore_fall_distance(10.0);
        m.on_ground = false;
        m.track_fall(&pool, 5.5, false);
        assert_eq!(m.saved_fall_distance(), 5.5);
        // Out of the lava the fall grows whole.
        let air = Grid::flat(1);
        m.track_fall(&air, 5.5, false);
        assert_eq!(m.saved_fall_distance(), 5.5 + 1.0);
    }
}
