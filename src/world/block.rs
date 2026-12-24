//! Block registry: ids, render classification and per-face texture layers.
//!
//! Block properties live in a 32,768-entry static table so hot loops (meshing,
//! physics) resolve them with a single indexed load instead of a `match`.

use crate::item::{Item, ToolKind};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
#[repr(transparent)]
pub struct Block(pub u16);

/// Registry capacity; state IDs are append-only and must be below this bound.
pub const STATE_CAPACITY: usize = 32768;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RenderKind {
    /// Never rendered (air).
    Invisible,
    /// Fully opaque cube: hides neighbouring faces and casts ambient occlusion.
    Opaque,
    /// Alpha-tested (leaves, glass). Rendered in the opaque pass with `discard`.
    Cutout,
    /// Alpha-blended (water). Rendered last, sorted back to front.
    Translucent,
    /// Two crossed diagonal planes (plants, torches): alpha-tested, drawn
    /// from both sides, never hides or occludes neighbours.
    Cross,
    /// Built from a few boxes smaller than the cell (stairs, fences, doors;
    /// see `world::shape`). Never hides or occludes neighbours.
    Shaped,
    /// A registered block with a sprite but no terrain model. Water in
    /// the same cell is still rendered.
    Undrawn,
}

#[derive(Clone, Copy, Debug)]
pub struct BlockInfo {
    pub kind: RenderKind,
    /// Participates in collision and can be targeted by the crosshair.
    pub solid: bool,
    /// Hide faces between two blocks of this same type (glass, water).
    pub self_cull: bool,
    /// Texture layer per face, ordered +X, -X, +Y, -Y, +Z, -Z.
    pub tex: [u16; 6],
    /// Holds water ([`Block::is_waterlogged`]); kept here because meshing
    /// asks for every face and already has this entry in cache.
    pub waterlogged: bool,
}

#[derive(Clone, Copy)]
pub(super) struct RawBlockInfo {
    pub name: &'static str,
    pub tex: [u16; 6],
    info: BlockInfo,
}

/// Texture array layers. Must match the generators in `render::textures`.
pub mod tex {
    pub const STONE: u16 = 0;
    pub const DIRT: u16 = 1;
    pub const GRASS_TOP: u16 = 2;
    pub const GRASS_SIDE: u16 = 3;
    pub const SAND: u16 = 4;
    pub const WATER: u16 = 5;
    pub const LOG_SIDE: u16 = 6;
    pub const LOG_TOP: u16 = 7;
    pub const LEAVES: u16 = 8;
    pub const PLANKS: u16 = 9;
    pub const COBBLESTONE: u16 = 10;
    pub const GLASS: u16 = 11;
    pub const BEDROCK: u16 = 12;
    pub const GRAVEL: u16 = 13;
    pub const SNOW: u16 = 14;
    pub const SNOWY_GRASS_SIDE: u16 = 15;
    pub const COAL_ORE: u16 = 16;
    pub const IRON_ORE: u16 = 17;
    pub const GOLD_ORE: u16 = 18;
    pub const DIAMOND_ORE: u16 = 19;
    pub const CACTUS_SIDE: u16 = 20;
    pub const CACTUS_TOP: u16 = 21;
    pub const BRICKS: u16 = 22;
    pub const SANDSTONE_SIDE: u16 = 23;
    pub const SANDSTONE_TOP: u16 = 24;
    pub const GLOWSTONE: u16 = 25;
    pub const SPRUCE_LEAVES: u16 = 26;
    // HUD icons.
    pub const HEART_FULL: u16 = 27;
    pub const HEART_HALF: u16 = 28;
    pub const HEART_EMPTY: u16 = 29;
    pub const BUBBLE: u16 = 30;
    /// Block-breaking crack overlays, stages 0..10.
    pub const CRACK_0: u16 = 31;
    pub const CRACK_STAGES: u8 = 10;
    // Cross-shaped plants and torches.
    pub const TALL_GRASS: u16 = 41;
    pub const DANDELION: u16 = 42;
    pub const POPPY: u16 = 43;
    pub const DEAD_BUSH: u16 = 44;
    pub const TORCH: u16 = 45;
    pub const LAVA: u16 = 46;
    pub const OBSIDIAN: u16 = 47;
    pub const WOOL: u16 = 48;
    pub const TABLE_TOP: u16 = 49;
    pub const TABLE_SIDE: u16 = 50;
    pub const FURNACE_FRONT: u16 = 51;
    pub const FURNACE_LIT: u16 = 52;
    pub const FURNACE_TOP: u16 = 53;
    // Hunger bar icons.
    pub const FOOD_FULL: u16 = 54;
    pub const FOOD_HALF: u16 = 55;
    pub const FOOD_EMPTY: u16 = 56;
    pub const FURNACE_SIDE: u16 = 57;
    pub const CHEST_TOP: u16 = 58;
    pub const CHEST_SIDE: u16 = 59;
    pub const CHEST_FRONT: u16 = 60;
    pub const FARMLAND: u16 = 61;
    pub const WET_FARMLAND: u16 = 62;
    /// Wheat growth stages 0..8.
    pub const WHEAT_0: u16 = 63;
    pub const OAK_SAPLING: u16 = 71;
    pub const SPRUCE_SAPLING: u16 = 72;
    pub const BED_TOP_FOOT: u16 = 73;
    pub const BED_TOP_HEAD: u16 = 74;
    pub const BED_SIDE_FOOT: u16 = 75;
    pub const BED_SIDE_HEAD: u16 = 76;
    pub const NETHERRACK: u16 = 77;
    pub const SOUL_SAND: u16 = 78;
    pub const QUARTZ_ORE: u16 = 79;
    pub const NETHER_BRICKS: u16 = 80;
    pub const PORTAL: u16 = 81;
    pub const TNT_SIDE: u16 = 82;
    pub const TNT_TOP: u16 = 83;
    pub const TNT_BOTTOM: u16 = 84;
    pub const LADDER: u16 = 85;
    pub const DOOR_TOP: u16 = 86;
    pub const DOOR_BOTTOM: u16 = 87;
    /// The player's arm in first person.
    pub const SKIN: u16 = 88;
    /// Seven flame animation frames.
    pub const FIRE_0: u16 = 89;
    pub const FIRE_FRAMES: u8 = 7;
    /// v1.0 final track F3: Java's second fire texture (`fire_1`, and
    /// `soul_fire_1` in soul fire's colours), seven frames packed one per
    /// colour channel into three layers (`render::textures::fire_1`).
    pub const FIRE_1: u16 = 4088;
    pub const FIRE_1_END: u16 = FIRE_1 + 3;
    pub const SPRUCE_LOG_SIDE: u16 = 96;
    pub const SPRUCE_LOG_TOP: u16 = 97;
    pub const BIRCH_LOG_SIDE: u16 = 98;
    pub const BIRCH_LOG_TOP: u16 = 99;
    pub const JUNGLE_LOG_SIDE: u16 = 100;
    pub const JUNGLE_LOG_TOP: u16 = 101;
    pub const ACACIA_LOG_SIDE: u16 = 102;
    pub const ACACIA_LOG_TOP: u16 = 103;
    pub const BIRCH_LEAVES: u16 = 104;
    pub const JUNGLE_LEAVES: u16 = 105;
    pub const ACACIA_LEAVES: u16 = 106;
    pub const SPRUCE_PLANKS: u16 = 107;
    pub const BIRCH_PLANKS: u16 = 108;
    pub const JUNGLE_PLANKS: u16 = 109;
    pub const ACACIA_PLANKS: u16 = 110;
    pub const BIRCH_SAPLING: u16 = 111;
    pub const JUNGLE_SAPLING: u16 = 112;
    pub const ACACIA_SAPLING: u16 = 113;
    pub const RED_SAND: u16 = 114;
    /// Plain terracotta, then the six dyed colours (see `Block::TERRACOTTA`).
    pub const TERRACOTTA: u16 = 115;
    pub const CLAY: u16 = 122;
    pub const SUGAR_CANE: u16 = 123;
    pub const PUMPKIN_SIDE: u16 = 124;
    pub const PUMPKIN_TOP: u16 = 125;
    pub const MELON_SIDE: u16 = 126;
    pub const MELON_TOP: u16 = 127;
    pub const FERN: u16 = 128;
    pub const BLUE_ORCHID: u16 = 129;
    pub const ICE: u16 = 130;
    /// Biome-coloured copies of [`FOLIAGE`] textures: for each foliage
    /// group from 1 (see `terrain::Biome::foliage`), one layer per entry.
    pub const FOLIAGE_0: u16 = 131;
    pub const FOLIAGE: [u16; 5] = [GRASS_TOP, GRASS_SIDE, LEAVES, TALL_GRASS, FERN];
    pub const FOLIAGE_GROUPS: u8 = 5;
    /// v1.0 second gap round R7c: the dappled forest's own group (Java's
    /// fixed `grass_color` and `foliage_color`), whose tinted copies of
    /// [`FOLIAGE`] are in R7's layers from 4352 (the groups above end at
    /// [`END_STONE`]).
    pub const DAPPLED: u8 = 5;
    pub const DAPPLED_0: u16 = 4352;
    pub const DAPPLED_END: u16 = DAPPLED_0 + FOLIAGE.len() as u16;
    pub const END_STONE: u16 = FOLIAGE_0 + (FOLIAGE_GROUPS as u16 - 1) * FOLIAGE.len() as u16;
    pub const SPAWNER: u16 = END_STONE + 1;
    /// Nether wart's three looks: ages 0-1, age 2 and ripe (age 3).
    pub const NETHER_WART_0: u16 = SPAWNER + 1;
    /// The brewing stand's sides and top: its rod down the middle columns
    /// and its stone plates along the bottom (shaped boxes sample a texture
    /// by their position in the cell).
    pub const BREWING_SIDE: u16 = NETHER_WART_0 + 3;
    pub const BREWING_TOP: u16 = BREWING_SIDE + 1;
    /// Stone bricks: plain, mossy and cracked.
    pub const STONE_BRICKS: u16 = BREWING_TOP + 1;
    pub const MOSSY_STONE_BRICKS: u16 = STONE_BRICKS + 1;
    pub const CRACKED_STONE_BRICKS: u16 = STONE_BRICKS + 2;
    pub const IRON_BARS: u16 = STONE_BRICKS + 3;
    pub const BOOKSHELF: u16 = IRON_BARS + 1;
    pub const COBWEB: u16 = BOOKSHELF + 1;
    /// End portal frames: top and side, then the same with an eye of ender.
    pub const FRAME_TOP: u16 = COBWEB + 1;
    pub const FRAME_SIDE: u16 = FRAME_TOP + 1;
    pub const FRAME_EYE_TOP: u16 = FRAME_TOP + 2;
    pub const FRAME_EYE_SIDE: u16 = FRAME_TOP + 3;
    pub const END_PORTAL: u16 = FRAME_TOP + 4;
    pub const DRAGON_EGG: u16 = END_PORTAL + 1;
    pub const LAPIS_ORE: u16 = DRAGON_EGG + 1;
    pub const LAPIS_BLOCK: u16 = LAPIS_ORE + 1;
    /// The enchanting table's red cloth top and its 12-high sides (shaped
    /// boxes sample rows 4..16 of a side).
    pub const ENCHANT_TOP: u16 = LAPIS_BLOCK + 1;
    pub const ENCHANT_SIDE: u16 = ENCHANT_TOP + 1;
    pub const IRON_BLOCK: u16 = ENCHANT_SIDE + 1;
    /// Anvil body, then its top intact, chipped and damaged.
    pub const ANVIL: u16 = IRON_BLOCK + 1;
    pub const ANVIL_TOP: u16 = ANVIL + 1;
    pub const DEBRIS_SIDE: u16 = ANVIL_TOP + 3;
    pub const DEBRIS_TOP: u16 = DEBRIS_SIDE + 1;
    pub const NETHERITE_BLOCK: u16 = DEBRIS_TOP + 1;
    /// The smithing table: an iron top, dark wooden front and back (tongs)
    /// and sides (a hammer), and a plank bottom.
    pub const SMITHING_TOP: u16 = NETHERITE_BLOCK + 1;
    pub const SMITHING_FRONT: u16 = SMITHING_TOP + 1;
    pub const SMITHING_SIDE: u16 = SMITHING_TOP + 2;
    pub const SMITHING_BOTTOM: u16 = SMITHING_TOP + 3;
    pub const MOSSY_COBBLESTONE: u16 = SMITHING_BOTTOM + 1;
    pub const COPPER_ORE: u16 = MOSSY_COBBLESTONE + 1;
    pub const REDSTONE_ORE: u16 = COPPER_ORE + 1;
    pub const EMERALD_ORE: u16 = REDSTONE_ORE + 1;
    pub const RAW_IRON_BLOCK: u16 = EMERALD_ORE + 1;
    pub const RAW_GOLD_BLOCK: u16 = RAW_IRON_BLOCK + 1;
    pub const RAW_COPPER_BLOCK: u16 = RAW_GOLD_BLOCK + 1;
    pub const COPPER_BLOCK: u16 = RAW_COPPER_BLOCK + 1;
    pub const EMERALD_BLOCK: u16 = COPPER_BLOCK + 1;
    pub const GRANITE: u16 = EMERALD_BLOCK + 1;
    pub const POLISHED_GRANITE: u16 = GRANITE + 1;
    pub const DIORITE: u16 = POLISHED_GRANITE + 1;
    pub const POLISHED_DIORITE: u16 = DIORITE + 1;
    pub const ANDESITE: u16 = POLISHED_DIORITE + 1;
    pub const POLISHED_ANDESITE: u16 = ANDESITE + 1;
    pub const TUFF: u16 = POLISHED_ANDESITE + 1;
    pub const CALCITE: u16 = TUFF + 1;
    pub const SMOOTH_STONE: u16 = CALCITE + 1;
    pub const DEEPSLATE: u16 = SMOOTH_STONE + 1;
    pub const COBBLED_DEEPSLATE: u16 = DEEPSLATE + 1;
    pub const POLISHED_DEEPSLATE: u16 = COBBLED_DEEPSLATE + 1;
    pub const DEEPSLATE_COAL_ORE: u16 = POLISHED_DEEPSLATE + 1;
    pub const DEEPSLATE_IRON_ORE: u16 = DEEPSLATE_COAL_ORE + 1;
    pub const DEEPSLATE_COPPER_ORE: u16 = DEEPSLATE_IRON_ORE + 1;
    pub const DEEPSLATE_GOLD_ORE: u16 = DEEPSLATE_COPPER_ORE + 1;
    pub const DEEPSLATE_REDSTONE_ORE: u16 = DEEPSLATE_GOLD_ORE + 1;
    pub const DEEPSLATE_EMERALD_ORE: u16 = DEEPSLATE_REDSTONE_ORE + 1;
    pub const DEEPSLATE_LAPIS_ORE: u16 = DEEPSLATE_EMERALD_ORE + 1;
    pub const DEEPSLATE_DIAMOND_ORE: u16 = DEEPSLATE_LAPIS_ORE + 1;
    pub const DARK_OAK_LOG_SIDE: u16 = DEEPSLATE_DIAMOND_ORE + 1;
    pub const DARK_OAK_LOG_TOP: u16 = DARK_OAK_LOG_SIDE + 1;
    pub const MANGROVE_LOG_SIDE: u16 = DARK_OAK_LOG_TOP + 1;
    pub const MANGROVE_LOG_TOP: u16 = MANGROVE_LOG_SIDE + 1;
    pub const CHERRY_LOG_SIDE: u16 = MANGROVE_LOG_TOP + 1;
    pub const CHERRY_LOG_TOP: u16 = CHERRY_LOG_SIDE + 1;
    pub const DARK_OAK_PLANKS: u16 = CHERRY_LOG_TOP + 1;
    pub const MANGROVE_PLANKS: u16 = DARK_OAK_PLANKS + 1;
    pub const CHERRY_PLANKS: u16 = MANGROVE_PLANKS + 1;
    pub const DARK_OAK_DOOR_BOTTOM: u16 = CHERRY_PLANKS + 1;
    pub const DARK_OAK_DOOR_TOP: u16 = DARK_OAK_DOOR_BOTTOM + 1;
    pub const SPRUCE_DOOR_BOTTOM: u16 = DARK_OAK_DOOR_TOP + 1;
    pub const SPRUCE_DOOR_TOP: u16 = SPRUCE_DOOR_BOTTOM + 1;
    pub const BIRCH_DOOR_BOTTOM: u16 = SPRUCE_DOOR_TOP + 1;
    pub const BIRCH_DOOR_TOP: u16 = BIRCH_DOOR_BOTTOM + 1;
    pub const JUNGLE_DOOR_BOTTOM: u16 = BIRCH_DOOR_TOP + 1;
    pub const JUNGLE_DOOR_TOP: u16 = JUNGLE_DOOR_BOTTOM + 1;
    pub const ACACIA_DOOR_BOTTOM: u16 = JUNGLE_DOOR_TOP + 1;
    pub const ACACIA_DOOR_TOP: u16 = ACACIA_DOOR_BOTTOM + 1;
    pub const MANGROVE_DOOR_BOTTOM: u16 = ACACIA_DOOR_TOP + 1;
    pub const MANGROVE_DOOR_TOP: u16 = MANGROVE_DOOR_BOTTOM + 1;
    pub const CHERRY_DOOR_BOTTOM: u16 = MANGROVE_DOOR_TOP + 1;
    pub const CHERRY_DOOR_TOP: u16 = CHERRY_DOOR_BOTTOM + 1;
    pub const RAIL: u16 = CHERRY_DOOR_TOP + 1;
    pub const RAIL_EW: u16 = RAIL + 1;
    pub const RAIL_SE: u16 = RAIL + 2;
    pub const RAIL_SW: u16 = RAIL + 3;
    pub const RAIL_NW: u16 = RAIL + 4;
    pub const RAIL_NE: u16 = RAIL + 5;
    pub const BLACKSTONE: u16 = RAIL_NE + 1;
    pub const POLISHED_BLACKSTONE: u16 = BLACKSTONE + 1;
    pub const POLISHED_BLACKSTONE_BRICKS: u16 = POLISHED_BLACKSTONE + 1;
    pub const CRACKED_POLISHED_BLACKSTONE_BRICKS: u16 = POLISHED_BLACKSTONE_BRICKS + 1;
    pub const CHISELED_POLISHED_BLACKSTONE: u16 = CRACKED_POLISHED_BLACKSTONE_BRICKS + 1;
    pub const GILDED_BLACKSTONE: u16 = CHISELED_POLISHED_BLACKSTONE + 1;
    pub const BASALT_SIDE: u16 = GILDED_BLACKSTONE + 1;
    pub const BASALT_TOP: u16 = BASALT_SIDE + 1;
    pub const POLISHED_BASALT_SIDE: u16 = BASALT_TOP + 1;
    pub const POLISHED_BASALT_TOP: u16 = POLISHED_BASALT_SIDE + 1;
    pub const MAGMA: u16 = POLISHED_BASALT_TOP + 1;
    pub const GOLD_BLOCK: u16 = MAGMA + 1;
    pub const CHAIN: u16 = GOLD_BLOCK + 1;
    pub const COLORED_WOOL: u16 = CHAIN + 1;
    pub const COLORED_BED: u16 = COLORED_WOOL + 16;
    pub const STAINED_GLASS: u16 = COLORED_BED + 64;
    pub const STAINED_TERRACOTTA: u16 = STAINED_GLASS + 16;
    pub const CONCRETE_POWDER: u16 = STAINED_TERRACOTTA + 10;
    pub const CONCRETE: u16 = CONCRETE_POWDER + 16;
    pub const GLAZED: u16 = CONCRETE + 16;
    pub const BROWN_MUSHROOM: u16 = GLAZED + 64;
    pub const RED_MUSHROOM: u16 = BROWN_MUSHROOM + 1;
    pub const CARROT_0: u16 = RED_MUSHROOM + 1;
    pub const POTATO_0: u16 = CARROT_0 + 8;
    pub const CAKE_TOP: u16 = POTATO_0 + 8;
    pub const CAKE_SIDE: u16 = CAKE_TOP + 1;
    pub const CAKE_BOTTOM: u16 = CAKE_SIDE + 1;
    pub const VILLAGE: u16 = CAKE_BOTTOM + 1;
    /// Faces of carved pumpkins and jack o'lanterns, after the workstation layers.
    pub const CARVED_PUMPKIN: u16 = VILLAGE + 45;
    pub const JACK_O_LANTERN: u16 = CARVED_PUMPKIN + 1;
    pub const COMPOST: u16 = JACK_O_LANTERN + 1;
    pub const COMPOST_READY: u16 = COMPOST + 1;
    // Redstone reserves layers 1100..=1138, rails 1139..=1150, notes/tripwire/substrates 1151..=1154.
    const _: () = assert!((COMPOST_READY as u32) < 1100);
    // Nether biome blocks reserve layers 1300..=1399 (see `world::nether_biome_blocks`).
    /// Seven soul fire animation frames, like [`FIRE_0`].
    pub const SOUL_FIRE_0: u16 = 1300;
    pub const CRIMSON_NYLIUM_TOP: u16 = SOUL_FIRE_0 + FIRE_FRAMES as u16;
    pub const CRIMSON_NYLIUM_SIDE: u16 = CRIMSON_NYLIUM_TOP + 1;
    pub const WARPED_NYLIUM_TOP: u16 = CRIMSON_NYLIUM_TOP + 2;
    pub const WARPED_NYLIUM_SIDE: u16 = CRIMSON_NYLIUM_TOP + 3;
    /// Stem sides then tops: crimson, warped, stripped crimson, stripped warped.
    pub const NETHER_STEM_SIDE: u16 = CRIMSON_NYLIUM_TOP + 4;
    pub const NETHER_STEM_TOP: u16 = NETHER_STEM_SIDE + 4;
    pub const CRIMSON_PLANKS: u16 = NETHER_STEM_TOP + 4;
    pub const WARPED_PLANKS: u16 = CRIMSON_PLANKS + 1;
    pub const NETHER_WART_BLOCK: u16 = CRIMSON_PLANKS + 2;
    pub const WARPED_WART_BLOCK: u16 = CRIMSON_PLANKS + 3;
    pub const SHROOMLIGHT: u16 = CRIMSON_PLANKS + 4;
    pub const CRIMSON_FUNGUS: u16 = SHROOMLIGHT + 1;
    pub const WARPED_FUNGUS: u16 = SHROOMLIGHT + 2;
    pub const CRIMSON_ROOTS: u16 = SHROOMLIGHT + 3;
    pub const WARPED_ROOTS: u16 = SHROOMLIGHT + 4;
    pub const NETHER_SPROUTS: u16 = SHROOMLIGHT + 5;
    /// Weeping vines head and plant, then twisting vines head and plant.
    pub const NETHER_VINES: u16 = SHROOMLIGHT + 6;
    pub const SOUL_SOIL: u16 = NETHER_VINES + 4;
    pub const SOUL_TORCH: u16 = SOUL_SOIL + 1;
    pub const BONE_BLOCK_SIDE: u16 = SOUL_SOIL + 2;
    pub const BONE_BLOCK_TOP: u16 = SOUL_SOIL + 3;
    /// Door bottom and top for crimson, then warped.
    pub const NETHER_DOORS: u16 = BONE_BLOCK_TOP + 1;
    /// Crimson then warped trapdoor.
    pub const NETHER_TRAPDOORS: u16 = NETHER_DOORS + 4;
    pub const NETHER_BIOME_LAST: u16 = NETHER_TRAPDOORS + 1;
    const _: () = assert!(NETHER_BIOME_LAST <= 1399);
    // Nether mobs reserve layers 1400..=1449.
    pub const CRYING_OBSIDIAN: u16 = 1400;
    // v0.6 Overworld blocks use 1450.. (see `world::overworld_blocks::t`).
    /// Append-only pale oak and bamboo door/trapdoor textures.
    pub const BUILDING_DOORS: u16 = 1753;
    pub const BUILDING_TRAPDOORS: u16 = 1757;
    /// Golden hearts for absorption, drawn after the health hearts.
    pub const HEART_ABSORBING_FULL: u16 = 1759;
    pub const HEART_ABSORBING_HALF: u16 = 1760;
    /// Lantern and soul lantern (`mount_states`).
    pub const LANTERN: u16 = 1761;
    pub const SOUL_LANTERN: u16 = 1762;
    /// Honey reserves L+9..L+12, with L=1762 at d17fb37.
    pub const HONEY_SIDE: u16 = 1771;
    pub const HONEY_TOP: u16 = 1772;
    pub const HONEY_BOTTOM: u16 = 1773;
    // PLY-02c: base L=1762; this task owns L+1..L+8 only.
    pub const SCAFFOLD_TOP: u16 = 1763;
    pub const SCAFFOLD_SIDE: u16 = 1764;
    pub const POWDER_SNOW: u16 = 1765;
    pub const HEART_FROZEN_FULL: u16 = 1766;
    pub const HEART_FROZEN_HALF: u16 = 1767;
    // v0.12 wood: 1776..1985 (`world::wood::tex`); stone and minerals:
    // 2000..2036 (`world::stone_blocks::t`); copper (BLD-01c): 2128..2201
    // (`world::copper::t`); colour: 2384..2457 (`world::colour_blocks::tex`);
    // utilities: from `world::utilities::TEX`. Layers below that no block
    // uses yet draw the missing-texture pattern.
    // v0.13 underground (track 3): from `world::cave_blocks::TEX`; trees
    // and biome plants (track 4): from `world::biome_plants::TEX`.
    /// v0.13 track 5 reserves 2864..2895; bubble columns use the first two
    /// as offsets from one base so the integrator can repack the layers.
    pub const BUBBLE_BASE: u16 = 2864;
    pub const BUBBLE_UP: u16 = BUBBLE_BASE;
    pub const BUBBLE_DOWN: u16 = BUBBLE_BASE + 1;
    pub const COUNT: u32 = {
        // Through the highest layer any v0.15 or v0.16 track uses; unused layers stay reserved.
        const ENDS: [u32; 9] = [
            super::super::cave_blocks::CAL_TEX_END as u32,
            super::super::eyeblossom::TEX_END as u32,
            super::super::sniffer_egg::TEXTURE_END as u32,
            super::super::archaeology::t::END as u32,
            super::super::heavy_core::TEX_END as u32,
            super::super::dried_ghast::TEX_END as u32,
            super::super::jukebox::t::END as u32,
            super::super::trial::TEX_END as u32,
            super::super::workstations::TEX_END as u32,
        ];
        // v0.15 Track D's frosted ice (layers 4000..4004) and Track F's
        // explorer maps (4056..4066) set the count.
        const ENDS2: [u32; 28] = [
            super::super::frosted_ice::TEX_END as u32,
            super::super::explorer_maps::TEX_END as u32,
            // v0.16 Track A (layers 529..541), and R8b's gateway beam (541).
            super::super::end_blocks::TEX_END as u32,
            // v1.0 gap Track 7: the potted bamboo's leaf (4066).
            super::super::utilities::GAP_TEX_END as u32,
            // v1.0 gap track 6b: the item models' plant layers (4080..4084).
            crate::content::item_models::TEX_END as u32,
            // v1.0 final track F3: fire's second texture (4088..4091).
            FIRE_1_END as u32,
            // v1.0 final F10: the repeater's and comparator's tops (4092..4096).
            crate::content::item_models::DIODE_TEX_END as u32,
            // v1.0 second gap round R6: the Java models' art (4096..).
            crate::content::model_art::TEX_END as u32,
            // v1.0 second gap round R7c: the dappled forest's tint (4352..).
            DAPPLED_END as u32,
            // v1.1 Track 7: the conduit wind's other 21 frames (4480..4732).
            super::super::conduit::WIND_FRAMES_END as u32,
            // v1.2 Track 7: the skin's tiles for the first-person arms (4732..4748).
            crate::entity::player_model::SKIN_TILES_END as u32,
            // v1.4 Track 4: decorated pots' patterns (4864..4887).
            super::super::archaeology::t::PATTERNS_END as u32,
            // v1.5 Track 4: command blocks and the command block minecart's icon (4992..5005).
            super::super::command_block::TEX_END as u32,
            // v1.7 Track 3: resource pack models' own textures (5072..5200).
            crate::resource_pack::models::TEX_END as u32,
            // v1.7 Track 5: the world border's force field (5200).
            super::super::border::TEX_END as u32,
            // v1.8 Track 3: more of resource pack models' own textures (5201..5329).
            crate::resource_pack::models::TEX2_END as u32,
            // v1.8 Track 4: the grass-tinted items' layers (5329..5336).
            crate::content::grass_items::TEX_END as u32,
            // v1.8 Track 7: the locator bar's and dialogs' sprites (5457..5489).
            crate::waypoints::art::TEX_END as u32,
            // v1.9 Track 2: icicles, ice crystals and brittle ice (5553..5571).
            super::super::ice_blocks::t::END as u32,
            // v1.9 Track 4: the frostbite's frost pattern (5617).
            crate::entity::model::FROST_TEX_END as u32,
            // v1.9 Track 6: the jukebox's bottom and the Flurry disc's icon (5649..5651).
            super::super::jukebox::t26::END as u32,
            // v1.9 Track 1: the ice, snow brick and calcite blocks (5489..5499).
            super::super::ice_calcite::TEX_END as u32,
            // v1.12 Track 4: the mount screen's empty-slot sprites (5667..5670).
            crate::content::mount_slots::TEX_END as u32,
            // v1.14 Track 1: petal stems and pillars on their side (5670..5676).
            super::super::turned_blocks::t::END as u32,
            // v1.14 Track 6: potions in a colour of their own (5685..5690).
            crate::content::potion_icons::TEX_END as u32,
            // v1.14, after its tracks: the cactus's underside (5695).
            super::super::cactus::TEX_END as u32,
            super::super::technical_blocks::t::END as u32,
            // v1.13 Track 1: the mods' layers (5747..6771), painted at launch.
            crate::mods::content::LAST_LAYER as u32 + 1,
        ];
        let mut max = 0;
        let mut i = 0;
        while i < ENDS.len() {
            if ENDS[i] > max {
                max = ENDS[i];
            }
            i += 1;
        }
        let mut i = 0;
        while i < ENDS2.len() {
            if ENDS2[i] > max {
                max = ENDS2[i];
            }
            i += 1;
        }
        max
    };
    const _: () = assert!(super::super::biome_plants::TEX_END <= BUBBLE_BASE);
    const _: () = assert!(super::super::utilities::TEX_END <= super::super::cave_blocks::TEX);
    const _: () = assert!(super::super::cave_blocks::TEX_END <= super::super::biome_plants::TEX);
    const _: () = assert!(super::super::wood::tex::END <= super::super::stone_blocks::t::TEX);
    const _: () = assert!(super::super::stone_blocks::t::END <= super::super::copper::t::BASE);
    const _: () = assert!(super::super::copper::t::END <= super::super::colour_blocks::tex::TEX);
    const _: () = assert!(super::super::colour_blocks::tex::TEX_END <= super::super::utilities::TEX);
    const _: () = assert!(super::super::overworld_blocks::TEX_END <= 1750);
    const _: () = assert!(super::super::overworld_blocks::TEX == 1450);
    const _: () = assert!((CRYING_OBSIDIAN as u32) < COUNT);
    /// Thirteen bits: the 12-byte quad record carries twelve, and v1.0
    /// second gap round R6's baked Java faces (detail plane code 30) a
    /// thirteenth, so layers from 4096 ([`crate::content::model_art`]'s)
    /// are drawn by those faces only (quads address 4096). Adapters whose
    /// array limit is below [`COUNT`] bind up to eight pages at the
    /// adapter's limit (three of 2048 on Apple GPUs).
    pub const CAPACITY: u32 = 8192;
    pub const PAGES: usize = 8;
    const _: () = assert!(COUNT <= CAPACITY);

