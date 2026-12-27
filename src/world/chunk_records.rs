//! What a chunk keeps on disk once it unloads (v1.0 Track 3b, owner
//! decision 2026-11-26): its blocks, block entities, scheduled fluid and
//! fire ticks and entities, in its [region](super::region) record. Java
//! 26.3 does the same in `ChunkMap.save` (blocks, block entities and
//! ticks), `EntityStorage.storeEntities` (entities) and
//! `ChunkMap.scheduleUnload`, and reads them back in `ChunkMap.readChunk`.
//!
//! A world opened with region storage ([`World::attach_regions`]) keeps in
//! memory only what its loaded chunks own. When a chunk unloads, its blocks
//! (if the player changed them), its block entity state and its ticks are
//! taken out of the world's tables and queued as its record; the entity pass
//! then stores its entities there too. When the chunk loads again, the
//! worker that would generate it reads the record first: blocks come from
//! it, or from the generator if it has none, and the rest goes back into the
//! tables. A world without region storage keeps every unloaded chunk in
//! memory, as before (tests, benchmarks and LAN replicas).
//!
//! The level file still holds the loaded chunks' state when the game saves
//! (`level.txt` keys, as before 1.0), and `region_chunks` names the chunks it
//! holds it for. Such a chunk's record keeps its blocks and their fire
//! schedules. The level file supplies the rest until the chunk unloads
//! and its whole record is written again. A world saved before region
//! storage has no `region_chunks`, so its level file holds
//! every chunk's state until the first save moves the unloaded ones into
//! records ("owns all"). Autosaves write changed blocks and refresh live
//! fire delays. The I/O thread writes the level file after every record
//! queued before it, so it never names a record that isn't on disk.
//!
//! Each level file save has a generation (`save_generation`), and every
//! record the world writes, and the header of its region file, carries the
//! generation of the level file save it goes with: the next one, for
//! records written between saves. A region file newer than the level file
//! was written by a session that stopped before its next level file was
//! written. Its entities may have left a chunk the level file holds, so
//! the level file still has them too: opening such a world reads those
//! records, and their entities replace the level file's copies (the
//! records are the newer copies), so each is restored once.

use std::collections::{BTreeMap, BTreeSet};

use glam::IVec3;
use rustc_hash::{FxHashMap, FxHashSet};

use super::chunk::chunk_of;
use super::falling::FallingBlock;
use super::region::{ChunkRecord, FirePatch, Patch, Props, RegionStore, StateParts};
use super::{RecordStatus, World};

/// The level file key naming the chunks whose state the level file holds.
pub const REGION_KEY: &str = "region_chunks";
/// The level file key holding the loaded chunks' scheduled fluid ticks.
pub const FLUID_TICKS_KEY: &str = "fluid_ticks";
/// Unprocessed generated source water and bases at a vertical chunk seam.
pub const BUBBLE_EDGES_KEY: &str = "bubble_edges";
/// The level file key holding its save's generation (see the module
/// documentation).
pub const GENERATION_KEY: &str = "save_generation";

type At<'a> = &'a dyn Fn(IVec3) -> bool;
type Out = FxHashMap<IVec3, Props>;

/// A table of per-position state that belongs to the chunk holding the
/// position.
pub(super) trait Owned: Default {
    /// Moves out the entries in chunks `at` accepts.
    fn take_where(&mut self, at: At) -> Self;
    /// The entries, by chunk.
    fn by_chunk(self) -> FxHashMap<IVec3, Self>;
    /// Adds `other`'s entries (a chunk's, loading).
    fn merge(&mut self, other: Self);
    /// Temporarily exclude generated entries from a level snapshot. Most
    /// tables are keyed by position, so merging puts them right back.
    fn hide(&mut self, at: At) -> Self {
        self.take_where(at)
    }
    fn reveal(&mut self, saved: Self) {
        self.merge(saved);
    }
}

impl<T> Owned for FxHashMap<IVec3, T> {
    fn take_where(&mut self, at: At) -> Self {
        if self.is_empty() {
            return Self::default();
        }
        self.extract_if(|p, _| at(chunk_of(*p))).collect()
    }
    fn by_chunk(self) -> FxHashMap<IVec3, Self> {
        let mut out: FxHashMap<IVec3, Self> = FxHashMap::default();
        for (p, v) in self {
            out.entry(chunk_of(p)).or_default().insert(p, v);
        }
        out
    }
    fn merge(&mut self, other: Self) {
        self.extend(other);
    }
}

