//! Biome sources on a dimension's own terrain. A structure samples
//! whole quarts. A feature, a material rule and gameplay instead see the
//! quart selected by the world's block-resolution biome zoom.

use std::cell::RefCell;

use glam::{IVec2, IVec3};

use super::{Biome, Column, Dimension, Generator, SEA_LEVEL};
use crate::world::biome_zoom::BiomeZoom;
use crate::world::chunk::{WORLD_MAX_Y, WORLD_MIN_Y};
use crate::world::custom_dimension::{Custom, Terrain};

#[cfg(test)]
mod tests;

/// The immutable level handle, shared by every sampler for the level
/// (including the independent biome filter used for bastion starts).
#[derive(Clone, Copy)]
pub(in crate::world) struct CustomBiomes {
    level: Custom,
    seed: u64,
    zoom: BiomeZoom,
}

#[derive(Clone, Copy)]
struct Label {
    level: Custom,
    seed: u64,
    quart: IVec3,
    biome: Biome,
}

impl CustomBiomes {
    pub(super) fn new(dimension: Dimension, seed: u64) -> Option<Self> {
        let Dimension::Custom(level) = dimension else { return None };
        let t = &level.definition().terrain;
        // A custom Nether or End needs a block/column adapter even with
        // the native generator. Its preset still owns its own decoration.
        (t.explicit() || t.shape != Dimension::Overworld).then(|| Self {
            level,
            seed,
            zoom: BiomeZoom::new(seed as i64),
        })
    }

    pub(in crate::world) fn terrain(self) -> &'static Terrain {
        &self.level.definition().terrain
    }

    /// A small direct-mapped memo for the multi-noise list. Repeated
    /// block queries, especially cave bands, often hit the same quart.
    /// A seed alone can't identify a level or even a world's definitions.
    pub(in crate::world) fn sample(self, quart: IVec3, climate: impl FnOnce() -> [f32; 6]) -> Biome {
        let terrain = self.terrain();
        if !terrain.multi_noise() {
            return terrain.sample(quart.x, quart.z, climate);
        }
        const COUNT: usize = 4096;
        thread_local! {
            static MEMO: RefCell<Box<[Option<Label>]>> = RefCell::new(vec![None; COUNT].into_boxed_slice());
        }
        let key = (quart.x as u32).wrapping_mul(0x9E37_79B9)
            ^ (quart.y as u32).wrapping_mul(0x85EB_CA6B)
            ^ (quart.z as u32).wrapping_mul(0xC2B2_AE35);
        let slot = (key >> (32 - COUNT.trailing_zeros())) as usize;
        MEMO.with(|memo| {
            let mut memo = memo.borrow_mut();
            if let Some(hit) = memo[slot]
                && hit.level == self.level
                && hit.seed == self.seed
                && hit.quart == quart
            {
                return hit.biome;
            }
            let biome = terrain.sample(quart.x, quart.z, climate);
            memo[slot] = Some(Label { level: self.level, seed: self.seed, quart, biome });
            biome
        })
    }

    /// The Overworld router uses the same climate fields and base height
    /// that shape this level. Java's clamped vertical gradient loses one
    /// depth unit per 128 blocks. Depth is zero at the unperturbed surface,
    /// before 3-D relief, carving or structure adaptation.
    fn overworld(self, g: &Generator, q: IVec3) -> Biome {
        self.sample(q, || {
            let p = q * 4;
            let c = g.climate.sample(p.x, p.z);
            let depth = (g.climate.height(&c, p.x, p.z) - p.y.clamp(WORLD_MIN_Y, WORLD_MAX_Y) as f32) / 128.0;
            [c.temperature, c.humidity, c.continentalness, c.erosion, depth, c.weirdness]
        })
    }

    fn quart(self, g: &Generator, q: IVec3) -> Biome {
        if let Some(n) = &g.nether {
            if !self.terrain().explicit() {
                return Biome::from_name(n.biomes.quart(q.x, q.z).name()).expect("Nether biome");
            }
            return n.biomes.source_biome(q.x, q.z, self);
        }
        if let Some(e) = &g.end {
            if !self.terrain().explicit() {
                return Biome::from_name(e.biome(q.x << 2, q.z << 2).name()).expect("End biome");
            }
            return e.source_biome(q.x, q.z, self);
        }
        self.overworld(g, q)
    }

    /// ChunkAccess clamps a block lookup to the stored sections. The
    /// zoom can still pick a corner outside the first or last section.
    /// NoiseBiomeChunk repeats the closest quart there, without changing
    /// the corner's position in the distance calculation.
    pub(in crate::world) fn zoomed_quart(self, p: IVec3) -> IVec3 {
        let rules = &self.level.definition().rules;
        let (min, max) = (rules.min_y, rules.max_y - 1);
        let (x, y, z) = self.zoom.quart(p.x, p.y.clamp(min, max), p.z);
        IVec3::new(x, y.clamp(min >> 2, max >> 2), z)
    }

    pub(super) fn block(self, g: &Generator, p: IVec3) -> Biome {
        self.quart(g, self.zoomed_quart(p))
    }

    /// BiomeSource.findClosestBiome3d visits a square spiral, starting
    /// east and turning south. In each column it tries the origin height,
    /// then alternates above and below in steps of 64.
    pub(super) fn locate(self, g: &Generator, from: IVec3, target: Biome, max_blocks: i32) -> Option<IVec3> {
        let t = self.terrain();
        let possible = if t.explicit() {
            t.possible().contains(&target)
        } else {
            (g.nether.is_some() && target.nether().is_some()) || (g.end.is_some() && target.is_end())
        };
        if !possible {
            return None;
        }
        let (bottom, top) = (g.dimension.min_y() + 1, g.dimension.max_y());
        let y = from.y.clamp(bottom, top);
        if self.terrain().fixed().is_some() {
            return Some(from.with_y(y));
        }
        let mut ys = vec![y];
        if g.vertical_biome_list() {
            for i in 1..=(top - bottom) / 64 {
                ys.extend([y + i * 64, y - i * 64].into_iter().filter(|v| (bottom..=top).contains(v)));
            }
        }
        let mut column = IVec2::new(from.x, from.z);
        let mut step = IVec2::X * 32;
        let mut len = 1;
        let mut left = 1;
        let side = 2 * (max_blocks.max(0) / 32) + 1;
        for _ in 0..i64::from(side).pow(2) {
            for &y in &ys {
                let p = IVec3::new(column.x, y, column.y);
                if self.quart(g, p >> 2) == target {
                    return Some(p);
                }
            }
            column += step;
            left -= 1;
            if left == 0 {
                step = IVec2::new(-step.y, step.x);
                if step.y == 0 {
                    len += 1;
                }
                left = len;
            }
        }
        None
    }
}

