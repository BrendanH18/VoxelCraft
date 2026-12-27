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
use crate::entity::passing::Passing;
use crate::entity::targets::{Key, Placement};
use crate::physics::ray_aabb;
use crate::rules::GameMode;
use crate::session::PlayerSession;
use crate::world::{World, block::Block};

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
        let using = s.item_in_use(selected).map(|(stack, ticks, _)| (stack.item, ticks));
        let view = SeenPlayer { speed: p.movement_speed(), using };
        Self { feet: p.pos, look: [yaw, pitch], eye_height: p.eye_height(), view }
    }
}

/// What the crosshair is on: a player, named by `P`, or another entity.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Seen<P> {
    Player(P),
    Entity(Key),
    /// One before the block but beyond `entityInteractionRange`:
    /// `LocalPlayer.filterHitResult` makes it a miss, so there is nothing
    /// under the crosshair, not even that block.
    TooFar,
}

/// `Entity.isPickable`: what a crosshair stops at. Items, orbs and arrows
/// aren't, and a dragon is only through its parts.
pub fn pickable(entities: &Entities, key: Key) -> bool {
    match key {
        Key::Mob(_) | Key::Cart(_) | Key::Decor(_) | Key::Tnt(_) | Key::Crystal(_) => true,
        Key::Passing(p) => matches!(
            p,
            Passing::Bullet(_) | Passing::Fireball(_) | Passing::Thrown(_) | Passing::Falling(_) | Passing::Knot(_)
        ),
        Key::Display(i) => entities.displays.get(i).is_some_and(|e| e.interaction().is_some()),
        _ => false,
    }
}

/// `Projectile.getPickRadius`: how much bigger than its box a crosshair
/// finds an entity.
fn pick_radius(key: Key) -> f64 {
    let flies = matches!(key, Key::Passing(Passing::Fireball(_) | Passing::Bullet(_) | Passing::Thrown(_)));
    if flies { 1.0 } else { 0.0 }
}

/// Where the entity is, with a rearing polar bear's height; `None` once it
/// is gone. Falling blocks are the world's.
pub fn placement(world: &World, entities: &Entities, key: Key) -> Option<Placement> {
    match key {
        Key::Passing(p) => entities.sight(world.falling_blocks(), p).map(|s| s.at),
        _ => entities.seen_placement(key),
    }
}

/// `EntityType.getKey`'s path, of anything a camera can be on.
pub fn kind(world: &World, entities: &Entities, key: Key) -> String {
    match key {
        Key::Passing(p) => entities.sight(world.falling_blocks(), p).map_or_else(String::new, |s| s.kind.into()),
        _ => entities.target_type(key),
    }
}

/// Every entity here, those no command lists too.
fn all<'a>(world: &'a World, entities: &'a Entities) -> impl Iterator<Item = Key> + 'a {
    entities.targets().chain(entities.passing(world.falling_blocks()).map(Key::Passing))
}

/// On a LAN guest: which of its copies the host means by an entity of
/// `kind` at `pos`. A list its host left out of the snapshot is an older
/// one, so the entity may have moved on.
pub fn copy_of(world: &World, entities: &Entities, kind: &str, pos: DVec3) -> Option<Key> {
    const MOVED: f64 = 4.0;
    all(world, entities)
        .filter(|&k| self::kind(world, entities, k) == kind)
        .filter_map(|k| Some((k, placement(world, entities, k)?.pos.distance_squared(pos))))
        .filter(|&(_, far)| far < MOVED * MOVED)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(k, _)| k)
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

/// A player's box can hide an interaction or an editable block even
/// when PvP is disabled.
/// Retain only the nearest intersection while the server splits off
/// mutable access to the acting session and level.
#[derive(Clone, Copy, Debug)]
pub struct PlayerCover {
    pub(crate) viewer: crate::entity::PlayerId,
    pub(crate) distance: f64,
}

