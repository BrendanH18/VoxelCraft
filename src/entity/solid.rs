//! v1.0 round 2 R1: the entities a player collides with
//! (`EntityGetter.getEntityCollisions` with `Entity.canCollideWith`): boats
//! and rafts (`AbstractBoat.canBeCollidedWith`), living shulkers
//! (`Shulker.canBeCollidedWith`) and adult happy ghasts, which a player
//! collides with from above (`HappyGhast.canBeCollidedWith` on the client:
//! the player's feet at or over the ghast's top) or while the ghast holds
//! still (`isOnStillTimeout`). Minecarts and every other entity don't
//! collide. A player's own vehicle is left out
//! (`isPassengerOfSameVehicle`).
//!
//! v1.1 Track 2 (MOB-02a, MOB-02c): mobs collide through the same
//! `Entity.collide` (`Entities::mob_solids`, read by every mob mover through
//! `Mob::solid_entities`), with the server's `canBeCollidedWith`: boats and
//! rafts, living shulkers, and adult happy ghasts holding still
//! (`isOnStillTimeout`), or carrying a passenger when the mover is a happy
//! ghast itself. A mob riding a boat is left out of that boat's box.

use glam::DVec3;

use super::{Entities, Mob, MobKind};
use crate::physics::EntityBox;
use crate::player::Player;

/// How far past the player's box to look: well beyond a tick's move and
/// Auto-Jump's look-ahead (`max(speed * 7, move)`).
const REACH: f64 = 8.0;

/// What owns a box mobs collide with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum SolidOwner {
    /// A boat or raft, by id.
    Boat(u32),
    /// A mob, by its index in `Entities::mobs`.
    Mob(usize),
}

/// One entity a mob may collide with this tick (`canBeCollidedWith` on the
/// server), gathered before the mobs move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Solid {
    pub owner: SolidOwner,
    pub bounds: EntityBox,
    /// A happy ghast carrying a passenger (`isVehicle`): solid to other
    /// happy ghasts even when it isn't holding still.
    ghast_vehicle: bool,
    /// Solid to every mob: a boat, a living shulker, a still adult ghast.
    always: bool,
}

/// The box of mob `m` if it collides with mobs (`Shulker`, `HappyGhast`).
fn mob_solid(i: usize, m: &Mob) -> Option<Solid> {
    if !m.alive() {
        return None;
    }
    let (always, ghast_vehicle) = match m.kind {
        MobKind::Shulker => (true, false),
        MobKind::HappyGhast if !m.baby => (
            m.happy_ghast.as_ref().is_some_and(|g| g.still()),
            m.mount.as_ref().is_some_and(|s| super::happy_ghast::passengers(s).next().is_some()),
        ),
        _ => return None,
    };
    (always || ghast_vehicle).then(|| Solid { owner: SolidOwner::Mob(i), bounds: m.aabb(), always, ghast_vehicle })
}

impl Entities {
    /// The collision boxes of the entities `player` collides with near it,
    /// for [`Player::solid_entities`].
    pub fn solid_boxes_for(&self, player: &Player) -> Vec<(DVec3, DVec3)> {
        let (min, max) = player.collision_shape().aabb(player.pos);
        let (lo, hi) = (min - DVec3::splat(REACH), max + DVec3::splat(REACH));
        let near = |(a, b): (DVec3, DVec3)| a.cmplt(hi).all() && b.cmpgt(lo).all();
        let mut out = Vec::new();
        for cart in &self.minecarts {
            if cart.kind.boat().is_some() && player.vehicle != Some(cart.id) && near(cart.aabb()) {
                out.push(cart.aabb());
            }
        }
        for m in &self.mobs {
            if !m.alive() {
                continue;
            }
            let solid = match m.kind {
                MobKind::Shulker => true,
                MobKind::HappyGhast if !m.baby => {
                    let (_, top) = m.aabb();
                    player.pos.y >= top.y || m.happy_ghast.as_ref().is_some_and(|g| g.still())
                }
                _ => false,
            };
            if solid && near(m.aabb()) {
                out.push(m.aabb());
            }
        }
        out
    }

    /// v1.1 Track 2: every entity mobs collide with, before they move.
    pub(super) fn mob_solids(&self) -> Vec<Solid> {
        let mut out = Vec::new();
        for cart in &self.minecarts {
            if cart.kind.boat().is_some() {
                let owner = SolidOwner::Boat(cart.id);
                out.push(Solid { owner, bounds: cart.aabb(), always: true, ghast_vehicle: false });
            }
        }
        out.extend(self.mobs.iter().enumerate().filter_map(|(i, m)| mob_solid(i, m)));
        out
    }

