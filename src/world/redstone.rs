//! Redstone signals, neighbour reactions and scheduled component ticks at 20 Hz.
//! Java's update order lives in `redstone_order`; references and the
//! remaining differences: docs/redstone.md.
use crate::entity::trident::Owner;
use crate::session::events::{Subject, Trigger};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

use glam::IVec3;
use rustc_hash::{FxHashMap, FxHashSet};

use super::World;
use super::block::{Block, Facing, Shaped};
use super::chunk::CHUNK_SIZE_I;
use super::growing_plant::Plant;
use super::nether_biome_blocks::keep_wood;
use super::rails;
use super::redstone_blocks::{self as r, Component, conductor};
use super::redstone_order::{self as order, DIRECTIONS, HORIZONTAL, VERTICAL, flags, priority};
use super::vibration::{EventSource, GameEvent};

mod copied_ticks;
pub(crate) use copied_ticks::CopiedTicks;

/// `block_open` or `block_close` for a door, gate or trapdoor's new state.
fn open_event(open: bool) -> GameEvent {
    if open { GameEvent::BlockOpen } else { GameEvent::BlockClose }
}

/// R4: the Java sound event a door, trapdoor or fence gate `b` plays when
/// it opens (`open`) or closes: its `BlockSetType`'s `doorOpen`,
/// `trapdoorOpen` or its `WoodType`'s `fenceGateOpen` (and the `Close`
/// events). `None` for other blocks.
pub fn door_sound_event(b: Block, open: bool) -> Option<&'static str> {
    let name = b.name();
    let kind = if name.ends_with("trapdoor") {
        1
    } else if name.ends_with("door") {
        0
    } else if name.ends_with("fence gate") {
        2
    } else {
        return None;
    };
    let set = if name.contains("copper") {
        "copper"
    } else if name.contains("iron") {
        "iron"
    } else if name.contains("cherry") {
        "cherry"
    } else if name.contains("bamboo") {
        "bamboo"
    } else if name.contains("crimson") || name.contains("warped") {
        "nether"
    } else {
        "wooden"
    };
    Some(match (kind, set, open) {
        (0, "copper", true) => "block.copper_door.open",
        (0, "copper", false) => "block.copper_door.close",
        (0, "iron", true) => "block.iron_door.open",
        (0, "iron", false) => "block.iron_door.close",
        (0, "cherry", true) => "block.cherry_wood_door.open",
        (0, "cherry", false) => "block.cherry_wood_door.close",
        (0, "bamboo", true) => "block.bamboo_wood_door.open",
        (0, "bamboo", false) => "block.bamboo_wood_door.close",
        (0, "nether", true) => "block.nether_wood_door.open",
        (0, "nether", false) => "block.nether_wood_door.close",
        (0, _, true) => "block.wooden_door.open",
        (0, _, false) => "block.wooden_door.close",
        (1, "copper", true) => "block.copper_trapdoor.open",
        (1, "copper", false) => "block.copper_trapdoor.close",
        (1, "iron", true) => "block.iron_trapdoor.open",
        (1, "iron", false) => "block.iron_trapdoor.close",
        (1, "cherry", true) => "block.cherry_wood_trapdoor.open",
        (1, "cherry", false) => "block.cherry_wood_trapdoor.close",
        (1, "bamboo", true) => "block.bamboo_wood_trapdoor.open",
        (1, "bamboo", false) => "block.bamboo_wood_trapdoor.close",
        (1, "nether", true) => "block.nether_wood_trapdoor.open",
        (1, "nether", false) => "block.nether_wood_trapdoor.close",
        (1, _, true) => "block.wooden_trapdoor.open",
        (1, _, false) => "block.wooden_trapdoor.close",
        (_, "cherry", true) => "block.cherry_wood_fence_gate.open",
        (_, "cherry", false) => "block.cherry_wood_fence_gate.close",
        (_, "bamboo", true) => "block.bamboo_wood_fence_gate.open",
        (_, "bamboo", false) => "block.bamboo_wood_fence_gate.close",
        (_, "nether", true) => "block.nether_wood_fence_gate.open",
        (_, "nether", false) => "block.nether_wood_fence_gate.close",
        (_, _, true) => "block.fence_gate.open",
        (_, _, false) => "block.fence_gate.close",
    })
}

/// The block a scheduled tick is keyed by: the redstone, rail or gadget
/// family, or the plain base block (bells, composters).
pub(super) fn family(b: Block) -> Block {
    if let Some(plant) = Plant::tick_block(b) {
        return plant;
    }
    if b.is_water() {
        return if super::bubble::is_column(b) { super::bubble::UP } else { Block::WATER };
    }
    if let Some(copper) = super::copper::unstaged(b) {
        return copper;
    }
    r::base(b)
        .or_else(|| rails::family(b))
        .or_else(|| {
            (super::gadgets::is_hook(b) || super::gadgets::is_tripwire(b)).then(|| super::gadgets::base(b)).flatten()
        })
        .unwrap_or(b.base())
}

/// Blocks with a redstone `neighborChanged` reaction.
pub(super) fn participates(b: Block) -> bool {
    r::component(b).is_some()
        || b.is_door()
        || b.is_gate()
        || b.is_rail()
        || super::gadgets::participates(b)
        || b == Block::TNT
        || b.base() == Block::BELL
        || super::copper::bulb(b).is_some()
        || super::wood::redstone_participant(b)
        || super::utilities::dripleaf_of(b).is_some()
        || super::crafter::owns(b.0)
        || super::command_block::owns(b.0)
        || b.is_structure_block()
}

pub(super) fn is_wire(b: Block) -> bool {
    matches!(r::component(b), Some(Component::Wire(_)))
}

pub(super) fn is_comparator(b: Block) -> bool {
    matches!(r::component(b), Some(Component::Comparator { .. }))
}

fn is_diode(b: Block) -> bool {
    matches!(r::component(b), Some(Component::Repeater { .. } | Component::Comparator { .. }))
}

/// Java's `hasAnalogOutputSignal`: blocks a comparator reads, a property
/// of the block (the catalogue's `analog` column, compared with Java 26.3's
/// inventory both ways), whatever its block entity holds.
pub(super) fn has_analog_output(b: Block) -> bool {
    super::redstone_catalogue::has_analog_output_signal(b)
}

/// The six sides, in the order signal reads take them (any order gives
/// the same maximum).
const SIDES: [IVec3; 6] = [IVec3::Y, IVec3::NEG_Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];

type ScheduledTick = Reverse<(u64, i8, u64, [i32; 3], u16)>;

/// A growing plant can change from head to body and back before its check
/// runs. Java's LevelTicks keeps both (position, block) ticks, including
/// across saves. Other components retain their existing single cell slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum TickKey {
    Cell(IVec3),
    GrowingPlant(IVec3, u16),
}

impl TickKey {
    pub(super) fn of(p: IVec3, id: u16) -> Self {
        match Plant::tick_block(Block(id)) {
            Some(plant) => Self::GrowingPlant(p, plant.0),
            None => Self::Cell(p),
        }
    }

    fn pos(self) -> IVec3 {
        match self {
            Self::Cell(p) | Self::GrowingPlant(p, _) => p,
        }
    }
}

/// The position index also stores priority so a small /clone never
/// scans the scheduled heap or unloaded chunks to find a matching tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PendingTick {
    due: u64,
    sequence: u64,
    family: u16,
    priority: i8,
}

impl PendingTick {
    fn matches(&self, due: u64, family: u16, sequence: u64) -> bool {
        (self.due, self.family, self.sequence) == (due, family, sequence)
    }
}

/// Older saves sometimes lack the tick that onPlace would have started.
/// Keep repair and the strict-placement exception on the same list.
enum MissingTick {
    After(u64),
    SnifferEgg,
    Frogspawn,
}

fn missing_tick(b: Block) -> Option<MissingTick> {
    if matches!(r::component(b), Some(Component::Observer { on: true, .. })) {
        Some(MissingTick::After(2))
    } else if super::sniffer_egg::owns(b.0) {
        Some(MissingTick::SnifferEgg)
    } else if super::frosted_ice::owns(b.0) || super::composter::level(b) == Some(7) {
        Some(MissingTick::After(20))
    } else if b == super::frog_blocks::FROGSPAWN {
        Some(MissingTick::Frogspawn)
    } else {
        super::lightning::rod(b).filter(|rod| rod.local >= 12).map(|_| MissingTick::After(8))
    }
}

#[derive(Default)]
pub(super) struct RedstoneState {
    pub(super) contacts: FxHashMap<IVec3, super::redstone_contacts::Contacts>,
    /// The boxes falling blocks swept over plates and strings this tick,
    /// from [`World::tick_falling`] to the next contacts.
    pub(super) fell_through: Vec<(glam::DVec3, glam::DVec3)>,
    pub(super) tick: u64,
    sequence: u64,
    /// Components to re-evaluate once: chunk-load refreshes and saved queues.
    updates: VecDeque<IVec3>,
    queued: FxHashSet<IVec3>,
    pending: FxHashMap<TickKey, PendingTick>,
    /// Only cells that would otherwise start a timer during chunk load.
    /// The state id prevents an older level backup silencing another block.
    pub(super) idle: FxHashMap<IVec3, u16>,
    scheduled: BinaryHeap<ScheduledTick>,
    /// Due work in unloaded chunks. Woken only by a chunk load, never retried each tick.
    suspended: FxHashMap<IVec3, Vec<ScheduledTick>>,
    sleeping_updates: FxHashMap<IVec3, Vec<IVec3>>,
    /// Saved notifications whose chunk hasn't loaded yet, with their kind
    /// (`true` for [`World::redstone_changed`]'s).
    sleeping_changes: FxHashMap<IVec3, Vec<(IVec3, bool)>>,
    /// Pack relative scheduled delays while a storage chunk is unloaded.
    unloaded_at: FxHashMap<IVec3, u64>,
    /// Detector-rail comparator output, filled by the minecart tick.
    pub(super) cart_signal: FxHashMap<IVec3, u8>,
    /// Item frame comparator output by the frame's cell and facing, filled
    /// by the entity tick.
    frame_signal: FxHashMap<(IVec3, IVec3), u8>,
    /// `RedstoneTorchBlock.RECENT_TOGGLES`: one list for the level, in
    /// toggle order, pruned from the front as entries pass 60 ticks. A
    /// broken torch's entries stay until they age out, as Java's do.
    toggles: VecDeque<(IVec3, u64)>,
    comparator: FxHashMap<IVec3, u8>,
    /// Tracks powered edges for manually operable doors and gates.
    powered: FxHashSet<IVec3>,
    pub last_updates: usize,
    day_time: f64,
    /// Java's `Level.skyDarken`, shared with spawning.
    sky_darken: u8,
    /// Java's `visual/sun_angle` in degrees.
    sun_angle: f32,
    /// Java's neighbour update stack, tick collection and block events.
    pub(super) order: order::UpdateOrder,
    /// Notifications waiting for their operation to return, in arrival
    /// order, and their kind (`true`: a signal change, which also updates
    /// neighbours; `false`: `setChanged`'s comparator update alone).
    changed: Vec<IVec3>,
    changed_set: FxHashMap<IVec3, bool>,
    /// R15d (AUT-01a): daylight detectors whose tick came due this tick,
    /// for the block-entity phase ([`World::tick_daylight_detectors`]).
    daylight_due: Vec<IVec3>,
}

/// `TargetBlock.getRedstoneStrength` for a hit at `hit` on the face `normal`.
fn target_power(p: IVec3, hit: glam::DVec3, normal: IVec3) -> u8 {
    let local = hit - p.as_dvec3() - glam::DVec3::splat(0.5);
    let distance = if normal.x != 0 {
        local.y.abs().max(local.z.abs())
    } else if normal.y != 0 {
        local.x.abs().max(local.z.abs())
    } else {
        local.x.abs().max(local.y.abs())
    };
    (15.0 * ((0.5 - distance) * 2.0).clamp(0.0, 1.0)).ceil().max(1.0) as u8
}

impl World {
    pub(super) fn park_redstone_update(&mut self, p: IVec3) {
        self.redstone.sleeping_updates.entry(super::chunk::chunk_of(p)).or_default().push(p);
    }

    /// Something at `p` changed its signal outside a ported Java block
    /// behaviour (sensors, lecterns, jukeboxes, tripwire hooks): the block
    /// re-evaluates itself, its neighbours hear `neighborChanged`, the
    /// neighbours of the block it strongly powers too, and comparators read
    /// its output (`updateNeighbourForOutputSignal`). Runs when the change's
    /// operation returns ([`World::flush_redstone_changes`]).
    pub fn redstone_changed(&mut self, p: IVec3) {
        self.queue_change(p, true);
    }

    /// `BlockEntity.setChanged`: a container's contents (or another
    /// comparator reading) changed, so comparators beside it, or beyond one
    /// conductor, check it (`Level.updateNeighbourForOutputSignal`), and
    /// nothing else hears it.
    ///
    /// Callers notify before they finish mutating (`chest_mut` hands out the
    /// contents after notifying), so the notification runs when the
    /// operation that made it returns, inside the same tick: after each
    /// scheduled tick, block event, moving block, hopper, crafter, furnace
    /// or brewing stand, and entity pass. Changes made between ticks (a
    /// player's clicks, Java's packets) run at the start of the next tick,
    /// before the clock advances, as Java handles packets before it.
    pub fn container_changed(&mut self, p: IVec3) {
        self.queue_change(p, false);
    }