    /// `None` for one array or the page size used by both upload and
    /// shader lookup. On failure return the exact minimum array limit.
    pub fn page_layers(limit: u32) -> Result<Option<u32>, u32> {
        let minimum = COUNT.div_ceil(PAGES as u32);
        if limit < minimum { Err(minimum) } else { Ok((limit < COUNT).then_some(limit)) }
    }

    /// Item icons live in a texture array of their own (see
    /// `item::sprite_for_layer`); renderers address icon `index` as layer
    /// `ITEM_BASE + index`, after every block layer.
    pub const ITEM_BASE: u16 = CAPACITY as u16;

    pub const fn item_layer(index: u16) -> u16 {
        ITEM_BASE + index
    }

    /// The item icon index drawn on `layer`, if it holds one.
    pub fn item_index(layer: u16) -> Option<u16> {
        layer.checked_sub(ITEM_BASE).filter(|_| layer < BIG_BASE)
    }

    /// v1.1 Track 7 (owner decision 9): the 32 × 32 texture page
    /// ([`crate::content::big_art`]), a third array beside the block
    /// layers and the item icons: renderers address its layer `index` as
    /// `BIG_BASE + index`, past every item icon. The block model pass and
    /// the UI sample it; chunk quads don't reach it.
    pub const BIG_BASE: u16 = 16384;

    pub const fn big_layer(index: u16) -> u16 {
        BIG_BASE + index
    }

    /// The 32 × 32 page's layer drawn on `layer`, if it is one.
    pub fn big_index(layer: u16) -> Option<u16> {
        layer.checked_sub(BIG_BASE)
    }

    /// The layer to draw `layer` with in a column of foliage `group`:
    /// grass and oak leaves take on the colour of the biome.
    #[inline]
    pub fn tinted(layer: u16, group: u8) -> u16 {
        if group == 0 {
            return layer;
        }
        if group == DAPPLED {
            return FOLIAGE.iter().position(|&l| l == layer).map_or(layer, |i| DAPPLED_0 + i as u16);
        }
        match FOLIAGE.iter().position(|&l| l == layer) {
            Some(i) => FOLIAGE_0 + (group as u16 - 1) * FOLIAGE.len() as u16 + i as u16,
            None => layer,
        }
    }

    /// The plain layer and foliage group a tinted layer was made from.
    pub fn untinted(layer: u16) -> Option<(u16, u8)> {
        if (DAPPLED_0..DAPPLED_END).contains(&layer) {
            return Some((FOLIAGE[(layer - DAPPLED_0) as usize], DAPPLED));
        }
        let i = layer.checked_sub(FOLIAGE_0)? as usize;
        (i < (FOLIAGE_GROUPS as usize - 1) * FOLIAGE.len())
            .then(|| (FOLIAGE[i % FOLIAGE.len()], (i / FOLIAGE.len()) as u8 + 1))
    }
}

impl Block {
    pub const AIR: Block = Block(0);
    pub const STONE: Block = Block(1);
    pub const DIRT: Block = Block(2);
    pub const GRASS: Block = Block(3);
    pub const SAND: Block = Block(4);
    pub const WATER: Block = Block(5);
    pub const LOG: Block = Block(6);
    pub const LEAVES: Block = Block(7);
    pub const PLANKS: Block = Block(8);
    pub const COBBLESTONE: Block = Block(9);
    pub const GLASS: Block = Block(10);
    pub const BEDROCK: Block = Block(11);
    pub const GRAVEL: Block = Block(12);
    pub const BROWN_MUSHROOM: Block = Block(520);
    pub const RED_MUSHROOM: Block = Block(521);
    pub fn is_mushroom(self) -> bool {
        matches!(self.0, 520 | 521)
    }

    pub const SNOW: Block = Block(13);
    pub const SNOWY_GRASS: Block = Block(14);
    pub const COAL_ORE: Block = Block(15);
    pub const IRON_ORE: Block = Block(16);
    pub const GOLD_ORE: Block = Block(17);
    pub const DIAMOND_ORE: Block = Block(18);
    pub const CACTUS: Block = Block(19);
    pub const BRICKS: Block = Block(20);
    pub const SANDSTONE: Block = Block(21);
    pub const GLOWSTONE: Block = Block(22);
    pub const SPRUCE_LEAVES: Block = Block(23);
    /// Flowing water levels 1 (strongest) to 7 are ids 24..=30.
    pub const FALLING_WATER: Block = Block(31);
    pub const TALL_GRASS: Block = Block(32);
    pub const DANDELION: Block = Block(33);
    pub const POPPY: Block = Block(34);
    pub const DEAD_BUSH: Block = Block(35);
    pub const TORCH: Block = Block(36);
    pub const LAVA: Block = Block(37);
    /// Flowing lava of Java's levels 2, 4 and 6 is ids 38..=40; the odd
    /// levels are [`super::lava`]'s.
    pub const FALLING_LAVA: Block = Block(41);
    pub const OBSIDIAN: Block = Block(42);
    pub const WOOL: Block = Block(43);
    pub const CRAFTING_TABLE: Block = Block(44);
    pub const FURNACE: Block = Block(45);
    /// A burning furnace: glows, and breaks into a plain furnace.
    pub const LIT_FURNACE: Block = Block(46);
    // Furnaces facing north, east and west are ids 47..=49, lit ones 50..=52
    // (see `Block::with_facing`); the ids above face south.
    /// 27 slots of storage (see `world::chest`); facing south, then north,
    /// east and west up to id 56.
    pub const CHEST: Block = Block(53);
    /// Tilled soil for crops; wet when water is within 4 blocks.
    pub const FARMLAND: Block = Block(57);
    pub const WET_FARMLAND: Block = Block(58);
    // Wheat crops at growth stages 0..=7 are ids 59..=66 (see `Block::wheat`).
    pub const OAK_SAPLING: Block = Block(67);
    pub const SPRUCE_SAPLING: Block = Block(68);
    pub const SPRUCE_LOG: Block = Block(69);
    pub const BIRCH_LOG: Block = Block(70);
    pub const JUNGLE_LOG: Block = Block(71);
    pub const ACACIA_LOG: Block = Block(72);
    pub const BIRCH_LEAVES: Block = Block(73);
    pub const JUNGLE_LEAVES: Block = Block(74);
    pub const ACACIA_LEAVES: Block = Block(75);
    pub const SPRUCE_PLANKS: Block = Block(76);
    pub const BIRCH_PLANKS: Block = Block(77);
    pub const JUNGLE_PLANKS: Block = Block(78);
    pub const ACACIA_PLANKS: Block = Block(79);
    pub const BIRCH_SAPLING: Block = Block(80);
    pub const JUNGLE_SAPLING: Block = Block(81);
    pub const ACACIA_SAPLING: Block = Block(82);
    pub const RED_SAND: Block = Block(83);
    /// Plain terracotta; the dyed colours of badlands strata follow it up
    /// to id 90 (see [`Block::terracotta`]).
    pub const TERRACOTTA: Block = Block(84);
    pub const CLAY: Block = Block(91);
    pub const SUGAR_CANE: Block = Block(92);
    pub const PUMPKIN: Block = Block(93);
    pub const MELON: Block = Block(94);
    pub const FERN: Block = Block(95);
    pub const BLUE_ORCHID: Block = Block(96);
    pub const ICE: Block = Block(97);
    /// The two halves of a bed (see `Item::BED`), 9/16 of a block tall.
    pub const BED_FOOT: Block = Block(98);
    pub const BED_HEAD: Block = Block(99);
    pub const NETHERRACK: Block = Block(100);
    /// Slows whatever walks on it, which sinks in by 2/16 of a block.
    pub const SOUL_SAND: Block = Block(101);
    pub const QUARTZ_ORE: Block = Block(102);
    pub const NETHER_BRICKS: Block = Block(103);
    /// Fills a lit obsidian frame (see `world::portal`); standing in it
    /// takes you between the overworld and the Nether.
    pub const NETHER_PORTAL: Block = Block(104);
    /// Lit with flint and steel (or set off by a nearby blast), it blows up
    /// four seconds later (see `entity::tnt`).
    pub const TNT: Block = Block(105);
    /// Half-height slabs of stone, cobblestone, oak planks, sandstone,
    /// bricks and nether bricks, ids 106..=111 (see [`Block::slab_of`]).
    pub const STONE_SLAB: Block = Block(106);
    /// Stairs of each slab material, four facings each, ids 112..=135 (see
    /// [`Block::stairs_of`]). Their low step faces the way they face.
    pub const STONE_STAIRS: Block = Block(112);
    /// Joins up with neighbouring fences, gates and full blocks; 1.5 blocks
    /// tall to anything trying to jump it.
    pub const OAK_FENCE: Block = Block(136);
    /// Climbable; ids 137..=140 face south, north, east and west, away from
    /// the wall they hang on.
    pub const LADDER: Block = Block(137);
    /// Ids 141..=148: closed facing south, north, east and west, then open.
    pub const FENCE_GATE: Block = Block(141);
    /// The lower half of a closed door facing south. Ids 149..=164: lower
    /// then upper half, each closed then open, four facings apiece (see
    /// [`Block::door`]). The panel sits on the side the door faces.
    pub const OAK_DOOR: Block = Block(149);
    /// Fire ages 0..=15, saved as ids 165..=180. All ages share geometry.
    pub const FIRE: Block = Block(165);
    pub const END_STONE: Block = Block(181);
    /// Fences of nether brick, which don't join wooden ones.
    pub const NETHER_BRICK_FENCE: Block = Block(182);
    /// A monster spawner cage (see `World::spawner`).
    pub const SPAWNER: Block = Block(183);
    /// Nether wart at ages 0..=3, ids 184..=187 (see [`Block::nether_wart`]).
    /// Grows on soul sand, in any light.
    pub const NETHER_WART: Block = Block(184);
    /// Brews potions (see `world::brewing`).
    pub const BREWING_STAND: Block = Block(188);
    /// Stone brick stairs, ids 189..=192, and slab, 193: the seventh slab
    /// material (see [`Block::SLAB_BASES`]).
    pub const STONE_BRICK_STAIRS: Block = Block(189);
    pub const STONE_BRICK_SLAB: Block = Block(193);
    pub const STONE_BRICKS: Block = Block(194);
    pub const MOSSY_STONE_BRICKS: Block = Block(195);
    pub const CRACKED_STONE_BRICKS: Block = Block(196);
    /// Joins neighbouring bars, panes and full blocks like Java's panes.
    pub const IRON_BARS: Block = Block(197);
    pub const BOOKSHELF: Block = Block(198);
    /// Slows anything inside it to a crawl.
    pub const COBWEB: Block = Block(199);
    /// End portal frames facing south, north, east and west (ids 200..=203),
    /// then holding an eye of ender (204..=207). Twelve facing inward, all
    /// with eyes, open an End portal (see `world::end_portal`).
    pub const END_PORTAL_FRAME: Block = Block(200);
    /// Takes whatever falls in to the End.
    pub const END_PORTAL: Block = Block(208);
    /// Left on the exit portal by the first dragon killed; it teleports away
    /// when hit or used.
    pub const DRAGON_EGG: Block = Block(209);
    /// Spawned around the central island for each dragon killed; it leads
    /// out to the outer islands and back.
    pub const END_GATEWAY: Block = Block(210);
    pub const LAPIS_ORE: Block = Block(211);
    pub const LAPIS_BLOCK: Block = Block(212);
    /// Enchants gear for levels and lapis (see `crate::enchant`); nearby
    /// bookshelves raise its offers.
    pub const ENCHANTING_TABLE: Block = Block(213);
    pub const IRON_BLOCK: Block = Block(214);
    /// Anvils, chipped anvils and damaged anvils (ids 215..=220), each with
    /// the top running along z, then along x (see [`Block::anvil`]).
    pub const ANVIL: Block = Block(215);
    pub const CHIPPED_ANVIL: Block = Block(217);
    pub const DAMAGED_ANVIL: Block = Block(219);
    pub const ANCIENT_DEBRIS: Block = Block(221);
    pub const NETHERITE_BLOCK: Block = Block(222);
    /// Upgrades diamond gear to Netherite (see `crate::smithing`).
    pub const SMITHING_TABLE: Block = Block(223);
    pub const MOSSY_COBBLESTONE: Block = Block(224);
    pub const COPPER_ORE: Block = Block(225);
    pub const REDSTONE_ORE: Block = Block(226);
    pub const EMERALD_ORE: Block = Block(227);
    pub const RAW_IRON_BLOCK: Block = Block(228);
    pub const RAW_GOLD_BLOCK: Block = Block(229);
    pub const RAW_COPPER_BLOCK: Block = Block(230);
    pub const COPPER_BLOCK: Block = Block(231);
    pub const EMERALD_BLOCK: Block = Block(232);
    pub const GRANITE: Block = Block(233);
    pub const POLISHED_GRANITE: Block = Block(234);
    pub const DIORITE: Block = Block(235);
    pub const POLISHED_DIORITE: Block = Block(236);
    pub const ANDESITE: Block = Block(237);
    pub const POLISHED_ANDESITE: Block = Block(238);
    pub const TUFF: Block = Block(239);
    pub const CALCITE: Block = Block(240);
    /// Smelted from stone. Not placed by worldgen.
    pub const SMOOTH_STONE: Block = Block(241);
    /// Replaces stone below the shifted deepslate line (Java y = 0).
    pub const DEEPSLATE: Block = Block(242);
    pub const COBBLED_DEEPSLATE: Block = Block(243);
    pub const POLISHED_DEEPSLATE: Block = Block(244);
    pub const DEEPSLATE_COAL_ORE: Block = Block(245);
    pub const DEEPSLATE_IRON_ORE: Block = Block(246);
    pub const DEEPSLATE_COPPER_ORE: Block = Block(247);
    pub const DEEPSLATE_GOLD_ORE: Block = Block(248);
    pub const DEEPSLATE_REDSTONE_ORE: Block = Block(249);
    pub const DEEPSLATE_EMERALD_ORE: Block = Block(250);
    pub const DEEPSLATE_LAPIS_ORE: Block = Block(251);
    pub const DEEPSLATE_DIAMOND_ORE: Block = Block(252);
    pub const DARK_OAK_LOG: Block = Block(333);
    pub const MANGROVE_LOG: Block = Block(334);
    pub const CHERRY_LOG: Block = Block(335);
    pub const DARK_OAK_PLANKS: Block = Block(336);
    pub const MANGROVE_PLANKS: Block = Block(337);
    pub const CHERRY_PLANKS: Block = Block(338);
    /// Cobblestone already has stairs and a slab; only the wall is new.
    pub const COBBLESTONE_WALL: Block = Block(331);
    pub const STONE_BRICK_WALL: Block = Block(332);

    /// The stone-ore form of a deepslate ore, or `self` for everything else.
    /// Drops, fortune and smelting follow the stone ore.
    pub fn as_stone_ore(self) -> Block {
        if matches!(self.0, 1435 | 1436) {
            return Block::REDSTONE_ORE;
        }
        match self {
            Block::DEEPSLATE_COAL_ORE => Block::COAL_ORE,
            Block::DEEPSLATE_IRON_ORE => Block::IRON_ORE,
            Block::DEEPSLATE_COPPER_ORE => Block::COPPER_ORE,
            Block::DEEPSLATE_GOLD_ORE => Block::GOLD_ORE,
            Block::DEEPSLATE_REDSTONE_ORE => Block::REDSTONE_ORE,
            Block::DEEPSLATE_EMERALD_ORE => Block::EMERALD_ORE,
            Block::DEEPSLATE_LAPIS_ORE => Block::LAPIS_ORE,
            Block::DEEPSLATE_DIAMOND_ORE => Block::DIAMOND_ORE,
            other => other,
        }
    }

    pub fn is_deepslate_ore(self) -> bool {
        (Block::DEEPSLATE_COAL_ORE.0..=Block::DEEPSLATE_DIAMOND_ORE.0).contains(&self.0)
    }

    /// Rails, ids 500..=509: Java `RailShape` north_south, east_west,
    /// ascending east/west/north/south, then south_east, south_west,
    /// north_west, north_east. All render flat (no slope mesh).
    pub const RAIL: Block = Block(500);
    pub const BLACKSTONE: Block = Block(800);
    pub const POLISHED_BLACKSTONE: Block = Block(801);
    pub const POLISHED_BLACKSTONE_BRICKS: Block = Block(802);
    pub const CRACKED_POLISHED_BLACKSTONE_BRICKS: Block = Block(803);
    pub const CHISELED_POLISHED_BLACKSTONE: Block = Block(804);
    pub const GILDED_BLACKSTONE: Block = Block(805);
    pub const BASALT: Block = Block(806);
    pub const POLISHED_BASALT: Block = Block(809);
    pub const MAGMA: Block = Block(812);
    pub const GOLD_BLOCK: Block = Block(813);
    /// Nether-mob blocks (1800..1850): piglins barter crying obsidian.
    pub const CRYING_OBSIDIAN: Block = Block(1800);
    pub const CHAIN: Block = Block(814);
    pub const DIRT_PATH: Block = Block(900);
    pub const HAY_BALE: Block = Block(901);
    pub const COMPOSTER: Block = Block(904);
    pub const BARREL: Block = Block(905);
    pub const SMOKER: Block = Block(909);
    pub const LIT_SMOKER: Block = Block(913);
    pub const BLAST_FURNACE: Block = Block(917);
    pub const LIT_BLAST_FURNACE: Block = Block(921);
    pub const CARTOGRAPHY_TABLE: Block = Block(925);
    pub const FLETCHING_TABLE: Block = Block(929);
    pub const HONEY_BLOCK: Block = Block(8128);
    pub const GRINDSTONE: Block = Block(933);
    pub const LECTERN: Block = Block(937);
    pub const LOOM: Block = Block(941);
    pub const STONECUTTER: Block = Block(945);
    pub const BELL: Block = Block(949);
    pub const CARVED_PUMPKIN: Block = Block(953);
    pub const JACK_O_LANTERN: Block = Block(957);

    pub const fn fire(age: u8) -> Block {
        Block(165 + if age > 15 { 15 } else { age as u16 })
    }

    pub fn fire_age(self) -> Option<u8> {
        (165..=180).contains(&self.0).then(|| (self.0 - 165) as u8)
    }

    /// Fire of any age, or soul fire (which never ages; see `fire_age`).
    #[inline]
    pub fn is_fire(self) -> bool {
        (165..=180).contains(&self.0) || self == super::nether_biome_blocks::SOUL_FIRE
    }

    /// Java's `(igniteOdds, burnOdds)` from `FireBlock.bootStrap` (R4: one
    /// table read from the 26.3 jar, [`super::java_fire`]); waterlogged
    /// states never burn (`FireBlock.getBurnOdds`/`getIgniteOdds`).
    pub fn fire_odds(self) -> (u8, u8) {
        if super::waterlog::wet(self.0) {
            return (0, 0);
        }
        super::java_fire::odds(self)
    }

    /// Java's `BlockStateBase.ignitedByLava` (R4: the 26.3 jar's table,
    /// [`super::java_fire`]): what lava's random ticks set fire beside.
    pub fn ignited_by_lava(self) -> bool {
        super::java_fire::ignited_by_lava(self)
    }

    /// A complete top face can support fire, even on glass; top slabs and
    /// upside-down stairs have one.
    pub fn supports_fire(self) -> bool {
        (self.is_solid() && self.top_drop() == 0 && self.kind() != RenderKind::Shaped)
            || super::slab_stair_states::sturdy_top(self)
    }

    pub const fn flowing_water(level: u8) -> Block {
        Block(23 + level as u16)
    }

    /// Flowing lava of Java's `level` 1 (strongest) to 7.
    pub const fn flowing_lava(level: u8) -> Block {
        super::lava::flowing(level)
    }

    /// Wheat crops at growth `stage` 0..=7 (7 is ripe).
    pub const fn wheat(stage: u8) -> Block {
        Block(59 + stage as u16)
    }

    /// Growth stage of a farm crop (beetroot matures at 3, others at 7).
    pub fn crop_stage(self) -> Option<u8> {
        self.as_crop().map(|(_, stage)| stage)
    }

    /// A farm crop at `stage`, clamped to its maximum age.
    pub const fn crop(kind: Crop, stage: u8) -> Block {
        let stage = if stage > 7 { 7 } else { stage } as u16;
        match kind {
            Crop::Wheat => Block(59 + stage),
            Crop::Carrot => Block(522 + stage),
            Crop::Potato => Block(530 + stage),
            Crop::Beetroot => Block(super::crops::BEETROOT + if stage > 3 { 3 } else { stage }),
        }
    }

    pub fn as_crop(self) -> Option<(Crop, u8)> {
        match self.0 {
            59..=66 => Some((Crop::Wheat, (self.0 - 59) as u8)),
            522..=529 => Some((Crop::Carrot, (self.0 - 522) as u8)),
            530..=537 => Some((Crop::Potato, (self.0 - 530) as u8)),
            super::crops::BEETROOT..=super::crops::LAST => {
                Some((Crop::Beetroot, (self.0 - super::crops::BEETROOT) as u8))
            }
            _ => None,
        }
    }

    /// Cake with `bites` already eaten, 0..=6.
    pub const fn cake(bites: u8) -> Block {
        Block(538 + (if bites > 6 { 6 } else { bites }) as u16)
    }

    pub fn cake_bites(self) -> Option<u8> {
        (538..=544).contains(&self.0).then(|| (self.0 - 538) as u8)
    }

    /// Nether wart at `age` 0..=3 (3 is ripe).
    pub const fn nether_wart(age: u8) -> Block {
        Block(184 + if age > 3 { 3 } else { age as u16 })
    }

    /// Age of a nether wart crop.
    pub fn wart_age(self) -> Option<u8> {
        (184..=187).contains(&self.0).then(|| (self.0 - 184) as u8)
    }

    /// A fence gate facing `facing`.
    pub const fn gate(facing: Facing, open: bool) -> Block {
        Block(141 + open as u16 * 4 + facing as u16)
    }

    /// One half of a door facing `facing`.
    pub const fn door(facing: Facing, open: bool, upper: bool) -> Block {
        Block(149 + upper as u16 * 8 + open as u16 * 4 + facing as u16)
    }

    /// The stairs cut from `base` (one of [`Block::SLAB_BASES`]), facing south.
    pub fn stairs_of(base: Block) -> Option<Block> {
        if let Some(b) = super::nether_blocks::shape_of(base, 0) {
            return Some(b);
        }
        Self::SLAB_BASES.iter().position(|&b| b == base).map(stairs_id)
    }

    /// The full block stairs were cut from.
    pub fn stairs_base(self) -> Option<Block> {
        if super::slab_stair_states::owns(self.0) || super::copper::owns(self.0) {
            return super::slab_stair_states::stairs(self).and_then(|_| super::slab_stair_states::family_base(self));
        }
        if let Some((i, 0..=3)) = super::nether_blocks::form(self.0) {
            return Some(super::nether_blocks::SHAPE_BASES[i]);
        }
        if let Some(super::forms::StoneForm::Stairs { index, .. }) = super::forms::stone_form(self.0) {
            return Some(super::forms::stone_base(index));
        }
        if let Some(super::forms::WoodForm::Stairs { index, .. }) = super::forms::wood_form(self.0) {
            return Some(super::forms::wood_planks(index));
        }
        stairs_index(self.0).map(|(i, _)| Self::SLAB_BASES[i])
    }

    /// The full block a wall was built from.
    pub fn wall_base(self) -> Option<Block> {
        if let Some(c) = self.alias() {
            return c.wall_base();
        }
        if let Some((i, 5)) = super::nether_blocks::form(self.0) {
            return Some(super::nether_blocks::SHAPE_BASES[i]);
        }
        if let Some(b) = super::stone_blocks::wall_base(self.0) {
            return Some(b);
        }
        if let Some(b) = super::gen5_blocks::wall_base(self.0) {
            return Some(b);
        }
        if let Some(b) = super::ice_calcite::wall_base(self.0) {
            return Some(b);
        }
        match super::forms::stone_form(self.0) {
            Some(super::forms::StoneForm::Wall { index }) => Some(super::forms::wall_material(index)),
            _ => None,
        }
    }

    /// What kind of shaped block this is, with its state.
    #[inline]
    pub fn shaped(self) -> Option<Shaped> {
        SHAPED[self.slot()]
    }

    /// [`Block::shaped`] worked out from the state, which asks each family
    /// of blocks in turn.
    fn decode_shaped(self) -> Option<Shaped> {
        // v1.13 Track 1: a mod's boxes ([`crate::mods::content::shape`]).
        if crate::mods::content::owns_state(self.0) {
            return (self.kind() == RenderKind::Shaped).then_some(Shaped::Custom);
        }
        // v0.16 Track A: End rods and chorus are custom; purpur stairs and
        // slabs are the shared shapes.
        if super::end_blocks::owns(self.0) {
            return if super::end_blocks::owns_shape(self.0) {
                super::slab_stair_states::shaped(self.0)
            } else if super::end_blocks::is_end_rod(self) || super::end_blocks::is_chorus(self) {
                Some(Shaped::Custom)
            } else {
                None
            };
        }
        if super::sniffer_egg::owns(self.0)
            || super::heavy_core::owns(self.0)
            || super::dried_ghast::owns(self.0)
            || super::shulker_box::owns(self.0)
        {
            return Some(Shaped::Custom);
        }
        // v0.16 Track C: heads (drawn as models) and the beacon.
        if super::skulls::owns(self.0) || self == super::beacon::BEACON {
            return Some(Shaped::Custom);
        }
        // v0.16 Track F: the conduit's shell.
        if super::conduit::owns(self.0) {
            return Some(Shaped::Custom);
        }
        if super::creaking::wall_local(self.0).is_some()
            || super::gen5_blocks::wall_local(self.0).is_some()
            || super::ice_calcite::wall_local(self.0).is_some()
        {
            return Some(Shaped::Wall);
        }
        if super::gen5_blocks::shelf_of(self).is_some() {
            return Some(Shaped::Custom);
        }
        if super::copper_golem_statue::owns(self.0) {
            return Some(Shaped::Custom);
        }
        if self == super::frog_blocks::FROGSPAWN {
            return Some(Shaped::Custom);
        }
        if super::cave_blocks::is_custom(self) || super::wall_torches::owns(self.0) {
            return Some(Shaped::Custom);
        }
        // v1.9 Track 2: ice crystals (an amethyst cluster's shape).
        if super::ice_blocks::crystal_of(self.canonical()).is_some() {
            return Some(Shaped::Custom);
        }
        if super::utilities::is_custom(self) {
            return Some(Shaped::Custom);
        }
        if super::scaffolding::is_scaffolding(self) {
            return Some(Shaped::Custom);
        }
        if super::copper::owns(self.0) {
            return super::copper::shaped(self);
        }
        if let Some(s) = super::colour_blocks::shaped(self.0) {
            return Some(s);
        }
        if super::slab_stair_states::owns(self.0) {
            return super::slab_stair_states::shaped(self.0);
        }
        if let Some(s) = super::stone_blocks::shaped(self.0) {
            return Some(s);
        }
        if let Some(twin) = super::mount_states::door_twin(self.0) {
            return twin.decode_shaped();
        }
        if let Some((_, facing)) = super::mount_states::grindstone_state(self.0) {
            return Some(Shaped::Village { kind: 10, facing });
        }
        if super::mount_states::is_lantern(self.0) {
            return Some(Shaped::Custom);
        }
        if super::wood::owns(self.0) && super::wood::custom_shape(super::wood::canonical(self.0)) {
            return Some(Shaped::Custom);
        }
        if let Some(c) = self.alias() {
            return c.decode_shaped();
        }
        if let Some(s) = super::village_blocks::shaped(self.0) {
            return Some(s);
        }
        if let Some(super::redstone_blocks::Component::IronDoor { facing, open, upper }) =
            super::redstone_blocks::component(self)
        {
            return Some(Shaped::Door { facing, open, upper });
        }
        if super::redstone_blocks::component(self).is_some() && !self.is_opaque() {
            return Some(Shaped::Redstone);
        }
        if let Some(s) = super::nether_blocks::shaped(self.0) {
            return Some(s);
        }
        if let Some(shaped) = super::forms::as_shaped(self.0) {
            return Some(shaped);
        }
        if super::overworld_blocks::boxes(self).is_some() {
            return Some(Shaped::Custom);
        }
        let f = |i: u16| Facing::ALL[i as usize % 4];
        Some(match self.0 {
            #[cfg(test)]
            32766 => Shaped::Stairs(Facing::South),
            112..=135 | 189..=192 => Shaped::Stairs(f(stairs_index(self.0).unwrap().1)),
            136 | 182 => Shaped::Fence,
            188 => Shaped::BrewingStand,
            197 | 640..=656 => Shaped::Pane,
            200..=207 => Shaped::Frame { facing: f(self.0 - 200), eye: self.0 >= 204 },
            208 => Shaped::EndPortal,
            209 => Shaped::DragonEgg,
            213 => Shaped::EnchantingTable,
            215..=220 => Shaped::Anvil { along_x: (self.0 - 215) % 2 == 1 },
            137..=140 => Shaped::Ladder(f(self.0 - 137)),
            141..=148 => Shaped::Gate { facing: f(self.0 - 141), open: self.0 >= 145 },
            149..=164 => {
                let i = self.0 - 149;
                Shaped::Door { facing: f(i), open: i % 8 >= 4, upper: i >= 8 }
            }
            500..=509 | 1471..=1506 => Shaped::Rail,
            1557..=1572 => Shaped::Hook { facing: f(self.0 - 1557) },
            1573..=1580 => Shaped::Tripwire,
            538..=544 => Shaped::Cake { bites: (self.0 - 538) as u8 },
            _ => return None,
        })
    }

