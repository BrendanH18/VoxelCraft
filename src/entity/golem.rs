//! Village life beyond residents: golem patterns, summons, and who they hit.
//!
//! Summoning needs recent sleep, three panicking or five gossiping villagers,
//! no recently detected golem, and a supported unobstructed spawn position.
//!
//! Placing a carved pumpkin or jack o'lantern searches for a completed
//! golem nearby, in any orientation.
use crate::session::events::{To, Trigger};
use glam::{DVec3, IVec3};

#[cfg(test)]
use super::PlayerId;
#[cfg(test)]
use super::villager::Profession;
use super::{Ctx, Entities, EntityEvent, MobKind, MobWorld};
use crate::physics::BlockSource;
#[cfg(test)]
use crate::simulation::difficulty::Difficulty;
use crate::world::World;
use crate::world::block::{Block, Facing};
use crate::world::copper::{self, Copper, Family, Stage};
use crate::world::pumpkin_blocks;
use crate::world::redstone_order::DIRECTIONS;

/// Cells of the matched build, with its pumpkin first.
pub enum Pattern {
    Iron { yaw: f32, cells: [IVec3; 5] },
    Snow { yaw: f32, cells: [IVec3; 3] },
}

/// The entity pass needs no further reads of the build or its chunk.
pub(crate) enum Summon {
    SnowOrIron { kind: MobKind, yaw: f32, feet: DVec3 },
    Copper { head: IVec3, stage: Stage },
}

/// For a one-block-wide pattern the head is the origin. BlockPattern.find
/// tries perpendicular forward/up pairs in Direction.values order. These
/// are the distinct body directions (-up) in order of first appearance.
const BODY_DIRECTIONS: [IVec3; 6] = [IVec3::Z, IVec3::NEG_Z, IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y];

/// Java 26.4.1 `BlockPattern.find` bounds only the top-left corner.
/// `BlockPos.betweenClosed` advances x first, then y, then z.
fn origins(start: IVec3, size: i32) -> impl Iterator<Item = IVec3> {
    (0..size).flat_map(move |z| (0..size).flat_map(move |y| (0..size).map(move |x| start + IVec3::new(x, y, z))))
}

struct GolemSearch<'a, W> {
    world: &'a W,
    start: IVec3,
    require_head: bool,
}

impl<'a, W: BlockSource> GolemSearch<'a, W> {
    fn after_placement(world: &'a W, start: IVec3) -> Option<Self> {
        world.block(start).is_some_and(pumpkin_blocks::is_head).then_some(Self { world, start, require_head: true })
    }

    fn matches_head(&self, head: IVec3) -> bool {
        !self.require_head || self.world.block(head).is_some_and(pumpkin_blocks::is_head)
    }

    /// Snow and copper are a single column, so only the body direction matters.
    fn columns(&self, size: i32) -> impl Iterator<Item = (IVec3, IVec3)> {
        origins(self.start, size)
            .filter(|&head| self.matches_head(head))
            .flat_map(|head| BODY_DIRECTIONS.into_iter().map(move |down| (head, down)))
    }

    fn snow_or_iron(&self) -> Option<Pattern> {
        let world = self.world;
        // CarvedPumpkinBlock tries every snow origin before any iron origin.
        // Both spawn facing south (Java yaw zero) regardless of the head.
        let yaw = std::f32::consts::FRAC_PI_2;
        for (head, down) in self.columns(3) {
            let neck = head + down;
            let base = neck + down;
            if world.block(neck) == Some(Block::SNOW) && world.block(base) == Some(Block::SNOW) {
                return Some(Pattern::Snow { yaw, cells: [head, neck, base] });
            }
        }
        for corner in origins(self.start, 3) {
            if world.block(corner) != Some(Block::AIR) {
                continue;
            }
            // The left column is air, iron, air for every forward direction.
            // Check it once per up vector, retaining Direction.values order.
            let ups = DIRECTIONS.map(|up| {
                (world.block(corner - up) == Some(Block::IRON_BLOCK)
                    && world.block(corner - up * 2) == Some(Block::AIR))
                .then_some(up)
            });
            for forward in DIRECTIONS {
                for up in ups.into_iter().flatten() {
                    let right = forward.cross(up);
                    if right == IVec3::ZERO {
                        continue;
                    }
                    let head = corner + right;
                    let neck = head - up;
                    let base = neck - up;
                    if self.matches_head(head)
                        && [neck, base, neck + right].into_iter().all(|p| world.block(p) == Some(Block::IRON_BLOCK))
                        && world.block(head + right) == Some(Block::AIR)
                        && world.block(base + right) == Some(Block::AIR)
                    {
                        return Some(Pattern::Iron { yaw, cells: [head, neck, base, neck - right, neck + right] });
                    }
                }
            }
        }
        None
    }

    fn copper(&self) -> Option<(IVec3, IVec3, Copper)> {
        self.columns(2).find_map(|(head, down)| {
            let at = head + down;
            let source = self.world.block(at).and_then(copper::state).filter(|c| c.family == Family::Block)?;
            Some((head, at, source))
        })
    }
}

/// Snow or iron build triggered by a head at `pos`. The matched head may differ.
pub fn pattern_at(world: &impl BlockSource, pos: IVec3) -> Option<Pattern> {
    GolemSearch::after_placement(world, pos)?.snow_or_iron()
}

/// `CarvedPumpkinBlock.canSpawnGolem` searches the unmodified world. The
/// head cell in each base pattern is a wildcard, wherever that pattern lies.
pub(crate) fn can_spawn_golem(world: &impl BlockSource, start: IVec3) -> bool {
    let search = GolemSearch { world, start, require_head: false };
    search.snow_or_iron().is_some() || search.copper().is_some()
}

/// Kind, yaw and feet position for a finished pattern.
pub fn spawn_feet(pattern: &Pattern) -> (MobKind, f32, DVec3) {
    let (kind, yaw, base) = match *pattern {
        Pattern::Iron { yaw, cells } => (MobKind::IronGolem, yaw, cells[2]),
        Pattern::Snow { yaw, cells } => (MobKind::SnowGolem, yaw, cells[2]),
    };
    (kind, yaw, base.as_dvec3() + DVec3::new(0.5, 0.05, 0.5))
}