    fn queue_change(&mut self, p: IVec3, signal: bool) {
        match self.redstone.changed_set.entry(p) {
            std::collections::hash_map::Entry::Occupied(mut e) => *e.get_mut() |= signal,
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(signal);
                self.redstone.changed.push(p);
            }
        }
    }

    /// Run the waiting notifications now, unless an update run is in
    /// progress (its own end runs them). For the end of each operation
    /// that changes containers or signals inside a tick.
    pub(crate) fn flush_redstone_changes(&mut self) {
        if !self.redstone.changed.is_empty() && !self.redstone_updates_running() {
            self.drain_redstone_changes();
        }
    }

    /// Run the waiting notifications, in order.
    pub(super) fn drain_redstone_changes(&mut self) {
        while !self.redstone.changed.is_empty() {
            let changed = std::mem::take(&mut self.redstone.changed);
            let kinds = std::mem::take(&mut self.redstone.changed_set);
            for &p in &changed {
                if kinds.get(&p).copied().unwrap_or(true) {
                    self.neighbor_changed_at(p);
                    self.update_neighbors_at(p);
                }
                self.update_neighbour_for_output_signal(p);
            }
        }
    }

    pub(super) fn tick_intentionally_idle(&self, p: IVec3, b: Block) -> bool {
        self.redstone.idle.get(&p) == Some(&b.0)
    }

    pub(super) fn remember_idle_tick(&mut self, p: IVec3, b: Block) {
        self.redstone.idle.insert(p, b.0);
    }

    pub(super) fn forget_idle_tick(&mut self, p: IVec3) {
        self.redstone.idle.remove(&p);
    }

    pub(super) fn track_redstone(&mut self, p: IVec3, old: Block, new: Block, on_place: bool) {
        if old == new {
            return;
        }
        self.forget_idle_tick(p);
        if !on_place && new != Block::BARRIER && new != Block::AIR {
            let idle = if new.fire_age().is_some() {
                !self.fire.pending.contains_key(&p)
            } else {
                missing_tick(new).is_some() && !self.redstone_tick_scheduled(p)
            };
            if idle {
                self.remember_idle_tick(p, new);
            }
        }
        if family(old) != family(new) {
            // v1.10 Track 5: a tick scheduled for a block that isn't there
            // yet (brittle ice's cooldown left in the cell it broke from)
            // waits for it, as Java's `LevelTicks` keeps any (pos, block).
            if self.redstone.pending.get(&TickKey::Cell(p)).is_some_and(|t| t.family == family(new).0) {
                self.redstone.order.removed_tick = None;
                return;
            }
            // The observer's `affectNeighborsAfterRemoval` asks whether a tick was pending.
            self.redstone.order.removed_tick = self.redstone.pending.remove(&TickKey::Cell(p)).map(|_| p);
            self.redstone.comparator.remove(&p);
            self.redstone.powered.remove(&p);
        }
    }

    pub(super) fn load_redstone_chunk(&mut self, c: IVec3) {
        if let Some(at) = self.redstone.unloaded_at.remove(&c) {
            let elapsed = self.redstone.tick.saturating_sub(at);
            let mut scheduled = std::mem::take(&mut self.redstone.scheduled).into_vec();
            for Reverse((due, _, seq, xyz, family)) in &mut scheduled {
                let p = IVec3::from_array(*xyz);
                let key = TickKey::of(p, *family);
                if super::chunk::chunk_of(p) == c
                    && let Some(tick) = self.redstone.pending.get_mut(&key).filter(|t| t.matches(*due, *family, *seq))
                {
                    *due = due.saturating_add(elapsed);
                    tick.due = *due;
                }
            }
            self.redstone.scheduled = scheduled.into();
            if let Some(ticks) = self.redstone.suspended.get_mut(&c) {
                for Reverse((due, _, seq, xyz, family)) in ticks {
                    let key = TickKey::of(IVec3::from_array(*xyz), *family);
                    if let Some(tick) = self.redstone.pending.get_mut(&key).filter(|t| t.matches(*due, *family, *seq)) {
                        *due = due.saturating_add(elapsed);
                        tick.due = *due;
                    }
                }
            }
        }
        if let Some(updates) = self.redstone.sleeping_updates.remove(&c) {
            self.redstone.updates.extend(updates);
        }
        for (p, signal) in self.redstone.sleeping_changes.remove(&c).unwrap_or_default() {
            self.queue_change(p, signal);
        }
        if let Some(ticks) = self.redstone.suspended.remove(&c) {
            self.redstone.scheduled.extend(ticks);
        }
        // Modified chunks restore the block-entity-like state below.
        let Some(slot) = self.chunks.get(&c) else { return };
        if !slot.modified {
            return;
        }
        let data = slot.data.clone();
        let mut i = 0;
        data.for_each_block(|b| {
            let local =
                IVec3::new(i % CHUNK_SIZE_I, i / (CHUNK_SIZE_I * CHUNK_SIZE_I), i / CHUNK_SIZE_I % CHUNK_SIZE_I);
            let p = c * CHUNK_SIZE_I + local;
            // Lightning attraction is independent of the powered timer.
            if super::lightning::rod(b).is_some() {
                self.track_lightning_rod(p, Block::AIR, b, false);
            }
            if let Some(repair) = missing_tick(b)
                && !self.redstone.pending.contains_key(&TickKey::Cell(p))
                && !self.tick_intentionally_idle(p, b)
            {
                match repair {
                    MissingTick::After(delay) => self.schedule_redstone(p, delay, priority::NORMAL),
                    MissingTick::SnifferEgg => {
                        self.schedule_sniffer_egg(p);
                    }
                    MissingTick::Frogspawn => {
                        let delay = super::frog_blocks::HATCH_MIN
                            + self.roll() % (super::frog_blocks::HATCH_MAX - super::frog_blocks::HATCH_MIN);
                        self.schedule_redstone(p, delay, priority::NORMAL);
                    }
                }
            }
            i += 1;
        });
    }

    pub(super) fn schedule_redstone(&mut self, p: IVec3, delay: u64, priority: i8) {
        let Some(b) = self.get_block(p) else { return };
        self.schedule_redstone_for(p, b, delay, priority);
    }

    /// `scheduleTick(pos, block, delay)` for `block`, which need not be the
    /// block now at `p` (the tick runs only if it is by then).
    pub(super) fn schedule_redstone_for(&mut self, p: IVec3, block: Block, delay: u64, priority: i8) {
        let key = TickKey::of(p, block.0);
        if self.redstone.pending.contains_key(&key) || self.get_block(p).is_none() {
            return;
        }
        let b = family(block);
        self.forget_idle_tick(p);
        self.redstone.sequence += 1;
        let sequence = self.redstone.sequence;
        let due = self.redstone.tick + delay;
        self.redstone.pending.insert(key, PendingTick { due, family: b.0, sequence, priority });
        self.redstone.scheduled.push(Reverse((due, priority, sequence, p.to_array(), b.0)));
    }

    /// Signal leaving `p` toward its neighbour at `p + direction`.
    /// Strong output energizes a conductor; weak output activates devices only.
    fn emitted_signal(&self, p: IVec3, direction: IVec3, strong: bool, wires: bool) -> u8 {
        let Some(b) = self.get_block(p) else { return 0 };
        if let Some(power) = self.sculk_signal(p, b, direction, strong) {
            return power;
        }
        if let Some(power) = Self::lectern_signal(b, direction, strong) {
            return power;
        }
        // `JukeboxBlock`: a weak 15 to every side while a song plays.
        if super::jukebox::is_jukebox(b) {
            return if strong { 0 } else { self.jukebox_signal(p) };
        }
        if let Some(power) = super::lightning::rod_signal(b, direction, strong) {
            return power;
        }
        if let Some(power) = self.trapped_signal(p, b, direction, strong) {
            return power;
        }
        if rails::is_powered(b) && rails::kind(b) == Some(rails::RailKind::Detector) {
            return if !strong || direction == IVec3::NEG_Y { 15 } else { 0 };
        }
        if let Some((facing, _, on)) = super::gadgets::hook_state(b) {
            return if on && (!strong || direction == facing.opposite().offset()) { 15 } else { 0 };
        }
        match r::component(b) {
            Some(Component::Plate { power, .. }) => {
                if !strong || direction == IVec3::NEG_Y {
                    power
                } else {
                    0
                }
            }
            Some(Component::Daylight { power, .. } | Component::Target(power)) => {
                if strong {
                    0
                } else {
                    power
                }
            }
            Some(Component::Source) => {
                if strong {
                    0
                } else {
                    15
                }
            }
            Some(Component::Lever { mount, on } | Component::Button { mount, on, .. }) => {
                if on && (!strong || direction == r::support(mount)) { 15 } else { 0 }
            }
            Some(Component::Torch { mount, lit }) => {
                if lit && direction != r::support(mount) && (!strong || direction == IVec3::Y) { 15 } else { 0 }
            }
            Some(Component::Wire(power)) if wires => {
                if direction == IVec3::NEG_Y
                    || (Facing::from_offset(direction).is_some_and(|f| self.wire_connections(p)[f as usize] != 0))
                {
                    power
                } else {
                    0
                }
            }
            Some(Component::Observer { facing, on }) => {
                if on && direction == -r::direction(facing) {
                    15
                } else {
                    0
                }
            }
            Some(Component::Repeater { facing, on, .. }) => {
                if on && direction == facing.offset() {
                    15
                } else {
                    0
                }
            }
            Some(Component::Comparator { facing, .. }) if direction == facing.offset() => {
                self.redstone.comparator.get(&p).copied().unwrap_or(0)
            }
            _ => 0,
        }
    }

    /// ShulkerBoxBlock.getShape uses the block entity's current progress:
    /// a raised lid extends beyond the unit cube, so it no longer conducts.
    #[inline]
    pub(crate) fn redstone_conductor_at(&self, p: IVec3, b: Block) -> bool {
        conductor(b) && (!super::shulker_box::owns(b.0) || self.shulker_lid(p, 1.0) == 0.0)
    }

    #[inline]
    pub(super) fn conducts(&self, p: IVec3) -> bool {
        self.get_block(p).is_some_and(|b| self.redstone_conductor_at(p, b))
    }

    pub(super) fn signal_from(&self, p: IVec3, toward: IVec3, wires: bool) -> u8 {
        let direct = self.emitted_signal(p, toward, false, wires);
        if !self.conducts(p) {
            return direct;
        }
        SIDES.into_iter().map(|d| self.emitted_signal(p + d, -d, true, wires)).max().unwrap_or(0).max(direct)
    }

    fn best_signal(&self, p: IVec3, wires: bool) -> u8 {
        SIDES.into_iter().map(|d| self.signal_from(p + d, -d, wires)).max().unwrap_or(0)
    }

    pub fn redstone_power(&self, p: IVec3) -> u8 {
        self.best_signal(p, true)
    }

    /// 0 absent, 1 flat connection, 2 wire climbing a solid side.
    /// Java completes isolated/single-ended wires to crosses/straight lines.
    pub fn wire_connections(&self, p: IVec3) -> [u8; 4] {
        r::connections_with(
            |d| self.get_block(p + d).unwrap_or(Block::AIR),
            |d, b| self.redstone_conductor_at(p + d, b),
        )
    }

    fn wire_target(&self, p: IVec3) -> u8 {
        let external = self.best_signal(p, false);
        if external == 15 {
            return 15;
        }
        let mut adjacent = 0;
        for f in Facing::ALL {
            let q = p + f.offset();
            let step = if self.conducts(q) {
                if self.conducts(p + IVec3::Y) { None } else { Some(q + IVec3::Y) }
            } else {
                Some(q - IVec3::Y)
            };
            for at in std::iter::once(q).chain(step) {
                if let Some(Component::Wire(power)) = self.get_block(at).and_then(r::component) {
                    adjacent = adjacent.max(power);
                }
            }
        }
        external.max(adjacent.saturating_sub(1))
    }

    fn diode_input(&self, p: IVec3, facing: Facing) -> u8 {
        let q = p - facing.offset();
        self.signal_from(q, facing.offset(), true).max(match self.get_block(q).and_then(r::component) {
            Some(Component::Wire(power)) => power,
            _ => 0,
        })
    }

    fn diode_side(&self, p: IVec3, facing: Facing, repeaters_only: bool) -> u8 {
        let side = facing.clockwise().offset();
        [side, -side]
            .into_iter()
            .map(|d| {
                // `SignalGetter.getControlInputSignal`: diodes only for a
                // repeater; otherwise a redstone block gives 15, wire its
                // power, and other sources their direct signal.
                let q = p + d;
                match self.get_block(q).and_then(r::component) {
                    Some(Component::Repeater { .. } | Component::Comparator { .. }) => {
                        self.emitted_signal(q, -d, true, true)
                    }
                    _ if repeaters_only => 0,
                    Some(Component::Source) => 15,
                    Some(Component::Wire(power)) => power,
                    _ => self.emitted_signal(q, -d, true, true),
                }
            })
            .max()
            .unwrap_or(0)
    }

    /// v1.0 second gap round R15: `RepeaterBlock.getStateForPlacement`: a
    /// repeater placed at `p` takes `LOCKED` from its sides; any other
    /// block is unchanged.
    pub fn placed_repeater(&self, p: IVec3, b: Block) -> Block {
        match r::component(b) {
            Some(Component::Repeater { facing, .. }) => r::with_lock(b, self.diode_side(p, facing, true) > 0),
            _ => b,
        }
    }

    /// `RedstoneTorchBlock.isToggledTooFrequently`: records a toggle at `p`
    /// when `add`, then whether the level's list holds eight at `p`.
    fn torch_toggled_too_often(&mut self, p: IVec3, add: bool) -> bool {
        if add {
            self.redstone.toggles.push_back((p, self.redstone.tick));
        }
        self.redstone.toggles.iter().filter(|&&(q, _)| q == p).take(8).count() >= 8
    }

    pub fn repeater_locked(&self, p: IVec3) -> bool {
        matches!(self.get_block(p).and_then(r::component), Some(Component::Repeater { facing, .. }) if self.diode_side(p, facing, true) > 0)
    }

    /// `ComparatorBlock.calculateOutputSignal`.
    fn comparator_target(&mut self, p: IVec3, facing: Facing, subtract: bool) -> u8 {
        let input = self.comparator_input(p, facing);
        let side = self.diode_side(p, facing, false);
        if subtract {
            input.saturating_sub(side)
        } else if input >= side {
            input
        } else {
            0
        }
    }

    /// `ComparatorBlock.shouldTurnOn`.
    fn comparator_turns_on(&mut self, p: IVec3, facing: Facing, subtract: bool) -> bool {
        let input = self.comparator_input(p, facing);
        let side = self.diode_side(p, facing, false);
        input > 0 && (input > side || (input == side && !subtract))
    }

    /// `ComparatorBlock.getInputSignal`.
    fn comparator_input(&mut self, p: IVec3, facing: Facing) -> u8 {
        let mut input = self.diode_input(p, facing);
        let rear = p - facing.offset();
        // `hasAnalogOutputSignal` decides; `getAnalogOutputSignal` reads it
        // (shelves and chiseled bookshelves by side, `world::wood`), 0 when
        // its block entity holds nothing to read.
        let signal = |world: &mut Self, q: IVec3| {
            let b = world.get_block(q)?;
            has_analog_output(b).then(|| {
                world.wood_comparator_signal(q, facing.offset()).or_else(|| world.container_signal(q)).unwrap_or(0)
            })
        };
        if let Some(value) = signal(self, rear) {
            input = value;
        } else if input < 15 && self.conducts(rear) {
            // `ComparatorBlock.getInputSignal`: through a conductor, the larger
            // of the block behind it and an item frame hung on its far side.
            let far = rear - facing.offset();
            let block = signal(self, far);
            let frame = self.redstone.frame_signal.get(&(far, -facing.offset())).copied();
            if let Some(value) = block.max(frame) {
                input = value;
            }
        }
        input
    }

    /// Refresh comparator readings, waking the circuit only when contents or occupancy change.
    pub fn refresh_cart_signals(&mut self, signals: impl IntoIterator<Item = (IVec3, u8)>) {
        let previous = std::mem::take(&mut self.redstone.cart_signal);
        let mut next = FxHashMap::default();
        for (p, signal) in signals {
            next.entry(p).or_insert(signal);
        }
        // `DetectorRailBlock.checkPressed`: `updateNeighbourForOutputSignal`.
        for (&p, &signal) in &next {
            if previous.get(&p) != Some(&signal) {
                self.container_changed(p);
            }
        }
        for p in previous.keys() {
            if !next.contains_key(p) {
                self.container_changed(*p);
            }
        }
        self.redstone.cart_signal = next;
    }

    /// Refresh item frame readings (`ItemFrame.getAnalogOutput`, keyed by
    /// the frame's cell and facing), waking comparators only on a change.
    pub fn refresh_frame_signals(&mut self, signals: impl IntoIterator<Item = ((IVec3, IVec3), u8)>) {
        let next: FxHashMap<(IVec3, IVec3), u8> = signals.into_iter().collect();
        if next == self.redstone.frame_signal {
            return;
        }
        let previous = std::mem::replace(&mut self.redstone.frame_signal, next);
        let changed: Vec<IVec3> = previous
            .iter()
            .filter(|&(k, v)| self.redstone.frame_signal.get(k) != Some(v))
            .chain(self.redstone.frame_signal.iter().filter(|&(k, v)| previous.get(k) != Some(v)))
            .map(|(&(cell, _), _)| cell)
            .collect();
        // `ItemFrame`: `updateNeighbourForOutputSignal(pos)`.
        for cell in changed {
            self.container_changed(cell);
        }
    }

    pub fn container_signal(&mut self, p: IVec3) -> Option<u8> {
        if let Some(signal) = self.get_block(p).and_then(|b| self.sculk_comparator(p, b)) {
            return Some(signal);
        }
        if self.get_block(p).is_some_and(super::jukebox::is_jukebox) {
            return Some(self.jukebox_comparator(p));
        }
        if let Some(signal) = self.lectern_comparator(p) {
            return Some(signal);
        }
        if self.get_block(p).is_some_and(|b| super::creaking::heart(b).is_some()) {
            return Some(self.creaking_hearts.get(&p.to_array()).map_or(0, |h| h.signal));
        }
        if let Some((_, _, honey)) = self.get_block(p).and_then(super::bees::hive) {
            return Some(honey);
        }
        // Comparators read nothing from an ender chest (no `hasAnalogOutputSignal`).
        if self.get_block(p).is_some_and(|b| super::utilities::ender_chest_of(b).is_some()) {
            return None;
        }
        if let Some(b) = self.get_block(p)
            && rails::kind(b) == Some(rails::RailKind::Detector)
        {
            return Some(if rails::is_powered(b) {
                self.redstone.cart_signal.get(&p).copied().unwrap_or(0)
            } else {
                0
            });
        }
        if let Some(level) = self.get_block(p).and_then(super::composter::level) {
            return Some(level);
        }
        if let Some(signal) = self.get_block(p).and_then(super::copper_golem_statue::comparator_output) {
            return Some(signal);
        }
        if let Some(signal) = self.get_block(p).and_then(super::copper::bulb_signal) {
            return Some(signal);
        }
        // v0.17 Track C1: `CrafterBlockEntity.getRedstoneSignal`.
        if let Some(signal) = self.crafter_signal(p) {
            return Some(signal);
        }
        // v1.5 Track 4: `CommandBlock.getAnalogOutputSignal`.
        if let Some(signal) = self.command_block_signal(p) {
            return Some(signal);
        }
        // v0.17 Track E2: the state-only analog outputs (Java 26.3
        // `getAnalogOutputSignal` of each block; `redstone_components.json`).
        if let Some(signal) = self.get_block(p).and_then(super::redstone_catalogue::state_analog_output) {
            return Some(signal);
        }
        fn strength(slots: impl Iterator<Item = Option<crate::inventory::Stack>>, count: usize) -> u8 {
            let mut fullness = 0.0f32;
            for stack in slots.flatten() {
                fullness += stack.count as f32 / stack.max() as f32;
            }
            ((fullness / count as f32 * 14.0).floor() as u8).min(14) + u8::from(fullness > 0.0)
        }
        if self.chests.contains_key(&p) {
            // `ChestBlock.getAnalogOutputSignal` reads no container when blocked.
            if self.get_block(p).and_then(super::double_chest::state).is_some() && !self.chest_opens(p) {
                return Some(0);
            }
            // AbstractContainerMenu reads every slot, in right/left order.
            // Only reach the slots after the blocked check, once per half.
            let count = self.block_container_slots(p);
            let (first, second) = self.chest_halves(p);
            self.read_chest(first);
            if let Some(q) = second {
                self.read_chest(q);
            }
            let slots = [Some(first), second]
                .into_iter()
                .flatten()
                .filter_map(|q| self.chests.get(&q))
                .flat_map(|c| c.slots.iter().copied())
                .take(count);
            return Some(strength(slots, count));
        }
        if let Some(f) = self.furnace(p) {
            return Some(strength([f.input, f.fuel, f.output].into_iter(), 3));
        }
        if let Some(b) = self.brewing_stand(p) {
            return Some(strength(b.bottles.into_iter().chain([b.ingredient, b.fuel]), 5));
        }
        // `DecoratedPotBlock`: its one-slot container's fullness.
        if self.get_block(p).is_some_and(|b| super::utilities::decorated_pot_of(b).is_some()) {
            return Some(strength(std::iter::once(self.decorated_pot_item(p)), 1));
        }
        None
    }

    pub(super) fn redstone_update(&mut self, p: IVec3) {
        let Some(b) = self.get_block(p) else { return };
        if b.is_rail() {
            return self.rail_update(p, b, false);
        }
        if super::gadgets::is_note(b) {
            return self.note_neighbour(p, b);
        }
        // v0.16 Track C: piglin and dragon heads follow the signal.
        if let Some(s) = super::skulls::decode(b) {
            return self.skull_neighbour(p, s);
        }
        // R15d: tripwire hooks and strings have no `neighborChanged`; a
        // hook's support is its `updateShape` (`redstone_shape_update`).
        if super::gadgets::is_hook(b) || super::gadgets::is_tripwire(b) {
            return;
        }
        if super::copper::bulb(b).is_some() {
            return self.copper_bulb_update(p, b);
        }
        // v0.17 Track C1: `CrafterBlock.neighborChanged`.
        if super::crafter::owns(b.0) {
            return self.crafter_update(p, b);
        }
        // v1.5 Track 4: `CommandBlock.neighborChanged`.
        if super::command_block::owns(b.0) {
            return self.command_block_neighbor_changed(p);
        }
        if b.is_structure_block() {
            return self.structure_neighbor_changed(p);
        }
        if super::utilities::dripleaf_of(b).is_some() {
            return self.dripleaf_neighbor_changed(p);
        }
        if b.base() == Block::BELL {
            let powered = self.redstone_power(p) > 0;
            let was = self.redstone.powered.contains(&p);
            if powered {
                self.redstone.powered.insert(p);
            } else {
                self.redstone.powered.remove(&p);
            }
            if powered && !was {
                self.ring_bell(p);
            }
            return;
        }
        // `DiodeBlock.neighborChanged`: an unsupported diode drops and
        // notifies all its neighbours' neighbours.
        if is_diode(b) && self.redstone_floor_support(p, b) == Some(false) {
            self.spill_block(p, b);
            self.set_block_flags(p, Block::AIR, flags::UPDATE_ALL);
            for d in DIRECTIONS {
                self.update_neighbors_at(p + d);
            }
            return;
        }
        match r::component(b) {
            Some(
                Component::Piston { .. }
                | Component::Observer { .. }
                | Component::Dispenser { .. }
                | Component::Hopper { .. },
            ) => self.automation_update(p, b),
            Some(Component::Wire(_)) => {
                // `RedStoneWireBlock.neighborChanged`: survive or drop.
                if self.redstone_floor_support(p, b) == Some(false) {
                    self.spill_block(p, b);
                    self.set_block_flags(p, Block::AIR, flags::UPDATE_ALL);
                } else {
                    self.wire_update_power(p, b);
                }
            }
            Some(Component::Torch { mount, lit }) => {
                if lit == (self.signal_from(p + r::support(mount), -r::support(mount), true) > 0)
                    && !self.will_tick_this_tick(p)
                {
                    self.schedule_redstone(p, 2, priority::NORMAL);
                }
            }
            Some(Component::Repeater { facing, delay, on }) => {
                // `DiodeBlock.checkTickOnNeighbor`.
                if !self.repeater_locked(p) && on != (self.diode_input(p, facing) > 0) && !self.will_tick_this_tick(p) {
                    let priority = if self.diode_prioritized(p, facing) {
                        priority::EXTREMELY_HIGH
                    } else if on {
                        priority::VERY_HIGH
                    } else {
                        priority::HIGH
                    };
                    self.schedule_redstone(p, delay as u64 * 2, priority);
                }
            }
            Some(Component::Comparator { facing, subtract, on }) => {
                // `ComparatorBlock.checkTickOnNeighbor`.
                if !self.will_tick_this_tick(p) {
                    let output = self.comparator_target(p, facing, subtract);
                    let stored = self.redstone.comparator.get(&p).copied().unwrap_or(0);
                    if output != stored || on != self.comparator_turns_on(p, facing, subtract) {
                        let priority =
                            if self.diode_prioritized(p, facing) { priority::HIGH } else { priority::NORMAL };
                        self.schedule_redstone(p, 2, priority);
                    }
                }
            }
            // Java's detector has no `neighborChanged`: its ticker always
            // runs. One without a tick (an older save) starts it.
            Some(Component::Daylight { .. }) => {
                if !self.redstone.pending.contains_key(&TickKey::Cell(p)) {
                    self.schedule_daylight(p);
                }
            }
            Some(Component::Plate { kind, power }) if power > 0 => {
                self.schedule_redstone(p, if kind < 2 { 20 } else { 10 }, 0);
            }
            Some(Component::IronDoor { .. } | Component::Trapdoor { .. }) => {
                self.redstone_open(p, b);
            }
            Some(Component::Lamp(on)) => {
                // `RedstoneLampBlock.neighborChanged`.
                let powered = self.redstone_power(p) > 0;
                if !on && powered {
                    self.set_block_flags(p, Block(1211), flags::UPDATE_CLIENTS);
                } else if on && !powered {
                    self.schedule_redstone(p, 4, priority::NORMAL);
                }
            }
            _ if b.is_door() || b.is_gate() => {
                let lower = if b.is_door_upper() { p - IVec3::Y } else { p };
                let powered =
                    self.redstone_power(lower) > 0 || (b.is_door() && self.redstone_power(lower + IVec3::Y) > 0);
                let was = self.redstone.powered.contains(&lower);
                if was != powered {
                    if powered {
                        self.redstone.powered.insert(lower);
                    } else {
                        self.redstone.powered.remove(&lower);
                    }
                    if let Some(block) = self.get_block(lower) {
                        let state = match block.shaped() {
                            Some(Shaped::Door { facing, open, .. } | Shaped::Gate { facing, open }) => {
                                Some((facing, open))
                            }
                            _ => None,
                        };
                        // `DoorBlock`/`FenceGateBlock.neighborChanged` set with
                        // `UPDATE_CLIENTS`; the other half follows its shape update.
                        if let Some((facing, open)) = state
                            && open != powered
                        {
                            self.set_block_flags(lower, block.toggled(facing), flags::UPDATE_CLIENTS);
                            if b.is_door()
                                && let Some(upper) = self.get_block(lower + IVec3::Y).filter(|b| b.is_door_upper())
                            {
                                self.set_block_flags(lower + IVec3::Y, upper.toggled(facing), flags::UPDATE_CLIENTS);
                            }
                            // `DoorBlock` / `FenceGateBlock.neighborChanged`.
                            self.emit_block_event(lower, open_event(powered), EventSource::NONE, None);
                            self.push_door_sound(lower, powered);
                        }
                    }
                }
            }
            _ if super::wood::redstone_participant(b) => self.shelf_power(p),
            _ if b == Block::TNT && self.rules.tnt_explodes && self.redstone_power(p) > 0 => {
                self.edit(p, Block::AIR, false);
                self.primed_tnt.push((p, false));
                // `TntBlock.prime` with no igniter.
                self.emit_block_event(p, GameEvent::PrimeFuse, EventSource::NONE, None);
            }
            _ => {}
        }
    }

    /// A scheduled tick. Each runs as Java's does, every update it causes a
    /// complete run (R15d: tripwire hooks and strings too, now that
    /// `calculateState` is ported).
    pub(super) fn redstone_scheduled_tick(&mut self, p: IVec3) {
        let Some(b) = self.get_block(p) else { return };
        self.scheduled_tick_dispatch(p, b);
    }

    /// `LevelTicks.hasScheduledTick(pos, block)`: a tick of the block now
    /// at `p` is waiting.
    pub(super) fn redstone_tick_scheduled(&self, p: IVec3) -> bool {
        let Some(b) = self.get_block(p).map(family) else { return false };
        self.redstone.pending.get(&TickKey::of(p, b.0)).is_some_and(|t| t.family == b.0)
    }

    fn scheduled_tick_dispatch(&mut self, p: IVec3, b: Block) {
        if b.is_water() {
            return self.update_column(p);
        }
        if self.sculk_scheduled_tick(p, b) {
            return;
        }
        if super::sniffer_egg::owns(b.0) {
            return self.hatch_sniffer_egg(p);
        }
        // v0.17 Track C1: `CrafterBlock.tick` crafts.
        if super::crafter::owns(b.0) {
            return self.crafter_tick(p, b);
        }
        // v1.5 Track 4: `CommandBlock.tick`, run by the command pass.
        if let Some(state) = super::command_block::decode(b) {
            return self.command_block_scheduled_tick(p, state.kind);
        }
        if self.end_lectern_pulse(p) {
            return;
        }
        if super::frosted_ice::owns(b.0) {
            return self.frosted_ice_tick(p);
        }
        if super::dried_ghast::owns(b.0) {
            return self.dried_ghast_tick(p);
        }
        if super::end_blocks::is_chorus(b) {
            return self.chorus_tick(p);
        }
        if super::archaeology::owns(b.0) {
            return self.archaeology_tick(p);
        }
        if b.has_gravity() {
            return self.hanging_tick(p);
        }
        if super::lightning::rod(b).is_some() {
            return self.reset_lightning_rod(p, b);
        }
        if b == super::frog_blocks::FROGSPAWN {
            return self.hatch_frogspawn(p);
        }
        if matches!(b, super::eyeblossom::OPEN | super::eyeblossom::CLOSED) {
            // R16b: a scheduled tick's change plays the short one.
            if self.tick_eyeblossom(p, b) {
                let cue = if b == super::eyeblossom::CLOSED {
                    crate::event_cues::Cue::EyeblossomOpen
                } else {
                    crate::event_cues::Cue::EyeblossomClose
                };
                self.cue_sound(p.as_dvec3() + glam::DVec3::splat(0.5), cue);
            }
            return;
        }
        if super::scaffolding::is_scaffolding(b) {
            return self.tick_scaffolding(p);
        }
        // v1.14 Track 2: `CactusBlock.tick` and `PathBlock.tick`.
        if super::growth_states::cactus_age(b).is_some() {
            return self.cactus_scheduled_tick(p, b);
        }
        if let Some(plant) = Plant::of(b) {
            return self.growing_plant_tick(p, b, plant);
        }
        if b == Block::DIRT_PATH {
            return self.path_to_dirt(p);
        }
        if super::gadgets::is_hook(b) {
            return self.hook_tick(p);
        }
        if super::gadgets::is_tripwire(b) {
            return self.tripwire_tick(p);
        }
        if rails::family(b).is_some() {
            return self.detector_tick(p, b);
        }
        if super::composter::level(b).is_some() {
            self.finish_compost(p);
            return;
        }
        if super::overworld_flora::live_coral_plant(b) {
            return self.coral_death_tick(p, b);
        }
        match r::component(b) {
            Some(
                Component::Piston { .. }
                | Component::Observer { .. }
                | Component::Dispenser { .. }
                | Component::Hopper { .. },
            ) => self.automation_tick(p, b),
            Some(Component::Torch { mount, lit }) => {
                // `RedstoneTorchBlock.tick` with its `RECENT_TOGGLES` window:
                // the level's list loses its entries older than 60 ticks.
                let powered = self.signal_from(p + r::support(mount), -r::support(mount), true) > 0;
                let now = self.redstone.tick;
                while self.redstone.toggles.front().is_some_and(|&(_, t)| now - t > 60) {
                    self.redstone.toggles.pop_front();
                }
                if lit {
                    if powered {
                        self.set_block_flags(p, r::torch(mount, false), flags::UPDATE_ALL);
                        if self.torch_toggled_too_often(p, true) {
                            // `levelEvent(1502)`: the burnout's fizz and
                            // smoke, then a tick for the block now there.
                            self.env_cue(p, crate::env_cues::Cue::RedstoneTorchBurnout);
                            self.schedule_redstone(p, 160, priority::NORMAL);
                        }
                    }
                } else if !powered && !self.torch_toggled_too_often(p, false) {
                    self.set_block_flags(p, r::torch(mount, true), flags::UPDATE_ALL);
                }
            }
            Some(Component::Repeater { facing, delay, on }) if !self.repeater_locked(p) => {
                // `DiodeBlock.tick`.
                let input = self.diode_input(p, facing) > 0;
                // `setValue(POWERED, ..)` keeps the stored `LOCKED`.
                let locked = r::is_locked(b);
                if on && !input {
                    self.set_block_flags(
                        p,
                        r::with_lock(r::repeater(facing, delay, false), locked),
                        flags::UPDATE_CLIENTS,
                    );
                } else if !on {
                    self.set_block_flags(
                        p,
                        r::with_lock(r::repeater(facing, delay, true), locked),
                        flags::UPDATE_CLIENTS,
                    );
                    if !input {
                        self.schedule_redstone(p, delay as u64 * 2, priority::VERY_HIGH);
                    }
                }
            }
            Some(Component::Comparator { facing, subtract, on }) => self.comparator_refresh(p, facing, subtract, on),
            Some(Component::Button { mount, wood, on: true }) => {
                // `ButtonBlock.checkPressed`.
                let pressed = wood && self.redstone.contacts.get(&p).is_some_and(|c| c.arrows);
                if !pressed {
                    self.set_block_flags(p, keep_wood(b, r::button(mount, false, wood)), flags::UPDATE_ALL);
                    self.update_attached_neighbours(p, mount);
                    // `ButtonBlock.checkPressed` releasing: no arrow, no source.
                    self.emit_block_event(p, GameEvent::BlockDeactivate, EventSource::NONE, None);
                    // R16c: and `playSound(null, …, false)`: the set's click off.
                    self.block_cue_sound(p, crate::event_cues::Cue::button(b.name(), false));
                } else {
                    self.schedule_redstone(p, 30, priority::NORMAL);
                }
            }
            Some(Component::Plate { kind, power: old }) => {
                let power = super::redstone_contacts::plate_power(
                    kind,
                    self.redstone.contacts.get(&p).copied().unwrap_or_default(),
                );
                self.set_plate(p, b, kind, power);
                // `BasePressurePlateBlock.checkPressed(null, ...)` from its tick.
                if old > 0 && power == 0 {
                    self.emit_block_event(p, GameEvent::BlockDeactivate, EventSource::NONE, None);
                }
                if power > 0 {
                    self.schedule_redstone(p, if kind < 2 { 20 } else { 10 }, priority::NORMAL);
                }
            }
            Some(Component::Target(_)) => {
                self.edit(p, r::TARGET, false);
            }
            // Older saves scheduled the former fixed expiry; Java extinguishes on a random tick.
            Some(Component::GlowingOre(deep)) => {
                self.edit(p, if deep { Block::DEEPSLATE_REDSTONE_ORE } else { Block::REDSTONE_ORE }, false);
            }
            // R15d: `DaylightDetectorBlockEntity`'s ticker runs in the
            // block-entity phase; the due tick waits for it there.
            Some(Component::Daylight { .. }) => self.redstone.daylight_due.push(p),
            Some(Component::Lamp(true)) if self.redstone_power(p) == 0 => {
                self.set_block_flags(p, r::LAMP, flags::UPDATE_CLIENTS);
            }
            _ => {}
        }
    }

    pub(super) fn unload_redstone_chunk(&mut self, c: IVec3) {
        self.unload_lightning_chunk(c);
        if self.redstone.pending.keys().any(|key| super::chunk::chunk_of(key.pos()) == c) {
            self.redstone.unloaded_at.entry(c).or_insert(self.redstone.tick);
        }
    }

    pub(super) fn refresh_redstone_activity(&mut self) {
        let mut suspended = std::mem::take(&mut self.redstone.suspended);
        for ticks in suspended.values_mut() {
            ticks.retain(|&tick @ Reverse((_, _, _, xyz, _))| {
                if self.is_block_ticking(IVec3::from_array(xyz)) {
                    self.redstone.scheduled.push(tick);
                    false
                } else {
                    true
                }
            });
        }
        suspended.retain(|_, ticks| !ticks.is_empty());
        self.redstone.suspended = suspended;
        let mut sleeping = std::mem::take(&mut self.redstone.sleeping_updates);
        for updates in sleeping.values_mut() {
            updates.retain(|&p| {
                if self.is_block_ticking(p) {
                    self.redstone.updates.push_back(p);
                    false
                } else {
                    true
                }
            });
        }
        sleeping.retain(|_, updates| !updates.is_empty());
        self.redstone.sleeping_updates = sleeping;
    }

    /// One authoritative 50 ms game step: the scheduled block ticks, then the
    /// block events. `simulation::tick_world_rules` runs the two parts apart,
    /// with the block events after the random ticks as in `ServerLevel.tick`.
    pub fn tick_redstone(&mut self) {
        self.tick_block_ticks();
        self.run_block_events();
        // R15d: the daylight detectors' block-entity ticker.
        self.tick_daylight_detectors();
        // v0.17 Track B: the moving-piston block entities, then Track C2's
        // hoppers (both `tickBlockEntities`).
        self.tick_moving_pistons();
        self.tick_hoppers();
    }

    /// `ServerLevel.tick`'s `blockTicks.tick(time, 65536, tickBlock)`: advance
    /// the clock, collect every due tick (up to the cap) in Java's order, then
    /// run them; ticks scheduled while they run wait for a later tick.
    /// Neighbour updates run synchronously inside each tick. No scanning of
    /// loaded blocks or allocation on an idle tick.
    pub fn tick_block_ticks(&mut self) {
        self.redstone.order.executed = 0;
        // Deferred notifications and refreshes belong to the time they were
        // made: they run before the clock advances.
        self.drain_redstone_changes();
        self.drain_redstone_refreshes();
        self.redstone.tick += 1;
        // Java's `handlingTick` spans block ticks and block events.
        self.pistons.handling_tick = true;
        // Every due tick in a ticking cell, in the global drain order; the
        // cap applies to the merged order below, as Java's does.
        let mut due_ticks = Vec::new();
        while let Some(&Reverse((due, priority, sequence, xyz, family))) = self.redstone.scheduled.peek() {
            if due > self.redstone.tick {
                break;
            }
            self.redstone.scheduled.pop();
            let p = IVec3::from_array(xyz);
            let key = TickKey::of(p, family);
            if self.redstone.pending.get(&key).is_none_or(|t| !t.matches(due, family, sequence)) {
                continue;
            }
            if !self.is_block_ticking(p) {
                self.redstone
                    .suspended
                    .entry(super::chunk::chunk_of(p))
                    .or_default()
                    .push(Reverse((due, priority, sequence, xyz, family)));
                continue;
            }
            // `LevelChunkTicks.poll`: a collected tick no longer counts as scheduled.
            self.redstone.pending.remove(&key);
            due_ticks.push((due, priority, sequence, p, family));
        }
        if !due_ticks.is_empty() {
            let mut collected = std::mem::take(&mut self.redstone.order.collected);
            World::order_collected(&mut due_ticks, &mut collected, order::MAX_SCHEDULED_TICKS);
            // Ticks past the cap stay scheduled for a later tick.
            for (due, priority, sequence, p, family) in due_ticks {
                self.redstone.pending.insert(TickKey::of(p, family), PendingTick { due, family, sequence, priority });
                self.redstone.scheduled.push(Reverse((due, priority, sequence, p.to_array(), family)));
            }
            for &(p, family) in &collected {
                self.redstone.order.this_tick.insert(TickKey::of(p, family), family);
            }
            self.redstone.order.collected = collected;
            self.run_collected_ticks();
        }
        // v0.17 Track C1: crafter block entities tick after the scheduled ticks.
        self.tick_crafters();
        self.redstone.last_updates = self.redstone.order.executed;
    }

    pub(crate) fn gameplay_day_tick(&self) -> u32 {
        (self.redstone.day_time * 24_000.0).round() as u32 % 24_000
    }

    pub(super) fn turtle_egg_progresses(&mut self) -> bool {
        let dimension = self.generator.dimension;
        if dimension.builtin_code().is_some() {
            // Preserve the window and random stream of existing worlds.
            return (0.9..=0.94).contains(&self.redstone.day_time) || self.one_in(500);
        }
        let chance = dimension.turtle_hatch_chance(self.gameplay_day_tick());
        (self.roll() >> 40) as f32 / 16_777_216.0 < chance
    }
    /// Clock inputs for detectors and hatching: the day fraction, Java's
    /// shared `skyDarken` and the `visual/sun_angle` in degrees.
    pub fn set_redstone_daylight(&mut self, time: f64, sky_darken: u8, sun_angle: f32) {
        self.redstone.day_time = time.rem_euclid(1.0);
        self.redstone.sky_darken = sky_darken.min(15);
        self.redstone.sun_angle = sun_angle;
    }

    /// Java's `Level.skyDarken` as last supplied by the clock.
    pub fn sky_darken(&self) -> u8 {
        self.redstone.sky_darken
    }

    /// Java's `DaylightDetectorBlock.updateSignalStrength` on the gameplay
    /// skylight at the detector; `None` while that light is unknown.
    fn daylight_power(&self, p: IVec3, inverted: bool) -> Option<u8> {
        let effective = self.sky_light(p)?.saturating_sub(self.redstone.sky_darken);
        Some(crate::simulation::lighting::daylight_detector_power(effective, self.redstone.sun_angle, inverted))
    }

    fn redstone_open(&mut self, p: IVec3, b: Block) {
        // v1.10 Track 5 (BLD-05a): an open shulker box's support stand-in
        // isn't a trapdoor to power: it mustn't shut, which would drop what
        // the open box's plate holds.
        if self.shulker_boxes.stand_in == Some(p) {
            return;
        }
        match r::component(b) {
            Some(Component::IronDoor { upper, .. }) => {
                let lower = if upper { p - IVec3::Y } else { p };
                let on = self.redstone_power(lower) > 0 || self.redstone_power(lower + IVec3::Y) > 0;
                let mut changed = false;
                for (q, upper) in [(lower, false), (lower + IVec3::Y, true)] {
                    if let Some(block) = self.get_block(q)
                        && let Some(Component::IronDoor { facing, open, .. }) = r::component(block)
                        && open != on
                    {
                        let door = super::mount_states::keep_hinge(block, r::iron_door(facing, on, upper));
                        self.set_block_flags(q, door, flags::UPDATE_CLIENTS);
                        changed = true;
                    }
                }
                // `DoorBlock.neighborChanged`: one event for the pair.
                if changed {
                    self.emit_block_event(lower, open_event(on), EventSource::NONE, None);
                    // `DoorBlock.playSound` (R4).
                    self.push_door_sound(lower, on);
                }
            }
            Some(Component::Trapdoor { facing, open, top, iron }) => {
                let on = self.redstone_power(p) > 0;
                let was = self.redstone.powered.contains(&p);
                if on {
                    self.redstone.powered.insert(p);
                } else {
                    self.redstone.powered.remove(&p);
                }
                if (iron || was != on) && open != on {
                    self.set_block_flags(p, keep_wood(b, r::trapdoor(facing, on, top, iron)), flags::UPDATE_CLIENTS);
                    // `TrapDoorBlock.playSound` from `neighborChanged`.
                    self.emit_block_event(p, open_event(on), EventSource::NONE, None);
                    self.push_door_sound(p, on);
                }
            }
            _ => {}
        }
    }

    /// R4: the open or close sound of the door, trapdoor or gate now at
    /// `p`, for the client ([`World::event_sounds`]).
    pub(super) fn push_door_sound(&mut self, p: IVec3, open: bool) {
        if let Some(event) = self.get_block(p).and_then(|b| door_sound_event(b, open)) {
            self.event_sounds.push((p, event));
        }
    }

    pub(super) fn extinguish_ore(&mut self, p: IVec3, b: Block) {
        if let Some(Component::GlowingOre(deep)) = r::component(b) {
            self.edit(p, if deep { Block::DEEPSLATE_REDSTONE_ORE } else { Block::REDSTONE_ORE }, false);
        }
    }

    pub fn touch_redstone_ore(&mut self, p: IVec3) -> bool {
        let Some(b) = self.get_block(p) else { return false };
        let base = b.base();
        let deep = base == Block::DEEPSLATE_REDSTONE_ORE;
        if !deep && base != Block::REDSTONE_ORE {
            return false;
        }
        if !matches!(r::component(b), Some(Component::GlowingOre(_))) {
            self.edit(p, Block(if deep { 1436 } else { 1435 }), false);
        }
        true
    }

    /// v1.14 Track 8: [`World::touch_redstone_ore`] by a player's hand
    /// (`RedStoneOreBlock.attack`, `useItemOn`), which dusts its sides.
    pub fn strike_redstone_ore(&mut self, p: IVec3) {
        if self.touch_redstone_ore(p) {
            self.particles.push(crate::particles::Request::event(p, crate::particles::Event::OreTouched, 0));
        }
    }

    /// `TargetBlock.onProjectileHit`'s `TARGET_BLOCK_HIT` for the player who
    /// shot: the strength is the hit's own, whatever the block already gives.
    pub fn report_target_hit(&mut self, p: IVec3, hit: glam::DVec3, normal: IVec3, by: Option<Owner>) {
        if let Some(Owner::Player(id)) = by
            && matches!(self.get_block(p).and_then(r::component), Some(Component::Target(_)))
        {
            let mut fact = Trigger::TargetHit.entity(Subject::new("projectile", hit));
            fact.count = u32::from(target_power(p, hit, normal));
            self.reports.to(id, fact);
        }
    }

    pub fn hit_redstone_target(&mut self, p: IVec3, hit: glam::DVec3, normal: IVec3, arrow: bool) -> bool {
        if !matches!(self.get_block(p).and_then(r::component), Some(Component::Target(_))) {
            return false;
        }
        if self.redstone.pending.contains_key(&TickKey::Cell(p)) {
            return true;
        }
        let power = target_power(p, hit, normal);
        self.edit(p, r::target(power), false);
        self.schedule_redstone(p, if arrow { 20 } else { 8 }, 0);
        true
    }

    /// Wire, diodes and plates each test a different part of the support
    /// shape, including the stationary base of a retracting piston. An
    /// unloaded floor prevents placement but must not break a component.
    fn redstone_floor_support(&self, p: IVec3, b: Block) -> Option<bool> {
        self.support_block(p - IVec3::Y).map(|below| b.can_stay_on(below))
    }

    pub fn redstone_supported(&self, p: IVec3, b: Block) -> bool {
        if let Some((facing, _, _)) = super::gadgets::hook_state(b) {
            // TripWireHookBlock.canSurvive checks the face toward the hook.
            let face = facing.offset();
            return self.support_block(p - face).is_some_and(|b| super::mount_states::face_sturdy(b, face));
        }
        let (support, torch_floor) = match r::component(b) {
            Some(Component::Torch { mount, .. }) => (r::support(mount), mount == 0),
            Some(Component::Lever { mount, .. } | Component::Button { mount, .. }) => (r::support(mount), false),
            Some(
                Component::Wire(_)
                | Component::Repeater { .. }
                | Component::Comparator { .. }
                | Component::Plate { .. },
            ) => return self.redstone_floor_support(p, b) == Some(true),
            _ if let Some(plant) = Plant::of(b) => return self.growing_plant_support(p, plant) == Some(true),
            _ => return true,
        };
        // `canSupportCenter` for a standing torch, `isFaceSturdy` otherwise;
        // v1.12 Track 7: an open shulker box's open support shape.
        self.support_block(p + support).is_some_and(|b| {
            if torch_floor {
                super::mount_states::supports_center(b, -support)
            } else {
                super::mount_states::face_sturdy(b, -support)
            }
        })
    }

    /// The saved POWERED edge state for a newly placed door. Called after
    /// both halves exist, before any tick can mistake placement for a new
    /// rising edge (including after a player manually closes a powered door).
    pub(crate) fn finish_door_placement(&mut self, p: IVec3) {
        if self.redstone_power(p) > 0 || self.redstone_power(p + IVec3::Y) > 0 {
            self.redstone.powered.insert(p);
        } else {
            self.redstone.powered.remove(&p);
        }
    }

    /// Chunk-load refreshes and saved queues: each component hears one
    /// `neighborChanged`.
    fn drain_redstone_refreshes(&mut self) {
        while let Some(p) = self.redstone.updates.pop_front() {
            if !self.is_block_ticking(p) {
                self.park_redstone_update(p);
                continue;
            }
            self.redstone.queued.remove(&p);
            // Java has no such refresh, so it passes the block itself: a rail
            // that loads keeps the shape it was saved with.
            let Some(b) = self.get_block(p) else { continue };
            self.neighbor_changed_from(p, b);
        }
    }

    pub fn redstone_updates_last_tick(&self) -> usize {
        self.redstone.last_updates
    }

    /// Device-independent right click; callers handle reach and build permission.
    /// Whether a hand use at `p` acts in Java before the held item's own use:
    /// note blocks, bells, levers, buttons, wooden trapdoors, daylight
    /// detectors, repeaters, comparators and toggleable wire. Iron doors and
    /// trapdoors pass (`useWithoutItem` returns PASS without a redstone signal).
    pub fn redstone_usable(&self, p: IVec3) -> bool {
        let Some(b) = self.get_block(p) else { return false };
        if super::gadgets::is_note(b) || b.base() == Block::BELL {
            return true;
        }
        match r::component(b) {
            Some(Component::Wire(_)) => matches!(self.wire_connections(p), [1, 1, 1, 1] | [0, 0, 0, 0]),
            Some(Component::Trapdoor { iron, .. }) => !iron,
            Some(
                Component::Daylight { .. }
                | Component::Lever { .. }
                | Component::Button { .. }
                | Component::Repeater { .. }
                | Component::Comparator { .. },
            ) => true,
            _ => false,
        }
    }

    pub fn use_redstone(&mut self, p: IVec3) -> bool {
        self.use_redstone_by(p, EventSource::NONE)
    }

    /// [`World::use_redstone`] by `source`, posting what Java's use posts:
    /// `note_block_play` (`NoteBlock.playNote`), `block_change` for a bell
    /// (`attemptToRing`) or daylight detector, `block_activate` or
    /// `block_deactivate` for a lever (`pull`) and `block_activate` for a
    /// button (`press`), `block_open` or `block_close` for a trapdoor
    /// (`playSound`). Repeaters, comparators and wire post nothing.
    pub fn use_redstone_by(&mut self, p: IVec3, source: EventSource) -> bool {
        let Some(b) = self.get_block(p) else { return false };
        if super::gadgets::is_note(b) {
            self.cycle_note_by(p, b, source);
            return true;
        }
        if b.base() == Block::BELL {
            return self.ring_bell_by(p, source);
        }
        let event = match r::component(b) {
            Some(Component::Trapdoor { open, iron: false, .. }) => Some(open_event(!open)),
            Some(Component::Daylight { .. }) => Some(GameEvent::BlockChange),
            Some(Component::Lever { on, .. }) => {
                Some(if on { GameEvent::BlockDeactivate } else { GameEvent::BlockActivate })
            }
            Some(Component::Button { on: false, .. }) => Some(GameEvent::BlockActivate),
            _ => None,
        };
        let used = self.use_redstone_inner(p, b);
        // R16c: `LeverBlock.playSound`, `ButtonBlock.press`'s click on and
        // `ComparatorBlock.useWithoutItem`'s click, at their pitches.
        if used {
            use crate::event_cues::Cue;
            match r::component(b) {
                Some(Component::Lever { on, .. }) => {
                    self.block_cue_sound_at(p, Cue::LeverClick, if on { 0.5 } else { 0.6 })
                }
                Some(Component::Button { on: false, .. }) => self.block_cue_sound(p, Cue::button(b.name(), true)),
                Some(Component::Comparator { subtract, .. }) => {
                    self.block_cue_sound_at(p, Cue::ComparatorClick, if subtract { 0.5 } else { 0.55 })
                }
                _ => {}
            }
        }
        if used && let Some(event) = event {
            // The daylight detector names its new state (`Context.of(player, newState)`).
            let affected = (event == GameEvent::BlockChange).then(|| self.get_block(p)).flatten();
            self.emit_block_event(p, event, source, affected);
        }
        used
    }

    fn use_redstone_inner(&mut self, p: IVec3, b: Block) -> bool {
        let next = match r::component(b) {
            Some(Component::Wire(power)) => {
                if self.wire_connections(p) == [1; 4] || self.wire_connections(p) == [0; 4] {
                    if b.0 >= 1453 { r::wire(power) } else { r::dot(power) }
                } else {
                    return false;
                }
            }
            Some(Component::Trapdoor { facing, open, top, iron: false }) => {
                keep_wood(b, r::trapdoor(facing, !open, top, false))
            }
            Some(Component::Trapdoor { iron: true, .. } | Component::IronDoor { .. }) => return true,
            Some(Component::Daylight { power, inverted }) => r::daylight(power, !inverted),
            // `LeverBlock.pull`: set and update, then update around the lever and its support.
            Some(Component::Lever { mount, on }) => {
                let changed = self.set_block_flags(p, r::lever(mount, !on), flags::UPDATE_ALL);
                if changed && !on {
                    self.particles.push(crate::particles::Request::event(p, crate::particles::Event::LeverOn, 0));
                }
                self.update_attached_neighbours(p, mount);
                return changed;
            }
            // `ButtonBlock.press`.
            Some(Component::Button { mount, on: false, wood }) => {
                let changed = self.set_block_flags(p, keep_wood(b, r::button(mount, true, wood)), flags::UPDATE_ALL);
                self.update_attached_neighbours(p, mount);
                self.schedule_redstone(p, if wood { 30 } else { 20 }, priority::NORMAL);
                return changed;
            }
            Some(Component::Button { on: true, .. }) => return true,
            // `RepeaterBlock.useWithoutItem`: `setBlock(..., UPDATE_ALL)`.
            Some(Component::Repeater { facing, delay, on }) => {
                let next = r::with_lock(r::repeater(facing, delay % 4 + 1, on), r::is_locked(b));
                return self.set_block_flags(p, next, flags::UPDATE_ALL);
            }
            // `ComparatorBlock.useWithoutItem`: `UPDATE_CLIENTS`, then `refreshOutputState`.
            Some(Component::Comparator { facing, subtract, on }) => {
                let changed = self.set_block_flags(p, r::comparator(facing, !subtract, on), flags::UPDATE_CLIENTS);
                if matches!(self.get_block(p).and_then(r::component), Some(Component::Comparator { .. })) {
                    self.comparator_refresh(p, facing, !subtract, on);
                }
                return changed;
            }
            _ => return false,
        };
        self.set_block(p, next)
    }

    /// Versioned dimension property (v2; v1 still loads). Pending ticks use
    /// relative deadlines; block ids already persist wire and device states
    /// in VXC2 chunks.
    pub fn redstone_to_string(&self) -> String {
        let mut entries = vec![format!("v2,{},{}", self.redstone.tick, self.redstone.sequence)];
        let mut pending: Vec<_> = self
            .redstone
            .scheduled
            .iter()
            .chain(self.redstone.suspended.values().flatten())
            .filter(|Reverse((due, _, seq, xyz, family))| {
                let key = TickKey::of(IVec3::from_array(*xyz), *family);
                self.redstone.pending.get(&key).is_some_and(|t| t.matches(*due, *family, *seq))
            })
            .collect();
        pending.sort_unstable();
        for &&Reverse((due, priority, seq, xyz, family)) in &pending {
            entries.push(format!(
                "t,{},{},{},{},{},{},{}",
                xyz[0],
                xyz[1],
                xyz[2],
                due.saturating_sub(
                    self.redstone
                        .unloaded_at
                        .get(&super::chunk::chunk_of(IVec3::from_array(xyz)))
                        .copied()
                        .unwrap_or(self.redstone.tick)
                ),
                priority,
                seq,
                family
            ));
        }
        for p in self.redstone.updates.iter().chain(self.redstone.sleeping_updates.values().flatten()) {
            entries.push(format!("q,{},{},{}", p.x, p.y, p.z));
        }
        for (p, power) in &self.redstone.comparator {
            entries.push(format!("c,{},{},{},{}", p.x, p.y, p.z, power));
        }
        // Waiting notifications (a container changed since the last tick),
        // in order, so a save between ticks keeps them: `n` a signal
        // change, `o` (R15c) `setChanged`'s comparator update alone.
        let waiting =
            self.redstone.changed.iter().map(|p| (*p, self.redstone.changed_set.get(p).copied().unwrap_or(true)));
        for (p, signal) in waiting.chain(self.redstone.sleeping_changes.values().flatten().copied()) {
            entries.push(format!("{},{},{},{}", if signal { "n" } else { "o" }, p.x, p.y, p.z));
        }
        // `RedstoneTorchBlock.RECENT_TOGGLES` lives in memory only, as in
        // Java: a restart forgets it (older saves' `h` entries still load).
        for p in &self.redstone.powered {
            entries.push(format!("p,{},{},{}", p.x, p.y, p.z));
        }
        // Optional v2 records. Earlier readers ignore unrecognised keys.
        for (p, state) in &self.redstone.idle {
            entries.push(format!("i,{},{},{},{}", p.x, p.y, p.z, state));
        }
        self.block_events_to_string(&mut entries);
        entries.join("|")
    }

    pub fn load_redstone(&mut self, text: &str) {
        let mut entries = text.split('|');
        let Some(header) = entries.next() else { return };
        // v2 (2026-11-23, Java update order) adds block events ("e") and
        // drops the separate torch burnout deadline ("b"): a burned-out torch
        // is its toggle history plus its pending 160-tick tick.
        let Some(rest) = header.strip_prefix("v2,").or_else(|| header.strip_prefix("v1,")) else { return };
        let Some((tick, seq)) =
            rest.split_once(',').and_then(|(a, b)| Some((a.parse::<u64>().ok()?, b.parse::<u64>().ok()?)))
        else {
            return;
        };
        self.redstone = RedstoneState { tick, sequence: seq, ..Default::default() };
        for entry in entries {
            let mut fields = entry.split(',');
            let kind = fields.next().unwrap_or("");
            let Some(xyz) =
                (|| Some([fields.next()?.parse().ok()?, fields.next()?.parse().ok()?, fields.next()?.parse().ok()?]))()
            else {
                continue;
            };
            let p = IVec3::from_array(xyz);
            let values: Vec<i64> = fields.filter_map(|s| s.parse().ok()).collect();
            match (kind, values.as_slice()) {
                ("t", &[delay, priority, seq, family])
                    if delay >= 0
                        && seq >= 0
                        && ((1100..=1599).contains(&family)
                            || matches!(family, 226 | 249 | 904)
                            || family == i64::from(Block::WATER.0)
                            || family == i64::from(super::bubble::UP.0)
                            || u16::try_from(family).is_ok_and(|f| super::lightning::rod(Block(f)).is_some())
                            || family == i64::from(super::frog_blocks::FROGSPAWN.0)
                            || family == i64::from(super::sniffer_egg::EGG.0)
                            || family == i64::from(super::frosted_ice::FIRST.0)
                            // v1.9 Track 2: brittle ice's crack cooldown.
                            || family == i64::from(super::ice_blocks::BRITTLE_ICE.0)
                            || family == i64::from(super::dried_ghast::DRIED_GHAST.0)
                            // v0.17 Track C1: a crafter's pending craft.
                            || family == i64::from(super::crafter::CRAFTER.0)
                            // v1.5 Track 4: a command block's pending run.
                            || u16::try_from(family).is_ok_and(super::command_block::owns)
                            // v0.16 Track A: unsupported chorus breaking.
                            || family == i64::from(super::end_blocks::CHORUS_PLANT.0)
                            || family == i64::from(super::end_blocks::CHORUS_FLOWER.0)
                            // Sculk phase changes, shrieks and blooms are keyed by
                            // the listener's base block, independent of its state.
                            || family == i64::from(super::cave_blocks::SCULK_SENSOR.0)
                            || family == i64::from(super::cave_blocks::CALIBRATED_SCULK_SENSOR.0)
                            || family == i64::from(super::cave_blocks::SCULK_SHRIEKER.0)
                            || family == i64::from(super::cave_blocks::SCULK_CATALYST.0)
                            // A lectern's page-turn pulse (`LecternBlock.tick`).
                            || family == i64::from(Block::LECTERN.0)
                            || family == i64::from(super::eyeblossom::OPEN.0)
                            || family == i64::from(super::eyeblossom::CLOSED.0)
                            || u16::try_from(family).is_ok_and(super::archaeology::owns)
                            || family == i64::from(super::scaffolding::SCAFFOLDING.0)
                            // v1.14 Track 2: a cactus or path about to give way.
                            || family == i64::from(Block::CACTUS.0)
                            || family == i64::from(Block::DIRT_PATH.0)
                            // GrowingPlantBlock.tick: head ages share a key, bodies have their own.
                            || u16::try_from(family).is_ok_and(|f| Plant::tick_block(Block(f)) == Some(Block(f)))
                            // A pending coral death (`CoralPlantBlock.tryScheduleDieTick`).
                            || u16::try_from(family)
                                .is_ok_and(|f| super::overworld_flora::live_coral_plant(Block(f))))
                        && (-3..=0).contains(&priority) =>
                {
                    let due = tick.saturating_add(delay as u64);
                    self.redstone.pending.insert(
                        TickKey::of(p, family as u16),
                        PendingTick { due, family: family as u16, sequence: seq as u64, priority: priority as i8 },
                    );
                    self.redstone.scheduled.push(Reverse((due, priority as i8, seq as u64, xyz, family as u16)));
                }
                ("q", []) => {
                    if self.redstone.queued.insert(p) {
                        self.redstone.updates.push_back(p);
                    }
                }
                ("c", &[power]) if (0..=15).contains(&power) => {
                    self.redstone.comparator.insert(p, power as u8);
                }
                // A saved notification runs once its chunk is loaded.
                (kind @ ("n" | "o"), []) => {
                    let c = super::chunk::chunk_of(p);
                    if self.chunks.contains_key(&c) {
                        self.queue_change(p, kind == "n");
                    } else {
                        self.redstone.sleeping_changes.entry(c).or_default().push((p, kind == "n"));
                    }
                }
                ("e", values) => self.load_block_event(p, values),
                ("h", &[age]) if (0..=60).contains(&age) && age as u64 <= tick => {
                    let at = tick - age as u64;
                    let i = self.redstone.toggles.partition_point(|&(_, t)| t <= at);
                    self.redstone.toggles.insert(i, (p, at));
                }
                // Before R15d a cut string's hooks kept a pulse deadline
                // (`w`); Java's hook is powered in its saved state and
                // rechecks on its saved tick, so the entry is dropped.
                ("w", _) => {}
                ("p", []) => {
                    self.redstone.powered.insert(p);
                }
                ("i", &[state]) => {
                    if let Ok(id) = u16::try_from(state) {
                        self.redstone.idle.insert(p, id);
                    }
                }
                _ => {}
            }
        }
        // Saved delays count from when their chunk loads, like a chunk unloaded now.
        let absent: Vec<_> = self
            .redstone
            .pending
            .keys()
            .map(|key| super::chunk::chunk_of(key.pos()))
            .filter(|c| !self.chunks.contains_key(c))
            .collect();
        for c in absent {
            self.redstone.unloaded_at.entry(c).or_insert(tick);
        }
    }
}