    pub fn is_anvil(self) -> bool {
        matches!(self.shaped(), Some(Shaped::Anvil { .. }))
    }

    /// Anvil menu validity and wear. This doesn't give a block an
    /// anvil's physical shape, gravity or menu-opening action.
    pub fn in_anvil_tag(self) -> bool {
        use crate::datapack::game_tags::{BlockTag, block_or};
        block_or(BlockTag::Anvil, self, || self.is_anvil())
    }

    /// A block predicate that explicitly matches the air tag, as distinct
    /// from empty space for placement, light, collision or fluid flow.
    pub(crate) fn in_air_tag(self) -> bool {
        use crate::datapack::game_tags::{BlockTag, block_or};
        block_or(BlockTag::Air, self, || self == Self::AIR)
    }

    /// Tag-only queries (e.g. placing a cart) also accept new members
    /// without a rail shape. Track following still needs a physical rail.
    pub(crate) fn in_rails_tag(self) -> bool {
        use crate::datapack::game_tags::{BlockTag, block_or};
        block_or(BlockTag::Rails, self, || self.is_rail())
    }

    pub fn is_rail(self) -> bool {
        if let Some(c) = self.alias() {
            return c.is_rail();
        }
        (500..=509).contains(&self.0) || super::rails::is_special(self)
    }

    pub const fn rail(shape: RailShape) -> Block {
        Block(500 + shape as u16)
    }

    pub fn rail_shape(self) -> Option<RailShape> {
        if let Some(c) = self.alias() {
            return c.rail_shape();
        }
        if (500..=509).contains(&self.0) {
            Some(RailShape::ALL[(self.0 - 500) as usize])
        } else {
            super::rails::special_shape(self)
        }
    }

    /// The next worse anvil (`None` once a damaged one breaks), keeping
    /// its direction.
    pub fn anvil_damaged(self) -> Option<Block> {
        let (wear, facing) = super::model_states::anvil(self)?;
        (wear < 2).then(|| super::model_states::anvil_block(wear + 1, facing))
    }

    /// A brewing stand, whatever bottles it shows (v1.0 second gap round
    /// R6b's `has_bottle_*` states).
    pub fn is_brewing_stand(self) -> bool {
        super::model_states::bottles(self).is_some()
    }

    pub fn is_ladder(self) -> bool {
        matches!(self.shaped(), Some(Shaped::Ladder(_)))
    }

    /// Java's `BlockTags.CLIMBABLE`: ladders and every kind of vine.
    pub fn is_climbable(self) -> bool {
        use crate::datapack::game_tags::{self, BlockTag::Climbable};
        static BUILT_IN: std::sync::LazyLock<StateSet> =
            std::sync::LazyLock::new(|| StateSet::of(Block::climbable_built_in));
        if game_tags::block_changed(Climbable)
            && let Some(v) =
                game_tags::block(Climbable, self).or_else(|| self.alias().and_then(|c| game_tags::block(Climbable, c)))
        {
            return v;
        }
        BUILT_IN.has(self)
    }

    /// [`Block::is_climbable`] with no data pack.
    fn climbable_built_in(self) -> bool {
        if let Some(c) = self.alias() {
            return c.climbable_built_in();
        }
        super::scaffolding::is_scaffolding(self)
            || self.is_ladder()
            || super::nether_biome_blocks::climbable(self)
            || super::overworld_blocks::climbable(self)
    }

    /// Java 26.4's `#can_glide_through`: the vines a gliding player passes
    /// through without catching hold (`LivingEntity.onClimbable`), as a data
    /// pack changes the tag.
    pub fn can_glide_through(self) -> bool {
        crate::datapack::game_tags::block_or(crate::datapack::game_tags::BlockTag::CanGlideThrough, self, || {
            let b = self.alias().unwrap_or(self);
            super::nether_biome_blocks::climbable(b) || super::overworld_blocks::climbable(b)
        })
    }

    /// Java 26.4's `#fall_damage_resetting` as a data pack adds to it: the
    /// game's own members (climbable blocks, sweet berry bushes, cobwebs)
    /// already reset a fall where they act, so only a pack's additions
    /// answer here.
    pub fn pack_resets_fall(self) -> bool {
        crate::datapack::game_tags::block(crate::datapack::game_tags::BlockTag::FallDamageResetting, self) == Some(true)
    }

    pub fn is_door(self) -> bool {
        matches!(self.shaped(), Some(Shaped::Door { .. }))
    }

    pub fn is_door_upper(self) -> bool {
        matches!(self.shaped(), Some(Shaped::Door { upper: true, .. }))
    }

    pub fn is_gate(self) -> bool {
        matches!(self.shaped(), Some(Shaped::Gate { .. }))
    }

    /// The other state of a door half or gate (open <-> closed), facing
    /// `facing`.
    pub fn toggled(self, facing: Facing) -> Block {
        if let Some(b) = super::copper::toggled(self, facing) {
            return b;
        }
        if let Some(twin) = super::mount_states::door_twin(self.0) {
            return super::mount_states::keep_hinge(self, twin.toggled(facing));
        }
        if let Some(c) = self.alias() {
            return c.toggled(facing).with_water(self.is_waterlogged());
        }
        if let Some(super::redstone_blocks::Component::IronDoor { open, upper, .. }) =
            super::redstone_blocks::component(self)
        {
            return super::redstone_blocks::iron_door(facing, !open, upper);
        }
        match self.shaped() {
            Some(Shaped::Gate { open, .. }) => match super::forms::gate_index(self) {
                Some(index) => super::forms::wood_id(index, 6 + (!open as u16) * 4 + facing as u16),
                None => Block::gate(facing, !open),
            },
            Some(Shaped::Door { open, upper, .. }) => match super::forms::wood_form(self.0) {
                Some(super::forms::WoodForm::Door { index, upper: true, .. }) => super::forms::wood_id(index, 22),
                Some(super::forms::WoodForm::Door { index, .. }) => {
                    super::forms::wood_id(index, 14 + (!open as u16) * 4 + facing as u16)
                }
                _ => Block::door(facing, !open, upper),
            },
            _ => self,
        }
    }

    /// Drawn as a flat sprite in inventories and when dropped.
    pub fn flat_icon(self) -> bool {
        matches!(self.kind(), RenderKind::Cross | RenderKind::Undrawn)
            || self.is_ladder()
            || self.is_rail()
            || super::wood::flat_icon(self)
            || super::colour_blocks::flat_icon(self)
            || super::cave_blocks::multiface_of(self).is_some()
            || java_flat_block_item(self)
            || crate::content::block_item_sprites::is_item_block(self)
    }

    /// v1.0 gap track 6b: an item of this block draws blended, as Java's
    /// translucent chunk layer does (`ItemBlockRenderTypes`): stained glass
    /// and stained panes, and the translucent blocks that aren't fluids
    /// (ice, tinted glass, slime and honey blocks).
    pub fn item_translucent(self) -> bool {
        self.stained_glass_color().is_some()
            || self.stained_pane_color().is_some()
            || (self.kind() == RenderKind::Translucent && self.fluid().is_none())
            || super::stone_blocks::translucent_solid(self.0)
            || self == Block::HONEY_BLOCK
    }

    /// v1.0 gap track 6: the state an item of this block is drawn as. Java's
    /// item models are the block models with their front to the north,
    /// which a slot shows on the right (v1.0 gap track 6c: Java's GUI turn;
    /// it was the left in the game's mirrored view); a whole-cube block with a front
    /// (furnaces, pumpkins, dispensers, hives, observers) is turned to face
    /// north, whatever state the item holds. Anything else draws as it is.
    pub fn item_facing(self) -> Block {
        // v1.13 Track 8: a mod's item holds the default state, which faces
        // north; any other is one of the world's, falling or pushed.
        if crate::mods::content::owns_state(self.0) {
            return self;
        }
        use super::redstone_blocks::{self as r, Component};
        match r::component(self) {
            // Pistons' items point up (`piston_inventory`).
            Some(Component::Piston { sticky, .. }) => return r::piston(4, sticky, false),
            // Dispensers, droppers and observers face north (index 1).
            Some(Component::Dispenser { dropper, .. }) => return r::dispenser(1, dropper),
            Some(Component::Observer { .. }) => return r::observer(1, false),
            _ => {}
        }
        // v1.0 gap track 6c: shaped blocks whose item model is a facing's
        // block model, turned to the facing Java's blockstates give no turn:
        // fence gates face south; the lectern, big dripleaf, dried ghast and
        // calibrated sculk sensor north.
        let model_facing = if self.is_gate() {
            Some(Facing::South)
        } else if self.base() == Block::LECTERN
            || self.base() == super::overworld_blocks::BIG_DRIPLEAF
            || super::dried_ghast::decode(self).is_some()
            || super::cave_blocks::calibrated_of(self).is_some()
        {
            Some(Facing::North)
        } else {
            None
        };
        if let Some(facing) = model_facing {
            let turned = self.with_facing(facing);
            return if turned.base() == self.base() { turned } else { self };
        }
        if !super::shape::item_shape(self).is_empty() || self.top_drop() != 0 {
            return self;
        }
        let turned = self.with_facing(Facing::North);
        if turned.base() == self.base() { turned } else { self }
    }

    /// Badlands terracotta: 0 plain, then orange, yellow, red, brown, white
    /// and light grey.
    pub const fn terracotta(colour: u8) -> Block {
        Block(84 + colour as u16)
    }

    /// The kind of wood a log, leaves, planks or sapling block is made of.
    pub fn wood(self) -> Option<Wood> {
        let block = self.base();
        if super::wood::poplar::is_leaves(block) {
            return Some(Wood::Poplar);
        }
        Wood::ALL.into_iter().find(|w| [w.log(), w.leaves(), w.planks(), w.sapling()].contains(&block))
    }

    pub fn is_log(self) -> bool {
        if let Some(c) = self.alias() {
            return c.is_log();
        }
        matches!(self.0, 6 | 69..=72 | 333..=335) || super::overworld_blocks::is_log(self) || super::wood::is_log(self)
    }

    pub fn is_leaves(self) -> bool {
        if let Some(c) = self.alias() {
            return c.is_leaves();
        }
        matches!(self.0, 7 | 23 | 73..=75)
            || super::overworld_blocks::is_leaves(self)
            || super::wood::poplar::is_leaves(self)
    }

    pub fn is_planks(self) -> bool {
        if let Some(c) = self.alias() {
            return c.is_planks();
        }
        matches!(self.0, 8 | 76..=79 | 336..=338)
            || super::overworld_blocks::is_planks(self)
            || super::wood::poplar::is_planks(self)
    }

    pub fn is_sapling(self) -> bool {
        if let Some(c) = self.alias() {
            return c.is_sapling();
        }
        matches!(self.0, 67 | 68 | 80..=82)
            || super::overworld_blocks::is_sapling(self)
            || super::wood::poplar::is_sapling(self)
    }

    /// Holds a water source in its cell: always (kelp and seagrass) or as
    /// the wet state of a waterloggable block.
    #[inline(always)]
    pub fn is_waterlogged(self) -> bool {
        self.info().waterlogged
    }

    /// Has Java's `waterlogged` property (`SimpleWaterloggedBlock`).
    #[inline]
    pub fn waterloggable(self) -> bool {
        super::waterlog::partner(self.0).is_some()
    }

    /// This state with its `waterlogged` property set to `wet`; unchanged
    /// when it has no such property.
    #[inline]
    pub fn with_water(self, wet: bool) -> Block {
        match super::waterlog::partner(self.0) {
            Some((other, is_wet)) if is_wet != wet => Block(other),
            _ => self,
        }
    }

    /// Water, or a block holding water: what swimming, drowning and water
    /// rendering treat as water.
    #[inline(always)]
    pub fn holds_water(self) -> bool {
        self.is_water() || self.is_waterlogged()
    }

    /// The registered state a BLD-04f waterlog partner (ids from
    /// [`super::waterlog::FIRST`]) shares its properties with: the dry
    /// original, or the wet one for sea pickles and live coral. Every other
    /// state is its own. Wall UP=false dry states remain distinct so shape
    /// consumers retain the post; property aliases use their material twin.
    #[inline(always)]
    pub fn canonical(self) -> Block {
        Block(super::waterlog::canonical(self.0))
    }

    /// [`Block::canonical`] when it differs: the property lookups below
    /// answer for a partner as for its original.
    #[inline(always)]
    fn alias(self) -> Option<Block> {
        let c = self.canonical();
        let c = super::wall_states::original(c.0).unwrap_or(c);
        // A locked repeater answers as the unlocked one (v1.0 second gap
        // round R15).
        let c = super::redstone_blocks::locked_twin(c.0).map_or(c, Block);
        // A log or wood block on its side answers as its Y-axis state.
        let c = super::wood::alias(c.0).map_or(c, Block);
        // A chest's double half answers as the single chest.
        let c = super::double_chest::plain_single(c.0).unwrap_or(c);
        // Aged sugar cane answers as the age-0 state.
        let c = if super::sugar_cane::owns(c.0) { Block::SUGAR_CANE } else { c };
        // Farmland of moisture 1-6 answers as dry farmland (v1.0 Track 4).
        let c = if super::farmland::owns(c.0) { Block::FARMLAND } else { c };
        // A Nether portal along either axis answers as the portal (v1.0 gap
        // Track 5b).
        let c = if super::portal::owns(c.0) { Block::NETHER_PORTAL } else { c };
        // A thin bamboo stalk answers as the thick one (v1.0 gap track 6c).
        let c = super::overworld_blocks::thick_bamboo(c);
        // An anvil facing north or west answers as the south or east one, a
        // brewing stand with bottles as the empty stand (R6b), a turned
        // dripleaf as the north one (R6c).
        let c = super::model_states::alias(c.0).map_or(c, Block);
        // A ceiling vine answers as the vine (v1.0 second gap round R7c),
        // and so does a vine with several faces (v1.2 Track 8).
        let c = if c == super::overworld_blocks::CEILING_VINE || super::vines::owns(c.0) {
            super::overworld_blocks::VINE
        } else {
            c
        };
        // v1.2 Track 8: an aged kelp or cave vine head answers as its age-0
        // state, snowy podzol and mycelium as the plain blocks, and a bed
        // with its facing as its colour's original half.
        let c = super::plant_ages::original(c.0).unwrap_or(c);
        let c = super::snowy::original(c.0).unwrap_or(c);
        let c = super::bed_facing::original(c.0).unwrap_or(c);
        // A hung bell answers as the floor bell of its facing (v1.2 Track 6).
        let c = super::bell_states::alias(c.0).map_or(c, Block);
        // v1.14 Track 1: a torch on a wall answers as the standing torch of
        // its kind, and a pillar on its side, an open barrel and a turned
        // bed of petals as the state they were turned or filled from.
        let c = super::wall_torches::alias(c.0).map_or(c, Block);
        let c = super::turned_blocks::alias(c.0).or(super::petals::alias(c.0)).map_or(c, Block);
        (c != self).then_some(c)
    }

    /// A Nether portal block of either axis, or of a save from before
    /// portals had one ([`super::portal::AXIS_X`]).
    pub fn is_nether_portal(self) -> bool {
        super::portal::is_portal(self)
    }

    /// Farmland of any moisture ([`super::farmland`]).
    pub fn is_farmland(self) -> bool {
        super::farmland::is_farmland(self)
    }

    /// The block items, recipes and rules use for an oriented block (a
    /// furnace or chest facing any way), and the way it faces.
    pub fn oriented(self) -> Option<(Block, Facing)> {
        if let Some(s) = super::copper_golem_statue::decode(self) {
            return Some((super::copper_golem_statue::item_block(s.stage, s.waxed), s.facing));
        }
        if super::copper::owns(self.0) {
            return super::copper::oriented(self);
        }
        if super::slab_stair_states::owns(self.0) {
            return super::slab_stair_states::stairs(self)
                .map(|s| (super::slab_stair_states::FAMILIES[s.family as usize].stairs, s.facing));
        }
        if let Some(twin) = super::mount_states::door_twin(self.0) {
            return twin.oriented();
        }
        if super::mount_states::grindstone_state(self.0).is_some() && !(933..=936).contains(&self.0) {
            return Some((Block::GRINDSTONE, Facing::South));
        }
        if let Some(c) = self.alias() {
            return c.oriented();
        }
        if let Some(s) = super::village_blocks::oriented(self.0).or_else(|| super::pumpkin_blocks::oriented(self.0)) {
            return Some(s);
        }
        if let Some(super::forms::StoneForm::Stairs { index, facing }) = super::forms::stone_form(self.0) {
            return Some((super::forms::stone_id(index, 0), facing));
        }
        match super::forms::wood_form(self.0) {
            Some(super::forms::WoodForm::Stairs { index, facing }) => {
                return Some((super::forms::wood_id(index, 0), facing));
            }
            Some(super::forms::WoodForm::Gate { index, facing, .. }) => {
                return Some((super::forms::wood_id(index, 6), facing));
            }
            Some(super::forms::WoodForm::Door { index, facing, .. }) => {
                return Some((super::forms::wood_id(index, 14), facing));
            }
            _ => {}
        }
        let f = |i: u16| Facing::ALL[i as usize];
        match self.0 {
            45 => Some((Block::FURNACE, Facing::South)),
            46 => Some((Block::LIT_FURNACE, Facing::South)),
            47..=49 => Some((Block::FURNACE, f(self.0 - 46))),
            50..=52 => Some((Block::LIT_FURNACE, f(self.0 - 49))),
            53..=56 => Some((Block::CHEST, f(self.0 - 53))),
            112..=135 | 189..=192 => {
                let (i, facing) = stairs_index(self.0).unwrap();
                Some((stairs_id(i), f(facing)))
            }
            200..=207 => Some((Block::END_PORTAL_FRAME, f((self.0 - 200) % 4))),
            137..=140 => Some((Block::LADDER, f(self.0 - 137))),
            141..=148 => Some((Block::FENCE_GATE, f((self.0 - 141) % 4))),
            149..=164 => Some((Block::OAK_DOOR, f((self.0 - 149) % 4))),
            699..=762 => {
                let i = self.0 - 699;
                Some((Block(699 + i / 4 * 4), f(i % 4)))
            }
            215..=220 => {
                let along_x = (self.0 - 215) % 2 == 1;
                Some((Block(self.0 - along_x as u16), if along_x { Facing::East } else { Facing::South }))
            }
            _ => None,
        }
    }

    /// This block without its orientation (itself if it has none). A table
    /// over every state, built once from [`Block::base_uncached`] (v0.18
    /// Track 10: the chain of family checks runs for every block the tick
    /// classifies).
    pub fn base(self) -> Block {
        static TABLE: std::sync::OnceLock<Box<[Block]>> = std::sync::OnceLock::new();
        thread_local! {
            // Set while this thread builds the table: family helpers that ask
            // for a base meanwhile compute it directly.
            static BUILDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        }
        let table = match TABLE.get() {
            Some(table) => table,
            None if BUILDING.with(|b| b.get()) => return self.base_uncached(),
            None => {
                crate::mods::content::seal();
                BUILDING.with(|b| b.set(true));
                let table =
                    TABLE.get_or_init(|| (0..STATE_CAPACITY as u16).map(|id| Block(id).base_uncached()).collect());
                BUILDING.with(|b| b.set(false));
                table
            }
        };
        table.get(self.0 as usize).copied().unwrap_or_else(|| self.base_uncached())
    }

    /// [`Block::base`] worked out from the block families.
    fn base_uncached(self) -> Block {
        // v1.13 Track 1: a mod's block, whose first state is its default.
        if crate::mods::content::owns_state(self.0) {
            return crate::mods::content::block_type(self).map_or(self, |t| t.default_state());
        }
        // v1.2 Track 8's states: as their originals.
        if super::vines::owns(self.0) {
            return super::overworld_blocks::VINE;
        }
        if let Some(o) = super::plant_ages::original(self.0)
            .or_else(|| super::snowy::original(self.0))
            .or_else(|| super::bed_facing::original(self.0))
        {
            return o.base();
        }
        if let Some(b) = super::trial::base(self) {
            return b;
        }
        if let Some(b) = super::end_blocks::base(self) {
            return b;
        }
        if super::sniffer_egg::owns(self.0) {
            return super::sniffer_egg::EGG;
        }
        if super::frosted_ice::owns(self.0) {
            return super::frosted_ice::FIRST;
        }
        if super::sugar_cane::owns(self.0) {
            return Block::SUGAR_CANE;
        }
        if super::farmland::owns(self.0) {
            return Block::FARMLAND;
        }
        if super::portal::owns(self.0) {
            return Block::NETHER_PORTAL;
        }
        if super::overworld_blocks::is_thin_bamboo(self.0) {
            return super::overworld_blocks::BAMBOO;
        }
        if super::heavy_core::owns(self.0) {
            return super::heavy_core::HEAVY_CORE;
        }
        if super::conduit::owns(self.0) {
            return super::conduit::CONDUIT;
        }
        // v0.17 Track C1: every crafter state is the crafter.
        if super::crafter::owns(self.0) {
            return super::crafter::CRAFTER;
        }
        // v1.5 Track 4: every command block state is its kind's item state.
        if let Some(b) = super::command_block::base(self) {
            return b;
        }
        if let Some(b) = super::technical_blocks::base(self) {
            return b;
        }
        // v1.9 Track 2: each icicle, ice crystal and brittle ice state is
        // its block's default.
        if let Some(b) = super::ice_blocks::base(self.canonical()) {
            return b;
        }
        if super::dried_ghast::owns(self.0) {
            return super::dried_ghast::DRIED_GHAST;
        }
        if let Some(s) = super::shulker_box::decode(self) {
            return super::shulker_box::item_state(s.colour);
        }
        if let Some(s) = super::skulls::decode(self) {
            return super::skulls::item_block(s.kind);
        }
        if self.0 == super::sniffer_plants::PITCHER_PLANT.0 + 1 {
            return super::sniffer_plants::PITCHER_PLANT;
        }

        if super::archaeology::owns(self.0) {
            return Block(super::archaeology::FIRST + (self.0 - super::archaeology::FIRST) / 4 * 4);
        }
        if super::creaking::wall_local(self.0).is_some() {
            return super::creaking::WALL;
        }
        if let Some(b) = super::gen5_blocks::base(self.0) {
            return b;
        }
        if let Some(b) = super::ice_calcite::base(self.0) {
            return b;
        }
        if let Some(b) = super::infested::base(self.0) {
            return b;
        }
        if super::creaking::heart(self).is_some() {
            return super::creaking::HEART;
        }
        if let Some(s) = super::copper_golem_statue::decode(self) {
            return super::copper_golem_statue::item_block(s.stage, s.waxed);
        }
        if let Some((nest, _, _)) = super::bees::hive(self) {
            return if nest { super::bees::NEST } else { super::bees::HIVE };
        }
        if let Some(b) = super::frog_blocks::base(self) {
            return b;
        }
        if let Some(b) = super::biome_plants::base(self.0) {
            return b;
        }
        if let Some(b) = super::cave_blocks::base(self) {
            return b;
        }
        if let Some(b) = super::utilities::base(self) {
            return b;
        }
        if super::scaffolding::is_scaffolding(self) {
            return super::scaffolding::SCAFFOLDING;
        }
        if let Some(b) = super::copper::base(self) {
            return b;
        }
        if let Some(b) = super::colour_blocks::base(self) {
            return b;
        }
        if let Some(b) = super::slab_stair_states::item_block(self.0) {
            return b;
        }
        if let Some(b) = super::stone_blocks::base(self.0) {
            return b;
        }
        if let Some(l) = super::mount_states::lantern_of(self) {
            return if l.soul { super::mount_states::SOUL_LANTERN } else { super::mount_states::LANTERN };
        }
        if let Some(c) = self.alias() {
            return c.base();
        }
        if let Some(b) = super::wood::base(self.0) {
            return b;
        }
        if let Some(b) = super::village_blocks::base(self.0) {
            return b;
        }
        if let Some((b, _)) = super::pumpkin_blocks::oriented(self.0) {
            return b;
        }
        if let Some(b) = super::redstone_blocks::base(self) {
            return b;
        }
        if let Some(b) = super::nether_blocks::base(self.0) {
            return b;
        }
        if let Some(b) = super::rails::base(self) {
            return b;
        }
        if let Some(b) = super::gadgets::base(self) {
            return b;
        }
        if let Some(b) = super::nether_biome_blocks::base(self.0) {
            return b;
        }
        if let Some(b) = super::overworld_blocks::base(self.0) {
            return b;
        }
        if self.is_rail() { Block::RAIL } else { self.oriented().map_or(self, |(b, _)| b) }
    }

    /// The same block facing `facing` (unchanged if it has no front).
    pub fn with_facing(self, facing: Facing) -> Block {
        if crate::mods::content::owns_state(self.0) {
            let way = ["south", "north", "east", "west"][facing as usize];
            return crate::mods::content::with_property(self, "facing", way).unwrap_or(self);
        }
        if let Some((_, phase, wet)) = super::cave_blocks::calibrated_of(self) {
            return super::cave_blocks::calibrated_sensor(facing, phase, wet);
        }
        if let Some(b) = super::trial::with_facing(self, facing) {
            return b;
        }
        if super::trial::spawner(self).is_some() {
            return self;
        }
        if let Some(s) = super::copper_golem_statue::decode(self) {
            return super::copper_golem_statue::block(super::copper_golem_statue::Statue { facing, ..s });
        }
        // `DriedGhastBlock.getStateForPlacement`: facing the player.
        if let Some(s) = super::dried_ghast::decode(self) {
            return super::dried_ghast::block(super::dried_ghast::State { facing, ..s });
        }
        // Heads place by their own rules (`skulls::placed`).
        if super::skulls::owns(self.0) {
            return self;
        }
        if let Some((nest, _, honey)) = super::bees::hive(self) {
            return super::bees::block(nest, facing, honey);
        }
        if super::scaffolding::is_scaffolding(self)
            || super::stone_blocks::is_pillar(self)
            || super::ice_calcite::is_pillar(self)
            || (super::end_blocks::owns(self.0) && !super::end_blocks::owns_shape(self.0))
        {
            return self;
        }
        if let Some(b) = super::copper::with_facing(self, facing) {
            return b;
        }
        // Chests and trapped chests turn keeping their type and water.
        if let Some(s) = super::double_chest::state(self) {
            return super::double_chest::block(super::double_chest::ChestState { facing, ..s });
        }
        if super::wood::owns(self.0)
            && super::wood::switches::twin(self.0).is_none()
            && !super::wood::poplar::generic(self.0)
        {
            return super::wood::with_facing(self, facing);
        }
        // Candles, cakes, banners and straw beds keep their state; stairs
        // turn through `slab_stair_states` below.
        if super::colour_blocks::owns(self.0) && !super::colour_blocks::owns_shape(self.0) {
            return self;
        }
        // v1.0 second gap round R15: a locked repeater keeps its lock.
        if super::redstone_blocks::is_locked(self) {
            let unlocked = Block(super::redstone_blocks::locked_twin(self.0).expect("locked"));
            return super::redstone_blocks::with_lock(unlocked.with_facing(facing), true);
        }
        // v1.0 second gap round R6c: stems and small dripleaves keep their
        // half and water.
        if let Some(b) = super::model_states::dripleaf_facing(self, facing) {
            return b;
        }
        // v1.2 Track 6: a hung bell keeps its attachment.
        if let Some(b) = super::bell_states::with_facing(self, facing) {
            return b;
        }
        // v1.14 Track 1: torches on walls, and petals keeping their amount.
        if let Some(b) = super::wall_torches::with_facing(self, facing)
            .or_else(|| super::turned_blocks::with_facing(self, facing))
            .or_else(|| super::petals::with_facing(self, facing))
        {
            return b;
        }
        if let Some(c) = self.alias() {
            return c.with_facing(facing).with_water(self.is_waterlogged());
        }
        use super::redstone_blocks::{self as r, Component};
        match r::component(self) {
            Some(Component::Repeater { delay, on, .. }) => return r::repeater(facing, delay, on),
            Some(Component::Comparator { subtract, on, .. }) => return r::comparator(facing, subtract, on),
            _ => {}
        }
        if let Some(b) = super::slab_stair_states::with_facing(self, facing) {
            return b;
        }
        let i = facing as u16;
        match self.base() {
            b if super::village_blocks::oriented(b.0).is_some() || super::pumpkin_blocks::oriented(b.0).is_some() => {
                Block(b.0 + i)
            }
            // Frames keep their eye.
            Block::END_PORTAL_FRAME => Block(200 + i + if self.0 >= 204 { 4 } else { 0 }),
            // Anvils turn broadside to whoever places them: Java's facing
            // is the placer's direction clockwise (`facing` is the side
            // toward the placer), so the top runs across their view.
            b @ (Block::ANVIL | Block::CHIPPED_ANVIL | Block::DAMAGED_ANVIL) => {
                super::model_states::anvil_block(((b.0 - 215) / 2) as u8, facing.opposite().clockwise())
            }
            b if i == 0 => b,
            Block::FURNACE => Block(46 + i),
            Block::LIT_FURNACE => Block(49 + i),
            Block::CHEST => Block(53 + i),
            Block::LADDER => Block(137 + i),
            Block::FENCE_GATE => Block::gate(facing, false),
            b if let Some(index) = super::forms::gate_index(b) => super::forms::wood_id(index, 6 + i),
            b if b.stairs_base().is_some() => Block(b.0 + i),
            b if b.glazed_color().is_some() => Block(b.0 + i),
            _ => self,
        }
    }

