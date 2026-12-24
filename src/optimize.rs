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
//! - v1.15: custom dimensions are found on disk, even if their pack is
//!   absent. They have only ever used regions. No generator, pack registry
//!   or legacy chunk migration is needed to check their records.
//!
//! VoxelCraft keeps no cached data in its records (light and heightmaps are
//! computed when a chunk loads), so Erase Cached Data finds nothing to
//! erase. The world's session lock is held throughout, so the game can't
//! open it meanwhile.
//!
//! v1.1 Track 1 (#129): Cancel is cooperative, at the safe write
//! boundaries. Java's `WorldUpgrader.cancel` sets the flag and joins the
//! worker, which `RegionStorageUpgrader.upgrade` checks between region
//! files, so Java's screen leaves only once the worker has stopped. Here
//! the flag is checked before each dimension, before a migration's first
//! write (it then writes nothing) and between the records the check reads;
//! a migration whose writes have begun is one transaction (its records,
//! then its level file, then `chunks.bin` retired) and always finishes. No
//! later dimension starts after Cancel. [`Progress::finished`] turns true
//! only once the worker has stopped and released the session lock, and the
//! screen waits for it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use crate::entity::Entities;
use crate::world::region::{REGION_DIR, RegionStore};
use crate::world::storage::{self, LevelInfo, Storage};
use crate::world::terrain::{Dimension, Generation, Generator};
use crate::world::world_type::WorldOptions;
use crate::world::{FLUID_TICKS_KEY, GENERATION_KEY, REGION_KEY, World};

/// Built-in dimensions in progress bar order. Custom dimensions follow.
pub const DIMENSIONS: [Dimension; 3] = [Dimension::Overworld, Dimension::Nether, Dimension::End];

/// Java 26.4.1's `OptimizeWorldScreen.DIMENSION_COLORS` default.
pub const CUSTOM_DIMENSION_COLOUR: u32 = -2236963i32 as u32;

/// `OptimizeWorldScreen.DIMENSION_COLORS`, as `0xAARRGGBB`.
pub fn dimension_colour(d: Dimension) -> u32 {
    match d {
        Dimension::Overworld => -13408734i32 as u32,
        Dimension::Nether => -10075085i32 as u32,
        Dimension::End => -8943531i32 as u32,
        Dimension::Custom(_) => CUSTOM_DIMENSION_COLOUR,
    }
}

/// The level file keys the game's save writes afresh for a dimension's
/// state (`Game::dimension_props`, the app's `DIMENSION_KEYS` less the
/// dragon fight and portal tickets, which this doesn't load and keeps as
/// they are; and the projectiles `Entities::save_props` writes). They are
/// dropped before [`state_props`] writes them, so a key a save leaves out
/// when it has nothing to say doesn't keep its old value.
pub const STATE_KEYS: [&str; 59] = [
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
    "displays",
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
    "jigsaws",
    // v1.5 Track 4.
    "command_blocks",
    "structure_blocks",
    // v1.13 Track 6.
    "item_uuids",
    "orb_uuids",
    "decor_uuids",
    "minecart_uuids",
    "crystal_uuids",
    "crystal_tags",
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

/// Where the upgrader is, for [`Progress::set_hook`] (tests pause it there).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checkpoint {
    /// A dimension's work begins. None begins once Cancel is pressed.
    Dimension(Dimension),
    /// A saved pack dimension begins, whether or not its pack is present.
    CustomDimension,
    /// A dimension's migration has queued its records, and its level file
    /// and `chunks.bin`'s retirement after them: its writes are in flight,
    /// and it finishes them whatever Cancel says.
    Committing(Dimension),
}

/// Called at each [`Checkpoint`], on the upgrader's thread.
pub type Hook = Box<dyn Fn(Checkpoint) + Send + Sync>;

type DimensionCounts = BTreeMap<String, AtomicUsize>;

/// What the screen shows while the upgrade runs on its own thread.
pub struct Progress {
    stage: Mutex<Stage>,
    /// Notified when the stage changes ([`Progress::wait`]).
    changed: Condvar,
    hook: Mutex<Option<Hook>>,
    error: Mutex<Option<String>>,
    cancel: AtomicBool,
    total: AtomicUsize,
    converted: AtomicUsize,
    skipped: AtomicUsize,
    /// Saved names outlive their packs. Publish fresh counters for each
    /// run. The worker keeps its own Arc, so no record needs a lock.
    dimension_done: Mutex<Arc<DimensionCounts>>,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            stage: Mutex::new(Stage::Counting),
            changed: Condvar::new(),
            hook: Mutex::new(None),
            error: Mutex::new(None),
            cancel: AtomicBool::new(false),
            total: AtomicUsize::new(0),
            converted: AtomicUsize::new(0),
            skipped: AtomicUsize::new(0),
            dimension_done: Default::default(),
        }
    }
}

