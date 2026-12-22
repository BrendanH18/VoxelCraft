//! Java 26.3 movement for swimmers and flyers: each kind's `MoveControl` and
//! its `travel` override, one step per 50 ms tick with `deltaMovement` in
//! blocks per tick (`Mob::vel` holds it times 20).
//!
//! - **Fish:** `AbstractFish.FishMoveControl` (speed eased by 0.125 a tick,
//!   climbing a tenth of it toward the wanted height) and `travelInWater`
//!   (0.01 acceleration, 0.9 drag, sinking 0.005 a tick); a fish on land flops
//!   0.4 up.
//! - **Dolphins and axolotls:** `SmoothSwimmingMoveControl` (10 degrees of
//!   yaw and 5 of pitch a tick, pitch limited to 85; dolphins 0.02 of their
//!   speed in water and 0.1 out of it with a 0.005 lift, axolotls 0.1 and
//!   0.5) and their `travelInWater` at `getSpeed`.
//! - **Guardians:** `GuardianMoveControl`, its tail sway, and `travelInWater`
//!   at 0.1 that sinks only while still.
//! - **Turtles in water:** `TurtleMoveControl.updateSpeed` (slower away from
//!   home and as babies) and `travelInWater` at 0.1.
//! - **Squid:** `Squid.aiStep`: a stroke along the goal's movement vector late
//!   in each tentacle cycle, 0.9 drag between strokes, and a straight fall
//!   out of water.
//! - **Ghasts:** `GhastMoveControl` (a 0.1 push toward the wanted position
//!   every 2–6 ticks while the way is clear) and `travelFlying` (no gravity,
//!   0.91 drag in air).
//! - **Airborne blazes:** `Blaze.aiStep`'s hover (falling slowed to 0.6 a
//!   tick), `customServerAiStep`'s lift toward a target above, and
//!   `travelInAir` at the flying speed.
//!
//! Out of water, fish, dolphins, guardians and squid use `travelInAir`;
//! turtles and axolotls walk with the ground movement in `physics_step`.
use glam::DVec3;

use super::{Mob, MobKind};
use crate::entity::{MobWorld, Rng, path};
use crate::physics::{self, BlockSource};
use crate::world::block::Block;

/// Seconds in one Java tick.
pub(crate) const TICK: f64 = 0.05;
/// `Attributes.GRAVITY`.
const GRAVITY: f64 = 0.08;
/// `MoveControl.MIN_SPEED_SQR`.
const MIN_SPEED_SQR: f64 = 2.500_000_3e-7;

/// A mob's `MoveControl` and `LivingEntity` movement inputs (never saved:
/// Java re-plans after a reload).
#[derive(Clone, Debug, Default)]
pub(crate) struct MoveCtl {
    /// `operation == MOVE_TO`: the wanted position.
    pub wanted: Option<DVec3>,
    /// `speedModifier * MOVEMENT_SPEED` for the wanted position.
    pub speed: f64,
    /// `LivingEntity.speed` (`getSpeed()`).
    pub cur: f64,
    /// `zza` and `yya`, the forward and vertical inputs to `travel`.
    zza: f64,
    yya: f64,
    /// `xRot`, the swimming pitch in degrees.
    pub pitch: f32,
    /// `tickCount`, for the guardian's sway.
    ticks: u32,
    /// `GhastMoveControl.floatDuration`.
    pub float_duration: i32,
    /// `Guardian.isMoving`.
    pub moving: bool,
    /// Extra strokes goals asked for since the last tick (`moveRelative`
    /// and `move` on the last inputs): `BreathAirGoal` 0.02 and
    /// `FollowPlayerRiddenEntityGoal` 0.015 or 0.01.
    pub strokes: Vec<f64>,
    /// Simulated seconds not yet spent on a whole tick, for movement and
    /// for the tick-counted attack goals.
    pub time: f64,
    ai_time: f64,
    /// The target a ghast faces instead of its motion (`GhastLookGoal`).
    pub look: Option<DVec3>,
    /// The ghast's and blaze's player target (`Mob.getTarget`) and the
    /// selector updates since `TargetGoal` last saw it.
    pub target: Option<crate::entity::PlayerId>,
    pub unseen: i32,
    /// Selector updates the target may stay unseen: 30 for
    /// `NearestAttackableTargetGoal`, 150 after `HurtByTargetGoal`.
    pub unseen_limit: i32,
    /// `BlazeAttackGoal.lastSeen` and `GhastShootFireballGoal.chargeTime`,
    /// in ticks.
    pub last_seen: i32,
    pub charge: i32,
    /// v1.2 Track 3: a walker's `MoveControl`, `JumpControl` and movement
    /// state (`mob::ground`).
    pub ground: super::ground::Ground,
}

impl MobKind {
    /// Kinds with their own `travelInWater` and swimming `MoveControl`.
    pub(crate) fn java_swimmer(self) -> bool {
        matches!(
            self,
            MobKind::Cod
                | MobKind::Salmon
                | MobKind::TropicalFish
                | MobKind::Pufferfish
                | MobKind::Squid
                | MobKind::GlowSquid
                | MobKind::Dolphin
                | MobKind::Axolotl
                | MobKind::Frog
                | MobKind::Tadpole
                | MobKind::Guardian
                | MobKind::ElderGuardian
                | MobKind::Turtle
        )
    }

    /// Swimmers that never walk: Java's travel moves them on land as well.
    fn water_bound(self) -> bool {
        self.java_swimmer() && !matches!(self, MobKind::Axolotl | MobKind::Turtle | MobKind::Frog)
    }

    pub(crate) fn is_fish(self) -> bool {
        matches!(self, MobKind::Cod | MobKind::Salmon | MobKind::TropicalFish | MobKind::Pufferfish)
    }
}

/// `Entity.getInputVector` added to `dm`: `input` (normalized past length 1)
/// times `speed`, turned to face `yrot` degrees.
pub(crate) fn move_relative(dm: &mut DVec3, speed: f64, input: DVec3, yrot: f32) {
    let len = input.length_squared();
    if len < 1e-7 {
        return;
    }
    let v = if len > 1.0 { input.normalize() } else { input } * speed;
    let (s, c) = yrot.to_radians().sin_cos();
    let (s, c) = (s as f64, c as f64);
    *dm += DVec3::new(v.x * c - v.z * s, v.y, v.z * c + v.x * s);
}

/// `LivingEntity.getFluidFallingAdjustedMovement` with the default
/// gravity, for a mob that isn't sprinting.
pub(crate) fn fluid_falling(m: DVec3, falling: bool) -> DVec3 {
    let y = if falling && (m.y - 0.005).abs() >= 0.003 && (m.y - GRAVITY / 16.0).abs() < 0.003 {
        -0.003
    } else {
        m.y - GRAVITY / 16.0
    };
    DVec3::new(m.x, y, m.z)
}

