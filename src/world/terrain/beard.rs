//! Generation 3 surface-structure density adaptation.
//!
//! Shape follows Java 26.3 `Beardifier`: rigid boxes, paired junctions,
//! 0.8/0.4 weights and the [-12, 11] kernel. The native field measures
//! distance in blocks, so it is normalized before addition (see the record).
//! Structure discovery reads *base* columns only: never generated neighbours
//! or these adapted masks. Layout caches are bounded per placement region.
use super::*;
use crate::world::{
    jigsaw::{self, Placed, Projection},
    structure::Bounds,
};
use std::sync::OnceLock;

const HEIGHT: usize = (crate::world::chunk::WORLD_MAX_Y - BOTTOM) as usize;
const WORDS: usize = HEIGHT / 64;
#[derive(Clone)]
pub(super) struct Adaptation {
    /// Positive beard density protects the supporting soil from later carvers.
    support: Box<[[u64; WORDS]]>,
    vegetation: Box<[bool]>,
    heights: Box<[i32]>,
    /// R8c (generation 7): rock of the base field that a deep structure's
    /// `beard_box` turns to open space. It stays in [`Relief::rock`], so heights and
    /// surfaces don't move; the carver opens it as it opens a cave (the
    /// aquifer decides what fills it), as Java's negative final density does.
    open: Option<Box<[[u64; WORDS]]>>,
}
impl Adaptation {
    /// R8c: whether the deep beard opens the base rock at this block.
    pub fn open(&self, lx: i32, y: i32, lz: i32) -> bool {
        (BOTTOM..BOTTOM + HEIGHT as i32).contains(&y) && self.open.as_ref().is_some_and(|o| Self::bit(o, lx, y, lz))
    }
    pub fn steepness(&self, lx: i32, lz: i32) -> i32 {
        let h = |x: i32, z: i32| self.heights[(z + 1) as usize * W + (x + 1) as usize];
        (h(lx + 1, lz) - h(lx - 1, lz)).abs().max((h(lx, lz + 1) - h(lx, lz - 1)).abs())
    }
    pub fn vegetation(&self, lx: i32, lz: i32) -> bool {
        self.vegetation[(lz + 1) as usize * W + (lx + 1) as usize]
    }
    pub fn support(&self, lx: i32, y: i32, lz: i32) -> bool {
        (BOTTOM..BOTTOM + HEIGHT as i32).contains(&y) && Self::bit(&self.support, lx, y, lz)
    }
    fn bit(bits: &[[u64; WORDS]], lx: i32, y: i32, lz: i32) -> bool {
        let i = (y - BOTTOM) as usize;
        bits[(lz + 1) as usize * W + (lx + 1) as usize][i / 64] >> (i % 64) & 1 != 0
    }
}
#[derive(Clone, Copy)]
enum Mode {
    Thin,
    Junction,
    /// R9: `TerrainAdjustment.BURY` (trail ruins, generation 7).
    Bury,
    /// R8c: `TerrainAdjustment.BEARD_BOX` (ancient cities, generation 7).
    Box,
    /// R8c: `TerrainAdjustment.ENCAPSULATE` (trial chambers, generation 7).
    Encapsulate,
    /// R8c: a junction of a `beard_box` or `encapsulate` structure.
    DeepJunction,
}
impl Mode {
    /// The modes of structures deep underground (R8c), which act on the
    /// whole density, caves included, rather than on the surface.
    fn deep(self) -> bool {
        matches!(self, Mode::Box | Mode::Encapsulate | Mode::DeepJunction)
    }

    /// Junctions measure signed offsets from their source column.
    fn junction(self) -> bool {
        matches!(self, Mode::Junction | Mode::DeepJunction)
    }
}
#[derive(Clone, Copy)]
struct Term {
    bounds: Bounds,
    ground: i32,
    weight: f32,
    mode: Mode,
}
impl Term {
    fn vertical_range(&self) -> (i32, i32) {
        match self.mode {
            Mode::Thin | Mode::Junction | Mode::DeepJunction => (self.ground - 12, self.ground + 11),
            // `getBuryContribution(dx, dy / 2, dz)` is zero from 6 out, so
            // from 12 blocks above or below the ground plane.
            Mode::Bury => (self.ground - 11, self.ground + 11),
            // `BEARD_BOX`'s `dy` is zero from the ground plane to the box's
            // top and the kernel reaches 11 past either.
            Mode::Box => (self.ground - 11, self.bounds.max.y + 11),
            // `ENCAPSULATE`: halved distances, zero from 12 blocks out.
            Mode::Encapsulate => (self.bounds.min.y - 11, self.bounds.max.y + 11),
        }
    }

    /// R8c: Java's `Beardifier.sampleValueUnchecked` term for the deep
    /// modes at a block `dx`, `dz` from the box (or the junction), height `y`.
    fn deep_contribution(&self, dx: i32, y: i32, dz: i32) -> f32 {
        let to_ground = y - self.ground;
        match self.mode {
            Mode::Box => {
                let dy = (self.ground - y).max(y - self.bounds.max.y).max(0);
                java_beard(dx, dy, dz, to_ground) * 0.8
            }
            Mode::Encapsulate => {
                let dy = (self.bounds.min.y - y).max(y - self.bounds.max.y).max(0);
                bury(dx as f32 / 2.0, dy as f32 / 2.0, dz as f32 / 2.0) * 0.8
            }
            Mode::DeepJunction => java_beard(dx, to_ground, dz, to_ground) * 0.4,
            Mode::Thin | Mode::Junction | Mode::Bury => 0.0,
        }
    }
}

/// R8c: Java's `Mth.fastInvSqrt`.
fn fast_inv_sqrt(x: f64) -> f64 {
    let half = 0.5 * x;
    let i = 6_910_469_410_427_058_090_i64 - (x.to_bits() as i64 >> 1);
    let x = f64::from_bits(i as u64);
    x * (1.5 - half * x * x)
}

/// R8c: Java's `Beardifier.getBeardContribution(dx, dy, dz, yToGround)` in
/// its float arithmetic: the kernel at `(dx, dy, dz)`, signed by the height
/// to the ground plane.
fn java_beard(dx: i32, dy: i32, dz: i32, to_ground: i32) -> f32 {
    if !(-12..12).contains(&dx) || !(-12..12).contains(&dy) || !(-12..12).contains(&dz) {
        return 0.0;
    }
    let dyo = to_ground as f32 + 0.5;
    let d2 = dx as f32 * dx as f32 + dyo * dyo + dz as f32 * dz as f32;
    let value = -dyo * fast_inv_sqrt((d2 / 2.0) as f64) as f32 / 2.0;
    let k = (-((dx * dx + dz * dz) as f64 + (dy as f64 + 0.5).powi(2)) / 16.0).exp() as f32;
    value * k
}
/// R9: Java's `Beardifier.getBuryContribution` (floats, as Java's): one at
/// the point, falling to zero six blocks out.
fn bury(dx: f32, dy: f32, dz: f32) -> f32 {
    let d2 = dx * dx + dy * dy + dz * dz;
    if d2 >= 36.0 { 0.0 } else { 1.0 - d2.sqrt() / 6.0 }
}