impl std::fmt::Debug for Progress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Progress")
            .field("stage", &self.stage())
            .field("canceled", &self.canceled())
            .field("total", &self.total())
            .field("converted", &self.converted())
            .field("skipped", &self.skipped())
            .finish_non_exhaustive()
    }
}

impl Progress {
    pub fn stage(&self) -> Stage {
        *self.stage.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set_stage(&self, stage: Stage) {
        *self.stage.lock().unwrap_or_else(|e| e.into_inner()) = stage;
        self.changed.notify_all();
    }

    /// A second pass may have different dimensions. Keep the hook and any
    /// cancellation requested before starting, but no earlier results.
    fn begin(&self) {
        self.total.store(0, Ordering::Release);
        self.converted.store(0, Ordering::Release);
        self.skipped.store(0, Ordering::Release);
        *self.error.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.set_stage(Stage::Counting);
    }

    /// Calls `hook` at each [`Checkpoint`] from now on.
    pub fn set_hook(&self, hook: Hook) {
        *self.hook.lock().unwrap_or_else(|e| e.into_inner()) = Some(hook);
    }

    fn checkpoint(&self, at: Checkpoint) {
        if let Some(hook) = self.hook.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            hook(at);
        }
    }

    /// Blocks until a job [`start`] began has [`finished`](Self::finished):
    /// its thread has stopped writing and released the session lock.
    pub fn wait(&self) {
        let mut stage = self.stage.lock().unwrap_or_else(|e| e.into_inner());
        while !matches!(*stage, Stage::Finished | Stage::Failed | Stage::Canceled) {
            stage = self.changed.wait(stage).unwrap_or_else(|e| e.into_inner());
        }
    }

    pub fn error(&self) -> Option<String> {
        self.error.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// `WorldUpgrader.cancel`'s flag: the job stops at its next safe
    /// boundary (the module notes). It doesn't wait; [`Progress::wait`]
    /// does, and [`Progress::finished`] says when it has stopped.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// Whether Cancel has been pressed.
    pub fn canceled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    pub fn total(&self) -> usize {
        self.total.load(Ordering::Acquire)
    }

    pub fn converted(&self) -> usize {
        self.converted.load(Ordering::Acquire)
    }

    pub fn skipped(&self) -> usize {
        self.skipped.load(Ordering::Acquire)
    }

    /// `getDimensionProgress`: this dimension's share of every chunk done.
    pub fn dimension_progress(&self, d: Dimension) -> f32 {
        self.saved_dimension_progress(d.name())
    }

    /// As [`Self::dimension_progress`], including IDs with no installed pack.
    pub fn saved_dimension_progress(&self, name: &str) -> f32 {
        let total = self.total();
        if total == 0 {
            return 0.0;
        }
        let counts = self.dimension_done.lock().unwrap_or_else(|e| e.into_inner());
        Self::completed(&counts, name) as f32 / total as f32
    }

    fn completed(counts: &DimensionCounts, name: &str) -> usize {
        counts.get(name).map_or(0, |n| n.load(Ordering::Relaxed))
    }

    /// Cumulative chunk counts for the screen's snapshot of `done`. All
    /// custom dimensions have the same colour and run after the built-ins.
    /// Round only the edges so even many small dimensions fill the bar.
    pub fn bar_ends(&self, done: usize) -> impl Iterator<Item = (u32, usize)> {
        let mut end = 0;
        let counts = self.dimension_done.lock().unwrap_or_else(|e| e.into_inner());
        DIMENSIONS
            .map(|d| {
                end = (end + Self::completed(&counts, d.name())).min(done);
                (dimension_colour(d), end)
            })
            .into_iter()
            .chain([(CUSTOM_DIMENSION_COLOUR, done)])
    }

    /// `getTotalProgress`.
    pub fn total_progress(&self) -> f32 {
        let total = self.total();
        if total == 0 { 0.0 } else { (self.converted() + self.skipped()) as f32 / total as f32 }
    }

    /// The job's thread is done: it has stopped writing and released the
    /// session lock (the stage is set after both).
    pub fn finished(&self) -> bool {
        matches!(self.stage(), Stage::Finished | Stage::Failed | Stage::Canceled)
    }

    fn done(&self, dimension: &AtomicUsize, converted: bool) {
        dimension.fetch_add(1, Ordering::Relaxed);
        let counter = if converted { &self.converted } else { &self.skipped };
        counter.fetch_add(1, Ordering::Release);
    }
}

/// A dimension's folder under the world's.
pub fn dimension_dir(world: &Path, d: Dimension) -> PathBuf {
    match d {
        Dimension::Overworld => world.to_path_buf(),
        Dimension::Nether => world.join("nether"),
        Dimension::End => world.join("end"),
        Dimension::Custom(_) => {
            crate::world::storage::custom_dimension_path(world, d.name()).expect("validated dimension id")
        }
    }
}

/// Starts optimizing the world in `dir` on a thread of its own.
pub fn start(dir: PathBuf, erase_cache: bool) -> Arc<Progress> {
    start_with(dir, erase_cache, Arc::new(Progress::default()))
}

/// [`start`], reporting to `progress` (which may have a [`Hook`] set).
pub fn start_with(dir: PathBuf, erase_cache: bool, progress: Arc<Progress>) -> Arc<Progress> {
    progress.begin();
    let job = progress.clone();
    std::thread::Builder::new()
        .name("World Upgrader".into())
        .spawn(move || {
            // Java's uncaught exception handler: a panic fails the job
            // (so nothing waits for it forever).
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_job(&dir, erase_cache, &job)))
                .unwrap_or_else(|_| Err("the world upgrader stopped unexpectedly".to_string()));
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
                    *job.error.lock().unwrap_or_else(|e| e.into_inner()) = Some(e);
                    job.set_stage(Stage::Failed);
                }
            }
        })
        .expect("spawn the world upgrader");
    progress
}

