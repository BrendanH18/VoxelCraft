//! Decorated pots (`DecoratedPotBlock`), which keep one stack; chest
//! viewers, which trapped chests (`TrappedChestBlock`) signal as their
//! redstone power; and ender chests (`EnderChestBlock`), whose
//! contents belong to the player.

use glam::IVec3;

use super::trapped_chest_of;
use crate::inventory::Stack;
use crate::world::{World, block::Block};

impl World {
    /// What the decorated pot at `p` holds.
    pub fn decorated_pot_item(&self, p: IVec3) -> Option<Stack> {
        self.utilities.decorated.get(&p).copied()
    }

    /// v0.15 Track G: what a generated decorated pot holds (Java's pot
    /// `LootTable`, rolled when its chunk's structure features register; a
    /// pot already holding something keeps it).
    pub(in crate::world) fn generate_pot_loot(&mut self, p: IVec3, stack: Stack) {
        self.utilities.decorated.entry(p).or_insert(stack);
    }

    /// v1.4 Track 4: the sides of a pot a structure placed at `p`; a saved
    /// pot keeps its own.
    pub(in crate::world) fn generate_pot_sides(
        &mut self,
        p: IVec3,
        sides: crate::inventory::components::PotDecorations,
    ) {
        self.utilities.sherds.entry(p).or_insert(sides);
    }

    /// v1.0 R2: `DecoratedPotBlock.onProjectileHit` for a projectile that
    /// may break blocks (the caller checks `mayInteract` and `mayBreak`): the
    /// pot cracks (`setBlock(..., CRACKED, 260)`) and is destroyed with its
    /// drops (`destroyBlock(pos, true, projectile)`): its four sides, or
    /// bricks, and what it held. A waterlogged pot leaves its water. Returns
    /// whether a pot broke.
    pub fn decorated_pot_shot(&mut self, p: IVec3) -> bool {
        let Some(b) = self.get_block(p) else { return false };
        let Some((facing, _, wet)) = super::decorated_pot_of(b) else { return false };
        let cracked = super::decorated_pot(facing, true, wet);
        self.spill_block(p, cracked);
        self.particles.push(crate::particles::Request::Break { cell: p, block: cracked });
        self.set_block(p, if b.is_waterlogged() { Block::WATER } else { Block::AIR });
        // v1.0 R15b (AUT-01b): `block_destroy` from the projectile.
        let projectile = crate::world::vibration::EventSource::projectile(None);
        self.emit_block_event(p, crate::world::vibration::GameEvent::BlockDestroy, projectile, Some(cracked));
        true
    }

    /// Adds one item to the decorated pot at `p` (`DecoratedPotBlock.useItemOn`).
    pub fn decorated_pot_insert(&mut self, p: IVec3, one: Stack) -> bool {
        if !self.get_block(p).is_some_and(|b| super::decorated_pot_of(b).is_some()) {
            return false;
        }
        let added = match self.utilities.decorated.get_mut(&p) {
            None => {
                self.utilities.decorated.insert(p, one);
                true
            }
            Some(s) if s.stacks_with(&one) && s.count < s.item.max_stack() => {
                s.count += 1;
                true
            }
            Some(_) => false,
        };
        // `BlockEntity.setChanged` wakes comparators reading the pot.
        if added {
            self.container_changed(p);
        }
        added
    }

    /// Puts `contents` in the chest table at `p` for a screen (an ender
    /// chest showing its player's inventory).
    pub fn lend_chest(&mut self, p: IVec3, contents: crate::world::chest::Chest) {
        self.chests.insert(p, contents);
        self.utilities.lent = Some(p);
    }

    /// Takes back what [`World::lend_chest`] put at `p`, even if the ender
    /// chest has since been mined; `None` for any other chest.
    pub fn take_lent_chest(&mut self, p: IVec3) -> Option<crate::world::chest::Chest> {
        if self.utilities.lent != Some(p) {
            return None;
        }
        self.utilities.lent = None;
        let lent = self.chests.remove(&p);
        // A real chest placed there meanwhile keeps (empty) storage of its own.
        if self.get_block(p).is_some_and(crate::world::chest::is_chest) {
            self.chests.entry(p).or_default();
        }
        lent
    }

    /// The cell whose chest table entry is a lent ender inventory.
    pub fn lent_chest(&self) -> Option<IVec3> {
        self.utilities.lent
    }

    /// Whether a player or copper golem has the chest at `p` open, so
    /// another opener doesn't post `container_open` again.
    pub fn container_has_viewers(&self, p: IVec3) -> bool {
        self.utilities.viewers.contains_key(&p) || self.utilities.golem_viewers.contains_key(&p)
    }

    /// `ContainerOpenersCounter.recheckOpeners`: every chest a player has
    /// open, once per tick from all input paths. Both halves of a double
    /// chest count each viewer, so trapped chests signal and copper chests
    /// stop aging; comparators and trapped chests hear of each change.
    pub fn set_chest_viewers(&mut self, open: impl IntoIterator<Item = IVec3>) {
        let mut viewers: rustc_hash::FxHashMap<IVec3, u8> = Default::default();
        for p in open {
            let (first, second) = self.chest_halves(p);
            for q in std::iter::once(first).chain(second) {
                if self.get_block(q).is_some_and(|b| crate::world::double_chest::state(b).is_some()) {
                    let n = viewers.entry(q).or_default();
                    *n = n.saturating_add(1);
                }
            }
        }
        if viewers == self.utilities.viewers {
            return;
        }
        let old = std::mem::replace(&mut self.utilities.viewers, viewers);
        let changed: Vec<IVec3> = old
            .iter()
            .filter(|(q, n)| self.utilities.viewers.get(q) != Some(n))
            .map(|(q, _)| *q)
            .chain(self.utilities.viewers.keys().filter(|q| !old.contains_key(q)).copied())
            .collect();
        for q in changed {
            // `TrappedChestBlockEntity.signalOpenCount`: a trapped chest's
            // count updates its neighbours and below; a plain chest's tells
            // nobody.
            if self.get_block(q).and_then(super::trapped_chest_of).is_some() {
                self.update_neighbors_at(q);
                self.update_neighbors_at(q - IVec3::Y);
            }
            // `ContainerOpenersCounter.decrementOpeners`: the last viewer left
            // (golems count too). Opening is posted by the player's use.
            if old.contains_key(&q)
                && !self.utilities.viewers.contains_key(&q)
                && !self.utilities.golem_viewers.contains_key(&q)
            {
                self.emit_game_event(
                    q.as_dvec3() + glam::DVec3::splat(0.5),
                    crate::world::vibration::GameEvent::ContainerClose,
                    crate::world::vibration::EventSource::NONE,
                    None,
                );
            }
        }
    }

