//! Java 26.3 block update order: the `CollectingNeighborUpdater` stack,
//! `Level.setBlock` flags and side effects, `LevelTicks` collection, and
//! `ServerLevel` block events. Sources and differences: docs/redstone.md
//! "Update order" and docs/verification/2026-11-23-v0.17-update-order.md.
use std::collections::VecDeque;

use glam::IVec3;
use rustc_hash::{FxHashMap, FxHashSet};

use super::World;
use super::block::Block;
use super::redstone::TickKey;

const DOWN: IVec3 = IVec3::NEG_Y;
const UP: IVec3 = IVec3::Y;
const NORTH: IVec3 = IVec3::NEG_Z;
const SOUTH: IVec3 = IVec3::Z;
const WEST: IVec3 = IVec3::NEG_X;
const EAST: IVec3 = IVec3::X;

/// `NeighborUpdater.UPDATE_ORDER`, used by `Level.updateNeighborsAt`.
pub const UPDATE_ORDER: [IVec3; 6] = [WEST, EAST, DOWN, UP, NORTH, SOUTH];
/// `BlockBehaviour.UPDATE_SHAPE_ORDER`, used by `updateNeighbourShapes`.
pub const UPDATE_SHAPE_ORDER: [IVec3; 6] = [WEST, EAST, NORTH, SOUTH, DOWN, UP];
/// `Direction.values()`.
pub const DIRECTIONS: [IVec3; 6] = [DOWN, UP, NORTH, SOUTH, WEST, EAST];
/// `Direction.Plane.HORIZONTAL`.
pub const HORIZONTAL: [IVec3; 4] = [NORTH, EAST, SOUTH, WEST];
/// `Direction.Plane.VERTICAL`.
pub const VERTICAL: [IVec3; 2] = [UP, DOWN];
/// `MinecraftServer.getMaxChainedNeighborUpdates` (the single-player value
/// and the dedicated server's `max-chained-neighbor-updates` default).
pub const MAX_CHAINED_NEIGHBOR_UPDATES: usize = 1_000_000;
/// `Block.updateOrDestroy` and `BlockStateBase.updateNeighbourShapes`'
/// default `updateLimit`: a chain of shape updates that change states stops
/// this many `setBlock`s deep.
pub const SHAPE_UPDATE_LIMIT: u16 = 512;
/// `ServerLevel.tick`: `blockTicks.tick(time, 65536, ...)`.
pub const MAX_SCHEDULED_TICKS: usize = 65_536;

/// `Block.UPDATE_*` flags as `Level.setBlock` reads them.
pub mod flags {
    pub const UPDATE_NEIGHBORS: u16 = 1;
    pub const UPDATE_CLIENTS: u16 = 2;
    pub const UPDATE_KNOWN_SHAPE: u16 = 16;
    pub const UPDATE_SUPPRESS_DROPS: u16 = 32;
    pub const UPDATE_MOVE_BY_PISTON: u16 = 64;
    pub const UPDATE_SKIP_BLOCK_ENTITY_SIDEEFFECTS: u16 = 256;
    pub const UPDATE_SKIP_ON_PLACE: u16 = 512;
    /// `Block.UPDATE_ALL` (`setBlockAndUpdate`).
    pub const UPDATE_ALL: u16 = UPDATE_NEIGHBORS | UPDATE_CLIENTS;
    /// Strict command and structure writes (818).
    pub const STRICT: u16 = UPDATE_CLIENTS
        | UPDATE_KNOWN_SHAPE
        | UPDATE_SUPPRESS_DROPS
        | UPDATE_SKIP_BLOCK_ENTITY_SIDEEFFECTS
        | UPDATE_SKIP_ON_PLACE;
}

/// `ScheduledTick` priorities (`TickPriority.getValue`).
pub mod priority {
    pub const EXTREMELY_HIGH: i8 = -3;
    pub const VERY_HIGH: i8 = -2;
    pub const HIGH: i8 = -1;
    pub const NORMAL: i8 = 0;
}