/// Java rolls 7.5–21.5 raw damage. PlayerHit events carry unscaled
/// damage; the app applies difficulty once, then armor/hurt immunity.
pub fn iron_damage(rng: &mut super::Rng) -> f32 {
    7.5 + rng.next_int(15) as f32
}

const GOLEM_RANGE: f64 = 16.0;

/// v1.0 second gap round R13: `SpawnUtil.Strategy.LEGACY_IRON_GOLEM`: not
/// cobweb, cactus, a glass pane or stained glass (pane), leaves, a conduit,
/// ice, TNT, glowstone, a beacon, a sea lantern, frosted ice, tinted glass
/// or glass; with air or a liquid above, and itself `isSolid` or powder
/// snow.
fn legacy_iron_golem_floor(b: Block, above: Block) -> bool {
    let name = b.name();
    let excluded = b.is_leaves()
        || b == Block::GLASS
        || b == Block::ICE
        || name == "cobweb"
        || name == "cactus"
        || name.ends_with("glass pane")
        || name.ends_with("stained glass")
        || matches!(name, "conduit" | "tnt" | "glowstone" | "beacon" | "sea lantern" | "frosted ice" | "tinted glass");
    if excluded {
        return false;
    }
    // `isAir()` or `liquid()` (a water or lava block; a bubble column isn't one).
    let above_ok = matches!(above.name(), "air" | "cave air" | "void air")
        || (above.is_water() && !crate::world::bubble::is_column(above))
        || above.is_lava();
    above_ok && (super::monster_spawns::legacy_solid(b) || name == "powder snow")
}
/// `Villager.TIME_SINCE_SLEEPING_FOR_GOLEM_SPAWNING`.
pub(super) const GOLEM_SLEEP_TICKS: i64 = 24000;
/// `getBoundingBox().inflate(10)` around a villager (0.6 by 1.95), as a
/// bound on the centre of another villager whose box it meets.
const GOLEM_BOX_XZ: f64 = 10.6;
const GOLEM_BOX_Y: f64 = 11.95;
/// Java `DefendVillageTargetGoal`: villagers this unpopular with a player make it a target.
pub(super) const HOSTILE_REPUTATION: i16 = -100;

/// Java 26.4.1 `CarvedPumpkinBlock.onPlace`: search and consume the build
/// now. A later head must neither join this search nor reuse its base.
pub(crate) fn on_place(world: &mut World, pos: IVec3) {
    let Some(search) = GolemSearch::after_placement(world, pos) else { return };
    if let Some(pattern) = search.snow_or_iron() {
        let (kind, yaw, feet) = spawn_feet(&pattern);
        let summon = Summon::SnowOrIron { kind, yaw, feet };
        match pattern {
            Pattern::Snow { cells, .. } => world.clear_golem_pattern(&cells, summon),
            Pattern::Iron { cells: [head, neck, base, left, right], .. } => {
                // Java visits each column top to bottom, including the
                // four air corners when it notifies neighbours.
                let up = head - neck;
                let cells = [left + up, left, left - up, head, neck, base, right + up, right, right - up];
                world.clear_golem_pattern(&cells, summon);
            }
        }
    } else if let Some((head, at, source)) = search.copper() {
        finish_copper_pattern(world, head, at, source);
    }
}

/// Use the matched head's facing and the matched copper's oxidation and wax.
fn finish_copper_pattern(world: &mut World, head: IVec3, at: IVec3, source: Copper) {
    use crate::world::double_chest;
    let Some(pumpkin) = world.get_block(head) else { return };
    let facing = pumpkin.oriented().map_or(Facing::South, |(_, facing)| facing);
    world.clear_golem_pattern(&[head, at], Summon::Copper { head, stage: source.stage });
    let chest = copper::encode(Copper {
        family: Family::Chest,
        stage: source.stage,
        local: facing as u16,
        waxed: source.waxed,
    });
    let ctx = crate::session::placement::PlaceContext {
        clicked: at,
        clicked_block: copper::encode(source),
        face: IVec3::Y,
        click: DVec3::splat(0.5),
        at,
        facing: facing.opposite(),
        look: facing.offset().as_vec3(),
        sneaking: false,
    };
    let chest = double_chest::placed(chest, &ctx, |p| world.get_block(p)).unwrap_or(chest);
    world.set_block_flags(at, chest, crate::world::redstone_order::flags::UPDATE_CLIENTS);
}

/// Add the mobs in placement order, even if their cells have since changed.
pub fn finish_golems(world: &mut World, entities: &mut Entities) {
    for summon in world.golem_summons.drain(..) {
        match summon {
            Summon::SnowOrIron { kind, yaw, feet } => entities.spawn_facing(kind, feet, yaw),
            Summon::Copper { head, stage } => {
                let feet = head.as_dvec3() + DVec3::new(0.5, 0.05, 0.5);
                entities.spawn_copper_golem_facing(feet, stage, false, std::f32::consts::FRAC_PI_2);
            }
        }
        entities.mobs.last_mut().unwrap().built = true;
        entities.report_summon(5.0);
    }
}

impl Entities {
    /// `SUMMONED_ENTITY` for the last mob, built from blocks: the players
    /// within `reach` of its box.
    pub(super) fn report_summon(&mut self, reach: f64) {
        let Some(m) = self.mobs.last() else { return };
        let (lo, hi) = m.aabb();
        let mut subject = m.subject();
        subject.dimension = self.dimension;
        self.reports.push(To::Near(lo - reach, hi + reach), Trigger::SummonedEntity.entity(subject));
    }

