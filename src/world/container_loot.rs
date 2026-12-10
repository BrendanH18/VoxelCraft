//! v1.10 Track 7: `RandomizableContainer` loot tables (BLD-05a, DEF-05).
//!
//! A chest, trapped or copper chest, barrel, shulker box, dispenser,
//! dropper, hopper or crafter can hold a loot table instead of items: set
//! by `/setblock` or `/data` (`LootTable` and `LootTableSeed`), or by the
//! `container_loot` component of the item that placed it. The table waits,
//! saved with the block entity's other components in the level's `kept`
//! entry, until something first reaches the contents
//! (`unpackLootTable`):
//!
//! - a player opening the screen (`createMenu`), with the player as
//!   `THIS_ENTITY` and their luck; for a double chest, both halves;
//! - a hopper, dropper or dispenser moving items, and any other change
//!   through [`World::chest_mut`] (`getItem`, `setItem`, `removeItem`);
//! - breaking the block, which spills what it rolled
//!   (`Containers.dropContents`). A shulker box keeps its table unrolled
//!   on its drop (`copy_components` names `container_loot`).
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
    /// `unpackLootTable`: rolls the loot table the container at `p` still
    /// has into its empty slots, once. Returns the table's id, for the
    /// `player_generates_container_loot` trigger.
    pub fn unpack_container_loot(&mut self, p: IVec3, opener: Option<&Opener>) -> Option<String> {
        if self.remote {
            return None;
        }
        let block = self.get_block(p)?;
        if !super::chest::is_chest(block) {
            return None;
        }
        let loot = self.take_container_loot(p)?;
        // A double chest's halves are containers of 27 each.
        let size = if self.chest_partner(p).is_some() { SLOTS } else { self.container_slots(p).min(SLOTS) };
        let mut chest = self.chests.get(&p).copied().unwrap_or_default();
        self.fill_container_loot(&loot, p, opener, size, &mut chest);
        self.chests.insert(p, chest);
        self.container_changed(p);
        Some(loot.loot_table)
    }

    /// [`World::unpack_container_loot`] with no player, where the game's own
    /// access reaches the contents. Costs a hash lookup otherwise.
    pub(super) fn unpack_untouched(&mut self, p: IVec3) {
        if self.container_loot(p).is_some() {
            self.unpack_container_loot(p, None);
        }
    }

    /// A container removed from `p` (not a shulker box): its table rolls
    /// into what spills (`Containers.dropContents` reads every slot).
    pub(super) fn unpack_removed(&mut self, p: IVec3, chest: &mut Chest, size: usize) {
        if let Some(loot) = self.take_container_loot(p) {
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
        let id = loot.loot_table.as_str();
        let origin = p.as_dvec3() + DVec3::splat(0.5);
        let seeded = (loot.seed != 0).then(|| LootRandom::new(loot.seed as u64));
        let table = match crate::datapack::game_loot::lookup(id) {
            Some(crate::datapack::game_loot::Override::Table(t)) => Some(t),
            Some(crate::datapack::game_loot::Override::Removed) => return,
            None => None,
        };
        let table = table.or_else(|| {
            crate::world::loot::builtin_table_key(id)
                .is_none()
                .then(|| crate::loot_data::builtin::referenced(id))
                .flatten()
        });
        if let Some(table) = table {
            // A data table: the pack's, or the game's block and entity ones.
            let key = table.random_sequence.clone();
            let world_seed = self.generator.seed;
            let mut sequence = key.as_deref().map(|k| *self.loot_sequences.get(world_seed, k));
            let mut fallback = crate::datapack::game_loot::SplitMix(self.roll());
            let mut seeded = seeded;
            let rng: &mut dyn Random = match (&mut seeded, &mut sequence) {
                (Some(r), _) => r,
                (None, Some(s)) => s,
                (None, None) => &mut fallback,
            };
            let env = crate::datapack::game_loot::WorldEnv(self);
            let mut ctx = crate::loot_data::Ctx::new(&env, rng);
            ctx.registries = crate::datapack::game_loot::registries();
            ctx.origin = Some(origin);
            if let Some(o) = opener {
                ctx.this = Some(o.this);
                ctx.luck = o.luck;
            }
            let items = table.roll(&mut ctx);
            super::loot::fill_dyn(chest, items, ctx.rng, size);
            if let (Some(k), Some(s)) = (key, sequence) {
                *self.loot_sequences.get(world_seed, &k) = s;
            }
            return;
        }
        let Some(key) = crate::world::loot::builtin_table_key(id) else { return };
        let biome = self.generator.biome_at(p).name();
        let sequence_key = super::loot::sequence_key(&key);
        let mut sequence = seeded.is_none().then(|| *self.loot_sequences.get(self.generator.seed, &sequence_key));
        let mut seeded = seeded;
        let rng: &mut dyn Random = match (&mut seeded, &mut sequence) {
            (Some(r), _) => r,
            (None, Some(s)) => s,
            (None, None) => return,
        };
        let resolve = |s: Stack| self.maps.explorer_stack(&self.generator, p, s, 50);
        let items = super::loot::roll_items_dyn_at(&key, rng, Some(biome), resolve);
        super::loot::fill_dyn(chest, items, rng, size);
        if let Some(s) = sequence {
            *self.loot_sequences.get(self.generator.seed, &sequence_key) = s;
        }
    }
}

#[cfg(test)]
#[path = "container_loot/tests.rs"]
mod tests;
