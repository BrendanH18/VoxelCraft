//! v1.0 second gap round R11c: parrots on the shared goal selector
//! ([`super::selector`]), from Java 26.3's `Parrot`.
//!
//! `Parrot.registerGoals`, in registration order:
//!
//! | Priority | Goal | Flags |
//! |---|---|---|
//! | 0 | `TamableAnimalPanicGoal(1.25)` | move |
//! | 0 | `FloatGoal` | jump (every tick) |
//! | 1 | `LookAtPlayerGoal(8)` | look |
//! | 2 | `SitWhenOrderedToGoal` | jump, move |
//! | 2 | `FollowOwnerGoal(1.0, 5, 1)` | move, look |
//! | 2 | `ParrotWanderGoal(1.0)` | move |
//! | 3 | `LandOnOwnersShoulderGoal` | none |
//! | 3 | `FollowMobGoal(1.0, 3, 7)` | move, look |
//!
//! `ParrotWanderGoal` is a `WaterAvoidingRandomFlyingGoal` (a
//! `RandomStrollGoal` with interval 120): in water a `LandRandomPos(15,
//! 15)` spot; otherwise, 999 times in 1000, a free cell on leaves or a log
//! within 3 across and 6 up and down (`getTreePos`); else
//! `HoverRandomPos.getPos(8, 7, view, pi/2, 3, 1)`, then
//! `AirAndWaterRandomPos.getPos(8, 4, -2, view, pi/2)`.
//!
//! `LandOnOwnersShoulderGoal` (no flags): a tame parrot not ordered to sit
//! whose owner isn't spectating, flying, in water or in powder snow, past
//! its 100-tick `rideCooldownCounter`, lands on a free shoulder when its box
//! touches the owner's ([`crate::entity::Entities`]'s perch pass places it).
use glam::{DVec3, IVec3};

use super::registered::{Reg, Slot as S, r};
use super::selector::{JUMP, LOOK, MOVE, every_tick, reduced, spec};
use super::{Mob, MobKind};
use crate::entity::{Ctx, MobWorld, Rng};
use crate::world::block::Block;

/// The parrot's own goals ([`S::Own`]).
pub(super) const WANDER: u8 = 0;
pub(super) const SHOULDER: u8 = 1;
pub(super) const FOLLOW_MOB: u8 = 2;

/// `Parrot.registerGoals` (`goals::PARROT` is panic, follow owner).
pub(super) const PARROT: &[Reg] = &[
    r(spec(0, MOVE), S::Table(0)),
    r(every_tick(0, JUMP), S::Float),
    r(spec(1, LOOK), S::Look(0)),
    r(spec(2, JUMP | MOVE), S::Sit),
    r(spec(2, MOVE | LOOK), S::Table(1)),
    r(spec(2, MOVE), S::Own(WANDER)),
    r(spec(3, 0), S::Own(SHOULDER)),
    r(spec(3, MOVE | LOOK), S::Own(FOLLOW_MOB)),
];

/// What the parrot's goals keep (never saved, as in Java).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Goals {
    /// `RandomStrollGoal.wantedX/Y/Z`.
    wanted: Option<DVec3>,
    /// `FollowMobGoal.followingMob` (uid) and `timeToRecalcPath`.
    following: Option<u32>,
    recalc: i32,
    /// The first visible mob of another class within the box grown 7 and
    /// where it is (`FollowMobGoal.canUse` reads it), from the entity pass.
    pub(crate) near_mob: Option<(u32, DVec3)>,
    /// `ShoulderRidingEntity.rideCooldownCounter`.
    pub(crate) ride_cooldown: u32,
    /// `LandOnOwnersShoulderGoal` asks the perch pass to sit it.
    pub(crate) wants_shoulder: bool,
    /// R11f: `Entity.isNoGravity`, which `FlyingMoveControl` sets while it
    /// moves the parrot and clears when it waits (`hoversInPlace` false).
    pub(crate) no_gravity: bool,
}

/// `Parrot.createAttributes`: `MOVEMENT_SPEED` 0.2 and `FLYING_SPEED` 0.4.
const MOVEMENT_SPEED: f64 = 0.2;
const FLYING_SPEED: f64 = 0.4;
/// `Attributes.GRAVITY`.
const GRAVITY: f64 = 0.08;