/// A queued `CollectingNeighborUpdater.ShapeUpdate` remembers the state
/// that sent it. The same cell may change again before the queue drains.
/// A direct `Block.updateFromNeighbourShapes` reads from the world instead.
#[derive(Clone, Copy, Debug)]
pub(super) struct ShapeUpdate {
    pub toward: IVec3,
    pub neighbor: Option<Block>,
    pub flags: u16,
    pub limit: u16,
}

impl ShapeUpdate {
    pub(super) fn direct(toward: IVec3) -> Self {
        Self { toward, neighbor: None, flags: flags::UPDATE_CLIENTS, limit: SHAPE_UPDATE_LIMIT }
    }
}

/// One `CollectingNeighborUpdater.NeighborUpdates` entry.
#[derive(Clone, Copy, Debug)]
enum Update {
    /// `SimpleNeighborUpdate` / `FullNeighborUpdate`: `neighborChanged` at `pos`.
    Neighbor {
        pos: IVec3,
        changed: Option<Block>,
    },
    /// `MultiNeighborUpdate`: `neighborChanged` around `source` in
    /// `UPDATE_ORDER`, skipping one direction.
    Multi {
        source: IVec3,
        skip: Option<IVec3>,
        idx: u8,
        changed: Option<Block>,
    },
    Shape {
        pos: IVec3,
        update: ShapeUpdate,
    },
}

/// A queued `BlockEventData`: position, block family, and the two
/// integer parameters `triggerEvent` receives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BlockEvent {
    pub pos: IVec3,
    pub block: Block,
    pub a: i32,
    pub b: i32,
}

/// One executed update, recorded only while [`World::trace_redstone`] is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Traced {
    /// `neighborChanged` ran at a position holding this block.
    Neighbor(IVec3, Block),
    /// `updateShape` ran at a position holding this block.
    Shape(IVec3, Block),
    /// A scheduled tick ran at a position holding this block.
    Tick(IVec3, Block),
    /// A block event was triggered at a position holding this block.
    Event(IVec3, Block),
}

#[derive(Default)]
pub(super) struct UpdateOrder {
    stack: Vec<Update>,
    added: Vec<Update>,
    count: usize,
    /// Updates and ticks executed since the counter was last reset.
    pub(super) executed: usize,
    /// Scheduled ticks collected for the current tick, in run order.
    pub(super) collected: Vec<(IVec3, u16)>,
    next: usize,
    /// `LevelTicks.toRunThisTickSet`: collected ticks that have not run yet.
    pub(super) this_tick: FxHashMap<TickKey, u16>,
    pub(super) events: VecDeque<BlockEvent>,
    queued_events: FxHashSet<BlockEvent>,
    pub(super) trace: Option<Vec<Traced>>,
    /// A tick that `track_redstone` removed with its block (the observer's
    /// `affectNeighborsAfterRemoval` reads `hasScheduledTick`).
    pub(super) removed_tick: Option<IVec3>,
    /// The block `neighborChanged` is told about while it runs, for the one
    /// block that asks ([`World::told_by_a_signal_source`]).
    changed: Option<Block>,
    /// The `updateLimit` the next `setBlock` at a cell takes, set by a
    /// shape update's `updateOrDestroy` (`World::set_block_limited`).
    next_limit: Option<(IVec3, u16)>,
}

/// A collected scheduled tick: trigger tick, priority, sub-tick order,
/// position and block family.
pub(super) type DueTick = (u64, i8, u64, IVec3, u16);

/// `Vec3i.hashCode`.
fn java_hash(p: IVec3) -> i32 {
    p.y.wrapping_add(p.z.wrapping_mul(31)).wrapping_mul(31).wrapping_add(p.x)
}

/// Iteration order of a default-capacity `java.util.HashSet` holding `cells`
/// (fewer than 13, so the 16-bucket table never resizes): bucket index of
/// the spread hash, then insertion order within a bucket.
pub fn java_hash_set_order<const N: usize>(cells: [IVec3; N]) -> [IVec3; N] {
    debug_assert!(N <= 12);
    let mut out = cells;
    // A stable sort keeps insertion order within one bucket.
    out.sort_by_key(|&p| java_hash_bucket(p));
    out
}