fn distance(v: i32, lo: i32, hi: i32) -> i32 {
    (lo - v).max(v - hi).max(0)
}

/// Precomputed full beard contribution: exact inverse sqrt rather than Java's
/// fast inverse sqrt; the Gaussian uses f64 then rounds to f32 as Java does.
fn kernel(x: i32, y: i32, z: i32) -> f32 {
    if !(-12..12).contains(&x) || !(-12..12).contains(&y) || !(-12..12).contains(&z) {
        return 0.0;
    }
    static KERNEL: OnceLock<Box<[f32]>> = OnceLock::new();
    let k = KERNEL.get_or_init(|| {
        let mut k = vec![0.0; 24 * 24 * 24];
        for z in -12i32..12 {
            for x in -12i32..12 {
                for y in -12i32..12 {
                    let dy = y as f64 + 0.5;
                    let r2 = (x * x + z * z) as f64 + dy * dy;
                    let gaussian = (-r2 / 16.0).exp() as f32;
                    let sign = -(dy as f32) * (1.0 / (r2 / 2.0).sqrt()) as f32 / 2.0;
                    k[((z + 12) * 24 * 24 + (x + 12) * 24 + y + 12) as usize] = sign * gaussian;
                }
            }
        }
        k.into_boxed_slice()
    });
    k[((z + 12) * 24 * 24 + (x + 12) * 24 + y + 12) as usize]
}
/// Java `beard_thin` from one rigid box whose ground plane is `ground` (its
/// minimum y plus the piece's ground-level delta): 0.8 times the kernel at
/// the horizontal distance to the box and the signed height above the
/// plane. Zero beyond the kernel's [-12, 11] support. Nether fossils use it.
pub(in crate::world) fn beard_thin(bounds: Bounds, ground: i32, p: IVec3) -> f32 {
    let dx = distance(p.x, bounds.min.x, bounds.max.x);
    let dz = distance(p.z, bounds.min.z, bounds.max.z);
    0.8 * kernel(dx, p.y - ground, dz)
}

/// Whether column `(x, z)` is within [`beard_thin`]'s horizontal reach of `bounds`.
pub(in crate::world) fn beard_reaches(bounds: Bounds, x: i32, z: i32) -> bool {
    distance(x, bounds.min.x, bounds.max.x) < 12 && distance(z, bounds.min.z, bounds.max.z) < 12
}

fn add(terms: &mut Vec<Term>, lib: &jigsaw::Library, pieces: &[Placed], base: IVec3, mode: Mode) {
    let near = |b: Bounds| {
        b.max.x + 12 >= base.x - 1
            && b.min.x - 12 <= base.x + CHUNK_SIZE_I
            && b.max.z + 12 >= base.z - 1
            && b.min.z - 12 <= base.z + CHUNK_SIZE_I
    };
    for p in pieces {
        if lib.templates[p.template as usize].projection == Projection::Rigid && near(p.bounds) {
            terms.push(Term { bounds: p.bounds, ground: p.ground_y, weight: 0.8, mode });
        }
        if let Some(js) = p.junctions {
            for at in js {
                let bounds = Bounds { min: at, max: at };
                if near(bounds) {
                    terms.push(Term { bounds, ground: at.y, weight: 0.4, mode: Mode::Junction });
                }
            }
        }
    }
}
/// R8c: the rigid pieces and junctions of a deep structure (generation 7)
/// near the chunk at `base`. `lift` is what Java's ground level delta adds
/// to the catalogue's: its pieces stand on their box's floor course
/// (delta 0) where Java's ground plane is one block up (delta 1).
fn add_deep(terms: &mut Vec<Term>, lib: &jigsaw::Library, pieces: &[Placed], base: IVec3, mode: Mode, lift: i32) {
    let near = |b: Bounds| {
        b.max.x + 12 >= base.x - 1
            && b.min.x - 12 <= base.x + CHUNK_SIZE_I
            && b.max.z + 12 >= base.z - 1
            && b.min.z - 12 <= base.z + CHUNK_SIZE_I
    };
    for p in pieces {
        if lib.templates[p.template as usize].projection == Projection::Rigid && near(p.bounds) {
            terms.push(Term { bounds: p.bounds, ground: p.ground_y + lift, weight: 0.8, mode });
        }
        if let Some(js) = p.junctions {
            for at in js {
                let bounds = Bounds { min: at, max: at };
                if near(bounds) {
                    terms.push(Term { bounds, ground: at.y + lift, weight: 0.4, mode: Mode::DeepJunction });
                }
            }
        }
    }
}

