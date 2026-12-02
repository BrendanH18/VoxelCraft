//! Village life beyond residents: golem patterns, summons, and who they hit.
//!
//! Summoning needs recent sleep, three panicking or five gossiping villagers,
//! no recently detected golem, and a supported unobstructed spawn position.
//!
//! Player-built golems use Java's patterns (the pumpkin is placed last).
//! Iron: a T of iron blocks under the pumpkin, arms on either horizontal
//! axis. Snow: two snow blocks under the pumpkin. Jack o'lanterns count.
use glam::{DVec3, IVec3};

use super::thrown::{self, Thrown};
#[cfg(test)]
use super::villager::Profession;
use super::{Ctx, Entities, EntityEvent, MobKind, MobSound, MobWorld, PlayerId};
#[cfg(test)]
use crate::simulation::difficulty::Difficulty;
use crate::world::block::{Block, Facing};
use crate::world::pumpkin_blocks;

/// Cells a freshly placed head turned into a golem, pumpkin included.
pub enum Pattern {
    Iron { yaw: f32, cells: [IVec3; 5] },
    Snow { yaw: f32, cells: [IVec3; 3] },
}

fn facing_yaw(facing: Facing) -> f32 {
    match facing {
        Facing::East => 0.0,
        Facing::South => std::f32::consts::FRAC_PI_2,
        Facing::West => std::f32::consts::PI,
        Facing::North => -std::f32::consts::FRAC_PI_2,
    }
}

/// Java's build, if `pos` is a carved pumpkin or jack o'lantern placed last.
pub fn pattern_at(world: &impl crate::physics::BlockSource, pos: IVec3) -> Option<Pattern> {
    let head = world.block(pos)?;
    if !pumpkin_blocks::is_head(head) {
        return None;
    }
    let yaw = facing_yaw(head.oriented().map_or(Facing::South, |(_, f)| f));
    let neck = pos - IVec3::Y;
    let hip = neck - IVec3::Y;
    if world.block(neck) == Some(Block::IRON_BLOCK) && world.block(hip) == Some(Block::IRON_BLOCK) {
        for (a, b) in [(IVec3::X, IVec3::NEG_X), (IVec3::Z, IVec3::NEG_Z)] {
            if world.block(neck + a) == Some(Block::IRON_BLOCK)
                && world.block(neck + b) == Some(Block::IRON_BLOCK)
                && [pos + a, pos + b, hip + a, hip + b].into_iter().all(|p| world.block(p) == Some(Block::AIR))
            {
                return Some(Pattern::Iron { yaw, cells: [pos, neck, hip, neck + a, neck + b] });
            }
        }
    }
    if world.block(neck) == Some(Block::SNOW) && world.block(hip) == Some(Block::SNOW) {
        return Some(Pattern::Snow { yaw, cells: [pos, neck, hip] });
    }
    None
}

/// Kind, yaw and feet position for a finished pattern.
pub fn spawn_feet(pattern: &Pattern) -> (MobKind, f32, DVec3) {
    match *pattern {
        Pattern::Iron { yaw, cells } => (MobKind::IronGolem, yaw, cells[2].as_dvec3() + DVec3::new(0.5, 0.0, 0.5)),
        Pattern::Snow { yaw, cells } => (MobKind::SnowGolem, yaw, cells[2].as_dvec3() + DVec3::new(0.5, 0.0, 0.5)),
    }
}

/// Java rolls 7.5–21.5 raw damage. PlayerHit events carry unscaled
/// damage; the app applies difficulty once, then armor/hurt immunity.
pub fn iron_damage(rng: &mut super::Rng) -> f32 {
    7.5 + rng.next_int(15) as f32
}

/// `NeutralMob.isAngryAt`: only the persistent target. A golem angry at
/// every player (`universal_anger`) has one picked in `neutral` first.
fn anger_target<'a>(mob: &super::Mob, ctx: &'a Ctx) -> Option<&'a super::Target> {
    let owner = mob.angry_player?;
    ctx.players.iter().find(|p| p.id == owner && p.alive && p.targetable)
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
const HOSTILE_REPUTATION: i16 = -100;

