//! One Java 26.3 player tick: `Entity.baseTick`'s fluid update,
//! `LocalPlayer.aiStep` (input, sprinting, crouching), `LivingEntity.aiStep`
//! (jumping), `Player.travel` / `LivingEntity.travel` and `Entity.move` with
//! Java's collision, step-up, edge back-off and bounce.
//!
//! Java mixes floats and doubles; constants written as `0.91_f32` are Java
//! float literals and are widened exactly where Java widens them.

use glam::{DVec3, IVec3};

use super::fluid::{self, FluidContact};
use super::{MoveInput, Player};
use crate::entity::model::{PlayerPose, resolve_pose};
use crate::physics::{self, BlockSource, Collider, JAVA_EPSILON};
use crate::world::block::{Block, Fluid, Shaped};

/// Java's ticks per second: velocity is stored per second, Java's per tick.
const TICK_RATE: f64 = 20.0;
/// `Attributes.GRAVITY` for players.
const GRAVITY: f64 = 0.08;
/// `Attributes.JUMP_STRENGTH`, read as a float by `getJumpPower`.
const JUMP_STRENGTH: f32 = 0.42;
/// `Attributes.SNEAKING_SPEED`.
#[cfg(test)]
const SNEAKING_SPEED: f32 = 0.3;
/// `UseEffects.DEFAULT.speedMultiplier`.
const ITEM_USE_SPEED: f32 = 0.2;
/// `LocalPlayer.aiStep`: ticks a second jump press has to toggle flight.
const FLIGHT_TOGGLE_WINDOW: u8 = 7;
/// `Attributes.STEP_HEIGHT` for players, as `maxUpStep` returns it.
const MAX_UP_STEP: f32 = 0.6;

/// Java movement state that lives between ticks.
#[derive(Clone, Debug, Default)]
pub(super) struct Motion {
    pub horizontal_collision: bool,
    minor_horizontal_collision: bool,
    pub(super) no_jump_delay: u8,
    pub(super) sprint_trigger_time: u8,
    /// Last tick's keys: Java reads them before `input.tick()`.
    pub(super) was_shift: bool,
    /// v0.16 Track B: last tick's jump key, for `LocalPlayer`'s fresh-jump glide.
    pub(super) was_jump: bool,
    pub(super) had_forward: bool,
    /// The movement scale a cobweb or berry bush set for the next move.
    pub(super) stuck: DVec3,
    pub(super) fluid: FluidContact,
    /// `mainSupportingBlockPos`.
    supporting: Option<IVec3>,
    /// Java's `fallDistance`, for the sneaking edge back-off.
    pub(super) fall_distance: f64,
    /// The input `applyInput` passed to `travel` (left, forward).
    xxa: f32,
    zza: f32,
    colliders: Vec<Collider>,
    /// v1.0 Track 9: `LocalPlayer.autoJumpTime`, set by `updateAutoJump`
    /// and spent as a jump press on the next tick.
    pub(super) auto_jump_time: u8,
    /// `ClientInput.getMoveVector()` this tick: the unit key vector (left,
    /// forward) before `modifyInput`.
    move_vector: (f32, f32),
    /// v1.0 round 2 R1: `Player.jumpTriggerTime`, the ticks left for a
    /// second jump press to toggle creative flight.
    pub(super) jump_trigger_time: u8,
    /// v1.1 Track 2 (PLY-02a): `Entity.movementThisTick`: each move's start,
    /// end and the movement asked for, which `applyEffectsFromBlocks` walks.
    moves: Vec<(DVec3, DVec3, DVec3)>,
    /// `Entity.oldPosition()`: where this tick began.
    tick_start: Option<DVec3>,
}

/// `Block.getFriction`.
pub fn friction(b: Option<Block>) -> f32 {
    match b {
        Some(Block::ICE) | Some(crate::world::gadgets::PACKED_ICE) => 0.98,
        Some(b) if crate::world::frosted_ice::owns(b.0) => crate::world::frosted_ice::FRICTION,
        // v1.9 Track 2: `Blocks.BRITTLE_ICE.friction(0.98F)`.
        Some(b) if let Some(f) = crate::world::ice_blocks::friction(b) => f,
        Some(crate::world::overworld_blocks::BLUE_ICE) => 0.989,
        Some(crate::world::stone_blocks::SLIME_BLOCK) => 0.8,
        _ => 0.6,
    }
}

/// `Block.getSpeedFactor`.
pub fn speed_factor(b: Option<Block>) -> f32 {
    match b {
        Some(Block::SOUL_SAND | Block::HONEY_BLOCK) => 0.4,
        _ => 1.0,
    }
}

/// `Block.getJumpFactor`.
pub fn jump_factor(b: Option<Block>) -> f32 {
    if b == Some(Block::HONEY_BLOCK) { 0.5 } else { 1.0 }
}

/// `Block.getBounceRestitution` for living entities; other entities take
/// 0.8 of it (`Entity.getBlockBounciness`).
pub fn bounciness(b: Option<Block>) -> f64 {
    match b {
        Some(b) if b.is_bed() => 0.75_f32 as f64,
        // v0.16 Track D: `Blocks.SHELF_MUSHROOM.bounceRestitution(0.75F)`.
        Some(b) if crate::world::gen5_blocks::shelf_of(b).is_some() => 0.75_f32 as f64,
        Some(crate::world::stone_blocks::SLIME_BLOCK) => 1.0,
        _ => 0.0,
    }
}

/// `Block.getFallDistanceReduction`, by which `Block.fallOn` shortens a
/// fall: half on a bed or a shelf mushroom, for whatever falls on it.
pub fn fall_distance_reduction(b: Option<Block>) -> f32 {
    let soft = |b: Block| b.is_bed() || crate::world::gen5_blocks::shelf_of(b).is_some();
    if b.is_some_and(soft) { 0.5 } else { 0.0 }
}

/// Java's `Math.signum`: zero stays zero.
fn signum(v: f64) -> f64 {
    if v == 0.0 { 0.0 } else { v.signum() }
}

fn expand_towards(min: DVec3, max: DVec3, v: DVec3) -> (DVec3, DVec3) {
    (min + v.min(DVec3::ZERO), max + v.max(DVec3::ZERO))
}

/// Java's `LocalPlayer.modifyInput`: the 0.98 key scale, item use and
/// sneaking slow-downs, then `modifyInputSpeedForSquareMovement`.
#[cfg(test)]
fn modify_input(x: f32, y: f32, using_item: bool, slow: bool) -> (f32, f32) {
    modify_input_with(x, y, using_item, slow.then_some(SNEAKING_SPEED))
}

/// [`modify_input`] with the player's own sneaking speed (`None`: not slow).
fn modify_input_with(x: f32, y: f32, using_item: bool, slow: Option<f32>) -> (f32, f32) {
    if x * x + y * y == 0.0 {
        return (x, y);
    }
    let (mut x, mut y) = (x * 0.98, y * 0.98);
    if using_item {
        (x, y) = (x * ITEM_USE_SPEED, y * ITEM_USE_SPEED);
    }
    if let Some(speed) = slow {
        (x, y) = (x * speed, y * speed);
    }
    let length = (x * x + y * y).sqrt();
    if length <= 0.0 {
        return (x, y);
    }
    let inverse = 1.0 / length;
    let (dx, dy) = (x * inverse, y * inverse);
    let (ax, ay) = (dx.abs(), dy.abs());
    let tan = if ay > ax { ax / ay } else { ay / ax };
    let to_square = (1.0 + tan * tan).sqrt();
    let modified = (length * to_square).min(1.0);
    (dx * modified, dy * modified)
}

