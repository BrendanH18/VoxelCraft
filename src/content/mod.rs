//! Shared content tags and integration metadata, independent of client devices.
//! Start with planks and furnace fuels; other integrations migrate with fixtures.
use crate::{item::Item, world::block::Block};

pub mod advanced_tooltip;
pub mod banner_patterns;
pub mod big_art;
pub mod block_item_sprites;
pub mod books;
pub mod bundle;
pub mod chorus;
pub mod compost;
pub mod consumption;
pub mod farm_variant;
/// v1.14 Track 13: the salmon's sizes and the tropical fish's varieties.
pub mod fish_variant;
pub mod fishing;
pub mod fuel;
pub mod goat_horn;
pub mod grass_items;
pub mod harness;
/// v1.9 Track 3: the ice ball.
pub mod ice_ball;
pub mod interaction;
pub mod item_display;
pub mod item_models;
/// v1.14 Track 7: how an item in use is held.
pub mod item_use;
pub mod mining;
pub mod model_art;
/// v1.12 Track 4: the mount screen's empty-slot sprites.
pub mod mount_slots;
pub mod placement;
// v1.14 Track 7: the pictures laid over a whole view.
pub mod potion_icons;
pub mod screen_art;
pub mod spawn_egg;
pub mod spyglass;
pub mod tooltip;
pub mod trim;
// v1.5 Track 1: wolf coats.
pub mod wolf_variant;
// v0.16 Track B: flight and storage.
pub mod elytra;
pub mod fireworks;
pub mod shulker_box;

/// All implemented plank ingredients. Oak stays first for recipe-book previews.
/// Nether planks are valid ingredients but explicitly are not furnace fuels.
pub const PLANKS: [Item; 13] = [
    Item::from_block(Block::PLANKS),
    Item::from_block(Block::SPRUCE_PLANKS),
    Item::from_block(Block::BIRCH_PLANKS),
    Item::from_block(Block::JUNGLE_PLANKS),
    Item::from_block(Block::ACACIA_PLANKS),
    Item::from_block(Block::DARK_OAK_PLANKS),
    Item::from_block(Block::MANGROVE_PLANKS),
    Item::from_block(Block::CHERRY_PLANKS),
    Item::from_block(crate::world::nether_biome_blocks::CRIMSON_PLANKS),
    Item::from_block(crate::world::nether_biome_blocks::WARPED_PLANKS),
    Item::from_block(crate::world::overworld_blocks::PALE_OAK_PLANKS),
    Item::from_block(crate::world::overworld_blocks::BAMBOO_PLANKS),
    Item::from_block(crate::world::wood::poplar::PLANKS),
];

pub fn burnable_planks(item: Item) -> bool {
    PLANKS.contains(&item)
        && !matches!(
            item.block(),
            Some(crate::world::nether_biome_blocks::CRIMSON_PLANKS | crate::world::nether_biome_blocks::WARPED_PLANKS)
        )
}
