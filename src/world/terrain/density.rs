//! Generation 2's Overworld shape: a 3D density field.
//!
//! A block is solid where the column's surface height *at that block's
//! height* lies at or above it: `y <= base + relief * noise(x, y, z)`,
//! where `base` is generation 1's climate height ([`ClimateNoise::height`])
//! and `relief` ([`ClimateNoise::relief`]) says how far the 3D noise may
//! move it. Where relief is small (oceans, plains, rivers, swamps, coasts)
//! that is a heightmap; where it is large (mountains, windswept hills,
//! badlands) the surface leans over itself into overhangs, cliffs, arches
//! and ledges. Badlands terrace the result, so the 3D shape steps.
//!
//! The noise is sampled on a coarse grid (every 4 blocks across, every 8
//! up) and interpolated, and only in the band of heights the relief can
//! reach: below it everything is solid, above it everything is air. Grid
//! nodes sit at world coordinates, so every chunk column computes the same
//! values for the same block, whichever chunk asks first.
//!
//! An Amplified world (v1.14 Track 15) puts Java's rule in place of the
//! first ([`amplified::surface`]): its land reaches further up than down, to
//! the top of the world, and pieces of it float.
//!
//! [`ClimateNoise::height`]: super::super::climate::ClimateNoise::height
//! [`ClimateNoise::relief`]: super::super::climate::ClimateNoise::relief

use super::*;
use crate::world::chunk::{WORLD_MAX_Y, WORLD_MIN_Y};
use crate::world::climate::{amplified, lerp};

const NODE_XZ: i32 = 4;
const NODE_Y: i32 = 8;
/// Node columns per side: from 4 blocks before the chunk to 4 after it,
/// so the one-block ring of columns interpolates too.
const NODES: usize = CHUNK_SIZE / NODE_XZ as usize + 3;
const LAYERS: i32 = (WORLD_MAX_Y - WORLD_MIN_Y) / NODE_Y + 1;
/// The lowest block that is always solid and the highest that can be.
const FLOOR: i32 = BOTTOM + 6;
const CEILING: i32 = 300;
/// [`CEILING`] of an Amplified world.
const AMPLIFIED_CEILING: i32 = WORLD_MAX_Y - 1;
/// Caves leave rock this thin over open air alone, so overhangs, arches
/// and ledges don't shatter into floating pieces.
const SLAB: u32 = 6;
/// Solid masks start this far below the chunk, so a block knows how far
/// the open air is below it and (up to 16 blocks) above it.
const MASK_BELOW: i32 = 16;
/// Relief above which caves stay below the base height.
const SPIRE_RELIEF: f32 = 8.0;
/// How much of the relief applies above the base height.
const UPWARD: f32 = 0.65;
/// How hard the surface is squashed above the base height.
const SQUASH: f32 = 2.0;
/// The least relief of badlands above the sea, for their overhanging mesas.
const BADLANDS_RELIEF: f32 = 10.0;
/// Generation 7: 64-height words of a column's floating-rock window, which
/// covers [`FLOOR`] to [`CEILING`].
const FLOAT_WORDS: usize = 6;
/// Generation 7: how far around a chunk column the floating test follows
/// rock towards the ground.
const FLOAT_REACH: i32 = 16;
/// Generation 7: relief below which the noise can't lift rock clear of
/// the ground, so the test is skipped.
const FLOAT_RELIEF: f32 = 4.0;

/// The solid blocks of a chunk column and its ring, worked out once from the
/// density: a bit per height from `lo` up, for each column slot `[z][x]`.
/// Everything below `lo` is solid and everything past the last word open.
#[derive(Clone)]
pub(super) struct Rock {
    lo: i32,
    words: usize,
    bits: Arc<[u64]>,
}

impl Rock {
    pub(super) fn new(lo: i32, words: usize, bits: Vec<u64>) -> Self {
        debug_assert_eq!(bits.len(), W * W * words);
        Self { lo, words, bits: bits.into() }
    }

    fn column(&self, (sx, sz): (usize, usize)) -> &[u64] {
        &self.bits[(sz * W + sx) * self.words..][..self.words]
    }

    /// The 64 heights from `y0` up of column slot `s`.
    #[inline]
    pub(super) fn window(&self, s: (usize, usize), y0: i32) -> u64 {
        let words = self.column(s);
        let word = |k: i32| match usize::try_from(k) {
            Ok(k) => words.get(k).copied().unwrap_or(0),
            Err(_) => u64::MAX,
        };
        let i = y0 - self.lo;
        let (k, r) = (i >> 6, (i & 63) as u32);
        if r == 0 { word(k) } else { word(k) >> r | word(k + 1) << (64 - r) }
    }

    /// The highest solid block of column slot `s`.
    pub(super) fn top(&self, s: (usize, usize)) -> i32 {
        let words = self.column(s);
        match words.iter().rposition(|&w| w != 0) {
            Some(i) => self.lo + i as i32 * 64 + 63 - words[i].leading_zeros() as i32,
            None => self.lo - 1,
        }
    }
}

/// The bits of word `word` of a column that is solid in its lowest `height`
/// blocks.
#[inline]
fn solid_below(height: i32, word: usize) -> u64 {
    match height - word as i32 * 64 {
        ..=0 => 0,
        64.. => u64::MAX,
        n => (1 << n) - 1,
    }
}

/// Bit sets of a column's floating-rock window.
type Bits = [u64; FLOAT_WORDS];

/// The bits of `solid` in an unbroken run up from one of `held`, which are
/// all in `solid`. Adding them carries through each run from its lowest held
/// bit to its top, and leaves only the bits held already unchanged.
#[inline]
fn run_up(held: &Bits, solid: &Bits) -> Bits {
    let mut carry = false;
    std::array::from_fn(|i| {
        let (sum, a) = solid[i].overflowing_add(held[i]);
        let (sum, b) = sum.overflowing_add(u64::from(carry));
        carry = a | b;
        held[i] | ((sum ^ solid[i]) & solid[i])
    })
}

/// [`run_up`] downwards.
#[inline]
fn run_down(held: &Bits, solid: &Bits) -> Bits {
    let turn = |b: &Bits| std::array::from_fn(|i| b[FLOAT_WORDS - 1 - i].reverse_bits());
    turn(&run_up(&turn(held), &turn(solid)))
}

pub(super) type Masks = Box<[u64; CHUNK_SIZE * CHUNK_SIZE]>;

/// Generation 1's badlands terraces, applied to a height.
#[inline]
fn terrace(h: f32) -> f32 {
    let t = h / 7.0;
    let terraced = (t.floor() + smoothstep(0.6, 0.9, t.fract())) * 7.0;
    h + (terraced - h) * 0.8
}

/// Distance from mask bit `bit` up to the first open bit (64 or more when
/// everything known above is solid).
#[inline]
fn open_above(mask: u64, bit: u32) -> u32 {
    ((!mask) >> (bit + 1)).trailing_zeros() + 1
}

/// Distance from mask bit `bit` down to the first open bit.
#[inline]
fn open_below(mask: u64, bit: u32) -> u32 {
    ((!mask) << (64 - bit)).leading_zeros() + 1
}

/// The density field of one chunk column and the ring around it.
#[derive(Clone)]
pub(super) struct Relief {
    /// Per column, `[z][x]` like [`ChunkColumns::cols`]: base height,
    /// relief, the eroded badlands' hoodoos added on top, and whether the
    /// column terraces.
    base: [[f32; W]; W],
    pub(super) adaptation: Option<super::beard::Adaptation>,
    amp: [[f32; W]; W],
    extra: [[f32; W]; W],
    terraced: [[bool; W]; W],
    /// Heights at and below `.0` are solid and above `.1` open, whatever
    /// the noise.
    bounds: [[(i32, i32); W]; W],
    /// Relief noise at the grid nodes: `[layer][z][x]`.
    nodes: Box<[f32]>,
    layer0: i32,
    layers: i32,
    /// The highest block that can be solid.
    pub(super) ceiling: i32,
    /// Whether the surface follows [`amplified::surface`].
    amplified: bool,
    /// The solid blocks these make (from generation 7 on, less the rock
    /// nothing holds up), or with structures' adaptation.
    pub(super) rock: Rock,
}

impl Relief {
    #[inline]
    fn slot(lx: i32, lz: i32) -> (usize, usize) {
        debug_assert!((-1..=CHUNK_SIZE_I).contains(&lx) && (-1..=CHUNK_SIZE_I).contains(&lz));
        ((lx + M as i32) as usize, (lz + M as i32) as usize)
    }

    /// The noise of node layer `k` (relative to `layer0`) interpolated to a column.
    #[inline]
    fn layer(&self, ix: usize, iz: usize, tx: f32, tz: f32, k: i32) -> f32 {
        let k = k.clamp(0, self.layers - 1) as usize;
        let at = |dx: usize, dz: usize| self.nodes[(k * NODES + iz + dz) * NODES + ix + dx];
        lerp(lerp(at(0, 0), at(1, 0), tx), lerp(at(0, 1), at(1, 1), tx), tz)
    }

    /// Horizontal grid cell and weights of local column `(lx, lz)`.
    #[inline]
    fn cell(lx: i32, lz: i32) -> (usize, usize, f32, f32) {
        let (gx, gz) = (lx + NODE_XZ, lz + NODE_XZ);
        (
            (gx / NODE_XZ) as usize,
            (gz / NODE_XZ) as usize,
            (gx % NODE_XZ) as f32 / NODE_XZ as f32,
            (gz % NODE_XZ) as f32 / NODE_XZ as f32,
        )
    }

    /// Node layer and weight of height `y`.
    #[inline]
    fn level(&self, y: i32) -> (i32, f32) {
        let gy = y - WORLD_MIN_Y;
        (gy / NODE_Y - self.layer0, (gy % NODE_Y) as f32 / NODE_Y as f32)
    }