impl Entities {
    pub fn interaction_cover<'a>(
        &self,
        me: &PlayerSession,
        others: impl Iterator<Item = &'a PlayerSession>,
    ) -> Option<PlayerCover> {
        if !me.mode.can_interact() {
            return None;
        }
        let root = root_vehicle(self, None, me.player.vehicle);
        let (eye, dir) = (me.player.eye(), me.player.forward().as_dvec3());
        let reach = me.entity_reach().max(me.block_reach());
        let distance = others
            .filter(|s| !std::ptr::eq(*s, me) && stands(s))
            .filter(|s| root.is_none() || root_vehicle(self, None, s.player.vehicle) != root)
            .filter_map(|s| {
                let (min, max) = player_box(s);
                ray_aabb(eye, dir, min, max)
            })
            .filter(|&at| at < reach)
            .min_by(f64::total_cmp)?;
        Some(PlayerCover { viewer: me.id, distance })
    }

    pub fn with_interaction_cover<R>(&mut self, cover: Option<PlayerCover>, action: impl FnOnce(&mut Self) -> R) -> R {
        let saved = std::mem::replace(&mut self.interaction_cover, cover);
        let result = action(self);
        self.interaction_cover = saved;
        result
    }
}

/// `LocalPlayer.pick`: the entity `me` looks at, before the block it looks
/// at; [`Seen::TooFar`] when that one is out of reach. `others` are the
/// other players in the level. The look starts in the head of whatever `me`
/// sees through, which `ProjectileUtil.getEntityHitResult` leaves out, with
/// all it rides with.
pub fn seen<'a, P>(
    world: &World,
    entities: &Entities,
    me: &PlayerSession,
    others: impl Iterator<Item = (P, &'a PlayerSession)>,
) -> Option<Seen<P>> {
    seen_with_light(world, entities, me, others, false)
}

/// Include the otherwise untargetable outline of a light block while
/// the player holds the corresponding item in their main hand.
pub fn seen_with_light<'a, P>(
    world: &World,
    entities: &Entities,
    me: &PlayerSession,
    others: impl Iterator<Item = (P, &'a PlayerSession)>,
    holding_light: bool,
) -> Option<Seen<P>> {
    seen_with_outline(world, entities, me, others, holding_light.then_some(Block::LIGHT))
}

/// Use the same main-hand outline as the player's block and entity picks.
pub fn seen_with_item<'a, P>(
    world: &World,
    entities: &Entities,
    me: &PlayerSession,
    others: impl Iterator<Item = (P, &'a PlayerSession)>,
    slot: usize,
) -> Option<Seen<P>> {
    seen_with_outline(world, entities, me, others, me.full_outline(slot))
}

fn seen_with_outline<'a, P>(
    world: &World,
    entities: &Entities,
    me: &PlayerSession,
    others: impl Iterator<Item = (P, &'a PlayerSession)>,
    full_outline: Option<Block>,
) -> Option<Seen<P>> {
    pick(world, entities, me, others, full_outline)
        .map(|(at, what)| if at < me.entity_reach() { what } else { Seen::TooFar })
}

/// Preserve the nearest hit up to the longer reach. A missed interaction
/// still masks the block behind it when applying the shorter entity reach.
pub(crate) fn pick<'a, P>(
    world: &World,
    entities: &Entities,
    me: &PlayerSession,
    others: impl Iterator<Item = (P, &'a PlayerSession)>,
    full_outline: Option<Block>,
) -> Option<(f64, Seen<P>)> {
    let through = me.camera.and_then(|c| c.key(world, entities));
    let watched = |s: &PlayerSession| me.camera == Some(Camera::Player(s.id));
    let others: Vec<(P, &PlayerSession)> = others.collect();
    let together = match through {
        Some(key) => root_of(entities, key),
        None if me.camera.is_none() => root_vehicle(entities, None, me.player.vehicle),
        None => others.iter().find(|o| watched(o.1)).and_then(|o| root_vehicle(entities, None, o.1.player.vehicle)),
    };
    let (eye, dir) = (me.player.eye(), me.player.forward().as_dvec3());
    // It looks as far as the longer of the two reaches.
    let within = me.entity_reach();
    let longest = me.block_reach().max(within);
    let reach = world.raycast_outline(eye, dir, longest, full_outline).map_or(longest, |(_, t)| t);
    let mut nearest: Option<(f64, Seen<P>)> = None;
    let mut meet = |min: DVec3, max: DVec3, what: Seen<P>, root: Option<u32>| {
        if let Some(at) = ray_aabb(eye, dir, min, max).filter(|&at| at < reach)
            && nearest.as_ref().is_none_or(|(best, _)| at < *best)
            && (together.is_none() || root != together)
        {
            nearest = Some((at, what));
        }
    };
    let room = DVec3::splat(reach + 8.0);
    for key in all(world, entities).filter(|&k| pickable(entities, k) && Some(k) != through && entities.target_alive(k))
    {
        // `getEntitySectionStorage`'s search: nothing far off is asked for
        // its box.
        let Some(at) = placement(world, entities, key) else { continue };
        // `SulfurCube.canBePickedFromInside`: not with a block in it.
        if let Key::Mob(i) = key
            && entities.mobs[i].sulfur_has_block()
            && at.aabb.0.cmple(eye).all()
            && at.aabb.1.cmpgt(eye).all()
        {
            continue;
        }
        if at.aabb.0.cmple(eye + room).all() && at.aabb.1.cmpge(eye - room).all() {
            let more = DVec3::splat(pick_radius(key));
            meet(at.aabb.0 - more, at.aabb.1 + more, Seen::Entity(key), root_of(entities, key));
        }
    }
    for (who, other) in others.into_iter().filter(|(_, s)| stands(s) && !watched(s)) {
        let (min, max) = player_box(other);
        meet(min, max, Seen::Player(who), root_vehicle(entities, None, other.player.vehicle));
    }
    if let Some((hit, at)) = entities.fight_raycast(eye, dir, reach)
        && let Some(dragon) = dragon_key(entities, hit).filter(|&k| Some(k) != through)
        && nearest.as_ref().is_none_or(|(best, _)| at < *best)
    {
        nearest = Some((at, Seen::Entity(dragon)));
    }
    nearest
}

