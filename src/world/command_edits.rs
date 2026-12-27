//! v1.4 Track 5: the cells `/fill` and `/clone` change
//! (`BlockInput.place` and `ServerLevel.updateNeighboursOnBlockSet`).

use glam::IVec3;

use super::World;
use super::block::Block;
use super::redstone_order::{ShapeUpdate, UPDATE_SHAPE_ORDER, flags};
use super::wood::entities::SignEntity;
use super::workstations::BannerEntity;
use crate::inventory::Stack;

mod inventory;
pub(crate) use inventory::{Inventory, InventoryKind};

/// State needed when the command finally sends its neighbour updates.
/// An observer's pending tick is removed from our queue by the write,
/// before Java asks about it in affectNeighborsAfterRemoval.
#[derive(Clone, Copy)]
pub(crate) struct PreviousBlock {
    pub(crate) block: Block,
    pending: bool,
}

/// What a cell keeps besides its block, for `/clone`.
#[derive(Clone, Default)]
pub struct Contents {
    // A large area includes many empty cells. Keep inventories and books
    // off the per-cell record until there is one to copy.
    chest: Option<Box<super::chest::Chest>>,
    inventory: Option<Box<Inventory>>,
    banner: Option<BannerEntity>,
    hive: Option<Box<super::bees::HiveContents>>,
    lectern: Option<Box<super::workstations::Lectern>>,
    kept: super::kept::Kept,
    sign: Option<SignEntity>,
    jigsaw: Option<Box<super::jigsaw_block::Entity>>,
    /// v1.5: a command block's command and settings.
    command_block: Option<super::command_block::Entity>,
    structure: Option<Box<super::structure_block::Entity>>,
    /// v1.14: the mob a spawner makes.
    spawner: Option<crate::entity::MobKind>,
}

impl Contents {
    pub fn is_empty(&self) -> bool {
        self.chest.is_none()
            && self.inventory.is_none()
            && self.banner.is_none()
            && self.hive.is_none()
            && self.lectern.is_none()
            && self.kept.is_empty()
            && self.sign.is_none()
            && self.jigsaw.is_none()
            && self.command_block.is_none()
            && self.structure.is_none()
            && self.spawner.is_none()
    }

    /// v1.13: about how many bytes they take in the save. A copy takes as
    /// many again, and a stack's own data is in memory only once.
    pub(crate) fn saved_bytes(&self) -> usize {
        let stack = |s: &Stack| crate::inventory::stack_to_string(Some(*s)).len();
        let kept = self.kept.name.as_str().map_or(0, str::len) + self.kept.extra.map_or(0, |e| e.field().len());
        self.chest.iter().flat_map(|c| c.slots.iter().flatten()).map(stack).sum::<usize>()
            + self.inventory.as_deref().map_or(0, Inventory::saved_bytes)
            + self.banner.map_or(0, |b| b.name.to_hex().len() + b.patterns.map_or(0, |p| p.field().len()))
            + self.hive.as_deref().map_or(0, super::bees::HiveContents::saved_bytes)
            + self.lectern.as_ref().map_or(0, |l| stack(&l.book))
            + kept
            + self.sign.as_ref().map_or(0, SignEntity::saved_bytes)
            + self.jigsaw.as_ref().map_or(0, |j| j.saved_bytes())
            + self.command_block.as_ref().map_or(0, |c| {
                c.base.command.len()
                    + c.base.custom_name.as_ref().map_or(0, |name| name.saved_bytes())
                    + c.base.last_output.as_ref().map_or(0, String::len)
            })
            + self.spawner.map_or(0, |k| k.name().len())
            + self.structure.as_deref().map_or(0, |e| e.to_snbt().len())
    }
}

impl World {
    pub(crate) fn before_command(&self, p: IVec3) -> Option<PreviousBlock> {
        let block = self.get_block(p)?;
        let pending = matches!(
            super::redstone_blocks::component(block),
            Some(super::redstone_blocks::Component::Observer { on: true, .. })
        ) && self.redstone_tick_scheduled(p);
        Some(PreviousBlock { block, pending })
    }