impl Player {
    /// One 20 Hz Java tick. Does nothing until the feet's chunk is loaded.
    pub fn tick<W: BlockSource + ?Sized>(&mut self, input: MoveInput, world: &W) {
        self.tick_camera_eye();
        self.honey_sliding = false;
        self.honey_landed = false;
        self.kinetic_damage = 0.0;
        self.glider_used = false;
        self.swept_blocks.clear();
        if world.block(self.pos.floor().as_ivec3()).is_none() {
            return;
        }
        // v1.0 final F8: the last step's landing was recorded with it.
        if self.on_ground {
            self.last_climbable = None;
        }
        let before = self.pos;
        self.motion.tick_start = Some(before);
        self.motion.moves.clear();
        self.jumped = false;
        let mut dm = self.vel / TICK_RATE;
        // A player standing still carries gravity's resting fall each tick,
        // and Java restores it with the saved `Motion`. One placed on the
        // ground without it (new, loaded, teleported or dismounted) gets it
        // here, so its first move still finds the ground.
        if self.on_ground && dm.y == 0.0 && !self.flying {
            dm.y = -self.gravity() * 0.98_f32 as f64;
        }
        self.base_tick(world, &mut dm);
        // `LivingEntity.baseTick`: a new block position runs the
        // `location_changed` enchantment effects (Soul Speed).
        if self.soul.moved_to(self.pos.floor().as_ivec3()) {
            self.soul_location_changed(world);
        }
        self.ai_step(input, world, &mut dm);
        // `BubbleColumnBlock.entityInside`: the column lifts or drags the
        // player and resets the fall distance.
        if !self.flying {
            let (min, max) = self.collision_shape().aabb(self.pos);
            if let Some(dy) = crate::world::bubble::apply(|p| world.block(p), min, max, dm.y) {
                dm.y = dy;
                self.motion.fall_distance = 0.0;
            }
        }
        self.vel = dm * TICK_RATE;
        self.soul.moved = self.pos - before;
        self.climbing = self.on_climbable(world);
        // v1.0 final F8: `onClimbable` keeps the cell; `checkFallDamage`
        // forgets it on the ground once the landing is recorded, which is
        // the next step here (the landing's fall damage comes after the move).
        if self.climbing {
            self.last_climbable = Some(self.pos.floor().as_ivec3());
        }
        // `LivingEntity.tick`: `fallFlyTicks` counts the glide; the wings ease.
        self.fall_fly_ticks = if self.fall_flying { self.fall_fly_ticks + 1 } else { 0 };
        self.tick_elytra_animation(self.vel / 20.0);
        // `Player.tick` ends with `updatePlayerPose`.
        self.pose = resolve_pose(self, world, self.sneaking);
        self.animation.update(
            (self.pos - before).with_y(0.0).length() as f32,
            (1.0 / TICK_RATE) as f32,
            self.yaw,
            self.flying,
        );
        self.tick_swim_amount();
    }

    /// v1.1 Track 2 (PLY-02a): what of `LocalPlayer.aiStep` and
    /// `Player.aiStep` touches flight while riding (`rideTick` runs the
    /// player's tick; the game moves a rider with its vehicle instead): a
    /// fresh jump press opens the 7-tick `jumpTriggerTime`, and a second one
    /// inside it toggles creative flight when the vehicle is one the player
    /// controls that can jump (`jumpableVehicle()`, `jumpable_vehicle`). A
    /// passenger is never on the ground (`Player.tick`), so the toggle holds.
    pub fn ride_tick(&mut self, input: MoveInput, jumpable_vehicle: bool) {
        // A rider's box goes where its vehicle takes it; nothing was met on
        // a walk of its own.
        self.swept_blocks.clear();
        let fresh_jump = input.jump && !self.motion.was_jump;
        self.motion.was_jump = input.jump;
        if self.can_fly {
            if self.noclip {
                self.flying = true;
            } else if fresh_jump {
                if self.motion.jump_trigger_time == 0 {
                    self.motion.jump_trigger_time = FLIGHT_TOGGLE_WINDOW;
                } else if !self.swimming && jumpable_vehicle {
                    self.flying = !self.flying;
                    self.motion.jump_trigger_time = 0;
                }
            }
        }
        self.motion.jump_trigger_time = self.motion.jump_trigger_time.saturating_sub(1);
    }

    /// `Entity.baseTick`: fluid contact and currents, then `updateSwimming`.
    ///
    /// v1.9 Track 3: Java 26.4's `updateFrozenEffectMovementSpeedPenalty`
    /// slows a frozen player wherever they stand; 26.3 lifted the slowness
    /// over air (`removeFrost` before `tryAddFrost`'s ground check).
    fn base_tick<W: BlockSource + ?Sized>(&mut self, world: &W, dm: &mut DVec3) {
        self.was_in_powder_snow = self.in_powder_snow;
        self.in_powder_snow = false;
        self.eye_was_in_water = self.motion.fluid.eye_in_water;
        let (min, max) = self.collision_shape().aabb(self.pos);
        // `Player.isPushedByFluid`: not while flying.
        let pushed = !self.flying;
        let contact = fluid::contact(world, min, max, self.eye(), pushed);
        if contact.in_water() {
            self.motion.fall_distance = 0.0;
        }
        if pushed {
            // v1.0 gap Track 2c: lava pushes at the Nether's `FAST_LAVA` rate.
            *dm += contact.current_impulse(*dm, world.fast_lava());
        }
        self.motion.fluid = contact;
        self.in_water = contact.in_water();
        // `Player.updateSwimming` / `Entity.updateSwimming`, which v1.9
        // Track 7 reads through Java 26.4's `#swimmable` fluid tag (water
        // alone unless a pack changes it).
        let riding = self.vehicle.is_some();
        self.swimming = if self.flying {
            false
        } else if self.swimming {
            self.sprinting && self.in_swimmable() && !riding
        } else {
            let feet = world.block(self.pos.floor().as_ivec3()).and_then(fluid::fluid_at);
            self.sprinting
                && self.eye_in_swimmable()
                && !riding
                && feet.is_some_and(|c| crate::datapack::game_tags::swimmable(c.fluid == Fluid::Lava))
        };
    }

    /// `Entity.isUnderWater`: the eyes were in water at the start of the tick.
    fn under_water(&self) -> bool {
        self.eye_was_in_water && self.in_water
    }

    /// v1.9 Track 7: `Entity.isInSwimmableLiquid`, in a fluid of Java
    /// 26.4's `#swimmable` (water unless a pack changes it).
    fn in_swimmable(&self) -> bool {
        use crate::datapack::game_tags::swimmable;
        (self.in_water && swimmable(false)) || (self.motion.fluid.in_lava() && swimmable(true))
    }

    /// v1.9 Track 7: `isEyeInFluid(FluidTags.SWIMMABLE)`. For water it
    /// stays [`Self::under_water`], the check 26.3 made, so vanilla play
    /// is unchanged.
    fn eye_in_swimmable(&self) -> bool {
        use crate::datapack::game_tags::swimmable;
        (self.under_water() && swimmable(false)) || (self.motion.fluid.eye_in_lava && swimmable(true))
    }

    /// Java's `canPlayerFitWithinBlocksAndEntitiesWhen`.
    fn fits<W: BlockSource + ?Sized>(&self, world: &W, pose: PlayerPose) -> bool {
        crate::entity::model::fits_player(world, self, pose)
    }

