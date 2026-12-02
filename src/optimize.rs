//! v1.0 R17: Optimize World (Java 26.3's `WorldUpgrader`, from Edit World).
//!
//! Java reads every chunk of every dimension, brings it to the current
//! data version and writes it back if that changed it ("Upgraded chunks"),
//! or leaves it ("Skipped chunks"); with Erase Cached Data it also drops
//! each chunk's light and heightmaps. VoxelCraft's current chunk format is
//! the region record (`world::region`, version
//! [`RECORD_VERSION`](crate::world::region::RECORD_VERSION)). So, per
//! dimension:
//!
//! - a dimension still in the `chunks.bin` of a release before 1.0 is
//!   moved into region records the way the game's first save moves it
//!   (every chunk counts as upgraded): its blocks, its block entities and
//!   ticks from the level file, and its entities, then the level file is
//!   rewritten (`level.txt_old` kept) and `chunks.bin` moves to
//!   `chunks.bin_old`;
//! - every region record is read back and checked (Java's `verifyChunkPos`);
//!   a record of an older version would be rewritten, and one that can't be
//!   read is skipped and logged, as Java skips a chunk it can't read.
//!
//! VoxelCraft keeps no cached data in its records (light and heightmaps are
//! computed when a chunk loads), so Erase Cached Data finds nothing to
//! erase. The world's session lock is held throughout, so the game can't
//! open it meanwhile.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::entity::Entities;
use crate::world::region::{REGION_DIR, RegionStore};
use crate::world::storage::{LevelInfo, Storage};
use crate::world::terrain::{Dimension, Generation, Generator};
use crate::world::{FLUID_TICKS_KEY, GENERATION_KEY, REGION_KEY, World};

/// Java's three dimensions in `WorldUpgrader.levels` order (the screen's
/// bar shows them in this order too).
pub const DIMENSIONS: [Dimension; 3] = [Dimension::Overworld, Dimension::Nether, Dimension::End];

/// `OptimizeWorldScreen.DIMENSION_COLORS`, as `0xAARRGGBB`.
pub fn dimension_colour(d: Dimension) -> u32 {
    match d {
        Dimension::Overworld => -13408734i32 as u32,
        Dimension::Nether => -10075085i32 as u32,
        Dimension::End => -8943531i32 as u32,
    }
}

/// The level file keys the game's save writes afresh for a dimension's
/// state (`Game::dimension_props`, the app's `DIMENSION_KEYS` less the
/// dragon fight and portal tickets, which this doesn't load and keeps as
/// they are; and the projectiles `Entities::save_props` writes). They are
/// dropped before [`state_props`] writes them, so a key a save leaves out
/// when it has nothing to say doesn't keep its old value.
pub const STATE_KEYS: [&str; 49] = [
    "furnaces",
    "chests",
    "items",
    "orbs",
    "spawners",
    "brewing",
    "villagers",
    "redstone",
    "automation",
    "minecarts",
    "decor",
    "nether_mobs",
    "falling",
    "wood",
    "utilities",
    "beehives",
    "archaeology",
    "jukeboxes",
    "creaking_hearts",
    "potion_clouds",
    "copper_golem_statues",
    "sculk",
    "tridents",
    "trial",
    "ominous_item_spawners",
    "workstations",
    "raids",
    "beacons",
    "conduits",
    "potent_sulfur",
    "wither_skulls",
    "end_crystals",
    "crafters",
    REGION_KEY,
    FLUID_TICKS_KEY,
    "stored_index",
    "entity_ids",
    "ender_dragons",
    GENERATION_KEY,
    "legacy_walls",
    "arrows",
    "thrown",
    "thrown_potions",
    "fireworks",
    "fireballs",
    "primed_tnt",
    "ender_eyes",
    // R18: chunk inhabited time.
    "inhabited",
    // v1.1 Track 5.
    "kept",
];

/// `UpgradeProgress`'s stages, as `UpgradeStatusTranslator` names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Counting,
    Upgrading,
    Finishing,
    Finished,
    Failed,
    Canceled,
}

impl Stage {
    /// `optimizeWorld.stage.*`.
    pub fn label(self) -> &'static str {
        match self {
            Stage::Counting => "Counting chunks...",
            Stage::Upgrading => "Upgrading all chunks...",
            Stage::Finishing | Stage::Finished | Stage::Canceled => "Finishing up...",
            Stage::Failed => "Failed! :(",
        }
    }
}

