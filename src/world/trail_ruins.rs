//! Generation 3 buried jigsaw settlements. Placement and processor settings
//! from Java 26.3; original, reduced template catalogue (GEN-05f / DEF-02).
//!
//! v1.0 Track 5: the archaeology processor lists' capped rules
//! (`worldgen/processor_list/trail_ruins_*_archaeology`): after the gravel
//! and mud brick rules, houses (the tower, its additions, buildings and
//! decor) turn up to 6 gravel blocks into suspicious gravel with
//! `archaeology/trail_ruins_common`, then 3 more with `_rare`; roads turn 2
//! (common) and the tower top 2 (common). Each `CappedProcessor` shuffles
//! the whole processed piece with the world seed forked at the piece
//! (both caps of a piece draw the same order, so the rare ones are the
//! next gravel in it), and `AppendLoot` seeds each block's loot from its
//! position's processor random, as the ocean ruins do.
use std::sync::Arc;

use glam::{IVec2, IVec3};
use rustc_hash::FxHashMap;

use super::archaeology::{self, Table};
use super::block::Block;
use super::chunk::{CHUNK_SIZE_I, CHUNK_VOLUME};
use super::gen_cache::GenCache;
use super::jigsaw::{self, Palette, Placed};
use super::noise::hash3;
use super::overworld_blocks as ob;
use super::structure::Rng;
use super::terrain::{Biome, Dimension, Generation, Generator};
use super::world_type::StructureSet;
use crate::enchant::JavaRandom;

pub const SPACING: i32 = 34;
pub const SEPARATION: i32 = 8;
pub const SALT: u64 = 83_469_867;
const START_POOL: &str = "trail_ruins/tower";
const REACH: i32 = 96;
const CACHE_LIMIT: usize = 256;

/// Java random-spread linear placement, including signed region coordinates.
/// `structure` is the structure set's placement number (Java's `salt`).
pub(super) fn spread(seed: u64, region: IVec2, spacing: i32, separation: i32, structure: u64) -> IVec2 {
    let seed = seed
        .wrapping_add((region.x as i64).wrapping_mul(341_873_128_712) as u64)
        .wrapping_add((region.y as i64).wrapping_mul(132_897_987_541) as u64)
        .wrapping_add(structure);
    let mut rng = JavaRandom::new(seed as i64);
    region * spacing + IVec2::new(rng.next_bounded(spacing - separation), rng.next_bounded(spacing - separation))
}

pub fn allowed(b: Biome) -> bool {
    matches!(
        b,
        Biome::Taiga
            | Biome::SnowyTaiga
            | Biome::OldGrowthPineTaiga
            | Biome::OldGrowthSpruceTaiga
            | Biome::OldGrowthBirchForest
            | Biome::Jungle
    )
}

/// The ruins' processors; `archaeology` holds the capped rules' suspicious
/// gravel (none while they are being chosen).
struct RuinPalette<'a> {
    archaeology: Option<&'a FxHashMap<IVec3, (Table, u64)>>,
}

const RULES_ONLY: RuinPalette<'static> = RuinPalette { archaeology: None };

/// The processor lists' rule processors: gravel to dirt (0.2) or coarse
/// dirt (0.1) and mud bricks to packed mud (0.1). Tower tops have only the
/// capped archaeology rule.
fn rules(b: Block, at: IVec3, p: &Placed) -> Block {
    let name = &jigsaw::trail_ruins().templates[p.template as usize].name;
    if name == "trail_ruins/tower/crown" {
        return b;
    }
    let mut rng = Rng(hash3(at.x, at.y, at.z, p.seed));
    if b == Block::GRAVEL && rng.unit() < 0.2 {
        Block::DIRT
    } else if b == Block::GRAVEL && rng.unit() < 0.1 {
        ob::COARSE_DIRT
    } else if b == ob::MUD_BRICKS && rng.unit() < 0.1 {
        ob::PACKED_MUD
    } else {
        b
    }
}

impl Palette for RuinPalette<'_> {
    fn role(&self, _r: &str) -> Option<Block> {
        None
    }

    fn process(&self, b: Block, at: IVec3, p: &Placed) -> Option<Block> {
        let ruled = rules(b, at, p);
        // The capped rules' gravel, chosen from these same results.
        if ruled == Block::GRAVEL && self.archaeology.is_some_and(|a| a.contains_key(&at)) {
            return Some(archaeology::state(true, 0));
        }
        Some(ruled)
    }

    fn clear_above(&self) -> i32 {
        0
    }
}