/// `#minecraft:logs` or a `LeavesBlock` (`getTreePos`).
fn tree_block(b: Block) -> bool {
    use crate::datapack::game_tags::{BlockTag, block_or};
    b.is_leaves() || block_or(BlockTag::Logs, b, || b.is_log())
}

impl Mob {
    fn parrot(&self) -> Goals {
        self.goals.parrot
    }

    /// `ParrotWanderGoal.getTreePos`: the first cell in `betweenClosed`
    /// order (x fastest, then y, then z) of the box 3 across and 6 up and
    /// down, other than the parrot's own, that is empty with empty space
    /// above and leaves or a log below.
    fn parrot_tree_pos<W: MobWorld + ?Sized>(&self, w: &W) -> Option<DVec3> {
        let here = self.pos.floor().as_ivec3();
        let lo = (self.pos - DVec3::new(3.0, 6.0, 3.0)).floor().as_ivec3();
        let hi = (self.pos + DVec3::new(3.0, 6.0, 3.0)).floor().as_ivec3();
        for z in lo.z..=hi.z {
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let p = IVec3::new(x, y, z);
                    if p == here {
                        continue;
                    }
                    if w.block(p - IVec3::Y).is_some_and(tree_block)
                        && w.block(p) == Some(Block::AIR)
                        && w.block(p + IVec3::Y) == Some(Block::AIR)
                    {
                        return Some(p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
                    }
                }
            }
        }
        None
    }

    /// `RandomPos.generateRandomDirectionWithinRadians(0, h, v, flying,
    /// dir, max)`.
    pub(super) fn direction_within(rng: &mut Rng, h: i32, v: i32, flying: i32, dir: DVec3, max: f64) -> Option<IVec3> {
        let centre = dir.z.atan2(dir.x) - f64::from(std::f32::consts::FRAC_PI_2);
        let angle = centre + f64::from(2.0 * rng.next_f32() - 1.0) * max;
        let dist = rng.next_f64().sqrt() * f64::from(h) * std::f64::consts::SQRT_2;
        let (x, z) = (-dist * angle.sin(), dist * angle.cos());
        if x.abs() > f64::from(h) || z.abs() > f64::from(h) {
            return None;
        }
        let y = rng.next_int((2 * v + 1) as u32) as i32 - v + flying;
        Some(IVec3::new(x.floor() as i32, y, z.floor() as i32))
    }

    /// `GoalUtils.hasMalus` for the flying parrot.
    fn parrot_malus<W: MobWorld + ?Sized>(&self, w: &W, p: IVec3) -> bool {
        self.caps(false).malus.get(crate::entity::path::static_type(w, p)) != 0.0
    }

    fn solid_at<W: MobWorld + ?Sized>(w: &W, p: IVec3) -> bool {
        w.block(p).is_some_and(|b| b.is_solid())
    }

    /// `RandomPos.generateRandomPos`: the best of ten candidates by walk
    /// target value.
    fn best_of_ten<W: MobWorld + ?Sized>(
        &self,
        w: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        mut candidate: impl FnMut(&Self, &mut Rng) -> Option<IVec3>,
    ) -> Option<DVec3> {
        let mut best: Option<(f32, IVec3)> = None;
        for _ in 0..10 {
            if let Some(p) = candidate(self, rng) {
                let value = self.walk_value(w, ctx, p);
                if value > best.map_or(f32::NEG_INFINITY, |(b, _)| b) {
                    best = Some((value, p));
                }
            }
        }
        best.map(|(_, p)| p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5))
    }

    /// `HoverRandomPos.getPos(mob, 8, 7, view.x, view.z, pi/2, 3, 1)`.
    pub(super) fn hover_random_pos<W: MobWorld + ?Sized>(
        &self,
        w: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        view: DVec3,
    ) -> Option<DVec3> {
        self.best_of_ten(w, ctx, rng, |m, rng| {
            let d = Self::direction_within(rng, 8, 7, 0, view, std::f64::consts::FRAC_PI_2)?;
            // `LandRandomPos.generateRandomPosTowardDirection`: inside the
            // world, its home and a stable destination (a block flying
            // navigation can stand on).
            let p = (m.pos + d.as_dvec3()).floor().as_ivec3();
            if !(crate::world::chunk::WORLD_MIN_Y..=319).contains(&p.y) || !m.within_home(p) || !Self::solid_at(w, p) {
                return None;
            }
            // `moveUpToAboveSolid(pos, nextInt(3) + 1)`.
            let lift = rng.next_int(3) as i32 + 1;
            let mut q = p + IVec3::Y;
            while q.y <= 319 && Self::solid_at(w, q) {
                q.y += 1;
            }
            let first = q.y;
            while q.y <= 319 && q.y - first < lift {
                q.y += 1;
                if Self::solid_at(w, q) {
                    q.y -= 1;
                    break;
                }
            }
            let water = w.block(q).is_some_and(|b| b.is_water() || b.holds_water());
            (!water && !m.parrot_malus(w, q)).then_some(q)
        })
    }

    /// `AirAndWaterRandomPos.getPos(mob, 8, 4, -2, view.x, view.z, pi/2)`.
    pub(super) fn air_random_pos<W: MobWorld + ?Sized>(
        &self,
        w: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        view: DVec3,
    ) -> Option<DVec3> {
        self.air_and_water_random_pos(w, ctx, rng, view, (8, 4, -2))
    }

    /// `AirAndWaterRandomPos.getPos(mob, h, v, flyingHeight, view.x,
    /// view.z, pi/2)` (v1.12 Track 5 shares it with the ghastling's
    /// `RandomStroll.fly` and `AnimalPanic`).
    pub(crate) fn air_and_water_random_pos<W: MobWorld + ?Sized>(
        &self,
        w: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        view: DVec3,
        (h, v, flying): (i32, i32, i32),
    ) -> Option<DVec3> {
        self.best_of_ten(w, ctx, rng, |m, rng| {
            let d = Self::direction_within(rng, h, v, flying, view, std::f64::consts::FRAC_PI_2)?;
            let p = (m.pos + d.as_dvec3()).floor().as_ivec3();
            if !(crate::world::chunk::WORLD_MIN_Y..=319).contains(&p.y) || !m.within_home(p) {
                return None;
            }
            // `moveUpOutOfSolid`.
            let mut q = p;
            while q.y <= 319 && Self::solid_at(w, q) {
                q.y += 1;
            }
            (!m.parrot_malus(w, q)).then_some(q)
        })
    }

    /// `ParrotWanderGoal.getPosition`.
    fn parrot_wander_pos<W: MobWorld + ?Sized>(&self, w: &W, ctx: &Ctx, rng: &mut Rng) -> Option<DVec3> {
        let mut pos = None;
        if self.in_water {
            pos = self.random_pos(w, ctx, rng, 15, 15, true).map(|p| p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
        }
        // `WaterAvoidingRandomFlyingGoal.probability` is 0.001.
        if rng.next_f32() >= 0.001 {
            pos = self.parrot_tree_pos(w);
        }
        if pos.is_some() {
            return pos;
        }
        // `getViewVector(0)`: this game's yaw runs from +X.
        let view = DVec3::new(f64::from(self.yaw.cos()), 0.0, f64::from(self.yaw.sin()));
        self.hover_random_pos(w, ctx, rng, view).or_else(|| self.air_random_pos(w, ctx, rng, view))
    }

    /// `RandomStrollGoal.canUse` for the wander goal (interval 120).
    fn parrot_wander_can_use<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, rng: &mut Rng) -> bool {
        if self.head.carrying_mob || self.idle >= 5.0 || rng.next_int(reduced(120) as u32) != 0 {
            return false;
        }
        let pos = self.parrot_wander_pos(w, ctx, rng);
        self.goals.parrot.wanted = pos;
        pos.is_some()
    }

    /// `RandomStrollGoal.wantedX/Y/Z` of the wander goal.
    #[cfg(test)]
    pub(crate) fn parrot_wanted(&self) -> Option<DVec3> {
        self.goals.parrot.wanted
    }

    /// The owner `LandOnOwnersShoulderGoal` and the perch pass read.
    fn parrot_owner<'a>(&self, ctx: &'a Ctx) -> Option<&'a crate::entity::Target> {
        let owner = self.animal.as_ref()?.owner?;
        ctx.players.iter().find(|t| t.id == owner && t.alive)
    }

    /// `LandOnOwnersShoulderGoal.canUse`.
    fn shoulder_can_use(&self, ctx: &Ctx) -> bool {
        let Some(t) = self.parrot_owner(ctx) else { return false };
        let owner_ok = !t.spectator && !t.flying && !t.in_water && !t.in_powder_snow;
        let sitting = self.animal.as_ref().is_some_and(|a| a.sitting);
        // `canSitOnShoulder`: `rideCooldownCounter > 100`.
        !sitting && owner_ok && self.parrot().ride_cooldown > 100
    }

    pub(super) fn parrot_can_use<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, rng: &mut Rng, goal: u8) -> bool {
        match goal {
            WANDER => self.parrot_wander_can_use(w, ctx, rng),
            SHOULDER => self.shoulder_can_use(ctx),
            FOLLOW_MOB => {
                // `FollowMobGoal.canUse`: a visible mob of another class in
                // the box grown 7.
                let near = self.parrot().near_mob.map(|(u, _)| u);
                self.goals.parrot.following = near;
                near.is_some()
            }
            _ => false,
        }
    }

    pub(super) fn parrot_can_continue(&mut self, ctx: &Ctx, goal: u8) -> bool {
        match goal {
            // `RandomStrollGoal.canContinueToUse`: the path runs, with no
            // passenger steering.
            WANDER => !self.nav.is_done() && !self.head.carrying_mob,
            SHOULDER => self.shoulder_can_use(ctx),
            FOLLOW_MOB => {
                let g = self.parrot();
                let at = g.near_mob.filter(|(u, _)| Some(*u) == g.following).map(|(_, p)| p);
                at.is_some_and(|p| !self.nav.is_done() && self.pos.distance_squared(p) > 9.0)
            }
            _ => false,
        }
    }

    pub(super) fn parrot_start<W: MobWorld + ?Sized>(&mut self, w: &W, goal: u8) {
        match goal {
            WANDER => {
                if let Some(at) = self.parrot().wanted {
                    let speed = self.goal_speed(1.0);
                    self.walk_to(w, at.floor().as_ivec3(), 1, speed, false);
                }
            }
            // `start`: `isSittingOnShoulder = false`.
            SHOULDER => self.goals.parrot.wants_shoulder = false,
            // `FollowMobGoal.start`: the water malus off until `stop`.
            FOLLOW_MOB => {
                self.goals.parrot.recalc = 0;
                self.goals.water_free = true;
            }
            _ => {}
        }
    }

    pub(super) fn parrot_stop(&mut self, goal: u8) {
        match goal {
            WANDER => self.nav.stop(),
            SHOULDER => self.goals.parrot.wants_shoulder = false,
            FOLLOW_MOB => {
                self.goals.parrot.following = None;
                self.nav.stop();
                self.goals.water_free = false;
            }
            _ => {}
        }
    }

    pub(super) fn parrot_tick<W: MobWorld + ?Sized>(&mut self, w: &W, goal: u8) {
        match goal {
            // `LandOnOwnersShoulderGoal.tick`: not sitting, not leashed;
            // the perch pass sits it when the boxes touch.
            SHOULDER => {
                let sitting = self.animal.as_ref().is_some_and(|a| a.sit_pose || a.perched.is_some());
                self.goals.parrot.wants_shoulder = !sitting && self.leash.is_none();
            }
            FOLLOW_MOB => self.follow_mob_tick(w),
            _ => {}
        }
    }

    /// `FollowMobGoal.tick`: look at it; every `adjustedTickDelay(10)` fly to
    /// it, or, within 3 blocks (or where it looks at the parrot), stop and
    /// back away by the gap between them.
    fn follow_mob_tick<W: MobWorld + ?Sized>(&mut self, w: &W) {
        let g = self.parrot();
        let Some((_, at)) = g.near_mob.filter(|(u, _)| Some(*u) == g.following) else { return };
        if self.leash.is_some() {
            return;
        }
        let x = self.max_head_x_rot();
        self.goal_look_at(at + DVec3::Y * 0.5, 10.0, x);
        self.goals.parrot.recalc -= 1;
        if self.goals.parrot.recalc > 0 {
            return;
        }
        self.goals.parrot.recalc = reduced(10);
        let d = self.pos.distance_squared(at);
        let speed = self.goal_speed(1.0);
        if d > 9.0 {
            self.walk_to(w, at.floor().as_ivec3(), 1, speed, false);
        } else {
            self.nav.stop();
            // `distSqr <= stopDistance` (3, not squared), or its look
            // control wanting the parrot's exact feet (no look goal aims
            // there).
            if d <= 3.0 {
                let away = self.pos - (at - self.pos).with_y(0.0);
                self.walk_to(w, away.floor().as_ivec3(), 1, speed, false);
            }
        }
    }

    /// The flying goals' movement while one holds `MOVE`.
    pub(super) fn parrot_wish<W: MobWorld + ?Sized>(&mut self, w: &W) -> Option<(Option<DVec3>, f64)> {
        let table = super::registered::table(self.kind)?;
        let g = self.goals.sel.holder(MOVE)?;
        if !matches!(table[g].slot, S::Own(WANDER | FOLLOW_MOB)) {
            return None;
        }
        let speed = self.goal_speed(1.0);
        Some((self.follow_path(w, speed, false), speed))
    }
}