impl<T> Owned for BTreeMap<[i32; 3], T> {
    fn take_where(&mut self, at: At) -> Self {
        if !self.keys().any(|p| at(chunk_of(IVec3::from_array(*p)))) {
            return Self::default();
        }
        let (taken, kept) = std::mem::take(self).into_iter().partition(|(p, _)| at(chunk_of(IVec3::from_array(*p))));
        *self = kept;
        taken
    }
    fn by_chunk(self) -> FxHashMap<IVec3, Self> {
        let mut out: FxHashMap<IVec3, Self> = FxHashMap::default();
        for (p, v) in self {
            out.entry(chunk_of(IVec3::from_array(p))).or_default().insert(p, v);
        }
        out
    }
    fn merge(&mut self, other: Self) {
        self.extend(other);
    }
}

impl Owned for BTreeSet<[i32; 3]> {
    fn take_where(&mut self, at: At) -> Self {
        if !self.iter().any(|p| at(chunk_of(IVec3::from_array(*p)))) {
            return Self::default();
        }
        let (taken, kept) = std::mem::take(self).into_iter().partition(|p| at(chunk_of(IVec3::from_array(*p))));
        *self = kept;
        taken
    }
    fn by_chunk(self) -> FxHashMap<IVec3, Self> {
        let mut out: FxHashMap<IVec3, Self> = FxHashMap::default();
        for p in self {
            out.entry(chunk_of(IVec3::from_array(p))).or_default().insert(p);
        }
        out
    }
    fn merge(&mut self, other: Self) {
        self.extend(other);
    }
}

/// Lists of scheduled cells keep their order: each chunk's entries stay in
/// the order they had, and a loading chunk's go after the others.
impl<T: Clone> Owned for Vec<(IVec3, T)> {
    // A save must leave the order across chunks intact too.
    fn hide(&mut self, at: At) -> Self {
        let kept = self.iter().filter(|(p, _)| !at(chunk_of(*p))).cloned().collect();
        std::mem::replace(self, kept)
    }
    fn reveal(&mut self, saved: Self) {
        *self = saved;
    }
    fn take_where(&mut self, at: At) -> Self {
        if !self.iter().any(|(p, _)| at(chunk_of(*p))) {
            return Self::default();
        }
        let (taken, kept) = std::mem::take(self).into_iter().partition(|(p, _)| at(chunk_of(*p)));
        *self = kept;
        taken
    }
    fn by_chunk(self) -> FxHashMap<IVec3, Self> {
        let mut out: FxHashMap<IVec3, Self> = FxHashMap::default();
        for (p, v) in self {
            out.entry(chunk_of(p)).or_default().push((p, v));
        }
        out
    }
    fn merge(&mut self, other: Self) {
        self.extend(other);
    }
}

impl Owned for FxHashSet<IVec3> {
    fn take_where(&mut self, at: At) -> Self {
        if self.is_empty() {
            return Self::default();
        }
        self.extract_if(|p| at(chunk_of(*p))).collect()
    }
    fn by_chunk(self) -> FxHashMap<IVec3, Self> {
        let mut out: FxHashMap<IVec3, Self> = FxHashMap::default();
        for p in self {
            out.entry(chunk_of(p)).or_default().insert(p);
        }
        out
    }
    fn merge(&mut self, other: Self) {
        self.extend(other);
    }
}

impl Owned for Vec<IVec3> {
    fn hide(&mut self, at: At) -> Self {
        let kept = self.iter().copied().filter(|p| !at(chunk_of(*p))).collect();
        std::mem::replace(self, kept)
    }
    fn reveal(&mut self, saved: Self) {
        *self = saved;
    }
    fn take_where(&mut self, at: At) -> Self {
        if !self.iter().any(|p| at(chunk_of(*p))) {
            return Self::default();
        }
        let (taken, kept) = std::mem::take(self).into_iter().partition(|p| at(chunk_of(*p)));
        *self = kept;
        taken
    }
    fn by_chunk(self) -> FxHashMap<IVec3, Self> {
        let mut out: FxHashMap<IVec3, Self> = FxHashMap::default();
        for p in self {
            out.entry(chunk_of(p)).or_default().push(p);
        }
        out
    }
    fn merge(&mut self, other: Self) {
        self.extend(other);
    }
}

/// One block entity system: its level file key, and how to take a set of
/// chunks' entries out as that key's text (one text per chunk) and put a
/// chunk's text back.
struct System {
    key: &'static str,
    take: fn(&mut World, At, &mut Out),
    load: fn(&mut World, &str, IVec3),
    filtered: Option<fn(&mut World, At) -> String>,
}

