//! v1.14 Track 2: which leaves decay (Java 26.4.1 `LeavesBlock`).
//!
//! Java stores in each leaf how many steps it is from a log (`distance`, 7
//! for too far) and brings the numbers up to date with scheduled ticks when
//! something beside a leaf changes. A leaf at 7 that no player placed goes on
//! its next random tick.
//!
//! Worlds here hold leaves whose distance nobody knows: tree shapes from
//! before v0.6, hedges and roofs without a log, and builds from before leaves
//! remembered who placed them. Working the distance out for all of them would
//! set those rotting, so a stored leaf says only whether a player placed it
//! and whether it is *cut off* ([`Leaf`]), and that is decided when something
//! near it changes:
//!
//! - a leaf that was within six steps of a log and no longer is, because a
//!   log or a leaf went, is cut off;
//! - so is any natural leaf within five blocks of a log that goes, if it
//!   reaches no other log, as leaves were before v1.14;
//! - a grown tree's leaves that its logs don't reach are cut off at once
//!   (`TreeFeature.updateLeaves`);
//! - a cut-off leaf that a new log or leaf joins to a log stays.
//!
//! The changes of a tick wait in [`LeafChanges`], sorted into cells of 8³
//! blocks, and are worked through at the end of the tick, a bounded number of
//! blocks at a time.

use std::collections::VecDeque;

use glam::IVec3;
use rustc_hash::{FxHashMap, FxHashSet};

use super::World;
use super::block::{Block, StateSet};
use super::chunk::chunk_of;
use super::growth_states::{Leaf, leaf, with_leaf};
use super::redstone_order::flags;
use crate::datapack::game_tags::{BlockTag, block_or};

/// `LeavesBlock.DECAY_DISTANCE - 1`: a leaf this many steps from a log stays.
const REACH: u8 = 6;
/// How far along each axis a log that goes looks for leaves without a log.
const LOG_BOX: i32 = 5;
/// Log2 of a group's cells across.
const GROUP_BITS: i32 = 3;
/// How far from its changes a group reads: as far as their leaves, and those
/// leaves' logs.
const MARGIN: i32 = 2 * REACH as i32 + 1;
/// The most cells across a group's area can be.
const SIDE: usize = ((1 << GROUP_BITS) + 2 * MARGIN) as usize;
/// Blocks a tick reads before it leaves the other groups to the next one.
const BUDGET: usize = 12_000;
/// Cells of a group's area cleared in about the time one block is read.
const CLEARED_PER_READ: usize = 16;
/// `Direction.values()`.
const SIDES: [IVec3; 6] = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];

/// What happened at a cell.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Change {
    LogGone,
    LeafGone,
    /// A log or leaf came beside a cut-off leaf, or a cut-off leaf was placed.
    Placed,
    /// A tree grew this leaf.
    Grown,
}

/// The changes whose leaves are still to be looked at.
#[derive(Default)]
pub(super) struct LeafChanges {
    groups: FxHashMap<IVec3, Vec<(IVec3, Change)>>,
    order: VecDeque<IVec3>,
    /// Where a log (`true`) or leaf went, in every waiting group: a leaf's
    /// way to a log before the change may lead through any of them.
    gone: FxHashMap<IVec3, bool>,
    /// The edits being made are this module's own.
    marking: bool,
    /// The edits being made are a growing tree's.
    growing: bool,
    /// The last group's cells, kept for the next one.
    area: Vec<Cell>,
}

impl LeafChanges {
    fn push(&mut self, p: IVec3, change: Change) {
        let key = p >> GROUP_BITS;
        let group = self.groups.entry(key).or_default();
        if group.is_empty() {
            self.order.push_back(key);
        }
        group.push((p, change));
        match change {
            Change::LogGone => _ = self.gone.insert(p, true),
            Change::LeafGone => _ = self.gone.entry(p).or_insert(false),
            Change::Placed | Change::Grown => {}
        }
    }

    pub fn len(&self) -> usize {
        self.groups.values().map(Vec::len).sum()
    }
}