    /// Mob `i` has moved: its entry in `solids` follows it (a shulker's
    /// teleport, a ghast's flight), or leaves once it stops colliding.
    pub(super) fn refresh_mob_solid(&self, i: usize, solids: &mut Vec<Solid>) {
        let fresh = mob_solid(i, &self.mobs[i]);
        match solids.iter().position(|s| s.owner == SolidOwner::Mob(i)) {
            Some(at) => match fresh {
                Some(s) => solids[at] = s,
                None => {
                    solids.swap_remove(at);
                }
            },
            None => solids.extend(fresh),
        }
    }

    /// v1.2 Track 4 (PLY-02c): the boxes every entity that isn't a happy
    /// ghast collides with in its own move (`Entity.collide`'s
    /// `getEntityCollisions` with `canCollideWith`, which asks
    /// `canBeCollidedWith(mover)` on the server): boats and rafts
    /// (`AbstractBoat`, always), living shulkers (`Shulker.isAlive()`) and
    /// adult happy ghasts holding still (`isOnStillTimeout`; carrying a
    /// passenger only counts for another ghast). Dropped items, orbs,
    /// primed TNT, falling blocks and armor stands move against these.
    pub fn collidable_boxes(&self) -> Vec<EntityBox> {
        let mut out: Vec<EntityBox> =
            self.minecarts.iter().filter(|c| c.kind.boat().is_some()).map(|c| c.aabb()).collect();
        out.extend(
            self.mobs.iter().enumerate().filter_map(|(i, m)| mob_solid(i, m)).filter(|s| s.always).map(|s| s.bounds),
        );
        out
    }

    /// v1.1 Track 5: whether an entity a block query collides with
    /// (`EntitySelector.CAN_BE_COLLIDED_WITH`, `canBeCollidedWith(null)`
    /// on the server: boats and rafts, living shulkers, adult happy ghasts
    /// holding still) overlaps `min..max` (`getEntityCollisions` inflates
    /// the box by 1e-7), as `level.noCollision(aabb)` sees it.
    pub fn collidable_in(&self, min: DVec3, max: DVec3) -> bool {
        let (lo, hi) = (min - DVec3::splat(1.0e-7), max + DVec3::splat(1.0e-7));
        let hits = |(a, b): (DVec3, DVec3)| a.cmplt(hi).all() && b.cmpgt(lo).all();
        self.minecarts.iter().any(|c| c.kind.boat().is_some() && hits(c.aabb()))
            || self.mobs.iter().any(|m| {
                m.alive()
                    && match m.kind {
                        MobKind::Shulker => true,
                        MobKind::HappyGhast => !m.baby && m.happy_ghast.as_ref().is_some_and(|g| g.still()),
                        _ => false,
                    }
                    && hits(m.aabb())
            })
    }
}

impl Entities {
    /// v1.1 Track 2 (FOO-04a): the boxes boat `i` collides with (v1.2
    /// Track 4, PLY-02c: or minecart `i`, `AbstractMinecart.canCollideWith`)
    /// (`AbstractBoat.canVehicleCollide`: anything that collides or is
    /// pushable and isn't aboard it): other boats, minecarts (not
    /// cushions), living shulkers, still adult happy ghasts, pushable mobs
    /// (`LivingEntity.isPushable`) and living players who don't ride it, as
    /// of the last entity update. Only those within reach of its box.
    pub(super) fn boat_solids(&self, i: usize, out: &mut Vec<EntityBox>) {
        out.clear();
        let boat = &self.minecarts[i];
        let (min, max) = boat.aabb();
        let (lo, hi) = (min - DVec3::splat(REACH), max + DVec3::splat(REACH));
        let mut add = |(a, b): EntityBox| {
            if a.cmplt(hi).all() && b.cmpgt(lo).all() {
                out.push((a, b));
            }
        };
        for (j, cart) in self.minecarts.iter().enumerate() {
            if j != i && cart.kind.cushion().is_none() {
                add(cart.aabb());
            }
        }
        for m in &self.mobs {
            if !m.alive() || m.riding == Some(boat.id) {
                continue;
            }
            let collides = m.kind == MobKind::Shulker
                || m.kind == MobKind::HappyGhast && !m.baby && m.happy_ghast.as_ref().is_some_and(|g| g.still());
            let pushable = super::minecart::mob_pushable(m)
                && m.kind != MobKind::Shulker
                && m.creaking.as_ref().is_none_or(|s| s.can_move);
            if collides || pushable {
                add(m.aabb());
            }
        }
        for &(id, bounds) in &self.player_boxes {
            if boat.rider != Some(id) && boat.second_rider != Some(id) {
                add(bounds);
            }
        }
    }
}

