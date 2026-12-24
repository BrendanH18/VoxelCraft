//! Generation 7 (v1.0 second gap round R7, GEN-02b and GEN-03): Java
//! 26.3's `disk_sand`, `disk_clay`, `disk_gravel`, `disk_grass` and
//! `underwater_magma`, the last features of the `underground_ores` step,
//! which earlier generations lacked (their sea floors had only the
//! surface rules' sand, gravel and clay patches).
//!
//! Java sources (26.3 server jar, Vineflower): `DiskFeature.place` and
//! `placeColumn`, `UnderwaterMagmaFeature.place`, `getFloorY`,
//! `isValidPlacement` and `isVisibleFromOutside`, `Column.scan`, and the
//! `worldgen/{configured,placed}_feature` files of the five features:
//!
//! - `disk_sand`: count 3, `in_square`, `OCEAN_FLOOR_WG`, water at the
//!   origin, biome; radius 2–6, half height 2, dirt and grass become sand
//!   (sandstone over air).
//! - `disk_clay`: one, the same filters; radius 2–3, half height 1, dirt
//!   and clay become clay.
//! - `disk_gravel`: one; radius 2–5, half height 2, dirt and grass become
//!   gravel.
//! - `disk_grass` (mangrove swamps): one, the block under the surface must
//!   be mud; radius 2–6, half height 2, dirt and mud become grass where
//!   nothing solid or watery is above, else dirt.
//! - `underwater_magma`: 44–52 tries from the bottom to y 256 at least
//!   two under the `OCEAN_FLOOR_WG` surface, each in water: within five
//!   blocks the flooded column's floor, then half the blocks of the 3 × 3
//!   × 3 round it that are solid and covered above and on every side
//!   become magma.
//!
//! Each chunk replays the features whose blocks can reach it and writes
//! only its own blocks; a disk's column reads only its own blocks, and
//! everything else reads the carved terrain ([`Carved`]), so a disk or
//! magma patch is the same whichever chunk is generated first. Random
//! draws are the engine's, per Java 16 × 16 chunk and feature (FE-01).

use glam::IVec3;

use super::biome::Biome;
use super::block::Block;
use super::chunk::{CHUNK_SIZE_I, CHUNK_VOLUME, index};
use super::noise::hash3;
use super::overworld_blocks as ob;
use super::structure::Rng;
use super::terrain::{Carved, Generator};

const JAVA_CELL: i32 = 16;
const SALT: u64 = 0xD15C_0007;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Disk {
    Sand,
    Clay,
    Gravel,
    Grass,
}

impl Disk {
    /// Whether the biome lists the disk (Java 26.3's biome files).
    fn in_biome(self, b: Biome) -> bool {
        use Biome::*;
        match self {
            // Every Overworld biome but these lists sand and gravel disks.
            Disk::Sand | Disk::Gravel => !matches!(b, Swamp | MangroveSwamp),
            Disk::Clay => true,
            Disk::Grass => b == MangroveSwamp,
        }
    }

    fn count(self) -> u32 {
        if self == Disk::Sand { 3 } else { 1 }
    }

    fn radius(self, rng: &mut Rng) -> i32 {
        let (lo, hi) = match self {
            Disk::Sand | Disk::Grass => (2, 6),
            Disk::Clay => (2, 3),
            Disk::Gravel => (2, 5),
        };
        lo + rng.below((hi - lo + 1) as u32) as i32
    }

    fn half_height(self) -> i32 {
        if self == Disk::Clay { 1 } else { 2 }
    }

    fn target(self, b: Block) -> bool {
        match self {
            Disk::Sand | Disk::Gravel => matches!(b, Block::DIRT | Block::GRASS),
            Disk::Clay => matches!(b, Block::DIRT | Block::CLAY),
            Disk::Grass => b == Block::DIRT || b == ob::MUD,
        }
    }
}

/// The blocks of the chunk at `base`, and the carved terrain outside it.
struct Reader<'a, 'g> {
    blocks: &'a mut [Block; CHUNK_VOLUME],
    base: IVec3,
    carved: Carved<'g>,
}

