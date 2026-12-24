//! v1.0 second gap round R8 (GEN-05d): generation 7's desert pyramids,
//! jungle temples, swamp huts and igloos by Java 26.3's rules (read from
//! the 26.3 server jar: `SinglePieceStructure`, `SwampHutStructure`,
//! `IglooStructure`, `ScatteredFeaturePiece`, `DesertPyramidPiece`,
//! `JungleTemplePiece`, `SwampHutPiece`, `IglooPieces`,
//! `ChunkGenerator.applyBiomeDecoration`).
//!
//! - Placement: the start chunk's middle block (8, 8) at the
//!   `WORLD_SURFACE_WG` height gives the biome (`isValidBiome`, the noise
//!   biome of that quart); pyramids and temples also need the lowest of
//!   their box's four corner heights at sea level or above
//!   (`SinglePieceStructure.findGenerationPoint`).
//! - Layout random: `setLargeFeatureSeed` over the start chunk, so the
//!   orientation (`getRandomHorizontalDirection`), an igloo's rotation,
//!   basement and depth are Java's draws.
//! - Boxes start at the start chunk's lowest corner.
//! - Heights: temples and huts stand on `updateAverageGroundHeight`'s mean
//!   `MOTION_BLOCKING_NO_LEAVES` height. Java averages the part of the box
//!   inside the chunk being decorated and keeps the first chunk's answer;
//!   both pieces lie inside their start chunk (12 × 15 and 7 × 9 from its
//!   corner), so that part is the whole footprint and no other chunk
//!   decorates them: Java's height, whatever the order. Pyramids stand on
//!   `updateHeightPositionToLowestGroundHeight`'s lowest height over the
//!   whole box, less the `nextInt(3)` every chunk's `postProcess` draws; the
//!   first chunk to decorate fixes it, which VoxelCraft takes to be the
//!   start chunk (generation must not depend on the order chunks generate
//!   in). Igloos read `WORLD_SURFACE_WG` at the entrance column.
//! - Decoration random: each chunk's `postProcess` draws from that chunk's
//!   `WorldgenRandom` (`setDecorationSeed`, then `setFeatureSeed` with the
//!   structure's index among `surface_structures`): the jungle temple's
//!   moss and its dispenser and chest loot seeds, and a pyramid's chest
//!   seeds, each from the chunk the container lies in, after the draws
//!   that chunk makes before it.
//! - The pyramid's cellar draws from `WorldGenRegion.getRandom()`
//!   (`worldgen_region_random` at the decorating chunk's corner): its
//!   stair variant and collapsed roof, here from each chunk's region random
//!   as a structure placed in it would first draw it.
//!
//! The heights read VoxelCraft's base terrain (FE-01) before vegetation,
//! as Java's surface structures run before its vegetal decoration step.

use super::*;
use crate::world::archaeology;
use crate::world::java_pieces;
use crate::world::stone_blocks as sb;
use crate::world::terrain::Generation;
use crate::world::worldgen_random::{SURFACE_STRUCTURES, WorldgenRandom};

/// Structure indices among `surface_structures` (the registry's order,
/// structure ids sorted), which seed their decoration random. (The swamp
/// hut, 38, draws nothing.)
pub(in crate::world) const DESERT_PYRAMID_INDEX: i32 = 19;
pub(in crate::world) const IGLOO_INDEX: i32 = 21;
pub(in crate::world) const JUNGLE_PYRAMID_INDEX: i32 = 22;
pub(in crate::world) const OCEAN_RUIN_COLD_INDEX: i32 = 25;
pub(in crate::world) const OCEAN_RUIN_WARM_INDEX: i32 = 26;

/// Whether generation 7's ports build `kind` here.
pub(super) fn handles(g: &Generator, kind: Kind) -> bool {
    g.generation >= Generation::V7
        && matches!(kind, Kind::DesertPyramid | Kind::JungleTemple | Kind::SwampHut | Kind::Igloo)
}

/// `WORLD_SURFACE_WG`'s first occupied height: the top block, water included.
pub(in crate::world) fn surface_wg(g: &Generator, x: i32, z: i32) -> i32 {
    g.column(x, z).height.max(g.sea_surface())
}

/// `MOTION_BLOCKING_NO_LEAVES` as `getHeight` gives it (the first free y),
/// before vegetation; water counts.
fn motion_blocking(g: &Generator, x: i32, z: i32) -> i32 {
    surface_wg(g, x, z) + 1
}

/// `GenerationContext.isValidBiome` for a stub at height `y` over the start
/// chunk's middle block: the noise biome of that quart.
pub(in crate::world) fn stub_biome(g: &Generator, start: IVec2, y: i32) -> Biome {
    let c = start * 16 + IVec2::splat(8);
    g.structure_biome(IVec3::new(c.x, y.div_euclid(4) * 4, c.y))
}

/// `Structure.getLowestY` from the start chunk's corner: the lowest of the
/// four corner columns of an unturned `width` by `depth` box, its far
/// corners one past the box as Java's are.
fn lowest_corner(g: &Generator, corner: IVec2, width: i32, depth: i32) -> i32 {
    [(0, 0), (0, depth), (width, 0), (width, depth)]
        .into_iter()
        .map(|(dx, dz)| surface_wg(g, corner.x + dx, corner.y + dz))
        .min()
        .unwrap()
}

/// `findValidGenerationPoint` for the four structures.
pub(super) fn valid(g: &Generator, kind: Kind, start: IVec2) -> bool {
    let corner = start * 16;
    let fits = match kind {
        Kind::DesertPyramid => lowest_corner(g, corner, 21, 21) >= g.sea_level(),
        Kind::JungleTemple => lowest_corner(g, corner, 12, 15) >= g.sea_level(),
        _ => true,
    };
    let c = corner + IVec2::splat(8);
    fits && kind.allowed(stub_biome(g, start, surface_wg(g, c.x, c.y)))
}

/// The random a structure at `index` draws from while the chunk `chunk`
/// (16 × 16) decorates.
pub(in crate::world) fn decoration(g: &Generator, chunk: IVec2, index: i32) -> WorldgenRandom {
    WorldgenRandom::structure(g.seed, chunk.x * 16, chunk.y * 16, index, SURFACE_STRUCTURES)
}

/// The 16 × 16 chunk holding block `p`.
fn chunk16(p: IVec3) -> IVec2 {
    IVec2::new(p.x.div_euclid(16), p.z.div_euclid(16))
}

