//! Generation 3 ocean ruins on original text templates. Legacy layouts stay pinned.
use super::*;
use crate::world::{
    archaeology::{self, Table},
    jigsaw::{self, Palette},
};
use std::sync::OnceLock;
fn library() -> &'static jigsaw::Library {
    static LIB: OnceLock<jigsaw::Library> = OnceLock::new();
    LIB.get_or_init(|| jigsaw::Library::parse(include_str!("../jigsaw/ocean_ruins.txt")).expect("original ocean ruins"))
}
struct Materials {
    warm: bool,
    material: Block,
    integrity: f32,
}
impl Palette for Materials {
    fn role(&self, r: &str) -> Option<Block> {
        match r {
            "masonry" => Some(self.material),
            "sediment" => Some(if self.warm { Block::SAND } else { Block::GRAVEL }),
            _ => None,
        }
    }
    fn process(&self, b: Block, at: IVec3, _: &jigsaw::Placed) -> Option<Block> {
        (jigsaw::processor_random(at).next_float() <= self.integrity).then_some(b)
    }
    fn clear_above(&self) -> i32 {
        0
    }
}
/// `RandomSource.nextLong` of a legacy random.
pub(in crate::world) fn long(r: &mut JavaRandom) -> u64 {
    ((r.next_int() as i64) << 32).wrapping_add(r.next_int() as i64) as u64
}
pub(super) fn structure_seed(g: &Generator, centre: IVec2) -> u64 {
    let mut r = JavaRandom::new(g.seed as i64);
    let (a, b) = (long(&mut r), long(&mut r));
    (centre.x.div_euclid(16) as u64).wrapping_mul(a) ^ (centre.y.div_euclid(16) as u64).wrapping_mul(b) ^ g.seed
}
/// `Mth.getSeed(pos)`, the positional fork's seed.
pub(in crate::world) fn position_seed(at: IVec3) -> u64 {
    let s = i64::from(at.x.wrapping_mul(3_129_871)) ^ i64::from(at.z).wrapping_mul(116_129_781) ^ i64::from(at.y);
    (s.wrapping_mul(s).wrapping_mul(42_317_861).wrapping_add(s.wrapping_mul(11)) >> 16) as u64
}
fn range(r: &mut JavaRandom, lo: i32, hi: i32) -> i32 {
    lo + r.next_bounded(hi - lo + 1)
}
pub(in crate::world) fn warm(b: Biome) -> bool {
    matches!(b, Biome::WarmOcean | Biome::LukewarmOcean | Biome::DeepLukewarmOcean)
}
/// Complete layouts are baked before clipping; caps never depend on a chunk's
/// generation order, and surviving loot blocks retain their positional seeds.
pub(super) fn build(g: &Generator, centre: IVec2, seed: u64) -> Built {
    layout(g, centre, seed).0
}

/// [`build`], with the ruin sites it placed.
fn layout(g: &Generator, centre: IVec2, seed: u64) -> (Built, Vec<Site>) {
    let mut r = JavaRandom::new(seed as i64);
    let start = IVec2::new(centre.x.div_euclid(16), centre.y.div_euclid(16));
    let warm = start_is_warm(g, start);
    let rot = r.next_bounded(4) as u8;
    let big = r.next_float() <= 0.3;
    let mut result = Builder::new(IVec3::ZERO, IVec2::ONE, 0);
    let at = IVec3::new(centre.x - 8, 0, centre.y - 8);
    let mut sites = vec![piece(g, &mut result, at, rot, big, warm, &mut r)];
    if big && r.next_float() <= 0.9 {
        let rotated = jigsaw::rotate(IVec3::new(15, 0, 15), rot);
        let main = Bounds { min: at.min(at + rotated), max: at.max(at + rotated) };
        let home = main.min;
        let mut positions = vec![
            home + IVec3::new(-16 + range(&mut r, 1, 8), 0, 16 + range(&mut r, 1, 7)),
            home + IVec3::new(-16 + range(&mut r, 1, 8), 0, range(&mut r, 1, 7)),
            home + IVec3::new(-16 + range(&mut r, 1, 8), 0, -16 + range(&mut r, 4, 8)),
            home + IVec3::new(range(&mut r, 1, 7), 0, 16 + range(&mut r, 1, 7)),
            home + IVec3::new(range(&mut r, 1, 7), 0, -16 + range(&mut r, 4, 6)),
            home + IVec3::new(16 + range(&mut r, 1, 7), 0, 16 + range(&mut r, 3, 8)),
            home + IVec3::new(16 + range(&mut r, 1, 7), 0, range(&mut r, 1, 7)),
            home + IVec3::new(16 + range(&mut r, 1, 7), 0, -16 + range(&mut r, 4, 8)),
        ];
        for _ in 0..range(&mut r, 4, 8) {
            let i = r.next_bounded(positions.len() as i32) as usize;
            let p = positions.remove(i);
            let rot = r.next_bounded(4) as u8;
            let end = p + jigsaw::rotate(IVec3::new(5, 0, 6), rot);
            if !main.intersects(&Bounds { min: p.min(end), max: p.max(end) }) {
                sites.push(piece(g, &mut result, p, rot, false, warm, &mut r));
            }
        }
    }
    if g.generation >= super::super::terrain::Generation::V7 {
        java_chests_and_drowned(g, &mut result, &sites, warm);
    }
    (result.finish(Kind::OceanRuin, 6), sites)
}

