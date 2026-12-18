//! When the window draws its next frame.
//!
//! Playing, a frame follows the last as fast as Max Framerate and VSync
//! allow. A menu has nothing new to show most of the time, so it draws at
//! once when there is input and otherwise only as often as its picture
//! changes: the title's panorama turns smoothly, a paused world stands
//! still, and a window nobody can see is only looked in on. Between frames
//! the event loop sleeps, and any event wakes it.
//!
//! Java 26.4's `FramerateLimitTracker` holds its out-of-level menus at 60
//! FPS and a minimised window at 10. VoxelCraft goes further: a paused
//! world, which Java draws at full rate, is held too.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The title's panorama: a little under one frame at 75 Hz, so that VSync
/// lands it on an even 60 to 82 frames a second at every common refresh rate.
const SMOOTH: Duration = Duration::from_millis(12);
/// A menu in a window that isn't the active one.
const UNFOCUSED: Duration = Duration::from_millis(33);
/// A paused world: enough for the text caret, a tooltip's delay and anything
/// that finishes loading behind the menu.
const STILL: Duration = Duration::from_millis(100);
/// Java's `ICONIFIED_WINDOW_LIMIT`, 10 a second.
pub(super) const HIDDEN: Duration = Duration::from_millis(100);
/// Input draws at once, but a fast mouse without VSync no more than this often.
const INPUT: Duration = Duration::from_millis(4);

/// What the window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Scene {
    /// A world that is running, or a scripted run: never held back here.
    Live,
    /// The title screen and its menus.
    Title,
    /// A paused world behind a menu; `busy` while chunks still load, a
    /// controller is connected (it is read once a frame) or a part of the
    /// menu moves.
    Paused { busy: bool },
}

/// Set by whatever draws something that moves on its own, read and cleared
/// once a frame.
static MOVING: AtomicBool = AtomicBool::new(false);

/// Part of the menu being drawn moves by itself (a toast sliding in, a long
/// label scrolling), so the next frame shouldn't wait for input.
pub(super) fn moving() {
    MOVING.store(true, Ordering::Relaxed);
}

/// Whether [`moving`] was called since the last time this was.
pub(super) fn take_moving() -> bool {
    MOVING.swap(false, Ordering::Relaxed)
}

/// How long a menu may keep its last frame up without input, or `None` to
/// draw the next one straight away.
fn idle(scene: Scene, hidden: bool, focused: bool) -> Option<Duration> {
    match scene {
        Scene::Live => None,
        _ if hidden => Some(HIDDEN),
        Scene::Title | Scene::Paused { busy: true } if focused => Some(SMOOTH),
        Scene::Title | Scene::Paused { busy: true } => Some(UNFOCUSED),
        Scene::Paused { busy: false } => Some(STILL),
    }
}

/// The window's frame clock.
#[derive(Debug)]
pub(super) struct Pacing {
    /// When the last frame began.
    drawn: Option<Instant>,
    /// Something happened since: the next frame is wanted now.
    input: bool,
    focused: bool,
    occluded: bool,
}

impl Default for Pacing {
    fn default() -> Self {
        Self { drawn: None, input: true, focused: true, occluded: false }
    }
}

impl Pacing {
    /// A window event other than a redraw arrived.
    pub fn event(&mut self) {
        self.input = true;
    }

    pub fn focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// The system says none of the window can be seen (or that it can again).
    pub fn occluded(&mut self, occluded: bool) {
        self.occluded = occluded;
    }

    /// A frame is being drawn.
    pub fn frame(&mut self, now: Instant) {
        self.drawn = Some(now);
        self.input = false;
    }

    /// When the next frame is due: `None` for now. `hidden` when the last
    /// frame had no window to go to.
    pub fn due(&self, scene: Scene, hidden: bool, now: Instant) -> Option<Instant> {
        let drawn = self.drawn?;
        let hidden = hidden || self.occluded;
        let wait = idle(scene, hidden, self.focused)?;
        let wait = if self.input { INPUT } else { wait };
        Some(drawn + wait).filter(|&at| at > now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAUSED: Scene = Scene::Paused { busy: false };

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// Frames drawn in a second of `scene` when each is drawn as it's due.
    fn frames(pacing: &mut Pacing, scene: Scene, hidden: bool) -> u32 {
        // Clear of the frames a run before this one drew.
        let start = pacing.drawn.map_or_else(Instant::now, |last| last + ms(1000));
        let (mut now, mut n) = (start, 0);
        while now < start + ms(1000) {
            match pacing.due(scene, hidden, now) {
                Some(at) => now = at,
                None => {
                    pacing.frame(now);
                    n += 1;
                }
            }
        }
        n
    }

    #[test]
    fn menus_draw_only_as_often_as_they_change() {
        let mut p = Pacing::default();
        assert_eq!(frames(&mut p, Scene::Title, false), 84);
        assert_eq!(frames(&mut p, PAUSED, false), 10);
        assert_eq!(frames(&mut p, Scene::Paused { busy: true }, false), 84);
        p.focused(false);
        assert_eq!(frames(&mut p, Scene::Title, false), 31);
        assert_eq!(frames(&mut p, PAUSED, false), 10);
        assert_eq!(frames(&mut p, Scene::Title, true), 10, "Java's limit for a minimised window");
        p.occluded(true);
        assert_eq!(frames(&mut p, PAUSED, false), 10);
    }

    #[test]
    fn input_draws_the_next_frame_at_once() {
        let mut p = Pacing::default();
        let t = Instant::now();
        assert_eq!(p.due(PAUSED, false, t), None, "the first frame doesn't wait");
        p.frame(t);
        assert_eq!(p.due(PAUSED, false, t + ms(10)), Some(t + STILL));
        p.event();
        assert_eq!(p.due(PAUSED, false, t + ms(10)), None);
        assert_eq!(p.due(PAUSED, false, t + ms(1)), Some(t + INPUT), "a fast mouse is bounded");
        p.frame(t + ms(10));
        assert_eq!(p.due(PAUSED, false, t + ms(20)), Some(t + ms(10) + STILL), "input is used up by its frame");
        assert_eq!(p.due(PAUSED, true, t + ms(20)), Some(t + ms(10) + HIDDEN));
        p.event();
        assert_eq!(p.due(PAUSED, true, t + ms(20)), None, "a window coming back shows at once");
    }

    #[test]
    fn a_running_world_is_never_held_back() {
        let mut p = Pacing::default();
        let t = Instant::now();
        p.frame(t);
        p.focused(false);
        p.occluded(true);
        assert_eq!(p.due(Scene::Live, true, t), None);
    }
}