/// `WorldGenRegion.getRandom()` while the chunk `chunk` decorates:
/// `RandomState.getOrCreateRandomFactory("minecraft:worldgen_region_random")
/// .at(chunk.getWorldPosition())`, over the world's Xoroshiro factory.
pub(in crate::world) fn region_random(seed: u64, chunk: IVec2) -> crate::world::loot::Xoroshiro {
    use crate::world::loot::Xoroshiro;
    // `RandomSupport.mixStafford13`.
    let mix = |mut z: u64| {
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    };
    // `new XoroshiroRandomSource(seed).forkPositional()`
    // (`upgradeSeedTo128bit`, then two longs).
    let lo = seed ^ 0x6a09_e667_f3bc_c909;
    let mut base = Xoroshiro::from_state(mix(lo), mix(lo.wrapping_add(0x9e37_79b9_7f4a_7c15)));
    let (lo, hi) = (base.next_long(), base.next_long());
    // `fromHashOf(name)`: the name's MD5 against the factory's seed.
    let (a, b) = crate::world::loot::md5_longs("minecraft:worldgen_region_random");
    let mut named = Xoroshiro::from_state(a ^ lo, b ^ hi);
    // `.forkPositional().at(x, 0, z)`.
    let (plo, phi) = (named.next_long(), named.next_long());
    let at = crate::world::potent_sulfur::mth_seed(IVec3::new(chunk.x * 16, 0, chunk.y * 16));
    Xoroshiro::from_state(at as u64 ^ plo, phi)
}

/// Builds the generation 7 structure of `kind` starting in chunk `start`.
pub(super) fn build(g: &Generator, kind: Kind, start: IVec2) -> Built {
    let mut random = java_pieces::large_feature_random(g.seed, start);
    match kind {
        Kind::DesertPyramid => desert_pyramid(g, start, java_pieces::random_horizontal(&mut random)),
        Kind::JungleTemple => {
            let orient = java_pieces::random_horizontal(&mut random);
            let corner = start * 16;
            let y = average_ground(g, corner, orient, 12, 15);
            let b = Builder::scattered(IVec3::new(corner.x, y, corner.y), orient, 12, 15);
            let mut rng = decoration(g, start, JUNGLE_PYRAMID_INDEX);
            jungle_temple_piece(b, 0, &mut rng, sb::CHISELED_STONE_BRICKS)
        }
        Kind::SwampHut => swamp_hut(g, start, java_pieces::random_horizontal(&mut random)),
        Kind::Igloo => {
            // `Rotation.getRandom`, then `IglooPieces.addPieces`.
            let rot = random.next_bounded(4) as u8;
            let depth = (java_pieces::next_double(&mut random) < 0.5).then(|| random.next_bounded(8) + 4);
            igloo(g, start, rot, depth)
        }
        _ => unreachable!("{kind:?} is not a scattered structure"),
    }
}

/// `updateAverageGroundHeight` for a piece `width` by `depth` from the start
/// chunk's corner: the box lies inside the start chunk, so the chunk's part
/// is the whole footprint.
fn average_ground(g: &Generator, corner: IVec2, orient: Facing, width: i32, depth: i32) -> i32 {
    let (dx, dz) = if matches!(orient, Facing::North | Facing::South) { (width, depth) } else { (depth, width) };
    debug_assert!(dx <= 16 && dz <= 16, "the piece leaves its start chunk");
    let (mut total, mut count) = (0, 0);
    for z in corner.y..corner.y + dz {
        for x in corner.x..corner.x + dx {
            total += motion_blocking(g, x, z);
            count += 1;
        }
    }
    total / count
}

impl Builder {
    /// `StructurePiece.generateBox(..., edge, fill, skipAir)`: `edge` on the
    /// box's faces, `fill` inside, in Java's y, x, z order; with `skip_air`,
    /// cells already air stay as they are (cells the piece hasn't written
    /// count as ground).
    #[allow(clippy::too_many_arguments)]
    fn java_box(&mut self, [x0, y0, z0, x1, y1, z1]: [i32; 6], edge: Block, fill: Block, skip_air: bool) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    if skip_air && self.blocks.get(&self.world(x, y, z)) == Some(&Block::AIR) {
                        continue;
                    }
                    let on_edge = y == y0 || y == y1 || x == x0 || x == x1 || z == z0 || z == z1;
                    self.set(x, y, z, if on_edge { edge } else { fill });
                }
            }
        }
    }

    /// The stairs named `name` with Java's local `FACING` `f` (the engine's
    /// facing is the opposite side), turned with the piece.
    fn java_stairs(&self, name: &str, f: Facing) -> Block {
        let stairs = Block::from_name(name).unwrap_or_else(|| panic!("no block {name}"));
        stairs.with_facing(self.turn(f).opposite())
    }
}

