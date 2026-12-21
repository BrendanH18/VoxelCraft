//! SnifferEggBlock: three saved hatch levels and persisted scheduled ticks.
use super::{
    World,
    block::{Block, RenderKind},
    shape::{Box16, Boxes},
};
use glam::IVec3;
pub const EGG: Block = Block(15120);
pub const LAST: u16 = 15122;
pub const TEX: u16 = super::sniffer_plants::t::BASE + 16;
pub const TEXTURE_END: u16 = TEX + 3;
pub const fn owns(id: u16) -> bool {
    id >= EGG.0 && id <= LAST
}
pub const fn registry(id: u16) -> (&'static str, RenderKind, [u16; 6]) {
    ("sniffer egg", RenderKind::Shaped, [TEX + id - EGG.0; 6])
}
pub fn boxes() -> Boxes {
    Boxes::from_box(Box16 { min: [1, 0, 2], max: [15, 16, 14] })
}
pub fn pixel(layer: u16, x: usize, y: usize) -> [u8; 4] {
    let crack = layer - TEX;
    let c = if (crack >= 1 && x == 5 + y % 3) || (crack >= 2 && y == 6 + x % 5) {
        [48, 37, 31]
    } else if (x * 3 + y * 5) % 17 < 5 {
        [67, 111, 59]
    } else {
        [166, 126, 84]
    };
    [c[0], c[1], c[2], 255]
}
/// Java level event 3009 (`ParticleUtils.spawnParticlesOnBlockFaces` with
/// `UniformInt.of(3, 6)`): shell specks on every face of a boosted egg.
const FACES: [IVec3; 6] = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];

/// v1.1 Track 4 (MOB-03e): level event 3009's `egg_crack` particles
/// (`SuspendedTownParticle.EggCrackProvider`, Java's `glint` sprite), in
/// `Direction` order: per face 3 to 6 (`UniformInt.of(3, 6)`), each 0.55
/// out from the centre on the face's axis and anywhere within half a block
/// on the others (`spawnParticleOnFace`), its speed a roll in -0.5..0.5 on
/// those axes (`getRandomSpeedRanges`) and none along the face's. The
/// client's random is a local one seeded by the cell, off the world's
/// stream.
pub(super) fn egg_crack_specks(p: IVec3, block: Block) -> Vec<crate::particles::Request> {
    let mut r = crate::entity::Rng::new(
        (p.x as u64).wrapping_mul(0x9E37_79B9)
            ^ (p.y as u64).rotate_left(21)
            ^ (p.z as u64).rotate_left(42)
            ^ u64::from(block.0),
    );
    let mut out = Vec::new();
    let centre = p.as_dvec3() + glam::DVec3::splat(0.5);
    for face in FACES {
        let n = 3 + r.next_int(4);
        for _ in 0..n {
            let speed = glam::DVec3::new(r.next_f64() - 0.5, r.next_f64() - 0.5, r.next_f64() - 0.5);
            let f = face.as_dvec3();
            let mut at = centre;
            let mut vel = glam::DVec3::ZERO;
            for axis in 0..3 {
                if f[axis] == 0.0 {
                    at[axis] += r.next_f64() - 0.5;
                    vel[axis] = speed[axis];
                } else {
                    at[axis] += f[axis] * 0.55;
                }
            }
            let mut b = crate::particles::Burst::new(crate::particles::Kind::EggCrack, at, 1);
            b.velocity = vel;
            b.spread = glam::DVec3::ZERO;
            b.velocity_spread = glam::DVec3::ZERO;
            out.push(crate::particles::Request::Burst(b));
        }
    }
    out
}
impl World {
    pub(super) fn track_sniffer_egg(&mut self, p: IVec3, old: Block, new: Block) {
        if old != new && owns(new.0) {
            // `SnifferEggBlock.onPlace` runs for every hatch-level change,
            // posting `block_place` (v1.0 Track 9).
            self.emit_block_event(
                p,
                crate::world::vibration::GameEvent::BlockPlace,
                crate::world::vibration::EventSource::NONE,
                Some(new),
            );
            if self.schedule_sniffer_egg(p) {
                for speck in egg_crack_specks(p, new) {
                    self.particles.push(speck);
                }
            }
        }
    }
    /// Schedules the next hatch tick and returns whether the surface boosts it.
    pub(super) fn schedule_sniffer_egg(&mut self, p: IVec3) -> bool {
        use crate::datapack::game_tags::{BlockTag, block_or};
        let boost = self
            .get_block(p - IVec3::Y)
            .is_some_and(|b| block_or(BlockTag::SnifferEggHatchBoost, b, || b == super::overworld_blocks::MOSS_BLOCK));
        let delay = if boost { 4000 } else { 8000 } + self.roll() % 300;
        self.schedule_redstone(p, delay, 0);
        boost
    }
    pub(super) fn hatch_sniffer_egg(&mut self, p: IVec3) {
        let Some(b) = self.get_block(p).filter(|b| owns(b.0)) else {
            return;
        };
        if b.0 < LAST {
            self.edit(p, Block(b.0 + 1), false);
            self.sniffer_egg_events.push((p, false));
        } else {
            // `destroyBlock(pos, false)`: break effects without drops.
            self.edit(p, Block::AIR, false);
            self.particles.push(crate::particles::Request::Break { cell: p, block: b });
            // v1.0 R15b (AUT-01b): and its `block_destroy`.
            self.post_destroyed(p, b);
            self.sniffer_egg_events.push((p, true));
        }
    }
}
