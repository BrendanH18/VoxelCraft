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
        let players = ctx.players.iter().filter(|t| t.alive && !t.spectator && !t.passenger);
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