    /// The column's surface height as seen at height `y`, given the noise
    /// there. Above the base the surface reaches less far up than down and
    /// is squashed the higher it goes, so the noise's highs don't leave
    /// rock floating clear of the ground. (`y` below the base, such as
    /// `f32::MIN`, gives the unsquashed extremes for the bounds.)
    #[inline]
    fn surface_at(&self, (sx, sz): (usize, usize), n: f32, y: f32) -> f32 {
        let (base, amp) = (self.base[sz][sx], self.amp[sz][sx]);
        let h = if self.amplified {
            amplified::surface(base, amp, n, y)
        } else {
            let n = if n > 0.0 { n * UPWARD } else { n };
            let above = (y - base).max(0.0);
            base + amp * n - SQUASH * above * above / amp
        };
        let h = if self.terraced[sz][sx] && h > SEA_LEVEL as f32 + 6.0 { terrace(h) } else { h };
        h + self.extra[sz][sx]
    }

    /// [`Relief::surface_at`] reaching `y` for the eight heights of a node
    /// layer from `from` up, as bits, with the noise `a` at its foot and `b`
    /// at the next layer's.
    #[inline]
    fn solid_layer(&self, s: (usize, usize), a: f32, b: f32, from: i32) -> u8 {
        const LAYER: usize = NODE_Y as usize;
        let y: [f32; LAYER] = std::array::from_fn(|i| (from + i as i32) as f32);
        let n: [f32; LAYER] = std::array::from_fn(|i| lerp(a, b, i as f32 / NODE_Y as f32));
        let solid: [bool; LAYER] = if self.terraced[s.1][s.0] || self.amplified {
            std::array::from_fn(|i| y[i] <= self.surface_at(s, n[i], y[i]))
        } else {
            let (base, amp, extra) = (self.base[s.1][s.0], self.amp[s.1][s.0], self.extra[s.1][s.0]);
            std::array::from_fn(|i| {
                let n = if n[i] > 0.0 { n[i] * UPWARD } else { n[i] };
                let above = (y[i] - base).max(0.0);
                y[i] <= base + amp * n - SQUASH * above * above / amp + extra
            })
        };
        solid.iter().enumerate().fold(0, |m, (i, &s)| m | u8::from(s) << i)
    }

    /// The solid blocks of every column, from the density alone.
    fn solid_rock(&self) -> Rock {
        let all = || self.bounds.iter().flatten();
        let ceiling = self.ceiling;
        let lo = all().map(|b| b.0.clamp(FLOOR, ceiling)).min().unwrap();
        let hi = all().map(|b| b.1.clamp(lo, ceiling)).max().unwrap();
        let words = ((hi - lo) / 64 + 1) as usize;
        let mut bits = vec![0u64; W * W * words];
        for (slot, column) in bits.chunks_exact_mut(words).enumerate() {
            let s = (slot % W, slot / W);
            let (bot, top) = self.bounds[s.1][s.0];
            let (held, top) = (bot.clamp(FLOOR, ceiling), top.min(ceiling));
            for (i, word) in column.iter_mut().enumerate() {
                *word = solid_below(held - lo + 1, i);
            }
            let (ix, iz, tx, tz) = Self::cell(s.0 as i32 - M as i32, s.1 as i32 - M as i32);
            let mut y = held + 1;
            let mut foot = None;
            while y <= top {
                let (k, _) = self.level(y);
                let from = WORLD_MIN_Y + (k + self.layer0) * NODE_Y;
                let a = foot.unwrap_or_else(|| self.layer(ix, iz, tx, tz, k));
                let b = self.layer(ix, iz, tx, tz, k + 1);
                foot = Some(b);
                let last = (top - from).min(NODE_Y - 1);
                let here = self.solid_layer(s, a, b, from) & u8::MAX << (y - from) & u8::MAX >> (NODE_Y - 1 - last);
                let (here, at) = (u64::from(here), from - lo);
                if at < 0 {
                    column[0] |= here >> -at;
                } else {
                    let (word, bit) = (at as usize / 64, at as u32 % 64);
                    column[word] |= here << bit;
                    if bit > 56 && word + 1 < words {
                        column[word + 1] |= here >> (64 - bit);
                    }
                }
                y = from + NODE_Y;
            }
        }
        Rock::new(lo, words, bits)
    }

    /// The interpolated relief noise at a block.
    #[inline]
    fn noise(&self, lx: i32, y: i32, lz: i32) -> f32 {
        let (ix, iz, tx, tz) = Self::cell(lx, lz);
        let (k, ty) = self.level(y);
        lerp(self.layer(ix, iz, tx, tz, k), self.layer(ix, iz, tx, tz, k + 1), ty)
    }

    /// Density in blocks: how far the surface seen at `y` lies above `y`.
    #[inline]
    pub(super) fn density(&self, lx: i32, y: i32, lz: i32) -> f32 {
        self.surface_at(Self::slot(lx, lz), self.noise(lx, y, lz), y as f32) - y as f32
    }

    /// Whether the block at local column `(lx, lz)`, height `y`, is solid
    /// (before caves). `lx` and `lz` may be -1 or 32 (the ring).
    #[inline]
    pub(super) fn solid(&self, lx: i32, y: i32, lz: i32) -> bool {
        self.mask(lx, lz, y) & 1 == 1
    }

    /// [`Relief::solid`] for the 64 heights from `y0` up, as bits.
    #[inline]
    pub(super) fn mask(&self, lx: i32, lz: i32, y0: i32) -> u64 {
        self.rock.window(Self::slot(lx, lz), y0)
    }

    /// What [`Relief::solid_rock`] works out a layer at a time, a block at
    /// a time.
    #[cfg(test)]
    fn solid_raw(&self, lx: i32, y: i32, lz: i32) -> bool {
        if y <= FLOOR {
            return true;
        }
        if y > self.ceiling {
            return false;
        }
        let s = Self::slot(lx, lz);
        let (bot, top) = self.bounds[s.1][s.0];
        y <= bot || (y <= top && y as f32 <= self.surface_at(s, self.noise(lx, y, lz), y as f32))
    }

    /// The highest block caves may open in a column: where the relief is
    /// large, nothing above the base height, so tunnels don't cut through
    /// spires and leave their caps floating. Lower slopes and flatter land
    /// keep their cave entrances.
    fn cave_ceiling(&self, lx: i32, lz: i32) -> f32 {
        let (sx, sz) = Self::slot(lx, lz);
        if self.amp[sz][sx] > SPIRE_RELIEF { self.base[sz][sx] } else { f32::MAX }
    }

    /// Generation 1's steepness rule (the largest height step across a
    /// column) measured on the 3D surface at height `y`: the horizontal
    /// change in density over the vertical one. Faces that lean out or
    /// overhang count as very steep.
    fn steepness(&self, lx: i32, y: i32, lz: i32) -> i32 {
        if let Some(a) = &self.adaptation {
            return a.steepness(lx, lz);
        }
        let d = |dx: i32, dy: i32, dz: i32| self.density(lx + dx, y + dy, lz + dz);
        let across = (d(1, 0, 0) - d(-1, 0, 0)).abs().max((d(0, 0, 1) - d(0, 0, -1)).abs());
        let up = d(0, 0, 0) - d(0, 1, 0);
        (across / up.max(0.25)).min(64.0) as i32
    }
}

impl Generator {
    /// Whether this generator shapes the Overworld from density (generation 2),
    /// which a flat one's isn't.
    #[inline]
    pub(super) fn density_terrain(&self) -> bool {
        self.generation >= Generation::V2 && self.shape == Dimension::Overworld && self.flat.is_none()
    }

    /// Relief of a column from its climate, base height and biome.
    fn column_relief(&self, climate: &Climate, h: f32, biome: Biome) -> f32 {
        let r = self.climate.relief(climate, h);
        if biome.is_badlands() && h > SEA_LEVEL as f32 + 6.0 { r.max(BADLANDS_RELIEF) } else { r }
    }

