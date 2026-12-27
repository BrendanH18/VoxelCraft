//! v1.14 Track 2: the soils a plant takes in a running world (Java 26.4.1
//! `VegetationBlock.mayPlaceOn`, `DryVegetationBlock.mayPlaceOn`,
//! `SugarCaneBlock.canSurvive`, `BambooStalkBlock.canSurvive` and the Nether
//! plants' `mayPlaceOn`): every block of the tag that supports it, so grass
//! grows on moss, a sapling on podzol and bamboo on red sand.
//!
//! [`Block::can_stay_on`] knows fewer soils for some plants. World generation
//! asks it too, and what an existing world generates must not change, so its
//! answer stays and this one adds to it where a player, a mob or bone meal
//! places a plant and where one loses its ground.

use std::sync::LazyLock;

use glam::IVec3;

use super::block::{Block, StateSet};
use super::mount_states::face_sturdy;
use super::nether_biome_blocks::Vine;
use super::{overworld_blocks as ob, plant_ages};
use crate::commands::blocks::state_java_id;
use crate::datapack::game_tags::{BlockTag, block_or, plant_support, support_tag};

/// The tags of the plants [`Block::can_stay_on`] refuses some soil.
const TAGS: [BlockTag; 9] = [
    BlockTag::SupportsVegetation,
    BlockTag::SupportsDryVegetation,
    BlockTag::SupportsSugarCane,
    BlockTag::SupportsBamboo,
    BlockTag::SupportsNetherSprouts,
    BlockTag::SupportsWarpedRoots,
    BlockTag::SupportsCrimsonRoots,
    BlockTag::SupportsWarpedFungus,
    BlockTag::SupportsCrimsonFungus,
];

/// Whether `plant` stands on `below` in a running world.
pub fn stands_on(plant: Block, below: Block) -> bool {
    // TurtleEggBlock only needs sand to hatch. Like Block, it stays even
    // when the block beneath it changes (e.g. brushing suspicious sand).
    if ob::egg_count(plant).is_some() {
        return true;
    }
    // Java 26.4.1 GrowingPlantBlock.canSurvive accepts another head as
    // well as a body, before the neighbour turns that head into a body.
    if plant_ages::is_kelp(plant) {
        return !block_or(BlockTag::CannotSupportKelp, below, || below == Block::MAGMA)
            && (plant_ages::is_kelp(below) || face_sturdy(below, IVec3::Y));
    }
    if matches!(Vine::of(plant), Some((Vine::Twisting, _))) {
        return Vine::Twisting.supported_by(below);
    }
    if matches!(plant, ob::SEAGRASS | ob::TALL_SEAGRASS) {
        return !block_or(BlockTag::CannotSupportSeagrass, below, || below == Block::MAGMA)
            && face_sturdy(below, IVec3::Y);
    }
    static SOILS: LazyLock<[(StateSet, StateSet); TAGS.len()]> = LazyLock::new(|| {
        TAGS.map(|tag| {
            let soils = crate::datapack::active::builtin_tag("block", tag.name()).unwrap_or_default();
            let upper = |b: Block| matches!(super::overworld_blocks::generated_double_of(b), Some((_, true)));
            (
                StateSet::of(|b| state_java_id(b).and_then(support_tag) == Some(tag) && !upper(b)),
                StateSet::of(|b| state_java_id(b).is_some_and(|id| soils.iter().any(|s| s == id))),
            )
        })
    });
    plant.can_stay_on(below)
        || SOILS.iter().any(|(plants, soils)| plants.has(plant) && soils.has(below))
            && plant_support(plant, below).is_none()
}