/// Ported Java block behaviour that runs inside `Level.setBlock`, and the
/// update calls each redstone block makes when it changes.
impl World {
    /// `DefaultRedstoneWireEvaluator.updatePowerStrength`: set the new power
    /// without neighbour updates, then update around the wire and its six
    /// neighbours in `HashSet` iteration order.
    fn wire_update_power(&mut self, p: IVec3, state: Block) {
        let Some(Component::Wire(power)) = r::component(state) else { return };
        let target = self.wire_target(p);
        if power == target {
            return;
        }
        if self.get_block(p) == Some(state) {
            let next = if state.0 >= 1453 { r::dot(target) } else { r::wire(target) };
            self.set_block_flags(p, next, flags::UPDATE_CLIENTS);
        }
        let cells = order::java_hash_set_order([
            p,
            p + DIRECTIONS[0],
            p + DIRECTIONS[1],
            p + DIRECTIONS[2],
            p + DIRECTIONS[3],
            p + DIRECTIONS[4],
            p + DIRECTIONS[5],
        ]);
        for q in cells {
            self.update_neighbors_at(q);
        }
    }

    /// `RedStoneWireBlock.updateNeighborsOfNeighboringWires`.
    fn update_neighbors_of_neighboring_wires(&mut self, p: IVec3) {
        for d in HORIZONTAL {
            self.check_corner_change_at(p + d);
        }
        for d in HORIZONTAL {
            let target = p + d;
            if self.conducts(target) {
                self.check_corner_change_at(target + IVec3::Y);
            } else {
                self.check_corner_change_at(target - IVec3::Y);
            }
        }
    }