    /// Point zombies at villagers. v1.2 Track 2: iron golems choose their
    /// targets on their own target selector (`mob::hostile::golem`).
    pub(super) fn assign_hunts(&mut self, ctx: &Ctx) {
        self.mob_index.rebuild(&self.mobs);
        for i in 0..self.mobs.len() {
            let m = &self.mobs[i];
            if !m.simulation_active {
                continue;
            }
            let pos = m.pos;
            let hunt = if !m.alive() {
                None
            } else {
                match m.kind {
                    // R12e: the drowned's villager goal is on its table.
                    MobKind::Zombie | MobKind::Husk | MobKind::ZombieVillager => self
                        .mob_index
                        .nearest(&self.mobs, pos, GOLEM_RANGE, |o| o.kind == MobKind::Villager)
                        .filter(|&j| {
                            !ctx.nearest_target(pos)
                                .is_some_and(|p| p.pos.distance_squared(pos) < self.mobs[j].pos.distance_squared(pos))
                        })
                        .map(|j| {
                            // A newly spawned villager may still have uid 0.
                            // Keep the same identity through the later senses
                            // and any deaths that rearrange the mob list.
                            if self.mobs[j].uid == 0 {
                                self.ensure_mob_ids();
                            }
                            let v = &self.mobs[j];
                            (v.pos, v.eye_height(), (v.uid, v.shape()))
                        }),
                    // Wandering traders flee through `AvoidEntityGoal` (`mob::goals`).
                    // Java creepers do not flee golems (they flee cats/ocelots).
                    _ => None,
                }
            };
            let m = &mut self.mobs[i];
            m.hunt = hunt.map(|h| h.0);
            m.hunt_eye = hunt.map_or(1.0, |h| h.1);
            if hunt.is_some() || m.zombie_goals().is_some() {
                m.zombie_goals_mut().villager = hunt.map(|h| h.2);
            }
            m.strike = false;
        }
    }

    /// Land the swings `think` asked for (v1.2 Track 2: an iron golem's
    /// hits are its `MeleeAttackGoal`'s, `mob::hostile::golem`).
    pub(super) fn resolve_strikes(&mut self, _ctx: &Ctx, events: &mut Vec<EntityEvent>) {
        for i in 0..self.mobs.len() {
            if !self.mobs[i].strike || !self.mobs[i].alive() {
                continue;
            }
            self.mobs[i].strike = false;
            // The villager may have moved since the swing. Recheck that
            // target against the zombie's attack box, including its mount.
            let zombie = &self.mobs[i];
            let Some((uid, _)) = zombie.zombie_goals().and_then(|g| g.villager) else { continue };
            let bitten = self.mob_index.nearest(&self.mobs, zombie.pos, GOLEM_RANGE, |m| {
                m.uid == uid && m.kind == MobKind::Villager && zombie.in_melee_reach(m.pos, m.shape())
            });
            if let Some(j) = bitten {
                self.infect_or_hit(i, j, events);
            }
        }
    }

    pub(super) fn hit_mob(
        &mut self,
        attacker: usize,
        victim: usize,
        damage: f32,
        up: f64,
        events: &mut Vec<EntityEvent>,
    ) {
        let pos = self.mobs[attacker].pos;
        let dir = (self.mobs[victim].pos - pos).normalize_or_zero();
        let at = self.mobs[victim].pos;
        let victim_kind = self.mobs[victim].kind;
        // v0.16 Track H: `WitherBoss.hurtServer` refuses `#wither_friends`
        // and charging hits; the rest feed its `HurtByTargetGoal`.
        if victim_kind == MobKind::Wither {
            let charging = self.mobs[victim].wither.as_ref().is_some_and(|s| s.invul > 0);
            if charging || super::wither::friend(self.mobs[attacker].kind) {
                return;
            }
        }
        let by = super::trident::Owner::Mob(self.mobs[attacker].uid);
        self.mobs[victim].expect_hit("mob_attack", Some(by));
        if self.mobs[victim].damage(damage, Some(dir * 6.0 + DVec3::Y * up), &mut self.rng) {
            events.push(EntityEvent::MobKilled {
                kind: victim_kind,
                pos: at,
                burning: self.mobs[victim].burning,
                player_kill: false,
                looting: 0,
            });
        }
    }

    /// Once a second: summon village golems.
    pub(super) fn life_tick<W: MobWorld + ?Sized>(&mut self, world: &W) {
        self.mob_index.rebuild(&self.mobs);
        for i in 0..self.mobs.len() {
            if self.mobs[i].kind != MobKind::Villager || !self.mobs[i].alive() {
                continue;
            }
            let seen = self
                .mob_index
                .nearest(&self.mobs, self.mobs[i].pos, GOLEM_RANGE, |m| m.kind == MobKind::IronGolem)
                .is_some();
            let v = self.mobs[i].villager.as_mut().unwrap();
            if v.active {
                v.golem_seen = if seen { 30.0 } else { (v.golem_seen - 1.0).max(0.0) };
            }
        }
        // R13: gossip times and the last sleep are game time, as Java's.
        let now = self.game_time;
        let mut gossiped = Vec::new();
        self.share_gossip(now, &mut gossiped);
        // `VillagerPanicTrigger.tick`: a panicking villager checks every 100 ticks.
        self.gossip_timer = (self.gossip_timer - 1.0).max(0.0);
        let panic_check = self.gossip_timer <= 0.0;
        if panic_check {
            self.gossip_timer = 5.0;
        }
        self.summon_golems(world, now, panic_check, &gossiped);
        // Biomes change by command alone, so the golems look again.
        for m in self.mobs.iter_mut().filter(|m| m.kind == MobKind::SnowGolem) {
            m.melts = None;
        }
    }

