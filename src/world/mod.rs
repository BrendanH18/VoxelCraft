//! Chunk streaming, block access and edits.
//!
//! The world owns all loaded chunk data. Each frame it:
//! 1. unloads chunks that fell out of range (when the player changes chunk),
//! 2. collects finished jobs from the worker pool,
//! 3. submits generation jobs for the nearest missing chunks, and
//! 4. submits light+mesh jobs for chunks whose surrounding 3x3 columns are
//!    fully loaded.
//!
//! Finished meshes reach the renderer via [`World::drain_mesh_updates`]. Every
//! chunk carries a version number so meshes built from stale data are
//! discarded. Each chunk column also keeps a heightmap of its highest
//! light-blocking block, which seeds skylight in mesh jobs.

pub mod activity;
pub mod ancient_city;
pub mod archaeology;
mod automation;
mod bamboo;
pub mod bastion;
pub mod beacon;
pub mod bed_facing;
pub mod bees;
pub mod bell;
pub mod bell_states;
pub mod biome;
pub mod biome_edits;
pub mod biome_plants;
pub mod biome_tint;
pub mod biome_zoom;
pub mod block;
#[cfg(test)]
mod block_state_tests;
mod bone_meal;
pub mod bonus_chest;
pub mod border;
pub mod brewing;
pub mod bubble;
pub mod buried_treasure;
pub mod cactus;
pub mod camp_maps;
pub mod cave_blocks;
pub mod caves;
pub mod chest;
pub mod chunk;
mod chunk_records;
pub mod climate;
pub mod colors;
pub mod colour_blocks;
pub mod column_light;
pub mod command_block;
pub(crate) mod command_edits;
pub mod composter;
pub mod conduit;
pub mod container_loot;
pub mod container_sides;
pub mod copper;
pub mod copper_golem_statue;
pub mod crafter;
pub mod creaking;
pub mod crops;
pub mod custom_dimension;
pub mod debug_world;
pub mod deep_dark;
pub mod diagnostics;
pub mod dirt_path;
mod disks;
pub mod dismount;
pub mod dispense_behavior;
pub mod dispensing;
pub mod double_chest;
pub mod dried_ghast;
pub mod dungeon;
pub mod end;
pub mod end_blocks;
pub mod end_city;
pub mod end_islands;
pub mod end_portal;
pub mod explorer_maps;
pub mod explosion;
pub mod eyeblossom;
pub mod falling;
pub mod farmland;
mod fire;
pub use fire::Dowsed;
mod fluid;
mod foraging;
mod forced;
pub mod forms;
pub mod fortress;
pub mod frog_blocks;
pub mod frosted_ice;
pub mod furnace;
pub mod gadgets;
pub mod gen5_blocks;
mod gen_cache;
// v1.9 Track 1: the ice, snow brick and calcite building blocks.
pub mod geode;
mod growing_plant;
pub(crate) mod growth;
pub mod growth_states;
pub mod hazards;
pub mod heavy_core;
pub mod heightmap;
mod honey;
pub mod ice_blocks;
pub mod ice_calcite;
mod icebergs;
pub mod infested;
pub mod inhabited;
pub mod java_feature;
mod java_fire;
mod java_fire_table;
mod java_growth;
pub mod java_pieces;
pub mod jigsaw;
pub mod jigsaw_block;
pub mod jukebox;
pub mod lava;
pub mod leaves;
pub mod lids;
mod light_shape;
pub(crate) mod lighting;
pub mod lightning;
pub mod loot;
pub mod mansion;
pub mod maps;
pub mod mineshaft;
pub mod model_states;
pub mod monument;
pub mod mount_states;
mod navigation;
pub mod nether;
pub mod nether_biome;
pub mod nether_biome_blocks;
pub mod nether_blocks;
pub mod nether_complexes;
mod nether_decoration;
pub mod nether_features;
mod nether_flora;
pub mod nether_fossil;
mod nether_order;
pub mod nether_placed;
mod nether_surface;
pub mod noise;
pub mod offset;
pub mod ore;
pub mod overworld_blocks;
mod overworld_flora;
pub mod pale_garden;
pub mod petals;
pub mod piston;
pub mod plant_ages;
pub mod plant_soils;
pub mod poplar_trees;
pub mod portal;
pub mod potent_sulfur;
pub mod precipitation;
pub mod pumpkin_blocks;
pub mod rails;
mod random_ticks;
pub mod redstone;
pub mod redstone_blocks;
pub mod redstone_catalogue;
mod redstone_contacts;
pub mod redstone_order;
pub mod region;
pub mod relics;
pub mod ruined_portal;
#[cfg(test)]
mod rule_tests;
pub mod solid;
#[cfg(test)]
mod v12_track4_tests;
pub use chunk_records::{BUBBLE_EDGES_KEY, FLUID_TICKS_KEY, GENERATION_KEY, REGION_KEY};
pub use inhabited::INHABITED_KEY;
pub mod kept;
pub mod scaffolding;
pub mod sculk;
pub mod sculk_spread;
pub mod shape;
pub mod shipwreck;
pub mod shulker_box;
pub mod skulls;
pub mod slab_stair_states;
pub mod sniffer_egg;
pub mod sniffer_plants;
pub mod snowy;
pub mod spawn_finder;
mod spawner;
pub mod speleothem;
mod sponge;
pub mod stone_blocks;
pub mod storage;
pub mod stronghold;
pub mod structure;
pub mod structure_block;
pub mod structure_search;
pub mod sugar_cane;
pub mod sulfur_springs;
pub mod technical_blocks;
pub mod temples;
pub mod terrain;
pub mod tickets;
pub mod trail_ruins;
pub mod trees;
pub mod trial;
pub mod trial_chambers;
pub mod turned_blocks;
pub mod turtle_trample;
pub mod underground;
pub mod utilities;
pub mod vibration;
pub mod view_blocking;
pub mod village;
pub mod village_blocks;
mod village_life;
pub mod vines;
pub mod wall_states;
pub mod wall_torches;
pub mod waterlog;
pub mod wither_rose;
pub mod wood;
pub mod workstations;
pub mod world_type;
pub mod worldgen_random;
mod yielding;

use std::sync::Arc;

use glam::{DVec3, IVec2, IVec3};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::mesh::{self, D, MARGIN, MeshData, MeshInput, NO_HEIGHT, Neighborhood, REGION_VOLUME, Region};
use crate::workers::{Job, JobResult, LoadedChunk, WorkerPool, Workers};
use block::Block;
use chunk::{CHUNK_SIZE, CHUNK_SIZE_I, ChunkData, chunk_of, local_of};
use terrain::Generator;

/// The 3³ mesh snapshot and changed-light reader masks use X, then Z,
/// then Y. The edited section itself is entry 13.
fn mesh_offset(index: usize) -> IVec3 {
    let i = index as i32;
    IVec3::new(i % 3, i / 9, i / 3 % 3) - IVec3::ONE
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RecordStatus {
    Missing,
    /// Unloading rewrites the record even if there's nothing left to keep.
    Present,
    /// Regenerated after an I/O error. Preserve unread edits until modified.
    Unread,
}

pub struct ChunkSlot {
    pub data: Arc<ChunkData>,
    pub modified: bool,
    version: u32,
    /// None until current geometry has been queued. An older Some
    /// means that lighting or tint is pending but the geometry is valid.
    meshed_version: Option<u32>,
    /// Hint into the current upload queue. Always check the position
    /// before using it, since the consumer can already have started a new frame.
    upload_index: usize,
    /// Zero when idle. A late result must still own this slot.
    active_mesh: u64,
    /// Authoritative block light; dark chunks allocate no light array.
    block_light: Option<lighting::BlockLight>,
    /// Mask of neighbouring mesh snapshots that can see changed light
    /// cells, reduced to one invalidation per reader each light pass.
    light_readers: u32,
    /// Authoritative skylight below the column heightmap; cells above it are
    /// implied sources. Absent until the column is lit, and for dark chunks.
    sky_light: Option<lighting::BlockLight>,
    /// Where random ticks may find something to change, worked out soon
    /// after the chunk's first random tick.
    ticking: random_ticks::Ticking,
    /// v1.0 Track 3b: the blocks changed since the chunk's record last
    /// held them (or it has none), so a save writes them.
    unsaved: bool,
    record: RecordStatus,
}

impl ChunkSlot {
    /// Puts `block` at a local cell, and nothing else: no light, meshes or
    /// saving.
    fn set_block(&mut self, x: usize, y: usize, z: usize, block: Block) {
        Arc::make_mut(&mut self.data).set(x, y, z, block);
        self.ticking.placed(x, y, z, block);
    }

    fn invalidate_geometry(&mut self) {
        self.version = self.version.wrapping_add(1);
        self.meshed_version = None;
    }

    fn pending_upload(&self, uploads: &[(IVec3, MeshData)], pos: IVec3) -> bool {
        uploads.get(self.upload_index).is_some_and(|(key, _)| *key == pos)
    }

    fn queue_mesh(&mut self, uploads: &mut Vec<(IVec3, MeshData)>, pos: IVec3, mesh: MeshData) {
        self.meshed_version = Some(self.version);
        if self.pending_upload(uploads, pos) {
            uploads[self.upload_index].1 = mesh;
        } else {
            self.upload_index = uploads.len();
            uploads.push((pos, mesh));
        }
    }
}

/// A generated chunk's structure features and the loot chests rolled for
/// them, which [`World::install_chunk`] registers.
type GeneratedFeatures = (Vec<(IVec3, fortress::Feature)>, Vec<(IVec3, loot::RolledChest)>);

/// A generated chunk with its generator-only follow-up work done: surface
/// decoration, structure block entities and geode fluid ticks. Workers build
/// it, because structure layouts can need terrain and cave sampling that would
/// stall the main thread when a column's first chunk arrives.
pub struct GeneratedChunk {
    pub(crate) data: Arc<ChunkData>,
    features: Vec<(IVec3, fortress::Feature)>,
    fluid_ticks: Vec<IVec3>,
    /// Water above soul sand or magma: where bubble columns start.
    bubble_seeds: Vec<IVec3>,
    /// The seeded loot chests among `features`, rolled here because an
    /// explorer map's preview would stall the main thread.
    rolled: Vec<(IVec3, loot::RolledChest)>,
    /// R7 (GEN-03): generation 7's eyeblossoms, given their first tick.
    block_ticks: Vec<IVec3>,
}

/// When a chunk being installed gets its light.
#[derive(Clone, Copy)]
enum InstallLight<'a> {
    /// At once, cell by cell from its sources and neighbours.
    Now,
    /// With the rest of its column ([`World::light_loaded_column`]), whose
    /// light its worker may have found.
    Later(Option<&'a column_light::ColumnLight>),
}

impl GeneratedChunk {
    pub fn new(generator: &Generator, pos: IVec3, mut data: ChunkData) -> Self {
        // v1.14 Track 14: what grows on a flat world's land, and the fluids
        // that flow in it, come with its own features.
        let flat = generator.is_flat() && generator.shape == terrain::Dimension::Overworld;
        if !flat {
            foraging::decorate(generator, pos, &mut data);
        }
        let features = generator.structure_features(pos);
        let mut fluid_ticks = if flat {
            generator.flat_ticks(pos)
        } else if generator.shape == terrain::Dimension::Overworld {
            generator.geodes.fluid_ticks(generator, pos * CHUNK_SIZE_I)
        } else {
            Vec::new()
        };
        // GEN-02: generation 2's springs start flowing.
        if !flat && generator.shape == terrain::Dimension::Overworld && generator.generation >= terrain::Generation::V2
        {
            fluid_ticks.extend(underground::spring_ticks(generator, pos, &data));
        }
        // GEN-04a: generation 6's and 7's Nether lava springs start flowing.
        if let Some(nether) = generator.nether_gen()
            && generator.generation >= terrain::Generation::V6
        {
            fluid_ticks.extend(if generator.generation >= terrain::Generation::V7 {
                nether_order::spring_ticks(nether, pos, &data)
            } else {
                nether_decoration::v6::spring_ticks(nether, pos, &data)
            });
        }
        let bubble_seeds = if generator.shape == terrain::Dimension::End {
            Vec::new()
        } else {
            bubble::seeds(&data, pos * CHUNK_SIZE_I)
        };
        let rolled = Self::roll_chests(generator, &data, &features);
        let block_ticks =
            if generator.shape == terrain::Dimension::Overworld && generator.generation >= terrain::Generation::V7 {
                eyeblossom::generated(&data, pos)
            } else {
                Vec::new()
            };
        // Java has nothing above tall dry grass.
        data.replace(biome_plants::TALL_DRY_GRASS_TOP, Block::AIR);
        Self { data: Arc::new(data), features, fluid_ticks, bubble_seeds, rolled, block_ticks }
    }

    fn roll_chests(
        generator: &Generator,
        data: &ChunkData,
        features: &[(IVec3, fortress::Feature)],
    ) -> Vec<(IVec3, loot::RolledChest)> {
        let mut seen = FxHashSet::default();
        features
            .iter()
            .filter_map(|&(p, feature)| {
                let l = local_of(p);
                let block = data.get(l.x as usize, l.y as usize, l.z as usize);
                let (name, seed) = spawner::chest_loot(generator, block, p, &feature)?;
                // Registration takes the first chest at each position, even
                // when it needs the level. A later roll cannot fill its slot.
                if features.len() > 1 && !seen.insert(p) {
                    return None;
                }
                Some((p, loot::RolledChest::for_worker(generator, name, seed, p)?))
            })
            .collect()
    }
}

/// Per chunk-column state, including separate skylight and weather heights.
struct Column {
    /// Shared copy-on-write, so mesh jobs can snapshot it by reference.
    heights: Arc<[i16; CHUNK_SIZE * CHUNK_SIZE]>,
    weather: precipitation::WeatherHeights,
    loaded: i32,
    /// v1.2 Track 9: each column's biome colour id
    /// ([`biome_tint`]), once a worker has worked them out.
    tints: Option<biome_tint::ColumnIds>,
    /// Snow lines (see `Generator::snow_lines`), worked out with the colours.
    snow: Option<Box<[i16; CHUNK_SIZE * CHUNK_SIZE]>>,
    /// Original terrain heights, retained independently of the generator's
    /// evictable density cache and the player's edited surface heightmap.
    biome_heights: Option<Box<[i16; CHUNK_SIZE * CHUNK_SIZE]>>,
    /// Gameplay skylight has been seeded from the complete heightmap.
    sky_lit: bool,
}

/// A raycast's block hit: the cell, the face normal it entered through and
/// the world point where it met the block's outline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockHit {
    pub cell: IVec3,
    pub normal: IVec3,
    pub point: DVec3,
}

/// One outline pick and the limit it sets on entity rays from the same eye.
#[derive(Clone, Copy, Debug)]
pub struct Crosshair {
    pub block: Option<BlockHit>,
    pub entity_reach: f64,
    /// A fence knot is targeted through the outline of its fence,
    /// but uses entity reach even when it exceeds block reach.
    pub(crate) knot_cell: Option<IVec3>,
}

#[derive(Clone, Copy)]
enum RaycastMode {
    /// A geometric query, including the mod SDK. A ray starting inside
    /// a shape has distance zero and no entry face.
    Outline,
    /// Player pick, optionally holding a block with a full outline.
    Player(Option<Block>),
    Sources,
    Fluids,
}

impl RaycastMode {
    fn hits(self, b: Block) -> bool {
        b.is_targetable()
            || match self {
                Self::Outline => false,
                Self::Player(held) => held == Some(Block::LIGHT) && b.is_light(),
                Self::Sources => b == Block::WATER || b == Block::LAVA || b.is_waterlogged() || bubble::is_column(b),
                Self::Fluids => b.is_fluid() || b.is_waterlogged() || bubble::is_column(b),
            }
    }
}

/// A wall walk already owns its downward notifications. All other
/// shape work, including whether a walk can start, follows the edit flags.
#[derive(Clone, Copy, PartialEq, Eq)]
enum WallUpdates {
    Start,
    InProgress,
}

/// The game rules which change how blocks tick, as Java 26.3 defaults them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldRules {
    /// `tnt_explodes`: TNT blocks can be primed and primed TNT detonates.
    pub tnt_explodes: bool,
    /// `water_source_conversion`: flowing water between two sources becomes one.
    pub water_source_conversion: bool,
    /// `lava_source_conversion`: the same for lava.
    pub lava_source_conversion: bool,
    /// `fire_spread_radius_around_player`: fire ticks within this many blocks
    /// of a player; 0 stops fire and -1 removes the limit.
    pub fire_spread_radius: i32,
    /// The world difficulty's id (Java's `Difficulty.getId`), which fire
    /// spreading reads.
    pub difficulty: u8,
    pub max_snow_accumulation_height: u8,
    /// `spawn_wardens`: summoning shriekers answer with a warden.
    pub spawn_wardens: bool,
    /// v1.0 R2: `entity_drops`: a falling block that breaks drops its item
    /// (`FallingBlockEntity.tick`).
    pub entity_drops: bool,
    /// v1.2 Track 8: `spread_vines`: vines spread on random ticks
    /// (`VineBlock.randomTick`).
    pub spread_vines: bool,
    /// v1.5 Track 4: `send_command_feedback`: a command block a player
    /// places tracks its output (`CommandBlock.setPlacedBy`).
    pub send_command_feedback: bool,
}

impl Default for WorldRules {
    fn default() -> Self {
        Self {
            tnt_explodes: true,
            water_source_conversion: true,
            lava_source_conversion: false,
            fire_spread_radius: 128,
            difficulty: 2,
            max_snow_accumulation_height: 1,
            spawn_wardens: true,
            entity_drops: true,
            spread_vines: true,
            send_command_feedback: true,
        }
    }
}

/// Background mesh worker totals and high-water marks for this level.
/// Excludes synchronous block edits and empty sections skipped on the CPU.
#[derive(Default, Clone, Copy, Debug)]
pub struct MeshStats {
    pub submitted: u64,
    pub discarded: u64,
    pub synchronous: u64,
    pub edit_changes: u64,
    pub light_changes: u64,
    pub max_queue: std::time::Duration,
    pub max_age: std::time::Duration,
}

/// How many jobs of one kind to keep with the workers. The main thread hands
/// them more once a frame, so with a fixed number they would stand idle for
/// most of a slow frame, and a very large one would hold up the chunks
/// nearest a moving player. So it follows what they get through in a frame.
#[derive(Default)]
struct JobQueue {
    size: usize,
    /// The last frame had at least this many jobs to give.
    full: bool,
}

impl JobQueue {
    /// The jobs to have queued this frame, with `left` unfinished since the
    /// last one: from `least` to `most` for each of `threads` workers.
    fn after_frame(&mut self, left: usize, threads: usize, (least, most): (usize, usize)) -> usize {
        if self.full && left < threads {
            self.size *= 2;
        } else if left > self.size / 2 {
            self.size -= self.size / 8;
        }
        self.size = self.size.clamp(threads * least, threads * most);
        self.size
    }
}

/// Columns to generate and chunks to mesh, for each worker. The upper ends
/// bound what one frame installs and uploads.
const COLUMN_QUEUE: (usize, usize) = (2, 16);
const MESH_QUEUE: (usize, usize) = (8, 64);

/// The part of the last frame's time that streaming may spend on light, when
/// that is more than its budget, and how many times the budget at most.
const LIGHT_FRAME_SHARE: u32 = 8;
const LIGHT_BUDGET_STRETCH: u32 = 5;