    /// `RedStoneWireBlock.checkCornerChangeAt`.
    fn check_corner_change_at(&mut self, p: IVec3) {
        if self.get_block(p).is_some_and(is_wire) {
            self.update_neighbors_at(p);
            for d in DIRECTIONS {
                self.update_neighbors_at(p + d);
            }
        }
    }

    /// `DiodeBlock.shouldPrioritize`: the block in front is a diode that
    /// does not face back into this one.
    fn diode_prioritized(&self, p: IVec3, facing: Facing) -> bool {
        match self.get_block(p + facing.offset()).and_then(r::component) {
            Some(Component::Repeater { facing: front, .. } | Component::Comparator { facing: front, .. }) => {
                front != facing.opposite()
            }
            _ => false,
        }
    }

    /// `DiodeBlock`/`ObserverBlock.updateNeighborsInFront` for output toward `out`.
    fn update_neighbors_in_front(&mut self, p: IVec3, out: IVec3) {
        let front = p + out;
        self.neighbor_changed_at(front);
        self.update_neighbors_at_except(front, -out);
    }

    /// `ObserverBlock.updateNeighborsInFront`: output leaves the back face.
    pub(super) fn update_observer_front(&mut self, p: IVec3, facing: u8) {
        self.update_neighbors_in_front(p, -r::direction(facing));
    }