    /// Index of a live state. Ids are kept below [`STATE_CAPACITY`], so the
    /// load is unchecked: a bounds check would not be a single indexed load.
    #[inline(always)]
    fn slot(self) -> usize {
        let i = self.0 as usize;
        debug_assert!(i < STATE_CAPACITY);
        // The entries `fill_mod_states` writes must not have been read.
        #[cfg(debug_assertions)]
        if crate::mods::content::owns_state(self.0) {
            crate::mods::content::seal();
        }
        i
    }

    #[inline(always)]
    pub fn info(self) -> &'static BlockInfo {
        // SAFETY: `slot` is < STATE_CAPACITY for every id the game constructs.
        unsafe { INFO.get_unchecked(self.slot()) }
    }

    #[inline(always)]
    pub fn kind(self) -> RenderKind {
        self.info().kind
    }

    #[inline(always)]
    pub fn is_opaque(self) -> bool {
        // SAFETY: same bound as `info`.
        unsafe { *OPAQUE.get_unchecked(self.slot()) }
    }

    #[inline(always)]
    pub fn is_water(self) -> bool {
        self.0 == 5 || (24..=31).contains(&self.0) || super::bubble::is_column(self)
    }

    /// Water flow level: 0 for sources and falling water, 1..=7 for flowing.
    pub fn water_level(self) -> Option<u8> {
        match self.0 {
            5 | 31 => Some(0),
            24..=30 => Some((self.0 - 23) as u8),
            _ if super::bubble::is_column(self) => Some(0),
            _ => None,
        }
    }

    #[inline(always)]
    pub fn is_lava(self) -> bool {
        (37..=41).contains(&self.0) || super::lava::owns(self.0)
    }

    #[inline(always)]
    pub fn fluid(self) -> Option<Fluid> {
        match self.0 {
            5 | 24..=31 => Some(Fluid::Water),
            37..=41 | super::lava::FIRST..=super::lava::LAST => Some(Fluid::Lava),
            _ if super::bubble::is_column(self) => Some(Fluid::Water),
            _ => None,
        }
    }

    #[inline(always)]
    pub fn is_fluid(self) -> bool {
        self.fluid().is_some()
    }

    /// Flow level of any fluid: 0 for sources and falling fluid, then
    /// Java's `level` 1..=7 for flowing.
    pub fn fluid_level(self) -> Option<u8> {
        match self.0 {
            5 | 31 | 37 | 41 => Some(0),
            24..=30 => Some((self.0 - 23) as u8),
            _ if super::bubble::is_column(self) => Some(0),
            id => super::lava::level(id),
        }
    }

    /// How far (in 1/16 block) this fluid's surface sits below the top of
    /// its cell when no fluid of the same kind is above it.
    pub fn fluid_drop(self) -> u8 {
        match self.0 {
            5 | 37 => 2,
            _ if super::bubble::is_column(self) => 2,
            24..=30 => 2 + ((self.0 - 23) * 12 / 7) as u8,
            id => super::lava::level(id).map_or(0, |l| 2 + l * 12 / 7),
        }
    }

    /// The full blocks slabs are cut from, in slab id order.
    pub const SLAB_BASES: [Block; 7] = [
        Block::STONE,
        Block::COBBLESTONE,
        Block::PLANKS,
        Block::SANDSTONE,
        Block::BRICKS,
        Block::NETHER_BRICKS,
        Block::STONE_BRICKS,
    ];

    /// The slab cut from `base`, if there is one.
    pub fn slab_of(base: Block) -> Option<Block> {
        if let Some(b) = super::nether_blocks::shape_of(base, 4) {
            return Some(b);
        }
        Self::SLAB_BASES.iter().position(|&b| b == base).map(slab_id)
    }

    /// The full block a slab of any type was cut from.
    pub fn slab_base(self) -> Option<Block> {
        if super::slab_stair_states::owns(self.0) || super::copper::owns(self.0) {
            return super::slab_stair_states::slab(self).and_then(|_| super::slab_stair_states::family_base(self));
        }
        if let Some((i, 4)) = super::nether_blocks::form(self.0) {
            return Some(super::nether_blocks::SHAPE_BASES[i]);
        }
        if let Some(super::forms::StoneForm::Slab { index }) = super::forms::stone_form(self.0) {
            return Some(super::forms::stone_base(index));
        }
        if let Some(super::forms::WoodForm::Slab { index }) = super::forms::wood_form(self.0) {
            return Some(super::forms::wood_planks(index));
        }
        match self.0 {
            106..=111 => Some(Self::SLAB_BASES[self.0 as usize - 106]),
            193 => Some(Block::STONE_BRICKS),
            _ => None,
        }
    }

    pub fn is_slab(self) -> bool {
        self.slab_base().is_some()
    }

    /// What mining rules treat this block as: a slab mines like its full
    /// block, an oriented block like its plain form.
    fn material(self) -> Block {
        match self.base() {
            Block::OAK_FENCE | Block::FENCE_GATE => Block::PLANKS,
            Block::NETHER_BRICK_FENCE => Block::NETHER_BRICKS,
            b => {
                b.slab_base().or(b.stairs_base()).or(b.wall_base()).or_else(|| super::forms::planks_of(b)).unwrap_or(b)
            }
        }
    }

    pub fn is_bed(self) -> bool {
        self.bed_color().is_some()
    }

    /// How far (in 1/16 block) the top of this block sits below the top of
    /// its cell; 0 for full blocks.
    pub fn top_drop(self) -> u8 {
        if let Some(c) = self.alias() {
            return c.top_drop();
        }
        if let Some(drop) = super::overworld_blocks::top_drop(self).or_else(|| super::biome_plants::top_drop(self)) {
            return drop;
        }
        match self {
            Block::DIRT_PATH | Block::FARMLAND | Block::WET_FARMLAND => 1,
            b if b.is_bed() => 7,
            b if b.carpet_color().is_some() => 15,
            b if super::slab_stair_states::slab_type(b) == Some(super::slab_stair_states::SlabType::Bottom) => 8,
            _ => 0,
        }
    }

    /// Height of the block's collision box.
    pub fn height(self) -> f64 {
        if self == super::frog_blocks::FROGSPAWN {
            return 0.0;
        }
        // Soul sand and mud look like full blocks, but you sink into them: Java
        // collides with a 14/16 column.
        let sink = if self == Block::SOUL_SAND || self == super::overworld_blocks::MUD { 2.0 } else { 0.0 };
        // `SnowLayerBlock.getCollisionShape` is one layer lower than its outline.
        let layer = super::overworld_blocks::snow_layers(self).map_or(0.0, |_| 2.0);
        1.0 - (self.top_drop() as f64 + sink + layer) / 16.0
    }

    /// What breaking this block yields in survival.
    pub fn drop(self) -> Option<Item> {
        // v1.13 Track 1: a loot table's drops are `World::spill_block`'s.
        if crate::mods::content::owns_state(self.0) {
            use crate::mods::content::{block_type, define::Drops};
            let itself = block_type(self).is_none_or(|t| t.def.drops == Drops::Itself);
            return itself.then(|| Item::from_block(self.base()));
        }
        if let Some(drop) = super::jukebox::drop(self) {
            return drop;
        }
        if let Some(drop) = super::end_blocks::drop(self) {
            return drop;
        }
        // `blocks/trial_spawner` and `blocks/vault` are empty tables.
        if super::trial::owns(self.0) {
            return None;
        }
        if super::sniffer_egg::owns(self.0) {
            return Some(Item::SNIFFER_EGG);
        }
        if super::heavy_core::owns(self.0) {
            return Some(Item::from_block(super::heavy_core::HEAVY_CORE));
        }
        // v0.16 Track F: `blocks/conduit` drops itself.
        if super::conduit::owns(self.0) {
            return Some(Item::from_block(super::conduit::CONDUIT));
        }
        // v0.17 Track C1: `blocks/crafter` drops itself.
        if super::crafter::owns(self.0) {
            return Some(Item::from_block(super::crafter::CRAFTER));
        }
        // Command and map-making blocks have `noLootTable()`.
        if super::command_block::owns(self.0) || super::technical_blocks::owns(self.0) {
            return None;
        }
        // `blocks/dried_ghast`: itself, when it survives an explosion.
        if super::dried_ghast::owns(self.0) {
            return Some(Item::from_block(super::dried_ghast::DRIED_GHAST));
        }
        // `blocks/*shulker_box`: itself; `World::shulker_box_drop` adds the contents.
        if let Some(s) = super::shulker_box::decode(self) {
            return Some(Item::from_block(super::shulker_box::item_state(s.colour)));
        }
        // v0.16 Track C: `blocks/*_head`, `*_skull`, `wither_rose` and
        // `beacon` drop themselves.
        if let Some(s) = super::skulls::decode(self) {
            return Some(super::skulls::item(s.kind));
        }
        if self == super::wither_rose::WITHER_ROSE || self == super::beacon::BEACON {
            return Some(Item::from_block(self));
        }
        if self == super::sniffer_plants::POTTED_TORCHFLOWER {
            return Some(super::utilities::FLOWER_POT.into());
        }
        if let Some(drop) = super::sniffer_plants::drop(self) {
            return drop;
        }
        if super::archaeology::owns(self.0) {
            return None;
        }
        if super::creaking::heart(self).is_some() {
            return Some(super::creaking::RESIN_CLUMP.into());
        }
        if super::copper_golem_statue::owns(self.0) {
            return Some(Item::from_block(self.base()));
        }
        if let Some((nest, _, _)) = super::bees::hive(self) {
            return (!nest).then(|| super::bees::HIVE.into());
        }
        if self == super::frog_blocks::FROGSPAWN {
            return None;
        }
        if let Some(b) = super::frog_blocks::base(self) {
            return Some(b.into());
        }
        if let Some(drop) = super::cave_blocks::drop(self) {
            return drop;
        }
        if let Some(drop) = super::utilities::drop(self) {
            return drop;
        }
        if let Some(drop) = super::gen5_blocks::drop(self) {
            return drop;
        }
        if let Some(drop) = super::ice_blocks::drop(self) {
            return drop;
        }
        if let Some(drop) = super::ice_calcite::drop(self) {
            return drop;
        }
        if let Some(drop) = super::infested::drop(self) {
            return drop;
        }
        if super::scaffolding::is_scaffolding(self) {
            return Some(Item::SCAFFOLDING);
        }
        if let Some(drop) = super::copper::drop(self) {
            return drop;
        }
        if self == super::scaffolding::POWDER_SNOW {
            return None;
        }
        if let Some(p) = super::wood::props(self) {
            return p.drop;
        }
        if let Some(c) = self.alias() {
            return c.drop();
        }
        if let Some(drop) = super::colour_blocks::drop(self) {
            return drop;
        }
        if matches!(
            super::redstone_blocks::component(self),
            Some(super::redstone_blocks::Component::PistonHead { .. } | super::redstone_blocks::Component::Moving)
        ) {
            return None;
        }
        if super::gadgets::is_tripwire(self) {
            return Some(Item::STRING);
        }
        if self == super::gadgets::PACKED_ICE {
            return None;
        }
        if let Some(b) = super::redstone_blocks::base(self)
            && !matches!(
                super::redstone_blocks::component(self),
                Some(super::redstone_blocks::Component::GlowingOre(_))
            )
        {
            if self.is_door_upper() {
                return None;
            }
            return Some(if b == super::redstone_blocks::WIRE { Item::REDSTONE } else { b.into() });
        }
        // Only the head drops the bed (`match_block` on `part=head`); breaking
        // the foot destroys the head with its drops.
        if let Some(c) = self.bed_color() {
            return self.is_bed_head().then_some(c.bed());
        }
        if let Some(drop) = super::nether_biome_blocks::drop(self) {
            return drop;
        }
        if let Some(drop) = super::overworld_blocks::drop(self).or_else(|| super::biome_plants::drop(self)) {
            return drop;
        }
        if self.glazed_color().is_some() {
            return Some(self.base().into());
        }
        match self.base().as_stone_ore() {
            Block::STONE => Some(Block::COBBLESTONE.into()),
            Block::DEEPSLATE => Some(Block::COBBLED_DEEPSLATE.into()),
            Block::GRASS | Block::SNOWY_GRASS => Some(Block::DIRT.into()),
            Block::COAL_ORE => Some(Item::COAL),
            Block::IRON_ORE => Some(Item::RAW_IRON),
            Block::GOLD_ORE => Some(Item::RAW_GOLD),
            Block::DIAMOND_ORE => Some(Item::DIAMOND),
            Block::EMERALD_ORE => Some(Item::EMERALD),
            // Copper (2-5) and redstone (4-5) vary; see `World::spill_mined`.
            Block::COPPER_ORE | Block::REDSTONE_ORE => None,
            // Lapis ore drops 4-9 (see `World::spill_mined`).
            Block::LAPIS_ORE => None,
            // Zero to two sticks (see `World::spill_mined`).
            Block::DEAD_BUSH => None,
            // Java's cake table is empty.
            b if b.cake_bites().is_some() => None,
            Block::LIT_FURNACE => Some(Block::FURNACE.into()),
            Block::FARMLAND | Block::WET_FARMLAND => Some(Block::DIRT.into()),
            b if b.as_crop() == Some((Crop::Beetroot, 3)) => Some(Item::BEETROOT),
            b if matches!(b.as_crop(), Some((Crop::Beetroot, _))) => Some(Item::BEETROOT_SEEDS),
            b if super::crops::stem(b).is_some() => None,
            b if b.as_crop() == Some((Crop::Wheat, 7)) => Some(Item::WHEAT),
            b if matches!(b.as_crop(), Some((Crop::Wheat, _))) => Some(Item::WHEAT_SEEDS),
            b if matches!(b.as_crop(), Some((Crop::Carrot, _))) => Some(Item::CARROT),
            b if matches!(b.as_crop(), Some((Crop::Potato, _))) => Some(Item::POTATO),
            b if b.wart_age().is_some() => Some(Item::NETHER_WART),
            Block::CLAY => Some(Item::CLAY_BALL),
            Block::MELON => Some(Item::MELON_SLICE),
            // Only the lower half of a door drops it.
            Block::OAK_DOOR => (!self.is_door_upper()).then_some(Item::OAK_DOOR),
            b if super::forms::planks_of(b).is_some() && b.is_door() => {
                (!self.is_door_upper()).then(|| Item::from_block(b))
            }
            Block::DIRT_PATH => Some(Block::DIRT.into()),
            Block::LIT_SMOKER => Some(Block::SMOKER.into()),
            Block::LIT_BLAST_FURNACE => Some(Block::BLAST_FURNACE.into()),
            Block::QUARTZ_ORE => Some(Item::NETHER_QUARTZ),
            // Glowstone breaks into dust (see `World::spill_block`).
            Block::GLOWSTONE | Block::NETHER_PORTAL | Block::SPAWNER => None,
            Block::COBWEB => Some(Item::STRING),
            // The full snow block stands in for snow layers and yields four snowballs.
            Block::SNOW => None,
            // Bookshelves drop three books (see `World::spill_block`).
            Block::BOOKSHELF | Block::END_PORTAL_FRAME | Block::END_PORTAL | Block::END_GATEWAY => None,
            b if b.is_leaves() => None,
            b if b.stained_glass_color().is_some() || b.is_glass_pane() => None,
            Block::GLASS | Block::BEDROCK | Block::TALL_GRASS | Block::FERN | Block::ICE => None,
            // v0.15 Track D: `blocks/frosted_ice` is an empty table.
            b if super::frosted_ice::owns(b.0) => None,
            b if b.is_fluid() || b.is_fire() || b == Block::AIR => None,
            b => Some(b.into()),
        }
    }

    /// Java's blast resistance (`explosionResistance`), which weakens an
    /// explosion's rays (see [`super::explosion`]).
    pub fn blast_resistance(self) -> f32 {
        if crate::mods::content::owns_state(self.0) {
            return crate::mods::content::block_type(self).map_or(3.0, |t| t.def.resistance);
        }
        // Unlike water, a bubble column has no strength at all.
        if super::bubble::is_column(self) {
            return 0.0;
        }
        super::explosion::resistance(self)
    }

    /// Minecraft's hardness: mining takes 1.5x this many seconds when the
    /// held item can harvest the block and 5x when it can't, divided by the
    /// tool's speed (see `crate::mining`). Infinite for unbreakable blocks.
    pub fn hardness(self) -> f32 {
        // v1.13 Track 1: a placeholder is as easy to break as dirt.
        if crate::mods::content::owns_state(self.0) {
            return crate::mods::content::block_type(self).map_or(0.5, |t| t.def.hardness);
        }
        if let Some(h) = super::jukebox::hardness(self) {
            return h;
        }
        if let Some(h) = super::end_blocks::hardness(self) {
            return h;
        }
        // `strength(50.0F)` for both the trial spawner and the vault.
        if super::trial::owns(self.0) {
            return 50.0;
        }
        if super::sniffer_egg::owns(self.0) {
            return 0.5;
        }
        if super::frosted_ice::owns(self.0) {
            return super::frosted_ice::HARDNESS;
        }
        if super::heavy_core::owns(self.0) {
            return super::heavy_core::HARDNESS;
        }
        if super::conduit::owns(self.0) {
            return super::conduit::HARDNESS;
        }
        if super::crafter::owns(self.0) {
            return super::crafter::HARDNESS;
        }
        // v1.5 Track 4: `strength(-1.0F, ...)`: unbreakable outside Creative.
        if self == Self::STRUCTURE_VOID {
            return 0.0;
        }
        if super::command_block::owns(self.0) || super::technical_blocks::owns(self.0) {
            return f32::INFINITY;
        }
        // `Blocks.DRIED_GHAST`: `instabreak()`.
        if super::dried_ghast::owns(self.0) {
            return 0.0;
        }
        if super::shulker_box::owns(self.0) {
            return super::shulker_box::HARDNESS;
        }
        // v0.16 Track C: heads `strength(1.0)`, the beacon `strength(3.0)`,
        // the wither rose `instabreak()`.
        if super::skulls::owns(self.0) {
            return 1.0;
        }
        if self == super::beacon::BEACON {
            return 3.0;
        }
        if self == super::wither_rose::WITHER_ROSE {
            return 0.0;
        }
        if super::archaeology::owns(self.0) {
            return 0.25;
        }
        if super::creaking::heart(self).is_some() {
            return 10.0;
        }
        if self == super::creaking::RESIN_BLOCK {
            return 0.0;
        }
        if super::creaking::owns(self.0)
            && super::creaking::heart(self).is_none()
            && self != super::creaking::RESIN_BLOCK
        {
            return 1.5;
        }
        if super::copper_golem_statue::owns(self.0) {
            return 3.0;
        }
        if super::frog_blocks::owns(self.0) {
            return if self == super::frog_blocks::FROGSPAWN { 0.0 } else { 0.3 };
        }
        if super::bubble::is_column(self) {
            return 0.0;
        }
        if let Some((hardness, ..)) = super::cave_blocks::mining(self) {
            return hardness;
        }
        if let Some((hardness, ..)) = super::utilities::mining(self) {
            return hardness;
        }
        if let Some((nest, _, _)) = super::bees::hive(self) {
            return if nest { 0.3 } else { 0.6 };
        }
        if self == super::bees::HONEYCOMB_BLOCK {
            return 0.6;
        }
        if super::sniffer_plants::owns(self.0) {
            return 0.0;
        }
        if super::crops::owns(self.0) {
            return 0.0;
        }
        if self == Self::HONEY_BLOCK || super::biome_plants::owns(self.0) || super::eyeblossom::owns(self.0) {
            return 0.0;
        }
        if let Some((hardness, ..)) = super::copper::mining(self) {
            return hardness;
        }
        if super::scaffolding::is_scaffolding(self) {
            return 0.0;
        }
        if self == super::scaffolding::POWDER_SNOW {
            return 0.25;
        }
        if super::mount_states::is_lantern(self.0) {
            return 3.5;
        }
        if let Some(twin) = super::mount_states::twin(self.0) {
            return twin.hardness();
        }
        if let Some(p) = super::wood::props(self) {
            return p.hardness;
        }
        if let Some((hardness, ..)) = super::ice_blocks::mining(self) {
            return hardness;
        }
        if let Some(c) = self.alias() {
            return c.hardness();
        }
        if let Some((hardness, ..)) = super::gen5_blocks::mining(self.material()) {
            return hardness;
        }
        if let Some((hardness, ..)) = super::ice_calcite::mining(self.material()) {
            return hardness;
        }
        if let Some((hardness, ..)) = super::infested::mining(self) {
            return hardness;
        }
        if let Some(h) = super::stone_blocks::slab_hardness(self) {
            return h;
        }
        if let Some((hardness, ..)) = super::colour_blocks::mining(self) {
            return hardness;
        }
        if let Some(h) = super::village_blocks::hardness(self.0) {
            return h;
        }
        if self == super::gadgets::LEGACY_BONE_BLOCK {
            return 2.0;
        }
        if self == super::gadgets::PACKED_ICE {
            return 0.5;
        }
        if super::gadgets::is_note(self) {
            return 0.8;
        }
        if super::gadgets::is_hook(self) || super::gadgets::is_tripwire(self) {
            return 0.0;
        }
        if let Some(c) = super::redstone_blocks::component(self) {
            use super::redstone_blocks::Component::*;
            return match c {
                Wire(_) | Torch { .. } | Repeater { .. } | Comparator { .. } => 0.0,
                Lamp(_) => 0.3,
                Piston { .. } | PistonHead { .. } => 1.5,
                Observer { .. } => 3.0,
                Dispenser { .. } => 3.5,
                Hopper { .. } => 3.0,
                Moving => f32::INFINITY,
                IronDoor { .. } | Trapdoor { iron: true, .. } => 5.0,
                Trapdoor { .. } => 3.0,
                Plate { .. } => 0.5,
                Daylight { .. } => 0.2,
                Target(_) => 0.5,
                GlowingOre(deep) => {
                    if deep {
                        4.5
                    } else {
                        3.0
                    }
                }
                Source => 5.0,
                _ => 0.5,
            };
        }
        if let Some((hardness, ..)) = super::nether_biome_blocks::mining(self.material()) {
            return if self.is_door() { 3.0 } else { hardness };
        }
        if let Some((hardness, ..)) = super::overworld_blocks::mining(self.material()) {
            return if self.is_door() { 3.0 } else { hardness };
        }
        if let Some((hardness, ..)) = super::stone_blocks::mining(self.material()) {
            return hardness;
        }
        if super::nether_blocks::registry(self.material().0).is_some() {
            return match self.material() {
                Block::CHAIN => 5.0,
                Block::GOLD_BLOCK => 3.0,
                Block::MAGMA => 0.5,
                Block::POLISHED_BLACKSTONE => 2.0,
                Block::BASALT | Block::POLISHED_BASALT => 1.25,
                _ => 1.5,
            };
        }
        if self.wool_color().is_some() {
            return 0.8;
        }
        if self.carpet_color().is_some() {
            return 0.1;
        }
        if self.is_bed() {
            return 0.2;
        }
        if self.stained_glass_color().is_some() || self.is_glass_pane() {
            return 0.3;
        }
        if self.stained_terracotta_color().is_some() {
            return 1.25;
        }
        if self.concrete_powder_color().is_some() {
            return 0.5;
        }
        if self.concrete_color().is_some() {
            return 1.8;
        }
        if self.glazed_color().is_some() {
            return 1.4;
        }
        if self.is_door() {
            return 3.0;
        }
        match self.material() {
            Block::COBWEB => 4.0,
            b if b.kind() == RenderKind::Cross => 0.0,
            Block::TNT => 0.0,
            b if b.is_leaves() => 0.2,
            Block::SNOW => 0.2,
            b if b.cake_bites().is_some() => 0.5,
            Block::GLASS | Block::GLOWSTONE => 0.3,
            Block::CACTUS | Block::NETHERRACK => 0.4,
            Block::SOUL_SAND => 0.5,
            Block::NETHER_BRICKS => 2.0,
            Block::BREWING_STAND => 0.5,
            Block::STONE_BRICKS | Block::MOSSY_STONE_BRICKS | Block::CRACKED_STONE_BRICKS => 1.5,
            Block::IRON_BARS => 5.0,
            Block::BOOKSHELF => 1.5,
            Block::END_PORTAL_FRAME | Block::END_PORTAL | Block::END_GATEWAY => f32::INFINITY,
            Block::DRAGON_EGG => 3.0,
            Block::ANCIENT_DEBRIS => 30.0,
            Block::NETHERITE_BLOCK => 50.0,
            Block::QUARTZ_ORE | Block::END_STONE | Block::LAPIS_ORE | Block::LAPIS_BLOCK => 3.0,
            Block::ENCHANTING_TABLE
            | Block::IRON_BLOCK
            | Block::ANVIL
            | Block::CHIPPED_ANVIL
            | Block::DAMAGED_ANVIL => 5.0,
            Block::NETHER_PORTAL => f32::INFINITY,
            Block::DIRT | Block::SAND | Block::RED_SAND | Block::ICE => 0.5,
            Block::GRASS | Block::SNOWY_GRASS | Block::GRAVEL | Block::FARMLAND | Block::WET_FARMLAND | Block::CLAY => {
                0.6
            }
            Block::SANDSTONE | Block::WOOL => 0.8,
            b if b.is_rail() => 0.7,
            Block::BED_FOOT | Block::BED_HEAD => 0.2,
            Block::LADDER => 0.4,
            Block::OAK_DOOR => 3.0,
            Block::PUMPKIN | Block::MELON | Block::CARVED_PUMPKIN | Block::JACK_O_LANTERN => 1.0,
            b if b.terracotta_colour().is_some() => 1.25,
            Block::STONE => 1.5,
            b if b.is_log() || b.is_planks() => 2.0,
            Block::COBBLESTONE | Block::MOSSY_COBBLESTONE | Block::BRICKS => 2.0,
            Block::CRAFTING_TABLE | Block::CHEST | Block::SMITHING_TABLE => 2.5,
            Block::COAL_ORE
            | Block::IRON_ORE
            | Block::GOLD_ORE
            | Block::DIAMOND_ORE
            | Block::COPPER_ORE
            | Block::REDSTONE_ORE
            | Block::EMERALD_ORE
            | Block::COPPER_BLOCK => 3.0,
            Block::RAW_IRON_BLOCK | Block::RAW_GOLD_BLOCK | Block::RAW_COPPER_BLOCK | Block::EMERALD_BLOCK => 5.0,
            Block::CALCITE => 0.75,
            Block::GRANITE
            | Block::POLISHED_GRANITE
            | Block::DIORITE
            | Block::POLISHED_DIORITE
            | Block::ANDESITE
            | Block::POLISHED_ANDESITE
            | Block::TUFF => 1.5,
            Block::SMOOTH_STONE => 2.0,
            Block::DEEPSLATE => 3.0,
            Block::COBBLED_DEEPSLATE | Block::POLISHED_DEEPSLATE => 3.5,
            b if b.is_deepslate_ore() => 4.5,
            Block::FURNACE | Block::LIT_FURNACE => 3.5,
            Block::SPAWNER => 5.0,
            Block::OBSIDIAN | Block::CRYING_OBSIDIAN => 50.0,
            Block::BEDROCK | Block::AIR => f32::INFINITY,
            b if b.is_fluid() => f32::INFINITY,
            _ => 1.0,
        }
    }

    /// The tool kind that mines this block faster.
    pub fn best_tool(self) -> Option<ToolKind> {
        if crate::mods::content::owns_state(self.0) {
            return crate::mods::content::block_type(self)?.def.tool;
        }
        if let Some(tool) = super::end_blocks::best_tool(self) {
            return tool;
        }
        if super::jukebox::is_jukebox(self) {
            return Some(ToolKind::Axe);
        }
        if self == super::jukebox::REINFORCED_DEEPSLATE {
            return None;
        }
        if super::trial::owns(self.0) {
            return Some(ToolKind::Pickaxe);
        }
        if super::archaeology::owns(self.0) {
            return Some(ToolKind::Shovel);
        }
        // `#mineable/pickaxe` lists every shulker box.
        if super::heavy_core::owns(self.0)
            || super::shulker_box::owns(self.0)
            || super::conduit::owns(self.0)
            || super::crafter::owns(self.0)
        {
            return Some(ToolKind::Pickaxe);
        }
        if super::creaking::heart(self).is_some() {
            return Some(ToolKind::Axe);
        }
        if super::creaking::owns(self.0)
            && super::creaking::heart(self).is_none()
            && self != super::creaking::RESIN_BLOCK
        {
            return Some(ToolKind::Pickaxe);
        }
        if super::copper_golem_statue::owns(self.0) {
            return Some(ToolKind::Pickaxe);
        }
        if super::bees::hive(self).is_some() {
            return Some(ToolKind::Axe);
        }
        if super::frog_blocks::owns(self.0) {
            return super::frog_blocks::base(self).map(|_| ToolKind::Hoe);
        }
        if let Some((_, tool, _)) = super::cave_blocks::mining(self) {
            return tool;
        }
        if let Some((_, tool, _)) = super::utilities::mining(self) {
            return tool;
        }
        if self == Self::HONEY_BLOCK {
            return None;
        }
        if let Some((_, tool, _)) = super::copper::mining(self) {
            return tool;
        }
        // Powder snow is absent from Java 26.3 mineable/shovel: all tools
        // use the same base speed (unlike snow layers and snow blocks).
        if self == super::scaffolding::POWDER_SNOW {
            return None;
        }
        if super::mount_states::is_lantern(self.0) {
            return Some(ToolKind::Pickaxe);
        }
        if let Some(twin) = super::mount_states::twin(self.0) {
            return twin.best_tool();
        }
        if let Some(p) = super::wood::props(self) {
            return p.tool;
        }
        if let Some((_, tool, _)) = super::ice_blocks::mining(self) {
            return tool;
        }
        if let Some(c) = self.alias() {
            return c.best_tool();
        }
        if let Some((_, tool, _)) = super::gen5_blocks::mining(self.material()) {
            return tool;
        }
        if let Some((_, tool, _)) = super::ice_calcite::mining(self.material()) {
            return tool;
        }
        if let Some((_, tool, _)) = super::infested::mining(self) {
            return tool;
        }
        if let Some((_, tool, _)) = super::colour_blocks::mining(self) {
            return tool;
        }
        if self == super::gadgets::LEGACY_BONE_BLOCK || self == super::gadgets::PACKED_ICE {
            return Some(ToolKind::Pickaxe);
        }
        if let Some(t) = super::village_blocks::tool(self.0) {
            return Some(t);
        }
        use super::redstone_blocks::Component;
        if let Some(c) = super::redstone_blocks::component(self) {
            return match c {
                Component::Source
                | Component::Piston { .. }
                | Component::PistonHead { .. }
                | Component::Observer { .. }
                | Component::Dispenser { .. }
                | Component::Hopper { .. }
                | Component::GlowingOre(_)
                | Component::IronDoor { .. }
                | Component::Trapdoor { iron: true, .. }
                | Component::Plate { kind: 0 | 2 | 3, .. } => Some(ToolKind::Pickaxe),
                Component::Target(_) => Some(ToolKind::Hoe),
                Component::Trapdoor { .. } | Component::Daylight { .. } | Component::Plate { .. } => {
                    Some(ToolKind::Axe)
                }
                _ => None,
            };
        }

        if let Some((_, tool, _)) = super::nether_biome_blocks::mining(self.material()) {
            return tool;
        }
        if let Some((_, tool, _)) = super::overworld_blocks::mining(self.material()) {
            return tool;
        }
        if let Some((_, tool, _)) = super::stone_blocks::mining(self.material()) {
            return tool;
        }
        if super::nether_blocks::registry(self.material().0).is_some() {
            return Some(ToolKind::Pickaxe);
        }
        if self.stained_terracotta_color().is_some() || self.concrete_color().is_some() || self.glazed_color().is_some()
        {
            return Some(ToolKind::Pickaxe);
        }
        if self.concrete_powder_color().is_some() {
            return Some(ToolKind::Shovel);
        }
        match self.material() {
            Block::STONE
            | Block::COBBLESTONE
            | Block::MOSSY_COBBLESTONE
            | Block::BRICKS
            | Block::SANDSTONE
            | Block::COAL_ORE
            | Block::IRON_ORE
            | Block::GOLD_ORE
            | Block::DIAMOND_ORE
            | Block::COPPER_ORE
            | Block::REDSTONE_ORE
            | Block::EMERALD_ORE
            | Block::RAW_IRON_BLOCK
            | Block::RAW_GOLD_BLOCK
            | Block::RAW_COPPER_BLOCK
            | Block::COPPER_BLOCK
            | Block::EMERALD_BLOCK
            | Block::OBSIDIAN
            | Block::CRYING_OBSIDIAN
            | Block::FURNACE
            | Block::LIT_FURNACE
            | Block::NETHERRACK
            | Block::QUARTZ_ORE
            | Block::END_STONE
            | Block::NETHER_BRICKS
            | Block::SPAWNER
            | Block::BREWING_STAND
            | Block::STONE_BRICKS
            | Block::MOSSY_STONE_BRICKS
            | Block::CRACKED_STONE_BRICKS
            | Block::IRON_BARS
            | Block::LAPIS_ORE
            | Block::LAPIS_BLOCK
            | Block::ANCIENT_DEBRIS
            | Block::NETHERITE_BLOCK
            | Block::ENCHANTING_TABLE
            | Block::IRON_BLOCK
            | Block::ANVIL
            | Block::CHIPPED_ANVIL
            | Block::DAMAGED_ANVIL
            | Block::ICE
            | Block::GRANITE
            | Block::POLISHED_GRANITE
            | Block::DIORITE
            | Block::POLISHED_DIORITE
            | Block::ANDESITE
            | Block::POLISHED_ANDESITE
            | Block::TUFF
            | Block::CALCITE
            | Block::SMOOTH_STONE
            | Block::DEEPSLATE
            | Block::COBBLED_DEEPSLATE
            | Block::POLISHED_DEEPSLATE => Some(ToolKind::Pickaxe),
            b if b.is_rail() || b.is_deepslate_ore() => Some(ToolKind::Pickaxe),
            Block::COBWEB => Some(ToolKind::Sword),
            Block::BOOKSHELF => Some(ToolKind::Axe),
            b if super::gadgets::is_note(b) => Some(ToolKind::Axe),
            b if b.terracotta_colour().is_some() => Some(ToolKind::Pickaxe),
            Block::DIRT
            | Block::GRASS
            | Block::SNOWY_GRASS
            | Block::SAND
            | Block::GRAVEL
            | Block::SNOW
            | Block::FARMLAND
            | Block::WET_FARMLAND
            | Block::RED_SAND
            | Block::SOUL_SAND
            | Block::CLAY => Some(ToolKind::Shovel),
            b if b.is_log() || b.is_planks() => Some(ToolKind::Axe),
            Block::CRAFTING_TABLE
            | Block::CHEST
            | Block::PUMPKIN
            | Block::CARVED_PUMPKIN
            | Block::JACK_O_LANTERN
            | Block::MELON
            | Block::LADDER
            | Block::OAK_DOOR
            | Block::SMITHING_TABLE => Some(ToolKind::Axe),
            _ => None,
        }
    }

    /// Pickaxe harvest level needed for any drop (0 wood or gold, 1 stone,
    /// 2 iron, 3 diamond); `None` if a bare hand will do.
    pub fn harvest_level(self) -> Option<u8> {
        if crate::mods::content::owns_state(self.0) {
            return crate::mods::content::block_type(self)?.def.level;
        }
        if super::jukebox::owns(self.0) {
            return None;
        }
        // Game master blocks `requiresCorrectToolForDrops()`
        // and no tool is correct for them, so nothing harvests one.
        if self.is_game_master_block() {
            return Some(u8::MAX);
        }
        // v0.17 Track C1: the crafter doesn't need a tool to drop.
        if super::crafter::owns(self.0) {
            return None;
        }
        if let Some(level) = super::end_blocks::harvest_level(self) {
            return level;
        }
        if super::creaking::owns(self.0)
            && super::creaking::heart(self).is_none()
            && self != super::creaking::RESIN_BLOCK
        {
            return Some(0);
        }
        if let Some((.., level)) = super::cave_blocks::mining(self) {
            return level;
        }
        if let Some((.., level)) = super::utilities::mining(self) {
            return level;
        }
        if self == Self::HONEY_BLOCK {
            return None;
        }
        if let Some((.., level)) = super::copper::mining(self) {
            return level;
        }
        if super::wood::props(self).is_some() {
            return None;
        }
        if let Some((.., level)) = super::ice_blocks::mining(self) {
            return level;
        }
        if let Some(c) = self.alias() {
            return c.harvest_level();
        }
        if let Some((.., level)) = super::gen5_blocks::mining(self.material()) {
            return level;
        }
        if let Some((.., level)) = super::ice_calcite::mining(self.material()) {
            return level;
        }
        if let Some((.., level)) = super::infested::mining(self) {
            return level;
        }
        if let Some((.., level)) = super::colour_blocks::mining(self) {
            return level;
        }
        if self == super::gadgets::LEGACY_BONE_BLOCK {
            return Some(0);
        }
        if matches!(
            self.base(),
            Block::SMOKER
                | Block::LIT_SMOKER
                | Block::BLAST_FURNACE
                | Block::LIT_BLAST_FURNACE
                | Block::GRINDSTONE
                | Block::STONECUTTER
        ) {
            return Some(0);
        }
        if matches!(super::redstone_blocks::component(self), Some(super::redstone_blocks::Component::GlowingOre(_))) {
            return Some(2);
        }
        if matches!(
            super::redstone_blocks::component(self),
            Some(
                super::redstone_blocks::Component::Source
                    | super::redstone_blocks::Component::Observer { .. }
                    | super::redstone_blocks::Component::Dispenser { .. }
                    | super::redstone_blocks::Component::Hopper { .. }
                    | super::redstone_blocks::Component::Trapdoor { iron: true, .. }
            )
        ) {
            return Some(0);
        }

        if let Some((.., level)) = super::nether_biome_blocks::mining(self.material()) {
            return level;
        }
        if let Some((.., level)) = super::overworld_blocks::mining(self.material()) {
            return level;
        }
        if let Some((.., level)) = super::stone_blocks::mining(self.material()) {
            return level;
        }
        if super::nether_blocks::registry(self.material().0).is_some() {
            return Some(if self.material() == Block::GOLD_BLOCK { 2 } else { 0 });
        }
        if self.stained_terracotta_color().is_some() || self.concrete_color().is_some() || self.glazed_color().is_some()
        {
            return Some(0);
        }
        match self.material().as_stone_ore() {
            Block::STONE
            | Block::COBBLESTONE
            | Block::MOSSY_COBBLESTONE
            | Block::BRICKS
            | Block::SANDSTONE
            | Block::COAL_ORE
            | Block::FURNACE
            | Block::LIT_FURNACE
            | Block::NETHERRACK
            | Block::QUARTZ_ORE
            | Block::END_STONE
            | Block::SPAWNER
            | Block::STONE_BRICKS
            | Block::MOSSY_STONE_BRICKS
            | Block::CRACKED_STONE_BRICKS
            | Block::IRON_BARS
            | Block::COBWEB
            | Block::ENCHANTING_TABLE
            | Block::ANVIL
            | Block::CHIPPED_ANVIL
            | Block::DAMAGED_ANVIL
            | Block::NETHER_BRICKS
            | Block::GRANITE
            | Block::POLISHED_GRANITE
            | Block::DIORITE
            | Block::POLISHED_DIORITE
            | Block::ANDESITE
            | Block::POLISHED_ANDESITE
            | Block::TUFF
            | Block::CALCITE
            | Block::SMOOTH_STONE
            | Block::DEEPSLATE
            | Block::COBBLED_DEEPSLATE
            | Block::POLISHED_DEEPSLATE
            | Block::SNOW => Some(0),
            b if b.terracotta_colour().is_some() => Some(0),
            Block::IRON_ORE
            | Block::COPPER_ORE
            | Block::LAPIS_ORE
            | Block::LAPIS_BLOCK
            | Block::IRON_BLOCK
            | Block::RAW_IRON_BLOCK
            | Block::RAW_COPPER_BLOCK
            | Block::COPPER_BLOCK => Some(1),
            Block::GOLD_ORE
            | Block::DIAMOND_ORE
            | Block::REDSTONE_ORE
            | Block::EMERALD_ORE
            | Block::RAW_GOLD_BLOCK
            | Block::EMERALD_BLOCK => Some(2),
            Block::OBSIDIAN | Block::CRYING_OBSIDIAN | Block::ANCIENT_DEBRIS | Block::NETHERITE_BLOCK => Some(3),
            _ => None,
        }
    }

    /// Every block a creative player can pick from.
    pub fn creative_palette() -> impl Iterator<Item = Block> {
        Self::legacy_palette().chain(Self::appended_palette()).chain(super::technical_blocks::PALETTE)
    }

    /// v1.9 Track 1: blocks that joined the palette after its LAN slot codes
    /// were fixed (the ice, snow brick and calcite blocks, and calcite's
    /// stairs, slab and wall back from retirement). [`crate::item::Item::creative_palette`]
    /// puts them after every item, so older codes keep their meaning.
    pub fn appended_palette() -> impl Iterator<Item = Block> {
        // v1.9 integration: then Track 2's icicle, ice crystal and brittle ice.
        super::ice_calcite::palette_ids().chain(super::ice_blocks::palette_ids()).map(Block)
    }

    /// The blocks of the palette before v1.9, in their code order.
    pub(crate) fn legacy_palette() -> impl Iterator<Item = Block> {
        (1..=23u16)
            .chain(32..=37)
            .chain(42..=45)
            .chain([53, 57, 67, 68])
            .chain(69..=97)
            .chain(100..=103)
            .chain(105..=111)
            .chain((112..=132).step_by(4))
            .chain([
                136, 137, 141, 182, 188, 189, 193, 194, 195, 196, 197, 198, 199, 200, 209, 211, 212, 213, 214, 215,
                217, 219, 221, 222, 223, 224, 500,
            ])
            .chain([520, 521, 522, 530])
            .chain(225..=252)
            .chain([
                super::sniffer_plants::TORCHFLOWER.0,
                super::sniffer_plants::PITCHER_PLANT.0,
                super::sniffer_egg::EGG.0,
                super::heavy_core::HEAVY_CORE.0,
                super::dried_ghast::DRIED_GHAST.0,
            ])
            .chain(super::skulls::palette_ids())
            .chain([super::wither_rose::WITHER_ROSE.0, super::beacon::BEACON.0])
            .chain([super::conduit::CONDUIT.0])
            // v0.17 Track C1.
            .chain([super::crafter::CRAFTER.0])
            .chain(super::forms::palette_ids())
            .chain(super::nether_blocks::palette_ids())
            .chain(super::village_blocks::palette_ids())
            .chain(super::pumpkin_blocks::palette_ids())
            .chain(super::colors::palette_ids())
            .chain(super::redstone_blocks::palette_ids())
            .chain(super::rails::palette_ids())
            .chain(super::gadgets::palette_ids())
            .chain(super::nether_biome_blocks::palette_ids())
            .chain([1800])
            .chain(super::overworld_blocks::palette_ids())
            .chain(super::mount_states::palette_ids())
            .chain([Self::HONEY_BLOCK.0, super::scaffolding::SCAFFOLDING.0])
            .chain(super::stone_blocks::palette_ids())
            .chain(super::copper::palette_ids())
            .chain(super::copper_golem_statue::palette_ids())
            .chain([super::archaeology::SAND.0, super::archaeology::GRAVEL.0])
            .chain([super::bees::NEST.0, super::bees::HIVE.0, super::bees::HONEYCOMB_BLOCK.0])
            .chain(super::wood::palette_ids())
            .chain(super::colour_blocks::palette_ids())
            .chain(super::utilities::palette_ids())
            .chain(super::biome_plants::palette_ids())
            .chain(super::creaking::palette_ids())
            .chain(super::eyeblossom::palette_ids())
            .chain(super::cave_blocks::palette_ids())
            .chain(super::frog_blocks::palette_ids())
            .chain(super::jukebox::palette_ids())
            .chain(super::trial::palette_ids())
            // v0.16 Track B: the seventeen shulker boxes.
            .chain((0..super::shulker_box::COLOURS).map(|c| super::shulker_box::FIRST + c * 6))
            .chain(super::end_blocks::palette_ids())
            .chain(super::gen5_blocks::palette_ids())
            // v0.16 Track E: the seven infested blocks.
            .chain(super::infested::palette_ids())
            .map(Block)
    }

    /// Blocks that placing another block overwrites (air, fluids, grass).
    pub fn is_replaceable(self) -> bool {
        // v1.2 Track 8: `VineBlock.canBeReplaced`, while a face is free.
        if super::vines::is_vine(self) {
            return super::vines::replaceable(self);
        }
        if let Some(c) = self.alias() {
            return c.is_replaceable();
        }
        self == Block::AIR
            || self.is_light()
            || self == Self::STRUCTURE_VOID
            || self.is_fluid()
            || self.is_fire()
            || self == Block::TALL_GRASS
            || self == Block::DEAD_BUSH
            || self == Block::FERN
            || super::nether_biome_blocks::replaceable(self)
            || super::overworld_blocks::replaceable(self)
            || super::biome_plants::replaceable(self)
            || super::cave_blocks::replaceable(self)
            || super::gen5_blocks::replaceable(self)
    }

    /// Java `BlockBehaviour.canBeReplaced(state, fluid)`: replaceable, or not
    /// solid (`BlockState.isSolid()`; a cobweb is forced solid). A bucket's
    /// and a dispenser's fluid takes the place of these.
    pub fn fluid_replaceable(self) -> bool {
        super::yielding::takes_fluid(self)
    }

    /// Colour index of a terracotta block (see [`Block::terracotta`]).
    pub fn terracotta_colour(self) -> Option<u8> {
        (84..=90).contains(&self.0).then(|| (self.0 - 84) as u8)
    }

    /// Whether the crosshair can select this block with an empty hand.
    /// A Nether portal is met at its thin plane (Java's
    /// `NetherPortalBlock.getShape`, v1.0 gap Track 5c).
    #[inline(always)]
    pub fn is_targetable(self) -> bool {
        self.kind() != RenderKind::Invisible && !self.is_fluid() && !self.is_light()
    }

    /// Sand, gravel and the dragon egg fall when nothing holds them up.
    pub fn has_gravity(self) -> bool {
        // v1.13 Track 1: a placeholder stays where the save has it.
        if crate::mods::content::owns_state(self.0) {
            return crate::mods::content::block_type(self).is_some_and(|t| t.def.gravity);
        }
        if let Some(c) = self.alias() {
            return c.has_gravity();
        }
        super::archaeology::owns(self.0)
            || matches!(self, Block::SAND | Block::RED_SAND | Block::GRAVEL | Block::DRAGON_EGG)
            || self.is_anvil()
            || self.concrete_powder_color().is_some()
    }

    /// Whether this block can rest on `below`. Plants need soil and torches
    /// a full block; everything else stays put.
    pub fn can_stay_on(self, below: Block) -> bool {
        // v1.13 Track 1: a mod's block needs no support.
        if crate::mods::content::owns_state(self.0) {
            return true;
        }
        // v1.8 Track 2: the plant's support tag, when a pack changed it.
        if let Some(ok) = crate::datapack::game_tags::plant_support(self, below) {
            return ok;
        }
        if let Some(ok) = super::sniffer_plants::can_stay(self, below) {
            return ok;
        }
        if self == super::frog_blocks::FROGSPAWN {
            return super::frog_blocks::supports(below);
        }
        if let Some(ok) = super::wood::can_stay_on(self, below) {
            return ok;
        }
        if let Some(ok) = super::utilities::can_stay_on(self, below) {
            return ok;
        }
        if let Some(ok) = super::eyeblossom::can_stay_on(self, below) {
            return ok;
        }
        if let Some(ok) = super::wither_rose::can_stay_on(self, below) {
            return ok;
        }
        if let Some(ok) = super::gen5_blocks::can_stay_on(self, below) {
            return ok;
        }
        // v1.14 Track 1: a torch on a wall needs nothing below it
        // (`World::drop_unsupported_wall_torches` asks for its wall).
        if super::wall_torches::owns(self.0) {
            return true;
        }
        if self.alias().is_some() || below.alias().is_some() {
            return self.alias().unwrap_or(self).can_stay_on(below.alias().unwrap_or(below));
        }
        if let Some(
            super::redstone_blocks::Component::Wire(_)
            | super::redstone_blocks::Component::Repeater { .. }
            | super::redstone_blocks::Component::Comparator { .. }
            | super::redstone_blocks::Component::Plate { .. },
        ) = super::redstone_blocks::component(self)
        {
            // `RedStoneWireBlock.canSurviveOn`: a sturdy top face or any
            // hopper; diodes need `canSupportRigidBlock`, and plates that or
            // `canSupportCenter`.
            let up = glam::IVec3::Y;
            let rigid = super::mount_states::supports_rigid(below);
            return match super::redstone_blocks::component(self) {
                Some(super::redstone_blocks::Component::Wire(_)) => {
                    super::mount_states::face_sturdy(below, up)
                        || matches!(
                            super::redstone_blocks::component(below),
                            Some(super::redstone_blocks::Component::Hopper { .. })
                        )
                }
                Some(super::redstone_blocks::Component::Plate { .. }) => {
                    rigid || super::mount_states::supports_center(below, up)
                }
                _ => rigid,
            };
        }
        if let Some(ok) = super::colour_blocks::can_stay_on(self, below) {
            return ok;
        }
        if let Some(ok) = super::nether_biome_blocks::can_stay_on(self, below) {
            return ok;
        }
        if let Some(ok) = super::copper::can_stay_on(self, below) {
            return ok;
        }
        if let Some(ok) =
            super::overworld_blocks::can_stay_on(self, below).or_else(|| super::biome_plants::can_stay_on(self, below))
        {
            return ok;
        }
        match self {
            // v1.9 Track 6: Java 26.4's `MushroomBlock.canSurvive`.
            b if b.is_mushroom() => super::mount_states::supports_center(below, glam::IVec3::Y),
            b if b.carpet_color().is_some() => below.is_solid(),
            Block::TALL_GRASS | Block::DANDELION | Block::POPPY | Block::FERN | Block::BLUE_ORCHID => {
                matches!(below, Block::GRASS | Block::DIRT | Block::SNOWY_GRASS)
            }
            Block::DEAD_BUSH => {
                matches!(below, Block::SAND | Block::RED_SAND | Block::DIRT | Block::GRASS)
                    || below.terracotta_colour().is_some()
                    || below.stained_terracotta_color().is_some()
            }
            // Sugar cane also needs water next to its lowest block; see
            // `World::cane_has_water`.
            Block::SUGAR_CANE => {
                matches!(below, Block::SUGAR_CANE | Block::GRASS | Block::DIRT | Block::SAND | Block::RED_SAND)
            }
            // A cactus also needs open sides; see `World::cactus_survives`.
            b if super::growth_states::cactus_age(b).is_some() => super::cactus::stands_on(below),
            // `TorchBlock.canSurvive`: `Block.canSupportCenter(below, UP)`.
            Block::TORCH => super::mount_states::supports_center(below, glam::IVec3::Y),
            // `BaseRailBlock.canSurvive`: `canSupportRigidBlock` below, which
            // a hopper's rim is (v0.17 Track D1).
            b if b.is_rail() => super::mount_states::supports_rigid(below),
            b if b.is_door() => {
                if b.is_door_upper() {
                    below.is_door() && !below.is_door_upper()
                } else {
                    super::mount_states::face_sturdy(below, glam::IVec3::Y)
                }
            }
            // `LanternBlock.canSurvive`; a hanging lantern checks the block above.
            b if let Some(l) = super::mount_states::lantern_of(b) => {
                l.hanging || super::mount_states::supports_center(below, glam::IVec3::Y)
            }
            b if b.is_sapling() => {
                matches!(below, Block::GRASS | Block::DIRT | Block::SNOWY_GRASS) || below.is_farmland()
            }
            b if b.crop_stage().is_some() || super::crops::stem(b).is_some() => below.is_farmland(),
            // `CakeBlock.canSurvive`: `BlockState.isSolid()`.
            b if b.cake_bites().is_some() => super::solid::is_solid(below),
            b if b.wart_age().is_some() => below == Block::SOUL_SAND,
            _ => true,
        }
    }

    #[inline(always)]
    pub fn is_solid(self) -> bool {
        if self == super::redstone_blocks::MOVING {
            return true;
        }
        self.info().solid
    }

    /// v1.14 Track 1: whether something in flight can hit this block. Petals
    /// and leaf litter are `noCollision`, and their registry says solid only
    /// because world generation asks it.
    pub fn stops_flight(self) -> bool {
        self.is_solid() && super::petals::state(self).is_none()
    }

    pub fn name(self) -> &'static str {
        // v1.13 Track 1: a mod's block goes by its id, `gems:ruby_ore`.
        if crate::mods::content::owns_state(self.0) {
            return crate::mods::content::block_name(self);
        }
        // SAFETY: `slot` is < STATE_CAPACITY for every id the game constructs.
        unsafe { NAMES.get_unchecked(self.slot()) }
    }

    /// Looks a block up by name (spaces or underscores).
    pub fn from_name(name: &str) -> Option<Block> {
        // v1.13 Track 1: `gems:ruby_ore` is a mod's block. No name of the
        // game's own has a colon.
        if name.contains(':') {
            return crate::mods::content::find_state(name);
        }
        static BY_NAME: std::sync::OnceLock<rustc_hash::FxHashMap<&'static str, Block>> = std::sync::OnceLock::new();
        let names = BY_NAME.get_or_init(|| {
            crate::mods::content::seal();
            let mut names = rustc_hash::FxHashMap::default();
            // Names shared by several states resolve to the first visible state.
            for b in (0..STATE_CAPACITY as u16)
                .filter(|&id| !crate::mods::content::owns_state(id))
                .map(Block)
                .filter(|b| b.kind() != RenderKind::Invisible)
            {
                names.entry(b.name()).or_insert_with(|| {
                    if super::copper_golem_statue::owns(b.0)
                        || super::end_blocks::is_end_rod(b)
                        || super::crafter::owns(b.0)
                        || super::command_block::owns(b.0)
                        || super::technical_blocks::owns(b.0)
                        || super::ice_blocks::owns(b.0)
                    {
                        b.base()
                    } else {
                        b
                    }
                });
            }
            names.entry("air").or_insert(Block::AIR);
            names.extend([
                ("waxed copper block", Block(super::copper::WAXED_FIRST)),
                ("scaffolding", super::scaffolding::SCAFFOLDING),
                ("ominous vault", super::trial::OMINOUS_VAULT),
                ("moving piston", super::redstone_blocks::MOVING),
                ("white wool", Block::WOOL),
                // Java's axis=x default. Older saves keep their axis-less state.
                ("nether portal", super::portal::AXIS_X),
            ]);
            names
        });
        if name.as_bytes().contains(&b'_') {
            names.get(name.replace('_', " ").as_str()).copied()
        } else {
            names.get(name).copied()
        }
    }

    /// Whether Java's light engine compares this state's occlusion faces.
    #[inline]
    pub fn uses_shape_for_light_occlusion(self) -> bool {
        // SAFETY: same bound as `info`.
        unsafe { *SHAPE_LIGHT.get_unchecked(self.slot()) }
    }

    /// Highest non-source sky cell contributed by this block. A bottom
    /// slab's own cell sees sky; its bottom face stops sources below it.
    pub fn sky_stop_height(self, y: i32) -> Option<i32> {
        if self.light_opacity() > 0 {
            Some(y)
        } else if self.uses_shape_for_light_occlusion() {
            if super::light_shape::full_face(self, 2) {
                Some(y)
            } else if super::light_shape::full_face(self, 3) {
                Some(y - 1)
            } else {
                None
            }
        } else {
            None
        }
    }

    /// Light propagation loses at least one level per step, or this value
    /// if larger. 15 fully blocks light.
    #[inline(always)]
    pub fn light_opacity(self) -> u8 {
        // SAFETY: same bound as `info`.
        unsafe { *LIGHT_OPACITY.get_unchecked(self.slot()) }
    }

    /// Light level emitted by this block.
    #[inline(always)]
    pub fn emission(self) -> u8 {
        // SAFETY: same bound as `info`. Like Java's BlockStateBase, light
        // emission is precomputed per state, including lit furnace facings.
        unsafe { *EMISSION.get_unchecked(self.slot()) }
    }
}