/// A system whose state is the listed tables. Taking a chunk's entries
/// swaps them in for the whole tables and runs the system's own level file
/// writer, so a record holds exactly the text the level file would; loading
/// runs its reader on empty tables and merges what it read. `$all` and
/// `$part` name each table's temporaries. A reader that needs to check
/// ownership of legacy entries can request the chunk position.
macro_rules! system {
    ($key:literal, $save:ident, $load:ident $(($pos:ident))?, [$($all:ident $part:ident: $($f:ident).+),+ $(,)?]) => {
        System {
            key: $key,
            filtered: Some(|w, at| {
                $(let $part = Owned::hide(&mut w$(.$f)+, at);)+
                let text = w.$save();
                $(Owned::reveal(&mut w$(.$f)+, $part);)+
                text
            }),
            take: |w: &mut World, at: At, out: &mut Out| {
                $(let mut $all = Owned::by_chunk(Owned::take_where(&mut w$(.$f)+, at));)+
                let mut chunks: Vec<IVec3> = Vec::new();
                $(chunks.extend($all.keys().copied());)+
                chunks.sort_unstable_by_key(|c| (c.x, c.y, c.z));
                chunks.dedup();
                for c in chunks {
                    $(
                        let mut $part = $all.remove(&c).unwrap_or_default();
                        std::mem::swap(&mut w$(.$f)+, &mut $part);
                    )+
                    let text = w.$save();
                    $(std::mem::swap(&mut w$(.$f)+, &mut $part);)+
                    out.entry(c).or_default().push(($key.to_string(), text));
                }
            },
            load: |w: &mut World, text: &str, _chunk| {
                $(
                    let mut $part = Default::default();
                    std::mem::swap(&mut w$(.$f)+, &mut $part);
                )+
                $(let $pos = _chunk;)?
                w.$load(text $(, $pos)?);
                $(
                    std::mem::swap(&mut w$(.$f)+, &mut $part);
                    Owned::merge(&mut w$(.$f)+, $part);
                )+
            },
        }
    };
}

/// Every block entity system a chunk record holds, in the order they are
/// restored (the order `Game::restore_dimension` loads the level file in).
/// Redstone and hopper scheduling (`redstone`, `automation`) stay in the
/// level file: they are scheduled ticks with a world-wide clock.
fn systems() -> [System; 25] {
    [
        // Falling entities can move into an unloaded row independently of
        // its blocks. They aren't generated block entities.
        System { key: "falling", take: take_falling, load: |w, text, _| load_falling(w, text), filtered: None },
        // Ordinary ticks have their own record fields. Only an incomplete
        // pair of vertical rows can need the optional generation masks.
        system!("bubble_edges", bubble_edges_to_string, load_bubble_edges(pos), [a b: fluids.bubble_edges]),
        system!("brewing", brewing_stands_to_string, load_brewing_stands, [a b: brewing_stands]),
        system!("furnaces", furnaces_to_string, load_furnaces, [a b: furnaces]),
        system!("chests", chests_to_string, load_chests, [a b: chests, c d: chest_positions]),
        system!("archaeology", archaeology_to_string, load_archaeology, [a b: archaeology]),
        system!("jukeboxes", jukeboxes_to_string, load_jukeboxes, [a b: jukeboxes.boxes]),
        system!(
            "beehives",
            beehives_to_string,
            load_beehive_record(pos),
            [a b: beehives.hives, c d: beehives.pending, e f: beehives.flowers]
        ),
        system!("creaking_hearts", creaking_hearts_to_string, load_creaking_hearts, [a b: creaking_hearts]),
        system!("sculk", sculk_to_string, load_sculk, [a b: sculk.entities]),
        system!(
            "copper_golem_statues",
            copper_golem_statues_to_string,
            load_copper_golem_statues,
            [a b: copper_golem_names]
        ),
        system!("trial", trial_to_string, load_trial, [a b: trial.spawners, c d: trial.vaults, e f: trial.generated]),
        system!(
            "wood",
            wood_to_string,
            load_wood,
            [a b: wood.signs, c d: wood.shelves, e f: wood.bookshelves, g h: wood.sign_revisions]
        ),
        system!("spawners", spawners_to_string, load_spawners, [a b: spawners]),
        system!(
            "utilities",
            utilities_to_string,
            load_utilities,
            [a b: utilities.campfires, c d: utilities.decorated, e f: utilities.drips, g h: utilities.tilts, i j: utilities.sherds]
        ),
        system!(
            "workstations",
            workstations_to_string,
            load_workstations,
            [a b: workstations.banners, c d: workstations.lecterns]
        ),
        system!("beacons", beacons_to_string, load_beacons, [a b: beacons.beacons]),
        system!("conduits", conduits_to_string, load_conduits, [a b: conduits.conduits]),
        system!("crafters", crafters_to_string, load_crafters, [a b: crafters.map, c d: crafters.active]),
        system!("jigsaws", jigsaws_to_string, load_jigsaws, [a b: jigsaws]),
        // v1.5 Track 4.
        system!(
            "command_blocks",
            command_blocks_to_string,
            load_command_blocks,
            [a b: command_blocks.map, c d: command_blocks.placed]
        ),
        // The records own their pending pulses. Update the level-wide order
        // index as they leave and rejoin, sharing one queue limit on load.
        System {
            key: "structure_blocks",
            filtered: Some(World::filtered_structure_blocks),
            take: |w, at, out| {
                for (c, text) in w.structure_blocks.take_chunks(at) {
                    out.entry(c).or_default().push(("structure_blocks".into(), text));
                }
            },
            load: |w, text, _| w.load_structure_blocks(text),
        },
        system!("potent_sulfur", potent_sulfur_to_string, load_potent_sulfur, [a b: potent_sulfur.cells]),
        // v1.0 final F9: legacy walls waiting for a neighbouring chunk.
        system!("legacy_walls", legacy_walls_to_string, load_legacy_walls, [a b: legacy_walls]),
        // R18: chunk inhabited time (`InhabitedTime`).
        system!("inhabited", inhabited_to_string, load_inhabited, [a b: inhabited]),
    ]
}

