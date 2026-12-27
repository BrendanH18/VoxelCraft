//! Water and lava flow, simulated as a cellular automaton in the style of
//! Minecraft.
//!
//! Only fluid that has been disturbed is simulated: edits wake nearby
//! fluid, and every change wakes its neighbours for the next tick. Each tick
//! reads the world, collects proposed changes, then applies them all at
//! once, so the result doesn't depend on update order. Chunks touched by
//! flow are remeshed on the worker threads.
//!
//! Rules (for each fluid on its own; lava's speed, reach and levels are
//! `lava`'s):
//! - Fluid falls into air (or weaker flowing fluid of its kind) below it.
//! - Fluid that can't fall, or that falls with three sources beside it,
//!   spreads sideways, losing one level per block (lava two outside the
//!   Nether) from the 0 of sources and falling fluid down to level 7. Like
//!   Minecraft, it goes only toward the nearest drop it can reach within 4
//!   blocks of the cell beside it (lava 2 outside the Nether).
//! - Flowing fluid is as deep as its deepest neighbour lets it be, whether
//!   that one spreads itself or falls (`getNewLiquid`). With no feeder left
//!   it dries up one level per tick.
//! - Flowing water with two or more source neighbours on a solid or source
//!   floor becomes a source (infinite water). Lava has no such rule.
//! - What Java's `#washed_away_by_fluids` holds (plants, torches, carpets,
//!   redstone, heads and more) is washed away, with its drops. Waterloggable
//!   blocks, rails among them, stay ([`super::yielding`]).
//! - Lava touching water hardens: a source into obsidian, flowing lava into
//!   cobblestone; lava pouring onto water turns the water into stone. Lava
//!   over soul soil beside blue ice hardens into basalt.
//! - Water beside blue ice freezes into brittle ice (Java 26.4).
//! - Bubble columns are water sources too (`bubble`).
//! - Waterlogged blocks are water sources that stay put. Fluid moves from one
//!   cell to the next only through a face their collision shapes leave open
//!   (`FlowingFluid.canPassThroughWall`). Flowing water never
//!   waterlogs a block; one with water sources on two sides and a solid or
//!   source floor becomes waterlogged, as Java's source conversion makes it.

use glam::IVec3;
use rustc_hash::{FxHashMap, FxHashSet};

use super::World;
use super::block::{Block, Fluid};
use super::{waterlog, yielding};

const TICK: f64 = 0.25;
const MAX_UPDATES_PER_TICK: usize = 4096;
const HORIZONTAL: [IVec3; 4] = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];
const ALL_DIRS: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];

#[derive(Default)]
pub(super) struct FluidState {
    /// Cells to update on the next water / lava tick.
    pending: FxHashSet<IVec3>,
    pub(super) lava_pending: FxHashSet<IVec3>,
    /// Cells whose bubble column needs re-deriving (see `bubble`).
    pub(super) bubbles: FxHashSet<IVec3>,
    /// A modified row's sources or bases still waiting for the other
    /// row or the first generated bubble tick. One mask per line.
    pub(super) bubble_edges: FxHashMap<IVec3, u32>,
    timer: f64,
    ticks: u32,
    /// Duration of the most recent tick, for the debug screen.
    pub last_tick_ms: f64,
    /// v1.0 Track 3: the pending cells of player-modified chunks that
    /// unloaded, by chunk, back in the queues when the chunk loads (Java
    /// keeps a chunk's fluid ticks with it). Generated chunks keep none:
    /// generating them again wakes the same cells.
    suspended: FxHashMap<IVec3, Suspended>,
}

/// A chunk's water, lava and bubble-column cells, for its record.
pub(super) type FluidCells = (Vec<IVec3>, Vec<IVec3>, Vec<IVec3>);

/// One unloaded chunk's pending water, lava and bubble-column cells.
#[derive(Default)]
struct Suspended {
    water: Vec<IVec3>,
    lava: Vec<IVec3>,
    bubbles: Vec<IVec3>,
}

/// Relative strength when two proposals target the same cell; blocks
/// formed by lava meeting water beat any flow.
fn strength(b: Block) -> u8 {
    match b {
        Block::WATER | Block::LAVA => 10,
        Block::FALLING_WATER | Block::FALLING_LAVA => 9,
        b if b.is_fluid() => 8 - b.fluid_level().unwrap(),
        Block::AIR => 0,
        _ => 20,
    }
}