/// `Mth.wrapDegrees`.
pub(crate) fn wrap_degrees(a: f32) -> f32 {
    let a = a.rem_euclid(360.0);
    if a >= 180.0 { a - 360.0 } else { a }
}

/// `MoveControl.rotlerp`: turn `a` toward `b` by at most `max` degrees.
pub(crate) fn rotlerp(a: f32, b: f32, max: f32) -> f32 {
    let r = a + wrap_degrees(b - a).clamp(-max, max);
    if r < 0.0 {
        r + 360.0
    } else if r > 360.0 {
        r - 360.0
    } else {
        r
    }
}

/// `Mth.rotateTowards`.
fn rotate_towards(from: f32, to: f32, max: f32) -> f32 {
    from + wrap_degrees(to - from).clamp(-max, max)
}

/// The yaw (degrees, Java's `yRot`) facing along `d`.
fn yaw_to(d: DVec3) -> f32 {
    (d.z.atan2(d.x).to_degrees() as f32) - 90.0
}

/// `Block.getFriction` of what a mob stands on.
pub(super) fn friction(b: Option<Block>) -> f64 {
    match b {
        Some(Block::ICE | crate::world::gadgets::PACKED_ICE) => 0.98,
        Some(b) if crate::world::frosted_ice::owns(b.0) => 0.98,
        Some(b) if let Some(f) = crate::world::ice_blocks::friction(b) => f64::from(f),
        Some(crate::world::overworld_blocks::BLUE_ICE) => 0.989,
        // v1.0 Track 7: `Blocks.SLIME_BLOCK.friction(0.8F)`.
        Some(crate::world::stone_blocks::SLIME_BLOCK) => 0.8,
        _ => 0.6,
    }
}

impl Mob {
    /// Java's `yRot` in degrees (VoxelCraft's yaw faces +X at zero).
    pub(crate) fn yrot(&self) -> f32 {
        self.yaw.to_degrees() - 90.0
    }

    pub(crate) fn set_yrot(&mut self, r: f32) {
        self.yaw = super::wrap((r + 90.0).to_radians());
    }

    /// Whether this tick moves with Java's per-tick travel instead of the
    /// ground and air approximation in `physics_step`.
    pub(super) fn java_moves<W: BlockSource + ?Sized>(&self, world: &W) -> bool {
        match self.kind {
            k if k.water_bound() => true,
            MobKind::Axolotl | MobKind::Turtle | MobKind::PolarBear => self.touching_water(world),
            MobKind::Panda | MobKind::Ocelot => !self.touching_water(world),
            MobKind::Ghast | MobKind::Bat | MobKind::Frog | MobKind::HappyGhast => true,
            // R11f: `FlyingMoveControl` and `travel` (`mob::parrot`).
            MobKind::Parrot => true,
            // R11f: `RabbitMoveControl` and `travel` (`mob::rabbit`).
            MobKind::Rabbit => true,
            k if super::super::nautilus::is_nautilus(k) => true,
            MobKind::Blaze => self.alive() && (!self.on_ground || self.lift),
            // v1.0 second gap round R12d: a cube's `CubeMobMoveControl`
            // (`hostile::cube`); R12e: in water and lava too, with
            // `travelInFluid`.
            MobKind::Slime | MobKind::MagmaCube => self.alive(),
            // v1.2 Track 2c: a sulfur cube without a block too
            // (`SulfurCubeMobMoveControl`); with one, its ball physics.
            MobKind::SulfurCube => self.alive() && !self.sulfur_has_block(),
            // R12e: a drowned in water: `DrownedMoveControl` and its
            // `travelInWater` (`hostile::drowned`); a dying one still
            // travels (`LivingEntity.aiStep` only stops its AI).
            MobKind::Drowned => self.touching_water(world),
            _ => false,
        }
    }

    /// v1.0 gap Track 3: `Entity.isPushedByFluid`. `WaterAnimal` (fish and
    /// tadpoles), `AgeableWaterCreature` (squid, glow squid and dolphins),
    /// turtles, axolotls, frogs and nautiluses return false; a drowned only
    /// while it swims; every other mob (guardians included) is pushed.
    pub(crate) fn pushed_by_fluid(&self, swimming: bool) -> bool {
        match self.kind {
            k if k.is_fish() => false,
            MobKind::Tadpole
            | MobKind::Squid
            | MobKind::GlowSquid
            | MobKind::Dolphin
            | MobKind::Turtle
            | MobKind::Axolotl
            | MobKind::Frog
            | MobKind::Nautilus
            | MobKind::ZombieNautilus => false,
            MobKind::Drowned => !swimming,
            _ => true,
        }
    }

    /// The fluid this mob's box touches (`EntityFluidInteraction.update`),
    /// with currents gathered when it is pushed.
    pub(crate) fn fluid_contact<W: BlockSource + ?Sized>(
        &self,
        world: &W,
        pushed: bool,
    ) -> crate::player::fluid::FluidContact {
        let (min, max) = self.aabb();
        let eye = self.look_eye();
        crate::player::fluid::contact(world, min, max, eye, pushed)
    }

    /// `Entity.updateFluidInteraction`'s push from flowing water and (v1.0
    /// gap Track 3b) lava this tick (blocks a tick), for a pushed mob; `dm`
    /// is its movement before it. Lava pushes 0.0023 a tick, the Nether's
    /// `FAST_LAVA` 0.007.
    pub(crate) fn water_current<W: BlockSource + ?Sized>(&self, world: &W, dm: DVec3, swimming: bool) -> DVec3 {
        if !self.pushed_by_fluid(swimming) || !self.touching_water(world) && !self.touching_lava(world) {
            return DVec3::ZERO;
        }
        self.fluid_contact(world, true).entity_current_impulse(dm, self.fast_lava)
    }

    /// `getWaterSlowDown`: 0.8, a polar bear's 0.98, a skeleton horse's
    /// 0.96; Dolphin's Grace makes it 0.96 (`travelInWater`).
    pub(crate) fn water_slow_down(&self) -> f64 {
        let own = match self.kind {
            MobKind::PolarBear => 0.98_f32,
            MobKind::SkeletonHorse => 0.96,
            _ => 0.8,
        };
        let own = if self.effects.has(crate::simulation::effects::Effect::DolphinsGrace) { 0.96 } else { own };
        f64::from(own)
    }

