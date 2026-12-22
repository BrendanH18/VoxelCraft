//! v1.14 Track 2: the soils a plant takes in a running world (Java 26.4.1
//! `VegetationBlock.mayPlaceOn`, `DryVegetationBlock.mayPlaceOn` and
//! `SugarCaneBlock.canSurvive`): every block of the tag that supports it, so
//! grass grows on moss and a sapling on podzol.
//!
//! [`Block::can_stay_on`] knows only grass, dirt and sand for the oldest
//! plants. World generation asks it too, and what an existing world generates
//! must not change, so its answer stays and this one adds to it where a
//! player, a mob or bone meal places a plant and where one loses its ground.

use std::sync::LazyLock;

use super::block::{Block, StateSet};
use crate::commands::blocks::state_java_id;
use crate::datapack::game_tags::{BlockTag, plant_support, support_tag};

const TAGS: [BlockTag; 3] =
    [BlockTag::SupportsVegetation, BlockTag::SupportsDryVegetation, BlockTag::SupportsSugarCane];

/// Whether `plant` stands on `below`. A pack that changed the plant's tag for
/// that block decides alone, as in [`Block::can_stay_on`].
pub fn stands_on(plant: Block, below: Block) -> bool {
    static SOILS: LazyLock<[(StateSet, StateSet); 3]> = LazyLock::new(|| {
        TAGS.map(|tag| {
            let soils = crate::datapack::active::builtin_tag("block", tag.name()).unwrap_or_default();
            let upper = |b: Block| matches!(super::overworld_blocks::double_of(b), Some((_, true)));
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::IVec3;

    use super::*;
    use crate::world::World;
    use crate::world::overworld_blocks as ob;

    fn named(id: &str) -> Block {
        crate::java_registry::block(id, "").unwrap()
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