impl Mob {
    /// R11f: one Java tick of the parrot's movement: `FlyingMoveControl(10,
    /// false)` toward the navigation's wanted position, `FloatGoal`'s
    /// `jumpInLiquid`, `LivingEntity.travel` (`travelInAir`, its vertical
    /// drag 0.91 as an `omnidirectionalAirMover`, or `travelInFluid`), then
    /// `calculateFlapping`'s slowed fall. `dm` is the motion in blocks a
    /// tick, after `aiStep` dropped tiny components.
    pub(super) fn parrot_fly_tick<W: MobWorld + ?Sized>(&mut self, w: &W, dm: &mut DVec3, in_water: bool, alive: bool) {
        use super::swim::{move_relative, rotlerp};
        let mut input = DVec3::ZERO;
        match self.move_ctl.wanted.filter(|_| alive && !self.nav.is_done()) {
            // `operation == MOVE_TO`.
            Some(wanted) => {
                self.goals.parrot.no_gravity = true;
                let d = wanted - self.pos;
                if d.length_squared() >= f64::from(2.500_000_3e-7_f32) {
                    let yaw = (d.z.atan2(d.x).to_degrees() as f32) - 90.0;
                    let r = rotlerp(self.yrot(), yaw, 90.0);
                    self.set_yrot(r);
                    // `speedModifier`: the navigation's ground speed back
                    // to Java's (`move_ctl.speed` is modifier × 0.2).
                    let modifier = self.move_ctl.speed / MOVEMENT_SPEED;
                    let speed = if self.on_ground {
                        f64::from((modifier * MOVEMENT_SPEED * self.effects.speed_factor() * self.speed_ratio()) as f32)
                    } else {
                        f64::from((modifier * FLYING_SPEED * self.flying_ratio()) as f32)
                    };
                    self.move_ctl.cur = speed;
                    let horizontal = d.x.hypot(d.z);
                    let mut up = 0.0;
                    if d.y.abs() > 1e-5 || horizontal > 1e-5 {
                        let pitch = -(d.y.atan2(horizontal).to_degrees() as f32);
                        self.move_ctl.pitch = rotlerp(self.move_ctl.pitch, pitch, 10.0);
                        up = if d.y > 0.0 { speed } else { -speed };
                    }
                    input = DVec3::new(0.0, up, speed);
                }
            }
            // `WAIT`: gravity back on, no input.
            None => self.goals.parrot.no_gravity = false,
        }
        let lava = self.touching_lava(w);
        // `FloatGoal` (every tick) jumps while deeper than the threshold or
        // in lava; `jumpInLiquid` adds 0.04.
        if alive && (in_water || lava) && self.float_can_use(w) {
            dm.y += f64::from(0.04_f32);
        }
        // `getEffectiveGravity`: none under `NoGravity`; Slow Falling caps a
        // fall's at 0.01.
        let falling = dm.y <= 0.0;
        let mut gravity = if self.goals.parrot.no_gravity { 0.0 } else { GRAVITY };
        if falling && self.effects.has(crate::simulation::effects::Effect::SlowFalling) {
            gravity = gravity.min(0.01);
        }
        if in_water || lava {
            // `travelInFluid`: 0.02 a tick, water drag 0.8 (lava 0.5), the
            // fluid-falling adjustment, and the hop out at a bank.
            let from_y = self.pos.y;
            move_relative(dm, f64::from(0.02_f32), input, self.yrot());
            self.java_move(w, dm, self.step_height());
            if in_water {
                // `getWaterSlowDown` 0.8 and 0.8 up and down.
                *dm *= f64::from(0.8_f32);
                *dm = fluid_falling(gravity, falling, *dm);
            } else {
                *dm *= 0.5;
                if gravity != 0.0 {
                    dm.y -= gravity / 4.0;
                }
            }
            let bank = DVec3::new(dm.x, dm.y + f64::from(0.6_f32) - self.pos.y + from_y, dm.z);
            // `isFree`: no collision and no liquid there.
            let to = self.pos + bank;
            if self.blocked
                && !crate::physics::overlaps_solid(w, to, self.shape())
                && !crate::physics::touches_block(w, to, self.shape(), |b| b.holds_water() || b.is_lava())
            {
                dm.y = f64::from(0.3_f32);
            }
        } else {
            // `travelInAir`.
            let below = (self.pos - DVec3::Y * 0.5).floor().as_ivec3();
            let f = if self.on_ground { super::swim::friction(w.block(below)) } else { 1.0 };
            let speed = if !self.on_ground {
                f64::from(0.02_f32)
            } else if f > 0.6 {
                self.move_ctl.cur * (0.216 / (f * f * f))
            } else {
                self.move_ctl.cur
            };
            move_relative(dm, speed, input, self.yrot());
            self.java_move(w, dm, self.step_height());
            let y = match self.effects.levitation() {
                Some(a) => dm.y + (0.05 * (f64::from(a) + 1.0) - dm.y) * 0.2,
                None => dm.y - gravity,
            };
            let drag = f * f64::from(0.91_f32);
            *dm = DVec3::new(dm.x * drag, y * f64::from(0.91_f32), dm.z * drag);
        }
        // `Parrot.calculateFlapping`: a parrot off the ground falls at 0.6.
        if !self.on_ground && dm.y < 0.0 {
            dm.y *= 0.6;
        }
    }
}