/// Whether the ruin starting in chunk `start` is a warm one. Generation 7
/// reads the noise biome at the start chunk's middle block at the
/// `OCEAN_FLOOR_WG` height, where `isValidBiome` checks its stub (only one
/// of `ocean_ruin_cold` and `ocean_ruin_warm` can pass there, so Java's
/// weighted order between them always settles on that one); earlier
/// generations read the column's surface biome.
pub(super) fn start_is_warm(g: &Generator, start: IVec2) -> bool {
    let c = start * 16 + IVec2::splat(8);
    if g.generation >= super::super::terrain::Generation::V7 || g.explicit_biomes().is_some() {
        warm(super::scattered::stub_biome(g, start, g.column(c.x, c.y).height))
    } else {
        warm(g.column(c.x, c.y).biome)
    }
}

/// Generation 7's `isValidBiome` for either ruin at its stub.
pub(super) fn valid_v7(g: &Generator, start: IVec2) -> bool {
    let c = start * 16 + IVec2::splat(8);
    Kind::OceanRuin.allowed(super::scattered::stub_biome(g, start, g.column(c.x, c.y).height))
}
/// Java's footprint lowering rule, sampling pristine terrain rather than
/// previously painted structures or partially generated neighbouring chunks.
fn height(g: &Generator, placed: &jigsaw::Placed) -> i32 {
    let initial = g.column(placed.origin.x, placed.origin.z).height + 1;
    let mut min = 512;
    let mut deep = 0;
    let (mut columns, mut nodes) = (FxHashMap::default(), Default::default());
    for z in placed.bounds.min.z..=placed.bounds.max.z {
        for x in placed.bounds.min.x..=placed.bounds.max.x {
            let mut y = initial - 1;
            while y > super::super::chunk::WORLD_MIN_Y + 1 {
                let b = g.natural_block(IVec3::new(x, y, z), &mut columns, &mut nodes);
                if b != Block::AIR
                    && !b.is_water()
                    && b != Block::ICE
                    && b != super::super::gadgets::PACKED_ICE
                    && b != ob::BLUE_ICE
                {
                    break;
                }
                y -= 1;
            }
            min = min.min(y);
            deep += i32::from(y < initial - 3);
        }
    }
    let width = placed.bounds.max.x - placed.bounds.min.x;
    if initial - 1 - min > 2 && deep > width - 2 { min + 1 } else { initial }
}
/// One ruin at `at`; returns its box and its chest's cell.
fn piece(g: &Generator, out: &mut Builder, at: IVec3, rot: u8, big: bool, warm: bool, r: &mut JavaRandom) -> Site {
    let variant = r.next_bounded(if big { 4 } else { 8 }) as usize;
    let name = format!("ocean/{}/{}", if big { "big" } else { "small" }, variant);
    let lib = library();
    let mut p = jigsaw::single(lib, &name, at, rot, 0);
    let y = height(g, &p);
    p = jigsaw::single(lib, &name, IVec3::new(at.x, y, at.z), rot, p.seed);
    let integrity = if big { 0.9 } else { 0.8 };
    let mut material =
        Materials { warm, material: if warm { Block::SANDSTONE } else { Block::STONE_BRICKS }, integrity };
    let mut cells = super::super::relics::bake(lib, std::slice::from_ref(&p), &material);
    // CappedProcessor shuffles the complete processed piece, changes at most
    // five matching sediment blocks, then attaches the archaeology loot.
    cells.sort_by_key(|(at, _)| {
        let local = jigsaw::rotate(*at - p.origin, (4 - rot) % 4);
        (local.y, local.x, local.z)
    });
    let mut order: Vec<_> = (0..cells.len()).collect();
    let mut world_random = JavaRandom::new(g.seed as i64);
    let mut cap = super::super::loot::LootRandom::new(long(&mut world_random) ^ position_seed(p.origin));
    super::super::loot::shuffle(&mut order, &mut cap);
    let soil = if warm { Block::SAND } else { Block::GRAVEL };
    let mut count = 0;
    for i in order {
        if cells[i].1 == soil {
            cells[i].1 = archaeology::state(!warm, 0);
            let pos = cells[i].0;
            out.features.push((
                pos,
                Feature::Archaeology(
                    long(&mut jigsaw::processor_random(pos)),
                    if warm { Table::Warm } else { Table::Cold },
                ),
            ));
            count += 1;
            if count == 5 {
                break;
            }
        }
    }
    for (at, b) in cells {
        out.blocks.insert(at, b);
    }
    if !warm {
        // Original cracked and mossy overlays use the same masonry motif;
        // sediment belongs only to the primary template, so it isn't replaced.
        for (block, integrity) in [(Block::CRACKED_STONE_BRICKS, 0.7), (Block::MOSSY_STONE_BRICKS, 0.5)] {
            material.material = block;
            material.integrity = integrity;
            for (at, b) in super::super::relics::bake(lib, std::slice::from_ref(&p), &material) {
                if b == block {
                    out.blocks.insert(at, b);
                }
            }
        }
    }
    let t = &lib.templates[p.template as usize];
    let cx = t.size.x / 2;
    let cz = t.size.z / 2;
    let chest = p.world(IVec3::new(cx, 1, cz));
    // `handleDataMarker`: a chest under water holds some.
    let wet = if g.is_flat() {
        g.natural_block(chest, &mut FxHashMap::default(), &mut Default::default()).is_water()
    } else {
        chest.y < SEA_LEVEL
    };
    out.blocks.insert(chest, Block::CHEST.with_facing(jigsaw::rotate_facing(Facing::South, rot)).with_water(wet));
    out.features.push((
        chest,
        Feature::TempleChest(
            hash3(chest.x, chest.y, chest.z, g.seed),
            if big { LootTable::RuinBig } else { LootTable::RuinSmall },
        ),
    ));
    let resident = p.world(IVec3::new(cx - 1, 1, cz));
    let sea = g.sea_level();
    out.blocks.insert(resident, if resident.y < sea { Block::WATER } else { Block::AIR });
    out.blocks.insert(resident + IVec3::Y, if resident.y + 1 < sea { Block::WATER } else { Block::AIR });
    out.residents.push((crate::entity::MobKind::Drowned, resident));
    let (chests, drowned) = java_markers(warm, big, variant);
    Site { bounds: p.bounds, chest, resident, chests, drowned }
}

