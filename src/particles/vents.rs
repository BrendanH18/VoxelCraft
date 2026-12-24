//! v1.14 Track 8: what potent sulfur gives off, as Java 26.4.1's
//! `NoxiousGasCloudParticle` and `GeyserEruptionParticle` do: particles
//! nobody sees that make others for a second. The block says once every
//! twenty ticks that it does ([`super::Event::GasCloud`],
//! [`super::Event::Geyser`]), and each client makes the rest.

use glam::DVec3;

use super::{Burst, Detail, Kind, Setting, System};
use crate::world::World;

/// The most vents giving off particles at once; further ones wait for
/// their next second.
pub(super) const VENTS: usize = 64;
/// `lifetime`: the tick after it is the last.
const LIFE: u8 = 20;
/// The deepest water a geyser's option counts. Potent sulfur works under
/// four blocks of it at most, `/particle` takes any number.
pub(super) const DEEPEST: u32 = 64;

#[derive(Clone, Copy, Debug)]
pub(super) struct Vent {
    pos: DVec3,
    /// The water over a geyser; `None` for a gas cloud.
    water: Option<u8>,
    age: u8,
}

impl System {
    /// A gas cloud, or a geyser through `water` blocks, starting at `pos`.
    pub(super) fn vent(&mut self, pos: DVec3, water: Option<u32>) {
        if self.vents.len() < VENTS {
            let water = water.map(|w| w.clamp(1, DEEPEST) as u8);
            self.vents.push_back(Vent { pos, water, age: 0 });
        }
    }

    pub(super) fn tick_vents(&mut self, world: &World, setting: Setting) {
        for _ in 0..self.vents.len() {
            let Some(mut vent) = self.vents.pop_front() else { return };
            vent.age += 1;
            match vent.water {
                Some(water) => self.erupt(vent, water, setting),
                None if vent.age.is_multiple_of(2) => self.gas(world, vent.pos, setting),
                None => {}
            }
            if vent.age <= LIFE {
                self.vents.push_back(vent);
            }
        }
    }

    /// `NoxiousGasCloudParticle.tick`: a puff somewhere within three blocks
    /// over the water, where the gas reaches.
    fn gas(&mut self, world: &World, pos: DVec3, setting: Setting) {
        let source = pos.floor().as_ivec3();
        let mut aside = || self.unit() - 0.5;
        let way = DVec3::new(aside(), 0.0, aside()).normalize_or_zero();
        let at = source.as_dvec3() + DVec3::new(0.5, 0.25, 0.5) + way * self.unit() * 3.0;
        if world.noxious_gas_reaches(source, at) {
            let mut puff = Burst::new(Kind::NoxiousGas, at, 1);
            puff.important = true;
            self.burst(puff, setting);
        }
    }

    /// `GeyserEruptionParticle.tick`: the column every tick, steam at its
    /// foot every other, and twice a second a ring of it.
    fn erupt(&mut self, vent: Vent, water: u8, setting: Setting) {
        let mut give = |kind, count, burst| {
            self.burst(Burst::new(kind, vent.pos, count).with(Detail::Geyser { water, burst }), setting);
        };
        if vent.age.is_multiple_of(2) {
            give(Kind::GeyserBase, 2, 1.5);
        }
        give(Kind::GeyserPlume, u16::from(water) + 2, 0.0);
        if vent.age.is_multiple_of(10) {
            give(Kind::GeyserBase, 20, 2.0);
        }
    }
}