/// The bucket of `p` in a 16-bucket `java.util.HashMap` or `HashSet` (at
/// most 12 entries): `Vec3i.hashCode` spread by `HashMap.hash`. A stable
/// sort by it, from insertion order, is the iteration order.
pub fn java_hash_bucket(p: IVec3) -> u32 {
    let h = java_hash(p) as u32;
    (h ^ (h >> 16)) & 15
}

/// Java's `Direction.get3DDataValue` for a unit offset.
pub fn java_direction_value(d: IVec3) -> i32 {
    DIRECTIONS.iter().position(|&x| x == d).map_or(-1, |i| i as i32)
}

impl World {
    /// Record every executed update, scheduled tick and block event from now
    /// on (for order fixtures and debugging); `false` stops and clears it.
    pub fn trace_redstone(&mut self, on: bool) {
        self.redstone.order.trace = on.then(Vec::new);
    }

    /// Take the recorded trace, leaving recording on.
    pub fn take_redstone_trace(&mut self) -> Vec<Traced> {
        self.redstone.order.trace.as_mut().map(std::mem::take).unwrap_or_default()
    }

    fn record(&mut self, entry: impl FnOnce(&World) -> Traced) {
        if self.redstone.order.trace.is_some() {
            let traced = entry(self);
            if let Some(trace) = &mut self.redstone.order.trace {
                trace.push(traced);
            }
        }
    }

    /// `CollectingNeighborUpdater.addAndRun`: the outermost call runs the
    /// stack to completion; nested calls join the current layer.
    fn add_and_run(&mut self, update: Update) {
        let order = &mut self.redstone.order;
        let running = order.count > 0;
        let too_many = order.count >= MAX_CHAINED_NEIGHBOR_UPDATES;
        order.count += 1;
        if !too_many {
            if running {
                order.added.push(update);
            } else {
                order.stack.push(update);
            }
        } else if order.count - 1 == MAX_CHAINED_NEIGHBOR_UPDATES {
            log::error!(
                "Too many chained neighbor updates. Skipping the rest. First skipped position: {:?}",
                match update {
                    Update::Neighbor { pos, .. } | Update::Shape { pos, .. } => pos,
                    Update::Multi { source, .. } => source,
                }
            );
        }
        if !running {
            self.run_updates();
        }
    }

    /// `CollectingNeighborUpdater.runUpdates`: depth first, each entry's
    /// later steps waiting until everything it added has run.
    fn run_updates(&mut self) {
        loop {
            let order = &mut self.redstone.order;
            if order.stack.is_empty() && order.added.is_empty() {
                break;
            }
            while let Some(update) = order.added.pop() {
                order.stack.push(update);
            }
            while let Some(top) = self.redstone.order.stack.last_mut() {
                let mut told = None;
                let (step, more) = match top {
                    Update::Neighbor { pos, changed } => {
                        told = *changed;
                        (Some((*pos, None)), false)
                    }
                    Update::Shape { pos, update } => (Some((*pos, Some(*update))), false),
                    Update::Multi { source, skip, idx, changed } => {
                        told = *changed;
                        let d = UPDATE_ORDER[*idx as usize];
                        *idx += 1;
                        if (*idx as usize) < UPDATE_ORDER.len() && Some(UPDATE_ORDER[*idx as usize]) == *skip {
                            *idx += 1;
                        }
                        (Some((*source + d, None)), (*idx as usize) < UPDATE_ORDER.len())
                    }
                };
                if let Some((pos, shape)) = step {
                    self.redstone.order.executed += 1;
                    self.redstone.order.changed = told;
                    match shape {
                        None => self.run_neighbor_changed(pos),
                        Some(update) => self.run_shape_update(pos, update),
                    }
                }
                if !more {
                    self.redstone.order.stack.pop();
                    break;
                }
                if !self.redstone.order.added.is_empty() {
                    break;
                }
            }
        }
        let order = &mut self.redstone.order;
        order.stack.clear();
        order.added.clear();
        order.count = 0;
    }