/// `DesertPyramidPiece.postProcess` (26.3) for a pyramid whose box starts
/// at the start chunk's corner, facing `orient`.
fn desert_pyramid(g: &Generator, start: IVec2, orient: Facing) -> Built {
    use Facing::{East, North, South, West};
    const W: i32 = 21;
    const D: i32 = 21;
    let corner = start * 16;
    // `updateHeightPositionToLowestGroundHeight(level, -random.nextInt(3))`:
    // the box's lowest ground, sunk by the first decorating chunk's draw.
    let mut lowest = i32::MAX;
    for z in corner.y..corner.y + D {
        for x in corner.x..corner.x + W {
            lowest = lowest.min(motion_blocking(g, x, z));
        }
    }
    let sink = decoration(g, start, DESERT_PYRAMID_INDEX).next_int(3);
    let mut b = Builder::scattered(IVec3::new(corner.x, lowest - sink, corner.y), orient, W, D);
    let (sandstone, cut, chiseled) = (Block::SANDSTONE, sb::CUT_SANDSTONE, sb::CHISELED_SANDSTONE);
    let air = Block::AIR;
    let orange = Block::stained_terracotta(DyeColor::Orange);
    let blue = Block::stained_terracotta(DyeColor::Blue);
    let stairs = |b: &Builder, f: Facing| b.java_stairs("sandstone stairs", f);

    b.java_box([0, -4, 0, W - 1, 0, D - 1], sandstone, sandstone, false);
    for pos in 1..=9 {
        b.java_box([pos, pos, pos, W - 1 - pos, pos, D - 1 - pos], sandstone, sandstone, false);
        b.java_box([pos + 1, pos, pos + 1, W - 2 - pos, pos, D - 2 - pos], air, air, false);
    }
    for x in 0..W {
        for z in 0..D {
            b.foundation(g, x, -5, z, sandstone, 384);
        }
    }
    b.java_box([0, 0, 0, 4, 9, 4], sandstone, air, false);
    b.java_box([1, 10, 1, 3, 10, 3], sandstone, sandstone, false);
    for (x, z, f) in [(2, 0, North), (2, 4, South), (0, 2, East), (4, 2, West)] {
        let s = stairs(&b, f);
        b.set(x, 10, z, s);
    }
    b.java_box([W - 5, 0, 0, W - 1, 9, 4], sandstone, air, false);
    b.java_box([W - 4, 10, 1, W - 2, 10, 3], sandstone, sandstone, false);
    for (x, z, f) in [(W - 3, 0, North), (W - 3, 4, South), (W - 5, 2, East), (W - 1, 2, West)] {
        let s = stairs(&b, f);
        b.set(x, 10, z, s);
    }
    b.java_box([8, 0, 0, 12, 4, 4], sandstone, air, false);
    b.java_box([9, 1, 0, 11, 3, 4], air, air, false);
    for (x, y) in [(9, 1), (9, 2), (9, 3), (10, 3), (11, 3), (11, 2), (11, 1)] {
        b.set(x, y, 1, cut);
    }
    b.java_box([4, 1, 1, 8, 3, 3], sandstone, air, false);
    b.java_box([4, 1, 2, 8, 2, 2], air, air, false);
    b.java_box([12, 1, 1, 16, 3, 3], sandstone, air, false);
    b.java_box([12, 1, 2, 16, 2, 2], air, air, false);
    b.java_box([5, 4, 5, W - 6, 4, D - 6], sandstone, sandstone, false);
    b.java_box([9, 4, 9, 11, 4, 11], air, air, false);
    for (x, z) in [(8, 8), (12, 8), (8, 12), (12, 12)] {
        b.java_box([x, 1, z, x, 3, z], cut, cut, false);
    }
    b.java_box([1, 1, 5, 4, 4, 11], sandstone, sandstone, false);
    b.java_box([W - 5, 1, 5, W - 2, 4, 11], sandstone, sandstone, false);
    b.java_box([6, 7, 9, 6, 7, 11], sandstone, sandstone, false);
    b.java_box([W - 7, 7, 9, W - 7, 7, 11], sandstone, sandstone, false);
    b.java_box([5, 5, 9, 5, 7, 11], cut, cut, false);
    b.java_box([W - 6, 5, 9, W - 6, 7, 11], cut, cut, false);
    for (x, y) in [(5, 5), (5, 6), (6, 6), (W - 6, 5), (W - 6, 6), (W - 7, 6)] {
        b.set(x, y, 10, air);
    }
    b.java_box([2, 4, 4, 2, 6, 4], air, air, false);
    b.java_box([W - 3, 4, 4, W - 3, 6, 4], air, air, false);
    for (x, y, z) in [(2, 4, 5), (2, 3, 4), (W - 3, 4, 5), (W - 3, 3, 4)] {
        let s = stairs(&b, North);
        b.set(x, y, z, s);
    }
    b.java_box([1, 1, 3, 2, 2, 3], sandstone, sandstone, false);
    b.java_box([W - 3, 1, 3, W - 2, 2, 3], sandstone, sandstone, false);
    b.set(1, 1, 2, sandstone);
    b.set(W - 2, 1, 2, sandstone);
    let slab = Block::from_name("sandstone slab").expect("sandstone slab");
    b.set(1, 2, 2, slab);
    b.set(W - 2, 2, 2, slab);
    let s = stairs(&b, West);
    b.set(2, 1, 2, s);
    let s = stairs(&b, East);
    b.set(W - 3, 1, 2, s);
    b.java_box([4, 3, 5, 4, 3, 17], sandstone, sandstone, false);
    b.java_box([W - 5, 3, 5, W - 5, 3, 17], sandstone, sandstone, false);
    b.java_box([3, 1, 5, 4, 2, 16], air, air, false);
    b.java_box([W - 6, 1, 5, W - 5, 2, 16], air, air, false);
    for z in (5..=17).step_by(2) {
        b.set(4, 1, z, cut);
        b.set(4, 2, z, chiseled);
        b.set(W - 5, 1, z, cut);
        b.set(W - 5, 2, z, chiseled);
    }
    for (x, z) in [(10, 7), (10, 8), (9, 9), (11, 9), (8, 10), (12, 10), (7, 10), (13, 10), (9, 11), (11, 11)] {
        b.set(x, 0, z, orange);
    }
    b.set(10, 0, 12, orange);
    b.set(10, 0, 13, orange);
    b.set(10, 0, 10, blue);
    // The two front towers' banded sides, then their fronts.
    let band = [
        [cut, orange, cut],
        [cut, orange, cut],
        [orange, chiseled, orange],
        [cut, orange, cut],
        [orange, chiseled, orange],
        [orange, orange, orange],
        [cut, cut, cut],
    ];
    for x in [0, W - 1] {
        for (i, row) in band.iter().enumerate() {
            for (k, &block) in row.iter().enumerate() {
                b.set(x, 2 + i as i32, 1 + k as i32, block);
            }
        }
    }
    for x in [2, W - 3] {
        for (i, row) in band.iter().enumerate() {
            for (k, &block) in row.iter().enumerate() {
                b.set(x - 1 + k as i32, 2 + i as i32, 0, block);
            }
        }
    }
    b.java_box([8, 4, 0, 12, 6, 0], cut, cut, false);
    b.set(8, 6, 0, air);
    b.set(12, 6, 0, air);
    b.set(9, 5, 0, orange);
    b.set(10, 5, 0, chiseled);
    b.set(11, 5, 0, orange);
    // The treasure room: a shaft to a TNT-trapped floor and four chests.
    b.java_box([8, -14, 8, 12, -11, 12], cut, cut, false);
    b.java_box([8, -10, 8, 12, -10, 12], chiseled, chiseled, false);
    b.java_box([8, -9, 8, 12, -9, 12], cut, cut, false);
    b.java_box([8, -8, 8, 12, -1, 12], sandstone, sandstone, false);
    b.java_box([9, -11, 9, 11, -1, 11], air, air, false);
    b.set(10, -11, 10, super::super::redstone_blocks::STONE_PLATE);
    b.java_box([9, -13, 9, 11, -13, 11], Block::TNT, air, false);
    for (dx, dz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
        let (x, z) = (10 + 2 * dx, 10 + 2 * dz);
        b.set(x, -11, z, air);
        b.set(x, -10, z, air);
        b.set(x + dx, -10, z + dz, chiseled);
        b.set(x + dx, -11, z + dz, cut);
    }
    // `Direction.Plane.HORIZONTAL`: each chest draws its loot seed from the
    // chunk it lies in, after that chunk's `nextInt(3)` and the chests
    // before it in the same chunk.
    let chests: Vec<IVec3> =
        [(0, -1), (1, 0), (0, 1), (-1, 0)].iter().map(|&(dx, dz)| IVec3::new(10 + 2 * dx, -11, 10 + 2 * dz)).collect();
    let worlds: Vec<IVec3> = chests.iter().map(|c| b.world(c.x, c.y, c.z)).collect();
    for (i, c) in chests.iter().enumerate() {
        let chunk = chunk16(worlds[i]);
        let mut rng = decoration(g, chunk, DESERT_PYRAMID_INDEX);
        let _ = rng.next_int(3);
        for earlier in &worlds[..i] {
            if chunk16(*earlier) == chunk {
                let _ = rng.next_long();
            }
        }
        let seed = rng.next_long() as u64;
        b.java_chest(c.x, c.y, c.z, 0, Some(seed), LootTable::DesertPyramid);
    }
    desert_cellar(g, &mut b);
    b.finish(Kind::DesertPyramid, 0)
}

