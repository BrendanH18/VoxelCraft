//! Bubble columns (ENV-01a): the water above soul sand rises, the water above
//! magma blocks drags down.
//!
//! Two block states hold a column cell: [`UP`] (the `drag` property false)
//! and [`DOWN`] (true), ids 10112 and 10113 of the v0.13 track-5 range. Both
//! are a still water source in every other respect: `Block::is_water`,
//! `fluid` and `fluid_level` see a source, the flow simulation reads them as
//! `Block::WATER` (`World::cell`), buckets and sponges take them as water,
//! and removing them over a block that holds water leaves a source.
//!
//! A column starts in a water source directly above soul sand or a magma
//! block and runs up through every water source (or column cell) above it.
//! In Java 26.4.1, the water schedules a block tick 20 ticks after it
//! finds a base. A change to an existing column can schedule a five-tick
//! correction. Generated seeds and older saves use the fluid queue.
//!
//! Entities inside a column are pushed along `y` by [`push`]; the caps are the
//! familiar ones (up 0.7 inside and 1.8 at the surface, down 0.3 inside and
//! 0.9 at the surface, in blocks per tick).

use glam::{DVec3, IVec3};

use super::World;
use super::block::{Block, RenderKind, tex};
use super::chunk::{CHUNK_SIZE, CHUNK_SIZE_I};
use crate::datapack::game_tags::{BlockTag, block_changed, block_or};

/// First id of the track's reserved block states (10112–10239).
pub const FIRST: u16 = 10112;
/// A column that lifts entities (soul sand below).
pub const UP: Block = Block(FIRST);
/// A column that pulls entities down (magma block below).
pub const DOWN: Block = Block(FIRST + 1);
pub const LAST: u16 = FIRST + 1;

#[inline]
pub const fn is_column(b: Block) -> bool {
    b.0 == FIRST || b.0 == FIRST + 1
}

/// `drag`: the column pulls down.
#[inline]
pub const fn drags(b: Block) -> bool {
    b.0 == FIRST + 1
}

pub const fn registry(id: u16) -> Option<(&'static str, RenderKind, [u16; 6])> {
    match id {
        FIRST => Some(("bubble column", RenderKind::Translucent, [tex::BUBBLE_UP; 6])),
        id if id == FIRST + 1 => Some(("bubble column", RenderKind::Translucent, [tex::BUBBLE_DOWN; 6])),
        _ => None,
    }
}

/// The column a block below starts, if any (`BubbleColumnBlock.getColumnState`).
pub fn column_above(below: Block) -> Option<Block> {
    // A column extends itself first. Up wins if a pack names a base in both tags.
    if is_column(below) { Some(below) } else { base_column(below) }
}

fn base_column(below: Block) -> Option<Block> {
    if block_or(BlockTag::EnablesBubbleColumnPushUp, below, || below == Block::SOUL_SAND) {
        Some(UP)
    } else if block_or(BlockTag::EnablesBubbleColumnDragDown, below, || below == Block::MAGMA) {
        Some(DOWN)
    } else {
        None
    }
}

/// `canExistIn`: a still water source or a column cell.
#[inline]
pub fn can_exist_in(b: Block) -> bool {
    b == Block::WATER || is_column(b)
}

/// The vertical speed (blocks per tick) after a column cell acts on an
/// entity moving at `dy`. `surface` means the cell above is air.
pub fn push(dy: f64, down: bool, surface: bool) -> f64 {
    match (down, surface) {
        (true, true) => (dy - 0.03).max(-0.9),
        (false, true) => (dy + 0.1).min(1.8),
        (true, false) => (dy - 0.03).max(-0.3),
        (false, false) => (dy + 0.06).min(0.7),
    }
}