/// Falling blocks stored in unloaded chunks (Java keeps them with the
/// chunk's entities), keyed by their chunk.
fn take_falling(w: &mut World, at: At, out: &mut Out) {
    if w.stored_falling.is_empty() {
        return;
    }
    // An unread row without level ownership won't get an eviction
    // patch. Leave real entities passing through it in the level file.
    let taken: Vec<_> = w
        .stored_falling
        .keys()
        .copied()
        .filter(|&c| {
            at(c)
                && (w.level_owns(c) || w.chunks.get(&c).is_none_or(|s| s.modified || s.record != RecordStatus::Unread))
        })
        .collect();
    for c in taken {
        let blocks = w.stored_falling.remove(&c).unwrap();
        let live = std::mem::take(&mut w.falling);
        let stored = std::mem::replace(&mut w.stored_falling, [(c, blocks)].into_iter().collect());
        // v1.0 round 2 R1: the record keeps the blocks' motion on a second line.
        let text = format!("{}\n{}", w.falling_to_string(), w.falling_motion_to_string());
        w.falling = live;
        w.stored_falling = stored;
        out.entry(c).or_default().push(("falling".to_string(), text));
    }
}

fn record_falls(text: &str) -> impl Iterator<Item = FallingBlock> {
    let (blocks, motion) = text.split_once('\n').unwrap_or((text, ""));
    FallingBlock::entries(blocks, motion).into_iter().flatten()
}

fn load_falling(w: &mut World, text: &str) {
    for block in record_falls(text) {
        w.restore_falling(block);
    }
}

/// Region storage bookkeeping (see the module documentation).
#[derive(Default)]
pub(super) struct Records {
    /// The level file holds every chunk's state: a world saved before
    /// region storage, until its first save.
    owns_all: bool,
    /// Chunks whose state the level file holds (it named them when it was
    /// saved, or they have loaded since without their record's state).
    level_owned: FxHashSet<IVec3>,
    /// Unmodified fallback rows excluded from the current level snapshot.
    provisional: FxHashSet<IVec3>,
    /// With `owns_all`: chunks whose whole record was written since.
    released: FxHashSet<IVec3>,
    /// Restored entity batches, for the entity pass.
    entities: Vec<(IVec3, Vec<Props>)>,
    /// Records queued by unloading chunks this session.
    pub(super) evicted: u64,
    /// Records are read but never written (scripted runs): unloaded chunks
    /// stay in memory as without region storage.
    read_only: bool,
    /// The generation of the last level file save queued (or loaded).
    generation: u64,
    /// The level file that supplied the initial state. The next write
    /// must also advance past any newer records from an interrupted save.
    level_generation: u64,
    /// Only these level-owned chunks can have a fire snapshot waiting for
    /// the first successful load. Keep pending and failed reads across saves.
    unread_records: FxHashSet<IVec3>,
    /// Entity batches written after the level file by a session that
    /// stopped before its next one: the level file's copies of their
    /// entities are older and go (see the module documentation).
    superseding: Vec<Props>,
    /// Falls also use their existing entity UUID when the level file
    /// carries them alongside an unowned chunk record.
    pub(super) superseding_falling: FxHashSet<crate::entity::holder::Uuid>,
}

impl Records {
    pub(super) fn provisional(&self, c: IVec3) -> bool {
        self.provisional.contains(&c)
    }

    pub(super) fn level_owned_len(&self) -> usize {
        self.level_owned.len()
    }

    pub(super) fn entity_batches(&self) -> usize {
        self.entities.len()
    }
}