    /// `LeverBlock`/`ButtonBlock.updateNeighbours`.
    fn update_attached_neighbours(&mut self, p: IVec3, mount: u8) {
        self.update_neighbors_at(p);
        self.update_neighbors_at(p + r::support(mount));
    }

    /// `BasePressurePlateBlock.checkPressed`'s state change: set without
    /// neighbour updates, then update around the plate and below it.
    pub(super) fn set_plate(&mut self, p: IVec3, b: Block, kind: u8, power: u8) {
        let next = keep_wood(b, r::plate(kind, power));
        // R16c: `checkPressed`'s click as the plate goes down or comes up.
        let was = matches!(r::component(b), Some(Component::Plate { power: old, .. }) if old > 0);
        if was != (power > 0) {
            self.block_cue_sound(p, crate::event_cues::Cue::pressure_plate(b.name(), power > 0));
        }
        if next != b {
            self.set_block_flags(p, next, flags::UPDATE_CLIENTS);
            self.update_neighbors_at(p);
            self.update_neighbors_at(p - IVec3::Y);
        }
    }

    /// `ComparatorBlock.refreshOutputState`.
    fn comparator_refresh(&mut self, p: IVec3, facing: Facing, subtract: bool, on: bool) {
        let output = self.comparator_target(p, facing, subtract);
        let old = self.redstone.comparator.insert(p, output).unwrap_or(0);
        if old != output || !subtract {
            let should = self.comparator_turns_on(p, facing, subtract);
            if on != should {
                self.set_block_flags(p, r::comparator(facing, subtract, should), flags::UPDATE_CLIENTS);
            }
            self.update_neighbors_in_front(p, facing.offset());
        }
    }

    /// `updateShape` reactions: observers start a pulse when their watched
    /// neighbour changes; attached switches, torches and plates break when
    /// the change came from their support and it no longer holds them.
    /// `updateShape` of `b` at `p` for its neighbour at `p + toward`, with
    /// the shape update's flags and `updateLimit` for `updateOrDestroy`.
    pub(super) fn redstone_shape_update(&mut self, p: IVec3, b: Block, update: order::ShapeUpdate) {
        let order::ShapeUpdate { toward, neighbor, flags, limit } = update;
        if b == Block::AIR {
            return;
        }
        if b == Block::WATER && toward == IVec3::NEG_Y {
            return self.start_water_column(p);
        }
        if super::bubble::is_column(b) {
            return self.column_shape_update(p, toward);
        }
        if self.growth_shape_update(p, b, update) {
            return;
        }
        if super::overworld_flora::live_coral_plant(b) {
            return self.schedule_coral_death(p);
        }
        // The sender may already have been cleared with UPDATE_KNOWN_SHAPE
        // by a piston, clone or structure. The receiver handles the new
        // neighbour regardless of what occupied that cell in between.
        if toward.y == 0 {
            // StairBlock.getStairsShape reads the current layout. A chest
            // compares the state carried by the update on its partner side.
            let shaped = super::slab_stair_states::reshaped(b, |d| self.get_block(p + d.offset()));
            if shaped != b {
                self.set_block_limited(p, shaped, flags & !flags::UPDATE_SUPPRESS_DROPS, limit);
                return;
            }
            if let Some(neighbor) = neighbor
                && let Some(dir) = Facing::from_offset(toward)
                && let Some(next) = super::double_chest::reshaped(b, dir, neighbor)
            {
                self.set_block_limited(p, next, flags & !flags::UPDATE_SUPPRESS_DROPS, limit);
                return;
            }
        }
        match r::component(b) {
            // v1.0 second gap round R15: `RepeaterBlock.updateShape`: from
            // any side off its own axis (up and down too) it stores
            // `LOCKED` from `isLocked`, a `setBlock` (`updateOrDestroy`,
            // `UPDATE_CLIENTS`) whose `onPlace` updates in front and whose
            // shape updates observers see.
            Some(Component::Repeater { facing, .. })
                if toward != facing.offset()
                    && toward != -facing.offset()
                    && (toward != IVec3::NEG_Y || self.redstone_floor_support(p, b) == Some(true)) =>
            {
                let next = r::with_lock(b, self.diode_side(p, facing, true) > 0);
                if next != b {
                    // `updateOrDestroy`: `setBlock(flags & -33, updateLimit)`.
                    self.set_block_limited(p, next, flags & !flags::UPDATE_SUPPRESS_DROPS, limit);
                }
            }
            Some(Component::Observer { facing, on: false }) if r::direction(facing) == toward => {
                // `ObserverBlock.startSignal`.
                if !self.redstone.pending.contains_key(&TickKey::Cell(p)) {
                    self.schedule_redstone(p, 2, priority::NORMAL);
                }
            }
            Some(Component::Lever { mount, .. } | Component::Button { mount, .. } | Component::Torch { mount, .. })
                if r::support(mount) == toward
                    && self.get_block(p + toward).is_some()
                    && !self.redstone_supported(p, b) =>
            {
                self.destroy_redstone_block_limited(p, b, limit);
            }
            // R15d: `TripWireHookBlock.updateShape`: from the block it hangs
            // on, a hook that can't survive becomes air (`updateOrDestroy`).
            _ if super::gadgets::hook_state(b).is_some_and(|(facing, _, _)| toward == -facing.offset())
                && self.get_block(p + toward).is_some()
                && !self.redstone_supported(p, b) =>
            {
                self.destroy_redstone_block_limited(p, b, limit);
            }
            // `PistonHeadBlock.updateShape`: from its base's side, a head
            // that can't survive breaks (v0.17 Track B).
            Some(Component::PistonHead { facing, sticky })
                if toward == -r::direction(facing) && !self.head_survives(p, facing, sticky) =>
            {
                self.destroy_redstone_block_limited(p, b, limit);
            }
            // `BasePressurePlateBlock`/`RedStoneWireBlock.updateShape` toward `DOWN`.
            Some(Component::Plate { .. } | Component::Wire(_))
                if toward == IVec3::NEG_Y && self.redstone_floor_support(p, b) == Some(false) =>
            {
                self.destroy_redstone_block_limited(p, b, limit);
            }
            _ => {}
        }
    }

    /// `Level.destroyBlock` with drops.
    fn destroy_redstone_block(&mut self, p: IVec3, b: Block) {
        self.destroy_redstone_block_limited(p, b, order::SHAPE_UPDATE_LIMIT);
    }

    /// `Level.destroyBlock(pos, true, null, updateLimit)`: drops, then
    /// `setBlock(air, UPDATE_ALL, updateLimit)`.
    fn destroy_redstone_block_limited(&mut self, p: IVec3, b: Block, limit: u16) {
        self.spill_block(p, b);
        self.set_block_limited(p, Block::AIR, flags::UPDATE_ALL, limit);
    }

    /// `BlockBehaviour.affectNeighborsAfterRemoval` for `old`.
    pub(super) fn affect_neighbors_after_removal(&mut self, p: IVec3, old: Block, moved: bool) {
        let removed_tick = self.redstone.order.removed_tick.take() == Some(p);
        if !self.remote
            && let Some(shelf) = super::wood::shelves::shelf(old)
        {
            self.shelf_unchain_neighbours(p, shelf);
        }
        // R15c: the strong sources' own `affectNeighborsAfterRemoval`.
        if let Some((_, _, true)) = super::workstations::lectern(old.0) {
            // `LecternBlock`: a powered lectern's `updateBelow`.
            self.update_neighbors_at(p - IVec3::Y);
        }
        if let Some((super::cave_blocks::Phase::Active, _, _)) = super::cave_blocks::any_sensor(old) {
            // `SculkSensorBlock`: an active sensor's `updateNeighbours`.
            self.update_neighbors_at(p);
            self.update_neighbors_at(p - IVec3::Y);
        }
        if let Some(c) = super::lightning::rod(old).filter(|c| c.local >= 12) {
            // `LightningRodBlock`: a powered rod's `updateNeighbours`.
            self.update_neighbors_at(p - super::copper::rod_direction(c.local));
        }
        // R15d: `TripWireHookBlock`/`TripWireBlock.affectNeighborsAfterRemoval`.
        if super::gadgets::is_hook(old) || super::gadgets::is_tripwire(old) {
            self.tripwire_removed(p, old, moved);
        }
        // `BaseRailBlock.affectNeighborsAfterRemoval` (also when a rail
        // only changes state): above a slope, and around and below a
        // straight-only rail (powered, detector, activator).
        if let Some(shape) = old.rail_shape().filter(|_| !moved) {
            if shape.is_ascending() {
                self.update_neighbors_from(p + IVec3::Y, old);
            }
            if rails::is_special(old) {
                self.update_neighbors_from(p, old);
                self.update_neighbors_from(p - IVec3::Y, old);
            }
        }
        match r::component(old) {
            Some(Component::Wire(_)) if !moved => {
                for d in DIRECTIONS {
                    self.update_neighbors_at(p + d);
                }
                self.wire_update_power(p, old);
                self.update_neighbors_of_neighboring_wires(p);
            }
            Some(Component::Torch { .. }) if !moved => {
                for d in DIRECTIONS {
                    self.update_neighbors_at(p + d);
                }
            }
            Some(Component::Repeater { facing, .. } | Component::Comparator { facing, .. }) if !moved => {
                self.update_neighbors_in_front(p, facing.offset());
            }
            Some(Component::Observer { facing, on: true }) if removed_tick => {
                self.update_neighbors_in_front(p, -r::direction(facing));
            }
            Some(Component::Lever { mount, on: true } | Component::Button { mount, on: true, .. }) if !moved => {
                self.update_attached_neighbours(p, mount);
            }
            Some(Component::Plate { power, .. }) if !moved && power > 0 => {
                self.update_neighbors_at(p);
                self.update_neighbors_at(p - IVec3::Y);
            }
            // `PistonHeadBlock.affectNeighborsAfterRemoval`: a removed head
            // destroys the extended piston of its kind behind it, with drops.
            Some(Component::PistonHead { facing, sticky }) => {
                let base = p - r::direction(facing);
                let fitting = r::piston(facing, sticky, true);
                if self.get_block(base) == Some(fitting) {
                    self.destroy_redstone_block(base, fitting);
                }
            }
            _ => {}
        }
    }

    /// `BlockBehaviour.onPlace` for `new`, called for every state change.
    pub(super) fn redstone_on_place(&mut self, p: IVec3, old: Block, new: Block) {
        if new == Block::WATER {
            return self.start_water_column(p);
        }
        if !self.remote
            && let Some(shelf) = super::wood::shelves::shelf(new)
        {
            return self.shelf_on_place(p, old, shelf);
        }
        let changed_block = family(old) != family(new);
        match r::component(new) {
            Some(Component::Wire(_)) if changed_block => {
                self.wire_update_power(p, new);
                for d in VERTICAL {
                    self.update_neighbors_at(p + d);
                }
                self.update_neighbors_of_neighboring_wires(p);
            }
            Some(Component::Torch { .. }) => {
                for d in DIRECTIONS {
                    self.update_neighbors_at(p + d);
                }
            }
            Some(Component::Repeater { facing, .. } | Component::Comparator { facing, .. }) => {
                self.update_neighbors_in_front(p, facing.offset());
            }
            Some(Component::Observer { facing, on: true })
                if changed_block && !self.redstone.pending.contains_key(&TickKey::Cell(p)) =>
            {
                self.set_block_flags(p, r::observer(facing, false), flags::UPDATE_CLIENTS | flags::UPDATE_KNOWN_SHAPE);
                self.update_neighbors_in_front(p, -r::direction(facing));
            }
            // `PistonBaseBlock.onPlace`: `checkIfExtend`.
            Some(Component::Piston { .. }) if changed_block => self.automation_update(p, new),
            // R15c: `HopperBlock.onPlace`: `checkPoweredState`.
            Some(Component::Hopper { .. }) if changed_block => self.automation_update(p, new),
            // R15c: `DaylightDetectorBlockEntity`'s ticker runs at every game
            // time divisible by 20, from the tick it is placed.
            Some(Component::Daylight { .. }) if changed_block => self.schedule_daylight(p),
            _ if !changed_block => {}
            // CarvedPumpkinBlock.onPlace runs before the next dispenser or
            // command can change the pattern. Turning a head doesn't count.
            _ if super::pumpkin_blocks::is_head(new) => crate::entity::golem::on_place(self, p),
            // R15d: `TripWireBlock.onPlace`: `updateSource`.
            _ if super::gadgets::is_tripwire(new) => self.tripwire_placed(p, new),
            // R15c: `TntBlock.onPlace`: primed at once by a signal.
            _ if new == Block::TNT => {
                if self.rules.tnt_explodes && self.redstone_power(p) > 0 {
                    self.redstone_update(p);
                }
            }
            // R15c: `BaseRailBlock.onPlace`: `updateState` (shape, and a
            // straight rail's own `neighborChanged`); a detector rail then
            // `checkPressed`.
            _ if new.is_rail() => {
                self.rail_update(p, new, true);
                if let Some(b) = self.get_block(p).filter(|&b| rails::kind(b) == Some(rails::RailKind::Detector)) {
                    let occupied = self.redstone.contacts.get(&p).is_some_and(|c| c.carts > 0);
                    self.detector_check_pressed(p, b, occupied);
                }
            }
            _ => {}
        }
        // R15c: `CopperBulbBlock.onPlace` (a different block, stage or wax
        // included): `checkAndFlip`.
        if super::copper::bulb(new).is_some() {
            let same = |a: Block, b: Block| {
                matches!((super::copper::state(a), super::copper::state(b)), (Some(x), Some(y))
                    if x.family == y.family && x.stage == y.stage && x.waxed == y.waxed)
            };
            if !same(old, new) {
                self.copper_bulb_update(p, new);
            }
        }
    }

    /// R15d (AUT-01a): the daylight detectors due this game tick, in the
    /// block-entity phase after the entities, where Java's ticker runs
    /// (`DaylightDetectorBlock.tickEntity` → `updateSignalStrength`).
    pub fn tick_daylight_detectors(&mut self) {
        if !self.generator.dimension.has_skylight() {
            // `DaylightDetectorBlock.getTicker` is absent. Players can
            // still flip a detector and update its strength immediately.
            self.redstone.daylight_due.clear();
            return;
        }
        for p in std::mem::take(&mut self.redstone.daylight_due) {
            let Some(Component::Daylight { power, inverted }) = self.get_block(p).and_then(r::component) else {
                continue;
            };
            // Unknown skylight beside unloaded terrain keeps the output.
            if let Some(value) = self.daylight_power(p, inverted)
                && value != power
            {
                self.edit(p, r::daylight(value, inverted), false);
            }
            self.schedule_daylight(p);
            self.flush_redstone_changes();
        }
    }

    /// The daylight detector's next tick, at the next game time divisible by
    /// 20 (`DaylightDetectorBlock.tickEntity`'s `getGameTime() % 20 == 0`).
    fn schedule_daylight(&mut self, p: IVec3) {
        let delay = 20 - self.redstone.tick % 20;
        self.schedule_redstone(p, delay, 0);
    }