/// Applies every column cell the box `min..max` overlaps to the vertical
/// speed `dy` (blocks per tick). Returns the new speed and whether the box
/// touched a column; entities that touch one also reset their fall distance.
pub fn apply(get: impl Fn(IVec3) -> Option<Block>, min: DVec3, max: DVec3, mut dy: f64) -> Option<f64> {
    let eps = DVec3::splat(1.0e-5);
    let lo = (min + eps).floor().as_ivec3();
    let hi = (max - eps).floor().as_ivec3();
    let mut touched = false;
    for y in lo.y..=hi.y {
        for z in lo.z..=hi.z {
            for x in lo.x..=hi.x {
                let p = IVec3::new(x, y, z);
                let Some(b) = get(p).filter(|&b| is_column(b)) else { continue };
                touched = true;
                let surface = get(p + IVec3::Y) == Some(Block::AIR);
                dy = push(dy, drags(b), surface);
            }
        }
    }
    touched.then_some(dy)
}

/// The cells of a generated chunk (its low corner `origin`) that hold water
/// directly above a column base; they get columns on the first
/// fluid tick. The scan skips chunks that hold neither base. The top
/// layer is checked by [`World::seed_bubble_edges`] once both rows exist.
pub fn seeds(data: &super::chunk::ChunkData, origin: IVec3) -> Vec<IVec3> {
    use super::chunk::ChunkData;
    let changed =
        block_changed(BlockTag::EnablesBubbleColumnPushUp) || block_changed(BlockTag::EnablesBubbleColumnDragDown);
    let base = |b: Block| {
        if changed { !is_column(b) && column_above(b).is_some() } else { b == Block::SOUL_SAND || b == Block::MAGMA }
    };
    let may_hold = match data {
        ChunkData::Uniform(b) => *b == Block::WATER && base(*b),
        ChunkData::Bytes(bytes) if changed => bytes.contains(&(Block::WATER.0 as u8)),
        ChunkData::Bytes(bytes) => bytes.contains(&(Block::SOUL_SAND.0 as u8)),
        ChunkData::Paletted { palette, len, .. } => palette[..*len as usize].iter().any(|&b| base(b)),
        ChunkData::Dense(_) => true,
    };
    let mut out = Vec::new();
    if !may_hold {
        return out;
    }
    for y in 0..CHUNK_SIZE - 1 {
        for z in 0..CHUNK_SIZE {
            for x in 0..CHUNK_SIZE {
                if base(data.get(x, y, z)) && data.get(x, y + 1, z) == Block::WATER {
                    out.push(origin + IVec3::new(x as i32, y as i32 + 1, z as i32));
                }
            }
        }
    }
    out
}

impl World {
    /// When an edit makes a row persistent, remember which of its seam
    /// cells still need postprocessing. An unedited water row discards
    /// its generated ticks on unload, so its base must remember a seed
    /// until the first tick even when both rows have just arrived.
    pub(super) fn remember_bubble_edges(&mut self, pos: IVec3) {
        if self.generator.shape == super::terrain::Dimension::End {
            return;
        }
        let origin = pos * CHUNK_SIZE_I;
        let data = &self.chunks[&pos].data;
        for (dir, y) in [(IVec3::NEG_Y, 0), (IVec3::Y, CHUNK_SIZE - 1)] {
            let adjacent = pos + dir;
            let neighbour = self.chunks.get(&adjacent);
            if !self.contains_y(adjacent.y * CHUNK_SIZE_I)
                || neighbour.is_some_and(|s| y == 0 || s.modified || self.fluids.bubbles.is_empty())
            {
                continue;
            }
            let candidate = |b| if y == 0 { b == Block::WATER } else { base_column(b).is_some() };
            if data.uniform().is_some_and(|b| !candidate(b)) {
                continue;
            }
            for z in 0..CHUNK_SIZE {
                let mut mask = 0;
                for x in 0..CHUNK_SIZE {
                    if candidate(data.get(x, y, z))
                        && (neighbour.is_none()
                            || self.fluids.bubbles.contains(&(origin + IVec3::new(x as i32, CHUNK_SIZE_I, z as i32))))
                    {
                        mask |= 1 << x;
                    }
                }
                if mask != 0 {
                    self.fluids.bubble_edges.insert(origin + IVec3::new(0, y as i32, z as i32), mask);
                }
            }
        }
    }