impl World {
    /// Keeps this world's unloaded chunks in region storage from now on.
    /// `owned` is the level file's `region_chunks` (`None`: a level file
    /// from before region storage, which holds every chunk's state) and
    /// `generation` its `save_generation` (0 if it has none). Saved
    /// `chunks.bin` chunks that already have blocks in a record are older
    /// than it (a crash after the first save wrote the records) and give way.
    pub fn attach_regions(
        &mut self,
        store: RegionStore,
        owned: Option<FxHashSet<IVec3>>,
        generation: u64,
        writable: bool,
    ) {
        self.structure_blocks.no_corners.clear();
        let stored = store.stored_at_open();
        if !self.saved.is_empty() && !stored.is_empty() {
            let newer: Vec<IVec3> = self
                .saved
                .keys()
                .copied()
                .filter(|p| stored.contains(p) && store.read(*p).is_some_and(|r| r.blocks.is_some()))
                .collect();
            for p in newer {
                self.saved.remove(&p);
            }
        }
        // Records written after the level file, outside the chunks it holds:
        // their entities may also be in it, and are the newer copies.
        let newest = store.generation();
        let mut superseding = Vec::new();
        let mut superseding_falling = FxHashSet::default();
        // v1.6 Track 6 (DEF-03): command blocks placed after the level file
        // in chunks it holds; the level file may have a removed block's
        // settings where they stand.
        let mut placed_later = Vec::new();
        let mut signs_later = Vec::new();
        if let Some(owned) = owned.as_ref().filter(|_| newest > generation) {
            let after = store.chunks_written_after(generation);
            log::warn!("{} chunk records were written after the level file; reading their entities", after.len());
            for pos in after {
                let Some(record) = store.read(pos) else { continue };
                if owned.contains(&pos) {
                    for (key, text) in record.state {
                        match key.as_str() {
                            "jigsaws" => self.load_jigsaws_after(&text, Some(generation)),
                            "command_blocks" => placed_later.push(text),
                            "structure_blocks" => self.load_structures_after(&text, generation),
                            "wood" => signs_later.push(text),
                            _ => {}
                        }
                    }
                } else {
                    superseding.extend(record.entities.into_iter().filter(|b| !b.is_empty()));
                    for (key, text) in record.state {
                        if key == "falling" {
                            superseding_falling
                                .extend(record_falls(&text).map(|f| f.identity.uuid).filter(|u| u.is_some()));
                        }
                    }
                }
            }
        }
        for text in placed_later {
            self.load_command_blocks_placed_after(&text, Some(generation));
        }
        // A sign can also run commands. Its newer record must take
        // precedence over the level file in the same way.
        for text in signs_later {
            self.load_signs_after(&text, generation);
        }
        let unread_records = owned
            .as_ref()
            .filter(|_| writable)
            .map(|held| held.intersection(stored).copied().collect())
            .unwrap_or_default();
        let mut store = store;
        // Only a level file from before region storage needs the list, at
        // its first save.
        if owned.is_some() || !writable {
            store.forget_stored_at_open();
        }
        self.region_records = Records {
            owns_all: owned.is_none(),
            level_owned: owned.unwrap_or_default(),
            read_only: !writable,
            // Past every generation on disk, so a later level file is newer
            // than all of it.
            generation: generation.max(newest),
            level_generation: generation,
            unread_records,
            superseding,
            superseding_falling,
            ..Default::default()
        };
        self.regions = Some(store);
    }

    /// This world's region storage, if it has any.
    pub fn regions(&self) -> Option<&RegionStore> {
        self.regions.as_ref()
    }

    /// Whether unloading chunks write their records (region storage that
    /// isn't read-only, on a world that isn't a LAN replica).
    pub fn writes_records(&self) -> bool {
        self.regions.is_some() && !self.region_records.read_only && !self.remote
    }

    /// Whether the level file holds this chunk's block entities, fluid
    /// ticks and entities. Fire checks its own generation alongside the blocks.
    pub(super) fn level_owns(&self, pos: IVec3) -> bool {
        (self.region_records.owns_all && !self.region_records.released.contains(&pos))
            || self.region_records.level_owned.contains(&pos)
    }

    /// Whether entities stored in unloaded chunk `pos` stay in memory rather
    /// than going to its record: without region storage, while the chunk is
    /// loading (its record is being read), and while the level file holds
    /// its state (they go with the next save).
    pub fn keeps_entities(&self, pos: IVec3) -> bool {
        !self.writes_records() || self.gen_in_flight.contains(&pos) || self.level_owns(pos)
    }

    /// Whether chunk `pos` is being loaded or generated.
    pub fn chunk_loading(&self, pos: IVec3) -> bool {
        self.gen_in_flight.contains(&pos)
    }

    /// Queues entity batches for unloaded chunks' records, after what each
    /// record already has (Java's `EntityStorage.storeEntities`).
    pub fn store_entities(&mut self, batches: Vec<(IVec3, Props)>) {
        if !self.writes_records() {
            return;
        }
        let generation = self.region_records.generation.saturating_add(1);
        let Some(store) = &self.regions else { return };
        store.queue(
            batches
                .into_iter()
                .map(|(pos, batch)| (pos, Patch { append: vec![batch], generation, ..Default::default() })),
        );
    }

    /// A command may need the identities of objects that just loaded
    /// before the next regular entity pass.
    pub(crate) fn has_entity_loads(&self) -> bool {
        !self.entity_loads.is_empty() || !self.region_records.entities.is_empty()
    }