    /// `LocalPlayer.aiStep` and the `Player` / `LivingEntity.aiStep` it calls.
    fn ai_step<W: BlockSource + ?Sized>(&mut self, input: MoveInput, world: &W, dm: &mut DVec3) {
        self.motion.sprint_trigger_time = self.motion.sprint_trigger_time.saturating_sub(1);
        // Java reads last tick's keys before `input.tick()`.
        let (was_shift, had_forward) = (self.motion.was_shift, self.motion.had_forward);
        let riding = self.vehicle.is_some();
        self.crouching = !self.flying
            && !self.swimming
            && !riding
            && self.fits(world, PlayerPose::Crouching)
            && (was_shift || !self.sleeping && !self.fits(world, PlayerPose::Standing));

        // v1.0 round 2 R1: `Player.isImmobile` while sleeping: no walking
        // or jumping (`LivingEntity.aiStep`).
        let input = if self.sleeping { MoveInput { descend: input.descend, ..Default::default() } } else { input };
        // `KeyboardInput.tick`: left and forward, unit length for keys.
        let (mut left, mut forward) = (-input.right as f32, input.forward as f32);
        let length = (left * left + forward * forward).sqrt();
        if length < 1.0e-4 {
            (left, forward) = (0.0, 0.0);
        } else if length > 1.0 {
            (left, forward) = (left / length, forward / length);
        }
        let has_forward = forward > 1.0e-5;
        let shift = input.descend;
        self.sneaking = shift;
        self.motion.move_vector = (left, forward);
        // `LocalPlayer.aiStep`: a pending auto-jump presses jump for this
        // tick (`input.makeJump()`).
        let mut input = input;
        let was_auto_jump = self.motion.auto_jump_time > 0;
        if was_auto_jump {
            self.motion.auto_jump_time -= 1;
            input.jump = true;
        }

        if !self.noclip && !riding {
            let reach = super::HALF_WIDTH * 2.0 * 0.35;
            for (sx, sz) in [(-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0), (1.0, 1.0)] {
                self.move_towards_closest_space(world, self.pos.x + sx * reach, self.pos.z + sz * reach, dm);
            }
        }

        let slow_using = input.using_item && !riding;
        if was_shift || slow_using || input.forward < 0.0 {
            self.motion.sprint_trigger_time = 0;
        }
        // v1.9 Track 7: 26.4's `LocalPlayer` asks `#swimmable` where 26.3
        // asked for water (`isVisuallyCrawling`, `canStartSprinting`,
        // `shouldStopSwimSprinting`).
        let moving_slowly = self.crouching || self.pose.crawling(self.in_swimmable());
        let under_water = self.under_water();
        let in_shallow_water = self.in_water && !under_water;
        let possible = |allowed_in_shallow: bool| !input.sprint_blocked && (allowed_in_shallow || !in_shallow_water);
        let can_start = !self.sprinting
            && has_forward
            && possible(self.flying)
            && !slow_using
            && (!moving_slowly || self.eye_in_swimmable());
        if can_start {
            if !had_forward {
                if self.motion.sprint_trigger_time > 0 {
                    self.sprinting = true;
                } else {
                    self.motion.sprint_trigger_time = self.sprint_window;
                }
            }
            if input.sprint {
                self.sprinting = true;
            }
        }
        if self.sprinting {
            let stop = if self.swimming {
                !possible(true) || !self.in_swimmable() || (!has_forward && !self.on_ground && !shift)
            } else {
                !possible(self.flying)
                    || !has_forward
                    || (self.motion.horizontal_collision && !self.motion.minor_horizontal_collision)
            };
            if stop {
                self.sprinting = false;
            }
        }

        // `goDownInWater`.
        if self.in_water && shift && !self.flying {
            dm.y -= 0.04_f32 as f64;
        }
        // v0.16 Track B: `LocalPlayer.aiStep`: a fresh jump press in the air
        // opens the elytra (`tryToStartFallFlying`), not on a ladder or in
        // a liquid.
        let fresh_jump = input.jump && !self.motion.was_jump;
        self.motion.was_jump = input.jump;
        // v1.0 round 2 R1: `LocalPlayer.aiStep`'s creative flight: a
        // spectator always flies; otherwise a fresh jump press (not an
        // auto-jump) opens a 7-tick window, and a second one inside it
        // toggles flight, taking off with a jump from the ground.
        let mut just_toggled_flight = false;
        if self.can_fly {
            if self.noclip {
                if !self.flying {
                    self.flying = true;
                    just_toggled_flight = true;
                }
            } else if fresh_jump && !was_auto_jump {
                if self.motion.jump_trigger_time == 0 {
                    self.motion.jump_trigger_time = FLIGHT_TOGGLE_WINDOW;
                } else if !self.swimming && !riding {
                    self.flying = !self.flying;
                    if self.flying && self.on_ground {
                        self.jump_from_ground(world, dm);
                    }
                    just_toggled_flight = true;
                    self.motion.jump_trigger_time = 0;
                }
            }
        }
        if fresh_jump
            && !just_toggled_flight
            && !self.fall_flying
            && self.can_glide()
            && !self.motion.fluid.in_water()
            && !self.motion.fluid.in_lava()
            && !self.on_climbable(world)
        {
            self.fall_flying = true;
        }
        if self.flying {
            let ya = input.jump as i32 - shift as i32;
            if ya != 0 {
                dm.y += (ya as f32 * self.fly_speed * 3.0) as f64;
            }
        }

        // `AbstractClientPlayer.aiStep`'s `updateBob`, from the motion
        // before this tick's travel. Riding resets it (`rideTick`).
        if riding {
            self.animation.reset_bob();
        } else {
            let target = if self.on_ground && !self.swimming { (dm.x.hypot(dm.z) as f32).min(0.1) } else { 0.0 };
            self.animation.update_bob(target);
        }
        // `Player.aiStep`.
        self.motion.jump_trigger_time = self.motion.jump_trigger_time.saturating_sub(1);
        if self.flying && !riding {
            self.motion.fall_distance = 0.0;
        }
        // `LivingEntity.aiStep`.
        self.motion.no_jump_delay = self.motion.no_jump_delay.saturating_sub(1);
        if dm.x * dm.x + dm.z * dm.z < 9.0e-6 {
            dm.x = 0.0;
            dm.z = 0.0;
        }
        if dm.y.abs() < 0.003 {
            dm.y = 0.0;
        }
        let sneaking_speed = self.sneaking_speed();
        let (xxa, zza) = modify_input_with(left, forward, slow_using, moving_slowly.then_some(sneaking_speed));
        (self.motion.xxa, self.motion.zza) = (xxa, zza);
        let jumping = input.jump;
        if jumping && !self.flying {
            self.jump_controls(world, dm);
        } else {
            self.motion.no_jump_delay = 0;
        }
        // `LivingEntity.updateFallFlying`: a glide ends where gliding can't
        // go on, the fall is capped while it isn't steep, and every twentieth
        // tick uses the glider.
        if self.fall_flying {
            if dm.y > -0.5 && self.motion.fall_distance > 1.0 {
                self.motion.fall_distance = 1.0;
            }
            if self.can_glide() {
                self.glider_used = crate::content::elytra::wears_this_tick(self.fall_fly_ticks);
            } else {
                self.fall_flying = false;
            }
        }
        self.travel(world, DVec3::new(xxa as f64, 0.0, zza as f64), jumping, dm);
        self.apply_effects_from_blocks(world, dm);

        if self.on_ground && self.flying && !self.noclip {
            self.flying = false;
        }
        self.motion.was_shift = shift;
        self.motion.had_forward = has_forward;
    }

    /// The jumping branch of `LivingEntity.aiStep`.
    fn jump_controls<W: BlockSource + ?Sized>(&mut self, world: &W, dm: &mut DVec3) {
        let fluid = self.motion.fluid;
        let in_lava = fluid.in_lava();
        let height = if in_lava { fluid.lava_height } else { fluid.water_height };
        let in_water_deep = self.in_water && height > 0.0;
        let threshold = self.fluid_jump_threshold();
        if !in_water_deep || (self.on_ground && height <= threshold) {
            if !in_lava || (self.on_ground && fluid.lava_height <= threshold) {
                if (self.on_ground || (in_water_deep && height <= threshold)) && self.motion.no_jump_delay == 0 {
                    self.jump_from_ground(world, dm);
                    self.motion.no_jump_delay = 10;
                }
            } else {
                dm.y += 0.04_f32 as f64;
            }
        } else {
            dm.y += 0.04_f32 as f64;
        }
    }

    /// `Entity.getFluidJumpThreshold`.
    fn fluid_jump_threshold(&self) -> f64 {
        if self.eye_height() < 0.4 { 0.0 } else { 0.4 }
    }

    /// `LivingEntity.jumpFromGround`.
    fn jump_from_ground<W: BlockSource + ?Sized>(&mut self, world: &W, dm: &mut DVec3) {
        let boost = if self.modifiers.jump_levels > 0 { 0.1 * self.modifiers.jump_levels as f32 } else { 0.0 };
        let power = self.attrs.jump_strength.unwrap_or(JUMP_STRENGTH) * self.block_jump_factor(world) + boost;
        if power <= 1.0e-5 {
            return;
        }
        dm.y = dm.y.max(power as f64);
        if self.sprinting {
            let (sin, cos) = self.yaw_sin_cos();
            dm.x += -sin as f64 * 0.2;
            dm.z += cos as f64 * 0.2;
        }
        self.jumped = true;
    }

    /// `Player.travel`: sprint-swimming steers by pitch, and flight keeps
    /// 0.6 of its vertical speed.
    fn travel<W: BlockSource + ?Sized>(&mut self, world: &W, input: DVec3, jumping: bool, dm: &mut DVec3) {
        if self.swimming {
            let look_y = self.look_angle().y;
            let multiplier = if look_y < -0.2 { 0.085 } else { 0.06 };
            let head = DVec3::new(self.pos.x, self.pos.y + 1.0 - 0.1, self.pos.z).floor().as_ivec3();
            if look_y <= 0.0 || jumping || world.block(head).and_then(fluid::fluid_at).is_some() {
                dm.y += (look_y - dm.y) * multiplier;
            }
        }
        let original_y = dm.y;
        let fluid = self.motion.fluid;
        if (fluid.in_water() || fluid.in_lava()) && !self.flying {
            self.travel_in_fluid(world, input, dm);
        } else if self.fall_flying {
            self.travel_fall_flying(world, input, jumping, dm);
        } else {
            self.travel_in_air(world, input, jumping, dm);
        }
        if self.flying {
            dm.y = original_y * 0.6;
        }
    }

