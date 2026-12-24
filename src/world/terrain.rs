//! Procedural terrain generation.
//!
//! Every chunk is generated independently from the seed (no cross-chunk
//! state), so generation parallelises trivially across worker threads.
//! Features that straddle chunk borders, such as trees, are placed
//! deterministically from hashed world coordinates and each chunk writes
//! only its own part of them.
//!
//! The Overworld follows Java 1.18+: climate noise picks one of ~50 biomes
//! (see [`super::biome`]) and shapes a surface from y = -64 up to peaks
//! above y = 200 (see [`super::climate`]). Underground, noise caves,
//! ravines and aquifers open the rock (see [`super::caves`]), deepslate
//! fills everything below y = 0, and lush and dripstone caves grow under
//! humid and far-inland ground. Each biome then gets its surface, trees,
//! plants, ocean vegetation, ice and snow.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock};

use glam::{IVec2, IVec3};
use rustc_hash::FxHashMap;

use super::block::Block;
use super::caves::{AquiferCell, AquiferCells, CaveNodes, Caves};
use super::chunk::{CHUNK_SIZE, CHUNK_SIZE_I, CHUNK_VOLUME, ChunkData, index};
use super::climate::ClimateNoise;
use super::gen_cache::GenCache;
use super::noise::{Perlin, hash_f, hash3};
use super::ore::{ChunkVeins, VeinNoise};
use super::overworld_blocks::{self as ob, Thickness};
use super::trees::{self, *};
use super::world_type::{StructureSet, StructureSets, WorldOptions};

pub use super::biome::{Biome, Climate};
pub use super::caves::LAVA_LEVEL;
pub use super::climate::SEA_LEVEL;

mod beard;
pub(in crate::world) use beard::{beard_reaches, beard_thin};
#[path = "biome_features.rs"]
mod biome_features;
mod biome_source;
pub(in crate::world) use biome_source::CustomBiomes;
mod density;
mod flat;
mod foreign_features;
mod foreign_structures;
#[path = "java_placed.rs"]
mod java_placed;
#[path = "java_plants.rs"]
mod java_plants;
#[path = "java_trees.rs"]
mod java_trees;
pub(in crate::world) use density::Carved;
#[cfg(test)]
mod gen5_tests;
#[cfg(test)]
pub(crate) mod golden_v5;
mod ice_caves;
#[cfg(test)]
mod m3_corpus;
#[cfg(test)]
mod noise_ground_tests;
#[cfg(test)]
mod noise_types_tests;
pub mod options;
#[cfg(test)]
mod order_tests;
#[cfg(test)]
mod portal_corpus;
mod sea_floor;
mod sulfur_caves;

const TREE_CELL: i32 = 5;
const TREE_REACH: i32 = trees::REACH;
const TREE_TOP: i32 = trees::TOP;
/// Lowest Overworld block.
const BOTTOM: i32 = super::chunk::WORLD_MIN_Y;
/// Margin of columns kept around a chunk so slopes can be measured.
const M: usize = 1;
const W: usize = CHUNK_SIZE + 2 * M;

#[derive(Clone, Copy, Debug)]
pub struct Column {
    pub height: i32,
    pub biome: Biome,
    /// Cold enough for the sea and rivers to freeze over.
    pub frozen: bool,
    pub climate: Climate,
}

/// Which version of the world generator made a world, saved as
/// `worldgen=<n>` in `level.txt`. Unmodified chunks are never saved, so a
/// world keeps its generation for life: changing what an existing world
/// generates would move terrain under builds and cut seams where saved
/// chunks meet regenerated ones. Generation-specific code checks
/// `generator.generation`; [`Generation::V1`]'s output is pinned by
/// `generated_chunk_hashes_stay_identical`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Generation {
    /// v0.12 and earlier: a climate heightmap with noise caves.
    V1 = 1,
    /// v0.13: density terrain with overhangs and the v0.13 features.
    V2 = 2,
    /// v0.14: generation 2's terrain with structures built from templates
    /// by the jigsaw assembler (villages first).
    V3 = 3,
    /// v0.15: generation 3 with woodland mansions and Java's village,
    /// trial chamber and ancient city template catalogues. Generation 3's
    /// output is pinned by `generation_3_chunk_hashes_stay_identical`.
    V4 = 4,
    /// v0.16: generation 4 with End cities and ships, poplar, cinnabar and
    /// sulfur, abandoned camps, nether gold ore, and Java's piece rules for
    /// dungeons, mineshafts, strongholds, fortresses, shipwrecks and
    /// monuments. Generation 4's Overworld, Nether and End output is pinned
    /// by `generation_4_chunk_hashes_stay_identical`, and generation 5's
    /// own by `generation_5_chunk_hashes_stay_identical`.
    V5 = 5,
    /// v1.0 (Track 8, GEN-04a and GEN-05g): generation 5 with Java 26.3's
    /// Nether placed features (ores, glowstone, springs, fire, mushrooms,
    /// blobs and the 26.3 vegetation and vine configurations) and bastions
    /// built from Java's full `bastion/*` pool catalogue. The Overworld and
    /// End generate as in generation 5.
    V6 = 6,
    /// v1.0 gap-closing build (2026-11-27): generation 6 with Java 26.3's
    /// End terrain (Track 4, GEN-04b: `EndIslandFunction` and the End noise
    /// router, see `world::end_islands`, its End biomes read from Java's
    /// island value) and the Nether's surfaces from Java 26.3's surface
    /// rules with its features placed in Java's decoration order on
    /// decorated terrain, one 16 × 16 chunk at a time (Track 5, GEN-04a,
    /// `world::nether_order`). The Overworld generates as in generation 6;
    /// generation 6's output is pinned by
    /// `generation_6_chunk_hashes_stay_identical`. Released with `1.0`
    /// (with the v1.0 second gap round's Overworld changes: R7's to R10's).
    V7 = 7,
    /// v1.1: generation 7 with Java 26.3's grove and snowy slopes surfaces
    /// (Track 2, PLY-02c: `material_rule/overworld/biome_surface/grove` and
    /// `snowy_slopes` and their `under_biome_surface` rules): powder snow
    /// where the `powder_snow` noise is between 0.35 and 0.6 on the top block
    /// and between 0.45 and 0.58 under it, and snow blocks on the rest of a
    /// grove's top; and each Java chunk's cave features (Track 6, GEN-02c:
    /// dripstone clusters, pointed dripstone, sculk, the sulfur caves' spikes
    /// and the lush caves' vegetation) placed over that chunk's ores, as
    /// Java's `underground_ores` step comes before them
    /// (`world::ore::ChunkVeins`). Generation 7 shipped with 1.0, so it
    /// keeps its own output, pinned by
    /// `generation_7_chunk_hashes_stay_identical`.
    V8 = 8,
    /// v1.2: generation 8 with Java 26.3's vine faces (Track 8, GEN-02c:
    /// `VinesFeature` and the trunk and leaf vine decorators give every
    /// face they set, and the jungle and swamp trees' vines take theirs),
    /// kelp and cave vine heads with Java's `age`, and the igloo's bed with
    /// its template's facing. Generation 8 shipped with v1.1, so it keeps
    /// its own output, pinned by `generation_8_chunk_hashes_stay_identical`.
    /// Other v1.2 tracks that change generated blocks add theirs here too.
    V9 = 9,
    /// v1.4: generation 9 with Java 26.3's archaeology outside ocean and
    /// trail ruins (Track 4, DEF-02): suspicious sand in desert pyramids'
    /// cellars and in desert wells, and trial chambers' decorated pots with
    /// Java's facings and their flow, guster and scrape sherds. Generation 9
    /// shipped with v1.2, so it keeps its own output, pinned by
    /// `generation_9_chunk_hashes_stay_identical`.
    V10 = 10,
    /// v1.9: generation 10 with Java 26.4's world generation (Track 5): the
    /// ice caves biome under cold oceans (its `ice_cave_bands` surface, its
    /// ores in stone or deepslate pockets, crevasses, large icicles, icicle
    /// clusters, ice crystals and snow layers), the Overworld's other ores
    /// kept out of ice caves and their stone form placed in tuff from y 4,
    /// mushroom patches on Java 26.4's surface predicate, and villages
    /// assembled with `snowy_shepherds_house_1`'s fixed entrance. Generation
    /// 10 shipped with v1.4, so it keeps its own output, pinned by
    /// `generation_10_chunk_hashes_stay_identical`.
    V11 = 11,
    /// v1.10: generation 11 with Track 8's world generation leftovers: the
    /// fallen trees, cacti, lily pads and forest rocks test their ground
    /// against the Java chunk's decorated terrain (`java_trees`), sulfur
    /// spring templates replace bedrock as Java's `TemplateFeature` does,
    /// Nether fossils pick from fourteen original templates with Java's
    /// sizes, ancient cities place Java's two skeleton skulls, and abandoned
    /// camps assemble from the full catalogue, with cushions, picking their
    /// structure as Java's `StructureSet` does. Generation 11 shipped with
    /// v1.9, so it keeps its own output, pinned by
    /// `generation_11_chunk_hashes_stay_identical`.
    V12 = 12,
}

impl Generation {
    /// What new worlds use.
    pub const LATEST: Generation = Generation::V12;
    /// The `level.txt` key.
    pub const KEY: &'static str = "worldgen";

    /// The generation recorded in a saved world's properties. Worlds saved
    /// before v0.13 have no key and are [`Generation::V1`]; a number this
    /// build doesn't know (a newer build's world) falls back to the latest.
    pub fn from_prop(value: Option<&str>) -> Generation {
        match value.map(|v| v.trim().parse::<u8>()) {
            None => Generation::V1,
            Some(Ok(1)) => Generation::V1,
            Some(Ok(2)) => Generation::V2,
            Some(Ok(3)) => Generation::V3,
            Some(Ok(4)) => Generation::V4,
            Some(Ok(5)) => Generation::V5,
            Some(Ok(6)) => Generation::V6,
            Some(Ok(7)) => Generation::V7,
            Some(Ok(8)) => Generation::V8,
            Some(Ok(9)) => Generation::V9,
            Some(Ok(10)) => Generation::V10,
            Some(Ok(11)) => Generation::V11,
            Some(Ok(12)) => Generation::V12,
            Some(_) => {
                log::warn!("unknown world generation {value:?}; using {:?}", Generation::LATEST);
                Generation::LATEST
            }
        }
    }

    pub fn number(self) -> u8 {
        self as u8
    }
}

/// Which world a generator, world or save belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Dimension {
    #[default]
    Overworld,
    Nether,
    End,
    Custom(super::custom_dimension::Custom),
}

impl Dimension {
    pub const BUILTINS: [Self; 3] = [Self::Overworld, Self::Nether, Self::End];

    /// Older numeric save fields reserve codes 0, 1 and 2 for these
    /// levels. Extra levels use their full resource key instead.
    pub fn builtin_code(self) -> Option<u8> {
        match self {
            Self::Overworld => Some(0),
            Self::Nether => Some(1),
            Self::End => Some(2),
            Self::Custom(_) => None,
        }
    }

    /// Save names of the three original worlds are stable. Extra levels
    /// are always written with their namespace.
    pub fn name(self) -> &'static str {
        match self {
            Dimension::Overworld => "overworld",
            Dimension::Nether => "nether",
            Dimension::End => "end",
            Dimension::Custom(d) => &d.definition().id,
        }
    }

    pub fn from_name(name: &str) -> Option<Dimension> {
        match name {
            "overworld" => Some(Self::Overworld),
            "nether" => Some(Self::Nether),
            "end" => Some(Self::End),
            _ => super::custom_dimension::lookup(name),
        }
    }

    /// Java's `WorldDimensions.keysInOrder` puts the built-ins first.
    /// Give pack levels a stable order with `Identifier.compareTo` (path,
    /// then namespace), irrespective of which players visited them first.
    pub fn level_order(self) -> (u8, &'static str, &'static str) {
        match self {
            Self::Overworld => (0, "", ""),
            Self::Nether => (1, "", ""),
            Self::End => (2, "", ""),
            Self::Custom(_) => {
                let (namespace, path) = self.name().split_once(':').expect("validated resource key");
                (3, path, namespace)
            }
        }
    }

    /// Resource identifiers for commands, packs and mods.
    pub fn id(self) -> &'static str {
        match self {
            Self::Overworld => "minecraft:overworld",
            Self::Nether => "minecraft:the_nether",
            Self::End => "minecraft:the_end",
            Self::Custom(_) => self.name(),
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match crate::datapack::bare(id) {
            "overworld" => Some(Self::Overworld),
            "the_nether" => Some(Self::Nether),
            "the_end" => Some(Self::End),
            _ if id.contains(':') => super::custom_dimension::lookup(id),
            _ => super::custom_dimension::lookup(&format!("minecraft:{id}")),
        }
    }

    /// A level's generator family. This says nothing about which level
    /// a player is in or where a portal should take them.
    pub fn shape(self) -> Self {
        match self {
            Self::Custom(d) => d.definition().terrain.shape,
            _ => self,
        }
    }

    /// The built-in environment used by the dimension type.
    pub fn environment(self) -> Self {
        match self {
            Self::Custom(d) => d.definition().rules.environment,
            _ => self,
        }
    }

    pub fn coordinate_scale(self) -> f64 {
        match self {
            Self::Nether => 8.0,
            Self::Custom(d) => d.definition().rules.scale,
            _ => 1.0,
        }
    }

    /// The other side of a Nether portal (`NetherPortalBlock.getPortalDestination`:
    /// the Overworld from the Nether, the Nether from anywhere else, the End
    /// included; v1.0 second gap round R9).
    pub fn other(self) -> Dimension {
        match self {
            Dimension::Nether => Dimension::Overworld,
            _ => Dimension::Nether,
        }
    }

    /// Legacy renderer predicate. Gameplay chooses weather, timelines and
    /// the skylight layer independently.
    pub fn has_sky(self) -> bool {
        self.can_have_weather()
    }

    /// `Level.canHaveWeather` excludes the End level by key, even though
    /// another level with its type can have weather.
    pub fn can_have_weather(self) -> bool {
        self.has_skylight() && !self.has_ceiling() && self != Self::End
    }

    pub fn has_ceiling(self) -> bool {
        match self {
            Self::Custom(d) => d.definition().rules.has_ceiling,
            _ => self == Self::Nether,
        }
    }

    /// Java's dimension `has_skylight` flag is separate from weather/daylight.
    /// The End has a skylight layer even though its visual sky has no sun.
    pub fn has_skylight(self) -> bool {
        match self {
            Self::Custom(d) => d.definition().rules.has_skylight,
            _ => self != Self::Nether,
        }
    }

    /// The dimension type's `visual/sky_light_factor` attribute (default 1.0):
    /// how much skylight contributes to what is rendered. It scales the
    /// shader's sky term only; gameplay skylight (`has_skylight`) is unchanged,
    /// so the End propagates skylight but renders none of it.
    pub fn visual_sky_light_factor(self) -> f32 {
        match self {
            Dimension::Overworld => 1.0,
            Dimension::Nether | Dimension::End => 0.0,
            Dimension::Custom(d) => d.definition().rules.sky_light_factor,
        }
    }

    /// Legacy dimension type ambient factor, retained as reference metadata.
    /// Java 26.3's client uses the environment `visual/ambient_light_color`
    /// directly instead of lifting each light level with this scalar.
    pub fn ambient_light(self) -> f32 {
        match self {
            Dimension::Overworld => 0.0,
            Dimension::Nether => 0.1,
            Dimension::End => 0.25,
            Dimension::Custom(d) => d.definition().rules.ambient_light,
        }
    }

    /// The dimension type's `visual/ambient_light_color` (`#0a0a0a`,
    /// `#302821`, `#3f473f`) as RGB fractions: added to the sky and block light in Java 26.3.
    pub fn ambient_light_color(self) -> [f32; 3] {
        const fn rgb(r: u8, g: u8, b: u8) -> [f32; 3] {
            [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
        }
        match self {
            Dimension::Overworld => rgb(0x0a, 0x0a, 0x0a),
            Dimension::Nether => rgb(0x30, 0x28, 0x21),
            Dimension::End => rgb(0x3f, 0x47, 0x3f),
            Dimension::Custom(d) => d.definition().rules.ambient_light_color,
        }
    }

    /// Lowest block y. Java's Overworld runs from -64; the Nether and the
    /// End start at 0.
    pub fn min_y(self) -> i32 {
        match self {
            Dimension::Overworld => super::chunk::WORLD_MIN_Y,
            Dimension::Nether | Dimension::End => 0,
            Dimension::Custom(d) => d.definition().rules.min_y,
        }
    }

    /// One past the highest block y: 320 in the Overworld, 256 elsewhere.
    pub fn max_y(self) -> i32 {
        match self {
            Dimension::Overworld => super::chunk::WORLD_MAX_Y,
            Dimension::Nether | Dimension::End => 256,
            Dimension::Custom(d) => d.definition().rules.max_y,
        }
    }

    /// v1.2 Track 4 (MOB-03e): Java's `logical_height` (`dimension_type`):
    /// 384 in the Overworld, 128 in the Nether (whose roof is at 128), 256
    /// in the End. Chorus fruit teleports stay below `min_y` plus this.
    pub fn logical_height(self) -> i32 {
        match self {
            Dimension::Overworld => 384,
            Dimension::Nether => 128,
            Dimension::End => 256,
            Dimension::Custom(d) => d.definition().rules.logical_height,
        }
    }

    /// Chunk rows of a column, bottom to top.
    pub fn chunk_rows(self) -> std::ops::Range<i32> {
        (self.min_y() >> super::chunk::CHUNK_BITS)..(self.max_y() >> super::chunk::CHUNK_BITS)
    }

    /// How many chunks a column holds.
    pub fn column_chunks(self) -> i32 {
        (self.max_y() - self.min_y()) >> super::chunk::CHUNK_BITS
    }

    /// Whether block height `y` is inside the world.
    pub fn contains_y(self, y: i32) -> bool {
        y >= self.min_y() && y < self.max_y()
    }
}

/// A column's vertical chunks share one immutable field. Spread the 512
/// fields over an 8×8 grid; each bucket keeps its eight newest locations.
type ColumnBucket = Mutex<VecDeque<(IVec2, Arc<OnceLock<Arc<ChunkColumns>>>)>>;
#[derive(Default)]
struct ColumnCache {
    buckets: [[ColumnBucket; 8]; 8],
}

impl ColumnCache {
    fn get(&self, pos: IVec2, build: impl FnOnce() -> Arc<ChunkColumns>) -> Arc<ChunkColumns> {
        let cell = {
            let mut bucket = self.buckets[(pos.y & 7) as usize][(pos.x & 7) as usize].lock().unwrap();
            if let Some((_, cell)) = bucket.iter().find(|(key, _)| *key == pos) {
                if let Some(columns) = cell.get() {
                    return Arc::clone(columns);
                }
                Arc::clone(cell)
            } else {
                if bucket.len() == 8 {
                    bucket.pop_front();
                }
                let cell = Arc::new(OnceLock::new());
                bucket.push_back((pos, Arc::clone(&cell)));
                cell
            }
        };
        // Workers needing the same field share the build while its cell is
        // in the bucket. Eight newer collisions can evict a cell mid-build:
        // its callers still get its field, and a later request builds again.
        // Other coordinates, even in this bucket, can start while it runs.
        // The dependencies go from structure-adapted fields to base fields to
        // raw noise only; a build that asked for its own field would hang.
        Arc::clone(cell.get_or_init(build))
    }

    /// The field at `pos`, if it is built and still kept.
    fn ready(&self, pos: IVec2) -> Option<Arc<ChunkColumns>> {
        let bucket = self.buckets[(pos.y & 7) as usize][(pos.x & 7) as usize].lock().unwrap();
        bucket.iter().find(|(key, _)| *key == pos).and_then(|(_, cell)| cell.get().cloned())
    }