    /// Entity batches of chunks that loaded from records since the last
    /// call, for the entity pass to bring back.
    pub fn take_entity_records(&mut self) -> Vec<(IVec3, Vec<Props>)> {
        std::mem::take(&mut self.region_records.entities)
    }

    /// Entity batches whose entities replace the level file's copies (see
    /// the module documentation), once, for the entity pass.
    pub fn take_superseding_entities(&mut self) -> Vec<Props> {
        std::mem::take(&mut self.region_records.superseding)
    }

    /// The `save_generation` text: the generation of the last level file
    /// save queued.
    pub fn save_generation(&self) -> u64 {
        self.region_records.generation
    }

    /// Takes the block entity, falling block and fluid state of the
    /// chunks `at` accepts out of the world's tables, by chunk. Fluid cells
    /// are kept only for chunks the player changed (or `keep_fluids`
    /// accepts): generating a chunk again wakes its own.
    fn take_chunk_state(&mut self, at: At, keep_fluids: At) -> FxHashMap<IVec3, StateParts> {
        let mut texts: Out = FxHashMap::default();
        for system in systems() {
            (system.take)(self, at, &mut texts);
        }
        let mut out: FxHashMap<IVec3, StateParts> = FxHashMap::default();
        for (c, state) in texts {
            out.entry(c).or_default().state = state;
        }
        for (c, (water, lava, bubbles)) in self.take_fluid_cells(at) {
            if keep_fluids(c) {
                let parts = out.entry(c).or_default();
                parts.water = water;
                parts.lava = lava;
                parts.bubbles = bubbles;
            }
        }
        out
    }

    /// Queues the records of loaded chunks about to unload (Java's
    /// `ChunkMap.scheduleUnload`): their blocks if changed, block entities,
    /// ticks, and no entities (the entity pass stores those next).
    pub(super) fn evict_chunks(&mut self, chunks: &[IVec3]) {
        if chunks.is_empty() {
            return;
        }
        let set: FxHashSet<IVec3> = chunks.iter().copied().collect();
        // v1.14 Track 2: the leaves of changes that still wait.
        self.finish_leaves_in(&set);
        if !self.writes_records() {
            return;
        }
        for &pos in chunks {
            self.store_falling(pos);
        }
        let modified: FxHashSet<IVec3> =
            chunks.iter().copied().filter(|p| self.chunks.get(p).is_some_and(|s| s.modified)).collect();
        let mut state = self.take_chunk_state(&|c| set.contains(&c), &|c| modified.contains(&c));
        let mut fires = self.saved_fires(&|c| set.contains(&c), true);
        let mut patches = Vec::new();
        let generation = self.region_records.generation.saturating_add(1);
        for &pos in chunks {
            let Some(slot) = self.chunks.get(&pos) else { continue };
            let mut parts = state.remove(&pos).unwrap_or_default();
            if let Some(saved) = fires.remove(&pos) {
                saved.store(&mut parts, generation);
            }
            // An unread region may own a complete record. Generated state
            // cannot replace its blocks, timers, block entities or mobs.
            let unread = !slot.modified && slot.record == RecordStatus::Unread;
            if unread && !self.level_owns(pos) {
                continue;
            }
            // The record takes over the level file's state.
            self.region_records.level_owned.remove(&pos);
            if self.region_records.owns_all {
                self.region_records.released.insert(pos);
            }
            if !slot.modified && slot.record == RecordStatus::Missing && parts.is_empty() {
                continue;
            }
            // A failed read still needs to transfer level-owned state,
            // even if empty. Merge it without erasing edits or newer fires.
            let (blocks, fire) = if unread {
                (None, FirePatch::FromLevel(self.region_records.level_generation))
            } else {
                (Some(slot.modified.then(|| slot.data.clone())), FirePatch::WithState)
            };
            let unnamed = self.unnamed.remove(&pos);
            patches.push((
                pos,
                Patch {
                    blocks,
                    unnamed,
                    state: Some(parts),
                    fire,
                    entities: Some(Vec::new()),
                    append: Vec::new(),
                    generation,
                },
            ));
        }
        self.region_records.evicted += patches.len() as u64;
        if let Some(store) = &self.regions {
            store.queue(patches);
        }
    }

    /// Puts a loading chunk's record back into the world's tables (Java's
    /// `ChunkMap.readChunk`): its block entities, ticks and entities, unless
    /// the level file holds them.
    pub(super) fn restore_record(&mut self, pos: IVec3, record: ChunkRecord) {
        let owned = self.level_owns(pos);
        self.restore_fires(pos, &record, owned.then_some(self.region_records.level_generation));
        if owned {
            return;
        }
        let ChunkRecord { state, water, lava, bubbles, entities, .. } = record;
        if !state.is_empty() {
            for system in systems() {
                for (_, text) in state.iter().filter(|(k, _)| k == system.key) {
                    (system.load)(self, text, pos);
                }
            }
        }
        self.suspend_fluid_cells(pos, water, lava, bubbles);
        if entities.iter().any(|b| !b.is_empty()) {
            self.region_records.entities.push((pos, entities));
        }
    }

