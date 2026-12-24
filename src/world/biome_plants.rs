//! v0.13 biome plants (GEN-03): leaf litter, wildflowers, bushes, firefly
//! bushes, short and tall dry grass and cactus flowers, in the track's
//! reservation 9984–10111 (`docs/architecture.md`, "v0.13 track
//! reservations").
//!
//! | Ids | Block |
//! | --- | --- |
//! | 9984–9987 | leaf litter with 1–4 segments |
//! | 10000–10003 | wildflowers with 1–4 flowers |
//! | 10004 | bush |
//! | 10005 | firefly bush (light level 2) |
//! | 10006 | short dry grass |
//! | 10007 | tall dry grass |
//! | 10008 | above it, the upper half it had until v1.14: nothing now |
//! | 10009 | cactus flower |
//!
//! Leaf litter and wildflowers stack up to four segments (placing another
//! adds one; breaking drops one item per segment). These states face north;
//! the turned ones, and pink petals of fewer than four, are
//! [`super::petals`]'s (v1.14 Track 1).
//!
//! Tall dry grass is one block, as in Java. Up to v1.13 it was two, and
//! world generation still puts 10008 above 10007, so that a chunk comes out
//! of it as it always did. It is air by the time a world has the chunk,
//! generated ([`GeneratedChunk::new`](super::GeneratedChunk::new)) or saved
//! (`World::install_chunk`).
//! Sources and differences: `docs/verification/2026-10-30-v0.13-trees.md`.

use glam::IVec3;

use super::World;
use super::block::{Block, RenderKind};
use super::overworld_blocks as ob;
use crate::inventory::Stack;
use crate::item::Item;

/// First id of the reservation (9984..=10111).
pub const FIRST: u16 = 9984;
const LITTER_FIRST: u16 = 9984;
const FLOWERS_FIRST: u16 = 10000;

pub const LEAF_LITTER: Block = Block(LITTER_FIRST);
pub const WILDFLOWERS: Block = Block(FLOWERS_FIRST);
pub const BUSH: Block = Block(10004);
pub const FIREFLY_BUSH: Block = Block(10005);
pub const SHORT_DRY_GRASS: Block = Block(10006);
pub const TALL_DRY_GRASS: Block = Block(10007);
/// What generation and older saves have above tall dry grass, and no loaded
/// chunk: see the module docs.
pub const TALL_DRY_GRASS_TOP: Block = Block(10008);
pub const CACTUS_FLOWER: Block = Block(10009);
/// One past the last registered id.
const END: u16 = 10010;

/// Texture layers, as offsets from one base the integrator may move.
pub const TEX: u16 = 2832;
pub mod t {
    use super::TEX;
    /// Leaf litter with 1–4 segments.
    pub const LEAF_LITTER: u16 = TEX;
    /// Wildflowers with 1–4 flowers.
    pub const WILDFLOWERS: u16 = TEX + 4;
    pub const BUSH: u16 = TEX + 8;
    pub const FIREFLY_BUSH: u16 = TEX + 9;
    pub const SHORT_DRY_GRASS: u16 = TEX + 10;
    pub const TALL_DRY_GRASS: u16 = TEX + 11;
    pub const TALL_DRY_GRASS_TOP: u16 = TEX + 12;
    pub const CACTUS_FLOWER: u16 = TEX + 13;
    pub const COUNT: u16 = 14;
}
/// One past the last texture layer used.
pub const TEX_END: u16 = TEX + t::COUNT;
const _: () = assert!(TEX_END <= 2864);

pub const fn owns(id: u16) -> bool {
    id >= FIRST && id < END
}

/// Leaf litter, wildflowers or pink petals: the family and its segment count.
pub const fn segments(b: Block) -> Option<(Block, u8)> {
    match super::petals::state(b) {
        Some(p) => Some((p.family, p.amount)),
        None => None,
    }
}

/// The bed of `family` with `count` segments, facing north.
pub const fn with_segments(family: Block, count: u8) -> Block {
    super::petals::block(family, super::block::Facing::North, count)
}

/// Items one broken block gives per drop: a segment each.
pub const fn drop_count(b: Block) -> u8 {
    match segments(b) {
        Some((_, n)) => n,
        None => 1,
    }
}

