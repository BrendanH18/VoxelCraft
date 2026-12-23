//! v1.14 Track 0: the world's options as its generators use them.
//!
//! Every generator of a world holds the same [`WorldOptions`], the Nether's
//! and the End's too: ask for another dimension's with
//! [`Generator::sibling`], never with a constructor that takes no options.
//!
//! Where a world type's land parts from the Default one is here, a hook for
//! each. A type whose hook does nothing yet has the land of a Default world.

use std::sync::Arc;

use glam::IVec3;

use super::{Biome, ChunkData, Climate, ClimateNoise, Column, Dimension, Generation, Generator, SEA_LEVEL};
use crate::world::world_type::{FlatSettings, StructureSet, WorldKind, WorldOptions};

/// Superflat's sea level (`FlatLevelSource.getSeaLevel`).
pub const FLAT_SEA_LEVEL: i32 = -63;

/// `ChunkGenerator.getSeaLevel` of a world's dimension: the noise settings'
/// `sea_level`, 0 in the End.
pub(super) fn sea_level(options: &WorldOptions, dimension: Dimension) -> i32 {
    match dimension {
        Dimension::Overworld if options.is_flat() => FLAT_SEA_LEVEL,
        Dimension::Overworld => SEA_LEVEL,
        Dimension::Nether => crate::world::nether_features::SEA_LEVEL,
        Dimension::End => 0,
    }
}

impl Generator {
    /// The generator of another dimension of the same world.
    pub fn sibling(&self, dimension: Dimension) -> Self {
        Self::with_options(self.seed, dimension, self.generation, self.options.clone())
    }

    /// The world's options, the same in every dimension.
    pub fn options(&self) -> &Arc<WorldOptions> {
        &self.options
    }

    /// Java's `isFlat`: whether the world is a Superflat one. It holds in
    /// its Nether and End as well, whose land is as in any world.
    pub fn is_flat(&self) -> bool {
        self.options.is_flat()
    }

    /// Whether structures of `set` may generate in this dimension. Every
    /// placement asks this before anything else, so a structure that is
    /// switched off is in no chunk, no search and no map.
    pub fn allows(&self, set: StructureSet) -> bool {
        self.structures.contains(set)
    }

    /// `ChunkGenerator.getSeaLevel`, which spawning, mobs and structures go
    /// by. The land itself is shaped round the constant [`SEA_LEVEL`].
    pub fn sea_level(&self) -> i32 {
        self.sea_level
    }

    /// The height of the sea's top block, which `WORLD_SURFACE_WG` finds over
    /// drowned ground: `column(x, z).height.max(sea_surface())`. In a flat
    /// world it is that of the highest layer of water.
    pub(in crate::world) fn sea_surface(&self) -> i32 {
        self.sea_level - 1
    }

    /// `Biome.getHeightAdjustedTemperature`'s `snowLevel`: it gets colder
    /// from this height up. The features of a noise chunk, whose sea is
    /// always [`SEA_LEVEL`], use [`Biome::temperature_at`] instead.
    pub fn snow_level(&self) -> i32 {
        self.sea_level + 17
    }

    /// `ChunkGenerator.getMinY`: the lowest y structures are laid out from.
    /// Java's flat and debug generators say 0, although their land starts at
    /// the bottom of the world.
    pub fn lowest_y(&self) -> i32 {
        match self.options.kind {
            WorldKind::Flat(_) | WorldKind::Debug if self.dimension == Dimension::Overworld => 0,
            _ => self.dimension.min_y(),
        }
    }

    /// The Overworld's surface biome in a climate. With the three functions
    /// below it, the only place that chooses an Overworld's biomes: Single
    /// Biome and Superflat answer theirs here.
    pub(in crate::world) fn biome_in(&self, climate: &Climate) -> Biome {
        if self.is_debug() {
            return Biome::Plains;
        }
        crate::world::biome::pick_in(climate, self.generation >= Generation::V5)
    }

    /// The cave biome at height `y` of a column with this climate and
    /// surface height, or `None` where the surface's biome holds.
    pub(in crate::world) fn cave_biome_in(&self, climate: &Climate, height: i32, y: i32) -> Option<Biome> {
        if self.is_debug() {
            return None;
        }
        crate::world::deep_dark::cave_biome(self.generation, climate, height, y)
    }

    /// Whether [`Generator::cave_biome_in`] can give a biome at height `y`,
    /// whatever the surface's height.
    pub(in crate::world) fn may_hold_cave_biome(&self, climate: &Climate, y: i32) -> bool {
        if self.is_debug() {
            return false;
        }
        crate::world::deep_dark::may_hold_cave_biome(self.generation, climate, y)
    }

    /// The cave biome `depth` blocks under the surface, the deep dark aside,
    /// which depends on the height as well.
    pub(in crate::world) fn cave_biome_under(&self, climate: &Climate, depth: i32) -> Option<Biome> {
        if self.is_debug() {
            return None;
        }
        crate::world::biome::cave_for(climate, depth, self.generation)
    }

    /// The noise an Overworld's climate and land are shaped from. Large
    /// Biomes and Amplified (Track 15) shape theirs here.
    pub(super) fn climate_noise(seed: u64, _options: &WorldOptions) -> ClimateNoise {
        ClimateNoise::new(seed)
    }

    /// The chunk of an Overworld that isn't made of noise.
    pub(super) fn typed_chunk(&self, cpos: IVec3) -> Option<ChunkData> {
        if self.dimension != Dimension::Overworld {
            return None;
        }
        match &self.options.kind {
            WorldKind::Flat(settings) => self.flat_chunk(settings, cpos),
            WorldKind::Debug => self.debug_chunk(cpos),
            _ => None,
        }
    }

    /// Superflat's chunk (Track 14). Its columns ([`Generator::column`],
    /// [`Generator::structure_column`]) and biomes have to follow with it.
    fn flat_chunk(&self, _settings: &FlatSettings, _cpos: IVec3) -> Option<ChunkData> {
        None
    }

    /// Whether this is Debug Mode's Overworld, in which nothing is made of
    /// noise and nothing grows, stands or spawns but its two grids.
    pub fn is_debug(&self) -> bool {
        self.options.kind == WorldKind::Debug && self.dimension == Dimension::Overworld
    }

    /// Debug Mode's chunk.
    fn debug_chunk(&self, cpos: IVec3) -> Option<ChunkData> {
        Some(crate::world::debug_world::chunk(cpos))
    }

    /// A column of Debug Mode (`DebugLevelSource.getBaseColumn`): plains
    /// without any ground.
    pub(super) fn debug_column(&self) -> Option<Column> {
        self.is_debug().then(|| Column {
            height: self.dimension.min_y() - 1,
            biome: Biome::Plains,
            frozen: false,
            climate: Climate::default(),
        })
    }
}