    fn run_neighbor_changed(&mut self, p: IVec3) {
        let Some(b) = self.get_block(p) else { return };
        self.record(|_| Traced::Neighbor(p, b));
        if b == Block::WATER {
            return self.start_water_column(p);
        }
        if super::frosted_ice::owns(b.0) {
            self.frosted_ice_neighbor_changed(p, self.redstone.order.changed);
            return;
        }
        if crate::mods::content::owns_state(b.0) {
            self.mods.post_own(crate::mods::Event::BlockNeighbour, self.generator.dimension, p, b);
        }
        if !super::redstone::participates(b) {
            return;
        }
        // `NeighborUpdater.executeUpdate` runs in any loaded chunk, ticking
        // or not (R15c, difference 6); the ticks it schedules there wait in
        // `LevelTicks` until the chunk ticks, and an unloaded cell has no
        // block to update.
        self.redstone_update(p);
    }

    fn run_shape_update(&mut self, p: IVec3, update: ShapeUpdate) {
        let Some(b) = self.get_block(p) else { return };
        self.record(|_| Traced::Shape(p, b));
        self.redstone_shape_update(p, b, update);
    }

    /// `Level.setBlock(pos, state, flags, updateLimit)` from a shape update's
    /// `Block.updateOrDestroy`: its own shape updates get `limit - 1`.
    pub(super) fn set_block_limited(&mut self, p: IVec3, block: Block, flags: u16, limit: u16) -> bool {
        self.redstone.order.next_limit = Some((p, limit));
        let changed = self.set_block_flags(p, block, flags);
        if self.redstone.order.next_limit.is_some_and(|(q, _)| q == p) {
            self.redstone.order.next_limit = None;
        }
        changed
    }

    /// Whether a neighbour-update run is in progress (`addAndRun`'s count).
    pub(super) fn redstone_updates_running(&self) -> bool {
        self.redstone.order.count > 0
    }

    /// `Level.updateNeighborsAt`: `neighborChanged` on all six neighbours,
    /// from a redstone component that passes itself (`this`), which is a
    /// signal source in every class that does so. Anything else says which
    /// block it passes with [`World::update_neighbors_from`].
    pub(super) fn update_neighbors_at(&mut self, p: IVec3) {
        self.add_and_run(Update::Multi { source: p, skip: None, idx: 0, changed: None });
    }

    /// [`World::update_neighbors_at`] passing `changed` as Java's caller
    /// does: `Level.setBlock` the block that was there, a piston the block
    /// it moved or broke.
    pub(super) fn update_neighbors_from(&mut self, p: IVec3, changed: Block) {
        self.add_and_run(Update::Multi { source: p, skip: None, idx: 0, changed: Some(changed) });
    }

    /// `Level.updateNeighborsAtExceptFromFacing`.
    pub(super) fn update_neighbors_at_except(&mut self, p: IVec3, skip: IVec3) {
        let idx = (UPDATE_ORDER[0] == skip) as u8;
        self.add_and_run(Update::Multi { source: p, skip: Some(skip), idx, changed: None });
    }

    /// `Level.neighborChanged`: one `neighborChanged` at `p`, from a signal
    /// source as in [`World::update_neighbors_at`].
    pub(super) fn neighbor_changed_at(&mut self, p: IVec3) {
        self.add_and_run(Update::Neighbor { pos: p, changed: None });
    }

    /// [`World::neighbor_changed_at`] passing `changed`.
    pub(super) fn neighbor_changed_from(&mut self, p: IVec3, changed: Block) {
        self.add_and_run(Update::Neighbor { pos: p, changed: Some(changed) });
    }

    /// Whether the `neighborChanged` now running was told about a signal
    /// source (`block.defaultBlockState().isSignalSource()`). Only plain
    /// rails ask, so the block is classified here and not for every update.
    pub(super) fn told_by_a_signal_source(&self) -> bool {
        self.redstone.order.changed.is_none_or(super::redstone_catalogue::is_signal_source)
    }