    /// R15c: the redstone parts of `getStateForPlacement` for a player
    /// placing `block` at `p`: a lamp lit, a trapdoor or fence gate open and
    /// powered, a crafter triggered, a head or shelf powered by the signal
    /// there (doors already are, in `session::placement`). Other placements
    /// (`/setblock`, structures) keep the state given, as in Java.
    pub fn placed_redstone_state(&mut self, p: IVec3, block: Block) -> Block {
        let powered = self.redstone_power(p) > 0;
        match r::component(block) {
            Some(Component::Lamp(_)) => return if powered { Block(1211) } else { r::LAMP },
            Some(Component::Trapdoor { facing, top, iron, .. }) => {
                return keep_wood(block, r::trapdoor(facing, powered, top, iron));
            }
            _ => {}
        }
        if block.is_gate()
            && let Some(Shaped::Gate { facing, open }) = block.shaped()
        {
            return if open != powered { block.toggled(facing) } else { block };
        }
        if let Some(s) = super::crafter::decode(block) {
            return super::crafter::encode(super::crafter::State { triggered: powered, ..s });
        }
        if let Some(s) = super::skulls::decode(block).filter(|s| s.kind.animated()) {
            return super::skulls::encode(super::skulls::Skull { powered, ..s });
        }
        if let Some(s) = super::wood::shelves::shelf(block) {
            return super::wood::shelves::Shelf { powered, ..s }.block();
        }
        block
    }

    /// R15c: `Block.setPlacedBy` after a player places the block at `p`
    /// (`BlockItem.place`; `/setblock` doesn't run it): a repeater or
    /// comparator that should turn on ticks in 1 (`DiodeBlock`); a tripwire
    /// hook calculates its line (R15d). A trapdoor or gate that
    /// [`World::placed_redstone_state`] opened keeps its `POWERED`, which
    /// setting the block forgot, so it closes when the power goes.
    pub fn redstone_placed_by(&mut self, p: IVec3) {
        let Some(b) = self.get_block(p) else { return };
        // `CrafterBlock.setPlacedBy`: only item placement schedules a
        // craft from an already triggered state. Copies just keep the latch.
        if !self.remote && super::crafter::decode(b).is_some_and(|s| s.triggered) {
            return self.schedule_redstone(p, super::crafter::CRAFTING_TICK_DELAY, priority::NORMAL);
        }
        // R15d: `TripWireHookBlock.setPlacedBy`: `calculateState`.
        if super::gadgets::is_hook(b) {
            return self.tripwire_placed(p, b);
        }
        // v1.5 Track 4: `CommandBlock.setPlacedBy`.
        if super::command_block::owns(b.0) {
            return self.command_block_placed_by(p);
        }
        let turn_on = match r::component(b) {
            Some(Component::Repeater { facing, on: false, .. }) => self.diode_input(p, facing) > 0,
            Some(Component::Comparator { facing, subtract, on: false }) => {
                self.comparator_turns_on(p, facing, subtract)
            }
            Some(Component::Trapdoor { open: true, .. }) => {
                self.redstone.powered.insert(p);
                false
            }
            _ => false,
        };
        if b.is_gate() && matches!(b.shaped(), Some(Shaped::Gate { open: true, .. })) {
            self.redstone.powered.insert(p);
        }
        if turn_on {
            self.schedule_redstone(p, 1, priority::NORMAL);
        }
    }
}

