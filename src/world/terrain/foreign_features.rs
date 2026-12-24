//! v1.14 Track 15: what the Nether's and the End's biomes grow in an
//! Overworld made of one of them.
//!
//! Java runs a biome's features wherever the biome is. Most of these
//! biomes' features ask for netherrack, nylium, soul sand or End stone and
//! find none in the Overworld; the ones here don't, and are the whole
//! difference between, say, a world of basalt deltas and one of warped
//! forest: deltas and basalt columns, basalt pillars and crimson roots in a
//! soul sand valley, the obsidian pillars and platform of `the_end` and the
//! End stone discs of `small_end_islands`.
//!
//! Each Java chunk's features are worked out once, one after another as in
//! Java, on the carved land and what this chunk's features before them left
//! there. A chunk paints its share of every Java chunk that reaches it. As
//! everywhere in the Overworld, the draws are the game's own (FE-01).
//!
//! `spring_lava` and the mushrooms these biomes also list are placed where
//! the Overworld's are (`world::underground`, `world::foraging`).

use std::sync::Arc;

use glam::{IVec2, IVec3};

use super::{Biome, Generator, SEA_LEVEL};
use crate::world::block::Block;
use crate::world::chunk::{CHUNK_SIZE_I, CHUNK_VOLUME, WORLD_MAX_Y, WORLD_MIN_Y, index};
use crate::world::end::java_spikes;
use crate::world::gen_cache::GenCache;
use crate::world::nether_biome_blocks::CRIMSON_ROOTS;
use crate::world::nether_features::{Level, basalt_columns, basalt_pillar, delta};
use crate::world::noise::hash3;
use crate::world::structure::Rng;

const JAVA_CELL: i32 = 16;
const SALT: u64 = 0xF0E1_6015;
/// The furthest any of these features writes from its Java chunk: a large
/// column's cluster (8) and reach (3), or a delta's 7 and its rim's 2.
const REACH: i32 = 12;
/// The furthest over the ground: a basalt column's 10 and the block over it.
const RISE: i32 = 12;
/// `count_on_every_layer` of `delta`, `small_basalt_columns` and
/// `large_basalt_columns`.
const DELTAS: u32 = 40;
const SMALL_COLUMNS: u32 = 4;
const LARGE_COLUMNS: u32 = 2;
/// `basalt_pillar`'s and `patch_crimson_roots`' counts.
const PILLARS: u32 = 10;
const ROOTS: u32 = 96;
/// `end_platform`'s `fixed_placement`.
const PLATFORM: IVec3 = IVec3::new(100, 49, 0);

type Blocks = [Block; CHUNK_VOLUME];
type Writes = Arc<Vec<(IVec3, Block)>>;

/// What a generator remembers of these features.
pub(super) struct Caches {
    /// The carved land of a chunk, before any feature.
    carved: GenCache<IVec3, Arc<Blocks>>,
    /// The blocks the features of a Java chunk leave, in order.
    built: GenCache<IVec2, Writes>,
}

impl Default for Caches {
    fn default() -> Self {
        Self { carved: GenCache::new(512), built: GenCache::new(2048) }
    }
}

/// The land round one Java chunk, with what its features have placed.
struct Site {
    /// The lowest corner of the chunks held, two by two of them across.
    base: IVec3,
    chunks: Vec<Box<Blocks>>,
    writes: Vec<(IVec3, Block)>,
}

impl Site {
    fn new(g: &Generator, cell: IVec2) -> Self {
        let lo = cell * JAVA_CELL - REACH;
        let base = lo.div_euclid(IVec2::splat(CHUNK_SIZE_I));
        let mut top = SEA_LEVEL;
        for dz in 0..2 {
            for dx in 0..2 {
                top = top.max(g.terrain_columns(base + IVec2::new(dx, dz)).max_h);
            }
        }
        let (y0, y1) =
            (WORLD_MIN_Y.div_euclid(CHUNK_SIZE_I), (top + RISE).min(WORLD_MAX_Y - 1).div_euclid(CHUNK_SIZE_I));
        let mut chunks = Vec::new();
        for y in y0..=y1 {
            for dz in 0..2 {
                for dx in 0..2 {
                    chunks.push(Box::new(*g.carved_chunk(IVec3::new(base.x + dx, y, base.y + dz))));
                }
            }
        }
        Self { base: IVec3::new(base.x, y0, base.y) * CHUNK_SIZE_I, chunks, writes: Vec::new() }
    }