/// One block of a group's area.
#[derive(Clone, Copy, Default)]
struct Cell {
    read: bool,
    /// A log, or a cell that isn't loaded: nothing beyond it is judged.
    log: bool,
    leaf: Option<Leaf>,
    /// What went from here: a log (`true`) or a leaf.
    gone: Option<bool>,
    /// Steps from the nearest change through leaves, plus one (0: too far).
    near: u8,
    /// Steps from the nearest leaf in question, plus one.
    seen: u8,
    /// Steps from a log now, and before the change (0: more than six).
    now: u8,
    before: u8,
    /// Within [`LOG_BOX`] of a log that went, or grown by a tree: cut off
    /// even if it never reached a log.
    judged: bool,
}

/// The blocks round a group's changes.
struct Area {
    low: IVec3,
    size: IVec3,
    cells: Vec<Cell>,
    read: usize,
}

impl Area {
    fn index(&self, p: IVec3) -> Option<usize> {
        let d = p - self.low;
        (d.cmpge(IVec3::ZERO).all() && d.cmplt(self.size).all())
            .then(|| (d.x + self.size.x * (d.z + self.size.z * d.y)) as usize)
    }

    /// The cell at `p`, read from the world the first time.
    fn at(&mut self, world: &World, p: IVec3) -> Option<&mut Cell> {
        let i = self.index(p)?;
        if !self.cells[i].read {
            self.read += 1;
            let block = world.get_block(p);
            let cell = &mut self.cells[i];
            cell.read = true;
            cell.log = block.is_none_or(prevents_decay);
            cell.leaf = block.filter(|&b| is_leaf(b)).and_then(leaf);
            cell.gone = world.leaves.gone.get(&p).copied();
        }
        Some(&mut self.cells[i])
    }

    /// Walks from `from` through leaves (those that went too, if `gone`), a
    /// step at a time up to `REACH`. `mark` stores a cell's step (from 1) and
    /// says whether it is new.
    fn walk(&mut self, world: &World, from: Vec<IVec3>, gone: bool, mark: fn(&mut Cell, u8) -> bool) -> Vec<IVec3> {
        let (mut reached, mut edge) = (Vec::new(), from);
        for step in 1..=REACH {
            let mut next = Vec::new();
            for p in edge {
                for d in SIDES {
                    let Some(cell) = self.at(world, p + d) else { continue };
                    if (cell.leaf.is_some() || gone && cell.gone == Some(false)) && mark(cell, step) {
                        next.push(p + d);
                    }
                }
            }
            reached.extend_from_slice(&next);
            edge = next;
        }
        reached
    }
}

/// `#prevents_nearby_leaf_decay`: distance 0.
fn prevents_decay(b: Block) -> bool {
    static LOGS: std::sync::LazyLock<StateSet> = std::sync::LazyLock::new(|| {
        // `#logs`: wood, stripped logs and the Nether's stems too.
        let logs = crate::datapack::active::builtin_tag("block", "logs").unwrap_or_default();
        StateSet::of(|b| {
            b.is_log() || crate::commands::blocks::state_java_id(b).is_some_and(|id| logs.iter().any(|l| l == id))
        })
    });
    block_or(BlockTag::PreventsNearbyLeafDecay, b, || LOGS.has(b))
}

fn is_leaf(b: Block) -> bool {
    static LEAVES: std::sync::LazyLock<StateSet> = std::sync::LazyLock::new(|| StateSet::of(Block::is_leaves));
    LEAVES.has(b)
}

/// `LeavesBlock.getStateForPlacement`: leaves a player places never decay.
pub fn placed(b: Block) -> Block {
    with_leaf(b, Leaf::Persistent)
}

/// `LeavesBlock.DISTANCE` of a natural leaf, whose neighbours `beside` gives
/// by their offset: its steps from a log through leaves, and [`REACH`] where
/// none is that near, for it doesn't decay.
pub fn natural_distance(beside: &dyn Fn(IVec3) -> Block) -> u8 {
    let (mut seen, mut edge) = (FxHashSet::default(), vec![IVec3::ZERO]);
    seen.insert(IVec3::ZERO);
    for step in 1..REACH {
        let mut next = Vec::new();
        for p in edge.iter().flat_map(|&p| SIDES.map(|d| p + d)) {
            if !seen.insert(p) {
                continue;
            }
            let block = beside(p);
            if prevents_decay(block) {
                return step;
            }
            if is_leaf(block) {
                next.push(p);
            }
        }
        edge = next;
    }
    REACH
}