    /// The density field and biomes of chunk column `pos` for generation
    /// 2, before heights (see [`Generator::chunk_columns_v2`]).
    fn relief_columns_v2(&self, pos: IVec2) -> ChunkColumns {
        let origin = IVec2::new(pos.x * CHUNK_SIZE_I, pos.y * CHUNK_SIZE_I);
        let node = |i: usize| (i as i32 - 1) * NODE_XZ;
        let blank = Column { height: 0, biome: Biome::Plains, frozen: false, climate: Climate::default() };
        let mut cols = [[blank; W]; W];
        let mut relief = Box::new(Relief {
            base: [[0.0; W]; W],
            adaptation: None,
            amp: [[0.0; W]; W],
            extra: [[0.0; W]; W],
            terraced: [[false; W]; W],
            bounds: [[(0, 0); W]; W],
            nodes: Box::new([]),
            layer0: 0,
            layers: 0,
            ceiling: if self.climate.is_amplified() { AMPLIFIED_CEILING } else { CEILING },
            amplified: self.climate.is_amplified(),
            rock: Rock::new(0, 0, Vec::new()),
        });
        for (sz, row) in cols.iter_mut().enumerate() {
            let z = origin.y + sz as i32 - M as i32;
            for (four, row) in row.chunks_mut(4).enumerate() {
                let x = origin.x + four as i32 * 4 - M as i32;
                let climates = self.climate.sample4(x, z);
                let heights = self.climate.height4(&climates, x, z);
                for (i, col) in row.iter_mut().enumerate() {
                    let climate = climates[i];
                    let biome = self.biome_in(&climate);
                    relief.base[sz][four * 4 + i] = heights[i];
                    *col = Column { height: 0, biome, frozen: biome.is_cold(), climate };
                }
            }
        }
        // Relief at the nodes, interpolated to columns so it changes
        // smoothly across biome borders. Most nodes are columns too.
        let mut relief_nodes = [[0.0f32; NODES]; NODES];
        for (iz, row) in relief_nodes.iter_mut().enumerate() {
            for (ix, r) in row.iter_mut().enumerate() {
                let (lx, lz) = (node(ix), node(iz));
                let ring = -1..=CHUNK_SIZE_I;
                let (climate, h) = if ring.contains(&lx) && ring.contains(&lz) {
                    let (sx, sz) = Relief::slot(lx, lz);
                    (cols[sz][sx].climate, relief.base[sz][sx])
                } else {
                    let (x, z) = (origin.x + lx, origin.y + lz);
                    let climate = self.climate.sample(x, z);
                    (climate, self.climate.height(&climate, x, z))
                };
                *r = self.column_relief(&climate, h, super::super::biome::pick(&climate));
            }
        }
        let (mut lo, mut hi) = (i32::MAX, i32::MIN);
        for (sz, row) in cols.iter().enumerate() {
            for (sx, col) in row.iter().enumerate() {
                let (lx, lz) = (sx as i32 - M as i32, sz as i32 - M as i32);
                let (x, z) = (origin.x + lx, origin.y + lz);
                let (biome, base) = (col.biome, relief.base[sz][sx]);
                let eroded = self.biome_source.map_or(biome, |s| s.block(self, IVec3::new(x, base.floor() as i32, z)));
                let extra = if eroded == Biome::ErodedBadlands && base > SEA_LEVEL as f32 + 6.0 {
                    let n = self.feature.fbm2(x as f32 / 11.0, z as f32 / 11.0, 2);
                    ((n - 0.18) * 70.0).clamp(0.0, 16.0)
                } else {
                    0.0
                };
                let (ix, iz, tx, tz) = Relief::cell(lx, lz);
                let r = |dx: usize, dz: usize| relief_nodes[iz + dz][ix + dx];
                let amp = lerp(lerp(r(0, 0), r(1, 0), tx), lerp(r(0, 1), r(1, 1), tx), tz);
                relief.amp[sz][sx] = amp;
                relief.extra[sz][sx] = extra;
                // The land of a world of one biome has the shape its climate
                // gives it.
                let shape = if self.fixed_biome.is_some() { self.natural_biome(&col.climate) } else { biome };
                relief.terraced[sz][sx] = shape.is_badlands();
                let limit = if relief.amplified { amplified::NOISE_LIMIT } else { 1.0 };
                let bot = relief.surface_at((sx, sz), -limit, f32::MIN).floor() as i32 - 2;
                let top = relief.surface_at((sx, sz), limit, f32::MIN).ceil() as i32 + 2;
                relief.bounds[sz][sx] = (bot, top);
                lo = lo.min(bot);
                hi = hi.max(top);
            }
        }
        // Node layers covering the band, with one to spare on each side.
        let layer0 = ((lo.max(WORLD_MIN_Y) - WORLD_MIN_Y) / NODE_Y - 1).max(0);
        let last = ((hi.min(WORLD_MAX_Y) - WORLD_MIN_Y) / NODE_Y + 2).min(LAYERS - 1);
        let layers = (last - layer0 + 1).max(2);
        let mut nodes = vec![0.0f32; layers as usize * NODES * NODES];
        for k in 0..layers {
            let y = (WORLD_MIN_Y + (layer0 + k) * NODE_Y) as f32;
            for iz in 0..NODES {
                for ix in 0..NODES {
                    let (x, z) = ((origin.x + node(ix)) as f32, (origin.y + node(iz)) as f32);
                    nodes[(k as usize * NODES + iz) * NODES + ix] = self.climate.relief_noise(x, y, z);
                }
            }
        }
        relief.nodes = nodes.into_boxed_slice();
        relief.layer0 = layer0;
        relief.layers = layers;
        relief.rock = relief.solid_rock();
        ChunkColumns { cols, max_h: 0, min_h: 0, relief: Some(relief) }
    }

    /// The columns of chunk column `pos` for generation 2, with heights
    /// read off the density field. Generation 7 first takes out the rock
    /// that floats (see [`Generator::held_rock`]).
    pub(super) fn chunk_columns_v2(&self, pos: IVec2) -> ChunkColumns {
        let mut columns = if self.generation >= Generation::V7 {
            let mut c = self.raw_columns_v2(pos).as_ref().clone();
            if let Some(rock) = self.held_rock(pos, &c) {
                c.relief.as_mut().expect("generation 2 columns").rock = rock;
            }
            c
        } else {
            self.relief_columns_v2(pos)
        };
        self.column_heights_v2(pos, &mut columns);
        columns
    }

    /// Generation 7: the density field of chunk column `pos` before
    /// floating rock is taken out, cached for the neighbours' tests.
    fn raw_columns_v2(&self, pos: IVec2) -> Arc<ChunkColumns> {
        self.raw_columns.get(pos, || Arc::new(self.relief_columns_v2(pos)))
    }

    /// Generation 7 (v1.0 second gap round R7, GEN-02a): the rock of
    /// chunk column `pos` and its ring without what floats, if any does.
    /// Where the relief noise peaks above a column's base before the squash
    /// cuts it off, it can leave rock that touches nothing: Java's density
    /// functions don't do that on its peaks. Solid blocks are followed from
    /// each column's always-solid floor ([`Relief`] `bounds`) through their
    /// six neighbours, out to [`FLOAT_REACH`] blocks around the chunk column
    /// (rock reaching that far counts as held up); what isn't reached
    /// floats. Every chunk column sees the same pieces near it, so the
    /// result doesn't depend on which one asks.
    fn held_rock(&self, pos: IVec2, own: &ChunkColumns) -> Option<Rock> {
        let own_relief = own.relief.as_deref().expect("generation 2 columns");
        // Java's Amplified worlds have rock that touches nothing.
        if own_relief.amplified {
            return None;
        }
        // The ring only lifts rock where its relief can.
        if own_relief.amp.iter().flatten().all(|&a| a < FLOAT_RELIEF) {
            return None;
        }
        const S: usize = CHUNK_SIZE + 2 * FLOAT_REACH as usize;
        let mut neighbours: [[Option<Arc<ChunkColumns>>; 3]; 3] = Default::default();
        for (dz, row) in neighbours.iter_mut().enumerate() {
            for (dx, n) in row.iter_mut().enumerate() {
                if (dx, dz) != (1, 1) {
                    *n = Some(self.raw_columns_v2(pos + IVec2::new(dx as i32 - 1, dz as i32 - 1)));
                }
            }
        }
        let relief_of = |bx: usize, bz: usize| {
            let (x, z) = (bx as i32 - FLOAT_REACH, bz as i32 - FLOAT_REACH);
            let (cx, cz) = (x.div_euclid(CHUNK_SIZE_I), z.div_euclid(CHUNK_SIZE_I));
            let (lx, lz) = (x.rem_euclid(CHUNK_SIZE_I), z.rem_euclid(CHUNK_SIZE_I));
            let relief = match &neighbours[(cz + 1) as usize][(cx + 1) as usize] {
                Some(n) => n.relief.as_deref().expect("generation 2 columns"),
                None => own_relief,
            };
            (relief, lx, lz)
        };
        let mut lo = CEILING;
        for bz in 0..S {
            for bx in 0..S {
                let (r, lx, lz) = relief_of(bx, bz);
                let (sx, sz) = Relief::slot(lx, lz);
                lo = lo.min(r.bounds[sz][sx].0.max(FLOOR));
            }
        }
        let mut solid = vec![[0u64; FLOAT_WORDS]; S * S];
        let mut grounded = vec![[0u64; FLOAT_WORDS]; S * S];
        for bz in 0..S {
            for bx in 0..S {
                let (r, lx, lz) = relief_of(bx, bz);
                let s = Relief::slot(lx, lz);
                let held = r.bounds[s.1][s.0].0.clamp(FLOOR, CEILING);
                let c = bz * S + bx;
                solid[c] = std::array::from_fn(|i| r.rock.window(s, lo + i as i32 * 64));
                // Rock at the edge of the search may be held up beyond it.
                grounded[c] = if bx == 0 || bz == 0 || bx == S - 1 || bz == S - 1 {
                    solid[c]
                } else {
                    std::array::from_fn(|i| solid_below(held - lo + 1, i))
                };
            }
        }
        let mut queued: Vec<bool> = solid.iter().zip(&grounded).map(|(s, g)| s != g).collect();
        let mut queue: Vec<usize> = (0..S * S).filter(|&c| queued[c]).collect();
        while let Some(c) = queue.pop() {
            queued[c] = false;
            // Only columns inside the edge can have rock left to hold.
            let s = solid[c];
            let mut reach = grounded[c];
            for n in [c - 1, c + 1, c - S, c + S] {
                for (r, g) in reach.iter_mut().zip(&grounded[n]) {
                    *r |= g;
                }
            }
            // Up and down through the column's own rock.
            let held: Bits = std::array::from_fn(|i| reach[i] & s[i]);
            let held = run_down(&run_up(&held, &s), &s);
            if held != grounded[c] {
                grounded[c] = held;
                for n in [c - 1, c + 1, c - S, c + S] {
                    if !queued[n] && grounded[n] != solid[n] {
                        queued[n] = true;
                        queue.push(n);
                    }
                }
            }
        }
        let own_slots = || {
            (0..W * W).map(|slot| {
                let (bx, bz) = (slot % W + FLOAT_REACH as usize - M, slot / W + FLOAT_REACH as usize - M);
                bz * S + bx
            })
        };
        own_slots()
            .any(|c| solid[c] != grounded[c])
            .then(|| Rock::new(lo, FLOAT_WORDS, own_slots().flat_map(|c| grounded[c]).collect()))
    }