    /// Replacing a source or its support leaves any further updates to
    /// placement rules, even when a strict edit restores the same state
    /// before the first fluid tick.
    pub(super) fn forget_bubble_seed(&mut self, p: IVec3, local: IVec3) {
        if !self.fluids.bubbles.is_empty() {
            self.fluids.bubbles.remove(&p);
            self.fluids.bubbles.remove(&(p + IVec3::Y));
        }
        if self.fluids.bubble_edges.is_empty() || (local.y != 0 && local.y != CHUNK_SIZE_I - 1) {
            return;
        }
        let key = p.with_x(p.x - local.x);
        self.forget_bubble_edge(key, local.x);
        if local.y == 0 {
            self.forget_bubble_edge(key - IVec3::Y, local.x);
        }
    }

    fn forget_bubble_edge(&mut self, key: IVec3, x: i32) {
        if let Some(bits) = self.fluids.bubble_edges.get_mut(&key) {
            *bits &= !(1 << x);
            if *bits == 0 {
                self.fluids.bubble_edges.remove(&key);
            }
        }
    }

    /// Optional `bubble_edges` entries. Each stores the first cell of a
    /// horizontal line and its mask, separate from scheduled fluid ticks.
    pub(super) fn bubble_edges_to_string(&self) -> String {
        let mut lines: Vec<_> = self.fluids.bubble_edges.iter().collect();
        lines.sort_unstable_by_key(|(p, _)| (p.x, p.y, p.z));
        lines.iter().map(|(p, bits)| format!("{},{},{},{bits}", p.x, p.y, p.z)).collect::<Vec<_>>().join("|")
    }

    pub(super) fn load_bubble_edge(&mut self, entry: &str, owner: Option<IVec3>) -> Option<IVec3> {
        let mut fields = entry.split(',');
        let p = IVec3::new(fields.next()?.parse().ok()?, fields.next()?.parse().ok()?, fields.next()?.parse().ok()?);
        let mask = fields.next()?.parse::<u32>().ok()?;
        let local = super::chunk::local_of(p);
        let c = super::chunk::chunk_of(p);
        if fields.next().is_some()
            || mask == 0
            || local.x != 0
            || (local.y != 0 && local.y != CHUNK_SIZE_I - 1)
            || p.y <= self.min_y()
            || p.y >= self.max_y() - 1
            || owner.is_some_and(|pos| pos != c)
        {
            return None;
        }
        self.fluids.bubble_edges.insert(p, mask);
        Some(c)
    }

    pub(super) fn load_bubble_edges(&mut self, text: &str, owner: IVec3) {
        for entry in text.split('|') {
            self.load_bubble_edge(entry, Some(owner));
        }
    }