/// What the screen shows while the upgrade runs on its own thread.
#[derive(Debug)]
pub struct Progress {
    stage: Mutex<Stage>,
    error: Mutex<Option<String>>,
    cancel: AtomicBool,
    total: AtomicUsize,
    converted: AtomicUsize,
    skipped: AtomicUsize,
    /// Each dimension's chunks and how many are done, in [`DIMENSIONS`] order.
    dimension_total: [AtomicUsize; 3],
    dimension_done: [AtomicUsize; 3],
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            stage: Mutex::new(Stage::Counting),
            error: Mutex::new(None),
            cancel: AtomicBool::new(false),
            total: AtomicUsize::new(0),
            converted: AtomicUsize::new(0),
            skipped: AtomicUsize::new(0),
            dimension_total: Default::default(),
            dimension_done: Default::default(),
        }
    }
}

impl Progress {
    pub fn stage(&self) -> Stage {
        *self.stage.lock().unwrap()
    }

    fn set_stage(&self, stage: Stage) {
        *self.stage.lock().unwrap() = stage;
    }

    pub fn error(&self) -> Option<String> {
        self.error.lock().unwrap().clone()
    }

    /// `WorldUpgrader.cancel`: stops between chunks.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    fn canceled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub fn total(&self) -> usize {
        self.total.load(Ordering::Relaxed)
    }

    pub fn converted(&self) -> usize {
        self.converted.load(Ordering::Relaxed)
    }

    pub fn skipped(&self) -> usize {
        self.skipped.load(Ordering::Relaxed)
    }

    /// `getDimensionProgress`: this dimension's share of every chunk done.
    pub fn dimension_progress(&self, d: Dimension) -> f32 {
        let total = self.total();
        if total == 0 {
            return 0.0;
        }
        self.dimension_done[index(d)].load(Ordering::Relaxed) as f32 / total as f32
    }

    /// `getTotalProgress`.
    pub fn total_progress(&self) -> f32 {
        let total = self.total();
        if total == 0 { 0.0 } else { (self.converted() + self.skipped()) as f32 / total as f32 }
    }

    pub fn finished(&self) -> bool {
        matches!(self.stage(), Stage::Finished | Stage::Failed | Stage::Canceled)
    }

    fn done(&self, d: Dimension, converted: bool) {
        let counter = if converted { &self.converted } else { &self.skipped };
        counter.fetch_add(1, Ordering::Relaxed);
        self.dimension_done[index(d)].fetch_add(1, Ordering::Relaxed);
    }
}

fn index(d: Dimension) -> usize {
    DIMENSIONS.iter().position(|&x| x == d).unwrap_or(0)
}

/// A dimension's folder under the world's.
pub fn dimension_dir(world: &Path, d: Dimension) -> PathBuf {
    match d {
        Dimension::Overworld => world.to_path_buf(),
        Dimension::Nether => world.join("nether"),
        Dimension::End => world.join("end"),
    }
}

/// Starts optimizing the world in `dir` on a thread of its own.
pub fn start(dir: PathBuf, erase_cache: bool) -> Arc<Progress> {
    let progress = Arc::new(Progress::default());
    let job = progress.clone();
    std::thread::Builder::new()
        .name("World Upgrader".into())
        .spawn(move || {
            let result = run(&dir, erase_cache, &job);
            match result {
                Ok(()) if job.canceled() => job.set_stage(Stage::Canceled),
                Ok(()) => {
                    log::info!(
                        "optimized {}: {} chunks upgraded, {} skipped",
                        dir.display(),
                        job.converted(),
                        job.skipped()
                    );
                    job.set_stage(Stage::Finished);
                }
                Err(e) => {
                    log::error!("optimizing {} failed: {e}", dir.display());
                    *job.error.lock().unwrap() = Some(e);
                    job.set_stage(Stage::Failed);
                }
            }
        })
        .expect("spawn the world upgrader");
    progress
}

