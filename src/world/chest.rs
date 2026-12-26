//! Chests: 27 slots of storage kept in [`World`] by position (block
//! entities), like furnaces. They appear when a chest is placed, spill into
//! [`World::drops`] when it's removed, and are saved in the level file.
//! The two halves of a double chest keep their own 27 slots and act as one
//! 54-slot container (`double_chest`).

use glam::IVec3;

use super::World;
use super::block::Block;
use super::fortress::Feature;
use crate::inventory::{Stack, stack_from_str, stack_to_string};

pub const SLOTS: usize = 27;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Chest {
    pub slots: [Option<Stack>; SLOTS],
}

impl Default for Chest {
    fn default() -> Self {
        Self { slots: [None; SLOTS] }
    }
}

impl Chest {
    /// Slots as comma-separated stacks (see [`stack_to_string`]).
    pub fn serialize(&self) -> String {
        self.slots.iter().map(|&s| stack_to_string(s)).collect::<Vec<_>>().join(",")
    }

    pub fn deserialize(text: &str) -> Option<Self> {
        Self::read_slots(text, stack_from_str)
    }

    /// A player's saved Ender chest can also hold oversized storage items.
    pub fn from_profile(text: &str) -> Option<Self> {
        Self::read_slots(text, crate::inventory::stack_from_profile)
    }

    fn read_slots(text: &str, read: fn(&str) -> Option<Option<Stack>>) -> Option<Self> {
        let parts: Vec<&str> = text.split(',').collect();
        if parts.len() != SLOTS {
            return None;
        }
        let mut chest = Self::default();
        for (slot, part) in chest.slots.iter_mut().zip(parts) {
            *slot = read(part)?;
        }
        Some(chest)
    }
}

pub fn is_chest(b: Block) -> bool {
    matches!(b.base(), Block::CHEST | Block::BARREL | super::utilities::TRAPPED_CHEST)
        || super::copper::is_chest(b)
        || super::shulker_box::owns(b.0)
        // v0.17 Track C1: the crafter's nine slots.
        || super::crafter::owns(b.0)
        || matches!(
            super::redstone_blocks::component(b),
            Some(
                super::redstone_blocks::Component::Dispenser { .. } | super::redstone_blocks::Component::Hopper { .. }
            )
        )
}

/// Capacity of a physical block entity. Commands, saved data, a playlist
/// and a waiting table address just this inventory, even on a double chest.
pub(crate) fn block_slots(block: Block) -> usize {
    use super::redstone_blocks::{Component, component};
    match component(block) {
        Some(Component::Hopper { .. }) => 5,
        Some(Component::Dispenser { .. }) => 9,
        _ if super::crafter::owns(block.0) => super::crafter::SLOTS,
        _ => SLOTS,
    }
}

impl World {
    /// Capacity of the open menu, including both halves.
    pub fn container_slots(&self, p: IVec3) -> usize {
        if self.lent_chest() == Some(p) { SLOTS } else { self.block_container_slots(p) }
    }

    /// Size of the block inventory seen by automation and comparators.
    pub(super) fn block_container_slots(&self, p: IVec3) -> usize {
        let n = self.get_block(p).map_or(SLOTS, block_slots);
        if n == SLOTS && self.chest_partner(p).is_some() { 2 * SLOTS } else { n }
    }
    /// An ephemeral block-entity identity, stable through rotation/weathering and
    /// different after destruction/replacement; not a saved identifier.
    pub fn transport_chest_identity(&self, p: IVec3) -> Option<u64> {
        self.chest_positions.get(&p.to_array()).copied()
    }
    pub(super) fn register_transport_chest(&mut self, p: IVec3) {
        if !self.chest_positions.contains_key(&p.to_array()) {
            self.next_chest_identity = self.next_chest_identity.wrapping_add(1);
            self.chest_positions.insert(p.to_array(), self.next_chest_identity);
        }
    }
    /// Bounded spatial lookup, independent of distant saved container count.
    pub fn visit_transport_chests(&self, center: IVec3, horizontal: i32, vertical: i32, visit: &mut impl FnMut(IVec3)) {
        for x in center.x - horizontal..=center.x + horizontal {
            for y in center.y - vertical..=center.y + vertical {
                for (p, _) in self.chest_positions.range([x, y, center.z - horizontal]..=[x, y, center.z + horizontal])
                {
                    let p = IVec3::from_array(*p);
                    if self.get_block(p).is_some_and(|b| super::double_chest::state(b).is_some()) {
                        visit(p);
                    }
                }
            }
        }
    }
    /// Passive menu view, including the player's lent ender inventory.
    /// Block data uses [`World::block_chest`] so the two never mix.
    pub fn chest(&self, p: IVec3) -> Option<&Chest> {
        if let Some((at, chest)) = &self.utilities.lent
            && *at == p
        {
            return Some(chest);
        }
        self.chests.get(&p)
    }

    pub(super) fn lent_chest_mut(&mut self, p: IVec3) -> Option<&mut Chest> {
        let (at, chest) = self.utilities.lent.as_mut()?;
        (*at == p).then_some(chest.as_mut())
    }

    /// Like [`World::read_chest`], this accesses the physical block for
    /// commands, automation and golems. Menus use [`World::with_chest_slots`].
    pub fn chest_mut(&mut self, p: IVec3) -> Option<&mut Chest> {
        if !self.chests.contains_key(&p) {
            return None;
        }
        if self.unpack_container_loot(p, None).is_none() {
            self.chest_contents_changed(p);
        }
        self.chests.get_mut(&p)
    }