    /// Java 26.4.1's `Blocks.postProcessAbove` on magma and soul sand
    /// marks the water even across sections. Check each shared face when
    /// its second row arrives, without putting unloaded cells on the queue.
    pub(super) fn seed_bubble_edges(&mut self, pos: IVec3) {
        if self.remote || self.generator.shape == super::terrain::Dimension::End {
            return;
        }
        for above in [pos, pos + IVec3::Y] {
            let Some(upper) = self.chunks.get(&above) else { continue };
            let Some(lower) = self.chunks.get(&(above - IVec3::Y)) else { continue };
            let possible = upper.data.uniform().is_none_or(|b| b == Block::WATER)
                && lower.data.uniform().is_none_or(|b| column_above(b).is_some());
            if !possible && self.fluids.bubble_edges.is_empty() {
                continue;
            }
            for z in 0..CHUNK_SIZE {
                let start = above * CHUNK_SIZE_I + IVec3::Z * z as i32;
                // Saved blocks already have their own ticks. Only an
                // unprocessed cell of a modified row is still generated.
                let mut untouched = |p, modified| {
                    let pending = self.fluids.bubble_edges.remove(&p);
                    if modified { pending.unwrap_or(0) } else { u32::MAX }
                };
                let water = untouched(start, upper.modified);
                let bases = untouched(start - IVec3::Y, lower.modified);
                if !possible || water == 0 {
                    continue;
                }
                let mut pending = 0;
                for x in 0..CHUNK_SIZE {
                    if water & (1 << x) == 0 || upper.data.get(x, 0, z) != Block::WATER {
                        continue;
                    }
                    // An earlier tick may have reached the top of the lower
                    // row. Continue that column even if it has been saved.
                    let below = lower.data.get(x, CHUNK_SIZE - 1, z);
                    if is_column(below) || (bases & (1 << x) != 0 && base_column(below).is_some()) {
                        self.fluids.bubbles.insert(start + IVec3::X * x as i32);
                        if lower.modified && !upper.modified && !is_column(below) {
                            pending |= 1 << x;
                        }
                    }
                }
                if pending != 0 {
                    self.fluids.bubble_edges.insert(start - IVec3::Y, pending);
                }
            }
        }
    }

    /// LiquidBlock.tryScheduleBubbleBlockColumn runs for a placed source,
    /// a neighbour notification or a shape update from directly below.
    /// Known shapes still run onPlace. The base has no such callback.
    pub(super) fn start_water_column(&mut self, p: IVec3) {
        if !self.remote && self.get_block(p - IVec3::Y).and_then(base_column).is_some() {
            self.schedule_redstone(p, 20, 0);
        }
    }

    /// BubbleColumnBlock.updateShape. The top cell can extend into a new
    /// source. Removing or replacing a base affects the cell above it.
    pub(super) fn column_shape_update(&mut self, p: IVec3, toward: IVec3) {
        if !self.remote
            && (toward == IVec3::NEG_Y
                || (toward == IVec3::Y && self.get_block(p + IVec3::Y) == Some(Block::WATER))
                || self.get_block(p - IVec3::Y).is_some_and(|b| column_above(b).is_none()))
        {
            self.schedule_redstone(p, 5, 0);
        }
    }

    /// A saved seed at the foot of a row can arrive before its base.
    /// Keep it asleep, including for the simulation's idle check.
    pub(super) fn bubble_ready(&self, p: IVec3) -> bool {
        self.contains_y(p.y)
            && self.is_block_ticking(p)
            && (p.y.rem_euclid(CHUNK_SIZE_I) != 0 || self.is_loaded(p - IVec3::Y))
    }

    /// Generated seeds and columns queued by older saves.
    pub(super) fn tick_bubbles(&mut self) {
        if self.fluids.bubbles.is_empty() {
            return;
        }
        let batch: Vec<_> = self.fluids.bubbles.iter().copied().filter(|&p| self.bubble_ready(p)).collect();
        for p in &batch {
            self.fluids.bubbles.remove(p);
        }
        for p in batch {
            self.update_column(p);
        }
    }

    /// Re-derives the chain of water sources and column cells that starts at
    /// `start` from the block below it.
    pub(super) fn update_column(&mut self, start: IVec3) {
        if !self.get_block(start).is_some_and(can_exist_in) {
            return;
        }
        let Some(below) = self.get_block(start - IVec3::Y) else { return };
        let want = column_above(below).unwrap_or(Block::WATER);
        let mut p = start;
        while let Some(b) = self.get_block(p).filter(|&b| can_exist_in(b)) {
            if b == want {
                // Java always tries the cell above the ticked one, then
                // stops at the first unchanged cell.
                if p != start {
                    break;
                }
            } else if !self.edit_exact_flags(p, want, super::redstone_order::flags::UPDATE_CLIENTS) {
                break;
            }
            p += IVec3::Y;
        }
    }
}

#[cfg(test)]
mod tests;
