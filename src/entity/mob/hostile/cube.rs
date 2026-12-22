//! v1.0 second gap round R12d: slimes' and magma cubes' 26.3 goal and
//! target tables on the shared selector (`AbstractCubeMob.registerGoals`,
//! `Slime`/`MagmaCube.addBehaviourGoals` and `addTargetingGoals`) and their
//! `CubeMobMoveControl`, replacing the shared hop:
//!
//! | Priority | Goal | Flags |
//! | --- | --- | --- |
//! | 1 | `CubeMobFloatGoal` (every tick) | `JUMP`, `MOVE` |
//! | 4 | `CubeMobRandomDirectionGoal` | `LOOK` |
//! | 5 | `CubeMobKeepOnJumpingGoal` | `JUMP`, `MOVE` |
//! | 2 | `CubeMobAttackGoal` (every tick) | `LOOK` |
//!
//! Targets: `NearestAttackableTargetGoal<Player>(10, mustSee)` within 4
//! blocks up or down (1) and `<IronGolem>(mustSee)` (3).
//!
//! The move control turns the cube toward the goals' direction by at most
//! 90 degrees a tick; asked to move, on the ground it waits out its jump
//! delay standing still, then jumps (`getJumpDelay`: 10 to 29 ticks, four
//! times that for a magma cube, a third while attacking) at its movement
//! speed (`0.2 + 0.1 * size`) times the goal's modifier, which keeps it
//! going in the air. The goals that ask it (`CubeMobKeepOnJumpingGoal`)
//! tick on the selector's full updates only, so the wait counts every
//! other tick, as in Java. Damage is the contact Java's `playerTouch` and
//! `push` deal (`AbstractCubeMob.dealDamage`), not a goal.
use glam::DVec3;

use super::{Mob, MobWorld, Rng};
use crate::entity::{Ctx, EntityEvent, MobKind, MobSound};

/// The cube's move control and goal state (never saved; Java saves
/// neither).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct CubeGoals {
    /// `CubeMobMoveControl.yRot` (degrees), `isAggressive`, `jumpDelay`.
    y_rot: f32,
    aggressive: bool,
    jump_delay: i32,
    /// `MoveControl.operation == MOVE_TO` and `speedModifier`.
    move_to: bool,
    speed_modifier: f64,
    /// `CubeMobAttackGoal.growTiredTimer`.
    grow_tired: i32,
    /// `CubeMobRandomDirectionGoal.nextRandomizeTime` and `chosenDegrees`.
    next_randomize: i32,
    chosen: f32,
    /// The move control's facing was read from the mob once.
    ready: bool,
    /// R12e: `LivingEntity.noJumpDelay` (not saved in Java either).
    no_jump_delay: i32,
}

/// `MoveControl.rotlerp`.
fn rotlerp(a: f32, b: f32, max: f32) -> f32 {
    let r = a + super::super::swim::wrap_degrees(b - a).clamp(-max, max);
    if r < 0.0 {
        r + 360.0
    } else if r > 360.0 {
        r - 360.0
    } else {
        r
    }
}

impl Mob {
    fn cube(&self) -> CubeGoals {
        self.hostile_goals().map(|h| h.cube).unwrap_or_default()
    }

    fn cube_mut(&mut self) -> &mut CubeGoals {
        let yrot = self.yrot();
        let c = &mut self.hostile_goals_mut().cube;
        if !c.ready {
            c.ready = true;
            c.y_rot = yrot;
        }
        c
    }

    /// `AbstractCubeMob.isTiny`: size 1.
    fn cube_tiny(&self) -> bool {
        self.size <= 1
    }

    /// `canDealDamage`: a slime bigger than size 1; a magma cube of any
    /// size; never a sulfur cube (v1.2 Track 2c).
    pub(super) fn cube_can_deal_damage(&self) -> bool {
        match self.kind {
            MobKind::MagmaCube => true,
            MobKind::SulfurCube => false,
            _ => !self.cube_tiny(),
        }
    }

    /// `getAttackDamage`: the `attack_damage` attribute (the size), a magma
    /// cube's plus 2.
    fn cube_attack_damage(&self) -> f32 {
        self.attack_base(self.cube_melee().0)
    }

    /// The attack its size gives, and what a death by it says.
    pub(crate) fn cube_melee(&self) -> (f32, crate::simulation::damage::Cause) {
        let size = f32::from(self.size);
        let cause = crate::simulation::damage::Cause::mob;
        match self.kind {
            MobKind::MagmaCube => (size + 2.0, cause("was slain by a magma cube")),
            _ => (size, cause("was slain by a slime")),
        }
    }

