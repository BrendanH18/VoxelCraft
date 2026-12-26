//! v1.0 R15b (ENV-01a): `Entity.sendBubbleColumnParticles`. Every entity
//! whose box meets the top cell of a bubble column (`BubbleColumnBlock
//! .entityInside` with nothing above, `onAboveBubbleColumn`) sends two
//! `SPLASH` and two `BUBBLE` particles from random points one block up in
//! that cell each tick: the splash at speed 1, the bubble at 0.2 (Java's
//! `sendParticles` Gaussian speeds). Boats send their own
//! (`AbstractBoat.onAboveBubbleColumn`), arrows in the ground and flying
//! players none.

use glam::{DVec3, IVec3};

use super::{Ctx, Entities, MobWorld};
use crate::particles::{Burst, Kind, Request};
use crate::world::{block::Block, bubble};

impl Entities {
    pub(super) fn bubble_column_splashes<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx) {
        let mut boxes: Vec<(DVec3, DVec3)> = Vec::new();
        let small = |pos: DVec3, size: f64| {
            (pos - DVec3::new(size / 2.0, 0.0, size / 2.0), pos + DVec3::new(size / 2.0, size, size / 2.0))
        };
        boxes.extend(self.mobs.iter().filter(|m| m.alive() && m.riding.is_none()).map(|m| m.aabb()));
        boxes.extend(self.items.iter().map(|i| i.aabb()));
        boxes.extend(self.orbs.iter().map(|o| o.aabb()));
        boxes.extend(self.minecarts.iter().filter(|c| c.kind.boat().is_none()).map(|c| c.aabb()));
        boxes.extend(self.tnt.iter().map(|t| super::tnt::SHAPE.aabb(t.pos)));
        boxes.extend(self.arrows.iter().filter(|a| !a.is_stuck()).map(|a| small(a.pos, 0.5)));
        boxes.extend(self.tridents.iter().filter(|t| !t.in_ground).map(|t| small(t.pos, 0.5)));
        boxes.extend(self.thrown.iter().map(|t| small(t.pos, t.kind.size())));
        boxes.extend(self.potions.iter().map(|p| small(p.pos, 0.25)));
        boxes.extend(self.pearls.iter().map(|p| small(p.pos, 0.25)));
        boxes.extend(self.bobbers.iter().map(|b| small(b.pos, 0.25)));
        boxes.extend(self.fireballs.iter().map(|f| small(f.pos, f.size())));
        // R15c: `Player.onAboveBubbleColumn` skips a flying player.
        let players = ctx.players.iter().filter(|t| t.alive && !t.spectator && !t.passenger && !t.flying);
        boxes.extend(players.map(|t| t.shape.aabb(t.pos)));
        let mut cells: Vec<IVec3> = Vec::new();
        for (min, max) in boxes {
            let (lo, hi) = (min.floor().as_ivec3(), (max - DVec3::splat(1e-7)).floor().as_ivec3());
            for y in lo.y..=hi.y {
                for z in lo.z..=hi.z {
                    for x in lo.x..=hi.x {
                        let p = IVec3::new(x, y, z);
                        if world.block(p).is_some_and(bubble::is_column)
                            && world.block(p + IVec3::Y) == Some(Block::AIR)
                        {
                            cells.push(p);
                        }
                    }
                }
            }
        }
        for p in cells {
            for _ in 0..2 {
                let at = |rng: &mut super::Rng| {
                    p.as_dvec3() + DVec3::new(f64::from(rng.next_f32()), 1.0, f64::from(rng.next_f32()))
                };
                let mut splash = Burst::new(Kind::Splash, at(&mut self.rng), 1);
                splash.velocity_spread = DVec3::ONE;
                self.particles.push(Request::Burst(splash));
                let mut bubble = Burst::new(Kind::Bubble, at(&mut self.rng), 1);
                bubble.velocity_spread = DVec3::splat(0.2);
                self.particles.push(Request::Burst(bubble));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::entity::{Ctx, PlayerId, Target};
    use crate::world::World;
    use crate::world::chunk::ChunkData;
    use crate::world::terrain::{Dimension, Generator};

    /// R15c (ENV-01a): `Player.onAboveBubbleColumn` sends a column's
    /// splashes for a player swimming or standing in its top cell, and none
    /// for one flying in creative.
    #[test]
    fn flying_players_send_no_column_splashes() {
        let at = IVec3::new(4, 145, 8);
        let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        w.edit(at - IVec3::Y, Block::STONE, false);
        w.edit(at, Block::SOUL_SAND, false);
        w.edit(at + IVec3::Y, Block::WATER, false);
        for _ in 0..20 {
            w.tick_block_ticks();
            w.tick_fluids(0.05);
        }
        assert!(w.get_block(at + IVec3::Y).is_some_and(bubble::is_column));
        let player = Target::new(PlayerId::HOST, at.as_dvec3() + DVec3::new(0.5, 1.2, 0.5), false);
        let splashes = |flying: bool| {
            let mut e = Entities::new(1);
            let ctx = Ctx {
                spawn_light: crate::simulation::lighting::SpawnLight::DAY,
                players: vec![Target { flying, ..player }],
                daylight: 1.0,
                spawning: false,
                raining: false,
                dimension: Dimension::Overworld,
            };
            e.bubble_column_splashes(&w, &ctx);
            e.particles.len()
        };
        assert_eq!(splashes(false), 4, "two splashes and two bubbles");
        assert_eq!(splashes(true), 0);
    }
}

#[cfg(test)]
mod rider_pick_tests {
    use super::*;
    use crate::entity::MobKind;

    /// R15c (ENV-01b): `ProjectileUtil.getEntityHitResult` skips the rider's
    /// own root vehicle: with [`Entities::rider_pick`] set, the crosshair
    /// picks past the ridden mob, and past a mob riding with it, to the
    /// mob behind; a minecart ridden is skipped the same way.
    #[test]
    fn a_riders_pick_skips_its_own_vehicle() {
        let mut e = Entities::new(1);
        e.spawn(MobKind::Pig, DVec3::new(0.0, 0.0, 2.0));
        e.spawn(MobKind::Sheep, DVec3::new(0.0, 0.0, 5.0));
        e.ensure_mob_ids();
        let (eye, dir) = (DVec3::new(0.0, 0.5, 0.0), DVec3::Z);
        assert_eq!(e.raycast(eye, dir, 10.0).map(|(i, _)| i), Some(0));
        e.rider_pick = Some(super::super::mounts::MOB_VEHICLE | e.mobs[0].uid);
        assert_eq!(e.raycast(eye, dir, 10.0).map(|(i, _)| i), Some(1), "past the ridden pig");
        e.rider_pick = None;
        let cart = e.spawn_cart(super::super::minecart::CartKind::Rideable, DVec3::new(0.0, 0.0, 1.0));
        assert!(e.cart_ray(eye, dir, 10.0).is_some());
        e.rider_pick = Some(cart);
        assert!(e.cart_ray(eye, dir, 10.0).is_none(), "past the ridden cart");
    }
}