/// Id of the slab of [`Block::SLAB_BASES`] entry `i`.
const fn slab_id(i: usize) -> Block {
    if i < 6 { Block(106 + i as u16) } else { Block::STONE_BRICK_SLAB }
}

/// Id of the south-facing stairs of [`Block::SLAB_BASES`] entry `i`.
const fn stairs_id(i: usize) -> Block {
    if i < 6 { Block(112 + i as u16 * 4) } else { Block::STONE_BRICK_STAIRS }
}

/// The slab material index and facing index of a stairs id.
const fn stairs_index(id: u16) -> Option<(usize, u16)> {
    match id {
        112..=135 => Some(((id as usize - 112) / 4, (id - 112) % 4)),
        189..=192 => Some((6, id - 189)),
        _ => None,
    }
}

/// A kind of tree: its log, leaves, planks and sapling blocks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wood {
    Oak,
    Spruce,
    Birch,
    Jungle,
    Acacia,
    DarkOak,
    Mangrove,
    Cherry,
    PaleOak,
    /// v0.16 Track D (`wood::poplar`). Its leaves come in three colours;
    /// [`Wood::leaves`] is the orange ones.
    Poplar,
}

impl Wood {
    pub const ALL: [Wood; 10] = [
        Wood::Oak,
        Wood::Spruce,
        Wood::Birch,
        Wood::Jungle,
        Wood::Acacia,
        Wood::DarkOak,
        Wood::Mangrove,
        Wood::Cherry,
        Wood::PaleOak,
        Wood::Poplar,
    ];

    pub const fn log(self) -> Block {
        match self {
            Wood::Oak => Block::LOG,
            Wood::Spruce => Block::SPRUCE_LOG,
            Wood::Birch => Block::BIRCH_LOG,
            Wood::Jungle => Block::JUNGLE_LOG,
            Wood::Acacia => Block::ACACIA_LOG,
            Wood::DarkOak => Block::DARK_OAK_LOG,
            Wood::Mangrove => Block::MANGROVE_LOG,
            Wood::Cherry => Block::CHERRY_LOG,
            Wood::PaleOak => super::overworld_blocks::PALE_OAK_LOG,
            Wood::Poplar => super::wood::poplar::LOG,
        }
    }

    pub const fn leaves(self) -> Block {
        match self {
            Wood::Oak => Block::LEAVES,
            Wood::Spruce => Block::SPRUCE_LEAVES,
            Wood::Birch => Block::BIRCH_LEAVES,
            Wood::Jungle => Block::JUNGLE_LEAVES,
            Wood::Acacia => Block::ACACIA_LEAVES,
            Wood::DarkOak => super::overworld_blocks::DARK_OAK_LEAVES,
            Wood::Mangrove => super::overworld_blocks::MANGROVE_LEAVES,
            Wood::Cherry => super::overworld_blocks::CHERRY_LEAVES,
            Wood::PaleOak => super::overworld_blocks::PALE_OAK_LEAVES,
            Wood::Poplar => super::wood::poplar::ORANGE_LEAVES,
        }
    }