/// `FlowingFluid.canHoldAnyFluid`, and `canHoldSpecificFluid` for flowing
/// fluid: `b` is in `#washed_away_by_fluids` ([`yielding::washed`], or a data
/// pack's), which holds air and the fluids too. A `LiquidBlockContainer`
/// holds no flowing fluid and isn't destroyed by any (`spreadTo` hands water
/// to `placeLiquid`, which ignores flowing water; `canPlaceLiquid` refuses
/// lava). Any other block that holds it is washed away.
pub(super) fn holds_flow(b: Block) -> bool {
    use crate::datapack::game_tags::{BlockTag, block_or};
    !waterlog::liquid_container(b) && block_or(BlockTag::WashedAwayByFluids, b, || yielding::washed(b))
}

/// Flowing (not source, not falling) fluid of the given kind.
fn is_flowing(b: Block, fluid: Fluid) -> bool {
    b.fluid() == Some(fluid) && b != fluid.source() && b != fluid.falling()
}

impl World {
    /// A kelp shape update queues just the water in its own loaded cell.
    pub(super) fn schedule_water_tick(&mut self, p: IVec3) {
        self.fluids.pending.insert(p);
    }

    /// Schedules the fluid at and around `p` for simulation. Lava is only
    /// scheduled when some is there, so its slow tick doesn't hold up
    /// `World::is_idle` after unrelated edits.
    pub fn wake_fluids(&mut self, p: IVec3) {
        // v1.0 Track 3: as Java's `LevelTicks.schedule`, nothing is
        // scheduled in a chunk that isn't loaded (it used to wait there
        // for good once the player had moved on).
        let chunks = &self.chunks;
        let cells = std::iter::once(p)
            .chain(ALL_DIRS.map(|o| p + o))
            .filter(|q| chunks.contains_key(&super::chunk::chunk_of(*q)));
        let lava = cells.clone().any(|q| self.get_block(q).is_some_and(|b| b.is_lava()));
        for q in cells.collect::<Vec<_>>() {
            self.fluids.pending.insert(q);
            if lava {
                self.fluids.lava_pending.insert(q);
            }
        }
    }

    /// v1.0 Track 3: takes unloading chunks' cells out of the fluid queues,
    /// keeping those of modified chunks (the `true` ones) for their return.
    /// They used to stay queued: every chunk streamed past left its generated
    /// springs' cells behind, and each fluid tick scanned them all (26,000
    /// after 20 minutes of travel in the soak).
    pub(super) fn unload_fluids(&mut self, gone: &FxHashMap<IVec3, bool>) {
        let state = &mut self.fluids;
        let here = |p: &IVec3| gone.contains_key(&super::chunk::chunk_of(*p));
        let mut kept: FxHashMap<IVec3, Suspended> = FxHashMap::default();
        let mut keep = |p: IVec3, list: fn(&mut Suspended) -> &mut Vec<IVec3>| {
            let c = super::chunk::chunk_of(p);
            if gone[&c] {
                list(kept.entry(c).or_default()).push(p);
            }
        };
        state.pending.extract_if(here).for_each(|p| keep(p, |s| &mut s.water));
        state.lava_pending.extract_if(here).for_each(|p| keep(p, |s| &mut s.lava));
        state.bubbles.extract_if(here).for_each(|p| keep(p, |s| &mut s.bubbles));
        state.suspended.extend(kept);
    }

    /// v1.0 Track 3b: takes the pending and suspended fluid cells of the
    /// chunks `at` accepts out of the queues, by chunk (water, lava,
    /// bubbles), for their records.
    pub(super) fn take_fluid_cells(&mut self, at: &dyn Fn(IVec3) -> bool) -> FxHashMap<IVec3, FluidCells> {
        let mut out: FxHashMap<IVec3, FluidCells> = FxHashMap::default();
        let state = &mut self.fluids;
        let here = |p: &IVec3| at(super::chunk::chunk_of(*p));
        for p in state.pending.extract_if(here) {
            out.entry(super::chunk::chunk_of(p)).or_default().0.push(p);
        }
        for p in state.lava_pending.extract_if(here) {
            out.entry(super::chunk::chunk_of(p)).or_default().1.push(p);
        }
        for p in state.bubbles.extract_if(here) {
            out.entry(super::chunk::chunk_of(p)).or_default().2.push(p);
        }
        for (c, cells) in state.suspended.extract_if(|c, _| at(*c)) {
            let e = out.entry(c).or_default();
            e.0.extend(cells.water);
            e.1.extend(cells.lava);
            e.2.extend(cells.bubbles);
        }
        for cells in out.values_mut() {
            for list in [&mut cells.0, &mut cells.1, &mut cells.2] {
                list.sort_unstable_by_key(|p| (p.x, p.y, p.z));
            }
        }
        out
    }