    /// R4 (BLD-05a): the cells under sitting cats this tick, from the
    /// entities: `ChestBlock.isCatSittingOnChest` asks for cats in their
    /// sitting pose whose box meets the unit cube above a chest half. A
    /// chest they block doesn't open and its comparators read 0, so the
    /// chests whose state changed tell their comparators.
    pub fn set_sitting_cat_cells(&mut self, cells: rustc_hash::FxHashSet<IVec3>) {
        if cells == self.utilities.sitting_cats {
            return;
        }
        let old = std::mem::replace(&mut self.utilities.sitting_cats, cells);
        let changed: Vec<IVec3> = old.symmetric_difference(&self.utilities.sitting_cats).copied().collect();
        for p in changed {
            if self.get_block(p).is_some_and(|b| crate::world::double_chest::state(b).is_some()) {
                let (first, second) = self.chest_halves(p);
                for q in std::iter::once(first).chain(second) {
                    self.container_changed(q);
                }
            }
        }
    }

    /// Whether a sitting cat blocks the chest half at `p` (see
    /// [`World::set_sitting_cat_cells`]).
    pub fn cat_sits_on(&self, p: IVec3) -> bool {
        self.utilities.sitting_cats.contains(&p)
    }

    /// Golem viewers are independent of player screen reconciliation.
    /// Each entry is a chest cell a golem has open and the golem's uid.
    pub fn set_golem_chest_viewers(&mut self, open: impl IntoIterator<Item = (IVec3, u32)>) {
        let mut viewers: rustc_hash::FxHashMap<IVec3, u8> = Default::default();
        let mut openers: rustc_hash::FxHashMap<IVec3, u32> = Default::default();
        for (p, golem) in open {
            let (first, second) = self.chest_halves(p);
            for q in std::iter::once(first).chain(second) {
                if self.get_block(q).is_some_and(|b| crate::world::double_chest::state(b).is_some()) {
                    let n = viewers.entry(q).or_default();
                    *n = n.saturating_add(1);
                    openers.entry(q).or_insert(golem);
                }
            }
        }
        let old_openers = std::mem::replace(&mut self.utilities.golem_openers, openers);
        if viewers != self.utilities.golem_viewers {
            let old = std::mem::replace(&mut self.utilities.golem_viewers, viewers);
            let changed: Vec<_> = old.keys().chain(self.utilities.golem_viewers.keys()).copied().collect();
            for p in changed {
                if self.get_block(p).and_then(super::trapped_chest_of).is_some() {
                    self.update_neighbors_at(p);
                    self.update_neighbors_at(p - IVec3::Y);
                }
                // A golem is a `ContainerUser`: the first opener posts
                // `container_open`, the last to leave `container_close`.
                let (was, now) = (old.contains_key(&p), self.utilities.golem_viewers.contains_key(&p));
                if was != now && !self.utilities.viewers.contains_key(&p) {
                    // R15d (AUT-01b): from the golem opening it, or the one
                    // that had it open (`gameEvent(user, …)`).
                    let (event, golem) = if now {
                        (crate::world::vibration::GameEvent::ContainerOpen, self.utilities.golem_openers.get(&p))
                    } else {
                        (crate::world::vibration::GameEvent::ContainerClose, old_openers.get(&p))
                    };
                    let source = golem.map_or(crate::world::vibration::EventSource::NONE, |&uid| {
                        crate::world::vibration::EventSource::mob(uid)
                    });
                    self.emit_block_event(p, event, source, None);
                }
            }
        }
    }
    /// v0.18 Track 9: the chests copper golems have open, for their lids.
    pub(in crate::world) fn golem_chest_cells(&self) -> Vec<IVec3> {
        self.utilities.golem_viewers.keys().copied().collect()
    }

    /// Player-only viewers for the transport queue (the current golem excludes itself).
    pub fn player_chest_viewers(&self, p: IVec3) -> u8 {
        self.utilities.viewers.get(&p).copied().unwrap_or(0)
    }
    /// Players and golems looking into the chest at `p`.
    pub fn chest_viewers(&self, p: IVec3) -> u8 {
        self.player_chest_viewers(p).saturating_add(self.utilities.golem_viewers.get(&p).copied().unwrap_or(0))
    }

    /// `TrappedChestBlock.getSignal` and `getDirectSignal`: the viewer
    /// count (at most 15) weakly to every side and strongly into the block
    /// below. `None` for other blocks.
    pub(crate) fn trapped_signal(&self, p: IVec3, b: Block, direction: IVec3, strong: bool) -> Option<u8> {
        trapped_chest_of(b)?;
        let power = self.chest_viewers(p).min(15);
        Some(if !strong || direction == IVec3::NEG_Y { power } else { 0 })
    }
}