/// `DesertPyramidPiece.addCellar` (stairs and room round (16, -4, 13)) and
/// what `DesertPyramidStructure.afterPlace` leaves of its sand.
fn desert_cellar(g: &Generator, b: &mut Builder) {
    use crate::world::loot::Random;
    let (sand, sandstone, cut, chiseled) = (Block::SAND, Block::SANDSTONE, sb::CUT_SANDSTONE, sb::CHISELED_SANDSTONE);
    let orange = Block::stained_terracotta(DyeColor::Orange);
    let blue = Block::stained_terracotta(DyeColor::Blue);
    let (x, y, z) = (16, -4, 13);
    // Each block's chunk's region random: its stair variant (`nextBoolean`)
    // and then the collapsed roof's 25 floats.
    let region = |b: &Builder, lx: i32, ly: i32, lz: i32| region_random(g.seed, chunk16(b.world(lx, ly, lz)));
    let west = b.java_stairs("sandstone stairs", Facing::West);
    for (sx, sy) in [(13, -1), (14, -2), (15, -3)] {
        b.set(sx, sy, 17, west);
    }
    for dx in -4..=0 {
        b.set(x + dx, y + 4, z + 4, sand);
    }
    b.set(x - 2, y + 3, z + 4, sand);
    let variant = region(b, x - 1, y + 3, z + 4).boolean();
    b.set(x - 1, y + 3, z + 4, if variant { sand } else { sandstone });
    let variant = region(b, x, y + 3, z + 4).boolean();
    b.set(x, y + 3, z + 4, if !variant { sand } else { sandstone });
    b.set(x - 1, y + 2, z + 4, sand);
    b.set(x, y + 2, z + 4, sandstone);
    b.set(x, y + 1, z + 4, sand);
    // `addCellarRoom`.
    for (yy, block) in [(y + 1, cut), (y + 2, chiseled), (-1, cut)] {
        b.java_box([x - 3, yy, z - 3, x - 3, yy, z + 2], block, block, true);
        b.java_box([x + 3, yy, z - 3, x + 3, yy, z + 2], block, block, true);
        b.java_box([x - 3, yy, z - 3, x + 3, yy, z - 2], block, block, true);
        b.java_box([x - 3, yy, z + 3, x + 3, yy, z + 3], block, block, true);
    }
    let mut potential = Vec::new();
    for sy in y + 1..=y + 3 {
        for sx in x - 2..=x + 2 {
            for sz in z - 2..=z + 2 {
                potential.push(b.world(sx, sy, sz));
            }
        }
    }
    // `placeCollapsedRoof`: 25 draws in x, z order from each chunk's random.
    let mut i = 0;
    for rx in x - 2..=x + 2 {
        for rz in z - 2..=z + 2 {
            let mut r = region(b, rx, y + 4, rz);
            let _ = r.boolean();
            for _ in 0..i {
                let _ = r.float();
            }
            let block = if r.float() < 0.33 { sandstone } else { sand };
            b.set(rx, y + 4, rz, block);
            i += 1;
        }
    }
    // `forkPositional().at(getWorldPos(x0, y0, z0))` of a legacy random
    // picks the collapsed roof's suspicious sand.
    let corner = b.world(x - 2, y + 4, z - 2);
    let mut world = JavaRandom::new(g.seed as i64);
    let mut roof = JavaRandom::new((ocean_ruins::long(&mut world) ^ ocean_ruins::position_seed(corner)) as i64);
    let rx = x - 2 + roof.next_bounded(5);
    let rz = z - 2 + roof.next_bounded(5);
    let roof = b.world(rx, y + 4, rz);
    b.set(x, y, z, blue);
    for (dx, dz) in [(1, -1), (1, 1), (-1, -1), (-1, 1), (2, 0), (-2, 0), (0, 2), (0, -2)] {
        b.set(x + dx, y, z + dz, orange);
    }
    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let (ex, ez) = (x + 3 * dx, z + 3 * dz);
        b.set(ex, y, ez, orange);
        potential.push(b.world(ex, y + 1, ez));
        potential.push(b.world(ex, y + 2, ez));
        if dz == 0 {
            b.set(x + 4 * dx, y + 1, z, cut);
            b.set(x + 4 * dx, y + 2, z, chiseled);
        }
    }
    b.set(x, y + 1, z - 4, cut);
    b.set(x, -2, z - 4, chiseled);
    // `afterPlace` turns every potential cell to sand and five to seven of
    // them, with the collapsed roof's, to suspicious sand (v1.4 Track 4,
    // generation 10; earlier generations keep them all plain sand).
    if g.generation < Generation::V10 {
        for p in potential.into_iter().chain([roof]) {
            b.blocks.insert(p, sand);
        }
        return;
    }
    // The set of cells, in `Vec3i.compareTo`'s order (y, z, x).
    potential.sort_unstable_by_key(|p| (p.y, p.z, p.x));
    potential.dedup();
    // `pieces.calculateBoundingBox().getCenter()`: the 21 × 15 × 21 piece.
    let corner = b.world(0, 0, 0).min(b.world(20, 0, 20));
    let buried = suspicious_cells(g.seed, corner + IVec3::new(10, 7, 10), potential.len());
    for &p in &potential {
        b.blocks.insert(p, sand);
    }
    for p in buried.into_iter().map(|i| potential[i]).chain([roof]) {
        b.blocks.insert(p, archaeology::SAND);
        let seed = crate::world::end_portal::block_pos_long(p) as u64;
        b.features.push((p, Feature::Archaeology(seed, archaeology::Table::DesertPyramid)));
    }
}