    /// Holds a chunk's saved fluid cells until it loads ([`World::load_fluids`]).
    pub(super) fn suspend_fluid_cells(&mut self, pos: IVec3, water: Vec<IVec3>, lava: Vec<IVec3>, bubbles: Vec<IVec3>) {
        if water.is_empty() && lava.is_empty() && bubbles.is_empty() {
            return;
        }
        let s = self.fluids.suspended.entry(pos).or_default();
        s.water.extend(water);
        s.lava.extend(lava);
        s.bubbles.extend(bubbles);
    }

    /// Keep the existing schedule unchanged. Only a row edited before
    /// bubble postprocessing completes can need the extra generation state.
    pub fn save_fluid_state(&self, props: &mut std::collections::BTreeMap<String, String>) {
        props.insert(super::FLUID_TICKS_KEY.into(), self.fluid_ticks_to_string());
        if !self.fluids.bubble_edges.is_empty() {
            props.insert(super::BUBBLE_EDGES_KEY.into(), self.bubble_edges_to_string());
        } else {
            props.remove(super::BUBBLE_EDGES_KEY);
        }
    }

    pub fn load_fluid_state(&mut self, props: &std::collections::BTreeMap<String, String>) {
        if let Some(ticks) = props.get(super::FLUID_TICKS_KEY) {
            self.load_fluid_ticks(ticks);
        }
        if let Some(edges) = props.get(super::BUBBLE_EDGES_KEY) {
            let mut seams = FxHashSet::default();
            for entry in edges.split('|') {
                if let Some(c) = self.load_bubble_edge(entry, None)
                    && self.chunks.contains_key(&c)
                {
                    seams.insert(c);
                }
            }
            for pos in seams {
                self.seed_bubble_edges(pos);
            }
        }
    }

    /// v1.0 Track 3b: the `fluid_ticks` level file text, the scheduled fluid
    /// ticks of the player-modified chunks, loaded or not (Java saves a
    /// chunk's fluid ticks with it). Generated chunks wake their own again.
    /// `w`, `l` or `b`, then the cell, `|`-separated.
    pub fn fluid_ticks_to_string(&self) -> String {
        let modified = |p: &IVec3| {
            let c = super::chunk::chunk_of(*p);
            self.chunks.get(&c).is_some_and(|s| s.modified)
                || (self.fluids.suspended.contains_key(&c) && !self.region_records.provisional(c))
        };
        let mut entries: Vec<(char, IVec3)> = Vec::new();
        let state = &self.fluids;
        entries.extend(state.pending.iter().filter(|p| modified(p)).map(|&p| ('w', p)));
        entries.extend(state.lava_pending.iter().filter(|p| modified(p)).map(|&p| ('l', p)));
        entries.extend(state.bubbles.iter().filter(|p| modified(p)).map(|&p| ('b', p)));
        for (&c, cells) in &state.suspended {
            if self.region_records.provisional(c) {
                continue;
            }
            entries.extend(cells.water.iter().map(|&p| ('w', p)));
            entries.extend(cells.lava.iter().map(|&p| ('l', p)));
            entries.extend(cells.bubbles.iter().map(|&p| ('b', p)));
        }
        entries.sort_unstable_by_key(|(k, p)| (*k, p.x, p.y, p.z));
        entries.iter().map(|(k, p)| format!("{k}{},{},{}", p.x, p.y, p.z)).collect::<Vec<_>>().join("|")
    }

