//! Java 26.3 turtle goals (`Turtle.registerGoals`). R11e (v1.0 second gap
//! round) moved them onto the shared selector ([`super::selector`]); the
//! table is [`TURTLE`], in registration order:
//!
//! | Priority | Goal | Flags | Here |
//! |---|---|---|---|
//! | 0 | `TurtlePanicGoal` (1.2) | move | own: [`PANIC`] |
//! | 1 | `TurtleBreedGoal` (1.0) | move, look | the shared `BreedGoal` |
//! | 1 | `TurtleLayEggGoal` (1.0, 16 blocks) | move, jump (every tick) | `goals::Goal::LayEgg` |
//! | 2 | `TemptGoal` (1.1, seagrass) | move, look | the shared `TemptGoal` |
//! | 3 | `TurtleGoToWaterGoal` (1.0, 24 blocks) | move, jump (every tick) | `goals::Goal::GoToWater` |
//! | 4 | `TurtleGoHomeGoal` (1.0) | none | own: [`GO_HOME`] |
//! | 7 | `TurtleTravelGoal` (1.0) | none | own: [`TRAVEL`] |
//! | 8 | `LookAtPlayerGoal` (8) | look | the shared look goal |
//! | 9 | `TurtleRandomStrollGoal` (1.0, every 100) | move | own: [`STROLL`] |
//!
//! Going home and travelling have no flags, so they run beside whatever
//! move goal is running and plan a leg only when navigation is done, as in
//! Java; the turtle follows whichever path was planned last.
//!
//! Java saves only `home_pos` and `has_egg` (VoxelCraft's `animals::State`
//! `home` and `pregnant`); everything here is transient.
use glam::{DVec3, IVec3};

use super::registered::{Reg, Slot as S, r};
use super::selector::{JUMP, LOOK, MOVE, every_tick, reduced, spec};
use super::{Ai, JavaGoals, Mob};
use crate::entity::{Ctx, MobWorld, Rng};
use crate::world::block::Block;

/// `MoveToBlockGoal`'s search and stay state.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct MoveToBlock {
    next_start: i32,
    try_ticks: i32,
    max_stay: i32,
    block: IVec3,
    reached: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Goals {
    /// `Turtle.goingHome`: `TurtleGoHomeGoal` is running.
    going_home: bool,
    home_stuck: bool,
    close_to_home_ticks: i32,
    /// `Turtle.travelPos`: `TurtleTravelGoal` is running while it is set.
    travel: Option<IVec3>,
    travel_stuck: bool,
    water: MoveToBlock,
    nest: MoveToBlock,
    /// `layEggCounter`; `isLayingEgg` is a counter of at least one. Java
    /// doesn't reset it when the goal stops, so a turtle that wanders off
    /// mid-clutch resumes the count.
    lay_counter: i32,
    /// An egg clutch the lay goal placed this tick: the cell and egg count.
    pub(crate) laid: Option<(IVec3, u8)>,
    /// R11e: `PanicGoal.posX/Y/Z`, found by `canUse`.
    panic_to: Option<IVec3>,
    /// R11e: `RandomStrollGoal.wantedX/Y/Z`, found by `canUse`.
    stroll_to: Option<IVec3>,
}

/// R11e: the turtle's own goals ([`S::Own`]).
pub(super) const PANIC: u8 = 0;
pub(super) const GO_HOME: u8 = 1;
pub(super) const TRAVEL: u8 = 2;
pub(super) const STROLL: u8 = 3;

/// R11e: `Turtle.registerGoals` (`goals::TURTLE` is panic, breed, lay egg,
/// tempt, go to water, go home, travel, stroll; the own goals replace its
/// panic, home, travel and stroll entries).
pub(super) const TURTLE: &[Reg] = &[
    r(spec(0, MOVE), S::Own(PANIC)),
    r(spec(1, MOVE | LOOK), S::Table(1)),
    r(every_tick(1, MOVE | JUMP), S::Table(2)),
    r(spec(2, MOVE | LOOK), S::Table(3)),
    r(every_tick(3, MOVE | JUMP), S::Table(4)),
    r(spec(4, 0), S::Own(GO_HOME)),
    r(spec(7, 0), S::Own(TRAVEL)),
    r(spec(8, LOOK), S::Look(0)),
    r(spec(9, MOVE), S::Own(STROLL)),
];

/// `TurtleEggBlock.isSand`.
fn sand<W: MobWorld + ?Sized>(w: &W, p: IVec3) -> bool {
    w.block(p).is_some_and(super::navigate::is_sand)
}

