//! v1.7 Track 5 (DEF-03): `/spreadplayers` (`SpreadPlayersCommand`):
//! scatters entities, or teams, over safe ground around a centre.
//!
//! The spreading is Java's: random starts in the square, positions that
//! are too close push apart, everything clamped to the square, and only
//! when nothing collides is each spot checked for safe ground; 10000 rounds
//! at most. Columns no one has loaded are read from the generator, as
//! Java's `getBlockState` generates the chunk it reads.

use glam::{DVec3, IVec3};
use rustc_hash::FxHashMap;

use super::reader::{Parse, Reader};
use super::selector::{ENTITIES, Selector};
use super::world_border::{Vec2, resolve_vec2, vec2};
use super::{Server, Source, Target};
use crate::world::block::Block;
use crate::world::chunk::{CHUNK_SIZE_I, ChunkData};

#[derive(Clone, Debug)]
pub struct SpreadCmd {
    pub center: Vec2,
    pub spread: f32,
    pub range: f32,
    /// `under <maxHeight>`; else the level's top.
    pub max_height: Option<i32>,
    pub teams: bool,
    pub targets: Selector,
}

pub fn parse(r: &mut Reader) -> Parse<SpreadCmd> {
    r.space()?;
    let center = vec2(r)?;
    r.space()?;
    let spread = r.float(0.0, f32::MAX)?;
    r.space()?;
    let range = r.float(1.0, f32::MAX)?;
    r.space()?;
    r.suggest(r.at, ["under", "false", "true"]);
    let max_height = if r.rest().starts_with("under") {
        r.literal(&["under"])?;
        r.space()?;
        let h = r.int(i32::MIN, i32::MAX)?;
        r.space()?;
        Some(h)
    } else {
        None
    };
    let teams = r.bool()?;
    r.space()?;
    let targets = Selector::parse(r, ENTITIES)?;
    Ok(SpreadCmd { center, spread, range, max_height, teams, targets })
}

/// The 10000 rounds Java tries.
const ROUNDS: usize = 10_000;
/// What generating one section for an unloaded column costs of the
/// command's budget.
const SECTION_COST: u64 = 20_000;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Spot {
    x: f64,
    z: f64,
}

impl Spot {
    fn dist(self, o: Spot) -> f64 {
        ((self.x - o.x).powi(2) + (self.z - o.z).powi(2)).sqrt()
    }

    fn clamp(&mut self, min: Spot, max: Spot) -> bool {
        let mut changed = false;
        if self.x < min.x {
            self.x = min.x;
            changed = true;
        } else if self.x > max.x {
            self.x = max.x;
            changed = true;
        }
        if self.z < min.z {
            self.z = min.z;
            changed = true;
        } else if self.z > max.z {
            self.z = max.z;
            changed = true;
        }
        changed
    }
}

/// `Mth.nextDouble`.
fn between(rng: &mut crate::entity::Rng, min: f64, max: f64) -> f64 {
    if min >= max { min } else { rng.next_f64() * (max - min) + min }
}

/// The blocks a spread reads: the level's where loaded, else the
/// generator's.
struct Ground<'w> {
    world: &'w crate::world::World,
    generated: FxHashMap<IVec3, ChunkData>,
    sections: u64,
}