    pub const fn planks(self) -> Block {
        match self {
            Wood::Oak => Block::PLANKS,
            Wood::Spruce => Block::SPRUCE_PLANKS,
            Wood::Birch => Block::BIRCH_PLANKS,
            Wood::Jungle => Block::JUNGLE_PLANKS,
            Wood::Acacia => Block::ACACIA_PLANKS,
            Wood::DarkOak => Block::DARK_OAK_PLANKS,
            Wood::Mangrove => Block::MANGROVE_PLANKS,
            Wood::Cherry => Block::CHERRY_PLANKS,
            Wood::PaleOak => super::overworld_blocks::PALE_OAK_PLANKS,
            Wood::Poplar => super::wood::poplar::PLANKS,
        }
    }

    pub const fn sapling(self) -> Block {
        match self {
            Wood::Oak => Block::OAK_SAPLING,
            Wood::Spruce => Block::SPRUCE_SAPLING,
            Wood::Birch => Block::BIRCH_SAPLING,
            Wood::Jungle => Block::JUNGLE_SAPLING,
            Wood::Acacia => Block::ACACIA_SAPLING,
            Wood::DarkOak => super::overworld_blocks::DARK_OAK_SAPLING,
            Wood::Mangrove => super::overworld_blocks::MANGROVE_PROPAGULE,
            Wood::Cherry => super::overworld_blocks::CHERRY_SAPLING,
            Wood::PaleOak => super::overworld_blocks::PALE_OAK_SAPLING,
            Wood::Poplar => super::wood::poplar::SAPLING,
        }
    }
}

/// Which way the front of a furnace or chest faces.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Facing {
    /// +Z
    South,
    /// -Z
    North,
    /// +X
    East,
    /// -X
    West,
}

impl Facing {
    pub const ALL: [Facing; 4] = [Facing::South, Facing::North, Facing::East, Facing::West];

    /// Unit step out of the side this faces.
    pub const fn offset(self) -> glam::IVec3 {
        match self {
            Facing::South => glam::IVec3::Z,
            Facing::North => glam::IVec3::NEG_Z,
            Facing::East => glam::IVec3::X,
            Facing::West => glam::IVec3::NEG_X,
        }
    }

    pub const fn opposite(self) -> Facing {
        match self {
            Facing::South => Facing::North,
            Facing::North => Facing::South,
            Facing::East => Facing::West,
            Facing::West => Facing::East,
        }
    }

    /// A quarter turn clockwise seen from above.
    pub const fn clockwise(self) -> Facing {
        match self {
            Facing::South => Facing::West,
            Facing::West => Facing::North,
            Facing::North => Facing::East,
            Facing::East => Facing::South,
        }
    }

    /// A quarter turn counter-clockwise seen from above.
    pub const fn counter_clockwise(self) -> Facing {
        self.clockwise().opposite()
    }

    /// Whether this faces along X (east or west).
    pub const fn along_x(self) -> bool {
        matches!(self, Facing::East | Facing::West)
    }

    /// The facing pointing along a horizontal unit offset.
    pub fn from_offset(d: glam::IVec3) -> Option<Facing> {
        Facing::ALL.into_iter().find(|f| f.offset() == d)
    }

    /// Index into [`BlockInfo::tex`] (+X, -X, +Y, -Y, +Z, -Z).
    pub const fn face(self) -> usize {
        match self {
            Facing::East => 0,
            Facing::West => 1,
            Facing::South => 4,
            Facing::North => 5,
        }
    }

    /// The front a block placed by someone looking along `forward` gets:
    /// facing back at them, like Minecraft.
    pub fn toward(forward: glam::Vec3) -> Facing {
        if forward.x.abs() > forward.z.abs() {
            if forward.x > 0.0 { Facing::West } else { Facing::East }
        } else if forward.z > 0.0 {
            Facing::North
        } else {
            Facing::South
        }
    }
}

/// A farm crop: four ages for beetroot, eight for the other crops.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Crop {
    Wheat,
    Carrot,
    Potato,
    Beetroot,
}

impl Crop {
    pub const fn max_age(self) -> u8 {
        if matches!(self, Self::Beetroot) { 3 } else { 7 }
    }
}

/// The state of a [`RenderKind::Shaped`] block (see `world::shape`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shaped {
    Village {
        kind: u8,
        facing: Facing,
    },
    /// The low step faces this way; the tall half is behind it. Half and
    /// corner shape are in the state (`slab_stair_states::stairs`).
    Stairs(Facing),
    /// A top slab (Java's `SlabType.TOP`): the upper half of its cell.
    /// Bottom slabs are low cutout blocks and double slabs full cubes.
    Slab,
    /// Redstone components derive their small boxes from state and neighbours.
    Redstone,
    /// Three stone plates and a rod.
    BrewingStand,
    /// Iron bars: a post with arms out to what they join.
    Pane,
    /// An End portal frame, 13/16 tall, with the eye on top once filled.
    Frame {
        facing: Facing,
        eye: bool,
    },
    /// The End portal's surface, 3/4 up its cell.
    EndPortal,
    /// Stacked boxes rounding to a point.
    DragonEgg,
    /// Java's cake: 7/16 tall, shrinking from the west as it is eaten.
    Cake {
        bites: u8,
    },
    /// A 12/16-high table.
    EnchantingTable,
    /// Java's anvil: a base, a neck and a top running along x or z.
    Chain(u8),
    Anvil {
        along_x: bool,
    },
    Fence,
    /// Faces away from the wall it hangs on.
    Ladder(Facing),
    /// Faces whoever placed (or last opened) it; it runs across that way.
    Gate {
        facing: Facing,
        open: bool,
    },
    /// Closed, the panel lies along the side it faces.
    Door {
        facing: Facing,
        open: bool,
        upper: bool,
    },
    /// A cobblestone-style wall: a post and arms out to what it joins.
    Wall,
    /// Rail selection shape; meshing emits a flat or sloping detail plane.
    Rail,
    /// A tripwire hook stuck to the face it points away from.
    Hook {
        facing: Facing,
    },
    Tripwire,
    /// Fixed boxes listed by the block's module (vines, dripleaves, bamboo, cocoa).
    Custom,
}

/// Java's `RailShape` for vanilla rails (block ids 500..=509).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u16)]
pub enum RailShape {
    NorthSouth = 0,
    EastWest = 1,
    AscendingEast = 2,
    AscendingWest = 3,
    AscendingNorth = 4,
    AscendingSouth = 5,
    SouthEast = 6,
    SouthWest = 7,
    NorthWest = 8,
    NorthEast = 9,
}

impl RailShape {
    pub const ALL: [RailShape; 10] = [
        Self::NorthSouth,
        Self::EastWest,
        Self::AscendingEast,
        Self::AscendingWest,
        Self::AscendingNorth,
        Self::AscendingSouth,
        Self::SouthEast,
        Self::SouthWest,
        Self::NorthWest,
        Self::NorthEast,
    ];
}

/// A block type that flows: each has a source, a falling form and
/// [`Fluid::MAX_LEVEL`] flowing levels.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fluid {
    Water,
    Lava,
}

impl Fluid {
    pub const fn source(self) -> Block {
        match self {
            Fluid::Water => Block::WATER,
            Fluid::Lava => Block::LAVA,
        }
    }

    pub const fn falling(self) -> Block {
        match self {
            Fluid::Water => Block::FALLING_WATER,
            Fluid::Lava => Block::FALLING_LAVA,
        }
    }

    pub const fn flowing(self, level: u8) -> Block {
        match self {
            Fluid::Water => Block::flowing_water(level),
            Fluid::Lava => Block::flowing_lava(level),
        }
    }

    /// Weakest flowing level.
    pub const MAX_LEVEL: u8 = 7;
}

pub(super) const fn all(t: u16) -> [u16; 6] {
    [t; 6]
}

pub(super) const fn column(side: u16, top: u16, bottom: u16) -> [u16; 6] {
    [side, side, top, bottom, side, side]
}

/// Six face layers of a rotated pillar (`0` Y, `1` X, `2` Z).
/// `end` on the two faces its axis points out of; sides on the other
/// faces, turned a quarter where Java's model turns the grain to run along
/// the axis.
pub(super) const fn pillar_tex(axis: u16, side: u16, turned: u16, end: u16) -> [u16; 6] {
    match axis {
        1 => [end, end, turned, turned, turned, turned],
        2 => [turned, turned, side, side, end, end],
        _ => [side, side, end, end, side, side],
    }
}

/// Side textures with `front` on the face `facing` points out of.
const fn fronted(front: u16, side: u16, top: u16, facing: Facing) -> [u16; 6] {
    let mut t = [side, side, top, top, side, side];
    t[facing.face()] = front;
    t
}

/// [`Block::is_waterlogged`]: always wet (kelp, seagrass) or the wet state
/// of a waterlogged pair.
const fn holds_water(id: u16) -> bool {
    super::overworld_blocks::waterlogged(id) || matches!(super::waterlog::pair(id), Some((_, true)))
}

pub(super) const fn make(id: u16) -> RawBlockInfo {
    use RenderKind::*;
    // v1.0 second gap round R15: a locked repeater is drawn and registered
    // as its unlocked twin (the model reads the lock).
    if let Some(unlocked) = super::redstone_blocks::locked_twin(id) {
        return make(unlocked);
    }
    // v1.0 second gap round R7c: a ceiling vine is registered and drawn
    // as the vine (its shape is `overworld_blocks::boxes`').
    if id == super::overworld_blocks::CEILING_VINE.0 {
        return make(super::overworld_blocks::VINE.0);
    }
    // v1.2 Track 8: vines with several faces are registered as the vine
    // (their model and shape are their faces'), aged kelp and cave vine
    // heads as their age-0 states, and beds with a facing as their
    // colour's original half (their model reads the facing).
    if super::vines::owns(id) {
        return make(super::overworld_blocks::VINE.0);
    }
    if let Some(o) = super::plant_ages::original(id) {
        return make(o.0);
    }
    if let Some(o) = super::bed_facing::original(id) {
        return make(o.0);
    }
    // Snowy podzol and mycelium: Java's `grass_block_snow` model, drawn as
    // the snowy grass block is.
    if let Some(o) = super::snowy::original(id) {
        let mut raw = make(o.0);
        let tex = column(tex::SNOWY_GRASS_SIDE, tex::SNOW, tex::DIRT);
        raw.tex = tex;
        raw.info.tex = tex;
        return raw;
    }
    // A BLD-04f waterlog partner looks and collides like its original.
    let canonical = super::waterlog::canonical(id);
    if canonical != id {
        let mut info = make(canonical);
        info.info.waterlogged = holds_water(id);
        return info;
    }
    if let Some(original) = super::wall_states::original(id) {
        let mut info = make(original.0);
        info.info.waterlogged = holds_water(id);
        return info;
    }
    // v1.0 second gap round R6b: anvils facing north and west and brewing
    // stands with bottles look up as their originals; R6c: turned
    // dripleaves as the north ones.
    if let Some(original) = super::model_states::alias(id) {
        return make(original);
    }
    // v1.2 Track 6: hung bells look up as the floor bell of their facing.
    if let Some(original) = super::bell_states::alias(id) {
        return make(original);
    }
    // v1.14 Track 1: pillars on their side and open barrels look up as the
    // state they were turned from, with their own faces; turned petals as
    // the north ones of their amount.
    if let Some(original) = super::turned_blocks::alias(id) {
        let mut raw = make(original);
        if let Some(tex) = super::turned_blocks::faces(id) {
            raw.tex = tex;
            raw.info.tex = tex;
        }
        return raw;
    }
    if let Some(original) = super::petals::alias(id) {
        return make(original);
    }
    let (name, kind, tex) = match id {
        id if super::wall_torches::owns(id) => super::wall_torches::registry(id),
        id if super::trial::owns(id) => super::trial::registry(id),
        id if super::copper_golem_statue::owns(id) => match super::copper_golem_statue::registry(id) {
            Some(info) => info,
            None => ("unknown", Invisible, all(0)),
        },
        id if super::frog_blocks::owns(id) => match super::frog_blocks::registry(id) {
            Some(info) => info,
            None => ("unknown", Invisible, all(0)),
        },
        id if super::creaking::owns(id) => super::creaking::registry(id),
        id if super::eyeblossom::owns(id) => super::eyeblossom::registry(id),
        id if super::infested::owns(id) => match super::infested::registry(id) {
            Some(info) => info,
            None => ("unknown", Invisible, all(0)),
        },
        id if super::gen5_blocks::owns(id) => match super::gen5_blocks::registry(id) {
            Some(info) => info,
            None => ("unknown", Invisible, all(0)),
        },
        // v1.9 Track 2: icicles, ice crystals and brittle ice.
        id if super::ice_blocks::owns(id) => match super::ice_blocks::registry(id) {
            Some(info) => info,
            None => ("unknown", Invisible, all(0)),
        },
        // v1.9 Track 1: the ice, snow brick and calcite blocks.
        id if super::ice_calcite::owns(id) => match super::ice_calcite::registry(id) {
            Some(info) => info,
            None => ("unknown", Invisible, all(0)),
        },
        id if super::cave_blocks::owns(id) => match super::cave_blocks::registry(id) {
            Some(info) => info,
            None => ("unknown", Invisible, all(0)),
        },
        id if super::biome_plants::owns(id) => match super::biome_plants::registry(id) {
            Some(info) => info,
            None => ("unknown", Invisible, all(0)),
        },
        id if super::utilities::owns(id) => match super::utilities::registry(id) {
            Some(info) => info,
            None => ("unknown", Invisible, all(0)),
        },
        8128 => ("honey block", Translucent, column(tex::HONEY_SIDE, tex::HONEY_TOP, tex::HONEY_BOTTOM)),
        super::stone_blocks::ORIGIN..=super::stone_blocks::RESERVED_LAST => match super::stone_blocks::registry(id) {
            Some((name, kind, super::stone_blocks::Tex::Faces(t))) => (name, kind, t),
            Some((name, kind, super::stone_blocks::Tex::Like(b))) => (name, kind, make(b.0).tex),
            None => ("unknown", Invisible, all(0)),
        },
        super::bees::FIRST..=super::bees::LAST => super::bees::registry(id),
        super::crops::FIRST..=super::crops::LAST => super::crops::registry(id),
        super::sniffer_plants::FIRST..=super::sniffer_plants::LAST => super::sniffer_plants::registry(id),
        15120..=super::sniffer_egg::LAST => super::sniffer_egg::registry(id),
        12256..=super::frosted_ice::LAST => super::frosted_ice::registry(id),
        // Sugar cane ages 1-15 (13952 itself stays unregistered).
        13953..=super::sugar_cane::LAST => super::sugar_cane::registry(id),
        // v1.0 gap track 6c: the thin bamboo stalks, named and drawn as the
        // thick ones (their boxes differ, `mesh`).
        super::overworld_blocks::THIN_BAMBOO_FIRST..=super::overworld_blocks::THIN_BAMBOO_LAST => {
            match super::overworld_blocks::registry(id - super::overworld_blocks::THIN_BAMBOO_FIRST + 2022) {
                Some(info) => info,
                None => ("unknown", Invisible, all(0)),
            }
        }
        // v1.0 gap Track 5b: the Nether portal along X and along Z.
        super::portal::FIRST..=super::portal::LAST => ("nether portal", Translucent, all(tex::PORTAL)),
        // v1.0 Track 4: farmland moistures 1-6.
        super::farmland::FIRST..=super::farmland::LAST => {
            super::farmland::registry(id, column(tex::DIRT, tex::FARMLAND, tex::DIRT))
        }
        super::heavy_core::FIRST..=super::heavy_core::LAST => super::heavy_core::registry(id),
        super::conduit::FIRST..=super::conduit::LAST => super::conduit::registry(id),
        super::shulker_box::FIRST..=super::shulker_box::LAST => super::shulker_box::registry(id),
        super::dried_ghast::FIRST..=super::dried_ghast::LAST => super::dried_ghast::registry(id),
        super::skulls::FIRST..=super::skulls::LAST => super::skulls::registry(id),
        super::skulls::STILL_POWERED_FIRST..=super::skulls::STILL_POWERED_LAST => super::skulls::registry(id),
        12724..=12725 => super::wither_rose::registry(id),
        12726 => super::beacon::registry(),
        super::crafter::FIRST..=super::crafter::LAST => super::crafter::registry(id),
        // v1.5 Track 4.
        super::command_block::FIRST..=super::command_block::LAST => super::command_block::registry(id),
        super::technical_blocks::FIRST..=super::technical_blocks::LAST => super::technical_blocks::registry(id),
        super::end_blocks::FIRST..=super::end_blocks::LAST => super::end_blocks::registry(id),
        super::jukebox::FIRST..=super::jukebox::LAST => super::jukebox::registry(id),
        // v1.9 Track 6: the jukebox's `playlist_mode` states.
        super::jukebox::PLAYLIST_FIRST..=super::jukebox::PLAYLIST_LAST => super::jukebox::registry(id),
        super::archaeology::FIRST..=super::archaeology::LAST => super::archaeology::registry(id),
        super::copper::FIRST..=super::copper::RESERVED_LAST
        | super::copper::WAXED_FIRST..=super::copper::WAXED_RESERVED_LAST => match super::copper::registry(id) {
            Some(info) => info,
            None => ("unknown", Invisible, all(0)),
        },
        super::wood::FIRST..=super::wood::LAST => match super::wood::registry(id) {
            Some(info) => info,
            None => ("unknown", Invisible, all(0)),
        },
        super::colour_blocks::FIRST..=super::colour_blocks::RESERVED_LAST => match super::colour_blocks::registry(id) {
            Some(info) => info,
            None => ("unknown", Invisible, all(0)),
        },
        super::bubble::FIRST..=super::bubble::LAST => match super::bubble::registry(id) {
            Some(info) => info,
            None => ("unknown", Invisible, all(0)),
        },
        7936..=7968 => match super::scaffolding::registry(id) {
            Some(info) => info,
            None => ("unknown", Invisible, all(0)),
        },
        7680..=8191 => match super::mount_states::twin(id) {
            Some(t) => {
                let twin = make(t.0);
                (twin.name, twin.info.kind, twin.tex)
            }
            None => match super::mount_states::lantern_registry(id) {
                Some(info) => info,
                None => ("unknown", Invisible, all(0)),
            },
        },
        953..=960 => match super::pumpkin_blocks::registry(id) {
            Some(info) => info,
            None => ("unknown", Invisible, all(0)),
        },
        900..=952
        | 961..=968
        | 2523
        | 2524
        | super::workstations::LECTERN_FIRST..=super::workstations::LECTERN_LAST => {
            match super::village_blocks::registry(id) {
                Some(info) => info,
                None => ("unknown", Invisible, all(0)),
            }
        }
        id if super::redstone_blocks::registry(id).is_some() => super::redstone_blocks::registry(id).unwrap(),
        id if super::rails::registry(id).is_some() => super::rails::registry(id).unwrap(),
        id if super::gadgets::registry(id).is_some() => super::gadgets::registry(id).unwrap(),
        800..=834 => match super::nether_blocks::registry(id) {
            Some(info) => info,
            None => ("unknown", Invisible, all(0)),
        },
        id if super::colors::definition(id).is_some() => super::colors::definition(id).unwrap(),
        1600..=1687 | 2500..=2507 => match super::nether_biome_blocks::registry(id) {
            Some(info) => info,
            None => ("unknown", Invisible, all(0)),
        },
        1800 => ("crying obsidian", Opaque, all(tex::CRYING_OBSIDIAN)),
        1900..=2076 | 2150..=2157 | 2160..=2164 | 2400..=2415 | 2516..=2522 => {
            match super::overworld_blocks::registry(id) {
                Some(info) => info,
                None => ("unknown", Invisible, all(0)),
            }
        }
        super::overworld_blocks::SAPLING_STAGE_ONE..=super::overworld_blocks::SAPLING_STAGE_ONE_LAST => {
            // The same sapling, stage 1: identical name and textures.
            let stage_zero = make(match super::overworld_blocks::sapling_stage_zero(id) {
                Some(b) => b.0,
                None => 0,
            });
            (stage_zero.name, stage_zero.info.kind, stage_zero.tex)
        }
        super::slab_stair_states::STAIRS_ORIGIN..=super::slab_stair_states::RESERVED_LAST => {
            match super::slab_stair_states::registry(id) {
                // A family's states share the name and textures of its existing ids.
                Some((existing, kind)) => {
                    let b = make(existing);
                    (b.name, kind, b.tex)
                }
                None => ("unknown", Invisible, all(0)),
            }
        }
        #[cfg(test)]
        32767 => ("test high cube", Opaque, all(4095)),
        #[cfg(test)]
        32766 => ("test high stairs", Shaped, all(3072)),
        #[cfg(test)]
        32765 => ("test high cross", Cross, all(2560)),
        0 => ("air", Invisible, all(0)),
        1 => ("stone", Opaque, all(tex::STONE)),
        2 => ("dirt", Opaque, all(tex::DIRT)),
        3 => ("grass", Opaque, column(tex::GRASS_SIDE, tex::GRASS_TOP, tex::DIRT)),
        4 => ("sand", Opaque, all(tex::SAND)),
        5 => ("water", Translucent, all(tex::WATER)),
        6 => ("oak log", Opaque, column(tex::LOG_SIDE, tex::LOG_TOP, tex::LOG_TOP)),
        7 => ("oak leaves", Cutout, all(tex::LEAVES)),
        8 => ("oak planks", Opaque, all(tex::PLANKS)),
        9 => ("cobblestone", Opaque, all(tex::COBBLESTONE)),
        10 => ("glass", Cutout, all(tex::GLASS)),
        11 => ("bedrock", Opaque, all(tex::BEDROCK)),
        12 => ("gravel", Opaque, all(tex::GRAVEL)),
        13 => ("snow", Opaque, all(tex::SNOW)),
        14 => ("snowy grass", Opaque, column(tex::SNOWY_GRASS_SIDE, tex::SNOW, tex::DIRT)),
        15 => ("coal ore", Opaque, all(tex::COAL_ORE)),
        16 => ("iron ore", Opaque, all(tex::IRON_ORE)),
        17 => ("gold ore", Opaque, all(tex::GOLD_ORE)),
        18 => ("diamond ore", Opaque, all(tex::DIAMOND_ORE)),
        19 => ("cactus", Cutout, column(tex::CACTUS_SIDE, tex::CACTUS_TOP, super::cactus::BOTTOM_TEX)),
        20 => ("bricks", Opaque, all(tex::BRICKS)),
        21 => ("sandstone", Opaque, column(tex::SANDSTONE_SIDE, tex::SANDSTONE_TOP, tex::SANDSTONE_TOP)),
        22 => ("glowstone", Opaque, all(tex::GLOWSTONE)),
        23 => ("spruce leaves", Cutout, all(tex::SPRUCE_LEAVES)),
        24..=30 => ("flowing water", Translucent, all(tex::WATER)),
        31 => ("falling water", Translucent, all(tex::WATER)),
        32 => ("tall grass", Cross, all(tex::TALL_GRASS)),
        33 => ("dandelion", Cross, all(tex::DANDELION)),
        34 => ("poppy", Cross, all(tex::POPPY)),
        35 => ("dead bush", Cross, all(tex::DEAD_BUSH)),
        36 => ("torch", Cross, all(tex::TORCH)),
        37 => ("lava", Translucent, all(tex::LAVA)),
        38..=40 | super::lava::FIRST..=super::lava::LAST => ("flowing lava", Translucent, all(tex::LAVA)),
        41 => ("falling lava", Translucent, all(tex::LAVA)),
        42 => ("obsidian", Opaque, all(tex::OBSIDIAN)),
        43 => ("wool", Opaque, all(tex::WOOL)),
        44 => ("crafting table", Opaque, column(tex::TABLE_SIDE, tex::TABLE_TOP, tex::PLANKS)),
        45 | 47..=49 => {
            let f = if id == 45 { Facing::South } else { Facing::ALL[id as usize - 46] };
            ("furnace", Opaque, fronted(tex::FURNACE_FRONT, tex::FURNACE_SIDE, tex::FURNACE_TOP, f))
        }
        46 | 50..=52 => {
            let f = if id == 46 { Facing::South } else { Facing::ALL[id as usize - 49] };
            ("lit furnace", Opaque, fronted(tex::FURNACE_LIT, tex::FURNACE_SIDE, tex::FURNACE_TOP, f))
        }
        53..=56 => {
            let f = Facing::ALL[id as usize - 53];
            ("chest", Opaque, fronted(tex::CHEST_FRONT, tex::CHEST_SIDE, tex::CHEST_TOP, f))
        }
        57 => ("farmland", Cutout, column(tex::DIRT, tex::FARMLAND, tex::DIRT)),
        58 => ("wet farmland", Cutout, column(tex::DIRT, tex::WET_FARMLAND, tex::DIRT)),
        59..=66 => ("wheat crops", Cross, all(tex::WHEAT_0 + (id - 59))),
        67 => ("oak sapling", Cross, all(tex::OAK_SAPLING)),
        68 => ("spruce sapling", Cross, all(tex::SPRUCE_SAPLING)),
        69 => ("spruce log", Opaque, column(tex::SPRUCE_LOG_SIDE, tex::SPRUCE_LOG_TOP, tex::SPRUCE_LOG_TOP)),
        70 => ("birch log", Opaque, column(tex::BIRCH_LOG_SIDE, tex::BIRCH_LOG_TOP, tex::BIRCH_LOG_TOP)),
        71 => ("jungle log", Opaque, column(tex::JUNGLE_LOG_SIDE, tex::JUNGLE_LOG_TOP, tex::JUNGLE_LOG_TOP)),
        72 => ("acacia log", Opaque, column(tex::ACACIA_LOG_SIDE, tex::ACACIA_LOG_TOP, tex::ACACIA_LOG_TOP)),
        73 => ("birch leaves", Cutout, all(tex::BIRCH_LEAVES)),
        74 => ("jungle leaves", Cutout, all(tex::JUNGLE_LEAVES)),
        75 => ("acacia leaves", Cutout, all(tex::ACACIA_LEAVES)),
        76 => ("spruce planks", Opaque, all(tex::SPRUCE_PLANKS)),
        77 => ("birch planks", Opaque, all(tex::BIRCH_PLANKS)),
        78 => ("jungle planks", Opaque, all(tex::JUNGLE_PLANKS)),
        79 => ("acacia planks", Opaque, all(tex::ACACIA_PLANKS)),
        80 => ("birch sapling", Cross, all(tex::BIRCH_SAPLING)),
        81 => ("jungle sapling", Cross, all(tex::JUNGLE_SAPLING)),
        82 => ("acacia sapling", Cross, all(tex::ACACIA_SAPLING)),
        83 => ("red sand", Opaque, all(tex::RED_SAND)),
        84..=90 => {
            const NAMES: [&str; 7] = [
                "terracotta",
                "orange terracotta",
                "yellow terracotta",
                "red terracotta",
                "brown terracotta",
                "white terracotta",
                "light gray terracotta",
            ];
            (NAMES[id as usize - 84], Opaque, all(tex::TERRACOTTA + (id - 84)))
        }
        91 => ("clay", Opaque, all(tex::CLAY)),
        92 => ("sugar cane", Cross, all(tex::SUGAR_CANE)),
        93 => ("pumpkin", Opaque, column(tex::PUMPKIN_SIDE, tex::PUMPKIN_TOP, tex::PUMPKIN_TOP)),
        94 => ("melon", Opaque, column(tex::MELON_SIDE, tex::MELON_TOP, tex::MELON_TOP)),
        95 => ("fern", Cross, all(tex::FERN)),
        96 => ("blue orchid", Cross, all(tex::BLUE_ORCHID)),
        97 => ("ice", Translucent, all(tex::ICE)),
        98 => ("bed foot", Cutout, column(tex::BED_SIDE_FOOT, tex::BED_TOP_FOOT, tex::PLANKS)),
        99 => ("bed head", Cutout, column(tex::BED_SIDE_HEAD, tex::BED_TOP_HEAD, tex::PLANKS)),
        100 => ("netherrack", Opaque, all(tex::NETHERRACK)),
        101 => ("soul sand", Opaque, all(tex::SOUL_SAND)),
        102 => ("nether quartz ore", Opaque, all(tex::QUARTZ_ORE)),
        103 => ("nether bricks", Opaque, all(tex::NETHER_BRICKS)),
        104 => ("nether portal", Translucent, all(tex::PORTAL)),
        105 => ("tnt", Opaque, column(tex::TNT_SIDE, tex::TNT_TOP, tex::TNT_BOTTOM)),
        106..=111 => {
            const NAMES: [&str; 6] =
                ["stone slab", "cobblestone slab", "oak slab", "sandstone slab", "brick slab", "nether brick slab"];
            let base = make(match id {
                106 => 1,
                107 => 9,
                108 => 8,
                109 => 21,
                110 => 20,
                _ => 103,
            });
            // Cutout, not opaque: the faces above and beside a slab show.
            (NAMES[id as usize - 106], Cutout, base.tex)
        }
        112..=135 => {
            const NAMES: [&str; 6] = [
                "stone stairs",
                "cobblestone stairs",
                "oak stairs",
                "sandstone stairs",
                "brick stairs",
                "nether brick stairs",
            ];
            let base = make(match (id - 112) / 4 {
                0 => 1,
                1 => 9,
                2 => 8,
                3 => 21,
                4 => 20,
                _ => 103,
            });
            (NAMES[(id as usize - 112) / 4], Shaped, base.tex)
        }
        136 => ("oak fence", Shaped, all(tex::PLANKS)),
        137..=140 => ("ladder", Shaped, all(tex::LADDER)),
        141..=148 => ("oak fence gate", Shaped, all(tex::PLANKS)),
        149..=156 => ("oak door", Shaped, all(tex::DOOR_BOTTOM)),
        157..=164 => ("oak door", Shaped, all(tex::DOOR_TOP)),
        165..=180 => ("fire", Cross, all(tex::FIRE_0)),
        181 => ("end stone", Opaque, all(tex::END_STONE)),
        182 => ("nether brick fence", Shaped, all(tex::NETHER_BRICKS)),
        183 => ("spawner", Cutout, all(tex::SPAWNER)),
        184..=187 => ("nether wart", Cross, all(tex::NETHER_WART_0 + (id - 184).saturating_sub(1))),
        188 => ("brewing stand", Shaped, column(tex::BREWING_SIDE, tex::BREWING_TOP, tex::BREWING_TOP)),
        189..=192 => ("stone brick stairs", Shaped, all(tex::STONE_BRICKS)),
        193 => ("stone brick slab", Cutout, all(tex::STONE_BRICKS)),
        194 => ("stone bricks", Opaque, all(tex::STONE_BRICKS)),
        195 => ("mossy stone bricks", Opaque, all(tex::MOSSY_STONE_BRICKS)),
        196 => ("cracked stone bricks", Opaque, all(tex::CRACKED_STONE_BRICKS)),
        197 => ("iron bars", Shaped, all(tex::IRON_BARS)),
        198 => ("bookshelf", Opaque, column(tex::BOOKSHELF, tex::PLANKS, tex::PLANKS)),
        199 => ("cobweb", Cross, all(tex::COBWEB)),
        200..=203 => ("end portal frame", Shaped, column(tex::FRAME_SIDE, tex::FRAME_TOP, tex::END_STONE)),
        204..=207 => ("end portal frame", Shaped, column(tex::FRAME_EYE_SIDE, tex::FRAME_EYE_TOP, tex::END_STONE)),
        208 => ("end portal", Shaped, all(tex::END_PORTAL)),
        209 => ("dragon egg", Shaped, all(tex::DRAGON_EGG)),
        210 => ("end gateway", Cutout, all(tex::END_PORTAL)),
        211 => ("lapis lazuli ore", Opaque, all(tex::LAPIS_ORE)),
        212 => ("block of lapis lazuli", Opaque, all(tex::LAPIS_BLOCK)),
        213 => ("enchanting table", Shaped, column(tex::ENCHANT_SIDE, tex::ENCHANT_TOP, tex::OBSIDIAN)),
        214 => ("block of iron", Opaque, all(tex::IRON_BLOCK)),
        215 | 216 => ("anvil", Shaped, column(tex::ANVIL, tex::ANVIL_TOP, tex::ANVIL)),
        217 | 218 => ("chipped anvil", Shaped, column(tex::ANVIL, tex::ANVIL_TOP + 1, tex::ANVIL)),
        219 | 220 => ("damaged anvil", Shaped, column(tex::ANVIL, tex::ANVIL_TOP + 2, tex::ANVIL)),
        221 => ("ancient debris", Opaque, column(tex::DEBRIS_SIDE, tex::DEBRIS_TOP, tex::DEBRIS_TOP)),
        222 => ("block of netherite", Opaque, all(tex::NETHERITE_BLOCK)),
        // Java's model: the tongs front on north and south, the hammer side
        // on east and west.
        223 => {
            let (front, side) = (tex::SMITHING_FRONT, tex::SMITHING_SIDE);
            ("smithing table", Opaque, [side, side, tex::SMITHING_TOP, tex::SMITHING_BOTTOM, front, front])
        }
        224 => ("mossy cobblestone", Opaque, all(tex::MOSSY_COBBLESTONE)),
        225 => ("copper ore", Opaque, all(tex::COPPER_ORE)),
        226 => ("redstone ore", Opaque, all(tex::REDSTONE_ORE)),
        227 => ("emerald ore", Opaque, all(tex::EMERALD_ORE)),
        228 => ("block of raw iron", Opaque, all(tex::RAW_IRON_BLOCK)),
        229 => ("block of raw gold", Opaque, all(tex::RAW_GOLD_BLOCK)),
        230 => ("block of raw copper", Opaque, all(tex::RAW_COPPER_BLOCK)),
        231 => ("block of copper", Opaque, all(tex::COPPER_BLOCK)),
        232 => ("block of emerald", Opaque, all(tex::EMERALD_BLOCK)),
        233 => ("granite", Opaque, all(tex::GRANITE)),
        234 => ("polished granite", Opaque, all(tex::POLISHED_GRANITE)),
        235 => ("diorite", Opaque, all(tex::DIORITE)),
        236 => ("polished diorite", Opaque, all(tex::POLISHED_DIORITE)),
        237 => ("andesite", Opaque, all(tex::ANDESITE)),
        238 => ("polished andesite", Opaque, all(tex::POLISHED_ANDESITE)),
        239 => ("tuff", Opaque, all(tex::TUFF)),
        240 => ("calcite", Opaque, all(tex::CALCITE)),
        241 => ("smooth stone", Opaque, all(tex::SMOOTH_STONE)),
        // v1.14 Track 1: Java's `cube_column`, with its own ends.
        242 => (
            "deepslate",
            Opaque,
            column(tex::DEEPSLATE, super::turned_blocks::t::DEEPSLATE_TOP, super::turned_blocks::t::DEEPSLATE_TOP),
        ),
        243 => ("cobbled deepslate", Opaque, all(tex::COBBLED_DEEPSLATE)),
        244 => ("polished deepslate", Opaque, all(tex::POLISHED_DEEPSLATE)),
        245 => ("deepslate coal ore", Opaque, all(tex::DEEPSLATE_COAL_ORE)),
        246 => ("deepslate iron ore", Opaque, all(tex::DEEPSLATE_IRON_ORE)),
        247 => ("deepslate copper ore", Opaque, all(tex::DEEPSLATE_COPPER_ORE)),
        248 => ("deepslate gold ore", Opaque, all(tex::DEEPSLATE_GOLD_ORE)),
        249 => ("deepslate redstone ore", Opaque, all(tex::DEEPSLATE_REDSTONE_ORE)),
        250 => ("deepslate emerald ore", Opaque, all(tex::DEEPSLATE_EMERALD_ORE)),
        251 => ("deepslate lapis lazuli ore", Opaque, all(tex::DEEPSLATE_LAPIS_ORE)),
        252 => ("deepslate diamond ore", Opaque, all(tex::DEEPSLATE_DIAMOND_ORE)),
        520 => ("brown mushroom", Cross, all(tex::BROWN_MUSHROOM)),
        521 => ("red mushroom", Cross, all(tex::RED_MUSHROOM)),
        522..=529 => ("carrot crops", Cross, all(tex::CARROT_0 + (id - 522))),
        530..=537 => ("potato crops", Cross, all(tex::POTATO_0 + (id - 530))),
        538..=544 => ("cake", Shaped, column(tex::CAKE_SIDE, tex::CAKE_TOP, tex::CAKE_BOTTOM)),
        331 => ("cobblestone wall", Shaped, all(tex::COBBLESTONE)),
        332 => ("stone brick wall", Shaped, all(tex::STONE_BRICKS)),
        333 => ("dark oak log", Opaque, column(tex::DARK_OAK_LOG_SIDE, tex::DARK_OAK_LOG_TOP, tex::DARK_OAK_LOG_TOP)),
        334 => ("mangrove log", Opaque, column(tex::MANGROVE_LOG_SIDE, tex::MANGROVE_LOG_TOP, tex::MANGROVE_LOG_TOP)),
        335 => ("cherry log", Opaque, column(tex::CHERRY_LOG_SIDE, tex::CHERRY_LOG_TOP, tex::CHERRY_LOG_TOP)),
        336 => ("dark oak planks", Opaque, all(tex::DARK_OAK_PLANKS)),
        337 => ("mangrove planks", Opaque, all(tex::MANGROVE_PLANKS)),
        338 => ("cherry planks", Opaque, all(tex::CHERRY_PLANKS)),
        id if super::forms::stone_form(id).is_some() => {
            let form = super::forms::stone_form(id).unwrap();
            let base = match form {
                super::forms::StoneForm::Wall { index } => super::forms::wall_material(index),
                super::forms::StoneForm::Stairs { index, .. } | super::forms::StoneForm::Slab { index } => {
                    super::forms::stone_base(index)
                }
            };
            let kind = match form {
                super::forms::StoneForm::Slab { .. } => Cutout,
                _ => Shaped,
            };
            (super::forms::stone_name(form), kind, make(base.0).tex)
        }
        id if super::forms::wood_form(id).is_some() => {
            let form = super::forms::wood_form(id).unwrap();
            let name = super::forms::wood_name(form);
            match form {
                super::forms::WoodForm::Door { index, upper, .. } => {
                    (name, Shaped, all(super::forms::door_tex(index, upper)))
                }
                super::forms::WoodForm::Slab { index } => (name, Cutout, make(super::forms::wood_planks(index).0).tex),
                super::forms::WoodForm::Stairs { index, .. }
                | super::forms::WoodForm::Fence { index }
                | super::forms::WoodForm::Gate { index, .. } => {
                    (name, Shaped, make(super::forms::wood_planks(index).0).tex)
                }
            }
        }
        500 | 504 | 505 => ("rail", Shaped, all(tex::RAIL)),
        501..=503 => ("rail", Shaped, all(tex::RAIL_EW)),
        506 => ("rail", Shaped, all(tex::RAIL_SE)),
        507 => ("rail", Shaped, all(tex::RAIL_SW)),
        508 => ("rail", Shaped, all(tex::RAIL_NW)),
        509 => ("rail", Shaped, all(tex::RAIL_NE)),
        _ => ("unknown", Invisible, all(0)),
    };
    // Ice is see-through like water but solid underfoot; End portals are
    // a surface to fall through.
    let stained_glass = matches!(id, 624..=639);
    let solid = (matches!(kind, Opaque | Cutout | Shaped)
        || Block(id).is_barrier()
        || id == 97
        || id == 8128
        || stained_glass
        || super::stone_blocks::translucent_solid(id)
        || super::ice_blocks::translucent_solid(id)
        || super::frosted_ice::owns(id))
        && id != 208
        && id != 210
        && !super::cave_blocks::passable(id)
        // v1.14 Track 1: torches on walls are `noCollision`.
        && !super::wall_torches::owns(id);
    let info = BlockInfo {
        kind,
        solid: solid && !(id >= 7936 && id <= 7968) && id != super::frog_blocks::FROGSPAWN.0,
        self_cull: matches!(id, 5 | 10 | 97 | 104 | 7968 | 8128)
            || super::portal::owns(id)
            || stained_glass
            || super::stone_blocks::self_cull(id)
            || super::copper::self_culls(id),
        tex,
        waterlogged: holds_water(id),
    };
    RawBlockInfo { name, tex, info }
}