/// v1.0 Track 3: entry counts for the long-session soak (`crate::soak`).
impl RedstoneState {
    pub(super) fn soak_counts(&self, out: &mut super::diagnostics::Counts) {
        let sum = |m: &FxHashMap<IVec3, Vec<IVec3>>| m.values().map(Vec::len).sum::<usize>();
        out.extend([
            ("redstone.contacts", self.contacts.len()),
            ("redstone.updates", self.updates.len()),
            ("redstone.queued", self.queued.len()),
            ("redstone.pending", self.pending.len()),
            ("redstone.idle", self.idle.len()),
            ("redstone.scheduled", self.scheduled.len()),
            ("redstone.suspended", self.suspended.values().map(Vec::len).sum()),
            ("redstone.sleeping_updates", sum(&self.sleeping_updates)),
            ("redstone.sleeping_changes", self.sleeping_changes.values().map(Vec::len).sum()),
            ("redstone.unloaded_at", self.unloaded_at.len()),
            ("redstone.cart_signal", self.cart_signal.len()),
            ("redstone.frame_signal", self.frame_signal.len()),
            ("redstone.toggles", self.toggles.len()),
            ("redstone.comparator", self.comparator.len()),
            ("redstone.powered", self.powered.len()),
            ("redstone.changed", self.changed.len()),
            ("redstone.changed_set", self.changed_set.len()),
        ]);
        self.order.soak_counts(out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::Stack;
    use crate::item::Item;
    use crate::world::chunk::ChunkData;
    use crate::world::terrain::Generator;
    use std::sync::Arc;

    const AT: IVec3 = IVec3::new(8, 145, 8);
    fn world() -> World {
        let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        w
    }
    fn put(w: &mut World, p: IVec3, b: Block) {
        assert!(w.edit(p, b, false));
    }
    fn ticks(w: &mut World, n: usize) {
        for _ in 0..n {
            w.tick_redstone();
        }
    }
    fn on(w: &World, p: IVec3) -> bool {
        matches!(
            w.get_block(p).and_then(r::component),
            Some(Component::Repeater { on: true, .. } | Component::Torch { lit: true, .. } | Component::Lamp(true))
        )
    }
    fn supported(w: &mut World, p: IVec3, b: Block) {
        put(w, p - IVec3::Y, Block::STONE);
        put(w, p, b);
    }

    #[test]
    fn copied_ticks_keep_priority_and_source_order_across_clocks_and_saves() {
        use crate::world::composter;
        let mut source = world();
        let mut target = world();
        ticks(&mut source, 11);
        ticks(&mut target, 3);
        let cells = [AT, AT + IVec3::X, AT + 2 * IVec3::X];
        let b = composter::state(7);
        for p in cells {
            assert!(source.place_by_command(p, b, true));
            assert!(target.place_by_command(p, b, true));
        }
        source.schedule_redstone(cells[2], 7, priority::NORMAL);
        source.schedule_redstone(cells[0], 7, priority::NORMAL);
        source.schedule_redstone(cells[1], 7, priority::HIGH);
        ticks(&mut source, 3);
        let mut copied = CopiedTicks::default();
        for p in cells {
            copied.capture(&source, p, p, b);
        }
        copied.apply(&mut target);
        let saved = target.redstone_to_string();
        target.load_redstone(&saved);
        target.trace_redstone(true);
        ticks(&mut target, 3);
        assert!(cells.iter().all(|&p| target.get_block(p) == Some(b)));
        target.tick_redstone();
        let order = target
            .take_redstone_trace()
            .into_iter()
            .filter_map(|entry| match entry {
                order::Traced::Tick(p, block) if block == b => Some(p),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(order, [cells[1], cells[2], cells[0]]);
    }

    #[test]
    fn strict_fire_copies_keep_a_fresh_timer_or_the_current_destinations_timer() {
        let mut w = world();
        let fresh = AT + IVec3::X;
        let existing = AT + 2 * IVec3::X;
        for p in [AT, existing] {
            assert!(w.place_by_command(p, Block::FIRE, true));
        }
        w.schedule_fire_in(AT, 13);
        w.schedule_fire_in(existing, 6);
        let original = w.fire.pending[&existing];
        let mut copied = CopiedTicks::default();
        for p in [fresh, existing] {
            copied.capture(&w, AT, p, Block::FIRE);
            w.place_copy_barrier(p, Block::FIRE, false);
            assert!(w.place_by_command(p, Block::FIRE, true));
        }
        copied.apply(&mut w);
        assert_eq!(w.fire.pending[&fresh].due, w.fire.pending[&AT].due);
        assert_eq!(w.fire.pending[&existing], original);
    }

    #[test]
    fn strict_idle_blocks_survive_reopening_without_disabling_old_save_repair() {
        use crate::world::{composter, copper, frog_blocks, frosted_ice, sniffer_egg};
        let rod = copper::encode(copper::Copper {
            family: copper::Family::Rod,
            stage: copper::Stage::Oxidized,
            local: 12,
            waxed: false,
        });
        let mut w = world();
        let blocks = [
            composter::state(7),
            r::observer(2, true),
            rod,
            sniffer_egg::EGG,
            frog_blocks::FROGSPAWN,
            frosted_ice::FIRST,
            Block::FIRE,
        ];
        let positions = std::array::from_fn::<_, 7, _>(|i| AT + IVec3::X * i as i32);
        for (p, b) in positions.into_iter().zip(blocks) {
            assert!(w.place_by_command(p, b, true));
        }
        let saved = w.redstone_to_string();
        let reopen = |timers: &str| {
            let mut restored = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
            restored.load_redstone(timers);
            for (chunk, data) in w.modified_chunks() {
                restored.insert_chunk(chunk, data, true);
            }
            restored
        };
        let mut still = reopen(&saved);
        let repaired = reopen("v2,0,0");
        for (p, b) in positions.into_iter().zip(blocks) {
            assert_eq!(still.get_block(p), Some(b));
            let scheduled = |world: &World| world.redstone_tick_scheduled(p) || world.fire.pending.contains_key(&p);
            assert!(!scheduled(&still), "strict {b:?}");
            assert!(scheduled(&repaired), "legacy {b:?}");
        }
        ticks(&mut still, 24);
        assert_eq!(still.get_block(AT), Some(blocks[0]));
        // A copied timer becomes real work, even for an intentionally
        // idle block. Ordinary replacement should also start a new timer.
        still.schedule_redstone(AT, 4, priority::NORMAL);
        assert!(still.place_by_command(positions[2], Block::AIR, true));
        assert!(still.place_by_command(positions[2], rod, false));
        let mut running = reopen(&still.redstone_to_string());
        ticks(&mut running, 4);
        assert_eq!(running.get_block(AT), Some(composter::state(8)));
        assert!(running.redstone_tick_scheduled(positions[2]));
    }

    #[test]
    fn frosted_ice_waits_for_an_actual_notification_from_frosted_ice() {
        use crate::world::frosted_ice::frosted_ice;
        let mut w = world();
        let p = AT + IVec3::X;
        let ice = frosted_ice(0);
        assert!(w.set_block(p, ice));
        for flags in [flags::UPDATE_CLIENTS, flags::UPDATE_CLIENTS | flags::UPDATE_KNOWN_SHAPE, flags::STRICT] {
            assert!(w.place_by_command(AT, ice, true));
            assert!(w.edit_exact_flags(AT, Block::AIR, flags));
            assert_eq!(w.get_block(p), Some(ice), "flags {flags}");
        }
        assert!(w.place_by_command(AT, ice, true));
        let old = w.before_command(AT).unwrap();
        assert!(w.place_by_command(AT, Block::AIR, false));
        w.updated_by_command(AT, old); // ServerLevel sends AIR.
        assert_eq!(w.get_block(p), Some(ice));
        assert!(w.place_by_command(AT, ice, true));
        assert!(w.set_block(AT, Block::AIR)); // Level sends the old block.
        assert_eq!(w.get_block(p), Some(Block::WATER));
    }

    #[test]
    fn known_shapes_can_still_run_on_place_but_strict_writes_do_not() {
        use crate::world::{composter, copper, frog_blocks, frosted_ice, pumpkin_blocks, scaffolding, sniffer_egg};
        let rod = copper::encode(copper::Copper {
            family: copper::Family::Rod,
            stage: copper::Stage::Oxidized,
            local: 12,
            waxed: false,
        });
        let mut w = world();
        for b in [
            sniffer_egg::EGG,
            frog_blocks::FROGSPAWN,
            frosted_ice::FIRST,
            rod,
            composter::state(7),
            scaffolding::state(7, true, false),
        ] {
            assert!(w.place_by_command(AT, b, true));
            assert_eq!(w.get_block(AT), Some(b));
            assert!(!w.redstone_tick_scheduled(AT), "{b:?}");
            assert!(w.place_by_command(AT, Block::AIR, true));
            assert!(w.edit_exact_flags(AT, b, flags::UPDATE_CLIENTS | flags::UPDATE_KNOWN_SHAPE));
            assert_eq!(w.get_block(AT), Some(b));
            assert!(w.redstone_tick_scheduled(AT), "{b:?}");
            assert!(w.place_by_command(AT, Block::AIR, true));
        }
        put(&mut w, AT + IVec3::X, Block::SNOW);
        put(&mut w, AT + IVec3::X * 2, Block::SNOW);
        assert!(w.place_by_command(AT, pumpkin_blocks::CARVED, true));
        assert_eq!(w.get_block(AT), Some(pumpkin_blocks::CARVED));
        assert!(w.golem_summons.is_empty());
        assert!(w.place_by_command(AT, Block::FIRE, true));
        assert!(w.fire_ticks(&|_| true).is_empty());
        assert!(w.place_by_command(AT, pumpkin_blocks::CARVED, false));
        assert_eq!(w.get_block(AT), Some(Block::AIR));
        assert_eq!(w.golem_summons.len(), 1);
        assert!(w.edit_exact_flags(AT, Block::FIRE, flags::UPDATE_CLIENTS | flags::UPDATE_KNOWN_SHAPE));
        assert_eq!(w.fire_ticks(&|_| true).len(), 1);
    }

    /// R15d (AUT-01a): `/setblock` of a powered lever places it with
    /// `UPDATE_CLIENTS` and runs `updateNeighboursOnBlockSet`: only its own
    /// six neighbours hear it, so a lamp beside the block it stands on
    /// stays dark, where a player's pull (`LeverBlock.pull`) also updates
    /// around the support. A plain edit (`setBlock(…, 3)`) is the same.
    #[test]
    fn a_switch_written_powered_updates_only_its_own_neighbours() {
        for command in [true, false] {
            let mut w = world();
            put(&mut w, AT, Block::STONE);
            put(&mut w, AT + IVec3::X, r::LAMP);
            put(&mut w, AT + IVec3::Y + IVec3::Z, r::LAMP);
            if command {
                assert!(w.set_block_by_command(AT + IVec3::Y, r::lever(0, true)));
            } else {
                put(&mut w, AT + IVec3::Y, r::lever(0, true));
            }
            ticks(&mut w, 4);
            assert!(on(&w, AT + IVec3::Y + IVec3::Z), "the lever's own neighbour lights");
            assert!(!on(&w, AT + IVec3::X), "the support's neighbour hears nothing");
            assert_eq!(w.redstone_power(AT + IVec3::X), 15, "though it is powered");
            assert!(w.use_redstone(AT + IVec3::Y));
            assert!(w.use_redstone(AT + IVec3::Y));
            ticks(&mut w, 1);
            assert!(on(&w, AT + IVec3::X), "a pull updates around the support");
        }
    }

    /// R15c (difference 8 of the update-order record): a shape update's
    /// `setBlock` passes `updateLimit - 1` on, and at 0 sends none.
    #[test]
    fn shape_updates_stop_at_javas_update_limit() {
        let mut w = world();
        let shapes =
            |w: &mut World| w.take_redstone_trace().iter().filter(|t| matches!(t, order::Traced::Shape(..))).count();
        w.trace_redstone(true);
        put(&mut w, AT, Block::STONE);
        assert_eq!(shapes(&mut w), 6);
        assert!(w.set_block_limited(AT, Block::DIRT, flags::UPDATE_ALL, 1));
        assert_eq!(shapes(&mut w), 6);
        assert!(w.set_block_limited(AT, Block::STONE, flags::UPDATE_ALL, 0));
        assert_eq!(shapes(&mut w), 0);
        // An observer watching the cell misses a change made at the limit.
        let observer = AT + IVec3::X;
        put(&mut w, observer, r::observer(Facing::West as u8, false));
        ticks(&mut w, 4);
        assert!(w.set_block_limited(AT, Block::DIRT, flags::UPDATE_ALL, 0));
        assert!(!w.redstone_tick_scheduled(observer));
        assert!(w.set_block_limited(AT, Block::STONE, flags::UPDATE_ALL, 1));
        assert!(w.redstone_tick_scheduled(observer));
    }

    /// R15c (difference 3 of the update-order record): blocks without a
    /// ported placement check run Java's own `onPlace` at once, with nothing
    /// at the next tick: a hopper beside a signal is disabled as it is set,
    /// TNT primes; a lamp set without `getStateForPlacement` (`/setblock`)
    /// waits for an update while a player's is lit; a daylight detector
    /// ticks on game times divisible by 20; a powered lectern's removal
    /// updates around the block below it (`updateBelow`).
    #[test]
    fn placement_runs_javas_on_place_and_sources_update_their_own_neighbours() {
        let mut w = world();
        put(&mut w, AT - IVec3::X, r::REDSTONE_BLOCK);
        put(&mut w, AT, r::hopper(0, false));
        assert_eq!(w.get_block(AT), Some(r::hopper(0, true)));
        let tnt = AT + IVec3::Z * 3;
        put(&mut w, tnt - IVec3::X, r::REDSTONE_BLOCK);
        put(&mut w, tnt, Block::TNT);
        assert_eq!(w.get_block(tnt), Some(Block::AIR));
        assert!(w.primed_tnt.contains(&(tnt, false)));
        let lamp = AT + IVec3::Z * 6;
        put(&mut w, lamp - IVec3::X, r::REDSTONE_BLOCK);
        put(&mut w, lamp, r::LAMP);
        ticks(&mut w, 2);
        assert_eq!(w.get_block(lamp), Some(r::LAMP), "no placement check for a plain edit");
        assert_eq!(w.placed_redstone_state(lamp, r::LAMP), Block(1211), "a player's is lit");
        let detector = AT + IVec3::X * 4;
        put(&mut w, detector, r::daylight(0, false));
        assert_eq!(w.redstone.pending[&TickKey::Cell(detector)].due % 20, 0);
        let lectern = AT + IVec3::Z * 9;
        put(&mut w, lectern, crate::world::workstations::lectern_state(Facing::North, true, true));
        w.trace_redstone(true);
        put(&mut w, lectern, Block::AIR);
        let beside_below = lectern - IVec3::Y + IVec3::X;
        assert!(
            w.take_redstone_trace().iter().any(|t| matches!(t, order::Traced::Neighbor(q, _) if *q == beside_below)),
            "the block below hears its neighbours change"
        );
    }

    #[test]
    fn wire_decays_fifteen_steps_and_clears_loops_without_recursion() {
        let mut w = world();
        for i in 0..17 {
            supported(&mut w, AT + IVec3::X * i, r::WIRE);
        }
        put(&mut w, AT - IVec3::X, r::REDSTONE_BLOCK);
        ticks(&mut w, 1);
        for i in 0..17 {
            assert_eq!(w.get_block(AT + IVec3::X * i), Some(r::wire(15u8.saturating_sub(i as u8))));
        }
        put(&mut w, AT - IVec3::X, Block::AIR);
        ticks(&mut w, 1);
        for i in 0..17 {
            assert_eq!(w.get_block(AT + IVec3::X * i), Some(r::WIRE));
        }
        ticks(&mut w, 1);
        assert_eq!(w.redstone_updates_last_tick(), 0, "idle circuits cost no updates");
    }

    #[test]
    fn weak_and_strong_power_do_not_chain_through_conductors() {
        let mut w = world();
        put(&mut w, AT, Block::STONE);
        put(&mut w, AT + IVec3::Y, r::lever(0, true));
        assert_eq!(w.redstone_power(AT + IVec3::X), 15, "lever strongly powers its support");
        put(&mut w, AT + IVec3::X, Block::STONE);
        assert_eq!(w.redstone_power(AT + IVec3::X * 2), 0, "conduction stops after one solid block");
        put(&mut w, AT + IVec3::Y, r::REDSTONE_BLOCK);
        assert_eq!(w.redstone_power(AT + IVec3::X), 0, "redstone block emits only weak power");
        assert_eq!(w.redstone_power(AT + IVec3::Y + IVec3::X), 15);
    }

    #[test]
    fn a_powered_support_only_relays_through_a_conductor() {
        let mut w = world();
        // Set up the same strong input without ticking the piston or TNT.
        w.edit_exact_flags(AT + IVec3::Y, r::lever(0, true), flags::STRICT);
        for (block, expected) in [
            (Block::STONE, 15),
            (Block::BARRIER, 15),
            (Block::SOUL_SAND, 15),
            (crate::world::overworld_blocks::MUD, 15),
            (Block::GLOWSTONE, 0),
            (crate::world::overworld_blocks::SEA_LANTERN, 0),
            (Block::TNT, 0),
            (r::OBSERVER, 0),
            (r::PISTON, 0),
            (r::STICKY_PISTON, 0),
        ] {
            w.edit_exact_flags(AT, block, flags::STRICT);
            assert_eq!(w.signal_from(AT, IVec3::X, true), expected, "{}", block.name());
        }
        // Its own weak signal survives even though the block cannot relay.
        w.edit_exact_flags(AT, r::REDSTONE_BLOCK, flags::STRICT);
        assert!(!w.conducts(AT));
        assert_eq!(w.signal_from(AT, IVec3::X, true), 15);
    }

    #[test]
    fn wire_shape_and_wire_power_use_different_positions_for_the_block_above() {
        let mut w = world();
        let lid = AT + IVec3::Y;
        let step = AT + IVec3::X;
        w.edit_exact_flags(AT - IVec3::Y, Block::STONE, flags::STRICT);
        w.edit_exact_flags(AT, r::WIRE, flags::STRICT);
        w.edit_exact_flags(step, Block::STONE, flags::STRICT);
        w.edit_exact_flags(step + IVec3::Y, r::wire(10), flags::STRICT);
        w.edit_exact_flags(lid, crate::world::shulker_box::item_state(None), flags::STRICT);
        assert_eq!(w.wire_target(AT), 0);
        w.set_shulker_viewers(&[lid]);
        w.tick_shulker_boxes();
        // Reinstall the input after the opening box's neighbour updates.
        w.edit_exact_flags(step + IVec3::Y, r::wire(10), flags::STRICT);
        assert!(!w.conducts(lid));
        assert_eq!(w.wire_target(AT), 9);
        assert_ne!(w.wire_connections(AT)[Facing::East as usize], 2);
    }

    #[test]
    fn slime_blocks_conduct_like_solid_blocks() {
        let mut w = world();
        put(&mut w, AT, crate::world::stone_blocks::SLIME_BLOCK);
        put(&mut w, AT + IVec3::Y, r::lever(0, true));
        assert_eq!(w.redstone_power(AT + IVec3::X), 15, "lever strongly powers slime");
        put(&mut w, AT, crate::world::stone_blocks::TINTED_GLASS);
        assert_eq!(w.redstone_power(AT + IVec3::X), 0, "tinted glass never conducts");
        // Chests have an inset collision shape, so they don't conduct either.
        use crate::world::copper::{Family, Stage, block};
        for chest in [
            Block::CHEST,
            block(Family::Chest, Stage::Exposed, 0),
            crate::world::utilities::TRAPPED_CHEST,
            crate::world::utilities::ENDER_CHEST,
        ] {
            w.set_block(AT, chest);
            assert_eq!(w.redstone_power(AT + IVec3::X), 0, "{chest:?} doesn't conduct");
        }
    }

    #[test]
    fn powered_wire_strongly_powers_its_support_and_pointed_solid() {
        let mut w = world();
        // A placed wire takes its power at once (`RedStoneWireBlock.onPlace`),
        // so feed it 9 through six wires from a redstone block.
        for i in 0..7 {
            supported(&mut w, AT - IVec3::X * i, r::WIRE);
        }
        put(&mut w, AT - IVec3::X * 7, r::REDSTONE_BLOCK);
        assert_eq!(w.get_block(AT), Some(r::wire(9)));
        put(&mut w, AT + IVec3::X, Block::STONE);
        assert_eq!(w.redstone_power(AT - IVec3::Y + IVec3::Z), 9);
        assert_eq!(w.redstone_power(AT + IVec3::X * 2), 9);
        assert_eq!(w.redstone_power(AT + IVec3::Y), 0);
    }

    #[test]
    fn torch_inverts_after_two_game_ticks_and_burns_out_after_eight_toggles() {
        let mut w = world();
        supported(&mut w, AT, r::TORCH);
        // Edits between ticks update synchronously, so a torch inverts on
        // the second tick after its input changes, as in Java. The lever is
        // pulled (`LeverBlock.pull` updates around its support, the torch's
        // block); R15d: one merely written powered updates only its own
        // neighbours, as Java's `setBlock` does.
        let lever = AT - IVec3::Y + IVec3::X;
        put(&mut w, lever, r::lever(3, false));
        for n in 0..8 {
            assert!(w.use_redstone(lever));
            ticks(&mut w, 1);
            assert!(on(&w, AT));
            ticks(&mut w, 1);
            assert!(!on(&w, AT));
            assert!(w.use_redstone(lever));
            ticks(&mut w, 2);
            assert_eq!(on(&w, AT), n < 7);
        }
        // `RedstoneTorchBlock.tick`: the eighth toggle in 60 ticks schedules
        // a 160-tick tick, which relights it once the toggles age out.
        assert_eq!(w.redstone.toggles.iter().filter(|t| t.0 == AT).count(), 8);
        assert_eq!(w.take_env_cues(), vec![(AT, crate::env_cues::Cue::RedstoneTorchBurnout)]);
        ticks(&mut w, 157);
        assert!(!on(&w, AT));
        ticks(&mut w, 1);
        assert!(on(&w, AT));
    }

    #[test]
    fn repeaters_delay_lock_and_stretch_short_pulses() {
        let mut w = world();
        supported(&mut w, AT, r::repeater(Facing::East, 3, false));
        put(&mut w, AT - IVec3::X, r::REDSTONE_BLOCK);
        // Edits update synchronously: the 6-tick delay counts from the edit.
        ticks(&mut w, 5);
        assert!(!on(&w, AT));
        ticks(&mut w, 1);
        assert!(on(&w, AT));
        supported(&mut w, AT + IVec3::Z, r::repeater(Facing::North, 1, true));
        put(&mut w, AT + IVec3::Z * 2, r::REDSTONE_BLOCK);
        assert!(w.repeater_locked(AT));
        put(&mut w, AT - IVec3::X, Block::AIR);
        ticks(&mut w, 10);
        assert!(on(&w, AT));
        put(&mut w, AT + IVec3::Z, Block::AIR);
        ticks(&mut w, 7);
        assert!(!on(&w, AT));
        put(&mut w, AT - IVec3::X, r::REDSTONE_BLOCK);
        ticks(&mut w, 1);
        put(&mut w, AT - IVec3::X, Block::AIR);
        ticks(&mut w, 6);
        assert!(on(&w, AT), "scheduled rising edges survive short input pulses");
        ticks(&mut w, 6);
        assert!(!on(&w, AT));
    }

    /// v1.0 second gap round R15 (AUT-01a): `LOCKED` is a stored state
    /// (14270–14301): side shape updates store it, observers see it change,
    /// placement takes it, rotation and power changes keep it, and it saves.
    #[test]
    fn repeater_locks_are_stored_seen_by_observers_and_saved() {
        let mut w = world();
        supported(&mut w, AT, r::repeater(Facing::East, 2, false));
        assert!(!r::is_locked(w.get_block(AT).unwrap()));
        // An observer above watches the repeater (`facing` down).
        put(&mut w, AT + IVec3::Y, r::observer(5, false));
        ticks(&mut w, 6);
        let observer_on = |w: &World| {
            matches!(w.get_block(AT + IVec3::Y).and_then(r::component), Some(Component::Observer { on: true, .. }))
        };
        assert!(!observer_on(&w));
        // A powered repeater pointing into its side locks it.
        supported(&mut w, AT + IVec3::Z, r::repeater(Facing::North, 1, true));
        let locked = w.get_block(AT).unwrap();
        assert!(r::is_locked(locked) && w.repeater_locked(AT));
        assert_eq!(r::component(locked), Some(Component::Repeater { facing: Facing::East, delay: 2, on: false }));
        assert_eq!(locked.base(), r::REPEATER);
        ticks(&mut w, 2);
        assert!(observer_on(&w), "the lock change is a block change the observer sees");
        // Placing beside a powered side diode takes the lock
        // (`getStateForPlacement`).
        assert!(r::is_locked(w.placed_repeater(AT, r::repeater(Facing::East, 1, false))));
        assert!(!r::is_locked(w.placed_repeater(AT + IVec3::X * 3, r::repeater(Facing::East, 1, false))));
        // Rotation and the delay keep it.
        assert!(r::is_locked(locked.with_facing(Facing::West)));
        assert!(w.use_redstone(AT));
        assert!(r::is_locked(w.get_block(AT).unwrap()));
        // It survives a save and reload.
        let mut restored = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        for (c, data) in w.modified_chunks() {
            restored.insert_chunk(c, data, false);
        }
        assert_eq!(restored.get_block(AT), w.get_block(AT));
        // Removing the side diode unlocks it.
        put(&mut w, AT + IVec3::Z, Block::AIR);
        assert!(!r::is_locked(w.get_block(AT).unwrap()));
        assert_eq!(r::with_lock(Block::STONE, true), Block::STONE);
        assert_eq!((r::LOCKED_FIRST, r::LOCKED_LAST), (14270, 14301), "R15's reserved states");
        assert_eq!(r::with_lock(Block(1193), true).0, 14301);
        assert_eq!(r::with_lock(Block(14301), false).0, 1193);
    }

    #[test]
    fn unloaded_due_ticks_sleep_until_chunk_load_and_keep_v1_saves() {
        let mut w = world();
        supported(&mut w, AT, r::STONE_BUTTON);
        assert!(w.use_redstone(AT));
        let chunk = super::super::chunk::chunk_of(AT);
        let data = w.chunks[&chunk].data.clone();
        let key = TickKey::Cell(AT);
        let deadline = w.redstone.pending[&key];
        w.remove_chunk(chunk);
        ticks(&mut w, 20);
        assert_eq!(w.redstone.pending[&key], deadline);
        assert!(w.redstone.scheduled.is_empty());
        assert_eq!(w.redstone.suspended[&chunk].len(), 1);
        ticks(&mut w, 100);
        assert_eq!(w.redstone.last_updates, 0, "idle unloaded ticks do no work");
        assert_eq!(w.redstone.pending[&key], deadline);
        let saved = w.redstone_to_string();
        // Java saves scheduled ticks as delays; unloaded time doesn't count.
        assert!(saved.contains("t,8,145,8,20,0,"), "unloaded work keeps its remaining delay: {saved}");
        let mut restored = world();
        restored.remove_chunk(chunk);
        restored.load_redstone(&saved);
        ticks(&mut restored, 50);
        assert!(restored.redstone.scheduled.is_empty());
        restored.insert_chunk(chunk, data.clone(), true);
        // The restored tick keeps its 20-tick delay from when the chunk loads.
        ticks(&mut restored, 19);
        assert!(restored.redstone.pending.contains_key(&key), "released early after restore");
        ticks(&mut restored, 1);
        assert_eq!(restored.get_block(AT), Some(r::STONE_BUTTON));
        assert!(!restored.redstone.pending.contains_key(&key));
        assert!(restored.redstone.suspended.is_empty());
        w.insert_chunk(chunk, data, true);
        // Replacing the button invalidates the suspended tick's family/sequence.
        put(&mut w, AT, r::LAMP);
        ticks(&mut w, 1);
        assert_eq!(w.get_block(AT), Some(r::LAMP));
    }

    #[test]
    fn comparators_compare_subtract_and_read_container_fullness() {
        let mut w = world();
        supported(&mut w, AT, r::comparator(Facing::East, false, false));
        put(&mut w, AT - IVec3::X, Block::CHEST);
        w.chest_mut(AT - IVec3::X).unwrap().slots[0] = Some(Stack::new(Item::DIAMOND, 64));
        assert_eq!(w.container_signal(AT - IVec3::X), Some(1));
        ticks(&mut w, 3);
        assert_eq!(w.redstone_power(AT + IVec3::X), 1);
        // A redstone block on the side reads 15 (`getControlInputSignal`).
        put(&mut w, AT + IVec3::Z, r::REDSTONE_BLOCK);
        assert_eq!(w.comparator_target(AT, Facing::East, false), 0);
        assert_eq!(w.comparator_target(AT, Facing::East, true), 0);
        put(&mut w, AT + IVec3::Z, Block::AIR);
        assert_eq!(w.comparator_target(AT, Facing::East, false), 1);
        w.chest_mut(AT - IVec3::X).unwrap().slots.fill(Some(Stack::new(Item::DIAMOND, 64)));
        assert_eq!(w.container_signal(AT - IVec3::X), Some(15));
    }

    /// R15c (difference 4 of the update-order record): a container's
    /// change is `BlockEntity.setChanged`: comparators beside it hear it
    /// when the operation returns, inside the tick, and its other
    /// neighbours hear nothing (a piston beside a chest isn't a BUD for its
    /// contents). The waiting kind survives a save.
    #[test]
    fn container_changes_reach_only_comparators_in_the_same_tick() {
        let mut w = world();
        let chest = AT - IVec3::X;
        supported(&mut w, AT, r::comparator(Facing::East, false, false));
        put(&mut w, chest, Block::CHEST);
        supported(&mut w, chest + IVec3::Z, r::WIRE);
        ticks(&mut w, 3);
        w.trace_redstone(true);
        w.chest_mut(chest).unwrap().slots[0] = Some(Stack::new(Item::DIAMOND, 64));
        // A save between ticks keeps the waiting comparator update.
        let save = w.redstone_to_string();
        assert!(save.contains(&format!("|o,{},{},{}", chest.x, chest.y, chest.z)), "{save}");
        w.flush_redstone_changes();
        let neighbours: Vec<IVec3> = w
            .take_redstone_trace()
            .into_iter()
            .filter_map(|t| match t {
                order::Traced::Neighbor(q, _) => Some(q),
                _ => None,
            })
            .collect();
        assert_eq!(neighbours, vec![AT], "only the comparator hears it");
        let due = w.redstone.pending[&TickKey::Cell(AT)].due;
        assert_eq!(due, w.redstone.tick + 2, "scheduled as Java's `scheduleTick(pos, 2)` at the change");
        ticks(&mut w, 2);
        assert_eq!(w.redstone_power(AT + IVec3::X), 1);
        // A signal change (a sensor's) still updates every neighbour.
        w.redstone_changed(chest);
        w.flush_redstone_changes();
        assert!(
            w.take_redstone_trace()
                .iter()
                .any(|t| matches!(t, order::Traced::Neighbor(q, _) if *q == chest + IVec3::Z))
        );
        let mut restored = world();
        for (pos, slot) in &w.chunks {
            restored.insert_chunk(*pos, slot.data.clone(), true);
        }
        restored.load_redstone(&save);
        assert_eq!(restored.redstone.changed, vec![chest]);
        assert_eq!(restored.redstone.changed_set.get(&chest), Some(&false));
    }

    #[test]
    fn comparators_read_an_item_frame_on_the_far_side_of_a_conductor() {
        let mut w = world();
        supported(&mut w, AT, r::comparator(Facing::East, false, false));
        put(&mut w, AT - IVec3::X, Block::STONE);
        let frame = (AT - IVec3::X * 2, IVec3::NEG_X);
        // A frame facing the comparator, or hung elsewhere, doesn't count.
        w.refresh_frame_signals([((frame.0, IVec3::X), 5), ((frame.0, IVec3::Y), 6)]);
        ticks(&mut w, 3);
        assert_eq!(w.redstone_power(AT + IVec3::X), 0);
        // `ItemFrame.getAnalogOutput`: rotation 3 reads 4.
        w.refresh_frame_signals([(frame, 4)]);
        ticks(&mut w, 3);
        assert_eq!(w.redstone_power(AT + IVec3::X), 4);
        put(&mut w, AT - IVec3::X, Block::GLOWSTONE);
        ticks(&mut w, 3);
        assert_eq!(w.redstone_power(AT + IVec3::X), 0, "no frame reading through glowstone");
        put(&mut w, AT - IVec3::X, Block::BARRIER);
        ticks(&mut w, 3);
        assert_eq!(w.redstone_power(AT + IVec3::X), 4, "a transparent barrier conducts");
        // The larger of the frame and a container behind it.
        put(&mut w, frame.0, Block::CHEST);
        w.chest_mut(frame.0).unwrap().slots.fill(Some(Stack::new(Item::DIAMOND, 64)));
        ticks(&mut w, 3);
        assert_eq!(w.redstone_power(AT + IVec3::X), 15);
        put(&mut w, frame.0, Block::AIR);
        w.refresh_frame_signals([]);
        ticks(&mut w, 3);
        assert_eq!(w.redstone_power(AT + IVec3::X), 0, "a removed frame stops the signal");
    }

    #[test]
    fn lamp_delays_turning_off_and_tnt_primes_once() {
        let mut w = world();
        put(&mut w, AT, r::LAMP);
        put(&mut w, AT - IVec3::X, r::REDSTONE_BLOCK);
        ticks(&mut w, 1);
        assert!(on(&w, AT));
        put(&mut w, AT - IVec3::X, Block::AIR);
        // `RedstoneLampBlock`: off four ticks after the edit.
        ticks(&mut w, 3);
        assert!(on(&w, AT));
        ticks(&mut w, 1);
        assert!(!on(&w, AT));
        put(&mut w, AT, Block::TNT);
        put(&mut w, AT - IVec3::X, r::REDSTONE_BLOCK);
        ticks(&mut w, 10);
        assert_eq!(w.primed_tnt, vec![(AT, false)]);
    }

    #[test]
    fn powered_tnt_stays_a_block_without_tnt_explodes() {
        let mut w = world();
        w.rules.tnt_explodes = false;
        put(&mut w, AT, Block::TNT);
        put(&mut w, AT - IVec3::X, r::REDSTONE_BLOCK);
        ticks(&mut w, 10);
        assert!(w.primed_tnt.is_empty());
        assert_eq!(w.get_block(AT), Some(Block::TNT), "Java's `TntBlock.prime` fails, leaving the block");
    }

    #[test]
    fn ticks_cancel_on_replacement_and_round_trip_with_toggles_and_queues() {
        let mut w = world();
        supported(&mut w, AT, r::repeater(Facing::East, 4, false));
        put(&mut w, AT - IVec3::X, r::REDSTONE_BLOCK);
        ticks(&mut w, 2);
        let save = w.redstone_to_string();
        let mut restored = world();
        for (pos, slot) in &w.chunks {
            restored.insert_chunk(*pos, slot.data.clone(), true);
        }
        restored.load_redstone(&save);
        ticks(&mut restored, 5);
        assert!(!on(&restored, AT));
        ticks(&mut restored, 1);
        assert!(on(&restored, AT));
        // R15c: a player's lamp is lit by `getStateForPlacement` (a plain
        // edit, `/setblock`, waits for a neighbour update, as in Java).
        let lamp = w.placed_redstone_state(AT, r::LAMP);
        put(&mut w, AT, lamp);
        ticks(&mut w, 10);
        assert_eq!(w.get_block(AT), Some(Block(1211)));
        assert!(!w.redstone.pending.contains_key(&TickKey::Cell(AT)));
        w.redstone.toggles.push_back((AT, w.redstone.tick - 2));
        let save = w.redstone_to_string();
        assert!(save.starts_with("v2,"), "{save}");
        restored.load_redstone(&save);
        // Java never saves `RECENT_TOGGLES`: a reload starts with no history.
        assert!(restored.redstone.toggles.is_empty());
        restored.redstone.toggles = w.redstone.toggles.clone();
        restored.load_redstone("broken");
        assert_eq!(restored.redstone.toggles, w.redstone.toggles);
        // A v1 save's burnout deadline is dropped; its history and pending tick still load.
        restored.load_redstone("v1,40,3|b,8,145,8,120|h,8,145,8,2");
        assert_eq!(restored.redstone.tick, 40);
        assert_eq!(restored.redstone.toggles, VecDeque::from([(AT, 38)]));
    }

    #[test]
    fn wire_connects_up_steps_and_does_not_connect_across_a_ceiling() {
        let mut w = world();
        supported(&mut w, AT, r::WIRE);
        supported(&mut w, AT + IVec3::X + IVec3::Y, r::WIRE);
        put(&mut w, AT - IVec3::X, r::REDSTONE_BLOCK);
        ticks(&mut w, 1);
        assert_eq!(w.get_block(AT + IVec3::X + IVec3::Y), Some(r::wire(14)));
        assert_eq!(w.wire_connections(AT)[Facing::East as usize], 2);
        put(&mut w, AT + IVec3::Y, Block::STONE);
        ticks(&mut w, 1);
        assert_eq!(w.get_block(AT + IVec3::X + IVec3::Y), Some(r::WIRE));
    }

    #[test]
    fn buttons_release_on_java_delays_and_arrows_hold_only_wood_buttons() {
        let mut w = world();
        let mut entities = crate::entity::Entities::new(7);
        supported(&mut w, AT, r::STONE_BUTTON);
        assert!(w.use_redstone(AT));
        ticks(&mut w, 19);
        assert!(matches!(w.get_block(AT).and_then(r::component), Some(Component::Button { on: true, .. })));
        ticks(&mut w, 1);
        assert_eq!(w.get_block(AT), Some(r::STONE_BUTTON));
        put(&mut w, AT, r::WOOD_BUTTON);
        // An arrow inside the cell but above the thin button model does not touch it.
        let high = AT.as_dvec3() + glam::DVec3::new(0.5, 0.6, 0.5);
        entities.arrows.push(crate::entity::Arrow::shot(high, glam::DVec3::X, 0.1, false));
        entities.arrows[0].pos = high;
        w.redstone_contacts([], &entities);
        ticks(&mut w, 2);
        assert_eq!(w.get_block(AT), Some(r::WOOD_BUTTON));
        entities.arrows.clear();
        let pos = AT.as_dvec3() + glam::DVec3::new(0.5, 0.04, 0.5);
        entities.arrows.push(crate::entity::Arrow::shot(pos, glam::DVec3::X, 0.1, false));
        entities.arrows[0].pos = pos;
        w.redstone_contacts([], &entities);
        ticks(&mut w, 30);
        assert!(matches!(w.get_block(AT).and_then(r::component), Some(Component::Button { on: true, .. })));
        entities.arrows.clear();
        w.redstone_contacts([], &entities);
        ticks(&mut w, 30);
        assert_eq!(w.get_block(AT), Some(r::WOOD_BUTTON));
        put(&mut w, AT, r::STONE_BUTTON);
        entities.arrows.push(crate::entity::Arrow::shot(pos, glam::DVec3::X, 0.1, false));
        entities.arrows[0].pos = pos;
        w.redstone_contacts([], &entities);
        assert_eq!(w.get_block(AT), Some(r::STONE_BUTTON));
    }

    #[test]
    fn wooden_plates_feel_orbs_tnt_potions_bobbers_and_other_projectiles_but_stone_plates_do_not() {
        use crate::entity::{Entities, PlayerId, Rng, fireball::Fireball, orb::XpOrb, potion::ThrownPotion};
        let mid = AT.as_dvec3() + glam::DVec3::new(0.5, 0.0, 0.5);
        let mut rng = Rng::new(3);
        type AddEntity = Box<dyn Fn(&mut Entities, &mut Rng)>;
        let cases: [(&str, AddEntity); 5] = [
            ("orb", Box::new(move |e, r| e.orbs.push(XpOrb::new(3, mid + glam::DVec3::Y * 0.1, r)))),
            ("tnt", Box::new(move |e, _| e.tnt.push(crate::entity::tnt::PrimedTnt::new(mid, glam::DVec3::ZERO, 4.0)))),
            (
                "potion",
                Box::new(move |e, _| {
                    e.potions.push(ThrownPotion::new(
                        crate::potion::Potion::from_id("harming").unwrap(),
                        None,
                        mid,
                        glam::DVec3::ZERO,
                    ))
                }),
            ),
            (
                "bobber",
                Box::new(move |e, _| {
                    e.cast_bobber(PlayerId::HOST, mid + glam::DVec3::Y * 0.1, glam::DVec3::ZERO, 0, 0);
                    e.bobbers[0].pos = mid + glam::DVec3::Y * 0.1;
                }),
            ),
            (
                "fireball",
                Box::new(move |e, _| e.fireballs.push(Fireball::new(mid + glam::DVec3::Y * 0.1, glam::DVec3::X))),
            ),
        ];
        for (name, add) in &cases {
            let mut entities = Entities::new(7);
            add(&mut entities, &mut rng);
            let mut w = world();
            supported(&mut w, AT, r::WOOD_PLATE);
            w.redstone_contacts([], &entities);
            assert_eq!(w.get_block(AT), Some(r::plate(1, 15)), "wooden plate ignores {name}");
            let mut w = world();
            supported(&mut w, AT, r::STONE_PLATE);
            w.redstone_contacts([], &entities);
            assert_eq!(w.get_block(AT), Some(r::STONE_PLATE), "stone plate counts {name}");
        }
        let reference: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.3/redstone_contacts.json")).unwrap();
        let orb_width = reference["entity_sizes"]["experience_orb"][0].as_f64().unwrap();
        let touch_edge = reference["touch_max"][0].as_f64().unwrap();
        // Place an orb 0.01 blocks inside/outside the reference's far overlap edge.
        // Java's touch box runs x 1/16..15/16: a 0.5-wide orb centred at 1.15 touches it, at 1.2 it does not.
        let mut entities = Entities::new(7);
        entities.orbs.push(XpOrb::new(
            3,
            AT.as_dvec3() + glam::DVec3::new(touch_edge + orb_width / 2.0 - 0.01, 0.1, 0.5),
            &mut rng,
        ));
        let mut w = world();
        supported(&mut w, AT, r::WOOD_PLATE);
        w.redstone_contacts([], &entities);
        assert_eq!(w.get_block(AT), Some(r::plate(1, 15)));
        entities.orbs[0].pos = AT.as_dvec3() + glam::DVec3::new(touch_edge + orb_width / 2.0 + 0.01, 0.1, 0.5);
        let mut w = world();
        supported(&mut w, AT, r::WOOD_PLATE);
        w.redstone_contacts([], &entities);
        assert_eq!(w.get_block(AT), Some(r::WOOD_PLATE));
    }

    #[test]
    fn pressure_plates_filter_living_entities_and_count_item_entities_not_stack_size() {
        let mut w = world();
        let mut entities = crate::entity::Entities::new(7);
        let mut rng = crate::entity::Rng::new(7);
        let pos = AT.as_dvec3() + glam::DVec3::new(0.5, 0.1, 0.5);
        entities.items.push(crate::entity::ItemEntity::new(
            Stack::new(Item::DIAMOND, 64),
            pos,
            glam::DVec3::ZERO,
            0.0,
            &mut rng,
        ));
        supported(&mut w, AT, r::STONE_PLATE);
        w.redstone_contacts([], &entities);
        assert_eq!(w.get_block(AT), Some(r::STONE_PLATE));
        w.redstone_contacts([(pos, crate::player::SHAPE)], &entities);
        assert_eq!(w.get_block(AT), Some(r::plate(0, 15)));
        w.redstone_contacts([], &entities);
        ticks(&mut w, 20);
        assert_eq!(w.get_block(AT), Some(r::STONE_PLATE));
        put(&mut w, AT, r::WOOD_PLATE);
        w.redstone_contacts([], &entities);
        assert_eq!(w.get_block(AT), Some(r::plate(1, 15)));
        put(&mut w, AT, r::LIGHT_PLATE);
        w.redstone_contacts([], &entities);
        assert_eq!(w.get_block(AT), Some(r::plate(2, 1)));
        for _ in 0..10 {
            entities.items.push(crate::entity::ItemEntity::new(
                Stack::new(Item::DIAMOND, 64),
                pos,
                glam::DVec3::ZERO,
                0.0,
                &mut rng,
            ));
        }
        put(&mut w, AT, r::HEAVY_PLATE);
        w.redstone_contacts([], &entities);
        assert_eq!(w.get_block(AT), Some(r::plate(3, 2)));
        entities.items.clear();
        w.redstone_contacts([], &entities);
        ticks(&mut w, 10);
        assert_eq!(w.get_block(AT), Some(r::HEAVY_PLATE));
    }

    #[test]
    fn iron_doors_and_trapdoors_open_only_with_power_and_close_on_removal() {
        let mut w = world();
        put(&mut w, AT - IVec3::Y, Block::STONE);
        put(&mut w, AT, r::iron_door(Facing::East, false, false));
        put(&mut w, AT + IVec3::Y, r::iron_door(Facing::East, false, true));
        assert!(w.use_redstone(AT));
        assert_eq!(w.get_block(AT), Some(r::iron_door(Facing::East, false, false)));
        put(&mut w, AT - IVec3::X, r::REDSTONE_BLOCK);
        ticks(&mut w, 1);
        assert_eq!(w.get_block(AT), Some(r::iron_door(Facing::East, true, false)));
        assert_eq!(w.get_block(AT + IVec3::Y), Some(r::iron_door(Facing::East, true, true)));
        put(&mut w, AT - IVec3::X, Block::AIR);
        ticks(&mut w, 1);
        assert_eq!(w.get_block(AT), Some(r::iron_door(Facing::East, false, false)));
        put(&mut w, AT, r::IRON_TRAPDOOR);
        assert!(w.use_redstone(AT));
        assert_eq!(w.get_block(AT), Some(r::IRON_TRAPDOOR));
        put(&mut w, AT - IVec3::X, r::REDSTONE_BLOCK);
        ticks(&mut w, 1);
        assert!(matches!(w.get_block(AT).and_then(r::component), Some(Component::Trapdoor { open: true, .. })));
    }

    #[test]
    fn targets_score_face_centres_and_ignore_hits_until_pulse_ends() {
        let mut w = world();
        put(&mut w, AT, r::TARGET);
        assert!(w.hit_redstone_target(AT, AT.as_dvec3() + glam::DVec3::new(0.0, 0.5, 0.5), IVec3::NEG_X, true));
        assert_eq!(w.get_block(AT), Some(r::target(15)));
        w.hit_redstone_target(AT, AT.as_dvec3(), IVec3::NEG_X, false);
        assert_eq!(w.get_block(AT), Some(r::target(15)));
        ticks(&mut w, 19);
        assert_eq!(w.get_block(AT), Some(r::target(15)));
        ticks(&mut w, 1);
        assert_eq!(w.get_block(AT), Some(r::TARGET));
        w.hit_redstone_target(AT, AT.as_dvec3(), IVec3::NEG_X, false);
        assert_eq!(w.get_block(AT), Some(r::target(1)));
        ticks(&mut w, 8);
        assert_eq!(w.get_block(AT), Some(r::TARGET));
    }

    #[test]
    fn daylight_detectors_sample_periodically_and_ore_keeps_mining_rules() {
        use crate::simulation::lighting::{SpawnLight, sun_angle};
        // Detectors read propagated gameplay skylight, which needs lit columns.
        let mut w = super::super::lighting::flat_test_world(
            (-1..=1).flat_map(|x| (-1..=1).map(move |z| glam::IVec2::new(x, z))),
            63,
        );
        let at = IVec3::new(8, 64, 8);
        put(&mut w, at, r::DAYLIGHT);
        w.update_block_light();
        let clock = |w: &mut World, tick: u32| {
            let darken = SpawnLight::at(tick, 0., 0.).sky_darken;
            w.set_redstone_daylight(tick as f64 / 24000.0, darken, sun_angle(tick));
        };
        clock(&mut w, 6000);
        ticks(&mut w, 21);
        assert_eq!(w.get_block(at), Some(r::daylight(15, false)));
        // At dusk the shared darkening is still 0 (sky 15), but the sun angle
        // already halves the output: 15 * cos(0.8 * 77.6 degrees) rounds to 7.
        clock(&mut w, 12000);
        ticks(&mut w, 20);
        assert_eq!(SpawnLight::at(12000, 0., 0.).sky_darken, 0);
        assert_eq!(w.get_block(at), Some(r::daylight(7, false)));
        clock(&mut w, 18000);
        ticks(&mut w, 20);
        assert_eq!(w.get_block(at), Some(r::daylight(0, false)));
        assert!(w.use_redstone(at));
        ticks(&mut w, 20);
        assert_eq!(w.get_block(at), Some(r::daylight(11, true)), "15 - (15 - 11)");
        // A roof removes the sky light the inverted detector compares.
        put(&mut w, at + IVec3::Y * 3, Block::STONE);
        w.update_block_light();
        ticks(&mut w, 20);
        let sky = w.sky_light(at).unwrap();
        assert!(sky < 15, "{sky}");
        assert_eq!(w.get_block(at), Some(r::daylight(15 - sky.saturating_sub(11), true)));

        let mut w = world();
        put(&mut w, AT, Block::DEEPSLATE_REDSTONE_ORE);
        assert!(w.touch_redstone_ore(AT));
        let glowing = w.get_block(AT).unwrap();
        assert_eq!(glowing.emission(), 9);
        assert_eq!(glowing.harvest_level(), Some(2));
        assert_eq!(glowing.as_stone_ore(), Block::REDSTONE_ORE);
        // Java: no fixed expiry, and re-touching a lit ore schedules nothing.
        assert!(w.touch_redstone_ore(AT));
        ticks(&mut w, 100);
        assert_eq!(w.get_block(AT), Some(glowing));
        // `RedStoneOreBlock.randomTick` turns LIT off.
        w.random_tick(AT);
        assert_eq!(w.get_block(AT), Some(Block::DEEPSLATE_REDSTONE_ORE));
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.3/building.json")).unwrap();
        assert_eq!(fixture["redstone_ore_extinguishes_on_random_tick"], true);
    }

    #[test]
    fn isolated_wire_toggles_dot_without_horizontal_power_and_mounts_have_no_collision() {
        let mut w = world();
        supported(&mut w, AT, r::WIRE);
        assert_eq!(w.wire_connections(AT), [1; 4]);
        assert!(w.use_redstone(AT));
        assert_eq!(w.wire_connections(AT), [0; 4]);
        put(&mut w, AT, r::dot(7));
        assert_eq!(w.redstone_power(AT + IVec3::X), 0);
        assert_eq!(w.redstone_power(AT - IVec3::Y + IVec3::X), 7);
        for b in [r::WIRE, r::LEVER, r::STONE_BUTTON, r::TORCH, r::STONE_PLATE] {
            assert!(super::super::shape::collision(b, |_| Block::AIR, Block::AIR).is_empty());
        }
    }

    #[test]
    fn generic_agent_place_uses_a_lever_with_empty_hands() {
        let mut w = world();
        supported(&mut w, AT, r::LEVER);
        let mut entities = crate::entity::Entities::new(7);
        let mut a = crate::agent::Agent::new(AT.as_dvec3() + glam::DVec3::new(-2.0, 0.0, 0.5));
        a.player.yaw = 0.0;
        a.player.pitch = -0.45;
        assert_eq!(a.target(&w).map(|(p, _)| p), Some(AT));
        a.inventory.slots.fill(None);
        a.execute(crate::agent::Command::Place, &mut w, &mut entities, &[]).unwrap();
        assert_eq!(w.get_block(AT), Some(r::lever(0, true)));
    }

    #[test]
    #[ignore = "manual changed-grid benchmark"]
    fn dust_grid_benchmark() {
        let mut w = world();
        for x in 0..4 {
            for z in 0..4 {
                w.insert_chunk(IVec3::new(x, 4, z), Arc::new(ChunkData::Uniform(Block::AIR)), false);
            }
        }
        for x in 0..128 {
            for z in 0..128 {
                supported(&mut w, IVec3::new(x, 145, z), r::WIRE);
            }
        }
        ticks(&mut w, 2);
        // Neighbour updates run synchronously inside the edit, as in Java.
        let source = IVec3::new(64, 146, 64);
        for round in 0..3 {
            w.redstone.order.executed = 0;
            let start = std::time::Instant::now();
            put(&mut w, source, r::REDSTONE_BLOCK);
            eprintln!(
                "round {round}: 16384-wire grid power-up: {:?}, {} updates",
                start.elapsed(),
                w.redstone.order.executed
            );
            w.redstone.order.executed = 0;
            let start = std::time::Instant::now();
            put(&mut w, source, Block::AIR);
            eprintln!(
                "round {round}: 16384-wire grid power-down: {:?}, {} updates",
                start.elapsed(),
                w.redstone.order.executed
            );
        }
        let start = std::time::Instant::now();
        for _ in 0..1000 {
            std::hint::black_box(&mut w).tick_redstone();
        }
        eprintln!("idle grid: {:?}/tick, {} updates", start.elapsed() / 1000, w.redstone_updates_last_tick());
        // A 16-wire line, the common case.
        let mut w = world();
        for x in 0..16 {
            supported(&mut w, AT + IVec3::X * x, r::WIRE);
        }
        let start = std::time::Instant::now();
        for _ in 0..100 {
            put(&mut w, AT - IVec3::X, r::REDSTONE_BLOCK);
            put(&mut w, AT - IVec3::X, Block::AIR);
        }
        eprintln!("16-wire line on/off: {:?} per toggle pair", start.elapsed() / 100);
    }
}