/// `Blocks.WATER` (not waterlogged blocks).
fn water<W: MobWorld + ?Sized>(w: &W, p: IVec3) -> bool {
    w.block(p).is_some_and(Block::is_water)
}

impl Mob {
    fn turtle(&self) -> Option<&Goals> {
        match self.java_goals.as_deref() {
            Some(JavaGoals::Turtle(t)) => Some(t),
            _ => None,
        }
    }

    fn turtle_mut(&mut self) -> &mut Goals {
        let goals = self.java_goals.get_or_insert_with(|| Box::new(JavaGoals::Turtle(Goals::default())));
        match goals.as_mut() {
            JavaGoals::Turtle(t) => t,
            other => {
                *other = JavaGoals::Turtle(Goals::default());
                let JavaGoals::Turtle(t) = other else { unreachable!() };
                t
            }
        }
    }

    pub(crate) fn turtle_going_home(&self) -> bool {
        self.turtle().is_some_and(|t| t.going_home)
    }

    pub(crate) fn turtle_travelling(&self) -> bool {
        self.turtle().is_some_and(|t| t.travel.is_some())
    }

    /// `Turtle.hasEgg`.
    pub(crate) fn has_egg(&self) -> bool {
        self.animal.as_ref().is_some_and(|a| a.pregnant)
    }

    /// v1.14 Track 13: `Turtle.isLayingEgg`.
    pub(crate) fn laying_egg(&self) -> bool {
        self.turtle().is_some_and(|t| t.lay_counter > 0)
    }

    /// v1.14 Track 13: a guest's turtle shows what the host's carries.
    pub(crate) fn show_eggs(&mut self, carries: bool, laying: bool) {
        if let Some(a) = &mut self.animal {
            a.pregnant = carries;
        }
        if laying || self.turtle().is_some() {
            self.turtle_mut().lay_counter = i32::from(laying);
        }
    }

    fn home(&self) -> IVec3 {
        self.animal.as_ref().map_or(self.pos.floor().as_ivec3(), |a| a.home)
    }

    /// `homePos.closerToCenterThan(position, r)`.
    fn home_within(&self, r: f64) -> bool {
        (self.home().as_dvec3() + DVec3::splat(0.5)).distance_squared(self.pos) < r * r
    }

    /// `MoveToBlockGoal.findNearestBlock` with Java's search order: layers
    /// from `start` (alternating up and down to `vertical`), then square
    /// rings out to `range`, each ring from its middle outward.
    pub(super) fn find_nearest_block<W: MobWorld + ?Sized>(
        &self,
        w: &W,
        range: i32,
        start: i32,
        vertical: i32,
        valid: impl Fn(&W, IVec3) -> bool,
    ) -> Option<IVec3> {
        let origin = self.pos.floor().as_ivec3();
        super::nether_ai::nearest_block(origin, range, start, vertical, |p| self.within_home(p) && valid(w, p))
    }

    /// `MoveToBlockGoal.canUse`: every `nextStartTick` (200 to 399 ticks,
    /// counted in selector updates), search for a target.
    fn move_to_block_can_use<W: MobWorld + ?Sized>(&mut self, w: &W, rng: &mut Rng, nest: bool) -> bool {
        let t = self.turtle_mut();
        let state = if nest { &mut t.nest } else { &mut t.water };
        if state.next_start > 0 {
            state.next_start -= 1;
            return false;
        }
        state.next_start = reduced(200 + rng.next_int(200) as i32);
        let found = if nest {
            self.find_nearest_block(w, 16, 0, 1, |w, p| w.block(p + IVec3::Y) == Some(Block::AIR) && sand(w, p))
        } else {
            self.find_nearest_block(w, 24, -1, 1, water)
        };
        let t = self.turtle_mut();
        let state = if nest { &mut t.nest } else { &mut t.water };
        match found {
            Some(p) => {
                state.block = p;
                true
            }
            None => false,
        }
    }

    /// v1.0 Track 9: `Turtle.aiStep`'s digging: laying, on every fifth
    /// count of the clutch (the caller checks for sand below).
    pub(crate) fn turtle_digging(&self) -> bool {
        self.alive() && self.turtle().is_some_and(|t| t.lay_counter >= 1 && t.lay_counter % 5 == 0)
    }

    /// `TurtleLayEggGoal.canUse`.
    pub(crate) fn lay_egg_can_use<W: MobWorld + ?Sized>(&mut self, w: &W, rng: &mut Rng) -> bool {
        self.has_egg() && self.home_within(9.0) && self.move_to_block_can_use(w, rng, true)
    }

