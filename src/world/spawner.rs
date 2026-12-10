//! Monster spawners: which mob each spawner cage makes. The cages are
//! blocks; this table (like furnaces and chests) remembers their mob, and
//! the entity simulation does the spawning near players (see
//! `entity::Entities`). Fresh chunks also register the spawners and loot
//! chests their structures generated here.

use glam::IVec3;

use super::World;
use super::block::Block;
use super::chest::is_chest;
use super::chunk::{ChunkData, local_of};
use super::fortress::Feature;
use super::loot::RolledChest;
use super::terrain::Dimension;
use super::terrain::Generator;
use crate::entity::MobKind;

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

    /// Sets which mob an existing spawner makes. Returns whether there was
    /// one at `p`.
    pub fn set_spawner(&mut self, p: IVec3, kind: MobKind) -> bool {
        let Some(slot) = self.spawners.get_mut(&p) else { return false };
        *slot = kind;
        true
    }

    /// A spawner placed without saying what it spawns makes the dimension's
    /// usual one: blazes in the Nether (fortresses), endermen in the End,
    /// zombies elsewhere (dungeons).
    fn default_spawner(&self) -> MobKind {
        match self.generator.dimension {
            Dimension::Nether => MobKind::Blaze,
            Dimension::End => MobKind::Enderman,
            Dimension::Overworld => MobKind::Zombie,
        }
    }

    /// Keeps the spawner table in step with a block change at `p`.
    pub(super) fn track_spawner(&mut self, p: IVec3, old: Block, new: Block) {
        if old == Block::SPAWNER && new != Block::SPAWNER {
            self.spawners.remove(&p);
        } else if new == Block::SPAWNER && old != Block::SPAWNER {
            let kind = self.default_spawner();
            self.spawners.entry(p).or_insert(kind);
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
                    if let Some(stack) = super::loot::single_slot(seed, table) {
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
