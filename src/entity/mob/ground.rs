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

/// `MoveControl.Operation`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Operation {
    #[default]
    Wait,
    MoveTo,
    Strafe {
        forwards: f32,
        right: f32,
    },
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
    pub(in crate::entity) speed: f32,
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

impl Ground {
    /// v1.14 Track 5: what a passenger's goals asked of its move control,
    /// for the mount it drives (`mob::steering`).
    pub(super) fn take_orders(&mut self) -> (Operation, DVec3, bool) {
        (std::mem::take(&mut self.op), self.wanted, std::mem::take(&mut self.fresh))
    }

    /// The same orders, to this mount's move control. A jump under way ends
    /// by itself (`Operation::Jumping`), as when navigation asks.
    pub(super) fn give_orders(&mut self, op: Operation, wanted: DVec3, fresh: bool) {
        if fresh {
            self.wanted = wanted;
            self.fresh = true;
        }
        if op != Operation::Wait && self.op != Operation::Jumping {
            self.op = op;
        }
    }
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
    /// Whether this tick moves by [`Mob::ground_tick`]: any walker that
    /// isn't riding or steered by a passenger (in air, water and lava).
    pub(crate) fn ground_moves<W: BlockSource + ?Sized>(&self, _world: &W) -> bool {
        self.kind.walks_on_ground() && self.riding.is_none() && !self.mount.as_ref().is_some_and(|s| s.controlled())
    }