/// How high a geyser through `water` blocks climbs, and what drives it
/// (`GeyserPlumeParticle`'s `plumeHeight` and `initialPropulsion`).
pub(super) fn plume(water: u8) -> (f64, f64) {
    let height = 5.0 * f64::from(water.max(1));
    (height, if water == 1 { 1.5 } else { 1.0 } * height * f64::from(1.45f32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::particles::{Event, Particle, Request};
    use crate::world::block::Block;
    use glam::IVec3;

    /// A pool with `depth` of water, open above.
    fn pool(depth: i32) -> World {
        let mut w =
            World::new_headless(std::sync::Arc::new(crate::world::terrain::Generator::new(1)), Default::default(), 2);
        for y in w.generator.dimension.chunk_rows() {
            let air = std::sync::Arc::new(crate::world::chunk::ChunkData::Uniform(Block::AIR));
            w.insert_chunk(IVec3::new(0, y, 0), air, true);
        }
        for x in 2..14 {
            for z in 2..14 {
                w.set_block(IVec3::new(x, 9, z), Block::STONE);
                for y in 0..depth {
                    w.set_block(IVec3::new(x, 10 + y, z), Block::WATER);
                }
            }
        }
        w
    }

    const SOURCE: IVec3 = IVec3::new(8, 11, 8);

    /// `NoxiousGasCloudParticle`: ten tries in its second, each within
    /// three blocks of the source and a quarter lower than its middle, over
    /// water it reaches.
    #[test]
    fn a_gas_cloud_puffs_for_a_second() {
        let w = pool(1);
        let mut system = System::new(5);
        for _ in 0..40 {
            system.request(Request::event(SOURCE, Event::GasCloud, 0), Setting::All, &w);
        }
        for tick in 1..=30 {
            system.tick(&w, Setting::All);
            let new: Vec<&Particle> = system.pool.iter().filter(|p| p.age == 0).collect();
            // One in some hundred is a hair out of the gas's reach.
            let some = tick % 2 == 0 && tick <= 20;
            assert!(if some { (36..=40).contains(&new.len()) } else { new.is_empty() }, "tick {tick}: {}", new.len());
            for p in new {
                assert_eq!(p.style, Kind::NoxiousGas);
                let off = p.origin - (SOURCE.as_dvec3() + DVec3::splat(0.5));
                assert_eq!(off.y, -0.25);
                assert!(off.x.hypot(off.z) < 3.0);
                // 6 / (0.5 to 1) × 3 ticks; three times a puff's size.
                assert!((18..=36).contains(&p.lifetime), "{}", p.lifetime);
                assert!((0.224..=0.451).contains(&p.size), "{}", p.size);
            }
        }
        // It doesn't get past a dam.
        let mut w = pool(1);
        for z in 2..14 {
            for y in [10, 11] {
                w.set_block(IVec3::new(9, y, z), Block::STONE);
            }
        }
        let mut system = System::new(5);
        for _ in 0..40 {
            system.request(Request::event(SOURCE, Event::GasCloud, 0), Setting::All, &w);
        }
        for _ in 0..20 {
            system.tick(&w, Setting::All);
        }
        assert!(system.pool.iter().count() > 100);
        assert!(system.pool.iter().all(|p| p.origin.x < 9.0));
    }

    /// `GeyserEruptionParticle`: `waterBlocks + 2` plumes on each of 21
    /// ticks, two puffs every other, twenty at 10 and at 20, whatever the
    /// particles setting.
    #[test]
    fn a_geyser_erupts_for_a_second() {
        let w = pool(1);
        for setting in [Setting::All, Setting::Minimal] {
            for water in [1, 4] {
                let mut system = System::new(5);
                let pos = SOURCE.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
                system.request(Request::Event { pos, event: Event::Geyser, data: water }, setting, &w);
                let (mut plumes, mut puffs) = (0, 0);
                for _ in 0..30 {
                    system.tick(&w, setting);
                    let new = |kind| system.pool.iter().filter(|p| p.age == 0 && p.style == kind).count();
                    (plumes, puffs) = (plumes + new(Kind::GeyserPlume), puffs + new(Kind::GeyserBase));
                }
                assert_eq!((plumes, puffs), (21 * (water as usize + 2), 10 * 2 + 2 * 20), "{water}");
            }
        }
    }

    /// `GeyserPlumeParticle`: up to five blocks a block of water, never
    /// past it, spreading and swelling as it climbs, then gone within five
    /// ticks; a ceiling cuts it short.
    #[test]
    fn a_plume_climbs_as_high_as_its_water_drives_it() {
        let climb = |w: &World, water: u8| {
            let mut system = System::new(9);
            let from = SOURCE.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
            let plume = Burst::new(Kind::GeyserPlume, from, 50).with(Detail::Geyser { water, burst: 0.0 });
            system.burst(plume, Setting::All);
            let start = system.pool.iter().map(|p| p.size).fold(0.0, f32::max);
            let (mut top, mut size, mut ticks) = (0.0f64, 0.0f32, 0);
            while system.pool.iter().next().is_some() {
                system.tick(w, Setting::All);
                for p in system.pool.iter() {
                    top = top.max(p.pos.y - p.origin.y);
                    size = size.max(p.size);
                }
                ticks += 1;
                assert!(ticks < 200);
            }
            assert!(size > start);
            (top, ticks)
        };
        let w = pool(1);
        for water in [1u8, 2, 4] {
            let (top, ticks) = climb(&w, water);
            let height = 5.0 * f64::from(water);
            // A tick's climb past `maxY` at most.
            assert!(top > height - 1.5 && top < height + 1.5, "{water}: {top}");
            assert!(ticks < i32::from(water) * 25, "{water}: {ticks}");
        }
        let mut w = pool(1);
        for x in 7..10 {
            for z in 7..10 {
                w.set_block(IVec3::new(x, 14, z), Block::STONE);
            }
        }
        let (top, ticks) = climb(&w, 4);
        assert!(top < 3.0 && ticks < 30, "{top} {ticks}");
    }

    /// `SulfurBubbleParticle`: up through three blocks of water or as far
    /// as the water goes, swelling on the way.
    #[test]
    fn a_sulfur_bubble_swells_to_the_surface() {
        for depth in [2, 5] {
            let w = pool(depth);
            let mut system = System::new(2);
            system.burst(Burst::new(Kind::SulfurBubble, DVec3::new(8.5, 10.5, 8.5), 20), Setting::All);
            let start = system.pool.iter().map(|p| p.size).fold(0.0, f32::max);
            assert!((0.02..=0.04).contains(&start));
            let (mut top, mut size) = (0.0f64, 0.0f32);
            for _ in 0..600 {
                system.tick(&w, Setting::All);
                for p in system.pool.iter() {
                    top = top.max(p.pos.y);
                    size = size.max(p.size);
                }
            }
            assert_eq!(system.pool.iter().count(), 0, "gone at the top");
            let end = if depth == 2 { 12.0 } else { 13.5 };
            assert!(top <= end && top > end - 0.05, "{depth}: {top}");
            assert!(size > start && size <= 0.15);
        }
        // Out of the water there is none.
        let mut system = System::new(2);
        system.burst(Burst::new(Kind::SulfurBubble, DVec3::new(8.5, 20.5, 8.5), 20), Setting::All);
        system.tick(&pool(1), Setting::All);
        assert_eq!(system.pool.iter().count(), 0);
    }
}
