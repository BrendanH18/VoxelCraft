//! v1.0 second gap round R12b: the zombies' whole 26.3 goal table on the
//! shared [`selector`](super::super::selector), replacing Track 2's split
//! scheduling (a two-goal chase selector, a strolling branch and the look
//! goals inferred by the head code).
//!
//! `Zombie.registerGoals` then `addBehaviourGoals`, in registration order
//! (zombies, husks and zombie villagers; `ZombifiedPiglin` replaces
//! `addBehaviourGoals` with its own):
//!
//! | Zombie | Zombified piglin | Goal | Flags |
//! | --- | --- | --- | --- |
//! | 4 | 4 | `ZombieAttackTurtleEggGoal(1.0, 3)` (a `RemoveBlockGoal`, every tick) | `MOVE`, `JUMP` |
//! | 8 | 8 | `LookAtPlayerGoal(Player, 8)` | `LOOK` |
//! | 8 | 8 | `RandomLookAroundGoal` (every tick) | `MOVE`, `LOOK` |
//! | 2 | 1 | `SpearUseGoal` | `MOVE`, `LOOK` |
//! | 3 | 2 | `ZombieAttackGoal` (every tick) | `MOVE`, `LOOK` |
//! | 6 | – | `MoveThroughVillageGoal(1.0, true, 4, canBreakDoors)` | `MOVE` |
//! | 7 | 7 | `WaterAvoidingRandomStrollGoal(1.0)` | `MOVE` |
//!
//! `BreakDoorGoal` (1, no flags) runs beside them as before
//! ([`super::super::door_break`]). The target selector stays the shared
//! chase's (`chase_schedule`: `HurtByTargetGoal` and
//! `NearestAttackableTargetGoal<Player>`, Track 2's Java cadence) with the
//! mob targets the entity pass assigns (`hunt`: villagers); the attack goal
//! runs on whichever it holds, the player first.
use glam::{DVec3, IVec3};

use super::super::selector::{Host, JUMP, LOOK, MOVE, Spec, every_tick, reduced, spec};
use super::super::{Ai, JavaGoals, Mob, MobWorld, Rng};
use super::SpearUse;
use crate::entity::path::Path;
use crate::entity::{Ctx, EntityEvent, MobKind, Target};
use crate::world::block::Block;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Z {
    TurtleEgg,
    Look,
    RandomLook,
    Spear,
    Attack,
    Village,
    Stroll,
}

const ZOMBIE: [Z; 7] = [Z::TurtleEgg, Z::Look, Z::RandomLook, Z::Spear, Z::Attack, Z::Village, Z::Stroll];
const ZOMBIE_SPECS: [Spec; 7] = [
    every_tick(4, MOVE | JUMP),
    spec(8, LOOK),
    every_tick(8, MOVE | LOOK),
    spec(2, MOVE | LOOK),
    every_tick(3, MOVE | LOOK),
    spec(6, MOVE),
    spec(7, MOVE),
];
const ZOMBIFIED: [Z; 6] = [Z::TurtleEgg, Z::Look, Z::RandomLook, Z::Spear, Z::Attack, Z::Stroll];
const ZOMBIFIED_SPECS: [Spec; 6] = [
    every_tick(4, MOVE | JUMP),
    spec(8, LOOK),
    every_tick(8, MOVE | LOOK),
    spec(1, MOVE | LOOK),
    every_tick(2, MOVE | LOOK),
    spec(7, MOVE),
];

fn table(kind: MobKind) -> (&'static [Z], &'static [Spec]) {
    if kind == MobKind::ZombifiedPiglin { (&ZOMBIFIED, &ZOMBIFIED_SPECS) } else { (&ZOMBIE, &ZOMBIE_SPECS) }
}

/// Kinds whose goals run on this table.
pub(crate) fn registered(kind: MobKind) -> bool {
    super::zombie_table(kind)
}

