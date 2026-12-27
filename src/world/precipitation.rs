//! Weather heights and Java's `ServerLevel.tickChunk/tickPrecipitation` snow accumulation.
use super::{
    World,
    block::Block,
    chunk::{CHUNK_SIZE, chunk_of, local_of},
    column_of,
    heightmap::Heightmap,
    overworld_blocks as snow,
};
use crate::mesh::NO_HEIGHT;
use glam::{IVec2, IVec3};
use std::sync::Mutex;

/// The most collision slices queued between two [`World::take_block_pushes`].
pub const MAX_BLOCK_PUSHES: usize = 4096;

/// Sheets and splashes sample the same columns every frame. Allocate the
/// 2 KiB table on first use and scan only the requested (x, z) on a miss.
/// Both sentinels are outside the build limits, even in custom dimensions.
#[derive(Default)]
pub(super) struct WeatherHeights(Mutex<Option<Box<CachedHeights>>>);

struct CachedHeights {
    tags: u64,
    heights: [i16; CHUNK_SIZE * CHUNK_SIZE],
}

const UNKNOWN: i16 = i16::MAX;

impl WeatherHeights {
    fn get(&self, i: usize, scan: impl FnOnce() -> Option<i32>) -> Option<i32> {
        let mut cache = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let tags = crate::datapack::generation();
        let table =
            cache.get_or_insert_with(|| Box::new(CachedHeights { tags, heights: [UNKNOWN; CHUNK_SIZE * CHUNK_SIZE] }));
        if table.tags != tags {
            table.heights.fill(UNKNOWN);
            table.tags = tags;
        }
        let height = &mut table.heights[i];
        if *height == UNKNOWN {
            *height = scan().map_or(NO_HEIGHT, |y| y as i16);
        }
        (*height != NO_HEIGHT).then_some(i32::from(*height))
    }

    /// A new top is known immediately. Only removing the current top
    /// requires another scan, deferred until the next query.
    pub(super) fn update(&mut self, i: usize, y: i32, block: Block) {
        let Some(table) = self.0.get_mut().unwrap_or_else(|e| e.into_inner()) else { return };
        let height = &mut table.heights[i];
        if y < i32::from(*height) {
            return; // Also skips entries never queried (UNKNOWN).
        }
        if Heightmap::MotionBlocking.includes(block) {
            *height = y as i16;
        } else if y == i32::from(*height) {
            *height = UNKNOWN;
        }
    }
}

impl World {
    /// Loaded block-ticking Java chunk columns, once each despite overlapping players.
    pub(crate) fn weather_chunks(&self) -> Vec<IVec2> {
        let mut chunks = Vec::new();
        let keys = match self.activity.block_columns() {
            Some(bounds) => {
                let mut keys = Vec::new();
                for (lo, hi) in bounds {
                    for x in lo.x..=hi.x {
                        for z in lo.y..=hi.y {
                            keys.push(IVec2::new(x, z));
                        }
                    }
                }
                keys.sort_unstable_by_key(|c| (c.x, c.y));
                keys.dedup();
                keys
            }
            None => self.columns.keys().copied().collect(),
        };
        for key in keys {
            if self.columns.get(&key).is_none_or(|col| col.loaded != self.column_chunks()) {
                continue;
            }
            for x in 0..2 {
                for z in 0..2 {
                    let c = key * 2 + IVec2::new(x, z);
                    // v1.0 round 2 R1: `ServerLevel.tickChunk` (precipitation
                    // with the random ticks) runs on entity-ticking chunks.
                    if self.activity.contains(IVec3::new(c.x * 16, 0, c.y * 16), false) {
                        chunks.push(c);
                    }
                }
            }
        }
        chunks.sort_unstable_by_key(|c| (c.x, c.y));
        chunks
    }

    /// Highest MOTION_BLOCKING block (including fluids) in a fully loaded
    /// column, or `None` when empty or incomplete. Java's getHeight adds one.
    pub fn weather_surface(&self, x: i32, z: i32) -> Option<i32> {
        let p = IVec3::new(x, 0, z);
        let col = self.columns.get(&column_of(chunk_of(p))).filter(|col| col.loaded == self.column_chunks())?;
        let l = local_of(p);
        let i = l.x as usize + l.z as usize * CHUNK_SIZE;
        col.weather.get(i, || self.top_matching(x, z, |b| Heightmap::MotionBlocking.includes(b)))
    }