/// Optimizes the world in `dir` (see the module notes), reporting to
/// `progress`. Blocks until it is done or canceled.
pub fn run(dir: &Path, erase_cache: bool, progress: &Progress) -> Result<(), String> {
    let root = Storage::new(dir);
    let _lock = root.lock().map_err(|e| format!("the world is open elsewhere: {e}"))?;
    let root_level = root.load_level().map_err(|e| format!("couldn't read the level file: {e}"))?;
    let generation = Generation::from_prop(root_level.props.get(Generation::KEY).map(String::as_str));
    // Counting: every chunk of `chunks.bin` and every region record.
    let mut plans = Vec::new();
    for d in DIMENSIONS {
        let storage = Storage::new(dimension_dir(dir, d));
        if d != Dimension::Overworld && !storage.exists() {
            continue;
        }
        let legacy = storage.load_chunks().map_err(|e| format!("{}: {e}", d.name()))?;
        let regions = region_positions(&storage)?;
        let n = legacy.len() + regions.iter().filter(|p| !legacy.contains_key(p)).count();
        progress.dimension_total[index(d)].store(n, Ordering::Relaxed);
        progress.total.fetch_add(n, Ordering::Relaxed);
        plans.push((d, storage, legacy.len(), regions));
    }
    progress.set_stage(Stage::Upgrading);
    let _ = erase_cache; // Nothing cached is saved (module notes).
    for (d, storage, legacy, mut positions) in plans {
        if progress.canceled() {
            return Ok(());
        }
        let migrated = if legacy > 0 { migrate(&storage, d, root_level.seed, generation)? } else { Default::default() };
        for _ in 0..migrated.len() {
            progress.done(d, true);
        }
        // Every record counted before (the migration's own are new and
        // current): read back and checked.
        if positions.is_empty() {
            continue;
        }
        let (store, damage) = RegionStore::open(storage.dir().join(REGION_DIR), false)
            .map_err(|e| format!("{}: region files: {e}", d.name()))?;
        for notice in damage {
            log::warn!("{}", notice.notice(d.name()));
        }
        positions.sort_unstable_by_key(|p| (p.y, p.z, p.x));
        for p in positions {
            if progress.canceled() {
                return Ok(());
            }
            if migrated.contains(&p) {
                continue;
            }
            if store.read(p).is_none() {
                log::warn!("{}: chunk {p} couldn't be read; skipped", d.name());
            }
            progress.done(d, false);
        }
    }
    progress.set_stage(Stage::Finishing);
    Ok(())
}

/// The chunk positions a dimension's region files hold.
fn region_positions(storage: &Storage) -> Result<Vec<glam::IVec3>, String> {
    if !storage.has_regions() {
        return Ok(Vec::new());
    }
    let (store, _) =
        RegionStore::open(storage.dir().join(REGION_DIR), false).map_err(|e| format!("region files: {e}"))?;
    Ok(store.stored_at_open().iter().copied().collect())
}

/// Moves a dimension's `chunks.bin` and its level file's chunk state into
/// region records, as the game's first save with region storage does
/// (`Game::save_regions`, `Game::restore_dimension`,
/// `Game::dimension_props`). Returns the chunks it moved.
fn migrate(
    storage: &Storage,
    d: Dimension,
    seed: u64,
    generation: Generation,
) -> Result<rustc_hash::FxHashSet<glam::IVec3>, String> {
    let level = storage.load_level().map_err(|e| format!("{}: level file: {e}", d.name()))?;
    let chunks = storage.load_chunks().map_err(|e| format!("{}: chunks: {e}", d.name()))?;
    let moved: rustc_hash::FxHashSet<_> = chunks.keys().copied().collect();
    let generator = Arc::new(Generator::with_generation(seed, d, generation));
    let mut world = World::new_headless(generator, chunks, 1);
    let (store, damage) = RegionStore::open(storage.dir().join(REGION_DIR), true)
        .map_err(|e| format!("{}: region files: {e}", d.name()))?;
    if let Some(damage) = damage.first() {
        return Err(damage.notice(d.name()));
    }
    let owned = level.props.get(REGION_KEY).map(|t| World::parse_region_chunks(t));
    let saved_generation = level.props.get(GENERATION_KEY).and_then(|g| g.parse().ok()).unwrap_or(0);
    world.attach_regions(store, owned, saved_generation, true);
    let mut entities = Entities::new(seed);
    restore(&mut world, &mut entities, &level.props);
    let stored = entities.take_stored_batches(&mut world);
    world.save_records(stored);
    // Keys this doesn't write (the player, game rules, tickets, the
    // dragon fight...) stay as they were.
    let mut props = level.props.clone();
    props.retain(|k, _| !STATE_KEYS.contains(&k.as_str()));
    props.extend(state_props(&world, &entities));
    let saved = LevelInfo { seed: level.seed, player: level.player, props };
    let writer = Storage::new(storage.dir());
    let Some(regions) = world.regions() else { return Err(format!("{}: no region store", d.name())) };
    regions.after_writes(move || {
        writer.save_level(&saved)?;
        writer.retire_chunks_file()
    });
    world.flush_regions().map_err(|e| format!("{}: {e}", d.name()))?;
    if let Some(e) = world.take_region_errors().first() {
        return Err(format!("{}: {e}", d.name()));
    }
    Ok(moved)
}

