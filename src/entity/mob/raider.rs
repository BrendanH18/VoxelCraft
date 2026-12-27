//! v0.15 Track E: the raiders' movement goals when they have nothing to
//! attack (Java 26.3 `Raider` and `PatrollingMonster`):
//! `ObtainRaidLeaderBannerGoal` (1), `PathfindToRaidGoal` (3),
//! `RaiderMoveThroughVillageGoal` and `LongDistancePatrolGoal` (4). The
//! raid tick (`entity::raid`) fills in each raider's raid centre, village
//! flag, home to walk to, banner to fetch and patrol companions. Since
//! R12e (the witch) and v1.2 Track 1 (the illagers and ravagers) the shared
//! selector runs them from each kind's table ([`super::hostile`]); these
//! are their bodies.
use super::*;
use crate::entity::raid;
use crate::world::heightmap::Heightmap;

/// A goal's movement this tick (`think`'s direction and speed).
type Wish = (Option<DVec3>, f64);

impl Mob {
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
            let y = world.loaded_heightmap(Heightmap::MotionBlockingNoLeaves, cell.x, cell.z).unwrap_or(cell.y);
            let path_target = cell.with_y(y);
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
            let y = world.loaded_heightmap(Heightmap::MotionBlockingNoLeaves, wander.x, wander.z).unwrap_or(wander.y);
            s.raider_walk = Some(DVec3::new(f64::from(wander.x) + 0.5, f64::from(y), f64::from(wander.z) + 0.5));
        }
        Some((dir, speed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::test_util::Grid;

    #[test]
    fn patrol_steps_and_random_retries_use_the_no_leaves_heightmap() {
        let mut world = Grid::flat(1);
        let step = IVec3::new(10, 1, 3);
        for (roof, y) in [
            (Block::GLASS, 7),
            (Block::LEAVES, 1),
            (Block::LEAVES.with_water(true), 7),
            (crate::java_registry::block("stone_pressure_plate", "").unwrap(), 7),
            (crate::world::overworld_blocks::snow_layer(8), 1),
            (Block::TORCH, 1),
        ] {
            let mut m = Mob::new(MobKind::Pillager, DVec3::new(0.5, 1.0, 0.5), 0.0);
            let r = &mut m.illager.as_mut().unwrap().raider;
            r.patrol_leader = true;
            r.patrolling = true;
            r.companions = true;
            r.patrol_target = Some(IVec3::new(100, 1, 0));
            // An airborne walker fails to start a path and rolls moveRandomly.
            m.on_ground = false;
            let mut rng = Rng::new(7);
            let mut rolls = rng.clone();
            let retry = IVec3::new(rolls.next_int(16) as i32 - 8, 1, rolls.next_int(16) as i32 - 8);
            world.set(step.with_y(6), roof);
            world.set(retry.with_y(6), roof);
            m.patrol_goal(&world, &mut rng).unwrap();
            let s = m.illager.as_ref().unwrap();
            assert_eq!(s.raider.patrol_step, Some(step.with_y(y)), "{roof:?}");
            assert_eq!(s.raider.patrol_cooldown, raid::PATROL_FAILED_COOLDOWN);
            assert_eq!(s.raider_walk.unwrap().floor().as_ivec3(), retry.with_y(y), "{roof:?}");
        }
    }
}
