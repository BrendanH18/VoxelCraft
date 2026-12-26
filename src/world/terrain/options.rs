//! v1.14 Track 0: the world's options as its generators use them.
//!
//! Every generator of a world holds the same [`WorldOptions`], the Nether's
//! and the End's too: ask for another dimension's with
//! [`Generator::sibling`], never with a constructor that takes no options.
//!
//! Where a world type's land parts from the Default one is here, a hook for
//! each. A type whose hook does nothing yet has the land of a Default world.

use std::sync::Arc;

use glam::{IVec2, IVec3};

use super::{Biome, ChunkData, Climate, ClimateNoise, Column, Dimension, Generation, Generator, SEA_LEVEL};
use crate::world::chunk::{WORLD_MAX_Y, WORLD_MIN_Y};
use crate::world::climate::Shape;
use crate::world::nether_biome::NetherBiome;
use crate::world::world_type::{StructureSet, StructureSets, WorldKind, WorldOptions};

/// Superflat's sea level (`FlatLevelSource.getSeaLevel`).
pub const FLAT_SEA_LEVEL: i32 = -63;

/// `ChunkGenerator.getSeaLevel` of a world's dimension: the noise settings'
/// `sea_level`, 0 in the End.
pub(super) fn sea_level(options: &WorldOptions, dimension: Dimension) -> i32 {
    match dimension {
        Dimension::Overworld if options.is_flat() => FLAT_SEA_LEVEL,
        Dimension::Overworld | Dimension::Custom(_) => SEA_LEVEL,
        Dimension::Nether => crate::world::nether_features::SEA_LEVEL,
        Dimension::End => 0,
    }
}

/// The biome an Overworld has at every place and depth (Java's
/// `FixedBiomeSource`), for the types that have one.
pub(super) fn fixed_biome(options: &WorldOptions, dimension: Dimension) -> Option<Biome> {
    if dimension != Dimension::Overworld {
        return None;
    }
    match &options.kind {
        WorldKind::SingleBiome(biome) => biome.overworld(),
        WorldKind::Flat(settings) => settings.biome.overworld(),
        // `DebugLevelSource`'s own.
        WorldKind::Debug => Some(Biome::Plains),
        _ => None,
    }
}

/// The structure sets a dimension of the world has. As in Java's
/// `ChunkGeneratorStructureState.hasBiomesForStructureSet`, a set none of
/// whose structures can start in the world's one biome isn't there at all:
/// no chunk and no `/locate` looks for it.
pub(super) fn structure_sets(options: &WorldOptions, dimension: Dimension) -> StructureSets {
    let sets = options.structure_sets(dimension);
    let Some(biome) = fixed_biome(options, dimension) else { return sets };
    sets_for_biomes(sets, &[biome])
}

pub(super) fn sets_for_biomes(sets: StructureSets, biomes: &[Biome]) -> StructureSets {
    let here = sets.iter().filter(|&s| biomes.iter().any(|&b| starts_in(s, b)));
    StructureSets::of(&here.collect::<Vec<_>>())
}

/// Whether one of a set's structures can start in `biome` (the
/// `#has_structure/*` biome tags of its structures together).
fn starts_in(set: StructureSet, biome: Biome) -> bool {
    use Biome::*;
    use StructureSet as S;
    match set {
        S::AbandonedCamp => matches!(
            biome,
            BambooJungle
                | BirchForest
                | CherryGrove
                | DappledForest
                | FlowerForest
                | Forest
                | Meadow
                | OldGrowthBirchForest
                | OldGrowthPineTaiga
                | OldGrowthSpruceTaiga
                | PaleGarden
                | Savanna
                | SnowyTaiga
                | SparseJungle
                | Swamp
                | Taiga
                | WindsweptForest
                | WoodedBadlands
        ),
        S::AncientCities => biome == DeepDark,
        S::BuriedTreasures => biome.is_beach(),
        S::DesertPyramids => biome == Desert,
        S::EndCities => matches!(biome, EndHighlands | EndMidlands),
        S::Igloos => matches!(biome, SnowyPlains | SnowySlopes | SnowyTaiga),
        S::JungleTemples => matches!(biome, BambooJungle | Jungle),
        S::Mineshafts | S::TrialChambers => biome.is_overworld() && biome != DeepDark,
        S::NetherComplexes => biome.nether().is_some(),
        S::NetherFossils => biome == SoulSandValley,
        S::OceanMonuments => biome.is_deep_ocean(),
        S::OceanRuins => biome.is_ocean(),
        S::PillagerOutposts => matches!(
            biome,
            CherryGrove
                | Desert
                | FrozenPeaks
                | Grove
                | JaggedPeaks
                | Meadow
                | Plains
                | Savanna
                | SnowyPlains
                | SnowySlopes
                | StonyPeaks
                | Taiga
        ),
        S::RuinedPortals => biome.is_overworld() && biome != DeepDark || biome.nether().is_some(),
        S::Shipwrecks => biome.is_ocean() || biome.is_beach(),
        S::Strongholds => biome.is_overworld(),
        S::SwampHuts => biome == Swamp,
        S::TrailRuins => {
            matches!(
                biome,
                Jungle | OldGrowthBirchForest | OldGrowthPineTaiga | OldGrowthSpruceTaiga | SnowyTaiga | Taiga
            )
        }
        S::Villages => matches!(biome, Desert | Meadow | Plains | Savanna | SnowyPlains | Taiga),
        S::WoodlandMansions => matches!(biome, DarkForest | PaleGarden),
    }
}

