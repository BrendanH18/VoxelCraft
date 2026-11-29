//! Java 26.3's `GoalSelector`, shared by every mob whose goals run through
//! it (v1.0 second gap round R10 made it general: all four control flags,
//! disabled flags and the queries other code needs).
//!
//! On the selector's full update (`(tickCount + id) % 2 == 0`, or the first
//! two ticks; [`full_update`]) `GoalSelector.tick` stops running goals that
//! hold a disabled flag or can't continue, frees the flags of stopped goals,
//! then starts, in registration order, every idle goal none of whose flags is
//! disabled and whose flags are free or held by an interruptible goal of a
//! worse (higher) priority, stopping that holder. Then every running goal
//! ticks. Between full updates only goals that `requiresUpdateEveryTick`
//! tick (`tickRunningGoals(false)`). `Mob.serverAiStep` runs the target
//! selector before the goal selector; each is its own [`Selector`].
//!
//! As in Java, a goal that loses one flag to a new goal stops but keeps any
//! other flag it locked until the next cleanup, and a goal with no flags
//! runs beside everything else.
//!
//! **Registering a kind's goals.** A kind lists its `registerGoals` calls in
//! registration order as a `&'static [Spec]` (priority, flags, and the
//! goal's `isInterruptable`/`requiresUpdateEveryTick`), keeps a [`Selector`]
//! in its (unsaved) state, and implements [`Host`] for the goals' `canUse`,
//! `canContinueToUse`, `start`, `stop` and `tick` by index into that table.
//! Each tick it calls [`Selector::tick`] with `full` from [`full_update`]
//! (after [`Selector::set_control_flags`] for `Mob.updateControlFlags`).
//! Code outside the table asks [`Selector::holder`] who holds a flag rather
//! than inferring it. Examples: the farm animals' and wolves' full tables
//! ([`super::registered`]), dolphins ([`super::dolphin`]), and the zombies'
//! chase goals ([`super::chase`]).

/// `Goal.Flag.MOVE`.
pub(crate) const MOVE: u8 = 1;
/// `Goal.Flag.LOOK`.
pub(crate) const LOOK: u8 = 2;
/// `Goal.Flag.JUMP`.
pub(crate) const JUMP: u8 = 4;
/// `Goal.Flag.TARGET` (target selectors' goals).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const TARGET: u8 = 8;
const FLAGS: usize = 4;

/// One `goalSelector.addGoal(priority, goal)` and the goal's fixed traits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Spec {
    pub priority: u8,
    pub flags: u8,
    /// `Goal.isInterruptable`.
    pub interruptable: bool,
    /// `Goal.requiresUpdateEveryTick`.
    pub every_tick: bool,
}

pub(crate) const fn spec(priority: u8, flags: u8) -> Spec {
    Spec { priority, flags, interruptable: true, every_tick: false }
}

/// A goal that `requiresUpdateEveryTick`.
pub(crate) const fn every_tick(priority: u8, flags: u8) -> Spec {
    Spec { priority, flags, interruptable: true, every_tick: true }
}

/// `Mob.serverAiStep`: whether this tick is the selectors' full update
/// (`(tickCount + getId()) % 2 == 0`, or `tickCount <= 1`).
pub(crate) fn full_update(tick_count: u32, id: u32) -> bool {
    tick_count.wrapping_add(id).is_multiple_of(2) || tick_count <= 1
}

/// The goals a mob runs and the flags they hold (never saved, as in Java).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Selector {
    running: u64,
    /// Per flag, the locking goal's index plus one (zero: free).
    locks: [u8; FLAGS],
    /// `disabledFlags`.
    disabled: u8,
}

/// A mob's goal implementations, by index into its spec table.
pub(crate) trait Host {
    fn can_use(&mut self, goal: usize) -> bool;
    fn can_continue(&mut self, goal: usize) -> bool;
    fn start(&mut self, goal: usize);
    fn stop(&mut self, goal: usize);
    fn tick(&mut self, goal: usize);
}

fn flag_slots(flags: u8) -> impl Iterator<Item = usize> {
    (0..FLAGS).filter(move |f| flags & (1 << f) != 0)
}

impl Selector {
    pub(crate) fn running(&self, goal: usize) -> bool {
        self.running & (1 << goal) != 0
    }

