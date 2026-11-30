//! v1.0 second gap round R12e: the drowned's whole 26.3 goal and target
//! tables on the shared selector (`Zombie.registerGoals`, which calls
//! `Drowned.addBehaviourGoals`), its `DrownedMoveControl` and its swimming
//! `travelInWater`, replacing the shared chase, its trident tactic and the
//! entity pass's villager hunt:
//!
//! | Priority | Goal | Flags |
//! | --- | --- | --- |
//! | 4 | `ZombieAttackTurtleEggGoal(1.0, 3)` (every tick) | `MOVE`, `JUMP` |
//! | 8 | `LookAtPlayerGoal(Player, 8)` | `LOOK` |
//! | 8 | `RandomLookAroundGoal` (every tick) | `MOVE`, `LOOK` |
//! | 1 | `DrownedGoToWaterGoal(1.0)` | `MOVE` |
//! | 2 | `DrownedTridentAttackGoal(1.0, 40, 10)` (every tick) | `MOVE`, `LOOK` |
//! | 2 | `DrownedAttackGoal(1.0, false)` (every tick) | `MOVE`, `LOOK` |
//! | 5 | `DrownedGoToBeachGoal(1.0)` (`MoveToBlockGoal(8, 2)`, every tick) | `MOVE`, `JUMP` |
//! | 6 | `DrownedSwimUpGoal(1.0, seaLevel)` | – |
//! | 7 | `RandomStrollGoal(1.0)` | `MOVE` |
//!
//! `BreakDoorGoal` (1, no flags) runs beside them on Hard for a drowned
//! that can break doors, as for zombies.
//!
//! Targets: `HurtByTargetGoal(Drowned).setAlertOthers(ZombifiedPiglin)`
//! (1: not at another drowned; it alerts the drowned about it),
//! `NearestAttackableTargetGoal<Player>(10, mustSee)` with `okTarget` (2),
//! `<AbstractVillager>(mustSee false)` (3), `<IronGolem>(mustSee)` (3),
//! `<Axolotl>(mustSee)` (3) and `<Turtle>(10, mustSee,
//! BABY_ON_LAND_SELECTOR)` (5). `okTarget`: by night anything, by day
//! (`isBrightOutside`) only a target in water; the attack goal checks it
//! too, so by day a drowned holds a target on land without going for it.
//!
//! `wantsToSwim`: searching for land (the swim-up goal), or a target in
//! water. Under water while it wants to swim it swims (`updateSwimming`):
//! `DrownedMoveControl` steers along its path in three dimensions (its speed
//! eased an eighth of the way to the wanted speed each tick, 0.005 of the
//! way across and 0.1 of the climb, a little lift while its target is
//! above or it looks for land) and `travelInWater` moves at 0.01 with 0.9
//! drag; otherwise in water it walks the bottom by `MoveControl` with
//! `LivingEntity.travelInWater` (0.02, 0.8 drag), and in the air the move
//! control adds 0.008 a tick of fall.
use glam::{DVec3, IVec3};

use super::{Foe, Mob, MobWorld, Rng};
use crate::entity::{Ctx, EntityEvent, MobKind, MobSound};

/// `MoveToBlockGoal`'s state for `DrownedGoToBeachGoal`.
#[derive(Clone, Copy, Debug, Default)]
struct Beach {
    next_start: i32,
    try_ticks: i32,
    max_stay: i32,
    block: IVec3,
}

/// The drowned's goal and move-control state (never saved; Java saves
/// none of it).
#[derive(Clone, Copy, Debug)]
pub(crate) struct DrownedGoals {
    /// `searchingForLand`.
    pub(crate) searching_for_land: bool,
    /// `wantsToSwim()` and whether its target is above it, as the goals
    /// left them this tick, for the move control.
    wants_swim: bool,
    target_above: bool,
    /// `isSwimming()` (`updateSwimming`).
    pub(crate) swimming: bool,
    /// `DrownedGoToWaterGoal.wanted*`.
    water: IVec3,
    beach: Beach,
    /// `DrownedSwimUpGoal.stuck`.
    stuck: bool,
    /// `RangedAttackGoal.attackTime` and `seeTime` for the trident.
    attack_time: i32,
    see_time: i32,
    /// `startUsingItem(MAIN_HAND)`: the trident raised.
    pub(crate) using_trident: bool,
    /// `LivingEntity.noJumpDelay`.
    no_jump_delay: i32,
    /// The zombie's `ZombieAttackTurtleEggGoal` state.
    pub(crate) egg: crate::entity::mob::chase::zombie::Egg,
}