/// Remove a finished pumpkin pattern and spawn the golem that was built.
pub fn finish_golems(world: &mut crate::world::World, entities: &mut Entities) {
    for pos in std::mem::take(&mut world.golem_heads) {
        let Some(pattern) = pattern_at(world, pos) else {
            finish_copper_pattern(world, entities, pos);
            continue;
        };
        let (kind, yaw, feet) = spawn_feet(&pattern);
        let (cells, n) = match pattern {
            Pattern::Iron { cells, .. } => (cells, 5),
            Pattern::Snow { cells, .. } => ([cells[0], cells[1], cells[2], cells[0], cells[0]], 3),
        };
        for cell in cells.into_iter().take(n) {
            world.set_block(cell, Block::AIR);
        }
        entities.spawn(kind, feet);
        if let Some(mob) = entities.mobs.last_mut() {
            mob.yaw = yaw;
            mob.built = true;
        }
    }
}

/// The two-cell Java copper pattern accepts any of the eight full copper
/// blocks. BlockPattern permits vertical, sideways and inverted arrangements.
fn finish_copper_pattern(world: &mut crate::world::World, entities: &mut Entities, head: IVec3) {
    use crate::world::{
        copper::{self, Copper, Family},
        double_chest,
    };
    let Some(pumpkin) = world.get_block(head).filter(|b| pumpkin_blocks::is_head(*b)) else { return };
    let facing = pumpkin.oriented().map_or(Facing::South, |(_, facing)| facing);
    let Some((at, source)) =
        // BlockPattern.find tries forward/up in Direction.values order;
        // the copper row is -up and parallel pairs are skipped.
        [IVec3::Z, IVec3::NEG_Z, IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y].into_iter().find_map(|offset| {
            let at = head + offset;
            world.get_block(at).and_then(copper::state).filter(|c| c.family == Family::Block).map(|c| (at, c))
        })
    else {
        return;
    };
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
    // Java replaces the copper with a chest; it never drops the construction
    // blocks. The golem appears at the pumpkin with Java's initial south yaw.
    world.set_block(head, Block::AIR);
    world.set_block(at, chest);
    let i = entities.spawn_copper_golem(head.as_dvec3() + DVec3::new(0.5, 0.05, 0.5), source.stage, false);
    entities.mobs[i].yaw = std::f32::consts::FRAC_PI_2;
    entities.mobs[i].built = true;
}

