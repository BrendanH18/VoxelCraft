//! R18: Java's chunk inhabited time (`ChunkAccess.inhabitedTime`): how many
//! ticks players have spent near each 16-block chunk column. Each server
//! tick, `ServerChunkCache.tickChunks` adds one to every chunk it may spawn
//! mobs in (`collectSpawningChunks`: a ticking chunk whose centre is within
//! 128 blocks of a player who isn't a spectator) before its random ticks.
//! `ServerLevel.getCurrentDifficultyAt` reads it into the local difficulty
//! (`DifficultyInstance`): mobs' equipment and enchantments, trap horses'
//! gear, and every other rule that rolls on it. Saved with the chunk
//! (`InhabitedTime`): the `inhabited` level file key while the chunk is
//! loaded and its region record once it unloads, as every chunk-owned table
//! is ([`super::chunk_records`]). Worlds saved before it load with 0.

use glam::{DVec3, IVec2, IVec3};

use super::World;

/// The level file key (and chunk record entry) holding it.
pub const INHABITED_KEY: &str = "inhabited";

/// Where a column's time is kept in [`World`]'s table: its corner at y 0,
/// so the storage chunk holding that corner owns it.
fn anchor(column: IVec2) -> IVec3 {
    IVec3::new(column.x * 16, 0, column.y * 16)
}

fn column(p: IVec3) -> IVec2 {
    IVec2::new(p.x >> 4, p.z >> 4)
}

/// `ChunkMap.playerIsCloseEnoughForSpawning`: the column's centre within
/// 128 blocks of the player, horizontally.
fn close_enough(c: IVec2, player: DVec3) -> bool {
    let (x, z) = (f64::from(c.x) * 16.0 + 8.0, f64::from(c.y) * 16.0 + 8.0);
    (x - player.x).powi(2) + (z - player.z).powi(2) < 16384.0
}

impl World {
    /// `ChunkAccess.getInhabitedTime` of the column holding `p`, as
    /// `getCurrentDifficultyAt` reads it: 0 where it isn't loaded.
    pub fn inhabited_time(&self, p: IVec3) -> i64 {
        let c = column(p);
        if !self.is_loaded(IVec3::new(c.x * 16, 0, c.y * 16)) {
            return 0;
        }
        self.inhabited.get(&anchor(c)).copied().unwrap_or(0)
    }

    /// Every loaded column's inhabited time, for the entity pass's local
    /// difficulty.
    pub fn inhabited_columns(&self, visit: &mut dyn FnMut(IVec2, i64)) {
        for (&a, &t) in &self.inhabited {
            if t > 0 && self.is_loaded(a) {
                visit(IVec2::new(a.x >> 4, a.z >> 4), t);
            }
        }
    }

    /// Sets a column's inhabited time (tests and commands).
    pub fn set_inhabited_time(&mut self, p: IVec3, ticks: i64) {
        self.inhabited.insert(anchor(column(p)), ticks.max(0));
    }

    /// One tick of `tickSpawningChunk`'s `incrementInhabitedTime`: every
    /// block-ticking column whose centre is within 128 blocks of a player
    /// who isn't a spectator. Nothing without registered players
    /// (fixtures, and a level nobody is in).
    pub fn tick_inhabited_time(&mut self) {
        if !self.activity.has_players() {
            return;
        }
        let players: Vec<DVec3> = self
            .simulation_host_pos
            .iter()
            .chain(&self.simulation_others)
            .enumerate()
            .filter(|(i, _)| !self.simulation_spectators.get(*i).copied().unwrap_or(false))
            .map(|(_, p)| *p)
            .collect();
        let mut columns: Vec<IVec2> = Vec::new();
        for &p in &players {
            let here = column(p.floor().as_ivec3());
            for dz in -8..=8 {
                for dx in -8..=8 {
                    let c = here + IVec2::new(dx, dz);
                    if close_enough(c, p) {
                        columns.push(c);
                    }
                }
            }
        }
        columns.sort_unstable_by_key(|c| (c.x, c.y));
        columns.dedup();
        for c in columns {
            if self.is_block_ticking(IVec3::new(c.x * 16 + 8, 0, c.y * 16 + 8)) {
                *self.inhabited.entry(anchor(c)).or_insert(0) += 1;
            }
        }
    }

    /// The `inhabited` level file key: `x,z,ticks` per column (Java chunk
    /// coordinates), `;`-separated, in a stable order.
    pub fn inhabited_to_string(&self) -> String {
        let mut entries: Vec<(IVec3, i64)> =
            self.inhabited.iter().filter(|&(_, &t)| t > 0).map(|(&a, &t)| (a, t)).collect();
        entries.sort_unstable_by_key(|(a, _)| (a.x, a.z));
        entries.iter().map(|(a, t)| format!("{},{},{t}", a.x >> 4, a.z >> 4)).collect::<Vec<_>>().join(";")
    }