impl Ground<'_> {
    fn get(&mut self, p: IVec3) -> Block {
        if !self.world.contains_y(p.y) {
            return Block::AIR;
        }
        if let Some(b) = self.world.get_block(p) {
            return b;
        }
        let c = p.div_euclid(IVec3::splat(CHUNK_SIZE_I));
        let world = self.world;
        let sections = &mut self.sections;
        let data = self.generated.entry(c).or_insert_with(|| {
            *sections += 1;
            let mut data = world.generator.generate(c);
            data.replace(crate::world::biome_plants::TALL_DRY_GRASS_TOP, Block::AIR);
            data
        });
        let l = p - c * CHUNK_SIZE_I;
        data.get(l.x as usize, l.y as usize, l.z as usize)
    }

    /// `Position.getSpawnY`.
    fn spawn_y(&mut self, s: Spot, max_height: i32) -> i32 {
        let (x, z) = (s.x.floor() as i32, s.z.floor() as i32);
        let min = self.world.min_y();
        // Above the build height everything is air, so starting at its top
        // reads the same.
        let mut y = (i64::from(max_height) + 1).min(i64::from(self.world.max_y()) + 1) as i32;
        let mut air2 = self.get(IVec3::new(x, y, z)) == Block::AIR;
        y -= 1;
        let mut air1 = self.get(IVec3::new(x, y, z)) == Block::AIR;
        while y > min {
            y -= 1;
            let air = self.get(IVec3::new(x, y, z)) == Block::AIR;
            if !air && air1 && air2 {
                return y + 1;
            }
            air2 = air1;
            air1 = air;
        }
        max_height.wrapping_add(1)
    }

    /// `Position.isSafe`: solid ground (`#entities_can_teleport_to`, the
    /// motion-blocking blocks) that isn't a liquid, under the height.
    fn safe(&mut self, s: Spot, max_height: i32) -> bool {
        let y = self.spawn_y(s, max_height).wrapping_sub(1);
        let b = self.get(IVec3::new(s.x.floor() as i32, y, s.z.floor() as i32));
        y < max_height && !b.is_fluid() && b.is_solid()
    }
}