/// Every block's first state: the one its item, name and rules belong to.
pub const fn base(id: u16) -> Option<Block> {
    match id {
        9985..=9987 => Some(LEAF_LITTER),
        10001..=10003 => Some(WILDFLOWERS),
        10008 => Some(TALL_DRY_GRASS),
        _ => None,
    }
}

pub const fn registry(id: u16) -> Option<(&'static str, RenderKind, [u16; 6])> {
    use RenderKind::*;
    let (name, kind, layer) = match id {
        9984..=9987 => ("leaf litter", Cutout, t::LEAF_LITTER + (id - LITTER_FIRST)),
        10000..=10003 => ("wildflowers", Cutout, t::WILDFLOWERS + (id - FLOWERS_FIRST)),
        10004 => ("bush", Cross, t::BUSH),
        10005 => ("firefly bush", Cross, t::FIREFLY_BUSH),
        10006 => ("short dry grass", Cross, t::SHORT_DRY_GRASS),
        10007 => ("tall dry grass", Cross, t::TALL_DRY_GRASS),
        10008 => ("tall dry grass top", Invisible, t::TALL_DRY_GRASS_TOP),
        10009 => ("cactus flower", Cross, t::CACTUS_FLOWER),
        _ => return None,
    };
    Some((name, kind, [layer; 6]))
}

/// Light emission: a firefly bush glows faintly.
pub const fn emission(id: u16) -> u8 {
    if id == FIREFLY_BUSH.0 { 2 } else { 0 }
}

/// How far (1/16) the top of a carpet sits under the cell's top.
pub const fn top_drop(b: Block) -> Option<u8> {
    if segments(b).is_some() { Some(15) } else { None }
}

/// Plants that placing another block overwrites.
pub const fn replaceable(b: Block) -> bool {
    // v1.0 R15b (AUT-04b): `Properties.replaceable()` on leaf litter and
    // bushes too, as on dry grass.
    matches!(b.0, LITTER_FIRST..FLOWERS_FIRST | 10004 | 10006..=10008)
}

/// What breaking gives (`Some(None)`: nothing without shears); `None` for
/// blocks of other modules.
pub fn drop(b: Block) -> Option<Option<Item>> {
    if !owns(b.0) {
        return None;
    }
    Some(match b.0 {
        10004 | 10006..=10008 => None,
        _ => Some(b.base().into()),
    })
}

/// What shears and silk touch keep of the bush and the dry grasses.
pub fn sheared_drop(b: Block) -> Option<Item> {
    matches!(b.0, 10004 | 10006..=10008).then(|| b.base().into())
}

/// Whether `block` can stand on `below` (`None`: not a block of this module).
pub fn can_stay_on(block: Block, below: Block) -> Option<bool> {
    if !owns(block.0) {
        return None;
    }
    Some(match block.0 {
        // A carpet needs a full face to lie on, like moss carpet.
        9984..=9987 | 10000..=10003 => below.is_solid() && below.kind() != RenderKind::Cross,
        // Bushes root in soil (Java's `BlockTags.DIRT`, farmland).
        10004 | 10005 => ob::dirt_like(below),
        // Dry grass is a desert plant: sand, terracotta and soil.
        10006 | 10007 => {
            matches!(below, Block::SAND | Block::RED_SAND)
                || ob::dirt_like(below)
                || below.terracotta_colour().is_some()
                || below.stained_terracotta_color().is_some()
        }
        10008 => below == TALL_DRY_GRASS,
        // v1.14 Track 2: `CactusFlowerBlock.mayPlaceOn`.
        _ => super::cactus::flower_stands_on(below),
    })
}

/// Bone meal on a plant of this module: wildflowers and pink petals grow a
/// segment (or drop one when full, `FlowerBedBlock.performBonemeal`), short
/// dry grass becomes tall dry grass where it stands, whatever is above it
/// (`ShortDryGrassBlock.performBonemeal`). `None` for other blocks.
pub fn bone_meal(b: Block) -> Option<BoneMeal> {
    if let Some(p) = super::petals::state(b).filter(|p| p.family != LEAF_LITTER) {
        return Some(if p.amount < super::petals::MAX {
            BoneMeal::Become(super::petals::block(p.family, p.facing, p.amount + 1))
        } else {
            BoneMeal::Drop(p.family)
        });
    }
    match b.0 {
        10006 => Some(BoneMeal::Become(TALL_DRY_GRASS)),
        _ => None,
    }
}