    /// `setItem` on a single block entity, as opposed to the two halves
    /// of an open double chest. A crafter enables a slot it writes.
    pub(crate) fn set_block_chest_slot(&mut self, p: IVec3, i: usize, stack: Option<Stack>) -> bool {
        if i >= self.get_block(p).map_or(SLOTS, block_slots) {
            return false;
        }
        if self.crafter_slot_disabled(p, i) {
            self.set_crafter_slot_enabled(p, i, true);
        }
        let Some(chest) = self.chest_mut(p) else { return false };
        chest.slots[i] = stack;
        true
    }

    /// v1.10 Track 7: the slots at `p` without rolling a waiting loot
    /// table (`/data` setting a new one clears them).
    pub fn chest_slots_mut_raw(&mut self, p: IVec3) -> Option<&mut Chest> {
        self.chest_contents_changed(p);
        self.chests.get_mut(&p)
    }

    /// Passive read of one physical slot, without joining chest halves
    /// or borrowing a slot from the player's open ender chest menu.
    pub(super) fn block_chest_slot(&self, p: IVec3, i: usize) -> Option<Stack> {
        self.chests.get(&p)?.slots.get(i).copied().flatten()
    }

    /// What block NBT, /clone and /execute if blocks see. A generated chest without
    /// a record is empty. An open ender chest's borrowed slots belong to
    /// the player and never count as a block inventory.
    pub(crate) fn block_chest(&self, p: IVec3) -> Option<&Chest> {
        const EMPTY: Chest = Chest { slots: [None; SLOTS] };
        if !self.get_block(p).is_some_and(is_chest) {
            return None;
        }
        Some(self.chests.get(&p).unwrap_or(&EMPTY))
    }

    /// Replace one physical inventory without reading its pending table.
    /// A chest from a generated palette may not have a record yet.
    pub(crate) fn load_block_chest(&mut self, p: IVec3, slots: [Option<Stack>; SLOTS]) {
        if !self.get_block(p).is_some_and(is_chest) {
            return;
        }
        self.register_transport_chest(p);
        self.chests.insert(p, Chest { slots });
        self.chest_contents_changed(p);
    }

    /// Keeps the chest table in step with a block change at `p` (turning a
    /// chest keeps its contents).
    pub(super) fn track_chest(&mut self, p: IVec3, old: Block, new: Block, side_effects: bool) {
        if !is_chest(new) || (is_chest(old) && old.base() != new.base() && !super::copper::same_chest(old, new)) {
            self.chest_positions.remove(&p.to_array());
        }
        self.track_shulker_box(p, old, new);
        // A command with UPDATE_SKIP_BLOCK_ENTITY_SIDEEFFECTS discards
        // the old block entity without reading it or creating a drop.
        if is_chest(old)
            && old.base() != new.base()
            && !super::copper::same_chest(old, new)
            && let Some(mut chest) = self.chests.remove(&p)
            && side_effects
        {
            if super::shulker_box::owns(old.0) {
                // A box keeps its slots for the drop that carries them.
                self.stash_shulker_box(p, chest);
            } else {
                // Containers.dropContents runs independently of block_drops.
                // The crafter's getItem reads the raw list without generating.
                if !super::crafter::owns(old.0) {
                    self.unpack_removed(p, &mut chest, block_slots(old));
                }
                self.drops.extend(chest.slots.into_iter().flatten().map(|s| (p, s)));
            }
        }
        if is_chest(new) {
            self.register_transport_chest(p);
            self.chests.entry(p).or_default();
        }
    }

    /// `x,y,z=slots|...` for the level file. The player saves an open
    /// ender inventory separately, even after a block replaces the chest.
    pub fn chests_to_string(&self) -> String {
        self.chests
            .iter()
            .filter(|(p, _)| !self.get_block(**p).is_some_and(|b| super::utilities::ender_chest_of(b).is_some()))
            .map(|(p, c)| format!("{},{},{}={}", p.x, p.y, p.z, c.serialize()))
            .collect::<Vec<_>>()
            .join("|")
    }

    /// v1.4: `RandomizableContainer.unpackLootTable` as a player first opens
    /// the bastion chest at `p`: its loot table. The game fills chests as
    /// they generate, so this only remembers who came first. Chests of other
    /// structures, which no advancement asks for, aren't tracked.
    pub fn unpack_loot(&mut self, p: IVec3) -> Option<String> {
        let block = self.get_block(p).filter(|_| !self.remote)?;
        if self.generator.shape != super::terrain::Dimension::Nether || self.looted.contains(&p.to_array()) {
            return None;
        }
        let features = self.generator.structure_features(super::chunk::chunk_of(p));
        let (_, feature) = features.iter().find(|(q, f)| *q == p && matches!(f, Feature::BastionChest(..)))?;
        let (table, _) = super::spawner::chest_loot(&self.generator, block, p, feature)?;
        self.looted.insert(p.to_array());
        Some(format!("chests/{table}"))
    }

    pub fn looted_to_string(&self) -> String {
        serde_json::to_string(&self.looted).unwrap_or_default()
    }

    pub fn load_looted(&mut self, text: &str) {
        self.looted = serde_json::from_str(text).unwrap_or_default();
    }

    /// Restores chests saved by [`World::chests_to_string`]; malformed
    /// entries are skipped.
    pub fn load_chests(&mut self, text: &str) {
        for entry in text.split('|').filter(|e| !e.is_empty()) {
            let Some((pos, slots)) = entry.split_once('=') else { continue };
            let c: Vec<i32> = pos.split(',').filter_map(|v| v.parse().ok()).collect();
            if let (&[x, y, z], Some(chest)) = (&c[..], Chest::deserialize(slots)) {
                let p = IVec3::new(x, y, z);
                // An ender chest's entry was only ever a lent screen.
                if !self.get_block(p).is_some_and(|b| super::utilities::ender_chest_of(b).is_some()) {
                    self.register_transport_chest(p);
                    self.chests.insert(p, chest);
                }
            }
        }
    }
}
