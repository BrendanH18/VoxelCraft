//! v1.14 Track 5: a mob passenger drives its mount as Java's does. The
//! passenger's goals use the vehicle's navigation and move control
//! (`Mob.getNavigation`, `getMoveControl` and `getControlledVehicle`), and
//! the vehicle's own `MOVE`, `LOOK` and `JUMP` goals are off
//! (`updateControlFlags`), so a skeleton walks its spider into bow range and
//! strafes with it, and a baby zombie runs its chicken at its prey.
//!
//! Here the passenger thinks on its own body, which sits on the mount, and
//! hands over what it asked for ([`Mob::leave_steer`]); the mount does it on
//! its next tick ([`Mob::follow_steer`]), as in Java, where passengers tick
//! after their vehicle. A goal's speed is a multiple of the walker's own
//! speed, so it is handed over as one and the mount runs at its own.

use super::ground::Operation;
use super::{Mob, MobKind};
use crate::entity::path;
use glam::DVec3;

/// The most a goal multiplies its mob's speed by.
const MAX_PACE: f64 = 4.0;

/// What a passenger asks of its mount for one tick.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Steer {
    wish: Option<DVec3>,
    pace: f64,
    op: Operation,
    wanted: DVec3,
    fresh: bool,
    face: Option<f32>,
    jump: bool,
    pathing: bool,
}

/// The mounts driven this way. The others that come with a rider (undead
/// horses, camel husks, zombie nautili, striders) follow their rider's
/// target in `entity::undead_mounts`.
pub(crate) fn driven(kind: MobKind) -> bool {
    matches!(kind, MobKind::Spider | MobKind::CaveSpider | MobKind::Chicken)
}

impl Mob {
    /// After a passenger's goals ran: keeps their `wish` at `speed` (blocks
    /// a second) for the mount.
    pub(super) fn leave_steer(&mut self, wish: Option<DVec3>, speed: f64) {
        let own = if crate::entity::zombie::calls_reinforcements(self.kind) {
            self.zombie_goal_speed()
        } else {
            self.goal_speed(1.0)
        };
        let pace = path::java_speed(speed) / path::java_speed(own).max(1e-6);
        let (op, wanted, fresh) = self.move_ctl.ground.take_orders();
        self.steer = Some(Steer {
            wish,
            pace: pace.min(MAX_PACE),
            op,
            wanted,
            fresh,
            face: self.face,
            jump: std::mem::take(&mut self.jump),
            pathing: self.pathing,
        });
    }

    /// The mount's movement this tick: its passenger's orders, or its `own`
    /// when it has none.
    pub(super) fn follow_steer(&mut self, own: (Option<DVec3>, f64)) -> (Option<DVec3>, f64) {
        if self.dying.is_some() || self.riding.is_some() || !driven(self.kind) {
            return own;
        }
        let Some(s) = self.steer.take() else { return own };
        self.move_ctl.ground.give_orders(s.op, s.wanted, s.fresh);
        self.face = s.face;
        self.jump |= s.jump;
        self.pathing = s.pathing;
        (s.wish, self.goal_speed(s.pace))
    }
}