    fn slot(&self, p: IVec3) -> Option<(usize, usize)> {
        let l = p - self.base;
        if l.cmplt(IVec3::ZERO).any() || l.x >= 2 * CHUNK_SIZE_I || l.z >= 2 * CHUNK_SIZE_I {
            return None;
        }
        let (c, i) = (l / CHUNK_SIZE_I, l % CHUNK_SIZE_I);
        let chunk = (c.x + 2 * (c.z + 2 * c.y)) as usize;
        (chunk < self.chunks.len()).then(|| (chunk, index(i.x as usize, i.y as usize, i.z as usize)))
    }

    /// The highest block held.
    fn top(&self) -> i32 {
        self.base.y + self.chunks.len() as i32 / 4 * CHUNK_SIZE_I - 1
    }

    /// `CountOnEveryLayerPlacement.findOnGroundYPosition`: the open block
    /// over the ground of the `layer`th floor from the top.
    fn floor(&self, x: i32, z: i32, mut layer: u32) -> Option<i32> {
        let empty = |b: Block| b == Block::AIR || b == Block::WATER || b == Block::LAVA;
        let mut open = true;
        for y in (WORLD_MIN_Y..=self.top()).rev() {
            let below = self.block(IVec3::new(x, y, z));
            if open && !empty(below) && below != Block::BEDROCK {
                if layer == 0 {
                    return Some(y + 1);
                }
                layer -= 1;
            }
            open = empty(below);
        }
        None
    }

    /// Runs `place` at every start `CountOnEveryLayerPlacement` finds.
    fn on_every_layer(&mut self, cell: IVec2, rng: &mut Rng, count: u32, place: impl Fn(&mut Self, &mut Rng, IVec3)) {
        for layer in 0.. {
            let mut found = false;
            for _ in 0..count {
                let (x, z) = (cell.x * JAVA_CELL + rng.below(16) as i32, cell.y * JAVA_CELL + rng.below(16) as i32);
                let mut own = Rng(rng.next_u64());
                if let Some(y) = self.floor(x, z, layer) {
                    found = true;
                    place(self, &mut own, IVec3::new(x, y, z));
                }
            }
            if !found {
                return;
            }
        }
    }
}

impl Level for Site {
    fn block(&self, p: IVec3) -> Block {
        self.slot(p).map_or(Block::AIR, |(chunk, i)| self.chunks[chunk][i])
    }

    fn place(&mut self, p: IVec3, b: Block) {
        if let Some((chunk, i)) = self.slot(p) {
            self.chunks[chunk][i] = b;
            self.writes.push((p, b));
        }
    }

    fn sea_level(&self) -> i32 {
        SEA_LEVEL
    }

    fn bottom(&self) -> i32 {
        WORLD_MIN_Y
    }

    fn build_height(&self) -> i32 {
        WORLD_MAX_Y
    }
}

/// The blocks crimson roots stand on of those the Overworld is made of
/// (`#supports_crimson_roots`: `#supports_vegetation`'s soils).
fn roots_soil(b: Block) -> bool {
    matches!(b, Block::GRASS | Block::DIRT)
}

impl Generator {
    /// The land of a chunk as the carvers leave it.
    pub(super) fn carved_chunk(&self, cpos: IVec3) -> Arc<Blocks> {
        self.foreign.carved.get(cpos, || {
            let base = cpos * CHUNK_SIZE_I;
            let columns = self.terrain_columns(IVec2::new(cpos.x, cpos.z));
            let mut blocks = Box::new([Block::AIR; CHUNK_VOLUME]);
            let masks = self.fill_v2(&mut blocks, base, &columns);
            if base.y <= columns.max_h {
                self.carve_v2(&mut blocks, base, &columns, &masks);
            }
            Arc::from(blocks)
        })
    }

