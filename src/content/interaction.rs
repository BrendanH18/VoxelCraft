//! Shared input priority metadata, migrated from the existing client policy.
use glam::IVec3;

use crate::{
    item::Item,
    world::{BlockHit, World, block::Block, chest, composter, furnace},
};
pub fn blocks_item_use(b: Block) -> bool {
    b == Block::CRAFTING_TABLE
        || b.is_bed()
        || (b.is_door() && b.base() != crate::world::redstone_blocks::IRON_DOOR)
        || b.is_gate()
        || furnace::is_furnace(b)
        || chest::is_chest(b)
        || b.is_brewing_stand()
        || b == Block::ENCHANTING_TABLE
        || b.is_anvil()
        || b == Block::SMITHING_TABLE
        || b.base() == Block::GRINDSTONE
        || workstation_screen(b)
        || crate::world::workstations::is_lectern(b)
}

/// v0.15 Track B: the workstations whose use opens a screen (stonecutter,
/// loom, cartography table), in any of their states.
pub fn workstation_screen(b: Block) -> bool {
    matches!(b.base(), Block::STONECUTTER | Block::LOOM | Block::CARTOGRAPHY_TABLE)
        // v0.16 Track C: `BeaconBlock.useWithoutItem` opens its menu.
        || b == crate::world::beacon::BEACON
}

/// `BlockStateBase.getMenuProvider` for the block `b` at `p`: whether it has
/// a screen a spectator can look into. An ender chest, an empty lectern and
/// a chest with something on its lid have none.
pub fn has_menu(world: &World, p: IVec3, b: Block) -> bool {
    if let Some((_, has_book, _)) = crate::world::workstations::lectern(b.0) {
        return has_book;
    }
    if chest::is_chest(b) {
        return crate::world::double_chest::state(b).is_none() || world.chest_opens(p);
    }
    b == Block::CRAFTING_TABLE
        || furnace::is_furnace(b)
        || b.is_brewing_stand()
        || b == Block::ENCHANTING_TABLE
        || b.is_anvil()
        || b == Block::SMITHING_TABLE
        || b.base() == Block::GRINDSTONE
        || workstation_screen(b)
}

/// Shelves and chiseled bookshelves act only for a click on their front
/// (`getHitSlot`); any other face returns `PASS` and the held item is used.
fn front_face_use(b: Block, normal: IVec3) -> bool {
    use crate::world::wood::{bookshelf, shelves};
    let Some(facing) = shelves::shelf(b).map(|s| s.facing).or_else(|| bookshelf::shelf(b).map(|(f, _)| f)) else {
        return false;
    };
    normal == facing.offset()
}

/// `ServerPlayerGameMode.useItemOn`'s `suppressUsingBlock` (Java 26.4.1; the
/// client's `MultiPlayerGameMode.performUseItemOn` asks the same): a sneaking
/// player builds against a block rather than use it, but only with something
/// in either hand. With both empty, sneaking opens a chest or a door like
/// anyone. `slot` is the main hand's.
pub fn skips_block_use(inventory: &crate::inventory::Inventory, slot: usize, sneaking: bool) -> bool {
    sneaking && (inventory.get(slot).is_some() || inventory.offhand.is_some())
}

/// Java 26.3 `ServerPlayerGameMode.useItemOn` runs the targeted block's
/// `useItemOn`/`useWithoutItem` before `Item.use`, unless it is `skipped`
/// ([`skips_block_use`]). True when VoxelCraft's block use at `pos` acts for
/// `held`, so every input path leaves the held item unused.
pub fn block_use_precedes_item(
    world: &World,
    pos: IVec3,
    held: Option<Item>,
    skipped: bool,
    aim: (glam::DVec3, glam::DVec3),
) -> bool {
    let (t, normal) = crate::physics::ray_shape(world, pos, aim.0, aim.1).unwrap_or((0., IVec3::ZERO));
    let hit = BlockHit { cell: pos, point: aim.0 + aim.1 * t, normal };
    block_use_at(world, hit, held, skipped)
}

fn block_use_at(world: &World, hit: BlockHit, held: Option<Item>, skipped: bool) -> bool {
    if skipped {
        return false;
    }
    let pos = hit.cell;
    let Some(b) = world.get_block(pos) else { return false };
    // `NoteBlock.useItemOn` passes items tagged as top instruments to
    // their own use, only on the upper face.
    if crate::world::gadgets::is_note(b)
        && held.is_some_and(|i| {
            use crate::datapack::game_tags::{ItemTag, item_or};
            item_or(ItemTag::NoteBlockTopInstruments, i, || crate::world::skulls::kind_of_item(i).is_some())
        })
        && hit.normal == IVec3::Y
    {
        return false;
    }
    blocks_item_use(b)
        || crate::world::bees::hive(b)
            .is_some_and(|(_, _, h)| h == 5 && matches!(held, Some(Item::SHEARS | Item::GLASS_BOTTLE)))
        || crate::world::utilities::interact::takes_use(world, pos, held)
        || b == Block::DRAGON_EGG
        || crate::world::jukebox::has_record(b)
        || (crate::world::jukebox::is_jukebox(b) && held.is_some_and(|i| crate::world::jukebox::song_of(i).is_some()))
        || crate::world::wood::signs::sign(b).is_some()
        || front_face_use(b, hit.normal)
        || (world.redstone_usable(pos)
            && (b.base() != Block::BELL
                || crate::world::bell_states::proper_hit(b, hit.normal, hit.point.y - f64::from(pos.y))))
        || composter::level(b).is_some_and(|level| level == 8 || held.is_some_and(|item| composter::chance(item) > 0.0))
}

/// The use decision and the action must agree on the face and point,
/// including a player pick that starts inside the outline.
pub(crate) fn block_use_precedes_hit(
    world: &World,
    hit: BlockHit,
    held: Option<crate::inventory::Stack>,
    skipped: bool,
) -> bool {
    block_use_at(world, hit, held.map(|s| s.item), skipped)
        || (!skipped && world.get_block(hit.cell).is_some_and(|b| crate::world::utilities::cauldron::washes(b, held)))
}

/// [`block_use_precedes_item`] for the whole held stack, adding the uses
/// that depend on its components: a water cauldron washing a dyed item
/// (`CauldronInteractions.dyedItemIteration`), so a dyed leather piece is
/// washed rather than put on.
pub fn block_use_precedes_stack(
    world: &World,
    pos: IVec3,
    held: Option<crate::inventory::Stack>,
    skipped: bool,
    aim: (glam::DVec3, glam::DVec3),
) -> bool {
    block_use_precedes_item(world, pos, held.map(|s| s.item), skipped, aim)
        || (!skipped && world.get_block(pos).is_some_and(|b| crate::world::utilities::cauldron::washes(b, held)))
}