impl Server<'_> {
    pub(super) fn spread_players(&mut self, source: &Source, cmd: &SpreadCmd) -> Result<i32, String> {
        let level = self.source_level(source)?;
        let world_min = self.levels[level].world.min_y();
        let max_height = cmd.max_height.unwrap_or(self.levels[level].world.max_y());
        if max_height < world_min {
            return Err(format!("Invalid maxHeight {max_height}; expected higher than world minimum {world_min}"));
        }
        let found = self.targets(&cmd.targets, source)?;
        let [cx, cz] = resolve_vec2(cmd.center, source);
        let range = f64::from(cmd.range);
        let (min, max) = (
            Spot { x: f64::from(cx) - range, z: f64::from(cz) - range },
            Spot { x: f64::from(cx) + range, z: f64::from(cz) + range },
        );
        // One spot per team (`getNumberOfTeams`: every non-player is in the
        // `null` team) or per entity.
        let teams: Vec<Option<String>> = found.iter().map(|&t| self.spread_team(t)).collect();
        let count = if cmd.teams {
            let mut distinct = teams.clone();
            distinct.sort();
            distinct.dedup();
            distinct.len()
        } else {
            found.len()
        };
        let mut rng = std::mem::replace(&mut self.rng, crate::entity::Rng::new(0));
        let mut spots: Vec<Spot> = (0..count)
            .map(|_| Spot { x: between(&mut rng, min.x, max.x), z: between(&mut rng, min.z, max.z) })
            .collect();
        let spread = f64::from(cmd.spread);
        let result = self.spread_spots(level, &mut spots, &mut rng, spread, min, max, max_height);
        self.rng = rng;
        let failed = result?;
        let (cx_text, cz_text) = (super::reader::jf(cx), super::reader::jf(cz));
        if let Some(least) = failed {
            let what = if cmd.teams { "team(s)" } else { "entity/entities" };
            return Err(format!(
                "Could not spread {count} {what} around {cx_text}, {cz_text} (too many entities for space - try using spread of at most {least:.2})"
            ));
        }
        // `setPlayerPositions`.
        let mut ys = Vec::with_capacity(spots.len());
        {
            let mut g = Ground { world: &*self.levels[level].world, generated: FxHashMap::default(), sections: 0 };
            for &s in &spots {
                ys.push(g.spawn_y(s, max_height));
            }
        }
        let mut by_team: Vec<(Option<String>, usize)> = Vec::new();
        let mut next = 0;
        let mut total = 0.0;
        for (i, &t) in found.iter().enumerate() {
            let index = if cmd.teams {
                match by_team.iter().find(|(team, _)| *team == teams[i]) {
                    Some(&(_, j)) => j,
                    None => {
                        by_team.push((teams[i].clone(), next));
                        next += 1;
                        next - 1
                    }
                }
            } else {
                next += 1;
                next - 1
            };
            let s = spots[index];
            let pos = DVec3::new(s.x.floor() + 0.5, f64::from(ys[index]), s.z.floor() + 0.5);
            self.move_to(t, source.dimension, pos, None)?;
            let closest =
                spots.iter().enumerate().filter(|&(j, _)| j != index).map(|(_, o)| s.dist(*o)).fold(f64::MAX, f64::min);
            total += closest;
        }
        let average = if found.len() < 2 { 0.0 } else { total / found.len() as f64 };
        let what = if cmd.teams { "team(s)" } else { "entity/entities" };
        // Java's `%.2f`: one spot for many entities sums `Double.MAX_VALUE`s
        // to infinity.
        let average = if average.is_finite() { format!("{average:.2}") } else { "Infinity".to_string() };
        self.say(format!(
            "Spread {count} {what} around {cx_text}, {cz_text} with an average distance of {average} block(s) apart"
        ));
        Ok(count as i32)
    }

    /// The team a spread keeps together: a player's, else none.
    fn spread_team(&self, t: Target) -> Option<String> {
        match t {
            Target::Player(i) => {
                let name = self.players[i].name.clone();
                self.board().team_of(&name).map(|team| team.name.clone())
            }
            Target::Entity(..) => None,
        }
    }

    /// `spreadPositions`: `Ok(None)` when the spots spread, `Ok(Some(least
    /// distance))` after 10000 rounds without.
    #[allow(clippy::too_many_arguments)]
    fn spread_spots(
        &mut self,
        level: usize,
        spots: &mut [Spot],
        rng: &mut crate::entity::Rng,
        spread: f64,
        min: Spot,
        max: Spot,
        max_height: i32,
    ) -> Result<Option<f64>, String> {
        let mut ground = Ground { world: &*self.levels[level].world, generated: FxHashMap::default(), sections: 0 };
        let mut collisions = true;
        let mut least = f64::from(f32::MAX);
        let mut round = 0;
        let mut spent = 0;
        // v1.13 Track 7: a round looks at each pair, 40 in about the time of
        // one unit of work.
        let pairs = (spots.len() * spots.len() / 40 + 1) as u64;
        while round < ROUNDS && collisions {
            super::run::pay(&mut self.allowance, pairs);
            if self.allowance == Some(0) {
                return Err(super::run::TOO_MUCH.into());
            }
            collisions = false;
            least = f64::from(f32::MAX);
            for i in 0..spots.len() {
                let here = spots[i];
                let mut near = 0;
                let mut away = Spot::default();
                for (j, &other) in spots.iter().enumerate() {
                    if i != j {
                        let d = here.dist(other);
                        least = least.min(d);
                        if d < spread {
                            near += 1;
                            away.x += other.x - here.x;
                            away.z += other.z - here.z;
                        }
                    }
                }
                let s = &mut spots[i];
                if near > 0 {
                    away.x /= f64::from(near);
                    away.z /= f64::from(near);
                    let length = (away.x * away.x + away.z * away.z).sqrt();
                    if length > 0.0 {
                        s.x -= away.x / length;
                        s.z -= away.z / length;
                    } else {
                        *s = Spot { x: between(rng, min.x, max.x), z: between(rng, min.z, max.z) };
                    }
                    collisions = true;
                }
                if s.clamp(min, max) {
                    collisions = true;
                }
            }
            if !collisions {
                for s in spots.iter_mut() {
                    if !ground.safe(*s, max_height) {
                        *s = Spot { x: between(rng, min.x, max.x), z: between(rng, min.z, max.z) };
                        collisions = true;
                    }
                }
                // Generating unloaded columns is the costly part.
                if ground.sections > spent {
                    let new = ground.sections - spent;
                    spent = ground.sections;
                    if self.spent > super::run::BUDGET {
                        return Err(super::run::TOO_MUCH.into());
                    }
                    self.spent += new * SECTION_COST;
                    super::run::pay(&mut self.allowance, new * SECTION_COST);
                }
                // Keep the cache bounded.
                if ground.generated.len() > 4096 {
                    ground.generated.clear();
                }
            }
            round += 1;
        }
        if least == f64::from(f32::MAX) {
            least = 0.0;
        }
        Ok((round >= ROUNDS).then_some(least))
    }
}