    /// The region side of a save. `stored` are the entities stored in
    /// unloaded chunks (all of them but those of chunks still loading). What
    /// the level file held for chunks that aren't loaded goes into their
    /// records (the first save of a world from before region storage moves
    /// it all). Loaded chunks write changed blocks and the remaining
    /// delays of live fires. Returns how many records were queued.
    /// Afterwards the level file holds exactly the loaded chunks' state,
    /// [`World::region_chunks_to_string`] names them and
    /// [`World::save_generation`] is this save's.
    pub fn save_records(&mut self, stored: Vec<(IVec3, Props)>) -> usize {
        if !self.writes_records() {
            return 0;
        }
        // v1.14 Track 2: the leaves of the last tick's changes.
        self.finish_leaves();
        let loaded: FxHashSet<IVec3> = self.chunks.keys().copied().collect();
        let loading = self.gen_in_flight.clone();
        let orphan = |c: IVec3| !loaded.contains(&c) && !loading.contains(&c);
        let level_owned = std::mem::take(&mut self.region_records.level_owned);
        let owns_all = self.region_records.owns_all;
        let released = std::mem::take(&mut self.region_records.released);
        let owns = |c: IVec3| (owns_all && !released.contains(&c)) || level_owned.contains(&c);
        let generation = self.region_records.generation.saturating_add(1);
        let mut patches: FxHashMap<IVec3, Patch> = FxHashMap::default();
        // Every chunk the level file held that isn't here: its record gets
        // the level file's state and entities for it (none, if the level
        // file had none), replacing older ones.
        let mut owned: FxHashSet<IVec3> = level_owned.iter().copied().filter(|&c| orphan(c)).collect();
        let mut unread = std::mem::take(&mut self.region_records.unread_records);
        if owns_all {
            let at_open = self.regions.as_ref().map(|s| s.stored_at_open().clone()).unwrap_or_default();
            unread.extend(loading.intersection(&at_open).copied());
            unread.extend(loaded.intersection(&at_open).copied());
            owned.extend(at_open.into_iter().filter(|&c| orphan(c) && !released.contains(&c)));
        }
        for (c, batch) in stored {
            let patch = patches.entry(c).or_default();
            if owns(c) {
                owned.insert(c);
                patch.entities.get_or_insert_with(Vec::new).push(batch);
            } else {
                patch.append.push(batch);
            }
        }
        // A falling block can enter a row the level file doesn't own.
        // Carry it in the level file until that row loads. Claiming the
        // record here would replace its block entities and mobs.
        for (c, parts) in self.take_chunk_state(&|c| orphan(c) && owns(c), &|_| true) {
            owned.insert(c);
            patches.entry(c).or_default().state = Some(parts);
        }
        // Old saves kept idle fires in redstone, even after unloading.
        // A record outside the level's ownership may have other state of
        // its own. Leave those legacy markers alone until the chunk loads.
        for (c, saved) in self.saved_fires(&|c| orphan(c) && owns(c), true) {
            owned.insert(c);
            let parts = patches.entry(c).or_default().state.get_or_insert_with(StateParts::default);
            saved.store(parts, generation);
        }
        let saved: Vec<IVec3> = self.saved.keys().copied().filter(|&c| orphan(c)).collect();
        for c in saved {
            if let Some(data) = self.saved.remove(&c) {
                owned.insert(c);
                let patch = patches.entry(c).or_default();
                patch.blocks = Some(Some(data));
                patch.unnamed = self.unnamed.remove(&c);
            }
        }
        for &c in &owned {
            let patch = patches.entry(c).or_default();
            patch.state.get_or_insert_with(StateParts::default);
            patch.entities.get_or_insert_with(Vec::new);
            if patch.blocks.is_none() {
                patch.fire = FirePatch::FromLevel(self.region_records.level_generation);
            }
        }
        let mut fires = self.saved_fires(&|c| loaded.contains(&c), false);
        let mut now_owned = loaded;
        self.region_records.provisional.clear();
        for (&pos, slot) in self.chunks.iter_mut() {
            if !slot.modified && slot.record == RecordStatus::Unread {
                if owns(pos) {
                    unread.insert(pos);
                } else {
                    // No part of this record has been restored. Claiming it
                    // would hide the on-disk state at the next load.
                    now_owned.remove(&pos);
                    self.region_records.provisional.insert(pos);
                }
                continue;
            }
            // A running fire's delay changes even when its age does not.
            if let Some(mut saved) = fires.remove(&pos) {
                patches.entry(pos).or_default().fire =
                    FirePatch::Save { markers: saved.markers(generation), ticks: saved.ticks };
            }
            if slot.modified && slot.unsaved {
                slot.unsaved = false;
                slot.record = RecordStatus::Present;
                let patch = patches.entry(pos).or_default();
                patch.blocks = Some(Some(slot.data.clone()));
                patch.unnamed = self.unnamed.get(&pos).cloned();
                if matches!(patch.fire, FirePatch::WithState) {
                    // The last fire may have been removed since the record.
                    patch.fire = FirePatch::Save { markers: String::new(), ticks: Vec::new() };
                }
            }
        }
        // From now on the level file holds the loaded chunks' state, and
        // that of chunks still loading whose state it held.
        now_owned.extend(loading.iter().copied().filter(|&c| owns(c)));
        // A worker may still be reading the record, or a failed read may
        // have left an untouched generated row in memory. In either case
        // a restart must not mistake the disk schedule for an older one.
        for &c in unread.intersection(&now_owned) {
            if self.chunks.get(&c).is_some_and(|s| s.modified || s.record != RecordStatus::Unread) {
                continue;
            }
            self.region_records.unread_records.insert(c);
            patches.entry(c).or_default().fire = FirePatch::FromLevel(self.region_records.level_generation);
        }
        // A carried fall can reach a record on eviction before the next
        // level save. Give only these falls a stable identity so recovery
        // can prefer the newer copy even if its position or motion changed.
        for i in 0..self.falling.len() {
            let f = &self.falling[i];
            if !f.identity.uuid.is_some() && !now_owned.contains(&self.entity_chunk(f.pos)) {
                self.falling[i].identity.uuid = crate::entity::holder::new_uuid();
            }
        }
        for (pos, blocks) in &mut self.stored_falling {
            if !now_owned.contains(pos) {
                for f in blocks {
                    if !f.identity.uuid.is_some() {
                        f.identity.uuid = crate::entity::holder::new_uuid();
                    }
                }
            }
        }
        self.region_records.level_owned = now_owned;
        self.region_records.owns_all = false;
        // These records go with the level file this save writes.
        self.region_records.generation = generation;
        for patch in patches.values_mut() {
            patch.generation = self.region_records.generation;
        }
        let n = patches.len();
        if let Some(store) = &mut self.regions {
            store.queue(patches);
            store.forget_stored_at_open();
        }
        n
    }