impl Default for DrownedGoals {
    fn default() -> Self {
        Self {
            searching_for_land: false,
            wants_swim: false,
            target_above: false,
            swimming: false,
            water: IVec3::ZERO,
            beach: Beach::default(),
            stuck: false,
            attack_time: -1,
            see_time: 0,
            using_trident: false,
            no_jump_delay: 0,
            egg: Default::default(),
        }
    }
}

/// `RangedAttackGoal`'s `attackRadius` and interval for the trident.
const TRIDENT_RADIUS: f64 = 10.0;
const TRIDENT_INTERVAL: i32 = 40;

/// `Level.getSeaLevel` of the dimension: the noise settings' sea level.
pub(crate) fn sea_level(ctx: &Ctx) -> i32 {
    use crate::world::terrain::Dimension;
    match ctx.dimension {
        Dimension::Overworld => crate::world::climate::SEA_LEVEL,
        Dimension::Nether => crate::world::nether_features::SEA_LEVEL,
        _ => 0,
    }
}

/// `Vec3i.closerToCenterThan`.
fn closer_to_center(cell: IVec3, pos: DVec3, dist: f64) -> bool {
    (cell.as_dvec3() + DVec3::splat(0.5)).distance_squared(pos) < dist * dist
}

/// `DrownedGoToBeachGoal.isValidTarget`: air above, two high, over a block
/// an entity can stand on.
fn beach_target<W: MobWorld + ?Sized>(world: &W, p: IVec3) -> bool {
    use crate::world::block::Block;
    world.block(p + IVec3::Y) == Some(Block::AIR)
        && world.block(p + IVec3::Y * 2) == Some(Block::AIR)
        && world.block(p).is_some_and(crate::entity::monster_spawns::entity_can_stand_on)
}

impl Mob {
    pub(crate) fn drowned(&self) -> DrownedGoals {
        self.hostile_goals().map(|h| h.drowned).unwrap_or_default()
    }

    fn drowned_mut(&mut self) -> &mut DrownedGoals {
        &mut self.hostile_goals_mut().drowned
    }

    /// Whether the drowned's target is in water (`isInWater`).
    fn drowned_target_wet(&self, ctx: &Ctx) -> Option<bool> {
        match self.hostile_target()? {
            Foe::Player(id) => ctx.players.iter().find(|t| t.id == id).map(|t| t.in_water),
            Foe::Mob(_) => self.hostile_goals().map(|h| h.extra.in_water),
        }
    }

    /// `Drowned.okTarget` for the current target.
    pub(super) fn drowned_ok_target(&self, ctx: &Ctx) -> bool {
        self.drowned_target_wet(ctx).is_some_and(|wet| !super::bright_outside(ctx) || wet)
    }

