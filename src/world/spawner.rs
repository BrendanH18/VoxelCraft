//! Monster spawners: which mob each spawner cage makes. The cages are
//! blocks; this table (like furnaces and chests) remembers their mob, and
//! the entity simulation does the spawning near players (see
//! `entity::Entities`). Fresh chunks also register the spawners and loot
//! chests their structures generated here.

use glam::{DVec3, IVec3};
use serde_json::{Value, json};

use super::World;
use super::block::Block;
use super::chest::is_chest;
use super::chunk::{ChunkData, local_of};
use super::fortress::Feature;
use super::loot::RolledChest;
use super::terrain::Generator;
use crate::entity::MobKind;

/// `BaseSpawner`'s delay before a new spawner's first try, in ticks.
const FIRST_DELAY: u32 = 20;
/// `minSpawnDelay`, which `BaseSpawner.onEventTriggered` makes a client's
/// count start again from.
const MIN_SPAWN_DELAY: u32 = 200;
/// The most cages of each kind one LAN snapshot tells of.
pub const LAN_CAGES: usize = 128;

/// The client's half of `BaseSpawner`: how the mob in a cage is turned, and
/// its own count of the ticks to the next spawn, which sets how fast.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    spin: f64,
    o_spin: f64,
    delay: u32,
    /// How often the spawner has begun a new wait, for a LAN guest to follow.
    waits: u32,
    /// Whether someone was near enough at the last tick for it to do any of
    /// this, and to smoke and burn.
    watched: bool,
}

impl Default for Turn {
    fn default() -> Self {
        Self { spin: 0.0, o_spin: 0.0, delay: FIRST_DELAY, waits: 0, watched: false }
    }
}

impl World {
    /// The mob the spawner at `p` makes, if there is one.
    pub fn spawner(&self, p: IVec3) -> Option<MobKind> {
        self.spawners.get(&p).copied()
    }

    /// Every saved spawner whose loaded cell still holds a cage.
    pub fn spawners(&self) -> Vec<(IVec3, MobKind)> {
        self.spawners
            .iter()
            .filter(|(p, _)| self.get_block(**p) == Some(Block::SPAWNER))
            .map(|(&p, &k)| (p, k))
            .collect()
    }

    /// Sets which mob the spawner at `p` makes (`Spawner.setEntityId`), a new
    /// one that makes none too. Returns whether there is one.
    pub fn set_spawner(&mut self, p: IVec3, kind: MobKind) -> bool {
        if self.get_block(p) != Some(Block::SPAWNER) && !self.spawners.contains_key(&p) {
            return false;
        }
        self.spawners.insert(p, kind);
        true
    }

    /// The cage at `p` as `/clone` puts it there: new, and making `kind` or
    /// nothing, whatever the one it replaces made.
    pub(super) fn renew_spawner(&mut self, p: IVec3, kind: Option<MobKind>) {
        if self.get_block(p) != Some(Block::SPAWNER) {
            return;
        }
        self.cage_turns.remove(&p);
        let old = match kind {
            Some(kind) => self.spawners.insert(p, kind),
            None => self.spawners.remove(&p),
        };
        // Emptied, it's an edit to save, or a structure's cage would have its
        // mob again with its chunk.
        let cpos = super::chunk::chunk_of(p);
        if kind.is_none()
            && old.is_some()
            && let Some(slot) = self.chunks.get_mut(&cpos)
        {
            let slot = if !slot.modified && !self.remote { self.first_chunk_edit(cpos) } else { slot };
            (slot.modified, slot.unsaved) = (true, true);
        }
    }

    /// Keeps the spawner table in step with a block change at `p`. A cage
    /// put down has no mob until it is given one, as Java's new
    /// `SpawnerBlockEntity` has none: it neither spawns nor shows anything.
    pub(super) fn track_spawner(&mut self, p: IVec3, old: Block, new: Block) {
        if old == Block::SPAWNER && new != Block::SPAWNER {
            self.spawners.remove(&p);
            self.cage_turns.remove(&p);
        }
    }