    /// v1.0 gap Track 3b: the current's share of a land mob's motion in
    /// the continuous fluid model, a Java tick at a time (`dt` of one;
    /// fractions of a tick interpolate). Java adds `CurrentAccumulator`'s
    /// push to the motion before the move and drags the whole motion
    /// after it (`travelInWater`'s `getWaterSlowDown` and 0.8, or
    /// `travelInLava`'s 0.5, its 0.8 upward in shallow lava); the drag is
    /// linear, so the current's part is kept apart from the walking
    /// ([`Mob::current`]): this tick the mob moves by that part plus the
    /// push, and the part becomes their dragged sum. From rest the push
    /// builds up tick by tick (`p`, `1.8 p`, ...) toward Java's steady
    /// `5 p` a tick in water (`p / (1 - 0.8) `) and `2 p` in lava. Out of
    /// both fluids it joins the ordinary motion. Returns the velocity
    /// (blocks a second) to move by on top of the walking.
    pub(crate) fn fluid_current_flow<W: BlockSource + ?Sized>(&mut self, world: &W, dt: f64) -> DVec3 {
        if !self.pushed_by_fluid(false) {
            self.current = DVec3::ZERO;
            return DVec3::ZERO;
        }
        let contact = self.fluid_contact(world, true);
        if !contact.in_water() && !contact.in_lava() {
            self.vel += std::mem::take(&mut self.current) * 20.0;
            return DVec3::ZERO;
        }
        let push = contact.entity_current_impulse(self.vel * TICK + self.current, self.fast_lava);
        let moving = self.current + push;
        let drag = if contact.in_water() {
            let slow = self.water_slow_down();
            DVec3::new(slow, f64::from(0.8_f32), slow)
        } else if contact.lava_height <= if self.eye_height() < 0.4 { 0.0 } else { 0.4 } {
            // `isInShallowFluid`: up to `getFluidJumpThreshold`.
            DVec3::new(0.5, f64::from(0.8_f32), 0.5)
        } else {
            DVec3::splat(0.5)
        };
        let f = (dt * 20.0).min(1.0);
        self.current += (moving * drag - self.current) * f;
        moving * 20.0
    }

    /// `isInWater`: the box touches water.
    pub(crate) fn touching_water<W: BlockSource + ?Sized>(&self, world: &W) -> bool {
        physics::touches_block(world, self.pos, self.shape(), Block::holds_water)
    }

    /// `isInLava`.
    pub(crate) fn touching_lava<W: BlockSource + ?Sized>(&self, world: &W) -> bool {
        physics::touches_block(world, self.pos, self.shape(), Block::is_lava)
    }

    /// The wanted position while navigation still has a path to follow.
    pub(crate) fn move_target(&self) -> Option<DVec3> {
        self.move_ctl.wanted.filter(|_| !self.nav.is_done())
    }

    /// `Entity.move`: collide `dm` against blocks, stepping up `maxUpStep`
    /// from the ground. Collisions zero the blocked components of `dm`.
    pub(crate) fn java_move<W: BlockSource + ?Sized>(&mut self, world: &W, dm: &mut DVec3, step: f64) {
        let shape = self.shape();
        let delta = *dm;
        let hit = if self.on_ground && step > 0.0 {
            {
                let context = Some(self.collision_context());
                physics::move_box_stepping_with(
                    world,
                    &mut self.pos,
                    dm,
                    delta,
                    shape,
                    step,
                    context,
                    &self.solid_entities,
                )
            }
        } else {
            {
                let context = Some(self.collision_context());
                physics::move_box_with(world, &mut self.pos, dm, delta, shape, context, &self.solid_entities)
            }
        };
        self.on_ground = hit.on_ground;
        self.blocked = hit.horizontal;
    }

    /// `maxUpStep` (the `STEP_HEIGHT` attribute); v1.0 second gap round
    /// R15: piston pushes step by it too.
    pub(crate) fn step_height(&self) -> f64 {
        // v1.8 Track 6: with `/attribute`'s changes.
        let own = match self.kind {
            // R12e: `Drowned.createAttributes`' 1.0 too.
            MobKind::Turtle | MobKind::Axolotl | MobKind::Frog | MobKind::Drowned => 1.0,
            // `AbstractHorse.createBaseHorseAttributes` (v1.0 Track 7);
            // camels set 1.5.
            k if super::super::mounts::camel_like(k) => 1.5,
            k if super::super::mounts::equine(k) => super::equine::STEP_HEIGHT,
            _ => 0.6,
        };
        self.with_attribute_changes("step_height", own)
    }

    /// `LivingEntity.travelInAir` with `input` and the mob's `getSpeed()`.
    pub(crate) fn travel_in_air<W: BlockSource + ?Sized>(&mut self, world: &W, dm: &mut DVec3, input: DVec3) {
        let below = (self.pos - DVec3::Y * 0.5).floor().as_ivec3();
        let f = if self.on_ground { friction(world.block(below)) } else { 1.0 };
        // `getFrictionInfluencedSpeed`; in the air `getFlyingSpeed`, a
        // tenth of the speed under a steering player (v1.0 gap Track 3).
        let speed = if !self.on_ground {
            if self.mount.as_ref().is_some_and(|s| s.controlled()) {
                f64::from(self.move_ctl.cur as f32 * 0.1)
            } else {
                0.02
            }
        } else if f > 0.6 {
            self.move_ctl.cur * (0.216 / (f * f * f))
        } else {
            self.move_ctl.cur
        };
        move_relative(dm, speed, input, self.yrot());
        self.java_move(world, dm, self.step_height());
        let y = dm.y - GRAVITY;
        *dm = DVec3::new(dm.x * f * 0.91, y * 0.98, dm.z * f * 0.91);
    }

    /// v1.0 second gap round R12e: `LivingEntity.travelInFluid` for a mob
    /// with no water movement efficiency: in water `travelInWater` (0.02 of
    /// `input`, the move, `getWaterSlowDown` across and 0.8 up and down,
    /// then `getFluidFallingAdjustedMovement`), else `travelInLava` (0.02,
    /// the move, 0.5 across and 0.8 up and down in shallow lava with the
    /// falling adjustment, else 0.5 every way, and a quarter of the
    /// gravity); then `jumpOutOfFluid`.
    pub(crate) fn travel_in_fluid<W: BlockSource + ?Sized>(&mut self, world: &W, dm: &mut DVec3, input: DVec3) {
        let falling = dm.y <= 0.0;
        let old_y = self.pos.y;
        if self.touching_water(world) {
            let slow = self.water_slow_down();
            move_relative(dm, f64::from(0.02_f32), input, self.yrot());
            self.java_move(world, dm, self.step_height());
            *dm = fluid_falling(DVec3::new(dm.x * slow, dm.y * f64::from(0.8_f32), dm.z * slow), falling);
        } else {
            move_relative(dm, f64::from(0.02_f32), input, self.yrot());
            self.java_move(world, dm, self.step_height());
            if self.fluid_contact(world, false).lava_height <= self.fluid_jump_threshold() {
                *dm = fluid_falling(DVec3::new(dm.x * 0.5, dm.y * f64::from(0.8_f32), dm.z * 0.5), falling);
            } else {
                *dm *= 0.5;
            }
            dm.y -= GRAVITY / 4.0;
        }
        self.jump_out_of_fluid(world, dm, old_y);
    }