    /// Complete the level snapshot after [`World::save_records`]. If a read
    /// failed, the level file must omit the same provisional rows as its
    /// ownership list. Otherwise a save before the next visit would move
    /// their generated contents into the real record as orphaned state.
    pub fn save_region_state(&mut self, props: &mut BTreeMap<String, String>) {
        props.insert(REGION_KEY.into(), self.region_chunks_to_string());
        props.insert(GENERATION_KEY.into(), self.save_generation().to_string());
        self.save_fluid_state(props);
        if self.region_records.provisional.is_empty() {
            return;
        }
        let provisional = std::mem::take(&mut self.region_records.provisional);
        for system in systems() {
            if let Some(write) = system.filtered
                && let Some(text) = props.get_mut(system.key)
            {
                *text = write(self, &|c| provisional.contains(&c));
            }
        }
        self.region_records.provisional = provisional;
    }

    /// The `region_chunks` text: the chunks whose state the level file holds.
    pub fn region_chunks_to_string(&self) -> String {
        let mut chunks: Vec<IVec3> = self.region_records.level_owned.iter().copied().collect();
        chunks.sort_unstable_by_key(|c| (c.x, c.y, c.z));
        chunks.iter().map(|c| format!("{},{},{}", c.x, c.y, c.z)).collect::<Vec<_>>().join(";")
    }

    /// Reads [`World::region_chunks_to_string`]'s text.
    pub fn parse_region_chunks(text: &str) -> FxHashSet<IVec3> {
        text.split(';')
            .filter_map(|c| {
                let v: Vec<i32> = c.split(',').filter_map(|n| n.trim().parse().ok()).collect();
                (v.len() == 3).then(|| IVec3::new(v[0], v[1], v[2]))
            })
            .collect()
    }

    /// Waits until every queued record and level file is on disk; the
    /// errors since the last report, if any.
    pub fn flush_regions(&self) -> std::io::Result<()> {
        self.regions.as_ref().map_or(Ok(()), RegionStore::flush)
    }

    /// Record write errors since the last call.
    pub fn take_region_errors(&self) -> Vec<String> {
        self.regions.as_ref().map(RegionStore::take_errors).unwrap_or_default()
    }

    /// Chunks that couldn't be read since the last call, for the player.
    pub fn take_region_notices(&self) -> Vec<String> {
        self.regions.as_ref().map(RegionStore::take_notices).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests;