/// Ceiling support for cave vines during play. Superflat decoration
/// retains the original `overworld_blocks::hangs_from` rules.
pub(super) fn supports_cave_vines(above: Block) -> bool {
    plant_ages::is_cave_vines(above) || face_sturdy(above, IVec3::NEG_Y)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::world::World;

    fn named(id: &str) -> Block {
        crate::java_registry::block(id, "").unwrap()
    }

    /// Java 26.4.1 `canSurvive` on the two vertical faces of slabs
    /// and every stair shape. A double slab supports both directions.
    #[test]
    fn growing_plants_check_the_entire_face_they_touch() {
        use crate::world::block::Facing;
        use crate::world::slab_stair_states::{Slab, SlabType, StairShape, Stairs, slab_id, stairs_id};
        let check = |support, up, down| {
            for plant in [ob::KELP, ob::KELP_PLANT, ob::SEAGRASS, ob::TALL_SEAGRASS] {
                assert_eq!(stands_on(plant, support), up && support != Block::MAGMA, "{plant:?} on {support:?}");
            }
            assert_eq!(supports_cave_vines(support), down, "{support:?}");
            assert_eq!(stands_on(Vine::Twisting.plant(), support), up, "{support:?}");
            assert_eq!(Vine::Weeping.supported_by(support), down, "{support:?}");
        };
        for wet in [false, true] {
            for kind in [SlabType::Top, SlabType::Bottom, SlabType::Double] {
                check(slab_id(Slab { family: 2, kind, wet }), kind != SlabType::Bottom, kind != SlabType::Top);
            }
            for shape in StairShape::ALL {
                for facing in Facing::ALL {
                    for top in [false, true] {
                        check(stairs_id(Stairs { family: 0, facing, top, shape, wet }), top, !top);
                    }
                }
            }
        }
        check(Block::MAGMA, true, true);
        check(Block::OAK_FENCE, false, false);
    }

    /// `#supports_vegetation`, `#supports_dry_vegetation` and
    /// `#supports_sugar_cane` of 26.4.1.
    #[test]
    fn plants_stand_on_every_soil_of_their_tag() {
        let earth = [
            "dirt",
            "coarse_dirt",
            "rooted_dirt",
            "grass_block",
            "podzol",
            "mycelium",
            "moss_block",
            "pale_moss_block",
            "mud",
            "muddy_mangrove_roots",
        ];
        for soil in earth.into_iter().chain(["farmland", "sand", "red_sand", "terracotta", "stone", "oak_planks"]) {
            let (is_earth, is_farm) = (earth.contains(&soil), soil == "farmland");
            let is_sand = matches!(soil, "sand" | "red_sand");
            for (plant, ok) in [
                ("short_grass", is_earth || is_farm),
                ("dandelion", is_earth || is_farm),
                ("blue_orchid", is_earth || is_farm),
                ("spruce_sapling", is_earth || is_farm),
                ("tall_grass", is_earth || is_farm),
                ("dead_bush", is_earth || is_farm || is_sand || soil == "terracotta"),
                ("sugar_cane", is_earth || is_sand),
            ] {
                assert_eq!(stands_on(named(plant), named(soil)), ok, "{plant} on {soil}");
            }
        }
        // The upper half of a double plant stands on its lower half alone.
        assert!(!stands_on(Block(ob::DOUBLE_TALL_GRASS.0 + 1), Block::DIRT));
    }

    /// Every plant that stands by a tag alone (`canSurvive`, `mayPlaceOn`)
    /// takes every block of it.
    #[test]
    fn every_plant_stands_on_every_block_of_its_tag() {
        let mut refused = Vec::new();
        let mut plants = std::collections::BTreeSet::new();
        for b in (0..crate::world::block::STATE_CAPACITY as u16).map(Block) {
            let Some((id, tag)) = state_java_id(b).and_then(|id| Some((id, support_tag(id)?))) else { continue };
            if !plants.insert(id) {
                continue;
            }
            for soil in crate::datapack::active::builtin_tag("block", tag.name()).unwrap() {
                if !stands_on(named(id), named(soil)) {
                    refused.push(format!("{id} on {soil}"));
                }
            }
        }
        assert!(plants.len() > 60, "{}", plants.len());
        assert!(refused.is_empty(), "{refused:?}");
    }

    /// What stands stays when its ground is looked at again, and goes when
    /// that turns to something it doesn't take.
    #[test]
    fn grass_on_moss_stays_until_the_moss_goes() {
        let mut w = World::new_headless(Arc::new(crate::world::terrain::Generator::new(5)), Default::default(), 2);
        let p = IVec3::new(6, 70, 6);
        let air = crate::world::chunk::ChunkData::Uniform(Block::AIR);
        w.insert_chunk(IVec3::new(0, 2, 0), Arc::new(air), false);
        w.set_block(p, ob::MOSS_BLOCK);
        w.set_block(p + IVec3::Y, Block::TALL_GRASS);
        w.set_block(p, ob::PODZOL);
        assert_eq!(w.get_block(p + IVec3::Y), Some(Block::TALL_GRASS));
        w.set_block(p, Block::STONE);
        assert_eq!(w.get_block(p + IVec3::Y), Some(Block::AIR));
    }
}