/// Mob `i` left by `swap_remove`, which moved the last mob (formerly at
/// index `len`) into its place.
pub(super) fn mob_swap_removed(solids: &mut Vec<Solid>, i: usize, len: usize) {
    solids.retain(|s| s.owner != SolidOwner::Mob(i));
    for s in solids.iter_mut() {
        if s.owner == SolidOwner::Mob(len) {
            s.owner = SolidOwner::Mob(i);
        }
    }
}

/// Fills `m.solid_entities` (mob `i`) with the boxes of `solids` near it
/// that it collides with (`Entity.canCollideWith`): not its own, nor the
/// boat it rides (`isPassengerOfSameVehicle`).
pub(super) fn fill_mob_solids(i: usize, m: &mut Mob, solids: &[Solid]) {
    m.solid_entities.clear();
    if solids.is_empty() {
        return;
    }
    let (min, max) = m.aabb();
    let (lo, hi) = (min - DVec3::splat(REACH), max + DVec3::splat(REACH));
    for s in solids {
        let collides = match s.owner {
            SolidOwner::Mob(j) => j != i && (s.always || s.ghast_vehicle && m.kind == MobKind::HappyGhast),
            SolidOwner::Boat(id) => m.riding != Some(id),
        };
        let (a, b) = s.bounds;
        if collides && a.cmplt(hi).all() && b.cmpgt(lo).all() {
            m.solid_entities.push(s.bounds);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::minecart::CartKind;
    use crate::physics::test_util::Grid;

    #[test]
    fn boats_shulkers_and_ghasts_stood_on_collide_and_carts_do_not() {
        let mut e = Entities::new(1);
        let player = Player::new(DVec3::new(0.5, 64.0, 0.5));
        e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, DVec3::new(2.5, 64.0, 0.5));
        e.spawn_cart(CartKind::Rideable, DVec3::new(-2.5, 64.0, 0.5));
        e.spawn(MobKind::Shulker, DVec3::new(0.5, 64.0, 3.5));
        e.spawn(MobKind::Cow, DVec3::new(0.5, 64.0, -3.5));
        e.spawn(MobKind::HappyGhast, DVec3::new(0.5, 66.0, 0.5));
        e.spawn(MobKind::Shulker, DVec3::new(100.5, 64.0, 0.5));
        let boxes = e.solid_boxes_for(&player);
        assert_eq!(boxes.len(), 2, "the boat and the near shulker: {boxes:?}");
        assert!(boxes.contains(&e.minecarts[0].aabb()));
        // From above, the ghast is solid.
        let mut above = Player::new(DVec3::new(0.5, 66.0 + 4.0 + 0.01, 0.5));
        above.pos.y = e.mobs[2].aabb().1.y;
        assert!(e.solid_boxes_for(&above).contains(&e.mobs[2].aabb()));
        // A rider's own boat is not.
        let mut rider = Player::new(DVec3::new(0.5, 64.0, 0.5));
        rider.vehicle = Some(e.minecarts[0].id);
        assert_eq!(e.solid_boxes_for(&rider).len(), 1);
    }

    /// Walks `m` toward +x for `ticks` 20 Hz steps on `world`.
    fn walk(m: &mut Mob, world: &Grid, ticks: usize) {
        for _ in 0..ticks {
            m.physics_step(0.05, world, Some(DVec3::X), 4.0);
        }
    }

    /// v1.1 Track 2 (MOB-02a): `Entity.collide` gives mobs the boxes of
    /// boats, living shulkers and still happy ghasts: a shulker's 1-block
    /// box stops a walker at its face (and isn't jumped onto), a boat's
    /// 0.5625 is stepped onto as a slab is (0.6 step), and without the boxes
    /// the walker goes through, as before.
    #[test]
    fn walking_mobs_stop_at_shulkers_and_step_onto_boats() {
        let world = Grid::flat(10);
        let mut e = Entities::new(1);
        e.spawn(MobKind::Shulker, DVec3::new(3.5, 10.0, 0.5));
        let solids = e.mob_solids();
        let mut cow = Mob::new(MobKind::Cow, DVec3::new(0.5, 10.0, 0.5), 0.0);
        fill_mob_solids(1, &mut cow, &solids);
        assert_eq!(cow.solid_entities, vec![e.mobs[0].aabb()]);
        walk(&mut cow, &world, 60);
        let face = e.mobs[0].aabb().0.x;
        let half = cow.shape().half_width;
        assert!((cow.pos.x + half - face).abs() < 1e-3, "flush with the shulker: {} vs {face}", cow.pos.x + half);
        assert!(cow.pos.y < 10.01, "not on top of it: {}", cow.pos.y);
        // Without the boxes it walks through, as mobs did before.
        let mut ghost = Mob::new(MobKind::Cow, DVec3::new(0.5, 10.0, 0.5), 0.0);
        walk(&mut ghost, &world, 60);
        assert!(ghost.pos.x > 4.5, "{}", ghost.pos.x);

        let mut e = Entities::new(1);
        e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, DVec3::new(3.5, 10.0, 0.5));
        let solids = e.mob_solids();
        let mut zombie = Mob::new(MobKind::Zombie, DVec3::new(0.5, 10.0, 0.5), 0.0);
        zombie.on_ground = true;
        fill_mob_solids(0, &mut zombie, &solids);
        for _ in 0..12 {
            zombie.physics_step(0.05, &world, Some(DVec3::X), 4.0);
            if zombie.pos.x > 2.9 {
                break;
            }
        }
        assert!((zombie.pos.y - (10.0 + super::super::minecart::boat::HEIGHT)).abs() < 1e-3, "{}", zombie.pos.y);
        // A mob aboard leaves its own boat out.
        let mut sailor = Mob::new(MobKind::Zombie, DVec3::new(3.5, 10.2, 0.5), 0.0);
        sailor.riding = Some(e.minecarts[0].id);
        fill_mob_solids(0, &mut sailor, &solids);
        assert!(sailor.solid_entities.is_empty());
    }

    /// The server's `canBeCollidedWith` for mobs: dead shulkers and moving
    /// or baby happy ghasts don't collide; a still adult ghast does, and one
    /// carrying a passenger does for another happy ghast only. A mob never
    /// collides with its own box.
    #[test]
    fn mobs_collide_with_still_ghasts_and_living_shulkers_only() {
        let mut e = Entities::new(1);
        e.spawn(MobKind::Shulker, DVec3::new(2.5, 10.0, 0.5));
        e.spawn(MobKind::HappyGhast, DVec3::new(-3.5, 10.0, 0.5));
        e.spawn(MobKind::Cow, DVec3::new(0.5, 10.0, 0.5));
        let near = |e: &Entities, i: usize| {
            let mut m = Mob::new(e.mobs[i].kind, e.mobs[i].pos, 0.0);
            fill_mob_solids(i, &mut m, &e.mob_solids());
            m.solid_entities
        };
        assert_eq!(near(&e, 2), vec![e.mobs[0].aabb()], "the shulker only: the ghast moves");
        assert!(near(&e, 0).is_empty(), "not its own box");
        e.mobs[1].happy_ghast.as_mut().unwrap().still_timeout = 10;
        assert_eq!(near(&e, 2).len(), 2, "a still ghast collides");
        e.mobs[0].dying = Some(0.0);
        e.mobs[0].health = 0.0;
        assert_eq!(near(&e, 2), vec![e.mobs[1].aabb()], "a dead shulker doesn't");
    }

    /// `LivingEntity.isPushable` is false on a ladder: a climbing mob isn't
    /// pushed (nor counted toward cramming), though it still pushes.
    #[test]
    fn a_climbing_mob_is_not_pushed() {
        let mut world = Grid::flat(10);
        world.set(glam::IVec3::new(0, 10, 0), crate::world::block::Block::LADDER);
        let mut e = Entities::new(1);
        e.spawn(MobKind::Zombie, DVec3::new(0.5, 10.0, 0.5));
        e.spawn(MobKind::Zombie, DVec3::new(1.05, 10.0, 0.5));
        for m in &mut e.mobs {
            m.climbing = m.on_climbable(&world);
        }
        assert!(e.mobs[0].climbing && !e.mobs[1].climbing);
        let mut sep = super::super::mob_index::Separation::default();
        sep.run(&mut e.mobs, 0.05);
        assert_eq!(e.mobs[0].vel, DVec3::ZERO, "the climber isn't pushed");
        assert!(e.mobs[1].vel.x > 0.0, "the other one is pushed away");
        assert_eq!(sep.crowd[1], 0, "and doesn't count the climber");
        assert!(!super::super::minecart::mob_pushable(&e.mobs[0]));
    }
}