    /// Java `Villager.spawnGolemIfNeeded`: a villager that wants a golem
    /// (slept in the last 24000 ticks, no golem detected recently) counts
    /// the villagers that want one in its box grown by 10 blocks; three
    /// suffice when it panics (checked every 100 ticks), five after it
    /// gossips. The golem is placed by `SpawnUtil.trySpawnMob(IRON_GOLEM,
    /// MOB_SUMMONED, pos, 10, 8, 6, LEGACY_IRON_GOLEM, false)`
    /// ([`Entities::summon_golem_near`]); every villager in the box then
    /// remembers a golem.
    fn summon_golems<W: MobWorld + ?Sized>(&mut self, world: &W, now: i64, panic_check: bool, gossiped: &[usize]) {
        let n = self.mobs.len();
        for i in 0..n {
            let m = &self.mobs[i];
            let wants_golem = |o: &super::Mob| {
                o.alive()
                    && o.kind == MobKind::Villager
                    && o.villager.as_ref().is_some_and(|v| {
                        v.active
                            && v.golem_seen <= 0.0
                            && v.last_slept.is_some_and(|t| (0..GOLEM_SLEEP_TICKS).contains(&(now - t)))
                    })
            };
            if !wants_golem(m) {
                continue;
            }
            let fleeing = m.villager.as_ref().is_some_and(|v| v.fleeing);
            let needed = if fleeing && panic_check {
                3
            } else if gossiped.contains(&i) {
                5
            } else {
                continue;
            };
            let pos = m.pos;
            let in_box = |o: DVec3| {
                let d = o - pos;
                d.x.abs() <= GOLEM_BOX_XZ && d.z.abs() <= GOLEM_BOX_XZ && d.y.abs() <= GOLEM_BOX_Y
            };
            let mut eligible = 0;
            self.mob_index.visit(pos, GOLEM_BOX_Y, |j| {
                let o = &self.mobs[j];
                if eligible < 5 && wants_golem(o) && in_box(o.pos) {
                    eligible += 1;
                }
            });
            if eligible >= needed {
                let spawned = self.summon_golem_near(world, pos.floor().as_ivec3());
                if spawned {
                    self.mob_index.visit(pos, GOLEM_BOX_Y, |j| {
                        let o = &mut self.mobs[j];
                        if in_box(o.pos)
                            && o.kind == MobKind::Villager
                            && let Some(v) = &mut o.villager
                        {
                            v.golem_seen = 30.0;
                        }
                    });
                }
            }
        }
    }

    /// v1.0 second gap round R13: `SpawnUtil.trySpawnMob` with the
    /// villagers' arguments (10 attempts, 8 across, 6 up and down,
    /// `Strategy.LEGACY_IRON_GOLEM`, no collision check). Each attempt
    /// takes `randomBetweenInclusive(-8, 8)` for x and then z, starts 6
    /// above the villager's block and walks down to 6 below
    /// (`moveToPossibleSpawnPosition`) for a block the strategy accepts
    /// with air or a liquid above it, and stands the golem on it; the
    /// golem then needs `IronGolem.checkSpawnObstruction`: a floor an
    /// entity can stand on, `isValidEmptySpawnBlock` for its cell (fluid
    /// ignored) and the two above, and no living mob or player in its box
    /// (`isUnobstructed`). `checkSpawnRules` holds for any summoned golem
    /// (walk target value 0). Returns whether a golem was summoned.
    pub(super) fn summon_golem_near<W: MobWorld + ?Sized>(&mut self, world: &W, start: IVec3) -> bool {
        const TRIES: u32 = 10;
        const XZ: i32 = 8;
        const Y: i32 = 6;
        for _ in 0..TRIES {
            let dx = self.rng.next_int((2 * XZ + 1) as u32) as i32 - XZ;
            let dz = self.rng.next_int((2 * XZ + 1) as u32) as i32 - XZ;
            let column = start + IVec3::new(dx, 0, dz);
            // `setWithOffset(start, dx, 6, dz)`, then down a block at a time.
            let mut above = world.block(column + IVec3::Y * Y);
            let mut found = None;
            for y in (-Y..=Y).rev() {
                let cell = column + IVec3::Y * (y - 1);
                let here = world.block(cell);
                if let (Some(here), Some(up)) = (here, above)
                    && legacy_iron_golem_floor(here, up)
                {
                    found = Some(cell + IVec3::Y);
                    break;
                }
                above = here;
            }
            let Some(feet) = found else { continue };
            let at = feet.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
            if self.golem_obstruction_free(world, feet, at) {
                self.spawn(MobKind::IronGolem, at);
                return true;
            }
        }
        false
    }

    /// `IronGolem.checkSpawnObstruction` at `feet`.
    fn golem_obstruction_free<W: MobWorld + ?Sized>(&self, world: &W, feet: IVec3, at: DVec3) -> bool {
        use super::monster_spawns::{entity_can_stand_on, valid_empty_cell, valid_empty_cell_dry};
        let kind = MobKind::IronGolem;
        if !world.block(feet - IVec3::Y).is_some_and(entity_can_stand_on) {
            return false;
        }
        for dy in 1..3 {
            if !world.block(feet + IVec3::Y * dy).is_some_and(|b| valid_empty_cell(b, kind)) {
                return false;
            }
        }
        if !world.block(feet).is_some_and(|b| valid_empty_cell_dry(b, kind)) {
            return false;
        }
        let (lo, hi) = kind.shape().aabb(at);
        let overlaps = |(a, b): (DVec3, DVec3)| a.cmplt(hi).all() && lo.cmplt(b).all();
        !self.mobs.iter().any(|m| m.alive() && overlaps(m.aabb()))
            && !self.player_boxes.iter().any(|&(_, b)| overlaps(b))
    }