impl Generator {
    /// Placement oracle on the *combined* finite density field. A candidate
    /// must preserve every affected rigid piece, not just fit its own raw
    /// height envelope. Reads seed-only columns and never adapted caches.
    pub(in crate::world) fn beard_fit(&self, lib: &jigsaw::Library, pieces: &[Placed], candidate: &Placed) -> bool {
        let all = pieces.iter().chain(std::iter::once(candidate));
        let mut terms = Vec::new();
        for p in all.clone() {
            if lib.templates[p.template as usize].projection == Projection::Rigid {
                terms.push(Term { bounds: p.bounds, ground: p.ground_y, weight: 0.8, mode: Mode::Thin });
            }
            if let Some(junctions) = p.junctions {
                for at in junctions {
                    terms.push(Term {
                        bounds: Bounds { min: at, max: at },
                        ground: at.y,
                        weight: 0.4,
                        mode: Mode::Junction,
                    });
                }
            }
        }
        let mut heights = FxHashMap::default();
        let mut height = |x: i32, z: i32| {
            *heights.entry((x, z)).or_insert_with(|| {
                let c = self.chunk_columns(IVec2::new(x.div_euclid(CHUNK_SIZE_I), z.div_euclid(CHUNK_SIZE_I)));
                let (lx, lz) = (x.rem_euclid(CHUNK_SIZE_I), z.rem_euclid(CHUNK_SIZE_I));
                let raw = c.at(lx as usize, lz as usize).height;
                let r = c.relief.as_ref().unwrap();
                let local: Vec<_> = terms
                    .iter()
                    .filter_map(|t| {
                        let (dx, dz) = if t.mode.junction() {
                            (x - t.bounds.min.x, z - t.bounds.min.z)
                        } else {
                            (distance(x, t.bounds.min.x, t.bounds.max.x), distance(z, t.bounds.min.z, t.bounds.max.z))
                        };
                        ((-12..12).contains(&dx) && (-12..12).contains(&dz)).then_some((t, dx, dz))
                    })
                    .collect();
                let top = local.iter().map(|(t, _, _)| t.ground - 1).max().unwrap_or(raw).max(raw).min(300);
                (BOTTOM..=top)
                    .rev()
                    .find(|&y| {
                        let beard: f32 =
                            local.iter().map(|(t, dx, dz)| t.weight * kernel(*dx, y - t.ground, *dz)).sum();
                        if beard == 0.0 {
                            r.solid(lx, y, lz)
                        } else {
                            (r.density(lx, y, lz) / 32.0).clamp(-0.25, 0.25) + beard > 0.0
                        }
                    })
                    .unwrap_or(BOTTOM)
            })
        };
        for p in all {
            if lib.templates[p.template as usize].projection != Projection::Rigid {
                continue;
            }
            let b = p.bounds;
            let n = candidate.bounds;
            let dx = (b.min.x - n.max.x).max(n.min.x - b.max.x).max(0);
            let dz = (b.min.z - n.max.z).max(n.min.z - b.max.z).max(0);
            // A directed junction can be one block outside this box;
            // signed kernel reach is 12, plus the two-block sample ring.
            if dx > 15 || dz > 15 {
                continue;
            }
            let floor = p.origin.y;
            for z in b.min.z - 1..=b.max.z + 1 {
                for x in b.min.x - 1..=b.max.x + 1 {
                    let h = height(x, z);
                    let outside = x < b.min.x || x > b.max.x || z < b.min.z || z > b.max.z;
                    if outside && (h - floor).abs() > 3 {
                        return false;
                    }
                    if !outside && self.column(x, z).height >= SEA_LEVEL - 1 && floor - 1 - h > 2 {
                        return false;
                    }
                    if (h - height(x + 1, z)).abs() > 3 || (h - height(x, z + 1)).abs() > 3 {
                        return false;
                    }
                }
            }
        }
        true
    }

    pub(super) fn terrain_vegetation(&self, x: i32, z: i32) -> bool {
        if self.generation < Generation::V3 {
            return true;
        }
        let c = self.terrain_columns(IVec2::new(x.div_euclid(CHUNK_SIZE_I), z.div_euclid(CHUNK_SIZE_I)));
        c.relief.as_ref().and_then(|r| r.adaptation.as_ref()).is_none_or(|a| {
            a.vegetation(x.rem_euclid(CHUNK_SIZE_I), z.rem_euclid(CHUNK_SIZE_I)) && self.terrain_surface_supported(x, z)
        })
    }

    /// Reject a whole tree rather than clipping its crown into raised soil.
    /// Cache at most the few horizontal columns its canopy visits. Terrain
    /// masks are seed-only; existing trees and generated neighbours are irrelevant.
    #[cfg_attr(test, inline(never))]
    pub(super) fn tree_terrain_clear(&self, ground: IVec3, blocks: &[(IVec3, Block)]) -> bool {
        if self.generation < Generation::V3 || self.shape != Dimension::Overworld {
            return true;
        }
        let mut columns = FxHashMap::default();
        !blocks.iter().any(|(p, _)| {
            if p.y <= ground.y {
                return false;
            } // intentional embedded roots
            let pos = IVec2::new(p.x.div_euclid(CHUNK_SIZE_I), p.z.div_euclid(CHUNK_SIZE_I));
            let c = columns.entry(pos).or_insert_with(|| self.terrain_columns(pos));
            c.relief.as_ref().is_some_and(|r| {
                r.adaptation.is_some() && r.solid(p.x.rem_euclid(CHUNK_SIZE_I), p.y, p.z.rem_euclid(CHUNK_SIZE_I))
            })
        })
    }

    /// Point support for cross-chunk feature origins. Density heights precede
    /// carvers: a cave/ravine entrance must not acquire a floating tree or plant.
    pub(super) fn terrain_surface_supported(&self, x: i32, z: i32) -> bool {
        if self.generation < Generation::V3 || self.shape != Dimension::Overworld {
            return true;
        }
        let c = self.terrain_columns(IVec2::new(x.div_euclid(CHUNK_SIZE_I), z.div_euclid(CHUNK_SIZE_I)));
        let Some(a) = c.relief.as_ref().and_then(|r| r.adaptation.as_ref()) else { return true };
        let (lx, lz) = (x.rem_euclid(CHUNK_SIZE_I), z.rem_euclid(CHUNK_SIZE_I));
        let y = c.at(lx as usize, lz as usize).height;
        if a.support(lx, y, lz) {
            return true;
        }
        let at = IVec3::new(x, y, z);
        let mut nodes = CaveNodes::default();
        self.natural_block_v2(at, &mut nodes).is_solid() && !nodes.ravine(&self.caves, at)
    }

    /// Actual pre-decoration terrain; placement deliberately keeps `column()`.
    pub(in crate::world) fn terrain_column(&self, x: i32, z: i32) -> Column {
        if self.generation < Generation::V3 || self.shape != Dimension::Overworld {
            return self.column(x, z);
        }
        let c = self.terrain_columns(IVec2::new(x.div_euclid(CHUNK_SIZE_I), z.div_euclid(CHUNK_SIZE_I)));
        *c.at(x.rem_euclid(CHUNK_SIZE_I) as usize, z.rem_euclid(CHUNK_SIZE_I) as usize)
    }
    pub(super) fn terrain_columns(&self, pos: IVec2) -> Arc<ChunkColumns> {
        // Nothing raises or digs a flat world's land for its structures.
        if self.generation < Generation::V3 || self.shape != Dimension::Overworld || self.flat.is_some() {
            return self.chunk_columns(pos);
        }
        self.adapted_columns.get(pos, || self.build_adapted_columns(pos))
    }

