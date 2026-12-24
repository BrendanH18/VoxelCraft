//! Max Framerate: Java 26.3's `FramerateLimiter`, which waits after each
//! presented frame until the next one is due. It sleeps for most of the gap
//! and spins for the rest, learning how far the system's sleeps overshoot.
//! Java 26.4's `FramerateLimitTracker` lowers the cap for a minimised window
//! and a player who has gone away ([`away_cap`]).

use std::time::{Duration, Instant};

use super::settings::InactivityFps;

/// `AFK_THRESHOLD_MS` and `AFK_LIMIT`, then `LONG_AFK_THRESHOLD_MS` and
/// `LONG_AFK_LIMIT`.
const AFK: (Duration, u32) = (Duration::from_secs(60), 30);
const LONG_AFK: (Duration, u32) = (Duration::from_secs(600), 10);
/// `ICONIFIED_WINDOW_LIMIT`, with either choice of Reduce FPS When.
const MINIMIZED: u32 = 10;
/// A world others play in is run by this loop, which in Java has its own
/// server thread, so it stays above its 20 ticks a second.
const SHARED: u32 = 30;

/// `getFramerateLimit`: the cap for a `minimized` window or after `idle`
/// without input, in a world that others play in when `shared`.
pub(crate) fn away_cap(
    cap: Option<u32>,
    when: InactivityFps,
    idle: Duration,
    minimized: bool,
    shared: bool,
) -> Option<u32> {
    let limit = match when {
        _ if minimized => MINIMIZED,
        InactivityFps::Afk if idle > LONG_AFK.0 => LONG_AFK.1,
        InactivityFps::Afk if idle > AFK.0 => AFK.1,
        _ => return cap,
    };
    let limit = if shared { limit.max(SHARED) } else { limit };
    Some(cap.map_or(limit, |cap| cap.min(limit)))
}

/// Sleeps this much short of the target, then spins (Java's safety buffer).
const SPIN: Duration = Duration::from_micros(500);
/// Overshoots longer than this are treated as hiccups, not the sleep's bias.
const MAX_OVERSHOOT: Duration = Duration::from_millis(25);
const MAX_AVERAGE_OVERSHOOT: Duration = Duration::from_millis(2);

#[derive(Debug)]
pub(crate) struct FrameLimit {
    last_frame: Instant,
    last_input: Instant,
    overshoot: Duration,
    limit: u32,
}

impl Default for FrameLimit {
    fn default() -> Self {
        let now = Instant::now();
        Self { last_frame: now, last_input: now, overshoot: Duration::ZERO, limit: 0 }
    }
}

impl FrameLimit {
    /// `onInputReceived`.
    pub fn input(&mut self) {
        self.last_input = Instant::now();
    }

    /// How long the player has done nothing.
    pub fn idle(&self) -> Duration {
        self.last_input.elapsed()
    }

    /// After a frame: waits until `1 / fps` after the last one, or returns at
    /// once for `None` (Unlimited).
    pub fn wait(&mut self, fps: Option<u32>) {
        let Some(fps) = fps.filter(|&f| f > 0) else {
            self.last_frame = Instant::now();
            return;
        };
        if fps != self.limit {
            self.overshoot = Duration::ZERO;
            self.limit = fps;
        }
        let target = self.last_frame + Duration::from_secs(1) / fps;
        loop {
            let now = Instant::now();
            let Some(remaining) = target.checked_duration_since(now).filter(|r| !r.is_zero()) else { break };
            if remaining > self.overshoot + SPIN {
                let expected = remaining - self.overshoot - SPIN;
                std::thread::sleep(expected);
                let over = now.elapsed().saturating_sub(expected);
                if !over.is_zero() && over < MAX_OVERSHOOT {
                    self.overshoot = (over.mul_f64(0.1) + self.overshoot.mul_f64(0.9)).min(MAX_AVERAGE_OVERSHOOT);
                }
            } else {
                std::hint::spin_loop();
            }
        }
        self.last_frame = Instant::now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_who_has_gone_away_lowers_the_cap_as_in_java() {
        let s = Duration::from_secs;
        let afk = |cap, idle| away_cap(cap, InactivityFps::Afk, idle, false, false);
        assert_eq!((afk(None, s(60)), afk(Some(144), s(5))), (None, Some(144)));
        assert_eq!((afk(None, s(61)), afk(Some(144), s(61)), afk(Some(20), s(61))), (Some(30), Some(30), Some(20)));
        assert_eq!((afk(None, s(601)), afk(Some(144), s(601))), (Some(10), Some(10)));
        assert_eq!(away_cap(None, InactivityFps::Afk, s(601), false, true), Some(30), "other players keep their ticks");
        assert_eq!(away_cap(Some(120), InactivityFps::Minimized, s(9999), false, false), Some(120));
        // A minimised window, whichever is chosen.
        for when in [InactivityFps::Minimized, InactivityFps::Afk] {
            assert_eq!(away_cap(Some(120), when, s(0), true, false), Some(10));
            assert_eq!(away_cap(None, when, s(0), true, true), Some(30), "other players keep their ticks");
        }
    }

    #[test]
    fn frames_are_spaced_to_the_limit_and_unlimited_never_waits() {
        let mut limit = FrameLimit::default();
        limit.wait(Some(100));
        let start = Instant::now();
        for _ in 0..5 {
            limit.wait(Some(100));
        }
        let took = start.elapsed();
        assert!(took >= Duration::from_millis(49), "five frames at 100 fps take 50 ms, took {took:?}");
        // Loose: shared CI runners oversleep (356 ms was seen on macOS).
        assert!(took < Duration::from_secs(2), "{took:?}");
        let start = Instant::now();
        for _ in 0..100 {
            limit.wait(None);
        }
        // At the limit before it these would take a second.
        assert!(start.elapsed() < Duration::from_millis(500));
    }
}
