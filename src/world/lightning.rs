//! Lightning rod attraction, pulses and copper cleaning (Java 26.3).
use super::{
    World,
    block::Block,
    copper::{self, Copper, Family, Stage},
};
use crate::particles::{Event, Request};
use glam::{IVec2, IVec3};
use rustc_hash::{FxHashMap, FxHashSet};
#[derive(Default)]
pub(super) struct State {
    rods: FxHashMap<IVec2, FxHashSet<IVec3>>,
}
pub fn rod(b: Block) -> Option<Copper> {
    copper::state(b).filter(|c| c.family == Family::Rod)
}
pub fn rod_signal(b: Block, direction: IVec3, strong: bool) -> Option<u8> {
    rod(b).map(|c| if c.local >= 12 && (!strong || direction == -copper::rod_direction(c.local)) { 15 } else { 0 })
}
impl World {
    pub(super) fn track_lightning_rod(&mut self, p: IVec3, old: Block, new: Block, on_place: bool) {
        let key = IVec2::new(p.x >> 5, p.z >> 5);
        if rod(new).is_some() {
            self.lightning.rods.entry(key).or_default().insert(p);
            // `LightningRodBlock.onPlace`: a powered rod placed where another
            // block was (not the same rod changing state) ticks in 8.
            let same = |c: Copper| rod(old).is_some_and(|o| o.stage == c.stage && o.waxed == c.waxed);
            if on_place && rod(new).is_some_and(|c| c.local >= 12 && !same(c)) {
                self.schedule_redstone(p, 8, 0);
            }
        } else if rod(old).is_some()
            && let Some(rods) = self.lightning.rods.get_mut(&key)
        {
            rods.remove(&p);
        }
    }
    pub(super) fn unload_lightning_chunk(&mut self, c: IVec3) {
        let key = IVec2::new(c.x, c.z);
        if let Some(rods) = self.lightning.rods.get_mut(&key) {
            rods.retain(|p| p.y >> 5 != c.y);
            if rods.is_empty() {
                self.lightning.rods.remove(&key);
            }
        }
    }
    /// Closest sky-visible rod in a 128 block sphere, using WORLD_SURFACE.
    pub fn lightning_rod_target(&self, center: IVec3) -> Option<IVec3> {
        let key = IVec2::new(center.x >> 5, center.z >> 5);
        let mut closest = None;
        for x in -4..=4 {
            for z in -4..=4 {
                let Some(rods) = self.lightning.rods.get(&(key + IVec2::new(x, z))) else { continue };
                for &p in rods {
                    let d = (p.as_dvec3() - center.as_dvec3()).length_squared();
                    if d <= 128. * 128.
                        && rod(self.get_block(p).unwrap_or(Block::AIR)).is_some()
                        && self.world_surface_height(p.x, p.z) == Some(p.y)
                        && closest.is_none_or(|(best, _)| d < best)
                    {
                        closest = Some((d, p));
                    }
                }
            }
        }
        closest.map(|(_, p)| p + IVec3::Y)
    }
    /// Initial flash only: power the struck rod and clean its copper. Fire
    /// is suppressed for visual-only trap bolts, but rods/cleaning are not.
    pub fn lightning_strike_blocks(&mut self, pos: glam::DVec3) {
        let p = (pos - glam::DVec3::Y * 1e-6).floor().as_ivec3();
        if let Some(c) = self.get_block(p).and_then(rod) {
            // Waxed rods power too and stay waxed. `onLightningStrike`:
            // `setBlockAndUpdate`, then the block it points into.
            self.set_block_flags(
                p,
                copper::encode(Copper { local: c.local % 12 + 12, ..c }),
                super::redstone_order::flags::UPDATE_ALL,
            );
            self.update_neighbors_at(p - copper::rod_direction(c.local));
            self.schedule_redstone(p, 8, 0);
            // v1.14 Track 8: level event 3002 along the rod's axis.
            let axis = [IVec3::X, IVec3::Y, IVec3::Z].iter().position(|&a| a == copper::rod_direction(c.local).abs());
            self.particles.push(Request::event(p, Event::SparksAlong, axis.unwrap_or(1) as u32));
        }
        self.clean_lightning_copper(p);
    }
    pub(super) fn reset_lightning_rod(&mut self, p: IVec3, b: Block) {
        // `LightningRodBlock.tick`: unpowered, then `updateNeighbours`.
        if let Some(c) = rod(b).filter(|c| c.local >= 12) {
            let unpowered = copper::encode(Copper { local: c.local % 12, ..c });
            self.set_block_flags(p, unpowered, super::redstone_order::flags::UPDATE_ALL);
            self.update_neighbors_at(p - copper::rod_direction(c.local));
        }
    }
    /// `LightningBolt.clearCopperOnLightningStrike`: struck waxed copper keeps
    /// its stage but still starts the walks; the walks skip waxed blocks,
    /// which aren't `WeatheringCopper`.
    pub fn clean_lightning_copper(&mut self, p: IVec3) {
        let Some(b) = self.get_block(p) else { return };
        if let Some(s) = super::copper_golem_statue::decode(b) {
            if !s.waxed {
                self.set_block(
                    p,
                    super::copper_golem_statue::block(super::copper_golem_statue::Statue {
                        stage: Stage::Unaffected,
                        ..s
                    }),
                );
            }
        } else if let Some(c) = copper::state(b).filter(|c| c.family.weathers()) {
            if !c.waxed {
                self.restage_copper(p, c, Stage::Unaffected, true);
            }
        } else {
            return;
        }
        let walks = 3 + self.roll() % 3;
        for _ in 0..walks {
            let mut at = p;
            let steps = 1 + self.roll() % 8;
            for _ in 0..steps {
                let mut next = None;
                for _ in 0..10 {
                    let q = at
                        + IVec3::new(
                            (self.roll() % 3) as i32 - 1,
                            (self.roll() % 3) as i32 - 1,
                            (self.roll() % 3) as i32 - 1,
                        );
                    if let Some(b) = self.get_block(q).filter(|&b| copper::weathering_stage(b).is_some()) {
                        // v1.1 Track 5: `levelEvent(3002, candidate, -1)`.
                        self.particles.push(Request::event(q, Event::Sparks, 0));
                        if let Some(stage) = copper::weathering_stage(b).and_then(Stage::previous) {
                            if let Some(s) = super::copper_golem_statue::decode(b) {
                                self.set_block(
                                    q,
                                    super::copper_golem_statue::block(super::copper_golem_statue::Statue {
                                        stage,
                                        ..s
                                    }),
                                );
                            } else if let Some(c) = copper::state(b) {
                                self.restage_copper(q, c, stage, true);
                            }
                        }
                        next = Some(q);
                        break;
                    }
                }
                let Some(q) = next else { break };
                at = q;
            }
        }
    }
}