impl Generator {
    /// The generator of another dimension of the same world.
    pub fn sibling(&self, dimension: Dimension) -> Self {
        Self::with_options(self.seed, dimension, self.generation, self.root_options.clone())
    }

    /// The world's options, the same in every dimension.
    pub fn options(&self) -> &Arc<WorldOptions> {
        &self.root_options
    }

    /// Java's `isFlat`: whether the world is a Superflat one. It holds in
    /// its Nether and End as well, whose land is as in any world.
    pub fn is_flat(&self) -> bool {
        self.terrain_options.is_flat()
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
        self.flat.as_ref().map_or(self.sea_level - 1, |flat| flat.surface())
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
        match self.terrain_options.kind {
            WorldKind::Flat(_) | WorldKind::Debug if self.shape == Dimension::Overworld => 0,
            _ => self.dimension.min_y(),
        }
    }

    /// The Overworld's default or fixed biome. Explicit sources sample
    /// the quart grid separately once a column has a height.
    pub(in crate::world) fn biome_in(&self, climate: &Climate) -> Biome {
        self.fixed_biome.unwrap_or_else(|| self.natural_biome(climate))
    }

    /// The biome a world of many biomes has in a climate. The land has its
    /// shape by it, whatever single biome covers it.
    pub(super) fn natural_biome(&self, climate: &Climate) -> Biome {
        crate::world::biome::pick_in(climate, self.generation >= Generation::V5)
    }

    /// The cave biome at height `y` of a column with this climate and
    /// surface height, or `None` where the surface's biome holds. A world of
    /// one cave biome has it at every height.
    pub(in crate::world) fn cave_biome_in(&self, climate: &Climate, height: i32, y: i32) -> Option<Biome> {
        match self.fixed_biome {
            Some(biome) => biome.is_cave().then_some(biome),
            None => crate::world::deep_dark::cave_biome(self.generation, climate, height, y),
        }
    }

    /// Whether [`Generator::cave_biome_in`] can give another biome than the
    /// surface's at height `y`, whatever the surface's height.
    pub(in crate::world) fn may_hold_cave_biome(&self, climate: &Climate, y: i32) -> bool {
        self.fixed_biome.is_none() && crate::world::deep_dark::may_hold_cave_biome(self.generation, climate, y)
    }

    /// The cave biome `depth` blocks under the surface, the deep dark aside,
    /// which depends on the height as well.
    pub(in crate::world) fn cave_biome_under(&self, climate: &Climate, depth: i32) -> Option<Biome> {
        match self.fixed_biome {
            Some(biome) => biome.is_cave().then_some(biome),
            None => crate::world::biome::cave_for(climate, depth, self.generation),
        }
    }

    /// `FixedBiomeSource`: the one biome of the whole Overworld, underground
    /// too, in the world types that have only one (Single Biome, Superflat
    /// and Debug Mode).
    pub fn fixed_biome(&self) -> Option<Biome> {
        self.fixed_biome
    }

    /// The one biome of the whole Overworld when it is the Nether's, the
    /// End's or The Void. None of the Overworld's features, ravines and
    /// strongholds are in it: Java's lists for these biomes don't have them.
    pub(in crate::world) fn foreign_biome(&self) -> Option<Biome> {
        self.fixed_biome.filter(|b| !b.is_overworld())
    }

    /// The Nether biome of a block, in the Nether and in an Overworld that is
    /// one everywhere. For what a biome looks and sounds like and what lives
    /// in it; [`Generator::nether_biome`] is for what only the Nether has.
    pub fn nether_biome_anywhere(&self, x: i32, z: i32) -> Option<NetherBiome> {
        self.nether_biome(x, z).or_else(|| self.fixed_biome?.nether())
    }