    /// `Block.updateFromNeighbourShapes` checks the placed block itself.
    /// A cactus or path that cannot stay breaks on its tick. A supplied
    /// bubble column always gets a check from below, even over a valid base.
    pub(super) fn update_command_shapes(&mut self, p: IVec3) {
        for d in UPDATE_SHAPE_ORDER {
            let Some(b) = self.get_block(p) else { return };
            if super::bubble::is_column(b) {
                return self.column_shape_update(p, IVec3::NEG_Y);
            }
            if !self.growth_shape_update(p, b, ShapeUpdate::direct(d)) {
                return;
            }
        }
    }

    /// Writes one cell exactly as given, without neighbour updates
    /// (`UPDATE_CLIENTS | UPDATE_SKIP_BLOCK_ENTITY_SIDEEFFECTS`): a replaced
    /// container's contents are lost. `strict` also skips shape updates.
    /// Returns whether the cell changed. Light catches up on the next ticks.
    pub fn place_by_command(&mut self, p: IVec3, block: Block, strict: bool) -> bool {
        if !self.contains_y(p.y) || self.get_block(p).is_none_or(|old| old == block) {
            return false;
        }
        let flags =
            if strict { flags::STRICT } else { flags::UPDATE_CLIENTS | flags::UPDATE_SKIP_BLOCK_ENTITY_SIDEEFFECTS };
        let changed = self.edit_exact_flags(p, block, flags);
        if changed && !strict {
            self.update_command_shapes(p);
        }
        changed
    }

    /// CloneCommands writes an already resolved state with flags 2 or
    /// 818. Running BlockInput's survival checks here would let temporary
    /// barriers above paths and beside cactus schedule their destruction.
    pub(crate) fn place_cloned_state(&mut self, p: IVec3, block: Block, strict: bool) -> bool {
        self.place_template_block(p, block, strict, false)
    }

    /// StructureTemplate clears a block entity before installing its new
    /// data. With no data ordinary updates let the old inventory spill.
    pub(crate) fn place_template_block(&mut self, p: IVec3, block: Block, strict: bool, has_data: bool) -> bool {
        let flags = if strict { flags::STRICT } else { flags::UPDATE_CLIENTS };
        self.place_template_block_with_flags(p, block, has_data, flags)
    }

    /// SinglePoolElement knows the shape but still runs onPlace.
    pub(crate) fn place_template_block_with_flags(
        &mut self,
        p: IVec3,
        block: Block,
        has_data: bool,
        flags: u16,
    ) -> bool {
        if has_data {
            self.place_copy_barrier(p, block, flags & flags::UPDATE_KNOWN_SHAPE != 0);
        }
        self.contains_y(p.y)
            && self.get_block(p).is_some_and(|old| old != block)
            && self.edit_exact_flags(p, block, flags)
    }

    /// StructureTemplate.updateNeighborsAt uses the new state only.
    /// Unlike commands, it does not run the old block's removal callback
    /// after the whole structure is in place.
    pub(crate) fn updated_by_template(&mut self, p: IVec3) {
        self.update_command_shapes(p);
        let Some(now) = self.get_block(p) else { return };
        self.update_neighbors_from(p, now);
        self.settle(p);
        self.break_unsupported_portals(p);
    }

    /// CloneCommands removes the source barriers with UPDATE_ALL unless
    /// the move was strict. The old blocks no longer receive callbacks.
    pub(crate) fn remove_move_barrier(&mut self, p: IVec3, strict: bool) {
        if strict {
            self.place_by_command(p, Block::AIR, true);
        } else if self.edit_exact_flags(p, Block::AIR, flags::UPDATE_ALL) {
            self.settle(p);
            self.break_unsupported_portals(p);
        }
    }