    /// Reads [`World::inhabited_to_string`]; damaged entries are skipped.
    pub fn load_inhabited(&mut self, text: &str) {
        for entry in text.split(';') {
            let mut parts = entry.split(',').map(str::trim);
            let (Some(x), Some(z), Some(t), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
                continue;
            };
            let (Ok(x), Ok(z), Ok(t)) = (x.parse::<i32>(), z.parse::<i32>(), t.parse::<i64>()) else {
                continue;
            };
            if t > 0 && (-(1 << 26)..1 << 26).contains(&x) && (-(1 << 26)..1 << 26).contains(&z) {
                self.inhabited.insert(anchor(IVec2::new(x, z)), t);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::world::chunk::ChunkData;
    use crate::world::terrain::Generator;

    fn world() -> World {
        let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        for x in -6..=6 {
            for z in -6..=6 {
                for y in 0..2 {
                    w.insert_chunk(
                        IVec3::new(x, y, z),
                        Arc::new(ChunkData::Uniform(crate::world::block::Block::AIR)),
                        false,
                    );
                }
            }
        }
        w
    }

    /// Columns within 128 blocks of a player gain a tick each server tick;
    /// farther ones, and a spectator's, don't.
    #[test]
    fn players_inhabit_the_columns_within_128_blocks() {
        let mut w = world();
        let here = DVec3::new(0.5, 70.0, 0.5);
        w.set_simulation_players_with_host(Some(here), [], [false]);
        for _ in 0..5 {
            w.tick_inhabited_time();
        }
        assert_eq!(w.inhabited_time(IVec3::new(8, 64, 8)), 5);
        assert_eq!(w.inhabited_time(IVec3::new(120, 64, 8)), 5, "centre 119.7 blocks off");
        assert_eq!(w.inhabited_time(IVec3::new(136, 64, 8)), 0, "centre 135.7 blocks off");
        assert_eq!(w.inhabited_time(IVec3::new(88, 64, 88)), 5, "centre 123.7 blocks off");
        assert_eq!(w.inhabited_time(IVec3::new(104, 64, 104)), 0, "centre 146 blocks off");
        // A spectator inhabits nothing.
        w.set_simulation_players_with_host(Some(here), [], [true]);
        w.tick_inhabited_time();
        assert_eq!(w.inhabited_time(IVec3::new(8, 64, 8)), 5);
        // Nor does anyone where the column isn't loaded.
        assert_eq!(w.inhabited_time(IVec3::new(8, 64, 4000)), 0);
    }

    /// Local difficulty (`getCurrentDifficultyAt`) reads the column's
    /// inhabited time: on Hard, at clock 0 and a new moon, 3 × (0.75 + 1)
    /// after 3,600,000 ticks against 3 × 0.75 with none.
    #[test]
    fn local_difficulty_reads_the_columns_inhabited_time() {
        use crate::simulation::difficulty::Difficulty;
        let mut w = world();
        w.set_inhabited_time(IVec3::new(8, 64, 8), 3_600_000);
        let mut e = crate::entity::Entities::new(1);
        e.clock_time = 0;
        e.moon_brightness = 0.0;
        let ctx = crate::entity::Ctx {
            players: Vec::new(),
            daylight: 1.0,
            spawn_light: crate::simulation::lighting::SpawnLight::DAY,
            spawning: false,
            raining: false,
            dimension: crate::world::terrain::Dimension::Overworld,
        };
        e.update_difficulty(0.05, &w, &ctx, Difficulty::Hard);
        assert_eq!(e.local_difficulty_at(DVec3::new(8.5, 64.0, 8.5)), 5.25);
        assert_eq!(e.local_difficulty_at(DVec3::new(40.5, 64.0, 8.5)), 2.25);
        assert_eq!(e.inhabited_time(DVec3::new(15.9, 0.0, 0.0)), 3_600_000);
    }

    /// The level file text round-trips; damaged entries and old saves (no
    /// key) load as 0.
    #[test]
    fn inhabited_time_round_trips_through_its_key() {
        let mut w = world();
        w.set_inhabited_time(IVec3::new(5, 64, -20), 3_600_000);
        w.set_inhabited_time(IVec3::new(-40, 64, 40), 7);
        let text = w.inhabited_to_string();
        assert_eq!(text, "-3,2,7;0,-2,3600000");
        let mut loaded = world();
        loaded.load_inhabited(&format!("{text};junk;1,2;4,4,-5"));
        assert_eq!(loaded.inhabited_time(IVec3::new(15, 0, -17)), 3_600_000);
        assert_eq!(loaded.inhabited_time(IVec3::new(-33, 100, 47)), 7);
        assert_eq!(loaded.inhabited_time(IVec3::new(64, 64, 64)), 0);
        assert_eq!(loaded.inhabited_to_string(), text);
    }
}