/// A system's state from its level file key, and back.
type LoadState = fn(&mut World, &str);
type SaveState = fn(&World) -> String;

/// A dimension's block entity, tick and entity state from its level file
/// (`Game::restore_dimension`'s loads, every system).
fn restore(world: &mut World, entities: &mut Entities, props: &BTreeMap<String, String>) {
    let get = |k: &str| props.get(k).map(String::as_str);
    let loads: [(&str, LoadState); 24] = [
        ("redstone", World::load_redstone),
        ("automation", World::load_automation),
        ("falling", World::load_falling),
        ("brewing", World::load_brewing_stands),
        ("furnaces", World::load_furnaces),
        ("chests", World::load_chests),
        ("archaeology", World::load_archaeology),
        ("jukeboxes", World::load_jukeboxes),
        ("beehives", World::load_beehives),
        ("creaking_hearts", World::load_creaking_hearts),
        ("sculk", World::load_sculk),
        ("copper_golem_statues", World::load_copper_golem_statues),
        ("kept", World::load_kept),
        ("trial", World::load_trial),
        ("wood", World::load_wood),
        ("spawners", World::load_spawners),
        ("utilities", World::load_utilities),
        ("workstations", World::load_workstations),
        ("beacons", World::load_beacons),
        ("conduits", World::load_conduits),
        ("crafters", World::load_crafters),
        ("potent_sulfur", World::load_potent_sulfur),
        ("legacy_walls", World::load_legacy_walls),
        ("inhabited", World::load_inhabited),
    ];
    for (key, load) in loads {
        if let Some(v) = get(key) {
            load(world, v);
        }
    }
    if let Some(v) = get(FLUID_TICKS_KEY) {
        world.load_fluid_ticks(v);
    }
    entities.recover_ids(world);
    entities.load_props(props);
    if let Some(t) = get("stored_index") {
        entities.load_stored_index(t);
    }
    if let Some(t) = get("entity_ids") {
        entities.load_entity_ids(t);
    }
}

/// What `Game::dimension_props` writes for the state [`restore`] loaded.
fn state_props(world: &World, entities: &Entities) -> BTreeMap<String, String> {
    let mut props = BTreeMap::new();
    let saves: [(&str, SaveState); 23] = [
        ("redstone", World::redstone_to_string),
        ("automation", World::automation_to_string),
        ("falling", World::falling_to_string),
        ("furnaces", World::furnaces_to_string),
        ("brewing", World::brewing_stands_to_string),
        ("chests", World::chests_to_string),
        ("wood", World::wood_to_string),
        ("beehives", World::beehives_to_string),
        ("archaeology", World::archaeology_to_string),
        ("jukeboxes", World::jukeboxes_to_string),
        ("creaking_hearts", World::creaking_hearts_to_string),
        ("sculk", World::sculk_to_string),
        ("copper_golem_statues", World::copper_golem_statues_to_string),
        ("kept", World::kept_to_string),
        ("trial", World::trial_to_string),
        ("spawners", World::spawners_to_string),
        ("utilities", World::utilities_to_string),
        ("workstations", World::workstations_to_string),
        ("beacons", World::beacons_to_string),
        ("conduits", World::conduits_to_string),
        ("potent_sulfur", World::potent_sulfur_to_string),
        ("crafters", World::crafters_to_string),
        ("inhabited", World::inhabited_to_string),
    ];
    for (key, save) in saves {
        props.insert(key.to_string(), save(world));
    }
    if world.has_legacy_walls() {
        props.insert("legacy_walls".to_string(), world.legacy_walls_to_string());
    }
    entities.save_props(&mut props);
    props.insert(REGION_KEY.to_string(), world.region_chunks_to_string());
    props.insert(GENERATION_KEY.to_string(), world.save_generation().to_string());
    props.insert(FLUID_TICKS_KEY.to_string(), world.fluid_ticks_to_string());
    props.insert("stored_index".to_string(), entities.stored_index_to_string());
    props.insert("entity_ids".to_string(), entities.entity_ids_to_string());
    props
}