    /// `LivingEntity.jumpOutOfFluid`: against a wall, 0.3 up when the box
    /// is free (no block, no liquid) 0.6 above where it started the tick.
    pub(crate) fn jump_out_of_fluid<W: BlockSource + ?Sized>(&self, world: &W, dm: &mut DVec3, old_y: f64) {
        let shape = self.shape();
        let at = self.pos + DVec3::new(dm.x, dm.y + f64::from(0.6_f32) - self.pos.y + old_y, dm.z);
        if self.blocked
            && !physics::overlaps_solid(world, at, shape)
            && !physics::touches_block(world, at, shape, |b| b.holds_water() || b.is_lava())
        {
            dm.y = f64::from(0.3_f32);
        }
    }

    /// `Entity.getFluidJumpThreshold`: 0.4, or 0 with eyes below 0.4.
    pub(crate) fn fluid_jump_threshold(&self) -> f64 {
        // v1.2 Track 2c: `SulfurCube.getFluidJumpThreshold`.
        if self.kind == MobKind::SulfurCube {
            return self.shape().height * 0.2;
        }
        if self.eye_height() < 0.4 { 0.0 } else { 0.4 }
    }

    /// One Java tick of movement; `wish`/`speed` are the ground steering for
    /// the airborne blaze. `self.vel` is read and written in blocks a second.
    pub(super) fn java_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        wish: Option<DVec3>,
        speed: f64,
        rng: &mut Rng,
    ) {
        if self.kind == MobKind::Bat {
            self.bat_tick(world, rng);
            return;
        }
        if self.kind == MobKind::Ocelot {
            self.ocelot_land_tick(world, wish, speed);
            return;
        }
        if self.kind == MobKind::Panda {
            self.panda_land_tick(world, wish, speed, rng);
            return;
        }
        let from_y = self.pos.y;
        let mut dm = self.vel * TICK;
        // `Entity.baseTick`: flowing water pushes guardians, polar bears and
        // the other pushed mobs before they move (v1.0 gap Track 3).
        // R12e: a swimming drowned isn't pushed (`isPushedByFluid`).
        let swimming = self.kind == MobKind::Drowned && self.drowned().swimming;
        dm += self.water_current(world, dm, swimming);
        let in_water = self.touching_water(world);
        self.in_water = in_water;
        if in_water && self.polar_water_tick(world, wish, speed, rng) {
            return;
        }
        if self.frog_long_jump_tick(world, rng) {
            self.frog_fall(from_y, world, rng);
            return;
        }
        self.move_ctl.ticks = self.move_ctl.ticks.wrapping_add(1);
        let alive = self.alive();
        // Land flops come before `LivingEntity.aiStep`.
        if alive && !in_water && self.on_ground {
            let (h, up) = match self.kind {
                k if k.is_fish() || k == MobKind::Tadpole => (0.05, 0.4),
                MobKind::Guardian | MobKind::ElderGuardian => (0.4, 0.5),
                _ => (0.0, 0.0),
            };
            if up > 0.0 {
                dm += DVec3::new((rng.next_f32() as f64 * 2.0 - 1.0) * h, up, (rng.next_f32() as f64 * 2.0 - 1.0) * h);
                if !self.kind.is_fish() {
                    self.set_yrot(rng.next_f32() * 360.0);
                }
                self.on_ground = false;
                self.flopped = true;
            }
        }
        if self.kind == MobKind::Blaze && !self.on_ground && dm.y < 0.0 {
            dm.y *= 0.6;
        }
        // `LivingEntity.aiStep` drops tiny motion.
        for v in [&mut dm.x, &mut dm.y, &mut dm.z] {
            if v.abs() < 0.003 {
                *v = 0.0;
            }
        }
        match self.kind {
            k if k.is_fish() => self.fish_tick(world, &mut dm, in_water, alive),
            MobKind::Dolphin | MobKind::Axolotl | MobKind::Frog | MobKind::Tadpole => {
                self.smooth_swim_tick(world, &mut dm, in_water, alive)
            }
            MobKind::Guardian | MobKind::ElderGuardian => self.guardian_tick(world, &mut dm, in_water, alive),
            MobKind::Turtle => self.turtle_tick(world, &mut dm, alive),
            MobKind::Squid | MobKind::GlowSquid => self.squid_tick(world, &mut dm, in_water, alive, rng),
            MobKind::Ghast => self.ghast_tick(world, &mut dm, alive, rng),
            MobKind::HappyGhast => self.happy_ghast_tick(world, &mut dm, rng),
            k if super::super::nautilus::is_nautilus(k) => self.nautilus_tick(world, &mut dm, in_water, alive),
            MobKind::Blaze => self.blaze_tick(world, &mut dm, wish, speed),
            MobKind::Parrot => self.parrot_fly_tick(world, &mut dm, in_water, alive),
            MobKind::Rabbit => self.rabbit_hop_tick(world, &mut dm, in_water, alive),
            MobKind::Slime | MobKind::MagmaCube | MobKind::SulfurCube => self.cube_tick(world, &mut dm, rng),
            MobKind::Drowned => self.drowned_water_tick(world, &mut dm, alive),
            _ => {}
        }
        // `Dolphin.tick` flops after the entity tick, when dry.
        if self.kind == MobKind::Dolphin && alive && !in_water && self.on_ground && !world.rains_on(self.block_pos()) {
            dm += DVec3::new((rng.next_f32() as f64 * 2.0 - 1.0) * 0.2, 0.5, (rng.next_f32() as f64 * 2.0 - 1.0) * 0.2);
            self.set_yrot(rng.next_f32() * 360.0);
            self.on_ground = false;
        }
        self.vel = dm / TICK;
        self.frog_fall(from_y, world, rng);
    }

    fn block_pos(&self) -> glam::IVec3 {
        self.pos.floor().as_ivec3()
    }

    /// `FishMoveControl.tick` and `AbstractFish.travelInWater`.
    fn fish_tick<W: MobWorld + ?Sized>(&mut self, world: &W, dm: &mut DVec3, in_water: bool, alive: bool) {
        let eye = self.look_eye();
        if world.block(eye.floor().as_ivec3()).is_some_and(Block::holds_water) {
            dm.y += 0.005;
        }
        match self.move_target().filter(|_| alive) {
            Some(wanted) => {
                let target = self.target_speed();
                let c = &mut self.move_ctl;
                c.cur += 0.125 * (target - c.cur);
                let d = wanted - self.pos;
                if d.y != 0.0 {
                    dm.y += c.cur * (d.y / d.length()) * 0.1;
                }
                if d.x != 0.0 || d.z != 0.0 {
                    let r = rotlerp(self.yrot(), yaw_to(d), 90.0);
                    self.set_yrot(r);
                }
            }
            None => self.move_ctl.cur = 0.0,
        }
        self.move_ctl.zza = self.move_ctl.cur;
        let input = DVec3::new(0.0, 0.0, self.move_ctl.zza);
        if in_water {
            move_relative(dm, 0.01, input, self.yrot());
            self.java_move(world, dm, self.step_height());
            *dm *= 0.9;
            // Fish never have an attack target.
            dm.y -= 0.005;
        } else {
            self.travel_in_air(world, dm, input);
        }
    }

    /// `SmoothSwimmingMoveControl.tick` and the dolphin's and axolotl's
    /// `travelInWater`.
    pub(crate) fn smooth_swim_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        dm: &mut DVec3,
        in_water: bool,
        alive: bool,
    ) {
        let dolphin = self.kind == MobKind::Dolphin;
        let buoyant = dolphin || matches!(self.kind, MobKind::Frog | MobKind::Tadpole);
        let (in_factor, out_factor) = if buoyant { (0.02, 0.1) } else { (0.1, 0.5) };
        if buoyant && in_water {
            dm.y += 0.005;
        }
        // The goals' extra strokes on last tick's inputs.
        for stroke in std::mem::take(&mut self.move_ctl.strokes) {
            let input = DVec3::new(0.0, self.move_ctl.yya, self.move_ctl.zza);
            move_relative(dm, stroke, input, self.yrot());
            self.java_move(world, dm, self.step_height());
        }
        let playing_dead = self.aquatic.as_ref().is_some_and(|a| a.play_dead > 0.0);
        match self.move_target().filter(|_| alive && !playing_dead) {
            Some(wanted) => {
                let d = wanted - self.pos;
                if d.length_squared() < MIN_SPEED_SQR {
                    self.move_ctl.zza = 0.0;
                } else {
                    let target = yaw_to(d);
                    let r = rotlerp(self.yrot(), target, 10.0);
                    self.set_yrot(r);
                    let speed = self.target_speed();
                    if in_water {
                        self.move_ctl.cur = speed * in_factor;
                        let h = d.x.hypot(d.z);
                        if d.y.abs() > 1e-5 || h > 1e-5 {
                            let x_rot = wrap_degrees(-(d.y.atan2(h).to_degrees() as f32)).clamp(-85.0, 85.0);
                            self.move_ctl.pitch = rotate_towards(self.move_ctl.pitch, x_rot, 5.0);
                        }
                        let (s, c) = self.move_ctl.pitch.to_radians().sin_cos();
                        self.move_ctl.zza = c as f64 * speed;
                        self.move_ctl.yya = -s as f64 * speed;
                    } else {
                        let left = wrap_degrees(self.yrot() - target).abs();
                        let turning = 1.0 - ((left - 10.0) / 50.0).clamp(0.0, 1.0) as f64;
                        self.move_ctl.cur = speed * out_factor * turning;
                        self.move_ctl.zza = self.move_ctl.cur;
                    }
                }
            }
            None => {
                self.move_ctl.cur = 0.0;
                self.move_ctl.zza = 0.0;
                self.move_ctl.yya = 0.0;
            }
        }
        let input = DVec3::new(0.0, self.move_ctl.yya, self.move_ctl.zza);
        if in_water {
            move_relative(dm, if self.kind == MobKind::Tadpole { 0.01 } else { self.move_ctl.cur }, input, self.yrot());
            self.java_move(world, dm, self.step_height());
            *dm *= 0.9;
            // Dolphins sink without an attack target; axolotls drift.
            if self.kind == MobKind::Tadpole || dolphin && !self.dolphin_has_target() {
                dm.y -= 0.005;
            }
        } else {
            self.travel_in_air(world, dm, input);
        }
    }

    /// `GuardianMoveControl.tick` and `Guardian.travelInWater`.
    fn guardian_tick<W: MobWorld + ?Sized>(&mut self, world: &W, dm: &mut DVec3, in_water: bool, alive: bool) {
        // v1.2 Track 2b: `travelInWater` sinks only with no target
        // (`getTarget() == null`); `GuardianAttackGoal` stops the
        // navigation, which stops the move control.
        let targeted = self.hostile_target().is_some();
        match self.move_target().filter(|_| alive) {
            Some(wanted) => {
                let d = wanted - self.pos;
                let len = d.length();
                let r = rotlerp(self.yrot(), yaw_to(d), 90.0);
                self.set_yrot(r);
                let target = self.target_speed();
                let c = &mut self.move_ctl;
                c.cur += 0.125 * (target - c.cur);
                let t = c.ticks.wrapping_add(self.uid) as f64;
                let push = (t * 0.5).sin() * 0.05;
                let (s, co) = (r as f64).to_radians().sin_cos();
                let y_push = (t * 0.75).sin() * 0.05;
                *dm += DVec3::new(push * co, y_push * (s + co) * 0.25 + c.cur * (d.y / len) * 0.1, push * s);
                c.moving = true;
            }
            None => {
                self.move_ctl.cur = 0.0;
                self.move_ctl.moving = false;
            }
        }
        self.move_ctl.zza = self.move_ctl.cur;
        let input = DVec3::new(0.0, 0.0, self.move_ctl.zza);
        if in_water {
            move_relative(dm, 0.1, input, self.yrot());
            self.java_move(world, dm, self.step_height());
            *dm *= 0.9;
            if !self.move_ctl.moving && !targeted {
                dm.y -= 0.005;
            }
        } else {
            self.travel_in_air(world, dm, input);
        }
    }

    /// `TurtleMoveControl.tick` and `Turtle.travelInWater`.
    fn turtle_tick<W: MobWorld + ?Sized>(&mut self, world: &W, dm: &mut DVec3, alive: bool) {
        let home = self.animal.as_ref().map(|a| a.home.as_dvec3() + DVec3::splat(0.5));
        let near_home = |pos: DVec3, r: f64| home.is_some_and(|h| h.distance_squared(pos) < r * r);
        dm.y += 0.005;
        let c = &mut self.move_ctl;
        if !near_home(self.pos, 16.0) {
            c.cur = (c.cur / 2.0).max(0.08);
        }
        if self.baby {
            c.cur = (c.cur / 3.0).max(0.06);
        }
        match self.move_target().filter(|_| alive) {
            Some(wanted) => {
                let d = wanted - self.pos;
                let dd = d.length();
                if dd < 1e-5 {
                    self.move_ctl.cur = 0.0;
                } else {
                    let r = rotlerp(self.yrot(), yaw_to(d), 90.0);
                    self.set_yrot(r);
                    let target = self.target_speed();
                    let c = &mut self.move_ctl;
                    c.cur += 0.125 * (target - c.cur);
                    dm.y += c.cur * (d.y / dd) * 0.1;
                }
            }
            None => self.move_ctl.cur = 0.0,
        }
        self.move_ctl.zza = self.move_ctl.cur;
        move_relative(dm, 0.1, DVec3::new(0.0, 0.0, self.move_ctl.zza), self.yrot());
        self.java_move(world, dm, self.step_height());
        *dm *= 0.9;
        if !(self.turtle_going_home() && near_home(self.pos, 20.0)) {
            dm.y -= 0.005;
        }
    }

    /// `Squid.aiStep` and `Squid.travel` (a plain `move`).
    fn squid_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        dm: &mut DVec3,
        in_water: bool,
        alive: bool,
        rng: &mut Rng,
    ) {
        let a = self.aquatic.as_mut().unwrap();
        a.tentacle += a.tentacle_speed;
        if a.tentacle > std::f32::consts::TAU {
            a.tentacle -= std::f32::consts::TAU;
            if rng.next_int(10) == 0 {
                a.tentacle_speed = 1.0 / (rng.next_f32() + 1.0) * 0.2;
            }
        }
        if in_water {
            if a.tentacle < std::f32::consts::PI {
                if a.tentacle / std::f32::consts::PI > 0.75 && alive {
                    *dm = a.vector;
                }
            } else {
                *dm *= 0.9;
            }
            if dm.x != 0.0 || dm.z != 0.0 {
                // `yBodyRot` eases a tenth of the way toward the motion.
                let body = self.yrot();
                let target = -(dm.x.atan2(dm.z).to_degrees() as f32);
                self.set_yrot(body + wrap_degrees(target - body) * 0.1);
            }
        } else {
            *dm = DVec3::new(0.0, (dm.y - GRAVITY) * 0.98, 0.0);
        }
        self.java_move(world, dm, 0.0);
    }

    /// `GhastMoveControl.tick`, `Ghast.faceMovementDirection` and
    /// `travelFlying`. The look goal faces the target, set by `think`.
    fn ghast_tick<W: MobWorld + ?Sized>(&mut self, world: &W, dm: &mut DVec3, alive: bool, rng: &mut Rng) {
        if alive && let Some(wanted) = self.move_ctl.wanted {
            self.move_ctl.float_duration -= 1;
            if self.move_ctl.float_duration < 0 {
                self.move_ctl.float_duration += rng.next_int(5) as i32 + 2;
                let travel = wanted - self.pos;
                if self.ghast_can_reach(world, travel) {
                    // `FLYING_SPEED` 0.06 times 5/3.
                    *dm += travel.normalize_or_zero() * (0.06 * 5.0 / 3.0 * self.flying_ratio());
                } else {
                    self.move_ctl.wanted = None;
                }
            }
        }
        if alive && self.move_ctl.look.is_none() && (dm.x != 0.0 || dm.z != 0.0) {
            self.set_yrot(-(dm.x.atan2(dm.z).to_degrees() as f32));
        }
        // No input: `zza` stays zero, so `moveRelative` adds nothing.
        let drag = if self.touching_water(world) {
            0.8
        } else if self.touching_lava(world) {
            0.5
        } else {
            0.91
        };
        self.java_move(world, dm, 0.0);
        *dm *= drag;
    }

    /// `GhastMoveControl.canReach`: the box swept from here by `travel`
    /// meets no block it doesn't already touch.
    fn ghast_can_reach<W: BlockSource + ?Sized>(&self, world: &W, travel: DVec3) -> bool {
        physics::sweep_clear(world, self.pos, self.shape(), travel)
    }

    /// `Blaze.customServerAiStep`'s lift, the `MoveControl` toward `wish`
    /// and `travelInAir`, for a blaze off the ground or rising to a target.
    fn blaze_tick<W: MobWorld + ?Sized>(&mut self, world: &W, dm: &mut DVec3, wish: Option<DVec3>, speed: f64) {
        if self.lift {
            dm.y += (0.3 - dm.y) * 0.3;
        }
        match wish {
            Some(dir) => {
                let r = rotlerp(self.yrot(), yaw_to(dir), 90.0);
                self.set_yrot(r);
                self.move_ctl.cur = path::java_speed(speed) * self.effects.speed_factor() * self.speed_ratio();
            }
            None => self.move_ctl.cur = 0.0,
        }
        self.move_ctl.zza = self.move_ctl.cur;
        self.travel_in_air(world, dm, DVec3::new(0.0, 0.0, self.move_ctl.zza));
    }

    /// Whole 50 ms ticks elapsed by `dt` seconds of simulation, so goal
    /// counters (`chargeTime`, `lastSeen`) keep Java's timing at any update
    /// rate.
    pub(super) fn goal_ticks(&mut self, dt: f32) -> u32 {
        let c = &mut self.move_ctl;
        c.ai_time += dt as f64;
        let n = ((c.ai_time + 1e-9) / TICK).floor().max(0.0);
        c.ai_time -= n * TICK;
        n as u32
    }

    /// `speedModifier * getAttributeValue(MOVEMENT_SPEED)`: the wanted speed
    /// with Speed and Slowness applied to the attribute.
    pub(crate) fn target_speed(&self) -> f64 {
        self.move_ctl.speed * self.effects.speed_factor() * self.speed_ratio()
    }

    /// Point the move control at `wanted` at the ground speed `speed`
    /// (blocks a second), as navigation's `setWantedPosition`.
    pub(super) fn set_wanted(&mut self, wanted: Option<DVec3>, speed: f64) {
        self.move_ctl.wanted = wanted;
        self.move_ctl.speed = path::java_speed(speed);
    }

    /// `Ghast.RandomFloatAroundGoal` on the selector's full update: when
    /// there is no wanted position, or it is within a block or past 60, pick
    /// one up to 16 blocks away on each axis.
    pub(super) fn ghast_float(&mut self, rng: &mut Rng) {
        if let Some(w) = self.move_ctl.wanted {
            let dd = w.distance_squared(self.pos);
            if (1.0..=3600.0).contains(&dd) {
                return;
            }
        }
        // `distanceToBlocks` is 0, so `isGoodTarget` accepts the first spot
        // and the heightmap fallback never runs.
        let mut r = || (rng.next_f32() as f64 * 2.0 - 1.0) * 16.0;
        let target = self.pos + DVec3::new(r(), r(), r());
        self.move_ctl.wanted = Some(target);
        self.move_ctl.speed = 1.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::test_util::Grid;
    use glam::IVec3;

    fn ocean() -> Grid {
        let mut w = Grid::flat(-64);
        for x in -20..=120 {
            for y in -20..=20 {
                for z in -20..=20 {
                    w.set(IVec3::new(x, y, z), Block::WATER);
                }
            }
        }
        w
    }

    /// Steady speeds of Java's water travel: an acceleration `a` a tick
    /// against 0.9 drag moves 10a blocks a tick (the kept motion plus the
    /// tick's own push).
    fn steady(kind: MobKind, speed_mod: f64, ticks: usize) -> f64 {
        let w = ocean();
        let mut m = Mob::new(kind, DVec3::new(0.5, 0.0, 0.5), 0.0);
        m.uid = 2;
        let mut rng = Rng::new(1);
        m.move_ctl.speed = speed_mod;
        let mut last = m.pos;
        let mut v = 0.0;
        for _ in 0..ticks {
            // Keep a fixed wanted position far ahead, with a live path.
            m.move_ctl.wanted = Some(m.pos + DVec3::new(30.0, 0.0, 0.0));
            m.nav.force_not_done();
            m.java_tick(&w, None, 0.0, &mut rng);
            v = (m.pos - last).length();
            last = m.pos;
        }
        v
    }

    /// v1.0 gap Track 3: a channel three blocks deep (y 0 to 2) whose
    /// water runs toward +x from sources at x = -4 (each layer's level
    /// rises a step a block, its amount falling, to 7 at x = 3); `still`
    /// fills it with source water instead.
    fn channel(still: bool) -> Grid {
        let mut w = Grid::flat(0);
        for x in -4..=3 {
            for y in 0..=2 {
                for z in -4..=4 {
                    let b = if still || x == -4 { Block::WATER } else { Block::flowing_water((x + 4) as u8) };
                    w.set(IVec3::new(x, y, z), b);
                }
            }
        }
        w
    }

    /// How far along x `kind` ends up after `ticks` Java ticks from x 0.5.
    fn drift(kind: MobKind, still: bool, ticks: usize) -> f64 {
        let w = channel(still);
        let mut m = Mob::new(kind, DVec3::new(-1.5, 0.5, 0.5), 0.0);
        m.uid = 3;
        let mut rng = Rng::new(1);
        for _ in 0..ticks {
            if m.java_moves(&w) {
                m.java_tick(&w, None, 0.0, &mut rng);
            } else {
                m.physics_step(TICK, &w, None, 0.0);
            }
        }
        m.pos.x + 1.5
    }

    #[test]
    fn currents_push_the_mobs_java_pushes() {
        // `isPushedByFluid`: false for `WaterAnimal`, `AgeableWaterCreature`,
        // turtles, axolotls, frogs and nautiluses; a drowned only while it
        // doesn't swim.
        for kind in [
            MobKind::Cod,
            MobKind::Tadpole,
            MobKind::Squid,
            MobKind::GlowSquid,
            MobKind::Dolphin,
            MobKind::Turtle,
            MobKind::Axolotl,
            MobKind::Frog,
            MobKind::Nautilus,
            MobKind::ZombieNautilus,
        ] {
            assert!(!Mob::new(kind, DVec3::ZERO, 0.0).pushed_by_fluid(false), "{kind:?}");
        }
        let guardian = Mob::new(MobKind::Guardian, DVec3::ZERO, 0.0);
        assert!(guardian.pushed_by_fluid(false));
        let drowned = Mob::new(MobKind::Drowned, DVec3::ZERO, 0.0);
        assert!(drowned.pushed_by_fluid(false) && !drowned.pushed_by_fluid(true));
        // Guardians (their own Java tick) and land mobs (the continuous
        // water model) drift downstream; a cod doesn't.
        for kind in [MobKind::Guardian, MobKind::Cow, MobKind::Zombie] {
            let (river, pool) = (drift(kind, false, 20), drift(kind, true, 20));
            assert!(river - pool > 0.3, "{kind:?}: {river} vs {pool}");
        }
        assert!((drift(MobKind::Cod, false, 20) - drift(MobKind::Cod, true, 20)).abs() < 1e-9);
        // `CurrentAccumulator.applyTo`: 0.014 a tick along the normalised
        // flow, so a guardian's water drag of 0.9 settles it near
        // 0.014 × 0.9 / 0.1 = 0.126 blocks a tick downstream.
        let w = channel(false);
        let m = Mob::new(MobKind::Guardian, DVec3::new(-1.5, 0.5, 0.5), 0.0);
        let push = m.water_current(&w, DVec3::new(0.1, 0.0, 0.0), false);
        assert!((push.length() - 0.014).abs() < 1e-9 && push.x > 0.0, "{push}");
    }

    #[test]
    fn swimmers_settle_at_javas_water_speeds() {
        // Cod: speed eases to 0.7 (the default movement speed); 0.01 * 0.7
        // a tick against 0.9 drag is 0.063 blocks a tick.
        // Cod: speed eases to 0.7 (the default movement speed); 0.01 * 0.7
        // a tick is 0.07 blocks a tick, with the idle 0.005 rise on top.
        let cod = steady(MobKind::Cod, 0.7, 100);
        assert!((cod - 0.0702).abs() < 1e-3, "{cod}");
        // Dolphins: 1.2 * 0.02 on a normalized input, 0.24 a tick.
        let dolphin = steady(MobKind::Dolphin, 1.2, 100);
        assert!((dolphin - 0.24).abs() < 2e-3, "{dolphin}");
        // Axolotls idling in water: modifier 0.5, 0.05 on a 0.5 input.
        let axolotl = steady(MobKind::Axolotl, 0.5, 100);
        assert!((axolotl - 0.25).abs() < 2e-3, "{axolotl}");
        // Guardians: 0.1 * 0.5 a tick, plus the tail's sway.
        let g = steady(MobKind::Guardian, 0.5, 100);
        assert!((0.45..0.55).contains(&g), "{g}");
    }

    /// Slowness lowers the movement speed attribute the control reads:
    /// Slowness II takes 30% off a cod's swimming speed.
    #[test]
    fn slowness_slows_swimmers() {
        let w = ocean();
        let run = |slow: bool| {
            let mut m = Mob::new(MobKind::Cod, DVec3::new(0.5, 0.0, 0.5), 0.0);
            if slow {
                m.effects.add(crate::simulation::effects::Effect::Slowness, 1, 10_000);
            }
            m.move_ctl.speed = 0.7;
            let mut rng = Rng::new(1);
            for _ in 0..100 {
                m.move_ctl.wanted = Some(m.pos + DVec3::new(30.0, 0.0, 0.0));
                m.nav.force_not_done();
                m.java_tick(&w, None, 0.0, &mut rng);
            }
            m.vel.x / 20.0
        };
        let (fast, slow) = (run(false), run(true));
        assert!((slow / fast - 0.7).abs() < 0.01, "{fast} {slow}");
    }

    #[test]
    fn idle_fish_rise_slowly_and_drag_stops_them() {
        let w = ocean();
        let mut m = Mob::new(MobKind::Cod, DVec3::new(0.5, 0.0, 0.5), 0.0);
        m.vel = DVec3::new(2.0, 0.0, 0.0);
        let mut rng = Rng::new(1);
        for _ in 0..100 {
            m.java_tick(&w, None, 0.0, &mut rng);
        }
        // Java drops motion under 0.003 before the eye's 0.005 lift, so an
        // idle fish rises 0.005 a tick until its eye leaves the water.
        assert!((m.pos.y - 0.5).abs() < 1e-6, "{}", m.pos.y);
        assert_eq!(m.vel.x, 0.0);
        // 2 blocks a second is 0.1 a tick; 0.9 drag sums to under a block.
        assert!(m.pos.x < 1.5);
    }

    #[test]
    fn fish_flop_on_land_and_squid_fall_straight() {
        let w = Grid::flat(-1);
        let mut f = Mob::new(MobKind::Cod, DVec3::new(0.5, 0.0, 0.5), 0.0);
        f.on_ground = true;
        let mut rng = Rng::new(3);
        f.java_tick(&w, None, 0.0, &mut rng);
        // 0.4 up, then gravity and drag: (0.4 - 0.08) * 0.98.
        assert!((f.vel.y / 20.0 - 0.3136).abs() < 1e-9);
        let mut s = Mob::new(MobKind::Squid, DVec3::new(0.5, 5.0, 0.5), 0.0);
        s.vel = DVec3::new(3.0, 0.0, 0.0);
        s.java_tick(&w, None, 0.0, &mut rng);
        assert_eq!(s.vel.x, 0.0);
        assert!((s.vel.y / 20.0 + 0.0784).abs() < 1e-9);
    }

    #[test]
    fn dolphins_turn_ten_degrees_a_tick() {
        let w = ocean();
        let mut m = Mob::new(MobKind::Dolphin, DVec3::new(0.5, 0.0, 0.5), 0.0);
        m.move_ctl.speed = 1.2;
        let start = m.yrot();
        m.move_ctl.wanted = Some(m.pos + DVec3::new(0.0, 0.0, -20.0));
        m.nav.force_not_done();
        m.java_tick(&w, None, 0.0, &mut Rng::new(1));
        assert!((wrap_degrees(m.yrot() - start).abs() - 10.0).abs() < 1e-3);
    }

    #[test]
    fn ghasts_drift_toward_their_float_target_without_gravity() {
        let w = Grid::flat(-64);
        let mut m = Mob::new(MobKind::Ghast, DVec3::new(0.5, 80.0, 0.5), 0.0);
        let mut rng = Rng::new(9);
        m.move_ctl.wanted = Some(m.pos + DVec3::new(20.0, 0.0, 0.0));
        let start = m.pos;
        for _ in 0..60 {
            m.java_tick(&w, None, 0.0, &mut rng);
        }
        assert!(m.pos.x > start.x + 3.0);
        assert!((m.pos.y - start.y).abs() < 1e-9);
        // About one 0.1 push every four ticks against 0.91 drag.
        assert!(m.vel.length() / 20.0 < 0.35);
    }

    #[test]
    fn falling_blazes_hover_and_lift_toward_a_target_above() {
        let w = Grid::flat(-64);
        let mut m = Mob::new(MobKind::Blaze, DVec3::new(0.5, 80.0, 0.5), 0.0);
        let mut rng = Rng::new(9);
        for _ in 0..80 {
            m.java_tick(&w, None, 0.0, &mut rng);
        }
        // (0.6 v - 0.08) * 0.98 settles at -0.0784 / 0.412 blocks a tick.
        assert!((m.vel.y / 20.0 + 0.0784 / 0.412).abs() < 1e-3, "{}", m.vel.y / 20.0);
        m.lift = true;
        for _ in 0..80 {
            m.java_tick(&w, None, 0.0, &mut rng);
        }
        // (0.7 v + 0.01) * 0.98 settles at 0.0098 / 0.314.
        assert!((m.vel.y / 20.0 - 0.0098 / 0.314).abs() < 1e-3, "{}", m.vel.y / 20.0);
    }

    /// v1.0 gap Track 3b: a land mob's current builds up as Java's does:
    /// it moves by the motion the current built so far plus this tick's
    /// push (0.014), and keeps 0.8 of that, toward 5 × 0.014 a tick.
    #[test]
    fn currents_start_up_tick_by_tick_for_land_mobs() {
        let w = channel(false);
        let mut m = Mob::new(MobKind::Zombie, DVec3::new(-1.5, 0.0, 0.5), 0.0);
        m.on_ground = true;
        let (p, drag) = (0.014, f64::from(0.8_f32));
        let mut c = 0.0;
        for tick in 0..4 {
            let x = m.pos.x;
            m.physics_step(TICK, &w, None, 0.0);
            assert!((m.pos.x - x - (c + p)).abs() < 1e-6, "tick {tick}: {} vs {}", m.pos.x - x, c + p);
            c = (c + p) * drag;
        }
        // Lava pushes 0.0023 a tick (0.007 in the Nether) under its 0.5
        // drag: a steady 2 × push. `CurrentAccumulator.applyTo` raises a
        // push under 0.0045 to 0.0045 while the mob is nearly still (both
        // horizontal motions under 0.003), as the Overworld's is at first.
        let mut w = Grid::flat(0);
        for (x, b) in [(-4, Block::LAVA), (-3, Block(38)), (-2, Block(39)), (-1, Block(40))] {
            for z in -3..=3 {
                w.set(IVec3::new(x, 0, z), b);
            }
        }
        for (fast, first, second) in [(false, 0.0045, 0.0045 * 1.5), (true, 0.007, 0.007 * 1.5)] {
            let mut m = Mob::new(MobKind::Zombie, DVec3::new(-2.5, 0.0, 0.5), 0.0);
            m.on_ground = true;
            m.fast_lava = fast;
            let x = m.pos.x;
            m.physics_step(TICK, &w, None, 0.0);
            assert!((m.pos.x - x - first).abs() < 1e-6, "{fast}: {}", m.pos.x - x);
            let x = m.pos.x;
            m.physics_step(TICK, &w, None, 0.0);
            assert!((m.pos.x - x - second).abs() < 1e-6, "{fast}: {}", m.pos.x - x);
        }
    }

    /// v1.0 gap Track 3b: `AbstractHorse.onClimbable` is false: a horse
    /// in twisting vines against a wall doesn't climb them; a pig does.
    #[test]
    fn horses_never_climb() {
        let mut w = Grid::flat(0);
        w.set(IVec3::new(0, 0, 0), crate::world::nether_biome_blocks::TWISTING_VINES_PLANT);
        for y in 0..4 {
            w.set(IVec3::new(1, y, 0), Block::STONE);
        }
        for (kind, x, climbs) in [(MobKind::Pig, 0.5, true), (MobKind::Horse, 0.3, false)] {
            let mut m = Mob::new(kind, DVec3::new(x, 0.0, 0.5), 0.0);
            m.on_ground = true;
            // `handleOnClimbable`'s 0.2 a tick up (4 blocks a second).
            let mut lift: f64 = 0.0;
            for _ in 0..20 {
                m.physics_step(TICK, &w, Some(DVec3::X), 2.0);
                lift = lift.max(m.vel.y);
            }
            assert_eq!(lift >= 4.0, climbs, "{kind:?}: {lift}");
        }
    }
}