    /// Heights of generation 2's columns: the topmost solid block of each.
    fn column_heights_v2(&self, pos: IVec2, columns: &mut ChunkColumns) {
        let ChunkColumns { cols, max_h: out_max, min_h: out_min, relief } = columns;
        let relief = relief.as_deref().expect("generation 2 columns");
        let (mut max_h, mut min_h) = (i32::MIN, i32::MAX);
        for (sz, row) in cols.iter_mut().enumerate() {
            for (sx, col) in row.iter_mut().enumerate() {
                let (lx, lz) = (sx as i32 - M as i32, sz as i32 - M as i32);
                let height = relief.rock.top((sx, sz));
                col.height = height;
                self.set_surface_biome(col, pos.x * CHUNK_SIZE_I + lx, pos.y * CHUNK_SIZE_I + lz);
                if (0..CHUNK_SIZE_I).contains(&lx) && (0..CHUNK_SIZE_I).contains(&lz) {
                    max_h = max_h.max(height);
                    min_h = min_h.min(height);
                }
            }
        }
        *out_max = max_h;
        *out_min = min_h;
    }

    /// Generation 2's column: the topmost solid block of the density field.
    pub(super) fn column_v2(&self, x: i32, z: i32) -> Column {
        let columns = self.chunk_columns(IVec2::new(x.div_euclid(CHUNK_SIZE_I), z.div_euclid(CHUNK_SIZE_I)));
        *columns.at(x.rem_euclid(CHUNK_SIZE_I) as usize, z.rem_euclid(CHUNK_SIZE_I) as usize)
    }

    /// The block generation 2 puts at a solid block: surface rules on
    /// every face open to the air above, filler below it, stone deeper
    /// down, and stone (or sandstone, which doesn't fall) under overhangs.
    /// `up` is how far the open air above is (1: right above), and
    /// `open_below` whether the block below is open.
    #[allow(clippy::too_many_arguments)]
    fn solid_block(
        &self,
        relief: &Relief,
        col: Column,
        (lx, lz): (i32, i32),
        p: IVec3,
        up: u32,
        open_below: bool,
    ) -> Block {
        let (wx, wy, wz) = (p.x, p.y, p.z);
        let rock = || {
            if wy < 0 || (wy < 8 && hash_f(wx, wy, wz, self.seed ^ 0xDEE) < (8 - wy) as f32 / 8.0) {
                Block::DEEPSLATE
            } else {
                Block::STONE
            }
        };
        // Below both the surface mask and the lowest badlands stratum
        // every biome leaves the same rock. Skip the block zoom there.
        if up > MASK_BELOW as u32 && wy < SEA_LEVEL - 6 {
            return rock();
        }
        let col =
            if let Some(source) = self.biome_source { Column { biome: source.block(self, p), ..col } } else { col };
        let b = if up > MASK_BELOW as u32 {
            if col.biome.is_badlands() && wy >= SEA_LEVEL - 6 { self.stratum(wy) } else { rock() }
        } else {
            // The face this block lies under, as a column of that height.
            let face = Column { height: wy + up as i32 - 1, ..col };
            if up > 1 && self.sea_floor.is_some() && sea_floor::under_sea(face.height) {
                let steep = matches!(col.biome, Biome::SnowySlopes | Biome::FrozenPeaks)
                    && relief.steepness(lx, face.height, lz) >= 4;
                self.sea_floor(col.biome, face.height, up as i32 - 1, (wx, wz), steep).unwrap_or_else(rock)
            } else if up as i32 - 1 > Self::soil_depth(face) {
                if col.biome.is_badlands() && wy >= SEA_LEVEL - 6 { self.stratum(wy) } else { rock() }
            } else if up == 1 {
                let steep_rule = col.biome.is_mountain() || col.biome.is_peak() || col.biome == Biome::StonyShore;
                let steep = if steep_rule { relief.steepness(lx, wy, lz) } else { 0 };
                self.surface_block(face, wx, wz, steep)
            } else if self.powder_snow_at(col.biome, wx, wz, true)
                && face.height >= SEA_LEVEL
                && (col.biome == Biome::Grove || relief.steepness(lx, face.height, lz) < 4)
            {
                // Generation 8 (v1.1 Track 2): `powder_snow_under_surface`,
                // not under water, and on snowy slopes not on a steep face
                // (`steep` comes first in its rule).
                super::super::scaffolding::POWDER_SNOW
            } else {
                self.filler_block(face, wy)
            }
        };
        if !open_below {
            return b;
        }
        match b {
            Block::SAND => Block::SANDSTONE,
            Block::RED_SAND => crate::world::stone_blocks::RED_SANDSTONE,
            Block::GRASS | Block::SNOWY_GRASS | Block::DIRT | Block::GRAVEL => rock(),
            b if b == ob::PODZOL || b == ob::COARSE_DIRT || b == ob::MYCELIUM || b == ob::MUD => rock(),
            b if b == ob::PALE_MOSS_BLOCK => rock(),
            // A generation 3 swamp pool never hangs over open air.
            Block::WATER => rock(),
            b => b,
        }
    }

    /// The block generation 2 puts on top of column `(lx, lz)` of `columns`.
    /// `(wx, wz)` is the column's world position.
    pub(super) fn top_block_v2(&self, columns: &ChunkColumns, lx: usize, lz: usize, wx: i32, wz: i32) -> Block {
        let relief = columns.relief.as_deref().expect("generation 2 columns");
        let col = *columns.at(lx, lz);
        let (lx, lz) = (lx as i32, lz as i32);
        let open_below = !relief.solid(lx, col.height - 1, lz);
        self.solid_block(relief, col, (lx, lz), IVec3::new(wx, col.height, wz), 1, open_below)
    }

    /// The block on top of world column `(x, z)` (for trees decided
    /// outside their chunk).
    pub(in crate::world) fn top_block_at_v2(&self, x: i32, z: i32) -> Block {
        if let Some(flat) = &self.flat {
            return flat.ground_block();
        }
        let columns = self.terrain_columns(IVec2::new(x.div_euclid(CHUNK_SIZE_I), z.div_euclid(CHUNK_SIZE_I)));
        self.top_block_v2(&columns, x.rem_euclid(CHUNK_SIZE_I) as usize, z.rem_euclid(CHUNK_SIZE_I) as usize, x, z)
    }

    /// Generation 2's [`Generator::fill`]: rock, soil and surfaces from the
    /// density field, and the sea in every open block below sea level.
    /// Returns the solid masks the caves use.
    pub(super) fn fill_v2(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3, columns: &ChunkColumns) -> Masks {
        let relief = columns.relief.as_deref().expect("generation 2 columns");
        let y0 = base.y - MASK_BELOW;
        let mut masks: Masks = Box::new([0; CHUNK_SIZE * CHUNK_SIZE]);
        for z in 0..CHUNK_SIZE {
            for x in 0..CHUNK_SIZE {
                let mask = relief.mask(x as i32, z as i32, y0);
                masks[x + z * CHUNK_SIZE] = mask;
                let col = *columns.at(x, z);
                let (wx, wz) = (base.x + x as i32, base.z + z as i32);
                for y in 0..CHUNK_SIZE {
                    let bit = MASK_BELOW as u32 + y as u32;
                    let p = IVec3::new(wx, base.y + y as i32, wz);
                    let b = if mask >> bit & 1 == 0 {
                        if p.y >= SEA_LEVEL {
                            continue;
                        }
                        if p.y == SEA_LEVEL - 1 && col.frozen && self.ice_sheet(wx, wz, col.biome) {
                            Block::ICE
                        } else {
                            Block::WATER
                        }
                    } else if self.bedrock_at(p) {
                        Block::BEDROCK
                    } else {
                        let open_below = mask >> (bit - 1) & 1 == 0;
                        self.solid_block(relief, col, (x as i32, z as i32), p, open_above(mask, bit), open_below)
                    };
                    blocks[index(x, y, z)] = b;
                }
            }
        }
        masks
    }

    /// Whether caves may open the solid block at mask bit `bit`, and how
    /// deep under its own surface it is: not in thin rock over open air
    /// (overhangs and arches), not above `ceiling` (see
    /// [`Relief::cave_ceiling`]) and not right under the sea or a river.
    #[inline]
    fn cave_depth_v2(mask: u64, bit: u32, wy: i32, ceiling: f32) -> Option<i32> {
        let up = open_above(mask, bit);
        if open_below(mask, bit) <= SLAB || wy as f32 > ceiling || (up <= 2 && wy + up as i32 <= SEA_LEVEL) {
            return None;
        }
        Some(up.min(MASK_BELOW as u32 + 1) as i32 - 1)
    }

    /// The surface height generation 2's aquifers flood against: the
    /// lowest the column's surface can reach, from climate alone, so it is
    /// the same whichever chunk asks.
    fn aquifer_surface_v2(&self, x: i32, z: i32) -> i32 {
        let climate = self.climate.sample(x, z);
        let h = self.climate.height(&climate, x, z);
        let relief = self.column_relief(&climate, h, super::super::biome::pick(&climate));
        // Amplified land reaches a quarter as far down as up. Java's
        // `preliminary_surface_level` lies `1.09375 * 32 / factor` blocks
        // under the climate's height, which is this to a tenth.
        (h - if self.climate.is_amplified() { relief * 0.25 } else { relief }) as i32
    }

    /// The aquifer cell `cell` of generation 2 on, worked out once. It is the
    /// same whichever chunk asks.
    fn aquifer_cell_v2(&self, cell: IVec3) -> AquiferCell {
        self.aquifer_cells.get(cell, || {
            let excluded = |centre: IVec3, top: i32| {
                super::super::deep_dark::aquifer_excluded(&self.climate.sample(centre.x, centre.z), top, centre.y)
            };
            let excluded: Option<&dyn Fn(IVec3, i32) -> bool> =
                (self.generation >= Generation::V7).then_some(&excluded);
            self.caves.aquifer_cell(cell, |x, z| self.aquifer_surface_v2(x, z), excluded)
        })
    }