    /// Restores [`World::fluid_ticks_to_string`]: cells of loaded chunks go
    /// back in the queues, the rest wait for their chunk.
    pub fn load_fluid_ticks(&mut self, text: &str) {
        for entry in text.split('|').filter(|e| !e.is_empty()) {
            let (kind, rest) = entry.split_at_checked(1).unwrap_or(("", ""));
            let c: Vec<i32> = rest.split(',').filter_map(|v| v.parse().ok()).collect();
            let &[x, y, z] = &c[..] else { continue };
            let p = IVec3::new(x, y, z);
            let chunk = super::chunk::chunk_of(p);
            let loaded = self.chunks.contains_key(&chunk);
            let state = &mut self.fluids;
            match (kind, loaded) {
                ("w", true) => {
                    state.pending.insert(p);
                }
                ("l", true) => {
                    state.lava_pending.insert(p);
                }
                ("b", true) => {
                    state.bubbles.insert(p);
                }
                ("w", false) => state.suspended.entry(chunk).or_default().water.push(p),
                ("l", false) => state.suspended.entry(chunk).or_default().lava.push(p),
                ("b", false) => state.suspended.entry(chunk).or_default().bubbles.push(p),
                _ => {}
            }
        }
    }

    /// Puts a loading chunk's suspended cells back in the fluid queues.
    pub(super) fn load_fluids(&mut self, pos: IVec3) {
        if let Some(cells) = self.fluids.suspended.remove(&pos) {
            self.fluids.pending.extend(cells.water);
            self.fluids.lava_pending.extend(cells.lava);
            self.fluids.bubbles.extend(cells.bubbles);
        }
    }

    pub fn active_fluids(&self) -> usize {
        self.fluids
            .pending
            .iter()
            .filter(|&&p| self.is_block_ticking(p))
            .count()
            .max(self.fluids.lava_pending.iter().filter(|&&p| self.is_block_ticking(p)).count())
            .max(self.fluids.bubbles.iter().filter(|&&p| self.bubble_ready(p)).count())
    }

    pub fn tick_fluids(&mut self, dt: f64) {
        self.fluids.timer = (self.fluids.timer + dt).min(TICK * 2.0);
        if self.fluids.timer < TICK {
            return;
        }
        self.fluids.timer -= TICK;
        self.fluids.ticks = self.fluids.ticks.wrapping_add(1);
        self.tick_bubbles();
        let lava_turn = self.fluids.ticks.is_multiple_of(self.flow_of(Fluid::Lava).every);
        if self.fluids.pending.is_empty() && !(lava_turn && !self.fluids.lava_pending.is_empty()) {
            return;
        }
        let started = std::time::Instant::now();

        let activity = &self.activity;
        let chunks = &self.chunks;
        let take = |pending: &mut FxHashSet<IVec3>| -> Vec<IVec3> {
            let batch: Vec<IVec3> = pending
                .iter()
                .filter(|&&p| activity.contains(p, true) && chunks.contains_key(&super::chunk::chunk_of(p)))
                .take(MAX_UPDATES_PER_TICK)
                .copied()
                .collect();
            for p in &batch {
                pending.remove(p);
            }
            batch
        };
        let mut changes: FxHashMap<IVec3, Block> = FxHashMap::default();
        for p in take(&mut self.fluids.pending) {
            self.fluid_step(p, Fluid::Water, &mut changes);
        }
        if lava_turn {
            for p in take(&mut self.fluids.lava_pending) {
                self.fluid_step(p, Fluid::Lava, &mut changes);
            }
        }
        let changed = changes.len();
        let mut relight = false;
        for (p, b) in changes {
            let Some(old) = self.get_block(p).filter(|&cur| cur != b) else { continue };
            // A change before this one can have broken what the water was to
            // fill: it isn't put back.
            if b.is_waterlogged() && old != b.with_water(false) {
                continue;
            }
            if self.edit(p, b, false) {
                // R16c: level event 1501 (`LiquidBlock.fizz`, `LavaFluid.fizz`):
                // lava hardening by water, or water under lava turning to
                // stone, `LAVA_EXTINGUISH` (0.5, `2.6 + (r - r) × 0.8`).
                if matches!(b, Block::OBSIDIAN | Block::COBBLESTONE | Block::STONE | Block::BASALT)
                    && (old.fluid() == Some(Fluid::Lava) || old.is_water())
                {
                    self.fizz(p);
                }
                self.update_sponges(p);
                // `FlowingFluid.spreadTo` into a block: lava's
                // `beforeDestroyingBlock` fizz, then (v1.9 Track 6, Java
                // 26.4) `level.destroyBlock(pos, true)` for either fluid:
                // break particles and sound, the block's drops (26.3: water's
                // drops only) and `block_destroy`.
                if b.is_fluid() && old != Block::AIR && !old.is_fluid() {
                    if b.fluid() == Some(Fluid::Lava) {
                        self.fizz(p);
                    }
                    self.spill_block(p, old);
                    self.post_destroyed(p, old);
                    self.destroy_effects(p, old);
                    // What it held up, hung from it or joined it: the other
                    // half of a plant or a bed, a flower on a carpet.
                    self.settle(p);
                    relight = true;
                }
                // `ConcretePowderBlock.updateShape` beside the water, a
                // block's that it filled too.
                if b.holds_water() {
                    self.solidify_nearby_powder(p);
                }
                self.wake_hanging(p, true);
                self.wake_fluids(p);
            }
        }
        if relight {
            self.update_block_light();
        }
        self.fluids.last_tick_ms = started.elapsed().as_secs_f64() * 1000.0;
        log::debug!("fluid tick: {changed} changes in {:.2} ms", self.fluids.last_tick_ms);
    }