    /// `SnowGolem.aiStep`: `hurtServer(onFire, 1)` each tick where the
    /// biome melts it, which the hurt cooldown spaces to one hit in ten
    /// ticks (v1.14 Track 5; it came once a second before). Working out a
    /// biome samples the generator's noise, so each golem keeps the answer
    /// for the block it stands in. Its throws are its `RangedAttackGoal`'s
    /// (`mob::snow_golem`).
    pub(super) fn snow_golems<W: MobWorld + ?Sized>(&mut self, world: &W) {
        for i in 0..self.mobs.len() {
            let m = &mut self.mobs[i];
            if m.kind != MobKind::SnowGolem || !m.alive() {
                continue;
            }
            let p = m.pos.floor().as_ivec3();
            if !world.entity_ticking(p) {
                continue;
            }
            let melts = match m.melts {
                Some((cell, melts)) if cell == p => melts,
                _ => world.snow_golem_melts(p),
            };
            m.melts = Some((p, melts));
            let at = m.pos;
            if melts && m.damage_from(1.0, crate::simulation::damage::Cause::ON_FIRE, &mut self.rng) {
                self.drop_loot_with_fire(MobKind::SnowGolem, at, 0, false, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Mob, Rng, Target};
    use crate::physics::test_util::Grid;

    fn ctx(player: DVec3, targetable: bool) -> Ctx {
        Ctx::overworld(vec![Target::new(PlayerId::HOST, player, targetable)], 1.0)
    }

    #[test]
    fn snow_golems_melt_in_hot_biomes_and_the_nether_but_not_cave_biomes() {
        use crate::world::terrain::Biome;
        struct ClimateWorld {
            grid: Grid,
            surface: Biome,
            cave: Biome,
            nether: bool,
        }
        impl BlockSource for ClimateWorld {
            fn block(&self, p: IVec3) -> Option<Block> {
                self.grid.block(p)
            }
        }
        impl MobWorld for ClimateWorld {
            fn loaded(&self, _: IVec3) -> bool {
                true
            }
            fn surface(&self, _: i32, _: i32) -> Option<i32> {
                Some(0)
            }
            fn exposed(&self, _: IVec3) -> bool {
                true
            }
            fn biome(&self, _: i32, _: i32) -> Biome {
                self.surface
            }
            fn cave_biome(&self, _: IVec3) -> Biome {
                self.cave
            }
            fn nether_biome(&self, _: i32, _: i32) -> Option<crate::world::nether_biome::NetherBiome> {
                self.nether.then_some(crate::world::nether_biome::NetherBiome::NetherWastes)
            }
        }
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.3/mob_integrations.json")).unwrap();
        assert_eq!(fixture["snow_golem_dimension_melts"]["the_nether"], true);
        for (biome, nether, melts) in [
            (Biome::Desert, false, true),
            (Biome::Savanna, false, true),
            (Biome::WoodedBadlands, false, true),
            (Biome::LushCaves, false, false),
            (Biome::StonyPeaks, false, false),
            (Biome::Plains, true, true),
        ] {
            let world = ClimateWorld { grid: Grid::flat(0), surface: Biome::Desert, cave: biome, nether };
            let mut e = Entities::new(1);
            e.spawn(MobKind::SnowGolem, DVec3::new(0.5, 1., 0.5));
            e.snow_golems(&world);
            assert_eq!(e.mobs[0].health, if melts { 3. } else { 4. }, "{biome:?}, nether={nether}");
            // v1.14 Track 5: hurt every tick, which its cooldown lets
            // through each tenth: hits in ticks 1, 11, 21 and 31.
            let mut e = Entities::new(1);
            e.spawn(MobKind::SnowGolem, DVec3::new(0.5, 1., 0.5));
            let gone = (1..=60).find(|_| {
                e.update(0.05, &world, &ctx(DVec3::new(9., 1., 0.5), false));
                !e.mobs[0].alive()
            });
            assert_eq!(gone, melts.then_some(31), "{biome:?}, nether={nether}");
        }
    }

    #[test]
    fn patterns_match_java_and_reject_partial_builds() {
        let mut g = Grid::flat(0);
        let head = IVec3::new(0, 3, 0);
        g.set(head, Block::CARVED_PUMPKIN.with_facing(Facing::South));
        g.set(head - IVec3::Y, Block::IRON_BLOCK);
        g.set(head - IVec3::Y * 2, Block::IRON_BLOCK);
        assert!(pattern_at(&g, head).is_none(), "arms missing");
        g.set(head - IVec3::Y + IVec3::X, Block::IRON_BLOCK);
        g.set(head - IVec3::Y - IVec3::X, Block::IRON_BLOCK);
        let pattern = pattern_at(&g, head).unwrap();
        let (kind, yaw, feet) = spawn_feet(&pattern);
        assert_eq!(kind, MobKind::IronGolem);
        assert!((yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        assert!((feet.y - 1.05).abs() < 1e-6);
        g.set(head, Block::JACK_O_LANTERN);
        assert!(matches!(pattern_at(&g, head), Some(Pattern::Iron { .. })));

        let mut snow = Grid::flat(0);
        let top = IVec3::new(2, 4, 0);
        snow.set(top, Block::CARVED_PUMPKIN);
        snow.set(top - IVec3::Y, Block::SNOW);
        assert!(pattern_at(&snow, top).is_none());
        snow.set(top - IVec3::Y * 2, Block::SNOW);
        assert!(matches!(pattern_at(&snow, top), Some(Pattern::Snow { .. })));
        assert!(pattern_at(&snow, top - IVec3::Y).is_none());
    }

    #[test]
    fn golem_bodies_can_point_along_every_axis_with_both_perpendicular_arm_positions() {
        let head = IVec3::new(0, 5, 0);
        for pumpkin in [Block::CARVED_PUMPKIN, Block::JACK_O_LANTERN] {
            for down in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
                let neck = head + down;
                let base = neck + down;
                let feet = base.as_dvec3() + DVec3::new(0.5, 0.05, 0.5);
                let mut snow = Grid::flat(0);
                snow.set(neck, Block::SNOW);
                snow.set(base, Block::SNOW);
                snow.set(head, pumpkin.with_facing(Facing::East));
                let pattern = pattern_at(&snow, head).unwrap();
                assert_eq!(spawn_feet(&pattern), (MobKind::SnowGolem, std::f32::consts::FRAC_PI_2, feet));
                for arm in [IVec3::X, IVec3::Y, IVec3::Z] {
                    if arm.dot(down) != 0 {
                        continue;
                    }
                    let mut iron = Grid::flat(0);
                    for p in [neck, base, neck - arm, neck + arm] {
                        iron.set(p, Block::IRON_BLOCK);
                    }
                    iron.set(head, pumpkin.with_facing(Facing::North));
                    let pattern = pattern_at(&iron, head).unwrap();
                    assert_eq!(spawn_feet(&pattern), (MobKind::IronGolem, std::f32::consts::FRAC_PI_2, feet));
                    for corner in [head - arm, head + arm, base - arm, base + arm] {
                        iron.set(corner, Block::WATER);
                        assert!(pattern_at(&iron, head).is_none(), "blocked corner {corner} for {down}, {arm}");
                        iron.set(corner, Block::AIR);
                    }
                }
            }
        }
    }

    #[test]
    fn competing_patterns_use_snow_first_then_java_origin_and_direction_order() {
        let mut g = Grid::flat(0);
        let head = IVec3::new(0, 5, 0);
        g.set(head, Block::CARVED_PUMPKIN);
        for down in [IVec3::Y, IVec3::NEG_Y] {
            let neck = head + down;
            for at in [neck, neck + down, neck + IVec3::X, neck - IVec3::X, neck + IVec3::Z, neck - IVec3::Z] {
                g.set(at, Block::IRON_BLOCK);
            }
        }
        // With the origin east of the pumpkin, north-facing patterns
        // (body above the pumpkin) precede south-facing ones.
        let Some(Pattern::Iron { cells, .. }) = pattern_at(&g, head) else { panic!() };
        assert_eq!(cells[2], head + IVec3::Y * 2);
        assert!(cells.contains(&(head + IVec3::Y + IVec3::X)), "east origin precedes south");
        for down in [IVec3::NEG_Z, IVec3::Z] {
            g.set(head + down, Block::SNOW);
            g.set(head + down * 2, Block::SNOW);
        }
        let Some(Pattern::Snow { cells, .. }) = pattern_at(&g, head) else { panic!() };
        assert_eq!(cells[2], head + IVec3::Z * 2);
    }

    #[test]
    fn snow_origins_run_x_first_then_y_then_z_in_the_positive_search_cube() {
        let mut g = Grid::flat(0);
        let trigger = IVec3::new(-6, 5, -4);
        g.set(trigger, Block::CARVED_PUMPKIN);
        let offsets = [IVec3::X * 2, IVec3::Y, IVec3::Z, IVec3::ONE * 2];
        for offset in offsets.into_iter().chain([IVec3::NEG_X, IVec3::X * 3]) {
            let head = trigger + offset;
            g.set(head, Block::JACK_O_LANTERN);
            g.set(head + IVec3::Z, Block::SNOW);
            g.set(head + IVec3::Z * 2, Block::SNOW);
        }
        for offset in offsets {
            let head = trigger + offset;
            let Some(Pattern::Snow { cells, .. }) = pattern_at(&g, trigger) else { panic!("missing {offset}") };
            assert_eq!(cells, [head, head + IVec3::Z, head + IVec3::Z * 2]);
            g.set(head, Block::AIR);
        }
        assert!(pattern_at(&g, trigger).is_none());
    }

    #[test]
    fn iron_search_bounds_the_top_corner_even_when_the_head_is_outside() {
        let trigger = IVec3::new(0, 5, 0);
        for (x, found) in [(-2, false), (-1, true), (3, true), (4, false)] {
            let mut g = Grid::flat(0);
            let head = trigger + IVec3::new(x, 1, 0);
            let neck = head + IVec3::Y;
            let base = neck + IVec3::Y;
            g.set(trigger, Block::CARVED_PUMPKIN);
            g.set(head, Block::JACK_O_LANTERN);
            for p in [neck, base, neck - IVec3::X, neck + IVec3::X] {
                g.set(p, Block::IRON_BLOCK);
            }
            let matched = pattern_at(&g, trigger).map(|pattern| {
                let Pattern::Iron { cells, .. } = pattern else { panic!() };
                [cells[0], cells[1], cells[2]]
            });
            assert_eq!(matched, found.then_some([head, neck, base]), "head at {head}");
        }
    }

    #[test]
    fn iron_orientations_at_one_corner_follow_forward_then_up_order() {
        let mut g = Grid::flat(0);
        let trigger = IVec3::new(0, 5, 0);
        let corner = trigger + IVec3::Y;
        g.set(trigger, Block::CARVED_PUMPKIN);
        // Facing down, up=north (body south) precedes up=south (body
        // north). Facing north with up=down comes after both.
        for (right, down) in [(IVec3::X, IVec3::Z), (IVec3::NEG_X, IVec3::NEG_Z), (IVec3::NEG_X, IVec3::Y)] {
            let head = corner + right;
            let neck = head + down;
            g.set(head, Block::JACK_O_LANTERN);
            for p in [neck, neck + down, neck - right, neck + right] {
                g.set(p, Block::IRON_BLOCK);
            }
        }
        let Some(Pattern::Iron { cells, .. }) = pattern_at(&g, trigger) else { panic!() };
        assert_eq!(cells[0], corner + IVec3::X);
        assert_eq!(cells[2], corner + IVec3::X + IVec3::Z * 2);
        g.set(cells[0], Block::AIR);
        let Some(Pattern::Iron { cells, .. }) = pattern_at(&g, trigger) else { panic!() };
        assert_eq!(cells[2], corner - IVec3::X - IVec3::Z * 2);
    }

    #[test]
    fn iron_golem_has_one_hundred_health_and_drops_iron_and_poppies() {
        assert_eq!(MobKind::IronGolem.max_health(), 100.0);
        assert_eq!(MobKind::SnowGolem.max_health(), 4.0);
        let mut rng = Rng::new(3);
        let mut iron = false;
        let mut poppy = false;
        for _ in 0..30 {
            for (item, n) in MobKind::IronGolem.drops(&mut rng, 0) {
                if item == crate::item::Item::IRON_INGOT {
                    assert!((3..=5).contains(&n));
                    iron = true;
                }
                if item == crate::item::Item::from(Block::POPPY) {
                    assert!((1..=2).contains(&n));
                    poppy = true;
                }
            }
        }
        assert!(iron && poppy);
        for _ in 0..100 {
            let damage = iron_damage(&mut rng);
            assert!((7.5..=21.5).contains(&damage));
            assert_eq!(Difficulty::Peaceful.mob_damage(damage), 0.0);
        }
    }

    #[test]
    fn golem_knocks_a_zombie_up_while_a_villager_is_near() {
        let world = Grid::flat(0);
        let mut e = Entities::new(1);
        e.spawn(MobKind::IronGolem, DVec3::new(0.5, 1.0, 0.5));
        e.spawn(MobKind::Zombie, DVec3::new(2.0, 1.0, 0.5));
        e.spawn(MobKind::Villager, DVec3::new(4.0, 1.0, 0.5));
        // v1.2 Track 2: the golem's mob target goal rolls one in
        // `reducedTickDelay(5)` each full update, then its melee goal hits.
        // By night, so the zombie isn't burning (a hit inside its hurt
        // cooldown takes no knockback).
        let night = Ctx {
            daylight: 0.0,
            spawn_light: crate::simulation::lighting::SpawnLight::NIGHT,
            ..ctx(DVec3::new(40.0, 1.0, 0.5), false)
        };
        let mut events = Vec::new();
        let swung = |ev: &[EntityEvent]| {
            ev.iter().any(|x| {
                matches!(
                    x,
                    EntityEvent::Sound {
                        sound: crate::entity::MobSound::Event(crate::event_cues::Cue::IronGolemAttack),
                        ..
                    }
                )
            })
        };
        for _ in 0..80 {
            events = e.update(0.05, &world, &night);
            if swung(&events) {
                break;
            }
            e.mobs[1].pos = DVec3::new(2.0, 0.0, 0.5);
        }
        assert!(swung(&events), "the golem swung at the zombie");
        assert!(e.mobs[1].health < MobKind::Zombie.max_health(), "zombie health {}", e.mobs[1].health);
        assert!(events.iter().all(|ev| !matches!(ev, EntityEvent::PlayerHit { .. })));
        // `IronGolem.doHurtTarget`'s 0.4 lift (less the zombie's knockback
        // resistance) throws it well clear of the ground. v1.2 Track 2: the
        // hit is now the melee goal's, so it is read over the next ticks.
        let ground = 0.0;
        let mut top = e.mobs[1].pos.y;
        let mut trace = vec![(e.mobs[1].pos.y, e.mobs[1].vel.y, e.mobs[1].health)];
        for _ in 0..8 {
            e.update(0.05, &world, &night);
            top = top.max(e.mobs[1].pos.y);
            trace.push((e.mobs[1].pos.y, e.mobs[1].vel.y, e.mobs[1].health));
        }
        assert!(top - ground > 0.5, "knocked up {} blocks: {trace:?}", top - ground);
        let before = e.mobs[0].health;
        e.mobs[0].vel = DVec3::ZERO;
        e.attack(0, DVec3::X, 1.0);
        assert_eq!(e.mobs[0].health, before - 1.0);
        assert_eq!(e.mobs[0].vel, DVec3::ZERO, "iron golems ignore knockback");
        let player = ctx(DVec3::new(1.2, 1.0, 0.5), true);
        let mut angry = Vec::new();
        for _ in 0..40 {
            angry.extend(e.update(0.05, &world, &player));
        }
        assert!(
            angry.iter().any(|ev| matches!(ev, EntityEvent::PlayerHit { damage, .. } if (7.5..=21.5).contains(damage)))
        );
    }

    #[test]
    fn wild_golems_attack_players_a_nearby_villager_rates_at_minus_one_hundred() {
        let world = Grid::flat(0);
        let hit = |e: &mut Entities, near: DVec3| {
            (0..40).any(|_| {
                e.update(0.05, &world, &ctx(near, true)).iter().any(|ev| {
                    matches!(
                        ev,
                        EntityEvent::PlayerHit {
                            cause: crate::simulation::damage::Cause { text: "was slain by an iron golem", .. },
                            ..
                        }
                    )
                })
            })
        };
        let mut e = Entities::new(1);
        e.spawn(MobKind::IronGolem, DVec3::new(0.5, 1.0, 0.5));
        e.spawn(MobKind::Villager, DVec3::new(6.5, 1.0, 0.5));
        let near = DVec3::new(2.0, 1.0, 0.5);
        assert!(!hit(&mut e, near), "a neutral player is left alone");
        // Major negative gossip weighs 5: 25 * 5 = -125 <= -100.
        e.mobs[1].villager.as_mut().unwrap().gossip.add(PlayerId::HOST, 0, 25);
        assert!(hit(&mut e, near), "reputation -125 draws the golem");
        // A built golem protects its maker; one with the villager out of the 10-block box ignores it.
        let mut built = Entities::new(1);
        built.spawn(MobKind::IronGolem, DVec3::new(0.5, 1.0, 0.5));
        built.mobs[0].built = true;
        built.spawn(MobKind::Villager, DVec3::new(6.5, 1.0, 0.5));
        built.mobs[1].villager.as_mut().unwrap().gossip.add(PlayerId::HOST, 0, 25);
        assert!(!hit(&mut built, near));
        let mut far = Entities::new(1);
        far.spawn(MobKind::IronGolem, DVec3::new(0.5, 1.0, 0.5));
        far.spawn(MobKind::Villager, DVec3::new(30.5, 1.0, 0.5));
        far.mobs[1].villager.as_mut().unwrap().gossip.add(PlayerId::HOST, 0, 25);
        assert!(!hit(&mut far, near));
    }

    #[test]
    fn iron_golem_player_event_is_scaled_once_by_the_app() {
        let mut e = Entities::new(1);
        e.spawn(MobKind::IronGolem, DVec3::new(0.5, 1.0, 0.5));
        e.attack(0, DVec3::X, 1.0);
        let events = e.update_difficulty(0.05, &Grid::flat(0), &ctx(DVec3::new(1.2, 1.0, 0.5), true), Difficulty::Hard);
        let raw = events
            .iter()
            .find_map(|event| match event {
                EntityEvent::PlayerHit { damage, .. } => Some(*damage),
                _ => None,
            })
            .expect("angry golem must hit the nearby player");
        assert!((7.5..=21.5).contains(&raw));
        assert!((11.25..=32.25).contains(&Difficulty::Hard.mob_damage(raw)));
    }
    #[test]
    fn panicking_villagers_summon_one_golem() {
        let world = Grid::flat(0);
        let mut e = Entities::new(2);
        for x in 0..3 {
            e.spawn(MobKind::Villager, DVec3::new(x as f64 + 0.5, 1.0, 0.5));
            e.mobs[x].villager.as_mut().unwrap().fleeing = true;
            e.mobs[x].villager.as_mut().unwrap().last_slept = Some(0);
        }
        // `VillagerPanicTrigger` checks every 100 ticks: not on the next tick.
        e.gossip_timer = 2.0;
        e.life_tick(&world);
        assert_eq!(e.count(MobKind::IronGolem), 0);
        e.life_tick(&world);
        assert_eq!(e.count(MobKind::IronGolem), 1);
        e.life_tick(&world);
        assert_eq!(e.count(MobKind::IronGolem), 1, "30s calm after a summon");
        for mob in &mut e.mobs {
            if let Some(v) = &mut mob.villager {
                v.fleeing = false;
            }
        }
        e.mobs.retain(|m| m.kind != MobKind::IronGolem);
        e.life_tick(&world);
        assert_eq!(e.count(MobKind::IronGolem), 0, "calm villagers do not summon on a panic check");
    }

    #[test]
    fn distant_villages_summon_independently_and_remember_detected_golems() {
        let world = Grid::flat(0);
        let mut e = Entities::new(2);
        for offset in [0.0, 80.0] {
            for x in 0..3 {
                e.spawn(MobKind::Villager, DVec3::new(offset + x as f64, 1.0, 0.0));
                let v = e.mobs.last_mut().unwrap().villager.as_mut().unwrap();
                v.last_slept = Some(0);
                v.fleeing = true;
            }
        }
        e.gossip_timer = 0.0;
        e.life_tick(&world);
        assert_eq!(e.count(MobKind::IronGolem), 2);
        e.mobs.retain(|m| m.kind != MobKind::IronGolem);
        let mut restored = Entities::new(8);
        restored.load_villagers(&e.villagers_to_string());
        // Panic is sensed again after loading; only the golem memory persists.
        for m in &mut restored.mobs {
            m.villager.as_mut().unwrap().fleeing = true;
        }
        restored.life_tick(&world);
        assert_eq!(restored.count(MobKind::IronGolem), 0);
        for _ in 0..29 {
            restored.life_tick(&world);
        }
        assert_eq!(restored.count(MobKind::IronGolem), 2);
    }
    #[test]
    fn a_hit_does_not_shove_an_iron_golem() {
        let mut mob = Mob::new(MobKind::IronGolem, DVec3::new(0.5, 1.0, 0.5), 0.0);
        let mut rng = Rng::new(1);
        assert!(!mob.damage(10.0, Some(DVec3::new(6.0, 5.0, 0.0)), &mut rng));
        assert_eq!(mob.health, 90.0);
        assert_eq!(mob.vel, DVec3::ZERO);
        assert_ne!(mob.ai, crate::entity::mob::Ai::Panic);
    }

    #[test]
    fn a_hard_zombie_converts_a_villager_and_keeps_the_profession() {
        let mut e = Entities::new(4);
        e.spawn(MobKind::Zombie, DVec3::new(0.5, 1.0, 0.5));
        e.spawn(MobKind::Villager, DVec3::new(1.6, 1.0, 0.5));
        e.mobs[0].difficulty = Difficulty::Hard;
        e.mobs[1].villager.as_mut().unwrap().set_profession(Profession::Farmer);
        let offers = e.mobs[1].villager.as_ref().unwrap().offers;
        e.mobs[1].health = 1.0;
        let c = ctx(DVec3::new(40.0, 1.0, 0.5), false);
        e.assign_hunts(&c);
        e.mobs[0].strike = true;
        let mut events = Vec::new();
        e.resolve_strikes(&c, &mut events);
        assert_eq!(e.mobs[1].kind, MobKind::ZombieVillager);
        assert_eq!(e.mobs[1].health, MobKind::ZombieVillager.max_health());
        assert_eq!(e.mobs[1].villager.as_ref().unwrap().profession, Profession::Farmer);
        assert_eq!(e.mobs[1].villager.as_ref().unwrap().offers, offers);
        assert!(events.iter().all(|ev| !matches!(ev, EntityEvent::MobKilled { .. })));

        e.mobs[1].kind = MobKind::Villager;
        e.mobs[1].health = 1.0;
        e.mobs[0].difficulty = Difficulty::Easy;
        e.assign_hunts(&c);
        e.mobs[0].strike = true;
        events.clear();
        e.resolve_strikes(&c, &mut events);
        assert_eq!(e.mobs[1].kind, MobKind::Villager);
        assert!(events.iter().any(|ev| matches!(ev, EntityEvent::MobKilled { .. })));
    }

    #[test]
    fn weakness_and_a_golden_apple_cure_into_a_discount() {
        let world = Grid::flat(1);
        let mut e = Entities::new(9);
        e.spawn(MobKind::Villager, DVec3::new(0.5, 1.0, 0.5));
        e.mobs[0].kind = MobKind::ZombieVillager;
        e.mobs[0].villager.as_mut().unwrap().set_profession(Profession::Cleric);
        assert!(!e.try_cure(0), "a golden apple does nothing without weakness");
        e.mobs[0].weakness_left = 30.0;
        assert!(e.try_cure(0));
        assert!((180.0..=300.0).contains(&e.mobs[0].convert_left));
        assert!(!e.try_cure(0), "a second apple does not restart the cure");
        e.mobs[0].convert_left = 0.05;
        e.update(0.05, &world, &ctx(DVec3::new(30.0, 1.0, 0.5), false));
        assert_eq!(e.mobs[0].kind, MobKind::Villager);
        let v = e.mobs[0].villager.as_ref().unwrap();
        assert_eq!(v.gossip.reputation(PlayerId::HOST), 125);
        assert_eq!(v.profession, Profession::Cleric);
        // R13: the cured villager's trades draw on the world pass.
        let v = e.mobs[0].villager.as_mut().unwrap();
        v.fill_trades(&mut crate::world::loot::RandomSequences::default(), 0);
        let offer = v.offers.iter().copied().flatten().next().unwrap();
        assert!(v.priced(offer).count <= offer.price().count);
        assert!(v.priced(offer).count >= 1);
    }

    #[test]
    fn a_new_zombie_villager_has_a_profession() {
        let mut e = Entities::new(2);
        for _ in 0..50 {
            e.spawn(MobKind::Zombie, DVec3::new(2.0, 1.0, 0.5));
            e.make_zombie_villager();
            let mob = e.mobs.pop().unwrap();
            assert_eq!(mob.kind, MobKind::ZombieVillager);
            assert_ne!(mob.villager.unwrap().profession, Profession::None);
        }
    }
}
