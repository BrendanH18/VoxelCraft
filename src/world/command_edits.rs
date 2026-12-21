//! v1.4 Track 5: the cells `/fill` and `/clone` change
//! (`BlockInput.place` and `ServerLevel.updateNeighboursOnBlockSet`).

use glam::IVec3;

use super::World;
use super::block::Block;
use super::redstone_order::flags;
use super::wood::entities::SignEntity;

/// What a cell keeps besides its block, for `/clone`.
#[derive(Clone, Default)]
pub struct Contents {
    chest: Option<super::chest::Chest>,
    loot: Option<crate::inventory::extra::ContainerLoot>,
    sign: Option<SignEntity>,
    /// v1.5: a command block's command and settings.
    command_block: Option<super::command_block::Entity>,
}

impl Contents {
    pub fn is_empty(&self) -> bool {
        self.chest.is_none() && self.sign.is_none() && self.command_block.is_none()
    }
}

impl World {
    /// Writes one cell exactly as given, without neighbour updates
    /// (`UPDATE_CLIENTS | UPDATE_SKIP_BLOCK_ENTITY_SIDEEFFECTS`): a replaced
    /// container's contents are lost. `strict` also skips shape updates.
    /// Returns whether the cell changed. Light catches up on the next ticks.
    pub fn place_by_command(&mut self, p: IVec3, block: Block, strict: bool) -> bool {
        if !self.contains_y(p.y) || self.get_block(p).is_none_or(|old| old == block) {
            return false;
        }
        let flags = flags::UPDATE_CLIENTS
            | flags::UPDATE_SKIP_BLOCK_ENTITY_SIDEEFFECTS
            | if strict {
                flags::UPDATE_KNOWN_SHAPE | flags::UPDATE_SUPPRESS_DROPS | flags::UPDATE_SKIP_ON_PLACE
            } else {
                0
            };
        self.edit_exact_flags(p, block, flags)
    }

    /// StructureTemplate clears a block entity before installing the
    /// template's data. With no data, ordinary placement uses just
    /// UPDATE_CLIENTS and lets the old inventory spill. Strict placement
    /// suppresses side effects in both cases.
    pub(crate) fn place_template_block(&mut self, p: IVec3, block: Block, strict: bool, has_data: bool) -> bool {
        if strict || has_data {
            self.place_by_command(p, block, strict)
        } else {
            self.contains_y(p.y)
                && self.get_block(p).is_some_and(|old| old != block)
                && self.edit_exact_flags(p, block, flags::UPDATE_CLIENTS)
        }
    }

    /// `updateNeighboursOnBlockSet` for a cell that held `old`, once every
    /// cell of the command is in place.
    pub fn updated_by_command(&mut self, p: IVec3, old: Block) {
        let Some(now) = self.get_block(p) else { return };
        if super::redstone::family(old) != super::redstone::family(now) {
            self.affect_neighbors_after_removal(p, old, false);
        }
        self.update_neighbors_at(p);
        if super::redstone::has_analog_output(now) {
            self.update_neighbour_for_output_signal(p);
        }
        self.settle(p);
        self.break_unsupported_portals(p);
    }

    /// The contents `/clone` copies: a container's items or waiting table, a
    /// sign's text and a command block's command and settings.
    pub fn contents(&self, p: IVec3) -> Contents {
        Contents {
            chest: self.chest(p).copied(),
            loot: self.container_loot(p),
            sign: self.wood.sign(p).cloned(),
            command_block: self.command_block(p).cloned(),
        }
    }

    pub fn set_contents(&mut self, p: IVec3, contents: &Contents) {
        if let Some(chest) = contents.chest
            && let Some(there) = self.chest_slots_mut_raw(p)
        {
            *there = chest;
            self.set_container_loot(p, contents.loot.clone());
        }
        if let Some(sign) = &contents.sign {
            self.put_sign(p, sign.clone());
        }
        // v1.6 Track 5: a new block entity loaded with the data
        // (`CloneCommands` sets a barrier first), which starts an Always
        // Active block and tells comparators.
        if let Some(entity) = &contents.command_block {
            self.load_command_block(p, entity, true);
        }
    }

    /// Whether two cells hold the same contents (`execute if blocks`).
    pub fn same_contents(&self, a: IVec3, b: IVec3) -> bool {
        self.chest(a) == self.chest(b)
            && self.container_loot_ref(a) == self.container_loot_ref(b)
            && self.wood.sign(a) == self.wood.sign(b)
            && self.command_block(a) == self.command_block(b)
    }
}