    /// Generation 2's [`Generator::carve`]: noise caves, ravines and
    /// aquifers in the solid parts of the density field. Depth is measured
    /// from the nearest open air above, so caverns stay sealed under
    /// overhangs too; aquifer water never opens onto dry air beside it.
    pub(super) fn carve_v2(
        &self,
        blocks: &mut [Block; CHUNK_VOLUME],
        base: IVec3,
        columns: &ChunkColumns,
        masks: &Masks,
    ) {
        let relief = columns.relief.as_deref().expect("generation 2 columns");
        let caves = self.caves.chunk(base.div_euclid(IVec3::splat(CHUNK_SIZE_I)));
        let mut aquifers = AquiferCells::default();
        let mut aquifer = |p: IVec3| aquifers.fill(p, |cell| self.aquifer_cell_v2(cell));
        let y0 = base.y - MASK_BELOW;
        // Open, dry air beside a block (fluids must not spill into it).
        let dry_air = |x: i32, y: i32, z: i32| {
            if y < SEA_LEVEL {
                return false;
            }
            if (0..CHUNK_SIZE_I).contains(&x) && (0..CHUNK_SIZE_I).contains(&z) {
                masks[x as usize + z as usize * CHUNK_SIZE] >> (y - y0) & 1 == 0
            } else {
                !relief.solid(x, y, z)
            }
        };
        for z in 0..CHUNK_SIZE {
            for x in 0..CHUNK_SIZE {
                let col = columns.at(x, z);
                let limit = (col.height - base.y).min(CHUNK_SIZE_I - 1);
                if limit < 0 {
                    continue;
                }
                let mask = masks[x + z * CHUNK_SIZE];
                // The solid blocks up to the surface that a cave, a ravine
                // or a deep structure may open.
                let mut left = (mask >> MASK_BELOW) as u32 & u32::MAX >> (CHUNK_SIZE_I - 1 - limit);
                if relief.adaptation.is_none() {
                    left &= caves.may_cut(x, z);
                }
                if left == 0 {
                    continue;
                }
                let profile = Caves::profile(&caves.field, x, z);
                let ceiling = relief.cave_ceiling(x as i32, z as i32);
                while left != 0 {
                    let y = left.trailing_zeros() as usize;
                    left &= left - 1;
                    let bit = MASK_BELOW as u32 + y as u32;
                    let wy = base.y + y as i32;
                    let i = index(x, y, z);
                    if blocks[i] == Block::BEDROCK {
                        continue;
                    }
                    // R8c (generation 7): rock a deep structure's beard
                    // opens is carved whatever the caves say.
                    let opened = relief.adaptation.as_ref().is_some_and(|a| a.open(x as i32, wy, z as i32));
                    if !opened {
                        if relief.adaptation.as_ref().is_some_and(|a| a.support(x as i32, wy, z as i32)) {
                            continue;
                        }
                        let Some(depth) = Self::cave_depth_v2(mask, bit, wy, ceiling) else { continue };
                        let ravine = caves.ravine(i) && wy > super::super::caves::CARVE_FLOOR;
                        if !ravine && !Caves::carved(&profile, y, wy, depth) {
                            continue;
                        }
                    }
                    let p = IVec3::new(base.x + x as i32, wy, base.z + z as i32);
                    let Some(fill) = aquifer(p) else { continue };
                    // Fluid stays in: not over a dry aquifer (where the cell
                    // window shifts, the aquifer can switch without a
                    // barrier) and not beside open dry air.
                    let (lx, lz) = (x as i32, z as i32);
                    if fill != Block::AIR
                        && (aquifer(p - IVec3::Y) == Some(Block::AIR)
                            || [(1, 0), (-1, 0), (0, 1), (0, -1)]
                                .into_iter()
                                .any(|(dx, dz)| dry_air(lx + dx, wy, lz + dz)))
                    {
                        continue;
                    }
                    blocks[i] = fill;
                }
            }
        }
    }

    /// Base terrain before carvers, decorations or structures. Uses the same
    /// masks and surface rules as `fill_v2`, independent of generated chunks.
    pub(in crate::world) fn structure_column_v2(&self, x: i32, z: i32) -> super::StructureColumn {
        let columns = self.chunk_columns(IVec2::new(x.div_euclid(CHUNK_SIZE_I), z.div_euclid(CHUNK_SIZE_I)));
        let relief = columns.relief.as_deref().expect("generation 3 columns");
        let (lx, lz) = (x.rem_euclid(CHUNK_SIZE_I), z.rem_euclid(CHUNK_SIZE_I));
        let col = *columns.at(lx as usize, lz as usize);
        let mut blocks = Vec::with_capacity((WORLD_MAX_Y - WORLD_MIN_Y) as usize);
        for base_y in (WORLD_MIN_Y..WORLD_MAX_Y).step_by(CHUNK_SIZE) {
            let mask = relief.mask(lx, lz, base_y - MASK_BELOW);
            for dy in 0..CHUNK_SIZE_I {
                let y = base_y + dy;
                let bit = MASK_BELOW as u32 + dy as u32;
                let p = IVec3::new(x, y, z);
                let b = if mask >> bit & 1 == 0 {
                    if y >= SEA_LEVEL {
                        Block::AIR
                    } else if y == SEA_LEVEL - 1 && col.frozen && self.ice_sheet(x, z, col.biome) {
                        Block::ICE
                    } else {
                        Block::WATER
                    }
                } else if self.bedrock_at(p) {
                    Block::BEDROCK
                } else {
                    self.solid_block(relief, col, (lx, lz), p, open_above(mask, bit), mask >> (bit - 1) & 1 == 0)
                };
                blocks.push(b);
            }
        }
        super::StructureColumn { min_y: WORLD_MIN_Y, blocks }
    }

    /// The highest solid block of base terrain below `y` in column
    /// `(x, z)` (`WORLD_MIN_Y - 1` if none): where a woodland mansion's
    /// cobblestone foundation stops (`WoodlandMansionStructure.afterPlace`
    /// fills air and liquid down to the first other block).
    pub(in crate::world) fn solid_below(&self, x: i32, z: i32, y: i32) -> i32 {
        if let Some(flat) = &self.flat {
            return flat.solid_below(y, 1);
        }
        let columns = self.chunk_columns(IVec2::new(x.div_euclid(CHUNK_SIZE_I), z.div_euclid(CHUNK_SIZE_I)));
        let Some(relief) = columns.relief.as_deref() else {
            return columns
                .at(x.rem_euclid(CHUNK_SIZE_I) as usize, z.rem_euclid(CHUNK_SIZE_I) as usize)
                .height
                .min(y - 1);
        };
        let (lx, lz) = (x.rem_euclid(CHUNK_SIZE_I), z.rem_euclid(CHUNK_SIZE_I));
        let mut top = y - 1;
        while top >= WORLD_MIN_Y {
            let y0 = (top - 63).max(WORLD_MIN_Y);
            let mask = relief.mask(lx, lz, y0);
            for bit in (0..=top - y0).rev() {
                if mask >> bit & 1 == 1 {
                    return y0 + bit;
                }
            }
            top = y0 - 1;
        }
        WORLD_MIN_Y - 1
    }

    /// R9 (generation 7): where `WoodlandMansionStructure.afterPlace` stops
    /// filling cobblestone down from `y`: the highest block below it that is
    /// neither air nor a liquid in the generated terrain, carver caves and
    /// ravines included (Java walks the region as it stands; nothing earlier
    /// in decoration builds under a mansion here). `WORLD_MIN_Y` if none, so
    /// the fill stops above the bottom block as Java's `y > minY` does.
    pub(in crate::world) fn foundation_ground(&self, x: i32, z: i32, y: i32) -> i32 {
        if let Some(flat) = &self.flat {
            return flat.solid_below(y, 0);
        }
        let mut nodes = CaveNodes::default();
        let mut at = y - 1;
        while at > WORLD_MIN_Y {
            let p = IVec3::new(x, at, z);
            let open = match self.natural_block_v2(p, &mut nodes) {
                Block::AIR | Block::WATER | Block::LAVA => true,
                _ => nodes.ravine(&self.caves, p),
            };
            if !open {
                return at;
            }
            at -= 1;
        }
        WORLD_MIN_Y
    }

    /// Generation 2's [`Generator::natural_block`].
    pub(super) fn natural_block_v2(&self, p: IVec3, nodes: &mut CaveNodes) -> Block {
        let columns = self.terrain_columns(IVec2::new(p.x.div_euclid(CHUNK_SIZE_I), p.z.div_euclid(CHUNK_SIZE_I)));
        let relief = columns.relief.as_deref().expect("generation 2 columns");
        let (lx, lz) = (p.x.rem_euclid(CHUNK_SIZE_I), p.z.rem_euclid(CHUNK_SIZE_I));
        let y0 = p.y - MASK_BELOW;
        let mask = relief.mask(lx, lz, y0);
        let bit = MASK_BELOW as u32;
        if mask >> bit & 1 == 0 {
            return if p.y < SEA_LEVEL { Block::WATER } else { Block::AIR };
        }
        if p.y <= BOTTOM + 4 {
            return Block::BEDROCK;
        }
        let opened = relief.adaptation.as_ref().is_some_and(|a| a.open(lx, p.y, lz));
        match Self::cave_depth_v2(mask, bit, p.y, relief.cave_ceiling(lx, lz)) {
            _ if opened => {
                if p.y < LAVA_LEVEL {
                    Block::LAVA
                } else {
                    Block::AIR
                }
            }
            Some(depth)
                if !relief.adaptation.as_ref().is_some_and(|a| a.support(lx, p.y, lz))
                    && self.caves.carved_at(p, depth, nodes) =>
            {
                if p.y < LAVA_LEVEL {
                    Block::LAVA
                } else {
                    Block::AIR
                }
            }
            _ => Block::STONE,
        }
    }
}

