//! v1.14 Track 9: the cinematic camera (`Options.keySmoothCamera`): Java
//! 26.4.1's `MouseHandler.turnPlayer` eases every turn through a
//! `SmoothDouble` an axis while it is on.

use super::{Game, MOUSE_SENSITIVITY};

/// `Entity.turn`: a unit of the mouse handler's turn, in degrees.
const UNIT: f64 = 0.15;

/// `SmoothDouble`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct SmoothDouble {
    target: f64,
    done: f64,
    last: f64,
}

impl SmoothDouble {
    /// `getNewDeltaValue`.
    fn next(&mut self, turn: f64, time: f64) -> f64 {
        self.target += turn;
        let mut delta = self.target - self.done;
        let eased = self.last + 0.5 * (delta - self.last);
        // Java's Math.signum is zero at rest, even for negative zero.
        if (delta > 0.0 && delta > self.last) || (delta < 0.0 && delta < self.last) {
            delta = eased;
        }
        self.last = eased;
        self.done += delta * time;
        delta * time
    }
}

#[derive(Default)]
pub(super) struct SmoothCamera {
    on: bool,
    /// The mouse's way since the last frame, in its own units.
    moved: [f64; 2],
    axes: [SmoothDouble; 2],
}

impl SmoothCamera {
    pub fn toggle(&mut self) {
        *self = Self { on: !self.on, ..Self::default() };
    }

    /// Keeps a mouse move for the frame's turn. False while it is off, when
    /// the move turns the view at once.
    pub fn takes(&mut self, delta: (f64, f64)) -> bool {
        if self.on {
            self.moved[0] += delta.0;
            self.moved[1] += delta.1;
        }
        self.on
    }

    /// This frame's turn, in radians, `seconds` after the last one.
    fn turn(&mut self, per_unit: f64, seconds: f64) -> [f64; 2] {
        // Java's `sens`, which is also how fast the easing runs. A frame
        // longer than the easing itself would throw the view past its goal.
        let sens = per_unit / UNIT.to_radians();
        let time = (seconds * sens).min(1.0);
        let moved = std::mem::take(&mut self.moved);
        [0, 1].map(|i| self.axes[i].next(moved[i] * sens, time) * UNIT.to_radians())
    }
}

impl Game {
    /// Once a frame, with the time since the last one.
    pub(super) fn smooth_camera_frame(&mut self, seconds: f64) {
        if !self.smooth.on {
            return;
        }
        if !self.mouse_grabbed || self.inventory_open {
            self.smooth.moved = [0.0; 2];
            return;
        }
        let [x, y] = self.smooth.turn(f64::from(MOUSE_SENSITIVITY * self.settings.sensitivity), seconds);
        self.turn_player(x as f32, y as f32);
    }

    /// `LocalPlayer.turn`, with Invert Mouse, in radians.
    pub(super) fn turn_player(&mut self, x: f32, y: f32) {
        // The view is another entity's, which turns by itself.
        if self.session.camera.is_some() {
            return;
        }
        let sign = |invert: bool| if invert { -1.0 } else { 1.0 };
        self.session.player.look(x * sign(self.settings.invert_mouse_x), y * sign(self.settings.invert_mouse_y));
        // R11: `Entity.turn` → `AbstractBoat.onPassengerTurned`: every
        // mouse move is held within 105° of the boat (`clampRotation`).
        self.mobs.entities.clamp_boat_rider(&mut self.session.player, crate::entity::PlayerId::HOST);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `SmoothDouble.getNewDeltaValue` worked through by hand: the first
    /// step is half the way's speed, and the turn then runs out.
    #[test]
    fn the_easing_follows_smooth_double() {
        let mut s = SmoothDouble::default();
        // target 8, last 0: eased 4, and 8 > 0, so 4 * 0.25.
        assert_eq!(s.next(8.0, 0.25), 1.0);
        // delta 7, last 4: eased 5.5, 7 > 4, so 5.5 * 0.25.
        assert_eq!(s.next(0.0, 0.25), 1.375);
        // delta 5.625, last 5.5: eased 5.5625, taken.
        assert_eq!(s.next(0.0, 0.25), 1.390_625);
        // delta 4.234375 is below the last 5.5625, so it is used itself.
        assert_eq!(s.next(0.0, 0.25), 1.058_593_75);
    }

    /// Java 26.4.1 SmoothDouble keeps easing its history at rest, but
    /// Math.signum(0) never applies that history to the camera.
    #[test]
    fn a_completed_negative_turn_does_not_drift() {
        let mut s = SmoothDouble::default();
        assert_eq!(s.next(-8.0, 1.0), -4.0);
        assert_eq!(s.next(0.0, 1.0), -4.0);
        assert_eq!(s.next(0.0, 0.5), 0.0);
        assert_eq!(s.last, -2.0);
        assert_eq!(s.next(0.0, 0.5), 0.0);
        assert_eq!(s.done, -8.0);
    }

    #[test]
    fn a_smooth_turn_ends_where_a_plain_one_does() {
        let mut camera = SmoothCamera::default();
        assert!(!camera.takes((10.0, 0.0)), "off: the mouse turns the view itself");
        camera.toggle();
        let per_unit = f64::from(MOUSE_SENSITIVITY);
        assert!(camera.takes((100.0, -40.0)));
        let first = camera.turn(per_unit, 1.0 / 60.0);
        assert!(first[0] > 0.0 && first[0] < 100.0 * per_unit / 20.0, "it starts slowly: {first:?}");
        let mut total = first;
        for _ in 0..3000 {
            let turn = camera.turn(per_unit, 1.0 / 60.0);
            total = [total[0] + turn[0], total[1] + turn[1]];
        }
        assert!((total[0] - 100.0 * per_unit).abs() < 1e-6 && (total[1] + 40.0 * per_unit).abs() < 1e-6, "{total:?}");
        // Off and on again: nothing is left over.
        camera.takes((50.0, 50.0));
        camera.toggle();
        camera.toggle();
        assert_eq!(camera.turn(per_unit, 0.1), [0.0; 2]);
    }
}