    /// Paints the features of the world's one biome, where it is another
    /// dimension's, into the chunk at `base`.
    pub(super) fn foreign_features(&self, blocks: &mut Blocks, base: IVec3) {
        let Some(biome) = self.foreign_biome().filter(|_| self.density_terrain()) else { return };
        if !matches!(biome, Biome::BasaltDeltas | Biome::SoulSandValley | Biome::TheEnd | Biome::SmallEndIslands) {
            return;
        }
        let lo = (IVec2::new(base.x, base.z) - REACH).div_euclid(IVec2::splat(JAVA_CELL));
        let hi = (IVec2::new(base.x, base.z) + CHUNK_SIZE_I - 1 + REACH).div_euclid(IVec2::splat(JAVA_CELL));
        for cz in lo.y..=hi.y {
            for cx in lo.x..=hi.x {
                let cell = IVec2::new(cx, cz);
                for &(p, b) in self.foreign.built.get(cell, || Arc::new(self.build_foreign(biome, cell))).iter() {
                    let l = p - base;
                    if l.cmpge(IVec3::ZERO).all() && l.cmplt(IVec3::splat(CHUNK_SIZE_I)).all() {
                        blocks[index(l.x as usize, l.y as usize, l.z as usize)] = b;
                    }
                }
            }
        }
    }

    pub(super) fn build_foreign(&self, biome: Biome, cell: IVec2) -> Vec<(IVec3, Block)> {
        let mut rng = Rng(hash3(cell.x, biome as i32, cell.y, self.seed ^ SALT));
        let corner = cell * JAVA_CELL;
        match biome {
            Biome::BasaltDeltas => {
                let mut site = Site::new(self, cell);
                // `DeltaFeature` starts from the ground's own block.
                site.on_every_layer(cell, &mut rng, DELTAS, |s, r, p| _ = delta(s, r, p - IVec3::Y));
                site.on_every_layer(cell, &mut rng, SMALL_COLUMNS, |s, r, p| _ = basalt_columns(s, r, p, false));
                site.on_every_layer(cell, &mut rng, LARGE_COLUMNS, |s, r, p| _ = basalt_columns(s, r, p, true));
                site.writes
            }
            Biome::SoulSandValley => {
                let mut site = Site::new(self, cell);
                let height = |rng: &mut Rng| WORLD_MIN_Y + rng.below((WORLD_MAX_Y - WORLD_MIN_Y) as u32) as i32;
                for _ in 0..PILLARS {
                    let (x, z) = (corner.x + rng.below(16) as i32, corner.y + rng.below(16) as i32);
                    let y = height(&mut rng);
                    basalt_pillar(&mut site, &mut Rng(rng.next_u64()), IVec3::new(x, y, z));
                }
                // `patch_crimson_roots` has no `in_square`: it is centred on
                // the chunk's corner.
                let origin = IVec3::new(corner.x, height(&mut rng), corner.y);
                let mut off = |n: u32| rng.below(n + 1) as i32 - rng.below(n + 1) as i32;
                for _ in 0..ROOTS {
                    let p = origin + IVec3::new(off(7), off(3), off(7));
                    if site.empty(p) && roots_soil(site.block(p - IVec3::Y)) {
                        site.place(p, CRIMSON_ROOTS);
                    }
                }
                site.writes
            }
            Biome::TheEnd => {
                let mut writes = Vec::new();
                for spike in java_spikes(self.seed).iter().filter(|s| (IVec2::new(s.x, s.z) >> 4) == cell) {
                    // `EndSpikeFeature.placeSpike`: from the bottom of the
                    // world to ten over the top, the air over y 65 too.
                    let r = spike.radius.max(2);
                    for y in WORLD_MIN_Y..=spike.top + 10 {
                        for dz in -r..=r {
                            for dx in -r..=r {
                                let p = IVec3::new(spike.x + dx, y, spike.z + dz);
                                writes.extend(spike.block_at(p).map(|b| (p, b)));
                            }
                        }
                    }
                }
                if (IVec2::new(PLATFORM.x, PLATFORM.z) >> 4) == cell {
                    for dz in -2..=2 {
                        for dx in -2..=2 {
                            for dy in -1..3 {
                                let b = if dy == -1 { Block::OBSIDIAN } else { Block::AIR };
                                writes.push((PLATFORM + IVec3::new(dx, dy, dz), b));
                            }
                        }
                    }
                }
                writes
            }
            Biome::SmallEndIslands => {
                let mut writes = Vec::new();
                if rng.below(14) == 0 {
                    for _ in 0..if rng.below(4) < 3 { 1 } else { 2 } {
                        let (x, z) = (corner.x + rng.below(16) as i32, corner.y + rng.below(16) as i32);
                        let origin = IVec3::new(x, 55 + rng.below(16) as i32, z);
                        let disc = crate::world::end_portal::island_with(origin, &mut |n| rng.below(n as u32) as i32);
                        writes.extend(disc.into_iter().map(|p| (p, Block::END_STONE)));
                    }
                }
                writes
            }
            _ => Vec::new(),
        }
    }
}