    /// `Level.neighborShapeChanged`: `updateShape` at `p` because its
    /// neighbour at `p + toward` changed (`updateNeighbourShapes(level,
    /// pos, UPDATE_CLIENTS)`, the full limit).
    pub(super) fn neighbor_shape_changed(&mut self, p: IVec3, toward: IVec3, neighbor: Block) {
        self.neighbor_shape_changed_with(p, toward, neighbor, flags::UPDATE_CLIENTS, SHAPE_UPDATE_LIMIT);
    }

    /// [`World::neighbor_shape_changed`] with the flags and `updateLimit`
    /// of the `setBlock` that sent it.
    fn neighbor_shape_changed_with(&mut self, p: IVec3, toward: IVec3, neighbor: Block, flags: u16, limit: u16) {
        let update = ShapeUpdate { toward, neighbor: Some(neighbor), flags, limit };
        self.add_and_run(Update::Shape { pos: p, update });
    }

    /// `Level.updateNeighbourForOutputSignal`: comparators beside `p`, or
    /// one conductor beyond it, hear about a changed analog output.
    pub(super) fn update_neighbour_for_output_signal(&mut self, p: IVec3) {
        for d in HORIZONTAL {
            let q = p + d;
            let Some(b) = self.get_block(q) else { continue };
            if super::redstone::is_comparator(b) {
                self.neighbor_changed_at(q);
            } else if self.redstone_conductor_at(q, b)
                && self.get_block(q + d).is_some_and(super::redstone::is_comparator)
            {
                self.neighbor_changed_at(q + d);
            }
        }
    }

    /// `Block.updateOrDestroy` flags: `Level.setBlock` for redstone
    /// behaviour that Java ports exactly. `World::edit` is this with
    /// `UPDATE_ALL`.
    pub(crate) fn set_block_flags(&mut self, p: IVec3, block: Block, flags: u16) -> bool {
        let old = self.get_block(p);
        let changed = self.edit_flags(p, block, flags);
        // R4 (BLD-01a): Java's `updateNeighbourShapes` runs every
        // neighbour's `updateShape`, so what a redstone edit leaves
        // unsupported (a hanging sign under a trapdoor that opens, a torch
        // or ladder on it) breaks then, as it does after a player's edit.
        // Only edits that change a face the support rules read get the walk.
        if changed
            && flags & flags::UPDATE_KNOWN_SHAPE == 0
            && let (Some(old), Some(new)) = (old, self.get_block(p))
            && support_changed(old, new)
        {
            self.settle(p);
        }
        changed
    }

