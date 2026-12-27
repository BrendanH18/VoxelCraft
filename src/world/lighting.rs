//! Authoritative block light and skylight, independent of render meshes.
//! Increasing light floods outward; removal clears dependent paths before
//! relighting from surviving sources. Only lit chunks allocate packed nibble
//! arrays, one per layer.
//!
//! Skylight follows Java's sky light engine: every cell above a column's
//! highest light-dampening block is a source at level 15, and light spreads
//! from there losing `max(1, dampening)` per step, like block light. Sources
//! are implied by the column heightmap rather than stored. A column is lit
//! only once all of its chunks are loaded, so its heightmap is complete, and
//! [`World::sky_light`] reports unknown light until the surrounding 3x3
//! columns are lit: values beside unloaded terrain are never guessed.

use glam::{IVec2, IVec3};

use super::block::Block;
use super::chunk::{CHUNK_SIZE, CHUNK_SIZE_I, CHUNK_VOLUME, ChunkData, chunk_of, index, local_of};
use super::{ChunkSlot, World, column_of};
use crate::mesh::NO_HEIGHT;

const SIDES: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];
const HORIZONTAL: [IVec3; 4] = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];
const MAX_LIGHT: u8 = 15;

/// The centre bit represents this chunk. A cell in a padded border
/// also appears in the adjacent chunk's snapshot. Expand each axis
/// in the same x, z, y order as `World::mesh_job_input`.
fn mesh_readers(local: IVec3) -> u32 {
    fn axis(bits: u32, stride: u32, at: i32) -> u32 {
        let margin = crate::mesh::MARGIN as i32;
        if at < margin {
            bits | (bits >> stride)
        } else if at >= CHUNK_SIZE_I - margin {
            bits | (bits << stride)
        } else {
            bits
        }
    }
    let bits = axis(1 << 13, 1, local.x);
    let bits = axis(bits, 3, local.z);
    axis(bits, 9, local.y)
}

/// Packed light levels of one chunk, for either layer. The array is shared
/// copy-on-write, so a mesh job's snapshot is a reference count, not a copy
/// (v0.18 Track 10); a write after a snapshot copies it first.
#[derive(Clone, Debug)]
pub(crate) struct BlockLight {
    cells: std::sync::Arc<[u8; CHUNK_VOLUME / 2]>,
    lit: usize,
}

fn nibble(cells: &[u8; CHUNK_VOLUME / 2], i: usize) -> u8 {
    cells[i / 2] >> (i % 2 * 4) & 15
}

/// Tests only read the mesh snapshot. Keep its packed allocation directly
/// instead of copying it into shared, writable gameplay storage.
#[cfg(test)]
#[derive(Debug)]
pub(crate) struct ReferenceLight(pub Box<[u8; CHUNK_VOLUME / 2]>);

#[cfg(test)]
impl ReferenceLight {
    pub(crate) fn get(&self, x: usize, y: usize, z: usize) -> u8 {
        nibble(&self.0, index(x, y, z))
    }
}

impl BlockLight {
    /// Allocate a dark packed array; the owning chunk drops it again when no cells remain lit.
    fn new() -> Self {
        Self { cells: std::sync::Arc::new([0; CHUNK_VOLUME / 2]), lit: 0 }
    }

    /// The light of a chunk whose cells hold these `levels`; `None` for a
    /// dark one.
    pub(super) fn pack(levels: &[u8]) -> Option<Self> {
        let lit = levels.iter().filter(|&&level| level != 0).count();
        (lit > 0).then(|| {
            let mut cells = [0; CHUNK_VOLUME / 2];
            for (cell, pair) in cells.iter_mut().zip(levels.as_chunks::<2>().0) {
                *cell = pair[0] | pair[1] << 4;
            }
            Self { cells: std::sync::Arc::new(cells), lit }
        })
    }

    /// Read a light level in 0..=15 at chunk-local coordinates in 0..32.
    pub(crate) fn get(&self, x: usize, y: usize, z: usize) -> u8 {
        self.at(index(x, y, z))
    }

    /// Read a light level in 0..=15 at a chunk-linear index.
    fn at(&self, i: usize) -> u8 {
        nibble(&self.cells, i)
    }

    /// Write a light level in 0..=15 at a chunk-linear index, maintaining the count of lit cells.
    fn set(&mut self, i: usize, level: u8) {
        let shift = i % 2 * 4;
        let old = self.cells[i / 2] >> shift & 15;
        self.lit = self.lit + usize::from(level != 0) - usize::from(old != 0);
        let cells = std::sync::Arc::make_mut(&mut self.cells);
        cells[i / 2] = (cells[i / 2] & !(15 << shift)) | level << shift;
    }

    /// Initialize light from the chunk's own emitters, allocating nothing for source-free chunks.
    fn emitters(data: &ChunkData) -> Option<Self> {
        if let Some(b) = data.uniform() {
            let e = b.emission();
            return (e > 0)
                .then(|| Self { cells: std::sync::Arc::new([e | e << 4; CHUNK_VOLUME / 2]), lit: CHUNK_VOLUME });
        }
        let mut light = None;
        let mut i = 0usize;
        data.for_each_block(|b| {
            let e = b.emission();
            if e > 0 {
                light.get_or_insert_with(Self::new).set(i, e);
            }
            i += 1;
        });
        light
    }
}

/// Which light a queue or query works on: Java's `LightLayer.BLOCK` or `SKY`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Layer {
    Block,
    Sky,
}

#[derive(Default)]
pub(super) struct LightUpdates {
    /// Storage columns (32 x 32 blocks) that received queued work since the
    /// queue was last empty: a superset of where work is pending, kept as
    /// entries are queued (v1.0 Track 2, [`World::light_pending_near`]).
    columns: rustc_hash::FxHashSet<IVec2>,
    /// The column last added to `columns`, so runs of entries in one
    /// column cost one comparison each.
    last_column: Option<IVec2>,
    remove: Vec<(IVec3, u8)>,
    /// Seeds: cells that recompute their level from their neighbours.
    increase: Vec<IVec3>,
    /// Cells already raised whose neighbours still need to be considered,
    /// consumed from `flood_head` so a time-boxed update can pause in the middle.
    flood: Vec<IVec3>,
    flood_head: usize,
    /// Most entries both queues held at once since the last [`World::take_light_peak`].
    peak: usize,
}

impl LightUpdates {
    /// Whether all pending light removals and increases have been resolved.
    pub fn is_empty(&self) -> bool {
        self.remove.is_empty() && self.increase.is_empty() && self.flood_head == self.flood.len()
    }

    fn note_peak(&mut self) {
        self.peak = self.peak.max(self.remove.len() + self.increase.len());
    }

    /// Notes that queued work reaches the column holding `p`.
    fn note_column(&mut self, p: IVec3) {
        let c = IVec2::new(p.x >> 5, p.z >> 5);
        if self.last_column != Some(c) {
            self.last_column = Some(c);
            self.columns.insert(c);
        }
    }

    fn push_remove(&mut self, entry: (IVec3, u8)) {
        self.note_column(entry.0);
        self.remove.push(entry);
    }

    fn push_increase(&mut self, p: IVec3) {
        self.note_column(p);
        self.increase.push(p);
    }

    /// Notes the columns of entries queued in bulk from `from` on.
    fn note_increases_from(&mut self, from: usize) {
        for i in from..self.increase.len() {
            let p = self.increase[i];
            self.note_column(p);
        }
    }

    fn note_removals_from(&mut self, from: usize) {
        for i in from..self.remove.len() {
            let p = self.remove[i].0;
            self.note_column(p);
        }
    }
}

impl World {
    fn updates(&mut self, layer: Layer) -> &mut LightUpdates {
        match layer {
            Layer::Block => &mut self.light_updates,
            Layer::Sky => &mut self.sky_updates,
        }
    }

    /// The largest number of queued block and sky light entries since the
    /// previous call: evidence that edits and streaming stay bounded.
    pub fn take_light_peak(&mut self) -> usize {
        let peak = self.light_updates.peak.max(self.sky_updates.peak);
        self.light_updates.peak = 0;
        self.sky_updates.peak = 0;
        peak
    }

    /// Raw heightmap entry (highest light-dampening block, or `NO_HEIGHT`)
    /// of a column whose skylight has been seeded; `None` otherwise.
    fn lit_height(&self, p: IVec3) -> Option<i32> {
        let col = self.columns.get(&IVec2::new(p.x >> 5, p.z >> 5)).filter(|c| c.sky_lit)?;
        let l = local_of(p);
        Some(col.heights[(l.x + l.z * CHUNK_SIZE_I) as usize] as i32)
    }

    /// A cell of a lit column above its heightmap: an implied level-15 skylight source.
    fn sky_source(&self, p: IVec3) -> bool {
        self.lit_height(p).is_some_and(|h| p.y > h)
    }

    fn layer_light(slot: &ChunkSlot, layer: Layer) -> Option<&BlockLight> {
        match layer {
            Layer::Block => slot.block_light.as_ref(),
            Layer::Sky => slot.sky_light.as_ref(),
        }
    }

    /// Read stored light without borrowing from adjacent cells; unloaded or unlit cells return zero.
    fn stored(&self, layer: Layer, p: IVec3) -> u8 {
        let l = local_of(p);
        self.chunks
            .get(&chunk_of(p))
            .and_then(|s| Self::layer_light(s, layer))
            .map_or(0, |light| light.get(l.x as usize, l.y as usize, l.z as usize))
    }

    fn raw_block_light(&self, p: IVec3) -> u8 {
        self.stored(Layer::Block, p)
    }

    /// A cell's current level in a layer, counting implied sky sources.
    pub(super) fn level(&self, layer: Layer, p: IVec3) -> u8 {
        match layer {
            Layer::Block => self.stored(Layer::Block, p),
            Layer::Sky => match self.lit_height(p) {
                Some(h) if p.y > h => MAX_LIGHT,
                Some(_) => self.stored(Layer::Sky, p),
                None => 0,
            },
        }
    }

