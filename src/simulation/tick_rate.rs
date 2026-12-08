//! v1.7 Track 5 (DEF-03): Java 26.3's tick rate (`TickRateManager` and
//! `ServerTickRateManager`) for `/tick`.
//!
//! The game ticks `rate` times a second ([`TickRate::tick_duration`]). A
//! frozen game runs only its players (`runsNormally` is false: no block,
//! fluid or random ticks, no entities but players, no time, weather or
//! border), unless `/tick step` gave it ticks to run. A sprint runs a number
//! of ticks as fast as the computer can and then reports how fast that was.
//! The last 100 ticks' times are kept for `/tick query`
//! (`MinecraftServer.tickTimesNanos`).

use std::time::Duration;

/// `TimeUtil.NANOSECONDS_PER_SECOND`.
const NANOS: u64 = 1_000_000_000;
/// `MinecraftServer.TICK_STATS_SPAN`.
pub const SAMPLES: usize = 100;

#[derive(Clone, Debug)]
pub struct TickRate {
    rate: f32,
    nanos_per_tick: u64,
    frozen_ticks_to_run: i32,
    run_game_elements: bool,
    frozen: bool,
    remaining_sprint: i64,
    scheduled_sprint: i64,
    sprint_spent: u64,
    previous_frozen: bool,
    samples: [u64; SAMPLES],
    sample_count: u64,
    /// Reports for the server's operators ("[Server: …]"), taken by the game.
    reports: Vec<String>,
    /// Counts changes LAN guests are sent (tag 19).
    revision: u32,
}

impl Default for TickRate {
    fn default() -> Self {
        Self {
            rate: 20.0,
            nanos_per_tick: NANOS / 20,
            frozen_ticks_to_run: 0,
            run_game_elements: true,
            frozen: false,
            remaining_sprint: 0,
            scheduled_sprint: 0,
            sprint_spent: 0,
            previous_frozen: false,
            samples: [0; SAMPLES],
            sample_count: 0,
            reports: Vec::new(),
            revision: 0,
        }
    }
}

impl TickRate {
    /// `tickrate`.
    pub fn rate(&self) -> f32 {
        self.rate
    }