#[derive(Debug)]
pub struct Ruin {
    pub at: IVec3,
    pub pieces: Vec<Placed>,
    /// v1.0 Track 5: the suspicious gravel the capped processors placed,
    /// with its table and loot seed.
    pub archaeology: FxHashMap<IVec3, (Table, u64)>,
}

/// The capped archaeology rules of a piece's processor list, in order:
/// (table, limit).
fn caps(template: &str) -> &'static [(Table, usize)] {
    // `trail_ruins_tower_top_archaeology` and `trail_ruins_roads_archaeology`.
    if template.starts_with("trail_ruins/tower/crown") || template.starts_with("trail_ruins/roads/") {
        &[(Table::TrailCommon, 2)]
    } else {
        // `trail_ruins_houses_archaeology`.
        &[(Table::TrailCommon, 6), (Table::TrailRare, 3)]
    }
}

/// Java's `CappedProcessor.finalizeProcessing` for every piece, each cap
/// over the piece's processed blocks after the earlier rules and caps.
fn place_archaeology(seed: u64, pieces: &[Placed]) -> FxHashMap<IVec3, (Table, u64)> {
    use super::temples::ocean_ruins::{long, position_seed};
    let lib = jigsaw::trail_ruins();
    let mut out = FxHashMap::default();
    for p in pieces {
        let mut cells = super::relics::bake(lib, std::slice::from_ref(p), &RULES_ONLY);
        // The processed list follows the template's own block order.
        cells.sort_by_key(|(at, _)| {
            let local = jigsaw::rotate(*at - p.origin, (4 - p.rotation) % 4);
            (local.y, local.x, local.z)
        });
        let fork = long(&mut JavaRandom::new(seed as i64)) ^ position_seed(p.origin);
        for &(table, limit) in caps(&lib.templates[p.template as usize].name) {
            let mut order: Vec<usize> = (0..cells.len()).collect();
            super::loot::shuffle(&mut order, &mut super::loot::LootRandom::new(fork));
            let mut placed = 0;
            for i in order {
                if placed == limit {
                    break;
                }
                // `#trail_ruins_replaceable`: gravel.
                if cells[i].1 == Block::GRAVEL {
                    cells[i].1 = archaeology::state(true, 0);
                    let at = cells[i].0;
                    out.insert(at, (table, long(&mut jigsaw::processor_random(at))));
                    placed += 1;
                }
            }
        }
    }
    out
}

pub struct TrailRuins {
    seed: u64,
    cache: GenCache<IVec2, Option<Arc<Ruin>>>,
}

impl TrailRuins {
    pub fn new(seed: u64) -> Self {
        Self { seed, cache: GenCache::new(CACHE_LIMIT) }
    }

    pub fn start_chunk(&self, region: IVec2) -> IVec2 {
        spread(self.seed, region, SPACING, SEPARATION, SALT)
    }

    pub fn get(&self, g: &Generator, region: IVec2) -> Option<Arc<Ruin>> {
        if g.generation < Generation::V3 || g.dimension != Dimension::Overworld || !g.allows(StructureSet::TrailRuins) {
            return None;
        }
        self.cache.get(region, || self.ruin(g, region))
    }

    /// The chunk the ruin of placement region `region` starts in, if one
    /// generates there, without laying it out.
    pub(super) fn start_in(&self, g: &Generator, region: IVec2) -> Option<IVec2> {
        if g.generation < Generation::V3 || g.dimension != Dimension::Overworld || !g.allows(StructureSet::TrailRuins) {
            return None;
        }
        let start = self.start_chunk(region);
        let start_box = jigsaw::start_box(jigsaw::trail_ruins(), START_POOL, start * 16, self.layout_seed(start * 16))?;
        let centre = (start_box.min + start_box.max) / 2;
        allowed(g.surface_biome(centre.x, centre.z)).then_some(start)
    }

    fn layout_seed(&self, at: IVec2) -> u64 {
        hash3(at.x, 0, at.y, self.seed ^ SALT)
    }