    /// A lightable cell's block and current level in one lookup per map.
    // Physics treats space above the world as air. Lighting needs actual
    // storage, so it must never enqueue that virtual air or unloaded cells;
    // skylight also stays out of columns that are not lit yet.
    fn light_cell(&self, layer: Layer, p: IVec3) -> Option<(Block, u8)> {
        let height = match layer {
            Layer::Block => None,
            Layer::Sky => Some(self.lit_height(p)?),
        };
        let slot = self.chunks.get(&chunk_of(p))?;
        let l = local_of(p);
        let i = index(l.x as usize, l.y as usize, l.z as usize);
        let b = slot.data.get(l.x as usize, l.y as usize, l.z as usize);
        let level = match height {
            Some(h) if p.y > h => MAX_LIGHT,
            _ => Self::layer_light(slot, layer).map_or(0, |light| light.at(i)),
        };
        Some((b, level))
    }

    /// Neighbours of `p` that `level` would brighten, with their new levels.
    /// Neighbours in the same chunk reuse its storage and column heightmap
    /// instead of looking them up again.
    fn flood_from(&self, layer: Layer, p: IVec3, level: u8, out: &mut [(IVec3, u8); 6]) -> usize {
        let home = chunk_of(p);
        let (Some(slot), col) = (self.chunks.get(&home), self.columns.get(&IVec2::new(home.x, home.z))) else {
            return 0;
        };
        let l = local_of(p);
        let from = slot.data.get(l.x as usize, l.y as usize, l.z as usize);
        let mut found = 0;
        for (face, d) in SIDES.into_iter().enumerate() {
            let n = p + d;
            let (b, old) = if chunk_of(n) == home {
                let l = local_of(n);
                let b = slot.data.get(l.x as usize, l.y as usize, l.z as usize);
                let source = layer == Layer::Sky
                    && col.is_some_and(|c| n.y > c.heights[(l.x + l.z * CHUNK_SIZE_I) as usize] as i32);
                let stored = || {
                    Self::layer_light(slot, layer)
                        .map_or(0, |light| light.at(index(l.x as usize, l.y as usize, l.z as usize)))
                };
                (b, if source { MAX_LIGHT } else { stored() })
            } else {
                let Some(cell) = self.light_cell(layer, n) else { continue };
                cell
            };
            if b.light_opacity() >= 15 || super::light_shape::occludes(from, b, face) {
                continue;
            }
            let next = level.saturating_sub(b.light_opacity().max(1));
            if next > old {
                out[found] = (n, next);
                found += 1;
            }
        }
        found
    }

    /// The level a cell holds on its own: block emission or an implied sky source.
    fn source_level(&self, layer: Layer, p: IVec3) -> u8 {
        match layer {
            Layer::Block => self.get_block(p).map_or(0, Block::emission),
            Layer::Sky if self.sky_source(p) => MAX_LIGHT,
            Layer::Sky => 0,
        }
    }

    /// Update a loaded cell, allocating on first light and releasing storage
    /// when its chunk becomes dark. Implied sky sources are never stored.
    fn store(&mut self, layer: Layer, p: IVec3, level: u8) {
        if layer == Layer::Sky && level != 0 && self.sky_source(p) {
            return;
        }
        self.store_raw(layer, p, level);
    }

    /// [`World::store`] for a cell known not to be an implied sky source.
    fn store_raw(&mut self, layer: Layer, p: IVec3, level: u8) {
        let Some(slot) = self.chunks.get_mut(&chunk_of(p)) else { return };
        let light = match layer {
            Layer::Block => &mut slot.block_light,
            Layer::Sky => &mut slot.sky_light,
        };
        if level == 0 && light.is_none() {
            return;
        }
        let l = local_of(p);
        let packed = light.get_or_insert_with(BlockLight::new);
        let i = index(l.x as usize, l.y as usize, l.z as usize);
        if packed.at(i) == level {
            return;
        }
        if self.meshes_enabled {
            if slot.light_readers == 0 {
                self.light_mesh_changed.push(chunk_of(p));
            }
            slot.light_readers |= mesh_readers(l);
        }
        packed.set(i, level);
        if packed.lit == 0 {
            *light = None;
        }
    }

    /// Current authoritative gameplay block light (0..=15). Unloaded cells are dark.
    pub fn block_light(&self, p: IVec3) -> u8 {
        self.raw_block_light(p)
    }

    /// Gameplay skylight (0..=15), Java's `LightLayer.SKY` level before the
    /// time of day darkens it. The Nether has none. `None` where it cannot be
    /// exact: cells whose column or a
    /// horizontal neighbour column is not fully loaded and lit.
    pub fn sky_light(&self, p: IVec3) -> Option<u8> {
        if !self.generator.dimension.has_skylight() {
            return Some(0);
        }
        let key = IVec2::new(p.x >> 5, p.z >> 5);
        let lit = (-1..=1)
            .all(|dz| (-1..=1).all(|dx| self.columns.get(&(key + IVec2::new(dx, dz))).is_some_and(|c| c.sky_lit)));
        if !lit {
            return None;
        }
        if p.y >= self.max_y() {
            return Some(MAX_LIGHT);
        }
        Some(self.level(Layer::Sky, p))
    }

    /// Java's `getMaxLocalRawBrightness(pos, darken)`: the brighter of the
    /// darkened skylight and block light, `None` where skylight is unknown.
    pub fn raw_brightness(&self, p: IVec3, sky_darken: u8) -> Option<u8> {
        Some(self.sky_light(p)?.saturating_sub(sky_darken).max(self.block_light(p)))
    }

    /// Queue removal and relighting after an edit changes emission or opacity.
    /// `old_level` is the cell's stored light before the edit.
    pub(super) fn light_block_changed(&mut self, p: IVec3, old: Block, new: Block, old_level: u8) {
        if old.emission() == new.emission()
            && old.light_opacity() == new.light_opacity()
            && !old.uses_shape_for_light_occlusion()
            && !new.uses_shape_for_light_occlusion()
        {
            return;
        }
        let emission = new.emission();
        self.store(Layer::Block, p, emission);
        if old_level > emission {
            self.light_updates.push_remove((p, old_level));
        }
        self.light_updates.push_increase(p);
        for d in SIDES {
            if self.raw_block_light(p + d) > 1 {
                self.light_updates.push_increase(p + d);
            }
        }
    }

    /// Queue skylight changes after an edit in a lit column. `old_height` and
    /// `new_height` are the column's raw heightmap entries around the edit:
    /// cells that stop being sources lose their implied level, cells that
    /// become sources start spreading it, and an opacity change beneath the
    /// heightmap relights like block light.
    pub(super) fn sky_block_changed(&mut self, p: IVec3, old: Block, new: Block, old_height: i32, new_height: i32) {
        if self.lit_height(p).is_none() {
            return;
        }
        let min_y = self.min_y();
        if new_height > old_height {
            for y in (old_height + 1).max(min_y)..=new_height {
                let q = p.with_y(y);
                self.sky_updates.push_remove((q, MAX_LIGHT));
                self.sky_updates.push_increase(q);
            }
        } else if new_height < old_height {
            for y in (new_height + 1).max(min_y)..=old_height {
                let q = p.with_y(y);
                self.clear_sky(q);
                self.sky_updates.push_increase(q);
            }
        } else if p.y <= new_height
            && (old.light_opacity() != new.light_opacity()
                || old.uses_shape_for_light_occlusion()
                || new.uses_shape_for_light_occlusion())
        {
            let old_level = self.stored(Layer::Sky, p);
            self.clear_sky(p);
            if old_level > 0 {
                self.sky_updates.push_remove((p, old_level));
            }
            self.sky_updates.push_increase(p);
            for d in SIDES {
                if self.level(Layer::Sky, p + d) > 1 {
                    self.sky_updates.push_increase(p + d);
                }
            }
        }
        self.sky_updates.note_peak();
    }

    /// Drop a stored sky level, including one left in a cell that just became a source.
    fn clear_sky(&mut self, p: IVec3) {
        let Some(slot) = self.chunks.get_mut(&chunk_of(p)) else { return };
        let Some(light) = slot.sky_light.as_mut() else { return };
        let l = local_of(p);
        light.set(index(l.x as usize, l.y as usize, l.z as usize), 0);
        if light.lit == 0 {
            slot.sky_light = None;
        }
    }

    /// Seed a newly installed chunk's sources and queue incoming light from loaded neighbours.
    pub(super) fn load_block_light(&mut self, pos: IVec3) {
        let data = &self.chunks[&pos].data;
        let base = pos * CHUNK_SIZE_I;
        let light = BlockLight::emitters(data);
        // Interior cells of a lava sea need no queue entries: their
        // neighbours already emit the same light. Seed only its surface.
        if light.is_some() {
            let mut i = 0usize;
            data.for_each_block(|b| {
                let e = b.emission();
                let l = IVec3::new((i & 31) as i32, (i >> 10) as i32, (i >> 5 & 31) as i32);
                if e > 1
                    && SIDES.into_iter().any(|d| {
                        let n = l + d;
                        if n.min_element() < 0 || n.max_element() >= CHUNK_SIZE_I {
                            return true;
                        }
                        let b = data.get(n.x as usize, n.y as usize, n.z as usize);
                        b.light_opacity() < 15 && b.emission() < e.saturating_sub(b.light_opacity().max(1))
                    })
                {
                    self.light_updates.push_increase(base + l);
                }
                i += 1;
            });
        }
        self.chunks.get_mut(&pos).unwrap().block_light = light;
        // Surviving neighbour light must also enter a newly loaded chunk.
        for d in SIDES {
            let neighbor = pos + d;
            if self.chunks.get(&neighbor).is_none_or(|s| s.block_light.is_none()) {
                continue;
            }
            let axis = if d.x != 0 {
                0
            } else if d.y != 0 {
                1
            } else {
                2
            };
            for u in 0..CHUNK_SIZE_I {
                for v in 0..CHUNK_SIZE_I {
                    let mut l = IVec3::ZERO;
                    l[axis] = if d[axis] > 0 { CHUNK_SIZE_I } else { -1 };
                    l[(axis + 1) % 3] = u;
                    l[(axis + 2) % 3] = v;
                    let p = base + l;
                    if self.raw_block_light(p) > 1 {
                        self.light_updates.push_increase(p);
                    }
                }
            }
        }
        self.light_updates.note_peak();
    }