/// The `chest` and `drowned` data markers of the Java pieces a ruin site
/// is, read from the 26.3 jar's `underwater_ruin` templates: a warm site is
/// one template (`warm_1`..`warm_8`, `big_warm_4`..`big_warm_7`); a cold
/// site is a brick template with its cracked and mossy overlays, whose
/// chest markers all mark the site's one chest (`mossy_1` has none).
fn java_markers(warm: bool, big: bool, variant: usize) -> (usize, usize) {
    const WARM_DROWNED: [usize; 8] = [0, 2, 1, 1, 1, 0, 0, 1];
    const BIG_WARM_DROWNED: [usize; 4] = [2, 4, 2, 2];
    const COLD_CHESTS: [usize; 8] = [2, 3, 3, 3, 3, 3, 3, 3];
    const COLD_DROWNED: [usize; 8] = [1, 2, 0, 2, 1, 5, 2, 2];
    const BIG_COLD_DROWNED: [usize; 4] = [4, 5, 6, 5];
    match (warm, big) {
        (true, false) => (1, WARM_DROWNED[variant]),
        (true, true) => (1, BIG_WARM_DROWNED[variant]),
        (false, false) => (COLD_CHESTS[variant], COLD_DROWNED[variant]),
        (false, true) => (3, BIG_COLD_DROWNED[variant]),
    }
}