/// Kinds that register `MoveThroughVillageGoal` (not the zombified piglin).
pub(crate) fn walks_villages(kind: MobKind) -> bool {
    matches!(kind, MobKind::Zombie | MobKind::Husk | MobKind::ZombieVillager)
}

/// `RemoveBlockGoal`'s (a `MoveToBlockGoal`'s) state. Goals aren't saved.
/// R12e: the drowned keep theirs on the hostile tables
/// ([`crate::entity::mob::hostile`]).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Egg {
    next_start: i32,
    try_ticks: i32,
    max_stay: i32,
    block: IVec3,
    reached: bool,
    since_reached: i32,
}

/// `MoveThroughVillageGoal`'s state.
#[derive(Clone, Debug, Default)]
struct Village {
    path: Option<Path>,
    poi: IVec3,
    visited: Vec<IVec3>,
}

/// What the entities sense for a zombie's `MoveThroughVillageGoal` before it
/// thinks (only near a village at night): the occupied village POIs
/// (`PoiTypeTags.VILLAGE`, `IS_OCCUPIED`) and the village sections within
/// its reach.
#[derive(Clone, Debug, Default)]
pub(crate) struct VillageSense {
    /// `ServerLevel.isCloseToVillage(pos, 6)`.
    pub near: bool,
    pub pois: Vec<IVec3>,
    pub sections: Vec<IVec3>,
}

impl VillageSense {
    /// `ServerLevel.isVillage`: a village section within one section.
    fn is_village(&self, p: IVec3) -> bool {
        let s = p.div_euclid(IVec3::splat(16));
        self.sections.iter().any(|&v| (v - s).abs().max_element() <= 1)
    }
}

/// The zombie table's goal state (never saved, as in Java).
#[derive(Clone, Debug, Default)]
pub(crate) struct ZombieGoals {
    egg: Egg,
    village: Village,
    pub(crate) sense: Option<VillageSense>,
    /// Target of the current villager hunt. Its actual box also accounts
    /// for babies and the scale attribute.
    pub(crate) villager: Option<(u32, crate::physics::Shape)>,
    /// `MoveThroughVillageGoal.canUse` leaves `setCanOpenDoors(true)` on the
    /// zombie's navigation once it found a target, whatever
    /// `canBreakDoors` is (Java's own behaviour, kept until a reload).
    pub(crate) opens_doors: bool,
}

/// `ZombieAttackTurtleEggGoal`: `MoveToBlockGoal(…, 24, 3)`.
const EGG_SEARCH: i32 = 24;
const EGG_VERTICAL: i32 = 3;
/// `ZombieAttackTurtleEggGoal.acceptedDistance`.
const EGG_REACH: f64 = 1.14;
/// `MoveThroughVillageGoal(…, distanceToPoi 4, …)`.
const POI_DISTANCE: f64 = 4.0;

fn turtle_egg(b: Option<Block>) -> bool {
    b.is_some_and(|b| crate::world::overworld_blocks::egg_stage(b).is_some())
}

/// `RemoveBlockGoal.isValidTarget`: a turtle egg with air above it, two high.
fn egg_target<W: MobWorld + ?Sized>(world: &W, p: IVec3) -> bool {
    turtle_egg(world.block(p))
        && world.block(p + IVec3::Y) == Some(Block::AIR)
        && world.block(p + IVec3::Y * 2) == Some(Block::AIR)
}