impl Generator {
    /// The set a structure or feature may draw from. Ordinary worlds
    /// continue to use their existing generator-specific tests.
    pub(in crate::world) fn explicit_biomes(&self) -> Option<&'static [Biome]> {
        self.biome_source.filter(|s| s.terrain().explicit()).map(|s| s.terrain().possible())
    }

    /// The Nether and End climate fields here depend only on x and z.
    pub(in crate::world) fn vertical_biome_list(&self) -> bool {
        self.shape == Dimension::Overworld && self.biome_source.is_some_and(|s| s.terrain().multi_noise())
    }

    /// A pack can be added to an older save. Its pre-generation-7
    /// trees, logs and boulders still test the biome above the ground.
    pub(super) fn legacy_feature_biome(&self, x: i32, z: i32) -> Biome {
        let Some(s) = self.biome_source else { return self.climate_biome(x, z) };
        s.block(self, IVec3::new(x, self.terrain_column(x, z).height + 1, z))
    }

    /// Noise-biome lookups bypass the block zoom, as in
    /// Structure.GenerationContext.isValidBiome and stronghold placement.
    pub(in crate::world) fn structure_biome(&self, p: IVec3) -> Biome {
        self.biome_source.map_or_else(|| self.biome_at(p), |s| s.quart(self, p >> 2))
    }

    /// A jigsaw start projected to WORLD_SURFACE_WG is checked at
    /// first-free height plus its start offset, at the start box's centre.
    pub(in crate::world) fn projected_biome(&self, x: i32, z: i32, offset: i32) -> Biome {
        if self.biome_source.is_none() {
            return self.surface_biome(x, z);
        }
        let y = self.column(x, z).height.max(self.sea_surface()) + 1 + offset;
        self.structure_biome(IVec3::new(x, y, z))
    }

    /// Use the chosen biome even when it isn't a cave biome. An explicit
    /// list can place two different surface biomes at different depths.
    pub(super) fn column_biome_at(&self, col: &Column, p: IVec3) -> Biome {
        if let Some(source) = self.biome_source {
            return source.block(self, p);
        }
        self.cave_biome_in(&col.climate, col.height, p.y).unwrap_or(col.biome)
    }

    pub(super) fn set_surface_biome(&self, col: &mut Column, x: i32, z: i32) {
        if let Some(source) = self.biome_source {
            col.biome = source.block(self, IVec3::new(x, col.height, z));
            let sea = if col.height < SEA_LEVEL - 1 {
                source.block(self, IVec3::new(x, SEA_LEVEL - 1, z))
            } else {
                col.biome
            };
            col.frozen = sea.is_cold();
        }
    }
}