    fn ruin(&self, g: &Generator, region: IVec2) -> Option<Arc<Ruin>> {
        let at = self.start_chunk(region) * 16;
        // Java projects the jigsaw target to first-air height minus 15,
        // then subtracts SinglePoolElement's ground-level delta of 1.
        let surface = |x, z| g.column(x, z).height.max(g.sea_surface()) - 15;
        let pieces = jigsaw::assemble_bounded(
            jigsaw::trail_ruins(),
            &jigsaw::Settings { start_pool: START_POOL, max_depth: 7, max_distance: 80 },
            at,
            &surface,
            self.layout_seed(at),
        );
        // Jigsaw's generation stub is the rotated start box's centre,
        // which can lie across a biome boundary from its chunk corner.
        pieces.first().copied().and_then(|p| {
            let mut at = (p.bounds.min + p.bounds.max) / 2;
            at.y = p.origin.y + 1;
            allowed(g.surface_biome(at.x, at.z)).then(|| {
                // Generations 3 to 5 keep their plain gravel, so their
                // chunks stay identical (the golden hashes); suspicious
                // gravel comes with generation 6 (v1.0 integration).
                let archaeology = if g.generation >= Generation::V6 {
                    place_archaeology(self.seed, &pieces)
                } else {
                    FxHashMap::default()
                };
                Arc::new(Ruin { at, pieces, archaeology })
            })
        })
    }

    /// R9: the ruins whose pieces Java's `bury` adaptation may reach from the
    /// chunk column at `base`: their pieces' reach plus the bury's six blocks
    /// and the density column ring (generation 7; `trail_ruins` has
    /// `terrain_adaptation: bury`).
    pub(in crate::world) fn terrain_pieces(&self, g: &Generator, base: IVec3, mut f: impl FnMut(&[Placed])) {
        if g.generation < Generation::V7 || g.dimension != Dimension::Overworld {
            return;
        }
        let reach = REACH + 13;
        let lo = IVec2::new(base.x, base.z);
        let hi = lo + IVec2::splat(CHUNK_SIZE_I - 1);
        let rlo = (lo - IVec2::splat(reach)).div_euclid(IVec2::splat(16 * SPACING));
        let rhi = (hi + IVec2::splat(reach)).div_euclid(IVec2::splat(16 * SPACING));
        for z in rlo.y..=rhi.y {
            for x in rlo.x..=rhi.x {
                let region = IVec2::new(x, z);
                let c = self.start_chunk(region) * 16;
                if c.x + reach < lo.x || c.x - reach > hi.x || c.y + reach < lo.y || c.y - reach > hi.y {
                    continue;
                }
                if let Some(r) = self.get(g, region) {
                    f(&r.pieces);
                }
            }
        }
    }

    pub fn paint(&self, g: &Generator, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3) {
        if g.generation < Generation::V3 {
            return;
        }
        let min = (IVec2::new(base.x, base.z) - IVec2::splat(REACH)).div_euclid(IVec2::splat(16 * SPACING));
        let max =
            (IVec2::new(base.x, base.z) + IVec2::splat(CHUNK_SIZE_I + REACH)).div_euclid(IVec2::splat(16 * SPACING));
        let ground = |x, z| g.column(x, z).height;
        for z in min.y..=max.y {
            for x in min.x..=max.x {
                if let Some(r) = self.get(g, IVec2::new(x, z)) {
                    jigsaw::paint(
                        jigsaw::trail_ruins(),
                        &r.pieces,
                        &RuinPalette { archaeology: Some(&r.archaeology) },
                        &jigsaw::Ground { surface: &ground, solid: &ground },
                        blocks,
                        base,
                    );
                }
            }
        }
    }

    /// v1.0 Track 5: the suspicious gravel in the chunk at `cpos` (32-block
    /// chunks), for its block entities' loot tables and seeds.
    pub fn features(&self, g: &Generator, cpos: IVec3) -> Vec<(IVec3, super::fortress::Feature)> {
        if g.generation < Generation::V3 || g.dimension != Dimension::Overworld {
            return Vec::new();
        }
        let base = cpos * CHUNK_SIZE_I;
        let min = (IVec2::new(base.x, base.z) - IVec2::splat(REACH)).div_euclid(IVec2::splat(16 * SPACING));
        let max =
            (IVec2::new(base.x, base.z) + IVec2::splat(CHUNK_SIZE_I + REACH)).div_euclid(IVec2::splat(16 * SPACING));
        let inside =
            |p: &IVec3| (*p - base).cmpge(IVec3::ZERO).all() && (*p - base).cmplt(IVec3::splat(CHUNK_SIZE_I)).all();
        let mut out = Vec::new();
        for z in min.y..=max.y {
            for x in min.x..=max.x {
                if let Some(r) = self.get(g, IVec2::new(x, z)) {
                    out.extend(
                        r.archaeology
                            .iter()
                            .filter(|(p, _)| inside(p))
                            .map(|(&p, &(table, seed))| (p, super::fortress::Feature::Archaeology(seed, table))),
                    );
                }
            }
        }
        out.sort_by_key(|(p, _)| (p.x, p.y, p.z));
        out
    }

