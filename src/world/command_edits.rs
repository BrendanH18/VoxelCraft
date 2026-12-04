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
    sign: Option<SignEntity>,
}

impl Contents {
    pub fn is_empty(&self) -> bool {
        self.chest.is_none() && self.sign.is_none()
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
            | if strict {
                flags::UPDATE_KNOWN_SHAPE | flags::UPDATE_SUPPRESS_DROPS | flags::UPDATE_SKIP_ON_PLACE
            } else {
                0
            };
        let spilled = self.drops.len();
        let changed = self.edit_exact_flags(p, block, flags);
        let mut at = 0;
        self.drops.retain(|(q, _)| {
            at += 1;
            at <= spilled || *q != p
        });
        changed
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

    /// The contents `/clone` copies: a chest's or barrel's items and a
    /// sign's text.
    pub fn contents(&self, p: IVec3) -> Contents {
        Contents { chest: self.chest(p).copied(), sign: self.wood.sign(p).cloned() }
    }

    pub fn set_contents(&mut self, p: IVec3, contents: &Contents) {
        if let Some(chest) = contents.chest
            && let Some(there) = self.chest_mut(p)
        {
            *there = chest;
        }
        if let Some(sign) = &contents.sign {
            self.put_sign(p, sign.clone());
        }
    }

    /// Whether two cells hold the same contents (`execute if blocks`).
    pub fn same_contents(&self, a: IVec3, b: IVec3) -> bool {
        self.chest(a) == self.chest(b) && self.wood.sign(a) == self.wood.sign(b)
    }
}