    pub fn fluid_tick_ms(&self) -> f64 {
        self.fluids.last_tick_ms
    }

    fn propose(changes: &mut FxHashMap<IVec3, Block>, p: IVec3, b: Block) {
        changes
            .entry(p)
            .and_modify(|cur| {
                if strength(b) > strength(*cur) {
                    *cur = b;
                }
            })
            .or_insert(b);
    }

    /// Unloaded cells read as solid so fluid never flows into them, and
    /// waterlogged plants and bubble columns as the water source they hold.
    fn cell(&self, p: IVec3) -> Block {
        // v1.14 Track 3: under the world is void air, so a fluid on the
        // bottom row falls out rather than spread.
        match self.block_or_void(p) {
            Some(b) if b.is_waterlogged() || super::bubble::is_column(b) => Block::WATER,
            Some(b) => b,
            None => Block::STONE,
        }
    }

    /// The block itself, solid where unloaded.
    fn raw(&self, p: IVec3) -> Block {
        self.block_or_void(p).unwrap_or(Block::STONE)
    }

    /// Fluid can fall from `p` if the cell below is air, something it washes
    /// away, or weaker flowing fluid of the same kind, and no shape closes
    /// the face between.
    fn can_fall(&self, p: IVec3, fluid: Fluid) -> bool {
        let below = self.cell(p - IVec3::Y);
        (!below.is_fluid() || is_flowing(below, fluid)) && holds_flow(below) && self.passes(p, IVec3::NEG_Y)
    }

    /// `FlowingFluid.isWaterHole`: the drop the slope search looks for. The
    /// fluid's own kind below counts, sources and all.
    fn is_hole(&self, p: IVec3, fluid: Fluid) -> bool {
        let below = p - IVec3::Y;
        (self.cell(below).fluid() == Some(fluid) || holds_flow(self.raw(below))) && self.passes(p, IVec3::NEG_Y)
    }

    /// `canPassThrough` but for the shapes between the cells: the slope
    /// search crosses anything flowing fluid moves into, never a source of
    /// its own kind or a waterloggable block.
    fn enterable(&self, p: IVec3, fluid: Fluid) -> bool {
        let b = self.raw(p);
        b != fluid.source() && holds_flow(b)
    }

    /// The floor under `p` lets two sources beside it make a third there
    /// (`getNewLiquid`): `BlockState.isSolid()`, or a source of its kind.
    fn source_floor(&self, p: IVec3, fluid: Fluid) -> bool {
        let floor = p - IVec3::Y;
        self.cell(floor) == fluid.source() || super::solid::is_solid(self.raw(floor))
    }

    /// Fluid can cross from `p` to `p + o` ([`waterlog::flow_passes`]).
    fn passes(&self, p: IVec3, o: IVec3) -> bool {
        waterlog::flow_passes(|q| self.block_or_void(q), p, o)
    }

    /// The level fluid beside `b` has from it (`getAmount() - getDropOff`),
    /// or `None` if that leaves nothing or `b` isn't `fluid`.
    fn level_beside(&self, b: Block, fluid: Fluid) -> Option<u8> {
        let level = b.fluid_level().filter(|_| b.fluid() == Some(fluid))? + self.flow_of(fluid).drop_off;
        (level <= Fluid::MAX_LEVEL).then_some(level)
    }