    /// Queue removal at an unloaded chunk's lit borders so surviving chunks can relight.
    pub(super) fn unload_block_light(&mut self, pos: IVec3, light: Option<&BlockLight>) {
        let Some(light) = light else { return };
        let base = pos * CHUNK_SIZE_I;
        for axis in 0..3 {
            for side in [0, CHUNK_SIZE_I - 1] {
                for u in 0..CHUNK_SIZE_I {
                    for v in 0..CHUNK_SIZE_I {
                        let mut l = IVec3::ZERO;
                        l[axis] = side;
                        l[(axis + 1) % 3] = u;
                        l[(axis + 2) % 3] = v;
                        let level = light.get(l.x as usize, l.y as usize, l.z as usize);
                        if level > 1 {
                            self.light_updates.push_remove((base + l, level));
                        }
                    }
                }
            }
        }
        self.light_updates.note_peak();
    }

    /// Queues `cells` whose light their neighbours have yet to take.
    pub(super) fn queue_increases(&mut self, layer: Layer, cells: Vec<IVec3>) {
        let updates = self.updates(layer);
        let queued = updates.increase.len();
        updates.increase.extend(cells);
        updates.note_increases_from(queued);
        updates.note_peak();
    }

    /// Whether a cell exists and lets light through (dampening below 15).
    fn transmits(&self, p: IVec3) -> bool {
        self.get_block(p).is_some_and(|b| b.light_opacity() < MAX_LIGHT)
    }

    /// Seed the skylight of a fully loaded column once its heightmap is
    /// complete: queue its implied sources wherever they border a
    /// transparent non-source cell, in this column or a lit neighbour, plus
    /// light already stored along a lit neighbour's border.
    pub(super) fn light_sky_column(&mut self, key: IVec2) {
        if !self.generator.dimension.has_skylight() {
            return;
        }
        let full = self.column_chunks();
        let Some(col) = self.columns.get_mut(&key) else { return };
        if col.sky_lit || col.loaded != full {
            return;
        }
        col.sky_lit = true;
        self.columns_changed = super::next_revision();
        let (min_y, max_y) = (self.min_y(), self.max_y());
        let rows = self.generator.dimension.chunk_rows();
        let base = IVec3::new(key.x * CHUNK_SIZE_I, 0, key.y * CHUNK_SIZE_I);
        let mut seeds = std::mem::take(&mut self.sky_updates.increase);
        let queued = seeds.len();
        for lz in 0..CHUNK_SIZE_I {
            for lx in 0..CHUNK_SIZE_I {
                let p0 = base + IVec3::new(lx, 0, lz);
                let h = self.lit_height(p0).unwrap_or(NO_HEIGHT as i32);
                // Leaves and water at the top take light from the source above.
                if h >= min_y && h + 1 < max_y && self.transmits(p0.with_y(h)) {
                    seeds.push(p0.with_y(h + 1));
                }
                for d in HORIZONTAL {
                    let n0 = p0 + d;
                    let Some(nh) = self.lit_height(n0) else { continue };
                    for y in (h + 1).max(min_y)..=nh.min(max_y - 1) {
                        if self.transmits(n0.with_y(y)) {
                            seeds.push(p0.with_y(y));
                        }
                    }
                    if column_of(chunk_of(n0)) == key {
                        continue;
                    }
                    // A lit neighbour's sources beside our transparent cells.
                    for y in (nh + 1).max(min_y)..=h.min(max_y - 1) {
                        if self.transmits(p0.with_y(y)) {
                            seeds.push(n0.with_y(y));
                        }
                    }
                    // Light the neighbour already holds below both heightmaps.
                    let top = h.min(nh);
                    for cy in rows.clone() {
                        let lo = cy * CHUNK_SIZE_I;
                        if lo > top {
                            break;
                        }
                        let Some(light) = self.chunks.get(&chunk_of(n0.with_y(lo))).and_then(|s| s.sky_light.as_ref())
                        else {
                            continue;
                        };
                        let nl = local_of(n0);
                        for ly in 0..CHUNK_SIZE.min((top - lo + 1) as usize) {
                            if light.get(nl.x as usize, ly, nl.z as usize) > 1 {
                                seeds.push(n0.with_y(lo + ly as i32));
                            }
                        }
                    }
                }
            }
        }
        self.sky_updates.increase = seeds;
        self.sky_updates.note_increases_from(queued);
        self.sky_updates.note_peak();
    }

    /// Before a lit column loses a chunk (or its data is replaced), queue
    /// removal of the light it passed into lit neighbours, then forget its
    /// skylight. Neighbours relight from their own surviving sources.
    pub(super) fn unlight_sky_column(&mut self, key: IVec2) {
        if !self.columns.get(&key).is_some_and(|c| c.sky_lit) {
            return;
        }
        let (min_y, max_y) = (self.min_y(), self.max_y());
        let base = IVec3::new(key.x * CHUNK_SIZE_I, 0, key.y * CHUNK_SIZE_I);
        let mut removals = std::mem::take(&mut self.sky_updates.remove);
        let queued = removals.len();
        for i in 0..CHUNK_SIZE_I {
            let edges = [
                (IVec3::new(CHUNK_SIZE_I - 1, 0, i), IVec3::X),
                (IVec3::new(0, 0, i), IVec3::NEG_X),
                (IVec3::new(i, 0, CHUNK_SIZE_I - 1), IVec3::Z),
                (IVec3::new(i, 0, 0), IVec3::NEG_Z),
            ];
            for (l, d) in edges {
                let p0 = base + l;
                let n0 = p0 + d;
                let (Some(h), Some(nh)) = (self.lit_height(p0), self.lit_height(n0)) else { continue };
                // Above both heightmaps every pair is two sources.
                for y in min_y..=h.max(nh).min(max_y - 1) {
                    let (p, n) = (p0.with_y(y), n0.with_y(y));
                    let lp = self.level(Layer::Sky, p);
                    if lp > 1 && y <= nh && self.transmits(n) && self.level(Layer::Sky, n) < lp {
                        removals.push((p, lp));
                    }
                }
            }
        }
        self.sky_updates.remove = removals;
        self.sky_updates.note_removals_from(queued);
        self.sky_updates.note_peak();
        self.columns.get_mut(&key).unwrap().sky_lit = false;
        for cy in self.generator.dimension.chunk_rows() {
            if let Some(slot) = self.chunks.get_mut(&IVec3::new(key.x, cy, key.y)) {
                slot.sky_light = None;
            }
        }
    }

    /// Resolve batched block and sky light changes before gameplay queries.
    /// Called after edits, streaming, and world simulation steps; no workers
    /// or meshes required. Always completes; see [`World::update_block_light_within`]
    /// for the time-boxed form the per-tick path uses.
    pub fn update_block_light(&mut self) {
        let mut budget = Budget::unlimited();
        self.run_light(Layer::Block, &mut budget);
        self.run_light(Layer::Sky, &mut budget);
        self.light_visits += u64::from(budget.visits);
        self.invalidate_light_meshes();
        self.flush_sync_meshes();
    }

    /// v1.13 Track 6: the cells [`World::update_block_light`] has worked at
    /// since the level opened. What a mod's change of a block adds is what
    /// its light cost, and the same each time once the light was settled
    /// ([`World::settle_light`]).
    pub fn light_visits(&self) -> u64 {
        self.light_visits
    }

    /// Resolves the light that waits, if any does.
    pub fn settle_light(&mut self) {
        if !self.light_settled() {
            self.update_block_light();
        }
    }

    /// Resolve pending light for roughly `budget` of wall time, then stop with the
    /// rest still queued (the next call resumes it, and edits made meanwhile are
    /// merged correctly). Each call does at least [`LIGHT_MIN_VISITS`] cell visits
    /// so a backlog always drains. Returns whether everything is resolved.
    /// Queries made before then read levels that have not caught up; spawning
    /// waits on [`World::light_settled`].
    pub fn update_block_light_within(&mut self, budget: std::time::Duration) -> bool {
        let mut budget = Budget::until(std::time::Instant::now() + budget);
        self.run_light(Layer::Block, &mut budget);
        self.run_light(Layer::Sky, &mut budget);
        self.invalidate_light_meshes();
        self.flush_sync_meshes();
        self.light_settled()
    }

    /// Whether no block or sky light work is queued.
    pub fn light_settled(&self) -> bool {
        self.light_updates.is_empty() && self.sky_updates.is_empty()
    }

    fn run_light(&mut self, layer: Layer, budget: &mut Budget) {
        let mut queue = std::mem::take(self.updates(layer));
        while let Some((p, level)) = queue.remove.pop() {
            for d in SIDES {
                let n = p + d;
                let old = self.level(layer, n);
                if old == 0 {
                    continue;
                }
                if old < level {
                    let own = self.source_level(layer, n);
                    if old > own {
                        self.store(layer, n, own);
                        queue.remove.push((n, old));
                    }
                    if own > 0 {
                        queue.increase.push(n);
                    }
                } else {
                    queue.increase.push(n);
                }
            }
            queue.note_peak();
            // Removals finish before any increase starts, so a pause here
            // resumes with the removal phase.
            if budget.spent() {
                break;
            }
        }
        // Queued seeds recompute their level from every neighbour; cells
        // queued during the flood already hold the level that reached them.
        while queue.remove.is_empty() && !budget.spent_now() {
            let seed = queue.increase.pop();
            let Some(p) = seed.or_else(|| {
                let p = queue.flood.get(queue.flood_head).copied()?;
                queue.flood_head += 1;
                Some(p)
            }) else {
                break;
            };
            let from_flood = seed.is_none();
            budget.visit();
            let Some((b, mut level)) = self.light_cell(layer, p) else { continue };
            if !from_flood {
                if layer == Layer::Block {
                    level = level.max(b.emission());
                }
                if b.light_opacity() < 15 {
                    for (face, d) in SIDES.into_iter().enumerate() {
                        let n = p + d;
                        let from = self.get_block(n).unwrap_or(Block::BEDROCK);
                        if !super::light_shape::occludes(b, from, face) {
                            level = level.max(self.level(layer, n).saturating_sub(b.light_opacity().max(1)));
                        }
                    }
                }
                self.store(layer, p, level);
            }
            if level <= 1 {
                continue;
            }
            let mut brighter = [(IVec3::ZERO, 0); 6];
            let found = self.flood_from(layer, p, level, &mut brighter);
            for &(n, next) in &brighter[..found] {
                // Below 15, so never an implied sky source.
                self.store_raw(layer, n, next);
                queue.flood.push(n);
            }
            queue.peak =
                queue.peak.max(queue.increase.len() + queue.flood.len() - queue.flood_head + queue.remove.len());
        }
        if queue.flood_head == queue.flood.len() {
            queue.flood.clear();
            queue.flood_head = 0;
        } else if queue.flood_head >= 4096 && queue.flood_head * 2 >= queue.flood.len() {
            queue.flood.drain(..queue.flood_head);
            queue.flood_head = 0;
        }
        let peak = queue.peak;
        let slot = self.updates(layer);
        // Edits made while resolving (none today) would have queued here.
        debug_assert!(slot.is_empty());
        slot.peak = slot.peak.max(peak);
        slot.remove = queue.remove;
        slot.increase = queue.increase;
        slot.flood = queue.flood;
        slot.flood_head = queue.flood_head;
        // Work found while resolving stays within reach of the queued work
        // it came from, so the columns noted when that was queued still
        // bound it (see `light_pending_near`).
        slot.columns = queue.columns;
        slot.last_column = queue.last_column;
        if slot.is_empty() {
            slot.columns.clear();
            slot.last_column = None;
        }
    }