impl Entities {
    /// Java `DefendVillageTargetGoal.canUse`: a wild iron golem targets a player within
    /// `inflate(10, 8, 10)` of itself whom a villager in that box rates at -100 or worse.
    fn reputation_foe<'a>(&self, i: usize, ctx: &'a Ctx) -> Option<&'a super::Target> {
        let golem = &self.mobs[i];
        if golem.kind != MobKind::IronGolem || golem.built || !golem.alive() {
            return None;
        }
        let shape = golem.shape();
        let reach = DVec3::new(10.0 + shape.half_width, 8.0, 10.0 + shape.half_width);
        let low = golem.pos - reach;
        let high = golem.pos + DVec3::new(reach.x, shape.height + 8.0, reach.z);
        let inside = |p: DVec3| p.cmpge(low).all() && p.cmple(high).all();
        let mut foe = None;
        self.mob_index.visit(golem.pos, 11.0, |j| {
            let m = &self.mobs[j];
            let (true, true, Some(v)) = (m.kind == MobKind::Villager, m.alive() && inside(m.pos), &m.villager) else {
                return;
            };
            for p in &ctx.players {
                if p.targetable
                    && p.alive
                    && inside(p.pos)
                    && v.reputation_of(p.id) <= HOSTILE_REPUTATION
                    && foe.is_none_or(|f: &super::Target| {
                        p.pos.distance_squared(golem.pos) < f.pos.distance_squared(golem.pos)
                    })
                {
                    foe = Some(p);
                }
            }
        });
        foe
    }

    /// The player an iron golem is set on: an unpopular one first, then whoever hit it.
    fn player_foe<'a>(&self, i: usize, ctx: &'a Ctx) -> Option<&'a super::Target> {
        self.reputation_foe(i, ctx).or_else(|| {
            let m = &self.mobs[i];
            if m.angry_at_player() { anger_target(m, ctx) } else { None }
        })
    }

    /// Point iron golems at monsters near villagers, or at a player who hit them.
    /// Built golems never retaliate against players.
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
                    MobKind::IronGolem if self.player_foe(i, ctx).is_some() => self
                        .player_foe(i, ctx)
                        .filter(|p| p.pos.distance_squared(pos) < GOLEM_RANGE * GOLEM_RANGE)
                        .map(|p| (p.pos, p.eye_height())),
                    MobKind::IronGolem => self
                        .mob_index
                        .nearest(&self.mobs, pos, GOLEM_RANGE, |o| o.kind.is_hostile() && o.kind != MobKind::Creeper)
                        .map(|j| (self.mobs[j].pos, self.mobs[j].eye_height())),
                    // R12e: the drowned's villager goal is on its table.
                    MobKind::Zombie | MobKind::Husk | MobKind::ZombieVillager => self
                        .mob_index
                        .nearest(&self.mobs, pos, GOLEM_RANGE, |o| o.kind == MobKind::Villager)
                        .filter(|&j| {
                            !ctx.nearest_target(pos)
                                .is_some_and(|p| p.pos.distance_squared(pos) < self.mobs[j].pos.distance_squared(pos))
                        })
                        .map(|j| (self.mobs[j].pos, self.mobs[j].eye_height())),
                    // Wandering traders flee through `AvoidEntityGoal` (`mob::goals`).
                    // Java creepers do not flee golems (they flee cats/ocelots).
                    _ => None,
                }
            };
            self.mobs[i].hunt = hunt.map(|h| h.0);
            self.mobs[i].hunt_eye = hunt.map_or(1.0, |h| h.1);
            self.mobs[i].strike = false;
        }
    }

    /// Land the swings `think` asked for. Angry golems hit players; the rest hit monsters.
    pub(super) fn resolve_strikes(&mut self, ctx: &Ctx, events: &mut Vec<EntityEvent>) {
        let n = self.mobs.len();
        for i in 0..n {
            if !self.mobs[i].strike || !self.mobs[i].alive() {
                continue;
            }
            self.mobs[i].strike = false;
            let pos = self.mobs[i].pos;
            let kind = self.mobs[i].kind;
            if kind == MobKind::Enderman {
                self.enderman_strike(i, events);
                continue;
            }
            if kind == MobKind::IronGolem
                && let Some(player) = self.player_foe(i, ctx)
                && player.pos.distance_squared(pos) < 9.0
            {
                let dir = (player.pos - pos).normalize_or_zero();
                events.push(EntityEvent::PlayerHit {
                    // v1.0 second gap round R3: `IronGolem.doHurtTarget`:
                    // `hurtServer`'s push, then, for a hit that landed,
                    // `0.4F * max(0, 1 - knockback_resistance)` blocks a tick
                    // added upward (a `Throw` with no horizontal part and
                    // `strength 1 * lift 0.8 * 0.5`).
                    java: Some(crate::knockback::Hit {
                        pushes: [Some(crate::knockback::Push::hurt(pos, player.pos)), None],
                        punch: None,
                        throw: Some(crate::knockback::Throw {
                            strength: 1.0,
                            dx: 0.0,
                            dz: 0.0,
                            turn: 0.0,
                            reach: 0.0,
                            lift: 0.8,
                        }),
                    }),
                    player: player.id,
                    damage: iron_damage(&mut self.rng),
                    knockback: (dir * 6.0 + DVec3::Y * 8.0).as_vec3(),
                    cause: crate::simulation::damage::Cause::mob("was slain by an iron golem")
                        .by(Some(super::trident::Owner::Mob(self.mobs[i].uid))),
                });
                // R16c: `doHurtTarget`'s `IRON_GOLEM_ATTACK` (1, 1).
                events
                    .push(EntityEvent::Sound { sound: MobSound::Event(crate::event_cues::Cue::IronGolemAttack), pos });
                continue;
            }
            if kind.is_zombie() {
                let bitten = self.mob_index.nearest(&self.mobs, pos, 1.5, |m| m.kind == MobKind::Villager);
                if let Some(j) = bitten {
                    self.infect_or_hit(i, j, events);
                }
                continue;
            }
            let victim = (kind == MobKind::IronGolem)
                .then(|| {
                    self.mob_index.nearest(&self.mobs, pos, 3.0, |m| m.kind.is_hostile() && m.kind != MobKind::Creeper)
                })
                .flatten();
            let Some(j) = victim else { continue };
            let damage = iron_damage(&mut self.rng);
            self.hit_mob(i, j, damage, 8.0, events);
            events.push(EntityEvent::Sound { sound: MobSound::Event(crate::event_cues::Cue::IronGolemAttack), pos });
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
            let uid = self.mobs[attacker].uid;
            self.wither_hurt_by_mob(victim, uid);
        }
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

    /// Once a second: summon village golems and let snow golems throw.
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
        self.snow_golems(world);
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

    fn snow_golems<W: MobWorld + ?Sized>(&mut self, world: &W) {
        let n = self.mobs.len();
        for i in 0..n {
            if !self.mobs[i].alive()
                || self.mobs[i].kind != MobKind::SnowGolem
                || !world.entity_ticking(self.mobs[i].pos.floor().as_ivec3())
            {
                continue;
            }
            let pos = self.mobs[i].pos;
            let p = pos.floor().as_ivec3();
            if world.snow_golem_melts(p) {
                let at = self.mobs[i].pos;
                // `SnowGolem.aiStep`: `hurtServer(onFire, 1)` each tick, which
                // the hurt cooldown spaces (v1.0 gap Track 8d).
                if self.mobs[i].damage_from(1.0, crate::simulation::damage::Cause::ON_FIRE, &mut self.rng) {
                    self.drop_loot_with_fire(MobKind::SnowGolem, at, 0, false, false);
                }
                if !self.mobs[i].alive() {
                    continue;
                }
            }
            let target = self
                .mob_index
                .nearest(&self.mobs, pos, 10.0, |m| m.kind.is_hostile())
                .map(|j| self.mobs[j].pos + DVec3::Y);
            let Some(at) = target else { continue };
            let eye = pos + DVec3::Y * 1.2;
            let mut snow =
                Thrown::launch(thrown::Kind::Snowball, PlayerId::HOST, eye, at - eye, DVec3::ZERO, &mut self.rng);
            snow.owner = None;
            snow.shooter = Some(self.mobs[i].uid);
            self.sculk.shot(eye, crate::world::vibration::EventSource::mob(self.mobs[i].uid));
            self.thrown.push(snow);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Mob, Rng, Target};
    use crate::physics::BlockSource;
    use crate::physics::test_util::Grid;
    use crate::world::terrain::Dimension;

    fn ctx(player: DVec3, targetable: bool) -> Ctx {
        Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::DAY,
            players: vec![Target::new(PlayerId::HOST, player, targetable)],
            daylight: 1.0,
            spawning: false,
            raining: false,
            dimension: Dimension::Overworld,
        }
    }

    struct Beds {
        grid: Grid,
        beds: Vec<IVec3>,
    }
    impl BlockSource for Beds {
        fn block(&self, p: IVec3) -> Option<Block> {
            self.grid.block(p)
        }
    }
    impl MobWorld for Beds {
        fn loaded(&self, _: IVec3) -> bool {
            true
        }
        fn surface(&self, _: i32, _: i32) -> Option<i32> {
            Some(0)
        }
        fn exposed(&self, _: IVec3) -> bool {
            true
        }
        fn village_pois(&self, visit: &mut dyn FnMut(IVec3, Block)) {
            for p in &self.beds {
                visit(*p, Block::BED_HEAD);
            }
        }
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
        assert!((feet.y - 1.0).abs() < 1e-6);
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
    fn iron_golem_has_one_hundred_health_and_drops_iron_and_poppies() {
        assert_eq!(MobKind::IronGolem.max_health(), 100.0);
        assert_eq!(MobKind::SnowGolem.max_health(), 4.0);
        assert!(!MobKind::IronGolem.spawns_in(Dimension::Overworld));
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
        let events = e.update(0.05, &world, &ctx(DVec3::new(40.0, 1.0, 0.5), false));
        assert!(e.mobs[1].health < MobKind::Zombie.max_health(), "zombie health {}", e.mobs[1].health);
        // `IronGolem.doHurtTarget` scales its 0.4 lift by `1 - knockback
        // resistance`, which a zombie's spawn bonus raises by up to 0.05.
        let lift = 8.0 * (1.0 - e.mobs[1].knockback_resistance());
        assert!(lift < 8.0 && e.mobs[1].vel.y >= lift - 1e-9, "knockup {} for {lift}", e.mobs[1].vel.y);
        assert!(events.iter().all(|ev| !matches!(ev, EntityEvent::PlayerHit { .. })));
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
    fn panicking_villagers_summon_one_golem_beside_enough_beds() {
        let world =
            Beds { grid: Grid::flat(0), beds: vec![IVec3::new(1, 1, 0), IVec3::new(2, 1, 0), IVec3::new(3, 1, 0)] };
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
        let world = Beds { grid: Grid::flat(0), beds: vec![] };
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
        e.mobs[0].strike = true;
        let mut events = Vec::new();
        e.mob_index.rebuild(&e.mobs);
        e.resolve_strikes(&ctx(DVec3::new(40.0, 1.0, 0.5), false), &mut events);
        assert_eq!(e.mobs[1].kind, MobKind::ZombieVillager);
        assert_eq!(e.mobs[1].health, MobKind::ZombieVillager.max_health());
        assert_eq!(e.mobs[1].villager.as_ref().unwrap().profession, Profession::Farmer);
        assert_eq!(e.mobs[1].villager.as_ref().unwrap().offers, offers);
        assert!(events.iter().all(|ev| !matches!(ev, EntityEvent::MobKilled { .. })));

        e.mobs[1].kind = MobKind::Villager;
        e.mobs[1].health = 1.0;
        e.mobs[0].difficulty = Difficulty::Easy;
        e.mobs[0].strike = true;
        events.clear();
        e.mob_index.rebuild(&e.mobs);
        e.resolve_strikes(&ctx(DVec3::new(40.0, 1.0, 0.5), false), &mut events);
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
    fn some_zombies_near_villagers_spawn_as_zombie_villagers() {
        let mut e = Entities::new(2);
        e.spawn(MobKind::Villager, DVec3::new(0.5, 1.0, 0.5));
        let mut converted = 0;
        for _ in 0..200 {
            e.spawn(MobKind::Zombie, DVec3::new(2.0, 1.0, 0.5));
            e.note_zombie_villager(MobKind::Zombie);
            let mob = e.mobs.last().unwrap();
            if mob.kind == MobKind::ZombieVillager {
                converted += 1;
                assert_ne!(mob.villager.as_ref().unwrap().profession, Profession::None);
            }
            e.mobs.pop();
        }
        assert!((2..40).contains(&converted), "{converted}");
        e.spawn(MobKind::Zombie, DVec3::new(200.0, 1.0, 0.5));
        e.note_zombie_villager(MobKind::Zombie);
        // Natural variants are also allowed far from villages.
    }
}
