//! v1.1 Track 5: the components block entities keep from the item that
//! placed them, beyond their slots and state (BLD-05a, PRO-06):
//!
//! - every `BaseContainerBlockEntity` (chests, trapped and copper chests,
//!   barrels, shulker boxes, furnaces, smokers, blast furnaces, brewing
//!   stands, hoppers, dispensers, droppers and the crafter) and the beacon
//!   keep `CustomName` and `lock` (`applyImplicitComponents`);
//! - the enchanting table keeps `CustomName`;
//! - heads (`SkullBlockEntity`) keep `custom_name`, `profile` and
//!   `note_block_sound`.
//!
//! The name titles the block's screen (`getDisplayName`); a lock keeps the
//! screen shut for a player whose main hand doesn't match it
//! (`LockCode.canUnlock`), who sees "… is locked!" and hears
//! `block.chest.locked` (`sendChestLockedNotifications`). Breaking the block
//! puts on its drop what its loot table's `copy_components` names: the
//! custom name for every table here but the crafter's, the shulker box's
//! lock too, and a player head's profile and note block sound.
//!
//! Saved in the level's `kept` entry, a JSON list of `[[x, y, z], name,
//! components]` (the components as a stack's extra field), as the copper
//! golem statues' names are.

use glam::IVec3;
use rustc_hash::FxHashMap;

use super::World;
use super::block::Block;
use crate::inventory::extra::{ContainerLoot, Extra, StackExtra};
use crate::inventory::{Stack, StackName};
use crate::item::Item;

/// Which block entity a block has, as far as these components go.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Holder {
    /// `BaseContainerBlockEntity`: `CustomName` and `lock`.
    Container,
    /// `BeaconBlockEntity`: `CustomName` and `lock`.
    Beacon,
    /// `EnchantingTableBlockEntity`: `CustomName`.
    EnchantingTable,
    /// `SkullBlockEntity`: `custom_name`, `profile`, `note_block_sound`.
    Skull,
}

/// The block entity of `b`, if it keeps any of these components.
pub fn holder(b: Block) -> Option<Holder> {
    if super::chest::is_chest(b) || super::furnace::is_furnace(b) || b.is_brewing_stand() {
        Some(Holder::Container)
    } else if b == super::beacon::BEACON {
        Some(Holder::Beacon)
    } else if b == Block::ENCHANTING_TABLE {
        Some(Holder::EnchantingTable)
    } else if super::skulls::owns(b.0) {
        Some(Holder::Skull)
    } else {
        None
    }
}

/// Whether the block entity at a cell survives `old` becoming `new` (a
/// change of state, not of block): a chest turning or ageing, a furnace
/// lighting, a head turning or powering.
fn same_block_entity(old: Block, new: Block) -> bool {
    match (holder(old), holder(new)) {
        // Floor and wall heads share an item (and thus a base), but are
        // separate blocks. Facing, rotation and power are only properties.
        (Some(Holder::Skull), Some(Holder::Skull)) => {
            super::skulls::decode(old).zip(super::skulls::decode(new)).is_some_and(|(a, b)| {
                a.kind == b.kind && std::mem::discriminant(&a.mount) == std::mem::discriminant(&b.mount)
            })
        }
        (Some(a), Some(b)) if a == b => {
            old.base() == new.base()
                || super::copper::same_chest(old, new)
                || (super::furnace::is_furnace(old)
                    && super::furnace::is_furnace(new)
                    && super::furnace::FurnaceKind::of(old) == super::furnace::FurnaceKind::of(new))
        }
        _ => false,
    }
}

/// What one block entity keeps.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Kept {
    pub name: StackName,
    /// The lock (containers, beacons) or the profile and note block sound
    /// (heads).
    pub extra: Option<StackExtra>,
}

impl Kept {
    pub(super) fn is_empty(&self) -> bool {
        self.name.as_str().is_none() && self.extra.is_none()
    }

    /// `applyImplicitComponents`: what a block entity of `holder` takes
    /// from `stack`.
    fn from_item(holder: Holder, stack: &Stack) -> Self {
        let extra = stack.extra.and_then(|e| {
            let mut kept = Extra::default();
            match holder {
                Holder::Container | Holder::Beacon => kept.lock = e.lock.clone().filter(|l| !l.is_empty()),
                Holder::Skull => {
                    kept.profile = e.profile.clone();
                    kept.note_block_sound = e.note_block_sound.clone();
                }
                Holder::EnchantingTable => {}
            }
            kept.intern()
        });
        Self { name: stack.name, extra }
    }
}

/// `extra` with its `container_loot` replaced.
fn with_loot(extra: Option<StackExtra>, loot: Option<ContainerLoot>) -> Option<StackExtra> {
    let mut e = extra.map(|e| e.get().clone()).unwrap_or_default();
    e.container_loot = loot;
    e.intern()
}