/// `LivingEntity.getFluidFallingAdjustedMovement` (not sprinting).
fn fluid_falling(gravity: f64, falling: bool, m: DVec3) -> DVec3 {
    if gravity == 0.0 {
        return m;
    }
    let y = if falling && (m.y - 0.005).abs() >= 0.003 && (m.y - gravity / 16.0).abs() < 0.003 {
        -0.003
    } else {
        m.y - gravity / 16.0
    };
    m.with_y(y)
}

impl crate::entity::Entities {
    /// v1.0 second gap round R11c: what the parrots' goals read of other
    /// mobs (`FollowMobGoal`'s nearest visible mob of another class in the
    /// box grown 7), and `rideCooldownCounter`.
    pub(in crate::entity) fn parrot_upkeep(&mut self) {
        if !self.mobs.iter().any(|m| m.kind == MobKind::Parrot) {
            return;
        }
        self.ensure_mob_ids();
        self.mob_index.rebuild(&self.mobs);
        for i in 0..self.mobs.len() {
            let m = &self.mobs[i];
            if m.kind != MobKind::Parrot || !m.alive() || !m.simulation_active {
                continue;
            }
            let (pos, uid) = (m.pos, m.uid);
            let (lo, hi) = m.aabb();
            let (lo, hi) = (lo - DVec3::splat(7.0), hi + DVec3::splat(7.0));
            let mut near = None;
            self.mob_index.visit(pos, 10.0, |j| {
                let o = &self.mobs[j];
                if near.is_some()
                    || o.uid == uid
                    || o.kind == MobKind::Parrot
                    || !o.alive()
                    || o.effects.has(crate::simulation::effects::Effect::Invisibility)
                {
                    return;
                }
                let (a, b) = o.aabb();
                if a.cmplt(hi).all() && b.cmpgt(lo).all() {
                    near = Some((o.uid, o.pos));
                }
            });
            let m = &mut self.mobs[i];
            m.goals.parrot.near_mob = near;
            m.goals.parrot.ride_cooldown = m.goals.parrot.ride_cooldown.saturating_add(1);
        }
    }
}
