//! v1.2 Track 3 (MOB-02a, MOB-02c, PLY-05a): Java 26.3's ground movement
//! for walking mobs, one 50 ms tick at a time with `deltaMovement` in
//! blocks a tick (`Mob::vel` holds it times 20).
//!
//! Each tick runs, in Java's order:
//!
//! - `LivingEntity.aiStep`'s start: `noJumpDelay` counts down and motion
//!   under 0.003 on an axis stops.
//! - `MoveControl.tick` (`MOVE_TO`, `JUMPING` and `WAIT`): navigation's
//!   wanted position (`PathNavigation.tick` calls `setWantedPosition` every
//!   tick it has a path; see [`Mob::set_ground_wanted`]) turns the body at
//!   most 90 degrees (`rotlerp`), sets `getSpeed()` and `zza` to the
//!   movement speed times the goal's modifier, and asks `JumpControl` for a
//!   jump when the wanted position is more than `maxUpStep` up within the
//!   body's width, or the mob stands inside a block's collision (not a door
//!   or fence). `JUMPING` keeps the speed until the mob lands.
//! - `aiStep`'s jump: `jumpFromGround` (`JUMP_STRENGTH` times the block's
//!   jump factor, plus Jump Boost) on the ground when `noJumpDelay` is 0,
//!   which then waits 10 ticks; a tick without the jump clears it. A
//!   strider in deep lava rises 0.04 instead (`jumpInLiquid`).
//! - `travel` → `travelInAir`: `moveRelative` by
//!   `getFrictionInfluencedSpeed` (on the ground the speed times
//!   `0.21600002 / f³`, in the air 0.02), `handleOnClimbable`'s clamps,
//!   `Entity.move` (Java's collision with the step-up candidates, the
//!   collided axes stopped or bounced, the block speed factor), the 0.2
//!   climb on ladders, spider walls and powder snow, then gravity (or
//!   Levitation) and the drag: `f × 0.91` across, 0.98 up and down.
//! - `stepOn` (a slime block slows a walk) and the kind's `aiStep` extras:
//!   a falling chicken's flaps, `Strider.floatStrider`.
//!
//! Walkers in water or lava (other than a strider on lava) keep the older
//! fluid movement in `physics_step`; see the v1.2 Track 3 record.
use glam::{DVec3, IVec3};

use super::{Mob, MobKind, swim};
use crate::entity::{MobWorld, path};
use crate::physics::{self, BlockSource, Collider};
use crate::player::travel::{bounciness, friction, jump_factor};
use crate::world::block::{Block, Shaped};

/// `Attributes.GRAVITY`.
const GRAVITY: f64 = 0.08;
/// `Attributes.JUMP_STRENGTH`'s default.
const JUMP_STRENGTH: f32 = 0.42;
/// `MoveControl.MIN_SPEED_SQR` (a float widened).
const MIN_SPEED_SQR: f64 = 2.500_000_3e-7_f32 as f64;
/// `LivingEntity.noJumpDelay` after a jump.
const JUMP_DELAY: u8 = 10;

/// `MoveControl.Operation` (`STRAFE` is the skeletons' own steering).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Operation {
    #[default]
    Wait,
    MoveTo,
    Jumping,
}

/// A walker's `MoveControl`, `JumpControl` and the `Entity` state Java
/// keeps between ticks. Never saved: Java plans again after a reload, and
/// the motion itself is the mob's saved velocity.
#[derive(Clone, Debug, Default)]
pub(crate) struct Ground {
    pub op: Operation,
    /// `wantedX`, `wantedY`, `wantedZ`.
    pub wanted: DVec3,
    /// Set by navigation this tick (`setWantedPosition`).
    fresh: bool,
    /// The last `speedModifier × MOVEMENT_SPEED` (`JUMPING` keeps it).
    speed: f32,
    /// Java's `yRot` in degrees, kept as Java's float while the game's
    /// radians yaw (`seen`) hasn't been turned by anything else.
    yrot: Option<(f32, f32)>,
    /// `LivingEntity.noJumpDelay`.
    pub no_jump_delay: u8,
    /// `horizontalCollision` from the last move (a spider's `isClimbing`).
    horizontal_collision: bool,
    /// `wasInPowderSnow` / `isInPowderSnow`.
    in_powder_snow: bool,
    /// `mainSupportingBlockPos`.
    supporting: Option<IVec3>,
    colliders: Vec<Collider>,
}