pub struct World {
    /// v1.7 Track 5: this level's world border (Java's per-level
    /// `world_border` saved data).
    pub border: border::WorldBorder,
    /// v1.7 Track 5: the chunks `/forceload` keeps loaded and ticking
    /// (Java's `FORCED` tickets), saved with the level; the game turns them
    /// into tickets.
    pub forced: std::collections::BTreeSet<(i32, i32)>,
    /// v1.7 Track 5: `/fillbiome`'s biomes, by 4 × 4 × 4 cell, saved with
    /// the level.
    pub biome_edits: biome_edits::BiomeEdits,
    /// v1.4: what blocks saw players do, for the players' advancements.
    pub reports: crate::session::events::Reports,
    /// v1.4: the bastion chests a player has opened (`unpackLootTable`).
    pub(super) looted: std::collections::BTreeSet<[i32; 3]>,
    pub generator: Arc<Generator>,
    pub maps: maps::MapStorage,
    pub loot_sequences: loot::RandomSequences,
    /// Tick-local inputs for pack loot text. Not part of a save.
    pub loot_text: Option<Arc<crate::loot_data::lore::GameText>>,
    /// v1.13 Track 0: what the world tells the mods and asks them. Not
    /// part of a save.
    pub mods: crate::mods::Mods,
    workers: Workers,
    chunks: FxHashMap<IVec3, ChunkSlot>,
    columns: FxHashMap<IVec2, Column>,
    /// Player-modified chunks that are currently unloaded. With region
    /// storage, only `chunks.bin` chunks not yet moved into records.
    saved: FxHashMap<IVec3, Arc<ChunkData>>,
    /// v1.0 final F7: walls from `chunks.bin` whose post waits for a
    /// neighbouring chunk to load (`wall_states`); not saved.
    legacy_walls: FxHashSet<IVec3>,
    /// R18: chunk inhabited time by column ([`inhabited`]), keyed by the
    /// column's corner at y 0.
    inhabited: FxHashMap<IVec3, i64>,
    /// v1.0 Track 3b: where unloaded chunks go (see [`chunk_records`]);
    /// `None` keeps them in memory.
    regions: Option<region::RegionStore>,
    /// v1.13 Track 1: names of blocks of missing mods that found no
    /// placeholder, by chunk; empty in nearly every world.
    unnamed: FxHashMap<IVec3, crate::mods::content::saved::Names>,
    region_records: chunk_records::Records,
    gen_in_flight: FxHashSet<IVec3>,
    /// Chunks in flight that were loaded at once and unloaded again since:
    /// what their worker brings may be older than what they left behind.
    overtaken: FxHashSet<IVec3>,
    mesh_in_flight: usize,
    column_queue: JobQueue,
    mesh_queue: JobQueue,
    /// When [`World::stream`] last resolved light.
    streamed: Option<std::time::Instant>,
    /// Zero means no job. Tickets survive chunk replacement and are
    /// independent of statistics and the chunk's own content version.
    next_mesh_job: u64,
    mesh_stats: MeshStats,
    /// Chunks in mesh range that need (re)meshing.
    dirty: FxHashSet<IVec3>,
    /// Geometry edits whose synchronous meshes await settled gameplay light.
    sync_meshes: FxHashSet<IVec3>,
    defer_meshes: bool,
    load_list: Vec<IVec3>,
    load_cursor: usize,
    center: Option<IVec3>,
    agent_centers: Vec<IVec3>,
    /// Remote replicas evict nothing until the host has placed the player: a
    /// placeholder centre would drop chunks the host already counts as delivered.
    hold_unloads: bool,
    /// Chunk radius kept loaded around agent and LAN players (4 unless a LAN host widens it).
    agent_radius: i32,
    /// Chunks of other players shown in split-screen: loaded and meshed at
    /// the full render distance, like the host's.
    view_centers: Vec<IVec3>,
    /// Extra spectator views which may see existing chunks but must not
    /// add loading tickets under `spectators_generate_chunks false`.
    passive_views: Vec<IVec3>,
    /// v1.10 Track 6 (PLY-03d): the host is a spectator under
    /// `spectators_generate_chunks` false (Java's `ChunkMap.skipPlayer`):
    /// its view loads and generates nothing, and shows what is loaded.
    spectator_view: bool,
    render_distance: i32,
    activity: activity::Activity,
    simulation_others: Vec<DVec3>,
    simulation_host: Option<IVec2>,
    /// The host's exact position, for distance rules such as fire spread.
    simulation_host_pos: Option<DVec3>,
    /// v1.0 gap Track 8e/8f: the host has left the level for the End
    /// credits (`showEndCredits`), so their chunk ticket is gone.
    simulation_host_away: bool,
    /// Whether each registered player (host first, then the others in
    /// order) is a Spectator, whom fire spread ignores.
    simulation_spectators: Vec<bool>,
    region: Option<Box<Region>>,
    meshes_enabled: bool,
    /// v1.2 Track 9: Biome Blend's radius for meshes and tints.
    biome_blend: u8,
    /// Round 2 of Enhanced graphics: meshes keep fluids' flow for Water
    /// Detail ([`crate::mesh::MeshInput::fluid_detail`]).
    fluid_detail: bool,
    /// v1.7 Track 4 (DEF-05): the resource packs' colour maps the meshes
    /// were made with ([`biome_tint::pack_generation`]).
    pack_tints: u32,
    /// No local view to stream or mesh. Players and tickets still load
    /// their surroundings. A level viewed without the host is foreground
    /// for streaming only, not for simulation.
    background: bool,
    /// Viewed levels share the frame's worker queue and light budgets.
    stream_shares: u32,
    /// Whether meshing was on before [`World::set_background`] turned it off.
    meshes_when_viewed: bool,
    /// Mesh updates were discarded since the last upload. A level may
    /// close and reopen between two frames, while its old store exists.
    reset_meshes: bool,
    /// v1.0 final F11: the level's loading tickets (Java chunk, level).
    ticket_loads: Vec<(IVec2, i32)>,
    /// v1.16 Track 0: jobs that finished while a command waited for other
    /// land ([`World::load_columns_now`]), for the next [`World::stream`].
    set_aside: Vec<JobResult>,
    /// How many storage columns commands loaded at once since the last
    /// [`World::stream`] ([`World::at_once_left`]).
    at_once: usize,
    /// The storage columns only a command's read holds, and for how many
    /// ticks ([`World::hold_briefly`]).
    brief_holds: FxHashMap<IVec2, i32>,
    remote: bool,
    light_updates: lighting::LightUpdates,
    sky_updates: lighting::LightUpdates,
    /// v1.13 Track 6: [`World::light_visits`].
    light_visits: u64,
    fluids: fluid::FluidState,
    fire: fire::FireState,
    lightning: lightning::State,
    /// Cells whose collision grew this tick (snow gaining a layer, farmland
    /// turning to dirt), with the bottom and top of the added slice, for
    /// `Block.pushEntitiesUp`.
    block_pushes: Vec<(IVec3, f64, f64)>,
    redstone: redstone::RedstoneState,
    automation: automation::AutomationState,
    /// v0.17 Track B: moving pistons and piston block events.
    pistons: piston::PistonState,
    falling: Vec<falling::FallingBlock>,
    /// Falling blocks of unloaded chunks, held until their chunk loads again
    /// (Java stores falling block entities with the chunk's other entities).
    stored_falling: FxHashMap<IVec3, Vec<falling::FallingBlock>>,
    /// v1.2 Track 4 (PLY-02c): the entity boxes falling blocks collide with
    /// this tick (boats, living shulkers, still happy ghasts), set by the
    /// game before the world's tick ([`World::set_falling_solids`]).
    falling_solids: Vec<crate::physics::EntityBox>,
    /// Chunks installed since the entity simulation last asked: their stored
    /// entities come back. Unloaded chunks leave the set, so it stays within
    /// the loaded chunk count even when nothing drains it.
    entity_loads: FxHashSet<IVec3>,
    /// Furnace contents by position (see [`furnace`]).
    furnaces: FxHashMap<IVec3, furnace::Furnace>,
    /// Chest contents by position (see [`chest`]).
    chests: FxHashMap<IVec3, chest::Chest>,
    /// Only named copper golem statues need block-entity data; unnamed ones
    /// are represented entirely by their block state. Retained across unload.
    copper_golem_names: FxHashMap<IVec3, crate::inventory::StackName>,
    /// v1.1 Track 5: block entities' names, locks and head profiles.
    kept: kept::KeptComponents,
    chest_positions: std::collections::BTreeMap<[i32; 3], u64>,
    next_chest_identity: u64,
    /// Brewing stand contents by position (see [`brewing`]).
    brewing_stands: FxHashMap<IVec3, brewing::BrewingStand>,
    /// Sign text, shelf items and chiseled bookshelf books (see [`wood::entities`]).
    pub(crate) beehives: bees::State,
    pub(crate) archaeology: archaeology::State,
    pub(crate) creaking_night: Option<bool>,
    /// Java's `gameplay/eyeblossom_open` attribute here (`None`: undefined).
    pub(crate) eyeblossom_open: Option<bool>,
    pub(crate) creaking_active: std::collections::BTreeSet<[i32; 3]>,
    pub(crate) creaking_hearts: std::collections::BTreeMap<[i32; 3], creaking::Heart>,
    /// Sculk listeners and game events (see [`sculk`] and [`vibration`]).
    pub(crate) sculk: sculk::SculkState,
    /// Trial spawners and vaults (v0.16 Track C, see [`trial`]).
    pub(crate) trial: trial::State,
    wood: wood::entities::WoodEntities,
    /// Campfire, decorated pot and cauldron-drip state (see [`utilities`]).
    utilities: utilities::State,
    /// Spawner cages and the mob each makes (see `spawner`).
    spawners: FxHashMap<IVec3, crate::entity::MobKind>,
    /// How the mob drawn in each loaded cage turns; not saved.
    cage_turns: FxHashMap<IVec3, spawner::Turn>,
    village_pois: FxHashMap<IVec3, Block>,
    navigation_updates: navigation::Updates,
    /// Changes whenever a column may have become ready for
    /// [`World::visit_spawn_columns`]; no two worlds share a value.
    columns_changed: u64,
    village_homes: FxHashMap<IVec3, IVec3>,
    /// Generation 4 village residents by spawn cell (see `village_life`).
    village_residents: FxHashMap<IVec3, village::Resident>,
    /// v1.0 final F5: generation 7 mineshafts' chest minecarts still to
    /// spawn, by rail cell, with their `abandoned_mineshaft` loot seeds
    /// (derived from generation like `village_residents`, never saved).
    mineshaft_carts: FxHashMap<IVec3, u64>,
    /// v1.10 Track 8: generation 12 campsites' cushions still to spawn, by
    /// cell, with their colour (`DyeColor::ALL` index) and height in the
    /// cell (derived from generation like `mineshaft_carts`, never saved).
    camp_cushions: FxHashMap<IVec3, (u8, f64)>,
    /// v1.1 Track 6 (GEN-05h): the End cities' structure entities in
    /// loaded chunks, registered as their chunk is installed (Java adds them
    /// in `EndCityPiece.handleDataMarker` as the chunk generates): a
    /// shulker's `Sentry` cell (`None`) or the ship's `Elytra` frame cell
    /// with the way it faces out of its wall. Derived from generation, never
    /// saved; the entities' saved `structures_populated` keeps each to once.
    end_city_entities: FxHashMap<IVec3, Option<IVec3>>,
    /// Banners in loaded chunks (see `colour_blocks`), which draw as models.
    banners: FxHashMap<IVec3, Block>,
    /// v1.1 Track 1 (AUT-04c): loaded lecterns whose state is `has_book`,
    /// which draw a book whether or not they hold one (`LecternRenderer`);
    /// v1.14 Track 19: and enchanting tables.
    book_lecterns: FxHashSet<IVec3>,
    /// Straw beds in use (head, where the sleeper lies), which break when left.
    straw_sleepers: Vec<(IVec3, DVec3)>,
    /// v1.14 Track 2: changes whose leaves are still to be looked at.
    leaves: leaves::LeafChanges,
    /// Fractional random block ticks carried over between frames.
    random_ticks: f64,
    /// Random state for growth and chance drops.
    rng: u64,
    /// Java `doTileDrops`; block and block-entity removal still occurs when false.
    tile_drops: bool,
    /// R4: the blast breaking blocks now has no source entity
    /// ([`World::detonate_sourceless`]).
    blast_without_entity: bool,
    /// v1.3 Track 3 (FOO-01b): `BeehiveBlock.getDrops` lets bees out of a
    /// broken hive only for TNT, creeper, Wither skull, Wither and TNT
    /// minecart blasts; other blasts suppress the release.
    blast_suppresses_bee_release: bool,
    /// The world-shaping gamerules, refreshed by the game each tick.
    pub rules: WorldRules,
    /// Items the world let go of (mined blocks, container contents, plants
    /// that popped off or washed away, explosion debris) and the cell they
    /// came from; the game turns them into dropped items.
    pub drops: Vec<(IVec3, crate::inventory::Stack)>,
    /// Generation 7's return gateways (`end_gateway_return`) in chunks
    /// generated since the game last took them: each is a new
    /// `TheEndGatewayBlockEntity`, its age starting at 0.
    pub generated_gateways: Vec<IVec3>,
    /// Bounded client visual requests, also emitted by headless player actions.
    pub particles: crate::particles::Requests,
    /// Experience released at a block (a broken furnace's store); the game
    /// turns it into orbs.
    pub xp_drops: Vec<(IVec3, u32)>,
    /// Brewing stands that finished a brew; the game plays its sound.
    pub brews_done: Vec<IVec3>,
    /// TNT blocks a blast or fire took out, with whether to shorten the
    /// fuse (blasts only); the game turns them into entities.
    pub primed_tnt: Vec<(IVec3, bool)>,
    /// The entity whose box `redstone_contacts` is marking (E1 game events).
    pub(crate) contact_source: Option<vibration::EventSource>,
    /// v0.16 Track E: infested blocks broken this tick that let their
    /// silverfish out (`InfestedBlock.spawnAfterBreak`); the game spawns them.
    pub released_silverfish: Vec<IVec3>,
    /// Time [`World::update_players`] may spend on light per call (`None`:
    /// all of it). See [`World::set_stream_light_budget`].
    stream_light_budget: Option<std::time::Duration>,
    /// Chunks whose stored light changed since the last mesh invalidation
    /// (each listed once while its `light_readers` mask is nonempty).
    light_mesh_changed: Vec<IVec3>,
    /// Note blocks that played this tick: position, pitch 0..=24, instrument.
    pub notes: Vec<(IVec3, u8, u8)>,
    /// v1.1 Track 5: note blocks under player heads with a
    /// `note_block_sound` (`NoteBlock.getCustomSoundId`): the Java event.
    pub custom_notes: Vec<(IVec3, &'static str)>,
    pub(crate) allay_notes: Vec<IVec3>,
    /// Tripwire hook clicks and attach sounds since the last frame.
    pub trip_sounds: Vec<(IVec3, gadgets::TripSound)>,
    /// R4: block sounds the world plays itself since the last frame, by
    /// Java sound event (`level.playSound(null, pos, ...)` at the cell's
    /// centre): copper bulbs toggling, doors, trapdoors and gates that
    /// redstone opens or closes, shelves powering.
    pub event_sounds: Vec<(IVec3, &'static str)>,
    /// v1.1 Track 5: `block.chest.locked` where a lock refused a player
    /// (`sendChestLockedNotifications`), since the last frame.
    pub lock_sounds: Vec<DVec3>,
    /// v1.0 Track 5: Soul Speed's `particle.soul_escape` (where, pitch),
    /// for the client to play.
    pub soul_sounds: Vec<(DVec3, f32)>,
    /// Completed builds, in placement order. Only adding the mobs needs the entity pass.
    pub(crate) golem_summons: Vec<crate::entity::golem::Summon>,
    /// v0.16 Track C: freshly placed wither skeleton skulls, checked for
    /// the Wither's pattern by the game (`WitherSkullBlock.setPlacedBy`).
    pub wither_skulls: Vec<IVec3>,
    /// v0.16 Track C: beacons (see [`beacon`]) and what they did since the
    /// game last asked.
    pub(crate) beacons: beacon::State,
    pub(crate) beacon_events: Vec<beacon::Event>,
    /// v0.17 Track C1: crafter block entities and their events (see [`crafter`]).
    pub(crate) crafters: crafter::Crafters,
    jigsaws: jigsaw_block::Blocks,
    /// v1.5 Track 4: command block entities (see [`command_block`]).
    pub(crate) command_blocks: command_block::CommandBlocks,
    structure_blocks: structure_block::StructureBlocks,
    /// v0.16 Track F: conduits (see [`conduit`]) and what they did since
    /// the game last asked.
    pub(crate) conduits: conduit::State,
    pub(crate) conduit_events: Vec<conduit::Event>,
    /// v0.16 Track H: potent sulfur block entities (see [`potent_sulfur`]),
    /// what they did since the game last asked, and freshly loaded cells
    /// whose state is settled on the next tick.
    pub(crate) potent_sulfur: potent_sulfur::State,
    pub(crate) potent_events: Vec<potent_sulfur::Event>,
    pub(crate) potent_settle: Vec<IVec3>,
    /// Turtle eggs that hatched: cell and how many babies; the game spawns them.
    pub hatched_turtles: Vec<(IVec3, u8)>,
    /// v1.14 Track 5: Overworld portal blocks whose random tick may send a
    /// zombified piglin through, with the draw of 2000 that said so: it is
    /// below 3, and has to be below the difficulty's number
    /// (`entity::portal_piglins`).
    pub portal_piglins: Vec<(IVec3, u8)>,
    pub hatched_tadpoles: Vec<(IVec3, u8)>,
    /// Sniffer eggs that cracked (false) or hatched (true); entities spawn and play them.
    pub sniffer_egg_events: Vec<(IVec3, bool)>,
    /// Dried ghasts that hatched. Entities spawn the baby at this cell and yaw.
    pub dried_ghast_events: Vec<(IVec3, f32)>,
    /// v0.16 Track A: chorus flowers that grew or died; the game plays them.
    pub chorus_events: Vec<end_blocks::ChorusEvent>,
    /// Jukeboxes and their records (see [`jukebox`]).
    pub(crate) jukeboxes: jukebox::State,
    /// Banner patterns and lecterns (v0.15 Track B, see [`workstations`]).
    workstations: workstations::State,
    /// Lectern pages turned since the game last asked (level event 1043).
    pub page_turns: Vec<workstations::PageTurn>,
    /// v0.16 Track B: shulker box lids, viewers and removed contents.
    shulker_boxes: shulker_box::Shulkers,
    /// v0.18 Track 9: chest lids and barrel tops in use or moving.
    lids: lids::Lids,
    /// Jukebox game events since the entity pass last drained them
    /// (allays dance; track A's vibrations hook in there).
    pub jukebox_events: Vec<(IVec3, jukebox::JukeboxEvent)>,
    /// Notes the playing records sounded this tick; audio adapters play them.
    pub records: Vec<jukebox::RecordNote>,
    /// Songs that started (level event 1010): jukebox and song index.
    pub records_started: Vec<(IVec3, usize)>,
    compost_sequence: u64,
    /// v1.0 gap Track 2h: composter sounds for the game to play.
    composter_cues: Vec<(IVec3, composter::Cue)>,
    /// v1.0 gap Track 2h: bone meal sounds (level event 1505) to play.
    bone_meal_sounds: Vec<IVec3>,
    bell_rings: Vec<IVec3>,
    /// R16b: Java events blocks and block entities play
    /// (`world::event_sounds`): beehives, eyeblossoms, dried ghasts.
    cue_sounds: Vec<(glam::DVec3, crate::event_cues::Cue)>,
    /// R16c: block events whose pitch the block chose (a lever's, a
    /// comparator's), played at the event's own volume.
    pitched_cue_sounds: Vec<(glam::DVec3, crate::event_cues::Cue, f32)>,
    /// v1.9 Tracks 2 and 6: blocks `Level.destroyBlock` took out with no
    /// player (support lost, fluid flowing in, brittle ice cracking apart),
    /// whose level event 2001 plays their break sound (at most 64 a tick).
    break_sounds: Vec<(IVec3, Block)>,
    /// v1.0 final track F3: bells shaking after a ring (`world::bell`).
    bell_shakes: rustc_hash::FxHashMap<IVec3, bell::Shake>,
    /// Whether it's raining (set by the game each frame).
    pub raining: bool,
    /// R18: Java's `getRainLevel(1)` here (0 without a sky), set with
    /// `raining`: the faded level, which `BEES_STAY_IN_HIVE`'s weather layer
    /// reads ([`World::bees_stay_for_rain`]).
    pub rain_level: f32,
    /// Transient clock and faded storm strength for pack rolls. Like
    /// `rain_level`, the host supplies these from the level simulation.
    pub loot_day_time: Option<i64>,
    pub thunder_level: f32,
    mesh_uploads: Vec<(IVec3, MeshData)>,
    mesh_removals: Vec<IVec3>,
}

fn column_of(chunk: IVec3) -> IVec2 {
    IVec2::new(chunk.x, chunk.z)
}

/// Two cameras or tickets sharing a level can be millions of blocks
/// apart. A wrapped square would put a distant column inside the view.
fn column_distance_squared(a: IVec3, b: IVec3) -> i32 {
    let (dx, dz) = (i64::from(a.x - b.x), i64::from(a.z - b.z));
    (dx * dx + dz * dz).min(i64::from(i32::MAX)) as i32
}

/// Where the padded mesh region's cells come from along one axis: the
/// neighbouring chunk (0 below, 1 this chunk, 2 above), its first local
/// coordinate and how many cells it supplies.
const MESH_SEGMENTS: [(usize, usize, usize); 3] =
    [(0, CHUNK_SIZE - MARGIN, MARGIN), (1, 0, CHUNK_SIZE), (2, 0, MARGIN)];

/// What a mesh job's light snapshot is read from: shared references to the
/// packed light of the 27 chunks around it and the heights of the sky-lit
/// columns around it, taken on the main thread when the job is queued and
/// read by the worker that meshes it (v0.18 Track 10: the snapshot was
/// built cell by cell on the main thread). A later light or height write
/// copies the shared array first, so the job sees the values of the moment
/// it was queued, as the copy did.
pub struct LightSources {
    pos: IVec3,
    /// Heights of the 3 x 3 columns that read open sky (none without a sky).
    columns: [Option<Arc<[i16; CHUNK_SIZE * CHUNK_SIZE]>>; 9],
    block: [Option<lighting::BlockLight>; 27],
    sky: [Option<lighting::BlockLight>; 27],
}

impl LightSources {
    /// Writes the snapshot into `light`, which must be dark.
    pub fn fill(&self, light: &mut [u8; REGION_VOLUME]) {
        let columns: [Option<&[i16; CHUNK_SIZE * CHUNK_SIZE]>; 9] = std::array::from_fn(|i| self.columns[i].as_deref());
        let block: [Option<&lighting::BlockLight>; 27] = std::array::from_fn(|i| self.block[i].as_ref());
        let sky: [Option<&lighting::BlockLight>; 27] = std::array::from_fn(|i| self.sky[i].as_ref());
        mesh_light(self.pos, &columns, &block, &sky, light);
    }
}

/// The light snapshot a mesh job takes: sky light in the low nibble and
/// block light in the high one for every cell of the padded region around
/// the chunk at `pos`, written into the dark `light`. Cells above a sky-lit
/// column's height read full sky light; unloaded neighbours read dark.
/// `columns` are the sky-lit 3 x 3 columns around the chunk (x fastest),
/// `block` and `sky` the 27 chunks' light (x fastest, then z, then y). Each
/// row is filled a neighbour at a time, so the per-cell work is only the
/// packed reads.
fn mesh_light(
    pos: IVec3,
    columns: &[Option<&[i16; CHUNK_SIZE * CHUNK_SIZE]>; 9],
    block: &[Option<&lighting::BlockLight>; 27],
    sky: &[Option<&lighting::BlockLight>; 27],
    light: &mut [u8; REGION_VOLUME],
) {
    let mut ry = 0;
    for (cy, ly0, ylen) in MESH_SEGMENTS {
        for ly in ly0..ly0 + ylen {
            let world_y = pos.y * CHUNK_SIZE_I + ry as i32 - MARGIN as i32;
            let mut rz = 0;
            for (cz, lz0, zlen) in MESH_SEGMENTS {
                for lz in lz0..lz0 + zlen {
                    let mut rx = 0;
                    for (cx, lx0, xlen) in MESH_SEGMENTS {
                        let start = rx + rz * D + ry * D * D;
                        let row = &mut light[start..start + xlen];
                        rx += xlen;
                        let slot = cx + cz * 3 + cy * 9;
                        if let Some(block) = block[slot] {
                            for (k, cell) in row.iter_mut().enumerate() {
                                *cell = block.get(lx0 + k, ly, lz) << 4;
                            }
                        }
                        let Some(heights) = columns[cx + cz * 3] else { continue };
                        let sky = sky[slot];
                        let heights = &heights[lz * CHUNK_SIZE + lx0..lz * CHUNK_SIZE + lx0 + xlen];
                        for (k, (cell, &height)) in row.iter_mut().zip(heights).enumerate() {
                            *cell |= if world_y > i32::from(height) {
                                15
                            } else {
                                sky.map_or(0, |l| l.get(lx0 + k, ly, lz))
                            };
                        }
                    }
                    rz += 1;
                }
            }
            ry += 1;
        }
    }
}

/// A number no world has used before, for [`World::spawn_columns_revision`].
fn next_revision() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Opens sibling levels of the same save, even while commands borrow the
/// current level. The options and worker threads belong to the save. Each
/// level has its own generator, regions, queues of results and mesh state.
#[derive(Clone)]
pub struct LevelSource {
    generator: Arc<Generator>,
    pool: WorkerPool,
    meshes: bool,
}

impl LevelSource {
    pub fn open(&self, dimension: terrain::Dimension, saved: storage::SavedChunks, distance: i32) -> World {
        let generator = Arc::new(self.generator.sibling(dimension));
        World::with_meshing(generator, saved, distance, self.meshes, self.pool.clone())
    }
}

impl World {
    pub fn level_source(&self) -> LevelSource {
        LevelSource {
            generator: self.generator.clone(),
            pool: self.workers.pool.clone(),
            meshes: self.meshes_when_viewed,
        }
    }

    /// R16b: queues a block's Java event (at most 64 a tick) for the game
    /// to play at `pos` at the event's own volume and pitch.
    pub fn cue_sound(&mut self, pos: glam::DVec3, cue: crate::event_cues::Cue) {
        if self.cue_sounds.len() < 64 {
            self.cue_sounds.push((pos, cue));
        }
    }

    /// R16b: the queued block events since the last call.
    pub fn take_cue_sounds(&mut self) -> Vec<(glam::DVec3, crate::event_cues::Cue)> {
        std::mem::take(&mut self.cue_sounds)
    }

    /// R16c: [`World::cue_sound`] at the centre of block `p`.
    pub fn block_cue_sound(&mut self, p: IVec3, cue: crate::event_cues::Cue) {
        self.cue_sound(p.as_dvec3() + glam::DVec3::splat(0.5), cue);
    }

    /// R16c: a block's Java event at a pitch the block chose, at the centre
    /// of block `p` (at most 64 a tick).
    pub fn block_cue_sound_at(&mut self, p: IVec3, cue: crate::event_cues::Cue, pitch: f32) {
        if self.pitched_cue_sounds.len() < 64 {
            self.pitched_cue_sounds.push((p.as_dvec3() + glam::DVec3::splat(0.5), cue, pitch));
        }
    }

    /// R16c: the queued pitched block events since the last call.
    pub fn take_pitched_cue_sounds(&mut self) -> Vec<(glam::DVec3, crate::event_cues::Cue, f32)> {
        std::mem::take(&mut self.pitched_cue_sounds)
    }

    /// v1.9 Track 6: `Level.destroyBlock`'s level event 2001 for `old`,
    /// gone from `p` with no player behind it: its break particles and
    /// its break sound (`LevelRenderer.levelEvent`). Java 26.4 sends it
    /// for fluid flowing into a block (`FlowingFluid.spreadTo`) and, as
    /// ever, for a block whose `updateShape` lost its support
    /// (`Block.updateOrDestroy`); fire's break is `block.fire.extinguish`.
    /// v1.9 Track 2: brittle ice breaking at its last age too.
    pub fn destroy_effects(&mut self, p: IVec3, old: Block) {
        self.destroy_effects_with_sound(p, old, true);
    }

    /// `old` at `p` lost its support (`Block.updateOrDestroy`): it leaves
    /// `left` (air, or its water), its drops, `block_destroy` and
    /// `destroyBlock`'s level event 2001.
    pub(crate) fn break_unsupported(&mut self, p: IVec3, old: Block, left: Block) {
        self.edit(p, left, true);
        self.spill_block(p, old);
        self.post_destroyed(p, old);
        self.destroy_effects(p, old);
    }

    fn destroy_effects_with_sound(&mut self, p: IVec3, old: Block, sound: bool) {
        if self.remote || old == Block::AIR || old.is_fluid() {
            return;
        }
        self.particles.push(crate::particles::Request::Break { cell: p, block: old });
        if sound {
            self.queue_break_sound(p, old);
        }
    }

    /// The break sound of [`World::destroy_effects`] alone, for a break
    /// whose particles [`World::set_block`] already made.
    pub fn queue_break_sound(&mut self, p: IVec3, old: Block) {
        if self.remote || old == Block::AIR || old.is_fluid() {
            return;
        }
        if self.break_sounds.len() < 64 {
            self.break_sounds.push((p, old));
        }
    }

    /// v1.9 Track 6: the queued [`World::destroy_effects`] sounds since the
    /// last call.
    pub fn take_break_sounds(&mut self) -> Vec<(IVec3, Block)> {
        std::mem::take(&mut self.break_sounds)
    }

    /// Create a world that generates terrain and submits render meshes as `update` polls streaming.
    /// `saved` contains edited chunks; `render_distance` is measured in 32-block chunks.
    pub fn new(generator: Arc<Generator>, saved: FxHashMap<IVec3, Arc<ChunkData>>, render_distance: i32) -> Self {
        Self::with_meshing(generator, saved, render_distance, true, WorkerPool::new())
    }

    /// Stream and simulate terrain without submitting render-mesh jobs or
    /// allocating meshing scratch space. Gameplay light is maintained by
    /// the same authority as a graphical world.
    pub fn new_headless(generator: Arc<Generator>, saved: FxHashMap<IVec3, Arc<ChunkData>>, distance: i32) -> Self {
        Self::with_meshing(generator, saved, distance, false, WorkerPool::new())
    }

    /// v1.14 Track 8: whether this is a guest's copy of its host's level.
    pub fn is_remote(&self) -> bool {
        self.remote
    }

    /// Rendering replica: terrain only arrives from the LAN authority.
    pub fn new_remote(generator: Arc<Generator>, distance: i32) -> Self {
        let mut world = Self::new(generator, FxHashMap::default(), distance);
        world.remote = true;
        world.hold_unloads = true;
        world
    }

    /// Bounds the light [`World::update_players`] resolves per call to
    /// `budget`, or after a slow frame to a share of that frame, at most
    /// `LIGHT_BUDGET_STRETCH` times `budget` (v0.18 Track 10: installing a
    /// burst of generated chunks could otherwise spend tens of milliseconds
    /// of one frame on light).
    /// Light then settles over the following calls, and no mesh job is
    /// queued until it has. A caller that sets a budget must resolve all
    /// light ([`World::update_block_light`]) before simulating, so gameplay
    /// reads the same light as without one. `None`, the default, resolves
    /// everything in each call.
    pub fn set_stream_light_budget(&mut self, budget: Option<std::time::Duration>) {
        self.stream_light_budget = budget;
    }

    /// A loaded section's blocks. Keep a clone, and a later edit gives the
    /// section a new pointer.
    pub fn section_blocks(&self, pos: IVec3) -> Option<&Arc<ChunkData>> {
        self.chunks.get(&pos).map(|slot| &slot.data)
    }

    /// Immutable subscription snapshots; pointer identity detects even nonvisual edits.
    pub fn network_chunks(&self, center: IVec3, radius: i32) -> Vec<(IVec3, Arc<ChunkData>)> {
        let mut chunks: Vec<_> = self
            .chunks
            .iter()
            .filter(|(p, _)| column_distance_squared(**p, center) <= radius * radius)
            .map(|(&p, s)| (p, s.data.clone()))
            .collect();
        chunks.sort_unstable_by_key(|(p, _)| {
            let d = *p - center;
            d.with_y(0).length_squared() * 2 + d.y * d.y
        });
        chunks
    }

    /// Largest host edit batch a replica applies cell by cell.
    const REPLICA_INCREMENTAL_EDITS: usize = 64;

    /// Applies a host's cell edits to a chunk this replica already holds.
    /// Light, heightmaps and meshes update incrementally, as for a local edit,
    /// without running simulation side effects.
    pub fn receive_edits(&mut self, pos: IVec3, cells: &[(u16, Block)]) {
        if !self.remote || cells.is_empty() || !self.chunks.contains_key(&pos) {
            return;
        }
        // Measured crossover (`lighting::tests::skylight_cost`): past roughly
        // a hundred cells, relighting the column from a snapshot is cheaper.
        if cells.len() > Self::REPLICA_INCREMENTAL_EDITS {
            let Some(data) = self.chunks.get(&pos).map(|s| s.data.with_edits(cells)) else { return };
            self.receive_chunk(pos, Arc::new(data));
        } else {
            self.apply_replica_edits(pos, cells);
        }
    }

    /// Set replica cells one at a time through the shared light, heightmap and
    /// remesh bookkeeping.
    pub(crate) fn apply_replica_edits(&mut self, pos: IVec3, cells: &[(u16, Block)]) {
        let base = pos * CHUNK_SIZE_I;
        for &(i, block) in cells {
            let i = i as i32;
            let l = IVec3::new(
                i & (CHUNK_SIZE_I - 1),
                i >> (2 * chunk::CHUNK_BITS),
                (i >> chunk::CHUNK_BITS) & (CHUNK_SIZE_I - 1),
            );
            let p = base + l;
            let Some(slot) = self.chunks.get_mut(&pos) else { return };
            let (x, y, z) = (l.x as usize, l.y as usize, l.z as usize);
            let old = slot.data.get(x, y, z);
            if old == block {
                continue;
            }
            let old_light = slot.block_light.as_ref().map_or(0, |light| light.get(x, y, z));
            slot.set_block(x, y, z, block);
            if old != block && (old.is_solid() || block.is_solid()) {
                self.navigation_updates.record(p);
            }
            self.light_block_changed(p, old, block, old_light);
            self.reheight_and_remesh(p, old, block, false);
            self.track_banner(p, old, block);
            self.track_workstations(p, old, block, false);
            self.track_shulker_box(p, old, block);
            self.track_client_ticks(p, old, block);
        }
        self.update_block_light();
    }

    /// Install an exact authoritative snapshot, invalidate stale meshes and heightmaps.
    /// This does not settle blocks, generate decoration or create simulation drops.
    pub fn receive_chunk(&mut self, pos: IVec3, data: Arc<ChunkData>) {
        if !self.remote || !self.generator.dimension.chunk_rows().contains(&pos.y) {
            return;
        }
        // Replaced data invalidates the column's heightmap and skylight.
        self.unlight_sky_column(column_of(pos));
        // Light the old data spread into neighbours must be removed as on unload,
        // or it floods back into the replacement from their border cells.
        let old_light = self.chunks.get_mut(&pos).and_then(|s| s.block_light.take());
        self.unload_block_light(pos, old_light.as_ref());
        let version = self.chunks.get(&pos).map_or(0, |s| s.version.wrapping_add(1));
        let active_mesh = self.chunks.get(&pos).map_or(0, |s| s.active_mesh);
        let upload_index = self.chunks.get(&pos).map_or(usize::MAX, |s| s.upload_index);
        let existed = self.chunks.contains_key(&pos);
        // The snapshot replaces the chunk's banners for the renderer.
        self.banners.retain(|p, _| chunk_of(*p) != pos);
        self.register_banners(pos, &data);
        self.book_lecterns.retain(|p| chunk_of(*p) != pos);
        self.register_book_lecterns(pos, &data);
        self.forget_shulker_boxes(pos);
        self.register_shulker_boxes(pos, &data);
        self.forget_campfires(pos);
        self.register_campfires(pos, &data);
        self.register_beehives(pos, &data, true);
        self.register_creaking_hearts(pos, &data);
        self.register_potent_sulfur(pos, &data);
        self.chunks.insert(
            pos,
            ChunkSlot {
                data,
                modified: false,
                version,
                meshed_version: None,
                upload_index,
                active_mesh,
                block_light: None,
                light_readers: 0,
                sky_light: None,
                ticking: Default::default(),
                unsaved: false,
                record: RecordStatus::Missing,
            },
        );
        let key = column_of(pos);
        let col = self.columns.entry(key).or_insert_with(|| {
            self.workers.submit(Job::Foliage(key));
            Column {
                heights: Arc::new([NO_HEIGHT; CHUNK_SIZE * CHUNK_SIZE]),
                weather: Default::default(),
                loaded: 0,
                tints: None,
                snow: None,
                biome_heights: None,
                sky_lit: false,
            }
        });
        if existed {
            col.weather = Default::default();
        } else {
            col.loaded += 1;
            self.columns_changed = next_revision();
        }
        Arc::make_mut(&mut col.heights).fill(NO_HEIGHT);
        if self.generator.dimension.has_skylight() {
            for (p, s) in &self.chunks {
                if column_of(*p) == key {
                    let heights = mesh::chunk_heights(&s.data, p.y * CHUNK_SIZE_I);
                    for (h, new) in Arc::make_mut(&mut col.heights).iter_mut().zip(heights) {
                        *h = (*h).max(new);
                    }
                }
            }
        }
        self.load_block_light(pos);
        self.light_sky_column(key);
        // A heightmap change affects every vertical chunk of the neighboring
        // columns; a data change also affects their block-light margins.
        let affected: Vec<_> = self
            .chunks
            .keys()
            .copied()
            .filter(|p| (p.x - pos.x).abs() <= 1 && (p.z - pos.z).abs() <= 1 && self.in_mesh_range(*p))
            .collect();
        for p in affected {
            let slot = self.chunks.get_mut(&p).unwrap();
            slot.invalidate_geometry();
            self.dirty.insert(p);
        }
    }

    /// Initialize shared world state and workers, selecting whether streaming also builds render meshes.
    fn with_meshing(
        generator: Arc<Generator>,
        saved: FxHashMap<IVec3, Arc<ChunkData>>,
        render_distance: i32,
        meshes_enabled: bool,
        pool: WorkerPool,
    ) -> Self {
        // Build the per-state explosion tables while the world loads, not
        // in the frame of the first blast.
        explosion::prepare();
        loot::prepare();
        let rng = generator.seed ^ 0x6772_6f77;
        Self {
            reports: Default::default(),
            looted: Default::default(),
            maps: Default::default(),
            loot_sequences: Default::default(),
            loot_text: None,
            mods: Default::default(),
            workers: pool.attach(generator.clone()),
            generator,
            chunks: FxHashMap::default(),
            columns: FxHashMap::default(),
            saved,
            legacy_walls: FxHashSet::default(),
            inhabited: FxHashMap::default(),
            regions: None,
            unnamed: FxHashMap::default(),
            region_records: Default::default(),
            gen_in_flight: FxHashSet::default(),
            overtaken: FxHashSet::default(),
            mesh_in_flight: 0,
            column_queue: JobQueue::default(),
            mesh_queue: JobQueue::default(),
            streamed: None,
            next_mesh_job: 1,
            mesh_stats: MeshStats::default(),
            dirty: FxHashSet::default(),
            sync_meshes: FxHashSet::default(),
            defer_meshes: false,
            load_list: Vec::new(),
            load_cursor: 0,
            center: None,
            agent_centers: Vec::new(),
            hold_unloads: false,
            agent_radius: 4,
            view_centers: Vec::new(),
            passive_views: Vec::new(),
            spectator_view: false,
            render_distance,
            activity: Default::default(),
            simulation_others: Vec::new(),
            simulation_host: None,
            simulation_host_pos: None,
            simulation_host_away: false,
            simulation_spectators: Vec::new(),
            region: None,
            meshes_enabled,
            biome_blend: biome_tint::DEFAULT_BLEND_RADIUS,
            fluid_detail: false,
            border: Default::default(),
            forced: Default::default(),
            biome_edits: Default::default(),
            pack_tints: biome_tint::pack_generation(),
            background: false,
            stream_shares: 1,
            meshes_when_viewed: meshes_enabled,
            reset_meshes: false,
            ticket_loads: Vec::new(),
            set_aside: Vec::new(),
            at_once: 0,
            brief_holds: FxHashMap::default(),
            remote: false,
            light_updates: Default::default(),
            sky_updates: Default::default(),
            light_visits: 0,
            fluids: Default::default(),
            fire: Default::default(),
            lightning: Default::default(),
            block_pushes: Vec::new(),
            redstone: Default::default(),
            automation: Default::default(),
            pistons: Default::default(),
            falling: Vec::new(),
            stored_falling: FxHashMap::default(),
            falling_solids: Vec::new(),
            entity_loads: FxHashSet::default(),
            furnaces: FxHashMap::default(),
            chests: FxHashMap::default(),
            chest_positions: Default::default(),
            next_chest_identity: 0,
            brewing_stands: FxHashMap::default(),
            beehives: Default::default(),
            archaeology: Default::default(),
            creaking_hearts: Default::default(),
            sculk: Default::default(),
            trial: Default::default(),
            creaking_active: Default::default(),
            creaking_night: None,
            eyeblossom_open: None,
            copper_golem_names: Default::default(),
            kept: Default::default(),
            wood: Default::default(),
            utilities: Default::default(),
            spawners: FxHashMap::default(),
            cage_turns: FxHashMap::default(),
            village_pois: FxHashMap::default(),
            navigation_updates: navigation::Updates::default(),
            columns_changed: next_revision(),
            village_homes: FxHashMap::default(),
            village_residents: FxHashMap::default(),
            mineshaft_carts: FxHashMap::default(),
            camp_cushions: FxHashMap::default(),
            end_city_entities: FxHashMap::default(),
            banners: FxHashMap::default(),
            book_lecterns: FxHashSet::default(),
            straw_sleepers: Vec::new(),
            leaves: Default::default(),
            random_ticks: 0.0,
            rng,
            tile_drops: true,
            blast_without_entity: false,
            blast_suppresses_bee_release: false,
            rules: WorldRules::default(),
            drops: Vec::new(),
            generated_gateways: Vec::new(),
            particles: Default::default(),
            xp_drops: Vec::new(),
            brews_done: Vec::new(),
            primed_tnt: Vec::new(),
            contact_source: None,
            released_silverfish: Vec::new(),
            light_mesh_changed: Vec::new(),
            stream_light_budget: None,
            notes: Vec::new(),
            custom_notes: Vec::new(),
            allay_notes: Vec::new(),
            trip_sounds: Vec::new(),
            event_sounds: Vec::new(),
            lock_sounds: Vec::new(),
            soul_sounds: Vec::new(),
            golem_summons: Vec::new(),
            wither_skulls: Vec::new(),
            beacons: Default::default(),
            beacon_events: Vec::new(),
            crafters: Default::default(),
            jigsaws: Default::default(),
            command_blocks: Default::default(),
            structure_blocks: Default::default(),
            conduits: Default::default(),
            conduit_events: Vec::new(),
            potent_sulfur: Default::default(),
            potent_events: Vec::new(),
            potent_settle: Vec::new(),
            hatched_turtles: Vec::new(),
            portal_piglins: Vec::new(),
            hatched_tadpoles: Vec::new(),
            sniffer_egg_events: Vec::new(),
            dried_ghast_events: Vec::new(),
            chorus_events: Vec::new(),
            jukeboxes: Default::default(),
            workstations: Default::default(),
            page_turns: Vec::new(),
            shulker_boxes: Default::default(),
            lids: Default::default(),
            jukebox_events: Vec::new(),
            records: Vec::new(),
            records_started: Vec::new(),
            compost_sequence: 0,
            composter_cues: Vec::new(),
            bone_meal_sounds: Vec::new(),
            bell_rings: Vec::new(),
            cue_sounds: Vec::new(),
            pitched_cue_sounds: Vec::new(),
            break_sounds: Vec::new(),
            bell_shakes: Default::default(),
            raining: false,
            rain_level: 0.0,
            loot_day_time: None,
            thunder_level: 0.0,
            mesh_uploads: Vec::new(),
            mesh_removals: Vec::new(),
        }
    }

    pub fn render_distance(&self) -> i32 {
        self.render_distance
    }

    /// v0.16 Track G: the blocks of chunk section `cpos` as they stand,
    /// loaded or saved (player-modified but unloaded); `None` if it has
    /// only ever been generated and isn't loaded.
    pub fn section_data(&self, cpos: IVec3) -> Option<Arc<ChunkData>> {
        self.chunks
            .get(&cpos)
            .map(|s| s.data.clone())
            .or_else(|| self.saved.get(&cpos).cloned())
            .or_else(|| self.regions.as_ref()?.read(cpos)?.blocks)
    }

    /// v1.13 Track 1: the name a save gives `block`, the block of a missing
    /// mod that is or just was at `p` (`gems:lamp[lit=true]`). `None` for
    /// any other block.
    pub fn missing_block_name(&self, p: IVec3, block: Block) -> Option<String> {
        use crate::mods::content::saved;
        if !saved::is_missing(block) {
            return None;
        }
        let beside = || {
            let list = self.unnamed.get(&chunk::chunk_of(p))?;
            let at = chunk::local_of(p).as_usizevec3();
            let cell = chunk::index(at.x, at.y, at.z) as u16;
            list.binary_search_by_key(&cell, |(c, _)| *c).ok().map(|i| list[i].1.to_string())
        };
        let beside = if block == saved::UNNAMED { beside() } else { None };
        beside.or_else(|| saved::state_name(block))
    }

    /// Lowest block y of this world's dimension.
    #[inline]
    pub fn min_y(&self) -> i32 {
        self.generator.dimension.min_y()
    }

    /// One past the highest block y of this world's dimension.
    #[inline]
    pub fn max_y(&self) -> i32 {
        self.generator.dimension.max_y()
    }

    /// Whether `y` lies inside this world's build height.
    #[inline]
    pub fn contains_y(&self, y: i32) -> bool {
        self.generator.dimension.contains_y(y)
    }

    /// Chunks per column in this dimension.
    fn column_chunks(&self) -> i32 {
        self.generator.dimension.column_chunks()
    }

    /// v1.8 Track 1: the `block_drops` rule as the world holds it.
    pub fn tile_drops(&self) -> bool {
        self.tile_drops
    }

    pub fn set_tile_drops(&mut self, enabled: bool) {
        self.tile_drops = enabled;
    }

    /// v1.0 R2: Java's `Block.popResource`: an item a block lets go of by
    /// itself (a harvest, bone meal, a candle off a cake) drops only with
    /// `block_drops`. Container contents, records and lectern books use
    /// plain item entities, which no rule gates.
    pub(crate) fn pop_resource(&mut self, p: IVec3, stack: crate::inventory::Stack) {
        if self.tile_drops {
            self.drops.push((p, stack));
        }
    }

    pub fn set_render_distance(&mut self, rd: i32) {
        self.render_distance = rd.clamp(2, 32);
        // Force the load/unload sets to be recomputed.
        if let Some(c) = self.center.take() {
            self.recenter(c);
        }
    }

    /// A remote replica's player now has its authoritative position: allow evictions.
    pub fn release_unloads(&mut self) {
        if self.hold_unloads {
            self.hold_unloads = false;
            self.center = None;
        }
    }

    /// Widens (or restores) the radius loaded around agent and LAN players.
    pub fn set_agent_radius(&mut self, radius: i32) {
        let radius = radius.clamp(4, 32);
        if radius != self.agent_radius {
            self.agent_radius = radius;
            self.center = None;
        }
    }

    pub fn loaded_chunks(&self) -> usize {
        self.chunks.len()
    }

    /// No generation, meshing or water flow left to do.
    pub fn is_idle(&self) -> bool {
        self.pending_jobs() == 0
            && self.dirty.is_empty()
            && self.active_fluids() == 0
            && self.falling.is_empty()
            && self.light_updates.is_empty()
            && self.sky_updates.is_empty()
    }

    /// Generation and mesh jobs in flight, plus one while a streaming light
    /// budget holds back meshing until light settles, so "no pending jobs"
    /// still means every ready chunk has been meshed.
    pub fn pending_jobs(&self) -> usize {
        let held = self.stream_light_budget.is_some() && !self.dirty.is_empty() && !self.light_settled();
        self.gen_in_flight.len() + self.mesh_in_flight + usize::from(held)
    }

    /// A reopened level may have all its columns in memory and no jobs,
    /// but it has no meshes until the first stream around the new eye.
    pub fn view_streamed(&self) -> bool {
        !self.background
            && self.center.is_some()
            && !self.chunks.is_empty()
            && (self.remote || self.load_cursor == self.load_list.len())
            && self.pending_jobs() == 0
    }

    /// A tick after streaming can dirty a mesh before it has a worker
    /// job. Don't wait for neighbours a non-loading eye can't request.
    pub fn view_meshed(&self) -> bool {
        self.view_streamed()
            && (self.dirty.is_empty()
                || (self.remote || self.spectator_view || !self.passive_views.is_empty())
                    && self.dirty.iter().all(|&p| !self.mesh_columns_ready(p, |_| true)))
    }

    pub fn mesh_stats(&self) -> MeshStats {
        self.mesh_stats
    }

    pub fn has_mesh_updates(&self) -> bool {
        !self.mesh_uploads.is_empty() || !self.mesh_removals.is_empty()
    }

    /// Call before draining the first batch after reopening a local view.
    pub fn take_mesh_reset(&mut self) -> bool {
        std::mem::take(&mut self.reset_meshes)
    }

    /// Only World may add or reorder uploads. Chunk slots cache their
    /// positions in the queue. Unload (None) precedes any reload at the
    /// same address, even in one frame. An empty mesh is still an upload.
    /// Consume the entire iterator. As with `Vec::drain`, dropping it
    /// early discards every remaining update in the batch.
    pub fn drain_mesh_updates(&mut self) -> impl Iterator<Item = (IVec3, Option<MeshData>)> + '_ {
        self.mesh_removals
            .drain(..)
            .map(|pos| (pos, None))
            .chain(self.mesh_uploads.drain(..).map(|(pos, mesh)| (pos, Some(mesh))))
    }

    /// Simulation-only clients can discard the whole batch.
    pub fn clear_mesh_updates(&mut self) {
        self.mesh_removals.clear();
        self.mesh_uploads.clear();
    }

    /// Chunks in mesh range waiting for a mesh, including those still
    /// waiting for their neighbours or biome colours.
    pub fn chunks_awaiting_mesh(&self) -> usize {
        self.dirty.len()
    }

    /// Thread budget used to bound this level's in-flight jobs. All
    /// levels of a world already submit to the same worker pool.
    pub fn worker_threads(&self) -> usize {
        self.workers.pool.threads.div_ceil(self.stream_shares as usize)
    }

    /// Horizontal chunk distance² to the nearest view (the host's or a
    /// split-screen player's).
    fn horizontal_dist2(&self, pos: IVec3) -> i32 {
        let c = self.center.unwrap_or(IVec3::ZERO);
        std::iter::once(c)
            .chain(self.view_centers.iter().copied())
            .chain(self.passive_views.iter().copied())
            .map(|c| column_distance_squared(pos, c))
            .min()
            .unwrap_or(0)
    }

    fn priority(&self, pos: IVec3) -> i32 {
        if self.background {
            // v1.0 final F11: nearest ticket first. v1.10 Track 1: or
            // nearest player of the level's own.
            let d = self.ticket_loads.iter().map(|&(c, _)| (IVec2::new(pos.x, pos.z) * 2 - c).abs().max_element());
            let players = self.agent_centers.iter().map(|c| (pos - *c).with_y(0).abs().max_element() * 2);
            return d.chain(players).min().unwrap_or(0);
        }
        let c = self.center.unwrap_or(IVec3::ZERO);
        let dy = (pos.y - c.y) * 3 / 2;
        self.horizontal_dist2(pos).saturating_mul(2).saturating_add(dy.saturating_mul(dy))
    }

    /// Chunks within this radius are meshed and drawn.
    fn in_mesh_range(&self, pos: IVec3) -> bool {
        self.meshes_enabled
            && !self.background
            && self.horizontal_dist2(pos) <= self.render_distance * self.render_distance
    }

    /// Extra hysteresis before unloading so walking back and forth across a
    /// chunk border doesn't thrash.
    fn in_keep_range(&self, pos: IVec3) -> bool {
        let r = self.render_distance + 3;
        (!self.background && self.horizontal_dist2(pos) <= r * r)
            || self.agent_centers.iter().any(|&c| column_distance_squared(pos, c) <= (self.agent_radius + 1).pow(2))
            || self.ticket_loaded(pos)
    }

    /// v1.0 final F11: whether a loading ticket reaches one of the four
    /// Java chunks of the storage column at `pos` (level 33, `FULL`, or less).
    fn ticket_loaded(&self, pos: IVec3) -> bool {
        !self.ticket_loads.is_empty()
            && (0..2).any(|dx| {
                (0..2).any(|dz| {
                    let c = IVec2::new(pos.x * 2 + dx, pos.z * 2 + dz);
                    tickets::level_at(&self.ticket_loads, c) <= tickets::FULL
                })
            })
    }

    /// v1.0 final F11: whether any storage column the `loads` reach lies
    /// outside the host's view's load range.
    fn beyond_view(&self, loads: &[(IVec2, i32)]) -> bool {
        let r = self.render_distance as f32 + 1.5;
        loads.iter().any(|&(c, level)| {
            let reach = tickets::FULL - level;
            let (lo, hi): (IVec2, IVec2) = ((c - IVec2::splat(reach)) >> 1i32, (c + IVec2::splat(reach)) >> 1i32);
            [(lo.x, lo.y), (hi.x, lo.y), (lo.x, hi.y), (hi.x, hi.y)]
                .iter()
                .any(|&(x, z)| (self.horizontal_dist2(IVec3::new(x, 0, z)) as f32) > r * r)
        })
    }

    pub fn is_background(&self) -> bool {
        self.background
    }

    /// After its last local view closes (`true`), only what the level's
    /// players and tickets reach stays loaded and nothing is meshed.
    /// Reopening a view (`false`) meshes the loaded chunks afresh. Changing
    /// which player is the host while a view stays open preserves them.
    pub fn set_background(&mut self, background: bool) {
        if background == self.background {
            return;
        }
        self.background = background;
        if background {
            self.reset_meshes = true;
            self.view_centers.clear();
            self.passive_views.clear();
            self.spectator_view = false;
            self.set_stream_shares(1);
            self.stream_light_budget = None;
            self.meshes_when_viewed = self.meshes_enabled;
            self.meshes_enabled = false;
            self.dirty.clear();
            self.sync_meshes.clear();
            self.mesh_uploads.clear();
            self.mesh_removals.clear();
        } else {
            self.meshes_enabled = self.meshes_when_viewed;
            for slot in self.chunks.values_mut() {
                slot.meshed_version = None;
            }
        }
        self.center = None;
    }

    /// v1.0 final F11: the level's tickets: their simulation levels make
    /// chunks entity- and block-ticking with or without players
    /// ([`World::is_entity_ticking`]), their loading levels keep chunks
    /// loaded ([`World::update_players`], [`World::update_background`]).
    pub fn set_tickets(&mut self, tickets: &tickets::Tickets) {
        let loads = self.with_brief_holds(tickets.loading());
        self.set_ticket_loads(loads);
        let sims = tickets.simulation();
        if sims != self.activity.tickets {
            self.activity.tickets = sims;
            self.refresh_redstone_activity();
        }
    }

    /// What the level's loading tickets are from now on.
    fn set_ticket_loads(&mut self, loads: Vec<(IVec2, i32)>) {
        if loads == self.ticket_loads {
            return;
        }
        // Streaming is planned again only when a ticket reaches (or
        // reached) past what the host's view keeps loaded anyway: a
        // pearl flying near the host changes nothing there.
        let replan = self.background
            || self.spectator_view
            || !self.passive_views.is_empty()
            || self.beyond_view(&loads)
            || self.beyond_view(&self.ticket_loads);
        self.ticket_loads = loads;
        if replan {
            self.center = None;
        }
    }

    /// v1.10 Track 1: the players of a level the host isn't in (LAN guests
    /// playing there), round whom it loads as the host's level loads round
    /// its guests ([`World::update_players`]).
    pub fn set_player_centers(&mut self, players: &[DVec3]) {
        let mut centers: Vec<_> = players.iter().map(|p| chunk_of(p.floor().as_ivec3())).collect();
        centers.sort_unstable_by_key(|p| (p.x, p.y, p.z));
        centers.dedup();
        if centers != self.agent_centers {
            self.agent_centers = centers;
            self.center = None;
        }
    }

    /// v1.0 final F11: streams a level nobody is in: what its tickets reach
    /// loads (from its region records, or generated), what they no longer
    /// reach unloads into its records, and nothing is meshed.
    pub fn update_background(&mut self) {
        if self.center.is_none() {
            self.recenter(IVec3::ZERO);
        }
        self.stream();
    }

    /// [`World::visit_spawn_columns`] visits no column it didn't visit
    /// before while this stays the same.
    pub(crate) fn spawn_columns_revision(&self) -> u64 {
        self.columns_changed
    }

    /// 16-block columns of every fully loaded storage column, for generation herds.
    /// Herd placement reads skylight, which is only exact once the column and
    /// its eight neighbours are lit, so frontier columns wait.
    pub(crate) fn visit_spawn_columns(&self, visit: &mut dyn FnMut(IVec2)) {
        // Levels without skylight never set sky_lit. Still wait for the
        // same complete neighbourhood before a generation herd can run.
        let sky = self.generator.dimension.has_skylight();
        let full = self.column_chunks();
        let ready = |c: IVec2| self.columns.get(&c).is_some_and(|c| c.loaded == full && (!sky || c.sky_lit));
        for (&c, column) in &self.columns {
            if column.loaded == full && (-1..=1).all(|dz| (-1..=1).all(|dx| ready(c + IVec2::new(dx, dz)))) {
                for dz in 0..2 {
                    for dx in 0..2 {
                        visit(c * 2 + IVec2::new(dx, dz));
                    }
                }
            }
        }
    }

    /// Whether every chunk of the column holding `(x, z)` is loaded.
    pub fn column_loaded(&self, x: i32, z: i32) -> bool {
        let key = column_of(chunk_of(IVec3::new(x, 0, z)));
        self.columns.get(&key).is_some_and(|c| c.loaded == self.column_chunks())
    }

    /// Whether the columns at `target` and `r` blocks round it are loaded
    /// (its four corners and middle: `r` is under a column's width, so they
    /// name every column the square touches).
    pub fn ground_loaded(&self, target: IVec3, r: i32) -> bool {
        [(-r, -r), (r, -r), (-r, r), (r, r), (0, 0)]
            .iter()
            .all(|&(dx, dz)| self.column_loaded(target.x + dx, target.z + dz))
    }

    /// Loads there and then what [`World::ground_loaded`] asks for.
    pub fn load_ground_now(&mut self, target: IVec3, r: i32) {
        for (dx, dz) in [(-r, -r), (r, -r), (-r, r), (r, r), (0, 0)] {
            if !self.column_loaded(target.x + dx, target.z + dz) {
                self.load_column_now(target + IVec3::new(dx, 0, dz));
            }
        }
    }

    pub fn is_loaded(&self, block: IVec3) -> bool {
        !self.contains_y(block.y) || self.chunks.contains_key(&chunk_of(block))
    }

    /// The storage chunk an entity at `p` belongs to. Heights beyond the
    /// world clamp into the top or bottom chunk, so entities above or below
    /// the build limit still unload with their column (Java keys entity
    /// sections by column status, not by height).
    pub fn entity_chunk(&self, p: DVec3) -> IVec3 {
        let cell = p.floor().as_ivec3();
        chunk_of(cell.with_y(cell.y.clamp(self.min_y(), self.max_y() - 1)))
    }

    /// Whether storage chunk `chunk` is loaded (Java's `Visibility` is at
    /// least `TRACKED`): entities there stay in the level.
    pub fn chunk_loaded(&self, chunk: IVec3) -> bool {
        self.chunks.contains_key(&chunk)
    }

    /// Chunks installed since the previous call, whose stored entities can
    /// return to the level.
    pub fn take_entity_loads(&mut self) -> Vec<IVec3> {
        let mut loads: Vec<IVec3> = self.entity_loads.drain().collect();
        loads.sort_unstable_by_key(|p| (p.x, p.y, p.z));
        loads
    }

    /// Highest light-blocking block (including leaves and water) in a fully
    /// loaded column; `None` if the column isn't loaded or is empty.
    pub fn surface_height(&self, x: i32, z: i32) -> Option<i32> {
        let key = column_of(chunk_of(IVec3::new(x, 0, z)));
        let col = self.columns.get(&key).filter(|c| c.loaded == self.column_chunks())?;
        let l = local_of(IVec3::new(x, 0, z));
        let h = col.heights[(l.x + l.z * CHUNK_SIZE_I) as usize];
        (h != NO_HEIGHT).then_some(h as i32)
    }

    /// Gameplay biome, using worker-computed terrain heights while loaded.
    /// Before those arrive (or outside loaded columns), preserve the generator
    /// query rather than changing a spawning decision at the frontier.
    pub fn biome_at(&self, p: IVec3) -> terrain::Biome {
        // v1.7 Track 5: a cell `/fillbiome` set to an Overworld biome.
        if let Some(b) = self.biome_edits.get(p).and_then(terrain::Biome::from_name) {
            return b;
        }
        self.generated_biome(p)
    }

    /// [`World::biome_at`] as generation made it.
    pub fn generated_biome(&self, p: IVec3) -> terrain::Biome {
        let key = column_of(chunk_of(p));
        if let Some(heights) = self.columns.get(&key).and_then(|c| c.biome_heights.as_ref()) {
            let l = local_of(p);
            return self.generator.biome_at_height(p, heights[(l.x + l.z * CHUNK_SIZE_I) as usize] as i32);
        }
        self.generator.biome_at(p)
    }

    /// v1.2 Track 9: the biome colour id of column `(x, z)`, once known.
    pub fn tint_biome_at(&self, x: i32, z: i32) -> Option<u8> {
        let col = self.columns.get(&column_of(chunk_of(IVec3::new(x, 0, z))))?;
        let l = local_of(IVec3::new(x, 0, z));
        col.tints.as_ref().map(|f| f[(l.x + l.z * CHUNK_SIZE_I) as usize])
    }

    /// v1.2 Track 9: Java's blended `kind` colour (`calculateBlockTint`)
    /// at column `(x, z)` with this world's Biome Blend, once the column's
    /// biomes are known.
    pub fn biome_tint(&self, x: i32, z: i32, kind: biome_tint::TintKind) -> Option<u32> {
        self.tint_biome_at(x, z)?;
        biome_tint::blend_at(|x, z| self.tint_biome_at(x, z), x, z, self.biome_blend, kind)
    }

    /// v1.2 Track 9: works out every loaded column's biome colour ids now,
    /// where no worker has yet (benchmarks and tests that mesh at once).
    pub fn fill_tints(&mut self) {
        for (pos, col) in &mut self.columns {
            if col.tints.is_none() {
                col.tints = Some(self.generator.tint_biomes(pos.x, pos.y).into());
            }
        }
    }

    /// v1.2 Track 9: the Biome Blend radius (`biomeBlendRadius`, 0 to 7)
    /// meshes blend over.
    pub fn biome_blend(&self) -> u8 {
        self.biome_blend
    }

    /// Sets Biome Blend; a change remeshes every chunk, as Java's
    /// `allChanged` does.
    pub fn set_biome_blend(&mut self, radius: u8) {
        let radius = radius.min(biome_tint::BLEND_RADIUS.1);
        if radius == self.biome_blend {
            return;
        }
        self.biome_blend = radius;
        self.remesh_all();
    }

    /// Round 2 of Enhanced graphics: whether meshes keep fluids' flow and
    /// falls for Water Detail; a change remeshes every chunk, as Biome
    /// Blend's does.
    pub fn set_fluid_detail(&mut self, on: bool) {
        if on != self.fluid_detail {
            self.fluid_detail = on;
            self.remesh_all();
        }
    }

    /// v1.7 Track 4 (DEF-05): meshes every chunk again when the resource
    /// packs' colour maps changed since the meshes were made (Java's
    /// resource reload ends in `LevelRenderer.allChanged`).
    pub fn sync_pack_tints(&mut self) {
        let now = biome_tint::pack_generation();
        if now != self.pack_tints {
            self.pack_tints = now;
            self.remesh_all();
        }
    }

    /// v1.7 Track 3: remeshes every loaded chunk in range (resource pack
    /// models changed), as a Biome Blend change does.
    pub fn remesh_all(&mut self) {
        let mut all = Vec::new();
        for (&pos, slot) in &mut self.chunks {
            slot.invalidate_geometry();
            all.push(pos);
        }
        for pos in all {
            if self.in_mesh_range(pos) {
                self.dirty.insert(pos);
            }
        }
    }

    /// The height from which snow falls instead of rain in column `(x, z)`
    /// (`i16::MIN`: always snow; `i16::MAX`: a dry biome with neither),
    /// once known.
    pub fn snow_line_at(&self, x: i32, z: i32) -> Option<i16> {
        let col = self.columns.get(&column_of(chunk_of(IVec3::new(x, 0, z))))?;
        let l = local_of(IVec3::new(x, 0, z));
        col.snow.as_ref().map(|f| f[(l.x + l.z * CHUNK_SIZE_I) as usize])
    }

    /// R18: `BEES_STAY_IN_HIVE`'s weather layer (`WeatherAttributes`): the
    /// rain and thunder entries set it while their levels are above 0 (a
    /// not-interpolated attribute's state change takes the new value at any
    /// level), so bees stay in from the first tick of rain fading in to the
    /// last of it fading out; `isRaining` waits for 0.2.
    pub fn bees_stay_for_rain(&self) -> bool {
        self.rain_level > 0.0
    }

    /// Whether rain (not snow) is falling on cell `p` right now.
    pub fn rains_on(&self, p: IVec3) -> bool {
        // Java 26.4.1 Level.precipitationAt checks both canSeeSky and
        // MOTION_BLOCKING. Glass passes skylight but stops precipitation.
        if !self.raining || !self.generator.dimension.can_have_weather() || !self.sky_exposed(p) {
            return false;
        }
        let ground = self.weather_surface(p.x, p.z);
        p.y >= ground.map_or(self.min_y(), |h| h + 1)
            && self.snow_line_at(p.x, p.z).is_some_and(|line| {
                // Match the sheets' ground temperature. With no known
                // ground (empty or partly loaded column), use the cell.
                line != i16::MAX && ground.unwrap_or(p.y) < i32::from(line)
            })
    }

    /// Whether a cell sees the sky straight up (nothing light-blocking
    /// above it). Unloaded columns count as exposed.
    pub fn sky_exposed(&self, p: IVec3) -> bool {
        self.surface_height(p.x, p.z).is_none_or(|h| p.y > h)
    }

    /// Block at a world position; `None` if the chunk isn't loaded.
    ///
    /// Below the bottom this answers bedrock, which support, light and
    /// generation rest on. Whatever moves or looks there asks
    /// [`World::block_or_void`].
    pub fn get_block(&self, p: IVec3) -> Option<Block> {
        if p.y < self.min_y() {
            return Some(Block::BEDROCK);
        }
        self.block_from_bottom(p)
    }

    /// [`World::get_block`] as Java's `Level.getBlockState` answers it for
    /// anything that moves through the world, is aimed into it or flows in
    /// it: air (`void_air`) below the bottom, as above the top.
    #[inline]
    pub fn block_or_void(&self, p: IVec3) -> Option<Block> {
        if p.y < self.min_y() {
            return Some(Block::AIR);
        }
        self.block_from_bottom(p)
    }

    #[inline]
    fn block_from_bottom(&self, p: IVec3) -> Option<Block> {
        if p.y >= self.max_y() {
            return Some(Block::AIR);
        }
        let l = local_of(p);
        self.chunks.get(&chunk_of(p)).map(|s| s.data.get(l.x as usize, l.y as usize, l.z as usize))
    }

    /// A conservative visual occluder. A newly placed block cannot hide
    /// a reflection until the section's geometry has caught up with it.
    /// Light-only updates never punch temporary holes through a roof.
    pub fn meshed_opaque(&self, p: IVec3) -> bool {
        let Some(slot) = self.chunks.get(&chunk_of(p)) else { return false };
        if slot.meshed_version.is_none() {
            return false;
        }
        let l = local_of(p).as_uvec3();
        slot.data.get(l.x as usize, l.y as usize, l.z as usize).is_opaque()
    }

    /// Player edit. Chunks whose geometry changes are remeshed synchronously
    /// so the edit shows up this frame; chunks whose lighting changes are
    /// remeshed on the workers. Nearby fluid is woken up to flow, and
    /// unsupported sand, gravel and plants fall or pop off.
    pub fn set_block(&mut self, p: IVec3, block: Block) -> bool {
        let changed = self.set_block_unlit(p, block);
        self.update_block_light();
        changed
    }

    /// [`World::set_block`] without its light pass and synchronous remesh, for
    /// structure rebuilds that change many cells: the caller runs
    /// `update_block_light` once after the last edit.
    pub(super) fn set_block_unlit(&mut self, p: IVec3, block: Block) -> bool {
        let old = self.get_block(p);
        // Removing a block that holds water leaves its source (see `edit`).
        let broken = block == Block::AIR;
        let changed = self.edit(p, block, true);
        if changed
            && broken
            && let Some(old) = old.filter(|b| *b != Block::AIR && !b.is_fluid())
        {
            self.particles.push(crate::particles::Request::Break { cell: p, block: old });
        }
        if changed {
            self.settle(p);
            self.break_unsupported_portals(p);
        }
        changed
    }

    /// R15d: Java's `/setblock` (`SetBlockCommand.setBlock`, not `strict`):
    /// the block is placed with `UPDATE_CLIENTS | UPDATE_SKIP_BLOCK_ENTITY_SIDEEFFECTS`
    /// (its `onPlace` and shape updates run, no neighbour updates), then
    /// `ServerLevel.updateNeighboursOnBlockSet` updates around it. A switch
    /// written in a powered state so updates only its six neighbours, as
    /// Java's does, not the block it hangs on like a toggle.
    pub fn set_block_by_command(&mut self, p: IVec3, block: Block) -> bool {
        let Some(old) = self.before_command(p) else { return false };
        let changed = self.place_block_input(p, old.block, block);
        if changed {
            self.updated_by_command(p, old);
            self.update_block_light();
        }
        changed
    }

    /// SetBlockCommand writes its state synchronously but lets BlockInput
    /// finish loading any inline NBT before notifying neighbours.
    pub(crate) fn place_block_input(&mut self, p: IVec3, old: Block, block: Block) -> bool {
        let flags = redstone_order::flags::UPDATE_CLIENTS | redstone_order::flags::UPDATE_SKIP_BLOCK_ENTITY_SIDEEFFECTS;
        let block = waterlog::carried(old, block);
        if old == block {
            return false;
        }
        let changed = self.edit_exact_inner(p, block, true, WallUpdates::Start, flags);
        if changed && block == Block::AIR && !old.is_fluid() {
            self.particles.push(crate::particles::Request::Break { cell: p, block: old });
        }
        if changed {
            self.update_command_shapes(p);
        }
        changed
    }

    /// Changes a block and schedules remeshing of every chunk whose geometry
    /// or lighting depends on it (synchronously for geometry if `sync`).
    /// The cell's water follows Java's fluid states ([`waterlog::carried`]):
    /// a waterloggable state written over a water source is waterlogged,
    /// and removing a block that holds water leaves the source.
    pub(crate) fn edit(&mut self, p: IVec3, block: Block, sync: bool) -> bool {
        let block = match self.get_block(p) {
            Some(old) => self.waterlog_campfire(p, old, waterlog::carried(old, block)),
            None => block,
        };
        self.edit_exact(p, block, sync)
    }

    /// [`World::edit`] that writes `block` as given, for the changes that
    /// drop a cell's water: bucket pickup and sponges drying a waterlogged
    /// block, sponges clearing kelp and seagrass, pistons moving blocks.
    pub(crate) fn edit_exact(&mut self, p: IVec3, block: Block, sync: bool) -> bool {
        self.edit_exact_inner(p, block, sync, WallUpdates::Start, redstone_order::flags::UPDATE_ALL)
    }

    /// [`World::edit`] with Java's `Level.setBlock` flags, for ported block
    /// behaviour ([`redstone_order::flags`]); `edit` uses `UPDATE_ALL`.
    pub(crate) fn edit_flags(&mut self, p: IVec3, block: Block, flags: u16) -> bool {
        let block = match self.get_block(p) {
            Some(old) => waterlog::carried(old, block),
            None => block,
        };
        self.edit_exact_inner(p, block, false, WallUpdates::Start, flags)
    }

    /// [`World::edit_flags`] that writes `block` as given (a cell a piston
    /// empties or fills drops its water), for `world::piston`.
    pub(crate) fn edit_exact_flags(&mut self, p: IVec3, block: Block, flags: u16) -> bool {
        self.edit_exact_inner(p, block, false, WallUpdates::Start, flags)
    }

    /// `DebugStickItem`: change one property with flags 18, including
    /// waterlogged in either direction. Keep the light, mesh and save work.
    pub(crate) fn set_debug_state(&mut self, p: IVec3, block: Block) -> bool {
        use redstone_order::flags::{UPDATE_CLIENTS, UPDATE_KNOWN_SHAPE};
        let changed = self.edit_exact_inner(p, block, true, WallUpdates::Start, UPDATE_CLIENTS | UPDATE_KNOWN_SHAPE);
        self.update_block_light();
        changed
    }

    /// When the blocks will first go to disk, keep the generation state
    /// that can't be inferred from the saved blocks alone.
    fn first_chunk_edit(&mut self, cpos: IVec3) -> &mut ChunkSlot {
        self.keep_generated_fires_idle(cpos);
        self.remember_bubble_edges(cpos);
        self.chunks.get_mut(&cpos).unwrap()
    }

    fn edit_exact_inner(&mut self, p: IVec3, block: Block, sync: bool, walls: WallUpdates, flags: u16) -> bool {
        if !self.contains_y(p.y) {
            return false;
        }
        // Level.setBlock applies these flags to all shape and placement
        // callbacks. A temporary barrier must not break an attachment or
        // put out a fire while a structure's block entity is replaced.
        let update_shapes = flags & redstone_order::flags::UPDATE_KNOWN_SHAPE == 0;
        let on_place = flags & redstone_order::flags::UPDATE_SKIP_ON_PLACE == 0;
        let block = if update_shapes { colour_blocks::settled_state(self.wall_by_neighbours(p, block)) } else { block };
        let cpos = chunk_of(p);
        let l = local_of(p);
        let Some(slot) = self.chunks.get_mut(&cpos) else { return false };
        let old = slot.data.get(l.x as usize, l.y as usize, l.z as usize);
        let old_light =
            slot.block_light.as_ref().map_or(0, |light| light.get(l.x as usize, l.y as usize, l.z as usize));
        // v1.0 Track 3: only a real change marks the chunk as player-modified
        // (saved, and kept in memory once unloaded) or copies its shared data.
        // Rewriting a cell with the state it already holds (fluid, redstone
        // and growth ticks do) used to mark every chunk near the player, so
        // the save and the memory it holds grew with the distance travelled.
        // Java's `LevelChunk.setBlockState` changes nothing in that case.
        if old != block {
            let slot = if !slot.modified && !self.remote { self.first_chunk_edit(cpos) } else { slot };
            slot.set_block(l.x as usize, l.y as usize, l.z as usize, block);
            slot.modified = true;
            slot.unsaved = true;
            self.forget_bubble_seed(p, l);
            self.mods.block_changed(self.generator.dimension, p, old, block);
            // A fire age edit can start a timer or change the exact state
            // of an intentionally idle fire, even when its mesh is unchanged.
            self.track_fire(p, old, block, on_place);
            self.track_redstone(p, old, block, on_place);
        }
        // Fire ages are saved state, but all ages have identical geometry
        // and lighting: don't invalidate meshes or copy light snapshots.
        if old.fire_age().is_some() && block.fire_age().is_some() {
            // `FireBlock.tick` still updates neighbour shapes (flags 260), so
            // an observer facing the fire sees its age change.
            if old != block && update_shapes {
                self.notify_observers(p);
            }
            return true;
        }
        // Java notifies navigators only when the collision shape changes.
        if old != block && (old.is_solid() || block.is_solid()) {
            self.navigation_updates.record(p);
        }
        self.light_block_changed(p, old, block, old_light);
        self.track_lightning_rod(p, old, block, on_place);
        if on_place {
            self.track_frogspawn(p, old, block);
            self.track_sniffer_egg(p, old, block);
            self.track_frosted_ice(p, old, block);
        }
        // LevelChunk.setBlockState removes the old block entity even when
        // a command suppresses its preRemoveSideEffects. Apply this at
        // the source so neither off-cell drops nor stored XP escape.
        let side_effects = flags & redstone_order::flags::UPDATE_SKIP_BLOCK_ENTITY_SIDEEFFECTS == 0;
        self.track_jukebox(p, old, block, side_effects);
        if on_place && !update_shapes && old != block && scaffolding::is_scaffolding(block) {
            self.schedule_redstone(p, 1, 0);
        }
        self.track_automation(p, old, block);
        self.track_furnace(p, old, block, side_effects);
        self.track_chest(p, old, block, side_effects);
        // v1.9 Track 6: a jukebox's `playlist_mode` follows the chest above.
        if update_shapes {
            self.track_jukebox_playlist(p, old, block);
        }
        self.track_banner(p, old, block);
        self.track_workstations(p, old, block, side_effects);
        self.track_brewing_stand(p, old, block, side_effects);
        self.track_wood(p, old, block, side_effects);
        self.track_beehives(p, old, block, side_effects);
        self.track_archaeology(p, old, block);
        self.track_creaking_heart(p, block);
        self.track_sculk(p, old, block);
        self.track_trial(p, old, block);
        self.track_copper_golem_statue(p, block);
        self.track_kept(p, old, block, side_effects);
        self.track_utilities(p, old, block, side_effects);
        self.track_spawner(p, old, block);
        self.track_village_poi(p, block);
        if on_place && composter::level(block) == Some(7) {
            self.schedule_redstone(p, 20, 0);
        }
        if on_place && old != block && skulls::is_wither_skull(block) && !skulls::is_wither_skull(old) {
            self.wither_skulls.push(p);
        }
        self.track_beacon(p, old, block);
        self.track_crafter(p, old, block);
        self.track_jigsaw(p, old, block);
        self.track_command_block(p, old, block);
        self.track_structure_block(p, old, block);
        self.track_conduit(p, old, block);
        // v0.16 Track H: potent sulfur's block entity and `updateShape`.
        self.track_potent_sulfur(p, old, block);
        if update_shapes {
            self.update_support_shapes(p, old, block);
        }
        self.reheight_and_remesh(p, old, block, sync);
        if update_shapes && walls == WallUpdates::Start {
            self.reshape_walls_beside(p, old, block, sync);
        }
        // `updateShape` of a waterlogged state schedules a water tick.
        if update_shapes && block != old && waterlog::wet(block.0) {
            self.wake_fluids(p);
        }
        // Live coral plants without water die on a scheduled tick.
        if update_shapes && overworld_flora::live_coral_plant(block) {
            self.schedule_coral_death(p);
        }
        // `Level.setBlock`'s neighbour and shape updates, after every other
        // effect of the edit is in place.
        if old != block {
            self.redstone_block_changed(p, old, block, flags);
        }
        true
    }

    /// Local support and distance checks that run once per changed cell.
    /// Pistons defer these along with the six directional updates until
    /// every cell left behind by the move is empty.
    fn update_support_shapes(&mut self, p: IVec3, old: Block, block: Block) {
        if old != block {
            self.check_frogspawn_support(p);
            self.scaffolding_changed(p);
            self.potent_sulfur_neighbours(p);
            self.speleothem_neighbours(p);
        }
        self.track_leaves(p, old, block);
        self.extinguish_unsupported_fire(p);
    }

    /// Java's `Block.updateFromNeighbourShapes` for a block set without its
    /// own placement rules (a piston's moved block): stairs and walls take their shape.
    pub(crate) fn shaped_by_neighbours(&self, p: IVec3, block: Block) -> Block {
        let block = slab_stair_states::reshaped(block, |d| self.get_block(p + d.offset()));
        self.wall_by_neighbours(p, block)
    }

    /// Keep the column heightmap and skylight current after a cell changed
    /// from `old` to `block`, and schedule remeshing of every chunk whose
    /// geometry or lighting depends on it.
    fn reheight_and_remesh(&mut self, p: IVec3, old: Block, block: Block, sync: bool) {
        let cpos = chunk_of(p);
        let l = local_of(p);
        let old_height = self.raw_height(p);
        let (old_h, new_h) = self.update_height(p, block);
        if let (Some(before), Some(after)) = (old_height, self.raw_height(p)) {
            self.sky_block_changed(p, old, block, before, after);
        }
        if !self.meshes_enabled {
            return;
        }

        // Every mesh reads exactly its padded box. Stored light changes
        // mark their own readers during propagation. The only light not
        // stored is implied direct sky in the changed height interval.
        let reach = MARGIN as i32;
        let (low, high) =
            if old_h == new_h { (p.y, p.y) } else { (p.y.min(old_h.min(new_h)), p.y.max(old_h.max(new_h))) };
        let lo = chunk_of(p.with_y(low) - IVec3::splat(reach));
        let hi = chunk_of(p.with_y(high) + IVec3::splat(reach));
        // Immediate geometry still includes only the edited cell and
        // neighbours that touch it. The second AO ring can use workers.
        let geometry = |c: IVec3| {
            let d = (c - cpos).abs();
            let near = |axis: usize| {
                let v = l[axis];
                match (c - cpos)[axis] {
                    0 => true,
                    -1 => v == 0,
                    _ => v == CHUNK_SIZE_I - 1,
                }
            };
            d.max_element() <= 1 && near(0) && near(1) && near(2)
        };
        for cy in lo.y..=hi.y {
            for cz in lo.z..=hi.z {
                for cx in lo.x..=hi.x {
                    let c = IVec3::new(cx, cy, cz);
                    let Some(slot) = self.chunks.get_mut(&c) else { continue };
                    let shape_changed = geometry(c);
                    if shape_changed {
                        slot.invalidate_geometry();
                    } else {
                        slot.version = slot.version.wrapping_add(1);
                    }
                    self.mesh_stats.edit_changes += 1;
                    if sync && shape_changed {
                        self.sync_meshes.insert(c);
                    } else if self.in_mesh_range(c) {
                        self.dirty.insert(c);
                    }
                }
            }
        }
    }

    /// A column's raw heightmap entry (`NO_HEIGHT` when clear), if the column exists.
    fn raw_height(&self, p: IVec3) -> Option<i32> {
        let col = self.columns.get(&column_of(chunk_of(p)))?;
        let l = local_of(p);
        Some(col.heights[(l.x + l.z * CHUNK_SIZE_I) as usize] as i32)
    }

    /// Java's `WORLD_SURFACE` heightmap: the highest non-air block of a fully
    /// loaded column, `None` when the column is not loaded or holds only air.
    pub fn world_surface_height(&self, x: i32, z: i32) -> Option<i32> {
        if !self.column_loaded(x, z) {
            return None;
        }
        self.top_matching(x, z, |b| b != Block::AIR)
    }

    /// Whether [`World::world_surface_height`] is `Some`: the column is
    /// loaded and holds a block that isn't air. With a sky the column's
    /// light heightmap answers at once when it holds a block (only a block
    /// stops sky light), so the scan runs only for empty columns
    /// (2026-11-30 performance work: natural spawning asks this of every
    /// chunk round each player every tick).
    pub fn has_world_surface(&self, x: i32, z: i32) -> bool {
        let key = column_of(chunk_of(IVec3::new(x, 0, z)));
        let Some(col) = self.columns.get(&key).filter(|c| c.loaded == self.column_chunks()) else {
            return false;
        };
        let l = local_of(IVec3::new(x, 0, z));
        if self.generator.dimension.has_skylight() && col.heights[(l.x + l.z * CHUNK_SIZE_I) as usize] != NO_HEIGHT {
            return true;
        }
        self.world_surface_height(x, z).is_some()
    }

    /// Updates the heightmap for an edited block; returns (old, new) heights.
    fn update_height(&mut self, p: IVec3, block: Block) -> (i32, i32) {
        let key = column_of(chunk_of(p));
        let l = local_of(p);
        let i = (l.x + l.z * CHUNK_SIZE_I) as usize;
        let Some(col) = self.columns.get_mut(&key) else { return (p.y, p.y) };
        col.weather.update(i, p.y, block);
        if !self.generator.dimension.has_skylight() {
            return (p.y, p.y);
        }
        let old = col.heights[i] as i32;
        let stop = block.sky_stop_height(p.y).unwrap_or(NO_HEIGHT as i32);
        let new = if stop > old {
            stop
        } else if p.y >= old {
            (self.min_y()..=p.y)
                .rev()
                .filter_map(|y| self.get_block(p.with_y(y)).and_then(|b| b.sky_stop_height(y)))
                .next()
                .unwrap_or(NO_HEIGHT as i32)
        } else {
            old
        };
        if new != old {
            Arc::make_mut(&mut self.columns.get_mut(&key).unwrap().heights)[i] = new as i16;
        }
        (old.max(self.min_y()), new.max(self.min_y()))
    }

    /// A chunk can be meshed once the 3x3 columns around it are fully
    /// loaded (skylight needs complete heightmaps) and their biome colours
    /// are known (v1.2 Track 9: Biome Blend reads into the neighbours).
    fn ready_to_mesh(&self, pos: IVec3) -> bool {
        self.mesh_columns_ready(pos, |c| c.tints.is_some())
    }

    fn mesh_columns_ready(&self, pos: IVec3, ready: impl Fn(&Column) -> bool) -> bool {
        (-1..=1).all(|dz| {
            (-1..=1).all(|dx| {
                self.columns
                    .get(&IVec2::new(pos.x + dx, pos.z + dz))
                    .is_some_and(|c| c.loaded == self.column_chunks() && ready(c))
            })
        })
    }

    /// Copy geometry and authoritative light for a CPU mesh job. Resolve pending
    /// light first; complete surrounding columns are required for exact skylight.
    pub fn mesh_input(&self, pos: IVec3) -> Box<MeshInput> {
        let mut input = self.mesh_job_input(pos);
        input.resolve_light();
        input
    }

    /// [`World::mesh_input`] with its light snapshot left to the worker
    /// that meshes it ([`MeshInput::resolve_light`]): the main thread only
    /// takes references to the light and heights it reads.
    fn mesh_job_input(&self, pos: IVec3) -> Box<MeshInput> {
        let slots: [Option<&ChunkSlot>; 27] = std::array::from_fn(|i| self.chunks.get(&(pos + mesh_offset(i))));
        let neighbors: Neighborhood = slots.map(|slot| slot.map(|s| Arc::clone(&s.data)));
        let cols: [Option<&Column>; 9] =
            std::array::from_fn(|i| self.columns.get(&IVec2::new(pos.x + i as i32 % 3 - 1, pos.z + i as i32 / 3 - 1)));
        let has_sky = self.generator.dimension.has_skylight();
        let sources = LightSources {
            pos,
            columns: std::array::from_fn(|i| cols[i].filter(|c| has_sky && c.sky_lit).map(|c| Arc::clone(&c.heights))),
            block: std::array::from_fn(|i| slots[i].and_then(|s| s.block_light.clone())),
            sky: std::array::from_fn(|i| slots[i].and_then(|s| s.sky_light.clone())),
        };
        let tints = std::array::from_fn(|i| cols[i].and_then(|c| c.tints.clone()));
        let models = self
            .lidded_in_chunk(pos)
            .into_iter()
            .chain(self.shaking_bells_in_chunk(pos))
            .chain(self.wobbling_pots_in_chunk(pos))
            .map(local_of)
            .collect();
        Box::new(MeshInput {
            piston_bases: self.mesh_piston_bases(pos, &neighbors),
            neighbors,
            light: Box::new([0; REGION_VOLUME]),
            light_sources: Some(Box::new(sources)),
            tints,
            blend: self.biome_blend,
            models,
            origin: pos * CHUNK_SIZE_I,
            pack: crate::resource_pack::models::installed(),
            fluid_detail: self.fluid_detail,
        })
    }

    /// Capture only retracting sources in the job's padded box. Even a world
    /// with many distant or unloaded pistons costs at most one region scan.
    fn mesh_piston_bases(&self, pos: IVec3, neighbors: &Neighborhood) -> Vec<(IVec3, Block)> {
        use redstone_blocks::MOVING;

        // An ordinary piston move needn't scan an entire chunk on the
        // main thread. Bound the sparse walk by one layer of a chunk.
        if let Some(bases) = self.retracting_bases(CHUNK_SIZE * CHUNK_SIZE) {
            let origin = pos * CHUNK_SIZE_I;
            let lo = origin - IVec3::splat(MARGIN as i32);
            let hi = origin + IVec3::splat(CHUNK_SIZE_I + MARGIN as i32);
            return bases
                .filter(|&(p, _)| p.cmpge(lo).all() && p.cmplt(hi).all() && self.get_block(p) == Some(MOVING))
                .map(|(p, base)| (p - origin, base))
                .collect();
        }
        self.scan_mesh_piston_bases(pos, neighbors)
    }

    fn scan_mesh_piston_bases(&self, pos: IVec3, neighbors: &Neighborhood) -> Vec<(IVec3, Block)> {
        use redstone_blocks::MOVING;

        let mut bases = Vec::new();
        let span = |i: usize| {
            let (_, start, len) = MESH_SEGMENTS[i % 3];
            start..start + len
        };
        for (i, chunk) in neighbors.iter().enumerate() {
            let Some(data) = chunk.as_deref() else { continue };
            // Byte IDs cannot include MOVING. Skip palettes without it and
            // inspect dense storage only within the rows the job reads.
            let candidate = match data {
                ChunkData::Bytes(_) => false,
                ChunkData::Dense(_) => true,
                _ => data.contains(MOVING),
            };
            if !candidate {
                continue;
            }
            let offset = mesh_offset(i) * CHUNK_SIZE_I;
            for y in span(i / 9) {
                for z in span(i / 3) {
                    for x in span(i) {
                        if data.get(x, y, z) != MOVING {
                            continue;
                        }
                        let local = offset + IVec3::new(x as i32, y as i32, z as i32);
                        let p = pos * CHUNK_SIZE_I + local;
                        if let Some(base) = self.block_with_piston_base(p).filter(|&b| b != MOVING) {
                            bases.push((local, base));
                        }
                    }
                }
            }
        }
        bases
    }

    /// A light snapshot can affect corner samples in adjacent chunks. Bump
    /// versions after each light pass so in-flight older snapshots are discarded.
    fn invalidate_light_meshes(&mut self) {
        if self.light_mesh_changed.is_empty() {
            return;
        }
        // The mask names readers of the changed cells, including AO at
        // seams and corners. Loading an unrelated neighbour or changing
        // an interior lamp cannot invalidate a whole 3³ neighbourhood.
        let mut affected = FxHashSet::default();
        for p in self.light_mesh_changed.drain(..) {
            let Some(slot) = self.chunks.get_mut(&p) else { continue };
            let mut mask = std::mem::take(&mut slot.light_readers);
            while mask != 0 {
                affected.insert(p + mesh_offset(mask.trailing_zeros() as usize));
                mask &= mask - 1;
            }
        }
        self.mesh_stats.light_changes += affected.len() as u64;
        for p in affected {
            if let Some(slot) = self.chunks.get_mut(&p) {
                slot.version = slot.version.wrapping_add(1);
                if self.in_mesh_range(p) {
                    self.dirty.insert(p);
                }
            }
        }
    }

    /// Group synchronous edits made before the next frame. Every edit still
    /// runs the usual updates (including gameplay light). Only the expensive
    /// mesh snapshots wait for the last edit, including at chunk boundaries.
    pub fn with_deferred_meshing<R>(&mut self, edit: impl FnOnce(&mut Self) -> R) -> R {
        if self.defer_meshes {
            return edit(self);
        }
        struct Batch<'a>(&'a mut World);
        impl Drop for Batch<'_> {
            fn drop(&mut self) {
                self.0.defer_meshes = false;
            }
        }
        self.defer_meshes = true;
        let result = {
            let batch = Batch(self);
            edit(batch.0)
        };
        self.flush_sync_meshes();
        result
    }

    fn flush_sync_meshes(&mut self) {
        if self.defer_meshes || !self.light_settled() || self.sync_meshes.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.sync_meshes);
        for &p in &pending {
            self.remesh_now(p);
        }
        self.sync_meshes = pending;
        self.sync_meshes.clear();
    }

    /// Remeshes the chunk holding `p` in this frame, as a block edit there
    /// would, for a change only its own geometry shows (a container entering
    /// or leaving the block-entity models).
    pub(crate) fn remesh_geometry(&mut self, p: IVec3) {
        let c = chunk_of(p);
        let Some(slot) = self.chunks.get_mut(&c) else { return };
        slot.invalidate_geometry();
        if self.meshes_enabled && self.in_mesh_range(c) {
            self.sync_meshes.insert(c);
        }
    }

    /// Build a ready chunk's mesh immediately and queue it for upload; defer unready chunks.
    /// Headless worlds skip both paths.
    fn remesh_now(&mut self, pos: IVec3) {
        if !self.meshes_enabled {
            return;
        }
        if !self.in_mesh_range(pos) {
            // Recentering re-queues it if it comes into range later.
            return;
        }
        if !self.ready_to_mesh(pos) {
            self.dirty.insert(pos);
            return;
        }
        let input = self.mesh_input(pos);
        self.mesh_stats.synchronous += 1;
        let mesh = mesh::build(&input, self.region.get_or_insert_with(Box::default));
        let slot = self.chunks.get_mut(&pos).unwrap();
        slot.queue_mesh(&mut self.mesh_uploads, pos, mesh);
        self.dirty.remove(&pos);
    }

    /// Returns `true` when a chunk trivially produces no geometry: all air,
    /// or solid opaque and fully enclosed by solid opaque neighbours.
    fn trivially_empty(&self, pos: IVec3) -> bool {
        let data = &self.chunks[&pos].data;
        match data.uniform() {
            Some(Block::AIR) => true,
            Some(b) if b.is_opaque() => {
                [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z].iter().all(|&o| {
                    let n = pos + o;
                    n.y < self.generator.dimension.chunk_rows().start
                        || self.chunks.get(&n).and_then(|s| s.data.uniform()).is_some_and(|b| b.is_opaque())
                })
            }
            _ => false,
        }
    }

    fn recenter(&mut self, center: IVec3) {
        self.center = Some(center);

        // Unload far chunks; keep player edits around in memory.
        let far: Vec<IVec3> = if self.hold_unloads {
            Vec::new()
        } else {
            self.chunks.keys().copied().filter(|&p| !self.in_keep_range(p)).collect()
        };
        // v1.0 Track 3b: what they own goes to their records first.
        self.evict_chunks(&far);
        self.remove_chunks(&far);
        // Chunks that just came into mesh range, or left it.
        let mut newly_dirty = Vec::new();
        for (&pos, slot) in &self.chunks {
            let needs = slot.meshed_version != Some(slot.version) && slot.active_mesh == 0;
            if needs && self.in_mesh_range(pos) {
                newly_dirty.push(pos);
            }
        }
        self.dirty.extend(newly_dirty);
        let out_of_range: Vec<IVec3> = self.dirty.iter().copied().filter(|&p| !self.in_mesh_range(p)).collect();
        for p in out_of_range {
            self.dirty.remove(&p);
        }

        // What to load, by column: no range here depends on the height.
        let at = |c: IVec2| IVec3::new(c.x, 0, c.y);
        let mut columns: Vec<IVec2> = Vec::new();
        let r = self.render_distance + 2;
        let views: Vec<IVec3> = if self.background {
            Vec::new()
        } else {
            // v1.10 Track 6: a skipped spectator's view adds no tickets.
            let own = (!self.spectator_view).then_some(center);
            own.into_iter().chain(self.view_centers.iter().copied()).collect()
        };
        // One ring of neighbours for the outermost meshes. Use only the
        // loading eye's disc: the nearest eye may be a passive spectator
        // and must not fill in the corners of this bounding square.
        let load_radius = self.render_distance as f32 + 1.5;
        for c in views {
            for dz in -r..=r {
                let row = (-r..=r).map(|dx| IVec2::new(dx, dz));
                columns.extend(
                    row.filter(|d| d.length_squared() as f32 <= load_radius * load_radius).map(|d| column_of(c) + d),
                );
            }
        }
        let r = self.agent_radius;
        for c in &self.agent_centers {
            for dz in -r..=r {
                let row = (-r..=r).map(|dx| IVec2::new(dx, dz)).filter(|d| d.length_squared() <= r * r);
                columns.extend(row.map(|d| column_of(*c) + d));
            }
        }
        // v1.0 final F11: what the level's loading tickets reach.
        columns.extend(self.ticket_columns());
        // Whole columns, nearest first, each from the player's height out:
        // nothing of a column is drawn until all of it and its neighbours
        // have loaded, and a column's chunks share most of their work.
        let from = |c: IVec2| if self.background { self.priority(at(c)) } else { self.horizontal_dist2(at(c)) };
        columns.sort_by_cached_key(|&c| (from(c), c.x, c.y));
        columns.dedup();
        let mut rows: Vec<i32> = self.generator.dimension.chunk_rows().collect();
        rows.sort_unstable_by_key(|&y| ((y - center.y).abs(), y));
        self.load_list.clear();
        self.load_list.extend(columns.iter().flat_map(|c| rows.iter().map(|&y| IVec3::new(c.x, y, c.y))));
        self.load_cursor = 0;
    }

    /// Install chunk data, seed gameplay light and update column state.
    /// Queue render work when in mesh range; saved chunks also restore scheduled fire.
    /// Unmodified data is treated as freshly generated (see [`GeneratedChunk`]).
    pub(crate) fn insert_chunk(&mut self, pos: IVec3, data: Arc<ChunkData>, modified: bool) {
        if modified {
            self.load_fires(pos, &data);
            self.install_chunk(pos, data, true, None, None, InstallLight::Now);
        } else {
            let data = Arc::unwrap_or_clone(data);
            self.insert_generated(pos, GeneratedChunk::new(&self.generator, pos, data), None, InstallLight::Now);
        }
    }

    /// v1.1 Track 6 (AUT-02): Java's `getBlockState` on a chunk that isn't
    /// loaded loads it there and then (`ServerChunkCache.getChunk(x, z,
    /// FULL, true)` on the server thread): the chunk's record if it has
    /// one, else the generator, run on this thread and installed as
    /// streaming installs chunks (a streamed copy that arrives later is
    /// dropped, and the chunk unloads with the next recentre if it lies
    /// outside the keep range, as Java's leaves with its ticket). Returns
    /// whether the chunk is loaded; a LAN replica loads nothing (its host
    /// sends its chunks), nor does a row outside the dimension.
    pub(crate) fn load_chunk_now(&mut self, pos: IVec3) -> bool {
        if self.chunks.contains_key(&pos) {
            return true;
        }
        if self.remote || !self.generator.dimension.chunk_rows().contains(&pos.y) {
            return false;
        }
        if let Some(data) = self.saved.remove(&pos) {
            self.insert_chunk(pos, data, true);
        } else {
            let reader = self.regions.as_ref().map(|store| store.reader());
            let chunk = LoadedChunk::new(&self.generator, reader.as_ref(), pos);
            self.install_loaded_chunk(chunk, InstallLight::Now);
        }
        self.chunks.contains_key(&pos)
    }

    /// The blocks [`World::load_chunk_now`] would install at `pos`, for a
    /// reader that needs no chunk: what was changed there, else generated.
    pub(crate) fn unloaded_blocks(&self, pos: IVec3) -> Arc<ChunkData> {
        let changed = || self.regions.as_ref().and_then(|store| store.reader().read(pos)?.blocks);
        let saved = self.saved.get(&pos).cloned().or_else(changed);
        let mut data = saved.unwrap_or_else(|| Arc::new(self.generator.generate(pos)));
        if data.contains(biome_plants::TALL_DRY_GRASS_TOP) {
            Arc::make_mut(&mut data).replace(biome_plants::TALL_DRY_GRASS_TOP, Block::AIR);
        }
        data
    }

    /// v1.0 Track 3b: installs a chunk read from its region record, blocks
    /// and all. Its saved fire ticks are scheduled before the chunk's fires
    /// are scanned, so they keep their delays.
    fn insert_record(&mut self, pos: IVec3, record: region::ChunkRecord, light: InstallLight) {
        let Some(data) = record.blocks.clone() else { return };
        if let Some(names) = &record.unnamed {
            self.unnamed.insert(pos, names.clone());
        }
        self.install_chunk(pos, data.clone(), true, Some(record), None, light);
        self.load_fires(pos, &data);
    }

    /// Install a generated chunk whose generator-derived work is already
    /// done, with its region record's state if it has one (v1.0 Track 3b).
    fn insert_generated(
        &mut self,
        pos: IVec3,
        chunk: GeneratedChunk,
        record: Option<region::ChunkRecord>,
        light: InstallLight,
    ) {
        let GeneratedChunk { data, features, fluid_ticks, bubble_seeds, rolled, block_ticks } = chunk;
        self.fluids.bubbles.extend(bubble_seeds);
        // Installed first, so `wake_fluids` sees this chunk's lava.
        self.install_chunk(pos, data, false, record, Some((features, rolled)), light);
        for p in fluid_ticks {
            self.wake_fluids(p);
        }
        for p in block_ticks {
            self.schedule_redstone(p, 1, 0);
        }
    }

    /// Installs a chunk. A region record's state goes back into the world's
    /// tables once the chunk is in place (so its readers see its blocks) and
    /// before the chunk's block entities register (so saved state wins over
    /// what they would create). A generated chunk's structure features
    /// register after it too: one the record holds (a structure chest) is
    /// never rolled again, so it numbers no new explorer map and advances
    /// no loot sequence.
    fn install_chunk(
        &mut self,
        pos: IVec3,
        data: Arc<ChunkData>,
        modified: bool,
        record: Option<region::ChunkRecord>,
        generated: Option<GeneratedFeatures>,
        light: InstallLight,
    ) {
        self.structure_blocks.no_corners.remove(&pos);
        // Saved portal blocks from before the `axis` state get theirs.
        let mut data = if modified { self.axis_legacy_portals(pos, data) } else { data };
        // And tall dry grass from before v1.14 loses its upper half, as what
        // is generated does ([`GeneratedChunk::new`]).
        if modified && data.contains(biome_plants::TALL_DRY_GRASS_TOP) {
            Arc::make_mut(&mut data).replace(biome_plants::TALL_DRY_GRASS_TOP, Block::AIR);
        }
        // v1.0 final F7: walls from `chunks.bin` (saved before region
        // storage) take Java's post now (`wall_states`).
        let data = if modified && record.is_none() && self.regions.is_some() && !self.remote {
            let mut pending = Vec::new();
            let data = self.migrate_legacy_wall_posts(pos, data, &mut pending);
            self.legacy_walls.extend(pending);
            data
        } else {
            data
        };
        let row = (pos.y - self.generator.dimension.chunk_rows().start) as usize;
        let known = if let InstallLight::Later(Some(light)) = light { light.heights(row, &data) } else { None };
        let heights = known.copied().unwrap_or_else(|| mesh::chunk_heights(&data, pos.y * CHUNK_SIZE_I));
        let workers = &self.workers;
        let col = self.columns.entry(column_of(pos)).or_insert_with(|| {
            workers.submit(Job::Foliage(column_of(pos)));
            Column {
                heights: Arc::new([NO_HEIGHT; CHUNK_SIZE * CHUNK_SIZE]),
                weather: Default::default(),
                loaded: 0,
                tints: None,
                snow: None,
                biome_heights: None,
                sky_lit: false,
            }
        });
        col.loaded += 1;
        self.columns_changed = next_revision();
        // Without a sky (the Nether) every cell counts as open: the
        // dimension's dim, even light is daylight at a fixed low level.
        if self.generator.dimension.has_skylight() {
            for (h, new) in Arc::make_mut(&mut col.heights).iter_mut().zip(heights) {
                *h = (*h).max(new);
            }
        }
        self.chunks.insert(
            pos,
            ChunkSlot {
                data: data.clone(),
                modified,
                version: 0,
                meshed_version: None,
                upload_index: usize::MAX,
                active_mesh: 0,
                block_light: None,
                light_readers: 0,
                sky_light: None,
                ticking: Default::default(),
                // Blocks that came from `chunks.bin` (not a record) are
                // written to one at the next save.
                unsaved: modified && record.is_none(),
                record: if record.is_some() { RecordStatus::Present } else { RecordStatus::Missing },
            },
        );
        if let Some(record) = record {
            self.restore_record(pos, record);
        }
        if let Some((features, mut rolled)) = generated {
            // A pack reload can change a table while the chunk is in flight.
            rolled.retain(|(_, chest)| chest.is_current());
            self.register_features(&data, features, rolled);
            self.register_return_gateways(pos, &data);
        }
        self.register_village_life(pos, &data);
        self.register_end_city_entities(pos);
        self.register_banners(pos, &data);
        self.register_book_lecterns(pos, &data);
        self.register_shulker_boxes(pos, &data);
        self.register_campfires(pos, &data);
        // v1.14 Track 1: barrels saved open.
        self.register_open_barrels(pos, &data);
        self.register_beehives(pos, &data, modified);
        self.register_creaking_hearts(pos, &data);
        self.register_potent_sulfur(pos, &data);
        self.register_sculk(pos, &data);
        if matches!(light, InstallLight::Now) {
            self.load_block_light(pos);
            self.light_sky_column(column_of(pos));
        }
        self.load_redstone_chunk(pos);
        self.register_archaeology_ticks(pos);
        self.entity_loads.insert(pos);
        if let Some(blocks) = self.stored_falling.remove(&pos) {
            self.falling.extend(blocks);
        }
        self.load_fluids(pos);
        self.seed_bubble_edges(pos);
        if self.in_mesh_range(pos) {
            self.dirty.insert(pos);
        }
        self.retry_legacy_wall_posts(pos);
    }

    /// Unload present chunks, retaining edited data and queuing removal of their outgoing light.
    /// Only graphical worlds emit a renderer removal message.
    fn remove_chunks(&mut self, chunks: &[IVec3]) {
        let gone = chunks.iter().map(|&pos| (pos, self.take_chunk(pos))).collect();
        // Together: the queues hold every loaded chunk's cells.
        self.unload_fluids(&gone);
    }

    /// [`World::remove_chunks`] of one chunk.
    #[cfg(test)]
    fn remove_chunk(&mut self, pos: IVec3) {
        self.remove_chunks(&[pos]);
    }

    /// Takes a chunk and all it owns but its queued fluid cells out of the
    /// world. Returns whether it was modified.
    fn take_chunk(&mut self, pos: IVec3) -> bool {
        self.unlight_sky_column(column_of(pos));
        self.unload_redstone_chunk(pos);
        // v1.12 Track 8: its moving blocks reload as Java's do.
        self.unload_moving_pistons(pos);
        self.unload_beehives(pos);
        self.creaking_active.retain(|p| chunk::chunk_of(IVec3::from_array(*p)) != pos);
        self.unload_sculk(pos);
        let slot = self.chunks.remove(&pos).unwrap();
        if self.gen_in_flight.contains(&pos) {
            self.overtaken.insert(pos);
        }
        // Cancel an undrained upload on unload. A reload in the same frame
        // will publish its own geometry after the renderer sees the removal.
        if slot.pending_upload(&self.mesh_uploads, pos) {
            self.mesh_uploads.swap_remove(slot.upload_index);
            if let Some((moved, _)) = self.mesh_uploads.get(slot.upload_index)
                && let Some(other) = self.chunks.get_mut(moved)
            {
                other.upload_index = slot.upload_index;
            }
        }
        self.entity_loads.remove(&pos);
        // A LAN replica's falling blocks come from the host's snapshots.
        if !self.remote {
            self.store_falling(pos);
        }
        self.village_pois.retain(|p, _| chunk_of(*p) != pos);
        self.village_homes.retain(|p, _| chunk_of(*p) != pos);
        self.village_residents.retain(|p, _| chunk_of(*p) != pos);
        self.mineshaft_carts.retain(|p, _| chunk_of(*p) != pos);
        self.camp_cushions.retain(|p, _| chunk_of(*p) != pos);
        self.end_city_entities.retain(|p, _| chunk_of(*p) != pos);
        self.banners.retain(|p, _| chunk_of(*p) != pos);
        self.book_lecterns.retain(|p| chunk_of(*p) != pos);
        self.forget_shulker_boxes(pos);
        self.forget_campfires(pos);
        self.unload_block_light(pos, slot.block_light.as_ref());
        self.unload_fires(pos);
        // With region storage the chunk's record already holds them.
        if slot.modified && !self.writes_records() {
            self.saved.insert(pos, slot.data);
        }
        if let Some(col) = self.columns.get_mut(&column_of(pos)) {
            col.loaded -= 1;
            col.weather = Default::default();
            if col.loaded <= 0 {
                self.columns.remove(&column_of(pos));
            }
        }
        self.dirty.remove(&pos);
        if self.meshes_enabled {
            self.mesh_removals.push(pos);
        }
        slot.modified
    }

    /// Poll terrain/mesh workers and stream chunks around the player without advancing game time.
    /// Resolve gameplay light before scheduling meshes; drain render messages separately.
    pub fn update(&mut self, player: DVec3) {
        self.update_players(player, &[]);
    }

    /// Other players seen in split-screen views: their surroundings load and
    /// mesh at the render distance too (applied on the next update).
    pub fn set_viewers(&mut self, viewers: &[DVec3]) {
        self.set_split_viewers(viewers, &[]);
    }

    /// `passive` spectators add no loading tickets, as for the main view.
    pub fn set_split_viewers(&mut self, viewers: &[DVec3], passive: &[DVec3]) {
        let centers = |points: &[DVec3]| {
            let mut centers: Vec<_> = points.iter().map(|p| chunk_of(p.floor().as_ivec3())).collect();
            centers.sort_unstable_by_key(|p| (p.x, p.y, p.z));
            centers.dedup();
            centers
        };
        let (views, passive) = (centers(viewers), centers(passive));
        if views != self.view_centers || passive != self.passive_views {
            self.view_centers = views;
            self.passive_views = passive;
            self.center = None;
        }
    }

    /// Share the in-flight budget among visible levels. Jobs already
    /// queued keep the result channel of the level that issued them.
    pub fn set_stream_shares(&mut self, levels: u32) {
        self.stream_shares = levels.max(1);
    }

    /// v1.10 Track 6 (PLY-03d): whether the host's view is a spectator's
    /// that `spectators_generate_chunks` keeps from loading chunks (Java's
    /// `ChunkMap.skipPlayer`, checked again on each `move`). Chunks already
    /// loaded stay while in range, as the client's cache keeps them.
    pub fn set_spectator_view(&mut self, skip: bool) {
        if self.spectator_view != skip {
            self.spectator_view = skip;
            self.center = None;
        }
    }

    pub fn update_players(&mut self, player: DVec3, agents: &[DVec3]) {
        self.set_simulation_players(std::iter::once(player).chain(agents.iter().copied()));
        self.update_viewed(player, agents);
    }

    /// Stream around the first eye and any split views without making
    /// that eye a host for simulation. The level tick registers players.
    pub fn update_viewed(&mut self, player: DVec3, agents: &[DVec3]) {
        self.set_player_centers(agents);
        let center = chunk_of(player.floor().as_ivec3());
        if self.center != Some(center) {
            self.recenter(center);
        }
        self.stream();
    }

    /// Collects finished jobs, starts the nearest missing chunks, settles
    /// light and queues meshes, for [`World::update_players`] and
    /// [`World::update_background`].
    fn stream(&mut self) {
        self.renew_at_once();
        // Collect finished work.
        for result in std::mem::take(&mut self.set_aside) {
            self.take_result(result);
        }
        while let Some(result) = self.workers.try_recv() {
            self.take_result(result);
        }
        let threads = self.worker_threads();
        let rows = self.column_chunks() as usize;
        let queued = self.column_queue.after_frame(self.gen_in_flight.len() / rows, threads, COLUMN_QUEUE) * rows;
        let cap = self.mesh_queue.after_frame(self.mesh_in_flight, threads, MESH_QUEUE);

        // Generate the nearest missing columns.
        while !self.remote && self.gen_in_flight.len() < queued && self.load_cursor < self.load_list.len() {
            let left = &self.load_list[self.load_cursor..];
            let column: Vec<IVec3> = left.iter().copied().take_while(|&p| column_of(p) == column_of(left[0])).collect();
            self.load_cursor += column.len();
            self.request_chunks(column);
        }
        self.column_queue.full = self.gen_in_flight.len() >= queued;

        // Light for what streaming installed: all of it, or with a per-frame
        // budget a slice of it, the rest resuming next frame. New mesh jobs
        // wait until it settles, so no mesh reads half-spread light.
        let now = std::time::Instant::now();
        let frame = self.streamed.replace(now).map_or(std::time::Duration::ZERO, |last| now - last);
        let settled = match self.stream_light_budget {
            Some(budget) => {
                let share = (frame / LIGHT_FRAME_SHARE / self.stream_shares).min(budget * LIGHT_BUDGET_STRETCH);
                self.update_block_light_within(budget.max(share))
            }
            None => {
                self.update_block_light();
                true
            }
        };

        if !settled {
            // Columns that arrive faster than their light settles would put
            // off every mesh, the nearest too. So the queue shrinks, or keeps
            // its size if the workers run out and `after_frame` doubles it.
            self.column_queue.size /= 2;
        }

        // Mesh the nearest ready chunks.
        if settled && !self.dirty.is_empty() && self.mesh_in_flight < cap {
            let mut candidates: Vec<(i32, IVec3)> = self.dirty.iter().map(|&p| (self.priority(p), p)).collect();
            candidates.sort_unstable_by_key(|&(k, _)| k);
            for (_, pos) in candidates {
                if self.mesh_in_flight >= cap {
                    break;
                }
                let Some(slot) = self.chunks.get(&pos) else {
                    self.dirty.remove(&pos);
                    continue;
                };
                if slot.active_mesh != 0 || !self.ready_to_mesh(pos) {
                    continue;
                }
                self.dirty.remove(&pos);
                if self.trivially_empty(pos) {
                    let slot = self.chunks.get_mut(&pos).unwrap();
                    slot.queue_mesh(&mut self.mesh_uploads, pos, MeshData::default());
                    continue;
                }
                let input = self.mesh_job_input(pos);
                let slot = self.chunks.get_mut(&pos).unwrap();
                self.mesh_stats.submitted += 1;
                let job = crate::workers::MeshJob { id: self.next_mesh_job, submitted: std::time::Instant::now() };
                self.next_mesh_job = self.next_mesh_job.wrapping_add(1).max(1);
                slot.active_mesh = job.id;
                self.mesh_in_flight += 1;
                self.workers.submit(Job::Mesh { pos, version: slot.version, job, input });
            }
        }
        self.mesh_queue.full = self.mesh_in_flight >= cap;
    }

    /// Has the workers make those of a column's `chunks` that are neither
    /// here nor on their way.
    fn request_chunks(&mut self, chunks: impl IntoIterator<Item = IVec3>) {
        let mut missing = Vec::new();
        for pos in chunks {
            if self.chunks.contains_key(&pos) || self.gen_in_flight.contains(&pos) {
                continue;
            }
            if let Some(data) = self.saved.remove(&pos) {
                self.insert_chunk(pos, data, true);
            } else {
                self.gen_in_flight.insert(pos);
                missing.push(pos);
            }
        }
        if !missing.is_empty() {
            // Java's `ChunkMap.scheduleChunkLoad`: the region records
            // first, then the generator for whatever they don't hold.
            self.workers.submit(Job::Generate(missing, self.regions.as_ref().map(|store| store.reader())));
        }
    }

    /// Puts a worker's finished job into the world.
    fn take_result(&mut self, result: JobResult) {
        match result {
            JobResult::Column(chunks, light) => self.install_column(chunks, light),
            JobResult::Foliage { pos, mut tints, snow, biome_heights } => {
                // v1.7 Track 5: with the cells `/fillbiome` set.
                self.patch_tints(pos, &mut tints);
                if let Some(col) = self.columns.get_mut(&pos) {
                    col.tints = Some(tints.into());
                    col.snow = Some(snow);
                    col.biome_heights = biome_heights;
                }
            }
            JobResult::Meshed { pos, version, job, waited, mesh } => {
                self.finish_mesh(pos, version, job, waited, mesh);
            }
        }
    }

    /// Synchronous and worker reads have identical save ownership rules.
    fn install_loaded_chunk(&mut self, chunk: LoadedChunk, light: InstallLight) {
        let LoadedChunk { pos, blocks, record } = chunk;
        let unread = record.is_err();
        match (blocks, record.ok().flatten()) {
            (Some(chunk), record) => self.insert_generated(pos, *chunk, record.map(|r| *r), light),
            (None, Some(record)) => self.insert_record(pos, *record, light),
            (None, None) => unreachable!("a missing record always generates blocks"),
        }
        if unread {
            self.chunks.get_mut(&pos).unwrap().record = RecordStatus::Unread;
        }
    }

    /// Installs the chunks a worker made of one column, with the light it
    /// found for them.
    fn install_column(&mut self, chunks: Vec<LoadedChunk>, light: Option<Box<column_light::ColumnLight>>) {
        let mut installed = Vec::with_capacity(chunks.len());
        for chunk in chunks {
            let pos = chunk.pos;
            self.gen_in_flight.remove(&pos);
            let overtaken = self.overtaken.remove(&pos);
            if !self.in_keep_range(pos) || self.chunks.contains_key(&pos) {
                continue;
            }
            if overtaken {
                self.load_chunk_now(pos);
                continue;
            }
            self.install_loaded_chunk(chunk, InstallLight::Later(light.as_deref()));
            installed.push(pos);
        }
        if let Some(&pos) = installed.first() {
            self.light_loaded_column(column_of(pos), &installed, light);
        }
    }

    fn finish_mesh(
        &mut self,
        pos: IVec3,
        version: u32,
        job: crate::workers::MeshJob,
        waited: std::time::Duration,
        mesh: MeshData,
    ) {
        self.mesh_in_flight -= 1;
        self.mesh_stats.max_queue = self.mesh_stats.max_queue.max(waited);
        self.mesh_stats.max_age = self.mesh_stats.max_age.max(job.submitted.elapsed());
        let in_range = self.in_mesh_range(pos);
        if let Some(slot) = self.chunks.get_mut(&pos)
            && slot.active_mesh == job.id
        {
            slot.active_mesh = 0;
            // A level moved into the background no longer uploads its meshes.
            if !self.background {
                if slot.version == version {
                    slot.queue_mesh(&mut self.mesh_uploads, pos, mesh);
                    return;
                }
                if slot.meshed_version != Some(slot.version) && in_range {
                    self.dirty.insert(pos);
                }
            }
        }
        self.mesh_stats.discarded += 1;
    }

    /// All player-modified chunks, loaded or not, for saving.
    pub fn modified_chunks(&self) -> Vec<(IVec3, Arc<ChunkData>)> {
        self.chunks
            .iter()
            .filter(|(_, s)| s.modified)
            .map(|(&p, s)| (p, s.data.clone()))
            .chain(self.saved.iter().map(|(&p, d)| (p, d.clone())))
            .collect()
    }

    /// DDA voxel traversal. Returns the first targetable block hit and the
    /// face normal it was entered through.
    pub fn raycast(&self, origin: DVec3, dir: DVec3, max_dist: f64) -> Option<(IVec3, IVec3)> {
        self.raycast_hit(origin, dir, max_dist).map(|h| (h.cell, h.normal))
    }

    /// Like [`World::raycast`], with the exact point where the ray meets
    /// the outline. A ray inside a shape starts at the hit point.
    pub fn raycast_hit(&self, origin: DVec3, dir: DVec3, max_dist: f64) -> Option<BlockHit> {
        self.raycast_by(origin, dir, max_dist, RaycastMode::Outline).map(|(h, _)| h)
    }

    /// `ScaffoldingBlock.getShape` is a full cube while holding scaffolding.
    pub fn raycast_scaffolding(&self, origin: DVec3, dir: DVec3, max_dist: f64) -> Option<BlockHit> {
        self.raycast_outline(origin, dir, max_dist, Some(scaffolding::SCAFFOLDING)).map(|(h, _)| h)
    }

    /// `LightBlock.getShape` has an outline only for a player holding light.
    pub fn raycast_light(&self, origin: DVec3, dir: DVec3, max_dist: f64) -> Option<BlockHit> {
        self.raycast_outline(origin, dir, max_dist, Some(Block::LIGHT)).map(|(h, _)| h)
    }

    /// Keep the outline intersection in the same units as entity rays. A
    /// round trip through world coordinates can turn an exact tie into a hit.
    pub(crate) fn raycast_outline(
        &self,
        origin: DVec3,
        dir: DVec3,
        max_dist: f64,
        full_outline: Option<Block>,
    ) -> Option<(BlockHit, f64)> {
        self.raycast_by(origin, dir, max_dist, RaycastMode::Player(full_outline))
    }

    /// Java 26.4.1 `LocalPlayer.pick` looks as far as the longer range.
    /// Even a block too far to use can hide a more distant entity.
    pub(crate) fn crosshair(
        &self,
        eye: DVec3,
        dir: DVec3,
        block: f64,
        entity: f64,
        full_outline: Option<Block>,
    ) -> Crosshair {
        let hit = self.raycast_outline(eye, dir, block.max(entity), full_outline);
        Crosshair {
            block: hit.filter(|&(_, t)| t <= block).map(|(h, _)| h),
            knot_cell: hit.filter(|&(_, t)| t <= entity).map(|(h, _)| h.cell),
            // Entity ray helpers accept their upper bound. Java requires
            // strictly nearer than both the block and the entity range.
            entity_reach: hit.map_or(entity, |(_, t)| t.min(entity)).next_down(),
        }
    }

    pub(crate) fn entity_pick_reach(&self, eye: DVec3, dir: DVec3, reach: f64) -> f64 {
        self.crosshair(eye, dir, reach, reach, None).entity_reach
    }

    /// The selection outline of the block at `p`: min and max corners
    /// relative to the cell (low blocks and shaped blocks are smaller).
    pub fn outline(&self, p: IVec3) -> ([f32; 3], [f32; 3]) {
        let mut min = glam::Vec3::splat(f32::INFINITY);
        let mut max = glam::Vec3::splat(f32::NEG_INFINITY);
        self.outline_parts(p, |a, b| {
            min = min.min(a);
            max = max.max(b);
        });
        (min.to_array(), max.to_array())
    }

    /// Visit the boxes of the selection shape without flattening a stair,
    /// connected pane or fence into one rectangular prism.
    pub fn outline_parts(&self, p: IVec3, mut visit: impl FnMut(glam::Vec3, glam::Vec3)) {
        use crate::physics::BlockSource;
        use glam::Vec3;
        let Some(b) = self.get_block(p) else { return visit(Vec3::ZERO, Vec3::ONE) };
        if b == frog_blocks::FROGSPAWN {
            return visit(Vec3::ZERO, Vec3::new(1.0, frog_blocks::HEIGHT as f32, 1.0));
        }
        // v1.0 gap track 6c: the outlines Java moves by the block's offset.
        let o = offset::outline_offset(b, p).as_vec3();
        if let Some((min, max)) = offset::bamboo_outline(b) {
            return visit(min.as_vec3() + o, max.as_vec3() + o);
        }
        // v1.2 Track 6: the wall torch's half-pixel box.
        if let Some((min, max)) = offset::wall_torch_outline(b) {
            return visit(min.as_vec3() + o, max.as_vec3() + o);
        }
        // v1.2 Track 6 (BLD-05a): an open shulker box's grown box.
        if shulker_box::owns(b.0) {
            let mut grown = None;
            self.shulker_lid_boxes(p.as_dvec3(), p.as_dvec3() + DVec3::ONE, &mut |at, a, c| {
                if at == p {
                    grown = Some((a - p.as_dvec3(), c - p.as_dvec3()));
                }
            });
            if let Some((a, c)) = grown {
                return visit(a.as_vec3(), c.as_vec3());
            }
        }
        let neighbour = |f: block::Facing| self.shape_neighbour(b, p + f.offset());
        let below = self.get_block(p - IVec3::Y).unwrap_or(Block::AIR);
        let above = shape::Above::read(b, |d| self.shape_neighbour(b, p + d));
        let boxes = shape::outline_with(b, neighbour, below, above);
        if boxes.as_slice().is_empty() {
            visit(Vec3::ZERO, Vec3::ONE);
        }
        for bx in boxes.as_slice() {
            let corner = |c: [u8; 3]| Vec3::from_array(c.map(f32::from)) / 16.0 + o;
            visit(corner(bx.min), corner(bx.max));
        }
        // R15d (AUT-02): a static head's outline takes in its long arm, 4
        // pixels into the base's cell (`PistonHeadBlock.SHAPES`).
        if let Some(redstone_blocks::Component::PistonHead { facing, .. }) = redstone_blocks::component(b) {
            let (a, c) = piston::head_arm_outside(facing);
            visit(a.as_vec3(), c.as_vec3());
        }
    }

    /// Like [`World::raycast`], but also stops at water and lava sources,
    /// including the water a waterlogged block holds (Java's
    /// `ClipContext.Fluid.SOURCE_ONLY`, for buckets and bottles).
    pub fn raycast_sources(&self, origin: DVec3, dir: DVec3, max_dist: f64) -> Option<(IVec3, IVec3)> {
        self.raycast_by(origin, dir, max_dist, RaycastMode::Sources).map(|(h, _)| (h.cell, h.normal))
    }

    /// v1.13 Track 6: [`Self::raycast_hit`], stopped by any fluid too
    /// (`ClipContext.Fluid.ANY`).
    pub fn raycast_fluids(&self, origin: DVec3, dir: DVec3, max_dist: f64) -> Option<BlockHit> {
        self.raycast_by(origin, dir, max_dist, RaycastMode::Fluids).map(|(h, _)| h)
    }

    /// DDA traversal stopping at the first accepted cell whose shape
    /// the ray meets. In fluid modes, a waterlogged cell is also met by its
    /// water's surface (`FlowingFluid.getShape`: a full cell under more
    /// water, else as high as a source).
    fn raycast_by(&self, origin: DVec3, dir: DVec3, max_dist: f64, mode: RaycastMode) -> Option<(BlockHit, f64)> {
        if !origin.is_finite() || !dir.is_finite() || !max_dist.is_finite() || max_dist < 0.0 || dir == DVec3::ZERO {
            return None;
        }
        let mut cell = origin.floor().as_ivec3();
        let axis_step = |v: f64| {
            if v > 0. {
                1
            } else if v < 0. {
                -1
            } else {
                0
            }
        };
        let step = IVec3::new(axis_step(dir.x), axis_step(dir.y), axis_step(dir.z));
        let inv = DVec3::new(
            if dir.x != 0.0 { 1.0 / dir.x.abs() } else { f64::INFINITY },
            if dir.y != 0.0 { 1.0 / dir.y.abs() } else { f64::INFINITY },
            if dir.z != 0.0 { 1.0 / dir.z.abs() } else { f64::INFINITY },
        );
        let frac = origin - origin.floor();
        let first = |f: f64, s: i32, inverse: f64| {
            // An axis-parallel ray on an integer plane must not produce 0*inf.
            if s == 0 { f64::INFINITY } else { (if s > 0 { 1.0 - f } else { f }) * inverse }
        };
        let mut t_max =
            DVec3::new(first(frac.x, step.x, inv.x), first(frac.y, step.y, inv.y), first(frac.z, step.z, inv.z));
        let mut normal = IVec3::ZERO;
        let mut t = 0.0;
        while t <= max_dist {
            if let Some(b) = self.get_block(cell)
                && mode.hits(b)
                && cell.y >= self.min_y()
            {
                let clip = |from| {
                    if matches!(mode, RaycastMode::Player(Some(held)) if b.base() == held) {
                        crate::physics::ray_aabb_face(from, dir, cell.as_dvec3(), cell.as_dvec3() + DVec3::ONE)
                    } else {
                        crate::physics::ray_shape(self, cell, from, dir)
                    }
                };
                let mut intersection = clip(origin);
                // VoxelShape.clip tests a point 0.001 along the segment.
                // An entity enclosing the eye wins over this inside hit.
                // A ray leaving the shape before the probe can hit a later
                // part of the same outline, or pass through to the next cell.
                let probe = max_dist * 0.001;
                if matches!(mode, RaycastMode::Player(_))
                    && let Some((hit, _)) = intersection
                    && hit <= probe
                {
                    match clip(origin + dir * probe) {
                        Some((0.0, _)) => intersection = Some((probe, crate::physics::inside_hit_face(dir))),
                        later if hit == 0.0 => intersection = later.map(|(t, face)| (probe + t, face)),
                        _ => {}
                    }
                }
                if matches!(mode, RaycastMode::Sources | RaycastMode::Fluids) && b.is_waterlogged() {
                    let full = self.get_block(cell + IVec3::Y).is_some_and(Block::holds_water);
                    let top = if full { 1.0 } else { 1.0 - Block::WATER.fluid_drop() as f64 / 16.0 };
                    let lo = cell.as_dvec3();
                    let water = crate::physics::ray_aabb_face(origin, dir, lo, lo + DVec3::new(1.0, top, 1.0));
                    intersection = match (intersection, water) {
                        (Some(a), Some(w)) => Some(if w.0 < a.0 { w } else { a }),
                        (a, w) => a.or(w),
                    };
                }
                if let Some((hit, face)) = intersection
                    && hit <= max_dist
                {
                    let normal = if face == IVec3::ZERO { normal } else { face };
                    return Some((BlockHit { cell, normal, point: origin + dir * hit }, hit));
                }
            }
            if t_max.x < t_max.y && t_max.x < t_max.z {
                cell.x += step.x;
                t = t_max.x;
                t_max.x += inv.x;
                normal = IVec3::new(-step.x, 0, 0);
            } else if t_max.y < t_max.z {
                cell.y += step.y;
                t = t_max.y;
                t_max.y += inv.y;
                normal = IVec3::new(0, -step.y, 0);
            } else {
                cell.z += step.z;
                t = t_max.z;
                t_max.z += inv.z;
                normal = IVec3::new(0, 0, -step.z);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::{MoveInput, Player};
    use std::time::{Duration, Instant};

    #[test]
    fn a_capture_waits_for_loaded_neighbours_but_a_spectator_cannot_request_new_ones() {
        let mut w = World::new(Arc::new(Generator::new(7)), Default::default(), 2);
        let home = IVec3::new(0, 2, 0);
        w.set_spectator_view(true);
        w.load_test_column(IVec2::ZERO, 64);
        w.update_block_light();
        assert!(!w.view_streamed());
        w.recenter(home);
        assert!(w.chunks_awaiting_mesh() > 0);
        assert!(w.view_meshed(), "no ticket for the neighbouring columns");
        for x in -1..=1 {
            for z in -1..=1 {
                if (x, z) != (0, 0) {
                    w.load_test_column(IVec2::new(x, z), 64);
                }
            }
        }
        w.update_block_light();
        assert!(w.view_streamed());
        assert!(!w.view_meshed(), "the centre can now be meshed");
        w.set_background(true);
        w.set_background(false);
        assert!(!w.view_streamed(), "no stream since the view reopened");
    }

    #[test]
    fn a_passive_split_eye_draws_loaded_chunks_without_extending_the_load_list() {
        let mut w = World::new(Arc::new(Generator::new(7)), Default::default(), 2);
        let home = IVec3::new(0, 2, 0);
        let corner = IVec3::new(4, 2, 4);
        let at = |c: IVec3| c.as_dvec3() * f64::from(CHUNK_SIZE_I);
        w.recenter(home);
        let before = w.load_list.clone();
        w.set_split_viewers(&[], &[at(corner)]);
        w.recenter(home);
        assert!(w.in_mesh_range(corner) && w.in_keep_range(corner));
        assert!(!w.load_list.contains(&corner));
        assert_eq!(w.load_list.len(), before.len());
        assert!(w.load_list.iter().all(|p| before.contains(p)));
        w.set_spectator_view(true);
        w.recenter(home);
        assert!(w.load_list.is_empty());
        w.set_split_viewers(&[at(corner)], &[]);
        w.recenter(home);
        assert!(w.load_list.contains(&corner) && !w.load_list.contains(&home));
    }

    #[test]
    fn a_viewed_level_keeps_only_the_landing_areas_after_a_long_trip() {
        let mut w = World::new(Arc::new(Generator::new(7)), Default::default(), 2);
        let home = IVec3::new(0, 2, 0);
        // Squaring a difference of 65,536 chunks used to wrap to zero.
        let far = home + IVec3::X * 65_536;
        let at = far.as_dvec3() * f64::from(CHUNK_SIZE_I);
        w.set_player_centers(&[at]);
        w.recenter(home);
        assert!(w.in_keep_range(far));
        assert!(!w.in_mesh_range(far));
        assert!(w.priority(far) > w.priority(home));
        w.set_viewers(&[at]);
        w.recenter(home);
        assert!(w.in_mesh_range(home) && w.in_mesh_range(far));
        w.set_viewers(&[]);
        w.recenter(far);
        assert!(!w.in_keep_range(home));
    }

    #[test]
    fn a_viewed_level_streams_without_registering_a_host_and_remeshes_on_reopen() {
        let generator = Arc::new(Generator::with_generation(7, terrain::Dimension::Overworld, terrain::Generation::V1));
        let mut w = World::new(generator, Default::default(), 2);
        let all = w.worker_threads();
        let pos = DVec3::new(512.5, 80., 512.5);
        let center = chunk_of(pos.floor().as_ivec3());
        w.set_simulation_players_with_host(None, [pos], [false, false]);
        w.set_background(true);
        for _ in 0..2 {
            w.set_background(false);
            assert!(w.take_mesh_reset());
            assert!(!w.take_mesh_reset());
            w.set_stream_shares(2);
            assert_eq!(w.worker_threads(), all.div_ceil(2));
            let deadline = Instant::now() + Duration::from_secs(40);
            let mut uploaded = false;
            loop {
                w.update_viewed(pos, &[pos]);
                for (p, mesh) in w.drain_mesh_updates() {
                    uploaded |= p == center && mesh.is_some();
                }
                if w.pending_jobs() == 0 && w.dirty.is_empty() {
                    break;
                }
                assert!(Instant::now() < deadline, "viewed level never settled");
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(uploaded && w.simulation_host_away && w.simulation_host.is_none());
            assert!(!w.is_loaded(IVec3::new(0, 80, 0)));
            w.set_background(false);
            assert!(!w.take_mesh_reset(), "a continuous view retains its terrain");
            w.set_background(true);
            w.update_background();
            assert_eq!(w.worker_threads(), all);
            assert!(!w.has_mesh_updates());
        }
    }

    /// Streams the world around `at` until all jobs are done. Generation 1
    /// terrain: generation 2's springs pour while these scenes run.
    fn settled_world(at: DVec3) -> World {
        let generator = Arc::new(Generator::with_generation(7, terrain::Dimension::Overworld, terrain::Generation::V1));
        let mut world = World::new(generator, Default::default(), 3);
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            world.update(at);
            world.mesh_uploads.clear();
            if world.loaded_chunks() > 0 && world.pending_jobs() == 0 && world.dirty.is_empty() {
                return world;
            }
            assert!(Instant::now() < deadline, "world never settled");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Streams generation 1 terrain around the origin at render distance 2,
    /// with `budget` as the streaming light budget, until every job is done
    /// and light has settled.
    fn streamed(budget: Option<Duration>) -> World {
        let generator = Arc::new(Generator::with_generation(7, terrain::Dimension::Overworld, terrain::Generation::V1));
        let mut world = World::new(generator, Default::default(), 2);
        world.set_stream_light_budget(budget);
        let at = DVec3::new(0.5, 80.0, 0.5);
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            world.update(at);
            world.mesh_uploads.clear();
            if world.loaded_chunks() > 0 && world.pending_jobs() == 0 && world.dirty.is_empty() && world.light_settled()
            {
                return world;
            }
            assert!(Instant::now() < deadline, "world never settled");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// The spawner's quick surface check agrees with the scan, in loaded
    /// and unloaded columns and after a column is dug out to the void.
    #[test]
    fn has_world_surface_agrees_with_the_surface_scan() {
        let mut world = settled_world(DVec3::new(0.5, 80.0, 0.5));
        let check = |world: &World| {
            let mut loaded = 0;
            for x in (-200..200).step_by(5) {
                for z in (-200..200).step_by(7) {
                    assert_eq!(world.has_world_surface(x, z), world.world_surface_height(x, z).is_some(), "{x} {z}");
                    loaded += usize::from(world.column_loaded(x, z));
                }
            }
            assert!(loaded > 0 && loaded < 80 * 58, "both loaded and unloaded columns");
        };
        check(&world);
        let min = world.generator.dimension.min_y();
        for y in min..world.generator.dimension.max_y() {
            world.set_block(IVec3::new(3, y, 4), Block::AIR);
        }
        assert!(!world.has_world_surface(3, 4));
        assert_eq!(world.world_surface_height(3, 4), None);
        world.set_block(IVec3::new(3, min + 10, 4), Block::GLASS);
        assert!(world.has_world_surface(3, 4));
        check(&world);
    }

    #[test]
    fn a_streaming_light_budget_settles_to_the_same_light() {
        let full = streamed(None);
        // The smallest budget: each call does only the minimum light work.
        let budgeted = streamed(Some(Duration::ZERO));
        assert_eq!(full.loaded_chunks(), budgeted.loaded_chunks());
        let mut lit = 0;
        for x in (-60..60).step_by(3) {
            for z in (-60..60).step_by(3) {
                for y in (40..140).step_by(2) {
                    let p = IVec3::new(x, y, z);
                    assert_eq!(full.block_light(p), budgeted.block_light(p), "block light at {p}");
                    assert_eq!(full.sky_light(p), budgeted.sky_light(p), "sky light at {p}");
                    lit += usize::from(full.sky_light(p).is_some_and(|l| l > 0 && l < 15));
                }
            }
        }
        assert!(lit > 0, "the samples include partly lit cells");
    }

    #[test]
    fn installing_a_chunk_wakes_fluid_beside_geode_cracks() {
        let generator = Arc::new(Generator::new(5));
        let mut wet = None;
        'find: for cz in -12..12 {
            for cx in -12..12 {
                for g in generator.geodes.source(&generator, IVec2::new(cx, cz)).iter() {
                    if let Some(&p) = g.fluid_ticks.first() {
                        wet = Some(p);
                        break 'find;
                    }
                }
            }
        }
        let p = wet.expect("a geode cracked open beside fluid");
        let cpos = chunk_of(p);
        let mut world = World::new_headless(generator.clone(), Default::default(), 4);
        assert_eq!(world.active_fluids(), 0);
        world.insert_chunk(cpos, Arc::new(generator.generate(cpos)), false);
        assert!(world.active_fluids() > 0, "the cracked geode's fluid is scheduled to tick");
    }

    #[test]
    fn generated_jungle_fluids_settle_after_neighbor_updates() {
        let pos = DVec3::new(1882.0, 99.0, 682.0);
        // Generation 1's jungle: generation 2's lava springs keep flowing past this test's 1200 ticks.
        let generator =
            Generator::with_generation(1, super::terrain::Dimension::Overworld, super::terrain::Generation::V1);
        let mut world = World::new_headless(Arc::new(generator), Default::default(), 4);
        let end = Instant::now() + Duration::from_secs(30);
        while world.loaded_chunks() == 0 || world.pending_jobs() > 0 {
            world.update(pos);
            world.mesh_uploads.clear();
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(1));
        }
        for _ in 0..1200 {
            crate::simulation::tick_world_rules(&mut world, pos, false, 0);
        }
        assert_eq!(world.active_fluids(), 0, "jungle fluids stay active: {}", world.active_fluids());
        assert!(world.falling.is_empty());
    }

    #[test]
    fn the_dead_dragon_opens_the_exit_portal_and_leaves_an_egg_that_jumps() {
        let generator = Arc::new(Generator::for_dimension(3, super::terrain::Dimension::End));
        let origin = generator.end().unwrap().podium();
        let mut world = World::new_headless(generator, Default::default(), 2);
        let deadline = Instant::now() + Duration::from_secs(20);
        while !(-1..=1).all(|c| (-1..=1).all(|d| world.column_loaded(c * 16, d * 16))) {
            world.update(origin.as_dvec3());
            assert!(Instant::now() < deadline, "End never loaded");
            std::thread::sleep(Duration::from_millis(1));
        }
        // Generated shut: bedrock rim and pillar, nothing in the bowl.
        assert_eq!(world.get_block(origin + IVec3::new(3, 0, 0)), Some(Block::BEDROCK));
        assert_eq!(world.get_block(origin + IVec3::new(1, 0, 1)), Some(Block::AIR));
        assert_eq!(world.get_block(origin + IVec3::Y * 3), Some(Block::BEDROCK));
        world.open_exit_portal(true);
        let portal = (-2..=2)
            .flat_map(|z| (-2..=2).map(move |x| IVec3::new(x, 0, z)))
            .filter(|&d| world.get_block(origin + d) == Some(Block::END_PORTAL))
            .count();
        // Java's 5x5 disc less its corners and the pillar.
        assert_eq!(portal, 20);
        let egg = origin + IVec3::Y * 4;
        assert_eq!(world.get_block(egg), Some(Block::DRAGON_EGG));
        let to = world.teleport_egg(egg).expect("the egg should find room");
        assert_eq!(world.get_block(egg), Some(Block::AIR));
        assert!((to - egg).abs().max_element() <= 15);
        assert!((to.y - egg.y).abs() <= 7);
        assert!(
            world.get_block(to - IVec3::Y).is_some_and(|b| b != Block::AIR),
            "Java 26.3 rejects unsupported destinations"
        );
        assert!(world.contains_y(to.y));
    }

    fn surface_y(world: &World, x: i32, z: i32) -> i32 {
        (world.min_y()..world.max_y())
            .rev()
            .find(|&y| world.get_block(IVec3::new(x, y, z)).unwrap().is_solid())
            .unwrap()
    }

    #[test]
    fn fortress_chunks_register_loot_chests_and_blaze_spawners() {
        use super::fortress::{Fortresses, Kind};
        let layouts = Fortresses::new(1);
        let generator = Arc::new(Generator::for_dimension(1, super::terrain::Dimension::Nether));
        let mut found = (None, None);
        // The first fortress with both a chest turn and a throne.
        for fortress in (-4..=4).flat_map(|z| (-4..=4).map(move |x| IVec2::new(x, z))).filter_map(|r| layouts.get(r)) {
            found = (None, None);
            for piece in &fortress.pieces {
                let chunk = chunk_of(piece.bounds.min);
                for (p, f) in generator.structure_features(chunk) {
                    match f {
                        super::fortress::Feature::Chest(_) if found.0.is_none() => found.0 = Some(p),
                        super::fortress::Feature::Spawner(_) if piece.kind == Kind::Throne => found.1 = Some(p),
                        _ => {}
                    }
                }
            }
            if found.0.is_some() && found.1.is_some() {
                break;
            }
        }
        let (chest, cage) = (found.0.expect("a loot chest"), found.1.expect("a throne"));
        for (at, check) in [(chest, 0), (cage, 1)] {
            let mut world = World::new_headless(generator.clone(), Default::default(), 1);
            let deadline = Instant::now() + Duration::from_secs(20);
            while world.get_block(at).is_none() || world.pending_jobs() > 0 {
                world.update(at.as_dvec3());
                assert!(Instant::now() < deadline, "fortress never loaded");
                std::thread::sleep(Duration::from_millis(1));
            }
            if check == 0 {
                assert!(super::chest::is_chest(world.get_block(at).unwrap()));
                let filled = world.chest(at).unwrap().slots.iter().flatten().count();
                assert!((1..=super::chest::SLOTS).contains(&filled), "{filled} stacks after Java splitting");
                // A looted chest stays empty when its chunk generates again.
                world.chest_mut(at).unwrap().slots = [None; super::chest::SLOTS];
                let data = world.chunks[&chunk_of(at)].data.clone();
                world.register_structure_features(chunk_of(at), &data);
                assert!(world.chest(at).unwrap().slots.iter().all(Option::is_none));
            } else {
                assert_eq!(world.get_block(at), Some(Block::SPAWNER));
                assert_eq!(world.spawner(at), Some(crate::entity::MobKind::Blaze));
            }
        }
    }

    #[test]
    fn spawners_require_loaded_cage_blocks() {
        let mut world = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        let cage = IVec3::new(1, 160, 1);
        let stale = IVec3::new(2, 160, 1);
        world.load_spawners("1,160,1=blaze|2,160,1=zombie|40,160,1=blaze");
        assert!(world.spawners().is_empty(), "saved cages in unloaded chunks stay inactive");
        world.insert_chunk(chunk_of(cage), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        world.set_block(cage, Block::SPAWNER);
        assert_eq!(world.spawner(cage), Some(crate::entity::MobKind::Blaze), "saved kind survives loading");
        assert_eq!(world.spawners(), vec![(cage, crate::entity::MobKind::Blaze)]);
        world.set_block(stale, Block::STONE);
        assert_eq!(world.spawners(), vec![(cage, crate::entity::MobKind::Blaze)], "stale entries stay inactive");
        world.set_block(cage, Block::AIR);
        assert!(world.spawners().is_empty(), "breaking a cage stops spawning");
    }

    #[test]
    fn unloaded_agents_preserve_survival_inventory_and_timed_commands() {
        use crate::agent::{Agent, Command};
        use crate::entity::Entities;
        use crate::item::Item;
        use crate::simulation::survival::{Env, Hunger};

        let mut world = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        let pos = DVec3::new(1.5, 160.0, 1.5);
        let mut agent = Agent::new(pos);
        let mut entities = Entities::new(7);
        agent.inventory.add(Item::DIAMOND, 3);
        agent.vitals.tick(0.5, &Env { in_fire: true, ..Default::default() }, false);
        agent.vitals.health = 1.0;
        agent.vitals.hunger = Hunger::restore(0.0, 0.0, 0.0);
        agent.execute(Command::parse("wait 20").unwrap(), &mut world, &mut entities, &[]).unwrap();
        for feet_loaded in [false, true] {
            if feet_loaded {
                world.insert_chunk(IVec3::new(0, 5, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
            }
            assert_eq!(world.is_loaded(pos.floor().as_ivec3()), feet_loaded);
            assert!(!world.is_loaded(pos.floor().as_ivec3() - IVec3::Y));
            agent.previous_pos = pos - DVec3::X;
            for _ in 0..25 {
                agent.tick(&mut world, &mut entities);
            }
            assert_eq!(agent.previous_pos, pos);
            assert_eq!(agent.player.pos, pos);
            assert_eq!(agent.remaining, 20);
            assert_eq!(agent.vitals.health, 1.0);
            assert_eq!(agent.inventory.get(0).unwrap().count, 3);
            assert!(agent.vitals.burning());
            assert!(entities.items.is_empty());
        }
        world.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::STONE)), false);
        agent.tick(&mut world, &mut entities);
        assert_eq!(agent.remaining, 19, "loaded agents resume timed input");
        for _ in 0..25 {
            agent.tick(&mut world, &mut entities);
        }
        assert!(agent.vitals.is_dead(), "loaded agents resume survival damage");
        assert!(agent.inventory.get(0).is_none());
        assert_eq!(entities.items.iter().map(|i| i.stack.count as u32).sum::<u32>(), 3);
    }

    #[test]
    fn edits_raycast_and_physics() {
        let spawn = Generator::new(7).find_spawn();
        let world_pos = spawn.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        let mut world = settled_world(world_pos);
        let (x, z) = (spawn.x, spawn.z);
        let ground = surface_y(&world, x, z);
        world.set_block(IVec3::new(x, ground + 1, z), Block::AIR); // any tall grass

        // Looking straight down from above hits the surface block.
        let eye = DVec3::new(x as f64 + 0.5, ground as f64 + 4.5, z as f64 + 0.5);
        let (hit, normal) = world.raycast(eye, DVec3::NEG_Y, 10.0).expect("ray should hit ground");
        assert_eq!(hit, IVec3::new(x, ground, z));
        assert_eq!(normal, IVec3::Y);

        // Placing a block on top is visible to both reads and the raycast.
        assert!(world.set_block(hit + normal, Block::GLOWSTONE));
        assert_eq!(world.get_block(hit + normal), Some(Block::GLOWSTONE));
        assert_eq!(world.raycast(eye, DVec3::NEG_Y, 10.0).unwrap().0, hit + normal);
        assert!(!world.mesh_uploads.is_empty(), "edit should remesh synchronously");
        assert!(world.modified_chunks().iter().any(|(p, _)| *p == chunk_of(hit)));

        // The heightmap follows the edit up and back down.
        let col = column_of(chunk_of(hit));
        let i = ((x & 31) + (z & 31) * 32) as usize;
        assert_eq!(world.columns[&col].heights[i] as i32, ground + 1);
        world.set_block(hit + normal, Block::AIR);
        assert_eq!(world.columns[&col].heights[i] as i32, surface_y(&world, x, z));

        // A player dropped from above lands on the ground and stays there.
        let mut player = Player::new(DVec3::new(x as f64 + 0.5, ground as f64 + 6.0, z as f64 + 0.5));
        for _ in 0..240 {
            player.tick(MoveInput::default(), &world);
        }
        let top = surface_y(&world, x, z) as f64 + 1.0;
        assert!(player.on_ground, "player should land");
        assert!((player.pos.y - top).abs() < 0.01, "feet at {} vs ground {top}", player.pos.y);

        // Walking into a wall stops at the wall, on a floor built for it.
        for dx in -4..=4 {
            for dz in -2..=2 {
                world.set_block(IVec3::new(x + dx, top as i32 - 1, z + dz), Block::STONE);
                for dy in 0..5 {
                    world.set_block(IVec3::new(x + dx, top as i32 + dy, z + dz), Block::AIR);
                }
            }
        }
        let wall_x = x + 2;
        for y in 0..3 {
            world.set_block(IVec3::new(wall_x, top as i32 + y, z), Block::STONE);
        }
        let walk = MoveInput { forward: 1.0, ..Default::default() };
        player.yaw = 0.0; // facing +X
        for _ in 0..120 {
            player.tick(walk, &world);
        }
        assert!(player.pos.x <= wall_x as f64 - 0.3 + 1e-3, "walked through wall: x={}", player.pos.x);
        assert!(player.pos.x > wall_x as f64 - 0.4);

        // On a pillar, sneaking stops at the edge; walking falls off.
        let pillar = IVec3::new(x, top as i32 + 3, z);
        world.set_block(pillar, Block::STONE);
        for (sneak, stays) in [(true, true), (false, false)] {
            let mut player = Player::new(pillar.as_dvec3() + DVec3::new(0.5, 1.0, 0.5));
            player.yaw = 0.7; // diagonal, toward +X +Z
            let input = MoveInput { forward: 1.0, descend: sneak, ..Default::default() };
            for _ in 0..120 {
                player.tick(input, &world);
            }
            let on_pillar = (player.pos.y - (pillar.y as f64 + 1.0)).abs() < 0.01;
            assert_eq!(on_pillar, stays, "sneak {sneak}: {}", player.pos);
            if sneak {
                // Leaning out over the edge, but no further than the box allows.
                assert!(player.pos.x > pillar.x as f64 + 1.0 && player.pos.x < pillar.x as f64 + 1.3 + 1e-6);
                assert!(player.eye().y < player.pos.y + crate::entity::model::PlayerPose::STANDING_EYE - 0.2);
            }
        }
    }

    #[test]
    fn plants_are_targeted_pop_off_and_wash_away() {
        let mut world = settled_world(DVec3::new(0.0, 200.0, 0.0));
        let y = 200;
        for x in -4..=4 {
            for z in -4..=4 {
                world.edit(IVec3::new(x, y, z), Block::DIRT, false);
            }
        }
        let flower = IVec3::new(0, y + 1, 0);
        assert!(world.set_block(flower, Block::POPPY));
        // The crosshair selects the flower, not the dirt under it (v1.0
        // gap track 6c: its outline moved by Java's offset for the column).
        let o = offset::offset(Block::POPPY, 0, 0);
        let eye = DVec3::new(0.5 + o.x, y as f64 + 4.5, 0.5 + o.z);
        assert_eq!(world.raycast(eye, DVec3::NEG_Y, 10.0).unwrap().0, flower);

        // Removing the dirt pops the flower off as an item.
        world.set_block(flower - IVec3::Y, Block::AIR);
        assert_eq!(world.get_block(flower), Some(Block::AIR));
        let dropped = |world: &mut World| std::mem::take(&mut world.drops).into_iter().map(|(_, s)| s.item).collect();
        let poppy: Vec<crate::item::Item> = dropped(&mut world);
        assert_eq!(poppy, [Block::POPPY.into()]);
        // v1.9 Track 6: `destroyBlock`'s level event 2001 plays its break.
        assert_eq!(world.take_break_sounds(), [(flower, Block::POPPY)]);

        // Water flowing past a torch washes it away (refill the hole first,
        // or the water would head for that drop instead).
        world.set_block(flower - IVec3::Y, Block::DIRT);
        let torch = IVec3::new(3, y + 1, 0);
        world.set_block(torch, Block::TORCH);
        world.set_block(IVec3::new(2, y + 1, 0), Block::WATER);
        for _ in 0..20 {
            world.tick_fluids(0.25);
        }
        assert!(world.get_block(torch).unwrap().is_water());
        let torch: Vec<crate::item::Item> = dropped(&mut world);
        assert_eq!(torch, [Block::TORCH.into()], "washed away as an item");
        // Java 26.4's `spreadTo` destroys it: break effects and `block_destroy`.
        assert_eq!(world.take_break_sounds(), [(IVec3::new(3, y + 1, 0), Block::TORCH)]);

        // v1.9 Track 6: lava destroys a torch the same way (26.3 dropped
        // nothing), fizzing first.
        // A platform of its own, wide enough to hold lava's three blocks.
        for x in -5..=5 {
            for z in 15..=25 {
                world.edit(IVec3::new(x, y, z), Block::DIRT, false);
            }
        }
        drop(world.take_cue_sounds());
        let torch = IVec3::new(0, y + 1, 21);
        world.set_block(torch, Block::TORCH);
        world.set_block(IVec3::new(0, y + 1, 20), Block::LAVA);
        for _ in 0..80 {
            world.tick_fluids(0.25);
        }
        assert_eq!(world.get_block(torch).and_then(Block::fluid), Some(block::Fluid::Lava));
        let burnt: Vec<crate::item::Item> = dropped(&mut world);
        assert_eq!(burnt, [Block::TORCH.into()], "lava's destroyBlock drops it too");
        assert_eq!(world.take_break_sounds(), [(torch, Block::TORCH)]);
        assert!(world.take_cue_sounds().iter().any(|&(_, cue)| cue == crate::event_cues::Cue::LavaExtinguish));
    }

    #[test]
    fn water_spreads_seven_blocks_and_dries_up() {
        let mut world = settled_world(DVec3::new(0.0, 200.0, 0.0));
        // A 21x21 stone platform high in the sky.
        let y = 200;
        for x in -10..=10 {
            for z in -10..=10 {
                world.edit(IVec3::new(x, y, z), Block::STONE, false);
            }
        }
        let tick = |world: &mut World, n: usize| {
            for _ in 0..n {
                world.tick_fluids(0.25);
            }
        };
        let at = |world: &World, x: i32, z: i32| world.get_block(IVec3::new(x, y + 1, z)).unwrap();

        world.set_block(IVec3::new(0, y + 1, 0), Block::WATER);
        tick(&mut world, 30);
        assert_eq!(at(&world, 0, 0), Block::WATER);
        assert_eq!(at(&world, 1, 0).water_level(), Some(1));
        assert_eq!(at(&world, 7, 0).water_level(), Some(7));
        assert_eq!(at(&world, 3, 4).water_level(), Some(7), "spreads in a diamond");
        assert_eq!(at(&world, 8, 0), Block::AIR);
        assert_eq!(world.active_fluids(), 0, "flow should settle");

        // Water pours off the platform edge once it reaches it.
        world.set_block(IVec3::new(9, y + 1, 0), Block::WATER);
        tick(&mut world, 12);
        assert!(world.get_block(IVec3::new(11, y, 0)).unwrap().is_water(), "should pour over the edge");
        assert!(world.get_block(IVec3::new(11, y - 5, 0)).unwrap().is_water(), "and fall");

        // Removing both sources dries everything up.
        world.set_block(IVec3::new(0, y + 1, 0), Block::AIR);
        world.set_block(IVec3::new(9, y + 1, 0), Block::AIR);
        tick(&mut world, 60);
        for x in -10..=10 {
            for z in -10..=10 {
                assert_eq!(at(&world, x, z), Block::AIR, "water left at {x},{z}");
            }
        }
        assert!(!world.get_block(IVec3::new(11, y - 5, 0)).unwrap().is_water());

        // Two adjacent sources fill a 1x3 trench's middle into a new source.
        for x in 0..3 {
            world.edit(IVec3::new(x, y + 1, 5), Block::AIR, false);
            world.edit(IVec3::new(x, y + 1, 4), Block::STONE, false);
            world.edit(IVec3::new(x, y + 1, 6), Block::STONE, false);
        }
        world.set_block(IVec3::new(0, y + 1, 5), Block::WATER);
        world.set_block(IVec3::new(2, y + 1, 5), Block::WATER);
        tick(&mut world, 10);
        assert_eq!(at(&world, 1, 5), Block::WATER, "infinite source");
    }

    #[test]
    fn lava_spreads_slowly_and_hardens_against_water() {
        let mut world = settled_world(DVec3::new(0.0, 200.0, 0.0));
        let y = 200;
        for x in -10..=10 {
            for z in -10..=10 {
                world.edit(IVec3::new(x, y, z), Block::STONE, false);
            }
        }
        let tick = |world: &mut World, n: usize| {
            for _ in 0..n {
                world.tick_fluids(0.25);
            }
        };
        let at = |world: &World, x: i32, z: i32| world.get_block(IVec3::new(x, y + 1, z)).unwrap();

        // Lava moves once per six water ticks and stops after three blocks.
        world.set_block(IVec3::new(0, y + 1, 0), Block::LAVA);
        tick(&mut world, 5);
        assert_eq!(at(&world, 1, 0), Block::AIR, "lava is slow");
        tick(&mut world, 60);
        assert_eq!(at(&world, 1, 0), Block::flowing_lava(2));
        assert_eq!(at(&world, 3, 0), Block::flowing_lava(6));
        assert_eq!(at(&world, 4, 0), Block::AIR);

        // Water reaching flowing lava turns it to cobblestone, and the
        // source it touches to obsidian.
        world.set_block(IVec3::new(-1, y + 1, 0), Block::WATER);
        world.set_block(IVec3::new(4, y + 1, 0), Block::WATER);
        tick(&mut world, 12);
        assert_eq!(at(&world, 0, 0), Block::OBSIDIAN);
        assert_eq!(at(&world, 3, 0), Block::COBBLESTONE);

        // Lava pouring onto water turns the water to stone.
        for x in 5..=7 {
            world.edit(IVec3::new(x, y + 1, 8), Block::STONE, false);
        }
        world.set_block(IVec3::new(6, y + 2, 8), Block::WATER);
        world.set_block(IVec3::new(6, y + 3, 8), Block::LAVA);
        tick(&mut world, 12);
        assert_eq!(world.get_block(IVec3::new(6, y + 2, 8)), Some(Block::STONE));
    }

    #[test]
    fn sand_and_gravel_fall_and_stack() {
        let mut world = settled_world(DVec3::new(0.0, 200.0, 0.0));
        let y = 200;
        for x in -2..=2 {
            for z in -2..=2 {
                world.edit(IVec3::new(x, y, z), Block::STONE, false);
            }
        }
        let fall = |world: &mut World| {
            for _ in 0..180 {
                world.tick_falling(1.0 / 60.0);
            }
        };
        let at = |world: &World, x: i32, y: i32| world.get_block(IVec3::new(x, y, 0)).unwrap();

        // Sand placed in mid-air leaves the grid and lands on the platform.
        world.set_block(IVec3::new(0, y + 6, 0), Block::SAND);
        assert_eq!(at(&world, 0, y + 6), Block::AIR);
        assert_eq!(world.falling_blocks().len(), 1);
        fall(&mut world);
        assert_eq!(at(&world, 0, y + 1), Block::SAND);
        assert!(world.falling_blocks().is_empty());

        // Knocking out a pedestal drops the whole column in order; the dead
        // bush on top pops off.
        let column = [Block::DIRT, Block::GRAVEL, Block::GRAVEL, Block::SAND, Block::DEAD_BUSH];
        for (i, &b) in column.iter().enumerate() {
            world.edit(IVec3::new(1, y + 1 + i as i32, 0), b, false);
        }
        world.set_block(IVec3::new(1, y + 1, 0), Block::AIR);
        assert_eq!(world.falling_blocks().len(), 3);
        assert_eq!(at(&world, 1, y + 5), Block::AIR, "bush pops off");
        fall(&mut world);
        assert_eq!([at(&world, 1, y + 1), at(&world, 1, y + 2), at(&world, 1, y + 3)], column[1..4]);
        assert_eq!(at(&world, 1, y + 4), Block::AIR);
    }

    #[test]
    fn concrete_powder_solidifies_in_and_beside_water() {
        use crate::color::DyeColor;
        let mut world = settled_world(DVec3::new(0.0, 200.0, 0.0));
        let y = 200;
        for x in -2..=2 {
            for z in -2..=2 {
                world.edit(IVec3::new(x, y, z), Block::STONE, false);
            }
        }
        world.set_block(IVec3::new(0, y + 1, 0), Block::WATER);
        world.set_block(IVec3::new(1, y + 1, 0), Block::concrete_powder(DyeColor::Red));
        assert_eq!(world.get_block(IVec3::new(1, y + 1, 0)), Some(Block::concrete(DyeColor::Red)));
        world.set_block(IVec3::new(2, y + 1, 0), Block::WATER);
        world.set_block(IVec3::new(2, y + 4, 0), Block::concrete_powder(DyeColor::Blue));
        for _ in 0..180 {
            world.tick_falling(1.0 / 60.0);
        }
        assert_eq!(world.get_block(IVec3::new(2, y + 1, 0)), Some(Block::concrete(DyeColor::Blue)));
        assert!(world.falling_blocks().is_empty());
    }

    #[test]
    fn ancient_debris_drops_one_block_with_fortune_or_silk_touch() {
        use crate::enchant::{Enchantment, Enchants};
        let mut world = settled_world(DVec3::new(0.0, 200.0, 0.0));
        let p = IVec3::new(0, 200, 0);
        for enchantment in [None, Some((Enchantment::Fortune, 3)), Some((Enchantment::SilkTouch, 1))] {
            let mut tool = Enchants::NONE;
            if let Some((enchantment, level)) = enchantment {
                tool.set(enchantment, level);
            }
            world.drops.clear();
            world.spill_mined(p, Block::ANCIENT_DEBRIS, tool);
            assert_eq!(world.drops, vec![(p, crate::inventory::Stack::new(Block::ANCIENT_DEBRIS, 1))]);
        }
    }

    #[test]
    fn explosions_carve_a_crater_but_spare_obsidian() {
        let mut world = settled_world(DVec3::new(0.0, 200.0, 0.0));
        let y = 200;
        for x in -6..=6 {
            for z in -6..=6 {
                for dy in -4..=0 {
                    world.edit(IVec3::new(x, y + dy, z), Block::DIRT, false);
                }
            }
        }
        world.edit(IVec3::new(1, y, 0), Block::OBSIDIAN, false);
        world.edit(IVec3::new(-1, y, 0), Block::ANCIENT_DEBRIS, false);
        world.edit(IVec3::new(0, y, 1), Block::NETHERITE_BLOCK, false);
        // A sand column through the blast: the bottom is blown away (well
        // inside the ragged edge), the top survives (beyond it) and falls.
        for dy in 1..=6 {
            world.edit(IVec3::new(0, y + dy, 0), Block::SAND, false);
        }

        let removed = world.explode(DVec3::new(0.5, y as f64 + 1.0, 0.5), 3.0);
        assert!(removed > 15, "only {removed} blocks");
        assert_eq!(world.get_block(IVec3::new(0, y, 0)), Some(Block::AIR));
        assert_eq!(world.get_block(IVec3::new(1, y, 0)), Some(Block::OBSIDIAN));
        assert_eq!(world.get_block(IVec3::new(-1, y, 0)), Some(Block::ANCIENT_DEBRIS));
        assert_eq!(world.get_block(IVec3::new(0, y, 1)), Some(Block::NETHERITE_BLOCK));
        assert_eq!(world.get_block(IVec3::new(6, y - 4, 6)), Some(Block::DIRT), "outside the blast");
        assert_eq!(world.get_block(IVec3::new(0, y + 1, 0)), Some(Block::AIR));
        let falling = world.falling_blocks().len();
        assert!((3..=4).contains(&falling), "{falling} sand blocks falling");
    }

    #[test]
    fn snow_layers_melt_only_in_bright_block_light() {
        use super::overworld_blocks as ob;
        let mut world = settled_world(DVec3::new(0.0, 200.0, 0.0));
        let y = 200;
        for x in -8..=8 {
            for z in -8..=8 {
                world.edit(IVec3::new(x, y, z), Block::DIRT, false);
            }
        }
        // Far from any torch the layers stay put.
        let far = IVec3::new(-6, y + 1, -6);
        world.set_block(far, ob::snow_layer(3));
        for _ in 0..50 {
            world.random_tick(far);
        }
        assert_eq!(world.get_block(far), Some(ob::snow_layer(3)));
        // Beside a torch (block light 13 > 11) they melt. Java's snow loot needs
        // an entity, so melting drops nothing.
        let near = IVec3::new(2, y + 1, 2);
        world.set_block(near, ob::snow_layer(3));
        world.set_block(near + IVec3::X, Block::TORCH);
        world.drops.clear();
        world.random_tick(near);
        assert_eq!(world.get_block(near), Some(Block::AIR));
        assert!(world.drops.is_empty());
    }

    #[test]
    fn crops_ripen_saplings_grow_and_leaves_decay() {
        use crate::item::Item;
        let mut world = settled_world(DVec3::new(0.0, 200.0, 0.0));
        let y = 200;
        for x in -8..=8 {
            for z in -8..=8 {
                world.edit(IVec3::new(x, y, z), Block::DIRT, false);
            }
        }
        // Farmland by water gets wet, and wheat on it ripens.
        let soil = IVec3::new(0, y, 0);
        world.set_block(soil, Block::FARMLAND);
        world.edit(IVec3::new(2, y, 0), Block::WATER, false);
        assert!(world.set_block(soil + IVec3::Y, Block::wheat(0)));
        world.random_tick(soil);
        assert_eq!(world.get_block(soil), Some(Block::WET_FARMLAND));
        for _ in 0..400 {
            world.random_tick(soil + IVec3::Y);
        }
        assert_eq!(world.get_block(soil + IVec3::Y), Some(Block::wheat(7)));

        // Ripe wheat drops wheat and one to four seeds.
        world.drops.clear();
        world.spill_block(soil + IVec3::Y, Block::wheat(7));
        let got: Vec<_> = world.drops.iter().map(|&(_, s)| (s.item, s.count)).collect();
        assert_eq!(got[0], (Item::WHEAT, 1));
        assert!(got[1].0 == Item::WHEAT_SEEDS && (1..=4).contains(&got[1].1), "{got:?}");

        // Dry farmland with nothing growing turns back to dirt; trampling it
        // pops the crop off.
        let dry = IVec3::new(-7, y, -7);
        world.set_block(dry, Block::FARMLAND);
        world.random_tick(dry);
        assert_eq!(world.get_block(dry), Some(Block::DIRT));
        world.set_block(soil, Block::DIRT);
        assert_eq!(world.get_block(soil + IVec3::Y), Some(Block::AIR), "wheat needs farmland");

        // A sapling grows into a tree; felling it makes its leaves decay.
        let sapling = IVec3::new(-4, y + 1, 4);
        world.set_block(sapling, Block::OAK_SAPLING);
        assert!(world.grow_tree(sapling));
        assert_eq!(world.get_block(sapling), Some(Block::LOG));
        let leaves = |w: &World| {
            (-3..=3)
                .flat_map(|dx| (0..=8).flat_map(move |dy| (-3..=3).map(move |dz| IVec3::new(dx, dy, dz))))
                .filter(|&d| w.get_block(sapling + d) == Some(Block::LEAVES))
                .count()
        };
        assert!(leaves(&world) > 10);
        let mut trunk = sapling;
        while world.get_block(trunk) == Some(Block::LOG) {
            world.set_block(trunk, Block::AIR);
            trunk += IVec3::Y;
        }
        world.tick_leaves();
        assert_eq!(leaves(&world), 0, "every leaf is cut off without its logs");
        let cut_off = growth_states::with_leaf(Block::LEAVES, growth_states::Leaf::CutOff);
        let around: Vec<IVec3> = (-3..=3)
            .flat_map(|dx| (0..=8).flat_map(move |dy| (-3..=3).map(move |dz| sapling + IVec3::new(dx, dy, dz))))
            .filter(|&p| world.get_block(p) == Some(cut_off))
            .collect();
        assert!(around.len() > 10);
        for p in around {
            world.random_tick(p);
            assert_eq!(world.get_block(p), Some(Block::AIR), "leaves decay without their logs");
        }
    }

    #[test]
    fn nether_wart_grows_in_the_dark_on_soul_sand() {
        use crate::item::Item;
        let mut world = settled_world(DVec3::new(0.0, 200.0, 0.0));
        let sand = IVec3::new(0, 200, 0);
        world.set_block(sand, Block::SOUL_SAND);
        // Roofed over: wart ignores light, unlike wheat.
        world.set_block(sand + IVec3::Y * 3, Block::STONE);
        assert!(world.set_block(sand + IVec3::Y, Block::nether_wart(0)));
        assert!(Block::nether_wart(0).can_stay_on(Block::SOUL_SAND));
        assert!(!Block::nether_wart(0).can_stay_on(Block::FARMLAND));
        assert!(!world.apply_bone_meal(sand + IVec3::Y), "bone meal does nothing to wart");
        for _ in 0..300 {
            world.random_tick(sand + IVec3::Y);
        }
        assert_eq!(world.get_block(sand + IVec3::Y), Some(Block::nether_wart(3)));

        // Ripe wart drops 2-4, unripe wart one.
        world.drops.clear();
        world.spill_block(sand + IVec3::Y, Block::nether_wart(3));
        let ripe: u8 = world.drops.iter().map(|&(_, s)| s.count).sum();
        assert!(world.drops.iter().all(|(_, s)| s.item == Item::NETHER_WART) && (2..=4).contains(&ripe));
        world.drops.clear();
        world.spill_block(sand + IVec3::Y, Block::nether_wart(1));
        assert_eq!(world.drops.iter().map(|&(_, s)| (s.item, s.count)).collect::<Vec<_>>(), [(Item::NETHER_WART, 1)]);

        // It pops off when the soul sand goes.
        world.set_block(sand, Block::NETHERRACK);
        assert_eq!(world.get_block(sand + IVec3::Y), Some(Block::AIR));
        assert_eq!(Item::from_name("nether_wart"), Some(Item::NETHER_WART));
        assert_eq!(Item::NETHER_WART.places(), Some(Block::nether_wart(0)));
    }

    #[test]
    fn chests_keep_their_contents_save_and_spill() {
        use crate::inventory::Stack;
        use crate::item::Item;
        use block::Facing;
        let mut world = settled_world(DVec3::new(0.0, 200.0, 0.0));
        let p = IVec3::new(0, 200, 0);
        world.set_block(p, Block::CHEST.with_facing(Facing::East));
        world.chest_mut(p).expect("placing a chest creates its contents").slots[4] = Some(Stack::new(Item::COAL, 7));
        world.chest_mut(p).unwrap().slots[26] = Some(Stack::new(Block::DIRT, 64));

        let mut other = settled_world(DVec3::new(0.0, 200.0, 0.0));
        other.load_chests(&world.chests_to_string());
        assert_eq!(other.chest(p), world.chest(p));

        world.set_block(p, Block::AIR);
        assert!(world.chest(p).is_none());
        let spilled: Vec<_> = world.drops.iter().map(|&(_, s)| s).collect();
        assert_eq!(spilled, [Stack::new(Item::COAL, 7), Stack::new(Block::DIRT, 64)]);
    }

    #[test]
    fn brewing_stands_brew_save_and_spill() {
        use crate::inventory::Stack;
        use crate::item::Item;
        use crate::potion::Potion;
        let mut world = settled_world(DVec3::new(0.0, 200.0, 0.0));
        let p = IVec3::new(0, 200, 0);
        world.set_block(p, Block::BREWING_STAND);
        let water = Some(Stack::new(Item::potion(Potion::WATER), 1));
        let b = world.brewing_stand_mut(p).expect("placing a stand creates its contents");
        b.bottles = [water; 3];
        b.ingredient = Some(Stack::new(Item::NETHER_WART, 1));
        b.fuel = Some(Stack::new(Item::BLAZE_POWDER, 1));
        for _ in 0..401 {
            world.tick_brewing(0.05);
        }
        assert_eq!(world.brews_done, [p]);
        let awkward = Some(Stack::new(Item::potion(Potion::AWKWARD), 1));
        assert_eq!(world.brewing_stand(p).unwrap().bottles, [awkward; 3]);
        let mut other = settled_world(DVec3::new(0.0, 200.0, 0.0));
        other.load_brewing_stands(&world.brewing_stands_to_string());
        assert_eq!(other.brewing_stand(p), world.brewing_stand(p));
        world.drops.clear();
        world.set_block(p, Block::AIR);
        assert!(world.brewing_stand(p).is_none());
        assert_eq!(world.drops.len(), 3, "three awkward potions spill (wart and powder used up)");
    }

    #[test]
    fn furnaces_light_up_smelt_save_and_spill() {
        use crate::inventory::Stack;
        use crate::item::Item;
        let mut world = settled_world(DVec3::new(0.0, 200.0, 0.0));
        let p = IVec3::new(0, 200, 0);
        world.set_block(p, Block::FURNACE.with_facing(block::Facing::West));
        let f = world.furnace_mut(p).expect("placing a furnace creates its contents");
        f.input = Some(Stack::new(Block::SAND, 4));
        f.fuel = Some(Stack::new(Item::COAL, 1));
        world.tick_furnaces(0.1);
        let lit = Block::LIT_FURNACE.with_facing(block::Facing::West);
        assert_eq!(world.get_block(p), Some(lit), "burning furnaces glow, facing the same way");
        for _ in 0..21 {
            world.tick_furnaces(1.0);
        }
        assert_eq!(world.furnace(p).unwrap().output, Some(Stack::new(Block::GLASS, 2)));

        // Saved and restored furnaces carry on where they were.
        let saved = world.furnaces_to_string();
        let mut other = settled_world(DVec3::new(0.0, 200.0, 0.0));
        other.load_furnaces(&saved);
        assert_eq!(other.furnace(p).unwrap().output, world.furnace(p).unwrap().output);

        assert!((world.furnace(p).unwrap().stored_xp() - 0.2).abs() < 1e-4, "glass stores 0.1 each");

        // Breaking it spills everything and its experience, and the state is gone.
        world.furnace_mut(p).unwrap().recipes_used =
            vec![super::furnace::RecipeUse::builtin(Item::from_block(Block::GLASS), 3.0, 1)];
        world.set_block(p, Block::AIR);
        assert_eq!(world.xp_drops, [(p, 3)]);
        assert!(world.furnace(p).is_none());
        let spilled: Vec<_> = world.drops.iter().map(|&(_, s)| s.item).collect();
        assert_eq!(spilled, [Item::from_block(Block::SAND), Item::from_block(Block::GLASS)]);
    }
}

#[cfg(test)]
mod remesh_tests {
    use super::*;

    fn lit_columns() -> World {
        let mut w = lighting::flat_test_world((-1..=1).flat_map(|z| (-1..=2).map(move |x| IVec2::new(x, z))), 63);
        for col in w.columns.values_mut() {
            col.tints = Some(Arc::new([0; CHUNK_SIZE * CHUNK_SIZE]));
        }
        w.center = Some(IVec3::ZERO);
        w.meshes_enabled = true;
        w
    }

    #[test]
    fn queued_mesh_keeps_the_arm_behind_a_retracting_piston_across_a_chunk_border() {
        use crate::resource_pack::models;
        use block::Facing;
        use redstone_blocks as r;

        let files = models::tests::fence_pack().with(
            "minecraft/blockstates/sticky_piston.json",
            serde_json::json!({"variants": {"": {"model": "example:block/post"}}}),
        );
        let pack = Arc::new(models::bake_all(&files));
        for (block, pack) in [
            (Block::COBBLESTONE_WALL, None),
            (Block::OAK_FENCE, None),
            (Block::GLASS_PANE, None),
            (Block::IRON_BARS, None),
            (Block::OAK_FENCE, Some(pack)),
        ] {
            // Face the other way for the pack, so both signed margins are read.
            let sticky = pack.is_some();
            let (x, facing) = if sticky { (CHUNK_SIZE_I - 1, Facing::West) } else { (CHUNK_SIZE_I, Facing::East) };
            let p = IVec3::new(x, 70, 8);
            let behind = p - facing.offset();
            let piston = |extended| r::piston(facing as u8, sticky, extended);
            let mut w = lit_columns();
            let mut region = Region::default();
            let mut finish = |mut job: Box<MeshInput>| {
                job.resolve_light();
                job.pack = pack.clone();
                mesh::build(&job, &mut region)
            };
            w.edit(behind, block, false);
            w.update_block_light();
            let alone = finish(w.mesh_job_input(chunk_of(behind)));
            w.edit(p, piston(false), false);
            w.edit(p + IVec3::Z, r::REDSTONE_BLOCK, false);
            for _ in 0..3 {
                w.tick_redstone();
            }
            w.edit(p + IVec3::Z, Block::AIR, false);
            w.update_block_light();
            assert_eq!(w.get_block(p), Some(piston(true)));
            let extended = finish(w.mesh_job_input(chunk_of(behind)));
            assert_ne!(extended.face_quads, alone.face_quads, "{block:?} must join the back face");
            if let Some(pack) = &pack {
                assert!(pack.blocks.model(piston(true)).is_some());
                assert_eq!(extended.quads.len(), 12, "the pack's post and single rail");
            }

            w.tick_redstone();
            w.update_block_light();
            assert_eq!(w.get_block(p), Some(r::MOVING));
            let job = w.mesh_job_input(chunk_of(behind));
            let base_job = w.mesh_job_input(chunk_of(p));
            // Sparse and large-machine snapshots use the same signed margin.
            assert_eq!(job.piston_bases, w.scan_mesh_piston_bases(chunk_of(behind), &job.neighbors));
            assert_eq!(base_job.piston_bases, w.scan_mesh_piston_bases(chunk_of(p), &base_job.neighbors));
            assert!(w.mesh_job_input(chunk_of(p) + IVec3::Y).piston_bases.is_empty());
            // Workers can pick up both snapshots after the piston has landed.
            w.tick_redstone();
            w.tick_redstone();
            assert_eq!(w.get_block(p), Some(piston(false)));
            assert!(finish(base_job).is_empty(), "the moving renderer owns both piston parts");
            let moving = finish(job);
            assert_eq!(moving.face_quads, extended.face_quads, "{block:?}, {facing:?}");
            assert_eq!(moving.quads, extended.quads, "{block:?}, {facing:?}");
        }
    }

    #[test]
    fn only_the_back_of_the_retracting_source_joins_fences_in_its_chunk() {
        use redstone_blocks as r;

        let mut w = lit_columns();
        let p = IVec3::new(8, 70, 8);
        let east = block::Facing::East as u8;
        let arm = p + IVec3::X;
        let pushed = arm + IVec3::X;
        let back = p - IVec3::X;
        let fences = [back, p + IVec3::Z, arm - IVec3::Z, pushed + IVec3::Z];
        for f in fences {
            w.edit(f, Block::OAK_FENCE, false);
        }
        w.edit(p, r::piston(east, true, false), false);
        w.edit(arm, Block::STONE, false);
        w.edit(p - IVec3::Y, r::REDSTONE_BLOCK, false);
        let faces = |m: &MeshData, f: IVec3| {
            let [x, y, z] = local_of(f).as_uvec3().to_array();
            m.quads.iter().filter(|q| (q[0] & 31, q[0] >> 6 & 31, q[0] >> 12 & 31) == (x, y, z)).count()
        };
        let mut region = Region::default();
        w.tick_redstone();
        w.update_block_light();
        assert_eq!(w.moving_piston(pushed).unwrap().moved, Block::STONE);
        let extending = mesh::build(&w.mesh_input(chunk_of(p)), &mut region);
        let joined = faces(&extending, back);
        assert!(joined > 6);
        for &f in &fences[1..] {
            assert_eq!(faces(&extending, f), 6, "only a post by the side, moving head or pushed stone at {f}");
        }
        w.tick_redstone();
        w.tick_redstone();
        w.edit(p - IVec3::Y, Block::AIR, false);
        w.tick_redstone();
        w.update_block_light();
        assert_eq!(w.moving_piston(arm).unwrap().moved, Block::STONE);
        let retracting = mesh::build(&w.mesh_input(chunk_of(p)), &mut region);
        assert_eq!(faces(&retracting, back), joined);
        assert_eq!(retracting.quads.len(), joined + 3 * 6, "three lone posts and no terrain copy of the piston");
    }

    #[test]
    fn a_result_from_an_unloaded_chunk_cannot_supersede_a_reloaded_job_of_the_same_version() {
        use crate::workers::MeshJob;
        use std::time::{Duration, Instant};
        let mut w = lit_columns();
        let pos = IVec3::new(0, 2, 0);
        let slot = w.chunks.get_mut(&pos).unwrap();
        let version = slot.version;
        let old = MeshJob { id: 1, submitted: Instant::now() };
        let current = MeshJob { id: 2, ..old };
        slot.active_mesh = current.id;
        w.mesh_in_flight = 2;
        w.finish_mesh(pos, version, old, Duration::from_millis(3), MeshData::default());
        assert_eq!(w.mesh_in_flight, 1);
        assert_eq!(w.chunks[&pos].active_mesh, current.id);
        assert!(w.mesh_uploads.is_empty());
        w.finish_mesh(pos, version, current, Duration::ZERO, MeshData::default());
        assert_eq!(w.mesh_in_flight, 0);
        assert_eq!(w.mesh_uploads.len(), 1);
        assert_eq!(w.chunks[&pos].active_mesh, 0);
        assert_eq!(w.mesh_stats().discarded, 1);
        assert_eq!(w.mesh_stats().max_queue, Duration::from_millis(3));
    }

    #[test]
    fn a_job_queue_follows_what_the_workers_get_through_in_a_frame() {
        const PER_WORKER: (usize, usize) = (2, 16);
        let mut queue = JobQueue::default();
        assert_eq!(queue.after_frame(0, 4, PER_WORKER), 8);
        // Nothing left, but there were no more jobs to give them either.
        assert_eq!(queue.after_frame(0, 4, PER_WORKER), 8);
        queue.full = true;
        let sizes = [0, 3, 1, 0, 0].map(|left| queue.after_frame(left, 4, PER_WORKER));
        assert_eq!(sizes, [16, 32, 64, 64, 64], "doubles while workers run out, up to its bound");
        assert_eq!(queue.after_frame(20, 4, PER_WORKER), 64, "enough left to be working still");
        assert_eq!(queue.after_frame(40, 4, PER_WORKER), 56, "more than another such frame needs");
        for _ in 0..40 {
            queue.after_frame(64, 4, PER_WORKER);
        }
        assert_eq!(queue.size, 8);
    }

    #[test]
    fn a_buried_edit_with_unchanged_sky_does_not_rebuild_the_surface() {
        let mut w = lit_columns();
        let p = IVec3::new(13, -21, 15);
        assert!(w.edit(p, Block::DIRT, false));
        w.update_block_light();
        assert_eq!(w.dirty.len(), 1);
        assert!(w.dirty.contains(&chunk_of(p)));
        w.dirty.clear();
        let edge = p.with_x(CHUNK_SIZE_I - MARGIN as i32);
        assert!(w.edit(edge, Block::AIR, false));
        w.update_block_light();
        assert_eq!(w.dirty.len(), 2);
        assert!(w.dirty.contains(&(chunk_of(p) + IVec3::X)));
    }

    #[test]
    fn queued_sections_cover_fresh_geometry_and_lighting_even_across_distant_borders() {
        let mut w = lit_columns();
        let watched: Vec<_> = (0..=1).flat_map(|x| (0..=5).map(move |y| IVec3::new(x, y, 0))).collect();
        let mut region = Region::default();
        let mut last: Vec<_> = watched.iter().map(|&p| mesh::build(&w.mesh_input(p), &mut region)).collect();
        let lamp = IVec3::new(22, 68, 12);
        let high = IVec3::new(31, 161, 10);
        for (p, block) in [
            (lamp, Block::GLOWSTONE),
            (high, Block::STONE),
            (lamp, Block::AIR),
            (high, Block::AIR),
            (IVec3::new(32, 63, 12), Block::AIR),
        ] {
            w.dirty.clear();
            assert!(w.edit(p, block, false));
            w.update_block_light();
            if p == lamp {
                // The neighbour's floor is ten cells from the light,
                // well outside the two-cell geometry margin.
                assert!(w.dirty.contains(&IVec3::new(1, 1, 0)));
            }
            for (&pos, old) in watched.iter().zip(&mut last) {
                let new = mesh::build(&w.mesh_input(pos), &mut region);
                if !w.dirty.contains(&pos) {
                    assert_eq!(old.face_quads, new.face_quads, "{p:?} changed faces in {pos:?}");
                    assert_eq!(old.quads, new.quads, "{p:?} changed geometry or light in {pos:?}");
                    assert_eq!(old.tints, new.tints);
                }
                *old = new;
            }
        }
    }

    #[test]
    fn a_lighting_job_preserves_opaque_geometry_but_an_edit_does_not() {
        let mut w = lit_columns();
        let floor = IVec3::new(32, 63, 12);
        let section = chunk_of(floor);
        assert!(!w.meshed_opaque(floor));
        w.remesh_now(section);
        w.clear_mesh_updates();
        assert!(w.meshed_opaque(floor));
        let lamp = IVec3::new(22, 68, 12);
        assert!(w.edit(lamp, Block::GLOWSTONE, false));
        w.update_block_light();
        let slot = &w.chunks[&section];
        assert_ne!(slot.meshed_version, Some(slot.version));
        assert!(w.meshed_opaque(floor));
        assert!(w.edit(floor, Block::DIRT, false));
        assert!(!w.meshed_opaque(floor));
        w.update_block_light();
        w.remesh_now(section);
        assert!(w.meshed_opaque(floor));
        w.remesh_all();
        assert!(!w.meshed_opaque(floor));
    }

    #[test]
    fn a_reloaded_column_and_replaced_snapshot_relight_the_neighbours() {
        let mut w = lit_columns();
        let column = IVec2::X;
        let floor = IVec3::new(0, 1, 0);
        let lamp = IVec3::new(35, 66, 12);
        let roof = IVec3::new(32, 68, 11);
        let mut region = Region::default();
        let unlit = mesh::build(&w.mesh_input(floor), &mut region);
        assert!(w.edit(lamp, Block::GLOWSTONE, false));
        assert!(w.edit(roof, Block::STONE, false));
        w.update_block_light();
        let lit = mesh::build(&w.mesh_input(floor), &mut region);
        assert_ne!(lit.quads, unlit.quads);

        w.unload_test_column(column);
        w.update_block_light();
        assert!(!w.ready_to_mesh(floor));
        w.load_test_column(column, 63);
        w.columns.get_mut(&column).unwrap().tints = Some(Arc::new([0; CHUNK_SIZE * CHUNK_SIZE]));
        w.update_block_light();
        assert!(w.ready_to_mesh(floor));
        assert_eq!(mesh::build(&w.mesh_input(floor), &mut region).quads, lit.quads);

        // A server snapshot replaces both the source and the roof. The
        // neighbour must be queued even when its raw data never changed.
        w.remote = true;
        let section = chunk_of(lamp);
        let saved = w.chunks[&section].data.clone();
        for (data, reference) in [(World::flat_test_chunk(section.y, 63), unlit), (saved, lit)] {
            w.dirty.clear();
            w.receive_chunk(section, data);
            w.update_block_light();
            assert!(w.dirty.contains(&floor));
            let updated = mesh::build(&w.mesh_input(floor), &mut region);
            assert_eq!(updated.quads, reference.quads);
            assert_eq!(updated.face_quads, reference.face_quads);
        }
    }

    #[test]
    fn batched_border_edits_build_only_the_final_geometry_with_current_light() {
        let mut w = lit_columns();
        let p = IVec3::new(31, 70, 8);
        w.with_deferred_meshing(|w| {
            assert!(w.set_block(p, Block::GLOWSTONE));
            assert_eq!(w.block_light(p + IVec3::X), 14);
            w.with_deferred_meshing(|w| {
                assert!(w.set_block(p + IVec3::X, Block::STONE));
                assert!(w.set_block(p, Block::TORCH));
            });
            assert_eq!(w.block_light(p), 14);
            assert!(w.mesh_uploads.is_empty());
            assert!(w.sync_meshes.contains(&chunk_of(p)));
        });
        assert!(w.sync_meshes.is_empty());
        assert_eq!(w.mesh_uploads.len(), 2);
        assert_eq!(w.mesh_stats().synchronous, 2);
        for c in [chunk_of(p), chunk_of(p + IVec3::X)] {
            let actual = &w.mesh_uploads.iter().find(|(key, _)| *key == c).unwrap().1;
            let reference = mesh::build(&w.mesh_input(c), &mut Region::default());
            assert!(!actual.is_empty());
            assert_eq!(actual.quads, reference.quads);
            assert_eq!(actual.face_quads, reference.face_quads);
            assert_eq!(actual.tints, reference.tints);
        }
    }

    #[test]
    fn uploads_keep_empty_replacements_and_follow_unloads_and_drains() {
        let mut w = lit_columns();
        let a = IVec3::new(5, 70, 8);
        let b = a + IVec3::X * CHUNK_SIZE_I;
        w.set_block(a, Block::STONE);
        w.set_block(a, Block::AIR);
        assert_eq!(w.mesh_uploads.len(), 1);
        assert!(w.mesh_uploads[0].1.is_empty());
        w.set_block(b, Block::STONE);
        w.remove_chunk(chunk_of(a));
        assert_eq!(w.mesh_removals, [chunk_of(a)]);
        assert_eq!(w.mesh_uploads.len(), 1);
        assert_eq!(w.mesh_uploads[0].0, chunk_of(b));
        w.insert_chunk(chunk_of(a), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        w.set_block(b, Block::AIR);
        assert_eq!(w.mesh_uploads.len(), 1);
        assert!(w.mesh_uploads[0].1.is_empty());
        w.mesh_uploads.clear();
        w.set_block(a, Block::STONE);
        w.set_block(b, Block::STONE);
        assert_eq!(w.mesh_uploads.len(), 2);
        assert!(w.mesh_uploads.iter().all(|(_, m)| !m.is_empty()));
        let mut changes = w.drain_mesh_updates();
        let (pos, first) = changes.next().unwrap();
        assert_eq!(pos, chunk_of(a));
        assert!(first.is_none());
        assert!(changes.any(|(pos, m)| pos == chunk_of(a) && m.is_some()));
        drop(changes);
        assert!(!w.has_mesh_updates());
    }

    /// A synchronous edit in the loaded-but-undrawn ring must not leave a
    /// chunk queued forever (screenshots and `is_idle` wait on the queue).
    #[test]
    fn edits_outside_mesh_range_do_not_queue_remeshes() {
        let mut w = World::new(Arc::new(Generator::new(1)), Default::default(), 2);
        w.center = Some(IVec3::ZERO);
        let far = IVec3::new(4, 2, 0);
        assert!(!w.in_mesh_range(far));
        w.insert_chunk(far, Arc::new(ChunkData::Uniform(Block::AIR)), false);
        w.dirty.clear();
        w.set_block(far * CHUNK_SIZE_I + IVec3::splat(5), Block::STONE);
        assert!(!w.dirty.contains(&far));
    }
}