/// `DesertPyramidStructure.afterPlace`: which of the `count` potential cells
/// hold suspicious sand, five to seven of them, shuffled by the world seed's
/// positional random at the structure's `centre`.
fn suspicious_cells(seed: u64, centre: IVec3, count: usize) -> Vec<usize> {
    let mut world = JavaRandom::new(seed as i64);
    let fork = ocean_ruins::long(&mut world) ^ ocean_ruins::position_seed(centre);
    let mut rng = crate::world::loot::LootRandom::new(fork);
    let mut cells: Vec<usize> = (0..count).collect();
    crate::world::loot::shuffle(&mut cells, &mut rng);
    cells.truncate(5 + rng.below(3) as usize);
    cells
}

/// `SwampHutPiece.postProcess` (26.3): no random draws; its witch and cat
/// both stand at its (2, 2, 5).
fn swamp_hut(g: &Generator, start: IVec2, orient: Facing) -> Built {
    use Facing::{East, North, South, West};
    let corner = start * 16;
    let y = average_ground(g, corner, orient, 7, 9);
    let mut b = Builder::scattered(IVec3::new(corner.x, y, corner.y), orient, 7, 9);
    let planks = Block::SPRUCE_PLANKS;
    for bx in [
        [1, 1, 1, 5, 1, 7],
        [1, 4, 2, 5, 4, 7],
        [2, 1, 0, 4, 1, 0],
        [2, 2, 2, 3, 3, 2],
        [1, 2, 3, 1, 3, 6],
        [5, 2, 3, 5, 3, 6],
        [2, 2, 7, 4, 3, 7],
    ] {
        b.java_box(bx, planks, planks, false);
    }
    for (x, z) in [(1, 2), (5, 2), (1, 7), (5, 7)] {
        b.java_box([x, 0, z, x, 3, z], Block::LOG, Block::LOG, false);
    }
    b.set(2, 3, 2, Block::OAK_FENCE);
    b.set(3, 3, 7, Block::OAK_FENCE);
    for (x, z) in [(1, 4), (5, 4), (5, 5)] {
        b.set(x, 3, z, Block::AIR);
    }
    let pot = crate::world::utilities::potted(Block::RED_MUSHROOM).expect("potted red mushroom");
    b.set(1, 3, 5, pot);
    b.set(3, 2, 6, Block::CRAFTING_TABLE);
    b.set(4, 2, 6, crate::world::utilities::CAULDRON);
    b.set(1, 2, 1, Block::OAK_FENCE);
    b.set(5, 2, 1, Block::OAK_FENCE);
    let spruce = |b: &Builder, f: Facing| b.java_stairs("spruce stairs", f);
    let (n, e, w, s) = (spruce(&b, North), spruce(&b, East), spruce(&b, West), spruce(&b, South));
    b.java_box([0, 4, 1, 6, 4, 1], n, n, false);
    b.java_box([0, 4, 2, 0, 4, 7], e, e, false);
    b.java_box([6, 4, 2, 6, 4, 7], w, w, false);
    b.java_box([0, 4, 8, 6, 4, 8], s, s, false);
    // Java's corner stairs are its outer shapes; the engine shapes stairs
    // from their neighbours.
    for z in [2, 7] {
        for x in [1, 5] {
            b.foundation(g, x, -1, z, Block::LOG, 384);
        }
    }
    let home = b.world(2, 2, 5);
    b.residents.push((crate::entity::MobKind::Witch, home));
    b.residents.push((crate::entity::MobKind::Cat, home));
    // `swamp_hut.json`'s overrides use the piece's 7 × 7 × 9 box.
    let (a, c) = (b.world(0, 0, 0), b.world(6, 6, 8));
    let mut built = b.finish(Kind::SwampHut, 0);
    built.spawns = Bounds { min: a.min(c), max: a.max(c) };
    built
}