impl MobKind {
    /// Kinds that walk with [`Mob::ground_tick`] when nothing else moves
    /// them (out of water and lava, not steered, not riding). Swimmers,
    /// flyers, hoppers and the kinds with their own move controls keep
    /// theirs.
    pub(crate) fn walks_on_ground(self) -> bool {
        use MobKind as K;
        !self.is_aquatic()
            && !self.is_cube()
            && !matches!(
                self,
                K::Ghast
                    | K::HappyGhast
                    | K::Vex
                    | K::Bee
                    | K::Allay
                    | K::Parrot
                    | K::Bat
                    | K::Phantom
                    | K::Blaze
                    | K::Wither
                    | K::Breeze
                    | K::Rabbit
                    | K::Frog
                    | K::Turtle
                    | K::Axolotl
                    | K::Drowned
                    | K::Shulker
                    | K::Nautilus
                    | K::ZombieNautilus
                    | K::SulfurCube
            )
    }
}

impl Mob {
    /// Whether this tick moves by [`Mob::ground_tick`]: a walker out of
    /// water and lava, or a strider in lava it stands on.
    pub(crate) fn ground_moves<W: BlockSource + ?Sized>(&self, world: &W) -> bool {
        self.kind.walks_on_ground()
            && self.riding.is_none()
            && !self.mount.as_ref().is_some_and(|s| s.controlled())
            && !self.touching_water(world)
            && (self.kind == MobKind::Strider || !self.touching_lava(world))
    }

    /// `PathNavigation.tick`'s `setWantedPosition` for a walker.
    pub(crate) fn set_ground_wanted(&mut self, wanted: DVec3) {
        let g = &mut self.move_ctl.ground;
        g.wanted = wanted;
        g.fresh = true;
        if g.op != Operation::Jumping {
            g.op = Operation::MoveTo;
        }
    }

    /// `(float) (speedModifier × MOVEMENT_SPEED)` for a ground speed in
    /// blocks a second (see [`path::ground_speed`]): Speed, Slowness, a
    /// cold strider's `SUFFOCATING_MODIFIER` and Soul Speed's bonus are
    /// attribute modifiers, so they scale this speed.
    fn ground_speed_attribute(&self, speed: f64) -> f32 {
        let base = super::goals::movement_speed(self.kind);
        let soul = if base > 0.0 { (base + f64::from(self.soul.speed_add())) / base } else { 1.0 };
        (path::java_speed(speed) * self.effects.speed_factor() * self.speed_factor() * soul) as f32
    }

    /// Java's `yRot`, kept exact between ticks while nothing else turned
    /// the mob.
    pub(crate) fn java_yrot(&self) -> f32 {
        match self.move_ctl.ground.yrot {
            Some((yrot, seen)) if seen == self.yaw => yrot,
            _ => self.yrot(),
        }
    }

    /// Turn the mob to Java's `yRot`, remembering the exact float.
    pub(crate) fn put_java_yrot(&mut self, yrot: f32) {
        if yrot != self.java_yrot() {
            self.set_yrot(yrot);
        }
        self.move_ctl.ground.yrot = Some((yrot, self.yaw));
    }