    /// `setTickRate`: at least 1.
    pub fn set_rate(&mut self, rate: f32) {
        self.rate = rate.max(1.0);
        self.nanos_per_tick = (NANOS as f64 / f64::from(self.rate)) as u64;
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn nanos_per_tick(&self) -> u64 {
        self.nanos_per_tick
    }

    /// How long a tick takes at this rate.
    pub fn tick_duration(&self) -> Duration {
        Duration::from_nanos(self.nanos_per_tick)
    }

    /// `millisecondsPerTick`.
    pub fn millis_per_tick(&self) -> f32 {
        self.nanos_per_tick as f32 / 1.0e6
    }

    /// `runsNormally`: whether this tick runs the world, not only players.
    pub fn runs_normally(&self) -> bool {
        self.run_game_elements
    }

    pub fn frozen(&self) -> bool {
        self.frozen
    }

    /// `ServerTickRateManager.setFrozen`.
    pub fn set_frozen(&mut self, frozen: bool) {
        self.frozen = frozen;
        self.revision = self.revision.wrapping_add(1);
    }

    /// `isSteppingForward`.
    pub fn stepping(&self) -> bool {
        self.frozen_ticks_to_run > 0
    }

    pub fn steps_left(&self) -> i32 {
        self.frozen_ticks_to_run
    }

    /// `isSprinting`.
    pub fn sprinting(&self) -> bool {
        self.scheduled_sprint > 0
    }

    pub fn revision(&self) -> u32 {
        self.revision
    }

    /// `TickRateManager.tick`, at the start of each server tick.
    pub fn tick(&mut self) {
        self.run_game_elements = !self.frozen || self.frozen_ticks_to_run > 0;
        if self.frozen_ticks_to_run > 0 {
            self.frozen_ticks_to_run -= 1;
        }
    }

    /// `stepGameIfPaused`: false unless frozen.
    pub fn step(&mut self, ticks: i32) -> bool {
        if !self.frozen {
            return false;
        }
        self.frozen_ticks_to_run = ticks;
        self.revision = self.revision.wrapping_add(1);
        true
    }

    /// `stopStepping`.
    pub fn stop_stepping(&mut self) -> bool {
        if self.frozen_ticks_to_run > 0 {
            self.frozen_ticks_to_run = 0;
            self.revision = self.revision.wrapping_add(1);
            true
        } else {
            false
        }
    }

    /// `stopSprinting`.
    pub fn stop_sprinting(&mut self) -> bool {
        // A sprint whose last tick ran but isn't reported yet still ends here.
        if self.sprinting() {
            self.finish_sprint();
            true
        } else {
            false
        }
    }

    /// `requestGameToSprint`: whether it interrupted a sprint.
    pub fn sprint(&mut self, ticks: i32) -> bool {
        let interrupted = self.remaining_sprint > 0;
        self.sprint_spent = 0;
        self.scheduled_sprint = i64::from(ticks);
        self.remaining_sprint = i64::from(ticks);
        self.previous_frozen = self.frozen;
        self.set_frozen(false);
        interrupted
    }

    /// `finishTickSprint`: the report, and the freeze from before.
    fn finish_sprint(&mut self) {
        let completed = self.scheduled_sprint - self.remaining_sprint;
        let millis = (self.sprint_spent.max(1) as f64) / 1.0e6;
        let per_second = (1000.0 * completed as f64 / millis) as i32;
        let per_tick = if completed == 0 { f64::from(self.millis_per_tick()) } else { millis / completed as f64 };
        self.scheduled_sprint = 0;
        self.sprint_spent = 0;
        self.reports.push(format!("Sprint completed with {per_second} ticks per second, or {per_tick:.2} ms per tick"));
        self.remaining_sprint = 0;
        let frozen = self.previous_frozen;
        self.set_frozen(frozen);
    }

    /// `checkShouldSprintThisTick`, before a tick: whether to run it now,
    /// without waiting. False ends a finished sprint.
    pub fn sprint_tick(&mut self) -> bool {
        if !self.sprinting() {
            return false;
        }
        // The freeze now, not `run_game_elements` latched by the last tick:
        // the frame loop runs no ordinary tick while sprinting, so a sprint
        // started in a frozen game would otherwise never begin.
        if self.frozen && self.frozen_ticks_to_run == 0 {
            false
        } else if self.remaining_sprint > 0 {
            self.remaining_sprint -= 1;
            true
        } else {
            self.finish_sprint();
            false
        }
    }

    /// A tick took `nanos` (`MinecraftServer.tickServer`'s tallying, and
    /// `endTickWork` for a sprinted tick).
    pub fn record(&mut self, nanos: u64, sprinted: bool) {
        if sprinted {
            self.sprint_spent += nanos;
        }
        self.samples[(self.sample_count % SAMPLES as u64) as usize] = nanos;
        self.sample_count += 1;
    }

    /// `getAverageTickTimeNanos`.
    pub fn average_nanos(&self) -> u64 {
        let n = self.sample_count.clamp(1, SAMPLES as u64);
        self.samples.iter().sum::<u64>() / n
    }

    /// `getTickTimesNanos`.
    pub fn samples(&self) -> &[u64; SAMPLES] {
        &self.samples
    }

    /// The reports since the last call.
    pub fn take_reports(&mut self) -> Vec<String> {
        std::mem::take(&mut self.reports)
    }

    /// A guest's copy of its host's rate, freeze and steps
    /// (`ClientboundTickingStatePacket`, `…StepPacket`).
    pub fn apply(&mut self, rate: f32, frozen: bool, steps: i32) {
        self.set_rate(rate);
        self.frozen = frozen;
        self.frozen_ticks_to_run = steps.max(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freezing_stops_the_world_and_steps_let_ticks_through() {
        let mut t = TickRate::default();
        t.tick();
        assert!(t.runs_normally());
        assert!(!t.step(5), "stepping needs a frozen game");
        t.set_frozen(true);
        t.tick();
        assert!(!t.runs_normally());
        assert!(t.step(2));
        t.tick();
        assert!(t.runs_normally());
        t.tick();
        assert!(t.runs_normally());
        t.tick();
        assert!(!t.runs_normally(), "two steps, then frozen again");
        assert!(!t.stop_stepping());
        t.step(10);
        assert!(t.stop_stepping());
    }

    #[test]
    fn a_sprint_from_a_frozen_game_starts_at_once() {
        let mut t = TickRate::default();
        t.set_frozen(true);
        t.tick();
        assert!(!t.runs_normally());
        t.sprint(2);
        assert!(t.sprint_tick(), "the first sprinted tick runs without an ordinary tick between");
        t.tick();
        assert!(t.sprint_tick());
        t.tick();
        assert!(!t.sprint_tick(), "two ticks, then the report");
        assert!(t.frozen(), "frozen again, as before the sprint");
        assert_eq!(t.take_reports().len(), 1);
        // A freeze after the last sprinted tick, before its report, ends it.
        t.set_frozen(false);
        t.sprint(1);
        assert!(t.sprint_tick());
        t.tick();
        assert!(t.stop_sprinting());
        assert!(!t.sprinting());
        assert!(!t.sprint_tick());
    }

    #[test]
    fn the_rate_sets_the_tick_length() {
        let mut t = TickRate::default();
        assert_eq!(t.tick_duration(), Duration::from_millis(50));
        t.set_rate(40.0);
        assert_eq!((t.millis_per_tick(), t.nanos_per_tick()), (25.0, 25_000_000));
        t.set_rate(0.5);
        assert_eq!(t.rate(), 1.0);
    }

    #[test]
    fn a_sprint_runs_its_ticks_then_reports_and_restores_the_freeze() {
        let mut t = TickRate::default();
        t.set_frozen(true);
        assert!(!t.sprint(3));
        assert!(!t.frozen() && t.sprinting());
        t.tick();
        for _ in 0..3 {
            assert!(t.sprint_tick());
            t.record(2_000_000, true);
            t.tick();
        }
        assert!(!t.sprint_tick(), "done");
        assert!(t.frozen() && !t.sprinting());
        assert_eq!(t.take_reports(), ["Sprint completed with 500 ticks per second, or 2.00 ms per tick"]);
        // Interrupting one, and stopping one.
        t.sprint(100);
        assert!(t.sprint(50));
        assert!(t.stop_sprinting());
        assert_eq!(t.take_reports(), ["Sprint completed with 0 ticks per second, or 50.00 ms per tick"]);
        assert!(!t.stop_sprinting());
    }

    #[test]
    fn query_samples_average_the_last_hundred_ticks() {
        let mut t = TickRate::default();
        t.record(4_000_000, false);
        t.record(6_000_000, false);
        assert_eq!(t.average_nanos(), 5_000_000);
        for _ in 0..200 {
            t.record(1_000_000, false);
        }
        assert_eq!(t.average_nanos(), 1_000_000);
    }
}