    /// v0.16 Track B: `LivingEntity.travelFallFlying`. On a ladder the glide
    /// ends; otherwise `updateFallFlyingMovement` sets the motion, the move
    /// collides, and a wall that stopped it hurts (`handleFallFlyingCollisions`).
    fn travel_fall_flying<W: BlockSource + ?Sized>(&mut self, world: &W, input: DVec3, jumping: bool, dm: &mut DVec3) {
        if self.on_climbable(world) {
            self.travel_in_air(world, input, jumping, dm);
            self.fall_flying = false;
            return;
        }
        let last_speed = (dm.x * dm.x + dm.z * dm.z).sqrt();
        let (_, java_pitch) = self.java_rotation();
        *dm = crate::content::elytra::glide(*dm, self.look_angle(), java_pitch, self.effective_gravity(*dm));
        self.move_entity(world, *dm, dm);
        let new_speed = (dm.x * dm.x + dm.z * dm.z).sqrt();
        if self.motion.horizontal_collision
            && let Some(damage) = crate::content::elytra::wall_damage(last_speed, new_speed)
        {
            self.kinetic_damage += damage;
        }
    }

    /// `LivingEntity.getEffectiveGravity`: Slow Falling caps a fall's gravity at 0.01.
    fn effective_gravity(&self, dm: DVec3) -> f64 {
        let gravity = self.gravity();
        if dm.y <= 0.0 && self.modifiers.slow_falling { gravity.min(0.01) } else { gravity }
    }

    /// `LivingEntity.getDefaultGravity`: the `GRAVITY` attribute.
    fn gravity(&self) -> f64 {
        self.attrs.gravity.unwrap_or(GRAVITY)
    }

    /// `LivingEntity.maxUpStep`: the `STEP_HEIGHT` attribute as a float.
    fn max_up_step(&self) -> f32 {
        self.attrs.step_height.unwrap_or(MAX_UP_STEP)
    }

    /// `LivingEntity.computeModifiedFriction`, for a changed
    /// `FRICTION_MODIFIER` or `AIR_DRAG_MODIFIER`. At the attributes'
    /// default of 1 Java's `1 - (1 - friction) * 1` is the friction itself
    /// for every friction the game has (all at least a half, where both
    /// subtractions are exact), so the unchanged path skips it.
    fn modified_friction(friction: f32, modifier: Option<f32>) -> f32 {
        match modifier {
            None => friction,
            Some(m) => (1.0 - (1.0 - friction) * m).clamp(0.0, 1.0),
        }
    }

    /// `LivingEntity.getAirDrag` for a walker: 0.98 under `AIR_DRAG_MODIFIER`.
    fn air_drag(&self) -> f32 {
        Self::modified_friction(0.98, self.attrs.air_drag_modifier)
    }

    /// `LivingEntity.travelInAir`.
    fn travel_in_air<W: BlockSource + ?Sized>(&mut self, world: &W, input: DVec3, jumping: bool, dm: &mut DVec3) {
        let below = self.block_below_affecting_movement(world);
        let block_friction = if self.on_ground {
            Self::modified_friction(friction(world.block(below)), self.attrs.friction_modifier)
        } else {
            1.0
        };
        let movement = self.relative_friction_movement(world, input, block_friction, jumping, dm);
        let y = match self.modifiers.levitation {
            // `travelInAir`: Levitation eases toward 0.05 a tick per level.
            Some(amplifier) => movement.y + (0.05 * (f64::from(amplifier) + 1.0) - movement.y) * 0.2,
            None => movement.y - self.effective_gravity(*dm),
        };
        let f = (block_friction * Self::modified_friction(0.91, self.attrs.air_drag_modifier)) as f64;
        *dm = DVec3::new(movement.x * f, y * self.air_drag() as f64, movement.z * f);
    }

    /// `LivingEntity.handleRelativeFrictionAndCalculateMovement`.
    fn relative_friction_movement<W: BlockSource + ?Sized>(
        &mut self,
        world: &W,
        input: DVec3,
        block_friction: f32,
        jumping: bool,
        dm: &mut DVec3,
    ) -> DVec3 {
        let speed = self.friction_influenced_speed(block_friction);
        self.move_relative(speed, input, dm);
        *dm = self.handle_on_climbable(world, *dm);
        self.move_entity(world, *dm, dm);
        let mut movement = *dm;
        if (self.motion.horizontal_collision || jumping)
            && (self.on_climbable(world) || self.was_in_powder_snow && self.leather_boots)
        {
            movement.y = 0.2;
        }
        movement
    }

    /// `LivingEntity.getFrictionInfluencedSpeed`.
    fn friction_influenced_speed(&self, block_friction: f32) -> f32 {
        if self.on_ground {
            let speed = self.movement_speed();
            if block_friction as f64 > 0.6 {
                speed * (0.21600002_f32 / (block_friction * block_friction * block_friction))
            } else {
                speed
            }
        } else if self.flying {
            // `Player.getFlyingSpeed`.
            if self.sprinting { self.fly_speed * 2.0 } else { self.fly_speed }
        } else if self.sprinting {
            0.025999999
        } else {
            0.02
        }
    }

    /// `Mth.sin` and `Mth.cos` of `getYRot() * DEG_TO_RAD`: Java's
    /// 65,536-entry table at Java's float angle (`getYRot()` in degrees is
    /// this yaw less a quarter turn).
    pub(super) fn yaw_sin_cos(&self) -> (f32, f32) {
        let radians = f64::from(crate::knockback::java_yaw_degrees(self.yaw) * crate::knockback::DEGREES_TO_RADIANS);
        (crate::knockback::mth_sin(radians), crate::knockback::mth_cos(radians))
    }

    /// `Entity.moveRelative` with `getInputVector`.
    fn move_relative(&self, speed: f32, input: DVec3, dm: &mut DVec3) {
        let length = input.length_squared();
        if length < 1.0e-7 {
            return;
        }
        let movement = if length > 1.0 { input.normalize() } else { input } * speed as f64;
        let (sin, cos) = self.yaw_sin_cos();
        let (sin, cos) = (sin as f64, cos as f64);
        *dm += DVec3::new(movement.x * cos - movement.z * sin, movement.y, movement.z * cos + movement.x * sin);
    }

    /// `LivingEntity.onClimbable`: a climbable block at the feet, or an open
    /// trapdoor on top of a ladder facing the same way.
    pub fn on_climbable<W: BlockSource + ?Sized>(&self, world: &W) -> bool {
        if self.noclip {
            return false;
        }
        let at = self.pos.floor().as_ivec3();
        let Some(b) = world.block(at) else { return false };
        // Java 26.4: a gliding player passes through `#can_glide_through`.
        if self.fall_flying && b.can_glide_through() {
            return false;
        }
        if b.is_climbable() {
            return true;
        }
        match crate::world::redstone_blocks::component(b) {
            Some(crate::world::redstone_blocks::Component::Trapdoor { facing, open: true, .. }) => {
                world.block(at - IVec3::Y).and_then(Block::shaped) == Some(Shaped::Ladder(facing))
            }
            _ => false,
        }
    }

    /// `LivingEntity.handleOnClimbable`: slow sideways movement and falls;
    /// sneaking holds on.
    fn handle_on_climbable<W: BlockSource + ?Sized>(&mut self, world: &W, mut delta: DVec3) -> DVec3 {
        if !self.on_climbable(world) {
            return delta;
        }
        self.motion.fall_distance = 0.0;
        let max = 0.15_f32 as f64;
        delta.x = delta.x.clamp(-max, max);
        delta.z = delta.z.clamp(-max, max);
        delta.y = delta.y.max(-max);
        let in_scaffolding =
            world.block(self.pos.floor().as_ivec3()).is_some_and(crate::world::scaffolding::is_scaffolding);
        if delta.y < 0.0 && !in_scaffolding && self.sneaking && !self.flying {
            delta.y = 0.0;
        }
        delta
    }

    /// `LivingEntity.travelInFluid`: water, or lava.
    fn travel_in_fluid<W: BlockSource + ?Sized>(&mut self, world: &W, input: DVec3, dm: &mut DVec3) {
        let falling = dm.y <= 0.0;
        let old_y = self.pos.y;
        let gravity = self.effective_gravity(*dm);
        if self.motion.fluid.in_water() {
            let mut slow_down: f32 = if self.sprinting { 0.9 } else { 0.8 };
            let mut speed: f32 = 0.02;
            // `WATER_MOVEMENT_EFFICIENCY` from Depth Strider: a third per level.
            let mut efficiency = match self.attrs.water_movement_efficiency {
                None => (0.33333334_f32 * self.modifiers.depth_strider as f32).min(1.0),
                // v1.8 Track 6: with `/attribute`'s base and modifiers.
                Some(c) => c.value(f64::from(0.33333334_f32 * self.modifiers.depth_strider as f32), 0.0, 1.0) as f32,
            };
            if !self.on_ground {
                efficiency *= 0.5;
            }
            if efficiency > 0.0 {
                slow_down += (0.54600006 - slow_down) * efficiency;
                speed += (self.movement_speed() - speed) * efficiency;
            }
            if self.modifiers.dolphins_grace {
                slow_down = 0.96;
            }
            self.move_relative(speed, input, dm);
            self.move_entity(world, *dm, dm);
            let mut movement = *dm;
            if self.motion.horizontal_collision && self.on_climbable(world) {
                movement.y = 0.2;
            }
            movement *= DVec3::new(slow_down as f64, 0.8_f32 as f64, slow_down as f64);
            *dm = self.fluid_falling_adjusted(gravity, falling, movement);
        } else {
            self.move_relative(0.02, input, dm);
            self.move_entity(world, *dm, dm);
            if self.motion.fluid.lava_height <= self.fluid_jump_threshold() {
                *dm *= DVec3::new(0.5, 0.8_f32 as f64, 0.5);
                *dm = self.fluid_falling_adjusted(gravity, falling, *dm);
            } else {
                *dm *= 0.5;
            }
            if gravity != 0.0 {
                dm.y -= gravity / 4.0;
            }
        }
        // `jumpOutOfFluid`.
        if self.motion.horizontal_collision
            && self.is_free(world, DVec3::new(dm.x, dm.y + 0.6_f32 as f64 - self.pos.y + old_y, dm.z))
        {
            dm.y = 0.3_f32 as f64;
        }
    }