    /// v1.0 Track 2: whether queued light work could still change the light
    /// at `p`. Light spreads at most 15 steps and loses a level each one
    /// below the implied sky sources, so resolving the queues changes only
    /// cells within 30 blocks of queued work (a removal clears at most 15
    /// steps out and the relight from its edge reaches at most 15 more).
    /// Work queued only in storage columns that are not `p`'s or one of its
    /// eight neighbours is at least 33 blocks away horizontally, so the light
    /// at `p` already holds its settled value.
    pub(super) fn light_pending_near(&self, p: IVec3) -> bool {
        if self.light_settled() {
            return false;
        }
        let c = IVec2::new(p.x >> 5, p.z >> 5);
        [&self.light_updates, &self.sky_updates]
            .into_iter()
            .filter(|q| !q.is_empty())
            .any(|q| (-1..=1).any(|dx| (-1..=1).any(|dz| q.columns.contains(&(c + IVec2::new(dx, dz))))))
    }

    /// Whether queued light work could change the light anywhere in the
    /// storage columns `lo..=hi` (each corner inclusive), with the same
    /// one-column margin as [`World::light_pending_near`].
    pub(super) fn light_pending_within(&self, lo: IVec2, hi: IVec2) -> bool {
        if self.light_settled() {
            return false;
        }
        let (lo, hi) = (lo - IVec2::ONE, hi + IVec2::ONE);
        [&self.light_updates, &self.sky_updates]
            .into_iter()
            .filter(|q| !q.is_empty())
            .any(|q| q.columns.iter().any(|c| c.cmpge(lo).all() && c.cmple(hi).all()))
    }

    /// v1.0 Track 2: before a tick, resolves queued light if it could change
    /// the light anywhere the tick reads it: the block-ticking area around
    /// every player (Java's level-32 chunks, which hold the random ticks,
    /// precipitation, block entities and, one chunk inside, the entities).
    /// Light still settling only farther out, such as that of chunks just
    /// streamed in at the edge of a large render distance, is left to the
    /// streaming budget; nothing the tick reads can see it. With no players
    /// registered every loaded cell ticks, so everything is resolved.
    /// Returns whether it resolved anything.
    pub fn settle_light_for_ticks(&mut self) -> bool {
        if self.light_settled() {
            return false;
        }
        let near = match self.activity.block_columns() {
            None => true,
            Some(areas) => areas.iter().any(|&(lo, hi)| self.light_pending_within(lo, hi)),
        };
        if near {
            self.update_block_light();
        }
        near
    }

    /// Whether the light the tick reads is settled (see
    /// [`World::settle_light_for_ticks`]): what natural spawning waits for.
    pub fn light_settled_for_ticks(&self) -> bool {
        match self.activity.block_columns() {
            None => self.light_settled(),
            Some(areas) => !areas.iter().any(|&(lo, hi)| self.light_pending_within(lo, hi)),
        }
    }

    /// Resolves queued light only if it could change the light at `p`: the
    /// growth rules' read (v1.0 Track 2, owner decision of 2026-11-25 to
    /// bound it). It reads exactly what a full flush would give it.
    pub(super) fn settle_light_at(&mut self, p: IVec3) {
        if self.light_pending_near(p) {
            self.update_block_light();
        }
    }
}

/// Fewest cell visits one time-boxed light update makes before it may stop.
pub const LIGHT_MIN_VISITS: u32 = 512;

/// Wall-clock allowance of a light update; `None` never runs out.
struct Budget {
    deadline: Option<std::time::Instant>,
    visits: u32,
}

impl Budget {
    fn unlimited() -> Self {
        Self { deadline: None, visits: 0 }
    }

    fn until(deadline: std::time::Instant) -> Self {
        Self { deadline: Some(deadline), visits: 0 }
    }

    fn visit(&mut self) {
        self.visits = self.visits.wrapping_add(1);
    }

    /// Counts a visit and checks the clock every 128th one, once the minimum is done.
    fn spent(&mut self) -> bool {
        self.visit();
        self.spent_now()
    }

    fn spent_now(&self) -> bool {
        self.visits >= LIGHT_MIN_VISITS
            && self.visits.is_multiple_of(128)
            && self.deadline.is_some_and(|d| std::time::Instant::now() >= d)
    }
}

/// Fully loaded flat test columns, stone up to `ground` and air above,
/// streamed in as player-modified chunks.
#[cfg(test)]
pub(crate) fn flat_test_world(columns: impl IntoIterator<Item = IVec2>, ground: i32) -> World {
    let mut world = World::new_headless(std::sync::Arc::new(super::terrain::Generator::new(7)), Default::default(), 2);
    for c in columns {
        world.load_test_column(c, ground);
    }
    world.update_block_light();
    world
}

/// Flat test columns streamed in and out through the real chunk load and
/// unload paths. Unit tests and headless harnesses (the reference
/// contraption corpus in `tests/contraptions`) use them to unload and
/// reload chunks without terrain generation.
impl World {
    /// One chunk of a flat test column: stone up to `ground`, air above.
    pub fn flat_test_chunk(cy: i32, ground: i32) -> std::sync::Arc<ChunkData> {
        let lo = cy * CHUNK_SIZE_I;
        std::sync::Arc::new(if lo + CHUNK_SIZE_I - 1 <= ground {
            ChunkData::Uniform(Block::STONE)
        } else if lo > ground {
            ChunkData::Uniform(Block::AIR)
        } else {
            let mut blocks = ChunkData::new_dense(Block::AIR);
            for (i, b) in blocks.iter_mut().enumerate() {
                if lo + (i >> 10) as i32 <= ground {
                    *b = Block::STONE;
                }
            }
            ChunkData::from_dense(blocks)
        })
    }

    /// Stream a column back in, preferring its saved edits over flat terrain.
    pub fn load_test_column(&mut self, c: IVec2, ground: i32) {
        for cy in self.generator.dimension.chunk_rows() {
            let pos = IVec3::new(c.x, cy, c.y);
            // v1.0 Track 3b: a chunk with a region record loads from it, as
            // streaming's `Job::Generate` would, here on this thread.
            let record = self.regions.as_ref().and_then(|s| s.read(pos));
            match record {
                Some(record) if record.blocks.is_some() => self.insert_record(pos, record, super::InstallLight::Now),
                record => {
                    let data = self.saved.remove(&pos).unwrap_or_else(|| Self::flat_test_chunk(cy, ground));
                    self.load_fires(pos, &data);
                    self.install_chunk(pos, data, true, record, None, super::InstallLight::Now);
                }
            }
        }
    }

    /// Unload every chunk of a column, keeping its edits like streaming does
    /// (in its region records, with region storage).
    pub fn unload_test_column(&mut self, c: IVec2) {
        let rows: Vec<IVec3> = self
            .generator
            .dimension
            .chunk_rows()
            .map(|cy| IVec3::new(c.x, cy, c.y))
            .filter(|p| self.chunks.contains_key(p))
            .collect();
        self.evict_chunks(&rows);
        self.remove_chunks(&rows);
    }
}