/// The block entity components of the loaded world, and those of blocks
/// just removed, for the drop that follows.
#[derive(Default)]
pub struct KeptComponents {
    at: FxHashMap<IVec3, Kept>,
    removed: FxHashMap<IVec3, (Block, Kept)>,
}

impl World {
    /// What the block entity at `p` keeps.
    pub fn kept(&self, p: IVec3) -> Kept {
        self.kept.at.get(&p).copied().unwrap_or_default()
    }

    /// The block entity's custom name at `p` (`getCustomName`).
    pub fn custom_name(&self, p: IVec3) -> Option<&'static str> {
        self.kept.at.get(&p).and_then(|k| k.name.as_str())
    }

    /// v1.8 Track 1: [`World::custom_name`], or the name a block entity
    /// just removed at `p` left for the drop that follows. A live holder
    /// can be unnamed, as when a template swaps floor and wall heads.
    pub(crate) fn custom_name_kept(&self, p: IVec3) -> Option<&'static str> {
        match self.kept.removed.get(&p) {
            Some((_, k)) if self.get_block(p).and_then(holder).is_none() => k.name.as_str(),
            _ => self.custom_name(p),
        }
    }

    /// `getDisplayName` of the menu at `p`: its custom name, else
    /// `default`. A double chest (`ChestBlock.MENU_PROVIDER_COMBINER`)
    /// shows the right half's name, then the left's, then "Large Chest".
    pub fn container_display_name(&self, p: IVec3, default: &'static str) -> &'static str {
        if let Some(q) = self.chest_partner(p) {
            let right = |c: IVec3| {
                self.get_block(c)
                    .and_then(super::double_chest::state)
                    .is_some_and(|s| s.ty == super::double_chest::ChestType::Right)
            };
            let (first, second) = if right(p) { (p, q) } else { (q, p) };
            return self.custom_name(first).or_else(|| self.custom_name(second)).unwrap_or("Large Chest");
        }
        self.custom_name(p).unwrap_or(default)
    }

    /// `RandomizableContainerBlockEntity.canOpen` and `LockCode.canUnlock`.
    /// Spectators bypass locks but cannot generate loot. Check both halves
    /// before opening either side of a double chest.
    pub fn may_unlock(&self, p: IVec3, main_hand: Option<&Stack>, spectator: bool) -> bool {
        let opens = |c: IVec3| {
            if spectator {
                !self.has_container_loot(c)
            } else {
                self.kept(c).extra.and_then(|e| e.get().lock.as_ref()).is_none_or(|l| l.test(main_hand))
            }
        };
        opens(p) && self.chest_partner(p).is_none_or(opens)
    }

    /// `sendChestLockedNotifications`' `block.chest.locked` (volume 1,
    /// pitch 1, `BLOCKS`): at the cell's centre, or for a double chest
    /// half a block from the right half's centre toward the left.
    pub fn lock_refused(&mut self, p: IVec3) {
        let mut at = p.as_dvec3() + glam::DVec3::splat(0.5);
        if let Some(q) = self.chest_partner(p) {
            let right = self
                .get_block(p)
                .and_then(super::double_chest::state)
                .is_some_and(|s| s.ty == super::double_chest::ChestType::Right);
            let first = if right { p } else { q };
            at = first.as_dvec3() + glam::DVec3::splat(0.5) + (p + q - first - first).as_dvec3() * 0.5;
        }
        if self.lock_sounds.len() < 16 {
            self.lock_sounds.push(at);
        }
    }

    /// `applyImplicitComponents` after `stack` placed the block at `p`.
    pub fn apply_item_components(&mut self, p: IVec3, stack: &Stack) {
        let Some(block) = self.get_block(p) else { return };
        let Some(holder) = holder(block) else { return };
        let mut kept = Kept::from_item(holder, stack);
        // v1.10 Track 7: a `RandomizableContainer` takes `container_loot`
        // (`RandomizableContainerBlockEntity.applyImplicitComponents`).
        if let Some(loot) = stack.extra.and_then(|e| e.container_loot.clone())
            && super::chest::is_chest(block)
        {
            kept.extra = with_loot(kept.extra, Some(loot));
            self.chest_contents_changed(p);
        }
        self.store_kept(p, kept);
    }

    /// Replace all components belonging to the block entity as a unit.
    /// Callers placing an inventory also notify its comparator neighbours.
    pub(crate) fn store_kept(&mut self, p: IVec3, kept: Kept) {
        if kept.is_empty() {
            self.kept.at.remove(&p);
        } else {
            self.kept.at.insert(p, kept);
        }
    }

    /// Keeps the table in step with a block change at `p`: a block entity
    /// replaced or removed leaves its components for the drop that follows.
    pub(super) fn track_kept(&mut self, p: IVec3, old: Block, new: Block, side_effects: bool) {
        if old == new || same_block_entity(old, new) {
            return;
        }
        if let Some(k) = self.kept.at.remove(&p)
            && side_effects
        {
            self.kept.removed.insert(p, (old, k));
        } else if !self.kept.removed.is_empty() && holder(old).is_some() {
            // A second, plain block removed at the same cell in one tick
            // cannot inherit the first drop's unclaimed components.
            self.kept.removed.remove(&p);
        }
    }

    /// Forgets the components of removed blocks no drop claimed.
    pub fn clear_removed_kept(&mut self) {
        self.kept.removed.clear();
    }

    /// v1.8 Track 1: the components of the block entity at `p` (or of one
    /// just removed there) as the item the game drops for it carries them
    /// (`BlockEntity.collectComponents`): a banner's patterns, a shulker
    /// box's contents, a pot's sherds, a hive's bees, a statue's pose, and
    /// the name, lock, profile and note block sound kept here. `None` for
    /// a block without a block entity the game keeps components of.
    pub fn block_entity_item(&self, p: IVec3, block: Block) -> Option<Stack> {
        let base = self
            .banner_entity_item(p, block)
            .or_else(|| self.shulker_box_entity_item(p, block))
            .or_else(|| self.pot_entity_item(p, block))
            .or_else(|| {
                super::copper_golem_statue::decode(block).map(|s| s.item_stack(self.copper_golem_statue_name(p)))
            })
            .or_else(|| {
                super::bees::hive(block)?;
                let mut s = Stack::new(Item::from_block(block.canonical()), 1);
                if let Some(h) = self.beehives.hives.get(&p.to_array()) {
                    s.hive = Some(h.clone().intern());
                }
                Some(s)
            });
        let holder = holder(block);
        let mut stack = match base {
            Some(s) => s,
            None => Stack::new(Item::from_block(block.canonical()), 1),
        };
        if holder.is_none() {
            return base;
        }
        let kept = match self.kept.removed.get(&p) {
            Some((old, k)) if *old == block && self.get_block(p) != Some(block) => *k,
            _ => self.kept(p),
        };
        if kept.name.as_str().is_some() {
            stack.name = kept.name;
        }
        if let Some(e) = kept.extra {
            stack = crate::inventory::extra::with_extra(stack, |x| {
                x.container_loot = e.container_loot.clone().or(x.container_loot.take());
                x.lock = e.lock.clone().or(x.lock.take());
                x.profile = e.profile.clone().or(x.profile.take());
                x.note_block_sound = e.note_block_sound.clone().or(x.note_block_sound.take());
            });
        }
        Some(stack)
    }

    /// `copy_components` from the block entity: what the loot table of
    /// `block` copies onto its own item among `drops[start..]`.
    pub(super) fn copy_kept_components(&mut self, p: IVec3, block: Block, start: usize) {
        // Mining passes the dry state, while the stored and live block
        // can both be waterlogged. A live replacement takes precedence.
        let block = block.canonical();
        let current = self.get_block(p).map(Block::canonical);
        let kept = match self.kept.removed.remove(&p) {
            Some((old, k)) if old.canonical() == block && current != Some(block) => k,
            _ if current == Some(block) => self.kept(p),
            _ => return,
        };
        if kept.is_empty() {
            return;
        }
        let Some(holder) = holder(block) else { return };
        let own = block.drop();
        // `blocks/crafter` copies nothing; every other table here copies
        // the custom name; `blocks/*shulker_box` the lock too, and
        // `blocks/player_head` the profile and note block sound.
        if super::crafter::owns(block.0) {
            return;
        }
        let shulker = super::shulker_box::owns(block.0);
        let player_head = super::skulls::decode(block).is_some_and(|s| s.kind == super::skulls::Kind::Player);
        for (_, stack) in &mut self.drops[start..] {
            if Some(stack.item) != own {
                continue;
            }
            stack.name = kept.name;
            let Some(e) = kept.extra else { continue };
            *stack = crate::inventory::extra::with_extra(*stack, |x| match holder {
                // v1.10 Track 7: and `container_loot`, which a shulker box
                // keeps unrolled (`blocks/*shulker_box`'s `copy_components`).
                Holder::Container if shulker => {
                    x.lock = e.lock.clone();
                    x.container_loot = e.container_loot.clone();
                }
                Holder::Skull if player_head => {
                    x.profile = e.profile.clone();
                    x.note_block_sound = e.note_block_sound.clone();
                }
                _ => {}
            });
        }
    }

    /// v1.10 Track 7: the loot table the container at `p` still has to
    /// roll (`RandomizableContainer.getLootTable`), kept with its other
    /// components so it saves in the level's `kept` entry.
    pub fn container_loot(&self, p: IVec3) -> Option<ContainerLoot> {
        self.container_loot_ref(p).cloned()
    }

    pub(super) fn container_loot_ref(&self, p: IVec3) -> Option<&ContainerLoot> {
        self.kept.at.get(&p)?.extra?.get().container_loot.as_ref()
    }

    /// Every container that still has its loot table to roll.
    pub(super) fn container_loots(&self) -> impl Iterator<Item = (IVec3, &ContainerLoot)> {
        self.kept.at.keys().filter_map(|&p| Some((p, self.container_loot_ref(p)?)))
    }

    /// A metadata check, without copying the table id or reaching its slots.
    pub fn has_container_loot(&self, p: IVec3) -> bool {
        self.container_loot_ref(p).is_some()
    }

    /// v1.10 Track 7: sets or clears the container at `p`'s loot table
    /// (`setLootTable`); only a `RandomizableContainer` keeps one.
    pub fn set_container_loot(&mut self, p: IVec3, loot: Option<ContainerLoot>) {
        if loot.is_some() {
            if !self.get_block(p).is_some_and(super::chest::is_chest) {
                return;
            }
            self.chest_contents_changed(p);
        }
        let mut kept = self.kept(p);
        kept.extra = with_loot(kept.extra, loot);
        self.store_kept(p, kept);
    }

    /// `track_chest` runs before `track_kept` on removal, so a spill also
    /// takes the live table. A removed shulker box's copy belongs to its
    /// drop, never to the next container at the same position.
    pub(super) fn take_container_loot(&mut self, p: IVec3) -> Option<ContainerLoot> {
        let loot = self.container_loot(p)?;
        self.set_container_loot(p, None);
        Some(loot)
    }

    /// The `kept` level entry.
    pub fn kept_to_string(&self) -> String {
        let mut rows: Vec<_> = self
            .kept
            .at
            .iter()
            .map(|(p, k)| {
                let mut row = serde_json::json!([p.to_array(), k.name.as_str(), k.extra.map(|e| e.field())]);
                // Keep the three original fields, including the plain fallback.
                if let Some(styled) = k.name.styled_json() {
                    row.as_array_mut().unwrap().push(styled);
                }
                row
            })
            .collect();
        rows.sort_unstable_by_key(|r| r[0].to_string());
        serde_json::to_string(&rows).expect("kept components serialize")
    }

    /// Restores [`World::kept_to_string`]; malformed rows are skipped.
    pub fn load_kept(&mut self, text: &str) {
        let Ok(rows) = serde_json::from_str::<Vec<serde_json::Value>>(text) else { return };
        for row in rows {
            let Some(p) = serde_json::from_value::<[i32; 3]>(row[0].clone()).ok().map(IVec3::from_array) else {
                continue;
            };
            if row[1].as_str().is_some_and(|s| s.len() > crate::inventory::STACK_NAME_MAX) {
                continue;
            }
            let name = StackName::from_record(&row[1], &row[3]);
            let extra = match row[2].as_str() {
                Some(f) => match StackExtra::from_field(f) {
                    Some(e) => e,
                    None => continue,
                },
                None => None,
            };
            let kept = Kept { name, extra };
            if self.contains_y(p.y) && !kept.is_empty() {
                // Level data is restored before the saved chunks load.
                self.kept.at.insert(p, kept);
            }
        }
    }

    /// A LAN client's copy of the host's names near it, for screen titles.
    pub fn replace_kept(&mut self, text: &str) {
        self.kept.at.clear();
        self.load_kept(text);
    }

    /// The host's components within `radius` of `at`, for a LAN client
    /// (at most 128, nearest first).
    pub fn kept_near(&self, at: glam::DVec3, radius: f64) -> String {
        let mut near: Vec<_> = self
            .kept
            .at
            .iter()
            .map(|(p, k)| (p.as_dvec3().distance_squared(at), p, k))
            .filter(|(d, _, _)| *d <= radius * radius)
            .collect();
        near.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let rows: Vec<_> = near
            .into_iter()
            .take(128)
            .map(|(_, p, k)| serde_json::json!([p.to_array(), k.name.as_str(), k.extra.map(|e| e.field())]))
            .collect();
        serde_json::to_string(&rows).expect("kept components serialize")
    }

    /// The note block sound of the player head at `p`
    /// (`NoteBlock.getCustomSoundId`).
    pub fn head_note_block_sound(&self, p: IVec3) -> Option<&'static str> {
        self.kept.at.get(&p)?.extra?.get().note_block_sound.as_deref()
    }
}

#[cfg(test)]
#[path = "kept/tests.rs"]
mod tests;
