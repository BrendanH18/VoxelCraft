//! v1.0 second gap round R5: what a decorated pot is made of
//! (`DecoratedPotBlockEntity.decorations`, saved as `sherds`): the pot
//! takes its item's `pot_decorations` when placed
//! (`applyImplicitComponents`), drops itself with them
//! (`blocks/decorated_pot`'s `copy_components`), breaks into its sides once
//! cracked (the `sherds` dynamic drop) and picks as itself with them
//! (`getCloneItemStack`).

use glam::IVec3;

use super::decorated_pot_of;
use crate::inventory::Stack;
use crate::inventory::components::{Payload, PotDecorations};
use crate::world::{World, block::Block};

/// A decorated pot item carrying `d` (`createDecoratedPotInstance`).
pub fn pot_item(d: PotDecorations) -> Stack {
    Stack::new(super::DECORATED_POT, 1).with_payload(Payload::Pot(d))
}

/// `PotDecorations.addToTooltip`: a blank line, then each side's name in
/// grey, front, left, right and back; nothing for `EMPTY`.
pub fn tooltip_lines(stack: &Stack) -> Vec<String> {
    let d = PotDecorations::of(stack);
    if d == PotDecorations::EMPTY {
        return Vec::new();
    }
    std::iter::once(String::new()).chain(d.tooltip_order().map(|s| s.display_name().to_string())).collect()
}

impl World {
    /// What the pot at `p` is made of. A pot with no record is one built of
    /// four bricks: every pot of an older save (crafted from bricks, or
    /// generated) and Java's `trial_chambers/decor/undecorated_pot`.
    pub fn pot_decorations(&self, p: IVec3) -> Option<PotDecorations> {
        self.get_block(p).and_then(decorated_pot_of)?;
        Some(self.utilities.sherds.get(&p).copied().unwrap_or_else(PotDecorations::all_brick))
    }

    /// `applyImplicitComponents`: a placed pot takes its item's decorations
    /// (none, `EMPTY`, for a pot item without the component).
    pub fn restore_pot_item(&mut self, p: IVec3, item: &Stack) {
        if self.get_block(p).and_then(decorated_pot_of).is_none()
            || item.item != crate::item::Item::from(super::DECORATED_POT)
        {
            return;
        }
        self.set_pot_decorations(p, PotDecorations::of(item));
    }

    /// Records what the pot at `p` is made of; four bricks need no record.
    pub fn set_pot_decorations(&mut self, p: IVec3, d: PotDecorations) {
        if d == PotDecorations::all_brick() {
            self.utilities.sherds.remove(&p);
        } else {
            self.utilities.sherds.insert(p, d);
        }
    }

    /// The pot's pick-block stack (`getCloneItemStack`).
    pub fn pot_item_at(&self, p: IVec3) -> Option<Stack> {
        self.pot_decorations(p).map(pot_item)
    }

    /// A pot that went from `p` leaves its decorations for the drop that
    /// follows ([`World::pot_drops`]).
    pub(super) fn stash_pot(&mut self, p: IVec3) {
        let d = self.utilities.sherds.remove(&p).unwrap_or_else(PotDecorations::all_brick);
        self.utilities.removed_pots.insert(p, d);
    }

    /// `blocks/decorated_pot`: an unbroken pot drops itself with its
    /// decorations; a cracked one its sides, left, back, front and right
    /// (nothing for a pot with none). Takes a just-removed pot's record,
    /// else the standing pot's. `None` for any other block.
    pub(crate) fn pot_drops(&mut self, p: IVec3, block: Block) -> Option<Vec<Stack>> {
        let (_, cracked, _) = decorated_pot_of(block)?;
        let d = self
            .utilities
            .removed_pots
            .remove(&p)
            .or_else(|| self.utilities.sherds.get(&p).copied())
            .unwrap_or_else(PotDecorations::all_brick);
        Some(if cracked { d.shards().collect() } else { vec![pot_item(d)] })
    }