    /// Structure placement here may read base fields (`chunk_columns`) but
    /// never adapted ones: the shared cache would make that build wait for
    /// itself.
    fn build_adapted_columns(&self, pos: IVec2) -> Arc<ChunkColumns> {
        let base = IVec3::new(pos.x * CHUNK_SIZE_I, 0, pos.y * CHUNK_SIZE_I);
        let mut terms = Vec::new();
        self.villages.terrain_pieces(self, base, |lib, p| add(&mut terms, lib, p, base, Mode::Thin));
        self.temples.terrain_pieces(self, base, |p| add(&mut terms, jigsaw::outposts(), p, base, Mode::Thin));
        // v0.16 Track D: abandoned camps (`beard_thin`), from generation 5
        // (generation 12's from its full catalogue).
        let camps = crate::world::temples::camp_templates::library(self);
        self.temples.camp_terrain_pieces(self, base, |p| add(&mut terms, camps, p, base, Mode::Thin));
        // R9: trail ruins (`bury`), generation 7 only.
        self.trail_ruins.terrain_pieces(self, base, |p| add(&mut terms, jigsaw::trail_ruins(), p, base, Mode::Bury));
        // v1.14 Track 15: the fossils of a world that is a soul sand valley.
        for bounds in self.foreign_beards(base) {
            terms.push(Term { bounds, ground: bounds.min.y, weight: 0.8, mode: Mode::Thin });
        }
        // R8c: ancient cities (`beard_box`) and trial chambers
        // (`encapsulate`), generation 7 only.
        self.ancient_cities.terrain_pieces(self, base, |lib, p| add_deep(&mut terms, lib, p, base, Mode::Box, 1));
        self.trial_chambers
            .terrain_pieces(self, base, |lib, p| add_deep(&mut terms, lib, p, base, Mode::Encapsulate, 1));
        if terms.is_empty() {
            self.chunk_columns(pos)
        } else {
            // Placement has already sampled these seed-only columns. Copy
            // the cached field instead of sampling its noise a second time.
            let mut c = self.chunk_columns(pos).as_ref().clone();
            let r = c.relief.as_mut().unwrap();
            let mut solid = vec![[0u64; WORDS]; W * W];
            let mut support = vec![[0u64; WORDS]; W * W].into_boxed_slice();
            let mut open = terms.iter().any(|t| t.mode.deep()).then(|| vec![[0u64; WORDS]; W * W].into_boxed_slice());
            for (sz, row) in c.cols.iter_mut().enumerate() {
                for (sx, col) in row.iter_mut().enumerate() {
                    let (lx, lz) = (sx as i32 - 1, sz as i32 - 1);
                    let (wx, wz) = (base.x + lx, base.z + lz);
                    let local: Vec<_> = terms
                        .iter()
                        .filter_map(|t| {
                            let (dx, dz) = if t.mode.junction() {
                                (wx - t.bounds.min.x, wz - t.bounds.min.z)
                            } else {
                                (
                                    distance(wx, t.bounds.min.x, t.bounds.max.x),
                                    distance(wz, t.bounds.min.z, t.bounds.max.z),
                                )
                            };
                            ((-12..12).contains(&dx) && (-12..12).contains(&dz)).then_some((t, dx, dz))
                        })
                        .collect();
                    let slot = sz * W + sx;
                    for (word, mask) in solid[slot].iter_mut().enumerate() {
                        *mask = r.mask(lx, lz, BOTTOM + word as i32 * 64);
                    }
                    let deep = local.iter().any(|(t, _, _)| t.mode.deep());
                    if let (Some(lo), Some(hi)) = (
                        local.iter().map(|(t, _, _)| t.vertical_range().0).min(),
                        local.iter().map(|(t, _, _)| t.vertical_range().1).max(),
                    ) {
                        for y in lo.max(BOTTOM + 6)..=hi.min(r.ceiling) {
                            let beard: f32 = local
                                .iter()
                                .map(|(t, dx, dz)| match t.mode {
                                    Mode::Thin | Mode::Junction => t.weight * kernel(*dx, y - t.ground, *dz),
                                    // `BURY`: `dy` is the height above the
                                    // ground plane, halved.
                                    Mode::Bury => bury(*dx as f32, (y - t.ground) as f32 / 2.0, *dz as f32),
                                    Mode::Box | Mode::Encapsulate | Mode::DeepJunction => {
                                        t.deep_contribution(*dx, y, *dz)
                                    }
                                })
                                .sum();
                            if beard == 0.0 {
                                continue;
                            }
                            // FE-01: native distances become bounded density before
                            // adding Java's kernel; unchanged signs outside its reach.
                            let b = (r.density(lx, y, lz) / 32.0).clamp(-0.25, 0.25) + beard > 0.0;
                            let i = (y - BOTTOM) as usize;
                            let bit = 1 << (i % 64);
                            if deep {
                                // R8c: Java adds the beard to the final
                                // density, caves included. Rock it opens
                                // is carved like a cave; open field it
                                // fills becomes rock; a cave (the native
                                // floor, -0.25) stays filled where the
                                // beard lifts it above zero.
                                let was = solid[slot][i / 64] & bit != 0;
                                if b && !was {
                                    solid[slot][i / 64] |= bit;
                                } else if !b
                                    && was
                                    && let Some(open) = open.as_mut()
                                {
                                    open[slot][i / 64] |= bit;
                                }
                                support[slot][i / 64] |= ((beard > 0.25) as u64) << (i % 64);
                            } else {
                                solid[slot][i / 64] = (solid[slot][i / 64] & !bit) | ((b as u64) << (i % 64));
                                support[slot][i / 64] |= ((beard > 0.0) as u64) << (i % 64);
                            }
                        }
                    }
                    let height = (0..WORDS)
                        .rev()
                        .find_map(|i| {
                            (solid[slot][i] != 0)
                                .then(|| BOTTOM + i as i32 * 64 + 63 - solid[slot][i].leading_zeros() as i32)
                        })
                        .unwrap_or(BOTTOM);
                    col.height = height;
                    self.set_surface_biome(col, wx, wz);
                }
            }
            let vegetation = (0..W * W)
                .map(|i| {
                    let (wx, wz) = (base.x + i as i32 % W as i32 - 1, base.z + i as i32 / W as i32 - 1);
                    !terms.iter().any(|t| {
                        matches!(t.mode, Mode::Thin)
                            && t.weight == 0.8
                            && distance(wx, t.bounds.min.x, t.bounds.max.x) <= TREE_REACH
                            && distance(wz, t.bounds.min.z, t.bounds.max.z) <= TREE_REACH
                    })
                })
                .collect::<Vec<_>>()
                .into_boxed_slice();
            let heights =
                c.cols.iter().flat_map(|row| row.iter().map(|c| c.height)).collect::<Vec<_>>().into_boxed_slice();
            r.rock = super::density::Rock::new(BOTTOM, WORDS, solid.into_iter().flatten().collect());
            r.adaptation = Some(Adaptation { support, vegetation, heights, open });
            c.max_h = c.cols[1..W - 1].iter().flat_map(|row| row[1..W - 1].iter()).map(|c| c.height).max().unwrap();
            c.min_h = c.cols[1..W - 1].iter().flat_map(|row| row[1..W - 1].iter()).map(|c| c.height).min().unwrap();
            Arc::new(c)
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::world::temples::Kind;

    #[test]
    fn benchmark_origin_has_no_surface_beard() {
        let g = Generator::new(12345);
        for z in -2..=2 {
            for x in -2..=2 {
                assert!(g.terrain_columns(IVec2::new(x, z)).relief.as_ref().unwrap().adaptation.is_none());
            }
        }
    }

    #[test]
    fn tree_canopies_do_not_clip_into_blended_slopes() {
        let g = Generator::new(42);
        let at = g.villages.nearest(&g, IVec3::ZERO).unwrap();
        let mut slope = None;
        'find: for z in at.z - 48..=at.z + 48 {
            for x in at.x - 48..=at.x + 48 {
                let low = g.terrain_column(x, z).height;
                let high = g.terrain_column(x + 1, z).height;
                if high <= low || high - low > TREE_TOP {
                    continue;
                }
                let c = g.terrain_columns(IVec2::new((x + 1).div_euclid(CHUNK_SIZE_I), z.div_euclid(CHUNK_SIZE_I)));
                if c.relief.as_ref().unwrap().adaptation.is_some() {
                    slope = Some((IVec3::new(x, low, z), IVec3::new(x + 1, high, z)));
                    break 'find;
                }
            }
        }
        let (ground, blocked) = slope.expect("a blended slope");
        assert!(!g.tree_terrain_clear(ground, &[(blocked, Block::LEAVES)]));
        assert!(g.tree_terrain_clear(ground, &[(blocked + IVec3::Y * (TREE_TOP + 1), Block::LEAVES)]));
    }

    #[test]
    fn blended_surfaces_and_small_plants_keep_their_top_rules() {
        use crate::world::village::{SPACING, Style};
        for (seed, style) in [(7, Style::Desert), (42, Style::Taiga)] {
            let g = Generator::new(seed);
            let at = g.villages.locate_style(&g, IVec3::ZERO, style, 24).unwrap();
            let r = IVec2::new(at.x, at.z).div_euclid(IVec2::splat(16 * SPACING));
            let v = g.villages.get(&g, r).unwrap();
            let mut chunks = FxHashMap::default();
            let mut block = |x: i32, y: i32, z: i32| {
                let at = IVec3::new(x, y, z);
                let c = at.div_euclid(IVec3::splat(CHUNK_SIZE_I));
                let l = at.rem_euclid(IVec3::splat(CHUNK_SIZE_I));
                chunks.entry(c).or_insert_with(|| g.generate(c)).get(l.x as usize, l.y as usize, l.z as usize)
            };
            let mut changed = 0;
            for z in v.bounds.min.z - 12..=v.bounds.max.z + 12 {
                for x in v.bounds.min.x - 12..=v.bounds.max.x + 12 {
                    if v.placed.iter().any(|p| {
                        x >= p.bounds.min.x && x <= p.bounds.max.x && z >= p.bounds.min.z && z <= p.bounds.max.z
                    }) {
                        continue;
                    }
                    let col = g.terrain_column(x, z);
                    if col.height <= SEA_LEVEL || col.height == g.column(x, z).height {
                        continue;
                    }
                    let expected = match col.biome {
                        Biome::Desert => Block::SAND,
                        Biome::Taiga | Biome::Plains | Biome::Forest | Biome::Savanna => Block::GRASS,
                        Biome::SnowyTaiga => Block::SNOWY_GRASS,
                        _ => continue,
                    };
                    // Carvers may remove a surface after its material rules.
                    // Only surviving ground is a top-material assertion.
                    let top = block(x, col.height, z);
                    if matches!(
                        top,
                        Block::AIR | Block::WATER | Block::LAVA | Block::COBBLESTONE | Block::MOSSY_COBBLESTONE
                    ) || top.is_log()
                    {
                        continue;
                    }
                    // R7b: generation 7's Java trees turn the soil under
                    // their trunks to dirt (`soil_beneath_tree`).
                    if top == Block::DIRT && block(x, col.height + 1, z).is_log() {
                        continue;
                    }
                    // A top over open air takes the surface rule's ceiling
                    // form (`density.rs`: sand hangs as sandstone, soil as
                    // rock), as Java's desert ceilings do.
                    let overhang = block(x, col.height - 1, z) == Block::AIR;
                    let expected = match expected {
                        Block::SAND if overhang => Block::SANDSTONE,
                        Block::GRASS | Block::SNOWY_GRASS if overhang => Block::STONE,
                        e => e,
                    };
                    if block(x, col.height, z) != expected {
                        let column: Vec<Block> = (col.height - 3..=col.height + 4).map(|y| block(x, y, z)).collect();
                        let lib = v.library();
                        let near: Vec<(&str, i32)> = v
                            .placed
                            .iter()
                            .map(|p| {
                                let dx = (p.bounds.min.x - x).max(x - p.bounds.max.x).max(0);
                                let dz = (p.bounds.min.z - z).max(z - p.bounds.max.z).max(0);
                                (lib.templates[p.template as usize].name.as_str(), dx.max(dz))
                            })
                            .filter(|(_, d)| *d <= 4)
                            .collect();
                        panic!(
                            "seed {seed} at {x},{z}: top {:?} not {expected:?}; heights raw {} blended {}; column from {}: {column:?}; pieces within 4: {near:?}",
                            block(x, col.height, z),
                            g.column(x, z).height,
                            col.height,
                            col.height - 3
                        );
                    }
                    for y in col.height - 8..=col.height + 8 {
                        let b = block(x, y, z);
                        if matches!(
                            b,
                            Block::TALL_GRASS | Block::FERN | Block::DANDELION | Block::POPPY | Block::DEAD_BUSH
                        ) {
                            assert_eq!(y, col.height + 1, "floating/buried {b:?} seed {seed} at {x},{y},{z}");
                        }
                    }
                    changed += 1;
                }
            }
            println!("seed {seed} {style:?}: {changed} changed surface columns outside templates checked");
            assert!(changed >= 8);
        }
    }

    /// R9: Java's `getBuryContribution`: one at the point, linear to zero
    /// six blocks out.
    #[test]
    fn bury_contribution_matches_java() {
        assert_eq!(bury(0.0, 0.0, 0.0), 1.0);
        assert!((bury(3.0, 0.0, 0.0) - 0.5).abs() < 1e-6);
        assert!((bury(0.0, 4.0 / 2.0, 0.0) - (1.0 - 2.0 / 6.0)).abs() < 1e-6);
        assert_eq!(bury(6.0, 0.0, 0.0), 0.0);
        assert_eq!(bury(4.0, 4.0, 2.0), 0.0);
    }

    /// R9: generation 7 buries trail ruins (`terrain_adaptation: bury`):
    /// around a piece's ground plane the terrain is made solid and kept from
    /// carvers; generation 6 leaves them as before.
    #[test]
    fn generation_7_trail_ruins_are_buried() {
        let g7 = Generator::with_generation(12345, Dimension::Overworld, Generation::V7);
        let at = g7.trail_ruins.nearest(&g7, IVec2::ZERO, 6400).expect("trail ruins");
        let base =
            IVec3::new(at.x.div_euclid(CHUNK_SIZE_I) * CHUNK_SIZE_I, 0, at.z.div_euclid(CHUNK_SIZE_I) * CHUNK_SIZE_I);
        let mut pieces = Vec::new();
        g7.trail_ruins.terrain_pieces(&g7, base, |ps| pieces.extend_from_slice(ps));
        assert!(!pieces.is_empty(), "the ruins near {at}");
        let g6 = Generator::with_generation(12345, Dimension::Overworld, Generation::V6);
        let mut none = Vec::new();
        g6.trail_ruins.terrain_pieces(&g6, base, |ps| none.extend_from_slice(ps));
        assert!(none.is_empty(), "generation 6 has no bury");
        let p = pieces
            .iter()
            .find(|p| jigsaw::trail_ruins().templates[p.template as usize].projection == Projection::Rigid);
        let p = p.expect("a rigid piece");
        let (x, z) = ((p.bounds.min.x + p.bounds.max.x) / 2, (p.bounds.min.z + p.bounds.max.z) / 2);
        let pos = IVec2::new(x.div_euclid(CHUNK_SIZE_I), z.div_euclid(CHUNK_SIZE_I));
        let (lx, lz) = (x.rem_euclid(CHUNK_SIZE_I), z.rem_euclid(CHUNK_SIZE_I));
        let c7 = g7.terrain_columns(pos);
        let a = c7.relief.as_ref().and_then(|r| r.adaptation.as_ref()).expect("an adapted column");
        // Within the bury's reach the density is raised (and kept from
        // carvers); within half of it, by at least a half, so it is solid.
        for y in p.ground_y - 10..=p.ground_y + 10 {
            assert!(a.support(lx, y, lz), "raised at ({x}, {y}, {z})");
        }
        for y in p.ground_y - 6..=p.ground_y + 6 {
            assert!(c7.relief.as_ref().unwrap().solid(lx, y, lz), "buried at ({x}, {y}, {z})");
        }
        let c6 = g6.terrain_columns(pos);
        assert!(c6.relief.as_ref().and_then(|r| r.adaptation.as_ref()).is_none_or(|a| !a.support(lx, p.ground_y, lz)));
    }

    /// R8c: Java's `getBeardContribution` and `fastInvSqrt`, worked by hand
    /// from the 26.3 source: at `(1, 0, 0)` with the ground 5 below,
    /// `-5.5 * fastInvSqrt(31.25 / 2) / 2` times `exp(-1.25 / 16)`.
    #[test]
    fn deep_contributions_follow_javas_beardifier() {
        let exact = -5.5 / (31.25f64 / 2.0).sqrt() / 2.0 * (-1.25f64 / 16.0).exp();
        assert!((java_beard(1, 0, 0, 5) as f64 - exact).abs() < 0.003, "{}", java_beard(1, 0, 0, 5));
        assert!((fast_inv_sqrt(4.0) - 0.5).abs() < 0.002);
        assert_eq!(java_beard(12, 0, 0, 0), 0.0);
        assert_eq!(java_beard(0, 12, 0, -20), 0.0);
        let b = Bounds { min: IVec3::new(0, 0, 0), max: IVec3::new(9, 20, 9) };
        let boxed = Term { bounds: b, ground: 1, weight: 0.8, mode: Mode::Box };
        // Beside the box above its ground: negative, the same from the
        // ground plane to the top (the kernel's `dy` is zero there).
        assert!(boxed.deep_contribution(1, 12, 0) < -0.5);
        assert!(boxed.deep_contribution(1, 20, 0) < -0.5);
        // Below the ground plane: positive, and gone 12 below it.
        assert!(boxed.deep_contribution(1, -1, 0) > 0.25);
        assert_eq!(boxed.deep_contribution(1, 1 - 12, 0), 0.0);
        assert_eq!(boxed.vertical_range(), (-10, 31));
        let wrapped = Term { mode: Mode::Encapsulate, ..boxed };
        // `getBuryContribution(dx / 2, dy / 2, dz / 2) * 0.8`.
        assert!((wrapped.deep_contribution(8, 10, 0) - 0.8 * (1.0 - 4.0 / 6.0)).abs() < 1e-6);
        assert!((wrapped.deep_contribution(0, -6, 0) - 0.8 * (1.0 - 3.0 / 6.0)).abs() < 1e-6);
        assert_eq!(wrapped.deep_contribution(12, 10, 0), 0.0);
        assert_eq!(wrapped.vertical_range(), (-11, 31));
    }

    /// R8c: where to look at a generation 7 city and chamber (for captures;
    /// run with `--ignored --nocapture`).
    #[test]
    #[ignore]
    fn capture_spots() {
        let g7 = Generator::with_generation(12345, Dimension::Overworld, Generation::V7);
        let at = g7.ancient_cities.nearest(&g7, IVec2::ZERO, 8000).expect("a city");
        let region = IVec2::new(at.x, at.z).div_euclid(IVec2::splat(16 * crate::world::ancient_city::SPACING));
        let city = g7.ancient_cities.get(&g7, region).unwrap();
        for p in city.pieces.iter().take(6) {
            eprintln!("city piece {:?} ground {}", p.bounds, p.ground_y);
        }
        let chamber = (0..4)
            .flat_map(|x| (0..4).map(move |z| IVec2::new(x, z)))
            .find_map(|r| g7.trial_chambers.get(&g7, r))
            .expect("a trial chamber");
        for p in chamber.pieces.iter().take(4) {
            eprintln!("chamber piece {:?}", p.bounds);
        }
    }

    /// R8c (generation 7): an ancient city's `beard_box` opens the rock
    /// beside its pieces from their ground to their top and holds the rock
    /// below; a trial chamber's `encapsulate` keeps caves out of the eight
    /// blocks round its pieces. Generation 6 keeps its painters.
    #[test]
    fn generation_7_deep_structures_adapt_the_whole_density() {
        let g7 = Generator::with_generation(12345, Dimension::Overworld, Generation::V7);
        let g6 = Generator::with_generation(12345, Dimension::Overworld, Generation::V6);
        let columns = |g: &Generator, x: i32, z: i32| {
            g.terrain_columns(IVec2::new(x.div_euclid(CHUNK_SIZE_I), z.div_euclid(CHUNK_SIZE_I)))
        };
        let adaptation =
            |g: &Generator, x: i32, z: i32| columns(g, x, z).relief.as_ref().and_then(|r| r.adaptation.clone());
        let at = g7.ancient_cities.nearest(&g7, IVec2::ZERO, 8000).expect("a city");
        let region = IVec2::new(at.x, at.z).div_euclid(IVec2::splat(16 * crate::world::ancient_city::SPACING));
        let city = g7.ancient_cities.get(&g7, region).unwrap();
        let start = city.pieces[0];
        assert_eq!(start.ground_y, crate::world::ancient_city::FLOOR_Y, "Java's ground is one above");
        let inside = |q: IVec3| city.pieces.iter().any(|p| p.bounds.contains(q));
        let mut checked = 0;
        for p in &city.pieces {
            let ground = p.ground_y + 1;
            let x = p.bounds.max.x + 1;
            for z in p.bounds.min.z..=p.bounds.max.z {
                let a = adaptation(&g7, x, z).expect("an adapted column");
                let c = columns(&g7, x, z);
                let solid = |lx, y, lz| c.relief.as_ref().unwrap().solid(lx, y, lz);
                let (lx, lz) = (x.rem_euclid(CHUNK_SIZE_I), z.rem_euclid(CHUNK_SIZE_I));
                let y = (ground + 5).min(p.bounds.max.y);
                if inside(IVec3::new(x, y, z)) || inside(IVec3::new(x, ground - 2, z)) {
                    continue;
                }
                assert!(a.open(lx, y, lz) || !solid(lx, y, lz), "opened at ({x}, {y}, {z})");
                assert!(solid(lx, ground - 2, lz) && a.support(lx, ground - 2, lz), "held at ({x}, {z})");
                checked += 1;
            }
        }
        assert!(checked > 20, "{checked} columns beside the city");
        // In the generated chunk the opened rock is the aquifer's (deep
        // dark: excluded, so air), never the sea.
        let (x, z) = (start.bounds.max.x + 1, (start.bounds.min.z + start.bounds.max.z) / 2);
        let y = start.ground_y + 6;
        if !inside(IVec3::new(x, y, z)) {
            let p = IVec3::new(x, y, z);
            let c = crate::world::chunk::chunk_of(p);
            let l = p - c * CHUNK_SIZE_I;
            let b = g7.generate(c).get(l.x as usize, l.y as usize, l.z as usize);
            assert!(b != Block::WATER && b != Block::DEEPSLATE && b != Block::STONE, "{b:?} at {p}");
        }
        assert!(adaptation(&g6, x, z).is_none_or(|a| !a.open(x.rem_euclid(16), y, z.rem_euclid(16))));

        let region = IVec2::ZERO;
        let chamber = (0..4)
            .flat_map(|x| (0..4).map(move |z| IVec2::new(x, z)))
            .find_map(|r| g7.trial_chambers.get(&g7, region + r))
            .expect("a trial chamber");
        let lib = chamber.library();
        let p = chamber
            .pieces
            .iter()
            .find(|p| lib.templates[p.template as usize].projection == Projection::Rigid)
            .expect("a rigid piece");
        let z = (p.bounds.min.z + p.bounds.max.z) / 2;
        let y = (p.bounds.min.y + p.bounds.max.y) / 2;
        // Away from junctions (whose kernel is negative above their ground).
        let junction_near = |x: i32| {
            chamber
                .pieces
                .iter()
                .filter_map(|q| q.junctions)
                .flatten()
                .any(|j| (j.x - x).abs() < 8 && (j.z - z).abs() < 8)
        };
        for dx in 1..=8 {
            let x = p.bounds.max.x + dx;
            if junction_near(x) || chamber.pieces.iter().any(|q| q.bounds.contains(IVec3::new(x, y, z))) {
                continue;
            }
            let a = adaptation(&g7, x, z).expect("an adapted column");
            assert!(a.support(x.rem_euclid(CHUNK_SIZE_I), y, z.rem_euclid(CHUNK_SIZE_I)), "encapsulated at {x}");
            assert!(!a.open(x.rem_euclid(CHUNK_SIZE_I), y, z.rem_euclid(CHUNK_SIZE_I)));
        }
        let x = p.bounds.max.x + 1;
        assert!(adaptation(&g6, x, z).is_none_or(|a| !a.support(x.rem_euclid(16), y, z.rem_euclid(16))));
    }

    #[test]
    fn kernel_has_java_sign_weights_and_finite_support() {
        assert!((kernel(0, -1, 0) - 0.696144).abs() < 0.00001);
        assert_eq!(kernel(0, -1, 0), -kernel(0, 0, 0));
        assert!(kernel(-12, 0, 0) < 0.0, "the signed negative boundary is included");
        for p in [(12, 0, 0), (0, 12, 0), (0, 0, 12), (-13, 0, 0)] {
            assert_eq!(kernel(p.0, p.1, p.2), 0.0);
        }
        // At the first outside ring a single piece overwhelms normalized
        // native density +/-0.25 at floor-2 and floor+1. Thus its surface
        // is in [floor-2, floor] (two blocks, independent of slope height).
        assert!(0.8 * kernel(1, -2, 0) > 0.25);
        assert!(0.8 * kernel(1, 1, 0) < -0.25);
    }

    pub(in crate::world::terrain) fn fixtures(g: &Generator) -> Vec<(&'static str, Vec<Placed>)> {
        let at = g.villages.nearest(g, IVec3::ZERO).unwrap();
        let region = IVec2::new(at.x, at.z).div_euclid(IVec2::splat(16 * crate::world::village::SPACING));
        let village = g.villages.get(g, region).unwrap().placed.clone();
        let at = g.temples.nearest(g, Kind::Outpost, IVec2::ZERO, 20_000).unwrap();
        let mut outpost = Vec::new();
        g.temples.terrain_pieces(g, at.div_euclid(IVec3::splat(32)) * 32, |ps| outpost.extend_from_slice(ps));
        assert!(!outpost.is_empty());
        vec![("village", village), ("outpost", outpost)]
    }

    /// Final generated blocks, including surface rules, caves, decoration,
    /// structure painting and fallback foundations (not predicted heights).
    /// Generations 3 to 6's envelope contract; generation 7 places pieces
    /// as Java does, without the envelope, so steep ground can leave
    /// ledges and overhangs as in Java (see `jigsaw::assemble_adapted`).
    #[test]
    fn sloped_villages_and_outposts_meet_blended_soil() {
        let mut failures = Vec::new();
        for seed in [42, 12345, 2024] {
            let g = Generator::with_generation(seed, Dimension::Overworld, Generation::V6);
            let mut chunks = FxHashMap::default();
            let mut terrain_chunks = FxHashMap::default();
            // Generate the actual pre-structure terrain blocks, including
            // carvers, to distinguish natural terracotta from identical
            // fallback material. Heights alone cannot identify a pillar.
            let mut terrain = |x: i32, y: i32, z: i32| {
                let at = IVec3::new(x, y, z);
                let c = at.div_euclid(IVec3::splat(CHUNK_SIZE_I));
                let l = at.rem_euclid(IVec3::splat(CHUNK_SIZE_I));
                let blocks = terrain_chunks.entry(c).or_insert_with(|| {
                    let base = c * CHUNK_SIZE_I;
                    let cols = g.terrain_columns(IVec2::new(c.x, c.z));
                    let mut blocks = ChunkData::new_dense(Block::AIR);
                    let masks = g.fill_v2(&mut blocks, base, &cols);
                    g.carve_v2(&mut blocks, base, &cols, &masks);
                    blocks
                });
                blocks[index(l.x as usize, l.y as usize, l.z as usize)]
            };
            for (name, ps) in fixtures(&g) {
                let foundation = if name == "village" {
                    let r = IVec2::new(ps[0].origin.x, ps[0].origin.z)
                        .div_euclid(IVec2::splat(16 * crate::world::village::SPACING));
                    jigsaw::Palette::role(&g.villages.get(&g, r).unwrap().style, "foundation").unwrap()
                } else {
                    Block::COBBLESTONE
                };
                let mut block = |x: i32, y: i32, z: i32| {
                    let at = IVec3::new(x, y, z);
                    let c = at.div_euclid(IVec3::splat(CHUNK_SIZE_I));
                    let p = at.rem_euclid(IVec3::splat(CHUNK_SIZE_I));
                    chunks.entry(c).or_insert_with(|| g.generate(c)).get(p.x as usize, p.y as usize, p.z as usize)
                };
                let mut before = 0;
                let mut ring_error = 0;
                let mut pillar = 0;
                let mut cut = 0;
                let mut checked = 0;
                let mut worst_ring = (0, 0, 0, 0);
                let mut worst_step = (0, 0, 0, 0);
                let lib = match name {
                    "village" if g.generation >= Generation::V4 => crate::world::village::catalogue::library(),
                    "village" => jigsaw::villages(),
                    _ => jigsaw::outposts(),
                };
                // Sandstone/terracotta walls are building material, not terrain.
                // Exclude explicit upper template cells, not arbitrary block types.
                let mut building = rustc_hash::FxHashSet::default();
                for p in &ps {
                    let t = &lib.templates[p.template as usize];
                    if t.projection != Projection::Rigid {
                        continue;
                    }
                    for c in &t.cells {
                        if c.pos.y > 0 && c.spec.base != jigsaw::Base::Block(Block::AIR) {
                            building.insert(p.world(c.pos));
                        }
                    }
                    for &(a, b, spec) in &t.fills {
                        if spec.base == jigsaw::Base::Block(Block::AIR) {
                            continue;
                        }
                        for y in a.y.max(1)..=b.y {
                            for z in a.z..=b.z {
                                for x in a.x..=b.x {
                                    building.insert(p.world(IVec3::new(x, y, z)));
                                }
                            }
                        }
                    }
                }
                for p in ps.iter().filter(|p| lib.templates[p.template as usize].projection == Projection::Rigid) {
                    let b = p.bounds;
                    let floor = p.origin.y;
                    let mut heights = FxHashMap::default();
                    for z in b.min.z - 2..=b.max.z + 2 {
                        for x in b.min.x - 2..=b.max.x + 2 {
                            let h = (BOTTOM..=(floor + 12).min(300))
                                .rev()
                                .find(|&y| {
                                    if building.contains(&IVec3::new(x, y, z)) {
                                        return false;
                                    }
                                    let b = block(x, y, z);
                                    matches!(
                                        b,
                                        Block::STONE
                                            | Block::DIRT
                                            | Block::GRASS
                                            | Block::SNOWY_GRASS
                                            | Block::SAND
                                            | Block::SANDSTONE
                                            | Block::GRAVEL
                                            | Block::RED_SAND
                                            | Block::SNOW
                                            | Block::DIRT_PATH
                                            | Block::FARMLAND
                                            | Block::WET_FARMLAND
                                            | Block::TERRACOTTA
                                    ) || b == ob::PODZOL
                                        || b == ob::COARSE_DIRT
                                        || b.terracotta_colour().is_some()
                                })
                                .unwrap_or(BOTTOM);
                            heights.insert((x, z), h);
                        }
                    }
                    for z in b.min.z - 1..=b.max.z + 1 {
                        for x in b.min.x - 1..=b.max.x + 1 {
                            let raw = g.column(x, z).height;
                            before = before.max((raw - floor).abs());
                            let h = heights[&(x, z)];
                            let outside = x < b.min.x || x > b.max.x || z < b.min.z || z > b.max.z;
                            if outside && (h - floor).abs() > ring_error {
                                ring_error = (h - floor).abs();
                                worst_ring = (x, z, h, floor);
                            } else if raw >= SEA_LEVEL - 1 {
                                // Count actual fallback material, stopping at soil.
                                let mut length = 0;
                                for y in (BOTTOM..b.min.y).rev() {
                                    let before = terrain(x, y, z);
                                    if block(x, y, z) != foundation || (before != Block::AIR && !before.is_fluid()) {
                                        break;
                                    }
                                    length += 1;
                                }
                                pillar = pillar.max(length);
                            }
                            for (nx, nz) in [(x + 1, z), (x, z + 1)] {
                                let other = heights[&(nx, nz)];
                                if (h - other).abs() > cut {
                                    cut = (h - other).abs();
                                    worst_step = (x, z, h, other);
                                }
                            }
                            checked += 1;
                        }
                    }
                }
                println!(
                    "seed {seed} {name}: {} pieces, {checked} columns, raw delta {before}, ring {ring_error}, foundation {pillar}, step {cut}, anchor {:?}",
                    ps.len(),
                    ps[0].origin
                );
                assert!(checked > 0);
                println!("worst ring (x,z,height,floor) {worst_ring:?}; step (x,z,height,neighbor) {worst_step:?}");
                if pillar > 2 || ring_error > 3 || cut > 3 {
                    failures.push(format!("seed {seed} {name}: pillar {pillar}, ring {ring_error}, step {cut}"));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
