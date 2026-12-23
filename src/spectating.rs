//! v1.14 Track 9: what every spectator can do, whichever screen, seat or
//! connection it plays through: look at an entity to click on, pick how fast
//! it flies and, in [`crate::commands::spectating`], see through an entity
//! and go to another player. Java 26.4.1's `LocalPlayer.pick`,
//! `MouseHandler.onScroll` and `ServerGamePacketListenerImpl`.

use glam::DVec3;

use crate::entity::Entities;
use crate::entity::dragon::Hit;
use crate::entity::targets::Key;
use crate::physics::ray_aabb;
use crate::rules::GameMode;
use crate::session::PlayerSession;
use crate::world::World;

/// `Abilities.flyingSpeed`: what a player flies at until the wheel says
/// otherwise.
pub const FLY_SPEED: f32 = 0.05;
/// `MouseHandler.onScroll`: the fastest the wheel goes, and one notch.
pub const FASTEST: f32 = 0.2;
const NOTCH: f32 = 0.005;

/// The flying speed after the wheel turned `lines` up.
pub fn wheel_fly_speed(now: f32, lines: f64) -> f32 {
    (now + lines as f32 * NOTCH).clamp(0.0, FASTEST)
}

/// A flying speed another machine asked for, if a wheel could give it.
pub fn checked_fly_speed(asked: f32) -> Option<f32> {
    (asked.is_finite() && (0.0..=FASTEST).contains(&asked)).then_some(asked)
}

/// What the crosshair is on: a player, named by `P`, or another entity.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Seen<P> {
    Player(P),
    Entity(Key),
}

/// `Entity.isPickable`: what a crosshair stops at. Items, orbs and arrows
/// aren't, and the dragon is only through its parts.
pub fn pickable(key: Key) -> bool {
    matches!(key, Key::Mob(_) | Key::Cart(_) | Key::Decor(_) | Key::Tnt(_) | Key::Crystal(_))
}

/// `Minecraft.crosshairPickEntity`: the entity `me` looks at, within reach
/// and not behind the block it looks at. `others` are the other players'
/// boxes, spectators left out.
pub fn seen<P>(
    world: &World,
    entities: &Entities,
    me: &PlayerSession,
    others: impl Iterator<Item = (P, (DVec3, DVec3))>,
) -> Option<Seen<P>> {
    let (eye, dir) = (me.player.eye(), me.player.forward().as_dvec3());
    let mut reach = me.entity_reach();
    if let Some(hit) = me.block_hit(world) {
        reach = reach.min(hit.point.distance(eye));
    }
    let mut nearest: Option<(f64, Seen<P>)> = None;
    let mut meet = |min: DVec3, max: DVec3, what: Seen<P>| {
        if let Some(at) = ray_aabb(eye, dir, min, max).filter(|&at| at <= reach)
            && nearest.as_ref().is_none_or(|(best, _)| at < *best)
        {
            nearest = Some((at, what));
        }
    };
    let room = DVec3::splat(reach + 8.0);
    for key in entities.targets().filter(|&k| pickable(k) && entities.target_alive(k)) {
        // `getEntitySectionStorage`'s search: nothing far off is asked for
        // its box.
        let Some(at) = entities.target_placement(key) else { continue };
        if at.aabb.0.cmple(eye + room).all() && at.aabb.1.cmpge(eye - room).all() {
            meet(at.aabb.0, at.aabb.1, Seen::Entity(key));
        }
    }
    for (who, (min, max)) in others {
        meet(min, max, Seen::Player(who));
    }
    if let Some((Hit::Dragon(_), at)) = entities.fight_raycast(eye, dir, reach)
        && nearest.as_ref().is_none_or(|(best, _)| at < *best)
    {
        nearest = Some((at, Seen::Entity(Key::Dragon)));
    }
    nearest.map(|(_, what)| what)
}

/// `Entity.getViewYRot` and `getViewXRot`, `alpha` of the way through the
/// tick: where an entity looks, in Java's degrees. A mob looks along its
/// head (`yHeadRot`), whichever way its body stands.
pub fn view_rotation(entities: &Entities, key: Key, alpha: f32) -> Option<[f64; 2]> {
    if let Key::Mob(i) = key {
        let [body, head, pitch, ..] = entities.mobs.get(i)?.render_pose(alpha);
        let yaw = crate::knockback::java_yaw_degrees(body + head);
        return Some([f64::from(yaw), -f64::from(pitch).to_degrees()]);
    }
    entities.target_placement(key).map(|at| at.rotation)
}

/// Whether another player can be seen by a crosshair (`Player.isPickable`).
pub fn stands(session: &PlayerSession) -> bool {
    session.mode != GameMode::Spectator && !session.vitals.is_dead()
}

/// A player's box.
pub fn player_box(session: &PlayerSession) -> (DVec3, DVec3) {
    session.player.collision_shape().aabb(session.player.pos)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Mth.clamp(speed + wheel * 0.005F, 0.0F, 0.2F)`.
    #[test]
    fn the_wheel_changes_the_flying_speed_within_javas_bounds() {
        let up = wheel_fly_speed(FLY_SPEED, 1.0);
        assert!((up - 0.055).abs() < 1e-6);
        assert!((wheel_fly_speed(up, -2.0) - 0.045).abs() < 1e-6);
        assert_eq!(wheel_fly_speed(0.19, 10.0), 0.2);
        assert_eq!(wheel_fly_speed(0.004, -1.0), 0.0);
        for bad in [f32::NAN, f32::INFINITY, -0.01, 0.21] {
            assert_eq!(checked_fly_speed(bad), None, "{bad}");
        }
        assert_eq!(checked_fly_speed(0.2), Some(0.2));
    }
}