/// `IglooPieces` on VoxelCraft's own igloo (FE-02): Java's rotation,
/// basement and depth, the igloo turned in place at the start chunk's
/// corner, standing on `WORLD_SURFACE_WG` at its entrance column, its
/// chest's loot seed drawn from the start chunk's decoration random (the
/// laboratory's chest draws once as it is placed and again for its data
/// marker; the igloo lies inside its start chunk).
fn igloo(g: &Generator, start: IVec2, rot: u8, depth: Option<i32>) -> Built {
    let corner = start * 16;
    let probe = Builder::new(IVec3::new(corner.x, 0, corner.y), IVec2::new(9, 9), rot);
    let entrance = probe.world(4, 0, 0);
    let ground = surface_wg(g, entrance.x, entrance.z);
    let mut rng = decoration(g, start, IGLOO_INDEX);
    let chest = depth.map(|_| {
        let _ = rng.next_long();
        rng.next_long() as u64
    });
    // The original laboratory is 12 blocks down; Java's is `depth * 3`.
    let drop = depth.map(|d| (d - 4) * 3);
    super::igloo_at(g, IVec3::new(corner.x, ground + 1, corner.y), rot, drop, 0, chest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::MobKind;

    fn generator(seed: u64) -> Generator {
        Generator::with_generation(seed, Dimension::Overworld, Generation::V7)
    }

    /// Generation 7 starts of `kind` in the placement regions near the
    /// origin, with their start chunks.
    fn starts(g: &Generator, kind: Kind, wanted: usize) -> Vec<(IVec2, Arc<Built>)> {
        let mut out = Vec::new();
        'search: for r in 0i32..12 {
            for rz in -r..=r {
                for rx in -r..=r {
                    if rx.abs().max(rz.abs()) != r {
                        continue;
                    }
                    let region = IVec2::new(rx, rz);
                    if let Some(b) = g.temples.get(g, kind, region) {
                        out.push((g.temples.start_chunk(kind, region), b));
                        if out.len() == wanted {
                            break 'search;
                        }
                    }
                }
            }
        }
        out
    }

    /// `region <chunk> <nextBoolean> <nextFloat>×3` from the harness.
    const REGION: [([i32; 2], bool, [f32; 3]); 3] = [
        ([0, 0], true, [0.444_293_08, 0.930_167_44, 0.665_150_2]),
        ([-3, 7], false, [0.175_724_74, 0.549_381_4, 0.838_005_84]),
        ([12, -5], false, [0.093_339_44, 0.108_308_196, 0.884_844]),
    ];
    /// `deco <chunk> <index> <nextFloat> <nextInt(3)> <nextLong>` (step 4).
    const DECORATION: [([i32; 2], i32, f32, i32, i64); 3] = [
        ([0, 0], 22, 0.601_772_1, 2, 1_036_468_083_182_794_950),
        ([-3, 7], 19, 0.174_491_11, 0, -4_388_081_895_150_369_186),
        ([12, -5], 38, 0.747_977_7, 1, -6_235_200_274_022_220_984),
    ];
    /// `large <chunk> <nextInt(4)> <nextDouble> <nextInt(8)>`.
    const LARGE: [([i32; 2], i32, f64, i32); 3] = [
        ([0, 0], 1, 0.513_209_535_673_163_5, 7),
        ([-3, 7], 1, 0.060_586_845_653_830_546, 1),
        ([12, -5], 0, 0.189_969_670_885_907_88, 1),
    ];

    /// Java 26.3 values from `R8Randoms.java` (the record's harness) for
    /// seed 12345: `worldgen_region_random` at three chunk corners (its
    /// first boolean and floats), the decoration random of three
    /// structures and the large-feature random's first draws.
    #[test]
    fn random_sources_match_java() {
        let seed = 12345;
        for (chunk, first, floats) in REGION {
            let mut r = region_random(seed, IVec2::from(chunk));
            use crate::world::loot::Random;
            assert_eq!(r.boolean(), first, "region random at {chunk:?}");
            for f in floats {
                assert_eq!(r.float(), f, "region random at {chunk:?}");
            }
        }
        let g = generator(seed);
        for (chunk, index, float, three, long) in DECORATION {
            let mut r = decoration(&g, IVec2::from(chunk), index);
            assert_eq!((r.next_float(), r.next_int(3), r.next_long()), (float, three, long), "{chunk:?} {index}");
        }
        for (chunk, four, double, eight) in LARGE {
            let mut r = java_pieces::large_feature_random(seed, IVec2::from(chunk));
            let got = (r.next_bounded(4), java_pieces::next_double(&mut r), r.next_bounded(8));
            assert_eq!(got, (four, double, eight), "{chunk:?}");
        }
    }

    /// Pyramids, temples and huts start at their start chunk's corner, face
    /// Java's draw, and stand on Java's heights; pyramids and temples only
    /// where the box's corners are dry.
    #[test]
    fn scattered_pieces_follow_javas_placement_and_heights() {
        let g = generator(7);
        for kind in [Kind::DesertPyramid, Kind::JungleTemple, Kind::SwampHut] {
            let found = starts(&g, kind, 3);
            assert!(!found.is_empty(), "no generation 7 {kind:?} near the origin");
            for (start, b) in found {
                let corner = start * 16;
                let (w, d) = match kind {
                    Kind::DesertPyramid => (21, 21),
                    Kind::JungleTemple => (12, 15),
                    _ => (7, 9),
                };
                let orient = java_pieces::random_horizontal(&mut java_pieces::large_feature_random(g.seed, start));
                let (dx, dz) = if matches!(orient, Facing::North | Facing::South) { (w, d) } else { (d, w) };
                assert_eq!((b.bounds.min.x, b.bounds.min.z), (corner.x, corner.y), "{kind:?} at {start}");
                assert_eq!((b.bounds.max.x, b.bounds.max.z), (corner.x + dx - 1, corner.y + dz - 1), "{kind:?}");
                if kind != Kind::SwampHut {
                    assert!(lowest_corner(&g, corner, w, d) >= SEA_LEVEL, "{kind:?} at {start} has a wet corner");
                }
                match kind {
                    Kind::DesertPyramid => {
                        let mut lowest = i32::MAX;
                        for z in corner.y..corner.y + d {
                            for x in corner.x..corner.x + w {
                                lowest = lowest.min(motion_blocking(&g, x, z));
                            }
                        }
                        let sink = decoration(&g, start, DESERT_PYRAMID_INDEX).next_int(3);
                        let chests: Vec<_> = b
                            .features
                            .iter()
                            .filter(|(_, f)| matches!(f, Feature::TempleChest(_, LootTable::DesertPyramid)))
                            .collect();
                        assert_eq!(chests.len(), 4);
                        for (p, _) in &chests {
                            assert_eq!(p.y, lowest - sink - 11, "the treasure room under the floor");
                        }
                        assert!(b.blocks.iter().any(|(_, block)| *block == Block::TNT));
                    }
                    Kind::JungleTemple => {
                        let ground = average_ground(&g, corner, orient, w, d);
                        let chests = b.features.iter().filter(|(_, f)| matches!(f, Feature::TempleChest(..))).count();
                        assert_eq!(chests, 4, "two chests and two trap dispensers");
                        let chiseled = b.blocks.iter().filter(|(_, block)| *block == sb::CHISELED_STONE_BRICKS);
                        assert_eq!(chiseled.count(), 3);
                        assert_eq!(b.bounds.max.y, ground + 9, "the roof's top at local y 9");
                    }
                    _ => {
                        let ground = average_ground(&g, corner, orient, w, d);
                        let (witch, cat) = (b.residents[0], b.residents[1]);
                        assert_eq!((witch.0, cat.0), (MobKind::Witch, MobKind::Cat));
                        assert_eq!(witch.1, cat.1, "both at the piece's (2, 2, 5)");
                        assert_eq!(witch.1.y, ground + 2);
                        let size = b.spawns.max - b.spawns.min + IVec3::ONE;
                        assert_eq!(size.y, 7);
                        assert_eq!((size.x, size.z), (dx, dz));
                        assert_eq!(b.spawns.min.y, ground);
                    }
                }
                // Rebuilding draws the same.
                let again = build(&g, kind, start);
                assert_eq!(again.blocks, b.blocks);
                assert_eq!(again.features, b.features);
            }
        }
    }

    /// The jungle temple's moss, dispensers and chests come from the start
    /// chunk's decoration random in `postProcess`'s order: replaying the
    /// draws gives the same loot seeds, and they differ from generation 6's.
    #[test]
    fn jungle_temples_draw_their_moss_and_loot_from_the_decoration_random() {
        struct Count(WorldgenRandom, Vec<u64>, usize);
        impl PieceRandom for Count {
            fn float(&mut self) -> f64 {
                self.2 += 1;
                f64::from(self.0.next_float())
            }
            fn loot(&mut self) -> Option<u64> {
                let s = self.0.next_long() as u64;
                self.1.push(s);
                Some(s)
            }
        }
        let g = generator(7);
        let (start, b) = starts(&g, Kind::JungleTemple, 1).pop().expect("a jungle temple");
        let orient = java_pieces::random_horizontal(&mut java_pieces::large_feature_random(g.seed, start));
        let corner = start * 16;
        let y = average_ground(&g, corner, orient, 12, 15);
        let mut count = Count(decoration(&g, start, JUNGLE_PYRAMID_INDEX), Vec::new(), 0);
        let replay = jungle_temple_piece(
            Builder::scattered(IVec3::new(corner.x, y, corner.y), orient, 12, 15),
            0,
            &mut count,
            sb::CHISELED_STONE_BRICKS,
        );
        assert_eq!(replay.blocks, b.blocks);
        let seeds: Vec<u64> = b
            .features
            .iter()
            .filter_map(|(_, f)| if let Feature::TempleChest(s, _) = f { Some(*s) } else { None })
            .collect();
        assert_eq!(seeds, count.1, "the two dispensers, then the main and hidden chests");
        // Every cell of every moss box draws once: the solid base (12 × 5 ×
        // 15) alone is 900 of them.
        assert!(count.2 > 900, "{} moss draws", count.2);
    }

    /// Igloos turn by Java's `Rotation.getRandom` and take a basement when
    /// `nextDouble() < 0.5`, `nextInt(8) + 4` pieces deep.
    #[test]
    fn igloos_follow_javas_rotation_basement_and_depth() {
        let g = generator(7);
        let found = starts(&g, Kind::Igloo, 6);
        assert!(!found.is_empty(), "no generation 7 igloo near the origin");
        for (start, b) in found {
            let mut r = java_pieces::large_feature_random(g.seed, start);
            let rot = r.next_bounded(4) as u8;
            let basement = java_pieces::next_double(&mut r) < 0.5;
            let chest = b.features.iter().find(|(_, f)| matches!(f, Feature::TempleChest(_, LootTable::Igloo)));
            assert_eq!(chest.is_some(), basement, "igloo at {start}");
            // The igloo turns in place in its start chunk's corner 9 × 9.
            let probe = Builder::new(IVec3::new(start.x * 16, 0, start.y * 16), IVec2::new(9, 9), rot);
            let table = b.blocks.iter().find(|(_, block)| *block == Block::CRAFTING_TABLE).unwrap().0;
            let want = probe.world(2, 0, 5);
            assert_eq!((table.x, table.z), (want.x, want.z), "igloo at {start} turned {rot}");
            if let Some((p, _)) = chest {
                let depth = r.next_bounded(8) + 4;
                assert_eq!(table.y - p.y, depth * 3, "laboratory {depth} pieces down");
            }
        }
    }

    /// v1.2 Track 8 (GEN-05d): generation 9's igloo bed keeps the
    /// template's `facing=south`, turned with the igloo: its foot's facing
    /// points at its head; generation 7's keeps the original states.
    #[test]
    fn generation_9_igloo_beds_face_as_the_template() {
        use crate::world::bed_facing;
        let old = starts(&generator(7), Kind::Igloo, 3);
        for (start, b) in &old {
            assert!(b.blocks.iter().any(|(_, x)| *x == Block::BED_FOOT), "generation 7 igloo at {start}");
        }
        let g = Generator::with_generation(7, Dimension::Overworld, Generation::V9);
        let found = starts(&g, Kind::Igloo, 6);
        assert!(!found.is_empty(), "no generation 9 igloo near the origin");
        let mut turns = std::collections::HashSet::new();
        for (start, b) in found {
            let mut r = java_pieces::large_feature_random(g.seed, start);
            let rot = r.next_bounded(4) as u8;
            let (foot, fb) = *b.blocks.iter().find(|(_, x)| bed_facing::decode(*x).is_some_and(|d| !d.1)).unwrap();
            let (colour, _, facing) = bed_facing::decode(fb).unwrap();
            assert_eq!(colour, crate::color::DyeColor::Red);
            let head = b.blocks.iter().find(|(_, x)| bed_facing::decode(*x).is_some_and(|d| d.1)).unwrap();
            assert_eq!(head.0, foot + facing.offset(), "igloo at {start} turned {rot}");
            assert_eq!(bed_facing::facing(head.1), Some(facing));
            turns.insert(rot);
        }
        assert!(!turns.is_empty());
    }

    /// Where the record's captures look: the nearest generation 7 pyramid,
    /// temple, hut, igloo and monument to the origin for seed 12345, with
    /// their boxes (`cargo test ... -- --ignored capture_spots --nocapture`).
    #[test]
    #[ignore = "prints capture positions"]
    fn capture_spots() {
        let g = generator(12345);
        for kind in [Kind::DesertPyramid, Kind::JungleTemple, Kind::SwampHut, Kind::Igloo, Kind::Monument] {
            if let Some(at) = g.temples.nearest(&g, kind, IVec2::ZERO, 6400) {
                let q = IVec2::new(at.x, at.z);
                let b = g.temples.around(&g, q - IVec2::splat(32), q + IVec2::splat(32));
                let b = b.iter().find(|b| b.kind == kind).map(|b| b.bounds);
                println!("spot {kind:?} {at} {b:?}");
            }
        }
        if let Some(v) = g.villages.nearest(&g, IVec3::ZERO) {
            println!("spot village {v}");
        }
    }

    /// v1.1 Track 6 (MOB-01c): `SwampHutStructure.generatePieces` starts
    /// `SwampHutPiece` at its start chunk's minimum corner, and
    /// `StructurePiece.makeBoundingBox` lays its 7 × 9 box out from there
    /// in every orientation, so the box lies inside the start chunk. Java's
    /// `updateAverageGroundHeight` counts the footprint's columns inside the
    /// chunk whose `postProcess` places the piece first, and the only chunk
    /// that meets the piece is the start chunk: its average is the whole
    /// footprint's, which `average_ground` takes. (The jungle temple's
    /// 12 × 15 box, also at the corner, is the same.)
    #[test]
    fn scattered_piece_boxes_lie_in_their_start_chunks() {
        let g = generator(12345);
        for start in [IVec2::new(0, 0), IVec2::new(-7, 3), IVec2::new(5, -11)] {
            let corner = start * 16;
            for orient in Facing::ALL {
                let built = swamp_hut(&g, start, orient);
                let (lo, hi) = (built.spawns.min, built.spawns.max);
                assert!(lo.x >= corner.x && lo.y >= corner.y, "{orient:?}: {lo}");
                assert!(hi.x < corner.x + 16 && hi.z < corner.y + 16, "{orient:?}: {hi}");
                let (dx, dz) = if matches!(orient, Facing::North | Facing::South) { (7, 9) } else { (9, 7) };
                assert_eq!((hi.x - lo.x + 1, hi.z - lo.z + 1), (dx, dz), "{orient:?}");
                let floor = average_ground(&g, corner, orient, 7, 9);
                assert_eq!(lo.y, floor, "{orient:?}: the piece stands on the footprint's average");
                let probe = Builder::scattered(IVec3::new(corner.x, 0, corner.y), orient, 12, 15);
                for (x, z) in [(0, 0), (11, 0), (0, 14), (11, 14)] {
                    let p = probe.world(x, 0, z);
                    assert!((corner.x..corner.x + 16).contains(&p.x) && (corner.y..corner.y + 16).contains(&p.z));
                }
            }
        }
    }

    /// Trees don't root inside a generation 7 hut (Java's vegetation comes
    /// after its structures): its footprint is covered, the ground beside it
    /// isn't, and no leaves or trunks stand on the hut's floor.
    #[test]
    fn trees_keep_out_of_generation_7_huts() {
        let g = generator(12345);
        let (start, b) = starts(&g, Kind::SwampHut, 1).pop().expect("a swamp hut");
        let (lo, hi) = (b.bounds.min, b.bounds.max);
        assert!(g.temples.covers_column(&g, lo.x, lo.z) && g.temples.covers_column(&g, hi.x, hi.z));
        assert!(!g.temples.covers_column(&g, lo.x - 3, lo.z - 3));
        let orient = java_pieces::random_horizontal(&mut java_pieces::large_feature_random(g.seed, start));
        let probe = Builder::scattered(IVec3::new(start.x * 16, b.spawns.min.y, start.y * 16), orient, 7, 9);
        let mut seen = 0;
        let mut chunks = FxHashMap::default();
        // The room inside the walls, above the floor.
        for lz in 3..=6 {
            for lx in 2..=4 {
                for ly in 2..=3 {
                    let p = probe.world(lx, ly, lz);
                    let chunk = crate::world::chunk::chunk_of(p);
                    let l = p - chunk * crate::world::chunk::CHUNK_SIZE_I;
                    let data = chunks.entry(chunk).or_insert_with(|| g.generate(chunk));
                    let block = data.get(l.x as usize, l.y as usize, l.z as usize);
                    assert!(!block.is_leaves(), "leaves in the hut at {p}");
                    seen += 1;
                }
            }
        }
        assert!(seen > 0);
    }

    /// v1.4 Track 4: `tools/JavaPyramidSand.java`'s output for seed 12345:
    /// the suspicious cells of 83 at three box centres.
    #[test]
    fn pyramid_sand_draws_match_java() {
        let java: [([i32; 3], &[usize]); 3] = [
            ([10, 71, 10], &[47, 73, 17, 79, 33]),
            ([-1270, 68, 4314], &[42, 11, 49, 16, 67, 82]),
            ([805, 79, -2998], &[61, 30, 62, 39, 3]),
        ];
        for (centre, cells) in java {
            assert_eq!(suspicious_cells(12345, IVec3::from(centre), 83), cells, "{centre:?}");
        }
        let seeds = [([10, 71, 10], 2_748_779_110_471_i64), ([-1270, 68, 4314], -349_094_924_148_668)];
        for (p, seed) in seeds {
            assert_eq!(crate::world::end_portal::block_pos_long(IVec3::from(p)), seed);
        }
    }

    /// v1.4 Track 4: a generation 10 pyramid buries six to eight suspicious
    /// sands in its cellar, each with Java's table and position seed, and is
    /// otherwise the pyramid generation 9 builds with plain sand there.
    #[test]
    fn generation_10_pyramids_bury_suspicious_sand() {
        let at = |generation| Generator::with_generation(7, Dimension::Overworld, generation);
        let (old, new) = (at(Generation::V9), at(Generation::V10));
        let found = starts(&new, Kind::DesertPyramid, 4);
        assert!(!found.is_empty());
        for (start, b) in found {
            let plain = build(&old, Kind::DesertPyramid, start);
            assert!(!plain.blocks.iter().any(|(_, b)| *b == archaeology::SAND));
            let buried: Vec<IVec3> =
                b.blocks.iter().filter(|(_, b)| *b == archaeology::SAND).map(|(p, _)| *p).collect();
            println!("pyramid {:?} suspicious sand {buried:?}", b.bounds);
            assert!((6..=8).contains(&buried.len()), "{} at {start}", buried.len());
            let mut loot = 0;
            for (p, f) in &b.features {
                if let Feature::Archaeology(seed, table) = f {
                    assert!(buried.contains(p));
                    assert_eq!(*table, archaeology::Table::DesertPyramid);
                    assert_eq!(*seed, crate::world::end_portal::block_pos_long(*p) as u64);
                    loot += 1;
                }
            }
            assert_eq!(loot, buried.len());
            let filled = |(p, b): &(IVec3, Block)| (*p, if *b == archaeology::SAND { Block::SAND } else { *b });
            assert_eq!(b.blocks.iter().map(filled).collect::<Vec<_>>(), plain.blocks);
        }
    }

    /// Earlier generations keep their own structures.
    #[test]
    fn generation_6_keeps_its_scattered_structures() {
        let g = Generator::with_generation(7, Dimension::Overworld, Generation::V6);
        assert!(!handles(&g, Kind::DesertPyramid));
        let b = super::super::swamp_hut(&g, IVec2::new(100, -40), 62, 1);
        let witch = b.residents.iter().find(|(k, _)| *k == MobKind::Witch).unwrap().1;
        let cat = b.residents.iter().find(|(k, _)| *k == MobKind::Cat).unwrap().1;
        assert_ne!(witch, cat, "saved worlds mark their huts by the pair");
    }
}