/// `PoiManager.find(VILLAGE, hasNotVisited, p, 10, IS_OCCUPIED)`: the first
/// unvisited occupied village POI within 10 blocks (`distSqr`) that
/// `getInRange`'s stream reaches (R12c: R13's
/// [`poi_stream_order`](crate::entity::villager::poi_stream_order): chunks
/// from the square's low corner, x fastest, sections bottom to top, and
/// each type's records in `HashSet` bucket order, the type told by its
/// block), not the nearest.
fn first_poi<W: MobWorld + ?Sized>(world: &W, sense: &VillageSense, visited: &[IVec3], p: IVec3) -> Option<IVec3> {
    let kind_of = |q: IVec3| world.block(q).map(|b| b.base());
    let same_type = |q: IVec3| {
        let section = q.div_euclid(IVec3::splat(16));
        sense.pois.iter().filter(|r| r.div_euclid(IVec3::splat(16)) == section && kind_of(**r) == kind_of(q)).count()
    };
    sense
        .pois
        .iter()
        .copied()
        .filter(|q| !visited.contains(q) && (*q - p).as_i64vec3().length_squared() <= 100)
        .min_by_key(|&q| crate::entity::villager::poi_stream_order(p, 10, q, same_type(q)))
}

/// `Vec3i.closerToCenterThan`.
fn closer_to_center(cell: IVec3, pos: DVec3, dist: f64) -> bool {
    (cell.as_dvec3() + DVec3::splat(0.5)).distance_squared(pos) < dist * dist
}

impl Mob {
    pub(crate) fn zombie_goals(&self) -> Option<&ZombieGoals> {
        match self.java_goals.as_deref() {
            Some(JavaGoals::Zombie(z)) => Some(z),
            _ => None,
        }
    }

    pub(crate) fn zombie_goals_mut(&mut self) -> &mut ZombieGoals {
        let goals = self.java_goals.get_or_insert_with(|| Box::new(JavaGoals::Zombie(ZombieGoals::default())));
        if !matches!(goals.as_ref(), JavaGoals::Zombie(_)) {
            **goals = JavaGoals::Zombie(ZombieGoals::default());
        }
        match goals.as_mut() {
            JavaGoals::Zombie(z) => z,
            _ => unreachable!(),
        }
    }

    /// R12e: the egg goal's state: the zombie table's, or a drowned's on
    /// the hostile tables (`Zombie.registerGoals` gives both the goal).
    fn egg_mut(&mut self) -> &mut Egg {
        if self.kind == MobKind::Drowned {
            &mut self.hostile_goals_mut().drowned.egg
        } else if self.kind == MobKind::Frostbite {
            &mut self.hostile_goals_mut().frostbite.egg
        } else {
            &mut self.zombie_goals_mut().egg
        }
    }

    fn egg(&self) -> Option<&Egg> {
        if self.kind == MobKind::Drowned {
            self.hostile_goals().map(|h| &h.drowned.egg)
        } else if self.kind == MobKind::Frostbite {
            self.hostile_goals().map(|h| &h.frostbite.egg)
        } else {
            self.zombie_goals().map(|z| &z.egg)
        }
    }

    /// `RemoveBlockGoal.canUse`: under `mobGriefing`, once its
    /// `nextStartTick` ran out, the nearest turtle egg in
    /// `MoveToBlockGoal`'s search order (then it waits `reducedTickDelay(20)`
    /// before the next start, or `reducedTickDelay(200 + nextInt(200))` when
    /// it found none).
    pub(crate) fn egg_can_use<W: MobWorld + ?Sized>(&mut self, world: &W, rng: &mut Rng) -> bool {
        if !self.griefing {
            return false;
        }
        let g = &mut self.egg_mut();
        if g.next_start > 0 {
            g.next_start -= 1;
            return false;
        }
        match self.find_nearest_block(world, EGG_SEARCH, 0, EGG_VERTICAL, egg_target) {
            Some(p) => {
                let g = &mut self.egg_mut();
                g.block = p;
                g.next_start = reduced(20);
                true
            }
            None => {
                self.egg_mut().next_start = reduced(200 + rng.next_int(200) as i32);
                false
            }
        }
    }

    /// `MoveToBlockGoal.canContinueToUse`.
    pub(crate) fn egg_can_continue<W: MobWorld + ?Sized>(&self, world: &W) -> bool {
        self.egg().is_some_and(|g| g.try_ticks >= -g.max_stay && g.try_ticks <= 1200 && egg_target(world, g.block))
    }