    /// The loaded cages with a mob to show in them, each with how that mob
    /// is turned (`oSpin` and `spin`, at ten degrees a unit).
    pub fn cage_displays(&self) -> impl Iterator<Item = (IVec3, MobKind, f64, f64)> + '_ {
        self.client_ticking().filter_map(|p| {
            let kind = self.spawner(p).filter(|_| self.get_block(p) == Some(Block::SPAWNER))?;
            let turn = self.cage_turns.get(&p).copied().unwrap_or_default();
            Some((p, kind, turn.o_spin, turn.spin))
        })
    }

    /// Whether the cage at `p` has a mob to show and somebody near, as
    /// [`World::tick_cages`] last found: then it smokes and burns.
    pub fn cage_burns(&self, p: IVec3) -> bool {
        self.spawners.contains_key(&p) && self.cage_turns.get(&p).is_some_and(|t| t.watched)
    }

    /// One client tick of the mobs shown in cages (`BaseSpawner.clientTick`,
    /// whose particles `particles::blocks` makes by [`World::cage_burns`]):
    /// `watched` says whether a player is within 16 blocks of a cage's middle,
    /// and only then does its mob turn, the faster the sooner the next spawn is.
    /// A guest's trial spawners turn here too (`TrialSpawner.tickClient`); the
    /// host's do in their own tick.
    pub fn tick_cages(&mut self, watched: impl Fn(DVec3) -> bool) {
        let cages: Vec<IVec3> = self.cage_displays().map(|d| d.0).collect();
        let spawners = &self.spawners;
        self.cage_turns.retain(|p, _| spawners.contains_key(p));
        for p in cages {
            let near = watched(p.as_dvec3() + DVec3::splat(0.5));
            let turn = self.cage_turns.entry(p).or_default();
            turn.o_spin = turn.spin;
            turn.watched = near;
            if near {
                turn.delay = turn.delay.saturating_sub(1);
                turn.spin = (turn.spin + f64::from(1000.0 / (turn.delay as f32 + 200.0))) % 360.0;
            }
        }
        if self.is_remote() {
            let speeds: Vec<_> = self
                .trial_spawner_displays()
                .filter_map(|(p, ..)| Some((p, super::trial::spawner(self.get_block(p)?)?.0.spinning_mob_speed()?)))
                .collect();
            for (p, speed) in speeds {
                let Some(data) = self.trial.spawners.get_mut(&p.to_array()) else { continue };
                data.o_spin = data.spin;
                data.spin = (data.spin + speed / 200.0) % 360.0;
            }
        }
    }

    /// A spawner has begun its next wait (`BaseSpawner.delay`'s block event
    /// 1): its mob slows down again.
    pub fn cage_waits(&mut self, p: IVec3) {
        let turn = self.cage_turns.entry(p).or_default();
        turn.delay = MIN_SPAWN_DELAY;
        turn.waits = turn.waits.wrapping_add(1);
    }

    /// The cages, trial spawners among them, within `radius` of `at` as a
    /// LAN guest is told of them (Java's block entity update tags), and what
    /// of that a change in is worth telling again: at most [`LAN_CAGES`] of
    /// each, nearest first.
    pub fn cages_near(&self, at: DVec3, radius: f64) -> (Value, Value) {
        let nearest = |mut cells: Vec<IVec3>| {
            let far = |p: &IVec3| (p.as_dvec3() + 0.5).distance_squared(at);
            cells.retain(|p| far(p) <= radius * radius);
            cells.sort_unstable_by(|a, b| far(a).total_cmp(&far(b)));
            cells.truncate(LAN_CAGES);
            cells.sort_unstable_by_key(|p| p.to_array());
            cells
        };
        let (mut told, mut key) = (Vec::new(), Vec::new());
        for p in nearest(self.cage_displays().map(|d| d.0).collect()) {
            let turn = self.cage_turns.get(&p).copied().unwrap_or_default();
            let kind = self.spawners[&p].name().replace(' ', "_");
            key.push(json!([p.to_array(), kind, turn.waits]));
            told.push(json!([p.to_array(), kind, turn.waits, turn.delay]));
        }
        let mut trial = Vec::new();
        for p in nearest(self.trial_spawner_displays().map(|d| d.0).collect()) {
            let Some(s) = self.trial_spawner(p) else { continue };
            let kind = s.entity.map(|k| k.name().replace(' ', "_"));
            trial.push(json!([p.to_array(), s.config_name(), s.next_spawn, kind]));
        }
        (json!({ "spawners": told, "trial": trial }), json!([key, trial]))
    }

    /// A LAN guest's cages: replaced by the host's [`World::cages_near`]
    /// (malformed entries are skipped). A mob already turning goes on from
    /// where it is.
    pub fn apply_cages(&mut self, v: &Value) {
        let cell = |v: &Value| -> Option<IVec3> {
            let c = v.as_array()?.iter().map(|n| n.as_i64().and_then(|n| i32::try_from(n).ok()));
            Some(IVec3::from_array(<[i32; 3]>::try_from(c.collect::<Option<Vec<_>>>()?).ok()?))
        };
        let kind = |v: &Value| v.as_str().and_then(MobKind::from_name);
        if let Some(cages) = v["spawners"].as_array() {
            self.spawners.clear();
            for c in cages {
                let (Some(p), Some(kind)) = (cell(&c[0]), kind(&c[1])) else { continue };
                self.spawners.insert(p, kind);
                let waits = c[2].as_u64().unwrap_or(0) as u32;
                if self.cage_turns.get(&p).is_none_or(|t| t.waits != waits) {
                    let turn = self.cage_turns.entry(p).or_default();
                    turn.waits = waits;
                    turn.delay = c[3].as_u64().map_or(FIRST_DELAY, |d| d.min(1 << 16) as u32);
                }
            }
        }
        if let Some(cages) = v["trial"].as_array() {
            for s in self.trial.spawners.values_mut() {
                s.next_spawn = None;
            }
            for c in cages {
                let Some(p) = cell(&c[0]) else { continue };
                let s = self.trial.spawners.entry(p.to_array()).or_default();
                s.config = c[1].as_str().and_then(super::trial::spawner::config_id);
                s.next_spawn = c[2].as_u64().and_then(|n| u8::try_from(n).ok());
                s.entity = kind(&c[3]);
            }
        }
    }

    /// Records the spawners and loot chests structures generated in a
    /// fresh chunk. Saved entries win, so a looted chest stays empty when
    /// its unedited chunk generates again.
    #[cfg(test)]
    pub(super) fn register_structure_features(&mut self, pos: IVec3, data: &ChunkData) {
        let features = self.generator.structure_features(pos);
        self.register_features(data, features, Vec::new());
    }

    /// Install the block entities of a chunk's `features` (from
    /// [`super::terrain::Generator::structure_features`]) whose blocks are
    /// present. A loot chest takes its contents from `rolled` when a worker
    /// rolled it ([`GeneratedChunk`](super::GeneratedChunk)), and is rolled
    /// here otherwise.
    pub(super) fn register_features(
        &mut self,
        data: &ChunkData,
        features: Vec<(IVec3, Feature)>,
        mut rolled: Vec<(IVec3, RolledChest)>,
    ) {
        for (p, feature) in features {
            let l = local_of(p);
            let block = data.get(l.x as usize, l.y as usize, l.z as usize);
            if is_chest(block) {
                self.register_transport_chest(p);
            }
            if let Some((name, seed)) = chest_loot(&self.generator, block, p, &feature) {
                if !self.chests.contains_key(&p) {
                    let chest = match rolled.iter().position(|(q, _)| *q == p) {
                        Some(i) => {
                            let (_, chest) = rolled.swap_remove(i);
                            self.number_maps(chest)
                        }
                        None => self.structure_loot(name, Some(seed), p),
                    };
                    self.chests.insert(p, chest);
                }
                continue;
            }
            match feature {
                Feature::Archaeology(seed, table) if super::archaeology::owns(block.0) => {
                    self.archaeology.entry(p).or_insert(super::archaeology::Brushable::with_loot(table, seed));
                }
                Feature::TrialSpawner(config) if super::trial::spawner(block).is_some() => {
                    self.register_trial_spawner(p, config);
                }
                Feature::TrialVault if super::trial::vault(block).is_some() => self.register_trial_vault(p),
                Feature::StructureLoot(seed, table) if super::utilities::decorated_pot_of(block).is_some() => {
                    if let Some(stack) = self.pot_loot(seed, table, p) {
                        self.generate_pot_loot(p, stack);
                    }
                }
                Feature::SherdPot(pot) if super::utilities::decorated_pot_of(block).is_some() => {
                    self.generate_pot_sides(p, pot.decorations());
                    if let Some(stack) = pot.holds() {
                        self.generate_pot_loot(p, stack);
                    }
                }
                Feature::MansionChest(i) if is_chest(block) => {
                    self.chests.entry(p).or_insert_with(|| super::mansion::fixed_chest(i));
                }
                Feature::MineshaftCart(seed) if block.is_rail() => {
                    self.mineshaft_carts.insert(p, seed);
                }
                // A cushion rests on its dirt path's 15/16-high top, or on
                // the floor of an empty cell (Java's template positions).
                Feature::CampCushion(colour) if block == Block::DIRT_PATH || block == Block::AIR => {
                    let lift = if block == Block::DIRT_PATH { 0.9375 } else { 0.0 };
                    self.camp_cushions.insert(p, (colour, lift));
                }
                Feature::Spawner(kind) if block == Block::SPAWNER => {
                    self.spawners.entry(p).or_insert(kind);
                }
                Feature::IglooBrewing if block.is_brewing_stand() => {
                    self.brewing_stands.entry(p).or_insert_with(|| {
                        let mut stand = super::brewing::BrewingStand::default();
                        stand.bottles[0] = Some(crate::inventory::Stack::new(
                            crate::item::Item::splash_potion(crate::potion::Potion::from_id("weakness").unwrap()),
                            1,
                        ));
                        stand
                    });
                }
                Feature::VillageWorkstation(site) | Feature::UtilityBlock(site) if block.base() == site => {
                    if super::furnace::is_furnace(block) {
                        self.furnaces.entry(p).or_insert_with(|| super::furnace::Furnace {
                            kind: super::furnace::FurnaceKind::of(block),
                            ..Default::default()
                        });
                    } else if is_chest(block) {
                        self.chests.entry(p).or_default();
                    } else if block.is_brewing_stand() {
                        self.brewing_stands.entry(p).or_default();
                    }
                }
                _ => {}
            }
        }
    }

    /// `x,y,z=mob|...` for the level file.
    pub fn spawners_to_string(&self) -> String {
        let mut entries: Vec<String> = self
            .spawners
            .iter()
            .map(|(p, k)| format!("{},{},{}={}", p.x, p.y, p.z, k.name().replace(' ', "_")))
            .collect();
        entries.sort();
        entries.join("|")
    }

    /// Restores spawners saved by [`World::spawners_to_string`]; malformed
    /// entries are skipped.
    pub fn load_spawners(&mut self, text: &str) {
        for entry in text.split('|').filter(|e| !e.is_empty()) {
            let Some((pos, kind)) = entry.split_once('=') else { continue };
            let c: Vec<i32> = pos.split(',').filter_map(|v| v.parse().ok()).collect();
            if let (&[x, y, z], Some(kind)) = (&c[..], MobKind::from_name(kind)) {
                self.spawners.insert(IVec3::new(x, y, z), kind);
            }
        }
    }
}