    /// `TurtleGoToWaterGoal.canUse`: babies on land, or adults on land that
    /// aren't heading home or carrying eggs.
    pub(crate) fn go_to_water_can_use<W: MobWorld + ?Sized>(&mut self, w: &W, rng: &mut Rng) -> bool {
        let usable =
            if self.baby { !self.in_water } else { !self.turtle_going_home() && !self.in_water && !self.has_egg() };
        usable && self.move_to_block_can_use(w, rng, false)
    }

    /// `MoveToBlockGoal.canContinueToUse` with the turtle goals' extras.
    pub(crate) fn move_to_block_can_continue<W: MobWorld + ?Sized>(&self, w: &W, nest: bool) -> bool {
        let Some(t) = self.turtle() else { return false };
        if nest {
            let s = t.nest;
            s.try_ticks >= -s.max_stay
                && s.try_ticks <= 1200
                && w.block(s.block + IVec3::Y) == Some(Block::AIR)
                && sand(w, s.block)
                && self.has_egg()
                && self.home_within(9.0)
        } else {
            !self.in_water && t.water.try_ticks <= 1200 && water(w, t.water.block)
        }
    }

    /// `MoveToBlockGoal.start`: walk to the cell above the block.
    pub(crate) fn move_to_block_start<W: MobWorld + ?Sized>(&mut self, w: &W, rng: &mut Rng, nest: bool, speed: f64) {
        let t = self.turtle_mut();
        let state = if nest { &mut t.nest } else { &mut t.water };
        let target = state.block + IVec3::Y;
        state.try_ticks = 0;
        let bound = rng.next_int(1200) + 1200;
        state.max_stay = rng.next_int(bound) as i32 + 1200;
        self.walk_to(w, target, 1, speed, false);
    }

    /// `MoveToBlockGoal.tick` (every tick), then the lay goal's egg laying.
    pub(crate) fn move_to_block_tick<W: MobWorld + ?Sized>(&mut self, w: &W, rng: &mut Rng, nest: bool, speed: f64) {
        let pos = self.pos;
        let in_water = self.in_water;
        let t = self.turtle_mut();
        let state = if nest { &mut t.nest } else { &mut t.water };
        let target = state.block + IVec3::Y;
        let close = (target.as_dvec3() + DVec3::splat(0.5)).distance_squared(pos) < 1.0;
        let mut replan = false;
        if close {
            state.reached = true;
            state.try_ticks -= 1;
        } else {
            state.reached = false;
            state.try_ticks += 1;
            replan = state.try_ticks % if nest { 40 } else { 160 } == 0;
        }
        let (block, reached) = (state.block, state.reached);
        if replan {
            self.walk_to(w, target, 1, speed, false);
        }
        if !nest || in_water || !reached {
            return;
        }
        let t = self.turtle_mut();
        if t.lay_counter < 1 {
            t.lay_counter = 1;
        } else if t.lay_counter > 200 {
            t.laid = Some((block + IVec3::Y, rng.next_int(4) as u8 + 1));
            t.lay_counter = 0;
            if let Some(a) = &mut self.animal {
                a.pregnant = false;
                // `setInLoveTime(600)`.
                a.love = 30.0;
            }
        }
        let t = self.turtle_mut();
        if t.lay_counter >= 1 {
            t.lay_counter += 1;
        }
    }