    /// `MoveToBlockGoal.start` and `RemoveBlockGoal.start`: walk to the cell
    /// above the egg.
    pub(crate) fn egg_start<W: MobWorld + ?Sized>(&mut self, world: &W, rng: &mut Rng) {
        let speed = self.zombie_goal_speed();
        let g = &mut self.egg_mut();
        g.try_ticks = 0;
        g.since_reached = 0;
        let bound = rng.next_int(1200) + 1200;
        g.max_stay = rng.next_int(bound) as i32 + 1200;
        let target = g.block + IVec3::Y;
        self.walk_to(world, target, 1, speed, false);
    }

    /// `MoveToBlockGoal.tick` then `RemoveBlockGoal.tick` (every tick): walk
    /// to within 1.14 of the cell above the egg, replanning every 40 ticks
    /// away from it; there, stamp on the egg at the feet (or below, beside,
    /// or two below) — 0.3 up on odd ticks after the first, 0.3 down on even
    /// ones, the egg crumbling — and break it after 60 ticks.
    pub(crate) fn egg_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> (Option<DVec3>, f64) {
        let speed = self.zombie_goal_speed();
        let pos = self.pos;
        let g = &mut self.egg_mut();
        let target = g.block + IVec3::Y;
        let mut replan = false;
        if closer_to_center(target, pos, EGG_REACH) {
            g.reached = true;
            g.try_ticks -= 1;
        } else {
            g.reached = false;
            g.try_ticks += 1;
            replan = g.try_ticks % 40 == 0;
        }
        let reached = g.reached;
        if replan {
            self.walk_to(world, target, 1, speed, false);
        }
        // `getPosWithBlock`: the feet, below, west, east, north, south, two below.
        let feet = self.pos.floor().as_ivec3();
        let eat = [IVec3::ZERO, IVec3::NEG_Y, IVec3::NEG_X, IVec3::X, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_Y * 2]
            .into_iter()
            .map(|d| feet + d)
            .find(|&p| turtle_egg(world.block(p)));
        if reached && let Some(eat) = eat {
            let since = self.egg_mut().since_reached;
            let tick = crate::knockback::TICK_RATE;
            if since > 0 {
                self.vel.y = 0.3 * tick;
                // Three `ItemParticleOption(EGG)` particles over the egg.
                for _ in 0..3 {
                    let mut d = || f64::from(rng.next_f32() - 0.5) * 0.08 * tick;
                    let vel = DVec3::new(d(), d(), d());
                    let at = eat.as_dvec3() + DVec3::new(0.5, 0.7, 0.5);
                    events.push(EntityEvent::ItemParticle { pos: at, vel, item: crate::item::Item::EGG });
                }
            }
            if since % 2 == 0 {
                self.vel.y = -0.3 * tick;
                // R16c: `playDestroyProgressSound` every sixth tick:
                // `ZOMBIE_DESTROY_EGG` (0.5, 0.9–1.1, `HOSTILE`).
                if since % 6 == 0 {
                    let at = eat.as_dvec3() + DVec3::splat(0.5);
                    let sound = crate::entity::MobSound::Event(crate::event_cues::Cue::ZombieDestroyEgg);
                    events.push(EntityEvent::Sound { sound, pos: at });
                }
            }
            if since > 60 {
                // `level.removeBlock(eatPos, false)` and the turtle egg's break.
                events.push(EntityEvent::ZombieBrokeEgg { cell: eat });
            }
            self.egg_mut().since_reached += 1;
        }
        (self.follow_path(world, speed, false), speed)
    }

    /// `RemoveBlockGoal.stop`: `fallDistance = 1`.
    pub(crate) fn egg_stop(&mut self) {
        self.fall_distance = 1.0;
    }