    #[cfg(test)]
    fn clear(&self) {
        for bucket in self.buckets.iter().flatten() {
            bucket.lock().unwrap().clear();
        }
    }

    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.buckets.iter().flatten().all(|b| b.lock().unwrap().is_empty())
    }
}

#[derive(Clone)]
struct ChunkColumns {
    /// Columns of the chunk and a one-block ring around it, `[z][x]`.
    cols: [[Column; W]; W],
    max_h: i32,
    min_h: i32,
    /// Generation 2's density field (see [`density`]).
    relief: Option<Box<density::Relief>>,
}

impl ChunkColumns {
    #[inline]
    fn at(&self, x: usize, z: usize) -> &Column {
        &self.cols[z + M][x + M]
    }

    /// Largest height step to a neighbouring column (Java's steep rule).
    fn steepness(&self, x: usize, z: usize) -> i32 {
        let h = |dx: usize, dz: usize| self.cols[z + dz][x + dx].height;
        (h(2, 1) - h(0, 1)).abs().max((h(1, 2) - h(1, 0)).abs())
    }
}

/// Deterministic base terrain used by generation 3 structure placement.
/// Heights are top block coordinates, as Java's getBaseHeight minus one.
pub(super) struct StructureColumn {
    pub min_y: i32,
    pub blocks: Vec<Block>,
}
impl StructureColumn {
    pub fn get(&self, y: i32) -> Block {
        usize::try_from(y - self.min_y).ok().and_then(|i| self.blocks.get(i)).copied().unwrap_or(Block::AIR)
    }
    pub fn top(&self, ocean_floor: bool) -> i32 {
        self.blocks
            .iter()
            .rposition(|b| *b != Block::AIR && (!ocean_floor || b.is_solid()))
            .map_or(self.min_y - 1, |i| self.min_y + i as i32)
    }
}

/// Java chunks whose ore veins stay cached: a ring of chunk columns round
/// the edge of a wide view distance.
const ORE_VEINS: usize = 4096;
/// Aquifer cells (16 × 12 × 16 blocks) that stay cached, on the same scale.
const AQUIFER_CELLS: usize = 32768;

/// Generation 8's `powder_snow` noise seed salt.
const POWDER_SNOW_SALT: u64 = 0x90_5D3E_0008;

