//! Java 26.4.1 `Heightmap.Types`. These tags are independent of collision,
//! skylight and one another. A fluid can count even in an untagged block.
use super::{
    block::{Block, STATE_CAPACITY},
    chunk::{CHUNK_BITS, CHUNK_SIZE, CHUNK_SIZE_I, local_of},
    terrain::Generation,
};
use crate::datapack::game_tags::{self, BlockTag};
use glam::IVec3;
use rustc_hash::FxHashSet;
use std::sync::OnceLock;

impl super::World {
    /// `Level.getHeight`: one above the highest matching block, or the
    /// bottom of the level. Query loaded rows only, like `get_block`.
    pub fn heightmap(&self, map: Heightmap, x: i32, z: i32) -> i32 {
        self.top_matching(x, z, |b| map.includes(b)).map_or(self.min_y(), |y| y + 1)
    }

    /// Scan each loaded row once, skipping uniform sections in one check.
    /// The result here is the block's y, before `Level.getHeight` adds 1.
    pub(super) fn top_matching(&self, x: i32, z: i32, includes: impl Fn(Block) -> bool) -> Option<i32> {
        let l = local_of(IVec3::new(x, 0, z));
        for cy in self.generator.dimension.chunk_rows().rev() {
            let c = IVec3::new(x >> CHUNK_BITS, cy, z >> CHUNK_BITS);
            let Some(slot) = self.chunks.get(&c) else { continue };
            if let Some(b) = slot.data.uniform() {
                if includes(b) {
                    return Some((cy + 1) * CHUNK_SIZE_I - 1);
                }
                continue;
            }
            for y in (0..CHUNK_SIZE).rev() {
                if includes(slot.data.get(l.x as usize, y, l.z as usize)) {
                    return Some(cy * CHUNK_SIZE_I + y as i32);
                }
            }
        }
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heightmap {
    WorldSurface,
    MotionBlocking,
    MotionBlockingNoLeaves,
    OceanFloor,
}

impl Heightmap {
    /// Heightmap names used by feature predicates and placement modifiers.
    /// A running level reads a live column even for a worldgen name.
    pub(super) fn for_feature(kind: &str) -> Self {
        match kind {
            "WORLD_SURFACE" | "WORLD_SURFACE_WG" => Self::WorldSurface,
            "OCEAN_FLOOR" | "OCEAN_FLOOR_WG" => Self::OceanFloor,
            "MOTION_BLOCKING" => Self::MotionBlocking,
            _ => Self::MotionBlockingNoLeaves,
        }
    }

    /// A running level uses the current packs' tags wherever they differ
    /// from the built-in ones.
    pub fn includes(self, b: Block) -> bool {
        self.includes_with(b, |b, no_leaves| {
            game_tags::block_or(TAGS[usize::from(no_leaves)], b, || builtin_tagged(b, no_leaves))
        })
    }

    fn includes_with(self, b: Block, tagged: impl FnOnce(Block, bool) -> bool) -> bool {
        match self {
            Self::WorldSurface => b != Block::AIR,
            Self::OceanFloor => tagged(b, false),
            Self::MotionBlocking => b.holds_water() || b.is_lava() || tagged(b, false),
            Self::MotionBlockingNoLeaves => b.holds_water() || b.is_lava() || tagged(b, true),
        }
    }

    /// Unedited chunks regenerate for the life of a world. Use the same
    /// built-in tags before and after a pack reload, including when a flat
    /// world's base heights were cached before the reload.
    pub(crate) fn generated(self, generation: Generation, b: Block) -> bool {
        if generation >= Generation::V13 {
            return self.includes_with(b, builtin_tagged);
        }
        // Generations 1–12 keep the 26.3 weather table and old leaf filter.
        match self {
            Self::WorldSurface => b != Block::AIR,
            Self::OceanFloor => legacy_blocks_motion(b),
            Self::MotionBlocking => b.holds_water() || b.is_lava() || legacy_blocks_motion(b),
            Self::MotionBlockingNoLeaves => !b.is_leaves() && Self::MotionBlocking.generated(generation, b),
        }
    }
}

const TAGS: [BlockTag; 2] = [BlockTag::BlocksMotionInHeightmap, BlockTag::BlocksMotionInHeightmapNoLeaves];

fn builtin_tagged(b: Block, no_leaves: bool) -> bool {
    static STATES: OnceLock<Box<[[bool; 2]]>> = OnceLock::new();
    let states = STATES.get_or_init(|| {
        crate::mods::content::seal();
        let names = TAGS.map(|tag| {
            crate::commands::tags::builtin_tag_ids("block", tag.name()).into_iter().collect::<FxHashSet<_>>()
        });
        (0..STATE_CAPACITY)
            .map(|i| {
                let id = crate::commands::blocks::state_java_id(Block(i as u16));
                std::array::from_fn(|j| id.is_some_and(|id| names[j].contains(id)))
            })
            .collect()
    });
    states.get(usize::from(b.0)).is_some_and(|tags| tags[usize::from(no_leaves)])
}

fn legacy_blocks_motion(b: Block) -> bool {
    static STATES: OnceLock<Box<[bool; STATE_CAPACITY]>> = OnceLock::new();
    let states = STATES.get_or_init(|| {
        crate::mods::content::seal();
        let data: serde_json::Value =
            serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/lightning_weather.min.json")))
                .expect("pinned weather tags");
        let names: FxHashSet<&str> = data["motion_blocking"]
            .as_array()
            .expect("motion tag")
            .iter()
            .filter_map(serde_json::Value::as_str)
            .collect();
        (0..STATE_CAPACITY)
            .map(|i| names.contains(crate::content::mining::reference_name(Block(i as u16).base())))
            .collect::<Vec<_>>()
            .into_boxed_slice()
            .try_into()
            .unwrap()
    });
    states.get(usize::from(b.0)).copied().unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::Heightmap::*;
    use super::*;

    #[test]
    fn both_heightmap_tags_match_the_java_26_4_1_server() {
        // FNV-1a of the server's data/minecraft/tags/block definitions,
        // expanded recursively, one sorted unique path and LF per line.
        for (tag, count, expected) in [
            (BlockTag::BlocksMotionInHeightmap, 1024, 0x0293_7364_8c9f_12bf),
            (BlockTag::BlocksMotionInHeightmapNoLeaves, 1010, 0xcfa1_c126_3457_92b3),
        ] {
            let mut ids = crate::commands::tags::builtin_tag_ids("block", tag.name());
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(ids.len(), count, "{tag:?}");
            let mut hash = 0xcbf2_9ce4_8422_2325_u64;
            for byte in ids.iter().flat_map(|id| id.bytes().chain(std::iter::once(b'\n'))) {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
            }
            assert_eq!(hash, expected, "{tag:?}");
        }
    }

    #[test]
    fn motion_tags_and_fluids_are_independent_of_collision() {
        let plate = crate::java_registry::block("stone_pressure_plate", "").unwrap();
        let snow = crate::world::overworld_blocks::SNOW_LAYER;
        assert!(!crate::physics::has_collision(plate));
        assert!(crate::physics::has_collision(crate::world::overworld_blocks::snow_layer(8)));
        let leaves = Block::LEAVES;
        assert!(leaves.with_water(true).is_waterlogged());
        for (b, floor, motion, ground) in [
            (Block::AIR, false, false, false),
            (plate, true, true, true),
            (snow, false, false, false),
            (Block::TORCH, false, false, false),
            (Block::WATER, false, true, true),
            (Block::flowing_water(2), false, true, true),
            (Block::LAVA, false, true, true),
            (leaves, true, true, false),
            (leaves.with_water(true), true, true, true),
            (crate::world::ice_blocks::BRITTLE_ICE, true, true, true),
            (crate::world::ice_blocks::ICICLE, true, true, true),
        ] {
            for (map, expected) in [
                (WorldSurface, b != Block::AIR),
                (OceanFloor, floor),
                (MotionBlocking, motion),
                (MotionBlockingNoLeaves, ground),
            ] {
                assert_eq!(map.includes(b), expected, "live {map:?} {b:?}");
                assert_eq!(map.generated(Generation::V13, b), expected, "generated {map:?} {b:?}");
            }
        }
    }

    #[test]
    fn weather_flight_and_growth_use_their_own_maps_on_the_same_column() {
        use crate::entity::MobWorld;
        use crate::world::{
            World, java_feature::Level, java_growth::Growing, redstone_order::flags::STRICT, terrain::Generator,
        };
        let mut w = World::new_headless(std::sync::Arc::new(Generator::new(9)), Default::default(), 2);
        w.load_test_column(glam::IVec2::ZERO, -35);
        let p = IVec3::new(2, 250, 7);
        assert!(w.edit_exact_flags(p, Block::LEAVES, STRICT));
        assert!(w.edit_exact_flags(p + IVec3::Y * 30, crate::world::overworld_blocks::snow_layer(8), STRICT));
        assert_eq!(w.world_surface_height(2, 7), Some(280));
        assert_eq!(w.weather_surface(2, 7), Some(250));
        assert_eq!(w.motion_blocking_height(2, 7), 251);
        assert_eq!(w.heightmap(MotionBlockingNoLeaves, 2, 7), -34);
        let mut growth = Growing { world: &mut w };
        assert_eq!(growth.ground_top(2, 7), -34);
        assert_eq!(growth.heightmap("MOTION_BLOCKING", 2, 7), 251);
        assert_eq!(growth.heightmap("WORLD_SURFACE", 2, 7), 281);
        assert!(w.edit_exact_flags(p, Block::LEAVES.with_water(true), STRICT));
        assert_eq!(w.heightmap(MotionBlockingNoLeaves, 2, 7), 251);
        assert_eq!(Growing { world: &mut w }.ground_top(2, 7), 251);
        assert!(w.edit_exact_flags(p, Block::WATER, STRICT));
        assert_eq!(w.heightmap(OceanFloor, 2, 7), -34);
        assert_eq!(Growing { world: &mut w }.heightmap("OCEAN_FLOOR", 2, 7), -34);
        assert_eq!(w.heightmap(MotionBlocking, 2, 7), 251);
        assert_eq!(w.heightmap(MotionBlocking, 40, 40), w.min_y());
    }
}