/// A saved dimension can be checked without constructing a generator for it.
struct Plan {
    name: String,
    storage: Storage,
    positions: Vec<glam::IVec3>,
    checkpoint: Checkpoint,
    legacy: Option<Dimension>,
}

/// Optimizes the world in `dir` (see the module notes), reporting to
/// `progress`. Blocks until it is done or canceled; the session lock is
/// released when it returns.
pub fn run(dir: &Path, erase_cache: bool, progress: &Progress) -> Result<(), String> {
    progress.begin();
    run_job(dir, erase_cache, progress)
}

fn run_job(dir: &Path, erase_cache: bool, progress: &Progress) -> Result<(), String> {
    let mut custom = BTreeMap::new();
    if let Some(link) = storage::scan_save_folders(dir, |id, folder| {
        custom.insert(id.to_owned(), folder.to_owned());
    })
    .map_err(|e| format!("couldn't inspect dimension folders: {e}"))?
    {
        return Err(format!("{} is a symbolic link, so the world isn't changed", link.display()));
    }
    let root = Storage::new(dir);
    let _lock = root.lock().map_err(|e| format!("the world is open elsewhere: {e}"))?;
    let root_level = root.load_level().map_err(|e| format!("couldn't read the level file: {e}"))?;
    let generation = Generation::from_prop(root_level.props.get(Generation::KEY).map(String::as_str));
    let options = WorldOptions::from_props(&root_level.props)
        .map_err(|e| format!("this version can't read or generate the kind of world it is ({e})"))?;
    let generator = std::cell::LazyCell::new(|| {
        Generator::with_options(root_level.seed, Dimension::Overworld, generation, Arc::new(options))
    });
    // Counting: every chunk of `chunks.bin` and every region record.
    let mut plans = Vec::new();
    let mut total = 0;
    for d in DIMENSIONS {
        if progress.canceled() {
            return Ok(());
        }
        let storage = Storage::new(dimension_dir(dir, d));
        if d != Dimension::Overworld && !storage.exists() {
            continue;
        }
        let legacy = storage.load_chunks().map_err(|e| format!("{}: {e}", d.name()))?;
        let positions = region_positions(&storage, d.name())?;
        total += legacy.len() + positions.iter().filter(|p| !legacy.contains_key(p)).count();
        plans.push(Plan {
            name: d.name().to_owned(),
            storage,
            positions,
            checkpoint: Checkpoint::Dimension(d),
            legacy: (!legacy.is_empty()).then_some(d),
        });
    }
    for (name, folder) in custom {
        if progress.canceled() {
            return Ok(());
        }
        let storage = Storage::new(folder);
        let positions = region_positions(&storage, &name)?;
        total += positions.len();
        plans.push(Plan { name, storage, positions, checkpoint: Checkpoint::CustomDimension, legacy: None });
    }
    let counts = Arc::new(plans.iter().map(|p| (p.name.clone(), AtomicUsize::new(0))).collect::<DimensionCounts>());
    *progress.dimension_done.lock().unwrap_or_else(|e| e.into_inner()) = Arc::clone(&counts);
    // A frame may span the change from counting to upgrading. Publish only
    // the final total so it can never see more completed chunks than that.
    progress.total.store(total, Ordering::Release);
    progress.set_stage(Stage::Upgrading);
    let _ = erase_cache; // Nothing cached is saved (module notes).
    for Plan { name, storage, mut positions, checkpoint, legacy } in plans {
        // A safe boundary: no later dimension starts after Cancel.
        if progress.canceled() {
            return Ok(());
        }
        progress.checkpoint(checkpoint);
        let done = &counts[&name];
        let migrated = if let Some(d) = legacy {
            match migrate(&storage, d, &generator, progress)? {
                Some(moved) => moved,
                // Canceled before its first write: nothing changed.
                None => return Ok(()),
            }
        } else {
            Default::default()
        };
        for _ in 0..migrated.len() {
            progress.done(done, true);
        }
        // Every record counted before (the migration's own are new and
        // current): read back and checked.
        if positions.is_empty() || progress.canceled() {
            continue;
        }
        let store = open_regions(&storage, &name)?;
        positions.sort_unstable_by_key(|p| (p.y, p.z, p.x));
        for p in positions {
            if progress.canceled() {
                return Ok(());
            }
            if migrated.contains(&p) {
                continue;
            }
            if store.read(p).is_none() {
                log::warn!("{name}: chunk {p} couldn't be read; skipped");
            }
            progress.done(done, false);
        }
    }
    progress.set_stage(Stage::Finishing);
    Ok(())
}