    /// `LivingEntity.getFluidFallingAdjustedMovement`.
    fn fluid_falling_adjusted(&self, gravity: f64, falling: bool, movement: DVec3) -> DVec3 {
        if gravity == 0.0 || self.sprinting {
            return movement;
        }
        let y = if falling && (movement.y - 0.005).abs() >= 0.003 && (movement.y - gravity / 16.0).abs() < 0.003 {
            -0.003
        } else {
            movement.y - gravity / 16.0
        };
        movement.with_y(y)
    }

    /// `Entity.isFree`: the box moved by `offset` hits no block and no liquid.
    fn is_free<W: BlockSource + ?Sized>(&self, world: &W, offset: DVec3) -> bool {
        let (min, max) = self.collision_shape().aabb(self.pos + offset);
        if !self.no_collision(world, min, max) {
            return false;
        }
        let (lo, hi) = (min.floor().as_ivec3(), max.ceil().as_ivec3() - IVec3::ONE);
        !(lo.y..=hi.y).any(|y| {
            (lo.z..=hi.z)
                .any(|z| (lo.x..=hi.x).any(|x| world.block(IVec3::new(x, y, z)).and_then(fluid::fluid_at).is_some()))
        })
    }

    /// `LocalPlayer.moveTowardsClosestSpace`: pushed out of a suffocating block
    /// towards its nearest open side.
    fn move_towards_closest_space<W: BlockSource + ?Sized>(&self, world: &W, x: f64, z: f64, dm: &mut DVec3) {
        let cell = IVec3::new(x.floor() as i32, self.pos.y.floor() as i32, z.floor() as i32);
        if !self.suffocates_at(world, cell) {
            return;
        }
        let (xd, zd) = (x - cell.x as f64, z - cell.z as f64);
        let mut best: Option<IVec3> = None;
        let mut closest = f64::MAX;
        for dir in [IVec3::NEG_X, IVec3::X, IVec3::NEG_Z, IVec3::Z] {
            let along = if dir.x != 0 { xd } else { zd };
            let to_edge = if dir.x + dir.z > 0 { 1.0 - along } else { along };
            if to_edge < closest && !self.suffocates_at(world, cell + dir) {
                closest = to_edge;
                best = Some(dir);
            }
        }
        match best {
            Some(dir) if dir.x != 0 => dm.x = 0.1 * dir.x as f64,
            Some(dir) => dm.z = 0.1 * dir.z as f64,
            None => {}
        }
    }

    /// `LocalPlayer.suffocatesAt`: a suffocating block's collision in the
    /// column `cell` over the body's height.
    fn suffocates_at<W: BlockSource + ?Sized>(&self, world: &W, cell: IVec3) -> bool {
        let (bmin, bmax) = self.collision_shape().aabb(self.pos);
        let min = DVec3::new(cell.x as f64, bmin.y, cell.z as f64) + DVec3::splat(JAVA_EPSILON);
        let max = DVec3::new(cell.x as f64 + 1.0, bmax.y, cell.z as f64 + 1.0) - DVec3::splat(JAVA_EPSILON);
        let mut boxes = Vec::new();
        physics::colliders_context(world, min, max, Some(self.collision_context()), &mut boxes);
        boxes.iter().any(|c| {
            world.block(c.cell).is_none_or(|b| crate::world::hazards::suffocating(world, c.cell, b))
                && c.min.cmplt(max).all()
                && c.max.cmpgt(min).all()
        })
    }

    /// `Entity.move` for `MoverType.SELF`: collide, step up, back off edges
    /// while sneaking, then stop or bounce on collided axes and apply the
    /// block's speed factor to `dm`.
    fn move_entity<W: BlockSource + ?Sized>(&mut self, world: &W, mut delta: DVec3, dm: &mut DVec3) {
        if self.noclip {
            self.pos += delta;
            self.motion.horizontal_collision = false;
            self.motion.minor_horizontal_collision = false;
            self.on_ground = false;
            return;
        }
        self.bounced = false;
        if self.motion.stuck.length_squared() > 1.0e-7 {
            delta *= self.motion.stuck;
            self.motion.stuck = DVec3::ZERO;
            *dm = DVec3::ZERO;
        }
        delta = self.back_off_from_edge(world, delta);
        let movement = self.collide(world, delta);
        let moved = movement.length_squared();
        if moved > 1.0e-7 || delta.length_squared() - moved < 1.0e-7 {
            // `addMovementThisTick`, for `applyEffectsFromBlocks`.
            self.motion.moves.push((self.pos, self.pos + movement, delta));
            self.pos += movement;
        }
        let x_collision = (delta.x - movement.x).abs() >= 1.0e-5_f32 as f64;
        let z_collision = (delta.z - movement.z).abs() >= 1.0e-5_f32 as f64;
        self.motion.horizontal_collision = x_collision || z_collision;
        let vertical = delta.y != movement.y;
        let below = vertical && delta.y < 0.0;
        self.on_ground = below;
        self.check_supporting_block(world, below, movement);
        self.honey_landed = below && self.motion.fall_distance > 0.0 && self.on_honey(world);
        self.motion.minor_horizontal_collision =
            self.motion.horizontal_collision && self.horizontal_collision_minor(movement);
        // `checkFallDamage`'s distance bookkeeping; `LivingEntity`'s runs
        // the `location_changed` effects on landing.
        if self.on_ground {
            if self.motion.fall_distance > 0.0 {
                self.soul_location_changed(world);
            }
            self.motion.fall_distance = 0.0;
        } else {
            if movement.y < 0.0 {
                self.motion.fall_distance -= movement.y;
            }
            // v1.9 Track 6: Java 26.4's `getFallDistanceMultiplier`, after
            // the move's descent (26.3's `baseTick` halved it before).
            if self.motion.fluid.in_lava() {
                self.motion.fall_distance *= 0.5;
            }
        }
        if (delta.y.abs() > 0.0 && vertical) || self.motion.horizontal_collision {
            let effect = world.block(self.on_pos(world, 0.2));
            self.bounced = self.restitute(effect, x_collision, z_collision, vertical, below, movement, dm);
        }
        // `Player.getBlockSpeedFactor`: none while flying or gliding.
        let factor = if self.flying || self.fall_flying { 1.0 } else { self.block_speed_factor(world) } as f64;
        dm.x *= factor;
        dm.z *= factor;
        // `LocalPlayer.move`: auto-jump looks at the move just made.
        self.update_auto_jump(world, movement.x as f32, movement.z as f32);
    }

    /// v1.0 Track 9: `LocalPlayer.canAutoJump`.
    fn can_auto_jump<W: BlockSource + ?Sized>(&self, world: &W) -> bool {
        let (left, forward) = self.motion.move_vector;
        self.auto_jump
            && self.motion.auto_jump_time == 0
            && self.on_ground
            && !self.sneaking
            && self.vehicle.is_none()
            && left * left + forward * forward > 0.0
            && self.block_jump_factor(world) >= 1.0
    }