impl World {
    /// Record the previous route to a log before a temporary air or
    /// barrier cell hides it. Distance checks wait for the final layout.
    pub(super) fn track_lost_leaf_support(&mut self, p: IVec3, old: Block, new: Block) {
        if prevents_decay(old) && !prevents_decay(new) {
            self.leaves.push(p, Change::LogGone);
        } else if is_leaf(old) && !is_leaf(new) && !prevents_decay(new) && leaf(old) != Some(Leaf::CutOff) {
            self.leaves.push(p, Change::LeafGone);
        }
    }

    /// Notes the change at `p` if a leaf's way to a log may lead through it.
    pub(super) fn track_leaves(&mut self, p: IVec3, old: Block, new: Block) {
        if old == new || self.leaves.marking {
            return;
        }
        self.track_lost_leaf_support(p, old, new);
        if is_leaf(new) && leaf(new) == Some(Leaf::CutOff) {
            self.leaves.push(p, Change::Placed);
        } else if is_leaf(new) && self.leaves.growing {
            self.leaves.push(p, Change::Grown);
        } else if (prevents_decay(new) && !prevents_decay(old) || is_leaf(new) && !is_leaf(old))
            && SIDES.iter().any(|&d| self.get_block(p + d).and_then(leaf) == Some(Leaf::CutOff))
        {
            self.leaves.push(p, Change::Placed);
        }
    }

    /// Runs `grow`, which places a tree, and has its leaves looked at.
    pub(super) fn growing_leaves<T>(&mut self, grow: impl FnOnce(&mut Self) -> T) -> T {
        let outer = std::mem::replace(&mut self.leaves.growing, true);
        let out = grow(self);
        self.leaves.growing = outer;
        out
    }

    /// The leaves near the changes made since the last tick, up to
    /// [`BUDGET`] blocks' worth of them.
    pub fn tick_leaves(&mut self) {
        let mut read = 0;
        while read < BUDGET
            && let Some(key) = self.leaves.order.pop_front()
        {
            read += self.settle_leaves(key);
        }
    }

    /// Everything [`World::tick_leaves`] has left, for a save: what waits
    /// isn't stored.
    pub fn finish_leaves(&mut self) {
        while let Some(key) = self.leaves.order.pop_front() {
            self.settle_leaves(key);
        }
    }

    /// The changes whose leaves, or those leaves' logs, may be in `leaving`,
    /// chunks about to unload: what waits doesn't go with them.
    pub(super) fn finish_leaves_in(&mut self, leaving: &FxHashSet<IVec3>) {
        if self.leaves.order.is_empty() {
            return;
        }
        let near = |key: &IVec3| {
            let low = chunk_of((*key << GROUP_BITS) - MARGIN);
            let high = chunk_of((*key << GROUP_BITS) + (1 << GROUP_BITS) - 1 + MARGIN);
            (low.x..=high.x)
                .any(|x| (low.y..=high.y).any(|y| (low.z..=high.z).any(|z| leaving.contains(&IVec3::new(x, y, z)))))
        };
        let (settled, waiting): (Vec<_>, Vec<_>) = self.leaves.order.drain(..).partition(near);
        self.leaves.order = waiting.into();
        for key in settled {
            self.settle_leaves(key);
        }
    }