    /// v1.13 Track 3: one tick of an intent's way to `at`, as the attack
    /// goal heads for its target, jumping out of a liquid as the float goal
    /// does.
    pub(crate) fn cube_head_for<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        at: DVec3,
        modifier: f64,
        hurry: bool,
        rng: &mut Rng,
    ) {
        self.cube_look_at(at);
        let yrot = self.yrot();
        self.cube_set_direction(yrot, hurry);
        if self.cube_in_liquid(world) && rng.next_f32() < 0.8 {
            self.jump = true;
        }
        self.cube_set_wanted(modifier);
    }

    /// `AbstractCubeMob.setSize`'s movement speed: `0.2F + 0.1F * size`.
    pub(crate) fn cube_movement_speed(&self) -> f64 {
        f64::from(0.2_f32 + 0.1_f32 * f32::from(self.size))
    }

    /// `CubeMobMoveControl.setDirection`.
    pub(super) fn cube_set_direction(&mut self, y_rot: f32, aggressive: bool) {
        let c = self.cube_mut();
        c.y_rot = y_rot;
        c.aggressive = aggressive;
    }

    /// `CubeMobMoveControl.setWantedMovement`.
    pub(super) fn cube_set_wanted(&mut self, modifier: f64) {
        let c = self.cube_mut();
        c.speed_modifier = modifier;
        c.move_to = true;
    }

    /// `isInLiquid`.
    fn cube_in_liquid<W: MobWorld + ?Sized>(&self, world: &W) -> bool {
        self.touching_water(world) || self.touching_lava(world)
    }

    // ------------------------------------------------------------ goals

    /// `CubeMobFloatGoal.canUse`.
    pub(super) fn cube_float_can_use<W: MobWorld + ?Sized>(&self, world: &W) -> bool {
        self.cube_in_liquid(world)
    }

    /// `CubeMobFloatGoal.tick`: a jump four ticks in five, and movement at
    /// 1.2.
    pub(super) fn cube_float_tick(&mut self, rng: &mut Rng) {
        if rng.next_f32() < 0.8 {
            self.jump = true;
        }
        self.cube_set_wanted(1.2);
    }

    /// `CubeMobAttackGoal.canUse` (and `canContinueToUse` with the timer):
    /// a target it can attack.
    pub(super) fn cube_attack_can_use(&self, ctx: &Ctx) -> bool {
        self.hostile_view(ctx).is_some_and(|(_, v)| v.alive)
    }

    /// `start`: `growTiredTimer = reducedTickDelay(300)`.
    pub(super) fn cube_attack_start(&mut self) {
        self.cube_mut().grow_tired = super::reduced(300);
    }

    /// `canContinueToUse`: the target, while `--growTiredTimer > 0`.
    pub(super) fn cube_attack_can_continue(&mut self, ctx: &Ctx) -> bool {
        if !self.cube_attack_can_use(ctx) {
            return false;
        }
        let c = self.cube_mut();
        c.grow_tired -= 1;
        c.grow_tired > 0
    }

    /// `tick`: `lookAt(target, 10, 10)` turns its body toward the target,
    /// and the move control heads that way, aggressively when it can hurt.
    pub(super) fn cube_attack_tick(&mut self, ctx: &Ctx) {
        if let Some((_, v)) = self.hostile_view(ctx) {
            self.cube_look_at(v.pos);
        }
        let (yrot, hurts) = (self.yrot(), self.cube_can_deal_damage());
        self.cube_set_direction(yrot, hurts);
    }

    /// `Mob.lookAt(entity, 10, 10)`: `yRot` turns at most 10 degrees
    /// toward `at`.
    pub(super) fn cube_look_at(&mut self, at: DVec3) {
        let to = at - self.pos;
        if to.with_y(0.0).length_squared() > 1e-12 {
            let want = (to.z.atan2(to.x).to_degrees() as f32) - 90.0;
            let r = rotlerp(self.yrot(), want, 10.0);
            self.set_yrot(r);
        }
    }

    /// v1.2 Track 2c: `registerGoals` after `removeAllGoals` (a sulfur
    /// cube's body changed): the goals start afresh, the move control
    /// keeps its state.
    pub(crate) fn cube_goals_registered(&mut self) {
        if self.hostile_goals().is_some() {
            let c = &mut self.hostile_goals_mut().cube;
            c.next_randomize = 0;
            c.chosen = 0.0;
            c.grow_tired = 0;
        }
        self.goals.sel = super::Selector::default();
    }

    /// `CubeMobRandomDirectionGoal.canUse`: no target, and on the ground,
    /// in a liquid or levitating.
    pub(super) fn cube_random_direction_can_use<W: MobWorld + ?Sized>(&self, world: &W) -> bool {
        self.hostile_target().is_none()
            && (self.on_ground
                || self.cube_in_liquid(world)
                || self.effects.has(crate::simulation::effects::Effect::Levitation))
    }

    /// `tick`: a new direction every `adjustedTickDelay(40 + nextInt(60))`
    /// updates.
    pub(super) fn cube_random_direction_tick(&mut self, rng: &mut Rng) {
        let c = self.cube_mut();
        c.next_randomize -= 1;
        if c.next_randomize <= 0 {
            c.next_randomize = super::reduced(40 + rng.next_int(60) as i32);
            c.chosen = rng.next_int(360) as f32;
        }
        let chosen = c.chosen;
        self.cube_set_direction(chosen, false);
    }

    /// `CubeMobKeepOnJumpingGoal.tick`.
    pub(super) fn cube_keep_jumping_tick(&mut self) {
        self.cube_set_wanted(1.0);
    }

    // ------------------------------------------------------------ contact

    /// `playerTouch` and `push(IronGolem)`: `dealDamage` on a player whose
    /// box (grown 1 across and 0.5 up and down, Java's touch reach) meets
    /// the cube's, or on the iron golem it targets and touches, within the
    /// cube's attack reach and in sight; a hit the player's hurt cooldown
    /// takes plays `SLIME_ATTACK`.
    pub(super) fn cube_contact<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) {
        if !self.cube_can_deal_damage() || !self.alive() {
            return;
        }
        let damage = self.cube_attack_damage();
        let (lo, hi) = self.aabb();
        let eye = self.look_eye();
        for t in ctx.players.iter().filter(|t| t.alive && t.targetable) {
            let half = DVec3::new(t.shape.half_width + 1.0, 0.0, t.shape.half_width + 1.0);
            let (tlo, thi) = (t.pos - half - DVec3::Y * 0.5, t.pos + half + DVec3::Y * (t.shape.height + 0.5));
            let touching = lo.cmplt(thi).all() && hi.cmpgt(tlo).all();
            if !touching
                || !crate::entity::endermite::within_melee(self.pos, self.shape(), t.pos, t.shape)
                || !super::super::line_of_sight(world, eye, t.eye())
                || t.refuses_hit(damage, true)
            {
                continue;
            }
            let dir = (t.pos - self.pos).with_y(0.0).normalize_or(DVec3::X);
            let yaw = (-dir.x).atan2(dir.z).to_degrees() as f32;
            let knockback = dir * 6.0 + DVec3::Y * 5.0;
            events.push(EntityEvent::PlayerHit {
                java: Some(crate::knockback::Hit::melee(self.pos, t.pos, yaw, 0.0)),
                player: t.id,
                damage,
                knockback: knockback.as_vec3(),
                cause: self.cube_melee().1,
            });
            events.push(EntityEvent::OwnerHurt { player: t.id, attacker: self.uid });
            let cue = crate::entity::mob_steps::StepCue::SlimeAttack;
            events.push(EntityEvent::Sound { sound: MobSound::Step(self.kind, cue), pos: self.pos });
            self.thorns_response(t, knockback, rng, events);
        }
        // `push(entity)` on every touching iron golem (R12e: any golem it
        // bumps, not only its target).
        let golems = self.hostile_goals().map(|h| h.nearby_golems.clone()).unwrap_or_default();
        for (target, v) in golems {
            let (tlo, thi) = (v.pos - DVec3::new(v.shape.half_width, 0.0, v.shape.half_width), {
                v.pos + DVec3::new(v.shape.half_width, v.shape.height, v.shape.half_width)
            });
            let touching = lo.cmple(thi).all() && hi.cmpge(tlo).all();
            if touching
                && v.alive
                && crate::entity::endermite::within_melee(self.pos, self.shape(), v.pos, v.shape)
                && super::super::line_of_sight(world, eye, v.pos + DVec3::Y * v.eye)
            {
                let dir = (v.pos - self.pos).with_y(0.0).normalize_or(DVec3::X);
                events.push(EntityEvent::MobHit {
                    target,
                    attacker: self.uid,
                    damage,
                    knockback: dir * 4.0 + DVec3::Y * 2.0,
                    melee: false,
                });
            }
        }
    }

    // ------------------------------------------------------------ movement

    /// One Java tick of a cube: `CubeMobMoveControl.tick`, then
    /// `LivingEntity.aiStep`'s jump and `travel` with the speed it set. On
    /// land the jump is `jumpFromGround` (the jump power, a magma cube's
    /// plus a tenth of its size) and the travel `travelInAir`. R12e: in
    /// water or lava (`CubeMobFloatGoal` asks a jump four ticks in five),
    /// the jump is `jumpInLiquid` (0.04 up; a magma cube in lava leaps at
    /// `0.22 + 0.05 * size`) unless it stands in fluid no deeper than
    /// `getFluidJumpThreshold`, and the travel `travelInFluid`.
    pub(crate) fn cube_tick<W: MobWorld + ?Sized>(&mut self, world: &W, dm: &mut DVec3, rng: &mut Rng) {
        let alive = self.alive();
        // `aiStep`: `noJumpDelay` counts down first.
        {
            let c = self.cube_mut();
            c.no_jump_delay = (c.no_jump_delay - 1).max(0);
        }
        let attr = self.cube_movement_speed();
        let c = *self.cube_mut();
        // The turn toward the wanted direction, 90 degrees a tick at most;
        // the head and body follow.
        let r = rotlerp(self.yrot(), c.y_rot, 90.0);
        self.set_yrot(r);
        self.head_yaw = 0.0;
        let mut zza = 0.0;
        if alive && c.move_to {
            let speed = c.speed_modifier * attr * self.speed_ratio();
            let c = self.cube_mut();
            c.move_to = false;
            if self.on_ground {
                self.move_ctl.cur = speed;
                let delay = self.cube().jump_delay;
                self.cube_mut().jump_delay = delay - 1;
                if delay <= 0 {
                    // `getJumpDelay`: `nextInt(20) + 10`, a magma cube's
                    // four times; a third of it while aggressive.
                    let mut next = rng.next_int(20) as i32 + 10;
                    if self.kind == MobKind::MagmaCube {
                        next *= 4;
                    }
                    if self.cube().aggressive {
                        next /= 3;
                    }
                    self.cube_mut().jump_delay = next;
                    self.jump = true;
                    // `doPlayJumpSound`: every size above 0.
                    self.cube_jumped = true;
                    zza = speed;
                } else {
                    self.move_ctl.cur = 0.0;
                }
            } else {
                self.move_ctl.cur = speed;
                zza = speed;
            }
        }
        // `LivingEntity.aiStep`'s jump, then `travel`.
        let (in_water, in_lava) = (self.touching_water(world), self.touching_lava(world));
        let jumping = std::mem::take(&mut self.jump) && alive;
        if jumping {
            let contact = self.fluid_contact(world, false);
            let height = if in_lava { contact.lava_height } else { contact.water_height };
            let wet = in_water && height > 0.0;
            let threshold = self.fluid_jump_threshold();
            if wet && !(self.on_ground && height <= threshold) {
                // `jumpInLiquid(WATER)`.
                dm.y += f64::from(0.04_f32);
            } else if in_lava && !(self.on_ground && contact.lava_height <= threshold) {
                // `MagmaCube.jumpInLiquid(LAVA)`, else `LivingEntity`'s.
                if self.kind == MobKind::MagmaCube {
                    dm.y = f64::from(0.22_f32 + f32::from(self.size) * 0.05_f32);
                } else {
                    dm.y += f64::from(0.04_f32);
                }
            } else if (self.on_ground || wet && height <= threshold) && self.cube().no_jump_delay == 0 {
                let boost = self
                    .effects
                    .get(crate::simulation::effects::Effect::JumpBoost)
                    .map_or(0.0, |e| 0.1 * (f64::from(e.amplifier) + 1.0));
                let extra = if self.kind == MobKind::MagmaCube { f64::from(f32::from(self.size) * 0.1) } else { 0.0 };
                dm.y = f64::from(0.42_f32) * self.jump_factor(world) + boost + extra;
                // v1.2 Track 2c: `jumpFromGround` leaves `onGround` alone,
                // so the jump tick's travel takes the ground's speed (the
                // hop's push); the move sets it again.
                self.cube_mut().no_jump_delay = 10;
            }
        } else {
            self.cube_mut().no_jump_delay = 0;
        }
        let input = DVec3::new(0.0, 0.0, zza);
        if in_water || in_lava {
            self.travel_in_fluid(world, dm, input);
        } else {
            self.travel_in_air(world, dm, input);
        }
    }

    /// `getBlockJumpFactor`: honey halves a jump.
    fn jump_factor<W: MobWorld + ?Sized>(&self, world: &W) -> f64 {
        let honey = |p: DVec3| world.block(p.floor().as_ivec3()) == Some(crate::world::block::Block::HONEY_BLOCK);
        if honey(self.pos) || honey(self.pos - DVec3::Y * 0.5000001) { 0.5 } else { 1.0 }
    }
}