    /// One attempt per random tick at 1/48 odds per Java 16×16 chunk.
    pub fn tick_precipitation(&mut self, random_tick_speed: u32) {
        if !self.raining || !self.generator.dimension.can_have_weather() || self.rules.max_snow_accumulation_height == 0
        {
            return;
        }
        for c in self.weather_chunks() {
            for _ in 0..random_tick_speed {
                if !self.roll().is_multiple_of(48) {
                    continue;
                }
                let r = self.roll();
                self.accumulate_snow(c.x * 16 + (r & 15) as i32, c.y * 16 + (r >> 4 & 15) as i32);
            }
        }
    }

    /// The collision slices added since the last call (snow layers,
    /// farmland turned to dirt) as `(cell, bottom, top)`, for
    /// [`push_entity_up`] on every entity.
    pub fn take_block_pushes(&mut self) -> Vec<(IVec3, f64, f64)> {
        std::mem::take(&mut self.block_pushes)
    }

    /// Queues a slice for [`World::take_block_pushes`]. A caller that never
    /// takes them (a test ticking the world alone) keeps only the first
    /// [`MAX_BLOCK_PUSHES`].
    pub(super) fn queue_block_push(&mut self, cell: IVec3, bottom: f64, top: f64) {
        if self.block_pushes.len() < MAX_BLOCK_PUSHES {
            self.block_pushes.push((cell, bottom, top));
        }
    }
    /// Heightmap-selected column. Java 26.3 excludes the snow block (every
    /// layer count) from blocks_motion_in_heightmap, including eight layers.
    pub fn accumulate_snow(&mut self, x: i32, z: i32) -> bool {
        if !self.raining || !self.generator.dimension.can_have_weather() {
            return false;
        }
        let cap = self.rules.max_snow_accumulation_height.min(8);
        let Some(h) = self.weather_surface(x, z) else { return false };
        let p = IVec3::new(x, h + 1, z);
        if cap == 0
            || self.snow_line_at(x, z).is_none_or(|line| line == i16::MAX || p.y < i32::from(line))
            || self.block_light(p) >= 10
        {
            return false;
        }
        let Some(b) = self.get_block(p) else { return false };
        let next = if let Some(n) = snow::snow_layers(b) {
            if n >= cap {
                return false;
            }
            snow::snow_layer(n + 1)
        } else {
            if b != Block::AIR
                || snow::can_stay_on(snow::snow_layer(1), self.get_block(p - IVec3::Y).unwrap_or(Block::AIR))
                    != Some(true)
            {
                return false;
            }
            snow::snow_layer(1)
        };
        if self.set_block(p, next) {
            if let Some(n) = snow::snow_layers(next).filter(|n| *n > 1) {
                self.queue_block_push(p, f64::from(n - 2) / 8., f64::from(n - 1) / 8.);
            }
            true
        } else {
            false
        }
    }
}