/// v1.0 Track 3: entry counts for the long-session soak (`crate::soak`).
impl LightUpdates {
    pub(super) fn soak_counts(&self, name: &'static [&'static str; 2], out: &mut super::diagnostics::Counts) {
        out.push((name[0], self.remove.len() + self.increase.len() + (self.flood.len() - self.flood_head)));
        out.push((name[1], self.flood.len()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::{self, Region};
    use crate::world::terrain::Generator;
    use std::sync::Arc;

    #[test]
    fn every_changed_light_cell_reaches_exactly_the_padded_mesh_readers() {
        let pad = IVec3::splat(mesh::MARGIN as i32);
        for y in 0..CHUNK_SIZE_I {
            for z in 0..CHUNK_SIZE_I {
                for x in 0..CHUNK_SIZE_I {
                    let cell = IVec3::new(x, y, z);
                    let mut expected = 0;
                    for i in 0..27 {
                        let origin = crate::world::mesh_offset(i) * CHUNK_SIZE_I;
                        let local = cell - origin;
                        if local.cmpge(-pad).all() && local.cmplt(pad + CHUNK_SIZE_I).all() {
                            expected |= 1 << i;
                        }
                    }
                    assert_eq!(mesh_readers(cell), expected, "{cell:?}");
                }
            }
        }
    }

    fn world(chunks: &[IVec3]) -> World {
        let mut world = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        for &p in chunks {
            world.insert_chunk(p, Arc::new(ChunkData::Uniform(Block::AIR)), false);
        }
        world.update_block_light();
        world
    }

    #[test]
    fn generation_herd_columns_wait_for_lit_neighbours() {
        let generator = Generator::new(7);
        let mut chunks = Vec::new();
        for cz in -1..=1 {
            for cx in -1..=1 {
                chunks.extend(generator.dimension.chunk_rows().map(|cy| IVec3::new(cx, cy, cz)));
            }
        }
        let world = world(&chunks);
        let mut seen = Vec::new();
        world.visit_spawn_columns(&mut |c| seen.push(c));
        seen.sort_unstable_by_key(|c| (c.y, c.x));
        // Only the centre storage column has all eight neighbours lit.
        assert_eq!(seen, [IVec2::new(0, 0), IVec2::new(1, 0), IVec2::new(0, 1), IVec2::new(1, 1)]);
    }

    fn torch(world: &mut World, p: IVec3) {
        world.set_block(p - IVec3::Y, Block::STONE);
        world.set_block(p, Block::TORCH);
    }

    #[test]
    fn torch_falloff_removal_and_dark_chunk_storage() {
        let c = IVec3::new(0, 4, 0);
        let mut world = world(&[c]);
        let p = IVec3::new(16, 144, 16);
        assert!(world.chunks[&c].block_light.is_none());
        torch(&mut world, p);
        for d in [IVec3::X, IVec3::Y, IVec3::Z, IVec3::NEG_X, IVec3::NEG_Z] {
            for distance in 0..=14 {
                assert_eq!(world.block_light(p + d * distance), 14u8.saturating_sub(distance as u8));
            }
        }
        assert_eq!(world.block_light(p - IVec3::Y), 0);
        world.set_block(p, Block::AIR);
        assert!(world.chunks[&c].block_light.is_none(), "removing the last source releases packed storage");
        assert!(world.light_updates.is_empty());
        assert!(world.mesh_uploads.is_empty());
    }

    /// A sealed, one-cell-wide channel rules out light going around the block.
    fn shaped_channel(block: Block) -> World {
        let mut data = ChunkData::Uniform(Block::STONE);
        for x in 4..=9 {
            data.set(x, 8, 8, Block::AIR);
        }
        data.set(4, 8, 8, Block::TORCH);
        data.set(6, 8, 8, block);
        data.set(6, 7, 8, Block::AIR);
        let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        w.insert_chunk(IVec3::ZERO, Arc::new(data), true);
        w.update_block_light();
        w
    }

    #[test]
    fn partial_blocks_pass_side_light_and_stop_it_through_their_bottom() {
        use crate::world::overworld_blocks::snow_layer;
        for b in [
            Block::slab_of(Block::STONE).unwrap(),
            Block::STONE_STAIRS,
            Block::FARMLAND,
            Block::WET_FARMLAND,
            Block::DIRT_PATH,
            snow_layer(1),
            snow_layer(7),
        ] {
            let w = shaped_channel(b);
            assert_eq!(w.block_light(IVec3::new(6, 8, 8)), 12, "inside {b:?}");
            assert_eq!(w.block_light(IVec3::new(7, 8, 8)), 11, "through {b:?}");
            assert_eq!(w.block_light(IVec3::new(6, 7, 8)), 0, "under {b:?}");
        }
        assert_eq!(shaped_channel(snow_layer(8)).block_light(IVec3::new(7, 8, 8)), 0);
    }

    #[test]
    fn rotating_stairs_relights_despite_unchanged_dampening_and_emission() {
        use crate::world::block::Facing;
        let p = IVec3::new(6, 8, 8);
        let mut w = shaped_channel(Block::STONE_STAIRS.with_facing(Facing::East));
        assert_eq!(w.block_light(p + IVec3::X), 0, "full west face blocks entry");
        w.set_block(p, Block::STONE_STAIRS.with_facing(Facing::South));
        assert_eq!(w.block_light(p + IVec3::X), 11, "L face leaves a light path");
        w.set_block(p, Block::STONE_STAIRS.with_facing(Facing::East));
        assert_eq!(w.block_light(p + IVec3::X), 0, "rotation removes the old path");
    }

    #[test]
    fn bottom_shapes_own_sky_cell_is_a_source_but_the_cell_below_is_not() {
        use crate::world::overworld_blocks::snow_layer;
        let columns = || (-1..=1).flat_map(|z| (-1..=1).map(move |x| IVec2::new(x, z)));
        for b in [
            Block::slab_of(Block::STONE).unwrap(),
            Block::STONE_STAIRS,
            Block::FARMLAND,
            Block::DIRT_PATH,
            snow_layer(1),
            snow_layer(7),
        ] {
            let mut w = flat_test_world(columns(), 63);
            for z in 13..=19 {
                for x in 13..=19 {
                    w.edit(IVec3::new(x, 68, z), b, false);
                }
            }
            w.update_block_light();
            assert_eq!(w.sky_light(IVec3::new(16, 68, 16)), Some(15), "{b:?}");
            assert_eq!(w.sky_light(IVec3::new(16, 67, 16)), Some(11), "sideways falloff under {b:?}");
            let fresh = rebuilt(&w);
            for y in 64..=70 {
                assert_eq!(w.sky_light(IVec3::new(16, y, 16)), fresh.sky_light(IVec3::new(16, y, 16)), "{b:?}, {y}");
            }
        }
    }

    #[test]
    fn mushrooms_and_brewing_stands_light_only_their_own_cell() {
        let c = IVec3::new(0, 4, 0);
        let mut w = world(&[c]);
        let p = IVec3::new(16, 144, 16);
        w.set_block(p - IVec3::Y, Block::STONE);
        for b in std::iter::once(Block::BROWN_MUSHROOM).chain((0..8).map(crate::world::model_states::brewing_stand)) {
            w.edit_exact(p, b, true);
            w.update_block_light();
            assert_eq!(w.get_block(p), Some(b));
            assert_eq!(w.block_light(p), 1, "{b:?}");
            assert_eq!(w.block_light(p + IVec3::X), 0);
            assert_eq!(rebuilt(&w).block_light(p), 1, "{b:?} on reload");
        }
        w.set_block(p, Block::RED_MUSHROOM);
        w.update_block_light();
        assert_eq!(w.block_light(p), 0);
        assert!(w.chunks[&c].block_light.is_none());
    }

    #[test]
    fn map_blocks_pass_skylight_dry_and_light_emits_through_water() {
        let columns = (-1..=1).flat_map(|z| (-1..=1).map(move |x| IVec2::new(x, z)));
        let mut w = flat_test_world(columns, 63);
        let p = IVec3::new(16, 68, 16);
        for b in [Block::BARRIER, Block::STRUCTURE_VOID, Block(32715)] {
            w.edit_exact(p, b, true);
            w.update_block_light();
            assert_eq!(w.sky_light(p), Some(15), "{b:?}");
            assert_eq!(w.sky_light(p - IVec3::Y), Some(15), "{b:?}");
            if b.waterloggable() {
                w.set_block(p, b.with_water(true));
                assert_eq!(w.sky_light(p), Some(14), "{b:?}");
            }
            assert_eq!(w.block_light(p), b.emission(), "{b:?}");
            assert_eq!(w.block_light(p + IVec3::X), b.emission().saturating_sub(1), "{b:?}");
        }
    }

    #[test]
    fn blockers_and_overlapping_sources_relight_correctly() {
        let mut world = world(&[IVec3::new(0, 4, 0)]);
        for y in 128..160 {
            for z in 0..32 {
                world.edit(IVec3::new(16, y, z), Block::STONE, false);
            }
        }
        let p = IVec3::new(14, 150, 16);
        let hole = IVec3::new(16, 150, 16);
        let other_side = hole + IVec3::X;
        torch(&mut world, p);
        assert_eq!(world.block_light(other_side), 0);
        for (block, level) in
            [(Block::AIR, 11), (Block::STONE, 0), (Block::GLASS, 11), (Block::BARRIER, 11), (Block::LEAVES, 11)]
        {
            world.set_block(hole, block);
            assert_eq!(world.block_light(other_side), level, "{block:?}");
        }
        let second = IVec3::new(20, 150, 16);
        torch(&mut world, second);
        world.set_block(hole, Block::STONE);
        assert_eq!(world.block_light(other_side), 11);
        world.set_block(p, Block::AIR);
        assert_eq!(world.block_light(other_side), 11, "the other source survives removal");
        world.set_block(second, Block::AIR);
        assert_eq!(world.block_light(other_side), 0);
    }

    #[test]
    fn light_crosses_loaded_borders_and_recovers_on_reload() {
        let left = IVec3::new(-1, 4, 0);
        let right = IVec3::new(0, 4, 0);
        let mut world = world(&[left]);
        let source = IVec3::new(-1, 150, 16);
        let target = source + IVec3::X;
        torch(&mut world, source);
        assert_eq!(world.block_light(target), 0);
        world.insert_chunk(right, Arc::new(ChunkData::Uniform(Block::AIR)), false);
        world.update_block_light();
        assert_eq!(world.block_light(target), 13);
        world.remove_chunk(right);
        world.update_block_light();
        assert_eq!(world.block_light(target), 0);
        world.insert_chunk(right, Arc::new(ChunkData::Uniform(Block::AIR)), false);
        world.update_block_light();
        assert_eq!(world.block_light(target), 13);
        world.remove_chunk(left);
        world.update_block_light();
        assert_eq!(world.block_light(target), 0);
        assert!(world.chunks[&right].block_light.is_none());
        let data = world.saved.remove(&left).unwrap();
        world.insert_chunk(left, data, true);
        world.update_block_light();
        assert_eq!(world.block_light(target), 13, "saved emitters regenerate their light");
        assert!(world.mesh_uploads.is_empty() && world.mesh_removals.is_empty());
    }

    #[test]
    fn world_height_bounds_and_uniform_emitters_are_finite() {
        let c = IVec3::new(0, 7, 0);
        let mut world = world(&[c]);
        let source = IVec3::new(16, 255, 16);
        world.set_block(source, Block::GLOWSTONE);
        assert_eq!(world.block_light(source), 15);
        assert_eq!(world.block_light(source - IVec3::Y), 14);
        assert_eq!(world.block_light(source + IVec3::Y), 0);
        world.remove_chunk(c);
        world.insert_chunk(c, Arc::new(ChunkData::Uniform(Block::LAVA)), false);
        world.update_block_light();
        assert_eq!(world.block_light(source), 15);
        assert_eq!(world.block_light(IVec3::new(16, 224, 16)), 15);
        assert_eq!(world.block_light(source + IVec3::Y), 0);
        world.remove_chunk(c);
        world.update_block_light();
        assert!(world.light_updates.is_empty());
    }

    #[test]
    fn gameplay_light_agrees_with_fresh_mesh_light_after_edits() {
        let chunks: Vec<_> =
            (-1..=1).flat_map(|x| (-1..=1).flat_map(move |z| (3..=5).map(move |y| IVec3::new(x, y, z)))).collect();
        let mut world = world(&chunks);
        let source = IVec3::new(8, 150, 8);
        torch(&mut world, source);
        world.set_block(IVec3::new(20, 150, 20), Block::GLOWSTONE);
        world.set_block(IVec3::new(9, 150, 8), Block::LEAVES);
        world.set_block(IVec3::new(8, 151, 8), Block::GLASS);
        world.edit(IVec3::new(8, 150, 9), Block::WATER, false);
        world.set_block(IVec3::new(19, 150, 20), Block::slab_of(Block::STONE).unwrap());
        for remove in [false, true] {
            if remove {
                world.set_block(source, Block::AIR);
                world.set_block(IVec3::new(20, 151, 20), Block::STONE);
            }
            world.update_block_light();
            let mesh = mesh::build(&world.mesh_input(IVec3::new(0, 4, 0)), &mut Region::default());
            let reference = mesh.block_light.unwrap();
            for y in 0..32 {
                for z in 0..32 {
                    for x in 0..32 {
                        let p = IVec3::new(x as i32, y as i32 + 128, z as i32);
                        assert_eq!(world.block_light(p), reference.get(x, y, z), "{p}, remove={remove}");
                    }
                }
            }
        }
    }

    fn layered(cy: i32, ground: i32) -> Arc<ChunkData> {
        World::flat_test_chunk(cy, ground)
    }

    /// Fully loaded flat columns with the ground surface at y = 63.
    fn flat(cols: impl IntoIterator<Item = IVec2>) -> World {
        super::flat_test_world(cols, 63)
    }

    fn square(r: i32) -> Vec<IVec2> {
        (-r..=r).flat_map(|z| (-r..=r).map(move |x| IVec2::new(x, z))).collect()
    }

    /// The mesh light snapshot as `World::mesh_input` built it cell by cell
    /// before v0.18 Track 10, kept as the reference for the row-wise fill.
    fn reference_mesh_light(world: &World, pos: IVec3) -> Vec<u8> {
        use crate::mesh::{D, MARGIN};
        let cols: [Option<&crate::world::Column>; 9] =
            std::array::from_fn(|i| world.columns.get(&IVec2::new(pos.x + i as i32 % 3 - 1, pos.z + i as i32 / 3 - 1)));
        let slots: [Option<&ChunkSlot>; 27] = std::array::from_fn(|i| {
            let i = i as i32;
            world.chunks.get(&(pos + IVec3::new(i % 3 - 1, i / 9 - 1, i / 3 % 3 - 1)))
        });
        let mut light = vec![0; D * D * D];
        for ry in 0..D {
            let wy = ry + CHUNK_SIZE - MARGIN;
            let (cy, ly) = (wy / CHUNK_SIZE, wy % CHUNK_SIZE);
            let world_y = pos.y * CHUNK_SIZE_I + ry as i32 - MARGIN as i32;
            for rz in 0..D {
                let wz = rz + CHUNK_SIZE - MARGIN;
                let (cz, lz) = (wz / CHUNK_SIZE, wz % CHUNK_SIZE);
                for rx in 0..D {
                    let wx = rx + CHUNK_SIZE - MARGIN;
                    let (cx, lx) = (wx / CHUNK_SIZE, wx % CHUNK_SIZE);
                    let sky = if world.generator.dimension.has_skylight() {
                        cols[cx + cz * 3].filter(|c| c.sky_lit).map_or(0, |c| {
                            if world_y > i32::from(c.heights[lx + lz * CHUNK_SIZE]) {
                                15
                            } else {
                                slots[cx + cz * 3 + cy * 9]
                                    .and_then(|s| s.sky_light.as_ref())
                                    .map_or(0, |l| l.get(lx, ly, lz))
                            }
                        })
                    } else {
                        0
                    };
                    let block = slots[cx + cz * 3 + cy * 9]
                        .and_then(|s| s.block_light.as_ref())
                        .map_or(0, |l| l.get(lx, ly, lz));
                    light[rx + rz * D + ry * D * D] = sky | block << 4;
                }
            }
        }
        light
    }

    #[test]
    fn mesh_light_snapshots_match_the_cell_by_cell_reference() {
        // A 4 x 3 patch of columns, so edge chunks have missing neighbours,
        // with torches on chunk borders and a roof shading the ground.
        let cols: Vec<IVec2> = (-1..=2).flat_map(|x| (-1..=1).map(move |z| IVec2::new(x, z))).collect();
        let mut w = flat(cols);
        for x in -6..=40 {
            for z in -6..=6 {
                w.set_block(IVec3::new(x, 70, z), Block::STONE);
            }
        }
        for p in [IVec3::new(31, 64, 0), IVec3::new(32, 64, -1), IVec3::new(0, 64, 0), IVec3::new(5, 95, 31)] {
            w.set_block(p, Block::TORCH);
        }
        w.set_block(IVec3::new(63, 64, 31), Block::GLOWSTONE);
        w.update_block_light();
        let mut checked = 0;
        for x in -2..=3 {
            for z in -2..=2 {
                for y in 0..5 {
                    let pos = IVec3::new(x, y, z);
                    let input = w.mesh_input(pos);
                    assert_eq!(input.light.as_slice(), reference_mesh_light(&w, pos).as_slice(), "{pos}");
                    checked += input.light.iter().filter(|&&l| l != 0).count();
                }
            }
        }
        assert!(checked > 100_000, "the snapshots hold sky and block light ({checked} lit cells)");
    }

    #[test]
    fn queued_mesh_jobs_keep_the_light_of_the_moment_they_were_queued() {
        let mut w = flat(square(1));
        let pos = IVec3::new(0, 2, 0);
        let before = w.mesh_input(pos).light;
        let mut job = w.mesh_job_input(pos);
        // Edits after queueing copy the shared light and heights first.
        w.set_block(IVec3::new(16, 70, 16), Block::TORCH);
        for x in 0..32 {
            w.set_block(IVec3::new(x, 80, 5), Block::STONE);
        }
        w.update_block_light();
        let after = w.mesh_input(pos).light;
        assert_ne!(after, before, "the edits change the chunk's light");
        job.resolve_light();
        assert!(job.light_sources.is_none());
        assert_eq!(job.light, before);
    }

    #[test]
    fn meshes_consume_supplied_levels_without_reflooding_emitters() {
        let mut w = flat(square(1));
        let p = IVec3::new(16, 70, 16);
        w.set_block(p, Block::TORCH);
        let mut input = w.mesh_input(IVec3::new(0, 2, 0));
        input.light.fill(0x53);
        let mesh = mesh::build(&input, &mut Region::default());
        for (light, expected) in [(mesh.block_light.as_ref().unwrap(), 5), (mesh.sky_light.as_ref().unwrap(), 3)] {
            for y in 0..32 {
                for z in 0..32 {
                    for x in 0..32 {
                        assert_eq!(light.get(x, y, z), expected);
                    }
                }
            }
        }
        assert_eq!(w.block_light(p), 14, "mesh jobs cannot mutate gameplay");
    }

    #[test]
    fn gameplay_floods_invalidate_mesh_versions_and_sync_edits_wait_for_light() {
        let mut w = flat(square(1));
        w.meshes_enabled = true;
        let c = IVec3::new(0, 2, 0);
        let p = IVec3::new(16, 70, 16);
        let before = w.chunks[&c].version;
        w.edit(p, Block::TORCH, true);
        assert!(w.mesh_uploads.is_empty(), "do not snapshot unfinished light");
        assert!(w.sync_meshes.contains(&c));
        w.update_block_light();
        assert!(w.chunks[&c].version != before);
        assert!(w.sync_meshes.is_empty());
        // No foliage was installed in this headless fixture, so the finished
        // geometry remains dirty for the regular mesh scheduler.
        assert!(w.dirty.contains(&c));
        let mesh = mesh::build(&w.mesh_input(c), &mut Region::default());
        assert_eq!(mesh.block_light.unwrap().get(16, 6, 16), 14);
    }

    /// The same chunks streamed into a new world in another order.
    fn rebuilt(world: &World) -> World {
        let mut fresh = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        let mut chunks: Vec<_> = world.chunks.iter().map(|(&p, s)| (p, s.data.clone())).collect();
        chunks.sort_unstable_by_key(|(p, _)| (p.y * 7 + p.x * 3 + p.z).rem_euclid(11));
        for (p, data) in chunks {
            fresh.insert_chunk(p, data, true);
        }
        fresh.update_block_light();
        fresh
    }

    /// A backlog from a big edit resolves in time-boxed slices to the same light
    /// a fresh full update produces, even with more edits arriving between slices.
    #[test]
    fn time_boxed_updates_resume_and_match_a_full_relight() {
        use std::time::Duration;
        let mut world = flat(square(2));
        let roof = |world: &mut World, block: Block| {
            for x in 0..30 {
                for z in 0..30 {
                    world.edit(IVec3::new(x, 70, z), block, true);
                }
            }
        };
        // Cover a plot and light it: removal of skylight under the roof plus torch floods.
        roof(&mut world, Block::STONE);
        for (x, z) in [(3, 3), (15, 15), (26, 4), (8, 25)] {
            world.edit(IVec3::new(x, 64, z), Block::TORCH, true);
        }
        assert!(!world.light_settled(), "edits queue work");
        let mut calls = 0;
        while !world.update_block_light_within(Duration::ZERO) {
            calls += 1;
            if calls == 2 {
                // More edits while paused: open a hole, light another cell, darken one.
                world.edit(IVec3::new(10, 70, 10), Block::AIR, true);
                world.edit(IVec3::new(20, 64, 20), Block::TORCH, true);
                world.edit(IVec3::new(15, 64, 15), Block::AIR, true);
            }
            assert!(calls < 10_000, "the backlog must drain");
        }
        assert!(calls >= 3, "a 900-cell roof cannot resolve in one {LIGHT_MIN_VISITS}-visit slice: {calls}");
        assert!(world.light_settled() && world.light_updates.is_empty() && world.sky_updates.is_empty());
        let fresh = rebuilt(&world);
        for x in -20..50 {
            for z in -20..50 {
                for y in 56..80 {
                    let p = IVec3::new(x, y, z);
                    assert_eq!(world.sky_light(p), fresh.sky_light(p), "sky {p}");
                    assert_eq!(world.block_light(p), fresh.block_light(p), "block {p}");
                }
            }
        }
        // The unbounded form still drains in one call.
        roof(&mut world, Block::AIR);
        world.update_block_light();
        assert!(world.light_settled());
    }

    /// A snapshot that removes a torch at a chunk border clears the light it
    /// had spread into the neighbouring chunk instead of leaving ghost light.
    #[test]
    fn replica_snapshots_remove_light_spread_into_neighbours() {
        let mut w = World::new_remote(Arc::new(Generator::new(7)), 2);
        for c in square(1) {
            for cy in w.generator.dimension.chunk_rows() {
                w.receive_chunk(IVec3::new(c.x, cy, c.y), World::flat_test_chunk(cy, 63));
            }
        }
        // Torch in chunk (0, 2, 0) one cell from its +x border; (32, 64, 5) is in the next chunk.
        let pos = IVec3::new(0, 2, 0);
        let torch = (index(31, 0, 5) as u16, Block::TORCH);
        w.apply_replica_edits(pos, &[torch]);
        let beyond = IVec3::new(32, 64, 5);
        assert!(w.block_light(beyond) > 0, "torch light crosses the border");
        // The host removes it, and the change arrives as a full snapshot.
        let data = Arc::new(w.chunks[&pos].data.with_edits(&[(torch.0, Block::AIR)]));
        w.receive_chunk(pos, data);
        w.update_block_light();
        assert_eq!(w.block_light(beyond), 0, "no ghost light in the neighbour");
        assert_eq!(w.block_light(IVec3::new(31, 64, 5)), 0, "nor flooding back into the snapshot");
    }

    /// A LAN replica applies host edits incrementally; its light must match a
    /// replica that installs the same final chunk as a fresh snapshot.
    #[test]
    fn replica_edits_relight_incrementally_like_a_fresh_snapshot() {
        let replica = |w: &mut World| {
            for c in square(1) {
                for cy in w.generator.dimension.chunk_rows() {
                    w.receive_chunk(IVec3::new(c.x, cy, c.y), World::flat_test_chunk(cy, 63));
                }
            }
            w.update_block_light();
        };
        let mut edited = World::new_remote(Arc::new(Generator::new(7)), 2);
        replica(&mut edited);
        let pos = IVec3::new(0, 2, 0);
        let mut cells = Vec::new();
        let mut cell = |l: IVec3, b: Block| cells.push((index(l.x as usize, l.y as usize, l.z as usize) as u16, b));
        // Chunk row 2 starts at y 64: a stone roof at y 70 with one glass
        // cell, and a torch on the ground beneath it.
        for x in 2..12 {
            for z in 2..12 {
                cell(IVec3::new(x, 6, z), if (x, z) == (6, 6) { Block::GLASS } else { Block::STONE });
            }
        }
        cell(IVec3::new(4, 0, 4), Block::TORCH);
        // 100 cells: past the batch size `receive_edits` applies incrementally.
        edited.apply_replica_edits(pos, &cells);
        // Then open the roof again in one place.
        edited.receive_edits(pos, &[(index(9, 6, 9) as u16, Block::AIR)]);

        let final_data = edited.chunks[&pos].data.clone();
        let mut fresh = World::new_remote(Arc::new(Generator::new(7)), 2);
        replica(&mut fresh);
        fresh.receive_chunk(pos, final_data);
        fresh.update_block_light();
        for x in -4..20 {
            for z in -4..20 {
                for y in 56..80 {
                    let p = IVec3::new(x, y, z);
                    assert_eq!(edited.sky_light(p), fresh.sky_light(p), "sky {p}");
                    assert_eq!(edited.block_light(p), fresh.block_light(p), "block {p}");
                }
            }
        }
        assert!(edited.block_light(IVec3::new(4, 64, 4)) >= 14, "the torch lights its cell");
        assert!(
            edited.sky_light(IVec3::new(6, 69, 6)).unwrap() > edited.sky_light(IVec3::new(4, 69, 4)).unwrap(),
            "glass lets sky through"
        );
    }

    /// Release-mode cost of skylight work on a replica. Run with
    /// `cargo test --release --lib skylight_cost -- --ignored --nocapture`.
    #[test]
    #[ignore = "timing measurement"]
    fn skylight_cost() {
        use std::time::Instant;
        let replica = || {
            let mut w = World::new_remote(Arc::new(Generator::new(7)), 2);
            for c in square(2) {
                for cy in w.generator.dimension.chunk_rows() {
                    w.receive_chunk(IVec3::new(c.x, cy, c.y), World::flat_test_chunk(cy, 63));
                }
            }
            w.update_block_light();
            w
        };
        let median = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v[v.len() / 2]
        };
        let pos = IVec3::new(0, 2, 0);
        let roof: Vec<_> =
            (0..CHUNK_SIZE).flat_map(|x| (0..CHUNK_SIZE).map(move |z| (index(x, 6, z) as u16, Block::STONE))).collect();
        let mut column = vec![];
        for _ in 0..15 {
            let mut w = replica();
            let data = w.chunks[&pos].data.clone();
            let t = Instant::now();
            w.receive_chunk(pos, data);
            w.update_block_light();
            column.push(t.elapsed().as_secs_f64() * 1e3);
        }
        println!("whole-column relight: median {:.3} ms", median(column));
        for n in [1, 4, 16, 64, 256, 1024] {
            let (mut snapshot, mut incremental) = (vec![], vec![]);
            for _ in 0..15 {
                let mut w = replica();
                let data = Arc::new(w.chunks[&pos].data.with_edits(&roof[..n]));
                let t = Instant::now();
                w.receive_chunk(pos, data);
                w.update_block_light();
                snapshot.push(t.elapsed().as_secs_f64() * 1e3);
                let mut w = replica();
                let t = Instant::now();
                w.apply_replica_edits(pos, &roof[..n]);
                incremental.push(t.elapsed().as_secs_f64() * 1e3);
            }
            println!(
                "{n:>4} roof cells: snapshot {:.3} ms, incremental {:.3} ms",
                median(snapshot),
                median(incremental)
            );
        }
    }

    #[test]
    fn skylight_fills_shafts_spreads_into_tunnels_and_follows_covers() {
        let mut world = flat(square(2));
        let top = IVec3::new(16, 63, 16);
        assert_eq!(world.sky_light(top + IVec3::Y), Some(15));
        assert_eq!(world.sky_light(top), Some(0), "opaque ground");
        assert_eq!(world.sky_light(IVec3::new(16, 400, 16)), Some(15), "above the build limit");
        for y in 40..=63 {
            world.set_block(top.with_y(y), Block::AIR);
        }
        // Tunnel east at the bottom, across the column border at x = 32.
        for x in 17..=40 {
            world.set_block(IVec3::new(x, 40, 16), Block::AIR);
        }
        let tunnel = |w: &World, x: i32| w.sky_light(IVec3::new(x, 40, 16)).unwrap();
        assert_eq!(world.sky_light(top.with_y(40)), Some(15), "an open shaft is all sources");
        for x in 17..=40 {
            assert_eq!(tunnel(&world, x), 15u8.saturating_sub((x - 16) as u8), "x = {x}");
        }
        // Covering the shaft leaves the sealed cave dark; glass lets the sky back.
        world.set_block(top, Block::STONE);
        assert!((40..63).all(|y| world.sky_light(top.with_y(y)) == Some(0)));
        assert_eq!(tunnel(&world, 20), 0);
        world.set_block(top, Block::GLASS);
        assert_eq!(world.sky_light(top.with_y(40)), Some(15));
        assert_eq!(tunnel(&world, 20), 11);
        // Leaves dampen by one and stop the source column: light then falls
        // by one per block down the shaft.
        world.set_block(top, Block::LEAVES);
        assert_eq!(world.sky_light(top), Some(14));
        for y in 49..63 {
            assert_eq!(world.sky_light(top.with_y(y)), Some((y - 49) as u8), "y = {y}");
        }
        assert_eq!(tunnel(&world, 17), 0);
        world.set_block(top, Block::AIR);
        assert_eq!(tunnel(&world, 30), 1);
        assert!(world.light_updates.is_empty() && world.sky_updates.is_empty());
    }

    #[test]
    fn overhangs_light_from_the_side_and_match_mesh_and_fresh_light() {
        let mut world = flat(square(1));
        // A 5x5 roof at y = 70 shades the ground beneath it from the sides.
        for z in 14..=18 {
            for x in 14..=18 {
                world.set_block(IVec3::new(x, 70, z), Block::STONE);
            }
        }
        assert_eq!(world.sky_light(IVec3::new(16, 69, 16)), Some(12));
        assert_eq!(world.sky_light(IVec3::new(16, 64, 16)), Some(12));
        assert_eq!(world.sky_light(IVec3::new(14, 64, 16)), Some(14));
        // Deterministic mixed edits around the centre column and its borders.
        let mut seed = 0x5eed_u32;
        let mut next = |n: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) % n
        };
        let palette =
            [Block::AIR, Block::AIR, Block::STONE, Block::LEAVES, Block::GLASS, Block::slab_of(Block::STONE).unwrap()];
        for _ in 0..600 {
            let p = IVec3::new(next(48) as i32 - 8, 44 + next(40) as i32, next(48) as i32 - 8);
            world.set_block(p, palette[next(palette.len() as u32) as usize]);
        }
        let fresh = rebuilt(&world);
        for cy in [1, 2] {
            let pos = IVec3::new(0, cy, 0);
            let mesh = mesh::build(&world.mesh_input(pos), &mut Region::default());
            let reference = mesh.sky_light.unwrap();
            for y in 0..32 {
                for z in 0..32 {
                    for x in 0..32 {
                        let p = IVec3::new(x as i32, y as i32 + cy * 32, z as i32);
                        let sky = world.sky_light(p);
                        assert_eq!(sky, Some(reference.get(x, y, z)), "mesh {p}");
                        assert_eq!(sky, fresh.sky_light(p), "fresh {p}");
                    }
                }
            }
        }
    }

    #[test]
    fn skylight_recovers_across_unloaded_reloaded_and_partly_loaded_columns() {
        let mut world = flat((-1..=2).flat_map(|x| (-1..=1).map(move |z| IVec2::new(x, z))));
        // A shaft in column (1, 0) lights a tunnel back into column (0, 0).
        let shaft = IVec3::new(36, 0, 16);
        for y in 50..=63 {
            world.set_block(shaft.with_y(y), Block::AIR);
        }
        for x in 24..36 {
            world.set_block(IVec3::new(x, 50, 16), Block::AIR);
        }
        let before: Vec<_> = (24..36).map(|x| world.sky_light(IVec3::new(x, 50, 16))).collect();
        assert_eq!(before[7], Some(10), "x = 31, five steps from the shaft");
        let rows = world.generator.dimension.chunk_rows();
        for cy in rows.clone() {
            world.remove_chunk(IVec3::new(1, cy, 0));
        }
        world.update_block_light();
        let peak = world.take_light_peak();
        assert!(peak > 0 && peak < 50_000, "bounded unload queue: {peak}");
        assert_eq!(world.sky_light(IVec3::new(31, 50, 16)), None, "beside unloaded terrain");
        assert_eq!(world.level(Layer::Sky, IVec3::new(31, 50, 16)), 0, "light from the unloaded column is gone");
        assert_eq!(world.level(Layer::Sky, IVec3::new(-16, 64, 16)), 15, "other columns keep their light");
        // Half the column streams back: still unknown, and edits there wait.
        for cy in rows.clone().step_by(2) {
            let data = world.saved.remove(&IVec3::new(1, cy, 0)).unwrap_or_else(|| layered(cy, 63));
            world.insert_chunk(IVec3::new(1, cy, 0), data, true);
        }
        world.update_block_light();
        assert_eq!(world.sky_light(IVec3::new(31, 50, 16)), None);
        world.set_block(IVec3::new(40, 70, 16), Block::STONE);
        for cy in rows.skip(1).step_by(2) {
            let data = world.saved.remove(&IVec3::new(1, cy, 0)).unwrap_or_else(|| layered(cy, 63));
            world.insert_chunk(IVec3::new(1, cy, 0), data, true);
        }
        world.update_block_light();
        let after: Vec<_> = (24..36).map(|x| world.sky_light(IVec3::new(x, 50, 16))).collect();
        assert_eq!(after, before);
        let fresh = rebuilt(&world);
        for y in 40..80 {
            for x in -8..72 {
                let p = IVec3::new(x, y, 16);
                assert_eq!(world.sky_light(p), fresh.sky_light(p), "{p}");
            }
        }
    }

    #[test]
    fn skylight_flags_are_separate_from_visual_sky_and_weather() {
        let nether = World::new_headless(
            Arc::new(Generator::for_dimension(1, crate::world::terrain::Dimension::Nether)),
            Default::default(),
            2,
        );
        assert_eq!(nether.sky_light(IVec3::new(0, 64, 0)), Some(0));
        let mut end = World::new_headless(
            Arc::new(Generator::for_dimension(1, crate::world::terrain::Dimension::End)),
            Default::default(),
            2,
        );
        assert_eq!(end.sky_light(IVec3::new(0, 64, 0)), None, "unloaded End terrain is unknown");
        for c in square(1) {
            end.load_test_column(c, 63);
        }
        end.update_block_light();
        assert_eq!(end.sky_light(IVec3::new(0, 64, 0)), Some(15));
        assert_eq!(end.sky_light(IVec3::new(0, 62, 0)), Some(0));
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.3/lighting_spawning.json")).unwrap();
        for (dimension, key) in [
            (crate::world::terrain::Dimension::Overworld, "overworld"),
            (crate::world::terrain::Dimension::Nether, "the_nether"),
            (crate::world::terrain::Dimension::End, "the_end"),
        ] {
            assert_eq!(Some(dimension.has_skylight()), fixture["dimensions"][key]["has_skylight"].as_bool());
            // Rendered sky contribution follows the visual factor; propagation follows has_skylight.
            assert_eq!(
                Some(dimension.visual_sky_light_factor() as f64),
                fixture["dimensions"][key]["visual_sky_light_factor"].as_f64(),
                "{key}"
            );
        }
        let world = flat([IVec2::ZERO]);
        assert_eq!(world.sky_light(IVec3::new(16, 64, 16)), None, "neighbour columns are not loaded");
    }

    #[test]
    fn raw_brightness_combines_darkened_sky_and_torches() {
        let mut world = flat(square(1));
        let open = IVec3::new(8, 64, 8);
        assert_eq!(world.raw_brightness(open, 0), Some(15));
        assert_eq!(world.raw_brightness(open, 11), Some(4), "a clear night");
        world.set_block(IVec3::new(10, 64, 8), Block::TORCH);
        assert_eq!(world.raw_brightness(open, 11), Some(12));
        assert_eq!(world.raw_brightness(open + IVec3::new(0, -1, 0), 0), Some(0), "inside stone");
    }

    /// v1.0 Track 2: a growth check resolves queued light only when it could
    /// change the light it reads, and reads the settled value either way.
    #[test]
    fn growth_light_skips_far_light_work_and_reads_the_settled_value() {
        let mut world = flat_test_world((-1..=5).flat_map(|x| (-1..=1).map(move |z| IVec2::new(x, z))), 63);
        let crop = IVec3::new(16, 64, 16);
        // A shelter and a torch by the crop, resolved.
        world.set_block(IVec3::new(18, 64, 16), Block::TORCH);
        let settled = (world.growth_light(crop, false), world.growth_light(crop, true));
        // Work four columns away (x 128..160): a roof over open sky and torches.
        for x in 136..150 {
            for z in 8..24 {
                world.edit(IVec3::new(x, 70, z), Block::STONE, true);
            }
        }
        world.edit(IVec3::new(140, 64, 16), Block::TORCH, true);
        assert!(!world.light_settled());
        assert!(!world.light_pending_near(crop));
        assert_eq!((world.growth_light(crop, false), world.growth_light(crop, true)), settled);
        assert!(!world.light_settled(), "the far work is left queued");
        // Work in a neighbouring column is resolved before the read.
        world.edit(IVec3::new(40, 64, 16), Block::GLOWSTONE, true);
        assert!(world.light_pending_near(crop));
        let lit = world.growth_light(crop, false);
        assert!(world.light_settled(), "a nearby change resolves everything queued");
        assert_eq!(lit, world.raw_brightness(crop, 0).unwrap());
    }

    /// Whatever light work is queued, half resolved or not, a cell the
    /// locality test calls clear holds its settled light.
    #[test]
    fn cells_clear_of_queued_light_work_already_hold_their_settled_light() {
        let mut world = flat_test_world((-3..=3).flat_map(|x| (-3..=3).map(move |z| IVec2::new(x, z))), 63);
        let mut rng = 0x1234_5678_9abc_def1u64;
        let mut roll = |n: u64| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            (rng % n) as i32
        };
        let (mut clear, mut checked) = (0usize, 0usize);
        for round in 0..24 {
            // Edits in a corner region two columns wide.
            for _ in 0..1 + roll(6) {
                let p = IVec3::new(-96 + roll(60), 58 + roll(14), -96 + roll(60));
                let b = [Block::TORCH, Block::GLOWSTONE, Block::STONE, Block::AIR, Block::AIR][roll(5) as usize];
                world.edit(p, b, true);
            }
            // Stream a column out and back in now and then, at either side.
            if round % 6 == 5 {
                let c = if round % 12 == 5 { IVec2::new(3, 3) } else { IVec2::new(-3, -3) };
                world.unload_test_column(c);
                world.load_test_column(c, 63);
            }
            // Leave the queues part way through.
            for _ in 0..roll(4) {
                world.update_block_light_within(std::time::Duration::ZERO);
            }
            let mut seen = Vec::new();
            for x in (-96..=96).step_by(8) {
                for z in (-96..=96).step_by(8) {
                    for y in (58..=74).step_by(4) {
                        let p = IVec3::new(x, y, z);
                        if !world.light_pending_near(p) {
                            seen.push((p, world.block_light(p), world.sky_light(p)));
                        }
                    }
                }
            }
            clear += seen.len();
            world.update_block_light();
            for (p, block, sky) in seen {
                assert_eq!((world.block_light(p), world.sky_light(p)), (block, sky), "round {round} at {p}");
                checked += 1;
            }
        }
        assert!(clear > 1000 && checked == clear, "{clear} cells were clear of queued work");
    }

    /// Before a tick, light settling only beyond the simulated area is left
    /// queued; light the tick can read is resolved.
    #[test]
    fn ticks_resolve_only_the_light_they_can_read() {
        let mut world = flat_test_world((-1..=8).flat_map(|x| (-1..=1).map(move |z| IVec2::new(x, z))), 63);
        world.set_simulation_distance(5);
        world.set_simulation_players([glam::DVec3::new(16.0, 64.0, 16.0)]);
        // Block ticking reaches six 16-block chunks past the player's,
        // x -80..=127: storage columns -3..=3, and one more of margin.
        world.edit(IVec3::new(230, 64, 16), Block::GLOWSTONE, true);
        assert!(!world.light_settled());
        assert!(world.light_settled_for_ticks());
        assert!(!world.settle_light_for_ticks());
        assert!(!world.light_settled(), "far light is left to streaming");
        world.edit(IVec3::new(150, 64, 16), Block::GLOWSTONE, true);
        assert!(!world.light_settled_for_ticks());
        assert!(world.settle_light_for_ticks());
        assert!(world.light_settled());
        // Without registered players every loaded cell ticks.
        let mut fixture = flat_test_world((-1..=8).flat_map(|x| (-1..=1).map(move |z| IVec2::new(x, z))), 63);
        fixture.edit(IVec3::new(230, 64, 16), Block::GLOWSTONE, true);
        assert!(!fixture.light_settled_for_ticks());
        assert!(fixture.settle_light_for_ticks() && fixture.light_settled());
    }
}