    /// Decides the leaves round the changes in group `key`. Returns the
    /// blocks' worth of [`BUDGET`] it took.
    fn settle_leaves(&mut self, key: IVec3) -> usize {
        let Some(changes) = self.leaves.groups.remove(&key) else { return 0 };
        let (mut low, mut high) = (changes[0].0, changes[0].0);
        for &(p, _) in &changes {
            (low, high) = (low.min(p), high.max(p));
        }
        let (low, size) = (low - MARGIN, high - low + 2 * MARGIN + 1);
        debug_assert!(size.max_element() as usize <= SIDE);
        let mut cells = std::mem::take(&mut self.leaves.area);
        cells.clear();
        cells.resize((size.x * size.y * size.z) as usize, Cell::default());
        let mut area = Area { low, size, cells, read: 0 };

        let marked = self.cut_off_and_joined(&mut area, &changes);
        for &(p, change) in &changes {
            if matches!(change, Change::LogGone | Change::LeafGone) {
                self.leaves.gone.remove(&p);
            }
        }
        let cost = area.read + area.cells.len() / CLEARED_PER_READ;
        self.leaves.area = area.cells;
        self.leaves.marking = true;
        for (p, kind) in marked {
            if let Some(b) = self.get_block(p).filter(|&b| is_leaf(b)) {
                // `LeavesBlock.tick`: `setBlockAndUpdate`, which an observer sees.
                self.edit_flags(p, with_leaf(b, kind), flags::UPDATE_ALL);
            }
        }
        self.leaves.marking = false;
        cost
    }

    /// The leaves the changes cut off from every log or joined to one.
    fn cut_off_and_joined(&self, area: &mut Area, changes: &[(IVec3, Change)]) -> Vec<(IVec3, Leaf)> {
        // The leaves in question: those a way from a change leads to.
        let mut near: Vec<IVec3> = area.walk(self, changes.iter().map(|c| c.0).collect(), true, |c, step| {
            let new = c.near == 0;
            if new {
                c.near = step;
            }
            new
        });
        for &(p, change) in changes {
            let r = if change == Change::LogGone { LOG_BOX } else { 0 };
            for dy in -r..=r {
                for dz in -r..=r {
                    for dx in -r..=r {
                        let q = p + IVec3::new(dx, dy, dz);
                        let Some(cell) = area.at(self, q) else { continue };
                        if cell.leaf.is_none() {
                            continue;
                        }
                        cell.judged |= matches!(change, Change::LogGone | Change::Grown);
                        if cell.near == 0 {
                            cell.near = REACH;
                            near.push(q);
                        }
                    }
                }
            }
        }
        near.retain(|&p| area.at(self, p).is_some_and(|c| matches!(c.leaf, Some(Leaf::Natural | Leaf::CutOff))));
        if near.is_empty() {
            return Vec::new();
        }
        // Every leaf on a way of six steps from one of them to a log.
        for &p in &near {
            if let Some(cell) = area.at(self, p) {
                cell.seen = 1;
            }
        }
        let mut ways = area.walk(self, near.clone(), true, |c, step| {
            let new = c.seen == 0;
            if new {
                c.seen = step + 1;
            }
            new
        });
        ways.extend_from_slice(&near);
        // Steps from the logs beside those leaves, now and before.
        let (mut now, mut before) = (Vec::new(), Vec::new());
        for p in ways {
            for d in SIDES {
                let q = p + d;
                let Some(cell) = area.at(self, q) else { continue };
                if cell.log {
                    now.push(q);
                }
                if cell.log || cell.gone == Some(true) {
                    before.push(q);
                }
            }
        }
        area.walk(self, now, false, |c, step| {
            let new = c.now == 0;
            if new {
                c.now = step;
            }
            new
        });
        area.walk(self, before, true, |c, step| {
            let new = c.before == 0;
            if new {
                c.before = step;
            }
            new
        });
        near.into_iter()
            .filter_map(|p| {
                let cell = *area.at(self, p)?;
                match cell.leaf? {
                    Leaf::Natural if cell.now == 0 && (cell.judged || cell.before != 0) => Some((p, Leaf::CutOff)),
                    Leaf::CutOff if cell.now != 0 => Some((p, Leaf::Natural)),
                    _ => None,
                }
            })
            .collect()
    }

    /// `LeavesBlock.randomTick`: a cut-off leaf drops what it does when
    /// broken and goes (`removeBlock`: no particles or sound).
    pub(super) fn tick_leaf(&mut self, p: IVec3, b: Block) {
        self.spill_block(p, b);
        self.edit(p, Block::AIR, false);
        self.settle(p);
    }
}

#[cfg(test)]
mod tests;