    /// `wantsToSwim`, the target's height and `updateSwimming` for this
    /// tick (`isUnderWater`: its eyes in water).
    pub(super) fn drowned_pre_goals<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx) {
        let wet = self.drowned_target_wet(ctx).unwrap_or(false);
        let above = self.hostile_view(ctx).is_some_and(|(_, v)| v.pos.y > self.pos.y);
        let under = self.fluid_contact(world, false).eye_in_water;
        let d = self.drowned_mut();
        d.wants_swim = d.searching_for_land || wet;
        d.target_above = above;
        d.swimming = under && d.wants_swim;
    }

    // ------------------------------------------------------------ goals

    /// `DrownedGoToWaterGoal.canUse`: by day, out of water, a water block
    /// among ten random spots within 10 across, 2 up and 5 down.
    pub(super) fn drowned_water_can_use<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx, rng: &mut Rng) -> bool {
        if !super::bright_outside(ctx) || self.touching_water(world) {
            return false;
        }
        let here = self.pos.floor().as_ivec3();
        for _ in 0..10 {
            let x = rng.next_int(20) as i32 - 10;
            let y = 2 - rng.next_int(8) as i32;
            let z = rng.next_int(20) as i32 - 10;
            let p = here + IVec3::new(x, y, z);
            if world.block(p).is_some_and(|b| b.is_water()) {
                self.drowned_mut().water = p;
                return true;
            }
        }
        false
    }

    /// `start`: `moveTo` the water block's bottom centre at 1.0.
    pub(super) fn drowned_water_start<W: MobWorld + ?Sized>(&mut self, world: &W) {
        let speed = self.zombie_goal_speed();
        let at = self.drowned().water;
        self.walk_to(world, at, 0, speed, false);
    }

    /// `DrownedTridentAttackGoal.canUse`: `RangedAttackGoal`'s living
    /// target, holding a trident.
    pub(super) fn trident_can_use(&self, ctx: &Ctx) -> bool {
        self.holds_trident() && self.hostile_view(ctx).is_some_and(|(_, v)| v.alive)
    }

    /// `canContinueToUse`: `canUse()`, or the target alive and the path
    /// still running.
    pub(super) fn trident_can_continue(&self, ctx: &Ctx) -> bool {
        self.trident_can_use(ctx) || self.hostile_view(ctx).is_some_and(|(_, v)| v.alive) && !self.nav.is_done()
    }

    /// `start`: aggressive, the trident raised (`startUsingItem`).
    pub(super) fn trident_start(&mut self) {
        self.drowned_mut().using_trident = true;
    }

    /// `stop`: `seeTime = 0`, `attackTime = -1`, `stopUsingItem`.
    pub(super) fn trident_stop(&mut self) {
        let d = self.drowned_mut();
        d.see_time = 0;
        d.attack_time = -1;
        d.using_trident = false;
    }

    /// `RangedAttackGoal.tick` with a 40-tick interval and a 10-block
    /// radius, then `Drowned.performRangedAttack`.
    pub(super) fn trident_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> (Option<DVec3>, f64) {
        let Some((_, v)) = self.hostile_view(ctx) else { return (None, 0.0) };
        let d2 = self.pos.distance_squared(v.pos);
        let sees = self.sees_view(world, &v);
        let d = self.drowned_mut();
        d.see_time = if sees { d.see_time + 1 } else { 0 };
        let stop = d2 <= TRIDENT_RADIUS * TRIDENT_RADIUS && d.see_time >= 5;
        let wish = if stop {
            self.stop_navigation();
            (None, 0.0)
        } else {
            let speed = self.zombie_goal_speed();
            (self.pursue(world, v.pos, speed, sees, true, rng), speed)
        };
        self.set_look_at(v.pos + DVec3::Y * v.eye, super::super::head::ATTACK_LOOK, super::super::head::ATTACK_LOOK);
        let d = self.drowned_mut();
        d.attack_time -= 1;
        if d.attack_time == 0 {
            if sees {
                // `performRangedAttack`: from its eyes less 0.1 toward the
                // target's `getY(1/3)`, lifted by a fifth of the distance
                // (the trident's own shot does the aim and spread).
                let eye = self.look_eye();
                let from = DVec3::new(self.pos.x, eye.y - 0.1, self.pos.z);
                let aim = DVec3::new(v.pos.x, v.pos.y + v.shape.height / 3.0, v.pos.z);
                self.attack_anim = 0.35;
                events.push(EntityEvent::ThrowTrident { from, target: aim, shooter: self.uid });
                let cue = crate::weapons::Cue::DrownedShoot;
                events.push(EntityEvent::Sound { sound: MobSound::Weapon(cue), pos: eye });
                self.drowned_mut().attack_time = TRIDENT_INTERVAL;
            }
        } else if d.attack_time < 0 {
            d.attack_time = TRIDENT_INTERVAL;
        }
        wish
    }

    /// `DrownedGoToBeachGoal.canUse`: `MoveToBlockGoal.canUse` (its
    /// `nextStartTick`, then the nearest beach block within 8 across and 2
    /// up or down), by night, in water, no lower than 3 below sea level.
    pub(super) fn beach_can_use<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx, rng: &mut Rng) -> bool {
        let found = if self.drowned().beach.next_start > 0 {
            self.drowned_mut().beach.next_start -= 1;
            false
        } else {
            self.drowned_mut().beach.next_start = super::reduced(200 + rng.next_int(200) as i32);
            match self.find_nearest_block(world, 8, 0, 2, beach_target) {
                Some(p) => {
                    self.drowned_mut().beach.block = p;
                    true
                }
                None => false,
            }
        };
        found
            && !super::bright_outside(ctx)
            && self.touching_water(world)
            && self.pos.y >= f64::from(sea_level(ctx) - 3)
    }

    /// `MoveToBlockGoal.canContinueToUse`.
    pub(super) fn beach_can_continue<W: MobWorld + ?Sized>(&self, world: &W) -> bool {
        let b = self.drowned().beach;
        b.try_ticks >= -b.max_stay && b.try_ticks <= 1200 && beach_target(world, b.block)
    }

    /// `start`: no longer searching for land; `moveMobToBlock` (the cell
    /// above it) and the stay limits.
    pub(super) fn beach_start<W: MobWorld + ?Sized>(&mut self, world: &W, rng: &mut Rng) {
        self.drowned_mut().searching_for_land = false;
        let speed = self.zombie_goal_speed();
        let target = self.drowned().beach.block + IVec3::Y;
        self.walk_to(world, target, 1, speed, false);
        let bound = rng.next_int(1200) + 1200;
        let b = &mut self.drowned_mut().beach;
        b.try_ticks = 0;
        b.max_stay = rng.next_int(bound) as i32 + 1200;
    }

    /// `MoveToBlockGoal.tick`: walk to within a block of the cell above
    /// it, planning again every 40 ticks away from it.
    pub(super) fn beach_tick<W: MobWorld + ?Sized>(&mut self, world: &W) -> (Option<DVec3>, f64) {
        let speed = self.zombie_goal_speed();
        let pos = self.pos;
        let b = &mut self.drowned_mut().beach;
        let target = b.block + IVec3::Y;
        let mut replan = false;
        if closer_to_center(target, pos, 1.0) {
            b.try_ticks -= 1;
        } else {
            b.try_ticks += 1;
            replan = b.try_ticks % 40 == 0;
        }
        if replan {
            self.walk_to(world, target, 1, speed, false);
        }
        (self.follow_path(world, speed, false), speed)
    }

    /// `DrownedSwimUpGoal.canUse`: by night, in water, more than 2 below
    /// sea level.
    pub(super) fn swim_up_can_use<W: MobWorld + ?Sized>(&self, world: &W, ctx: &Ctx) -> bool {
        !super::bright_outside(ctx) && self.touching_water(world) && self.pos.y < f64::from(sea_level(ctx) - 2)
    }

    pub(super) fn swim_up_can_continue<W: MobWorld + ?Sized>(&self, world: &W, ctx: &Ctx) -> bool {
        self.swim_up_can_use(world, ctx) && !self.drowned().stuck
    }

    /// `start`: searching for land, not stuck; `stop`: not searching.
    pub(super) fn swim_up_start(&mut self) {
        let d = self.drowned_mut();
        d.searching_for_land = true;
        d.stuck = false;
    }

    pub(super) fn swim_up_stop(&mut self) {
        self.drowned_mut().searching_for_land = false;
    }

    /// `tick`: below a block under sea level, when its path is done or it
    /// is within 2 blocks of the path's end (`closeToNextPos`), a spot up
    /// to 4 across and 8 up or down toward the surface above it
    /// (`DefaultRandomPos.getPosTowards`, PI/2); none found, it is stuck.
    pub(super) fn swim_up_tick<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx, rng: &mut Rng) {
        let sea = sea_level(ctx);
        let close = self.nav.target().is_some_and(|t| t.as_dvec3().distance_squared(self.pos) < 4.0);
        if self.pos.y < f64::from(sea - 1) && (self.nav.is_done() || close) {
            let toward = DVec3::new(self.pos.x, f64::from(sea - 1), self.pos.z);
            match self.pos_towards(world, ctx, rng, 4, 8, toward, std::f64::consts::FRAC_PI_2) {
                Some(p) => {
                    let speed = self.zombie_goal_speed();
                    self.walk_to(world, p, 0, speed, false);
                }
                None => self.drowned_mut().stuck = true,
            }
        }
    }

    /// `RandomStrollGoal(1.0).canUse`: not idle 100 ticks, one roll in
    /// `reducedTickDelay(120)`, then `DefaultRandomPos.getPos(10, 7)` (water
    /// is no obstacle: the drowned's stroll isn't water-avoiding).
    pub(super) fn drowned_stroll_can_use<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
    ) -> bool {
        if self.ai != super::super::Ai::Idle
            || self.head.carrying_mob
            || crate::entity::raid::no_action_time(self) >= 100
            || rng.next_int(super::reduced(self.kind.stroll_interval() as i32) as u32) != 0
        {
            return false;
        }
        let Some(goal) = self.random_pos(world, ctx, rng, 10, 7, false) else { return false };
        let speed = self.zombie_goal_speed();
        if self.walk_to(world, goal, 1, speed, false) {
            self.ai = super::super::Ai::Wander;
            self.ai_timer = 30.0;
            return true;
        }
        false
    }

    // ------------------------------------------------------------ movement

    /// One Java tick of a drowned in water: `DrownedMoveControl.tick`,
    /// `LivingEntity.aiStep`'s jump, then `travel`: `Drowned.travelInWater`
    /// swims under water while it wants to (0.01 of its speed, 0.9 drag),
    /// else `LivingEntity.travelInFluid`.
    pub(crate) fn drowned_water_tick<W: MobWorld + ?Sized>(&mut self, world: &W, dm: &mut DVec3, alive: bool) {
        let d = self.drowned();
        let in_water = self.touching_water(world);
        let contact = self.fluid_contact(world, false);
        {
            let d = self.drowned_mut();
            d.no_jump_delay = (d.no_jump_delay - 1).max(0);
        }
        let mut zza = 0.0;
        if alive && d.wants_swim && in_water {
            if d.target_above || d.searching_for_land {
                dm.y += 0.002;
            }
            match self.move_target() {
                Some(w) => {
                    let (xd, yd, zd) = (w.x - self.pos.x, w.y - self.pos.y, w.z - self.pos.z);
                    let dd = (xd * xd + yd * yd + zd * zd).sqrt();
                    let yd = if dd > 0.0 { yd / dd } else { 0.0 };
                    let want = (zd.atan2(xd).to_degrees() as f32) - 90.0;
                    let r = super::super::swim::rotlerp(self.yrot(), want, 90.0);
                    self.set_yrot(r);
                    let target = self.target_speed() as f32;
                    let speed = self.move_ctl.cur as f32 + 0.125 * (target - self.move_ctl.cur as f32);
                    self.move_ctl.cur = f64::from(speed);
                    let s = f64::from(speed);
                    *dm += DVec3::new(s * xd * 0.005, s * yd * 0.1, s * zd * 0.005);
                    zza = s;
                }
                None => self.move_ctl.cur = 0.0,
            }
        } else if alive {
            if !self.on_ground {
                dm.y -= 0.008;
            }
            // `MoveControl.tick`: toward the wanted position, 90 degrees a
            // tick at most, at the wanted speed; a jump for a step up.
            match self.move_target() {
                Some(w) => {
                    let (xd, yd, zd) = (w.x - self.pos.x, w.y - self.pos.y, w.z - self.pos.z);
                    if xd * xd + yd * yd + zd * zd < 2.500_000_3e-7 {
                        self.move_ctl.cur = 0.0;
                    } else {
                        let want = (zd.atan2(xd).to_degrees() as f32) - 90.0;
                        let r = super::super::swim::rotlerp(self.yrot(), want, 90.0);
                        self.set_yrot(r);
                        self.move_ctl.cur = self.target_speed();
                        zza = self.move_ctl.cur;
                        let width = self.shape().half_width * 2.0;
                        if yd > self.step_height() && xd * xd + zd * zd < width.max(1.0) {
                            self.jump = true;
                        }
                    }
                }
                None => self.move_ctl.cur = 0.0,
            }
        }
        // `aiStep`'s jump in water.
        if std::mem::take(&mut self.jump) && alive {
            let height = contact.water_height;
            let wet = in_water && height > 0.0;
            let threshold = self.fluid_jump_threshold();
            if wet && !(self.on_ground && height <= threshold) {
                dm.y += f64::from(0.04_f32);
            } else if (self.on_ground || wet && height <= threshold) && self.drowned().no_jump_delay == 0 {
                dm.y = dm.y.max(f64::from(0.42_f32));
                self.on_ground = false;
                self.drowned_mut().no_jump_delay = 10;
            }
        } else {
            self.drowned_mut().no_jump_delay = 0;
        }
        let input = DVec3::new(0.0, 0.0, zza);
        if in_water && contact.eye_in_water && d.wants_swim {
            super::super::swim::move_relative(dm, f64::from(0.01_f32), input, self.yrot());
            self.java_move(world, dm, self.step_height());
            *dm *= 0.9;
        } else {
            self.travel_in_fluid(world, dm, input);
        }
    }
}

/// The kinds the drowned's `<AbstractVillager>` goal takes.
pub(super) fn villager(kind: MobKind) -> bool {
    matches!(kind, MobKind::Villager | MobKind::WanderingTrader)
}
