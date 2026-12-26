//! v1.14 Track 4: Java 26.4.1's `VillageSiege`, the Overworld's custom
//! spawner that sends zombies at a village some nights
//! ([verification record](../../docs/verification/2026-12-22-v1.14-track-4-nights.md)).
//!
//! At tick 18000 of each night one roll in ten picks tonight. The siege
//! then waits for a player in a village (outside
//! `#without_zombie_sieges`), chooses a spot 32 blocks from them, and
//! tries for a zombie round it every third tick, 20 times. Daylight, or
//! monsters not spawning, ends it. Like Java's, none of this is saved.
use super::{Ctx, Entities, MobKind, MobWorld};
use crate::datapack::game_tags::{self, BiomeTag};
use crate::world::biome::Biome;
use crate::world::terrain::Dimension;
use glam::{DVec3, IVec3};
use std::f32::consts::TAU;

/// `ClockTimeMarkers.ROLL_VILLAGE_SIEGE` in the `overworld_day` timeline.
pub const ROLL_AT: i64 = 18_000;
/// One night in this many.
pub const NIGHT_ODDS: u32 = 10;
/// The tries at a zombie, one every [`EVERY`] ticks.
pub const ZOMBIES: u32 = 20;
/// `nextSpawnTime = 2` and the tick that finds it at 0.
pub const EVERY: u32 = 3;
/// How far from the player the siege gathers.
const DISTANCE: f32 = 32.0;
/// The tries at a spot, and at a place round it.
const TRIES: u32 = 10;

/// `VillageSiege`'s fields.
#[derive(Clone, Copy, Debug, Default)]
pub struct Siege {
    /// `siegeState == SIEGE_TONIGHT`.
    tonight: bool,
    /// `hasSetupSiege`.
    gathered: bool,
    zombies_left: u32,
    next: u32,
    spot: IVec3,
    /// The day clock at the last tick, which tells a clock that ran or
    /// stood at a tick from one a command set there: Java's clock has
    /// already moved on by the time its levels tick.
    clock: Option<i64>,
}

impl Siege {
    /// Whether zombies are due tonight, still to come or on their way.
    pub fn tonight(&self) -> bool {
        self.tonight
    }

    /// Picks tonight, as the roll at [`ROLL_AT`] does one time in ten.
    #[cfg(test)]
    pub(crate) fn begin(&mut self) {
        self.tonight = true;
    }
}

/// `#without_zombie_sieges`.
fn without_sieges(biome: Biome) -> bool {
    game_tags::biome(BiomeTag::WithoutZombieSieges, biome).unwrap_or(biome == Biome::MushroomFields)
}

impl Entities {
    /// `VillageSiege.tick`, once a game tick while `spawn_mobs` is on.
    /// `clock` is the Overworld's day clock in ticks and `spawn_enemies`
    /// the monster spawning rule with Peaceful excluded. It runs with
    /// nobody in the level too, so tonight is already picked when a player
    /// comes home.
    pub fn siege_tick<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx, clock: i64, spawn_enemies: bool) {
        if ctx.dimension != Dimension::Overworld {
            return;
        }
        let before = self.siege.clock.replace(clock);
        // `Level.isBrightOutside`.
        if ctx.spawn_light.sky_darken < 4 || !spawn_enemies {
            self.siege.tonight = false;
            self.siege.gathered = false;
            return;
        }
        if clock.rem_euclid(24_000) == ROLL_AT && before.is_some_and(|b| b == clock || b == clock - 1) {
            self.siege.tonight = self.rng.next_int(NIGHT_ODDS) == 0;
        }
        if !self.siege.tonight || !world.spawn_light_settled() {
            return;
        }
        if !self.siege.gathered {
            if !self.gather_siege(world, ctx) {
                return;
            }
            self.siege.gathered = true;
        }
        if self.siege.next > 0 {
            self.siege.next -= 1;
            return;
        }
        self.siege.next = EVERY - 1;
        if self.siege.zombies_left > 0 {
            self.siege_zombie(world, ctx);
            self.siege.zombies_left -= 1;
        } else {
            self.siege.tonight = false;
        }
    }

    /// `tryToSetupSiege`: the first player in a village decides, even when
    /// no spot round them will do.
    fn gather_siege<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx) -> bool {
        for player in ctx.players.iter().filter(|p| !p.spectator) {
            let centre = player.pos.floor().as_ivec3();
            if !self.is_village(world, centre) || without_sieges(world.cave_biome(centre)) {
                continue;
            }
            for _ in 0..TRIES {
                let angle = f64::from(self.rng.next_f32() * TAU);
                let x = (crate::simulation::lighting::mth_cos(angle) * DISTANCE).floor() as i32;
                let z = (crate::simulation::lighting::mth_sin(angle) * DISTANCE).floor() as i32;
                self.siege.spot = centre + IVec3::new(x, 0, z);
                if self.siege_place(world, ctx).is_some() {
                    self.siege.next = 0;
                    self.siege.zombies_left = ZOMBIES;
                    break;
                }
            }
            return true;
        }
        false
    }

    /// `findRandomSpawnPos`: a column within 8 of the spot whose surface is
    /// in the village, on a floor zombies spawn on and dark enough.
    fn siege_place<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx) -> Option<DVec3> {
        use super::monster_spawns::{dark_enough, valid_spawn_floor};
        for _ in 0..TRIES {
            let x = self.siege.spot.x + self.rng.next_int(16) as i32 - 8;
            let z = self.siege.spot.z + self.rng.next_int(16) as i32 - 8;
            // Nothing generates for a siege; past the loaded ground the try
            // is lost.
            let Some(top) = world.world_surface(x, z) else { continue };
            let cell = IVec3::new(x, top + 1, z);
            if self.is_village(world, cell)
                && dark_enough(world, cell, ctx.dimension, ctx.spawn_light.monster_darken, &mut self.rng)
                && world.block(cell - IVec3::Y).is_some_and(|b| valid_spawn_floor(b, MobKind::Zombie))
            {
                return Some(cell.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
            }
        }
        None
    }

    /// `trySpawn`: Java finalizes the zombie before it moves it into place,
    /// so its equipment is rolled by the local difficulty at 0, 0.
    fn siege_zombie<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx) {
        let Some(at) = self.siege_place(world, ctx) else { return };
        self.spawn(MobKind::Zombie, DVec3::ZERO);
        if let Some(m) = self.mobs.last_mut() {
            m.pos = at;
            m.previous_pos = at;
        }
    }
}

#[cfg(test)]
mod tests;