    pub(super) fn turtle_can_use<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, rng: &mut Rng, i: u8) -> bool {
        match i {
            PANIC => self.turtle_panic_can_use(w, ctx, rng),
            // `TurtleGoHomeGoal.canUse`.
            GO_HOME => {
                !self.baby && (self.has_egg() || rng.next_int(reduced(700) as u32) == 0 && !self.home_within(64.0))
            }
            // `TurtleTravelGoal.canUse`.
            TRAVEL => !self.turtle_going_home() && !self.has_egg() && self.in_water,
            // `TurtleRandomStrollGoal.canUse`: on land, not heading home,
            // without eggs, then `RandomStrollGoal.canUse` (not steered, idle
            // under 100 ticks, one chance in `reducedTickDelay(100)`,
            // `DefaultRandomPos.getPos(10, 7)`).
            STROLL => {
                let found = (self.turtle_may_stroll()
                    && !self.head.carrying_mob
                    && self.idle < 5.0
                    && rng.next_int(reduced(100) as u32) == 0)
                    .then(|| self.default_random_pos(w, ctx, rng, 10, 7))
                    .flatten();
                self.turtle_mut().stroll_to = found;
                found.is_some()
            }
            _ => false,
        }
    }

    pub(super) fn turtle_can_continue(&mut self, i: u8) -> bool {
        let (nav_done, in_love, has_egg) =
            (self.nav.is_done(), self.animal.as_ref().is_some_and(|a| a.love > 0.0), self.has_egg());
        let home_far = !self.home_within(7.0);
        let t = self.turtle_mut();
        match i {
            // `PanicGoal.canContinueToUse`, `RandomStrollGoal.canContinueToUse`.
            PANIC | STROLL => !nav_done,
            GO_HOME => home_far && !t.home_stuck && t.close_to_home_ticks <= reduced(600),
            TRAVEL => !nav_done && !t.travel_stuck && !t.going_home && !in_love && !has_egg,
            _ => false,
        }
    }

    pub(super) fn turtle_start<W: MobWorld + ?Sized>(&mut self, w: &W, rng: &mut Rng, i: u8) {
        match i {
            // `PanicGoal.start`: `moveTo(pos, 1.2)`.
            PANIC => {
                if let Some(p) = self.turtle_mut().panic_to.take() {
                    let s = self.panic_speed();
                    self.walk_to(w, p, 1, s, false);
                }
            }
            GO_HOME => {
                let t = self.turtle_mut();
                t.going_home = true;
                t.home_stuck = false;
                t.close_to_home_ticks = 0;
            }
            // `TurtleTravelGoal.start`: a spot up to 512 across and 4 up or
            // down (not above sea level).
            TRAVEL => {
                let pos = self.pos;
                let dx = rng.next_int(1025) as i32 - 512;
                let mut dy = rng.next_int(9) as i32 - 4;
                let dz = rng.next_int(1025) as i32 - 512;
                if dy as f64 + pos.y > (w.sea_level() - 1) as f64 {
                    dy = 0;
                }
                let t = self.turtle_mut();
                t.travel = Some((pos + IVec3::new(dx, dy, dz).as_dvec3()).floor().as_ivec3());
                t.travel_stuck = false;
            }
            STROLL => {
                if let Some(p) = self.turtle_mut().stroll_to.take() {
                    let s = self.stroll_speed();
                    self.walk_to(w, p, 1, s, false);
                }
            }
            _ => {}
        }
    }

    pub(super) fn turtle_stop(&mut self, i: u8) {
        let t = self.turtle_mut();
        match i {
            GO_HOME => t.going_home = false,
            TRAVEL => t.travel = None,
            _ => {}
        }
    }

    pub(super) fn turtle_goal_tick<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, rng: &mut Rng, i: u8) {
        match i {
            GO_HOME => self.go_home_tick(w, ctx, rng),
            TRAVEL => self.travel_tick(w, ctx, rng),
            _ => {}
        }
    }

    /// The turtle's movement: the panic's or stroll's path while it holds
    /// `MOVE`, or, with no goal holding `MOVE`, the leg the home or travel
    /// goal planned (`None` leaves a table goal's walk to the selector).
    pub(super) fn turtle_wish<W: MobWorld + ?Sized>(&mut self, w: &W) -> Option<(Option<DVec3>, f64)> {
        let table = super::registered::table(self.kind)?;
        let speed = match self.goals.sel.holder(MOVE).map(|g| table[g].slot) {
            Some(S::Own(PANIC)) => self.panic_speed(),
            Some(S::Own(STROLL)) => self.stroll_speed(),
            Some(_) => return None,
            None if !self.nav.is_done() => self.nav.speed,
            None => return None,
        };
        Some((self.follow_path(w, speed, false), speed))
    }

    /// After the goals: the hit's panic wears off (`getLastDamageSource`
    /// forgets it), and the move control's stop when nothing moves it.
    pub(super) fn turtle_after_goals(&mut self, dt: f32) {
        if self.ai == Ai::Panic {
            self.ai_timer -= dt;
            if self.ai_timer <= 0.0 && !self.slot_running(S::Own(PANIC)) {
                self.ai = Ai::Idle;
                self.path_move = false;
            }
        }
    }

    /// `TurtleGoHomeGoal.tick`.
    fn go_home_tick<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, rng: &mut Rng) {
        let close = self.home_within(16.0);
        if close {
            self.turtle_mut().close_to_home_ticks += 1;
        }
        if !self.nav.is_done() {
            return;
        }
        let home = self.home().as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        let mut next = self
            .pos_towards(w, ctx, rng, 16, 3, home, std::f64::consts::PI / 10.0)
            .or_else(|| self.pos_towards(w, ctx, rng, 8, 7, home, std::f64::consts::FRAC_PI_2));
        if next.is_some_and(|p| !close && !water(w, p)) {
            next = self.pos_towards(w, ctx, rng, 16, 5, home, std::f64::consts::FRAC_PI_2);
        }
        match next {
            Some(p) => {
                let s = self.goal_speed(1.0);
                self.walk_to(w, p, 1, s, false);
            }
            None => self.turtle_mut().home_stuck = true,
        }
    }

    /// `TurtleTravelGoal.tick`: a leg toward the far travel spot whenever
    /// navigation is done, within loaded chunks.
    fn travel_tick<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, rng: &mut Rng) {
        let Some(travel) = self.turtle().and_then(|t| t.travel) else {
            self.turtle_mut().travel_stuck = true;
            return;
        };
        if !self.nav.is_done() {
            return;
        }
        let target = travel.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        let next = self
            .pos_towards(w, ctx, rng, 16, 3, target, std::f64::consts::PI / 10.0)
            .or_else(|| self.pos_towards(w, ctx, rng, 8, 7, target, std::f64::consts::FRAC_PI_2))
            .filter(|p| {
                // `hasChunksAt(x - 34, z - 34, x + 34, z + 34)`.
                let (lo, hi) = ((p.x - 34) >> 4, (p.x + 34) >> 4);
                let (zlo, zhi) = ((p.z - 34) >> 4, (p.z + 34) >> 4);
                (lo..=hi).all(|cx| (zlo..=zhi).all(|cz| w.loaded(IVec3::new(cx * 16, p.y, cz * 16))))
            });
        match next {
            Some(p) => {
                let s = self.goal_speed(1.0);
                self.walk_to(w, p, 1, s, false);
            }
            None => self.turtle_mut().travel_stuck = true,
        }
    }

    /// `TurtlePanicGoal.canUse`: while the hit is fresh (`shouldPanic`),
    /// water within 7 blocks (Manhattan, one up or down) unless standing
    /// inside a block, else `DefaultRandomPos.getPos(5, 4)`.
    fn turtle_panic_can_use<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, rng: &mut Rng) -> bool {
        if self.ai != Ai::Panic || self.ai_timer <= 0.0 {
            return false;
        }
        let feet = self.pos.floor().as_ivec3();
        let open = crate::physics::collision_top(w, feet).is_none();
        let target = open
            .then(|| {
                super::navigate::manhattan_box(7, 1, 7)
                    .map(|d| feet + d)
                    .find(|&p| w.block(p).is_some_and(Block::holds_water))
            })
            .flatten()
            .or_else(|| self.default_random_pos(w, ctx, rng, 5, 4));
        self.turtle_mut().panic_to = target;
        target.is_some()
    }

    /// The egg clutch the lay goal placed this tick, if any.
    pub(crate) fn take_laid_eggs(&mut self) -> Option<(IVec3, u8)> {
        match self.java_goals.as_deref_mut() {
            Some(JavaGoals::Turtle(t)) => t.laid.take(),
            _ => None,
        }
    }

    /// `TurtleRandomStrollGoal.canUse`'s extra conditions.
    fn turtle_may_stroll(&self) -> bool {
        !self.in_water && !self.turtle_going_home() && !self.has_egg()
    }
}