    /// One Java tick of a walker's movement. `wish` and `speed` are this
    /// tick's steering from the mob's goals (blocks a second); a wish that
    /// didn't come from navigation is a wanted position one block along it.
    /// With `strafe` the mob keeps facing where its goal turned it and
    /// steps along `wish` sideways and back (`MoveControl`'s `STRAFE`, the
    /// strafe's `zza` and `xxa` taken from the wish).
    pub(crate) fn ground_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        wish: Option<DVec3>,
        speed: f64,
        strafe: bool,
    ) {
        // A current carried out of water joins the motion.
        if self.current != DVec3::ZERO {
            let _ = self.fluid_current_flow(world, swim::TICK);
        }
        let from_y = self.pos.y;
        let alive = self.alive();
        self.in_water = false;
        let mut dm = self.vel * swim::TICK;
        let mut yrot = self.java_yrot();
        let mut g = std::mem::take(&mut self.move_ctl.ground);
        g.no_jump_delay = g.no_jump_delay.saturating_sub(1);
        for v in [&mut dm.x, &mut dm.y, &mut dm.z] {
            if v.abs() < 0.003 {
                *v = 0.0;
            }
        }
        // `serverAiStep`: the move control, then `JumpControl.tick`.
        let speed = self.ground_speed_attribute(speed);
        let mut xxa = 0.0_f32;
        let (zza, move_jump) = match wish.filter(|_| alive && strafe) {
            Some(dir) => {
                // `STRAFE`: no turn; forward is (-sin, cos), left (cos, sin).
                g.op = Operation::Wait;
                g.fresh = false;
                g.speed = speed;
                let radians = f64::from(yrot * crate::knockback::DEGREES_TO_RADIANS);
                let (sin, cos) =
                    (f64::from(crate::knockback::mth_sin(radians)), f64::from(crate::knockback::mth_cos(radians)));
                let flat = DVec3::new(dir.x, 0.0, dir.z).normalize_or_zero();
                xxa = (flat.x * cos + flat.z * sin) as f32;
                ((flat.z * cos - flat.x * sin) as f32, false)
            }
            None if alive => self.ground_move_control(world, &mut g, &mut yrot, wish, speed),
            None => (0.0, false),
        };
        let input = DVec3::new(f64::from(xxa), 0.0, f64::from(zza));
        let jumping = alive && (std::mem::take(&mut self.jump) || move_jump);
        if !alive {
            g.op = Operation::Wait;
            self.jump = false;
        }
        // `aiStep`'s jump.
        if jumping {
            let lava = self.touching_lava(world);
            let shallow = !lava || self.fluid_contact(world, false).lava_height <= self.fluid_jump_threshold();
            if lava && !(self.on_ground && shallow) {
                dm.y += f64::from(0.04_f32);
            } else if self.on_ground && g.no_jump_delay == 0 {
                self.jump_from_ground(world, &g, &mut dm);
                g.no_jump_delay = JUMP_DELAY;
            }
        } else {
            g.no_jump_delay = 0;
        }
        // `travel`.
        let effects_reset =
            self.effects.has(crate::simulation::effects::Effect::SlowFalling) || self.effects.levitation().is_some();
        if effects_reset {
            self.restore_fall_distance(0.0);
        }
        let landed = self.ground_travel(world, &mut g, yrot, input, jumping, &mut dm);
        // `applyEffectsFromBlocks`: `SlimeBlock.stepOn`.
        if self.on_ground
            && world.block((self.pos - DVec3::Y * 0.2).floor().as_ivec3())
                == Some(crate::world::stone_blocks::SLIME_BLOCK)
        {
            let y = dm.y.abs();
            if y < 0.1 {
                let factor = 0.4 + y * 0.2;
                dm.x *= factor;
                dm.z *= factor;
            }
        }
        // `Chicken.aiStep`: a falling chicken flaps.
        if self.kind == MobKind::Chicken && !self.on_ground && dm.y < 0.0 {
            dm.y *= 0.6;
        }
        // `Strider.tick`'s `floatStrider` after the entity tick.
        if self.kind == MobKind::Strider && self.touching_lava(world) {
            let cell = self.pos.floor().as_ivec3();
            let lava_above = world.block(cell + IVec3::Y).is_some_and(Block::is_lava);
            if self.pos.y > cell.y as f64 + 0.5 - f64::from(1.0e-5_f32) && !lava_above {
                self.on_ground = true;
            } else {
                dm = dm * 0.5 + DVec3::new(0.0, 0.05, 0.0);
            }
        }
        self.move_ctl.ground = g;
        self.put_java_yrot(yrot);
        self.vel = dm / swim::TICK;
        let below = world.block(super::super::item::below_pos(self.pos));
        self.fall_bookkeeping(world, from_y, landed, below);
        self.mount_landing(from_y, landed, below);
        self.on_ground = landed || self.on_ground;
    }

    /// `MoveControl.tick` for a walker; returns `zza` and whether it asked
    /// `JumpControl` for a jump.
    fn ground_move_control<W: BlockSource + ?Sized>(
        &mut self,
        world: &W,
        g: &mut Ground,
        yrot: &mut f32,
        wish: Option<DVec3>,
        speed: f32,
    ) -> (f32, bool) {
        let mut steered = None;
        match wish {
            None => {
                if g.op == Operation::MoveTo {
                    g.op = Operation::Wait;
                }
            }
            Some(dir) => {
                if !g.fresh {
                    // A goal steering without navigation: one block along.
                    let flat = DVec3::new(dir.x, 0.0, dir.z).normalize_or_zero();
                    steered = Some(flat);
                    g.wanted = self.pos + flat;
                    if g.op != Operation::Jumping {
                        g.op = Operation::MoveTo;
                    }
                }
                g.speed = speed;
            }
        }
        g.fresh = false;
        match g.op {
            Operation::MoveTo => {
                g.op = Operation::Wait;
                let d = g.wanted - self.pos;
                if d.length_squared() < MIN_SPEED_SQR {
                    return (0.0, false);
                }
                // `(float) (Mth.atan2(zd, xd) * 180.0F / (float) Math.PI) - 90.0F`,
                // Java's table arctangent.
                let atan = crate::entity::dragon::mth_atan2(d.z, d.x);
                let target = (atan * 180.0 / f64::from(std::f32::consts::PI)) as f32 - 90.0;
                *yrot = swim::rotlerp(*yrot, target, 90.0);
                let cell = self.pos.floor().as_ivec3();
                let inside = world.block(cell).is_some_and(|b| {
                    !b.is_door()
                        && !matches!(b.shaped(), Some(Shaped::Fence))
                        && physics::collision_top(world, cell).is_some_and(|top| self.pos.y < cell.y as f64 + top)
                });
                let width = (self.shape().half_width * 2.0) as f32;
                let step = self.ground_step_height() as f32;
                // A goal that steers without a path has no node to jump
                // for; it keeps VoxelCraft's jump onto a one-block ledge it
                // walked into (see the v1.2 Track 3 record).
                let ledge = steered.is_some_and(|dir| self.on_ground && self.blocked && self.can_step_up(world, dir));
                let jump =
                    d.y > f64::from(step) && d.x * d.x + d.z * d.z < f64::from(width.max(1.0)) || inside || ledge;
                if jump {
                    g.op = Operation::Jumping;
                }
                (g.speed, jump)
            }
            Operation::Jumping => {
                if self.on_ground || self.touching_lava(world) {
                    g.op = Operation::Wait;
                }
                (if wish.is_some() { g.speed } else { 0.0 }, false)
            }
            Operation::Wait => (0.0, false),
        }
    }

    /// `maxUpStep` for a walker (`STEP_HEIGHT`).
    fn ground_step_height(&self) -> f64 {
        if matches!(self.kind, MobKind::CopperGolem | MobKind::Ravager) { 1.0 } else { self.step_height() }
    }

    /// `LivingEntity.jumpFromGround`.
    fn jump_from_ground<W: BlockSource + ?Sized>(&self, world: &W, g: &Ground, dm: &mut DVec3) {
        let strength = match &self.mount {
            Some(s) if super::super::mounts::equine(self.kind) => s.jump as f32,
            _ => JUMP_STRENGTH,
        };
        let boost = 0.1 * self.effects.jump_boost() as f32;
        let power = strength * self.block_jump_factor(world, g) + boost;
        if power <= 1.0e-5 {
            return;
        }
        dm.y = dm.y.max(f64::from(power));
    }

    /// `Entity.getOnPos(offset)`.
    fn on_pos<W: BlockSource + ?Sized>(&self, world: &W, g: &Ground, offset: f32) -> IVec3 {
        let y = (self.pos.y - f64::from(offset)).floor() as i32;
        match g.supporting {
            Some(s) => {
                let keep = world.block(s).and_then(Block::shaped).is_some_and(|shape| {
                    matches!(shape, Shaped::Wall | Shaped::Gate { .. }) || (offset <= 0.5 && shape == Shaped::Fence)
                });
                if keep { s } else { IVec3::new(s.x, y, s.z) }
            }
            None => IVec3::new(self.pos.x.floor() as i32, y, self.pos.z.floor() as i32),
        }
    }

    /// `Entity.getBlockJumpFactor`.
    fn block_jump_factor<W: BlockSource + ?Sized>(&self, world: &W, g: &Ground) -> f32 {
        let here = jump_factor(world.block(self.pos.floor().as_ivec3()));
        if here == 1.0 { jump_factor(world.block(self.on_pos(world, g, 0.500001))) } else { here }
    }

    /// `LivingEntity.getBlockSpeedFactor`: the feet's block, or the one
    /// below it (water passes nothing down), lerped toward 1 by an active
    /// Soul Speed's `MOVEMENT_EFFICIENCY`.
    fn ground_speed_factor<W: BlockSource + ?Sized>(&self, world: &W, g: &Ground) -> f32 {
        if self.soul.active {
            return 1.0;
        }
        let at = world.block(self.pos.floor().as_ivec3());
        let here = crate::player::travel::speed_factor(at);
        if at.is_some_and(Block::is_water) || here != 1.0 {
            here
        } else {
            crate::player::travel::speed_factor(world.block(self.on_pos(world, g, 0.500001)))
        }
    }

    /// `LivingEntity.travel` → `travelInAir`. Returns whether the move
    /// landed (`verticalCollisionBelow`).
    fn ground_travel<W: BlockSource + ?Sized>(
        &mut self,
        world: &W,
        g: &mut Ground,
        yrot: f32,
        input: DVec3,
        jumping: bool,
        dm: &mut DVec3,
    ) -> bool {
        let block_friction =
            if self.on_ground { friction(world.block(self.on_pos(world, g, 0.500001))) } else { 1.0_f32 };
        // `getFrictionInfluencedSpeed`.
        let speed = if self.on_ground {
            let s = g.speed;
            if f64::from(block_friction) > 0.6 {
                s * (0.21600002_f32 / (block_friction * block_friction * block_friction))
            } else {
                s
            }
        } else {
            0.02_f32
        };
        move_relative(dm, speed, input, yrot);
        // `onClimbable`: a spider's is `isClimbing`, the wall it met last
        // tick (`Spider.tick`), in place of ladders and vines.
        let spider = matches!(self.kind, MobKind::Spider | MobKind::CaveSpider);
        let climbing = g.horizontal_collision;
        let climbable = |m: &Self| if spider { climbing } else { m.on_climbable(world) };
        // `handleOnClimbable`.
        if climbable(self) {
            self.restore_fall_distance(0.0);
            let max = f64::from(0.15_f32);
            *dm = DVec3::new(dm.x.clamp(-max, max), dm.y.max(-max), dm.z.clamp(-max, max));
        }
        let was_in_powder_snow = g.in_powder_snow;
        let landed = self.ground_move(world, g, dm);
        let mut movement = *dm;
        if (g.horizontal_collision || jumping) && (climbable(self) || was_in_powder_snow && self.walks_on_powder_snow())
        {
            movement.y = 0.2;
        }
        // R11c: `ClimbOnTopOfPowderSnowGoal`'s flag is Java's jump here.
        self.goals.climb_snow = false;
        g.in_powder_snow = self.walks_on_powder_snow()
            && physics::touches_block(world, self.pos, self.shape(), |b| b == crate::world::scaffolding::POWDER_SNOW);
        let y = match self.effects.levitation() {
            Some(amplifier) => movement.y + (0.05 * (f64::from(amplifier) + 1.0) - movement.y) * 0.2,
            None => movement.y - self.effective_gravity(*dm),
        };
        if self.goat_long_jumping() {
            // `setDiscardFriction(true)`.
            *dm = DVec3::new(movement.x, y, movement.z);
        } else {
            let f = f64::from(block_friction * 0.91_f32);
            *dm = DVec3::new(movement.x * f, y * f64::from(0.98_f32), movement.z * f);
        }
        landed
    }

    /// `LivingEntity.getEffectiveGravity`: Slow Falling caps a fall's
    /// gravity at 0.01.
    fn effective_gravity(&self, dm: DVec3) -> f64 {
        if dm.y <= 0.0 && self.effects.has(crate::simulation::effects::Effect::SlowFalling) {
            GRAVITY.min(0.01)
        } else {
            GRAVITY
        }
    }

    /// `Entity.move(SELF, dm)`: a cobweb's hold, Java's collision and
    /// step-up, the collided axes stopped (or bounced by slime and beds)
    /// and the block speed factor. Returns whether it landed.
    fn ground_move<W: BlockSource + ?Sized>(&mut self, world: &W, g: &mut Ground, dm: &mut DVec3) -> bool {
        let mut delta = *dm;
        // `makeStuckInBlock` in a cobweb (v1.0 Track 5).
        if let Some(hold) = self.web_hold(world) {
            delta *= hold;
            *dm = DVec3::ZERO;
            self.restore_fall_distance(0.0);
        }
        let movement = self.ground_collide(world, g, delta);
        let moved = movement.length_squared();
        if moved > 1.0e-7 || delta.length_squared() - moved < 1.0e-7 {
            self.pos += movement;
        }
        let x_collision = (delta.x - movement.x).abs() >= f64::from(1.0e-5_f32);
        let z_collision = (delta.z - movement.z).abs() >= f64::from(1.0e-5_f32);
        g.horizontal_collision = x_collision || z_collision;
        let vertical = delta.y != movement.y;
        let below = vertical && delta.y < 0.0;
        self.on_ground = below;
        self.blocked = g.horizontal_collision;
        self.supporting_block(world, g, below, movement);
        if (delta.y.abs() > 0.0 && vertical) || g.horizontal_collision {
            let effect = world.block(self.on_pos(world, g, 0.2));
            self.restitute(effect, x_collision, z_collision, vertical, below, movement, dm);
        }
        let factor = f64::from(self.ground_speed_factor(world, g));
        dm.x *= factor;
        dm.z *= factor;
        below
    }

    /// `Entity.restituteMovementAfterCollisions` for a living entity.
    #[allow(clippy::too_many_arguments)]
    fn restitute(
        &mut self,
        effect: Option<Block>,
        x_collision: bool,
        z_collision: bool,
        vertical: bool,
        below: bool,
        movement: DVec3,
        dm: &mut DVec3,
    ) {
        let current = *dm;
        let mut after = current;
        if x_collision {
            after.x = -current.x * 0.0;
        }
        if z_collision {
            after.z = -current.z * 0.0;
        }
        let mut restitution = 0.0;
        if vertical {
            let gravity = self.effective_gravity(current);
            if below && -current.y > gravity && effect != Some(Block::HONEY_BLOCK) {
                restitution = bounciness(effect);
            }
            let (compensation, drag) = if restitution > 0.0 {
                let portion = movement.y / current.y;
                (portion * gravity, 1.0 + (f64::from(0.98_f32) - 1.0) * portion)
            } else {
                (0.0, 1.0)
            };
            after.y = (compensation - current.y) * drag * restitution;
        }
        *dm = after;
        if restitution > 0.0 {
            self.bounces = self.bounces.wrapping_add(1);
            // R16c: `ShelfMushroomBlock.bounceOn` for a living mob.
            if effect.is_some_and(|b| crate::world::gen5_blocks::shelf_of(b).is_some()) {
                self.cry_after = Some(super::MobSound::Event(crate::event_cues::Cue::ShelfMushroomBounce));
            }
        }
    }

    /// `Entity.checkSupportingBlock`: the block under the feet nearest the
    /// body's centre, found while on the ground.
    fn supporting_block<W: BlockSource + ?Sized>(&self, world: &W, g: &mut Ground, on_ground: bool, movement: DVec3) {
        if !on_ground {
            g.supporting = None;
            return;
        }
        let (min, max) = self.shape().aabb(self.pos);
        let context = self.collision_context();
        let pos = self.pos;
        let test = |offset: DVec3, colliders: &mut Vec<Collider>| {
            let tmin = DVec3::new(min.x, min.y - 1.0e-6, min.z) + offset;
            let tmax = DVec3::new(max.x, min.y, max.z) + offset;
            physics::colliders_context(world, tmin, tmax, Some(context), colliders);
            let mut best: Option<(IVec3, f64)> = None;
            for c in colliders.iter() {
                let d = (c.cell.as_dvec3() + DVec3::splat(0.5)).distance_squared(pos);
                let later = |a: IVec3, b: IVec3| (a.y, a.z, a.x) > (b.y, b.z, b.x);
                if best.is_none_or(|(p, bd)| d < bd || (d == bd && later(c.cell, p))) {
                    best = Some((c.cell, d));
                }
            }
            best.map(|(p, _)| p)
        };
        let mut colliders = std::mem::take(&mut g.colliders);
        let mut found = test(DVec3::ZERO, &mut colliders);
        if found.is_none() {
            found = test(DVec3::new(-movement.x, 0.0, -movement.z), &mut colliders);
        }
        g.colliders = colliders;
        // A strider on lava stands on the lava's stable shape.
        if found.is_none() && self.kind == MobKind::Strider {
            found = Some((self.pos - DVec3::Y * 1.0e-6).floor().as_ivec3());
        }
        g.supporting = found;
    }

    /// The colliders the mob's move meets in `min..max`: blocks (with its
    /// collision context), a lava source's stable shape under a strider
    /// (`LiquidBlock.getCollisionShape`, `Strider.getLiquidCollisionShape`
    /// half a block tall, only with no lava above and the feet above it),
    /// and the entities it collides with.
    fn ground_colliders<W: BlockSource + ?Sized>(&self, world: &W, min: DVec3, max: DVec3, out: &mut Vec<Collider>) {
        physics::colliders_context(world, min, max, Some(self.collision_context()), out);
        if self.kind == MobKind::Strider {
            let lo = (min - DVec3::splat(physics::JAVA_EPSILON)).floor().as_ivec3();
            let hi = (max + DVec3::splat(physics::JAVA_EPSILON)).floor().as_ivec3();
            let feet = self.pos.y;
            for y in lo.y..=hi.y {
                for z in lo.z..=hi.z {
                    for x in lo.x..=hi.x {
                        let cell = IVec3::new(x, y, z);
                        if world.block(cell) == Some(Block::LAVA)
                            && !world.block(cell + IVec3::Y).is_some_and(Block::is_lava)
                            && feet > y as f64 + 0.5 - f64::from(1.0e-5_f32)
                        {
                            let bmin = cell.as_dvec3();
                            let bmax = bmin + DVec3::new(1.0, 0.5, 1.0);
                            if bmin.cmplt(max).all() && bmax.cmpgt(min).all() {
                                out.push(Collider { min: bmin, max: bmax, cell });
                            }
                        }
                    }
                }
            }
        }
        let size = max - min;
        if (size.x + size.y + size.z) / 3.0 >= 1.0e-7 {
            let (lo, hi) = (min - DVec3::splat(1.0e-7), max + DVec3::splat(1.0e-7));
            for (i, &(a, b)) in self.solid_entities.iter().enumerate() {
                if a.cmplt(hi).all() && b.cmpgt(lo).all() {
                    out.push(Collider { min: a, max: b, cell: IVec3::new(i32::MIN, i32::MIN + i as i32, i32::MIN) });
                }
            }
        }
    }

    /// `Entity.collide`: block and entity collisions, then the lowest step
    /// up to `maxUpStep` that carries the move further, from the ground or
    /// on landing.
    fn ground_collide<W: BlockSource + ?Sized>(&self, world: &W, g: &mut Ground, delta: DVec3) -> DVec3 {
        let (min, max) = self.shape().aabb(self.pos);
        let mut colliders = std::mem::take(&mut g.colliders);
        let step = if delta.length_squared() == 0.0 {
            delta
        } else {
            let (qmin, qmax) = expand_towards(min, max, delta);
            self.ground_colliders(world, qmin, qmax, &mut colliders);
            physics::collide_with(&colliders, min, max, delta)
        };
        let mut result = step;
        let (xc, yc, zc) = (delta.x != step.x, delta.y != step.y, delta.z != step.z);
        let landed = yc && delta.y < 0.0;
        let max_up = self.ground_step_height() as f32;
        if max_up > 0.0 && (landed || self.on_ground) && (xc || zc) {
            let lift = if landed { DVec3::new(0.0, step.y, 0.0) } else { DVec3::ZERO };
            let (gmin, gmax) = (min + lift, max + lift);
            let (mut smin, smax) = expand_towards(gmin, gmax, DVec3::new(delta.x, f64::from(max_up), delta.z));
            if !landed {
                smin.y += -f64::from(1.0e-5_f32);
            }
            self.ground_colliders(world, smin, smax, &mut colliders);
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
                    if relative > max_up {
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
                let up = physics::collide_with(&colliders, gmin, gmax, DVec3::new(delta.x, f64::from(height), delta.z));
                if gained(up) > gained(step) {
                    result = up - DVec3::new(0.0, min.y - gmin.y, 0.0);
                    break;
                }
            }
        }
        g.colliders = colliders;
        result
    }
}

fn expand_towards(min: DVec3, max: DVec3, v: DVec3) -> (DVec3, DVec3) {
    (min + v.min(DVec3::ZERO), max + v.max(DVec3::ZERO))
}

/// `Entity.moveRelative` with `getInputVector`: Java's float yaw and its
/// sine table.
pub(crate) fn move_relative(dm: &mut DVec3, speed: f32, input: DVec3, yrot: f32) {
    let length = input.length_squared();
    if length < 1.0e-7 {
        return;
    }
    let movement = if length > 1.0 { input.normalize() } else { input } * f64::from(speed);
    let radians = f64::from(yrot * crate::knockback::DEGREES_TO_RADIANS);
    let (sin, cos) = (f64::from(crate::knockback::mth_sin(radians)), f64::from(crate::knockback::mth_cos(radians)));
    *dm += DVec3::new(movement.x * cos - movement.z * sin, movement.y, movement.z * cos + movement.x * sin);
}

#[cfg(test)]
mod tests;