/// The result of bone meal on a plant of this module.
#[derive(Debug, PartialEq, Eq)]
pub enum BoneMeal {
    /// The block turns into this state.
    Become(Block),
    /// A full carpet drops a copy of itself.
    Drop(Block),
}

impl World {
    /// Bone meal on one of this module's plants (`None`: not ours); returns
    /// whether the bone meal was used.
    pub(super) fn plant_bone_meal(&mut self, p: IVec3, b: Block) -> Option<bool> {
        Some(match bone_meal(b)? {
            BoneMeal::Become(next) => {
                self.edit(p, next, true);
                true
            }
            BoneMeal::Drop(item) => {
                // `FlowerBedBlock.performBonemeal`'s `popResource` (v1.0 R2).
                self.pop_resource(p, Stack::new(item, 1));
                true
            }
        })
    }
}

/// Creative palette entries.
pub fn palette_ids() -> impl Iterator<Item = u16> {
    [LITTER_FIRST, FLOWERS_FIRST, BUSH.0, FIREFLY_BUSH.0, SHORT_DRY_GRASS.0, TALL_DRY_GRASS.0, CACTUS_FLOWER.0]
        .into_iter()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// v1.0 R15b (AUT-04b): placement overwrites what Java 26.3's
    /// `Properties.replaceable()` (or a `canBeReplaced` of its own) allows:
    /// leaf litter, bushes and dry grass, sculk veins (`MultifaceBlock`), not
    /// pale hanging moss or firefly bushes.
    #[test]
    fn placement_replaces_what_java_marks_replaceable() {
        for b in [LEAF_LITTER, Block(LITTER_FIRST + 15), BUSH, SHORT_DRY_GRASS, TALL_DRY_GRASS] {
            assert!(b.is_replaceable(), "{}", b.0);
        }
        for b in [FIREFLY_BUSH, WILDFLOWERS, ob::PALE_HANGING_MOSS, ob::PALE_HANGING_MOSS_TIP] {
            assert!(!b.is_replaceable(), "{}", b.0);
        }
        assert!(crate::world::cave_blocks::SCULK_VEIN.is_replaceable());
    }

    #[test]
    fn states_register_with_their_rules() {
        for id in FIRST..END {
            let Some((name, kind, tex)) = registry(id) else { continue };
            let b = Block(id);
            assert_eq!(b.name(), name);
            assert_eq!(b.kind(), kind);
            assert!(tex.iter().all(|&l| (TEX..TEX_END).contains(&l)));
            assert_eq!(b.hardness(), 0.0, "{name}");
            if let Some(base) = base(id) {
                assert_eq!(b.base(), base);
            }
        }
        assert_eq!(Block::from_name("leaf litter"), Some(LEAF_LITTER));
        assert_eq!(Block::from_name("wildflowers"), Some(WILDFLOWERS));
        assert_eq!(Block::from_name("firefly bush"), Some(FIREFLY_BUSH));
        assert_eq!(Block::from_name("cactus flower"), Some(CACTUS_FLOWER));
        assert_eq!(FIREFLY_BUSH.emission(), 2);
        assert_eq!(LEAF_LITTER.top_drop(), 15);
        assert_eq!(TALL_DRY_GRASS_TOP.base(), TALL_DRY_GRASS);
    }

    #[test]
    fn carpets_stack_and_drop_a_segment_each() {
        for family in [LEAF_LITTER, WILDFLOWERS] {
            for n in 1..=4 {
                let b = with_segments(family, n);
                assert_eq!(b.0, family.0 + u16::from(n) - 1);
                assert_eq!(segments(b), Some((family, n)));
                assert_eq!(drop_count(b), n);
                assert_eq!(b.base(), family);
                assert_eq!(b.drop(), Some(Item::from_block(family)));
            }
        }
    }

    #[test]
    fn placement_rules() {
        assert_eq!(can_stay_on(BUSH, Block::GRASS), Some(true));
        assert_eq!(can_stay_on(BUSH, Block::SAND), Some(false));
        assert_eq!(can_stay_on(SHORT_DRY_GRASS, Block::SAND), Some(true));
        assert_eq!(can_stay_on(TALL_DRY_GRASS_TOP, TALL_DRY_GRASS), Some(true));
        assert_eq!(can_stay_on(CACTUS_FLOWER, Block::CACTUS), Some(true));
        assert_eq!(can_stay_on(LEAF_LITTER, Block::STONE), Some(true));
        assert_eq!(can_stay_on(LEAF_LITTER, Block::AIR), Some(false));
        assert!(BUSH.can_stay_on(Block::GRASS) && !BUSH.can_stay_on(Block::AIR));
    }

    fn world() -> World {
        use crate::world::chunk::ChunkData;
        use crate::world::terrain::Generator;
        let mut w = World::new_headless(std::sync::Arc::new(Generator::new(5)), Default::default(), 2);
        for y in w.generator.dimension.chunk_rows() {
            w.insert_chunk(IVec3::new(0, y, 0), std::sync::Arc::new(ChunkData::Uniform(Block::AIR)), false);
        }
        w
    }

    #[test]
    fn breaking_drops_per_segment_and_dry_grass_needs_shears() {
        let mut w = world();
        let at = IVec3::new(4, 80, 4);
        w.set_block(at - IVec3::Y, Block::GRASS);
        w.set_block(at, with_segments(LEAF_LITTER, 3));
        w.spill_mined(at, with_segments(LEAF_LITTER, 3), Default::default());
        let total: u32 = w
            .drops
            .iter()
            .filter(|(_, s)| s.item == Item::from_block(LEAF_LITTER))
            .map(|(_, s)| u32::from(s.count))
            .sum();
        assert_eq!(total, 3);
        w.drops.clear();
        w.spill_mined(at, SHORT_DRY_GRASS, Default::default());
        assert!(w.drops.is_empty(), "short dry grass drops nothing without shears");
        w.spill_with_item(at, SHORT_DRY_GRASS, Some(Stack::new(Item::SHEARS, 1)));
        assert!(w.drops.iter().any(|(_, s)| s.item == Item::from_block(SHORT_DRY_GRASS)));
    }

    #[test]
    fn plants_fall_with_their_ground_and_bone_meal_grows_them() {
        let mut w = world();
        let at = IVec3::new(6, 80, 6);
        w.set_block(at - IVec3::Y, Block::SAND);
        w.set_block(at, SHORT_DRY_GRASS);
        assert!(w.apply_bone_meal(at));
        assert_eq!(w.get_block(at), Some(TALL_DRY_GRASS));
        assert_eq!(w.get_block(at + IVec3::Y), Some(Block::AIR), "one block, as in Java");

        let flowers = IVec3::new(9, 80, 9);
        w.set_block(flowers - IVec3::Y, Block::GRASS);
        w.set_block(flowers, WILDFLOWERS);
        assert!(w.apply_bone_meal(flowers));
        assert_eq!(w.get_block(flowers), Some(with_segments(WILDFLOWERS, 2)));
        w.set_block(flowers, with_segments(WILDFLOWERS, 4));
        assert!(w.apply_bone_meal(flowers));
        assert_eq!(w.get_block(flowers), Some(with_segments(WILDFLOWERS, 4)));
        assert!(w.drops.iter().any(|(_, s)| s.item == Item::from_block(WILDFLOWERS)));

        let litter = IVec3::new(12, 80, 12);
        w.set_block(litter - IVec3::Y, Block::DIRT);
        w.set_block(litter, LEAF_LITTER);
        w.set_block(litter - IVec3::Y, Block::AIR);
        assert_eq!(w.get_block(litter), Some(Block::AIR), "leaf litter needs ground");
    }

    /// Tall dry grass is one block (`TallDryGrassBlock`): it is placed and
    /// grows under a ceiling, and is outlined 14 pixels wide and as high as
    /// its cell; short dry grass 12 wide and 10 high.
    #[test]
    fn tall_dry_grass_is_one_block() {
        let mut w = world();
        let at = IVec3::new(4, 80, 4);
        for dy in [-1, 1] {
            w.set_block(at + IVec3::Y * dy, Block::SAND);
        }
        w.set_block(at + IVec3::Y, Block::STONE);
        w.set_block(at, SHORT_DRY_GRASS);
        let outline = |w: &World| {
            let (min, max) = w.outline(at);
            (min.map(|c| c * 16.0), max.map(|c| c * 16.0))
        };
        assert_eq!(outline(&w), ([2.0, 0.0, 2.0], [14.0, 10.0, 14.0]));
        assert!(w.apply_bone_meal(at), "there is stone right above");
        assert_eq!(w.get_block(at), Some(TALL_DRY_GRASS));
        assert_eq!(w.get_block(at + IVec3::Y), Some(Block::STONE));
        assert_eq!(outline(&w), ([1.0, 0.0, 1.0], [15.0, 16.0, 15.0]));
    }

    /// The cell above it that a save from before holds, and that generation
    /// still makes. A loaded chunk has air there; were one put in a world,
    /// it's neither drawn nor pointed at, lets everything through and in,
    /// and goes with the grass, but not the grass with it.
    #[test]
    fn the_old_upper_half_is_as_good_as_air() {
        use crate::particles::Request;
        use glam::DVec3;
        let mut w = world();
        let at = IVec3::new(4, 80, 4);
        let above = at + IVec3::Y;
        let old = |w: &mut World| {
            w.set_block(at - IVec3::Y, Block::SAND);
            w.set_block(above, TALL_DRY_GRASS_TOP);
            w.set_block(at, TALL_DRY_GRASS);
            w.set_block(above, TALL_DRY_GRASS_TOP);
            assert_eq!(w.get_block(above), Some(TALL_DRY_GRASS_TOP));
        };
        old(&mut w);
        let top = TALL_DRY_GRASS_TOP;
        assert!(!top.is_targetable() && !top.is_solid() && top.is_replaceable() && top.light_opacity() == 0);
        let eye = above.as_dvec3() + DVec3::new(0.5, 0.5, 5.0);
        assert_eq!(w.raycast(eye, -DVec3::Z, 10.0), None, "nothing to hit");
        // Something put in its place leaves the grass.
        w.set_block(above, Block::STONE);
        assert_eq!(w.get_block(at), Some(TALL_DRY_GRASS));
        w.set_block(above, Block::AIR);
        assert_eq!(w.get_block(at), Some(TALL_DRY_GRASS));
        // It goes with the grass, with no drop and no dust of its own.
        old(&mut w);
        w.drops.clear();
        w.particles.drain().for_each(std::mem::drop);
        w.set_block(at, Block::AIR);
        assert_eq!(w.get_block(above), Some(Block::AIR));
        assert!(w.drops.is_empty(), "{:?}", w.drops);
        let shown: Vec<_> = w.particles.drain().collect();
        assert!(matches!(shown[..], [Request::Break { cell, block: TALL_DRY_GRASS }] if cell == at), "{shown:?}");
    }

    #[test]
    fn every_state_survives_save_and_reload() {
        use crate::world::chunk::ChunkData;
        use crate::world::storage::{LevelInfo, Storage};
        let states: Vec<Block> = (FIRST..END).filter(|&i| registry(i).is_some()).map(Block).collect();
        assert_eq!(states.len(), 4 + 4 + 6);
        let dir = std::env::temp_dir().join(format!("voxelcraft-biome-plants-{}", std::process::id()));
        let storage = Storage::new(&dir);
        let mut chunk = ChunkData::Uniform(Block::STONE);
        for (i, b) in states.iter().enumerate() {
            chunk.set(i, 5, 3, *b);
        }
        let pos = IVec3::new(2, -2, -7);
        storage
            .save(&LevelInfo { seed: 1, player: None, props: Default::default() }, &[(pos, std::sync::Arc::new(chunk))])
            .unwrap();
        let loaded = storage.load_chunks().unwrap();
        for (i, b) in states.iter().enumerate() {
            assert_eq!(loaded[&pos].get(i, 5, 3), *b);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