#[cfg(test)]
mod tests {
    use glam::{DVec3, IVec3};

    use crate::entity::{Ctx, Entities, EntityEvent, MobKind, MobWorld, PlayerId, Rng, Target};
    use crate::physics::{BlockSource, test_util::Grid};
    use crate::world::{block::Block, overworld_blocks as ob, terrain::Dimension};

    /// A beach: sand from x -30 to 2 with its top at y 0, then sea from x 3
    /// to 60 (water from y -6 to 0), all across z -30..=30.
    struct Beach(Grid);
    impl BlockSource for Beach {
        fn block(&self, p: IVec3) -> Option<Block> {
            self.0.block(p)
        }
    }
    impl MobWorld for Beach {
        fn loaded(&self, _: IVec3) -> bool {
            true
        }
        fn surface(&self, _: i32, _: i32) -> Option<i32> {
            Some(0)
        }
        fn exposed(&self, p: IVec3) -> bool {
            p.y > 0
        }
    }
    fn beach() -> Beach {
        let mut g = Grid::flat(-7);
        for x in -31..=61 {
            for z in -31..=31 {
                for y in -7..=0 {
                    let b = if x == -31 || x == 61 || z == -31 || z == 31 || y == -7 {
                        Block::STONE
                    } else if x <= 2 {
                        Block::SAND
                    } else {
                        Block::WATER
                    };
                    g.set(IVec3::new(x, y, z), b);
                }
            }
        }
        Beach(g)
    }
    fn ctx() -> Ctx {
        Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::DAY,
            // A player nearby keeps `noActionTime` at zero.
            players: vec![Target { targetable: false, ..Target::new(PlayerId(1), DVec3::new(0.5, 30.0, 0.5), false) }],
            daylight: 1.0,
            spawning: false,
            raining: false,
            dimension: Dimension::Overworld,
        }
    }
    fn turtle(at: DVec3) -> Entities {
        let mut e = Entities::new(5);
        e.spawn(MobKind::Turtle, at);
        e.ensure_mob_ids();
        e
    }

    /// v1.0 Track 9: `Turtle.aiStep` digs (`entity_action`) on every fifth
    /// count of a clutch being laid, and not otherwise.
    #[test]
    fn a_laying_turtle_digs_every_fifth_tick() {
        let mut e = turtle(DVec3::new(0.5, 30.0, 0.5));
        let m = &mut e.mobs[0];
        assert!(!m.turtle_digging(), "not laying");
        for (count, digs) in [(1, false), (4, false), (5, true), (6, false), (10, true), (200, true)] {
            m.turtle_mut().lay_counter = count;
            assert_eq!(m.turtle_digging(), digs, "{count}");
        }
    }

    /// `TurtleTravelGoal`: in the water, a turtle picks a spot up to 512
    /// blocks away and swims there leg by leg (`TurtlePathNavigation` only
    /// accepts water while it travels).
    #[test]
    fn turtles_travel_through_open_water() {
        let w = beach();
        let start = DVec3::new(30.5, -3.0, 0.5);
        let mut e = turtle(start);
        let mut travelled = false;
        for _ in 0..1200 {
            e.update(0.05, &w, &ctx());
            travelled |= e.mobs[0].turtle_travelling();
        }
        let m = &e.mobs[0];
        assert!(travelled);
        assert!(m.pos.distance(start) > 4.0, "swam to {}", m.pos);
        assert!(w.block(m.pos.floor().as_ivec3()).is_some_and(Block::holds_water), "{}", m.pos);
    }

    /// `TurtleGoToWaterGoal`: a turtle on the beach finds water within 24
    /// blocks (searching the layer two below its feet) and walks into it.
    #[test]
    fn turtles_on_the_beach_walk_back_into_the_sea() {
        let w = beach();
        let mut e = turtle(DVec3::new(-6.5, 1.0, 0.5));
        let mut wet = false;
        for _ in 0..1200 {
            e.update(0.05, &w, &ctx());
            wet |= e.mobs[0].in_water;
            if wet {
                break;
            }
        }
        assert!(wet, "still at {}", e.mobs[0].pos);
    }

    /// R11e: Java saves a turtle's `home_pos` and `has_egg` and nothing of
    /// its goals; after a reload a turtle with an egg starts
    /// `TurtleGoHomeGoal` (4, no flags) again on its next full update, beside
    /// whatever holds `MOVE`, and leaves `TurtleTravelGoal` (7) idle.
    #[test]
    fn a_turtle_with_an_egg_heads_home_again_after_a_reload() {
        use crate::entity::mob::registered::Slot;
        let w = beach();
        let mut e = turtle(DVec3::new(20.5, -1.0, 0.5));
        let a = e.mobs[0].animal.as_mut().unwrap();
        a.home = IVec3::new(-3, 1, 0);
        a.pregnant = true;
        let saved = crate::entity::nether::save_mob(&e.mobs[0]);
        let mut loaded = Entities::new(6);
        loaded.mobs.push(crate::entity::nether::load_mob(&saved).unwrap());
        loaded.ensure_mob_ids();
        let a = loaded.mobs[0].animal.as_ref().unwrap();
        assert_eq!((a.home, a.pregnant), (IVec3::new(-3, 1, 0), true));
        assert!(!loaded.mobs[0].turtle_going_home(), "goal state isn't saved");
        for _ in 0..2 {
            loaded.update(0.05, &w, &ctx());
        }
        let m = &loaded.mobs[0];
        assert!(m.turtle_going_home() && m.slot_running(Slot::Own(super::GO_HOME)));
        assert!(!m.slot_running(Slot::Own(super::TRAVEL)), "no travel with an egg");
    }

    /// `TurtleGoHomeGoal`: a turtle with eggs swims back to its home beach,
    /// on every seed (60 sampled took at most 1,283 ticks).
    #[test]
    fn turtles_with_eggs_head_home() {
        let w = beach();
        for seed in 0..8 {
            let mut e = Entities::new(seed);
            e.spawn(MobKind::Turtle, DVec3::new(14.5, -1.0, 0.5));
            e.ensure_mob_ids();
            let a = e.mobs[0].animal.as_mut().unwrap();
            a.home = IVec3::new(-3, 1, 0);
            a.pregnant = true;
            let mut went_home = false;
            let mut ticks = 0;
            while !e.mobs[0].home_within(9.0) && ticks < 2600 {
                e.update(0.05, &w, &ctx());
                went_home |= e.mobs[0].turtle_going_home();
                ticks += 1;
            }
            assert!(went_home && e.mobs[0].home_within(9.0), "seed {seed}: at {}", e.mobs[0].pos);
        }
    }

    /// Java 26.4.1 `TurtleEggBlock.isSand` reads the block tag at every dust stage.
    #[test]
    fn turtle_nests_accept_suspicious_sand_but_not_suspicious_gravel() {
        for dust in 0..=3 {
            let mut w = Beach(Grid::flat(0));
            let mut e = turtle(DVec3::new(0.5, 1.0, 0.5));
            let m = &mut e.mobs[0];
            m.animal.as_mut().unwrap().pregnant = true;
            w.0.set(IVec3::ZERO, crate::world::archaeology::state(false, dust));
            assert!(m.lay_egg_can_use(&w, &mut Rng::new(3)), "dust stage {dust}");
            assert!(m.move_to_block_can_continue(&w, true));
            w.0.set(IVec3::ZERO, crate::world::archaeology::state(true, dust));
            assert!(!m.move_to_block_can_continue(&w, true));
        }
    }

    /// `TurtleLayEggGoal`: at home, a turtle with eggs on sand with air
    /// above digs for 200 ticks and lays one to four eggs, then falls in love
    /// for 600 ticks. A walled sand pit keeps it on the nest, so the result
    /// doesn't depend on where the go-home goal wanders it.
    #[test]
    fn turtles_lay_eggs_on_sand_at_home() {
        let mut g = Grid::flat(0);
        for x in -1..=2 {
            for z in -1..=2 {
                let pit = (0..=1).contains(&x) && (0..=1).contains(&z);
                g.set(IVec3::new(x, 0, z), if pit { Block::SAND } else { Block::STONE });
                for y in 1..=3 {
                    if !pit {
                        g.set(IVec3::new(x, y, z), Block::STONE);
                    }
                }
            }
        }
        let w = Beach(g);
        for seed in 0..8 {
            let mut e = Entities::new(seed);
            e.spawn(MobKind::Turtle, DVec3::new(1.0, 1.0, 1.0));
            e.ensure_mob_ids();
            let a = e.mobs[0].animal.as_mut().unwrap();
            a.home = IVec3::new(1, 1, 1);
            a.pregnant = true;
            let mut laid = None;
            for _ in 0..1200 {
                let events = e.update(0.05, &w, &ctx());
                laid = laid.or(events.into_iter().find_map(|ev| match ev {
                    EntityEvent::AnimalBlock { cell, to, .. } if ob::egg_count(to).is_some() => Some((cell, to)),
                    _ => None,
                }));
                // The clutch is placed in the update that takes the eggs, so
                // no save can fall between the two.
                assert_eq!(laid.is_some(), !e.mobs[0].animal.as_ref().unwrap().pregnant);
                if laid.is_some() {
                    break;
                }
            }
            let (cell, eggs) = laid.unwrap_or_else(|| panic!("seed {seed}: no clutch"));
            assert!(w.block(cell - IVec3::Y) == Some(Block::SAND) && (1..=4).contains(&ob::egg_count(eggs).unwrap()));
            assert!(e.mobs[0].animal.as_ref().unwrap().love > 29.0);
        }
    }

    /// Two clutches laid on one cell in one update: the later overwrites the
    /// earlier, as Java's consecutive `setBlockAndUpdate`s do.
    #[test]
    fn a_later_clutch_on_the_same_cell_overwrites_the_earlier() {
        let w = beach();
        let mut e = Entities::new(5);
        for x in [-6.5, -4.5] {
            e.spawn(MobKind::Turtle, DVec3::new(x, 1.0, 0.5));
        }
        e.ensure_mob_ids();
        e.mobs[0].turtle_mut().laid = Some((IVec3::new(-5, 1, 0), 1));
        e.mobs[1].turtle_mut().laid = Some((IVec3::new(-5, 1, 0), 3));
        let clutches: Vec<_> = e
            .update(0.05, &w, &ctx())
            .into_iter()
            .filter_map(|ev| match ev {
                EntityEvent::AnimalBlock { cell, to, .. } => ob::egg_count(to).map(|n| (cell, n)),
                _ => None,
            })
            .collect();
        assert_eq!(clutches, vec![(IVec3::new(-5, 1, 0), 3)]);
    }

    /// `TurtlePanicGoal`: a hurt turtle runs for water within 7 blocks,
    /// at the land speed `TurtleMoveControl` halves (about 0.36 blocks a
    /// second), and keeps going until the path ends.
    #[test]
    fn hurt_turtles_run_for_the_water() {
        let w = beach();
        let mut e = turtle(DVec3::new(-2.5, 1.0, 0.5));
        e.mobs[0].damage(1.0, None, &mut Rng::new(3));
        e.update(0.05, &w, &ctx());
        assert_eq!(e.mobs[0].ai, super::Ai::Panic);
        let target = e.mobs[0].nav.target().expect("a panic path");
        assert!(w.block(target).is_some_and(Block::holds_water), "ran for {target}");
        let mut wet = false;
        for _ in 0..600 {
            e.update(0.05, &w, &ctx());
            wet |= e.mobs[0].in_water;
        }
        assert!(wet, "at {}", e.mobs[0].pos);
    }

    /// `TurtlePanicGoal` (0) starts before the flagless go-home goal ticks:
    /// a turtle hurt on its way home runs for the nearby water, not home.
    #[test]
    fn hurt_turtles_heading_home_still_run_for_water() {
        let w = beach();
        let mut e = turtle(DVec3::new(-1.5, 1.0, 0.5));
        {
            let a = e.mobs[0].animal.as_mut().unwrap();
            a.home = IVec3::new(-20, 1, 0);
            a.pregnant = true;
        }
        for _ in 0..4 {
            e.update(0.05, &w, &ctx());
        }
        assert!(e.mobs[0].turtle_going_home());
        for _ in 0..2 {
            e.mobs[0].damage(1.0, None, &mut Rng::new(3));
            // R11e: the panic goal starts on the turtle's next full update.
            for _ in 0..2 {
                e.update(0.05, &w, &ctx());
            }
            let target = e.mobs[0].nav.target().expect("a panic path");
            assert!(w.block(target).is_some_and(Block::holds_water), "ran for {target}");
        }
    }

    /// `MoveToBlockGoal.findNearestBlock` searches its layers and rings in
    /// Java's order; `withinBoxByManhattanDistance` goes out by depth.
    #[test]
    fn block_searches_follow_javas_order() {
        let m = crate::entity::Mob::new(MobKind::Turtle, DVec3::new(0.5, 1.0, 0.5), 0.0);
        let mut g = Grid::flat(-64);
        for p in [IVec3::new(2, 0, 1), IVec3::new(-1, 0, 0), IVec3::new(0, -1, 0)] {
            g.set(p, Block::WATER);
        }
        let w = Beach(g);
        // Layer y - 1 (0) first, ring 1 before ring 2; then layer y (1).
        assert_eq!(
            m.find_nearest_block(&w, 4, 0, 1, |w, p| w.block(p) == Some(Block::WATER)),
            Some(IVec3::new(-1, 0, 0))
        );
        // The go-to-water goal starts at -1: only the layer two below.
        assert_eq!(
            m.find_nearest_block(&w, 4, -1, 1, |w, p| w.block(p) == Some(Block::WATER)),
            Some(IVec3::new(0, -1, 0))
        );
        let order: Vec<_> = super::super::navigate::manhattan_box(1, 1, 1).take(4).collect();
        assert_eq!(order, vec![IVec3::ZERO, IVec3::new(-1, 0, 0), IVec3::new(0, -1, 0), IVec3::new(0, 0, 1)]);
        // The depth runs to the sum of the reaches, so it covers the box.
        assert_eq!(super::super::navigate::manhattan_box(7, 1, 7).count(), 15 * 3 * 15);
    }
}