    pub fn nearest(&self, g: &Generator, origin: IVec2, max_blocks: i32) -> Option<IVec3> {
        if g.generation < Generation::V3 || g.dimension != Dimension::Overworld {
            return None;
        }
        super::structure::nearest_in_regions(SPACING, origin, max_blocks, |r| self.get(g, r).map(|s| s.at))
    }
}

#[cfg(test)]
mod tests {
    use super::super::chunk::index;
    use super::*;

    #[test]
    fn placement_matches_independent_java_random_starts() {
        // Independently calculated with a Python 48-bit java.util.Random
        // implementation; seed 12345, linear offsets in [0, 26).
        let ruins = TrailRuins::new(12345);
        for (r, c) in [((0, 0), (6, 17)), ((-1, -1), (-25, -13)), ((2, -3), (91, -90)), ((-17, 23), (-578, 791))] {
            assert_eq!(ruins.start_chunk(IVec2::new(r.0, r.1)), IVec2::new(c.0, c.1));
        }
    }

    fn painted(g: &Generator, r: &Ruin, shift: IVec3) -> FxHashMap<IVec3, Block> {
        let palette = RuinPalette { archaeology: Some(&r.archaeology) };
        let cells = super::super::relics::bake(jigsaw::trail_ruins(), &r.pieces, &palette);
        let bounds = r.pieces.iter().map(|p| p.bounds).reduce(|a, b| a.union(&b)).unwrap();
        let min = (bounds.min - shift).div_euclid(IVec3::splat(CHUNK_SIZE_I));
        let max = (bounds.max - shift).div_euclid(IVec3::splat(CHUNK_SIZE_I));
        let mut out = FxHashMap::default();
        for z in min.z..=max.z {
            for x in min.x..=max.x {
                for y in min.y..=max.y {
                    let base = IVec3::new(x, y, z) * CHUNK_SIZE_I + shift;
                    let mut blocks = Box::new([Block::STONE; CHUNK_VOLUME]);
                    g.trail_ruins.paint(g, &mut blocks, base);
                    for &(p, b) in &cells {
                        let l = p - base;
                        if l.cmpge(IVec3::ZERO).all() && l.cmplt(IVec3::splat(CHUNK_SIZE_I)).all() {
                            let got = blocks[index(l.x as usize, l.y as usize, l.z as usize)];
                            assert_eq!(got, b, "missing template cell {p}");
                            out.insert(p, got);
                        }
                    }
                    // No foundations or clearing: cells outside the piece
                    // boxes (including above/below) retain the world stone.
                    for (i, b) in blocks.iter().enumerate() {
                        if *b == Block::STONE {
                            continue;
                        }
                        let p = base + IVec3::new((i % 32) as i32, (i / 1024) as i32, (i / 32 % 32) as i32);
                        assert!(r.pieces.iter().any(|piece| piece.bounds.contains(p)), "out of box: {p}");
                    }
                }
            }
        }
        out
    }

    #[test]
    fn ruins_keep_the_surface_and_clip_across_chunks_and_cache_rebuilds() {
        let g = Generator::new(12345);
        let at = g.trail_ruins.nearest(&g, IVec2::ZERO, 6400).unwrap();
        eprintln!("trail_ruins: {at}");
        let c = IVec2::new(at.x, at.z).div_euclid(IVec2::splat(16 * SPACING));
        let r = g.trail_ruins.get(&g, c).unwrap();
        assert!(r.pieces.len() >= 5);
        let start = r.pieces[0];
        let centre = (start.bounds.min + start.bounds.max) / 2;
        assert_eq!(
            start.origin.y + 1,
            g.column(centre.x, centre.z).height.max(crate::world::terrain::SEA_LEVEL - 1) + 1 - 15
        );
        assert_eq!(r.at.y, start.origin.y + 1);
        assert!(allowed(g.surface_biome(centre.x, centre.z)));
        let a = painted(&g, &r, IVec3::ZERO);
        assert!(
            a.keys().any(|p| p.x.div_euclid(32) != at.x.div_euclid(32) || p.z.div_euclid(32) != at.z.div_euclid(32))
        );
        for shift in [IVec3::ONE, IVec3::new(17, 5, 27)] {
            assert_eq!(a, painted(&g, &r, shift));
        }
        g.trail_ruins.cache.clear();
        assert_eq!(g.trail_ruins.get(&g, c).unwrap().pieces, r.pieces);
        assert_eq!(a, painted(&Generator::new(12345), &r, IVec3::ZERO));
        let old = Generator::with_generation(12345, Dimension::Overworld, Generation::V2);
        assert!(old.trail_ruins.nearest(&old, IVec2::ZERO, 6400).is_none());
        assert!(g.trail_ruins.nearest(&g, IVec2::ZERO, 1).is_none());
    }