    /// Whether any goal runs.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn any_running(&self) -> bool {
        self.running != 0
    }

    /// The goal locking `flag` (one of [`MOVE`], [`LOOK`], [`JUMP`],
    /// [`TARGET`]), if it still runs (`lockedFlags`; a goal that lost
    /// another flag keeps its stale lock until the next cleanup, which
    /// doesn't count here).
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn holder(&self, flag: u8) -> Option<usize> {
        let f = flag.trailing_zeros() as usize;
        match self.locks.get(f).copied().unwrap_or(0) {
            0 => None,
            held if self.running(held as usize - 1) => Some(held as usize - 1),
            _ => None,
        }
    }

    /// `setControlFlag(flag, enabled)` for each flag in `flags`
    /// (`Mob.updateControlFlags`); the next full update stops goals holding
    /// a disabled flag and starts none.
    pub(crate) fn set_control_flags(&mut self, flags: u8, enabled: bool) {
        if enabled {
            self.disabled &= !flags;
        } else {
            self.disabled |= flags;
        }
    }

    /// `disabledFlags`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn disabled(&self) -> u8 {
        self.disabled
    }

    /// `WrappedGoal.stop`: only a running goal stops. Also how code outside
    /// the selector stops a goal (Java's goals stopped by their mob).
    pub(crate) fn stop(&mut self, goal: usize, host: &mut impl Host) {
        if self.running(goal) {
            self.running &= !(1 << goal);
            host.stop(goal);
        }
    }

    /// Mark `goal` stopped when its owner already ran its `stop` (code
    /// outside the selector that ends a goal itself).
    pub(crate) fn forget(&mut self, goal: usize) {
        self.running &= !(1 << goal);
    }

    /// Stop every running goal (`removeAllGoals`, or a mob that stops
    /// thinking), in registration order.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn stop_all(&mut self, count: usize, host: &mut impl Host) {
        for goal in 0..count {
            self.stop(goal, host);
        }
        self.locks = [0; FLAGS];
    }

    /// `goalCanBeReplacedForAllFlags`.
    fn replaceable(&self, specs: &[Spec], goal: usize) -> bool {
        flag_slots(specs[goal].flags).all(|f| match self.locks[f] {
            0 => true,
            held => {
                // `WrappedGoal.canBeReplacedBy` reads the holder's priority
                // even after it stopped this tick (its lock stays until the
                // next cleanup); a free flag is `NO_GOAL`'s, worst of all.
                let holder = specs[held as usize - 1];
                holder.interruptable && specs[goal].priority < holder.priority
            }
        })
    }

    /// One tick of the selector; `full` is the selector's full update.
    pub(crate) fn tick(&mut self, specs: &[Spec], full: bool, host: &mut impl Host) {
        debug_assert!(specs.len() <= 64);
        if full {
            for (goal, spec) in specs.iter().enumerate() {
                if self.running(goal) && (spec.flags & self.disabled != 0 || !host.can_continue(goal)) {
                    self.stop(goal, host);
                }
            }
            for lock in &mut self.locks {
                if *lock != 0 && self.running & (1 << (*lock - 1)) == 0 {
                    *lock = 0;
                }
            }
            for (goal, spec) in specs.iter().enumerate() {
                if self.running(goal)
                    || spec.flags & self.disabled != 0
                    || !self.replaceable(specs, goal)
                    || !host.can_use(goal)
                {
                    continue;
                }
                for f in flag_slots(spec.flags) {
                    if self.locks[f] != 0 {
                        self.stop(self.locks[f] as usize - 1, host);
                    }
                    self.locks[f] = goal as u8 + 1;
                }
                self.running |= 1 << goal;
                host.start(goal);
            }
        }
        for (goal, spec) in specs.iter().enumerate() {
            if self.running(goal) && (full || spec.every_tick) {
                host.tick(goal);
            }
        }
    }
}