    /// `/locate biome`: the nearest place of `target`, or, where one biome is
    /// everywhere, the place itself (`FixedBiomeSource.findClosestBiome3d`).
    pub fn locate_biome(&self, from: IVec3, target: Biome, max_blocks: i32) -> Option<IVec3> {
        if let Some(source) = self.biome_source {
            return source.locate(self, from, target, max_blocks);
        }
        match self.shape {
            Dimension::Overworld if self.fixed_biome.is_some() => {
                (self.fixed_biome == Some(target)).then(|| from.with_y(from.y.clamp(WORLD_MIN_Y + 1, WORLD_MAX_Y)))
            }
            Dimension::Overworld | Dimension::Custom(_) => {
                self.nearest_biome(IVec2::new(from.x, from.z), target, max_blocks)
            }
            Dimension::Nether => self.nearest_nether_biome(from, target.nether()?, max_blocks),
            Dimension::End => self.nearest_end_biome(from, target, max_blocks),
        }
    }

    /// The nearest place of an End biome, from the End: rings 32 blocks
    /// apart, as [`Generator::nearest_biome`] goes.
    fn nearest_end_biome(&self, from: IVec3, target: Biome, max_blocks: i32) -> Option<IVec3> {
        let end = self.end.as_ref().filter(|_| target.is_end())?;
        let y = from.y.clamp(WORLD_MIN_Y + 1, WORLD_MAX_Y);
        for ring in 0..=(max_blocks / 32) {
            for dx in -ring..=ring {
                // Only the ring's edge: every row of its two sides, and the
                // two ends of the rows between.
                let step = if dx.abs() == ring { 1 } else { 2 * ring };
                for dz in (-ring..=ring).step_by(step.max(1) as usize) {
                    let at = IVec3::new(from.x + dx * 32, y, from.z + dz * 32);
                    if end.biome_at(at).name() == target.name() {
                        return Some(at);
                    }
                }
            }
        }
        None
    }

    /// The land's biome by its climate, for the search for a place to spawn:
    /// a world of one biome is one of seas and mountains all the same, and
    /// Java looks for land by climate too (`Climate.findSpawnPosition`).
    pub(super) fn land_biome(&self, x: i32, z: i32) -> Biome {
        self.natural_biome(&self.climate.sample(x, z))
    }

    /// How far apart the rings of the search for a place to spawn are, and
    /// the height its ground has to be under: seas are four times as wide in
    /// a Large Biomes world, and the same hills twice as high over the sea
    /// in an Amplified one.
    pub(super) fn spawn_search(&self) -> (f32, i32) {
        match self.terrain_options.kind {
            WorldKind::LargeBiomes => (64.0, 120),
            WorldKind::Amplified => (16.0, 177),
            _ => (16.0, 120),
        }
    }

    /// The highest ground from which trees and houses may reach into a chunk
    /// whose own is `own`. Amplified cliffs stand far enough over the next
    /// chunk for all that is on them to count as open sky there, so its
    /// chunks look at the ground round them too. Other worlds go by their own
    /// ground, as they always have.
    pub(super) fn highest_root(&self, cpos: IVec3, own: i32) -> i32 {
        if self.terrain_options.kind != WorldKind::Amplified {
            return own;
        }
        let round = (-1..=1).flat_map(|x| (-1..=1).map(move |z| IVec2::new(cpos.x + x, cpos.z + z)));
        round.map(|c| self.terrain_columns(c).max_h).max().unwrap_or(own)
    }

    /// Whether a structure that starts on `WORLD_SURFACE_WG` and is in no
    /// ocean's list may start over ground this high. No sea is of another
    /// biome in a world of one, and Java asks for nothing else.
    pub(in crate::world) fn dry_start(&self, height: i32) -> bool {
        height > self.sea_level() || self.sea_floor.is_some()
    }

    /// The noise an Overworld's climate and land are shaped from.
    pub(super) fn climate_noise(seed: u64, options: &WorldOptions) -> ClimateNoise {
        let shape = match options.kind {
            WorldKind::LargeBiomes => Shape::LargeBiomes,
            WorldKind::Amplified => Shape::Amplified,
            _ => Shape::Default,
        };
        ClimateNoise::shaped(seed, shape)
    }

    /// The chunk of an Overworld that isn't made of noise, without its ruined
    /// portals or buried treasure for what lays those out.
    pub(super) fn typed_chunk(&self, cpos: IVec3, portals: bool, treasure: bool) -> Option<ChunkData> {
        if self.shape != Dimension::Overworld {
            return None;
        }
        if let Some(flat) = &self.flat {
            return Some(self.flat_chunk(flat, cpos, portals, treasure));
        }
        match &self.terrain_options.kind {
            WorldKind::Debug => self.debug_chunk(cpos),
            _ => None,
        }
    }

    /// Whether this is Debug Mode's Overworld, in which nothing is made of
    /// noise and nothing grows, stands or spawns but its two grids.
    pub fn is_debug(&self) -> bool {
        self.terrain_options.kind == WorldKind::Debug && self.shape == Dimension::Overworld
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
