//! The light of a whole chunk column on its own, worked out by the worker
//! that generated or read it.
//!
//! Every light level follows from the blocks: the most any neighbour passes
//! on, less at least one a step, or the cell's own source. So a column lit
//! as if nothing stood around it already holds the final level of every cell
//! its own sources light best, and the world only has to carry light across
//! the column's sides ([`World::light_loaded_column`]), which it does with
//! the same queues as an edit. The result is the same light the queues reach
//! from nothing; almost all of the work has left the main thread.

use std::sync::Arc;

use glam::{IVec2, IVec3};

use super::block::{Block, STATE_CAPACITY};
use super::chunk::{CHUNK_SIZE, CHUNK_SIZE_I, CHUNK_VOLUME, ChunkData};
use super::lighting::{BlockLight, Layer};
use super::{ChunkSlot, World};

use crate::mesh::{NO_HEIGHT, chunk_heights};

const LAYER: usize = CHUNK_SIZE * CHUNK_SIZE;

/// [`classes`]: the light a block takes off, and these bits.
const OPACITY: u8 = 15;
/// It blocks light by its shape ([`super::light_shape`]).
const SHAPED: u8 = 16;
const EMITS: u8 = 32;

/// How light meets every block state.
fn classes() -> &'static [u8; STATE_CAPACITY] {
    static CLASSES: std::sync::OnceLock<Box<[u8; STATE_CAPACITY]>> = std::sync::OnceLock::new();
    CLASSES.get_or_init(|| {
        crate::mods::content::seal();
        let mut table = Box::new([0; STATE_CAPACITY]);
        for (id, class) in table.iter_mut().enumerate() {
            let b = Block(id as u16);
            *class = b.light_opacity().min(OPACITY)
                | if b.uses_shape_for_light_occlusion() { SHAPED } else { 0 }
                | if b.emission() > 0 { EMITS } else { 0 };
        }
        table
    })
}

/// One column's chunks, bottom up, and their light.
pub struct ColumnLight {
    /// The blocks it is the light of. Installing a chunk can change it.
    chunks: Vec<Arc<ChunkData>>,
    heights: Vec<[i16; LAYER]>,
    block: Vec<Option<BlockLight>>,
    sky: Vec<Option<BlockLight>>,
}

/// A worker's arrays, kept between columns. Light is all 0 in between.
#[derive(Default)]
pub struct Scratch {
    classes: Vec<u8>,
    levels: Vec<u8>,
    /// Cells to spread from, by their level.
    queues: [Vec<u32>; 16],
}

/// A column being lit: cells are numbered as in a chunk, up the column.
struct Column<'a> {
    chunks: &'a [Arc<ChunkData>],
    classes: &'a [u8],
    /// The lowest cell layer above every block that stops the sky, or a
    /// layer past the top without a sky: cells from there up are sources.
    open: &'a [i32; LAYER],
}

impl Column<'_> {
    fn block(&self, i: usize) -> Block {
        let l = i % CHUNK_VOLUME;
        self.chunks[i / CHUNK_VOLUME].get(l % CHUNK_SIZE, l / LAYER, l / CHUNK_SIZE % CHUNK_SIZE)
    }

    /// The cells beside `i` in this column, with the mesh face towards each.
    fn sides(&self, i: usize) -> impl Iterator<Item = (usize, usize)> + use<> {
        let (x, z, top) = (i % CHUNK_SIZE, i / CHUNK_SIZE % CHUNK_SIZE, self.classes.len());
        [
            (x + 1 < CHUNK_SIZE).then(|| i + 1),
            (x > 0).then(|| i - 1),
            (i + LAYER < top).then(|| i + LAYER),
            i.checked_sub(LAYER),
            (z + 1 < CHUNK_SIZE).then(|| i + CHUNK_SIZE),
            (z > 0).then(|| i - CHUNK_SIZE),
        ]
        .into_iter()
        .enumerate()
        .filter_map(|(face, n)| Some((face, n?)))
    }

    /// Passes light at `level` from cell `i` to its neighbours.
    #[inline]
    fn spread(&self, i: usize, level: u8, levels: &mut [u8], queues: &mut [Vec<u32>; 16]) {
        for (face, n) in self.sides(i) {
            let class = self.classes[n];
            let opacity = class & OPACITY;
            if opacity == OPACITY || (n / LAYER) as i32 >= self.open[n % LAYER] {
                continue;
            }
            let next = level.saturating_sub(opacity.max(1));
            if next <= levels[n]
                || ((class | self.classes[i]) & SHAPED != 0
                    && super::light_shape::occludes(self.block(i), self.block(n), face))
            {
                continue;
            }
            levels[n] = next;
            queues[usize::from(next)].push(n as u32);
        }
    }

    /// Spreads everything queued, brightest first, so each cell spreads once.
    fn flood(&self, levels: &mut [u8], queues: &mut [Vec<u32>; 16]) {
        for level in (2..=15u8).rev() {
            let mut queue = std::mem::take(&mut queues[usize::from(level)]);
            for &i in &queue {
                if levels[i as usize] == level {
                    self.spread(i as usize, level, levels, queues);
                }
            }
            queue.clear();
            queues[usize::from(level)] = queue;
        }
        queues[0].clear();
        queues[1].clear();
    }
}

