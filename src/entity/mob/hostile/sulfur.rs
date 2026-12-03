//! v1.2 Track 2c: the sulfur cube's goals on the hostile tables' selector,
//! replacing its own split AI (`mob::sulfur_cube`'s lure and heading).
//! `AbstractCubeMob.registerGoals` adds the cube goals ([`super::cube`]),
//! then `SulfurCube.addBehaviourGoals` its own; `addTargetingGoals` adds
//! none:
//!
//! | Priority | Goal | Flags |
//! | --- | --- | --- |
//! | 1 | `CubeMobFloatGoal` (every tick) | `JUMP`, `MOVE` |
//! | 4 | `CubeMobRandomDirectionGoal` | `LOOK` |
//! | 5 | `CubeMobKeepOnJumpingGoal` | `JUMP`, `MOVE` |
//! | 2 | `SulfurCubeTemptGoal(1.0, food or swallowable, false, 1.0)` | `LOOK` |
//! | 3 | `SulfurCubeSearchForItemsGoal` | `LOOK` |
//!
//! `SulfurCubeMobMoveControl` is the cubes' `CubeMobMoveControl` while it
//! holds no block. A block removes every goal (`collectEquipmentChanges`'s
//! `removeAllGoals`) and the move control does nothing; an empty body
//! registers the goals afresh.
use super::{Mob, reduced};
use crate::entity::{Ctx, MobKind, sulfur_cube};

/// `SulfurCubeTemptGoal`.
pub(super) const TEMPT: u8 = 0;
/// `SulfurCubeSearchForItemsGoal`.
pub(super) const SEARCH: u8 = 1;
/// The tempt goal's `stopDistance`.
const TEMPT_STOP: f64 = 1.0;

impl Mob {
    /// What tempts it: `#sulfur_cube_food` for a baby, any swallowable
    /// block for an adult.
    fn sulfur_tempted_by(&self, item: crate::item::Item) -> bool {
        if self.baby { sulfur_cube::is_food(item) } else { sulfur_cube::swallowable(item) }
    }

    /// `canUse` (and `canContinueToUse`) of the sulfur cube's goal `g`.
    /// The tempt goal (`TemptGoal.canUse`): after its `calmDown`, the
    /// nearest living player who is no spectator, holds a tempting item in
    /// either hand and stands within the tempt range of 8, scaled by how
    /// visible the player is (`forNonCombat().ignoreLineOfSight()`). The
    /// item search: an adult whose pickup timer ran out, with a swallowable
    /// item around (sensed by `Entities::sulfur_cube_upkeep`).
    pub(super) fn sulfur_goal_can_use(&mut self, g: u8, ctx: &Ctx) -> bool {
        let Some(s) = self.sulfur_cube.as_deref() else { return false };
        if g == SEARCH {
            return !self.baby && s.pickup_timer <= 0 && s.item.is_some();
        }
        if self.goals.calm_down > 0 {
            self.goals.calm_down -= 1;
            return false;
        }
        let mut best: Option<&crate::entity::Target> = None;
        for p in &ctx.players {
            let range = p.detection_range_for(sulfur_cube::TEMPT_RANGE, MobKind::SulfurCube);
            let d = p.pos.distance_squared(self.pos);
            if p.alive
                && !p.spectator
                && p.holds(|i| self.sulfur_tempted_by(i))
                && d <= range * range
                && best.is_none_or(|b| d < b.pos.distance_squared(self.pos))
            {
                best = Some(p);
            }
        }
        self.goals.tempt_player = best.map(|p| p.id);
        best.is_some()
    }

    /// `TemptGoal.stop`: no player, `stopNavigation` (the sulfur cube's
    /// `setWantedMovement(0.0)`), and `calmDown = reducedTickDelay(100)`.
    pub(super) fn sulfur_goal_stop(&mut self, g: u8) {
        if g != TEMPT {
            return;
        }
        self.goals.tempt_player = None;
        self.goals.calm_down = reduced(100);
        self.cube_set_wanted(0.0);
    }

    /// The goals' `tick`. The tempt goal asks the look control to turn the
    /// head toward the player (`setLookAt(player, maxHeadYRot + 20,
    /// maxHeadXRot)`), stops within a block (`setWantedMovement(0.0)`), else
    /// turns toward it (`lookAt(player, 10, 10)`) and heads that way
    /// aggressively; the item search turns toward its item and heads that way
    /// aggressively.
    pub(super) fn sulfur_goal_tick(&mut self, g: u8, ctx: &Ctx) {
        let Some(s) = self.sulfur_cube.as_deref() else { return };
        let at = if g == TEMPT {
            let Some(p) = ctx.players.iter().find(|p| Some(p.id) == self.goals.tempt_player) else { return };
            let eye = p.eye();
            self.set_look_at(eye, self.max_head_y_rot() + 20.0, self.max_head_x_rot());
            if self.pos.distance_squared(p.pos) < TEMPT_STOP * TEMPT_STOP {
                self.cube_set_wanted(0.0);
                return;
            }
            eye
        } else {
            let Some(item) = s.item else { return };
            item
        };
        self.cube_look_at(at);
        let yrot = self.yrot();
        self.cube_set_direction(yrot, true);
    }
}
