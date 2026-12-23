//! v1.14 Track 9: what every spectator can do, whichever screen, seat or
//! connection it plays through: look at an entity to click on, pick how fast
//! it flies and, in [`crate::commands::spectating`], see through an entity
//! and go to another player. Java 26.4.1's `LocalPlayer.pick`,
//! `MouseHandler.onScroll` and `ServerGamePacketListenerImpl`.

use glam::DVec3;

use crate::camera::SeenPlayer;
use crate::commands::riding::Camera;
use crate::entity::Entities;
use crate::entity::dragon::Hit;
use crate::entity::mounts::MOB_VEHICLE;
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

/// Another player as the view through them needs it.
#[derive(Clone, Copy, Debug)]
pub struct Watched {
    pub feet: DVec3,
    /// `getYRot` and `getXRot`.
    pub look: [f64; 2],
    pub eye_height: f64,
    pub view: SeenPlayer,
}

impl Watched {
    /// `s`, with hotbar slot `selected`.
    pub fn of(s: &PlayerSession, selected: usize) -> Self {
        let p = &s.player;
        let (yaw, pitch) = crate::agent::command::java_rotation(p.yaw, p.pitch);
        let view = SeenPlayer { speed: p.movement_speed(), using: s.using(selected) };
        Self { feet: p.pos, look: [yaw, pitch], eye_height: p.eye_height(), view }
    }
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

/// `Entity.getRootVehicle`, as a vehicle's number: of what has the number
/// `own` and rides `riding`.
fn root_vehicle(entities: &Entities, own: Option<u32>, mut riding: Option<u32>) -> Option<u32> {
    let mut root = own;
    // Nothing rides itself, whatever a save says.
    for _ in 0..16 {
        let Some(vehicle) = riding else { break };
        root = riding;
        riding = match entities.vehicle_key(vehicle) {
            Some(Key::Mob(i)) => entities.mobs[i].riding,
            _ => None,
        };
    }
    root
}

/// The same of an entity; `None` for one that can't ride or be ridden.
fn root_of(entities: &Entities, key: Key) -> Option<u32> {
    match key {
        Key::Mob(i) => root_vehicle(entities, Some(MOB_VEHICLE | entities.mobs[i].uid), entities.mobs[i].riding),
        Key::Cart(i) => Some(entities.minecarts[i].id),
        _ => None,
    }
}

/// `Minecraft.crosshairPickEntity`: the entity `me` looks at, within reach
/// and not behind the block it looks at. `others` are the other players in
/// the level. The look starts in the head of whatever `me` sees through,
/// which `ProjectileUtil.getEntityHitResult` leaves out, with all it rides
/// with.
pub fn seen<'a, P>(
    world: &World,
    entities: &Entities,
    me: &PlayerSession,
    others: impl Iterator<Item = (P, &'a PlayerSession)>,
) -> Option<Seen<P>> {
    let through = me.camera.and_then(|c| c.key(entities));
    let watched = |s: &PlayerSession| me.camera == Some(Camera::Player(s.id));
    let others: Vec<(P, &PlayerSession)> = others.collect();
    let together = match through {
        Some(key) => root_of(entities, key),
        None => others.iter().find(|o| watched(o.1)).and_then(|o| root_vehicle(entities, None, o.1.player.vehicle)),
    };
    let (eye, dir) = (me.player.eye(), me.player.forward().as_dvec3());
    let mut reach = me.entity_reach();
    if let Some(hit) = me.block_hit(world) {
        reach = reach.min(hit.point.distance(eye));
    }
    let mut nearest: Option<(f64, Seen<P>)> = None;
    let mut meet = |min: DVec3, max: DVec3, what: Seen<P>, root: Option<u32>| {
        if let Some(at) = ray_aabb(eye, dir, min, max).filter(|&at| at <= reach)
            && nearest.as_ref().is_none_or(|(best, _)| at < *best)
            && (together.is_none() || root != together)
        {
            nearest = Some((at, what));
        }
    };
    let room = DVec3::splat(reach + 8.0);
    for key in entities.targets().filter(|&k| pickable(k) && Some(k) != through && entities.target_alive(k)) {
        // `getEntitySectionStorage`'s search: nothing far off is asked for
        // its box.
        let Some(at) = entities.target_placement(key) else { continue };
        if at.aabb.0.cmple(eye + room).all() && at.aabb.1.cmpge(eye - room).all() {
            meet(at.aabb.0, at.aabb.1, Seen::Entity(key), root_of(entities, key));
        }
    }
    for (who, other) in others.into_iter().filter(|(_, s)| stands(s) && !watched(s)) {
        let (min, max) = player_box(other);
        meet(min, max, Seen::Player(who), root_vehicle(entities, None, other.player.vehicle));
    }
    if through != Some(Key::Dragon)
        && let Some((Hit::Dragon(_), at)) = entities.fight_raycast(eye, dir, reach)
        && nearest.as_ref().is_none_or(|(best, _)| at < *best)
    {
        nearest = Some((at, Seen::Entity(Key::Dragon)));
    }
    nearest.map(|(_, what)| what)
}

/// The cart or boat a spectator can look into: a `MenuProvider`, as every
/// `ContainerEntity` is and no animal, villager or furnace cart.
pub fn menu_vehicle(entities: &Entities, key: Key) -> Option<u32> {
    let Key::Cart(i) = key else { return None };
    entities.minecarts.get(i).filter(|c| c.slot_count() > 0).map(|c| c.id)
}

/// `Entity.xo`, `yo` and `zo`: where an entity stood a tick ago, to draw it
/// on its way from. What hangs or lies still is where it is.
pub fn place_before(entities: &Entities, key: Key) -> Option<DVec3> {
    Some(match key {
        Key::Mob(i) => entities.mobs.get(i)?.previous_pos,
        Key::Item(i) => entities.items.get(i)?.previous_pos,
        Key::Orb(i) => entities.orbs.get(i)?.previous_pos,
        Key::Cart(i) => entities.minecarts.get(i)?.previous_pos,
        Key::Decor(i) if entities.decor.get(i)?.kind == crate::entity::decor::Kind::Stand => {
            entities.decor[i].previous_pos
        }
        Key::Arrow(i) => entities.arrows.get(i)?.previous_pos,
        Key::Trident(i) => entities.tridents.get(i)?.previous_pos,
        Key::Tnt(i) => entities.tnt.get(i)?.previous_pos,
        Key::Dragon => entities.fight.as_ref()?.dragon.as_ref()?.previous_pos,
        Key::Decor(_) | Key::Crystal(_) => entities.target_placement(key)?.pos,
    })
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
fn stands(session: &PlayerSession) -> bool {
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