    /// `FlowingFluid.getNewLiquid`: what the fluid around it makes of flowing
    /// fluid at `p`. A source between two others, whatever is above; then
    /// falling fluid under more of it; then what the deepest neighbour gives,
    /// even one that falls itself.
    fn new_liquid(&self, p: IVec3, fluid: Fluid) -> Block {
        let mut sources = 0;
        let mut best: Option<u8> = None;
        for o in HORIZONTAL {
            let n = self.cell(p + o);
            if n.fluid() != Some(fluid) || !self.passes(p, o) {
                continue;
            }
            sources += usize::from(n == fluid.source());
            if let Some(l) = self.level_beside(n, fluid) {
                best = Some(best.map_or(l, |b| b.min(l)));
            }
        }
        let converts = match fluid {
            Fluid::Water => self.rules.water_source_conversion,
            Fluid::Lava => self.rules.lava_source_conversion,
        };
        if converts && sources >= 2 && self.source_floor(p, fluid) {
            fluid.source()
        } else if self.cell(p + IVec3::Y).fluid() == Some(fluid) && self.passes(p, IVec3::Y) {
            fluid.falling()
        } else {
            best.map_or(Block::AIR, |l| fluid.flowing(l))
        }
    }

    /// v1.14 Track 8: level event 1501 at `p`, smoke and all.
    fn fizz(&mut self, p: IVec3) {
        self.block_cue_sound(p, crate::event_cues::Cue::LavaExtinguish);
        self.particles.push(crate::particles::Request::event(p, crate::particles::Event::Extinguish, 0));
    }

    fn fluid_step(&self, p: IVec3, fluid: Fluid, changes: &mut FxHashMap<IVec3, Block>) {
        // Waterlogged plants spread their water like a source but stay put.
        let Some(real) = self.get_block(p) else { return };
        if fluid == Fluid::Water && real.waterloggable() && !real.is_waterlogged() {
            return self.waterlog_by_sources(p, real, changes);
        }
        // Java's lava hardens as soon as a neighbour changes, not on its own
        // slow tick, so every fluid tick looks.
        if real.is_lava()
            && let Some(hard) = self.hardened_lava(p, real)
        {
            Self::propose(changes, p, hard);
            return;
        }
        let b = self.cell(p);
        if b.fluid() != Some(fluid) {
            return;
        }
        // v1.9 Track 2: `LiquidBlock.shouldSpreadLiquid` (Java 26.4): a
        // water block, source or flowing, with blue ice on a horizontal side
        // freezes into brittle ice. The water a waterlogged block holds and
        // a bubble column aren't `LiquidBlock`s.
        if fluid == Fluid::Water
            && real.is_water()
            && !super::bubble::is_column(real)
            && HORIZONTAL.iter().any(|&o| self.get_block(p + o) == Some(super::overworld_blocks::BLUE_ICE))
        {
            Self::propose(changes, p, super::ice_blocks::BRITTLE_ICE);
            return;
        }
        let source = fluid.source();

        // `LavaFluid.spreadTo` onto water hardens a water block, not the
        // water a waterlogged block holds.
        if fluid == Fluid::Lava && self.get_block(p - IVec3::Y).is_some_and(Block::is_water) {
            Self::propose(changes, p - IVec3::Y, Block::STONE);
            return;
        }

        // Non-source fluid re-derives its state from its surroundings.
        let mut state = b;
        if b != source {
            let new = self.new_liquid(p, fluid);
            if new != b {
                Self::propose(changes, p, new);
                state = new;
            }
        }
        if state.fluid() != Some(fluid) {
            return;
        }

        // `spread`: fluid that can fall doesn't spread sideways, unless three
        // sources feed it (`sourceNeighborCount`), nor does flowing fluid on
        // more of itself (`isWaterHole`).
        if self.can_fall(p, fluid) {
            Self::propose(changes, p - IVec3::Y, fluid.falling());
            if HORIZONTAL.into_iter().filter(|&o| self.cell(p + o) == source).count() < 3 {
                return;
            }
        } else if state != source && self.cell(p - IVec3::Y).fluid() == Some(fluid) && self.passes(p, IVec3::NEG_Y) {
            return;
        }
        let Some(level) = self.level_beside(state, fluid) else { return };
        let target = fluid.flowing(level);
        let open = |q: IVec3| {
            let n = self.cell(q);
            let weaker = is_flowing(n, fluid) && n.fluid_level().unwrap() > level;
            (!n.is_fluid() || weaker) && holds_flow(n)
        };
        let dirs: Vec<IVec3> = HORIZONTAL.into_iter().filter(|&o| open(p + o) && self.passes(p, o)).collect();
        // `getSpread` weighs the sides that are wet already too: with the way
        // to a drop filled, nothing goes the other way.
        let preferred = if dirs.is_empty() { 0 } else { self.directions_to_drop(p, fluid) };
        for (i, o) in HORIZONTAL.iter().enumerate() {
            let chosen = if preferred == 0 { dirs.contains(o) } else { preferred & (1 << i) != 0 };
            if chosen && dirs.contains(o) {
                Self::propose(changes, p + *o, target);
            }
        }
    }