    /// `MoveControl.strafe(forwards, right)` for a strafing walker.
    pub(crate) fn set_ground_strafe(&mut self, forwards: f32, right: f32) {
        self.move_ctl.ground.op = Operation::Strafe { forwards, right };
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
    /// attribute modifiers, so they scale this speed, as a changed
    /// `movement_speed` does (v1.13 Track 3, `mob::speed`).
    fn ground_speed_attribute(&self, speed: f64) -> f32 {
        let own = self.based_speed_factor();
        (path::java_speed(speed) * self.effects.speed_factor() * self.speed_factor() * own) as f32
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
        let in_water = self.touching_water(world);
        let in_lava = self.touching_lava(world);
        let pushed = self.pushed_by_fluid(false);
        let contact = if in_water || in_lava { Some(self.fluid_contact(world, pushed)) } else { None };
        let from_y = self.pos.y;
        let alive = self.alive();
        self.in_water = in_water;
        if in_water {
            self.restore_fall_distance(0.0);
        }
        let mut dm = self.vel * swim::TICK;
        // Fold any carried current from a non-ground step, then add this
        // tick's `Entity.updateFluidInteraction` push.
        if self.current != DVec3::ZERO {
            dm += std::mem::take(&mut self.current);
        }
        if let Some(c) = &contact
            && pushed
        {
            dm += c.entity_current_impulse(dm, self.fast_lava);
        }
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
        let (zza, move_jump) = match g.op {
            Operation::Strafe { forwards, right } if alive => {
                // `MoveControl.tick` (`STRAFE`): quarter movement speed,
                // `isWalkable` fallback to `(1, 0)` when the side step is
                // blocked or drops off.
                g.op = Operation::Wait;
                g.fresh = false;
                let base = super::goals::movement_speed(self.kind);
                let own = self.based_speed_factor();
                let speed_mod = (0.25 * base * self.effects.speed_factor() * self.speed_factor() * own) as f32;
                let mut f = forwards;
                let mut r = right;
                let mut len = (f * f + r * r).sqrt();
                if len < 1.0 {
                    len = 1.0;
                }
                let scale = speed_mod / len;
                let radians = f64::from(yrot * crate::knockback::DEGREES_TO_RADIANS);
                let (sin, cos) = (crate::knockback::mth_sin(radians), crate::knockback::mth_cos(radians));
                let dx = (f * scale) * cos - (r * scale) * sin;
                let dz = (r * scale) * cos + (f * scale) * sin;
                if !self.strafe_walkable(world, f64::from(dx), f64::from(dz)) {
                    f = 1.0;
                    r = 0.0;
                }
                g.speed = speed_mod;
                xxa = r;
                (f, false)
            }
            _ => match wish.filter(|_| alive && strafe) {
                Some(dir) => {
                    // Fallback strafe when `face` was set without `set_ground_strafe`.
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
                None if alive => self.ground_move_control(world, &mut g, &mut yrot, wish, speed, in_water || in_lava),
                None => (0.0, false),
            },
        };
        let input = DVec3::new(f64::from(xxa), 0.0, f64::from(zza));
        let jumping = alive && (std::mem::take(&mut self.jump) || move_jump);
        if !alive {
            g.op = Operation::Wait;
            self.jump = false;
        }
        // `aiStep`'s jump (`jumpInLiquid` in deep water/lava or off ground,
        // else `jumpFromGround`).
        if jumping {
            let threshold = self.fluid_jump_threshold();
            let water_h = contact.as_ref().map_or(0.0, |c| c.water_height);
            let lava_h = contact.as_ref().map_or(0.0, |c| c.lava_height);
            if (in_water && (!self.on_ground || water_h > threshold))
                || (in_lava && (!self.on_ground || lava_h > threshold))
            {
                dm.y += f64::from(0.04_f32);
            } else if (self.on_ground || (in_water && water_h <= threshold)) && g.no_jump_delay == 0 {
                self.jump_from_ground(world, &g, &mut dm);
                g.no_jump_delay = JUMP_DELAY;
            }
        } else {
            g.no_jump_delay = 0;
        }
        // `travel`: `travelInFluid` in water or lava (except a strider on
        // lava, which `canStandOnFluid` keeps in `travelInAir`).
        let effects_reset =
            self.effects.has(crate::simulation::effects::Effect::SlowFalling) || self.effects.levitation().is_some();
        if effects_reset {
            self.restore_fall_distance(0.0);
        }
        let stand_on_lava = self.kind == MobKind::Strider && !in_water;
        let landed = match contact.as_ref().filter(|_| !stand_on_lava) {
            Some(c) => self.ground_travel_in_fluid(world, &mut g, yrot, input, c, &mut dm),
            None => self.ground_travel(world, &mut g, yrot, input, jumping, &mut dm),
        };
        if in_water {
            let (min, max) = self.shape().aabb(self.pos);
            if let Some(dy) = crate::world::bubble::apply(|p| world.block(p), min, max, dm.y) {
                dm.y = dy;
                self.restore_fall_distance(0.0);
            }
        }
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
        if self.kind == MobKind::Strider && in_lava {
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

    /// One Java tick of a steered strider (`Strider.tickRidden`,
    /// `getRiddenInput = (0, 0, 1)`, `getRiddenSpeed`, `travelRidden`,
    /// `floatStrider`), on land, lava and in water.
    pub(crate) fn strider_ridden_tick<W: MobWorld + ?Sized>(&mut self, world: &W) {
        use crate::datapack::game_tags::{BlockTag, block_changed};
        // Steering bypasses the AI's sample. Refresh a pack's warmth
        // here too, and restore the ordinary lava result on removal.
        if block_changed(BlockTag::StriderWarmBlocks) {
            self.update_strider_cold(world);
        } else if let Some(n) = self.nether.as_mut() {
            n.cold = !n.on_lava;
        }
        let in_water = self.touching_water(world);
        let in_lava = self.touching_lava(world);
        let pushed = self.pushed_by_fluid(false);
        let contact = if in_water || in_lava { Some(self.fluid_contact(world, pushed)) } else { None };
        let from_y = self.pos.y;
        self.in_water = in_water;
        if in_water {
            self.restore_fall_distance(0.0);
        }
        let mut dm = self.vel * swim::TICK;
        if self.current != DVec3::ZERO {
            dm += std::mem::take(&mut self.current);
        }
        if let Some(c) = &contact
            && pushed
        {
            dm += c.entity_current_impulse(dm, self.fast_lava);
        }
        let mut g = std::mem::take(&mut self.move_ctl.ground);
        g.no_jump_delay = g.no_jump_delay.saturating_sub(1);
        for v in [&mut dm.x, &mut dm.y, &mut dm.z] {
            if v.abs() < 0.003 {
                *v = 0.0;
            }
        }
        let yrot = self.yrot();
        let cold = self.nether.as_ref().is_some_and(|n| n.cold);
        let boost = self.mount.as_ref().map_or(1.0, |s| {
            if s.boost_total > 0 {
                1.0 + 1.15 * (std::f64::consts::PI * s.boost_ticks as f64 / s.boost_total as f64).sin()
            } else {
                1.0
            }
        });
        // `Strider.getRiddenSpeed`: `MOVEMENT_SPEED` (0.175, with cold
        // modifier 0.66, effects and Soul Speed) × (cold ? 0.66 : 1) × boost.
        let base = super::goals::movement_speed(MobKind::Strider);
        let own = self.based_speed_factor();
        let attr = base * self.effects.speed_factor() * self.speed_factor() * own;
        g.speed = (attr * if cold { 0.66 } else { 1.0 } * boost) as f32;
        g.op = Operation::Wait;
        g.fresh = false;
        self.jump = false;
        let input = if self.alive() { DVec3::new(0.0, 0.0, 1.0) } else { DVec3::ZERO };
        let effects_reset =
            self.effects.has(crate::simulation::effects::Effect::SlowFalling) || self.effects.levitation().is_some();
        if effects_reset {
            self.restore_fall_distance(0.0);
        }
        let landed = match contact.as_ref().filter(|_| in_water) {
            Some(c) => self.ground_travel_in_fluid(world, &mut g, yrot, input, c, &mut dm),
            None => self.ground_travel(world, &mut g, yrot, input, false, &mut dm),
        };
        if in_water {
            let (min, max) = self.shape().aabb(self.pos);
            if let Some(dy) = crate::world::bubble::apply(|p| world.block(p), min, max, dm.y) {
                dm.y = dy;
                self.restore_fall_distance(0.0);
            }
        }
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
        if in_lava {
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
        in_liquid: bool,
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
                let inside = crate::entity::path::jump_out_of_block(world, self.pos);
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
                if self.on_ground || in_liquid {
                    g.op = Operation::Wait;
                }
                (if wish.is_some() { g.speed } else { 0.0 }, false)
            }
            Operation::Wait | Operation::Strafe { .. } => (0.0, false),
        }
    }

    /// `MoveControl.isWalkable(dx, dz)` accepts only WALKABLE, excluding
    /// ledges, water borders and the cells beside damaging blocks.
    fn strafe_walkable<W: BlockSource + ?Sized>(&self, world: &W, dx: f64, dz: f64) -> bool {
        let cell =
            IVec3::new((self.pos.x + dx).floor() as i32, self.pos.y.floor() as i32, (self.pos.z + dz).floor() as i32);
        path::static_type(world, cell) == path::PathType::Walkable
    }

    /// `maxUpStep` for a walker (`STEP_HEIGHT`; 1.0 while steered by a rider).
    fn ground_step_height(&self) -> f64 {
        if matches!(self.kind, MobKind::CopperGolem | MobKind::Ravager)
            || self.mount.as_ref().is_some_and(|s| s.controlled())
        {
            1.0
        } else {
            self.step_height()
        }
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

    /// `Entity.getOnPosLegacy`: a walker's from the block that holds it up;
    /// the kinds that move otherwise keep no such block, and ask the one
    /// under their middle.
    pub(super) fn on_pos_legacy<W: BlockSource + ?Sized>(&self, world: &W) -> IVec3 {
        if self.ground_moves(world) {
            return self.on_pos(world, &self.move_ctl.ground, 0.2);
        }
        (self.pos - DVec3::Y * f64::from(0.2_f32)).floor().as_ivec3()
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

    /// `LivingEntity.travelInFluid`: water drag (`getWaterSlowDown` across,
    /// 0.8 vertically, `getFluidFallingAdjustedMovement`) and lava drag (0.5
    /// across, 0.8 vertically in shallow lava else 0.5, gravity / 4), then
    /// `jumpOutOfFluid`. Returns whether the move landed.
    fn ground_travel_in_fluid<W: BlockSource + ?Sized>(
        &mut self,
        world: &W,
        g: &mut Ground,
        yrot: f32,
        input: DVec3,
        contact: &crate::player::fluid::FluidContact,
        dm: &mut DVec3,
    ) -> bool {
        let falling = dm.y <= 0.0;
        let old_y = self.pos.y;
        let gravity = self.effective_gravity(*dm);
        let spider = matches!(self.kind, MobKind::Spider | MobKind::CaveSpider);
        let climbing = g.horizontal_collision;
        let landed = if contact.in_water() {
            let slow_down = self.water_slow_down();
            move_relative(dm, 0.02_f32, input, yrot);
            let landed = self.ground_move(world, g, dm);
            let mut movement = *dm;
            if g.horizontal_collision && if spider { climbing } else { self.on_climbable(world) } {
                movement.y = 0.2;
            }
            movement *= DVec3::new(slow_down, f64::from(0.8_f32), slow_down);
            *dm = fluid_falling_adjusted(gravity, falling, movement);
            landed
        } else {
            move_relative(dm, 0.02_f32, input, yrot);
            let landed = self.ground_move(world, g, dm);
            if contact.lava_height <= self.fluid_jump_threshold() {
                *dm *= DVec3::new(0.5, f64::from(0.8_f32), 0.5);
                *dm = fluid_falling_adjusted(gravity, falling, *dm);
            } else {
                *dm *= 0.5;
            }
            if gravity != 0.0 {
                dm.y -= gravity / 4.0;
            }
            landed
        };
        // `LivingEntity.jumpOutOfFluid`: against a wall, 0.3 up when the box
        // is free (no block or liquid) 0.6 above where the tick started.
        let at = self.pos + DVec3::new(dm.x, dm.y + f64::from(0.6_f32) - self.pos.y + old_y, dm.z);
        if g.horizontal_collision
            && !physics::overlaps_solid(world, at, self.shape())
            && !physics::touches_block(world, at, self.shape(), |b| b.holds_water() || b.is_lava())
        {
            dm.y = f64::from(0.3_f32);
        }
        landed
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
    pub(super) fn effective_gravity(&self, dm: DVec3) -> f64 {
        if self.no_gravity() {
            0.0
        } else if dm.y <= 0.0 && self.effects.has(crate::simulation::effects::Effect::SlowFalling) {
            GRAVITY.min(0.01)
        } else {
            GRAVITY
        }
    }

    /// `Entity.move(SELF, dm)`: a cobweb's or bush's hold, Java's collision and
    /// step-up, the collided axes stopped (or bounced by slime and beds)
    /// and the block speed factor. Returns whether it landed.
    fn ground_move<W: BlockSource + ?Sized>(&mut self, world: &W, g: &mut Ground, dm: &mut DVec3) -> bool {
        let mut delta = *dm;
        // `makeStuckInBlock` in a cobweb (v1.0 Track 5) or a berry bush
        // (v1.14 Track 3).
        if let Some(hold) = self.stuck_hold(world) {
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

/// `LivingEntity.getFluidFallingAdjustedMovement`.
pub(super) fn fluid_falling_adjusted(gravity: f64, falling: bool, movement: DVec3) -> DVec3 {
    if gravity == 0.0 {
        return movement;
    }
    let y = if falling && (movement.y - 0.005).abs() >= 0.003 && (movement.y - gravity / 16.0).abs() < 0.003 {
        -0.003
    } else {
        movement.y - gravity / 16.0
    };
    movement.with_y(y)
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