    /// The `Level.setBlock` side effects after the cell holds `new`:
    /// `affectNeighborsAfterRemoval`, `onPlace`, neighbour updates, the
    /// comparator output notification and shape updates, in Java's order.
    pub(super) fn redstone_block_changed(&mut self, p: IVec3, old: Block, new: Block, flags: u16) {
        use flags::*;
        let limit = match self.redstone.order.next_limit {
            Some((q, limit)) if q == p => {
                self.redstone.order.next_limit = None;
                limit
            }
            _ => SHAPE_UPDATE_LIMIT,
        };
        let moved = flags & UPDATE_MOVE_BY_PISTON != 0;
        let changed_block = super::redstone::family(old) != super::redstone::family(new);
        if (changed_block || new.is_rail()) && (flags & UPDATE_NEIGHBORS != 0 || moved) {
            self.affect_neighbors_after_removal(p, old, moved);
            // `Containers.updateNeighboursAfterDestroy`: a removed block with
            // an analog output tells comparators beside it and beyond one
            // conductor.
            if changed_block && !moved && super::redstone_catalogue::role(old).analog {
                self.update_neighbour_for_output_signal(p);
            }
        }
        'set: {
            self.redstone.order.removed_tick = None;
            if self.get_block(p) != Some(new) {
                break 'set;
            }
            if flags & UPDATE_SKIP_ON_PLACE == 0 {
                self.redstone_on_place(p, old, new);
            }
            // `Level.setBlock` continues only if `onPlace` left the state alone.
            if self.get_block(p) != Some(new) {
                break 'set;
            }
            if flags & UPDATE_NEIGHBORS != 0 {
                // `updateNeighborsAt(pos, oldState.getBlock())`.
                self.update_neighbors_from(p, old);
                if super::redstone::has_analog_output(new) {
                    self.update_neighbour_for_output_signal(p);
                }
            }
            // `updateFlags & -34`, `updateLimit - 1`: only while the limit lasts.
            if flags & UPDATE_KNOWN_SHAPE == 0 && limit > 0 {
                let shape_flags = flags & !(UPDATE_NEIGHBORS | UPDATE_SUPPRESS_DROPS);
                self.wire_indirect_shapes_with(p, old, shape_flags, limit - 1);
                for d in UPDATE_SHAPE_ORDER {
                    self.neighbor_shape_changed_with(p + d, -d, new, shape_flags, limit - 1);
                }
                self.wire_indirect_shapes_with(p, new, shape_flags, limit - 1);
            }
        }
    }

    /// `RedStoneWireBlock.updateIndirectNeighbourShapes` for `state` at `p`.
    pub(super) fn wire_indirect_shapes(&mut self, p: IVec3, state: Block) {
        self.wire_indirect_shapes_with(p, state, flags::UPDATE_CLIENTS, SHAPE_UPDATE_LIMIT);
    }

    fn wire_indirect_shapes_with(&mut self, p: IVec3, state: Block, flags: u16, limit: u16) {
        if !super::redstone::is_wire(state) {
            return;
        }
        let sides = super::redstone_blocks::connections_with(
            |d| if d == IVec3::ZERO { state } else { self.get_block(p + d).unwrap_or(Block::AIR) },
            |d, b| self.redstone_conductor_at(p + d, b),
        );
        for d in HORIZONTAL {
            let f = super::block::Facing::from_offset(d).expect("horizontal");
            if sides[f as usize] == 0 || self.get_block(p + d).is_some_and(super::redstone::is_wire) {
                continue;
            }
            for q in [p + d + DOWN, p + d + UP] {
                if self.get_block(q).is_some_and(super::redstone::is_wire) {
                    let neighbor = self.get_block(q - d).unwrap_or(Block::AIR);
                    self.neighbor_shape_changed_with(q, -d, neighbor, flags, limit);
                }
            }
        }
    }

    /// `Level.blockEvent` on the server: queue `triggerEvent` for the end
    /// of the tick. An identical queued event is not added twice.
    pub fn queue_block_event(&mut self, pos: IVec3, block: Block, a: i32, b: i32) {
        let event = BlockEvent { pos, block: super::redstone::family(block), a, b };
        if self.redstone.order.queued_events.insert(event) {
            self.redstone.order.events.push_back(event);
        }
    }

    /// Queued block events, in run order.
    pub fn block_events(&self) -> impl Iterator<Item = &BlockEvent> + '_ {
        self.redstone.order.events.iter()
    }

    /// `ServerLevel.runBlockEvents`: drain the queue, events added while it
    /// runs included; events in non-ticking cells wait for a later tick.
    pub fn run_block_events(&mut self) {
        if self.redstone.order.events.is_empty() {
            return;
        }
        let mut waiting = Vec::new();
        while let Some(event) = self.redstone.order.events.pop_front() {
            self.redstone.order.queued_events.remove(&event);
            if !self.is_block_ticking(event.pos) {
                waiting.push(event);
                continue;
            }
            // `doBlockEvent`: only if the block is still the one that queued it.
            if let Some(b) = self.get_block(event.pos)
                && super::redstone::family(b) == event.block
            {
                self.record(|_| Traced::Event(event.pos, b));
                self.redstone.order.executed += 1;
                // Pistons are the only answer, and `world::piston` ports
                // `triggerEvent` with Java's flags and updates: no batch.
                self.trigger_block_event(event);
                self.flush_redstone_changes();
            }
        }
        for event in waiting {
            if self.redstone.order.queued_events.insert(event) {
                self.redstone.order.events.push_back(event);
            }
        }
    }

    /// `BlockBehaviour.triggerEvent` for the queued event's block.
    pub fn trigger_block_event(&mut self, event: BlockEvent) -> bool {
        let Some(b) = self.get_block(event.pos) else { return false };
        if matches!(super::redstone_blocks::component(b), Some(super::redstone_blocks::Component::Piston { .. })) {
            return self.piston_trigger_event(event.pos, b, event.a, event.b);
        }
        false
    }

    /// `LevelTicks.willTickThisTick`.
    pub(super) fn will_tick_this_tick(&self, p: IVec3) -> bool {
        let Some(b) = self.get_block(p) else { return false };
        self.redstone.order.this_tick.get(&TickKey::of(p, b.0)) == Some(&super::redstone::family(b).0)
    }

    pub(super) fn block_events_to_string(&self, entries: &mut Vec<String>) {
        for e in &self.redstone.order.events {
            entries.push(format!("e,{},{},{},{},{},{}", e.pos.x, e.pos.y, e.pos.z, e.block.0, e.a, e.b));
        }
    }

    pub(super) fn load_block_event(&mut self, p: IVec3, values: &[i64]) {
        if let &[block, a, b] = values
            && let (Ok(block), Ok(a), Ok(b)) = (u16::try_from(block), i32::try_from(a), i32::try_from(b))
        {
            let event = BlockEvent { pos: p, block: Block(block), a, b };
            if self.redstone.order.queued_events.insert(event) {
                self.redstone.order.events.push_back(event);
            }
        }
    }

    /// Run the ticks gathered by `collect_scheduled_ticks`.
    pub(super) fn run_collected_ticks(&mut self) {
        self.redstone.order.next = 0;
        while let Some(&(p, family)) = self.redstone.order.collected.get(self.redstone.order.next) {
            self.redstone.order.next += 1;
            self.redstone.order.this_tick.remove(&TickKey::of(p, family));
            self.redstone.order.executed += 1;
            // `ServerLevel.tickBlock`: only if the cell still holds the block.
            if let Some(b) = self.get_block(p)
                && super::redstone::family(b) == Block(family)
            {
                self.record(|_| Traced::Tick(p, b));
                self.redstone_scheduled_tick(p);
                // R15c: what the tick changed tells comparators now.
                self.flush_redstone_changes();
            }
        }
        self.redstone.order.collected.clear();
        self.redstone.order.this_tick.clear();
    }

    /// `LevelTicks.drainContainers`: ticks grouped by chunk column (Java's
    /// `LevelChunkTicks`), each column in `DRAIN_ORDER`, merged by the
    /// `INTRA_TICK_DRAIN_ORDER` (priority, then sub-tick order) of their
    /// heads, until `cap` ticks are collected (`canScheduleMoreTicks`).
    /// `ticks` comes in the global drain order and is left holding the
    /// ticks the cap left scheduled.
    pub(super) fn order_collected(ticks: &mut Vec<DueTick>, out: &mut Vec<(IVec3, u16)>, cap: usize) {
        let start = out.len();
        // Equal trigger ticks: the merge is the intra-tick order itself.
        if ticks.iter().all(|t| t.0 == ticks[0].0) {
            let n = ticks.len().min(cap);
            out.extend(ticks.drain(..n).map(|t| (t.3, t.4)));
            return;
        }
        let column = |p: IVec3| (p.x >> 4, p.z >> 4);
        let mut columns: Vec<VecDeque<DueTick>> = Vec::new();
        let mut index: FxHashMap<(i32, i32), usize> = FxHashMap::default();
        for &t in ticks.iter() {
            let i = *index.entry(column(t.3)).or_insert_with(|| {
                columns.push(VecDeque::new());
                columns.len() - 1
            });
            columns[i].push_back(t);
        }
        ticks.clear();
        let intra = |t: &DueTick| (t.1, t.2);
        let room = |out: &Vec<(IVec3, u16)>| out.len() - start < cap;
        // Containers whose head is next, by intra-tick order of the head.
        let mut queue: Vec<usize> = (0..columns.len()).collect();
        while room(out) {
            queue.retain(|&i| !columns[i].is_empty());
            let Some((at, _)) = queue.iter().enumerate().min_by_key(|&(_, &i)| intra(&columns[i][0])) else {
                break;
            };
            let top = queue.remove(at);
            let first = columns[top].pop_front().expect("non-empty");
            out.push((first.3, first.4));
            let next_best = queue.iter().map(|&i| intra(&columns[i][0])).min();
            while room(out)
                && let Some(head) = columns[top].front()
            {
                if next_best.is_some_and(|n| intra(head) > n) {
                    break;
                }
                out.push((head.3, head.4));
                columns[top].pop_front();
            }
            if !columns[top].is_empty() {
                queue.push(top);
            }
        }
        // What the cap left stays scheduled (`rescheduleLeftoverContainers`).
        for column in columns {
            ticks.extend(column);
        }
    }
}