    /// v1.0 Track 9: `LocalPlayer.updateAutoJump(xa, za)`, after a move of
    /// (xa, za): an obstacle more than half a block and at most the jump
    /// height (1.2, plus 0.75 a Jump Boost level) above the feet, within
    /// seven ticks' walk ahead, with headroom above, sets a jump for the
    /// next tick. Block shapes only; Java's `getCollisions` also sees
    /// colliding entities (boats, shulkers) and the world border.
    fn update_auto_jump<W: BlockSource + ?Sized>(&mut self, world: &W, xa: f32, za: f32) {
        if !self.can_auto_jump(world) {
            return;
        }
        let begin = self.pos;
        let end = begin + DVec3::new(xa as f64, 0.0, za as f64);
        let mut diff = DVec3::new(xa as f64, 0.0, za as f64);
        let speed = self.movement_speed();
        let mut dist_sq = diff.length_squared() as f32;
        if dist_sq <= 0.001 {
            // v1.0 round 2 R1: Java's `KeyboardInput` move vector is always
            // unit length (`Vec2.normalized`); a controller stick pushed part
            // way looks as far ahead as a key.
            let (left, forward) = self.motion.move_vector;
            let length = (left * left + forward * forward).sqrt();
            let (left, forward) = if length > 1.0e-4 { (left / length, forward / length) } else { (0.0, 0.0) };
            let (input_xa, input_za) = (speed * left, speed * forward);
            let (sin, cos) = self.yaw_sin_cos();
            diff =
                DVec3::new((input_xa * cos - input_za * sin) as f64, diff.y, (input_za * cos + input_xa * sin) as f64);
            dist_sq = diff.length_squared() as f32;
            if dist_sq <= 0.001 {
                return;
            }
        }
        let inverted = 1.0 / dist_sq.sqrt();
        let dir = diff * inverted as f64;
        let facing = self.look_angle();
        if ((facing.x * dir.x + facing.z * dir.z) as f32) < -0.15 {
            return;
        }
        let context = Some(self.collision_context());
        let empty = |cell: IVec3| {
            let mut empty = true;
            physics::cell_boxes_context(world, cell, context, |_, _| empty = false);
            empty
        };
        let (_, top) = self.collision_shape().aabb(self.pos);
        let mut ceiling = DVec3::new(self.pos.x, top.y, self.pos.z).floor().as_ivec3();
        if !empty(ceiling) {
            return;
        }
        ceiling.y += 1;
        if !empty(ceiling) {
            return;
        }
        let mut jump_height = 1.2_f32;
        if self.modifiers.jump_levels > 0 {
            jump_height += self.modifiers.jump_levels as f32 * 0.75;
        }
        let look_ahead = (speed * 7.0).max(1.0 / inverted);
        let seg_end = end + dir * look_ahead as f64;
        let shape = self.collision_shape();
        let (width, height) = ((shape.half_width * 2.0) as f32 as f64, shape.height as f32 as f64);
        // `new AABB(moveBegin, segEnd + (0, height, 0)).inflate(width, 0, width)`.
        let test_min = begin.min(seg_end + DVec3::Y * height) - DVec3::new(width, 0.0, width);
        let test_max = begin.max(seg_end + DVec3::Y * height) + DVec3::new(width, 0.0, width);
        let lift = DVec3::Y * 0.51_f32 as f64;
        let (seg_begin, seg_end) = (begin + lift, seg_end + lift);
        let right = dir.cross(DVec3::Y) * (width * 0.5_f32 as f64);
        let left_seg = (seg_begin - right, seg_end - right);
        let right_seg = (seg_begin + right, seg_end + right);
        let mut colliders = std::mem::take(&mut self.motion.colliders);
        physics::colliders_context(world, test_min, test_max, context, &mut colliders);
        // `BlockCollisions` walks `Cursor3D`: x fastest, then y, then z.
        colliders.sort_by_key(|c| (c.cell.z, c.cell.y, c.cell.x));
        // v1.0 round 2 R1: `getCollisions` puts the entities' boxes first.
        let blocks = colliders.len();
        self.extra_colliders(test_min, test_max, false, &mut colliders);
        colliders.rotate_left(blocks);
        let hits = |c: &Collider, (a, b): (DVec3, DVec3)| {
            let (lo, hi) = (a.min(b), a.max(b));
            c.min.x < hi.x && c.max.x > lo.x && c.min.y < hi.y && c.max.y > lo.y && c.min.z < hi.z && c.max.z > lo.z
        };
        // The first box either side's segment meets, raised by the blocks
        // stacked on it up to the jump height (`return` where Java gives up).
        let obstacle = colliders.iter().find(|c| hits(c, left_seg) || hits(c, right_seg)).and_then(|c| {
            let mut height = c.max.y as f32;
            let center = ((c.min + c.max) * 0.5).floor().as_ivec3();
            let mut steps = 1;
            while (steps as f32) < jump_height {
                let above = center + IVec3::Y * steps;
                let mut shape_top: Option<f64> = None;
                physics::cell_boxes_context(world, above, context, |_, max| {
                    shape_top = Some(shape_top.map_or(max.y, |t: f64| t.max(max.y)));
                });
                if let Some(top) = shape_top {
                    height = top as f32;
                    if (top - self.pos.y) as f32 > jump_height {
                        return None;
                    }
                }
                if steps > 1 {
                    ceiling.y += 1;
                    if !empty(ceiling) {
                        return None;
                    }
                }
                steps += 1;
            }
            Some(height)
        });
        self.motion.colliders = colliders;
        if let Some(height) = obstacle {
            let dy = (height as f64 - self.pos.y) as f32;
            if dy > 0.5 && dy <= jump_height {
                self.motion.auto_jump_time = 1;
            }
        }
    }

    /// v1.0 round 2 R1: `CollisionGetter.noCollision(entity, box)`: no block,
    /// no entity this player collides with and no world border in the box.
    pub(crate) fn no_collision<W: BlockSource + ?Sized>(&self, world: &W, min: DVec3, max: DVec3) -> bool {
        if !physics::no_collision_context(world, min, max, Some(self.collision_context())) {
            return false;
        }
        let mut extra = Vec::new();
        self.extra_colliders(min, max, true, &mut extra);
        !extra.iter().any(|c| c.min.cmplt(max).all() && c.max.cmpgt(min).all())
    }

    /// v1.0 round 2 R1: the colliders Java adds to the blocks'
    /// (`Entity.collectCollidersIgnoringWorldBorder`): the boxes of
    /// [`Player::solid_entities`] the area touches
    /// (`EntityGetter.getEntityCollisions`: inflated by `1.0E-7`, none for an
    /// area under `1.0E-7`) and, with `border`, the world border's outside
    /// while the player is close to it (`WorldBorder.isInsideCloseToBorder`).
    /// Each gets a cell of its own, far from any block's.
    fn extra_colliders(&self, min: DVec3, max: DVec3, border: bool, out: &mut Vec<Collider>) {
        let size = max - min;
        if (size.x + size.y + size.z) / 3.0 >= 1.0e-7 {
            let (lo, hi) = (min - DVec3::splat(1.0e-7), max + DVec3::splat(1.0e-7));
            for (i, &(a, b)) in self.solid_entities.iter().enumerate() {
                if a.cmplt(hi).all() && b.cmpgt(lo).all() {
                    out.push(Collider { min: a, max: b, cell: IVec3::new(i32::MIN, i32::MIN + i as i32, i32::MIN) });
                }
            }
        }
        if !border {
            return;
        }
        let edge = crate::world::portal::BORDER;
        let reach = (size.x.abs().max(size.z.abs())).max(1.0);
        let (x, z) = (self.pos.x, self.pos.z);
        let distance = (x - edge.min_x).min(edge.max_x - x).min(z - edge.min_z).min(edge.max_z - z);
        let inside =
            x >= edge.min_x - reach && x < edge.max_x + reach && z >= edge.min_z - reach && z < edge.max_z + reach;
        if distance < reach * 2.0 && inside {
            // `getCollisionShape`: everything outside the border's blocks.
            let (x0, x1, z0, z1) = (edge.min_x.floor(), edge.max_x.ceil(), edge.min_z.floor(), edge.max_z.ceil());
            let inf = f64::INFINITY;
            let cell = |i: i32| IVec3::new(i32::MAX, i32::MAX - i, i32::MAX);
            out.push(Collider { min: DVec3::new(-inf, -inf, -inf), max: DVec3::new(x0, inf, inf), cell: cell(0) });
            out.push(Collider { min: DVec3::new(x1, -inf, -inf), max: DVec3::new(inf, inf, inf), cell: cell(1) });
            out.push(Collider { min: DVec3::new(x0, -inf, -inf), max: DVec3::new(x1, inf, z0), cell: cell(2) });
            out.push(Collider { min: DVec3::new(x0, -inf, z1), max: DVec3::new(x1, inf, inf), cell: cell(3) });
        }
    }