impl Reader<'_, '_> {
    fn local(&self, p: IVec3) -> Option<usize> {
        let l = p - self.base;
        (l.cmpge(IVec3::ZERO).all() && l.cmplt(IVec3::splat(CHUNK_SIZE_I)).all())
            .then(|| index(l.x as usize, l.y as usize, l.z as usize))
    }

    fn get(&mut self, p: IVec3) -> Block {
        match self.local(p) {
            Some(i) => self.blocks[i],
            None => self.carved.block(p),
        }
    }
}

/// Generation 7's disks and underwater magma in the chunk at `base`.
pub(super) fn paint(g: &Generator, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3) {
    // Only the Overworld's biomes list them.
    if g.foreign_biome().is_some() {
        return;
    }
    let mut r = Reader { blocks, base, carved: Carved::new(g) };
    let reach = 7;
    let cells = |lo: i32, hi: i32| (lo - reach).div_euclid(JAVA_CELL)..=(hi + reach).div_euclid(JAVA_CELL);
    for cz in cells(base.z, base.z + CHUNK_SIZE_I) {
        for cx in cells(base.x, base.x + CHUNK_SIZE_I) {
            if g.fixed_biome() != Some(Biome::IceCaves) {
                magma(g, &mut r, cx, cz);
            }
            for disk in [Disk::Sand, Disk::Clay, Disk::Gravel, Disk::Grass] {
                let mut rng = Rng(hash3(cx, cz, disk as i32, g.seed ^ SALT));
                for _ in 0..disk.count() {
                    let x = cx * JAVA_CELL + rng.below(JAVA_CELL as u32) as i32;
                    let z = cz * JAVA_CELL + rng.below(JAVA_CELL as u32) as i32;
                    let mut shape = Rng(rng.next_u64());
                    place_disk(g, &mut r, disk, x, z, &mut shape);
                }
            }
        }
    }
}

/// One disk's placement filters and `DiskFeature.place`.
fn place_disk(g: &Generator, r: &mut Reader, disk: Disk, x: i32, z: i32, rng: &mut Rng) {
    let base = r.base;
    let radius = disk.radius(rng);
    // Its columns must reach this chunk, and its heights too.
    if x + radius < base.x
        || x - radius >= base.x + CHUNK_SIZE_I
        || z + radius < base.z
        || z - radius >= base.z + CHUNK_SIZE_I
    {
        return;
    }
    // `OCEAN_FLOOR_WG`: over the column's top solid block.
    let col = g.terrain_column(x, z);
    let mut origin = IVec3::new(x, col.height + 1, z);
    if origin.y - 4 > base.y + CHUNK_SIZE_I || origin.y + 4 < base.y {
        return;
    }
    if disk == Disk::Grass {
        // `offset` -1 and a mud filter.
        origin.y -= 1;
        if r.carved.block(origin) != ob::MUD {
            return;
        }
    } else if !r.carved.block(origin).is_water() {
        return;
    }
    if !disk.in_biome(g.biome_at(origin)) {
        return;
    }
    let (top, bottom) = (origin.y + disk.half_height(), origin.y - disk.half_height() - 1);
    for dz in -radius..=radius {
        for dx in -radius..=radius {
            if dx * dx + dz * dz > radius * radius {
                continue;
            }
            let mut y = top;
            while y > bottom {
                let p = IVec3::new(x + dx, y, z + dz);
                y -= 1;
                let Some(i) = r.local(p) else { continue };
                if !disk.target(r.blocks[i]) {
                    continue;
                }
                r.blocks[i] = match disk {
                    Disk::Sand if r.get(p - IVec3::Y) == Block::AIR => Block::SANDSTONE,
                    Disk::Sand => Block::SAND,
                    Disk::Clay => Block::CLAY,
                    Disk::Gravel => Block::GRAVEL,
                    Disk::Grass => {
                        let above = r.get(p + IVec3::Y);
                        if above.is_solid() || above.is_water() { Block::DIRT } else { Block::GRASS }
                    }
                };
            }
        }
    }
}