/// The table and seed of the structure loot chest `feature` places at `p`,
/// where the chunk holds `block`; `None` when it places no loot chest there.
pub(super) fn chest_loot(g: &Generator, block: Block, p: IVec3, feature: &Feature) -> Option<(&'static str, u64)> {
    if !is_chest(block) {
        return None;
    }
    Some(match *feature {
        Feature::TrialLoot(seed, table) => (table.name(), seed),
        Feature::StructureLoot(seed, table) => (table, seed),
        Feature::Chest(seed) => ("nether_bridge", seed),
        Feature::StrongholdChest(seed) => (
            match seed & 3 {
                2 => "stronghold_crossing",
                3 => "stronghold_library",
                _ => "stronghold_corridor",
            },
            seed,
        ),
        Feature::DungeonChest(seed) => ("simple_dungeon", seed),
        Feature::BastionChest(seed, kind) => (
            match kind {
                super::bastion::ChestKind::Treasure => "bastion_treasure",
                super::bastion::ChestKind::Bridge => "bastion_bridge",
                super::bastion::ChestKind::HoglinStable => "bastion_hoglin_stable",
                super::bastion::ChestKind::Other => "bastion_other",
            },
            seed,
        ),
        Feature::AncientCityChest(seed, ice_box) => {
            (if ice_box { "ancient_city_ice_box" } else { "ancient_city" }, seed)
        }
        Feature::MineshaftChest(seed) => ("abandoned_mineshaft", seed),
        Feature::TempleChest(seed, table) => (table.name(), seed),
        Feature::VillageChest(seed, style) => (
            if g.villages.cartographer_chest(g, p) {
                "village/village_cartographer"
            } else {
                match style {
                    super::village::Style::Plains => "village/village_plains_house",
                    super::village::Style::Desert => "village/village_desert_house",
                    super::village::Style::Savanna => "village/village_savanna_house",
                    super::village::Style::Taiga => "village/village_taiga_house",
                    super::village::Style::Snowy => "village/village_snowy_house",
                }
            },
            seed,
        ),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    const CAGE: IVec3 = IVec3::new(8, 145, 8);

    fn world() -> World {
        let mut w = World::new_remote(Arc::new(Generator::new(7)), 2);
        w.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        w
    }

    /// Java's new `SpawnerBlockEntity` has no `SpawnData`: nothing spawns or
    /// shows, and nothing is saved, until an egg or a command says what. A
    /// save from before, whose cages were all given a mob, keeps it.
    #[test]
    fn a_new_cage_is_empty_until_it_is_given_a_mob() {
        let mut w = world();
        w.set_block(CAGE, Block::SPAWNER);
        assert_eq!(w.spawner(CAGE), None);
        assert!(w.spawners().is_empty() && w.cage_displays().next().is_none());
        assert_eq!(w.spawners_to_string(), "");
        assert!(!w.set_spawner(CAGE + IVec3::X, MobKind::Pig), "no cage there");
        assert!(w.set_spawner(CAGE, MobKind::Pig));
        assert_eq!(w.spawners(), [(CAGE, MobKind::Pig)]);
        let saved = w.spawners_to_string();
        let mut again = world();
        again.set_block(CAGE, Block::SPAWNER);
        again.load_spawners(&saved);
        assert_eq!(again.cage_displays().map(|d| (d.0, d.1)).collect::<Vec<_>>(), [(CAGE, MobKind::Pig)]);
        w.set_block(CAGE, Block::AIR);
        assert_eq!((w.spawner(CAGE), w.cage_turns.len()), (None, 0));
    }

    /// `BaseSpawner.clientTick`: `spin += 1000 / (spawnDelay + 200)` of a
    /// turn's 360, the delay counting down from the first 20 ticks and, after
    /// each spawn, from `minSpawnDelay`; and nothing moves with nobody near.
    #[test]
    fn a_caged_mob_turns_faster_as_its_spawn_nears() {
        let mut w = world();
        w.set_block(CAGE, Block::SPAWNER);
        w.set_spawner(CAGE, MobKind::Zombie);
        let turn = |w: &World| w.cage_displays().next().map(|d| (d.2, d.3)).unwrap();
        w.tick_cages(|_| false);
        assert_eq!(turn(&w), (0.0, 0.0));
        w.tick_cages(|c| c == CAGE.as_dvec3() + DVec3::splat(0.5));
        assert_eq!(turn(&w), (0.0, f64::from(1000.0f32 / 219.0)));
        for _ in 0..30 {
            w.tick_cages(|_| true);
        }
        let (before, after) = turn(&w);
        assert!((after - before - 5.0).abs() < 1e-6, "a delay run out");
        w.cage_waits(CAGE);
        w.tick_cages(|_| true);
        let (before, after) = turn(&w);
        assert!((after - before - 1000.0 / 399.0).abs() < 1e-4, "{}", after - before);
        // `oSpin = spin` where nobody is near: it stands still between ticks too.
        w.tick_cages(|_| false);
        assert_eq!(turn(&w), (after, after));
    }

    /// A guest told of a trial spawner's next mob shows it turning too.
    #[test]
    fn a_guest_is_told_what_waits_in_a_trial_spawner() {
        use crate::world::trial::{TRIAL_SPAWNER, spawner::TrialSpawner};
        let (mut host, mut guest) = (world(), world());
        for w in [&mut host, &mut guest] {
            w.set_block(CAGE, TRIAL_SPAWNER);
        }
        let config = crate::world::trial::spawner::config_id("trial_chamber/small_melee/slime");
        let waiting = TrialSpawner { config, next_spawn: Some(1), ..Default::default() };
        host.trial.spawners.insert(CAGE.to_array(), waiting);
        let block = crate::world::trial::spawner_block(crate::world::trial::SpawnerState::Active, false);
        for w in [&mut host, &mut guest] {
            w.set_block(CAGE, block);
        }
        let here = CAGE.as_dvec3();
        let shows = |w: &World| w.trial_spawner_displays().map(|(p, potential, ..)| (p, potential)).collect::<Vec<_>>();
        assert_eq!(shows(&host).len(), 1);
        assert!(shows(&guest).is_empty());
        let (told, key) = host.cages_near(here, 160.0);
        guest.apply_cages(&told);
        assert_eq!(shows(&guest), shows(&host));
        guest.tick_cages(|_| true);
        assert!(guest.trial_spawner(CAGE).unwrap().spin > 0.0);
        assert_eq!(host.cages_near(here, 160.0).1, key, "told again only when it changes");
        host.trial.spawners.get_mut(&CAGE.to_array()).unwrap().next_spawn = None;
        assert_ne!(host.cages_near(here, 160.0).1, key);
        guest.apply_cages(&host.cages_near(here, 160.0).0);
        assert!(shows(&guest).is_empty());
        guest.apply_cages(&json!({"spawners": [["x"], [[1, 2], "pig"], 7], "trial": [null, [[1, 2, 3]]]}));
    }

    /// `/clone` of an empty cage over a structure's: the chunk is saved, and
    /// so doesn't come back with the structure's mob in it.
    #[test]
    fn a_structures_cage_that_was_emptied_is_saved() {
        let mut w = World::new_remote(Arc::new(Generator::new(7)), 2);
        let mut made = ChunkData::Uniform(Block::AIR);
        let l = local_of(CAGE);
        made.set(l.x as usize, l.y as usize, l.z as usize, Block::SPAWNER);
        w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(made), false);
        w.spawners.insert(CAGE, MobKind::Zombie);
        w.renew_spawner(CAGE, Some(MobKind::Zombie));
        assert!(w.modified_chunks().is_empty(), "the table is saved");
        w.renew_spawner(CAGE + IVec3::X, None);
        w.renew_spawner(CAGE, None);
        assert_eq!((w.spawner(CAGE), w.modified_chunks().len()), (None, 1));
    }
}
