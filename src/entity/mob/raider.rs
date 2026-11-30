//! v0.15 Track E: the raiders' movement goals when they have nothing to
//! attack (Java 26.3 `Raider` and `PatrollingMonster`), in goal priority
//! order: `ObtainRaidLeaderBannerGoal` (1), `PathfindToRaidGoal` (3),
//! `RaiderMoveThroughVillageGoal` and `LongDistancePatrolGoal` (4). The
//! raid tick (`entity::raid`) fills in each raider's raid centre, village
//! flag, home to walk to, banner to fetch and patrol companions;
//! `HoldGroundAttackGoal` runs before the attack goals.
use super::*;
use crate::entity::raid;

/// A goal's movement this tick (`think`'s direction and speed).
type Wish = (Option<DVec3>, f64);

impl Mob {
    /// The raid and patrol movement goals for a raider without a target.
    /// `None` leaves it to its other goals.
    pub(super) fn raider_goals<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
    ) -> Option<(Option<DVec3>, f64)> {
        // v1.0 gap Track 2d: each goal holds `MOVE` at its priority; a
        // running idle look goal holding `MOVE` at that priority or better
        // (the witch's `RandomLookAroundGoal`, 3) keeps it from starting, so
        // it isn't run at all (`GoalSelector` checks flags before `canUse`).
        let (wish, priority) = self.raider_goal(world, ctx, rng)?;
        let Some(wish) = wish else {
            self.stop_navigation();
            return None;
        };
        self.head.move_priority = Some(priority);
        Some(wish)
    }

    fn raider_goal<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx, rng: &mut Rng) -> Option<(Option<Wish>, u8)> {
        if !crate::entity::illager::is_raider(self.kind) || self.riding.is_some() {
            return None;
        }
        let s = self.illager.as_ref()?;
        let r = &s.raider;
        // `ObtainRaidLeaderBannerGoal`, at 1.15.
        if let Some(banner) = r.banner_target {
            if !self.idle_look_allows(1, false) {
                return Some((None, 1));
            }
            self.stop_village_walk();
            let speed = self.goal_speed(raid::BANNER_WALK_SPEED);
            return Some((Some((self.pursue(world, banner, speed, true, false, rng), speed)), 1));
        }
        // `PathfindToRaidGoal`: outside the village, a random spot up to 15
        // blocks toward the centre, at 1.0. It replaces a running village
        // walk (priority 3 over 4).
        if let Some(center) = r.raid_center
            && !r.in_village
        {
            if !self.idle_look_allows(3, false) {
                return Some((None, 3));
            }
            self.stop_village_walk();
            let speed = self.goal_speed(1.0);
            // R13: with no spot found this tick the goal holds, unmoving.
            let Some(goal) = self.raid_step_toward(world, ctx, center, rng) else {
                return Some((Some((None, 0.0)), 3));
            };
            return Some((Some((self.pursue(world, goal, speed, true, false, rng), speed)), 3));
        }
        // `RaiderMoveThroughVillageGoal(1.05, 1)` (R13b: Java's lifecycle).
        let walking = self
            .illager
            .as_ref()
            .is_some_and(|s| s.raider.village_target.is_some() || !s.raider.village_near.is_empty());
        if walking && !self.idle_look_allows(4, false) {
            return Some((None, 4));
        }
        if let Some(wish) = self.village_walk(world, ctx, rng) {
            return Some((Some(wish), 4));
        }
        if self.illager.as_ref().is_some_and(|s| s.raider.raid_center.is_some()) {
            return None;
        }
        if !self.idle_look_allows(4, false) {
            return Some((None, 4));
        }
        self.patrol_goal(world, rng).map(|w| (Some(w), 4))
    }

    /// R13b: `RaiderMoveThroughVillageGoal(1.05, 1)`. On the selector's
    /// full update a running walk continues while its navigation isn't
    /// done, it has no target and it is farther than its width plus 1 from
    /// the home's centre and isn't `stuck`; `stop` remembers the home among
    /// the last three visited when within 1 of its centre. A stopped walk
    /// can start again with the home the raid tick drew (`canUse`):
    /// `start` resets `noActionTime` and walks to the home; when the walk
    /// is done (`tick`) it walks to `DefaultRandomPos.getPosTowards(16, 7,
    /// home, PI/10)`, else `(8, 7, home, PI/2)`, else it is stuck.
    pub(super) fn village_walk<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx, rng: &mut Rng) -> Option<Wish> {
        let full = self.goals.full(self.uid);
        let width = self.shape().half_width * 2.0;
        let s = self.illager.as_ref()?;
        if let Some(home) = s.raider.village_target
            && full
        {
            let centre = home.as_dvec3() + DVec3::splat(0.5);
            let near = centre.distance_squared(self.pos) < (width + 1.0) * (width + 1.0);
            if self.nav.is_done() || near || s.raider.village_stuck {
                self.stop_village_walk();
            }
        }
        // `canUse` on the full update, after any `stop`.
        let started = {
            let r = &mut self.illager.as_mut()?.raider;
            let near = std::mem::take(&mut r.village_near);
            let pick = if r.village_target.is_none() && full && !near.is_empty() {
                raid::draw_village_home(&near, &mut r.visited, rng)
            } else {
                None
            };
            match pick {
                Some(home) => {
                    r.village_target = Some(home);
                    r.village_stuck = false;
                    r.village_walk = Some(home.as_dvec3());
                    true
                }
                None => false,
            }
        };
        let home = self.illager.as_ref()?.raider.village_target?;
        if started {
            // `start`: `setNoActionTime(0)` and `moveTo(poiPos)`.
            self.idle = 0.0;
            self.stop_navigation();
        }
        let speed = self.goal_speed(raid::VILLAGE_WALK_SPEED);
        let goal = self.illager.as_ref()?.raider.village_walk.unwrap_or(home.as_dvec3());
        let mut dir = self.pursue(world, goal, speed, true, false, rng);
        // `tick` (on full updates): a done walk heads on toward the home.
        if (full || started) && self.nav.is_done() {
            let towards = home.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
            let next = self
                .pos_towards(world, ctx, rng, 16, 7, towards, std::f64::consts::PI / 10.0)
                .or_else(|| self.pos_towards(world, ctx, rng, 8, 7, towards, std::f64::consts::FRAC_PI_2));
            let r = &mut self.illager.as_mut()?.raider;
            match next {
                Some(p) => {
                    let at = p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
                    r.village_walk = Some(at);
                    dir = self.pursue(world, at, speed, true, false, rng);
                }
                None => r.village_stuck = true,
            }
        }
        Some((dir, speed))
    }

    /// R13b: `RaiderMoveThroughVillageGoal.stop`: within 1 of the home's
    /// centre it joins the homes visited.
    pub(super) fn stop_village_walk(&mut self) {
        let pos = self.pos;
        let Some(s) = self.illager.as_mut() else { return };
        let r = &mut s.raider;
        if let Some(home) = r.village_target.take() {
            if (home.as_dvec3() + DVec3::splat(0.5)).distance_squared(pos) < 1.0 {
                r.visited.push(home);
            }
            r.village_walk = None;
            r.village_stuck = false;
        }
    }

    /// `PathfindToRaidGoal.tick`: when the last walk is done,
    /// `DefaultRandomPos.getPosTowards(mob, 15, 4, centre's bottom centre,
    /// PI / 2)` (R13: R10's port of it, with Java's ten tries, stable
    /// ground and walk values, in place of a point on the column surface).
    pub(super) fn raid_step_toward<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        center: IVec3,
        rng: &mut Rng,
    ) -> Option<DVec3> {
        let s = self.illager.as_mut().unwrap();
        if let Some(goal) = s.raider_walk.filter(|g| (*g - self.pos).with_y(0.0).length() > 1.5) {
            return Some(goal);
        }
        let towards = center.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        let cell = self.pos_towards(world, ctx, rng, 15, 4, towards, std::f64::consts::FRAC_PI_2)?;
        let goal = cell.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        self.illager.as_mut().unwrap().raider_walk = Some(goal);
        Some(goal)
    }

    /// `PatrollingMonster.LongDistancePatrolGoal`: patrol members walk
    /// toward the patrol target, curving around it; the leader picks a new
    /// target within 10 blocks of the old and hands each step to its
    /// companions; a member with no companions stops patrolling.
    pub(super) fn patrol_goal<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        rng: &mut Rng,
    ) -> Option<(Option<DVec3>, f64)> {
        let s = self.illager.as_mut()?;
        let r = &mut s.raider;
        if r.patrol_cooldown > 0 {
            r.patrol_cooldown -= 1;
        }
        if !r.patrolling || r.patrol_target.is_none() || r.patrol_cooldown > 0 || r.raid_active {
            return None;
        }
        let leader = r.patrol_leader;
        let speed_mod = if leader { raid::PATROL_LEADER_SPEED } else { raid::PATROL_SPEED };
        let walking = s.raider_walk.filter(|g| (*g - self.pos).with_y(0.0).length() > 1.5);
        if walking.is_none() {
            if !r.companions {
                r.patrolling = false;
                return None;
            }
            let target = r.patrol_target.unwrap();
            let target_v = target.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
            if leader && target_v.distance(self.pos) < raid::PATROL_ARRIVE {
                // `findPatrolTarget`.
                r.patrol_target = Some(
                    self.pos.floor().as_ivec3()
                        + IVec3::new(
                            raid::PATROL_TARGET_OFFSET + rng.next_int(raid::PATROL_TARGET_SPREAD) as i32,
                            0,
                            raid::PATROL_TARGET_OFFSET + rng.next_int(raid::PATROL_TARGET_SPREAD) as i32,
                        ),
                );
                return None;
            }
            // `distance.yRot(90.0F)`: Java passes 90 as radians.
            let d = self.pos - target_v;
            let (sin, cos) = (raid::PATROL_TURN_DEGREES.sin() as f64, raid::PATROL_TURN_DEGREES.cos() as f64);
            let turned = DVec3::new(d.x * cos + d.z * sin, d.y, d.z * cos - d.x * sin);
            let long = turned * raid::PATROL_TURN_SCALE + target_v;
            let step = (long - self.pos).normalize_or_zero() * raid::PATROL_STEP + self.pos;
            let cell = step.floor().as_ivec3();
            let y = world.surface(cell.x, cell.z).map_or(cell.y, |t| t + 1);
            let path_target = IVec3::new(cell.x, y, cell.z);
            if leader {
                r.patrol_step = Some(path_target);
            }
            s.raider_walk = Some(path_target.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
        }
        let goal = self.illager.as_ref().unwrap().raider_walk.unwrap();
        let speed = self.goal_speed(speed_mod);
        let dir = self.pursue(world, goal, speed, true, false, rng);
        if dir.is_none() && self.nav.is_done() {
            // `moveRandomly` and the 200-tick cooldown after a failed path.
            let s = self.illager.as_mut().unwrap();
            s.raider.patrol_cooldown = raid::PATROL_FAILED_COOLDOWN;
            let wander = self.pos.floor().as_ivec3()
                + IVec3::new(
                    raid::PATROL_WANDER_OFFSET + rng.next_int(raid::PATROL_WANDER_SPREAD) as i32,
                    0,
                    raid::PATROL_WANDER_OFFSET + rng.next_int(raid::PATROL_WANDER_SPREAD) as i32,
                );
            let y = world.surface(wander.x, wander.z).map_or(wander.y, |t| t + 1);
            s.raider_walk = Some(DVec3::new(f64::from(wander.x) + 0.5, f64::from(y), f64::from(wander.z) + 0.5));
        }
        Some((dir, speed))
    }

    /// `Raider.HoldGroundAttackGoal(10)` for pillagers and vindicators on
    /// patrol outside a raid: with a target, not aggressive and not last
    /// hurt by a player (R13b: `getLastHurtByMob`), it starts on the
    /// selector's full update, stops its navigation and shouts the target
    /// to every raider within 8 blocks; while the target is beyond 10 blocks
    /// it watches it (30, 30) and grumbles one tick in 50, and within 10 it
    /// turns aggressive. It stops on a full update once it no longer
    /// applies, shouting the target again with `setAggressive(true)` to
    /// those raiders and itself. Returns whether it holds `MOVE`.
    pub(super) fn hold_ground(
        &mut self,
        target: Option<(DVec3, crate::entity::nether::Foe)>,
        full: bool,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> bool {
        if !matches!(self.kind, MobKind::Pillager | MobKind::Vindicator) {
            return false;
        }
        let hurt_by_player = self
            .hurt_by
            .filter(|_| self.hurt_by_mob_ticks <= HURT_BY_MEMORY)
            .is_some_and(|(foe, _)| matches!(foe, super::goals::Foe::Player(_)));
        let Some(s) = self.illager.as_mut() else { return false };
        let applies =
            target.is_some() && s.raider.raid.is_none() && s.raider.patrolling && !s.aggressive && !hurt_by_player;
        if s.holding && full && !applies {
            // `stop`.
            s.holding = false;
            if let Some((_, foe)) = target {
                s.shout = Some((foe, true));
                s.aggressive = true;
            }
        }
        if !s.holding && full && applies {
            // `start`.
            s.holding = true;
            s.shout = target.map(|(_, foe)| (foe, false));
            self.stop_navigation();
        }
        let Some(s) = self.illager.as_mut() else { return false };
        if !s.holding {
            return false;
        }
        // `tick`, every tick (`requiresUpdateEveryTick`).
        if let Some((at, _)) = target {
            if (at - self.pos).length_squared() > raid::HOLD_GROUND_RADIUS * raid::HOLD_GROUND_RADIUS {
                if rng.next_int(50) == 0 {
                    let sound = self.voiced(MobSound::Ambient(self.kind));
                    events.push(EntityEvent::Sound { sound, pos: self.pos + DVec3::Y * (self.shape().height * 0.8) });
                }
            } else {
                s.aggressive = true;
            }
        }
        true
    }
}

/// `LivingEntity`'s 100 ticks of `lastHurtByMob`.
const HURT_BY_MEMORY: u32 = 100;
