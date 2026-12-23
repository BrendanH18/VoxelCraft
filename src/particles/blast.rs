//! v1.14 Track 8: what an explosion throws out besides the explosion itself
//! (`ClientExplosionTracker` in 26.4.1): a puff or a wisp of smoke for each
//! cell it reached, flying out from the middle.

use glam::DVec3;

use super::types::random_vec;
use super::{Burst, Event, Kind, Request, Setting, System};
use crate::world::World;
use crate::world::block::Block;

/// `ClientExplosionTracker.MAX_PARTICLES_PER_TICK`, for all of a tick's
/// blasts together.
const LIMIT: u32 = 512;
/// The most blasts that wait for their tick.
const WAITING: usize = 256;

/// A blast since the last tick.
#[derive(Clone, Copy)]
pub(super) struct Blast {
    centre: DVec3,
    radius: f64,
    cells: u32,
}

/// The explosion particle of a blast at `pos` (`ClientboundExplodePacket`):
/// the emitter if it is `large`, else one particle, half as big as others of
/// its type for the 1 the packet gives as its motion.
pub fn explosion(pos: DVec3, large: bool) -> Request {
    if large {
        return Request::Explosion { pos, large };
    }
    let mut b = Burst::one(Kind::Explosion, pos, DVec3::X);
    b.forced = true;
    Request::Burst(b)
}

/// What a blast `radius` wide that reached `cells` cells, air among them,
/// throws out.
pub fn blast(centre: DVec3, radius: f32, cells: usize) -> Request {
    let radius = (radius * 64.0).clamp(0.0, 65535.0) as u32;
    Request::Event { pos: centre, event: Event::Blast, data: radius << 16 | cells.min(0xffff) as u32 }
}

impl System {
    /// Keeps the blast [`blast`] packed for the next tick.
    pub(super) fn track_blast(&mut self, centre: DVec3, data: u32) {
        let (radius, cells) = (f64::from(data >> 16) / 64.0, data & 0xffff);
        if self.blasts.len() < WAITING && radius > 0.0 && cells > 0 {
            self.blasts.push(Blast { centre, radius, cells });
        }
    }

    /// `ClientExplosionTracker.tick`: only where every particle is shown.
    pub(super) fn tick_blasts(&mut self, world: &World, setting: Setting) {
        if setting != Setting::All {
            self.blasts.clear();
        }
        let total: u32 = self.blasts.iter().map(|b| b.cells).sum();
        for _ in 0..total.min(LIMIT) {
            // One of them, by its cells.
            let mut pick = self.rng.next_int(total);
            let chosen = self.blasts.iter().find(|b| {
                let here = pick < b.cells;
                pick = pick.saturating_sub(b.cells);
                here
            });
            let Some(&Blast { centre, radius, .. }) = chosen else { break };
            let way = (random_vec(&mut self.rng) * 2.0 - DVec3::ONE).normalize_or_zero();
            let share = self.unit().cbrt();
            let out = way * share * radius;
            if world.get_block((centre + out).floor().as_ivec3()) != Some(Block::AIR) {
                continue;
            }
            let speed = 0.5 / (share + 0.1) * self.unit() * self.unit() + 0.3;
            // `Level.DEFAULT_EXPLOSION_BLOCK_PARTICLES`, alike in weight.
            let (kind, scaling) = if self.rng.chance(0.5) { (Kind::Poof, 0.5) } else { (Kind::Smoke, 1.0) };
            self.add(kind, centre + out * scaling, way * speed, setting);
        }
        self.blasts.clear();
    }
}
