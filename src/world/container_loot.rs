//! v1.10 Track 7: `RandomizableContainer` loot tables (BLD-05a, DEF-05).
//!
//! A chest, trapped or copper chest, barrel, shulker box, dispenser,
//! dropper, hopper or crafter can hold a loot table instead of items: set
//! by `/data` (`LootTable` and `LootTableSeed`), a structure, or the
//! `container_loot` component of the item that placed it. The table waits,
//! saved with the block entity's other components in the level's `kept`
//! entry, until something first reaches the contents
//! (`unpackLootTable`):
//!
//! - a player opening the screen (`createMenu`), with the player as
//!   `THIS_ENTITY` and their luck; for a double chest, both halves;
//! - a comparator, command, playlist or automation reading inventory
//!   ([`World::read_chest`]), or a change through [`World::chest_mut`];
//! - breaking the block, which spills what it rolled
//!   (`Containers.dropContents`). A player mining a shulker box rolls it
//!   before the drop. Other shulker box drops keep the waiting table.
//!
//! The roll is Java's `LootTable.fill` with the `chest` context
//! (`ORIGIN` at the block's centre, optional `THIS_ENTITY`): a seed of 0
//! takes the table's random sequence, any other seed a `LegacyRandom` of
//! it. A data pack's table comes first, then the game's own chest tables,
//! then its block and entity tables; an unknown id rolls nothing.

use glam::{DVec3, IVec3};

use super::World;
use super::chest::{Chest, SLOTS};
use super::loot::{LootRandom, Random};
use crate::inventory::Stack;
use crate::inventory::extra::ContainerLoot;

/// The player who opens a container, for its table's context.
pub struct Opener<'a> {
    /// `THIS_ENTITY`.
    pub this: &'a crate::loot_data::EntityView,
    /// `Player.getLuck`.
    pub luck: f32,
}

impl World {
    /// `getItem` / `isEmpty` on one block entity, without a player. Java's
    /// crafter overrides both to read its backing list directly. Its menu
    /// and `setItem` still unpack the table. For a compound container, read
    /// only the half whose slots the caller actually reached.
    pub fn read_chest(&mut self, p: IVec3) -> Option<&Chest> {
        if self.has_container_loot(p) && !self.get_block(p).is_some_and(|b| super::crafter::owns(b.0)) {
            self.unpack_container_loot(p, None);
        }
        self.chests.get(&p)
    }

    /// `unpackLootTable`: rolls the loot table the container at `p` still
    /// has into its empty slots, once. Returns the table's id, for the
    /// `player_generates_container_loot` trigger.
    pub fn unpack_container_loot(&mut self, p: IVec3, opener: Option<&Opener>) -> Option<String> {
        if self.remote || !self.has_container_loot(p) {
            return None;
        }
        let block = self.get_block(p)?;
        if !super::chest::is_chest(block) {
            return None;
        }
        let mut chest = *self.chests.get(&p)?;
        let loot = self.take_container_loot(p)?;
        // At a generated bastion site the explicit table supersedes the
        // old first-open marker, even when automation got here first.
        if self.generator.shape == super::terrain::Dimension::Nether {
            self.unpack_loot(p);
        }
        let size = super::chest::block_slots(block);
        self.fill_container_loot(&loot, p, opener, size, &mut chest);
        if let Some(crafter) = self.crafter(p) {
            // LootTable.fill writes through CrafterBlockEntity.setItem,
            // which enables filled slots. Keep untouched ones disabled.
            for (i, slot) in chest.slots[..size].iter().enumerate() {
                if slot.is_some() && crafter.disabled(i) {
                    self.set_crafter_slot_enabled(p, i, true);
                }
            }
        }
        self.chests.insert(p, chest);
        self.chest_contents_changed(p);
        Some(loot.loot_table)
    }

    /// A container removed from `p` (not a shulker box): its table rolls
    /// into what spills (`Containers.dropContents` reads every slot).
    pub(super) fn unpack_removed(&mut self, p: IVec3, chest: &mut Chest, size: usize) {
        if !self.remote
            && let Some(loot) = self.take_container_loot(p)
        {
            self.fill_container_loot(&loot, p, None, size.min(SLOTS), chest);
        }
    }

    /// `LootTable.fill(container, params, seed)` into `chest`'s first
    /// `size` slots.
    fn fill_container_loot(
        &mut self,
        loot: &ContainerLoot,
        p: IVec3,
        opener: Option<&Opener>,
        size: usize,
        chest: &mut Chest,
    ) {
        use crate::datapack::game_loot;
        enum Source<'a> {
            Data(&'a crate::loot_data::table::Table),
            Structure(String),
        }

        let id = loot.loot_table.as_str();
        let active = crate::datapack::active::active();
        let registries = active.as_ref().map(|a| &*a.game_loot.registries);
        if registries.is_some_and(|r| r.removed_tables.contains(id)) {
            return;
        }
        let source = match registries.and_then(|r| r.loot_tables.get(id)) {
            Some(t) => Source::Data(t),
            None => match super::loot::builtin_table_key(id) {
                Some(name) => Source::Structure(name),
                None => {
                    let Some(t) = crate::loot_data::builtin::table(id) else { return };
                    Source::Data(t)
                }
            },
        };
        // Only a zero seed consults the named sequence or the level's
        // random. A seeded fill must not even create a persistent sequence.
        let key = match &source {
            _ if loot.seed != 0 => None,
            Source::Data(t) => t.random_sequence.clone(),
            Source::Structure(name) => Some(super::loot::sequence_key(name)),
        };
        let seed = self.generator.seed;
        let mut sequence = key.as_deref().map(|k| *self.loot_sequences.get(seed, k));
        let mut seeded;
        let mut fallback;
        let rng: &mut dyn Random = if loot.seed != 0 {
            seeded = LootRandom::new(loot.seed as u64);
            &mut seeded
        } else if let Some(r) = &mut sequence {
            r
        } else {
            fallback = game_loot::SplitMix(self.roll());
            &mut fallback
        };

        // The level supplies the read-only context while the structure
        // resolver can number explorer maps in the level's map storage.
        let mut maps = std::mem::take(&mut self.maps);
        let env = game_loot::WorldEnv(self);
        let mut ctx = crate::loot_data::Ctx::new(&env, rng);
        ctx.registries = registries;
        ctx.origin = Some(p.as_dvec3() + DVec3::splat(0.5));
        if let Some(o) = opener {
            ctx.this = Some(o.this);
            ctx.luck = o.luck;
        }
        let items = match source {
            Source::Data(t) => t.roll(&mut ctx),
            Source::Structure(name) => {
                super::loot::roll_items_in(&name, &mut ctx, active.as_deref(), &mut |s: Stack| {
                    maps.explorer_stack(&self.generator, p, s, 50)
                })
            }
        };
        super::loot::fill_dyn(chest, items, ctx.rng, size);
        self.maps = maps;
        if let (Some(k), Some(s)) = (key, sequence) {
            *self.loot_sequences.get(seed, &k) = s;
        }
    }
}

#[cfg(test)]
#[path = "container_loot/tests.rs"]
mod tests;