/// Generation 7 (v1.0 second gap round R7): the Overworld's carved
/// terrain, what [`Generator::fill_v2`] and [`Generator::carve_v2`] put at
/// a block before any feature, read one block at a time anywhere. Java's
/// features read the blocks round them across chunk borders; reading this
/// instead of a neighbouring chunk keeps a chunk the same whichever
/// chunks were generated first.
pub(in crate::world) struct Carved<'a> {
    g: &'a Generator,
    /// A feature usually reads within one 32×32 column or across its
    /// border. Keep those immutable fields for the duration of the feature.
    columns: [Option<(IVec2, Arc<ChunkColumns>)>; 4],
    nodes: CaveNodes,
    aquifers: AquiferCells,
}

impl<'a> Carved<'a> {
    pub fn new(g: &'a Generator) -> Self {
        Self { g, columns: Default::default(), nodes: CaveNodes::default(), aquifers: AquiferCells::default() }
    }

    pub(super) fn generation(&self) -> Generation {
        self.g.generation
    }

    /// The columns and density field of chunk column `pos`.
    fn columns(&mut self, pos: IVec2) -> &Arc<ChunkColumns> {
        let slot = &mut self.columns[((pos.x & 1) | (pos.y & 1) << 1) as usize];
        if slot.as_ref().is_none_or(|(key, _)| *key != pos) {
            *slot = Some((pos, self.g.terrain_columns(pos)));
        }
        &slot.as_ref().expect("just filled").1
    }

    /// [`Generator::terrain_column`].
    pub fn column(&mut self, x: i32, z: i32) -> Column {
        let columns = self.columns(IVec2::new(x.div_euclid(CHUNK_SIZE_I), z.div_euclid(CHUNK_SIZE_I)));
        *columns.at(x.rem_euclid(CHUNK_SIZE_I) as usize, z.rem_euclid(CHUNK_SIZE_I) as usize)
    }