    /// Forgets removal records nobody claimed (a pot broken with drops off).
    pub fn clear_removed_pots(&mut self) {
        self.utilities.removed_pots.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::Item;
    use crate::world::{chunk::ChunkData, terrain::Generator};
    use std::sync::Arc;

    fn world() -> World {
        let mut w = World::new_headless(Arc::new(Generator::new(5)), Default::default(), 2);
        for y in w.generator.dimension.chunk_rows() {
            w.insert_chunk(IVec3::new(0, y, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        }
        w
    }

    fn sherd(name: &str) -> Stack {
        Stack::new(Item::from_name(&format!("{name} pottery sherd")).unwrap(), 1)
    }

    fn decorated() -> PotDecorations {
        let mut d = PotDecorations::all_brick();
        d.sides[PotDecorations::BACK] = Some(sherd("angler"));
        d.sides[PotDecorations::FRONT] =
            Some(Stack { name: crate::inventory::StackName::new("Mine").unwrap(), ..sherd("snort") });
        d
    }

    const P: IVec3 = IVec3::new(3, 110, 3);

    #[test]
    fn a_placed_pot_keeps_its_sides_through_save_reload_drops_and_pick() {
        let pot = super::super::decorated_pot(crate::world::block::Facing::North, false, false);
        let mut w = world();
        w.set_block(P, pot);
        w.restore_pot_item(P, &pot_item(decorated()));
        assert_eq!(w.pot_decorations(P), Some(decorated()));
        assert_eq!(w.pot_item_at(P), Some(pot_item(decorated())));
        // Saved with the level's utilities, and a reload keeps them.
        let saved = w.utilities_to_string();
        assert!(saved.contains("|s3,110,3=") || saved.starts_with("s3,110,3="), "{saved}");
        let mut v = world();
        v.set_block(P, pot);
        v.load_utilities(&saved);
        assert_eq!(v.pot_decorations(P), Some(decorated()));
        // The item keeps them in an inventory save too.
        let mut inv = crate::inventory::Inventory::default();
        inv.slots[4] = Some(pot_item(decorated()));
        let inv = crate::inventory::Inventory::deserialize(&inv.serialize()).unwrap();
        assert_eq!(inv.slots[4], Some(pot_item(decorated())));
        // Mined whole, it drops itself with its sides.
        v.tile_drops = true;
        v.set_block(P, Block::AIR);
        v.spill_block(P, pot);
        assert_eq!(v.drops.iter().map(|(_, s)| *s).collect::<Vec<_>>(), vec![pot_item(decorated())]);
        assert!(v.utilities.sherds.is_empty() && v.utilities.removed_pots.is_empty());
    }

    #[test]
    fn a_cracked_pot_breaks_into_its_sides_left_back_front_right() {
        let mut w = world();
        w.tile_drops = true;
        let pot = super::super::decorated_pot(crate::world::block::Facing::East, false, true);
        w.set_block(P, pot);
        w.restore_pot_item(P, &pot_item(decorated()));
        let pickaxe = Stack::new(Item::tool(crate::item::ToolKind::Pickaxe, crate::item::Tier::Stone), 1);
        let cracked = super::super::shattered(pot, Some(pickaxe));
        w.set_block(P, Block::WATER);
        w.spill_with_item(P, cracked, Some(pickaxe));
        let brick = Stack::new(Item::BRICK, 1);
        let d = decorated();
        let want = vec![brick, d.sides[PotDecorations::BACK].unwrap(), d.sides[PotDecorations::FRONT].unwrap(), brick];
        assert_eq!(w.drops.iter().map(|(_, s)| *s).collect::<Vec<_>>(), want);
        // A pot with no record is four bricks (crafted or generated before
        // decorations were kept); a creative pot without the component
        // has no sides and breaks into nothing.
        w.drops.clear();
        w.clear_removed_pots();
        w.set_block(P, pot);
        w.set_block(P, Block::AIR);
        w.spill_with_item(P, cracked, Some(pickaxe));
        assert_eq!(w.drops.iter().map(|(_, s)| *s).collect::<Vec<_>>(), vec![brick; 4]);
        w.drops.clear();
        w.set_block(P, pot);
        w.restore_pot_item(P, &Stack::new(super::super::DECORATED_POT, 1));
        assert_eq!(w.pot_decorations(P), Some(PotDecorations::EMPTY));
        assert_eq!(w.pot_item_at(P), Some(Stack::new(super::super::DECORATED_POT, 1)));
        w.set_block(P, Block::AIR);
        w.spill_with_item(P, cracked, Some(pickaxe));
        assert!(w.drops.is_empty());
    }

    #[test]
    fn the_tooltip_lists_front_left_right_and_back() {
        let mut d = decorated();
        d.sides[PotDecorations::LEFT] = Some(sherd("heart"));
        let lines = tooltip_lines(&pot_item(d));
        assert_eq!(lines, ["", "Mine", "heart pottery sherd", "brick", "angler pottery sherd"]);
        assert!(tooltip_lines(&Stack::new(super::super::DECORATED_POT, 1)).is_empty());
        assert_eq!(PotDecorations::from_field(&d.to_field()), Some(d));
        assert_eq!(PotDecorations::from_field(&PotDecorations::EMPTY.to_field()), Some(PotDecorations::EMPTY));
        assert_eq!(PotDecorations::from_field("-/-/-"), None);
    }
}