/// The chunk positions a dimension's region files hold.
fn region_positions(storage: &Storage, name: &str) -> Result<Vec<glam::IVec3>, String> {
    let store = open_regions(storage, name)?;
    Ok(store.stored_at_open().iter().copied().collect())
}

fn open_regions(storage: &Storage, name: &str) -> Result<RegionStore, String> {
    // Read-only RegionStore opens don't check their parent folders.
    storage::refuse_linked(storage.dir()).map_err(|e| format!("{name}: {e}"))?;
    let (store, damage) =
        RegionStore::open(storage.dir().join(REGION_DIR), false).map_err(|e| format!("{name}: region files: {e}"))?;
    for notice in damage {
        log::warn!("{}", notice.notice(name));
    }
    Ok(store)
}

/// Moves a dimension's `chunks.bin` and its level file's chunk state into
/// region records, as the game's first save with region storage does
/// (`Game::save_regions`, `Game::restore_dimension`,
/// `Game::dimension_props`). Returns the chunks it moved, or `None` if
/// Cancel came before its first write (nothing is written then). Once the
/// writes begin they are one transaction, finished whatever Cancel says.
fn migrate(
    storage: &Storage,
    d: Dimension,
    overworld: &Generator,
    progress: &Progress,
) -> Result<Option<rustc_hash::FxHashSet<glam::IVec3>>, String> {
    let level = storage.load_level().map_err(|e| format!("{}: level file: {e}", d.name()))?;
    let chunks = storage.load_chunks().map_err(|e| format!("{}: chunks: {e}", d.name()))?;
    let moved: rustc_hash::FxHashSet<_> = chunks.keys().copied().collect();
    let generator = Arc::new(overworld.sibling(d));
    let mut world = World::new_headless(generator, chunks, 1);
    let (store, damage) = RegionStore::open(storage.dir().join(REGION_DIR), true)
        .map_err(|e| format!("{}: region files: {e}", d.name()))?;
    if let Some(damage) = damage.first() {
        return Err(damage.notice(d.name()));
    }
    let owned = level.props.get(REGION_KEY).map(|t| World::parse_region_chunks(t));
    let saved_generation = level.props.get(GENERATION_KEY).and_then(|g| g.parse().ok()).unwrap_or(0);
    world.attach_regions(store, owned, saved_generation, true);
    let mut entities = Entities::new(world.generator.seed);
    restore(&mut world, &mut entities, &level.props);
    // The last safe boundary before the transaction: everything so far only
    // read.
    if progress.canceled() {
        return Ok(None);
    }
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
    progress.checkpoint(Checkpoint::Committing(d));
    world.flush_regions().map_err(|e| format!("{}: {e}", d.name()))?;
    if let Some(e) = world.take_region_errors().first() {
        return Err(format!("{}: {e}", d.name()));
    }
    Ok(Some(moved))
}

/// A system's state from its level file key, and back.
type LoadState = fn(&mut World, &str);
type SaveState = fn(&World) -> String;

/// A dimension's block entity, tick and entity state from its level file
/// (`Game::restore_dimension`'s loads, every system).
fn restore(world: &mut World, entities: &mut Entities, props: &BTreeMap<String, String>) {
    let get = |k: &str| props.get(k).map(String::as_str);
    let loads: [(&str, LoadState); 27] = [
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
        ("jigsaws", World::load_jigsaws),
        ("command_blocks", World::load_command_blocks),
        ("structure_blocks", World::load_structure_blocks),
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
    if world.has_jigsaws() {
        props.insert("jigsaws".to_string(), world.jigsaws_to_string());
    }
    // v1.5 Track 4: only once a command block stands in the level.
    if world.has_command_blocks() {
        props.insert("command_blocks".to_string(), world.command_blocks_to_string());
    }
    if world.has_structure_blocks() {
        props.insert("structure_blocks".into(), world.structure_blocks_to_string());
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