    /// The carved terrain's block at `p`.
    pub fn block(&mut self, p: IVec3) -> Block {
        let g = self.g;
        if !g.dimension.contains_y(p.y) {
            return Block::AIR;
        }
        if !g.density_terrain() {
            return g.natural_block(p, &mut FxHashMap::default(), &mut self.nodes);
        }
        let pos = IVec2::new(p.x.div_euclid(CHUNK_SIZE_I), p.z.div_euclid(CHUNK_SIZE_I));
        let slot = &mut self.columns[((pos.x & 1) | (pos.y & 1) << 1) as usize];
        let columns = match slot {
            Some((key, columns)) if *key == pos => columns,
            slot => &slot.insert((pos, g.terrain_columns(pos))).1,
        };
        let relief = columns.relief.as_deref().expect("generation 2 columns");
        let (lx, lz) = (p.x.rem_euclid(CHUNK_SIZE_I), p.z.rem_euclid(CHUNK_SIZE_I));
        let col = *columns.at(lx as usize, lz as usize);
        let mask = relief.mask(lx, lz, p.y - MASK_BELOW);
        let bit = MASK_BELOW as u32;
        if mask >> bit & 1 == 0 {
            return if p.y >= SEA_LEVEL {
                Block::AIR
            } else if p.y == SEA_LEVEL - 1 && col.frozen && g.ice_sheet(p.x, p.z, col.biome) {
                Block::ICE
            } else {
                Block::WATER
            };
        }
        if g.bedrock_at(p) {
            return Block::BEDROCK;
        }
        let b = g.solid_block(relief, col, (lx, lz), p, open_above(mask, bit), mask >> (bit - 1) & 1 == 0);
        // `carve_v2`'s tests, in its order.
        if p.y > col.height {
            return b;
        }
        // R8c: rock a deep structure's beard opens is carved.
        if !relief.adaptation.as_ref().is_some_and(|a| a.open(lx, p.y, lz)) {
            if relief.adaptation.as_ref().is_some_and(|a| a.support(lx, p.y, lz)) {
                return b;
            }
            let Some(depth) = Generator::cave_depth_v2(mask, bit, p.y, relief.cave_ceiling(lx, lz)) else {
                return b;
            };
            let ravine = p.y > super::super::caves::CARVE_FLOOR && self.nodes.ravine(&g.caves, p);
            if !ravine && !g.caves.carved_at(p, depth, &mut self.nodes) {
                return b;
            }
        }
        let mut aquifer = |p: IVec3| self.aquifers.fill(p, |cell| g.aquifer_cell_v2(cell));
        match aquifer(p) {
            None => b,
            Some(fill) => {
                // Fluid that would spill into dry air stays rock.
                let spills = fill != Block::AIR
                    && (aquifer(p - IVec3::Y) == Some(Block::AIR)
                        || (p.y >= SEA_LEVEL
                            && [(1, 0), (-1, 0), (0, 1), (0, -1)]
                                .into_iter()
                                .any(|(dx, dz)| !relief.solid(lx + dx, p.y, lz + dz))));
                if spills { b } else { fill }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v2(seed: u64) -> Generator {
        Generator::with_generation(seed, Dimension::Overworld, Generation::V2)
    }

    #[test]
    fn structure_columns_match_base_fill_including_surface_rules() {
        let g = Generator::new(42);
        for (x, z) in [(0, 0), (-33, 31), (200, -400), (1000, 1000)] {
            let col = g.structure_column_v2(x, z);
            let columns = g.chunk_columns(IVec2::new(x.div_euclid(CHUNK_SIZE_I), z.div_euclid(CHUNK_SIZE_I)));
            for cy in Dimension::Overworld.chunk_rows() {
                let mut blocks = Box::new([Block::AIR; CHUNK_VOLUME]);
                let base = IVec3::new(x.div_euclid(CHUNK_SIZE_I), cy, z.div_euclid(CHUNK_SIZE_I)) * CHUNK_SIZE_I;
                g.fill_v2(&mut blocks, base, &columns);
                for dy in 0..CHUNK_SIZE_I {
                    assert_eq!(
                        col.get(base.y + dy),
                        blocks[index(
                            x.rem_euclid(CHUNK_SIZE_I) as usize,
                            dy as usize,
                            z.rem_euclid(CHUNK_SIZE_I) as usize
                        )]
                    );
                }
            }
        }
    }

    /// v1.1 Track 2 (PLY-02c): generation 8 follows Java 26.3's grove and
    /// snowy slopes rules: the top block is powder snow exactly where the
    /// `powder_snow` noise is in 0.35..=0.6 (unless the slope's steep rule
    /// or water came first), else a snow block; below it powder snow where
    /// the noise is in 0.45..=0.58. Generation 7, which 1.0 shipped, has
    /// none, and its groves keep their old tops.
    #[test]
    fn generation_8_lays_powder_snow_in_groves_and_snowy_slopes() {
        let v8 = Generator::with_generation(42, Dimension::Overworld, Generation::V8);
        let v7 = Generator::with_generation(42, Dimension::Overworld, Generation::V7);
        for biome in [Biome::Grove, Biome::SnowySlopes] {
            let at = v8.nearest_biome(IVec2::ZERO, biome, 20_000).expect("the biome near the origin");
            let (mut columns, mut powder, mut under, mut snow) = (0, 0, 0, 0);
            for z in at.z - 48..at.z + 48 {
                for x in at.x - 48..at.x + 48 {
                    if v8.column(x, z).biome != biome {
                        continue;
                    }
                    columns += 1;
                    let col = v8.structure_column_v2(x, z);
                    let top = col.top(false);
                    let block = col.get(top);
                    let surface_range = v8.powder_snow_at(biome, x, z, false);
                    if block == crate::world::scaffolding::POWDER_SNOW {
                        powder += 1;
                        assert!(surface_range, "{biome:?} {x},{z}: powder snow outside the noise range");
                    } else if block == Block::SNOW {
                        snow += 1;
                        assert!(!surface_range, "{biome:?} {x},{z}: a snow block where powder snow goes");
                    }
                    // Java's grove rule has no steep face: no stone tops
                    // (v1.1 review).
                    assert!(biome != Biome::Grove || block != Block::STONE, "a stone grove top at {x},{z}");
                    if v8.powder_snow_at(biome, x, z, true) && block != Block::WATER {
                        under += (col.get(top - 1) == crate::world::scaffolding::POWDER_SNOW) as u32;
                    }
                    let old = v7.structure_column_v2(x, z);
                    assert!(
                        (old.min_y..=old.top(false)).all(|y| old.get(y) != crate::world::scaffolding::POWDER_SNOW),
                        "generation 7 has none at {x},{z}"
                    );
                }
            }
            assert!(columns > 500, "{biome:?}: {columns}");
            assert!(powder > 0 && under > 0 && snow > powder, "{biome:?}: {powder} powder, {under} under, {snow} snow");
            assert!(under < powder, "the deeper range is narrower");
        }
    }

    /// v1.1 Track 2: outside groves and snowy slopes, generation 8's
    /// surfaces are generation 7's block for block. Track 6's cave features
    /// over their chunk's ores (GEN-02c) change cells underground, so the
    /// comparison stops 8 blocks under each column's top.
    #[test]
    fn generation_8_matches_generation_7_elsewhere() {
        let v8 = Generator::with_generation(42, Dimension::Overworld, Generation::V8);
        let v7 = Generator::with_generation(42, Dimension::Overworld, Generation::V7);
        let mut checked = 0;
        for target in [Biome::Plains, Biome::Desert, Biome::Forest, Biome::Savanna, Biome::Swamp, Biome::JaggedPeaks] {
            let at = v8.nearest_biome(IVec2::ZERO, target, 20_000).expect("the biome near the origin");
            let c = IVec2::new(at.x.div_euclid(CHUNK_SIZE_I), at.z.div_euclid(CHUNK_SIZE_I));
            // Far enough from any grove or snowy slope that no decoration reaches.
            let clear = (-48..=48).step_by(4).all(|dz| {
                (-48..=48)
                    .step_by(4)
                    .all(|dx| !matches!(v8.column(at.x + dx, at.z + dz).biome, Biome::Grove | Biome::SnowySlopes))
            });
            if !clear {
                continue;
            }
            for cy in Dimension::Overworld.chunk_rows() {
                let p = IVec3::new(c.x, cy, c.y);
                let (a, b) = (v8.generate(p), v7.generate(p));
                for z in 0..CHUNK_SIZE {
                    for x in 0..CHUNK_SIZE {
                        let (wx, wz) = (p.x * CHUNK_SIZE_I + x as i32, p.z * CHUNK_SIZE_I + z as i32);
                        let floor = v7.structure_column_v2(wx, wz).top(false) - 8;
                        for y in 0..CHUNK_SIZE {
                            if p.y * CHUNK_SIZE_I + y as i32 >= floor {
                                assert_eq!(a.get(x, y, z), b.get(x, y, z), "{target:?} chunk {p} at {x},{y},{z}");
                            }
                        }
                    }
                }
            }
            checked += 1;
        }
        assert!(checked >= 2, "{checked} biomes compared");
    }

    /// Run on Boat with `--ignored`: grove and snowy slopes tops and logs
    /// in generations 7 and 8 around seed 42's nearest of each.
    #[test]
    #[ignore = "probe; run on Boat with --ignored --nocapture"]
    fn probe_grove_tops_and_trees() {
        for generation in [Generation::V7, Generation::V8] {
            let g = Generator::with_generation(42, Dimension::Overworld, generation);
            for biome in [Biome::Grove, Biome::SnowySlopes] {
                let at = g.nearest_biome(IVec2::ZERO, biome, 20_000).unwrap();
                let mut tops: FxHashMap<Block, u32> = FxHashMap::default();
                let mut logs = 0;
                let mut chunks = FxHashMap::default();
                for z in (at.z - 32..at.z + 32).step_by(2) {
                    for x in (at.x - 32..at.x + 32).step_by(2) {
                        if g.column(x, z).biome != biome {
                            continue;
                        }
                        let blocks = column_blocks(&g, x, z, &mut chunks);
                        logs += blocks.iter().filter(|b| b.is_log()).count();
                        if let Some(b) =
                            blocks.iter().rev().find(|b| b.is_solid() || **b == crate::world::scaffolding::POWDER_SNOW)
                        {
                            *tops.entry(*b).or_default() += 1;
                        }
                    }
                }
                let mut tops: Vec<_> = tops.into_iter().map(|(b, n)| (format!("{b:?}"), n)).collect();
                tops.sort_by_key(|t| std::cmp::Reverse(t.1));
                println!("{generation:?} {biome:?} at {at}: logs {logs}, tops {tops:?}");
            }
        }
    }

    /// A mountainous chunk column for `g`, near the origin.
    fn mountains(g: &Generator) -> IVec2 {
        let p = g
            .nearest_biome(IVec2::ZERO, Biome::JaggedPeaks, 20_000)
            .or_else(|| g.nearest_biome(IVec2::ZERO, Biome::StonyPeaks, 20_000))
            .expect("peaks");
        IVec2::new(p.x.div_euclid(CHUNK_SIZE_I), p.z.div_euclid(CHUNK_SIZE_I))
    }

    fn column_blocks(g: &Generator, x: i32, z: i32, chunks: &mut FxHashMap<IVec3, ChunkData>) -> Vec<Block> {
        let (cx, cz) = (x.div_euclid(CHUNK_SIZE_I), z.div_euclid(CHUNK_SIZE_I));
        let (lx, lz) = (x.rem_euclid(CHUNK_SIZE_I) as usize, z.rem_euclid(CHUNK_SIZE_I) as usize);
        Dimension::Overworld
            .chunk_rows()
            .flat_map(|cy| {
                let chunk = chunks.entry(IVec3::new(cx, cy, cz)).or_insert_with(|| g.generate(IVec3::new(cx, cy, cz)));
                (0..CHUNK_SIZE).map(|y| chunk.get(lx, y, lz)).collect::<Vec<_>>()
            })
            .collect()
    }

    #[test]
    fn masks_match_point_samples() {
        let g = v2(5);
        let pos = mountains(&g);
        let columns = g.chunk_columns(pos);
        let relief = columns.relief.as_deref().unwrap();
        for (lx, lz) in [(0, 0), (5, 17), (31, 31), (-1, 12), (32, -1)] {
            for y0 in (-80..320).step_by(37) {
                let mask = relief.mask(lx, lz, y0);
                for i in 0..64 {
                    assert_eq!(mask >> i & 1 == 1, relief.solid_raw(lx, y0 + i, lz), "{lx},{lz} y {}", y0 + i);
                }
            }
        }
        assert_eq!(open_above(0b0111, 0), 3);
        assert_eq!(open_below(0b1110, 3), 3);
        assert_eq!(open_below(!0, 5), 65);
    }

    /// The ring of one chunk column agrees with the neighbour's own columns.
    #[test]
    fn neighbouring_chunk_columns_agree() {
        let g = v2(5);
        let pos = mountains(&g);
        let here = g.chunk_columns(pos);
        let east = g.chunk_columns(pos + IVec2::X);
        for z in 0..CHUNK_SIZE {
            assert_eq!(here.cols[z + M][CHUNK_SIZE + M].height, east.at(0, z).height);
            assert_eq!(east.cols[z + M][0].height, here.at(CHUNK_SIZE - 1, z).height);
        }
    }

    /// Generation 2 makes overhangs: columns with open air between solid
    /// blocks above the base of the relief band, in mountains.
    #[test]
    fn mountains_overhang() {
        let g = v2(12345);
        let pos = mountains(&g);
        let mut overhangs = 0;
        for dz in -1..=1 {
            for dx in -1..=1 {
                let columns = g.chunk_columns(pos + IVec2::new(dx, dz));
                let relief = columns.relief.as_deref().unwrap();
                for z in 0..CHUNK_SIZE_I {
                    for x in 0..CHUNK_SIZE_I {
                        let h = columns.at(x as usize, z as usize).height;
                        let mut seen_air = false;
                        for y in (h - 60..h).rev() {
                            if !relief.solid(x, y, z) {
                                seen_air = true;
                            } else if seen_air && y > SEA_LEVEL {
                                overhangs += 1;
                                break;
                            }
                        }
                    }
                }
            }
        }
        assert!(overhangs > 200, "{overhangs} overhanging columns");
    }

    /// Solid density blocks (before caves) not connected to the ground,
    /// in the 5x5 chunk columns around the peaks, and the total.
    fn floating_rock(g: &Generator, carved: bool) -> (usize, usize) {
        let pos = mountains(g);
        const SIDE: usize = 5 * CHUNK_SIZE;
        let (y0, y1) = (SEA_LEVEL, CEILING + 1);
        let height = (y1 - y0) as usize;
        let mut solid = vec![false; SIDE * SIDE * height];
        let at = |x: usize, y: usize, z: usize| (y * SIDE + z) * SIDE + x;
        for cz in 0..5 {
            for cx in 0..5 {
                let c = pos + IVec2::new(cx as i32 - 2, cz as i32 - 2);
                let columns = g.chunk_columns(c);
                let relief = columns.relief.as_deref().unwrap();
                let mut chunks = FxHashMap::default();
                for z in 0..CHUNK_SIZE {
                    for x in 0..CHUNK_SIZE {
                        for y in 0..height {
                            let (wx, wz, wy) = (cx * CHUNK_SIZE + x, cz * CHUNK_SIZE + z, y0 + y as i32);
                            solid[at(wx, y, wz)] = if carved {
                                let cy = wy.div_euclid(CHUNK_SIZE_I);
                                let chunk = chunks.entry(cy).or_insert_with(|| g.generate(IVec3::new(c.x, cy, c.y)));
                                let b = chunk.get(x, wy.rem_euclid(CHUNK_SIZE_I) as usize, z);
                                b.is_opaque() && !b.is_leaves() && !b.is_log()
                            } else {
                                relief.solid(x as i32, wy, z as i32)
                            };
                        }
                    }
                }
            }
        }
        // Grounded: reached from the bottom layer or the region's sides.
        let mut grounded = vec![false; solid.len()];
        let mut queue = Vec::new();
        for z in 0..SIDE {
            for x in 0..SIDE {
                for y in 0..height {
                    let edge = y == 0 || x == 0 || z == 0 || x == SIDE - 1 || z == SIDE - 1;
                    if edge && solid[at(x, y, z)] {
                        grounded[at(x, y, z)] = true;
                        queue.push((x, y, z));
                    }
                }
            }
        }
        while let Some((x, y, z)) = queue.pop() {
            let mut visit = |x: usize, y: usize, z: usize| {
                let i = at(x, y, z);
                if solid[i] && !grounded[i] {
                    grounded[i] = true;
                    queue.push((x, y, z));
                }
            };
            if x > 0 {
                visit(x - 1, y, z)
            }
            if x + 1 < SIDE {
                visit(x + 1, y, z)
            }
            if z > 0 {
                visit(x, y, z - 1)
            }
            if z + 1 < SIDE {
                visit(x, y, z + 1)
            }
            if y > 0 {
                visit(x, y - 1, z)
            }
            if y + 1 < height {
                visit(x, y + 1, z)
            }
        }
        let total = solid.iter().filter(|&&s| s).count();
        let floating = solid.iter().zip(&grounded).filter(|&(&s, &g)| s && !g).count();
        if let Some(i) = (0..solid.len()).rev().find(|&i| solid[i] && !grounded[i]) {
            let (x, z, y) = (i % SIDE, i / SIDE % SIDE, i / (SIDE * SIDE));
            let origin = (pos - IVec2::splat(2)) * CHUNK_SIZE_I;
            println!("highest floating block: {}", IVec3::new(origin.x + x as i32, y0 + y as i32, origin.y + z as i32));
        }
        (floating, total)
    }

    /// Hardly any rock floats free of the ground in the mountains.
    #[test]
    fn little_rock_floats() {
        for seed in [12345, 42] {
            for carved in [false, true] {
                let (floating, total) = floating_rock(&v2(seed), carved);
                println!("seed {seed}, caves {carved}: {floating} of {total} solid blocks above the sea float");
                assert!(floating * 1000 < total, "seed {seed}, caves {carved}: {floating} of {total} float");
            }
        }
    }

    /// Generation 7 (R7, GEN-02a) takes out the rock that generation 2's
    /// density field leaves floating above the peaks; the ground, overhangs
    /// and caves' rock stay as they were.
    #[test]
    fn generation_7_leaves_no_rock_floating_over_the_peaks() {
        for seed in [12345, 42] {
            let g = Generator::with_generation(seed, Dimension::Overworld, Generation::V7);
            let (floating, total) = floating_rock(&g, false);
            let (before, _) = floating_rock(&v2(seed), false);
            println!("seed {seed}: generation 7 {floating} of {total} float, generation 2 {before}");
            assert_eq!(floating, 0, "seed {seed}: {floating} of {total} solid blocks float");
            // The same field with the floating rock left in.
            let pos = mountains(&g);
            let raw = g.raw_columns_v2(pos);
            let (raw, cut) = (raw.relief.as_deref().unwrap(), g.chunk_columns(pos));
            let cut = cut.relief.as_deref().unwrap();
            for z in 0..CHUNK_SIZE_I {
                for x in 0..CHUNK_SIZE_I {
                    for y in SEA_LEVEL..CEILING {
                        assert!(!cut.solid(x, y, z) || raw.solid(x, y, z), "only takes rock out");
                    }
                }
            }
        }
    }

    /// `column().height` is the topmost generated solid (not cave) block.
    #[test]
    fn column_heights_are_the_generated_tops() {
        let g = v2(12345);
        let pos = mountains(&g);
        let mut chunks = FxHashMap::default();
        let ground = |b: Block| {
            matches!(b, Block::STONE | Block::DEEPSLATE | Block::DIRT | Block::GRASS | Block::SNOWY_GRASS)
                || matches!(b, Block::SAND | Block::SANDSTONE | Block::GRAVEL | Block::RED_SAND | Block::SNOW)
        };
        let mut tops = 0;
        for (dx, dz) in [(3, 7), (17, 2), (30, 30), (12, 25), (0, 16), (21, 9)] {
            for (cx, cz) in [(0, 0), (1, 0), (-1, 1), (40, -3)] {
                let (x, z) = ((pos.x + cx) * CHUNK_SIZE_I + dx, (pos.y + cz) * CHUNK_SIZE_I + dz);
                let column = column_blocks(&g, x, z, &mut chunks);
                let h = g.column(x, z).height;
                let i = (h - BOTTOM) as usize;
                assert!(!column[i + 1..].iter().any(|&b| ground(b)), "{x},{z}: ground above the top {h}");
                // The top is ground unless a cave entrance opened it.
                if !matches!(column[i], Block::AIR | Block::WATER | Block::LAVA) {
                    assert!(column[i].is_opaque(), "{x},{z} top {h}: {:?}", column[i]);
                    tops += 1;
                }
            }
        }
        assert!(tops > 15, "{tops}");
    }

    /// Chunks are the same whatever order (and thread) generates them.
    #[test]
    fn chunks_do_not_depend_on_generation_order() {
        let pos = mountains(&v2(777));
        let mut cells: Vec<IVec3> = (-1..=1)
            .flat_map(|dx| (-1..=1).flat_map(move |dz| (1..8).map(move |cy| IVec3::new(pos.x + dx, cy, pos.y + dz))))
            .collect();
        let hash = |c: &ChunkData| {
            let mut h = 0xcbf2_9ce4_8422_2325u64;
            c.for_each_block(|b| h = (h ^ u64::from(b.0)).wrapping_mul(0x100_0000_01b3));
            h
        };
        let forward: Vec<u64> = {
            let g = v2(777);
            cells.iter().map(|&p| hash(&g.generate(p))).collect()
        };
        cells.reverse();
        let backward: FxHashMap<IVec3, u64> = {
            let g = Arc::new(v2(777));
            let chunks: Vec<_> = cells
                .chunks(9)
                .map(|part| {
                    let g = Arc::clone(&g);
                    let part = part.to_vec();
                    std::thread::spawn(move || part.into_iter().map(|p| (p, hash(&g.generate(p)))).collect::<Vec<_>>())
                })
                .collect();
            chunks.into_iter().flat_map(|t| t.join().unwrap()).collect()
        };
        cells.reverse();
        for (p, h) in cells.iter().zip(forward) {
            assert_eq!(backward[p], h, "chunk {p}");
        }
    }

    #[test]
    fn spawn_is_on_dry_land() {
        for seed in [7, 12345, 99] {
            let g = v2(seed);
            let s = g.find_spawn();
            let c = g.column(s.x, s.z);
            assert!(c.height >= SEA_LEVEL && !c.biome.is_watery(), "{seed}: {s} {:?}", c.biome);
            assert_eq!(s.y, c.height + 1);
        }
    }

    /// No water rests on open air, and no grass, sand or gravel hangs under
    /// an overhang.
    #[test]
    fn nothing_hangs_or_floods_into_open_air() {
        let g = v2(12345);
        let pos = mountains(&g);
        let columns = g.chunk_columns(pos);
        for cy in 1..9 {
            let base = IVec3::new(pos.x, cy, pos.y) * CHUNK_SIZE_I;
            let chunk = g.generate(IVec3::new(pos.x, cy, pos.y));
            let mut filled = ChunkData::new_dense(Block::AIR);
            g.fill_v2(&mut filled, base, &columns);
            for z in 0..CHUNK_SIZE {
                for x in 0..CHUNK_SIZE {
                    for y in 1..CHUNK_SIZE {
                        let wy = base.y + y as i32;
                        if chunk.get(x, y - 1, z) == Block::AIR {
                            assert!(chunk.get(x, y, z) != Block::WATER, "water over air at {x},{wy},{z}");
                        }
                        let (above, below) = (filled[index(x, y, z)], filled[index(x, y - 1, z)]);
                        if below == Block::AIR {
                            let loose = matches!(above, Block::SAND | Block::GRAVEL | Block::RED_SAND | Block::GRASS);
                            assert!(!loose, "{above:?} over air at {x},{wy},{z}");
                        }
                    }
                }
            }
        }
    }

    /// Prints where the nearest peaks are and how much of them overhangs,
    /// for screenshots and tuning (run with `--ignored --nocapture`).
    #[test]
    #[ignore]
    fn print_mountains() {
        for seed in [12345, 42] {
            let g = v2(seed);
            let pos = mountains(&g);
            let (mut best, mut best_at, mut columns_over, mut total) = (0, IVec3::ZERO, 0, 0);
            for dz in -2..=2 {
                for dx in -2..=2 {
                    let columns = g.chunk_columns(pos + IVec2::new(dx, dz));
                    let relief = columns.relief.as_deref().unwrap();
                    let mut here = 0;
                    for z in 0..CHUNK_SIZE_I {
                        for x in 0..CHUNK_SIZE_I {
                            let h = columns.at(x as usize, z as usize).height;
                            total += 1;
                            let mut gaps = 0;
                            let mut last = true;
                            for y in (h - 80..=h).rev() {
                                let s = relief.solid(x, y, z);
                                gaps += (s && !last) as i32;
                                last = s;
                            }
                            columns_over += (gaps > 0) as i32;
                            here += gaps;
                        }
                    }
                    if here > best {
                        best = here;
                        let c = pos + IVec2::new(dx, dz);
                        best_at = IVec3::new(c.x * 32 + 16, columns.at(16, 16).height, c.y * 32 + 16);
                    }
                }
            }
            println!(
                "seed {seed}: peaks chunk {pos}, {columns_over} of {total} columns overhang; most at {best_at} ({best})"
            );
        }
    }

    /// Prints places to look at generation 2 (run with `--ignored --nocapture`).
    #[test]
    #[ignore]
    fn print_places() {
        let g = v2(12345);
        for biome in [
            Biome::Badlands,
            Biome::ErodedBadlands,
            Biome::WindsweptHills,
            Biome::River,
            Biome::Beach,
            Biome::Plains,
            Biome::StonyShore,
        ] {
            if let Some(p) = g.nearest_biome(IVec2::ZERO, biome, 20_000) {
                println!("place {biome:?}: {p}");
            }
        }
    }

    /// Prints generation 1 and 2 chunk generation speed in mountains and
    /// around the origin (run with `--ignored --nocapture`).
    #[test]
    #[ignore]
    fn print_generation_speed() {
        for (name, centre) in [("origin", IVec2::ZERO), ("mountains", mountains(&v2(12345)))] {
            for generation in [Generation::V1, Generation::V2] {
                let g = Generator::with_generation(12345, Dimension::Overworld, generation);
                let t = std::time::Instant::now();
                let mut n = 0;
                for dz in -3..=3 {
                    for dx in -3..=3 {
                        for cy in Dimension::Overworld.chunk_rows() {
                            std::hint::black_box(g.generate(IVec3::new(centre.x + dx, cy, centre.y + dz)));
                            n += 1;
                        }
                    }
                }
                let ms = t.elapsed().as_secs_f64() * 1e3;
                println!("{name} {generation:?}: {n} chunks in {ms:.1} ms, {:.3} ms/chunk", ms / n as f64);
            }
        }
    }
}