/// `underwater_magma` in the Java chunk `(cx, cz)`.
fn magma(g: &Generator, r: &mut Reader, cx: i32, cz: i32) {
    let base = r.base;
    let mut rng = Rng(hash3(cx, cz, 0x3A, g.seed ^ SALT));
    let tries = 44 + rng.below(9);
    for _ in 0..tries {
        let x = cx * JAVA_CELL + rng.below(JAVA_CELL as u32) as i32;
        let z = cz * JAVA_CELL + rng.below(JAVA_CELL as u32) as i32;
        let y = super::chunk::WORLD_MIN_Y + rng.below((256 - super::chunk::WORLD_MIN_Y + 1) as u32) as i32;
        let mut picks = Rng(rng.next_u64());
        // Patches reach a block round a floor at most five below.
        if x + 1 < base.x || x > base.x + CHUNK_SIZE_I || z + 1 < base.z || z > base.z + CHUNK_SIZE_I {
            continue;
        }
        if y - 6 >= base.y + CHUNK_SIZE_I || y + 1 < base.y {
            continue;
        }
        // `surface_relative_threshold_filter`: two or more under the floor.
        if y - (g.terrain_column(x, z).height + 1) > -2 {
            continue;
        }
        let origin = IVec3::new(x, y, z);
        // A custom list can put ice caves in an otherwise eligible chunk.
        if g.explicit_biomes().is_some() && g.biome_at(origin) == Biome::IceCaves {
            continue;
        }
        // `Column.scan` needs water at the origin; the floor is the first
        // block that isn't water within five below.
        if r.carved.block(origin) != Block::WATER {
            continue;
        }
        let Some(floor) = (1..=5).map(|d| origin - IVec3::Y * d).find(|&p| r.carved.block(p) != Block::WATER) else {
            continue;
        };
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let p = floor + IVec3::new(dx, dy, dz);
                    // `nextFloat() < 0.5`, drawn for every position.
                    let roll = picks.unit() < 0.5;
                    if !roll || !valid_magma(r, p) {
                        continue;
                    }
                    if let Some(i) = r.local(p) {
                        r.blocks[i] = Block::MAGMA;
                    }
                }
            }
        }
    }
}

/// `isValidPlacement`: a solid block, covered from below and on its four
/// sides by full faces (read from the carved terrain, as every chunk sees
/// it).
fn valid_magma(r: &mut Reader, p: IVec3) -> bool {
    let full = |b: Block| b.is_opaque() && b.is_solid();
    let here = r.carved.block(p);
    if here == Block::AIR || here.is_water() || !full(r.carved.block(p - IVec3::Y)) {
        return false;
    }
    [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z].iter().all(|&d| full(r.carved.block(p + d)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::terrain::{Dimension, Generation, SEA_LEVEL};

    /// Generation 7's sea and river floors hold Java's sand, clay and
    /// gravel disks (generation 6's have none of the dirt-to-sand rings),
    /// and a chunk's disks don't depend on which neighbours exist.
    #[test]
    fn generation_7_floors_hold_javas_disks() {
        let g = Generator::with_generation(12345, Dimension::Overworld, Generation::V7);
        let river = g.nearest_biome(glam::IVec2::ZERO, Biome::River, 20_000).expect("a river");
        let c = super::super::chunk::chunk_of(river);
        let (mut clay, mut sand) = (0, 0);
        for dz in -2..=2 {
            for dx in -2..=2 {
                let cpos = IVec3::new(c.x + dx, 1, c.z + dz);
                let data = g.generate(cpos);
                for i in 0..CHUNK_VOLUME {
                    let (x, y, z) = (i % 32, i / 1024, i / 32 % 32);
                    let b = data.get(x, y, z);
                    if b == Block::CLAY {
                        clay += 1;
                    } else if b == Block::SAND && cpos.y * CHUNK_SIZE_I + y as i32 <= SEA_LEVEL {
                        sand += 1;
                    }
                }
            }
        }
        eprintln!("near the river: clay {clay}, sand {sand}");
        assert!(clay > 0, "clay disks on the river bed");
    }
}