    /// v1.0 Track 5: the capped rules place suspicious gravel within
    /// Java's limits, the same way every time; it's painted, and each
    /// chunk's features carry its table and seed.
    #[test]
    fn capped_processors_place_trail_archaeology() {
        let g = Generator::new(12345);
        let at = g.trail_ruins.nearest(&g, IVec2::ZERO, 6400).unwrap();
        let c = IVec2::new(at.x, at.z).div_euclid(IVec2::splat(16 * SPACING));
        let r = g.trail_ruins.get(&g, c).unwrap();
        let lib = jigsaw::trail_ruins();
        let (mut common_cap, mut rare_cap) = (0, 0);
        for p in &r.pieces {
            for &(table, limit) in caps(&lib.templates[p.template as usize].name) {
                *if table == Table::TrailRare { &mut rare_cap } else { &mut common_cap } += limit;
            }
        }
        let common = r.archaeology.values().filter(|(t, _)| *t == Table::TrailCommon).count();
        let rare = r.archaeology.values().filter(|(t, _)| *t == Table::TrailRare).count();
        eprintln!("trail archaeology: {common} common of {common_cap}, {rare} rare of {rare_cap}");
        assert!(common > 0 && common <= common_cap);
        assert!(rare <= rare_cap);
        assert_eq!(place_archaeology(12345, &r.pieces), r.archaeology, "deterministic");
        // Each seed is the block's processor random's first long.
        for (p, &(_, seed)) in &r.archaeology {
            assert_eq!(seed, super::super::temples::ocean_ruins::long(&mut jigsaw::processor_random(*p)));
        }
        let painted = painted(&g, &r, IVec3::ZERO);
        for p in r.archaeology.keys() {
            assert_eq!(painted.get(p), Some(&archaeology::state(true, 0)), "suspicious gravel at {p}");
        }
        let bounds = r.pieces.iter().map(|p| p.bounds).reduce(|a, b| a.union(&b)).unwrap();
        let (lo, hi) = (bounds.min.div_euclid(IVec3::splat(32)), bounds.max.div_euclid(IVec3::splat(32)));
        let mut features = FxHashMap::default();
        for x in lo.x..=hi.x {
            for y in lo.y..=hi.y {
                for z in lo.z..=hi.z {
                    for (p, f) in g.trail_ruins.features(&g, IVec3::new(x, y, z)) {
                        let super::super::fortress::Feature::Archaeology(seed, table) = f else { panic!() };
                        assert!(features.insert(p, (table, seed)).is_none(), "{p} in two chunks");
                    }
                }
            }
        }
        assert_eq!(features, r.archaeology);
    }

    #[test]
    fn processor_frequencies_and_biome_tag_match_reference() {
        let mut dirt = 0;
        let mut coarse = 0;
        let mut packed = 0;
        let piece = jigsaw::single(jigsaw::trail_ruins(), "trail_ruins/roads/section_1", IVec3::ZERO, 0, 123);
        for x in 0..100_000 {
            let p = IVec3::new(x, 0, 0);
            let b = RULES_ONLY.process(Block::GRAVEL, p, &piece).unwrap();
            dirt += (b == Block::DIRT) as i32;
            coarse += (b == ob::COARSE_DIRT) as i32;
            packed += (RULES_ONLY.process(ob::MUD_BRICKS, p, &piece) == Some(ob::PACKED_MUD)) as i32;
        }
        assert!((dirt - 20000).abs() < 700);
        assert!((coarse - 8000).abs() < 500);
        assert!((packed - 10000).abs() < 500);
        assert!(!allowed(Biome::BambooJungle));
        assert!(!allowed(Biome::SparseJungle));
        assert!(!allowed(Biome::BirchForest));
        for b in [
            Biome::Taiga,
            Biome::SnowyTaiga,
            Biome::OldGrowthPineTaiga,
            Biome::OldGrowthSpruceTaiga,
            Biome::OldGrowthBirchForest,
            Biome::Jungle,
        ] {
            assert!(allowed(b));
        }
    }
}