/// Moves finished `levels` into each chunk's packed light, leaving them 0.
fn pack(levels: &mut [u8]) -> Vec<Option<BlockLight>> {
    levels
        .as_chunks_mut::<CHUNK_VOLUME>()
        .0
        .iter_mut()
        .map(|chunk| {
            let light = BlockLight::pack(chunk)?;
            chunk.fill(0);
            Some(light)
        })
        .collect()
}

impl ColumnLight {
    /// The light of the column made of `chunks`, the lowest first, whose
    /// bottom is at `min_y`.
    pub fn new(chunks: Vec<Arc<ChunkData>>, min_y: i32, has_sky: bool, scratch: &mut Scratch) -> Self {
        let table = classes();
        let cells = chunks.len() * CHUNK_VOLUME;
        scratch.classes.resize(cells, 0);
        scratch.levels.resize(cells, 0);
        let Scratch { classes, levels, queues } = scratch;

        let mut emitting = Vec::new();
        for ((cy, data), out) in chunks.iter().enumerate().zip(classes.as_chunks_mut::<CHUNK_VOLUME>().0) {
            match &**data {
                ChunkData::Uniform(b) => out.fill(table[usize::from(b.0)]),
                ChunkData::Dense(blocks) => {
                    out.iter_mut().zip(blocks.iter()).for_each(|(c, b)| *c = table[usize::from(b.0)]);
                }
                ChunkData::Bytes(blocks) => {
                    let table: &[u8; 256] = table[..256].try_into().expect("256 states");
                    out.iter_mut().zip(blocks.iter()).for_each(|(c, &b)| *c = table[usize::from(b)]);
                }
                ChunkData::Paletted { indices, palette, .. } => {
                    let table = palette.map(|b| table[usize::from(b.0)]);
                    out.iter_mut().zip(indices.iter()).for_each(|(c, &i)| *c = table[usize::from(i)]);
                }
            }
            if out.iter().fold(0, |all, c| all | c) & EMITS != 0 {
                emitting.push(cy);
            }
        }

        // Block light: from every block that gives any.
        let above = [i32::MAX; LAYER];
        let column = Column { chunks: &chunks, classes, open: &above };
        for cy in emitting {
            for i in cy * CHUNK_VOLUME..(cy + 1) * CHUNK_VOLUME {
                if column.classes[i] & EMITS != 0 {
                    let level = column.block(i).emission();
                    levels[i] = level;
                    queues[usize::from(level)].push(i as u32);
                }
            }
        }
        column.flood(levels, queues);
        let block = pack(levels);

        let heights: Vec<_> =
            chunks.iter().zip(0..).map(|(data, cy)| chunk_heights(data, min_y + cy * CHUNK_SIZE_I)).collect();
        if !has_sky {
            return Self { sky: chunks.iter().map(|_| None).collect(), chunks, heights, block };
        }
        // Skylight: from the sources with a neighbour below some other
        // column's highest block, or below their own.
        let open: [i32; LAYER] = std::array::from_fn(|c| {
            let top = heights.iter().map(|h| h[c]).max().unwrap_or(NO_HEIGHT);
            if top == NO_HEIGHT { 0 } else { (i32::from(top) - min_y + 1).max(0) }
        });
        let column = Column { chunks: &chunks, classes: column.classes, open: &open };
        let layers = (cells / LAYER) as i32;
        for c in 0..LAYER {
            let beside = [
                (c % CHUNK_SIZE + 1 < CHUNK_SIZE).then(|| c + 1),
                (!c.is_multiple_of(CHUNK_SIZE)).then(|| c - 1),
                (c + CHUNK_SIZE < LAYER).then(|| c + CHUNK_SIZE),
                c.checked_sub(CHUNK_SIZE),
            ];
            let shaded = beside.into_iter().flatten().map(|n| open[n]).max().unwrap_or(0);
            for y in open[c]..shaded.max(open[c] + 1).min(layers) {
                column.spread(c + y as usize * LAYER, 15, levels, queues);
            }
        }
        column.flood(levels, queues);
        let sky = pack(levels);
        Self { chunks, heights, block, sky }
    }