/// A placed ruin: its box, chest and drowned marker.
struct Site {
    bounds: Bounds,
    chest: IVec3,
    resident: IVec3,
    /// Java's chest markers for the site's chest, over its pieces.
    chests: usize,
    /// Java's drowned markers over the site's pieces.
    drowned: usize,
}

/// The 16 × 16 chunks a box crosses.
fn chunks16(b: &Bounds) -> impl Iterator<Item = IVec2> {
    let (x0, x1, z0, z1) =
        (b.min.x.div_euclid(16), b.max.x.div_euclid(16), b.min.z.div_euclid(16), b.max.z.div_euclid(16));
    (z0..=z1).flat_map(move |z| (x0..=x1).map(move |x| IVec2::new(x, z)))
}

/// R8 (GEN-05e): generation 7 rolls a ruin's chest seed as Java does.
/// `TemplateStructurePiece.postProcess` handles every data marker of every
/// piece crossing the decorating chunk, and each `chest` marker sets the
/// chest's loot seed with `random.nextLong()` from that chunk's decoration
/// random, in piece order (`ocean_ruin_warm` or `ocean_ruin_cold`'s index
/// among `surface_structures`). A chest whose ruin crosses chunks is set
/// again by each, so Java keeps the last chunk's draw, which depends on
/// the order chunks generate in; VoxelCraft keeps its own chunk's. A
/// `drowned` marker spawns a drowned in every chunk the piece crosses.
fn java_chests_and_drowned(g: &Generator, out: &mut Builder, sites: &[Site], warm: bool) {
    let index = if warm { super::scattered::OCEAN_RUIN_WARM_INDEX } else { super::scattered::OCEAN_RUIN_COLD_INDEX };
    let meets = |b: &Bounds, c: IVec2| {
        b.min.x.div_euclid(16) <= c.x
            && c.x <= b.max.x.div_euclid(16)
            && b.min.z.div_euclid(16) <= c.y
            && c.y <= b.max.z.div_euclid(16)
    };
    for (i, site) in sites.iter().enumerate() {
        let chunk = IVec2::new(site.chest.x.div_euclid(16), site.chest.z.div_euclid(16));
        let mut r = super::scattered::decoration(g, chunk, index);
        let before: usize = sites[..i].iter().filter(|s| meets(&s.bounds, chunk)).map(|s| s.chests).sum();
        for _ in 0..before + site.chests - 1 {
            let _ = r.next_long();
        }
        let seed = r.next_long() as u64;
        for (at, f) in &mut out.features {
            if *at == site.chest
                && let Feature::TempleChest(s, _) = f
            {
                *s = seed;
            }
        }
        // Java's drowned markers each spawn one in every chunk the piece
        // crosses; the original template has one marker cell for them all.
        let drowned = chunks16(&site.bounds).count() * site.drowned;
        let at = out.residents.iter().position(|&(k, p)| k == crate::entity::MobKind::Drowned && p == site.resident);
        if let Some(i) = at {
            out.residents.remove(i);
        }
        for _ in 0..drowned {
            out.residents.push((crate::entity::MobKind::Drowned, site.resident));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{World, chunk::chunk_of, terrain::Generation};
    #[test]
    fn variants_caps_chests_residents_and_rebuilds_are_deterministic() {
        let g = Generator::with_generation(12345, Dimension::Overworld, Generation::V3);
        let at = g.temples.nearest(&g, Kind::OceanRuin, IVec2::ZERO, 6400).unwrap();
        let centre = IVec2::new(at.x, at.z);
        let mut small = false;
        let mut cluster = false;
        for seed in 0..24 {
            let a = build(&g, centre, seed);
            let b = build(&g, centre, seed);
            assert_eq!(a.blocks, b.blocks);
            assert_eq!(a.features, b.features);
            let chests = a.features.iter().filter(|(_, f)| matches!(f, Feature::TempleChest(..))).count();
            small |= chests == 1;
            cluster |= chests >= 4;
            let archaeology = a.features.iter().filter(|(_, f)| matches!(f, Feature::Archaeology(..))).count();
            assert!(archaeology > 0 && archaeology <= chests * 5);
            for (kind, p) in &a.residents {
                assert_eq!(*kind, crate::entity::MobKind::Drowned);
                assert!(a.blocks.iter().find(|(at, _)| at == p).is_some_and(|(_, b)| !b.is_solid()));
            }
        }
        assert!(small && cluster);
        let data = g.generate(chunk_of(at));
        assert_ne!(data.uniform(), Some(Block::AIR));
    }
    /// R8 (GEN-05e): generation 7 ruins choose warm or cold by the noise
    /// biome at the stub, and their chests take the decoration random's
    /// draws (one per Java piece, in piece order, from the chest's chunk);
    /// generation 6 keeps its seeds.
    #[test]
    fn generation_7_ruins_draw_chest_seeds_from_the_decoration_random() {
        let g = Generator::with_generation(12345, Dimension::Overworld, Generation::V7);
        let old = Generator::with_generation(12345, Dimension::Overworld, Generation::V6);
        let mut checked = 0;
        for rz in -3..=3 {
            for rx in -3..=3 {
                let start = g.temples.start_chunk(Kind::OceanRuin, IVec2::new(rx, rz));
                if !g.temples.generates(&g, Kind::OceanRuin, start) {
                    continue;
                }
                let centre = start * 16 + IVec2::splat(8);
                let c = g.column(centre.x, centre.y);
                let warm = start_is_warm(&g, start);
                assert_eq!(warm, super::warm(crate::world::temples::scattered::stub_biome(&g, start, c.height)));
                let seed = structure_seed(&g, centre);
                let (new, sites) = layout(&g, centre, seed);
                let legacy = build(&old, centre, seed);
                let index = if warm {
                    crate::world::temples::scattered::OCEAN_RUIN_WARM_INDEX
                } else {
                    crate::world::temples::scattered::OCEAN_RUIN_COLD_INDEX
                };
                let chests: Vec<_> =
                    new.features.iter().filter(|(_, f)| matches!(f, Feature::TempleChest(..))).collect();
                // The main ruin's chest: its own chunk's draws, after the
                // markers of the Java pieces before its last one.
                let &(at, Feature::TempleChest(s, _)) = chests[0] else { unreachable!() };
                let chunk = IVec2::new(at.x.div_euclid(16), at.z.div_euclid(16));
                let mut r = crate::world::temples::scattered::decoration(&g, chunk, index);
                for _ in 0..sites[0].chests - 1 {
                    let _ = r.next_long();
                }
                assert_eq!(s, r.next_long() as u64, "ruin at {start}");
                let drowned: usize = sites.iter().map(|s| chunks16(&s.bounds).count() * s.drowned).sum();
                assert_eq!(new.residents.len(), drowned, "Java's drowned markers, once per chunk crossed");
                assert_eq!(legacy.residents.len(), chests.len(), "generation 6 keeps one drowned a ruin");
                let legacy_chests: Vec<_> =
                    legacy.features.iter().filter(|(_, f)| matches!(f, Feature::TempleChest(..))).collect();
                assert_ne!(legacy_chests, chests);
                checked += 1;
            }
        }
        assert!(checked > 0, "no generation 7 ocean ruin near the origin");
    }

    #[test]
    fn generated_chests_stay_looted_and_sediment_keeps_loot_after_reload() {
        let g = Arc::new(Generator::with_generation(12345, Dimension::Overworld, Generation::V3));
        let at = g.temples.nearest(&g, Kind::OceanRuin, IVec2::ZERO, 6400).unwrap();
        let mut w = World::new_headless(g.clone(), Default::default(), 2);
        let c = chunk_of(at);
        let mut found = false;
        for dz in -2..=2 {
            for dx in -2..=2 {
                let p = c + IVec3::new(dx, 0, dz);
                w.insert_chunk(p, Arc::new(g.generate(p)), false);
                found |= g.structure_features(p).iter().any(|(_, f)| matches!(f, Feature::Archaeology(..)));
            }
        }
        assert!(found);
        let Some((&pos, _)) = w.chests.iter().next() else {
            panic!("ruin chest");
        };
        w.chests.insert(pos, Chest::default());
        let saved = w.chests_to_string();
        let archaeology = w.archaeology_to_string();
        let mut loaded = World::new_headless(g.clone(), Default::default(), 2);
        loaded.load_chests(&saved);
        loaded.load_archaeology(&archaeology);
        let p = chunk_of(pos);
        loaded.insert_chunk(p, Arc::new(g.generate(p)), false);
        assert_eq!(loaded.chests[&pos], Chest::default());
        assert_eq!(loaded.archaeology_to_string(), archaeology);
    }
}