/// Whose part a dragon's box is.
fn dragon_key(entities: &Entities, hit: Hit) -> Option<Key> {
    match hit {
        Hit::Crystal(_) => None,
        Hit::Dragon(_) => Some(Key::Dragon),
        Hit::Wild(id, _) => {
            let at = entities.wild_dragons.dragons.iter().position(|w| w.id == id)?;
            Some(Key::Passing(Passing::Dragon(at)))
        }
    }
}

/// The cart or boat a spectator can look into: a `MenuProvider`, as every
/// `ContainerEntity` is and no animal, villager or furnace cart.
pub fn menu_vehicle(entities: &Entities, key: Key) -> Option<u32> {
    let Key::Cart(i) = key else { return None };
    entities.minecarts.get(i).filter(|c| c.slot_count() > 0).map(|c| c.id)
}

/// `Entity.xo`, `yo` and `zo`: where an entity stood a tick ago, to draw it
/// on its way from. What hangs or lies still is where it is.
pub fn place_before(world: &World, entities: &Entities, key: Key) -> Option<DVec3> {
    Some(match key {
        Key::Mob(i) => entities.mobs.get(i)?.previous_pos,
        Key::Item(i) => entities.items.get(i)?.previous_pos,
        Key::Orb(i) => entities.orbs.get(i)?.previous_pos,
        Key::Cart(i) => entities.minecarts.get(i)?.previous_pos,
        Key::Decor(i) if !entities.decor.get(i)?.is_hanging() => entities.decor[i].previous_pos,
        Key::Arrow(i) => entities.arrows.get(i)?.previous_pos,
        Key::Trident(i) => entities.tridents.get(i)?.previous_pos,
        Key::Tnt(i) => entities.tnt.get(i)?.previous_pos,
        Key::Dragon => entities.fight.as_ref()?.dragon.as_ref()?.previous_pos,
        Key::Decor(_) | Key::Crystal(_) => entities.target_placement(key)?.pos,
        Key::Display(i) => entities.displays.get(i)?.location(0.0).0,
        Key::Passing(p) => entities.sight(world.falling_blocks(), p)?.before,
    })
}

/// `Entity.getViewYRot` and `getViewXRot`, `alpha` of the way through the
/// tick: where an entity looks, in Java's degrees. A mob looks along its
/// head (`yHeadRot`), whichever way its body stands.
pub fn view_rotation(world: &World, entities: &Entities, key: Key, alpha: f32) -> Option<[f64; 2]> {
    if let Key::Display(i) = key {
        return Some(entities.displays.get(i)?.location(f64::from(alpha)).1);
    }
    if let Key::Mob(i) = key {
        let [body, head, pitch, ..] = entities.mobs.get(i)?.render_pose(alpha);
        let yaw = crate::knockback::java_yaw_degrees(body + head);
        return Some([f64::from(yaw), -f64::from(pitch).to_degrees()]);
    }
    placement(world, entities, key).map(|at| at.rotation)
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