/// States per part of [`INFO`]'s evaluation.
const INFO_PART: usize = STATE_CAPACITY / 4;

const fn info_part(start: usize) -> [BlockInfo; INFO_PART] {
    let mut arr = [make(0).info; INFO_PART];
    let mut i = 0;
    while i < INFO_PART {
        arr[i] = make((start + i) as u16).info;
        i += 1;
    }
    arr
}

// Evaluating every state takes longer than the lint's default budget, so
// the table is evaluated in four parts (each its own evaluation, which
// keeps rustc's long-evaluation progress warning away); the loops are
// bounded by `STATE_CAPACITY`. The parts are consts, not statics, so the
// binary holds only `INFO` (clippy's `large_const_arrays` warns of copies at
// each use; each part has one, at compile time).
#[allow(long_running_const_eval, clippy::large_const_arrays)]
const INFO_0: [BlockInfo; INFO_PART] = info_part(0);
#[allow(long_running_const_eval, clippy::large_const_arrays)]
const INFO_1: [BlockInfo; INFO_PART] = info_part(INFO_PART);
#[allow(long_running_const_eval, clippy::large_const_arrays)]
const INFO_2: [BlockInfo; INFO_PART] = info_part(2 * INFO_PART);
#[allow(long_running_const_eval, clippy::large_const_arrays)]
const INFO_3: [BlockInfo; INFO_PART] = info_part(3 * INFO_PART);

/// A table with an entry per block state. The game's own states are filled in
/// by the compiler and never change. The states of mods
/// ([`crate::mods::content::FIRST_STATE`] on) are written once at launch, by
/// [`fill_mod_states`].
///
/// v1.13 Track 1: the wrapper has the layout of the array and an indexed read
/// is the same single load, so the hot lookups cost what they did. It only
/// moves the table from read-only memory to writable memory.
#[repr(transparent)]
pub struct StateTable<T>(std::cell::UnsafeCell<[T; STATE_CAPACITY]>);

// SAFETY: threads share it to read. The one writer, `fill_mod_states`, is
// unsafe, and its caller promises that nothing reads or refers to the entries
// it writes until it is done.
unsafe impl<T: Sync> Sync for StateTable<T> {}

impl<T: Copy> StateTable<T> {
    const fn new(entries: [T; STATE_CAPACITY]) -> Self {
        Self(std::cell::UnsafeCell::new(entries))
    }

    /// # Safety
    /// `i` must be below [`STATE_CAPACITY`].
    #[inline(always)]
    pub unsafe fn get_unchecked(&self, i: usize) -> &T {
        // SAFETY: in bounds by the caller's promise. It refers to this entry
        // alone, so a reference to one of the game's own states says nothing
        // about the entries `fill_mod_states` writes.
        unsafe { &*self.0.get().cast::<T>().add(i) }
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = &T> {
        // SAFETY: `i` is in bounds.
        (0..STATE_CAPACITY).map(|i| unsafe { self.get_unchecked(i) })
    }

    /// # Safety
    /// `i` must be below [`STATE_CAPACITY`], and nothing may read or refer to
    /// entry `i` before this returns.
    unsafe fn write(&self, i: usize, entry: T) {
        // SAFETY: in bounds, and unshared, by the caller's promise.
        unsafe { self.0.get().cast::<T>().add(i).write(entry) }
    }
}

impl<T: Copy> std::ops::Index<usize> for StateTable<T> {
    type Output = T;

    #[inline]
    fn index(&self, i: usize) -> &T {
        assert!(i < STATE_CAPACITY);
        // SAFETY: checked above.
        unsafe { self.get_unchecked(i) }
    }
}

/// v1.13 Track 1: one state's entries in the tables below.
#[derive(Clone, Copy)]
pub(crate) struct ModState {
    pub info: BlockInfo,
    pub emission: u8,
    pub opacity: u8,
    /// [`Block::uses_shape_for_light_occlusion`].
    pub shape_light: bool,
}

/// v1.13 Track 1: writes the entries of the mods' states, one for each from
/// [`crate::mods::content::FIRST_STATE`].
///
/// # Safety
/// Nothing may have read an entry of those states, or read one on another
/// thread before this returns.
pub(crate) unsafe fn fill_mod_states(states: &[ModState]) {
    let first = usize::from(crate::mods::content::FIRST_STATE);
    for (i, s) in states.iter().take(crate::mods::content::STATES).enumerate() {
        let i = first + i;
        // SAFETY: the mods' range ends below `STATE_CAPACITY`, and the caller
        // promises that no one else has these entries.
        unsafe {
            INFO.write(i, s.info);
            EMISSION.write(i, s.emission);
            LIGHT_OPACITY.write(i, s.opacity);
            SHAPE_LIGHT.write(i, s.shape_light);
            OPAQUE.write(i, matches!(s.info.kind, RenderKind::Opaque));
        }
    }
}

/// What the compiler knows of [`INFO`]: a table that is written at launch
/// can't be read while compiling.
const OWN_INFO: &[BlockInfo; STATE_CAPACITY] = &OWN_INFO_TABLE;

/// Hot per-state block metadata (16 bytes, no pointers, so no dynamic
/// relocations and twice the cache density).
pub static INFO: StateTable<BlockInfo> = StateTable::new(OWN_INFO_TABLE);

#[allow(clippy::large_const_arrays)]
const OWN_INFO_TABLE: [BlockInfo; STATE_CAPACITY] = {
    let parts = [INFO_0, INFO_1, INFO_2, INFO_3];
    let mut arr = [make(0).info; STATE_CAPACITY];
    let mut i = 0;
    while i < STATE_CAPACITY {
        arr[i] = parts[i / INFO_PART][i % INFO_PART];
        i += 1;
    }
    arr
};

/// Cold per-state display names, built once on first use instead of emitting
/// 32,768 string pointers and dynamic relocations in `.data.rel.ro`/`.rela.dyn`.
static NAMES: std::sync::LazyLock<Box<[&'static str; STATE_CAPACITY]>> = std::sync::LazyLock::new(|| {
    crate::mods::content::seal();
    let mut names: Box<[&'static str; STATE_CAPACITY]> =
        vec![""; STATE_CAPACITY].into_boxed_slice().try_into().unwrap();
    for (i, slot) in names.iter_mut().enumerate() {
        *slot = make(i as u16).name;
    }
    names
});

/// [`Block::shaped`] of every state, worked out once: collision, climbing and
/// movement ask it of several cells for every mob on every tick.
static SHAPED: std::sync::LazyLock<Box<[Option<Shaped>]>> = std::sync::LazyLock::new(|| {
    crate::mods::content::seal();
    (0..STATE_CAPACITY as u16).map(|id| Block(id).decode_shaped()).collect()
});

/// A yes-or-no question about a block answered for every state, one bit each.
pub struct StateSet(Box<[u64; STATE_CAPACITY / 64]>);

impl StateSet {
    #[track_caller]
    pub fn of(test: impl Fn(Block) -> bool) -> Self {
        crate::mods::content::seal();
        let mut bits = Box::new([0; STATE_CAPACITY / 64]);
        for id in (0..STATE_CAPACITY).filter(|&id| test(Block(id as u16))) {
            bits[id / 64] |= 1 << (id % 64);
        }
        Self(bits)
    }

    #[inline]
    pub fn has(&self, b: Block) -> bool {
        let id = b.slot();
        self.0[id / 64] >> (id % 64) & 1 != 0
    }
}

/// States whose occlusion geometry participates in Java light propagation.
const fn shape_blocks_light(id: u16) -> bool {
    // Mesh bit tests use 32766 as a stairs stand-in at the layer limit.
    #[cfg(test)]
    if id == 32766 {
        return true;
    }
    if matches!(id, 57 | 58 | 900 | 1910 | 2516..=2522)
        || super::farmland::owns(id)
        || super::wood::shape_blocks_light(id)
    {
        return true;
    }
    if let Some((_, 0..=4)) = super::nether_blocks::form(id) {
        return true;
    }
    if matches!(id, 106..=135 | 189..=193) || super::slab_stair_states::uses_shape_for_light(id) {
        return true;
    }
    if let Some(super::forms::StoneForm::Stairs { .. } | super::forms::StoneForm::Slab { .. }) =
        super::forms::stone_form(id)
    {
        return true;
    }
    matches!(
        super::forms::wood_form(id),
        Some(super::forms::WoodForm::Stairs { .. } | super::forms::WoodForm::Slab { .. })
    )
}

/// Emission has no positional dependency; avoid decoding orientation/forms
/// for every cell of the lighting region. The exhaustive test below keeps
/// this table equivalent to the original base-state lookup.
static EMISSION: StateTable<u8> = StateTable::new({
    let mut arr = [0; STATE_CAPACITY];
    let mut i = 0;
    while i < STATE_CAPACITY {
        arr[i] = emission_of(i);
        i += 1;
    }
    arr
});

/// Per-state emission for [`EMISSION`]. A BLD-04f partner glows like its
/// original, except dry sea pickles (`SeaPickleBlock.isDead`), which don't.
const fn emission_of(i: usize) -> u8 {
    if let Some(level) = Block(i as u16).light_level() {
        return level;
    }
    let canonical = super::waterlog::canonical(i as u16) as usize;
    if canonical != i {
        return match super::waterlog::family_pair(i as u16) {
            Some((_, false)) if super::overworld_blocks::pickle_count(Block(canonical as u16)).is_some() => 0,
            _ => emission_of(canonical),
        };
    }
    {
        match i {
            _ if super::frog_blocks::owns(i as u16) => super::frog_blocks::emission(i as u16),
            _ if super::trial::owns(i as u16) => super::trial::emission(i as u16),
            _ if super::end_blocks::owns(i as u16) => super::end_blocks::emission(i as u16),
            _ if super::wall_torches::owns(i as u16) => super::wall_torches::emission(i as u16),
            12726 => 15,                                            // beacon
            30848..=30849 => super::conduit::LIGHT,                 // conduit
            22 | 37..=41 | 165..=180 | 208 | 210 => 15,             // glowstone, lava, fire, portals
            32700..=32703 => 15,                                    // flowing lava's odd levels
            36 => 14,                                               // torch
            46 | 50..=52 | 913..=916 | 921..=924 => 13,             // lit furnace, every facing
            104 => 11,                                              // Nether portal
            _ if super::portal::owns(i as u16) => 11,               // ... along X or Z
            200..=207 | 209 => 1,                                   // portal frames and dragon egg
            213 => 7,                                               // enchanting table
            1152 | 1154 | 1156 | 1158 | 1160 => 7,                  // lit redstone torches
            1435..=1436 => 9,                                       // glowing redstone ores
            1211 => 15,                                             // lit redstone lamp
            957..=960 => 15,                                        // jack o'lanterns
            7920..=7927 => super::mount_states::emission(i as u16), // lanterns
            812 => 3,                                               // magma
            1600..=1687 => super::nether_biome_blocks::emission(i as u16),
            1800 => 10, // crying obsidian
            1900..=2076 | 2400..=2415 => super::overworld_blocks::emission(i as u16),
            // v1.2 Track 8: aged cave vine heads with berries glow (14).
            _ if super::plant_ages::owns(i as u16) => match super::plant_ages::original(i as u16) {
                Some(o) => super::overworld_blocks::emission(o.0),
                None => 0,
            },
            _ if super::copper::owns(i as u16) => super::copper::emission(i as u16),
            24576..=28671 => super::colour_blocks::emission(i as u16), // candles
            28672..=29695 => super::utilities::emission(i as u16),
            _ if super::cave_blocks::owns(i as u16) => super::cave_blocks::emission(i as u16),
            9984..=10111 => super::biome_plants::emission(i as u16),
            _ if super::ice_blocks::owns(i as u16) => super::ice_blocks::emission(i as u16),
            _ => 0,
        }
    }
}

/// [`shape_blocks_light`] per state: light and heightmap code ask for
/// every transparent cell, so it must not decode forms per call.
static SHAPE_LIGHT: StateTable<bool> = StateTable::new({
    let mut arr = [false; STATE_CAPACITY];
    let mut i = 0;
    while i < STATE_CAPACITY {
        arr[i] = shape_blocks_light(super::waterlog::canonical(i as u16));
        i += 1;
    }
    arr
});

const fn opacity_part(start: usize) -> [u8; INFO_PART] {
    let mut arr = [15u8; INFO_PART];
    let mut i = 0;
    while i < INFO_PART {
        arr[i] = opacity_of(start + i);
        i += 1;
    }
    arr
}

// Evaluated in four parts, like `INFO`, to keep each evaluation short.
#[allow(long_running_const_eval, clippy::large_const_arrays)]
const OPACITY_0: [u8; INFO_PART] = opacity_part(0);
#[allow(long_running_const_eval, clippy::large_const_arrays)]
const OPACITY_1: [u8; INFO_PART] = opacity_part(INFO_PART);
#[allow(long_running_const_eval, clippy::large_const_arrays)]
const OPACITY_2: [u8; INFO_PART] = opacity_part(2 * INFO_PART);
#[allow(long_running_const_eval, clippy::large_const_arrays)]
const OPACITY_3: [u8; INFO_PART] = opacity_part(3 * INFO_PART);

static LIGHT_OPACITY: StateTable<u8> = StateTable::new({
    let parts = [OPACITY_0, OPACITY_1, OPACITY_2, OPACITY_3];
    let mut arr = [15u8; STATE_CAPACITY];
    let mut i = 0;
    while i < STATE_CAPACITY {
        arr[i] = parts[i / INFO_PART][i % INFO_PART];
        i += 1;
    }
    arr
});

/// Per-state dampening for [`LIGHT_OPACITY`] (Java `getLightDampening`).
const fn opacity_of(i: usize) -> u8 {
    // A waterlogged state no longer propagates skylight down
    // (`propagatesSkylightDown` is false with a fluid), so it dampens by 1
    // unless its dry state is already opaque; a shape that occludes light
    // keeps doing so through `uses_shape_for_light_occlusion`.
    if let Some((dry, true)) = super::waterlog::pair(i as u16) {
        let dry = opacity_of(dry as usize);
        return if dry > 1 { dry } else { 1 };
    }
    if let Some(opacity) = super::stone_blocks::opacity(i as u16) {
        return opacity;
    }
    match OWN_INFO[i].kind {
        // Eight snow layers have a full occlusion shape. Other dry
        // partial blocks have zero dampening; their shared faces, rather
        // than whole cells, block light (BlockBehaviour / LightEngine).
        _ if i == 2522 => 15,
        _ if shape_blocks_light(super::waterlog::canonical(i as u16)) => 0,
        // Dry copper grates are see-through like glass (`TransparentBlock`).
        _ if super::copper::clear(i as u16) => 0,
        // A cactus's shape doesn't fill its cell (`propagatesSkylightDown`).
        _ if super::growth_states::cactus_age(Block(i as u16)).is_some() => 0,
        RenderKind::Opaque => 15,
        // Kelp and seagrass dim light like the water they hold.
        _ if super::overworld_blocks::waterlogged(i as u16) => 1,
        RenderKind::Invisible | RenderKind::Undrawn | RenderKind::Cross | RenderKind::Shaped => 0,
        _ if matches!(i, 10 | 98 | 99 | 576..=623 | 624..=639 | 8128) => 0, // glass, beds, stained glass
        _ => 1,                                                             // leaves, water: attenuate skylight too
    }
}

static OPAQUE: StateTable<bool> = StateTable::new({
    let mut arr = [false; STATE_CAPACITY];
    let mut i = 0;
    while i < STATE_CAPACITY {
        arr[i] = matches!(OWN_INFO[i].kind, RenderKind::Opaque);
        i += 1;
    }
    arr
});

/// v1.0 gap track 6: block items Java 26.3 draws as a flat sprite of one of
/// the block's own textures (`item/generated` with a `block/...` layer, from
/// `tests/fixtures/java/26.3/item_models.json`), which drew their world
/// shape in 3D until 2026-11-27: glass panes show their glass, bars their
/// bars, and the lily pad, vine and frogspawn their own texture. (The
/// lever, redstone torch and tripwire hook stay 3D: their textures are
/// their boxes' materials, not sprites like Java's.)
const JAVA_FLAT_BLOCK_ITEMS: &[&str] = &[
    "glass_pane",
    "white_stained_glass_pane",
    "orange_stained_glass_pane",
    "magenta_stained_glass_pane",
    "light_blue_stained_glass_pane",
    "yellow_stained_glass_pane",
    "lime_stained_glass_pane",
    "pink_stained_glass_pane",
    "gray_stained_glass_pane",
    "light_gray_stained_glass_pane",
    "cyan_stained_glass_pane",
    "purple_stained_glass_pane",
    "blue_stained_glass_pane",
    "brown_stained_glass_pane",
    "green_stained_glass_pane",
    "red_stained_glass_pane",
    "black_stained_glass_pane",
    "iron_bars",
    "copper_bars",
    "exposed_copper_bars",
    "weathered_copper_bars",
    "oxidized_copper_bars",
    "waxed_copper_bars",
    "waxed_exposed_copper_bars",
    "waxed_weathered_copper_bars",
    "waxed_oxidized_copper_bars",
    "lily_pad",
    "vine",
    "frogspawn",
];

/// Whether `block` is the block of one of [`JAVA_FLAT_BLOCK_ITEMS`]' items.
fn java_flat_block_item(block: Block) -> bool {
    static BLOCKS: std::sync::OnceLock<Vec<Block>> = std::sync::OnceLock::new();
    BLOCKS
        .get_or_init(|| {
            JAVA_FLAT_BLOCK_ITEMS
                .iter()
                // The vine's English name is plural ("Vines").
                .filter_map(|&id| crate::java_registry::item(id, if id == "vine" { "Vines" } else { "" }))
                .filter_map(crate::item::Item::block)
                .collect()
        })
        .contains(&block)
}

#[cfg(test)]
mod tests {

    #[test]
    fn texture_pages_fit_every_adapter_limit() {
        let min = tex::COUNT.div_ceil(tex::PAGES as u32);
        for limit in [0, 256, 512, min - 1, min, 707, 1023, 1024, 2048, tex::COUNT - 1, tex::COUNT, tex::CAPACITY] {
            match tex::page_layers(limit) {
                Err(required) => assert!(limit < min && required == min),
                Ok(None) => assert!(limit >= tex::COUNT),
                Ok(Some(n)) => {
                    assert_eq!(n, limit);
                    assert!(n < tex::COUNT && tex::COUNT.div_ceil(n) <= tex::PAGES as u32);
                }
            }
        }
    }
    use super::*;