    /// `FlowingFluid.getNewLiquid` at a dry waterloggable block `real` at
    /// `p`: two water sources beside it (through open faces) over a solid or
    /// source floor make a source, which `placeLiquid` takes as its water.
    /// Anything less is flowing water, which it refuses.
    fn waterlog_by_sources(&self, p: IVec3, real: Block, changes: &mut FxHashMap<IVec3, Block>) {
        if !self.rules.water_source_conversion {
            return;
        }
        let sources = HORIZONTAL.into_iter().filter(|&o| self.cell(p + o) == Block::WATER && self.passes(p, o)).count();
        if sources >= 2 && self.source_floor(p, Fluid::Water) {
            Self::propose(changes, p, real.with_water(true));
        }
    }

    /// Breadth-first search over the horizontal plane for the nearest cells
    /// the fluid could fall from, up to its slope distance beyond the cell
    /// beside it (`getSlopeDistance`, whose first pass is already a second
    /// step). Returns a bitmask over `HORIZONTAL` of the first steps that
    /// lead to one at minimum distance, or 0 if there is no drop in range.
    fn directions_to_drop(&self, p: IVec3, fluid: Fluid) -> u8 {
        let r = self.flow_of(fluid).slope + 1;
        // Diamond of the longest search's radius: at most 61 cells.
        const R: i32 = super::lava::MAX_SLOPE + 1;
        const W: usize = (2 * R + 1) as usize;
        let slot = |q: IVec3| ((q.x - p.x + R) as usize) + ((q.z - p.z + R) as usize) * W;
        // Distance from p (u8::MAX unvisited, 0 for p itself and blocked cells)
        // and the set of first steps that reach each cell at that distance.
        let mut dist = [u8::MAX; W * W];
        let mut first = [0u8; W * W];
        dist[slot(p)] = 0;
        let mut frontier: Vec<IVec3> = Vec::with_capacity(16);
        for (i, &o) in HORIZONTAL.iter().enumerate() {
            let q = p + o;
            if self.enterable(q, fluid) && self.passes(p, o) {
                dist[slot(q)] = 1;
                first[slot(q)] = 1 << i;
                frontier.push(q);
            }
        }
        for d in 1..=r as u8 {
            let found = frontier.iter().fold(0u8, |m, &q| if self.is_hole(q, fluid) { m | first[slot(q)] } else { m });
            if found != 0 || d == r as u8 {
                return found;
            }
            let mut next = Vec::with_capacity(frontier.len() * 2);
            for &q in &frontier {
                for o in HORIZONTAL {
                    let n = q + o;
                    if (n.x - p.x).abs() + (n.z - p.z).abs() > r {
                        continue;
                    }
                    let si = slot(n);
                    if dist[si] <= d {
                        continue;
                    }
                    if dist[si] == u8::MAX && !self.enterable(n, fluid) {
                        dist[si] = 0;
                        continue;
                    }
                    if !self.passes(q, o) {
                        continue;
                    }
                    if dist[si] == u8::MAX {
                        dist[si] = d + 1;
                        next.push(n);
                    }
                    first[si] |= first[slot(q)];
                }
            }
            frontier = next;
        }
        0
    }
}

/// v1.0 Track 3: entry counts for the long-session soak (`crate::soak`).
impl FluidState {
    pub(super) fn soak_counts(&self, out: &mut super::diagnostics::Counts) {
        out.extend([
            ("fluid.pending", self.pending.len()),
            ("fluid.lava_pending", self.lava_pending.len()),
            ("fluid.bubbles", self.bubbles.len()),
            ("fluid.suspended", self.suspended.values().map(|c| c.water.len() + c.lava.len() + c.bubbles.len()).sum()),
        ]);
    }
}