pub struct Generator {
    pub seed: u64,
    pub dimension: Dimension,
    /// Generator family, shared by every level using the same kind of land.
    pub shape: Dimension,
    /// The generator version this world was made with.
    pub generation: Generation,
    /// The original creation options, used to open sibling dimensions.
    root_options: Arc<WorldOptions>,
    /// What this dimension generates. A pack selects its own kind of land
    /// but respects the global Generate Structures switch.
    terrain_options: Arc<WorldOptions>,
    structures: StructureSets,
    sea_level: i32,
    /// v1.14 Track 14: a Superflat Overworld's land.
    flat: Option<flat::Flat>,
    /// The biome of the whole Overworld, in a world that has only one, and
    /// what its sea floor is made by.
    fixed_biome: Option<Biome>,
    /// Extra selectors on noise terrain. Fixed Overworlds can reuse the
    /// existing Single Biome hooks, whichever shape their noise has.
    biome_source: Option<CustomBiomes>,
    sea_floor: Option<sea_floor::SeaFloor>,
    /// Set for the Nether, which generates from its own noise.
    nether: Option<super::nether::NetherGen>,
    end: Option<super::end::EndGen>,
    /// The overworld's strongholds.
    pub strongholds: super::stronghold::Strongholds,
    /// Monster rooms are terrain features and can cross chunk boundaries.
    pub dungeons: super::dungeon::Dungeons,
    /// Amethyst geodes are laid out once and clipped into every chunk.
    pub geodes: super::geode::Geodes,
    /// v0.16 Track H: generation 5's sulfur springs, laid out like geodes.
    pub sulfur_springs: super::sulfur_springs::SulfurSprings,
    /// Abandoned mineshafts, placed per Java 16×16 chunk.
    pub mineshafts: super::mineshaft::Mineshafts,
    pub villages: super::village::Villages,
    /// Temples, huts, igloos, outposts, shipwrecks, ruins and monuments.
    pub temples: super::temples::Temples,
    pub relics: super::relics::Relics,
    pub trail_ruins: super::trail_ruins::TrailRuins,
    /// Generation 3 ancient cities in the deep dark (v0.16).
    pub ancient_cities: super::ancient_city::AncientCities,
    /// v0.16 Track C: generation 3 trial chambers.
    pub trial_chambers: super::trial_chambers::TrialChambers,
    pub ruined_portals: super::ruined_portal::RuinedPortals,
    pub buried_treasure: super::buried_treasure::BuriedTreasure,
    columns: ColumnCache,
    adapted_columns: ColumnCache,
    /// Generation 7 (v1.0 second gap round R7, GEN-02a): density fields
    /// before floating rock is taken out, which the floating test reads
    /// around each chunk column.
    raw_columns: ColumnCache,
    /// Generation 7 (v1.0 second gap round R7c): each Java chunk's
    /// decoration, computed once (`java_placed`).
    decorations: java_placed::DecorationCache,
    /// Generation 7's ore veins by Java chunk, worked out once.
    ore_veins: GenCache<(i32, i32), Arc<ChunkVeins>>,
    /// v1.14 Track 15: the features of another dimension's biome, in an
    /// Overworld that is one everywhere.
    foreign: foreign_features::Caches,
    foreign_structures: foreign_structures::Structures,
    vein_noise: VeinNoise,
    /// Generation 2's aquifer cells, worked out once.
    aquifer_cells: GenCache<IVec3, AquiferCell>,
    climate: ClimateNoise,
    caves: Caves,
    /// Generation 8 (v1.1 Track 2): Java's `powder_snow` noise (first
    /// octave -6, four octaves of 1; under FE-01 its permutations are
    /// VoxelCraft's, from the seed), which places powder snow in groves and
    /// on snowy slopes.
    powder_snow: super::nether_biome::NormalNoise,
    /// Generation 11 (v1.9 Track 5): Java 26.4's `ice_cave_gradient` noise
    /// (first octave -4, amplitudes 1, 0, 1; FE-01 permutations), which
    /// bands the ice caves' stone (`ice_caves`).
    ice_cave_gradient: super::nether_biome::NormalNoise,
    /// Surface patches: podzol, gravel, coarse dirt, moss.
    patch: Perlin,
    /// Badlands hoodoos, icebergs and other column features.
    feature: Perlin,
    /// Generation 3's stand-in for Java's `surface_swamp` noise (FE-01).
    swamp: Perlin,
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Badlands strata, bottom to top, as terracotta colours (see
/// [`Block::terracotta`]); the pattern repeats every `BANDS.len()` blocks.
const BANDS: [u8; 16] = [1, 1, 0, 2, 0, 0, 3, 1, 0, 4, 0, 5, 0, 1, 6, 0];

/// Natural rock that cave plants and surface rules may cover.
fn is_rock(b: Block) -> bool {
    matches!(b, Block::STONE | Block::DEEPSLATE | Block::GRANITE | Block::DIORITE | Block::ANDESITE | Block::TUFF)
        || b == Block::DIRT
        || b == Block::GRAVEL
}

/// v0.16 Track E: generation 5's mineshaft placement reads biomes and the
/// `WORLD_SURFACE_WG` height here.
impl super::mineshaft::ShaftTerrain for Generator {
    fn biome(&self, p: IVec3) -> Biome {
        self.structure_biome(p)
    }

    fn surface(&self, x: i32, z: i32) -> i32 {
        self.structure_column(x, z).top(false) + 1
    }

    fn allowed(&self) -> bool {
        self.shape == Dimension::Overworld && self.allows(StructureSet::Mineshafts)
    }

    fn sea_level(&self) -> i32 {
        self.sea_level
    }

    fn lowest_y(&self) -> i32 {
        Generator::lowest_y(self)
    }

    fn flat_ground(&self) -> Option<i32> {
        self.flat.as_ref().map(|f| f.column().height)
    }

    fn flat_fluid(&self, lo: i32, hi: i32) -> bool {
        self.flat.as_ref().is_some_and(|f| (lo..=hi).any(|y| f.layer(y).is_fluid()))
    }
}

impl Generator {
    pub fn new(seed: u64) -> Self {
        Self::for_dimension(seed, Dimension::Overworld)
    }

    /// The Nether's generator, in the Nether.
    pub(super) fn nether_gen(&self) -> Option<&super::nether::NetherGen> {
        self.nether.as_ref()
    }

    /// A generator of the [latest](Generation::LATEST) generation.
    pub fn for_dimension(seed: u64, dimension: Dimension) -> Self {
        Self::with_generation(seed, dimension, Generation::LATEST)
    }

    /// A generator of a world with the default options.
    pub fn with_generation(seed: u64, dimension: Dimension, generation: Generation) -> Self {
        Self::with_options(seed, dimension, generation, Arc::default())
    }

    /// The generator of one dimension of a world.
    pub fn with_options(seed: u64, dimension: Dimension, generation: Generation, options: Arc<WorldOptions>) -> Self {
        let root_options = options;
        let shape = dimension.shape();
        let options = match dimension {
            Dimension::Custom(d) => Arc::new(WorldOptions {
                kind: d.definition().terrain.kind.clone(),
                structures: root_options.structures,
            }),
            _ => root_options.clone(),
        };
        let biomes = CustomBiomes::new(dimension, seed);
        let source = biomes.filter(|s| s.terrain().explicit());
        let structures = match source {
            Some(s) => options::sets_for_biomes(options.structure_sets(shape), s.terrain().possible()),
            None => options::structure_sets(&options, shape),
        };
        let flat = flat::Flat::of(&options, shape);
        let fixed_biome = options::fixed_biome(&options, shape)
            .or_else(|| source.filter(|_| shape == Dimension::Overworld)?.terrain().fixed());
        let p = |salt: u64| Perlin::new(seed ^ salt.wrapping_mul(0x2545_F491_4F6C_DD1D));
        Self {
            seed,
            dimension,
            shape,
            root_options,
            generation,
            structures,
            sea_level: options::sea_level(&options, shape),
            fixed_biome,
            biome_source: biomes.filter(|_| fixed_biome.is_none()),
            sea_floor: (fixed_biome.is_some() || shape == Dimension::Overworld && source.is_some())
                .then(|| sea_floor::SeaFloor::new(seed)),
            nether: (shape == Dimension::Nether)
                .then(|| super::nether::NetherGen::with_structures(seed, generation, structures).with_biomes(source)),
            end: (shape == Dimension::End)
                .then(|| super::end::EndGen::with_structures(seed, generation, structures).with_biomes(source)),
            strongholds: super::stronghold::Strongholds::with_ring_seed(
                seed,
                if flat.is_some() { 0 } else { seed },
                generation,
            ),
            dungeons: super::dungeon::Dungeons::new(seed),
            geodes: super::geode::Geodes::new(seed),
            sulfur_springs: super::sulfur_springs::SulfurSprings::new(seed),
            mineshafts: super::mineshaft::Mineshafts::with_generation(seed, generation),
            villages: super::village::Villages::new(seed),
            temples: super::temples::Temples::new(seed),
            relics: super::relics::Relics::new(seed),
            trail_ruins: super::trail_ruins::TrailRuins::new(seed),
            ancient_cities: super::ancient_city::AncientCities::new(seed),
            trial_chambers: super::trial_chambers::TrialChambers::new(seed),
            ruined_portals: super::ruined_portal::RuinedPortals::new(seed),
            buried_treasure: super::buried_treasure::BuriedTreasure::new(seed),
            columns: ColumnCache::default(),
            adapted_columns: ColumnCache::default(),
            raw_columns: ColumnCache::default(),
            decorations: Default::default(),
            ore_veins: GenCache::new(ORE_VEINS),
            foreign: Default::default(),
            foreign_structures: foreign_structures::Structures::new(seed, generation, fixed_biome, structures),
            vein_noise: VeinNoise::new(seed),
            aquifer_cells: GenCache::new(AQUIFER_CELLS),
            climate: Self::climate_noise(seed, &options),
            // Only the Overworld's biomes list the canyon carver.
            caves: Caves::new(seed).with_ravines(fixed_biome.is_none_or(Biome::is_overworld)),
            patch: p(31),
            feature: p(32),
            swamp: p(33),
            powder_snow: super::nether_biome::NormalNoise::new(seed ^ POWDER_SNOW_SALT, -6, &[1.0; 4]),
            ice_cave_gradient: ice_caves::gradient(seed),
            flat,
            terrain_options: options,
        }
    }

    /// Generation 8 (v1.1 Track 2): Java's `powder_snow` surface rules for
    /// the grove and snowy slopes: whether the `powder_snow` noise at
    /// `(x, 0, z)` (`NoiseThresholdConditionSource`) lies in the top
    /// block's range (0.35 to 0.6, `powder_snow_surface`) or, `under`, the
    /// narrower range of the blocks below it (0.45 to 0.58,
    /// `powder_snow_under_surface`). Never before generation 8 or in other
    /// biomes.
    pub(super) fn powder_snow_at(&self, biome: Biome, x: i32, z: i32, under: bool) -> bool {
        if self.generation < Generation::V8 || !matches!(biome, Biome::Grove | Biome::SnowySlopes) {
            return false;
        }
        let (min, max) = if under { (0.45, 0.58) } else { (0.35, 0.6) };
        let n = self.powder_snow.sample(f64::from(x), 0.0, f64::from(z));
        (min..=max).contains(&n)
    }

    pub(super) fn structure_column(&self, x: i32, z: i32) -> StructureColumn {
        if let Some(flat) = &self.flat {
            return flat.structure_column();
        }
        if let Some(n) = &self.nether { n.structure_column(x, z) } else { self.structure_column_v2(x, z) }
    }

    /// The End's layout (pillars, exit portal), in the End only.
    pub fn end(&self) -> Option<&super::end::EndGen> {
        self.end.as_ref()
    }

    /// The Nether biome of column `(x, z)`, when this is a Nether generator.
    pub fn nether_biome(&self, x: i32, z: i32) -> Option<super::nether_biome::NetherBiome> {
        Some(self.nether.as_ref()?.biomes.biome(x, z))
    }

    /// The Nether biome at block `p` as `BiomeManager.getBiome` returns it
    /// (fuzzy zoom), for gameplay queries.
    pub fn nether_biome_at(&self, p: IVec3) -> Option<super::nether_biome::NetherBiome> {
        Some(self.nether.as_ref()?.biomes.zoomed(p.x, p.y, p.z))
    }

    /// Nearest column of a Nether biome (`/locate biome` in the Nether).
    pub fn nearest_nether_biome(
        &self,
        origin: IVec3,
        target: super::nether_biome::NetherBiome,
        max_blocks: i32,
    ) -> Option<IVec3> {
        if let Some(source) = self.biome_source.filter(|_| self.nether.is_some()) {
            return source.locate(self, origin, Biome::from_name(target.name())?, max_blocks);
        }
        self.nether.as_ref()?.biomes.nearest(origin, target, max_blocks)
    }

    /// Nearest Nether fortress, in the Nether and an Overworld of its biomes.
    pub fn nearest_fortress(&self, p: glam::IVec2) -> Option<IVec3> {
        self.fortresses()?.nearest(p)
    }

    /// Nearest bastion remnant, in the Nether and an Overworld of its biomes.
    pub fn nearest_bastion(&self, p: IVec2) -> Option<IVec3> {
        self.fortresses()?.bastions.nearest(p)
    }

    /// Nearest generation-3 Nether fossil, absent in the End and in an
    /// Overworld that isn't a soul sand valley.
    pub fn nearest_nether_fossil(&self, p: IVec2, max_blocks: i32) -> Option<IVec3> {
        let Some(nether) = &self.nether else { return self.nearest_foreign_fossil(p, max_blocks) };
        nether.fossils.nearest(nether, p, max_blocks)
    }

    /// The biome at a block: a cave biome underground where one grows,
    /// otherwise the column's surface biome.
    pub fn biome_at(&self, p: IVec3) -> Biome {
        if let Some(biome) = self.fixed_biome() {
            return biome;
        }
        if let Some(source) = self.biome_source {
            return source.block(self, p);
        }
        // Only a cave biome needs the surface's height, and a column's
        // density field costs thousands of times its climate: explorer maps
        // and structure searches ask for biomes far from any chunk.
        if self.density_terrain() && self.ready_columns(p.x, p.z).is_none() {
            let climate = self.climate.sample(p.x, p.z);
            if !self.may_hold_cave_biome(&climate, p.y) {
                return self.biome_in(&climate);
            }
        }
        let col = self.column(p.x, p.z);
        self.cave_biome_in(&col.climate, col.height, p.y).unwrap_or(col.biome)
    }

    /// The same Overworld biome query with the original terrain height
    /// retained by the loaded world, without rebuilding a density field.
    pub(super) fn biome_at_height(&self, p: IVec3, height: i32) -> Biome {
        if let Some(biome) = self.fixed_biome() {
            return biome;
        }
        if let Some(source) = self.biome_source {
            return source.block(self, p);
        }
        let climate = self.climate.sample(p.x, p.z);
        self.cave_biome_in(&climate, height, p.y).unwrap_or_else(|| self.biome_in(&climate))
    }

    /// Original, unadapted Overworld heights for gameplay biome queries.
    /// Workers compute these alongside foliage; they live with the loaded
    /// column, so generation-cache eviction and player edits cannot change them.
    pub(crate) fn biome_heights(&self, pos: IVec2) -> Option<Box<[i16; CHUNK_SIZE * CHUNK_SIZE]>> {
        if self.shape != Dimension::Overworld {
            return None;
        }
        let columns = self.chunk_columns(pos);
        Some(Box::new(std::array::from_fn(|i| columns.at(i % CHUNK_SIZE, i / CHUNK_SIZE).height as i16)))
    }

    /// Nearest column of `target`, searching outward from `origin` in 32-block
    /// steps (Java `/locate biome` uses a similar spiral; capped for speed).
    /// Cave biomes are found 40 blocks under the surface.
    pub fn nearest_biome(&self, origin: IVec2, target: Biome, max_blocks: i32) -> Option<IVec3> {
        if self.shape != Dimension::Overworld {
            return None;
        }
        if let Some(source) = self.biome_source {
            let h = self.column(origin.x, origin.y).height.max(self.sea_surface()) + 1;
            return source.locate(self, IVec3::new(origin.x, h, origin.y), target, max_blocks);
        }
        // `FixedBiomeSource.findClosestBiome3d`: here or nowhere.
        if let Some(biome) = self.fixed_biome() {
            let y = self.column(origin.x, origin.y).height.max(self.sea_surface()) + 1;
            return (biome == target).then_some(IVec3::new(origin.x, y, origin.y));
        }
        // GEN-02: the deep dark (generation 2) lies far under the surface.
        let deep = target == Biome::DeepDark;
        if deep && self.generation < Generation::V2 {
            return None;
        }
        // Climate alone decides other biomes: generation 2 heights cost a
        // density field per chunk column, so only the find reads one.
        let here = |x, z| {
            if deep {
                let c = self.column(x, z);
                return super::deep_dark::locate_y(&c.climate, c.height).is_some();
            }
            let climate = self.climate.sample(x, z);
            if target.is_cave() {
                self.cave_biome_under(&climate, 40) == Some(target)
            } else {
                self.biome_in(&climate) == target
            }
        };
        let found = |x, z| {
            let c = self.column(x, z);
            let y = if deep {
                super::deep_dark::locate_y(&c.climate, c.height).unwrap_or(c.height)
            } else if target.is_cave() {
                c.height - 40
            } else {
                c.height + 1
            };
            IVec3::new(x, y, z)
        };
        if here(origin.x, origin.y) {
            return Some(found(origin.x, origin.y));
        }
        let steps = (max_blocks / 32).max(1);
        for ring in 1..=steps {
            for dx in -ring..=ring {
                for dz in -ring..=ring {
                    if dx.abs() != ring && dz.abs() != ring {
                        continue;
                    }
                    let (x, z) = (origin.x + dx * 32, origin.y + dz * 32);
                    if here(x, z) {
                        return Some(found(x, z));
                    }
                }
            }
        }
        None
    }

    /// Surface height and biome of a world column.
    pub fn column(&self, x: i32, z: i32) -> Column {
        if let Some(source) = self.biome_source
            && self.nether.is_some()
        {
            let height = super::nether::ROOF;
            return Column {
                height,
                biome: source.block(self, IVec3::new(x, height, z)),
                frozen: false,
                climate: Climate::default(),
            };
        }
        if let Some(end) = &self.end {
            let height = end.column(x, z).map_or(-1, |(top, _)| top);
            return Column {
                height,
                biome: self.biome_source.map_or(Biome::Plains, |s| s.block(self, IVec3::new(x, height, z))),
                frozen: false,
                climate: Climate::default(),
            };
        }
        if let Some(flat) = &self.flat {
            return flat.column();
        }
        if let Some(column) = self.debug_column() {
            return column;
        }
        if self.density_terrain() {
            return self.column_v2(x, z);
        }
        let climate = self.climate.sample(x, z);
        let mut h = self.climate.height(&climate, x, z);
        let biome = self
            .biome_source
            .map_or_else(|| self.biome_in(&climate), |s| s.block(self, IVec3::new(x, h.floor() as i32, z)));
        let (fx, fz) = (x as f32, z as f32);
        if biome.is_badlands() && h > SEA_LEVEL as f32 + 6.0 {
            // Badlands: terraced cliffs, and in eroded badlands spires.
            let t = h / 7.0;
            let terraced = (t.floor() + smoothstep(0.6, 0.9, t.fract())) * 7.0;
            h = h + (terraced - h) * 0.8;
            if biome == Biome::ErodedBadlands {
                let n = self.feature.fbm2(fx / 11.0, fz / 11.0, 2);
                h += ((n - 0.18) * 70.0).clamp(0.0, 16.0);
            }
        }
        let height = (h as i32).clamp(BOTTOM + 6, 300);
        let mut col = Column { height, biome, frozen: biome.is_cold(), climate };
        self.set_surface_biome(&mut col, x, z);
        col
    }

    /// v1.2 Track 9: the biome colour id ([`super::biome_tint`]) of every
    /// column in chunk column `(cx, cz)`, indexed `x + z * CHUNK_SIZE`: the
    /// surface biome in the Overworld, the Nether biome in the Nether and
    /// `the_end` in the End. Biome Blend averages them per block (it
    /// replaces the dithered colour groups each column used to sample a
    /// few blocks off).
    pub fn tint_biomes(&self, cx: i32, cz: i32) -> Box<[u8; CHUNK_SIZE * CHUNK_SIZE]> {
        use super::biome_tint;
        if self.nether.is_some() {
            return Box::new(std::array::from_fn(|i| {
                let (x, z) = (cx * CHUNK_SIZE_I + (i % CHUNK_SIZE) as i32, cz * CHUNK_SIZE_I + (i / CHUNK_SIZE) as i32);
                self.nether_biome(x, z).map_or_else(biome_tint::the_end, biome_tint::nether)
            }));
        }
        if self.shape == Dimension::End {
            return Box::new([biome_tint::the_end(); CHUNK_SIZE * CHUNK_SIZE]);
        }
        let columns = self.chunk_columns(IVec2::new(cx, cz));
        Box::new(std::array::from_fn(|i| biome_tint::overworld(columns.at(i % CHUNK_SIZE, i / CHUNK_SIZE).biome)))
    }

    /// Where snow starts in every column of chunk column `(cx, cz)`,
    /// indexed `x + z * CHUNK_SIZE`: Java's biome temperature falls below
    /// 0.15 from this height up (it cools above [`Self::snow_level`]). `i16::MIN` means
    /// snow at any height, `i16::MAX` a dry biome with no precipitation.
    pub fn snow_lines(&self, cx: i32, cz: i32) -> Box<[i16; CHUNK_SIZE * CHUNK_SIZE]> {
        let mut out = Box::new([i16::MAX; CHUNK_SIZE * CHUNK_SIZE]);
        if self.shape != Dimension::Overworld || !self.dimension.can_have_weather() {
            return out;
        }
        let columns = self.chunk_columns(IVec2::new(cx, cz));
        let snow_level = self.snow_level() as f32;
        for (i, line) in out.iter_mut().enumerate() {
            let biome = columns.at(i % CHUNK_SIZE, i / CHUNK_SIZE).biome;
            *line = if biome.is_dry() {
                i16::MAX
            } else if biome.is_cold() {
                i16::MIN
            } else {
                // t - (y - snow_level) * 0.05 / 40 < 0.15
                (snow_level + (biome.temperature() - 0.15) * 800.0).min(i16::MAX as f32 - 1.0) as i16
            };
        }
        out
    }

    /// The surface biome of column `(x, z)`, as [`Generator::column`] gives
    /// it, without working out the height.
    pub fn surface_biome(&self, x: i32, z: i32) -> Biome {
        if self.biome_source.is_some() {
            return self.column(x, z).biome;
        }
        if self.end.is_some() { Biome::Plains } else { self.climate_biome(x, z) }
    }

    /// The biome alone, without the height (cheaper than [`Generator::column`]).
    fn climate_biome(&self, x: i32, z: i32) -> Biome {
        if self.biome_source.is_some() {
            return self.column(x, z).biome;
        }
        self.fixed_biome().unwrap_or_else(|| self.biome_in(&self.climate.sample(x, z)))
    }

    /// Whether a column under water gets a patch of clay on its floor.
    /// Java 26.3 `SurfaceRuleData.overworld`, first floor rules: in a swamp a
    /// floor at y 62 (`y_above` 62 and not 63), in a mangrove swamp one at y
    /// 60 to 62 (`y_above` 60 and not 63), becomes water where the
    /// `surface_swamp` noise is at least 0. Generation 3 only. The noise is
    /// original (FE-01) at Java's scale: one octave at first octave -2, so
    /// a quarter of a cycle per block, sampled in x and z, about half of it
    /// at or above 0. The offset keeps lattice zeros off block positions.
    pub(super) fn swamp_pool(&self, biome: Biome, y: i32, x: i32, z: i32) -> bool {
        let lowest = match biome {
            Biome::Swamp => SEA_LEVEL - 1,
            Biome::MangroveSwamp => SEA_LEVEL - 3,
            _ => return false,
        };
        self.generation >= Generation::V3
            && (lowest..SEA_LEVEL).contains(&y)
            && self.swamp.noise2(x as f32 * 0.25 + 0.513_7, z as f32 * 0.25 + 0.239_1) >= 0.0
    }

    fn clay_patch(&self, x: i32, z: i32) -> bool {
        hash3(x >> 2, 0, z >> 2, self.seed ^ 0xC1A).is_multiple_of(7) && hash_f(x, 1, z, self.seed ^ 0xC1B) < 0.8
    }

    fn patch_at(&self, x: i32, z: i32) -> f32 {
        self.patch.fbm2(x as f32 / 18.0, z as f32 / 18.0, 2)
    }

    /// The block at the very top of a column, before caves and decoration.
    /// `steep` is the largest height step to a neighbour.
    fn surface_block(&self, col: Column, x: i32, z: i32, steep: i32) -> Block {
        use Biome::*;
        let y = col.height;
        if self.swamp_pool(col.biome, y, x, z) {
            return Block::WATER;
        }
        // The sea fills open cells up to y 62, so ground at 62 is dry.
        // Generation 3 gives swamp ground there the dry surface (grass),
        // as Java's surface rule does; earlier generations keep dirt.
        // So has a world of one biome, whatever it is.
        let explicit = self.sea_floor.is_some();
        if explicit && sea_floor::under_sea(y) {
            return self.sea_floor(col.biome, y, 0, (x, z), steep >= 4).unwrap_or(Block::STONE);
        }
        let wet = !explicit && y < SEA_LEVEL - (self.generation >= Generation::V3 && col.biome == Swamp) as i32;
        let patch = self.patch_at(x, z);
        if wet && col.biome.is_watery() && y >= SEA_LEVEL - 6 && self.clay_patch(x, z) {
            return Block::CLAY;
        }
        if wet {
            return match col.biome {
                WarmOcean | LukewarmOcean | DeepLukewarmOcean | Beach | MushroomFields => Block::SAND,
                b if b.is_deep_ocean() => Block::GRAVEL,
                b if b.is_ocean() => {
                    if y >= SEA_LEVEL - 10 && patch > -0.2 {
                        Block::SAND
                    } else {
                        Block::GRAVEL
                    }
                }
                River | FrozenRiver => {
                    if y < SEA_LEVEL - 3 && patch < 0.0 {
                        Block::GRAVEL
                    } else {
                        Block::SAND
                    }
                }
                Swamp => Block::DIRT,
                MangroveSwamp => ob::MUD,
                Desert => Block::SAND,
                b if b.is_badlands() => Block::RED_SAND,
                _ => {
                    if y >= SEA_LEVEL - 3 {
                        Block::SAND
                    } else {
                        Block::GRAVEL
                    }
                }
            };
        }
        let mountain = col.biome.is_mountain() || col.biome.is_peak();
        // Java's grove rule has no steep face (its snowy slopes' does), so
        // generation 8's groves keep their snow there.
        let grove_v8 = col.biome == Grove && self.generation >= Generation::V8;
        if steep >= 4 && (mountain || col.biome == StonyShore) && !grove_v8 {
            return if col.biome == FrozenPeaks { super::gadgets::PACKED_ICE } else { Block::STONE };
        }
        match col.biome {
            Beach | Desert => Block::SAND,
            SnowyBeach => Block::SAND,
            WarmOcean if explicit => Block::SAND,
            // No climate puts these at the surface (`overworld/biome_surface`;
            // the strata of two of them come later).
            DripstoneCaves | SulfurCaves | IceCaves => Block::STONE,
            StonyShore => {
                if patch > 0.3 {
                    Block::GRAVEL
                } else {
                    Block::STONE
                }
            }
            b if b.is_badlands() => {
                if b == WoodedBadlands && y > 96 {
                    if patch > 0.0 { ob::COARSE_DIRT } else { Block::GRASS }
                } else if y < SEA_LEVEL + 14 || hash_f(x, 2, z, self.seed ^ 0xBAD) < 0.3 {
                    Block::RED_SAND
                } else {
                    self.stratum(y)
                }
            }
            MushroomFields => ob::MYCELIUM,
            MangroveSwamp => ob::MUD,
            // R7b: Java's ice spikes surface rule lays snow blocks, which
            // Java's `ice_spike` and `ice_patch` stand on (generation 7).
            IceSpikes if self.generation >= Generation::V7 => Block::SNOW,
            // Generation 8 (v1.1 Track 2): Java's grove and snowy slopes
            // rules: powder snow, else a snow block.
            Grove | SnowySlopes if self.powder_snow_at(col.biome, x, z, false) => super::scaffolding::POWDER_SNOW,
            Grove if self.generation >= Generation::V8 => Block::SNOW,
            JaggedPeaks | SnowySlopes => Block::SNOW,
            FrozenPeaks => {
                if patch > 0.1 {
                    super::gadgets::PACKED_ICE
                } else {
                    Block::SNOW
                }
            }
            StonyPeaks => {
                if patch > 0.25 {
                    Block::CALCITE
                } else {
                    Block::STONE
                }
            }
            WindsweptGravellyHills => {
                if patch > -0.1 {
                    Block::GRAVEL
                } else if patch > -0.4 {
                    Block::STONE
                } else {
                    Block::GRASS
                }
            }
            WindsweptHills if patch > 0.35 => Block::STONE,
            OldGrowthPineTaiga | OldGrowthSpruceTaiga => {
                if patch > 0.25 {
                    ob::COARSE_DIRT
                } else if patch > -0.15 {
                    ob::PODZOL
                } else {
                    Block::GRASS
                }
            }
            BambooJungle if patch > 0.2 => ob::PODZOL,
            PaleGarden if patch > 0.35 => ob::PALE_MOSS_BLOCK,
            _ if col.biome.temperature_at(y) < 0.15 => Block::SNOWY_GRASS,
            _ => Block::GRASS,
        }
    }

    fn filler_block(&self, col: Column, y: i32) -> Block {
        use Biome::*;
        match col.biome {
            b if self.sea_floor.is_some() && b.is_watery() && b != WarmOcean => Block::DIRT,
            Beach | SnowyBeach | WarmOcean | LukewarmOcean | DeepLukewarmOcean => Block::SAND,
            b if b.is_ocean() || b.is_river() => {
                if col.height >= SEA_LEVEL - 10 {
                    Block::SAND
                } else {
                    Block::GRAVEL
                }
            }
            Desert => {
                if y > col.height - 4 {
                    Block::SAND
                } else {
                    Block::SANDSTONE
                }
            }
            b if b.is_badlands() => {
                if y > col.height - 2 && col.height < SEA_LEVEL + 14 {
                    Block::RED_SAND
                } else {
                    self.stratum(y)
                }
            }
            MangroveSwamp => ob::MUD,
            JaggedPeaks | SnowySlopes | FrozenPeaks if y > col.height - 3 => Block::SNOW,
            StonyShore | StonyPeaks | JaggedPeaks | FrozenPeaks | SnowySlopes | WindsweptGravellyHills => Block::STONE,
            DripstoneCaves | SulfurCaves | IceCaves => Block::STONE,
            _ => Block::DIRT,
        }
    }

    /// The terracotta band at height `y` in badlands.
    fn stratum(&self, y: i32) -> Block {
        let shift = (self.seed % BANDS.len() as u64) as i32;
        Block::terracotta(BANDS[(y + shift).rem_euclid(BANDS.len() as i32) as usize])
    }

    /// How deep the surface and filler layers go before stone.
    fn soil_depth(col: Column) -> i32 {
        match col.biome {
            Biome::Desert => 7,
            // Strata run down to below sea level so whole cliffs are banded.
            b if b.is_badlands() => (col.height - SEA_LEVEL + 6).max(4),
            _ => 4,
        }
    }

    /// Block entities generated structures put in the chunk at `cpos`
    /// (fortress spawners and loot chests).
    pub fn structure_features(&self, cpos: IVec3) -> Vec<(IVec3, super::fortress::Feature)> {
        if self.is_debug() {
            return Vec::new();
        }
        let mut features = match (&self.nether, self.shape) {
            (Some(n), _) => n.fortresses.features(cpos),
            (None, Dimension::Overworld) => {
                let mut features = self.strongholds.features(self, cpos);
                // A flat world leaves out the steps of the monster rooms and
                // desert wells.
                if self.flat.is_none() {
                    features.extend(self.dungeons.features(self, cpos));
                }
                features.extend(self.mineshafts.features(self, cpos));
                features.extend(self.villages.features(self, cpos));
                features.extend(self.temples.features(self, cpos));
                features.extend(self.foreign_structure_chests(cpos));
                features
            }
            // v0.16 Track A: generation 5's End city chests.
            (None, Dimension::End) => self.end.as_ref().map_or(Vec::new(), |e| e.structure_features(cpos)),
            _ => Vec::new(),
        };
        if self.generation >= Generation::V3 {
            features.extend(self.ancient_cities.features(self, cpos));
            match &self.nether {
                Some(n) if self.generation >= Generation::V7 => {
                    features.extend(super::nether_order::structure_chests(n, cpos));
                }
                _ => features.extend(self.ruined_portals.features(self, cpos)),
            }
            features.extend(self.buried_treasure.features(self, cpos));
            features.extend(self.trial_chambers.features(self, cpos));
            // v1.0 Track 5: trail ruins' suspicious gravel.
            features.extend(self.trail_ruins.features(self, cpos));
            // v1.4 Track 4: desert wells' suspicious sand.
            if self.flat.is_none() {
                features.extend(self.relics.features(self, cpos));
            }
        }
        features
    }

    /// Whether `p` lies in a generation 3 ancient city, where nothing spawns
    /// naturally.
    pub fn in_ancient_city(&self, p: IVec3) -> bool {
        self.ancient_cities.contains(self, p)
    }

    /// Whether `p` lies inside a generated structure where its own mobs
    /// spawn (Nether fortresses).
    pub fn in_fortress(&self, p: IVec3) -> bool {
        self.fortresses().is_some_and(|f| f.inside(p))
    }

    /// v0.16 Track E: whether `p` lies in a fortress's whole bounding box
    /// (the union of its pieces, `StructureStart.getBoundingBox`).
    pub fn in_fortress_bounds(&self, p: IVec3) -> bool {
        self.fortresses().is_some_and(|f| f.within_bounds(p))
    }

    /// Bastion remnants within `r` blocks of `p`, where the biomes are the
    /// Nether's.
    pub fn bastions_near(&self, p: IVec3, r: i32) -> Vec<Arc<super::bastion::Bastion>> {
        self.fortresses().map_or(Vec::new(), |f| f.bastions.around(IVec2::new(p.x, p.z), r))
    }

    fn chunk_columns(&self, pos: IVec2) -> Arc<ChunkColumns> {
        if let Some(flat) = &self.flat {
            return flat.columns();
        }
        self.columns.get(pos, || Arc::new(self.build_columns(pos)))
    }

    /// The chunk column around block column `(x, z)`, if it is cached.
    fn ready_columns(&self, x: i32, z: i32) -> Option<Arc<ChunkColumns>> {
        self.columns.ready(IVec2::new(x.div_euclid(CHUNK_SIZE_I), z.div_euclid(CHUNK_SIZE_I)))
    }

    fn build_columns(&self, pos: IVec2) -> ChunkColumns {
        if self.density_terrain() {
            return self.chunk_columns_v2(pos);
        }
        let base = IVec3::new(pos.x * CHUNK_SIZE_I, 0, pos.y * CHUNK_SIZE_I) - IVec3::new(M as i32, 0, M as i32);
        let blank = Column { height: 0, biome: Biome::Plains, frozen: false, climate: Climate::default() };
        let mut cols = [[blank; W]; W];
        let mut max_h = i32::MIN;
        let mut min_h = i32::MAX;
        for (z, row) in cols.iter_mut().enumerate() {
            for (x, c) in row.iter_mut().enumerate() {
                *c = self.column(base.x + x as i32, base.z + z as i32);
                let inside = (M..M + CHUNK_SIZE).contains(&x) && (M..M + CHUNK_SIZE).contains(&z);
                if inside {
                    max_h = max_h.max(c.height);
                    min_h = min_h.min(c.height);
                }
            }
        }
        ChunkColumns { cols, max_h, min_h, relief: None }
    }

    pub fn generate(&self, cpos: IVec3) -> ChunkData {
        self.generate_terrain(cpos, true, true)
    }

    /// A pure terrain snapshot before buried treasure. Recomputed locally,
    /// never read from loaded chunks; treasure's scan sees caves and ores too.
    pub(super) fn treasure_terrain(&self, cpos: IVec3) -> ChunkData {
        self.generate_terrain(cpos, true, false)
    }

    /// Terrain before generation 3 portals and treasure, for processors that
    /// inspect existing blocks without depending on loaded neighbouring chunks.
    pub(super) fn portal_terrain(&self, cpos: IVec3) -> ChunkData {
        self.generate_terrain(cpos, false, false)
    }

    fn generate_terrain(&self, cpos: IVec3, portals: bool, treasure: bool) -> ChunkData {
        if let Some(end) = &self.end {
            return end.generate(cpos);
        }
        if let Some(nether) = &self.nether {
            let chunk = nether.generate(cpos);
            // Generation 7 places the Nether's ruined portals in their
            // decoration step (`world::nether_order`).
            return if self.generation >= Generation::V3 && self.generation < Generation::V7 && portals {
                self.ruined_portals.paint_generated(self, chunk, cpos)
            } else {
                chunk
            };
        }
        if let Some(chunk) = self.typed_chunk(cpos, portals, treasure) {
            return chunk;
        }
        let base = cpos * CHUNK_SIZE_I;
        let columns = self.terrain_columns(IVec2::new(cpos.x, cpos.z));
        let (max_h, min_h) = (columns.max_h, columns.min_h);
        let top = base.y + CHUNK_SIZE_I - 1;
        // Open sky: nothing (not even tree canopies or ice spikes) reaches this chunk.
        // Generation 7's ice spikes (Java's `ice_spike`) can stand 56 blocks up.
        let sky = if self.generation >= Generation::V7 && self.ice_spikes_near(cpos) { 56 } else { TREE_TOP };
        let rooted = self.highest_root(cpos, max_h);
        if base.y > (rooted + sky).max(SEA_LEVEL + 40) {
            if self.generation >= Generation::V3 {
                // A rigid piece rooted in a higher neighbouring column can
                // reach above this column's terrain. Keep clipping it here.
                let mut blocks = ChunkData::new_dense(Block::AIR);
                self.trail_ruins.paint(self, &mut blocks, base);
                self.relics.paint(self, &mut blocks, base);
                self.paint_foreign_surface(&mut blocks, base);
                if portals {
                    self.ruined_portals.paint(self, &mut blocks, base);
                    self.paint_foreign_underground(&mut blocks, base);
                }
                if self.generation >= Generation::V4 {
                    self.temples.paint_mansions(self, &mut blocks, base);
                }
                return ChunkData::from_dense(blocks);
            }
            return ChunkData::Uniform(Block::AIR);
        }
        let mut blocks = ChunkData::new_dense(Block::AIR);
        let masks = if self.density_terrain() {
            Some(self.fill_v2(&mut blocks, base, &columns))
        } else {
            self.fill(&mut blocks, base, &columns);
            None
        };
        if base.y <= max_h {
            match &masks {
                Some(masks) => self.carve_v2(&mut blocks, base, &columns, masks),
                None => self.carve(&mut blocks, base, &columns),
            }
        }
        // Generation 5: the sulfur caves' cinnabar and sulfur strata (Java's
        // surface rules, so ahead of every feature).
        if self.generation >= Generation::V5 && base.y <= max_h {
            self.sulfur_bands(&mut blocks, base, &columns);
        }
        // Generation 11: the ice caves' calcite and packed ice strata
        // (Java 26.4's `ice_cave_bands`, also surface rules).
        if self.generation >= Generation::V11 && base.y <= max_h {
            self.ice_cave_bands(&mut blocks, base, &columns);
        }
        // v0.16 Track H: `rooted_sulfur_spring` (Java's lakes step, ahead of
        // geodes, ores and the sulfur caves' other features).
        if self.generation >= Generation::V5 && base.y <= max_h + 8 {
            self.sulfur_springs.paint(self, &mut blocks, base);
        }
        // Java places geodes in `local_modifications`, after carvers and
        // before monster rooms, ores and cave vegetation.
        self.geodes.paint(self, &mut blocks, base);
        self.foreign_features(&mut blocks, base);
        // Generation 7 (R7, GEN-03): Java's icebergs and blue ice, in the
        // same step.
        let mut near = None;
        if self.generation >= Generation::V7 {
            super::icebergs::paint(self, &mut blocks, base);
            // R7b: Java's sulfur pools, large dripstone, ice spikes and ice
            // patches (the lakes, local modifications and surface
            // structures steps).
            let round = self.decorations_round(base);
            self.java_placed_v7(&mut blocks, base, java_placed::Pass::Early, &round);
            near = Some(round);
        }
        if base.y <= max_h {
            // Vein origins can lie outside the chunk: use their real biome
            // so both chunks agree on the vein.
            let biome_at = |x: i32, z: i32| {
                let (lx, lz) = (x - base.x, z - base.z);
                if (0..CHUNK_SIZE_I).contains(&lx) && (0..CHUNK_SIZE_I).contains(&lz) {
                    columns.at(lx as usize, lz as usize).biome
                } else {
                    self.climate_biome(x, z)
                }
            };
            // GEN-02 (generation 2): ore biome rules read the cave biome.
            let cave_at = |x: i32, y: i32, z: i32| {
                let (lx, lz) = (x - base.x, z - base.z);
                if (0..CHUNK_SIZE_I).contains(&lx) && (0..CHUNK_SIZE_I).contains(&lz) {
                    let c = columns.at(lx as usize, lz as usize);
                    self.column_biome_at(c, IVec3::new(x, y, z))
                } else {
                    self.biome_at(IVec3::new(x, y, z))
                }
            };
            if self.generation >= Generation::V2 {
                super::ore::paint_ore_veins(&self.vein_noise, blocks.as_mut(), base);
            }
            if self.generation >= Generation::V7 {
                // Generation 7 (R7, GEN-02b): air exposure reads the carved
                // terrain across the chunk's border.
                let mut carved = density::Carved::new(self);
                let chunks: Vec<_> = super::ore::java_chunks_near(base).collect();
                let veins = self.ore_veins.get_all(&chunks, |(cx, cz)| self.build_ore_veins(cx, cz));
                super::ore::paint_java(self.generation, blocks.as_mut(), base, &veins, &mut |p| carved.block(p));
            } else {
                super::ore::paint(self.seed, self.generation, blocks.as_mut(), base, biome_at, cave_at);
            }
            // Generation 7 (R7): the step's disks and underwater magma.
            if self.generation >= Generation::V7 {
                super::disks::paint(self, &mut blocks, base);
            }
            if let Some(near) = &near {
                // R7b: Java's dripstone clusters, pointed dripstone and
                // sculk (underground decoration) replace the engine's rules.
                self.java_placed_v7(&mut blocks, base, java_placed::Pass::Underground, near);
            } else if base.y < max_h - 15 {
                self.decorate_caves(&mut blocks, base, &columns);
            }
            // Generation 7 (R7c): Java's `sulfur_spike_cluster` and
            // `sulfur_spike` (`java_placed`'s underground pass) replace the
            // generation 5 spikes, as R7b's `sulfur_pool` did the pools.
            if self.generation >= Generation::V5 && self.generation < Generation::V7 {
                self.sulfur_features(&mut blocks, base, &columns);
            }
        }
        // R7b: the lush caves' features; their rooted azalea trees stand on
        // the surface over the cave.
        if let Some(near) = near.as_ref().filter(|_| base.y <= rooted + TREE_TOP) {
            self.java_placed_v7(&mut blocks, base, java_placed::Pass::CaveVegetal, near);
        }
        if base.y <= rooted + TREE_TOP && top >= min_h - 40 {
            self.column_features(&mut blocks, base, &columns);
            let mut tops = Default::default();
            if let Some(near) = &near {
                // R7b: Java's bamboo comes before the trees.
                self.java_placed_v7(&mut blocks, base, java_placed::Pass::BeforeTrees, near);
                // R7 (GEN-03): Java's tree, huge mushroom, fallen tree,
                // cactus and forest rock features.
                tops = self.place_trees_v7(&mut blocks, base, near);
            } else {
                self.place_trees(&mut blocks, base);
                if self.generation >= Generation::V2 {
                    self.place_ground_features(&mut blocks, base);
                }
            }
            self.place_plants(&mut blocks, base, &columns);
            if let Some(near) = &near {
                // R7 (GEN-03): Java's surface plant patches.
                self.place_plants_v7(&mut blocks, base, &tops);
                // R7b: vines, pale moss patches and the ocean vegetation.
                self.java_placed_v7(&mut blocks, base, java_placed::Pass::Vegetal, near);
            } else if self.generation >= Generation::V2 {
                self.place_biome_plants(&mut blocks, base, &columns);
            }
            if self.generation >= Generation::V3 {
                self.place_eyeblossoms(&mut blocks, base, &tops);
            }
            self.freeze(&mut blocks, base, &columns);
        }
        if base.y < SEA_LEVEL {
            self.strongholds.paint(self, &mut blocks, base);
        }
        self.dungeons.paint(self, &mut blocks, base);
        self.mineshafts.paint(self, &mut blocks, base);
        self.villages.paint(self, &mut blocks, base);
        self.temples.paint(self, &mut blocks, base);
        self.paint_foreign_surface(&mut blocks, base);
        if self.generation >= Generation::V7 && base.y < SEA_LEVEL {
            self.replant_after_monuments(&mut blocks, base, &columns);
        }
        if self.generation >= Generation::V3 {
            self.trail_ruins.paint(self, &mut blocks, base);
            self.ancient_cities.paint(self, &mut blocks, base);
            self.trial_chambers.paint(self, &mut blocks, base);
            self.relics.paint(self, &mut blocks, base);
            if portals {
                self.ruined_portals.paint(self, &mut blocks, base);
                self.paint_foreign_underground(&mut blocks, base);
            }
            if treasure {
                self.buried_treasure.paint(self, &mut blocks, base);
            }
        }
        // GEN-02 (generation 2): deep dark, glow lichen and springs, after
        // the structures like Java's decoration steps.
        if self.generation >= Generation::V2 {
            let column = |x: usize, z: usize| (columns.at(x, z).height, columns.at(x, z).climate);
            super::underground::decorate(self, &mut blocks, base, column);
        }
        ChunkData::from_dense(blocks)
    }

    /// The ore veins of Java chunk (`cx`, `cz`), in generation 7 on.
    pub(super) fn ore_veins(&self, cx: i32, cz: i32) -> Arc<ChunkVeins> {
        self.ore_veins.get((cx, cz), || self.build_ore_veins(cx, cz))
    }

    fn build_ore_veins(&self, cx: i32, cz: i32) -> Arc<ChunkVeins> {
        let pos = IVec2::new(cx >> 1, cz >> 1);
        let columns = [self.chunk_columns(pos), self.terrain_columns(pos)];
        Arc::new(ChunkVeins::new(self.seed, self.generation, cx, cz, |p| {
            let (x, z) = (p.x.rem_euclid(CHUNK_SIZE_I) as usize, p.z.rem_euclid(CHUNK_SIZE_I) as usize);
            columns.each_ref().map(|columns| {
                let c = columns.at(x, z);
                self.column_biome_at(c, p)
            })
        }))
    }

    /// Bedrock, stone and deepslate, soil, surface and the sea.
    fn fill(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3, columns: &ChunkColumns) {
        let top = base.y + CHUNK_SIZE_I - 1;
        for z in 0..CHUNK_SIZE {
            for x in 0..CHUNK_SIZE {
                let col = *columns.at(x, z);
                let (wx, wz) = (base.x + x as i32, base.z + z as i32);
                let fill_top = col.height.max(SEA_LEVEL - 1).min(top);
                let depth = Self::soil_depth(col);
                let surface = (col.height >= base.y && col.height <= top)
                    .then(|| self.surface_block(col, wx, wz, columns.steepness(x, z)));
                for wy in base.y..=fill_top {
                    let y = (wy - base.y) as usize;
                    let b = if self.bedrock_at(IVec3::new(wx, wy, wz)) {
                        Block::BEDROCK
                    } else if wy < col.height - depth {
                        if wy < 0 || (wy < 8 && hash_f(wx, wy, wz, self.seed ^ 0xDEE) < (8 - wy) as f32 / 8.0) {
                            Block::DEEPSLATE
                        } else {
                            Block::STONE
                        }
                    } else if wy < col.height {
                        self.filler_block(col, wy)
                    } else if wy == col.height {
                        surface.unwrap_or(Block::GRASS)
                    } else if wy == SEA_LEVEL - 1 && col.frozen && self.ice_sheet(wx, wz, col.biome) {
                        Block::ICE
                    } else {
                        Block::WATER
                    };
                    blocks[index(x, y, z)] = b;
                }
            }
        }
    }

    /// Frozen oceans have holes in their ice; other frozen water freezes over.
    fn ice_sheet(&self, x: i32, z: i32, biome: Biome) -> bool {
        let biome = self.biome_source.map_or(biome, |source| source.block(self, IVec3::new(x, SEA_LEVEL - 1, z)));
        !biome.is_ocean() || self.feature.noise2(x as f32 / 23.0, z as f32 / 23.0) > -0.3
    }

    /// The lowest column top plants grow on. The sea fills up to y 62, so
    /// ground at y 62 is dry; generations before 7 left it bare, while
    /// Java decorates it (R7, the stabilisation record's "not fixed" item).
    fn lowest_dry_ground(&self) -> i32 {
        if self.generation >= Generation::V7 { SEA_LEVEL - 1 } else { SEA_LEVEL }
    }

    /// Whether an ice spikes biome lies within reach of chunk column `cpos`
    /// (generation 7's spikes rise above the usual open sky).
    fn ice_spikes_near(&self, cpos: IVec3) -> bool {
        if let Some(biomes) = self.explicit_biomes() {
            return biomes.contains(&Biome::IceSpikes);
        }
        let base = IVec2::new(cpos.x, cpos.z) * CHUNK_SIZE_I;
        [(-6, -6), (-6, 37), (37, -6), (37, 37), (16, 16)]
            .into_iter()
            .any(|(dx, dz)| self.climate_biome(base.x + dx, base.y + dz) == Biome::IceSpikes)
    }

    /// Whether the sea's top block over column `(x, z)` is ice (R7's
    /// icebergs build over it).
    pub(super) fn ice_sheet_at(&self, x: i32, z: i32) -> bool {
        let col = self.column(x, z);
        col.frozen && self.ice_sheet(x, z, col.biome)
    }

    /// Noise caves, ravines and aquifers.
    fn carve(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3, columns: &ChunkColumns) {
        let caves = self.caves.chunk(base.div_euclid(IVec3::splat(CHUNK_SIZE_I)));
        let mut aquifers = AquiferCells::default();
        let surface = |x, z| {
            let (lx, lz) = (x - base.x, z - base.z);
            if (-1..=CHUNK_SIZE_I).contains(&lx) && (-1..=CHUNK_SIZE_I).contains(&lz) {
                columns.cols[(lz + 1) as usize][(lx + 1) as usize].height
            } else {
                self.column(x, z).height
            }
        };
        for z in 0..CHUNK_SIZE {
            for x in 0..CHUNK_SIZE {
                let col = columns.at(x, z);
                let limit = (col.height - base.y).min(CHUNK_SIZE_I - 1);
                if limit < 0 {
                    continue;
                }
                let profile = Caves::profile(&caves.field, x, z);
                for y in 0..=limit as usize {
                    let wy = base.y + y as i32;
                    let i = index(x, y, z);
                    let b = blocks[i];
                    if b == Block::BEDROCK || b == Block::WATER || b == Block::ICE {
                        continue;
                    }
                    let ravine = caves.ravine(i) && wy > super::caves::CARVE_FLOOR;
                    if !ravine && !Caves::carved(&profile, y, wy, col.height - wy) {
                        continue;
                    }
                    // Keep beds under rivers and seas from draining into caves
                    // through a one-block floor.
                    if col.height < SEA_LEVEL && wy >= col.height - 1 {
                        continue;
                    }
                    let p = IVec3::new(base.x + x as i32, wy, base.z + z as i32);
                    if let Some(fill) = aquifers.fill(p, |cell| self.caves.aquifer_cell(cell, surface, None)) {
                        blocks[i] = fill;
                    }
                }
            }
        }
    }

    /// Lush and dripstone cave floors, ceilings and pools.
    fn decorate_caves(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3, columns: &ChunkColumns) {
        for z in 0..CHUNK_SIZE {
            for x in 0..CHUNK_SIZE {
                let col = columns.at(x, z);
                let (wx, wz) = (base.x + x as i32, base.z + z as i32);
                for y in 1..CHUNK_SIZE - 1 {
                    let wy = base.y + y as i32;
                    // Keep flammable moss and plants clear of the lava sea, or
                    // its flames would burn through the cave as it loads.
                    if wy <= LAVA_LEVEL + 4 {
                        continue;
                    }
                    let biome = self.column_biome_at(col, IVec3::new(wx, wy, wz));
                    if !biome.is_cave() {
                        continue;
                    }
                    let here = blocks[index(x, y, z)];
                    let below = blocks[index(x, y - 1, z)];
                    let above = blocks[index(x, y + 1, z)];
                    let roll = hash_f(wx, wy, wz, self.seed ^ 0xCA7E);
                    match (biome, here) {
                        (Biome::LushCaves, Block::AIR) => {
                            if is_rock(below) && roll < 0.85 {
                                blocks[index(x, y - 1, z)] = ob::MOSS_BLOCK;
                                let plant = hash_f(wx, wy, wz, self.seed ^ 0xF100);
                                blocks[index(x, y, z)] = if plant < 0.22 {
                                    ob::MOSS_CARPET
                                } else if plant < 0.32 {
                                    Block::TALL_GRASS
                                } else if plant < 0.35 {
                                    ob::AZALEA
                                } else if plant < 0.36 {
                                    ob::FLOWERING_AZALEA
                                } else if plant < 0.38 {
                                    ob::SMALL_DRIPLEAF
                                } else {
                                    Block::AIR
                                };
                            }
                            if is_rock(above) && roll > 0.4 {
                                blocks[index(x, y + 1, z)] = ob::MOSS_BLOCK;
                                if roll > 0.9 {
                                    self.hang_cave_vines(blocks, x, y, z, wx, wy, wz);
                                } else if roll > 0.885 {
                                    blocks[index(x, y, z)] = ob::SPORE_BLOSSOM;
                                }
                            }
                        }
                        (Biome::LushCaves, Block::WATER) if is_rock(below) => {
                            blocks[index(x, y - 1, z)] = Block::CLAY;
                            if above == Block::AIR && roll < 0.08 && y + 2 < CHUNK_SIZE {
                                blocks[index(x, y, z)] = ob::BIG_DRIPLEAF_STEM;
                                blocks[index(x, y + 1, z)] = ob::BIG_DRIPLEAF;
                            }
                        }
                        (Biome::DripstoneCaves, Block::AIR) => {
                            if is_rock(below) {
                                if roll < 0.25 {
                                    blocks[index(x, y - 1, z)] = ob::DRIPSTONE_BLOCK;
                                }
                                if roll < 0.08 {
                                    let len = 1 + (hash3(wx, wy, wz, self.seed ^ 0xD71) % 4) as usize;
                                    Self::dripstone(blocks, x, y, z, len, false);
                                }
                            }
                            if is_rock(above) {
                                if roll > 0.7 {
                                    blocks[index(x, y + 1, z)] = ob::DRIPSTONE_BLOCK;
                                }
                                if roll > 0.9 {
                                    let len = 1 + (hash3(wx, wy, wz, self.seed ^ 0xD72) % 5) as usize;
                                    Self::dripstone(blocks, x, y, z, len, true);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    /// Cave vines down from the ceiling over `(x, y, z)`, within the chunk.
    #[allow(clippy::too_many_arguments)]
    fn hang_cave_vines(
        &self,
        blocks: &mut [Block; CHUNK_VOLUME],
        x: usize,
        y: usize,
        z: usize,
        wx: i32,
        wy: i32,
        wz: i32,
    ) {
        let len = 1 + (hash3(wx, wy, wz, self.seed ^ 0xC1E) % 6) as usize;
        let mut placed = 0;
        for d in 0..len {
            if y < d || blocks[index(x, y - d, z)] != Block::AIR {
                break;
            }
            placed = d + 1;
        }
        for d in 0..placed {
            let lit = hash_f(wx, wy - d as i32, wz, self.seed ^ 0xBE4) < 0.11;
            let head = d + 1 == placed;
            blocks[index(x, y - d, z)] = match (head, lit) {
                (true, false) => ob::CAVE_VINES,
                (true, true) => ob::CAVE_VINES_LIT,
                (false, false) => ob::CAVE_VINES_PLANT,
                (false, true) => ob::CAVE_VINES_PLANT_LIT,
            };
        }
    }

    /// A stalagmite (up from the floor under `y`) or stalactite (down from
    /// the ceiling over `y`) of up to `len` pointed dripstone.
    fn dripstone(blocks: &mut [Block; CHUNK_VOLUME], x: usize, y: usize, z: usize, len: usize, down: bool) {
        let mut cells = Vec::with_capacity(len);
        for d in 0..len {
            let ly = if down { y.checked_sub(d) } else { Some(y + d).filter(|&v| v < CHUNK_SIZE) };
            match ly {
                Some(ly) if blocks[index(x, ly, z)] == Block::AIR => cells.push(ly),
                _ => break,
            }
        }
        let n = cells.len();
        for (i, ly) in cells.into_iter().enumerate() {
            // i = 0 sits against the rock (the base); the last is the tip.
            let from_tip = n - 1 - i;
            let t = match from_tip {
                0 => Thickness::Tip,
                1 => Thickness::Frustum,
                _ if i == 0 => Thickness::Base,
                _ => Thickness::Middle,
            };
            blocks[index(x, ly, z)] = ob::pointed_dripstone(down, t);
        }
    }

    /// R8 (GEN-05e): Java grows its sea vegetation after the surface
    /// structures, so a monument's flooded box gets its seagrass and kelp on
    /// the floor the monument leaves (its roofs and the cut sea bed), not on
    /// the sea bed it cleared. Generation 7 plants the monument's columns
    /// again by the same column rules at that floor, filling only water the
    /// monument left; nothing else in the chunk changes.
    fn replant_after_monuments(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3, columns: &ChunkColumns) {
        let floors = self.temples.monument_floors(self, base);
        if floors.is_empty() {
            return;
        }
        if self.generation >= Generation::V7 {
            // R7b: Java's ocean features, again over the monument's floors.
            self.replant_monuments_v7(blocks, base, &floors);
            return;
        }
        let mut moved = ChunkColumns { cols: columns.cols, max_h: columns.max_h, min_h: columns.min_h, relief: None };
        for &(x, z, floor) in &floors {
            moved.cols[z + M][x + M].height = floor;
        }
        let mut scratch = *blocks;
        self.column_features(&mut scratch, base, &moved);
        for (x, z, floor) in floors {
            for ly in 0..CHUNK_SIZE {
                let i = index(x, ly, z);
                let wy = base.y + ly as i32;
                if wy > floor
                    && blocks[i] == Block::WATER
                    && !matches!(scratch[i], Block::WATER | Block::ICE | super::gadgets::PACKED_ICE | ob::BLUE_ICE)
                {
                    blocks[i] = scratch[i];
                }
            }
        }
    }

    /// Features decided column by column, so they agree across chunk
    /// seams: ocean vegetation and coral, icebergs, ice spikes, lily pads.
    fn column_features(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3, columns: &ChunkColumns) {
        use Biome::*;
        for z in 0..CHUNK_SIZE {
            for x in 0..CHUNK_SIZE {
                let col = *columns.at(x, z);
                let (wx, wz) = (base.x + x as i32, base.z + z as i32);
                let mut put = |wy: i32, b: Block, only: fn(Block) -> bool| {
                    let ly = wy - base.y;
                    if (0..CHUNK_SIZE_I).contains(&ly) {
                        let i = index(x, ly as usize, z);
                        if only(blocks[i]) {
                            blocks[i] = b;
                        }
                    }
                };
                let roll = hash_f(wx, 3, wz, self.seed ^ 0x5EA);
                let depth = SEA_LEVEL - 1 - col.height;
                let is_water = |b: Block| b == Block::WATER;
                // Nothing grows on a generation 3 mangrove pool's water floor.
                // Generation 7 places Java's ocean vegetation (R7b).
                if depth >= 1
                    && self.generation < Generation::V7
                    && !col.frozen
                    && (col.biome.is_ocean() || col.biome.is_river() || col.biome.is_swamp())
                    && !self.swamp_pool(col.biome, col.height, wx, wz)
                {
                    let floor = col.height;
                    let warm = matches!(col.biome, WarmOcean);
                    let reef = warm && self.feature.fbm2(wx as f32 / 14.0, wz as f32 / 14.0, 2) > 0.05;
                    if reef && depth >= 3 {
                        let colour = (hash3(wx >> 3, 1, wz >> 3, self.seed ^ 0xC0) % 5) as u16;
                        let tall = 1 + (hash3(wx, 2, wz, self.seed ^ 0xC1) % 3) as i32;
                        for dy in 1..=tall.min(depth - 1) {
                            put(floor + dy, ob::coral(0, colour, false), is_water);
                        }
                        let crown = hash_f(wx, 4, wz, self.seed ^ 0xC2);
                        let plant = if crown < 0.35 {
                            ob::coral(1, (colour + (crown * 10.0) as u16) % 5, false)
                        } else if crown < 0.6 {
                            ob::coral(2, (colour + 2) % 5, false)
                        } else if crown < 0.65 {
                            ob::sea_pickles(1 + (crown * 100.0) as u8 % 4)
                        } else {
                            Block::WATER
                        };
                        put(floor + tall.min(depth - 1) + 1, plant, is_water);
                        continue;
                    }
                    let kelpy = !matches!(col.biome, WarmOcean | FrozenOcean | DeepFrozenOcean)
                        && col.biome.is_ocean()
                        && self.feature.fbm2(wx as f32 / 40.0 + 9.0, wz as f32 / 40.0, 2) > 0.1;
                    if kelpy && roll < 0.22 && depth >= 4 {
                        let height = (2 + (hash3(wx, 5, wz, self.seed ^ 0x6E1) % 20) as i32).min(depth - 1);
                        for dy in 1..=height {
                            put(floor + dy, if dy == height { ob::KELP } else { ob::KELP_PLANT }, is_water);
                        }
                    } else if roll < 0.45 && col.biome != MangroveSwamp || roll < 0.15 {
                        if roll < 0.12 && depth >= 2 {
                            put(floor + 1, ob::TALL_SEAGRASS, is_water);
                            put(floor + 2, ob::TALL_SEAGRASS_TOP, is_water);
                        } else {
                            put(floor + 1, ob::SEAGRASS, is_water);
                        }
                    } else if matches!(col.biome, LukewarmOcean | DeepLukewarmOcean) && roll > 0.985 {
                        put(floor + 1, ob::sea_pickles(1 + (roll * 1000.0) as u8 % 4), is_water);
                    }
                    // Generation 7 places Java's `patch_waterlily` (`world::terrain::java_trees`).
                    if col.biome == Swamp && depth <= 2 && roll > 0.95 && self.generation < Generation::V7 {
                        put(SEA_LEVEL, ob::LILY_PAD, |b| b == Block::AIR);
                    }
                }
                // Icebergs: packed ice mounds rising from frozen seas
                // (generation 7 builds Java's instead, `world::icebergs`).
                if matches!(col.biome, FrozenOcean | DeepFrozenOcean) && self.generation < Generation::V7 {
                    let n = self.feature.fbm2(wx as f32 / 30.0 - 50.0, wz as f32 / 30.0, 3);
                    if n > 0.38 {
                        let up = ((n - 0.38) * 70.0) as i32;
                        let down = up * 2 + 2;
                        let core = n > 0.5 && hash_f(wx, 6, wz, self.seed) < 0.3;
                        for wy in (SEA_LEVEL - down).max(col.height + 1)..=SEA_LEVEL - 1 + up {
                            let b = if core { ob::BLUE_ICE } else { super::gadgets::PACKED_ICE };
                            put(wy, b, |b| b == Block::WATER || b == Block::AIR || b == Block::ICE);
                        }
                        put(SEA_LEVEL + up, Block::SNOW, |b| b == Block::AIR);
                    }
                }
                // Ice spikes: tall needles of packed ice.
                if col.biome == IceSpikes && self.generation < Generation::V7 {
                    let spike = self.spike_height(wx, wz);
                    for dy in 1..=spike {
                        put(col.height + dy, super::gadgets::PACKED_ICE, |b| b == Block::AIR);
                    }
                }
            }
        }
    }

    /// Height of the ice spike over a column (0 for none): spikes stand on
    /// a 7-block grid of jittered centres and narrow toward their tips.
    fn spike_height(&self, x: i32, z: i32) -> i32 {
        let (cx, cz) = (x.div_euclid(7), z.div_euclid(7));
        let mut best = 0;
        for dz in -1..=1 {
            for dx in -1..=1 {
                let h = hash3(cx + dx, 9, cz + dz, self.seed ^ 0x1CE);
                if !h.is_multiple_of(3) {
                    continue;
                }
                let centre = IVec2::new((cx + dx) * 7 + (h >> 8) as i32 % 7, (cz + dz) * 7 + (h >> 16) as i32 % 7);
                let tall = 6 + (h >> 24) as i32 % if (h >> 30).is_multiple_of(8) { 30 } else { 10 };
                let radius = 1.0 + tall as f32 / 12.0;
                let d = ((x - centre.x).pow(2) + (z - centre.y).pow(2)) as f32;
                if d <= radius * radius {
                    let here = (tall as f32 * (1.0 - d.sqrt() / (radius + 0.5))) as i32;
                    best = best.max(here);
                }
            }
        }
        best
    }

    /// Snow on cold surfaces and ice on cold still water, like Java's
    /// `freeze_top_layer`. Only columns whose top lies inside this chunk.
    fn freeze(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3, columns: &ChunkColumns) {
        for z in 0..CHUNK_SIZE {
            for x in 0..CHUNK_SIZE {
                let col = columns.at(x, z);
                if self.biome_source.is_none() && col.biome.is_dry() {
                    continue;
                }
                let Some(y) = (0..CHUNK_SIZE - 1).rev().find(|&y| blocks[index(x, y, z)] != Block::AIR) else {
                    continue;
                };
                if blocks[index(x, y + 1, z)] != Block::AIR {
                    continue;
                }
                let wy = base.y + y as i32;
                if wy < col.height - 1 {
                    continue;
                }
                // SnowAndFreezeFeature asks at the motion-blocking
                // heightmap position, which may be above a canopy.
                let biome = self.biome_source.map_or(col.biome, |source| {
                    source.block(self, IVec3::new(base.x + x as i32, wy + 1, base.z + z as i32))
                });
                if biome.is_dry() || biome.temperature_at(wy + 1) >= 0.15 {
                    continue;
                }
                let b = blocks[index(x, y, z)];
                if b == Block::WATER {
                    blocks[index(x, y, z)] = Block::ICE;
                } else if b.is_opaque() || b.is_leaves() {
                    blocks[index(x, y + 1, z)] = ob::SNOW_LAYER;
                    // `SnowAndFreezeFeature`: a block below with `snowy`
                    // takes it (grass, podzol, mycelium; generation 9,
                    // v1.2 Track 8).
                    if self.generation >= Generation::V9 {
                        blocks[index(x, y, z)] = super::snowy::with_snowy(b, true);
                    }
                }
            }
        }
    }

    /// Whether the Overworld floor puts bedrock at `p`: always at the bottom
    /// layer, thinning out over the four above it.
    pub(super) fn bedrock_at(&self, p: IVec3) -> bool {
        if let Some(flat) = &self.flat {
            return flat.layer(p.y) == Block::BEDROCK;
        }
        let above_bottom = p.y - BOTTOM;
        above_bottom == 0
            || ((1..5).contains(&above_bottom) && hash_f(p.x, p.y, p.z, self.seed) < (5 - above_bottom) as f32 / 5.0)
    }

    /// Unmodified terrain at one point, used to validate a monster room
    /// without depending on which adjacent chunks were generated first.
    /// The caches make the repeated cave and height samples cheap.
    pub(super) fn natural_block(
        &self,
        p: IVec3,
        columns: &mut FxHashMap<IVec2, Column>,
        nodes: &mut CaveNodes,
    ) -> Block {
        if !self.dimension.contains_y(p.y) {
            return Block::AIR;
        }
        if let Some(flat) = &self.flat {
            return flat.layer(p.y);
        }
        if self.density_terrain() {
            return self.natural_block_v2(p, nodes);
        }
        let col = *columns.entry(IVec2::new(p.x, p.z)).or_insert_with(|| self.column(p.x, p.z));
        if p.y > col.height {
            return if p.y < SEA_LEVEL { Block::WATER } else { Block::AIR };
        }
        if p.y <= BOTTOM + 4 {
            return Block::BEDROCK;
        }
        if col.height < SEA_LEVEL && p.y >= col.height - 1 {
            return Block::STONE;
        }
        if self.caves.carved_at(p, col.height - p.y, nodes) {
            if p.y < LAVA_LEVEL { Block::LAVA } else { Block::AIR }
        } else {
            Block::STONE
        }
    }

    fn place_trees(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3) {
        let cell_min_x = (base.x - TREE_REACH).div_euclid(TREE_CELL);
        let cell_max_x = (base.x + CHUNK_SIZE_I + TREE_REACH).div_euclid(TREE_CELL);
        let cell_min_z = (base.z - TREE_REACH).div_euclid(TREE_CELL);
        let cell_max_z = (base.z + CHUNK_SIZE_I + TREE_REACH).div_euclid(TREE_CELL);
        for cz in cell_min_z..=cell_max_z {
            for cx in cell_min_x..=cell_max_x {
                let h = hash3(cx, 0, cz, self.seed ^ 0x7EE);
                let tx = cx * TREE_CELL + (h % TREE_CELL as u64) as i32;
                let tz = cz * TREE_CELL + ((h >> 8) % TREE_CELL as u64) as i32;
                if tx < base.x - TREE_REACH
                    || tx >= base.x + CHUNK_SIZE_I + TREE_REACH
                    || tz < base.z - TREE_REACH
                    || tz >= base.z + CHUNK_SIZE_I + TREE_REACH
                {
                    continue;
                }
                let roll = ((h >> 16) & 0xFFFF) as f32 / 65536.0;
                // Cheap rejection before the full column: most biomes are sparse.
                let biome = self.legacy_feature_biome(tx, tz);
                if roll >= tree_density(biome) {
                    continue;
                }
                if !self.terrain_vegetation(tx, tz) {
                    continue;
                }
                // R8: Java grows trees after its surface structures, so no
                // trunk stands inside a generation 7 temple, hut or igloo.
                if self.generation >= Generation::V7 && self.temples.covers_column(self, tx, tz) {
                    continue;
                }
                let ground_col = self.terrain_column(tx, tz);
                let col = if self.biome_source.is_some() { Column { biome, ..ground_col } } else { ground_col };
                // Nothing this chunk could hold: skip the rest of the work.
                if col.height + TREE_TOP < base.y || col.height > base.y + CHUNK_SIZE_I {
                    continue;
                }
                let mangrove = col.biome == Biome::MangroveSwamp;
                if col.height < SEA_LEVEL - if mangrove { 3 } else { 0 } || (col.height == SEA_LEVEL - 1 && !mangrove) {
                    continue;
                }
                let variant = (h >> 32) as u32;
                let pick = (h >> 24) % 100;
                let ground = IVec3::new(tx, col.height, tz);
                let surface = self.ground_block(ground_col, tx, tz);
                let mut tree_blocks: Vec<(IVec3, Block)> = Vec::new();
                let collect = &mut |p, b| tree_blocks.push((p, b));
                // Generation 5 dappled forests: Java's `trees_dappled_forest`.
                if self.generation >= Generation::V5 && col.biome == Biome::DappledForest {
                    if !ob::dirt_like(surface) {
                        continue;
                    }
                    let ground_at = |x: i32, z: i32| Some(self.terrain_column(x, z).height);
                    super::poplar_trees::dappled_forest_tree(ground, h, &ground_at, collect);
                } else if self.generation >= Generation::V3
                    && col.biome == Biome::PaleGarden
                    && pick < 90
                    && ob::dirt_like(surface)
                {
                    super::pale_garden::pale_oak(ground, h, super::pale_garden::creaking_tree(h), collect);
                } else if !grow_tree_for(
                    col.biome,
                    surface,
                    ground,
                    variant,
                    pick,
                    self.generation >= Generation::V2,
                    collect,
                ) {
                    continue;
                }
                if !self.tree_terrain_clear(ground, &tree_blocks) {
                    continue;
                }
                let put = &mut |p, b| Self::put(blocks, base, p, b);
                for &(p, b) in &tree_blocks {
                    put(p, b);
                }
                if self.generation >= Generation::V3
                    && let Some((p, b)) = super::bees::decorate_tree(col.biome, &tree_blocks, h)
                {
                    put(p, b);
                }
                match col.biome {
                    Biome::Swamp | Biome::MangroveSwamp => hang_vines(&tree_blocks, variant, put),
                    b if b.is_jungle() && pick < 60 => {
                        hang_vines(&tree_blocks, variant, put);
                        if tree_blocks.iter().any(|&(_, b)| b == Block::JUNGLE_LOG) {
                            let trunk = tree_blocks
                                .iter()
                                .filter(|&&(p, b)| b == Block::JUNGLE_LOG && p.x == tx && p.z == tz)
                                .count();
                            cocoa_pods(ground, trunk as i32, variant, put);
                        }
                    }
                    _ => {}
                }
                // Giant spruces turn the ground around them to podzol and a
                // little coarse dirt (generation 2; generation 1 used a square).
                if self.generation >= Generation::V2
                    && matches!(col.biome, Biome::OldGrowthSpruceTaiga | Biome::OldGrowthPineTaiga)
                    && pick < 40
                {
                    for (g, b) in podzol_disc(ground, variant) {
                        let l = g - base;
                        if l.cmpge(IVec3::ZERO).all() && l.cmplt(IVec3::splat(CHUNK_SIZE_I)).all() {
                            let i = index(l.x as usize, l.y as usize, l.z as usize);
                            if matches!(blocks[i], Block::GRASS | Block::SNOWY_GRASS | Block::DIRT)
                                || blocks[i] == ob::PODZOL
                            {
                                blocks[i] = b;
                            }
                        }
                    }
                } else if matches!(col.biome, Biome::OldGrowthSpruceTaiga | Biome::OldGrowthPineTaiga) && pick < 40 {
                    for dz in -2..=3 {
                        for dx in -2..=3 {
                            let g = ground + IVec3::new(dx, 0, dz);
                            let l = g - base;
                            if l.cmpge(IVec3::ZERO).all() && l.cmplt(IVec3::splat(CHUNK_SIZE_I)).all() {
                                let i = index(l.x as usize, l.y as usize, l.z as usize);
                                if blocks[i] == Block::GRASS {
                                    blocks[i] = ob::PODZOL;
                                }
                            }
                        }
                    }
                }
                // Azalea trees mark lush caves: their roots reach down.
                if self.lush_below(&col) && pick < 50 {
                    for dy in 0..12 {
                        let g = ground - IVec3::Y * dy;
                        let l = g - base;
                        if l.cmpge(IVec3::ZERO).all() && l.cmplt(IVec3::splat(CHUNK_SIZE_I)).all() {
                            let i = index(l.x as usize, l.y as usize, l.z as usize);
                            if is_rock(blocks[i]) || blocks[i] == Block::GRASS {
                                blocks[i] = ob::ROOTED_DIRT;
                            } else if blocks[i] == Block::AIR {
                                blocks[i] = ob::HANGING_ROOTS;
                                break;
                            }
                        }
                    }
                }
            }
        }
    }

    /// The block `fill` puts on top of column `(x, z)`, for trees decided
    /// outside their chunk.
    fn ground_block(&self, col: Column, x: i32, z: i32) -> Block {
        if let Some(flat) = &self.flat {
            return flat.ground_block();
        }
        if self.density_terrain() {
            return self.top_block_at_v2(x, z);
        }
        // The same steep rule as `fill`, so trees skip bare cliffs.
        let h = |dx: i32, dz: i32| self.column(x + dx, z + dz).height;
        let steep = (h(1, 0) - h(-1, 0)).abs().max((h(0, 1) - h(0, -1)).abs());
        self.surface_block(col, x, z, steep)
    }

    fn lush_below(&self, col: &Column) -> bool {
        col.climate.humidity >= 0.7
    }

    /// Scatters grass, flowers, ferns, bushes, cane, pumpkins, bamboo and
    /// more on the untouched surface (after trees, so trunks keep their
    /// spot). Only columns whose ground and the cell above both lie in this
    /// chunk get plants.
    fn place_plants(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3, columns: &ChunkColumns) {
        use Biome::*;
        for z in 0..CHUNK_SIZE {
            for x in 0..CHUNK_SIZE {
                let col = *columns.at(x, z);
                let y = col.height - base.y;
                if !(0..CHUNK_SIZE_I - 2).contains(&y) || col.height < self.lowest_dry_ground() {
                    continue;
                }
                let (wx, wz) = (base.x + x as i32, base.z + z as i32);
                let (ground, above) = (index(x, y as usize, z), index(x, y as usize + 1, z));
                let soil = blocks[ground];
                let top = if self.density_terrain() {
                    self.top_block_v2(columns, x, z, wx, wz)
                } else {
                    self.surface_block(col, wx, wz, columns.steepness(x, z))
                };
                if blocks[above] != Block::AIR || soil != top {
                    continue; // carved by a cave, or covered by a tree
                }
                let col = self.biome_source.map_or(col, |source| Column {
                    biome: source.block(self, IVec3::new(wx, col.height + 1, wz)),
                    ..col
                });
                let roll = hash_f(wx, 0, wz, self.seed ^ 0x9A5);
                let grassy = matches!(soil, Block::GRASS | Block::SNOWY_GRASS) || soil == ob::PODZOL;
                // Generation 7 places Java's patches instead (`java_plants`);
                // only the bamboo and the pale gardens' moss carpets below
                // stay from here (R7).
                let java = self.generation >= Generation::V7;

                // Sugar cane on the banks of rivers, lakes and the sea.
                if !java
                    && matches!(soil, Block::GRASS | Block::SAND | Block::RED_SAND | Block::DIRT)
                    && hash_f(wx, 1, wz, self.seed ^ 0xCA5) < 0.12
                    && Self::water_beside(blocks, x, y as usize, z)
                {
                    let tall = 1 + (hash3(wx, 2, wz, self.seed ^ 0xCA5) % 3) as usize;
                    for dy in 1..=tall.min(CHUNK_SIZE - 1 - y as usize) {
                        blocks[index(x, y as usize + dy, z)] = Block::SUGAR_CANE;
                    }
                    continue;
                }
                // Bamboo grows in clumps in bamboo jungles, rarely in jungles.
                let clump = self.feature.fbm2(wx as f32 / 9.0, wz as f32 / 9.0, 2);
                if grassy
                    && !java
                    && ((col.biome == BambooJungle && clump > -0.05 && roll < 0.55)
                        || (col.biome.is_jungle() && clump > 0.45 && roll < 0.3))
                {
                    let tall = 4 + (hash3(wx, 3, wz, self.seed ^ 0xBA3) % 12) as usize;
                    let tall = tall.min(CHUNK_SIZE - 2 - y as usize);
                    for dy in 1..=tall {
                        let b = if dy == tall {
                            ob::BAMBOO_LARGE_LEAVES
                        } else if dy + 1 == tall {
                            ob::BAMBOO_SMALL_LEAVES
                        } else {
                            ob::BAMBOO
                        };
                        blocks[index(x, y as usize + dy, z)] = b;
                    }
                    continue;
                }

                // Flowers grow in patches: a coarse cell decides the kind.
                let patch = hash3(wx >> 3, 0, wz >> 3, self.seed ^ 0xF10);
                let pumpkins = hash3(wx >> 4, 1, wz >> 4, self.seed ^ 0x9C1).is_multiple_of(24);
                let flower = self.flower(col.biome, patch, wx, wz);
                let flowery = patch % 5 < 2;
                let tall_grass = |b: &[Block; CHUNK_VOLUME]| {
                    y as usize + 2 < CHUNK_SIZE && b[index(x, y as usize + 2, z)] == Block::AIR
                };
                let plant: Option<(Block, Option<Block>)> = match (col.biome, grassy) {
                    _ if java => None,
                    (_, true) if pumpkins && roll > 0.97 && !col.biome.is_cold() => Some((Block::PUMPKIN, None)),
                    (Plains | SunflowerPlains | Meadow, true) if flowery && roll < 0.07 => Some((flower, None)),
                    (SunflowerPlains, true) if roll < 0.12 && tall_grass(blocks) => {
                        Some((ob::SUNFLOWER, Some(Block(ob::SUNFLOWER.0 + 1))))
                    }
                    (Meadow, true) if roll < 0.12 => Some((flower, None)),
                    (Plains | SunflowerPlains | Meadow, true) if roll < 0.04 && tall_grass(blocks) => {
                        Some((ob::DOUBLE_TALL_GRASS, Some(Block(ob::DOUBLE_TALL_GRASS.0 + 1))))
                    }
                    (Plains | SunflowerPlains | Meadow, true) if roll < 0.35 => Some((Block::TALL_GRASS, None)),
                    (FlowerForest, true) if roll < 0.3 => Some((flower, None)),
                    (Forest | FlowerForest | DarkForest, true) if roll < 0.012 && tall_grass(blocks) => {
                        let lower = [ob::LILAC, ob::ROSE_BUSH, ob::PEONY][(patch % 3) as usize];
                        Some((lower, Some(Block(lower.0 + 1))))
                    }
                    (Forest | BirchForest | OldGrowthBirchForest | DarkForest, true) if flowery && roll < 0.03 => {
                        Some((flower, None))
                    }
                    (DarkForest, true) if roll < 0.04 => {
                        Some((if patch.is_multiple_of(2) { Block::RED_MUSHROOM } else { Block::BROWN_MUSHROOM }, None))
                    }
                    (Forest | FlowerForest | BirchForest | OldGrowthBirchForest | DarkForest, true) if roll < 0.15 => {
                        Some((Block::TALL_GRASS, None))
                    }
                    (PaleGarden, true) if roll < 0.3 => Some((ob::PALE_MOSS_CARPET, None)),
                    (CherryGrove, true) if roll < 0.35 && !patch.is_multiple_of(3) => Some((ob::PINK_PETALS, None)),
                    (CherryGrove, true) if roll < 0.5 => Some((Block::TALL_GRASS, None)),
                    // Generation 5 dappled forests: `patch_red_shrub`, the
                    // dappled brown mushrooms and `patch_grass_forest`.
                    (DappledForest, true) if patch.is_multiple_of(4) && roll < 0.12 => {
                        Some((super::gen5_blocks::RED_SHRUB, None))
                    }
                    (DappledForest, true) if patch % 7 == 3 && roll < 0.03 => Some((Block::BROWN_MUSHROOM, None)),
                    (DappledForest, true) if roll < 0.15 => Some((Block::TALL_GRASS, None)),
                    (b, true) if b.is_savanna() && roll < 0.05 && tall_grass(blocks) => {
                        Some((ob::DOUBLE_TALL_GRASS, Some(Block(ob::DOUBLE_TALL_GRASS.0 + 1))))
                    }
                    (b, true) if b.is_savanna() && roll < 0.45 => Some((Block::TALL_GRASS, None)),
                    (b, true) if b.is_jungle() && roll < 0.006 => Some((Block::MELON, None)),
                    (b, true) if b.is_jungle() && roll < 0.05 && tall_grass(blocks) => {
                        Some((ob::LARGE_FERN, Some(Block(ob::LARGE_FERN.0 + 1))))
                    }
                    (b, true) if b.is_jungle() && roll < 0.2 => Some((Block::FERN, None)),
                    (b, true) if b.is_jungle() && roll < 0.5 => Some((Block::TALL_GRASS, None)),
                    (Swamp, true) if roll < 0.03 => Some((Block::BLUE_ORCHID, None)),
                    (Swamp, true) if roll < 0.2 => Some((Block::TALL_GRASS, None)),
                    (b, true) if b.is_taiga() && roll < 0.01 => Some((ob::berry_bush(3), None)),
                    (OldGrowthPineTaiga | OldGrowthSpruceTaiga, true) if roll < 0.04 => {
                        Some((if patch.is_multiple_of(2) { Block::BROWN_MUSHROOM } else { Block::RED_MUSHROOM }, None))
                    }
                    (b, true) if b.is_taiga() && roll < 0.06 && tall_grass(blocks) => {
                        Some((ob::LARGE_FERN, Some(Block(ob::LARGE_FERN.0 + 1))))
                    }
                    (b, true) if b.is_taiga() && roll < 0.18 => Some((Block::FERN, None)),
                    (b, true) if b.is_taiga() && roll < 0.25 => Some((Block::TALL_GRASS, None)),
                    (WindsweptHills | WindsweptForest | Grove, true) if roll < 0.08 => Some((Block::TALL_GRASS, None)),
                    (Desert, false) if soil == Block::SAND && roll < 0.008 => Some((Block::DEAD_BUSH, None)),
                    (b, false) if b.is_badlands() && soil == Block::RED_SAND && roll < 0.015 => {
                        Some((Block::DEAD_BUSH, None))
                    }
                    (MushroomFields, false) if soil == ob::MYCELIUM && roll < 0.01 => {
                        Some((if patch.is_multiple_of(2) { Block::RED_MUSHROOM } else { Block::BROWN_MUSHROOM }, None))
                    }
                    (MangroveSwamp, false) if soil == ob::MUD && roll < 0.03 => Some((Block::TALL_GRASS, None)),
                    _ => None,
                };
                if let Some((lower, upper)) = plant
                    && lower.can_stay_on(soil)
                {
                    blocks[above] = lower;
                    if let Some(upper) = upper {
                        blocks[index(x, y as usize + 2, z)] = upper;
                    }
                }
            }
        }
    }

    /// Generation 3 closed eyeblossoms (`pale_garden_flowers`,
    /// `flower_pale_garden`; see [`super::pale_garden::eyeblossom_attempts_square_heights`]).
    fn place_eyeblossoms(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3, tops: &java_trees::TreeTops) {
        if self.explicit_biomes().is_some_and(|biomes| !biomes.contains(&Biome::PaleGarden)) {
            return;
        }
        let mut attempts = Vec::new();
        // Generation 7 (R7c): the patches' heightmaps count the trees their
        // Java chunk grew before them (`MOTION_BLOCKING_NO_LEAVES` their
        // logs, `MOTION_BLOCKING` their leaves too).
        let mut surface = |x: i32, z: i32, leaves: bool| {
            if self.biome_source.is_none() && self.climate_biome(x, z) != Biome::PaleGarden {
                return None;
            }
            let c = self.terrain_column(x, z);
            if c.height < SEA_LEVEL {
                return None;
            }
            let trees = tops.get(&(x.div_euclid(16), z.div_euclid(16))).and_then(|d| d.tops.get(&(x, z)));
            let h = trees.map_or(c.height, |&(logs, any)| c.height.max(if leaves { any } else { logs } - 1));
            let biome = self.biome_source.map_or(c.biome, |s| s.block(self, IVec3::new(x, h + 1, z)));
            (biome == Biome::PaleGarden).then_some(h)
        };
        super::pale_garden::eyeblossom_attempts_square_heights(
            self.seed,
            base.x,
            base.z,
            CHUNK_SIZE_I,
            &mut surface,
            &mut attempts,
        );
        for p in attempts {
            let l = p - base;
            // Generation 7 (R7): a flower on the chunk's lowest layer reads
            // its soil, the top of the chunk below, from the terrain.
            if l.y == 0 && self.generation >= Generation::V7 {
                let col = self.terrain_column(p.x, p.z);
                let i = index(l.x as usize, 0, l.z as usize);
                if p.y - 1 == col.height
                    && blocks[i] == Block::AIR
                    && super::eyeblossom::CLOSED.can_stay_on(self.ground_block(col, p.x, p.z))
                {
                    blocks[i] = super::eyeblossom::CLOSED;
                }
                continue;
            }
            if !(1..CHUNK_SIZE_I).contains(&l.y) {
                continue;
            }
            let (x, y, z) = (l.x as usize, l.y as usize, l.z as usize);
            if blocks[index(x, y, z)] == Block::AIR && super::eyeblossom::CLOSED.can_stay_on(blocks[index(x, y - 1, z)])
            {
                blocks[index(x, y, z)] = super::eyeblossom::CLOSED;
            }
        }
    }

    /// Which flower a patch grows in a biome (Java's per-biome flower lists).
    fn flower(&self, biome: Biome, patch: u64, x: i32, z: i32) -> Block {
        use Biome::*;
        let pick = (patch >> 8) as usize;
        match biome {
            FlowerForest => {
                const ALL: [Block; 12] = [
                    Block::DANDELION,
                    Block::POPPY,
                    ob::ALLIUM,
                    ob::AZURE_BLUET,
                    ob::RED_TULIP,
                    ob::ORANGE_TULIP,
                    ob::WHITE_TULIP,
                    ob::PINK_TULIP,
                    ob::OXEYE_DAISY,
                    ob::CORNFLOWER,
                    ob::LILY_OF_THE_VALLEY,
                    ob::ALLIUM,
                ];
                // Flower forests sort their flowers in bands by noise.
                let n = self.patch.noise2(x as f32 / 48.0, z as f32 / 48.0);
                ALL[(((n + 1.0) * 6.0) as usize).min(11)]
            }
            Plains | SunflowerPlains => {
                const P: [Block; 9] = [
                    Block::DANDELION,
                    Block::POPPY,
                    ob::AZURE_BLUET,
                    ob::OXEYE_DAISY,
                    ob::CORNFLOWER,
                    ob::RED_TULIP,
                    ob::ORANGE_TULIP,
                    ob::WHITE_TULIP,
                    ob::PINK_TULIP,
                ];
                P[pick % P.len()]
            }
            Meadow => {
                const P: [Block; 6] =
                    [Block::DANDELION, Block::POPPY, ob::AZURE_BLUET, ob::OXEYE_DAISY, ob::CORNFLOWER, ob::ALLIUM];
                P[pick % P.len()]
            }
            Forest | DarkForest | BirchForest | OldGrowthBirchForest => {
                [Block::DANDELION, Block::POPPY, ob::LILY_OF_THE_VALLEY][pick % 3]
            }
            _ => [Block::DANDELION, Block::POPPY][pick % 2],
        }
    }

    /// Whether water touches the side of the block at local (x, y, z),
    /// looking only inside this chunk.
    fn water_beside(blocks: &[Block; CHUNK_VOLUME], x: usize, y: usize, z: usize) -> bool {
        let n = CHUNK_SIZE - 1;
        let at = |x: usize, z: usize| blocks[index(x, y, z)] == Block::WATER;
        (x > 0 && at(x - 1, z)) || (x < n && at(x + 1, z)) || (z > 0 && at(x, z - 1)) || (z < n && at(x, z + 1))
    }

    /// Writes a block if it falls inside this chunk. Trunks may replace
    /// leaves; leaves only fill air. Mangrove roots and logs may also grow
    /// into water and mud. This makes overlapping trees resolve the same
    /// way no matter which chunk (and order) places them.
    #[inline]
    fn put(blocks: &mut [Block; CHUNK_VOLUME], base: IVec3, p: IVec3, b: Block) {
        let l = p - base;
        if l.cmplt(IVec3::ZERO).any() || l.cmpge(IVec3::splat(CHUNK_SIZE_I)).any() {
            return;
        }
        let slot = &mut blocks[index(l.x as usize, l.y as usize, l.z as usize)];
        let mangrove = b == ob::MANGROVE_ROOTS || b == Block::MANGROVE_LOG;
        if *slot == Block::AIR
            || (!b.is_leaves() && slot.is_leaves())
            || (mangrove && (*slot == Block::WATER || *slot == ob::MUD || slot.is_replaceable()))
            || (b.is_log() && slot.kind() == super::block::RenderKind::Cross)
            || (super::creaking::heart(b).is_some() && *slot == ob::PALE_OAK_LOG)
        {
            *slot = b;
        }
    }

    /// Finds a dry-land spawn point near the origin.
    pub fn find_spawn(&self) -> IVec3 {
        if self.end.is_some() {
            return super::end::SPAWN;
        }
        if let Some(flat) = &self.flat {
            return self.flat_spawn(flat);
        }
        if self.is_debug() {
            return super::debug_world::SPAWN;
        }
        let (step, highest) = self.spawn_search();
        for r in 0..96 {
            for i in 0..(r * 8).max(1) {
                let a = i as f32 / (r * 8).max(1) as f32 * std::f32::consts::TAU;
                let x = (a.cos() * r as f32 * step) as i32;
                let z = (a.sin() * r as f32 * step) as i32;
                let land = self.land_biome(x, z);
                if land.is_watery() || land.is_peak() {
                    continue;
                }
                let c = self.terrain_column(x, z);
                let one = self.sea_floor.is_some();
                if c.height > self.sea_level
                    && c.height < highest
                    && (one || !c.biome.is_watery() && !c.biome.is_peak())
                {
                    return IVec3::new(x, c.height + 1, z);
                }
            }
        }
        IVec3::new(0, self.terrain_column(0, 0).height.max(self.sea_level) + 1, 0)
    }
}

/// Share of tree cells that grow a tree, per biome.
fn tree_density(biome: Biome) -> f32 {
    use Biome::*;
    match biome {
        Jungle | DarkForest => 0.95,
        PaleGarden => 0.85,
        BambooJungle => 0.45,
        Forest | FlowerForest | BirchForest | OldGrowthBirchForest => 0.75,
        OldGrowthPineTaiga | OldGrowthSpruceTaiga => 0.8,
        Taiga | SnowyTaiga => 0.6,
        MangroveSwamp => 0.7,
        WindsweptForest => 0.5,
        Grove => 0.45,
        Swamp => 0.3,
        CherryGrove => 0.3,
        SparseJungle => 0.25,
        WoodedBadlands => 0.25,
        Savanna | SavannaPlateau => 0.14,
        WindsweptSavanna => 0.08,
        Desert => 0.1,
        Plains | SunflowerPlains => 0.05,
        // Six `trees_dappled_forest` attempts a chunk (generation 5).
        DappledForest => 0.59,
        Meadow => 0.03,
        WindsweptHills => 0.08,
        SnowyPlains => 0.03,
        MushroomFields => 0.06,
        Badlands | ErodedBadlands => 0.05,
        WindsweptGravellyHills => 0.03,
        _ => 0.0,
    }
}

/// Grows a biome's tree on `ground` (whose block is `soil`). Returns false
/// when nothing grows there.
fn grow_tree_for(biome: Biome, soil: Block, ground: IVec3, v: u32, pick: u64, v2: bool, put: Put) -> bool {
    use Biome::*;
    let grass = matches!(soil, Block::GRASS | Block::SNOWY_GRASS) || soil == ob::PODZOL || soil == ob::COARSE_DIRT;
    match biome {
        Desert if soil == Block::SAND && v2 => cactus_v2(ground, v, put),
        Badlands | ErodedBadlands if soil == Block::RED_SAND && v2 => cactus_v2(ground, v, put),
        Desert if soil == Block::SAND => cactus(ground, v, put),
        Badlands | ErodedBadlands if soil == Block::RED_SAND => cactus(ground, v, put),
        WoodedBadlands if grass => oak(ground, v % 2, put),
        MushroomFields if soil == ob::MYCELIUM => huge_mushroom(ground, v, pick < 50, put),
        MangroveSwamp if soil == ob::MUD || soil == Block::WATER || grass => mangrove(ground, v, put),
        _ if !grass => return false,
        Taiga | SnowyTaiga | Grove | SnowyPlains if pick < 33 => pine(ground, v, put),
        Taiga | SnowyTaiga | Grove | SnowyPlains => spruce(ground, v, put),
        OldGrowthSpruceTaiga | OldGrowthPineTaiga if pick < 40 && v2 => {
            mega_spruce_v2(ground, v, biome == OldGrowthPineTaiga, put)
        }
        OldGrowthSpruceTaiga if pick < 40 => mega_spruce(ground, v, false, put),
        OldGrowthPineTaiga if pick < 40 => mega_spruce(ground, v, true, put),
        OldGrowthSpruceTaiga | OldGrowthPineTaiga if pick < 70 => spruce(ground, v, put),
        OldGrowthSpruceTaiga | OldGrowthPineTaiga => pine(ground, v, put),
        WindsweptForest | WindsweptHills | WindsweptGravellyHills if pick < 60 => spruce(ground, v, put),
        WindsweptForest | WindsweptHills | WindsweptGravellyHills => oak(ground, v, put),
        BirchForest => birch(ground, v, put),
        OldGrowthBirchForest => tall_birch(ground, v, put),
        Forest | FlowerForest if pick < 20 => birch(ground, v, put),
        Forest | FlowerForest if pick < 28 => fancy_oak(ground, v, put),
        DarkForest if pick < 5 => huge_mushroom(ground, v, pick < 3, put),
        DarkForest if pick < 72 => dark_oak(ground, v, put),
        DarkForest if pick < 85 => birch(ground, v, put),
        PaleGarden if pick < 90 => pale_oak(ground, v, put),
        CherryGrove => cherry(ground, v, put),
        Jungle | BambooJungle | SparseJungle if pick < 12 && biome != SparseJungle && v2 => {
            mega_jungle_v2(ground, v, put)
        }
        Jungle | BambooJungle | SparseJungle if pick < 12 && biome != SparseJungle => mega_jungle(ground, v, put),
        Jungle | BambooJungle | SparseJungle if pick < 50 => jungle(ground, v, put),
        Jungle | BambooJungle | SparseJungle if pick < 90 => jungle_bush(ground, v, put),
        Savanna | SavannaPlateau | WindsweptSavanna if pick < 80 => acacia(ground, v, put),
        Swamp => swamp_oak(ground, v, put),
        Plains | SunflowerPlains | Meadow if pick < 15 => fancy_oak(ground, v, put),
        Meadow if pick < 50 => birch(ground, v, put),
        _ if biome.is_cold() => spruce(ground, v, put),
        _ => oak(ground, v, put),
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A biome asked for far from any chunk comes from the climate alone
    /// where no cave biome can change it: the same biome either way.
    #[test]
    fn a_biome_is_the_same_with_and_without_its_column() {
        for (seed, generation) in [(1, Generation::V2), (7, Generation::V5), (42, Generation::LATEST)] {
            let g = Generator::with_generation(seed, Dimension::Overworld, generation);
            let (mut caves, mut quick) = (0, 0);
            for i in 0..60 {
                let (cx, cz) = (i * 37 - 1000, i * 53 - 1700);
                let cells = (0..48).map(|k| IVec3::new(cx * 32 + k * 5 % 32, 62 - (k % 7) * 18, cz * 32 + k * 11 % 32));
                let cells: Vec<_> = cells.collect();
                assert!(g.ready_columns(cells[0].x, cells[0].z).is_none());
                // A fresh generator has no column cached, so each lookup
                // takes the quick way where there is one.
                let fresh: Vec<_> = cells
                    .iter()
                    .map(|&p| {
                        let biome = g.biome_at(p);
                        quick += usize::from(g.ready_columns(p.x, p.z).is_none());
                        biome
                    })
                    .collect();
                g.column(cells[0].x, cells[0].z);
                assert!(g.ready_columns(cells[0].x, cells[0].z).is_some());
                for (&p, b) in cells.iter().zip(fresh) {
                    let col = g.column(p.x, p.z);
                    let cave = super::super::deep_dark::cave_biome(generation, &col.climate, col.height, p.y);
                    assert_eq!(b, cave.unwrap_or(col.biome), "{p}");
                    caves += usize::from(cave.is_some());
                }
            }
            assert!(caves > 0 && quick > 0, "{caves} cave biomes, {quick} quick answers");
        }
    }

    #[test]
    fn column_cache_shares_concurrent_builds_and_evicts_the_oldest_collision() {
        use std::sync::Barrier;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let g = Generator::new(1);
        let field = g.chunk_columns(IVec2::ZERO);
        let cache = ColumnCache::default();
        let starts = Barrier::new(4);
        let builds = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    starts.wait();
                    let found = cache.get(IVec2::ZERO, || {
                        builds.fetch_add(1, Ordering::Relaxed);
                        Arc::clone(&field)
                    });
                    assert!(Arc::ptr_eq(&found, &field));
                });
            }
        });
        assert_eq!(builds.into_inner(), 1);

        for x in 1..=8 {
            cache.get(IVec2::new(-8 * x, 0), || Arc::clone(&field));
        }
        cache.get(IVec2::new(-8, 0), || panic!("lost a newer column"));
        let replacement = g.chunk_columns(IVec2::X);
        let found = cache.get(IVec2::ZERO, || Arc::clone(&replacement));
        assert!(Arc::ptr_eq(&found, &replacement));
    }

    /// A second caller waits for an in-flight build instead of starting its
    /// own, and evicting a cell mid-build keeps its field bound to its key.
    #[test]
    fn column_cache_waits_for_in_flight_builds_and_survives_eviction_mid_build() {
        use std::sync::mpsc;
        use std::time::{Duration, Instant};

        let g = Generator::new(1);
        let (field, other, cache) = (g.chunk_columns(IVec2::ZERO), g.chunk_columns(IVec2::X), ColumnCache::default());
        let (cache, field, other) = (&cache, &field, &other);
        let blocked_build = |pos: IVec2| {
            let (started, wait_started) = mpsc::channel();
            let (release, wait_release) = mpsc::channel::<()>();
            let builder = move || {
                cache.get(pos, || {
                    started.send(()).unwrap();
                    // A cache that held its bucket lock while building would
                    // block the test before release; time out and fail instead.
                    wait_release.recv_timeout(Duration::from_secs(10)).expect("build never released");
                    Arc::clone(field)
                })
            };
            (builder, wait_started, release)
        };
        std::thread::scope(|scope| {
            // A waiter arriving mid-build shares it.
            let (builder, started, release) = blocked_build(IVec2::ZERO);
            let builder = scope.spawn(builder);
            started.recv().unwrap();
            let waiter = scope.spawn(|| cache.get(IVec2::ZERO, || panic!("built the same field twice")));
            // The bucket, the builder and the waiter each hold the in-flight cell.
            let holders = || {
                let bucket = cache.buckets[0][0].lock().unwrap();
                bucket.iter().find(|(key, _)| *key == IVec2::ZERO).map_or(0, |(_, cell)| Arc::strong_count(cell))
            };
            let deadline = Instant::now() + Duration::from_secs(10);
            while holders() < 3 {
                assert!(Instant::now() < deadline, "the second caller never found the in-flight cell");
                std::thread::yield_now();
            }
            release.send(()).unwrap();
            assert!(Arc::ptr_eq(&builder.join().unwrap(), field));
            assert!(Arc::ptr_eq(&waiter.join().unwrap(), field));

            // Eight newer collisions evict a cell mid-build.
            let (builder, started, release) = blocked_build(IVec2::X);
            let builder = scope.spawn(builder);
            started.recv().unwrap();
            for x in 1..=8 {
                cache.get(IVec2::new(1 + 8 * x, 0), || Arc::clone(other));
            }
            assert!(Arc::ptr_eq(&cache.get(IVec2::X, || Arc::clone(other)), other));
            release.send(()).unwrap();
            assert!(Arc::ptr_eq(&builder.join().unwrap(), field));
            // The evicted build finishing late doesn't replace the newer entry.
            assert!(Arc::ptr_eq(&cache.get(IVec2::X, || panic!("lost the newer entry")), other));
        });
    }

    #[test]
    fn loaded_biomes_survive_density_cache_eviction_and_surface_edits() {
        use crate::entity::MobWorld;
        use crate::world::World;
        use std::time::{Duration, Instant};

        for generation in [Generation::V1, Generation::V2, Generation::V3] {
            let g = Arc::new(Generator::with_generation(7, Dimension::Overworld, generation));
            let mut world = World::new_remote(g.clone(), 2);
            // Include negative columns and both sides of storage chunk boundaries.
            let mut positions = vec![IVec3::new(-2, 0, -1), IVec3::ZERO, IVec3::new(29, 0, 29)];
            for biome in [Biome::LushCaves, Biome::DripstoneCaves, Biome::DeepDark] {
                if biome == Biome::DeepDark && generation == Generation::V1 {
                    continue;
                }
                let at = g.nearest_biome(IVec2::ZERO, biome, 16_000).expect("cave biome");
                positions.push(super::super::chunk::chunk_of(at).with_y(0));
            }
            positions.sort_unstable_by_key(|p| (p.x, p.z));
            positions.dedup();
            for &pos in &positions {
                world.receive_chunk(pos, Arc::new(ChunkData::Uniform(Block::AIR)));
                let p = pos * CHUNK_SIZE_I;
                assert_eq!(world.cave_biome(p), g.biome_at(p), "pending worker fallback");
            }
            let deadline = Instant::now() + Duration::from_secs(10);
            while world.columns.values().any(|c| c.biome_heights.is_none()) {
                world.update(glam::DVec3::ZERO);
                assert!(Instant::now() < deadline, "worker did not deliver biome heights");
                std::thread::sleep(Duration::from_millis(1));
            }

            let mut expected = Vec::new();
            for &pos in &positions {
                for x in [0, 1, 15, 30, 31] {
                    for z in [0, 1, 15, 30, 31] {
                        let p = pos * CHUNK_SIZE_I + IVec3::new(x, 0, z);
                        let h = g.column(p.x, p.z).height;
                        for y in [-64, -63, -1, 0, 1, 319, h - 19, h - 20, h - 119, h - 120] {
                            let p = p.with_y(y);
                            expected.push((p, g.biome_at(p)));
                        }
                    }
                }
                // Replace the loaded surface with player/host edits. Biome depth
                // still uses generated terrain, never this new heightmap.
                world.receive_chunk(pos, Arc::new(ChunkData::Uniform(Block::STONE)));
            }
            g.columns.clear();
            for (p, biome) in expected {
                assert_eq!(world.cave_biome(p), biome, "{generation:?} at {p}");
                assert_eq!(world.snow_golem_melts(p), biome.snow_golem_melts());
            }
            assert!(g.columns.is_empty(), "gameplay rebuilt evicted density columns");

            for pos in positions {
                world.remove_chunk(pos);
            }
            assert!(world.columns.is_empty(), "unloading releases the retained heights");
            assert_eq!(world.cave_biome(IVec3::ZERO), g.biome_at(IVec3::ZERO), "unloaded fallback");
        }
    }

    #[test]
    fn biome_heights_leave_nether_and_end_queries_unchanged() {
        use crate::entity::MobWorld;
        for dimension in [Dimension::Nether, Dimension::End] {
            let g = Arc::new(Generator::for_dimension(7, dimension));
            assert!(g.biome_heights(IVec2::ZERO).is_none());
            let world = crate::world::World::new_headless(g.clone(), Default::default(), 2);
            for p in [IVec3::ZERO, IVec3::new(-33, 64, 31), IVec3::new(32, 128, -1)] {
                assert_eq!(world.cave_biome(p), g.biome_at(p));
            }
        }
    }

    /// Golden block IDs of the generator. The Overworld values were
    /// re-captured for the 1.18-style generator (v0.6) and again for amethyst
    /// geodes (GEN-02; unchanged with geode painting disabled); the Nether
    /// and End values are unchanged.
    #[test]
    fn generated_chunk_hashes_stay_identical() {
        for (dimension, seed, expected) in [
            (Dimension::Overworld, 12345, 0x7226_5ae3_523b_5e82u64),
            (Dimension::Overworld, 99, 0x0f6d_a0e4_5a69_ed91u64),
            (Dimension::Nether, 12345, 0xb0c9_36c6_81b7_bfd5u64),
            (Dimension::End, 12345, 0xc5aa_2549_4a63_5b2bu64),
        ] {
            let g = Generator::with_generation(seed, dimension, Generation::V1);
            let mut hash = 0xcbf2_9ce4_8422_2325u64;
            let (lo, hi) = (dimension.chunk_rows().start, dimension.chunk_rows().end);
            let mut positions: Vec<_> =
                (-3..=3).flat_map(|x| (-3..=3).flat_map(move |z| (lo..hi).map(move |y| IVec3::new(x, y, z)))).collect();
            positions.extend([IVec3::new(-31, 0, 17), IVec3::new(17, 1, -23), IVec3::new(4, 4, 39)]);
            if dimension != Dimension::Overworld {
                positions.retain(|p| (0..8).contains(&p.y));
            }
            for p in positions {
                g.generate(p).for_each_block(|block| {
                    for byte in block.0.to_le_bytes() {
                        hash = (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
                    }
                });
            }
            assert_eq!(hash, expected, "{dimension:?} seed {seed}: {hash:#x}");
        }
    }

    /// Golden block IDs and structure features of [`Generation::V2`], so
    /// v0.14's structure work for generation 3 can't leak into generation-2
    /// worlds. Beyond generation 1's chunk set, each seed covers its nearest
    /// village (all of it), mineshaft and three temple-family structures,
    /// several of them at negative coordinates. Features hash as their
    /// `Debug` text (positions, loot seeds, styles). Captured at v0.14's
    /// start, when generation 3 still generated the same as 2.
    #[test]
    fn generation_2_chunk_hashes_stay_identical() {
        use super::super::temples::Kind;
        for (seed, village, mineshaft, temples, expected) in [
            (
                12345,
                IVec3::new(320, 81, -192),
                IVec3::new(-2, -13, 25),
                [
                    (Kind::Igloo, IVec3::new(1064, 70, 24)),
                    (Kind::Shipwreck, IVec3::new(-184, 49, -328)),
                    (Kind::Monument, IVec3::new(-392, 47, -360)),
                ],
                (0x36f4_0c55_2075_d5b8u64, 0x5946_d764_e86f_3f07u64),
            ),
            (
                99,
                IVec3::new(160, 65, 320),
                IVec3::new(-117, 23, -18),
                [
                    (Kind::Igloo, IVec3::new(-408, 75, -296)),
                    (Kind::OceanRuin, IVec3::new(376, 34, 40)),
                    (Kind::Shipwreck, IVec3::new(488, 36, 200)),
                ],
                (0x020f_a375_d584_5a01u64, 0xae5c_ac34_6db8_c4cfu64),
            ),
        ] {
            let g = Generator::with_generation(seed, Dimension::Overworld, Generation::V2);
            assert_eq!(g.villages.nearest(&g, IVec3::ZERO), Some(village), "seed {seed} village");
            assert_eq!(g.mineshafts.nearest(&g, IVec3::ZERO), Some(mineshaft), "seed {seed} mineshaft");
            let (lo, hi) = (Dimension::Overworld.chunk_rows().start, Dimension::Overworld.chunk_rows().end);
            let mut positions: Vec<_> =
                (-3..=3).flat_map(|x| (-3..=3).flat_map(move |z| (lo..hi).map(move |y| IVec3::new(x, y, z)))).collect();
            positions.extend([IVec3::new(-31, 0, 17), IVec3::new(17, 1, -23), IVec3::new(4, 4, 39)]);
            // The chunks around a block position, `r` chunk columns out and
            // one row above and below.
            let around = |p: IVec3, r: i32| {
                let c = p.div_euclid(IVec3::splat(CHUNK_SIZE_I));
                (-r..=r).flat_map(move |x| (-r..=r).flat_map(move |z| (-1..=1).map(move |y| c + IVec3::new(x, y, z))))
            };
            positions.extend(around(village, 3));
            positions.extend(around(mineshaft, 1));
            for (kind, at) in temples {
                assert_eq!(g.temples.nearest(&g, kind, IVec2::ZERO, 3000), Some(at), "seed {seed} {kind:?}");
                positions.extend(around(at, 1));
            }
            let mut seen = std::collections::HashSet::new();
            positions.retain(|p| seen.insert(*p));

            let fnv = |hash: &mut u64, bytes: &[u8]| {
                for &byte in bytes {
                    *hash = (*hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
                }
            };
            let (mut blocks, mut features) = (0xcbf2_9ce4_8422_2325u64, 0xcbf2_9ce4_8422_2325u64);
            let mut village_features = 0;
            for p in positions {
                g.generate(p).for_each_block(|block| fnv(&mut blocks, &block.0.to_le_bytes()));
                let found = g.structure_features(p);
                village_features +=
                    found.iter().filter(|(_, f)| matches!(f, super::super::fortress::Feature::VillageHome(_))).count();
                fnv(&mut features, format!("{p:?} {found:?}").as_bytes());
            }
            assert!(village_features > 0, "seed {seed}: the village's houses are in the set");
            assert_eq!((blocks, features), expected, "seed {seed}: ({blocks:#x}, {features:#x})");
        }
    }

    /// Golden block IDs and structure features of [`Generation::V3`] (v0.14,
    /// tagged 2026-11-16), so v0.15's generation 4 work (woodland mansions
    /// and the template catalogues) can't leak into generation-3 worlds.
    /// Beyond generation 1's chunk set, each seed covers its nearest
    /// village, outpost, trail ruins, ancient city and trial chamber. Their
    /// positions are part of the structure hash. Captured at v0.15's start.
    #[test]
    fn generation_3_chunk_hashes_stay_identical() {
        use super::super::temples::Kind;
        for (seed, expected) in [
            (12345, (0x7a4a_60f4_f1f4_1b0bu64, 0xee68_342d_682a_ed93u64)),
            (99, (0xa887_2f0f_db52_d162u64, 0x37bf_202b_caf9_7215u64)),
        ] {
            let g = Generator::with_generation(seed, Dimension::Overworld, Generation::V3);
            let fnv = |hash: &mut u64, bytes: &[u8]| {
                for &byte in bytes {
                    *hash = (*hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
                }
            };
            let (mut blocks, mut features) = (0xcbf2_9ce4_8422_2325u64, 0xcbf2_9ce4_8422_2325u64);
            let structures = [
                ("village", g.villages.nearest(&g, IVec3::ZERO), 3),
                ("outpost", g.temples.nearest(&g, Kind::Outpost, IVec2::ZERO, 3000), 2),
                ("trail ruins", g.trail_ruins.nearest(&g, IVec2::ZERO, 3000), 1),
                ("ancient city", g.ancient_cities.nearest(&g, IVec2::ZERO, 3000), 2),
                ("trial chamber", g.trial_chambers.nearest(&g, IVec2::ZERO, 3000), 2),
            ];
            let (lo, hi) = (Dimension::Overworld.chunk_rows().start, Dimension::Overworld.chunk_rows().end);
            let mut positions: Vec<_> =
                (-3..=3).flat_map(|x| (-3..=3).flat_map(move |z| (lo..hi).map(move |y| IVec3::new(x, y, z)))).collect();
            positions.extend([IVec3::new(-31, 0, 17), IVec3::new(17, 1, -23), IVec3::new(4, 4, 39)]);
            let around = |p: IVec3, r: i32| {
                let c = p.div_euclid(IVec3::splat(CHUNK_SIZE_I));
                (-r..=r).flat_map(move |x| (-r..=r).flat_map(move |z| (-1..=1).map(move |y| c + IVec3::new(x, y, z))))
            };
            for (name, at, r) in structures {
                // Not every seed has every structure within reach; a missing
                // one is pinned as missing.
                let Some(at) = at else {
                    fnv(&mut features, format!("{name} none").as_bytes());
                    continue;
                };
                fnv(&mut features, format!("{name} {at:?}").as_bytes());
                positions.extend(around(at, r));
            }
            let mut seen = std::collections::HashSet::new();
            positions.retain(|p| seen.insert(*p));
            for p in positions {
                g.generate(p).for_each_block(|block| fnv(&mut blocks, &block.0.to_le_bytes()));
                fnv(&mut features, format!("{p:?} {:?}", g.structure_features(p)).as_bytes());
            }
            assert_eq!((blocks, features), expected, "seed {seed}: ({blocks:#x}, {features:#x})");
        }
    }

    /// Generation 4 (v0.15) must never change: every v0.16 world change
    /// goes in generation 5. Pins blocks and structure features in the
    /// Overworld around spawn and the nearest village, outpost, trail ruins,
    /// ancient city, trial chamber, mansion, stronghold and mineshaft; in the
    /// Nether around spawn, the nearest fortress and bastion; and in the End
    /// on the central island and an outer-island stretch.
    #[test]
    fn generation_4_chunk_hashes_stay_identical() {
        use super::super::temples::Kind;
        let fnv = |hash: &mut u64, bytes: &[u8]| {
            for &byte in bytes {
                *hash = (*hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
            }
        };
        let around = |p: IVec3, r: i32, rows: std::ops::Range<i32>| {
            let c = p.div_euclid(IVec3::splat(CHUNK_SIZE_I));
            let rows = rows.clone();
            (-r..=r).flat_map(move |x| {
                let rows = rows.clone();
                (-r..=r).flat_map(move |z| rows.clone().map(move |y| IVec3::new(c.x + x, y, c.z + z)))
            })
        };
        let column = |c: IVec3| (c.y - 1)..(c.y + 2);
        let mut got = Vec::new();
        for seed in [12345u64, 99] {
            for dimension in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
                let g = Generator::with_generation(seed, dimension, Generation::V4);
                let (mut blocks, mut features) = (0xcbf2_9ce4_8422_2325u64, 0xcbf2_9ce4_8422_2325u64);
                let rows = dimension.chunk_rows();
                let mut positions: Vec<IVec3> = match dimension {
                    Dimension::End => around(IVec3::ZERO, 3, rows.clone())
                        .chain(around(IVec3::new(1200, 0, 300), 2, rows.clone()))
                        .collect(),
                    _ => around(IVec3::ZERO, 2, rows.clone()).collect(),
                };
                let structures: Vec<(&str, Option<IVec3>, i32)> = match dimension {
                    Dimension::Overworld => vec![
                        ("village", g.villages.nearest(&g, IVec3::ZERO), 3),
                        ("outpost", g.temples.nearest(&g, Kind::Outpost, IVec2::ZERO, 3000), 2),
                        ("trail ruins", g.trail_ruins.nearest(&g, IVec2::ZERO, 3000), 1),
                        ("ancient city", g.ancient_cities.nearest(&g, IVec2::ZERO, 3000), 2),
                        ("trial chamber", g.trial_chambers.nearest(&g, IVec2::ZERO, 3000), 2),
                        ("mansion", g.temples.nearest(&g, Kind::Mansion, IVec2::ZERO, 12000), 2),
                        ("stronghold", g.strongholds.nearest(&g, IVec3::ZERO), 2),
                        ("mineshaft", g.mineshafts.nearest(&g, IVec3::ZERO), 1),
                    ],
                    Dimension::Nether => vec![
                        ("fortress", g.nearest_fortress(IVec2::ZERO), 2),
                        ("bastion", g.nether.as_ref().and_then(|n| n.fortresses.bastions.nearest(IVec2::ZERO)), 2),
                    ],
                    Dimension::End => vec![],
                    Dimension::Custom(_) => unreachable!("only the built-in dimensions have golden fixtures"),
                };
                for (name, at, r) in structures {
                    let Some(at) = at else {
                        fnv(&mut features, format!("{name} none").as_bytes());
                        continue;
                    };
                    fnv(&mut features, format!("{name} {at:?}").as_bytes());
                    let c = at.div_euclid(IVec3::splat(CHUNK_SIZE_I));
                    let ys = column(c);
                    positions.extend(around(at, r, ys.start.max(rows.start)..ys.end.min(rows.end)));
                }
                let mut seen = std::collections::HashSet::new();
                positions.retain(|p| seen.insert(*p));
                for p in positions {
                    g.generate(p).for_each_block(|block| fnv(&mut blocks, &block.0.to_le_bytes()));
                    fnv(&mut features, format!("{p:?} {:?}", g.structure_features(p)).as_bytes());
                }
                got.push((seed, dimension.name(), blocks, features));
            }
        }
        let expected: [(u64, &str, u64, u64); 6] = [
            (12345, "overworld", 0x29c9_7a5b_559c_416a, 0x1268_69d5_c171_fd59),
            (12345, "nether", 0xed87_ce93_de7c_6d20, 0xf7a7_7011_1015_26fd),
            (12345, "end", 0xe4de_1648_e0b2_46db, 0x1806_a074_0327_f605),
            (99, "overworld", 0xc1c6_34b8_4cb8_4603, 0x363d_5b56_632e_f156),
            (99, "nether", 0x88da_9bcc_aee7_cd7e, 0x51fa_3b17_9c36_651c),
            (99, "end", 0xd9e0_ccff_e7a9_6153, 0x1806_a074_0327_f605),
        ];
        for got in &got {
            println!("PIN ({}, \"{}\", {:#x}, {:#x}),", got.0, got.1, got.2, got.3);
        }
        for (got, expected) in got.iter().zip(expected) {
            assert_eq!(*got, expected, "generation 4 changed: {got:#x?}");
        }
    }

    #[test]
    fn saved_worlds_keep_their_generation() {
        assert_eq!(Generation::from_prop(None), Generation::V1, "worlds from before v0.13");
        assert_eq!(Generation::from_prop(Some("1")), Generation::V1);
        assert_eq!(Generation::from_prop(Some("2")), Generation::V2);
        assert_eq!(Generation::from_prop(Some("3")), Generation::V3);
        assert_eq!(Generation::from_prop(Some("4")), Generation::V4);
        assert_eq!(Generation::from_prop(Some("5")), Generation::V5);
        assert_eq!(Generation::from_prop(Some("6")), Generation::V6);
        assert_eq!(Generation::from_prop(Some("7")), Generation::V7);
        assert_eq!(Generation::from_prop(Some("8")), Generation::V8);
        assert_eq!(Generation::from_prop(Some("9")), Generation::V9);
        assert_eq!(Generation::from_prop(Some("10")), Generation::V10);
        assert_eq!(Generation::from_prop(Some("11")), Generation::V11);
        assert_eq!(Generation::from_prop(Some("12")), Generation::V12);
        assert_eq!(Generation::from_prop(Some("99")), Generation::LATEST);
        assert_eq!(Generation::from_prop(Some(&Generation::LATEST.number().to_string())), Generation::LATEST);
        assert_eq!(Generator::new(1).generation, Generation::LATEST);
    }

    #[test]
    fn generation_is_deterministic() {
        let g = Generator::new(1234);
        for p in [IVec3::new(0, 1, 0), IVec3::new(-3, 2, 5), IVec3::new(7, -1, -2)] {
            let a = g.generate(p);
            let b = g.generate(p);
            let (mut va, mut vb) = (Vec::new(), Vec::new());
            a.for_each_block(|x| va.push(x));
            b.for_each_block(|x| vb.push(x));
            assert!(va == vb);
        }
    }

    #[test]
    fn terrain_has_varied_heights_and_biomes() {
        let g = Generator::new(99);
        let mut heights = Vec::new();
        let mut biomes = std::collections::HashSet::new();
        for i in -60..60 {
            for j in -60..60 {
                let c = g.column(i * 96, j * 96);
                heights.push(c.height);
                biomes.insert(c.biome);
            }
        }
        let min = *heights.iter().min().unwrap();
        let max = *heights.iter().max().unwrap();
        assert!(min < 40 && max > 170, "height range {min}..{max}");
        assert!(biomes.len() >= 35, "{} biomes", biomes.len());
    }

    #[test]
    fn surface_grows_grass_and_flowers() {
        let g = Generator::new(99);
        let mut counts = std::collections::HashMap::new();
        for cx in -8..8 {
            for cz in -8..8 {
                for cy in 1..5 {
                    g.generate(IVec3::new(cx, cy, cz)).for_each_block(|b| {
                        if b.kind() == crate::world::block::RenderKind::Cross {
                            *counts.entry(b).or_insert(0) += 1;
                        }
                    });
                }
            }
        }
        assert!(counts.get(&Block::TALL_GRASS).copied().unwrap_or(0) > 100, "{counts:?}");
    }

    #[test]
    fn bedrock_floor_deepslate_and_deep_lava() {
        let g = Generator::new(99);
        let mut lava = 0;
        let mut deepslate = 0;
        for cx in -3..3 {
            for cz in -3..3 {
                let data = g.generate(IVec3::new(cx, -2, cz));
                for z in 0..CHUNK_SIZE {
                    for x in 0..CHUNK_SIZE {
                        assert_eq!(data.get(x, 0, z), Block::BEDROCK, "bedrock at y=-64");
                        for y in 0..CHUNK_SIZE {
                            match data.get(x, y, z) {
                                Block::LAVA => {
                                    lava += 1;
                                    assert!(y as i32 + BOTTOM < LAVA_LEVEL + 1 || y > 0);
                                }
                                Block::DEEPSLATE => deepslate += 1,
                                Block::STONE => panic!("stone below y=-32"),
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
        assert!(lava > 0 && deepslate > 100_000, "lava {lava}, deepslate {deepslate}");
    }

    /// Java's swamp water rule on its own: pools only at its heights, about
    /// half of the cells, only in generation 3; the rest of a generation 3
    /// swamp's y 62 floor is grass, where generation 2 keeps dirt.
    #[test]
    fn swamp_pools_follow_the_java_rule_heights_in_generation_3_only() {
        let g = Generator::new(7);
        let old = Generator::with_generation(7, Dimension::Overworld, Generation::V2);
        let col = |biome, height| Column { height, biome, frozen: false, climate: Climate::default() };
        for (biome, lowest, dry) in [(Biome::Swamp, 62, Block::GRASS), (Biome::MangroveSwamp, 60, ob::MUD)] {
            let mut pools = 0;
            for z in -32..32 {
                for x in -32..32 {
                    for y in 55..70 {
                        let pool = (lowest..SEA_LEVEL).contains(&y) && g.swamp_pool(biome, y, x, z);
                        assert_eq!(
                            g.surface_block(col(biome, y), x, z, 0) == Block::WATER,
                            pool,
                            "{biome:?} {x},{y},{z}"
                        );
                        assert_ne!(old.surface_block(col(biome, y), x, z, 0), Block::WATER);
                    }
                    if g.swamp_pool(biome, SEA_LEVEL - 1, x, z) {
                        pools += 1;
                    } else {
                        assert_eq!(g.surface_block(col(biome, SEA_LEVEL - 1), x, z, 0), dry, "{biome:?} {x},{z}");
                    }
                    // The noise is per column, the same at every rule height.
                    assert_eq!(g.swamp_pool(biome, lowest, x, z), g.swamp_pool(biome, SEA_LEVEL - 1, x, z));
                }
            }
            assert!((1200..2900).contains(&pools), "{biome:?}: {pools} of 4096 cells pool");
        }
        assert_eq!(old.surface_block(col(Biome::Swamp, SEA_LEVEL - 1), 0, 0, 0), Block::DIRT);
        assert_eq!(old.surface_block(col(Biome::Swamp, SEA_LEVEL - 2), 0, 0, 0), Block::DIRT);
        assert_eq!(g.surface_block(col(Biome::Swamp, SEA_LEVEL - 2), 0, 0, 0), Block::DIRT, "under water");
    }

    /// Defect 2 of the 2026-11-10 captures: the bare dirt flats at y 62 in
    /// swamps (seed 42 at -279,-136; seed 9 at -1040,-540), in generated
    /// chunks. Mangrove swamps pool at 60 to 62, with no seagrass on a pool.
    #[test]
    fn generation_3_swamp_shores_are_grass_with_scattered_pools() {
        let block = |g: &Generator, chunks: &mut FxHashMap<IVec3, ChunkData>, p: IVec3| {
            let c = p.div_euclid(IVec3::splat(CHUNK_SIZE_I));
            let l = p - c * CHUNK_SIZE_I;
            chunks.entry(c).or_insert_with(|| g.generate(c)).get(l.x as usize, l.y as usize, l.z as usize)
        };
        let mangrove = Generator::new(42)
            .nearest_biome(IVec2::ZERO, Biome::MangroveSwamp, 8000)
            .expect("a mangrove swamp near seed 42's origin");
        for (seed, biome, near) in [
            (42, Biome::Swamp, IVec2::new(-279, -136)),
            (9, Biome::Swamp, IVec2::new(-1040, -540)),
            (42, Biome::MangroveSwamp, IVec2::new(mangrove.x, mangrove.z)),
        ] {
            let (g, old) =
                (Generator::new(seed), Generator::with_generation(seed, Dimension::Overworld, Generation::V2));
            let (mut new_chunks, mut old_chunks) = (FxHashMap::default(), FxHashMap::default());
            let (mut dry, mut pools, mut other, mut old_dirt) = (0, 0, 0, 0);
            let lowest = if biome == Biome::Swamp { SEA_LEVEL - 1 } else { SEA_LEVEL - 3 };
            for z in near.y - 40..near.y + 40 {
                for x in near.x - 40..near.x + 40 {
                    let col = g.terrain_column(x, z);
                    if col.biome != biome || !(lowest..SEA_LEVEL).contains(&col.height) {
                        continue;
                    }
                    let at = IVec3::new(x, col.height, z);
                    let (top, above) = (block(&g, &mut new_chunks, at), block(&g, &mut new_chunks, at + IVec3::Y));
                    let pool = g.swamp_pool(biome, col.height, x, z);
                    // Generation 7 (R7): Java's 25 mangroves a chunk root in
                    // the shore; cells under a tree aren't shore to judge.
                    if biome == Biome::MangroveSwamp
                        && (top.is_log() || top == ob::MANGROVE_ROOTS || top == ob::MUDDY_MANGROVE_ROOTS)
                    {
                        continue;
                    }
                    match top {
                        Block::WATER if pool => {
                            pools += 1;
                            // Mangrove roots may stand in a pool, as in Java; seagrass may not.
                            assert!(
                                above != ob::SEAGRASS && above != ob::TALL_SEAGRASS,
                                "seagrass on the pool at {at}"
                            );
                        }
                        Block::GRASS if biome == Biome::Swamp && !pool => dry += 1,
                        b if b == ob::MUD && biome == Biome::MangroveSwamp && !pool => dry += 1,
                        // Generation 7 (R7): Java's `disk_grass` turns the mangrove
                        // swamps' mud to grass in the open and dirt under cover.
                        Block::GRASS | Block::DIRT if biome == Biome::MangroveSwamp && !pool => dry += 1,
                        // R7b: Java's trees turn the soil under their trunks
                        // to dirt (`soil_beneath_tree`).
                        Block::DIRT if biome == Biome::Swamp && above.is_log() => dry += 1,
                        Block::DIRT if biome == Biome::Swamp => panic!("bare dirt at {at}"),
                        _ => other += 1,
                    }
                    if biome == Biome::Swamp && block(&old, &mut old_chunks, at) == Block::DIRT {
                        old_dirt += 1;
                    }
                }
            }
            let seen = dry + pools + other;
            eprintln!(
                "seed {seed} {biome:?} near {near}: {dry} dry, {pools} pools, {other} other; gen 2 dirt {old_dirt}"
            );
            assert!(seen >= 40 && dry * 5 >= seen && pools * 5 >= seen && other * 10 <= seen, "seed {seed} {biome:?}");
            assert!(biome != Biome::Swamp || old_dirt * 2 >= seen, "generation 2 keeps its dirt flats");
        }
    }

    #[test]
    fn nearest_biome_finds_a_matching_column() {
        let g = Generator::new(42);
        let origin = IVec2::new(0, 0);
        let here = g.column(origin.x, origin.y).biome;
        assert_eq!(g.nearest_biome(origin, here, 256).map(|p| IVec2::new(p.x, p.z)), Some(origin));
        assert!(g.nearest_biome(origin, Biome::Ocean, 12_800).is_some());
    }

    #[test]
    fn tints_and_snow_follow_the_original_climate_samples() {
        for generation in [Generation::V1, Generation::V4, Generation::V7] {
            let g = Generator::with_generation(99, Dimension::Overworld, generation);
            for (cx, cz) in [(3, -7), (-1, 0), (0, 0)] {
                let tints = g.tint_biomes(cx, cz);
                let snow = g.snow_lines(cx, cz);
                for i in 0..CHUNK_SIZE * CHUNK_SIZE {
                    let x = cx * CHUNK_SIZE_I + (i % CHUNK_SIZE) as i32;
                    let z = cz * CHUNK_SIZE_I + (i / CHUNK_SIZE) as i32;
                    assert_eq!(tints[i], super::super::biome_tint::overworld(g.column(x, z).biome));
                    let biome = g.climate_biome(x, z);
                    let expected = if biome.is_dry() {
                        i16::MAX
                    } else if biome.is_cold() {
                        i16::MIN
                    } else {
                        (80.0 + (biome.temperature() - 0.15) * 800.0) as i16
                    };
                    assert_eq!(snow[i], expected);
                }
            }
        }
    }

    #[test]
    fn spawn_is_on_dry_land() {
        let g = Generator::new(7);
        let s = g.find_spawn();
        let c = g.column(s.x, s.z);
        assert!(c.height >= SEA_LEVEL && !c.biome.is_watery(), "{s} {:?}", c.biome);
    }

    #[test]
    fn dimension_light_attributes_match_the_reference_dimension_types() {
        let facts: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.3/lighting_spawning.json")).unwrap();
        for (dimension, name) in
            [(Dimension::Overworld, "overworld"), (Dimension::Nether, "the_nether"), (Dimension::End, "the_end")]
        {
            let reference = &facts["dimensions"][name];
            assert_eq!(dimension.ambient_light(), reference["ambient_light"].as_f64().unwrap() as f32, "{name}");
            assert_eq!(
                dimension.visual_sky_light_factor(),
                reference["visual_sky_light_factor"].as_f64().unwrap() as f32,
                "{name}"
            );
            let hex = reference["visual_ambient_light_color"].as_str().unwrap().trim_start_matches('#');
            let channels = [0, 2, 4].map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap());
            assert_eq!(dimension.ambient_light_color(), channels.map(|c| f32::from(c) / 255.0), "{name}");
        }
    }
}