    /// The heightmap part of the chunk `row` chunks up, if it still is `data`.
    pub(super) fn heights(&self, row: usize, data: &Arc<ChunkData>) -> Option<&[i16; LAYER]> {
        self.chunks.get(row).filter(|mine| Arc::ptr_eq(mine, data)).map(|_| &self.heights[row])
    }
}

impl World {
    /// Lights the chunks just `installed` in column `key`: all at once from
    /// the `light` their worker found, if they are the whole column and
    /// every block is still what the worker saw, else from nothing.
    pub(super) fn light_loaded_column(&mut self, key: IVec2, installed: &[IVec3], light: Option<Box<ColumnLight>>) {
        let rows = self.generator.dimension.chunk_rows();
        let at = move |cy: i32| IVec3::new(key.x, cy, key.y);
        let whole = self.columns.get(&key).is_some_and(|c| !c.sky_lit && c.loaded == self.column_chunks());
        let current = light.filter(|light| {
            whole
                && installed.len() == light.chunks.len()
                && rows
                    .clone()
                    .zip(&light.chunks)
                    .all(|(cy, data)| self.chunks.get(&at(cy)).is_some_and(|slot| Arc::ptr_eq(&slot.data, data)))
        });
        let Some(light) = current else {
            for &pos in installed {
                self.load_block_light(pos);
            }
            self.light_sky_column(key);
            return;
        };
        let ColumnLight { block, sky, .. } = *light;
        for ((cy, block), sky) in rows.zip(block).zip(sky) {
            let slot = self.chunks.get_mut(&at(cy)).expect("the column is whole");
            slot.block_light = block;
            slot.sky_light = sky;
        }
        self.columns.get_mut(&key).expect("the column is whole").sky_lit = self.generator.dimension.has_skylight();
        self.columns_changed = super::next_revision();
        self.invalidate_meshes_beside(key);
        for side in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
            self.queue_light_across(key, side);
        }
    }

    /// Meshes standing beside a column that has just been lit read its edge.
    fn invalidate_meshes_beside(&mut self, key: IVec2) {
        if !self.meshes_enabled {
            return;
        }
        for cy in self.generator.dimension.chunk_rows() {
            let pos = IVec3::new(key.x, cy, key.y);
            let drawn = (0..27).filter(|i| i % 9 != 4).any(|i| {
                self.chunks
                    .get(&(pos + super::mesh_offset(i)))
                    .is_some_and(|s| s.meshed_version.is_some() || s.active_mesh != 0)
            });
            let Some(slot) = self.chunks.get_mut(&pos) else { continue };
            if drawn && (slot.block_light.is_some() || slot.sky_light.is_some()) {
                if slot.light_readers == 0 {
                    self.light_mesh_changed.push(pos);
                }
                slot.light_readers |= (1 << 27) - 1;
            }
        }
    }

    /// Queues the cells along column `key`'s side towards `side` whose light
    /// would brighten the cell across it, either way.
    fn queue_light_across(&mut self, key: IVec2, side: IVec2) {
        let there = key + side;
        let sky_lit = |c: IVec2| self.columns.get(&c).filter(|c| c.sky_lit);
        let heights = sky_lit(key).zip(sky_lit(there)).map(|(a, b)| (Arc::clone(&a.heights), Arc::clone(&b.heights)));
        // The cells of the two sides, `(x, z)` in their own columns.
        let edge = |i: i32, side: IVec2| {
            let far = |d: i32| if d > 0 { CHUNK_SIZE_I - 1 } else { 0 };
            if side.x != 0 { IVec2::new(far(side.x), i) } else { IVec2::new(i, far(side.y)) }
        };
        let (mut block, mut sky) = (Vec::new(), Vec::new());
        for cy in self.generator.dimension.chunk_rows() {
            let (a, b) = (IVec3::new(key.x, cy, key.y), IVec3::new(there.x, cy, there.y));
            let (Some(sa), Some(sb)) = (self.chunks.get(&a), self.chunks.get(&b)) else { continue };
            let (la, lb) = (edge, |i| edge(i, -side));
            let compare = |layer: Layer, queue: &mut Vec<IVec3>| {
                let light = |slot: &ChunkSlot| match layer {
                    Layer::Block => slot.block_light.clone(),
                    Layer::Sky => slot.sky_light.clone(),
                };
                let (ka, kb) = (light(sa), light(sb));
                let heights = heights.as_ref().filter(|_| layer == Layer::Sky);
                if ka.is_none() && kb.is_none() && heights.is_none() {
                    return;
                }
                let y0 = cy * CHUNK_SIZE_I;
                for i in 0..CHUNK_SIZE_I {
                    let (pa, pb) = (la(i, side), lb(i));
                    let top = |heights: &[i16], p: IVec2| i32::from(heights[(p.x + p.y * CHUNK_SIZE_I) as usize]);
                    let (ha, hb) =
                        heights.map_or((i32::MAX, i32::MAX), |(ha, hb)| (top(&ha[..], pa), top(&hb[..], pb)));
                    // Above both heightmaps each cell is a source.
                    for y in 0..(ha.max(hb).saturating_sub(y0).saturating_add(1)).clamp(0, CHUNK_SIZE_I) {
                        let level = |light: &Option<BlockLight>, h: i32, p: IVec2| {
                            if y0 + y > h {
                                return 15;
                            }
                            light.as_ref().map_or(0, |l| l.get(p.x as usize, y as usize, p.y as usize))
                        };
                        let (va, vb) = (level(&ka, ha, pa), level(&kb, hb, pb));
                        let (from, to, at, slot) =
                            if va > vb { (va, vb, (a, pa), (sb, pb)) } else { (vb, va, (b, pb), (sa, pa)) };
                        if from <= to + 1 {
                            continue;
                        }
                        let (over, p) = slot;
                        let into = over.data.get(p.x as usize, y as usize, p.y as usize).light_opacity();
                        if from.saturating_sub(into.max(1)) > to {
                            let (c, p) = at;
                            queue.push(c * CHUNK_SIZE_I + IVec3::new(p.x, y, p.y));
                        }
                    }
                }
            };
            compare(Layer::Block, &mut block);
            if heights.is_some() {
                compare(Layer::Sky, &mut sky);
            }
        }
        self.queue_increases(Layer::Block, block);
        self.queue_increases(Layer::Sky, sky);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::InstallLight;
    use crate::world::terrain::{Dimension, Generator};

    /// Columns lit by their workers and joined at their sides hold the same
    /// light as columns lit cell by cell from nothing, whatever order they
    /// arrive in.
    #[test]
    fn columns_lit_apart_join_into_the_same_light() {
        let mut lit = 0;
        for (dimension, at) in
            [(Dimension::Overworld, IVec2::new(3, -2)), (Dimension::Nether, IVec2::ZERO), (Dimension::End, IVec2::ZERO)]
        {
            let generator = Arc::new(Generator::for_dimension(7, dimension));
            let keys: Vec<_> = (0..9).map(|i| at + IVec2::new(i % 3 - 1, i / 3 - 1)).collect();
            let columns: Vec<Vec<Arc<ChunkData>>> = keys
                .iter()
                .map(|k| {
                    dimension.chunk_rows().map(|cy| Arc::new(generator.generate(IVec3::new(k.x, cy, k.y)))).collect()
                })
                .collect();
            let install = |order: &[usize], apart: bool| {
                let mut world = World::new_headless(Arc::clone(&generator), Default::default(), 2);
                let mut scratch = Scratch::default();
                for &i in order {
                    let light = apart.then(|| {
                        let (min_y, sky) = (dimension.min_y(), dimension.has_skylight());
                        Box::new(ColumnLight::new(columns[i].clone(), min_y, sky, &mut scratch))
                    });
                    let rows: Vec<_> = dimension.chunk_rows().map(|cy| IVec3::new(keys[i].x, cy, keys[i].y)).collect();
                    for (&pos, data) in rows.iter().zip(&columns[i]) {
                        let later = InstallLight::Later(light.as_deref());
                        world.install_chunk(pos, Arc::clone(data), false, None, None, later);
                    }
                    world.light_loaded_column(keys[i], &rows, light);
                    world.update_block_light();
                }
                world
            };
            let old = install(&[0, 1, 2, 3, 4, 5, 6, 7, 8], false);
            for order in [[0, 1, 2, 3, 4, 5, 6, 7, 8], [4, 8, 0, 6, 2, 1, 7, 3, 5]] {
                let new = install(&order, true);
                for &k in &keys {
                    for cy in dimension.chunk_rows() {
                        let pos = IVec3::new(k.x, cy, k.y);
                        for i in 0..CHUNK_VOLUME as i32 {
                            let p = pos * CHUNK_SIZE_I + IVec3::new(i & 31, i >> 10, i >> 5 & 31);
                            assert_eq!(old.block_light(p), new.block_light(p), "{dimension:?} block light at {p}");
                            assert_eq!(
                                old.level(Layer::Sky, p),
                                new.level(Layer::Sky, p),
                                "{dimension:?} skylight at {p}"
                            );
                            lit += usize::from(new.block_light(p) > 0);
                        }
                        let (a, b) = (&old.chunks[&pos], &new.chunks[&pos]);
                        assert_eq!(a.block_light.is_some(), b.block_light.is_some(), "{pos} storage");
                        assert_eq!(a.sky_light.is_some(), b.sky_light.is_some(), "{pos} storage");
                    }
                }
            }
        }
        assert!(lit > 1000, "{lit}");
    }
}