/// `Block.pushEntitiesUp`: an entity whose box meets the collision slice
/// added between `bottom` and `top` of `cell` stands on its top after.
/// Returns whether it moved.
pub fn push_entity_up(pos: &mut glam::DVec3, shape: crate::physics::Shape, cell: IVec3, bottom: f64, top: f64) -> bool {
    let (lo, hi) = shape.aabb(*pos);
    let low = cell.as_dvec3() + glam::DVec3::Y * bottom;
    let high = cell.as_dvec3() + glam::DVec3::new(1., top, 1.);
    if hi.cmpgt(low).all() && lo.cmplt(high).all() {
        pos.y = high.y;
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{
        chunk::{CHUNK_SIZE, ChunkData},
        terrain::Generator,
    };
    use std::sync::Arc;
    fn world() -> World {
        let mut w = World::new_headless(Arc::new(Generator::new(263)), Default::default(), 2);
        for y in w.generator.dimension.chunk_rows() {
            w.insert_chunk(IVec3::new(0, y, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        }
        w.columns.get_mut(&IVec2::ZERO).unwrap().snow = Some(Box::new([i16::MIN; CHUNK_SIZE * CHUNK_SIZE]));
        w.raining = true;
        w.set_block(IVec3::new(8, 140, 8), Block::STONE);
        w
    }

    #[test]
    fn repeated_weather_queries_skip_scans_even_when_the_column_is_empty() {
        let mut heights = WeatherHeights::default();
        assert_eq!(heights.get(0, || None), None);
        assert_eq!(heights.get(1, || Some(-32)), Some(-32));
        heights.update(1, -33, Block::GLASS);
        assert_eq!(heights.get(1, || panic!("edit below the surface")), Some(-32));
        heights.update(1, -32, Block::AIR);
        assert_eq!(heights.get(1, || Some(-33)), Some(-33));
        assert_eq!(heights.get(0, || panic!("neighbouring edit")), None);
        heights.update(0, -64, Block::GLASS);
        heights.update(0, 319, Block::TORCH);
        assert_eq!(heights.get(0, || panic!("new top already known")), Some(-64));
    }

    #[test]
    fn rain_stops_at_the_motion_surface_and_uses_its_snow_line() {
        use crate::simulation::weather::{Weather, rain_at};
        use crate::world::redstone_order::flags::STRICT;
        let mut w = world();
        w.columns.get_mut(&IVec2::ZERO).unwrap().snow.as_mut().unwrap().fill(160);
        let mut weather = Weather::new(7);
        weather.set(true, true);
        let p = IVec3::new(8, 141, 8);
        let empty = IVec3::new(9, w.min_y(), 8);
        assert!(w.rains_on(empty));
        assert!(!w.rains_on(empty - IVec3::Y));
        let roof = p.with_y(159);
        assert!(w.rains_on(p));
        assert!(w.edit_exact_flags(roof, Block::GLASS, STRICT));
        assert_eq!(w.surface_height(p.x, p.z), Some(140));
        assert!(w.sky_exposed(p));
        assert!(!w.rains_on(p) && !w.rains_on(roof));
        assert!(w.rains_on(roof + IVec3::Y));
        assert_eq!(rain_at(&w, &weather, p.as_dvec3()), 1.0, "rain on the roof is audible");
        let cold = roof + IVec3::Y;
        assert!(w.edit_exact_flags(cold, Block::GLASS, STRICT));
        assert!(!w.rains_on(cold + IVec3::Y), "snow on a high glass roof");
        assert_eq!(rain_at(&w, &weather, p.as_dvec3()), 0.0);
        assert!(w.edit_exact_flags(cold, Block::AIR, STRICT));
        assert!(w.rains_on(cold));

        for (block, stops_rain) in [
            (Block::LEAVES, true),
            (Block::LIGHT, false),
            (Block::LIGHT.with_water(true), true),
            (Block::WATER, true),
            (Block::TORCH, false),
            (Block::AIR, false),
        ] {
            assert!(w.edit_exact_flags(roof, block, STRICT));
            let expected = if stops_rain { 159 } else { 140 };
            assert_eq!(w.weather_surface(p.x, p.z), Some(expected), "{block:?}");
            assert_eq!(w.rains_on(p), !stops_rain, "{block:?}");
        }
    }

    #[test]
    fn weather_heights_follow_edits_at_seams_and_replaced_chunks() {
        use crate::world::chunk::index;
        let mut w = World::new_remote(Arc::new(Generator::new(7)), 2);
        let left = IVec2::new(-1, 0);
        for c in [left, IVec2::ZERO] {
            w.load_test_column(c, -33);
        }
        let row = IVec3::new(-1, 2, 0);
        let i = index(31, 0, 31) as u16;
        assert_eq!(w.weather_surface(-1, 31), Some(-33));
        w.receive_edits(row, &[(i, Block::GLASS)]);
        assert_eq!(w.weather_surface(-1, 31), Some(64));
        assert_eq!(w.weather_surface(0, 31), Some(-33));
        assert_eq!(w.weather_surface(-1, 32), None);
        w.receive_chunk(row, Arc::new(ChunkData::Uniform(Block::AIR)));
        assert_eq!(w.weather_surface(-1, 31), Some(-33));
        w.remove_chunk(row);
        assert_eq!(w.weather_surface(-1, 31), None, "incomplete column");
        w.receive_chunk(row, Arc::new(ChunkData::Uniform(Block::LEAVES)));
        assert_eq!(w.weather_surface(-1, 31), Some(95));
        assert_eq!(w.weather_surface(0, 31), Some(-33));
    }

    #[test]
    fn weatherless_levels_stay_dry_even_with_a_warm_snow_line() {
        use crate::simulation::weather::{Weather, rain_at};
        use crate::world::custom_dimension::Visuals;
        use crate::world::terrain::Dimension;
        let mut weather = Weather::new(7);
        weather.set(true, true);
        let ceiling = Visuals::test_level(serde_json::json!({"has_ceiling":true}));
        for d in [Dimension::Nether, Dimension::End, ceiling] {
            let mut w = World::new_headless(Arc::new(Generator::for_dimension(7, d)), Default::default(), 2);
            w.load_test_column(IVec2::ZERO, 64);
            w.columns.get_mut(&IVec2::ZERO).unwrap().snow = Some(Box::new([160; CHUNK_SIZE * CHUNK_SIZE]));
            w.raining = true;
            let p = IVec3::new(8, 65, 8);
            assert!(!w.rains_on(p));
            assert_eq!(rain_at(&w, &weather, p.as_dvec3()), 0.0);
            // Other consumers still need a live height in dimensions
            // without weather, even when they have no skylight layer.
            assert_eq!(w.weather_surface(8, 8), Some(64));
            assert!(w.set_block(p, Block::GLASS));
            assert_eq!(w.weather_surface(8, 8), Some(65));
        }
    }

    #[test]
    fn snowfall_obeys_default_zero_and_eight_and_persists_as_existing_states() {
        let mut w = world();
        let p = IVec3::new(8, 141, 8);
        assert!(w.accumulate_snow(8, 8));
        assert_eq!(w.get_block(p), Some(snow::snow_layer(1)));
        assert!(!w.accumulate_snow(8, 8));
        w.rules.max_snow_accumulation_height = 0;
        assert!(!w.accumulate_snow(8, 8));
        w.rules.max_snow_accumulation_height = 8;
        for n in 2..=8 {
            assert!(w.accumulate_snow(8, 8));
            assert_eq!(w.get_block(p), Some(snow::snow_layer(n)));
        }
        // Java 26.3 blocks_motion_in_heightmap excludes snow at every layer.
        assert!(!w.accumulate_snow(8, 8));
        assert_eq!(w.get_block(p + IVec3::Y), Some(Block::AIR));
        let data = w.chunks[&IVec3::new(0, 4, 0)].data.clone();
        w.insert_chunk(IVec3::new(0, 4, 0), data, true);
        assert_eq!(w.get_block(p), Some(snow::snow_layer(8)));
    }
    #[test]
    fn rain_dry_biomes_light_and_roofs_prevent_snow() {
        let mut w = world();
        w.raining = false;
        assert!(!w.accumulate_snow(8, 8));
        w.raining = true;
        w.columns.get_mut(&IVec2::ZERO).unwrap().snow = Some(Box::new([i16::MAX; CHUNK_SIZE * CHUNK_SIZE]));
        assert!(!w.accumulate_snow(8, 8));
        w.columns.get_mut(&IVec2::ZERO).unwrap().snow = Some(Box::new([i16::MIN; CHUNK_SIZE * CHUNK_SIZE]));
        w.set_block(IVec3::new(8, 140, 9), Block::STONE);
        w.set_block(IVec3::new(8, 141, 9), Block::TORCH);
        w.update_block_light();
        assert!(!w.accumulate_snow(8, 8));
    }
    #[test]
    fn zero_random_ticks_stops_natural_accumulation() {
        let mut w = world();
        for _ in 0..100 {
            w.tick_precipitation(0);
        }
        assert_eq!(w.get_block(IVec3::new(8, 141, 8)), Some(Block::AIR));
    }
    #[test]
    fn added_collision_lifts_players_without_moving_distant_bodies() {
        let p = IVec3::new(8, 141, 8);
        let mut pos = glam::DVec3::new(8.5, 141., 8.5);
        push_entity_up(&mut pos, crate::player::SHAPE, p, 0.0, 0.125);
        assert_eq!(pos.y, 141.125);
        let mut far = glam::DVec3::new(10.5, 141., 8.5);
        push_entity_up(&mut far, crate::player::SHAPE, p, 0.0, 0.125);
        assert_eq!(far.y, 141.);
    }
}