    /// The name index answers exactly as 1.0's scan over every state did.
    #[test]
    fn name_index_matches_a_scan_of_every_state() {
        fn scan(name: &str) -> Option<Block> {
            let name = name.replace('_', " ");
            let explicit = [
                ("waxed copper block", Block(crate::world::copper::WAXED_FIRST)),
                ("scaffolding", crate::world::scaffolding::SCAFFOLDING),
                ("ominous vault", crate::world::trial::OMINOUS_VAULT),
                ("moving piston", crate::world::redstone_blocks::MOVING),
                ("white wool", Block::WOOL),
                ("nether portal", crate::world::portal::AXIS_X),
            ];
            if let Some(&(_, b)) = explicit.iter().find(|(n, _)| *n == name) {
                return Some(b);
            }
            (0..STATE_CAPACITY as u16)
                .map(Block)
                .find(|b| b.kind() != RenderKind::Invisible && b.name() == name)
                .map(|b| {
                    if crate::world::copper_golem_statue::owns(b.0)
                        || crate::world::end_blocks::is_end_rod(b)
                        || crate::world::crafter::owns(b.0)
                        || crate::world::command_block::owns(b.0)
                        || crate::world::technical_blocks::owns(b.0)
                        || crate::world::ice_blocks::owns(b.0)
                    {
                        b.base()
                    } else {
                        b
                    }
                })
                .or((name == "air").then_some(Block::AIR))
        }
        let mut names: Vec<String> = (0..STATE_CAPACITY as u16).map(|b| Block(b).name().to_owned()).collect();
        names.sort();
        names.dedup();
        let underscored: Vec<String> = names.iter().map(|n| n.replace(' ', "_")).collect();
        names.extend(underscored);
        names.extend(["air", "moving_piston", "white wool", "not a block", ""].map(String::from));
        for name in &names {
            assert_eq!(Block::from_name(name), scan(name), "{name:?}");
        }
    }

    #[test]
    fn emission_table_matches_base_state_lookup_for_every_state() {
        fn reference(block: Block) -> u8 {
            if let Some(level) = block.light_level() {
                return level;
            }
            let canonical = block.canonical();
            if canonical != block {
                // A BLD-04f partner glows like its original; a dry sea
                // pickle is dead (`SeaPickleBlock.isDead`).
                let dead = super::super::overworld_blocks::pickle_count(canonical).is_some() && !block.is_waterlogged();
                return if dead { 0 } else { reference(canonical) };
            }
            match super::super::redstone_blocks::component(block) {
                Some(super::super::redstone_blocks::Component::Torch { lit, .. }) => return if lit { 7 } else { 0 },
                Some(super::super::redstone_blocks::Component::Lamp(on)) => return if on { 15 } else { 0 },
                Some(super::super::redstone_blocks::Component::GlowingOre(_)) => return 9,
                _ => {}
            }
            if (1900..=2076).contains(&block.0) || (2400..=2415).contains(&block.0) {
                return super::super::overworld_blocks::emission(block.0);
            }
            // Java's copper bulbs (`litBlockEmission` 15, 12, 8, 4), lanterns and torches.
            if let Some((stage, lit, _)) = super::super::copper::bulb(block) {
                return if lit { [15, 12, 8, 4][stage as usize] } else { 0 };
            }
            match super::super::copper::state(block).map(|c| c.family) {
                Some(super::super::copper::Family::Lantern) => return 15,
                Some(super::super::copper::Family::Torch) => return 14,
                _ => {}
            }
            {
                use super::super::colour_blocks::candle;
                // `CandleBlock.LIGHT_EMISSION` and `litBlockEmission(3)`.
                if let Some(c) = candle::decode(block.0) {
                    return if c.lit { 3 * c.candles } else { 0 };
                }
                if let Some((_, lit)) = candle::decode_cake(block.0) {
                    return if lit { 3 } else { 0 };
                }
            }
            // `Blocks.BEACON`: `lightLevel(state -> 15)`.
            if block == super::super::beacon::BEACON {
                return 15;
            }
            // `CaveVines.emission(14)` on every age (v1.2 Track 8).
            if super::super::plant_ages::owns(block.0) {
                return if super::super::plant_ages::has_berries(block) { 14 } else { 0 };
            }
            // `Blocks.CONDUIT`: `lightLevel(state -> 15)`.
            if super::super::conduit::owns(block.0) {
                return 15;
            }
            // `TrialSpawnerState.lightLevel` and `VaultState.LightLevel`.
            if let Some((state, _)) = super::super::trial::spawner(block) {
                return state.light();
            }
            if let Some((_, state, _)) = super::super::trial::vault(block) {
                return state.light();
            }
            // `Blocks.END_ROD`: `lightLevel(14)`.
            if super::super::end_blocks::is_end_rod(block) {
                return 14;
            }
            // Checked against Java in `cave_blocks::tests`.
            if super::super::cave_blocks::owns(block.0) {
                return super::super::cave_blocks::emission(block.0);
            }
            if super::super::biome_plants::owns(block.0) {
                return if block == super::super::biome_plants::FIREFLY_BUSH { 2 } else { 0 };
            }
            // Checked against Java in `utilities::tests`.
            if super::super::utilities::owns(block.0) {
                return super::super::utilities::emission(block.0);
            }
            // v1.9 Track 2: `IceCrystalBlock`'s `lightLevel(state -> 4)`.
            if super::super::ice_blocks::crystal_of(block).is_some() {
                return super::super::ice_blocks::CRYSTAL_LIGHT;
            }
            {
                use super::super::nether_biome_blocks as nb;
                match block {
                    nb::SHROOMLIGHT => return 15,
                    nb::SOUL_FIRE => return 10,
                    _ => {}
                }
            }
            match block.base() {
                super::super::frog_blocks::OCHRE
                | super::super::frog_blocks::VERDANT
                | super::super::frog_blocks::PEARLESCENT => 15,
                super::super::mount_states::LANTERN => 15,
                super::super::mount_states::SOUL_LANTERN => 10,
                Block::MAGMA => 3,
                Block::CRYING_OBSIDIAN => 10,
                Block::GLOWSTONE => 15,
                Block::TORCH => 14,
                super::super::nether_biome_blocks::SOUL_TORCH => 10,
                Block::LIT_FURNACE | Block::LIT_SMOKER | Block::LIT_BLAST_FURNACE => 13,
                Block::JACK_O_LANTERN => 15,
                Block::NETHER_PORTAL => 11,
                Block::END_PORTAL | Block::END_GATEWAY => 15,
                // Java: all frame states glow faintly, with or without an eye.
                Block::END_PORTAL_FRAME | Block::DRAGON_EGG => 1,
                Block::ENCHANTING_TABLE => 7,
                b if b.is_lava() => 15,
                b if b.is_fire() => 15,
                _ => 0,
            }
        }
        for id in 0..STATE_CAPACITY as u16 {
            assert_eq!(Block(id).emission(), reference(Block(id)), "state {id}");
        }
    }

    #[test]
    fn the_base_table_matches_the_family_checks_for_every_state() {
        for id in 0..STATE_CAPACITY as u16 {
            assert_eq!(Block(id).base(), Block(id).base_uncached(), "state {id}");
        }
    }

    #[test]
    fn stronghold_blocks_follow_java_rules() {
        use crate::item::{Tier, ToolKind};
        let sword = Some(Item::tool(ToolKind::Sword, Tier::Wood));
        assert!(crate::mining::can_harvest(Block::COBWEB, sword) && !crate::mining::can_harvest(Block::COBWEB, None));
        assert_eq!(Block::COBWEB.drop(), Some(Item::STRING));
        assert_eq!(Block::COBWEB.hardness(), 4.0);
        assert_eq!(crate::mining::break_time(Block::COBWEB, sword), 0.4);
        assert_eq!(crate::mining::break_time(Block::COBWEB, None), 20.0);
        assert!(!Block::COBWEB.is_solid());
        let eyed = Block(204);
        assert_eq!(eyed.with_facing(Facing::East), Block(206), "turning keeps the eye");
        assert_eq!(Block(201).base(), Block::END_PORTAL_FRAME);
        for id in 200..=207 {
            assert_eq!(Block(id).emission(), 1);
        }
        assert_eq!(Block::END_PORTAL_FRAME.hardness(), f32::INFINITY);
        assert!(!Block::END_PORTAL.is_solid() && Block::END_PORTAL.emission() == 15);
        assert_eq!(Block::slab_of(Block::STONE_BRICKS), Some(Block::STONE_BRICK_SLAB));
        assert_eq!(Block::STONE_BRICK_STAIRS.with_facing(Facing::West).stairs_base(), Some(Block::STONE_BRICKS));
        assert!(crate::world::shape::pane_connects(Block::STONE) && !crate::world::shape::pane_connects(Block::AIR));
    }

    #[test]
    fn block_layers_are_not_item_icons() {
        for index in 0..300 {
            assert_eq!(tex::item_index(tex::item_layer(index)), Some(index));
        }
        for layer in 0..tex::CAPACITY as u16 {
            assert_eq!(tex::item_index(layer), None);
        }
    }

    #[test]
    fn smithing_table_has_its_fixed_id_textures_and_axe_rules() {
        assert_eq!(Block::SMITHING_TABLE, Block(223));
        assert_eq!(Block::from_name("smithing_table"), Some(Block::SMITHING_TABLE));
        assert_eq!(Block::SMITHING_TABLE.name(), "smithing table");
        assert_eq!(Block::COPPER_ORE, Block(225));
        assert_eq!(Block::EMERALD_BLOCK, Block(232));
        assert_eq!(Block::from_name("copper_ore"), Some(Block::COPPER_ORE));
        assert_eq!(Block::from_name("block of raw iron"), Some(Block::RAW_IRON_BLOCK));
        assert_eq!(Block::IRON_ORE.drop(), Some(Item::RAW_IRON));
        assert_eq!(Block::COPPER_ORE.drop(), None);
        assert_eq!(Block::REDSTONE_ORE.harvest_level(), Some(2));
        assert_eq!(Block::COPPER_ORE.harvest_level(), Some(1));
        assert_eq!(Block::EMERALD_BLOCK.hardness(), 5.0);
        assert!(Block::creative_palette().any(|b| b == Block::EMERALD_ORE));
        assert_eq!(Item::from_name("raw_copper"), Some(Item::RAW_COPPER));
        assert_eq!(Item::REDSTONE, Item(365));
        assert_eq!(Block::GRANITE, Block(233));
        assert_eq!(Block::DEEPSLATE_DIAMOND_ORE, Block(252));
        assert_eq!(Block::from_name("polished_andesite"), Some(Block::POLISHED_ANDESITE));
        assert_eq!(Block::DEEPSLATE.drop(), Some(Block::COBBLED_DEEPSLATE.into()));
        assert_eq!(Block::DEEPSLATE_IRON_ORE.drop(), Some(Item::RAW_IRON));
        assert_eq!(Block::DEEPSLATE_IRON_ORE.as_stone_ore(), Block::IRON_ORE);
        assert_eq!(Block::DEEPSLATE_DIAMOND_ORE.harvest_level(), Some(2));
        assert_eq!(Block::DEEPSLATE_COAL_ORE.harvest_level(), Some(0));
        assert_eq!(Block::GRANITE.hardness(), 1.5);
        assert_eq!(Block::CALCITE.hardness(), 0.75);
        assert_eq!(Block::DEEPSLATE.hardness(), 3.0);
        assert_eq!(Block::COBBLED_DEEPSLATE.hardness(), 3.5);
        assert_eq!(Block::DEEPSLATE_IRON_ORE.hardness(), 4.5);
        assert_eq!(Block::GRANITE.best_tool(), Some(ToolKind::Pickaxe));
        assert!(Block::creative_palette().any(|b| b == Block::TUFF));
        assert!(Block::creative_palette().any(|b| b == Block::DEEPSLATE_EMERALD_ORE));
        assert_eq!(Block::DARK_OAK_LOG, Block(333));
        assert_eq!(Block::CHERRY_PLANKS, Block(338));
        assert_eq!(Block(499).name(), "cherry door");
        assert!(Block(499).is_door_upper());
        assert_eq!(crate::world::forms::wood_id(0, 0).stairs_base(), Some(Block::DARK_OAK_PLANKS));
        assert_eq!(crate::world::forms::stone_id(0, 0).stairs_base(), Some(Block::MOSSY_COBBLESTONE));
        assert_eq!(crate::world::forms::stone_id(10, 4).slab_base(), Some(Block::DEEPSLATE));
        assert_eq!(Block::COBBLESTONE_WALL.wall_base(), Some(Block::COBBLESTONE));
        assert_eq!(Block::from_name("cherry_door"), Some(crate::world::forms::wood_id(6, 14)));
        assert_eq!(Item::from_name("spruce_door"), Some(Item::from_block(crate::world::forms::wood_id(1, 14))));
        assert_eq!(Item::from_name("oak_door"), Some(Item::OAK_DOOR));
        assert!(Block::creative_palette().any(|b| b == Block::CHERRY_LOG));
        assert!(Block::creative_palette().any(|b| b == crate::world::forms::wood_id(6, 14)));
        assert!(!Block::creative_palette().any(|b| b == Block(499)));
        let gate = crate::world::forms::wood_id(2, 6);
        assert_eq!(gate.with_facing(Facing::East).shaped(), Some(Shaped::Gate { facing: Facing::East, open: false }));
        assert_eq!(gate.toggled(Facing::South).shaped(), Some(Shaped::Gate { facing: Facing::South, open: true }));
        let deepslate_slab = crate::world::forms::stone_id(10, 4);
        let dark_oak_stairs = crate::world::forms::wood_id(0, 0);
        assert!(deepslate_slab.light_opacity() == 0 && deepslate_slab.uses_shape_for_light_occlusion());
        assert!(dark_oak_stairs.uses_shape_for_light_occlusion() && dark_oak_stairs.best_tool() == Some(ToolKind::Axe));
        assert_eq!(crate::world::forms::wood_id(0, 5).light_opacity(), 0);
        assert_eq!(Block::COBBLESTONE_WALL.light_opacity(), 0);
        assert_eq!(crate::world::forms::wood_id(6, 14).hardness(), 3.0);
        assert_eq!(Block::SMITHING_TABLE.hardness(), 2.5);
        assert_eq!(Block::SMITHING_TABLE.best_tool(), Some(ToolKind::Axe));
        assert_eq!(
            Block::SMITHING_TABLE.info().tex,
            [
                tex::SMITHING_SIDE,
                tex::SMITHING_SIDE,
                tex::SMITHING_TOP,
                tex::SMITHING_BOTTOM,
                tex::SMITHING_FRONT,
                tex::SMITHING_FRONT,
            ]
        );
        assert!(Block::creative_palette().any(|b| b == Block::SMITHING_TABLE));
    }

    #[test]
    fn fire_states_and_materials_follow_minecraft_rules() {
        for age in 0..=15 {
            let fire = Block::fire(age);
            assert_eq!(fire.fire_age(), Some(age));
            assert_eq!(fire.emission(), 15);
            assert_eq!(fire.light_opacity(), 0);
            assert!(fire.is_replaceable() && !fire.is_solid());
            assert_eq!(fire.drop(), None);
        }
        assert_eq!(Block::from_name("fire"), Some(Block::FIRE));
        assert_eq!(Block::fire(255), Block::fire(15));
        assert_eq!(Block::LOG.fire_odds(), (5, 5));
        assert_eq!(Block::WOOL.fire_odds(), (30, 60));
        assert_eq!(Block::TNT.fire_odds(), (15, 100));
        for b in [
            Block::PLANKS,
            Block::SPRUCE_PLANKS,
            Block::slab_of(Block::PLANKS).unwrap(),
            Block::stairs_of(Block::PLANKS).unwrap().with_facing(Facing::West),
            Block::OAK_FENCE,
            Block::gate(Facing::North, true),
        ] {
            assert_eq!(b.fire_odds(), (5, 20), "{}", b.name());
        }
        for b in [Block::OAK_DOOR, Block::LADDER, Block::CHEST, Block::CRAFTING_TABLE, Block::BED_FOOT] {
            assert_eq!(b.fire_odds(), (0, 0), "{} isn't consumed by fire", b.name());
            // `Blocks.LADDER` has no `ignitedByLava` (R4, the 26.3 jar).
            assert_eq!(b.ignited_by_lava(), b != Block::LADDER, "{}", b.name());
        }
        assert!(!Block::STONE.ignited_by_lava());
        assert_eq!(Block::NETHERRACK.fire_odds(), (0, 0));
    }
    #[test]
    fn cross_blocks_are_targetable_but_not_solid() {
        for b in [Block::TALL_GRASS, Block::DANDELION, Block::POPPY, Block::DEAD_BUSH, Block::TORCH] {
            assert_eq!(b.kind(), RenderKind::Cross, "{}", b.name());
            assert!(!b.is_solid() && !b.is_opaque() && b.is_targetable());
            assert_eq!(b.light_opacity(), 0);
            assert_eq!(b.hardness(), 0.0);
            assert!(Block::creative_palette().any(|p| p == b));
        }
        assert!(!Block::WATER.is_targetable() && !Block::AIR.is_targetable());
        assert_eq!(Block::TORCH.emission(), 14);
        assert!(Block::TALL_GRASS.is_replaceable() && !Block::POPPY.is_replaceable());
    }

    #[test]
    fn plants_need_soil_and_torches_a_full_block() {
        assert!(Block::POPPY.can_stay_on(Block::GRASS));
        assert!(!Block::POPPY.can_stay_on(Block::SAND));
        assert!(Block::DEAD_BUSH.can_stay_on(Block::SAND));
        assert!(Block::TORCH.can_stay_on(Block::COBBLESTONE));
        // `canSupportCenter`: glass's full collision shape holds a torch.
        assert!(Block::TORCH.can_stay_on(Block::GLASS) && !Block::TORCH.can_stay_on(Block::AIR));
        assert!(Block::STONE.can_stay_on(Block::AIR));
    }

    #[test]
    fn oriented_blocks_turn_and_keep_their_rules() {
        for base in [Block::FURNACE, Block::LIT_FURNACE, Block::CHEST] {
            for f in Facing::ALL {
                let b = base.with_facing(f);
                assert_eq!(b.oriented(), Some((base, f)));
                assert_eq!(b.base(), base);
                assert_eq!(b.name(), base.name());
                assert_eq!(b.info().tex[f.face()], base.info().tex[Facing::South.face()], "front on the {f:?} face");
                assert_eq!(
                    (b.hardness(), b.best_tool(), b.emission()),
                    (base.hardness(), base.best_tool(), base.emission())
                );
                assert_eq!(b.with_facing(Facing::South), base);
            }
        }
        assert_eq!(Block::LIT_FURNACE.with_facing(Facing::East).drop(), Some(Block::FURNACE.into()));
        assert_eq!(Block::STONE.with_facing(Facing::East), Block::STONE);
        assert_eq!(Block::from_name("chest"), Some(Block::CHEST));
        // Placed by someone looking east, the front faces west, back at them.
        assert_eq!(Facing::toward(glam::Vec3::new(0.9, -0.3, 0.2)), Facing::West);
        assert_eq!(Facing::toward(glam::Vec3::new(0.1, 0.0, -1.0)), Facing::South);
    }

    #[test]
    fn crops_and_saplings_need_the_right_soil() {
        for stage in 0..8 {
            let wheat = Block::wheat(stage);
            assert_eq!(wheat.crop_stage(), Some(stage));
            assert_eq!(wheat.kind(), RenderKind::Cross);
            assert!(wheat.can_stay_on(Block::WET_FARMLAND) && !wheat.can_stay_on(Block::DIRT));
        }
        assert_eq!(Block::wheat(3).drop(), Some(Item::WHEAT_SEEDS));
        assert_eq!(Block::wheat(7).drop(), Some(Item::WHEAT));
        assert_eq!(Block::crop(Crop::Carrot, 2).drop(), Some(Item::CARROT));
        assert_eq!(Block::crop(Crop::Potato, 7).drop(), Some(Item::POTATO));
        assert_eq!(Block::cake(0).cake_bites(), Some(0));
        assert_eq!(Block::cake(6).hardness(), 0.5);
        assert!(Block::cake(0).can_stay_on(Block::STONE));
        assert_eq!(Block::FARMLAND.drop(), Some(Block::DIRT.into()));
        assert!(Block::OAK_SAPLING.can_stay_on(Block::GRASS) && !Block::OAK_SAPLING.can_stay_on(Block::SAND));
        assert_eq!(Block::from_name("wheat crops"), Some(Block::wheat(0)));
    }

    #[test]
    fn woods_and_biome_blocks() {
        for wood in Wood::ALL {
            for b in [wood.log(), wood.leaves(), wood.planks(), wood.sapling()] {
                assert_eq!(b.wood(), Some(wood), "{}", b.name());
                assert!(Block::creative_palette().any(|p| p == b), "{}", b.name());
            }
            assert!(wood.log().is_log() && wood.leaves().is_leaves() && wood.planks().is_planks());
            assert!(wood.sapling().is_sapling() && wood.sapling().can_stay_on(Block::GRASS));
            assert_eq!(wood.log().best_tool(), Some(ToolKind::Axe));
            assert_eq!(wood.leaves().drop(), None);
        }
        assert_eq!(Block::from_name("oak log"), Some(Block::LOG));
        assert!(Block::RED_SAND.has_gravity());
        assert!(Block::DEAD_BUSH.can_stay_on(Block::terracotta(3)));
        for c in 0..7 {
            assert_eq!(Block::terracotta(c).terracotta_colour(), Some(c));
            assert_eq!(Block::terracotta(c).harvest_level(), Some(0));
        }
        assert_eq!(Block::CLAY.drop(), Some(Item::CLAY_BALL));
        // Ice: see-through and blended like water, but solid and minable.
        assert!(Block::ICE.is_solid() && !Block::ICE.is_opaque() && Block::ICE.is_targetable());
        assert_eq!(Block::ICE.kind(), RenderKind::Translucent);
        assert_eq!(Block::ICE.drop(), None);
        assert!(Block::SUGAR_CANE.can_stay_on(Block::SAND) && Block::SUGAR_CANE.can_stay_on(Block::SUGAR_CANE));
        assert!(!Block::SUGAR_CANE.can_stay_on(Block::STONE));
    }

    #[test]
    fn foliage_layers_round_trip() {
        // R7c: the dappled forest's group, in its own layers.
        for group in (0..tex::FOLIAGE_GROUPS).chain([tex::DAPPLED]) {
            for layer in tex::FOLIAGE {
                let t = tex::tinted(layer, group);
                assert!((t as u32) < tex::COUNT);
                if group == 0 {
                    assert_eq!(t, layer);
                } else {
                    assert_eq!(tex::untinted(t), Some((layer, group)));
                }
            }
        }
        // Only grass and oak leaves change colour.
        assert_eq!(tex::tinted(tex::STONE, 3), tex::STONE);
        assert_eq!(tex::tinted(tex::SPRUCE_LEAVES, 4), tex::SPRUCE_LEAVES);
        assert_eq!(tex::untinted(tex::END_STONE), None);
    }

    #[test]
    fn slabs_are_half_blocks_that_mine_like_their_base() {
        for (i, &base) in Block::SLAB_BASES.iter().enumerate() {
            let slab = Block::slab_of(base).unwrap();
            assert_eq!(slab, slab_id(i));
            assert_eq!(slab.slab_base(), Some(base));
            assert_eq!(slab.height(), 0.5);
            assert!(slab.is_solid() && !slab.is_opaque() && slab.is_targetable());
            assert!(slab.light_opacity() == 0 && slab.uses_shape_for_light_occlusion());
            // Java's `registerSlab(id, base, 2.0F[, 6.0F])` forms are
            // harder than their base; the others copy it.
            let harder = matches!(base, Block::SANDSTONE | Block::STONE | Block::STONE_BRICKS);
            let hardness = if harder { 2.0 } else { base.hardness() };
            assert_eq!(
                (slab.hardness(), slab.best_tool(), slab.harvest_level()),
                (hardness, base.best_tool(), base.harvest_level())
            );
            assert_eq!(slab.drop(), Some(slab.into()), "{}", slab.name());
            assert_eq!(slab.info().tex, base.info().tex);
            assert!(Block::creative_palette().any(|p| p == slab));
        }
        assert_eq!(Block::slab_of(Block::DIRT), None);
        assert_eq!(Block::from_name("oak_slab"), Some(Block::slab_of(Block::PLANKS).unwrap()));
    }

    #[test]
    fn fluids_have_sources_levels_and_drops() {
        for fluid in [Fluid::Water, Fluid::Lava] {
            assert_eq!(fluid.source().fluid(), Some(fluid));
            assert_eq!(fluid.falling().fluid_level(), Some(0));
            for l in 1..=Fluid::MAX_LEVEL {
                let b = fluid.flowing(l);
                assert_eq!((b.fluid(), b.fluid_level()), (Some(fluid), Some(l)));
                assert!(b.fluid_drop() > fluid.source().fluid_drop());
                assert!(!b.is_targetable() && b.is_replaceable() && !b.is_solid());
            }
        }
        assert!(Block::LAVA.is_lava() && !Block::LAVA.is_water());
        assert_eq!(Block::flowing_lava(2).emission(), 15);
        assert!(Block::OBSIDIAN.is_opaque() && Block::OBSIDIAN.hardness() > Block::STONE.hardness());
        assert_eq!(Block::LAVA.drop(), None);
    }

    #[test]
    fn shaped_blocks_turn_drop_and_mine_like_their_material() {
        for (i, &base) in Block::SLAB_BASES.iter().enumerate() {
            let stairs = Block::stairs_of(base).unwrap();
            assert_eq!(stairs, stairs_id(i));
            for f in Facing::ALL {
                let turned = stairs.with_facing(f);
                assert_eq!(turned.shaped(), Some(Shaped::Stairs(f)));
                assert_eq!((turned.base(), turned.stairs_base()), (stairs, Some(base)));
                assert_eq!(turned.drop(), Some(stairs.into()));
                assert_eq!((turned.hardness(), turned.harvest_level()), (base.hardness(), base.harvest_level()));
                assert!(turned.uses_shape_for_light_occlusion() && turned.is_solid() && !turned.is_opaque());
            }
            assert!(Block::creative_palette().any(|p| p == stairs));
        }
        for f in Facing::ALL {
            assert_eq!(Block::LADDER.with_facing(f).shaped(), Some(Shaped::Ladder(f)));
            assert_eq!(Block::FENCE_GATE.with_facing(f), Block::gate(f, false));
            for open in [false, true] {
                let gate = Block::gate(f, open);
                assert_eq!(gate.shaped(), Some(Shaped::Gate { facing: f, open }));
                assert_eq!(gate.drop(), Some(Block::FENCE_GATE.into()));
                assert_eq!(gate.toggled(f), Block::gate(f, !open));
                for upper in [false, true] {
                    let door = Block::door(f, open, upper);
                    assert_eq!(door.shaped(), Some(Shaped::Door { facing: f, open, upper }));
                    assert_eq!(door.name(), "oak door");
                    assert_eq!(door.drop(), (!upper).then_some(Item::OAK_DOOR));
                    assert_eq!(door.toggled(f), Block::door(f, !open, upper));
                    assert_eq!(door.light_opacity(), 0);
                }
            }
        }
        // The upper half stands on the lower; the lower on a full block.
        assert!(Block::door(Facing::East, false, true).can_stay_on(Block::door(Facing::East, false, false)));
        assert!(!Block::door(Facing::East, false, true).can_stay_on(Block::AIR));
        // `DoorBlock.canSurvive`: a sturdy top face, which glass has.
        assert!(Block::OAK_DOOR.can_stay_on(Block::STONE) && Block::OAK_DOOR.can_stay_on(Block::GLASS));
        assert!(
            !Block::OAK_DOOR.can_stay_on(Block::AIR)
                && !Block::OAK_DOOR.can_stay_on(Block::slab_of(Block::STONE).unwrap())
        );
        assert_eq!(Block::OAK_FENCE.hardness(), Block::PLANKS.hardness());
        assert_eq!(Block::LADDER.best_tool(), Some(ToolKind::Axe));
        assert!(Block::LADDER.flat_icon() && !Block::OAK_FENCE.flat_icon());
        assert_eq!(Item::from_name("oak_door"), Some(Item::OAK_DOOR));
        assert_eq!(Block::from_name("oak fence"), Some(Block::OAK_FENCE));
    }

    #[test]
    fn anvils_turn_broadside_fall_and_wear_down() {
        use crate::world::block::Facing;
        // Placed facing south or north (the placer looks along z), the top runs along x.
        let placed = Block::ANVIL.with_facing(Facing::South);
        assert_eq!(placed.shaped(), Some(Shaped::Anvil { along_x: true }));
        assert_eq!(Block::ANVIL.with_facing(Facing::East).shaped(), Some(Shaped::Anvil { along_x: false }));
        assert_eq!(placed.base(), Block::ANVIL);
        assert_eq!(placed.drop(), Some(Block::ANVIL.into()));
        assert!(placed.has_gravity() && placed.is_anvil() && !Block::IRON_BLOCK.is_anvil());
        let chipped = placed.anvil_damaged().unwrap();
        assert_eq!((chipped.base(), chipped.shaped()), (Block::CHIPPED_ANVIL, placed.shaped()));
        let damaged = chipped.anvil_damaged().unwrap();
        assert_eq!(damaged.base(), Block::DAMAGED_ANVIL);
        assert_eq!(damaged.anvil_damaged(), None, "a damaged anvil breaks next");
        assert_eq!(Item::from_name("chipped anvil"), Some(Item::from(Block::CHIPPED_ANVIL)));
    }

    #[test]
    fn rails_are_thin_pickaxe_blocks_with_java_shapes() {
        assert_eq!(Block::RAIL, Block(500));
        assert_eq!(Block::from_name("rail"), Some(Block::RAIL));
        assert_eq!(Block::RAIL.hardness(), 0.7);
        assert_eq!(Block::RAIL.best_tool(), Some(ToolKind::Pickaxe));
        assert!(Block::RAIL.can_stay_on(Block::STONE) && !Block::RAIL.can_stay_on(Block::AIR));
        assert!(Block::RAIL.flat_icon() && Block::creative_palette().any(|b| b == Block::RAIL));
        for (i, &shape) in RailShape::ALL.iter().enumerate() {
            let b = Block::rail(shape);
            assert_eq!(b, Block(500 + i as u16));
            assert_eq!(b.rail_shape(), Some(shape));
            assert_eq!(b.base(), Block::RAIL);
            assert_eq!(b.shaped(), Some(Shaped::Rail));
            assert_eq!(b.name(), "rail");
            assert_eq!((b.hardness(), b.best_tool()), (0.7, Some(ToolKind::Pickaxe)));
        }
        let boxes = crate::world::shape::item_shape(Block::RAIL);
        assert_eq!(boxes.as_slice(), &[crate::world::shape::Box16 { min: [0, 0, 0], max: [16, 2, 16] }]);
    }
}