/// `Goal.reducedTickDelay`: ticks counted in full selector updates.
pub(crate) const fn reduced(ticks: i32) -> i32 {
    (ticks + 1).div_euclid(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host whose goals always want to run and log what happens.
    struct Log {
        usable: u64,
        log: Vec<(char, usize)>,
    }
    impl Host for Log {
        fn can_use(&mut self, goal: usize) -> bool {
            self.usable & (1 << goal) != 0
        }
        fn can_continue(&mut self, goal: usize) -> bool {
            self.usable & (1 << goal) != 0
        }
        fn start(&mut self, goal: usize) {
            self.log.push(('+', goal));
        }
        fn stop(&mut self, goal: usize) {
            self.log.push(('-', goal));
        }
        fn tick(&mut self, goal: usize) {
            self.log.push(('t', goal));
        }
    }

    /// A better goal takes a flag from a worse interruptible one; a goal of
    /// the same priority, or one held by an uninterruptible goal, waits; a
    /// flagless goal runs beside both.
    #[test]
    fn flags_follow_javas_goal_selector() {
        let specs = [
            Spec { priority: 0, flags: MOVE | LOOK, interruptable: false, every_tick: false },
            spec(2, MOVE),
            spec(2, MOVE),
            spec(4, 0),
            spec(5, MOVE | LOOK),
        ];
        let mut s = Selector::default();
        let mut host = Log { usable: 0b11110, log: Vec::new() };
        s.tick(&specs, true, &mut host);
        // Goal 1 takes MOVE; goal 2 (same priority) and goal 4 (worse) wait.
        assert!(s.running(1) && !s.running(2) && s.running(3) && !s.running(4));
        assert_eq!(s.holder(MOVE), Some(1));
        assert_eq!(s.holder(LOOK), None);
        // The breath goal (0) outranks it and can't be interrupted afterwards.
        host.usable = 0b11111;
        host.log.clear();
        s.tick(&specs, true, &mut host);
        assert_eq!(host.log, vec![('-', 1), ('+', 0), ('t', 0), ('t', 3)]);
        assert_eq!((s.holder(MOVE), s.holder(LOOK)), (Some(0), Some(0)));
        host.log.clear();
        s.tick(&specs, false, &mut host);
        assert!(host.log.is_empty(), "only every-tick goals tick between full updates");
        // Once it ends, the next full update gives MOVE to goal 1 again.
        host.usable = 0b11110;
        s.tick(&specs, true, &mut host);
        assert!(!s.running(0) && s.running(1) && s.running(3));
        assert_eq!(reduced(700), 350);
        assert_eq!(reduced(25), 13);
    }

    /// R10: `disabledFlags` (`Mob.updateControlFlags`) stop the goals that
    /// hold them on the next full update and keep them from starting; the
    /// `TARGET` and `JUMP` flags lock like the others; every-tick goals tick
    /// between full updates.
    #[test]
    fn disabled_flags_stop_and_block_goals() {
        // `FloatGoal` (0, JUMP, every tick), a target goal (1, TARGET), a
        // move goal (2, MOVE|LOOK) and a look goal (3, LOOK).
        let specs = [every_tick(0, JUMP), spec(1, TARGET), spec(2, MOVE | LOOK), spec(3, LOOK)];
        let mut s = Selector::default();
        let mut host = Log { usable: 0b1111, log: Vec::new() };
        s.tick(&specs, true, &mut host);
        assert!(s.running(0) && s.running(1) && s.running(2) && !s.running(3));
        assert_eq!((s.holder(JUMP), s.holder(TARGET), s.holder(LOOK)), (Some(0), Some(1), Some(2)));
        host.log.clear();
        s.tick(&specs, false, &mut host);
        assert_eq!(host.log, vec![('t', 0)], "FloatGoal ticks every tick");
        // A mob passenger steers: MOVE, LOOK and JUMP are disabled.
        s.set_control_flags(MOVE | LOOK | JUMP, false);
        assert_eq!(s.disabled(), MOVE | LOOK | JUMP);
        host.log.clear();
        s.tick(&specs, true, &mut host);
        assert_eq!(host.log, vec![('-', 0), ('-', 2), ('t', 1)]);
        assert!(!s.running(3), "a disabled LOOK keeps the look goal from starting");
        // Re-enabled, the goals start again in registration order.
        s.set_control_flags(MOVE | LOOK | JUMP, true);
        host.log.clear();
        s.tick(&specs, true, &mut host);
        assert_eq!(host.log, vec![('+', 0), ('+', 2), ('t', 0), ('t', 1), ('t', 2)]);
        // Outside stops and `stop_all`.
        host.log.clear();
        s.stop(2, &mut host);
        assert_eq!(s.holder(MOVE), None, "a stopped goal's stale lock holds nothing");
        s.stop_all(specs.len(), &mut host);
        assert_eq!(host.log, vec![('-', 2), ('-', 0), ('-', 1)]);
        assert!(!s.any_running());
        assert!(full_update(0, 7) && full_update(1, 4) && full_update(2, 4) && !full_update(2, 3));
    }
}