    /// The goals' speed modifier 1 on the zombie's movement speed (the
    /// chase's, a baby's 50% faster).
    pub(crate) fn zombie_goal_speed(&self) -> f64 {
        self.kind.chase_speed() * if self.baby { 1.5 } else { 1.0 }
    }

    /// `MoveThroughVillageGoal.canUse` (at night only, near a village): a
    /// spot within 15 blocks across and 7 up or down (`LandRandomPos`) in a
    /// village, scored by how near the mob an unvisited occupied village POI
    /// within 10 of it is; that POI, a path to it (with the doors the
    /// zombie can break), or failing that a path 10 toward it
    /// (`DefaultRandomPos.getPosTowards`), cut short at its first wooden
    /// door.
    fn village_can_use<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx, rng: &mut Rng) -> bool {
        if !walks_villages(self.kind) || !self.kind.walks_paths() {
            return false;
        }
        let z = self.zombie_goals_mut();
        // `updateVisited`.
        if z.village.visited.len() > 15 {
            z.village.visited.remove(0);
        }
        if ctx.bright_for_goals() {
            return false;
        }
        let Some(sense) = z.sense.clone().filter(|s| s.near) else { return false };
        let visited = z.village.visited.clone();
        let here = self.pos.floor().as_ivec3();
        let find = |p: IVec3| first_poi(world, &sense, &visited, p);
        let scorer = |p: IVec3| {
            if !sense.is_village(p) {
                return f64::NEG_INFINITY;
            }
            find(p).map_or(f64::NEG_INFINITY, |q| -((q - here).as_i64vec3().length_squared() as f64))
        };
        let Some(land) = self.random_pos_by(world, rng, 15, 7, true, scorer) else { return false };
        let Some(poi) = find(land) else { return false };
        let speed = self.zombie_goal_speed();
        let mut caps = self.caps(false);
        caps.can_open_doors = self.attrs.can_break_doors;
        let mover = self.mover(speed);
        let mut path = self.nav.create_path(world, &caps, &mover, poi, 0);
        if path.is_none() {
            let toward = poi.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
            let Some(step) = self.pos_towards(world, ctx, rng, 10, 7, toward, std::f64::consts::FRAC_PI_2) else {
                return false;
            };
            path = self.nav.create_path(world, &caps, &mover, step, 0);
        }
        // `navigation.setCanOpenDoors(true)` after each `createPath`.
        self.zombie_goals_mut().opens_doors = true;
        let Some(mut path) = path else { return false };
        // Cut at the first wooden door the path walks through.
        if let Some(node) =
            path.nodes.iter().find(|n| world.block(n.pos + IVec3::Y).is_some_and(super::super::door_break::wooden_door))
        {
            let caps = self.caps(false);
            match self.nav.create_path(world, &caps, &mover, node.pos, 0) {
                Some(p) => path = p,
                None => return false,
            }
        }
        let z = self.zombie_goals_mut();
        z.village.poi = poi;
        z.village.path = Some(path);
        true
    }

    /// `MoveThroughVillageGoal.canContinueToUse`: the path runs and the POI
    /// is 4 blocks plus the mob's width away or more.
    fn village_can_continue(&self) -> bool {
        let Some(z) = self.zombie_goals() else { return false };
        !self.nav.is_done() && !closer_to_center(z.village.poi, self.pos, self.shape().half_width * 2.0 + POI_DISTANCE)
    }

    /// `MoveThroughVillageGoal.start`: `moveTo(path, 1.0)`.
    fn village_start<W: MobWorld + ?Sized>(&mut self, world: &W) {
        let speed = self.zombie_goal_speed();
        let path = self.zombie_goals_mut().village.path.take();
        let mover = self.mover(speed);
        self.nav.move_to(world, path, &mover);
        self.nav.speed = speed;
    }

    /// `MoveThroughVillageGoal.stop`: the POI counts as visited once the
    /// path ran out or it is within 4 blocks.
    fn village_stop(&mut self) {
        let done = self.nav.is_done();
        let pos = self.pos;
        let z = self.zombie_goals_mut();
        if done || closer_to_center(z.village.poi, pos, POI_DISTANCE) {
            let poi = z.village.poi;
            z.village.visited.push(poi);
        }
    }

    /// `WaterAvoidingRandomStrollGoal.canUse` (the zombie's own `noActionTime`
    /// and its one chance in `reducedTickDelay(120)`), as the registered
    /// tables run it.
    fn zombie_stroll_can_use<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx, rng: &mut Rng) -> bool {
        self.ai == Ai::Idle
            && !self.head.carrying_mob
            && self.idle < 5.0
            && rng.next_int(reduced(self.kind.stroll_interval() as i32) as u32) == 0
            && self.try_stroll(world, ctx, rng)
    }

    /// `Mob.updateControlFlags`: a mob passenger steering disables `MOVE`,
    /// `LOOK` and `JUMP`; riding a boat disables `JUMP`.
    fn zombie_control_flags(&mut self) {
        let controlled = self.head.carrying_mob;
        let sel = &mut self.goals.sel;
        sel.set_control_flags(MOVE | LOOK, !controlled);
        sel.set_control_flags(JUMP, !controlled && !self.head.in_boat);
    }

    /// The zombie table for one tick, after the target selector (`target`,
    /// the player `chase_schedule` holds, else the entity pass's `hunt`) on
    /// the selector's full update `full`. `Some` is this tick's movement
    /// from a goal that moves the zombie; `None` leaves the stroll's path
    /// (or standing still) to [`Mob::think`].
    #[allow(clippy::too_many_arguments)]
    pub(in crate::entity::mob) fn zombie_table_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        target: Option<&Target>,
        speed: f64,
        full: bool,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> Option<(Option<DVec3>, f64)> {
        let (slots, specs) = table(self.kind);
        self.zombie_control_flags();
        let mut sel = self.goals.sel;
        let mut host = Table { m: self, world, ctx, t: target, speed, rng, events, slots, wish: None };
        sel.tick(specs, full, &mut host);
        let wish = host.wish;
        self.goals.sel = sel;
        if wish.is_some() {
            return wish;
        }
        let running = |z: Z| slots.iter().position(|&s| s == z).is_some_and(|i| sel.running(i));
        // Between its full updates `SpearUseGoal` doesn't tick, but the
        // navigation it set keeps walking.
        if running(Z::Spear) && self.spear.is_some() && self.riding.is_none() {
            let s = self.spear.as_ref().map_or(1.0, |s| s.speed);
            let speed = speed * s;
            return Some((self.follow_path(world, speed, true), speed));
        }
        if running(Z::Village) {
            let speed = self.zombie_goal_speed();
            return Some((self.follow_path(world, speed, false), speed));
        }
        None
    }
}