    /// `updateNeighboursOnBlockSet` once every cell of the command and
    /// its block entity data are in place.
    pub(crate) fn updated_by_command(&mut self, p: IVec3, old: PreviousBlock) {
        let Some(now) = self.get_block(p) else { return };
        if super::redstone::family(old.block) != super::redstone::family(now) {
            self.redstone.order.removed_tick = old.pending.then_some(p);
            self.affect_neighbors_after_removal(p, old.block, false);
        }
        self.update_neighbors_from(p, now);
        if super::redstone::has_analog_output(now) {
            self.update_neighbour_for_output_signal(p);
        }
        self.settle(p);
        self.break_unsupported_portals(p);
    }

    /// Take a snapshot before a move clears any source cells. A pending
    /// table stays pending and a lectern keeps its book and open page.
    pub fn contents(&self, p: IVec3) -> Contents {
        Contents {
            chest: self.block_chest(p).copied().map(Box::new),
            inventory: Inventory::capture(self, p).map(Box::new),
            banner: self
                .get_block(p)
                .and_then(|b| super::colour_blocks::banner::decode(b.0))
                .map(|_| self.banner_entity(p).copied().unwrap_or_default()),
            hive: self.hive_contents(p).map(Box::new),
            lectern: self.lectern_at(p).copied().map(Box::new),
            kept: self.kept(p),
            sign: self.wood.sign(p).cloned(),
            jigsaw: self.jigsaw_block(p).cloned().map(Box::new),
            command_block: self.command_block(p).cloned(),
            structure: self.structure_block(p).cloned().map(Box::new),
            spawner: self.spawner(p),
        }
    }

    pub fn set_contents(&mut self, p: IVec3, contents: &Contents) {
        if let Some(chest) = contents.chest.as_deref() {
            self.load_block_chest(p, chest.slots);
        }
        if let Some(inventory) = contents.inventory.as_deref() {
            inventory.restore(self, p);
        }
        if let Some(banner) = contents.banner {
            self.load_banner(p, banner);
        }
        if let Some(hive) = contents.hive.as_deref() {
            self.load_hive(p, hive.clone());
        }
        // The lock, custom name and pending loot table share one record.
        // Cloning a plain chest over a named one must clear it, too.
        if self.kept(p) != contents.kept && self.get_block(p).and_then(super::kept::holder).is_some() {
            self.store_kept(p, contents.kept);
        }
        // An empty source must also clear the destination when both
        // lecterns have the same block state.
        let source = contents.lectern.as_deref();
        if self.lectern_at(p) != source && self.get_block(p).is_some_and(super::workstations::is_lectern) {
            self.load_lectern(p, source.map(|l| l.book), source.map_or(0, |l| l.page as i64));
            self.container_changed(p);
        }
        if let Some(sign) = &contents.sign {
            self.put_sign(p, sign.clone());
        }
        if let Some(jigsaw) = contents.jigsaw.as_deref() {
            self.clone_jigsaw(p, jigsaw.clone());
        }
        // v1.6 Track 5: a new block entity loaded with the data
        // (`CloneCommands` sets a barrier first), which starts an Always
        // Active block and tells comparators.
        if let Some(entity) = &contents.command_block {
            self.load_command_block(p, entity, true);
        }
        if let Some(entity) = contents.structure.as_deref() {
            self.clone_structure_block(p, entity.clone());
        }
        self.renew_spawner(p, contents.spawner);
    }

    /// Whether two cells hold the same contents (`execute if blocks`).
    pub fn same_contents(&self, a: IVec3, b: IVec3) -> bool {
        self.block_chest(a) == self.block_chest(b)
            && Inventory::capture(self, a) == Inventory::capture(self, b)
            && self.banner_entity(a) == self.banner_entity(b)
            && self.same_hive_contents(a, b)
            && self.kept(a) == self.kept(b)
            && self.lectern_at(a) == self.lectern_at(b)
            && self.wood.sign(a) == self.wood.sign(b)
            && self.jigsaw_block(a) == self.jigsaw_block(b)
            && self.command_block(a) == self.command_block(b)
            && self.structure_block(a) == self.structure_block(b)
            && self.spawner(a) == self.spawner(b)
    }
}