/// v1.0 Track 3: entry counts for the long-session soak (`crate::soak`).
impl UpdateOrder {
    pub(super) fn soak_counts(&self, out: &mut crate::world::diagnostics::Counts) {
        out.extend([
            ("redstone.order.stack", self.stack.len()),
            ("redstone.order.added", self.added.len()),
            ("redstone.order.collected", self.collected.len()),
            ("redstone.order.this_tick", self.this_tick.len()),
            ("redstone.order.events", self.events.len()),
            ("redstone.order.queued_events", self.queued_events.len()),
            ("redstone.order.trace", self.trace.as_ref().map_or(0, Vec::len)),
        ]);
    }
}

/// Whether a change from `old` to `new` can change what the cell holds up:
/// a face's sturdiness or centre support, opacity or solidity. A wire's
/// power or a lamp's light don't; a trapdoor or door opening does.
fn support_changed(old: Block, new: Block) -> bool {
    use super::mount_states::{face_sturdy, supports_center};
    if old == new {
        return false;
    }
    old.is_opaque() != new.is_opaque()
        || old.is_solid() != new.is_solid()
        || [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z]
            .into_iter()
            .any(|d| face_sturdy(old, d) != face_sturdy(new, d) || supports_center(old, d) != supports_center(new, d))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// R15c (difference 7): `LevelTicks.drainContainers` stops at the cap in
    /// its merged order, so a later column's high-priority tick runs before
    /// an earlier column's second tick, and what is left stays scheduled.
    #[test]
    fn the_tick_cap_applies_in_the_merged_drain_order() {
        let at = |x| IVec3::new(x, 0, 0);
        // The global drain order (trigger tick, priority, sub-tick order).
        let mut ticks: Vec<DueTick> =
            vec![(5, 0, 1, at(0), 1), (5, 0, 2, at(1), 1), (6, -3, 3, at(16), 1), (6, 0, 4, at(2), 1)];
        let mut out = Vec::new();
        World::order_collected(&mut ticks, &mut out, 2);
        assert_eq!(out, vec![(at(16), 1), (at(0), 1)]);
        assert_eq!(ticks, vec![(5, 0, 2, at(1), 1), (6, 0, 4, at(2), 1)]);
        // Without the cap every tick runs in the same merge.
        let mut ticks: Vec<DueTick> =
            vec![(5, 0, 1, at(0), 1), (5, 0, 2, at(1), 1), (6, -3, 3, at(16), 1), (6, 0, 4, at(2), 1)];
        let mut out = Vec::new();
        World::order_collected(&mut ticks, &mut out, MAX_SCHEDULED_TICKS);
        assert_eq!(out.iter().map(|t| t.0.x).collect::<Vec<_>>(), vec![16, 0, 1, 2]);
        assert!(ticks.is_empty());
        // One trigger tick: the cap cuts the intra-tick order.
        let mut ticks: Vec<DueTick> = vec![(5, -1, 1, at(0), 1), (5, 0, 2, at(16), 1), (5, 0, 3, at(1), 1)];
        let mut out = Vec::new();
        World::order_collected(&mut ticks, &mut out, 2);
        assert_eq!(out.len(), 2);
        assert_eq!(ticks, vec![(5, 0, 3, at(1), 1)]);
    }
}