    /// `Entity.restituteMovementAfterCollisions`: collided axes stop, and a
    /// fast enough landing on a bed bounces unless sneaking.
    #[allow(clippy::too_many_arguments)]
    fn restitute(
        &self,
        effect: Option<Block>,
        x_collision: bool,
        z_collision: bool,
        vertical: bool,
        below: bool,
        movement: DVec3,
        dm: &mut DVec3,
    ) -> bool {
        let suppress = self.sneaking;
        // v1.8 Track 6: `getEntityBounciness`, the `BOUNCINESS` attribute
        // (0 unless changed), which walls return too.
        let mut restitution = if suppress { 0.0 } else { self.attrs.bounciness.unwrap_or(0.0) };
        let mut bounced = restitution > 0.0 && (x_collision || z_collision);
        let current = *dm;
        let mut after = current;
        if x_collision {
            after.x = -current.x * restitution;
        }
        if z_collision {
            after.z = -current.z * restitution;
        }
        if vertical {
            let gravity = self.effective_gravity(current);
            if below {
                restitution = if -current.y > gravity && !suppress && effect != Some(Block::HONEY_BLOCK) {
                    f64::max(restitution, bounciness(effect))
                } else {
                    0.0
                };
            }
            let (compensation, drag) = if restitution > 0.0 {
                let portion = movement.y / current.y;
                bounced = true;
                (portion * gravity, 1.0 + (self.air_drag() as f64 - 1.0) * portion)
            } else {
                (0.0, 1.0)
            };
            after.y = (compensation - current.y) * drag * restitution;
        }
        *dm = after;
        // Bounced: `bounceOn` and the `bounce` game event.
        bounced
    }

    /// `LocalPlayer.isHorizontalCollisionMinor`: the wall turned the move by
    /// less than 8 degrees, which doesn't stop a sprint.
    fn horizontal_collision_minor(&self, movement: DVec3) -> bool {
        let (sin, cos) = self.yaw_sin_cos();
        let (sin, cos) = (sin as f64, cos as f64);
        let (xxa, zza) = (self.motion.xxa as f64, self.motion.zza as f64);
        let gx = xxa * cos - zza * sin;
        let gz = zza * cos + xxa * sin;
        let wanted = gx * gx + gz * gz;
        let moved = movement.x * movement.x + movement.z * movement.z;
        if wanted < 1.0e-5_f32 as f64 || moved < 1.0e-5_f32 as f64 {
            return false;
        }
        let dot = gx * movement.x + gz * movement.z;
        (dot / (wanted * moved).sqrt()).acos() < 0.13962634_f32 as f64
    }

    /// `Entity.collide`: block collisions, then the lowest step up to 0.6
    /// blocks that carries the move further.
    fn collide<W: BlockSource + ?Sized>(&mut self, world: &W, delta: DVec3) -> DVec3 {
        let (min, max) = self.collision_shape().aabb(self.pos);
        let mut colliders = std::mem::take(&mut self.motion.colliders);
        let step = if delta.length_squared() == 0.0 {
            delta
        } else {
            let (qmin, qmax) = expand_towards(min, max, delta);
            physics::colliders_context(world, qmin, qmax, Some(self.collision_context()), &mut colliders);
            self.extra_colliders(qmin, qmax, true, &mut colliders);
            physics::collide_with(&colliders, min, max, delta)
        };
        let mut result = step;
        let (xc, yc, zc) = (delta.x != step.x, delta.y != step.y, delta.z != step.z);
        let landed = yc && delta.y < 0.0;
        if (landed || self.on_ground) && (xc || zc) {
            let lift = if landed { DVec3::new(0.0, step.y, 0.0) } else { DVec3::ZERO };
            let (gmin, gmax) = (min + lift, max + lift);
            let max_up_step = self.max_up_step();
            let (mut smin, smax) = expand_towards(gmin, gmax, DVec3::new(delta.x, max_up_step as f64, delta.z));
            if !landed {
                smin.y += -1.0e-5_f32 as f64;
            }
            physics::colliders_context(world, smin, smax, Some(self.collision_context()), &mut colliders);
            self.extra_colliders(smin, smax, true, &mut colliders);
            let skip = step.y as f32;
            let mut candidates: Vec<f32> = Vec::new();
            for group in colliders.chunk_by(|a, b| a.cell == b.cell) {
                let mut coords: Vec<f64> = group.iter().flat_map(|c| [c.min.y, c.max.y]).collect();
                coords.sort_by(f64::total_cmp);
                coords.dedup();
                for coord in coords {
                    let relative = (coord - gmin.y) as f32;
                    if relative < 0.0 || relative == skip {
                        continue;
                    }
                    if relative > max_up_step {
                        break;
                    }
                    if !candidates.contains(&relative) {
                        candidates.push(relative);
                    }
                }
            }
            candidates.sort_by(f32::total_cmp);
            let gained = |v: DVec3| v.x * v.x + v.z * v.z;
            for height in candidates {
                let up = physics::collide_with(&colliders, gmin, gmax, DVec3::new(delta.x, height as f64, delta.z));
                if gained(up) > gained(step) {
                    result = up - DVec3::new(0.0, min.y - gmin.y, 0.0);
                    break;
                }
            }
        }
        self.motion.colliders = colliders;
        result
    }

    /// `Player.maybeBackOffFromEdge`: sneaking on the ground never walks
    /// off a drop deeper than a step.
    fn back_off_from_edge<W: BlockSource + ?Sized>(&self, world: &W, delta: DVec3) -> DVec3 {
        let max_down = self.max_up_step() as f64;
        if self.flying || delta.y > 0.0 || !self.sneaking || !self.above_ground(world, max_down) {
            return delta;
        }
        let (mut dx, mut dz) = (delta.x, delta.z);
        let (sx, sz) = (signum(dx) * 0.05, signum(dz) * 0.05);
        while dx != 0.0 && self.can_fall_at_least(world, dx, 0.0, max_down) {
            if dx.abs() <= 0.05 {
                dx = 0.0;
                break;
            }
            dx -= sx;
        }
        while dz != 0.0 && self.can_fall_at_least(world, 0.0, dz, max_down) {
            if dz.abs() <= 0.05 {
                dz = 0.0;
                break;
            }
            dz -= sz;
        }
        while dx != 0.0 && dz != 0.0 && self.can_fall_at_least(world, dx, dz, max_down) {
            dx = if dx.abs() <= 0.05 { 0.0 } else { dx - sx };
            dz = if dz.abs() <= 0.05 { 0.0 } else { dz - sz };
        }
        DVec3::new(dx, delta.y, dz)
    }

    /// `Player.isAboveGround`.
    fn above_ground<W: BlockSource + ?Sized>(&self, world: &W, max_down: f64) -> bool {
        let fall = self.motion.fall_distance;
        self.on_ground || (fall < max_down && !self.can_fall_at_least(world, 0.0, 0.0, max_down - fall))
    }

    /// `Player.canFallAtLeast`: nothing under the body, moved by (dx, dz),
    /// within `height`.
    fn can_fall_at_least<W: BlockSource + ?Sized>(&self, world: &W, dx: f64, dz: f64, height: f64) -> bool {
        let (min, max) = self.collision_shape().aabb(self.pos);
        self.no_collision(
            world,
            DVec3::new(min.x + JAVA_EPSILON + dx, min.y - height - JAVA_EPSILON, min.z + JAVA_EPSILON + dz),
            DVec3::new(max.x - JAVA_EPSILON + dx, min.y, max.z - JAVA_EPSILON + dz),
        )
    }

    /// `Entity.checkSupportingBlock`: the block under the feet nearest the
    /// body's centre, found while on the ground.
    fn check_supporting_block<W: BlockSource + ?Sized>(&mut self, world: &W, on_ground: bool, movement: DVec3) {
        if !on_ground {
            self.motion.supporting = None;
            return;
        }
        let (min, max) = self.collision_shape().aabb(self.pos);
        let context = self.collision_context();
        let test = |offset: DVec3, colliders: &mut Vec<Collider>| {
            let tmin = DVec3::new(min.x, min.y - 1.0e-6, min.z) + offset;
            let tmax = DVec3::new(max.x, min.y, max.z) + offset;
            physics::colliders_context(world, tmin, tmax, Some(context), colliders);
            let mut best: Option<(IVec3, f64)> = None;
            for c in colliders.iter() {
                let d = (c.cell.as_dvec3() + DVec3::splat(0.5)).distance_squared(self.pos);
                let later = |a: IVec3, b: IVec3| (a.y, a.z, a.x) > (b.y, b.z, b.x);
                if best.is_none_or(|(p, bd)| d < bd || (d == bd && later(c.cell, p))) {
                    best = Some((c.cell, d));
                }
            }
            best.map(|(p, _)| p)
        };
        let mut colliders = std::mem::take(&mut self.motion.colliders);
        let mut found = test(DVec3::ZERO, &mut colliders);
        if found.is_none() {
            found = test(DVec3::new(-movement.x, 0.0, -movement.z), &mut colliders);
        }
        self.motion.colliders = colliders;
        self.motion.supporting = found;
    }