/// The zombie table as the selector's host.
struct Table<'a, W: MobWorld + ?Sized> {
    m: &'a mut Mob,
    world: &'a W,
    ctx: &'a Ctx,
    t: Option<&'a Target>,
    speed: f64,
    rng: &'a mut Rng,
    events: &'a mut Vec<EntityEvent>,
    slots: &'static [Z],
    wish: Option<(Option<DVec3>, f64)>,
}

impl<W: MobWorld + ?Sized> Host for Table<'_, W> {
    fn can_use(&mut self, goal: usize) -> bool {
        let (world, ctx) = (self.world, self.ctx);
        match self.slots[goal] {
            Z::TurtleEgg => self.m.egg_can_use(world, self.rng),
            Z::Look => self.m.look_slot_can_use(world, ctx, self.rng, 0),
            Z::RandomLook => self.m.look_slot_can_use(world, ctx, self.rng, 1),
            // `SpearUseGoal.canUse`: a target, a kinetic weapon, not using it.
            Z::Spear => self.t.is_some() && self.m.holds_spear().is_some() && self.m.spear_use.is_none(),
            Z::Attack => match self.t {
                Some(t) => self.m.melee_can_use(world, t, self.speed),
                None => self.m.hunt.is_some(),
            },
            Z::Village => self.m.village_can_use(world, ctx, self.rng),
            Z::Stroll => self.m.zombie_stroll_can_use(world, ctx, self.rng),
        }
    }

    fn can_continue(&mut self, goal: usize) -> bool {
        let (world, ctx) = (self.world, self.ctx);
        match self.slots[goal] {
            Z::TurtleEgg => self.m.egg_can_continue(world),
            Z::Look => self.m.look_slot_can_continue(ctx, 0),
            Z::RandomLook => self.m.look_slot_can_continue(ctx, 1),
            Z::Spear => self.t.is_some() && self.m.holds_spear().is_some() && self.m.spear.is_some_and(|s| !s.done),
            Z::Attack => match self.t {
                Some(t) => self.m.melee_can_continue(t),
                None => self.m.hunt.is_some(),
            },
            Z::Village => self.m.village_can_continue(),
            // `RandomStrollGoal.canContinueToUse`: the path runs.
            Z::Stroll => self.m.ai == Ai::Wander && self.m.path_move,
        }
    }

    fn start(&mut self, goal: usize) {
        match self.slots[goal] {
            Z::TurtleEgg => self.m.egg_start(self.world, self.rng),
            // `look_slot_can_use` started them.
            Z::Look | Z::RandomLook => {}
            Z::Spear => self.m.spear = Some(SpearUse::new()),
            Z::Attack => self.m.melee_start(),
            Z::Village => self.m.village_start(self.world),
            // `try_stroll` set off in `canUse`; `start` follows its path.
            Z::Stroll => self.m.path_move = true,
        }
    }

    fn stop(&mut self, goal: usize) {
        match self.slots[goal] {
            Z::TurtleEgg => {
                self.m.egg_stop();
                self.m.stop_navigation();
            }
            Z::Look => self.m.look_slot_stop(0),
            Z::RandomLook => self.m.look_slot_stop(1),
            Z::Spear => {
                self.m.spear = None;
                self.m.spear_use = None;
                self.m.stop_navigation();
            }
            Z::Attack => {
                self.m.melee.running = false;
                self.m.stop_navigation();
            }
            Z::Village => {
                self.m.village_stop();
                self.m.stop_navigation();
            }
            Z::Stroll => {
                self.m.path_move = false;
                if self.m.ai == Ai::Wander {
                    self.m.ai = Ai::Idle;
                    self.m.ai_timer = 0.0;
                }
                self.m.nav.stop();
            }
        }
    }

    fn tick(&mut self, goal: usize) {
        match self.slots[goal] {
            Z::TurtleEgg => self.wish = Some(self.m.egg_tick(self.world, self.rng, self.events)),
            Z::Look => self.m.look_slot_tick(self.ctx, 0),
            Z::RandomLook => self.m.look_slot_tick(self.ctx, 1),
            Z::Spear => {
                if let Some(t) = self.t {
                    self.wish = Some(self.m.spear_tick(self.world, self.ctx, t, self.rng));
                }
            }
            Z::Attack => match self.t {
                Some(t) => {
                    // `MeleeAttackGoal.tick`: `setLookAt(target, 30, 30)`.
                    self.m.set_look_at(
                        t.pos + DVec3::Y * super::super::head::player_eye(t),
                        super::super::head::ATTACK_LOOK,
                        super::super::head::ATTACK_LOOK,
                    );
                    self.wish = Some(self.m.melee_tick(self.world, t, self.speed, self.rng, self.events));
                }
                None => self.wish = self.m.hunt_step(self.world, self.rng),
            },
            Z::Village | Z::Stroll => {}
        }
    }
}

#[cfg(test)]
mod tests;