/// v1.0 Track 3: entry counts for the long-session soak (`crate::soak`).
impl State {
    pub(super) fn soak_counts(&self, out: &mut super::diagnostics::Counts) {
        out.push(("lightning.rods", self.rods.values().map(|s| s.len()).sum()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{chunk::ChunkData, terrain::Generator};
    use std::sync::Arc;
    fn world() -> World {
        // Each rod state needs fresh ticks and blocks in the same seeded column.
        static GENERATOR: std::sync::LazyLock<Arc<Generator>> =
            std::sync::LazyLock::new(|| Arc::new(Generator::new(263)));
        let mut w = World::new_headless(GENERATOR.clone(), Default::default(), 2);
        for y in w.generator.dimension.chunk_rows() {
            w.insert_chunk(IVec3::new(0, y, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        }
        w
    }
    #[test]
    fn rods_attract_only_when_exposed_and_nearest_within_128() {
        let mut w = world();
        let p = IVec3::new(8, 140, 8);
        let b = copper::block(Family::Rod, Stage::Oxidized, 0);
        w.set_block(p, b);
        assert_eq!(w.lightning_rod_target(p + IVec3::X * 50), Some(p + IVec3::Y));
        assert_eq!(w.lightning_rod_target(p + IVec3::X * 129), None);
        w.set_block(p + IVec3::Y * 10, Block::GLASS);
        assert_eq!(w.lightning_rod_target(p), None);
        w.set_block(p + IVec3::Y * 10, Block::AIR);
        w.set_block(p + IVec3::X * 3, b);
        assert_eq!(w.lightning_rod_target(p + IVec3::X * 4), Some(p + IVec3::X * 3 + IVec3::Y));
    }
    #[test]
    fn all_rod_directions_water_and_oxidation_keep_properties_through_eight_tick_pulse() {
        for stage in Stage::ALL {
            for direction in 0..6 {
                for wet in [0, 6] {
                    let mut w = world();
                    let p = IVec3::new(8, 140, 8);
                    let local = direction + wet;
                    w.set_block(p, copper::block(Family::Rod, stage, local));
                    w.lightning_strike_blocks(p.as_dvec3() + glam::DVec3::new(0.5, 1., 0.5));
                    let b = w.get_block(p).unwrap();
                    assert_eq!(
                        rod(b),
                        Some(Copper { family: Family::Rod, stage: Stage::Unaffected, local: local + 12, waxed: false })
                    );
                    assert_eq!(rod_signal(b, IVec3::X, false), Some(15));
                    let back = -copper::rod_direction(local);
                    assert_eq!(rod_signal(b, back, true), Some(15));
                    assert_eq!(rod_signal(b, -back, true), Some(0));
                    let scheduled = w.redstone_to_string();
                    w.load_redstone(&scheduled);
                    for tick in 1..=7 {
                        w.tick_redstone();
                        assert_eq!(w.get_block(p), Some(b), "tick {tick}, {stage:?}, local {local}");
                    }
                    w.tick_redstone();
                    assert_eq!(w.get_block(p), Some(copper::block(Family::Rod, Stage::Unaffected, local)));
                }
            }
        }
    }
    #[test]
    fn restarting_mid_pulse_keeps_each_rods_remaining_ticks() {
        let mut w = world();
        let first = IVec3::new(8, 140, 8);
        let second = first + IVec3::X * 5;
        let dry = copper::block(Family::Rod, Stage::Unaffected, 0);
        let wet = copper::encode(Copper { family: Family::Rod, stage: Stage::Oxidized, local: 7, waxed: true });
        w.set_block(first, dry);
        w.set_block(second, wet);
        w.lightning_strike_blocks(first.as_dvec3() + glam::DVec3::new(0.5, 1., 0.5));
        for _ in 0..3 {
            w.tick_redstone();
        }
        w.lightning_strike_blocks(second.as_dvec3() + glam::DVec3::new(0.5, 1., 0.5));
        for _ in 0..4 {
            w.tick_redstone();
        }

        // Placing a powered rod schedules a new eight-tick pulse. Loading
        // the saved ticks must replace those deadlines with one and four.
        let mut restored = world();
        for p in [first, second] {
            let powered = w.get_block(p).unwrap();
            assert_eq!(rod_signal(powered, IVec3::X, false), Some(15));
            restored.set_block(p, powered);
        }
        restored.load_redstone(&w.redstone_to_string());
        for tick in 1..=4 {
            restored.tick_redstone();
            assert_eq!(restored.get_block(first), Some(dry));
            let expected = if tick < 4 { w.get_block(second) } else { Some(wet) };
            assert_eq!(restored.get_block(second), expected, "tick {tick}");
        }
    }
    #[test]
    fn waxed_copper_stays_waxed_and_unoxidised_neighbours_still_clean() {
        let mut w = world();
        let p = IVec3::new(8, 140, 8);
        let waxed_rod = copper::encode(Copper { family: Family::Rod, stage: Stage::Oxidized, local: 0, waxed: true });
        w.set_block(p, waxed_rod);
        w.lightning_strike_blocks(p.as_dvec3() + glam::DVec3::new(0.5, 1., 0.5));
        let struck = rod(w.get_block(p).unwrap()).unwrap();
        assert!(struck.waxed && struck.local >= 12 && struck.stage == Stage::Oxidized, "{struck:?}");
        w.reset_lightning_rod(p, w.get_block(p).unwrap());
        assert_eq!(w.get_block(p), Some(waxed_rod));
        // A struck waxed block walks to unwaxed neighbours but never rolls back waxed ones.
        let waxed = copper::encode(Copper { family: Family::Block, stage: Stage::Oxidized, local: 0, waxed: true });
        let plain = copper::block(Family::Block, Stage::Oxidized, 0);
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    w.set_block(p + IVec3::new(x, y, z), if (x, y, z) == (0, 0, 0) { waxed } else { plain });
                }
            }
        }
        w.clean_lightning_copper(p);
        assert_eq!(w.get_block(p), Some(waxed));
        let cleaned = (0..27)
            .map(|i| p + IVec3::new(i % 3 - 1, i / 3 % 3 - 1, i / 9 - 1))
            .filter(|&q| copper::state(w.get_block(q).unwrap()).is_some_and(|c| c.stage < Stage::Oxidized))
            .count();
        assert!(cleaned > 0, "walks from waxed copper still clean unwaxed neighbours");
        for x in [-2, 2] {
            w.set_block(p + IVec3::new(x, 0, 0), waxed);
        }
        w.set_block(p, plain);
        for _ in 0..20 {
            w.clean_lightning_copper(p);
        }
        for x in [-2, 2] {
            assert_eq!(w.get_block(p + IVec3::new(x, 0, 0)), Some(waxed));
        }
    }
    /// v1.1 Track 5 (BLD-01c): each copper block a cleaning walk steps
    /// onto gets level event 3002's sparks on its six faces; the struck
    /// block gets none (`randomStepCleaningCopper`).
    #[test]
    fn cleaning_walks_spark_on_each_stepped_block() {
        let mut w = world();
        let p = IVec3::new(8, 140, 8);
        let plain = copper::block(Family::Block, Stage::Oxidized, 0);
        w.set_block(p, plain);
        w.set_block(p + IVec3::X, plain);
        w.particles.drain().for_each(drop);
        w.clean_lightning_copper(p);
        use crate::particles::{Event, Kind, Request, Setting, System};
        let requests: Vec<Request> =
            w.particles.drain().filter(|r| matches!(r, Request::Event { event: Event::Sparks, .. })).collect();
        // Three to five walks, whose steps find the one neighbour (or the
        // struck block again) more often than not.
        assert!(!requests.is_empty());
        let mut system = System::new(7);
        for r in &requests {
            system.request(*r, Setting::All, &w);
        }
        // `UniformInt.of(3, 5)` on each of six faces.
        let sparks: Vec<_> = system.pool.iter().filter(|s| s.style == Kind::ElectricSpark).collect();
        assert!((18 * requests.len()..=30 * requests.len()).contains(&sparks.len()), "{}", sparks.len());
        for s in &sparks {
            assert!((2..=3).contains(&s.lifetime) && !s.physics);
            let on_face = [p, p + IVec3::X].iter().any(|c| {
                let off = (s.pos - (c.as_dvec3() + glam::DVec3::splat(0.5))).abs();
                (off.max_element() - 0.55).abs() < 1e-6 && off.min_element() <= 0.5
            });
            assert!(on_face, "{:?}", s.pos);
            assert!(s.velocity.abs().max_element() <= 0.125);
        }
    }

    #[test]
    fn copper_walk_is_local_and_keeps_state_and_fire_obeys_player_radius() {
        let mut w = world();
        let p = IVec3::new(8, 140, 8);
        let b = copper::block(Family::Slab, Stage::Oxidized, 3);
        w.set_block(p, b);
        w.set_block(p + IVec3::X * 12, b);
        w.clean_lightning_copper(p);
        assert_eq!(w.get_block(p), Some(copper::block(Family::Slab, Stage::Unaffected, 3)));
        assert_eq!(w.get_block(p + IVec3::X * 12), Some(b));
        w.rules.fire_spread_radius = 0;
        w.set_block(p, Block::STONE);
        assert_eq!(w.lightning_fire(p + IVec3::Y, 4), 0);
        w.rules.fire_spread_radius = 128;
        w.rules.difficulty = 1;
        assert_eq!(w.lightning_fire(p + IVec3::Y, 4), 0);
        assert_eq!(w.lightning_flash_fire(p + IVec3::Y, 0), 1);
    }
}