    /// `Entity.getOnPos(offset)`: the supporting block moved down to the
    /// offset's depth, except walls and gates (and fences for small offsets).
    pub(crate) fn on_pos<W: BlockSource + ?Sized>(&self, world: &W, offset: f32) -> IVec3 {
        let y = (self.pos.y - offset as f64).floor() as i32;
        match self.motion.supporting {
            Some(s) => {
                let b = world.block(s);
                let keep = b.and_then(Block::shaped).is_some_and(|shape| {
                    matches!(shape, Shaped::Wall | Shaped::Gate { .. }) || (offset <= 0.5 && shape == Shaped::Fence)
                });
                if keep { s } else { IVec3::new(s.x, y, s.z) }
            }
            None => IVec3::new(self.pos.x.floor() as i32, y, self.pos.z.floor() as i32),
        }
    }

    /// `Entity.getOnPosLegacy`: the block that holds the feet up, whose
    /// `stepOn` runs, even with the body's middle over its edge.
    pub fn on_pos_legacy<W: BlockSource + ?Sized>(&self, world: &W) -> IVec3 {
        self.on_pos(world, 0.2)
    }

    /// `getBlockPosBelowThatAffectsMyMovement`.
    fn block_below_affecting_movement<W: BlockSource + ?Sized>(&self, world: &W) -> IVec3 {
        self.on_pos(world, 0.500001)
    }

    /// `Entity.getBlockJumpFactor`.
    fn block_jump_factor<W: BlockSource + ?Sized>(&self, world: &W) -> f32 {
        let here = jump_factor(world.block(self.pos.floor().as_ivec3()));
        if here == 1.0 { jump_factor(world.block(self.block_below_affecting_movement(world))) } else { here }
    }

    /// v1.0 Track 5: Soul Speed's `location_changed` check, on the block
    /// that affects the player's movement.
    fn soul_location_changed<W: BlockSource + ?Sized>(&mut self, world: &W) {
        if self.soul.level == 0 {
            self.soul.active = false;
            return;
        }
        let on_soul = super::soul_speed::soul_speed_block(world.block(self.block_below_affecting_movement(world)));
        let (on_ground, riding, flying) = (self.on_ground, self.vehicle.is_some(), self.flying);
        self.soul.location_changed(on_soul, on_ground, riding, flying, crate::enchant::roll());
    }

    /// Whether the block that affects the player's movement is a soul speed
    /// block (`movement_affected_by` with `#soul_speed_blocks`).
    pub fn on_soul_speed_block<W: BlockSource + ?Sized>(&self, world: &W) -> bool {
        super::soul_speed::soul_speed_block(world.block(self.block_below_affecting_movement(world)))
    }

    /// `LivingEntity.getBlockSpeedFactor`: [`Self::raw_block_speed_factor`]
    /// lerped toward 1 by `MOVEMENT_EFFICIENCY`, which an active Soul Speed
    /// raises from 0 to 1.
    fn block_speed_factor<W: BlockSource + ?Sized>(&self, world: &W) -> f32 {
        let soul = self.soul.active && self.soul.level > 0;
        match self.attrs.movement_efficiency {
            None if soul => 1.0,
            None => self.raw_block_speed_factor(world),
            // v1.8 Track 6: `Mth.lerp(efficiency, factor, 1.0F)` with
            // `/attribute`'s base and modifiers under Soul Speed's 1.
            Some(c) => {
                let efficiency = c.value(if soul { 1.0 } else { 0.0 }, 0.0, 1.0) as f32;
                let factor = self.raw_block_speed_factor(world);
                factor + efficiency * (1.0 - factor)
            }
        }
    }

    /// `Entity.getBlockSpeedFactor`: the feet's block, or the one below
    /// when that is neutral (water never passes it down).
    fn raw_block_speed_factor<W: BlockSource + ?Sized>(&self, world: &W) -> f32 {
        let at = world.block(self.pos.floor().as_ivec3());
        let here = speed_factor(at);
        if at.is_some_and(Block::is_water) || here != 1.0 {
            here
        } else {
            speed_factor(world.block(self.block_below_affecting_movement(world)))
        }
    }

    /// `Entity.applyEffectsFromBlocks` for the blocks that slow the player:
    /// cobwebs and sweet berry bushes (`makeStuckInBlock`), powder snow and
    /// honey's slide. v1.1 Track 2 (PLY-02a): over the tick's movements, as
    /// `checkInsideBlocks` walks them: each move one axis at a time in
    /// `axisStepOrder` (Y, then the larger of X and Z), every cell the box
    /// (deflated by `1.0E-5`) passes through, each block once, in the order
    /// the box meets them, so a fast move no longer skips a cobweb or bush
    /// it went through. It used to read only the box after the move.
    fn apply_effects_from_blocks<W: BlockSource + ?Sized>(&mut self, world: &W, dm: &mut DVec3) {
        self.in_web = false;
        self.swept_blocks.clear();
        let mut moves = std::mem::take(&mut self.motion.moves);
        if self.noclip {
            return;
        }
        self.slime_step_on(world, dm);
        // `applyEffectsFromBlocks()`: the tick's moves, or the whole way from
        // the tick's start, and the rest of the way to where it is now.
        match moves.last() {
            None => moves.push((self.motion.tick_start.unwrap_or(self.pos), self.pos, DVec3::ZERO)),
            Some(&(_, to, _)) if to.distance_squared(self.pos) > f64::from(9.9999994e-11_f32) => {
                moves.push((to, self.pos, DVec3::ZERO))
            }
            Some(_) => {}
        }
        let shape = self.collision_shape();
        let deflate = DVec3::splat(f64::from(1.0e-5_f32));
        let mut visited: Vec<IVec3> = Vec::new();
        for &(from, to, asked) in &moves {
            let delta = to - from;
            let mut steps: Vec<(DVec3, DVec3)> = Vec::new();
            if asked != DVec3::ZERO && delta.length_squared() > 0.0 {
                let order = if asked.x.abs() < asked.z.abs() { [1, 2, 0] } else { [1, 0, 2] };
                let mut at = from;
                for axis in order {
                    if delta[axis] != 0.0 {
                        let mut next = at;
                        next[axis] += delta[axis];
                        steps.push((at, next));
                        at = next;
                    }
                }
            } else {
                steps.push((from, to));
            }
            for (a, b) in steps {
                let (min, max) = shape.aabb(a);
                for cell in physics::cells_swept(min + deflate, max - deflate, b - a) {
                    let Some(block) = world.block(cell).filter(|&b| b != Block::AIR) else { continue };
                    if !visited.contains(&cell) {
                        visited.push(cell);
                        // A move can cross the air above a shallow flow.
                        // Only an actual fluid hit invokes LavaFluid.entityInside.
                        if !block.is_lava() || fluid::hits_lava(world, cell, block, min, max, b - a) {
                            self.swept_blocks.push(block);
                        }
                        self.block_inside(world, cell, block, dm);
                    }
                }
            }
        }
        moves.clear();
        self.motion.moves = moves;
    }

    /// One block's `entityInside` from [`Self::apply_effects_from_blocks`].
    fn block_inside<W: BlockSource + ?Sized>(&mut self, world: &W, cell: IVec3, b: Block, dm: &mut DVec3) {
        // `Entity.onInsideBlock`: a block a data pack adds to
        // `#fall_damage_resetting` stops a fall (the game's own members
        // reset it where they act below and in climbing).
        if b.pack_resets_fall() {
            self.motion.fall_distance = 0.0;
        }
        if b == Block::HONEY_BLOCK {
            self.honey_slide(cell, dm);
            return;
        }
        if b == crate::world::scaffolding::POWDER_SNOW {
            self.in_powder_snow = true;
        }
        let stuck = if b == crate::world::scaffolding::POWDER_SNOW {
            // Living entities are slowed only when their feet cell is powder snow.
            if world.block(self.pos.floor().as_ivec3()) != Some(b) {
                return;
            }
            DVec3::new(f64::from(0.9_f32), 1.5, f64::from(0.9_f32))
        } else if b == Block::COBWEB {
            if self.modifiers.weaving {
                DVec3::from_array(crate::simulation::effects::WEAVING_WEB_SPEED)
            } else {
                DVec3::new(0.25, 0.05_f32 as f64, 0.25)
            }
        } else if crate::world::overworld_blocks::berry_age(b).is_some() {
            DVec3::new(0.8_f32 as f64, 0.75, 0.8_f32 as f64)
        } else {
            return;
        };
        self.motion.stuck = stuck;
        self.motion.fall_distance = 0.0;
        self.in_web = true;
    }
}

mod honey;
mod slime;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod powder_snow_tests;
