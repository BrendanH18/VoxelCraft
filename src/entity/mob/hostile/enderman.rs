//! v1.0 second gap round R12d: the enderman's 26.3 goal and target tables
//! on the shared selector (`Enderman.registerGoals`), with Java's teleports
//! (`teleport`, `teleportTowards`, `LivingEntity.randomTeleport`), its
//! `NeutralMob.updatePersistentAnger`, `customServerAiStep`'s daylight
//! teleport, and the carried block (`EndermanTakeBlockGoal`,
//! `EndermanLeaveBlockGoal`, saved as `carried_block`, dropped on death and
//! drawn by `CarriedBlockLayer`).
//!
//! | Priority | Goal | Flags |
//! | --- | --- | --- |
//! | 0 | `FloatGoal` (every tick) | `JUMP` |
//! | 1 | `EndermanFreezeWhenLookedAt` | `JUMP`, `MOVE` |
//! | 2 | `MeleeAttackGoal(1.0, false)` (every tick) | `MOVE`, `LOOK` |
//! | 7 | `WaterAvoidingRandomStrollGoal(1.0, 0.0)` | `MOVE` |
//! | 8 | `LookAtPlayerGoal(Player, 8)` | `LOOK` |
//! | 8 | `RandomLookAroundGoal` (every tick) | `MOVE`, `LOOK` |
//! | 10 | `EndermanLeaveBlockGoal` | – |
//! | 11 | `EndermanTakeBlockGoal` | – |
//!
//! Targets: `EndermanLookForPlayerGoal` (1), `HurtByTargetGoal` (2),
//! `NearestAttackableTargetGoal<Endermite>(mustSee)` (3) and
//! `ResetUniversalAngerTargetGoal(false)` (4).
use std::sync::OnceLock;

use glam::{DVec3, IVec3};

use super::{Foe, Mob, MobWorld, Rng};
use crate::entity::{Ctx, EntityEvent, MobSound, Target};
use crate::physics;
use crate::world::block::Block;

/// `Enderman.MAX_TELEPORT_RADIUS` and the y spread of `teleport()`.
const TELEPORT_RADIUS: f64 = 32.0;
/// `EndermanFreezeWhenLookedAt.canUse` and the target goal's teleport
/// toward a far target: 16 blocks (`distanceToSqr` against 256).
const FREEZE_DIST_SQR: f64 = 256.0;
/// `EndermanLookForPlayerGoal.tick`: a starer closer than 4 blocks
/// (`distanceToSqr < 16`) sends it away.
const FLEE_DIST_SQR: f64 = 16.0;
/// `customServerAiStep`: 600 ticks since the target changed.
const TARGET_CALM_TICKS: u32 = 600;
/// `Enderman.PERSISTENT_ANGER_TIME`: `TimeUtil.rangeOfSeconds(20, 39)`.
const ANGER_TICKS: (u32, u32) = (400, 780);
/// `playStareSound`'s 400 ticks between stares.
const STARE_SOUND_TICKS: u32 = 400;

/// Java names of `#enderman_holdable` (26.3), its nested tags spelled out:
/// `#small_flowers`, `#dirt`, `#mud`, `#moss_blocks`, `#grass_blocks`, then
/// the listed blocks.
const HOLDABLE: &[&str] = &[
    "dandelion",
    "open_eyeblossom",
    "poppy",
    "blue_orchid",
    "allium",
    "azure_bluet",
    "red_tulip",
    "orange_tulip",
    "white_tulip",
    "pink_tulip",
    "oxeye_daisy",
    "cornflower",
    "lily_of_the_valley",
    "wither_rose",
    "torchflower",
    "closed_eyeblossom",
    "golden_dandelion",
    "dirt",
    "coarse_dirt",
    "rooted_dirt",
    "mud",
    "muddy_mangrove_roots",
    "moss_block",
    "pale_moss_block",
    "grass_block",
    "podzol",
    "mycelium",
    "sand",
    "red_sand",
    "gravel",
    "brown_mushroom",
    "red_mushroom",
    "tnt",
    "cactus",
    "clay",
    "pumpkin",
    "carved_pumpkin",
    "melon",
    "crimson_fungus",
    "crimson_nylium",
    "crimson_roots",
    "warped_fungus",
    "warped_nylium",
    "warped_roots",
    "cactus_flower",
];

/// `#enderman_does_not_teleport_to`: `#dangerous_for_teleportation` and
/// bedrock.
const NO_TELEPORT: &[&str] = &[
    "fire",
    "soul_fire",
    "lava_cauldron",
    "campfire",
    "soul_campfire",
    "cactus",
    "magma_block",
    "sweet_berry_bush",
    "wither_rose",
    "pointed_dripstone",
    "powder_snow",
    // Java 26.4 (v1.9 Track 2).
    "sulfur_spike",
    "icicle",
    "bedrock",
];

fn resolve(names: &[&str]) -> Vec<Block> {
    names.iter().filter_map(|n| crate::java_registry::block(n, "")).collect()
}

/// The default states of `#enderman_holdable` that the game registers
/// (`getBlock().defaultBlockState()` is what an enderman takes).
pub(crate) fn holdable_blocks() -> &'static [Block] {
    static SET: OnceLock<Vec<Block>> = OnceLock::new();
    SET.get_or_init(|| resolve(HOLDABLE))
}

/// Whether `b` (any of its states) is in `#enderman_holdable`.
pub(crate) fn holdable(b: Block) -> bool {
    if let Some(v) = crate::datapack::game_tags::block(crate::datapack::game_tags::BlockTag::EndermanHoldable, b) {
        return v;
    }
    let n = crate::world::java_feature::norm(b);
    holdable_blocks().iter().any(|h| crate::world::java_feature::norm(*h) == n)
}

/// Whether `b` is in `#enderman_does_not_teleport_to`.
fn no_teleport(b: Block) -> bool {
    use crate::datapack::game_tags::{BlockTag, block};
    if let Some(v) = block(BlockTag::EndermanDoesNotTeleportTo, b) {
        return v;
    }
    static SET: OnceLock<Vec<u16>> = OnceLock::new();
    let set = SET.get_or_init(|| resolve(NO_TELEPORT).into_iter().map(crate::world::java_feature::norm).collect());
    set.contains(&crate::world::java_feature::norm(b))
}

/// The enderman's own goal state (never saved, as Java's goals aren't;
/// the anger and the carried block are the mob's).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct EndermanGoals {
    /// `targetChangeTime`: the tick the target was last set (0 when none).
    pub(crate) target_change: u32,
    /// `EndermanLookForPlayerGoal.pendingTarget`, `aggroTime`, `teleportTime`.
    pending: Option<crate::entity::PlayerId>,
    aggro_time: i32,
    teleport_time: i32,
    /// A teleport the target goal asked for this tick, made before the goal
    /// selector runs (it needs the world's events).
    pub(crate) teleport: Option<Teleport>,
    /// `DATA_STARED_AT`.
    stared_at: bool,
    /// `lastStareSound`, and a stare sound to play before the goals run.
    last_stare_sound: Option<u32>,
    stare_sound: bool,
    /// `ResetUniversalAngerTargetGoal.lastHurtByPlayerTimestamp`.
    reset_stamp: u32,
    /// The persistent anger target when it is a mob (players are
    /// [`Mob::angry_player`]); saved with the anger.
    pub(crate) angry_mob: Option<u32>,
}

/// A teleport `EndermanLookForPlayerGoal.tick` made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Teleport {
    /// `teleport()`: a random spot.
    Away,
    /// `teleportTowards(target)`: the target's position and eye height.
    Towards(DVec3, f64),
}

impl Mob {
    pub(crate) fn enderman_goals(&self) -> EndermanGoals {
        self.hostile_goals().map(|h| h.enderman).unwrap_or_default()
    }

    fn enderman_goals_mut(&mut self) -> &mut EndermanGoals {
        &mut self.hostile_goals_mut().enderman
    }

    /// The persistent anger target when it is a mob.
    pub(crate) fn enderman_angry_mob(&self) -> Option<u32> {
        self.enderman_goals().angry_mob
    }

    pub(crate) fn set_enderman_angry_mob(&mut self, uid: Option<u32>) {
        self.enderman_goals_mut().angry_mob = uid;
    }

    /// `Enderman.setTarget`: records `targetChangeTime` (`DATA_CREEPY` and
    /// the attack speed bonus follow [`Mob::hostile_target`]).
    pub(crate) fn enderman_target_changed(&mut self, target: Option<Foe>) {
        let now = self.goals.ticks;
        self.enderman_goals_mut().target_change = if target.is_some() { now } else { 0 };
        if target.is_none() {
            self.enderman_goals_mut().stared_at = false;
        }
    }

    /// `Enderman.isBeingStaredBy`: a player without a carved pumpkin on
    /// (`#gaze_disguise_equipment`) whose view falls within
    /// `isLookingAtMe(player, 0.025, true, false, eyeY)`'s cone: the dot of
    /// its look with the way to this enderman's eyes above `1 - 0.025 /
    /// distance`, with nothing colliding in between.
    pub(crate) fn enderman_stared_by<W: MobWorld + ?Sized>(&self, world: &W, t: &Target) -> bool {
        if t.gaze_disguise {
            return false;
        }
        let eye = t.eye();
        let to = DVec3::new(self.pos.x, self.look_eye().y, self.pos.z) - eye;
        let d = to.length();
        let look = t.look.normalize_or_zero();
        look != DVec3::ZERO
            && d > 1e-6
            && look.dot(to / d) > 1.0 - 0.025 / d
            && super::super::line_of_sight(world, eye, DVec3::new(self.pos.x, self.look_eye().y, self.pos.z))
    }

    /// `NeutralMob.isAngryAt` for a player: one it can attack that is its
    /// persistent anger target, or any under `universal_anger` while it is
    /// angry with none (`isAngryAtAllPlayers`).
    fn enderman_angry_at(&self, t: &Target, universal_anger: bool) -> bool {
        // `canAttack`: no player on Peaceful.
        if !(t.alive && t.targetable) || self.difficulty == crate::simulation::difficulty::Difficulty::Peaceful {
            return false;
        }
        let all = universal_anger
            && self.provoked > 0.0
            && self.angry_player.is_none()
            && self.enderman_angry_mob().is_none();
        all || self.angry_player == Some(t.id)
    }

    /// `startPersistentAngerTimer`: 20 to 39 seconds.
    pub(crate) fn enderman_anger_timer(&mut self, rng: &mut Rng) {
        let ticks = ANGER_TICKS.0 + rng.next_int(ANGER_TICKS.1 - ANGER_TICKS.0 + 1);
        self.provoked = ticks as f32 / 20.0;
    }

    /// `NeutralMob.stopBeingAngry`: no last attacker, no persistent target,
    /// no target, no anger.
    pub(crate) fn enderman_stop_being_angry(&mut self) {
        self.hurt_by = None;
        self.angry_player = None;
        self.neutral_universal = false;
        self.provoked = 0.0;
        self.set_enderman_angry_mob(None);
        self.set_hostile_target(None);
    }

    /// `Enderman.aiStep`'s `updatePersistentAnger(level, true)`, before its
    /// target selector: a dead mob anger target ends the anger; a target
    /// becomes the persistent target and restarts the timer every tick it
    /// is held; once the anger ran out with no valid player target, it
    /// ends; a creative or spectating persistent target (or Peaceful) ends
    /// it too.
    pub(super) fn enderman_update_anger(&mut self, ctx: &Ctx, rng: &mut Rng, mob_alive: impl Fn(u32) -> bool) {
        let target = self.hostile_target();
        let persistent = match (self.angry_player, self.enderman_angry_mob()) {
            (Some(p), _) => Some(Foe::Player(p)),
            (None, Some(u)) => Some(Foe::Mob(u)),
            _ => None,
        };
        if let Some(Foe::Mob(u)) = target
            && !mob_alive(u)
            && persistent == Some(Foe::Mob(u))
        {
            self.enderman_stop_being_angry();
            return;
        }
        if let Some(t) = target {
            if persistent != Some(t) {
                match t {
                    Foe::Player(p) => {
                        self.angry_player = Some(p);
                        self.set_enderman_angry_mob(None);
                    }
                    Foe::Mob(u) => {
                        self.angry_player = None;
                        self.set_enderman_angry_mob(Some(u));
                    }
                }
                self.neutral_universal = false;
            }
            self.enderman_anger_timer(rng);
        }
        let valid_player = |foe: Option<Foe>| match foe {
            Some(Foe::Player(id)) => ctx.players.iter().any(|t| t.id == id && t.targetable),
            _ => false,
        };
        if persistent.is_some() && self.provoked <= 0.0 && !valid_player(target) {
            self.enderman_stop_being_angry();
            return;
        }
        if let Some(p) = self.angry_player {
            let peaceful = self.difficulty == crate::simulation::difficulty::Difficulty::Peaceful;
            if peaceful || ctx.players.iter().any(|t| t.id == p && (t.invulnerable || t.spectator)) {
                self.enderman_stop_being_angry();
            }
        }
    }

    // ------------------------------------------------------------ teleports

    /// `Enderman.teleport(x, y, z)` through `LivingEntity.randomTeleport`:
    /// not while riding; down from `(x, y, z)` to the first block in
    /// `#entities_can_teleport_to` (`#blocks_motion`, the game's solid
    /// blocks) in a loaded chunk, it stands there if that block isn't in
    /// `#enderman_does_not_teleport_to`, its box there collides with
    /// nothing, holds no liquid and no such block, and the block under its
    /// feet holds no water (`canRandomlyTeleportTo`). Then the
    /// `teleport` game event where it left, the sound at both ends, and its
    /// navigation stops.
    pub(crate) fn enderman_teleport_to<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        at: DVec3,
        events: &mut Vec<EntityEvent>,
    ) -> bool {
        if self.riding.is_some() || !self.alive() {
            return false;
        }
        let shape = self.shape();
        let mut y = at.y;
        let mut cell = at.floor().as_ivec3();
        if !world.loaded(cell) {
            return false;
        }
        let min_y = crate::world::chunk::WORLD_MIN_Y;
        let mut ground = None;
        while cell.y > min_y {
            cell -= IVec3::Y;
            let Some(b) = world.block(cell) else { return false };
            if physics::teleport_floor(b) {
                ground = Some(b);
                break;
            }
            y -= 1.0;
        }
        let Some(ground) = ground else { return false };
        if no_teleport(ground) {
            return false;
        }
        let to = DVec3::new(at.x, y, at.z);
        if physics::overlaps_solid(world, to, shape)
            || physics::touches_block(world, to, shape, |b| b.holds_water() || b.is_lava() || no_teleport(b))
        {
            return false;
        }
        // `canRandomlyTeleportTo`: no water in the block under its feet.
        if world.block((to - DVec3::Y).floor().as_ivec3()).is_some_and(|b| b.holds_water()) {
            return false;
        }
        let from = self.pos;
        events.push(EntityEvent::Vibration {
            pos: from,
            event: crate::world::vibration::GameEvent::Teleport,
            source: crate::world::vibration::EventSource::mob(self.uid),
        });
        events.push(EntityEvent::Sound { sound: MobSound::Teleport, pos: from + DVec3::Y });
        events.push(EntityEvent::Sound { sound: MobSound::Teleport, pos: to + DVec3::Y });
        self.teleported = Some(from);
        self.pos = to;
        self.previous_pos = to;
        self.vel = DVec3::ZERO;
        self.stop_navigation();
        true
    }

    /// `Enderman.teleport()`: one try at a random spot up to 32 blocks
    /// away across and 32 up or down.
    pub(crate) fn enderman_teleport<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> bool {
        if !self.alive() {
            return false;
        }
        let x = self.pos.x + (rng.next_f64() - 0.5) * TELEPORT_RADIUS * 2.0;
        let y = self.pos.y + f64::from(rng.next_int(64) as i32 - 32);
        let z = self.pos.z + (rng.next_f64() - 0.5) * TELEPORT_RADIUS * 2.0;
        self.enderman_teleport_to(world, DVec3::new(x, y, z), events)
    }

    /// `Enderman.teleportTowards(entity)`: 16 blocks along the way from
    /// this enderman's middle to the target's eyes, within 4 across and 8
    /// up or down.
    fn enderman_teleport_towards<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        rng: &mut Rng,
        target: DVec3,
        target_eye: f64,
        events: &mut Vec<EntityEvent>,
    ) -> bool {
        let mid = self.pos.y + self.shape().height * 0.5;
        let dir =
            DVec3::new(self.pos.x - target.x, mid - (target.y + target_eye), self.pos.z - target.z).normalize_or_zero();
        let x = self.pos.x + (rng.next_f64() - 0.5) * 8.0 - dir.x * 16.0;
        let y = self.pos.y + f64::from(rng.next_int(16) as i32 - 8) - dir.y * 16.0;
        let z = self.pos.z + (rng.next_f64() - 0.5) * 8.0 - dir.z * 16.0;
        self.enderman_teleport_to(world, DVec3::new(x, y, z), events)
    }

    /// `Enderman.repeatedlyTryToTeleport`: up to 64 tries, none while riding
    /// (a projectile or a thrown potion it dodges).
    pub(crate) fn enderman_repeatedly_teleport<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) {
        if self.riding.is_some() {
            return;
        }
        for _ in 0..64 {
            if self.enderman_teleport(world, rng, events) {
                return;
            }
        }
    }

    /// Before the goal selector: the teleport `EndermanLookForPlayerGoal`
    /// asked for in the target selector, and the stare sound
    /// (`onSyncedDataUpdated(DATA_CREEPY)` with `hasBeenStaredAt`, at most
    /// every 400 ticks).
    pub(super) fn enderman_pre_goals<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) {
        if std::mem::take(&mut self.enderman_goals_mut().stare_sound) {
            events.push(EntityEvent::Sound { sound: MobSound::Scream, pos: self.look_eye() });
        }
        match self.enderman_goals_mut().teleport.take() {
            Some(Teleport::Away) => {
                self.enderman_teleport(world, rng, events);
            }
            Some(Teleport::Towards(at, eye)) if self.enderman_teleport_towards(world, rng, at, eye, events) => {
                self.enderman_goals_mut().teleport_time = 0;
            }
            _ => {}
        }
    }

    /// `Enderman.customServerAiStep` after the goals: by day (`isBrightOutside`)
    /// and 600 ticks after its target last changed, one standing in light
    /// brighter than 0.5 under the open sky drops its target and teleports
    /// away when `nextFloat() * 30 < (brightness - 0.4) * 2`.
    pub(super) fn enderman_custom_ai<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) {
        let g = self.enderman_goals();
        if !super::bright_outside(ctx) || self.goals.ticks < g.target_change.saturating_add(TARGET_CALM_TICKS) {
            return;
        }
        let br = self.light_magic_value(world, ctx);
        if br > 0.5 && world.exposed(self.pos.floor().as_ivec3()) && rng.next_f32() * 30.0 < (br - 0.4) * 2.0 {
            self.set_hostile_target(None);
            self.enderman_teleport(world, rng, events);
        }
    }

    // ------------------------------------------------------------ goals

    /// `EndermanFreezeWhenLookedAt.canUse`: its target is a player within
    /// 16 blocks who stares at it.
    pub(super) fn freeze_can_use<W: MobWorld + ?Sized>(&self, world: &W, ctx: &Ctx) -> bool {
        let Some(Foe::Player(id)) = self.hostile_target() else { return false };
        ctx.players
            .iter()
            .find(|t| t.id == id)
            .is_some_and(|t| t.pos.distance_squared(self.pos) <= FREEZE_DIST_SQR && self.enderman_stared_by(world, t))
    }

    /// `EndermanFreezeWhenLookedAt.tick`: `setLookAt(target.x, eyeY, z)`.
    pub(super) fn freeze_tick(&mut self, ctx: &Ctx) {
        let Some(Foe::Player(id)) = self.hostile_target() else { return };
        if let Some(t) = ctx.players.iter().find(|t| t.id == id) {
            self.look_toward(t.eye());
        }
    }

    /// `EndermanLeaveBlockGoal.canUse` and `EndermanTakeBlockGoal.canUse`:
    /// with (without) a block, under `mobGriefing`, one in
    /// `reducedTickDelay(2000)` (`reducedTickDelay(20)`).
    pub(super) fn carry_goal_can_use(&self, rng: &mut Rng, leave: bool) -> bool {
        if self.carried_block.is_some() != leave || !self.griefing {
            return false;
        }
        rng.next_int(super::reduced(if leave { 2000 } else { 20 }) as u32) == 0
    }

    /// `EndermanLeaveBlockGoal.tick`: a random cell within a block of its
    /// feet across and two up; there, in air over a full block that isn't
    /// air or bedrock, where the block survives (`canSurvive`) and no
    /// entity's box takes the cell, it puts the carried block
    /// (`setBlockAndUpdate`, `block_place`).
    pub(super) fn leave_block_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        rng: &mut Rng,
        occupied: &dyn Fn(IVec3) -> bool,
        events: &mut Vec<EntityEvent>,
    ) {
        let x = (self.pos.x - 1.0 + rng.next_f64() * 2.0).floor() as i32;
        let y = (self.pos.y + rng.next_f64() * 2.0).floor() as i32;
        let z = (self.pos.z - 1.0 + rng.next_f64() * 2.0).floor() as i32;
        let Some(carried) = self.carried_block else { return };
        let cell = IVec3::new(x, y, z);
        let (Some(at), Some(below)) = (world.block(cell), world.block(cell - IVec3::Y)) else { return };
        let ok = at == Block::AIR
            && below != Block::AIR
            && below != Block::BEDROCK
            && physics::full_collision(world, cell - IVec3::Y)
            && crate::world::plant_soils::stands_on(carried, below)
            && (carried != Block::CACTUS || crate::world::cactus::survives(|p| world.block(p), cell))
            && !occupied(cell);
        if ok {
            // R12e: `Block.updateFromNeighbourShapes` before the placement:
            // a grass block under `#snow` (a snow layer, a snow block or
            // powder snow) is snowy (`SnowyBlock.updateShape`); no other
            // holdable block's state follows its neighbours' shapes.
            // v1.2 Track 8: podzol and mycelium are snowy too.
            let snow = world.block(cell + IVec3::Y).is_some_and(crate::world::snowy::snow_above);
            let carried = crate::world::snowy::with_snowy(carried, snow);
            events.push(EntityEvent::AnimalBlock { cell, from: Block::AIR, to: carried, by: Some(self.uid) });
            self.carried_block = None;
        }
    }

    /// `EndermanTakeBlockGoal.tick`: a random cell within 2 blocks of its
    /// feet across and 3 up; a block in `#enderman_holdable` that the
    /// outline clip from its block's middle (at that height) reaches first
    /// is removed (`removeBlock`, `block_destroy`) and its default state is
    /// carried.
    pub(super) fn take_block_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) {
        let x = (self.pos.x - 2.0 + rng.next_f64() * 4.0).floor() as i32;
        let y = (self.pos.y + rng.next_f64() * 3.0).floor() as i32;
        let z = (self.pos.z - 2.0 + rng.next_f64() * 4.0).floor() as i32;
        let cell = IVec3::new(x, y, z);
        let Some(block) = world.block(cell) else { return };
        if !holdable(block) {
            return;
        }
        let from = DVec3::new(self.pos.x.floor() + 0.5, f64::from(y) + 0.5, self.pos.z.floor() + 0.5);
        let to = cell.as_dvec3() + DVec3::splat(0.5);
        if first_outline_hit(world, from, to) != Some(cell) {
            return;
        }
        let Some(default) = holdable_blocks()
            .iter()
            .copied()
            .find(|h| crate::world::java_feature::norm(*h) == crate::world::java_feature::norm(block))
        else {
            return;
        };
        events.push(EntityEvent::AnimalBlock { cell, from: block, to: Block::AIR, by: Some(self.uid) });
        self.carried_block = Some(default);
    }
}

/// `Level.clip` with `ClipContext.Block.OUTLINE` and `Fluid.NONE` from
/// `from` to `to`: the first cell whose outline the segment crosses.
pub(super) fn first_outline_hit<W: MobWorld + ?Sized>(world: &W, from: DVec3, to: DVec3) -> Option<IVec3> {
    let d = to - from;
    let mut cell = from.floor().as_ivec3();
    let end = to.floor().as_ivec3();
    let step = IVec3::from_array(d.to_array().map(|v| (v > 0.0) as i32 - (v < 0.0) as i32));
    let inv = DVec3::from_array(d.to_array().map(|v| if v == 0.0 { f64::INFINITY } else { 1.0 / v.abs() }));
    let frac = from - from.floor();
    let mut next = DVec3::from_array(std::array::from_fn(|axis| {
        if step[axis] == 0 {
            f64::INFINITY
        } else {
            (if step[axis] > 0 { 1.0 - frac[axis] } else { frac[axis] }) * inv[axis]
        }
    }));
    let bound = d.abs().ceil().element_sum() as usize + 4;
    for _ in 0..bound {
        // Air and fluids have no outline (`Fluid.NONE`).
        let shaped = world.block(cell).is_some_and(|b| b != Block::AIR && !b.is_water() && !b.is_lava());
        if shaped && physics::ray_shape(world, cell, from, d).is_some_and(|(t, _)| t <= 1.0) {
            return Some(cell);
        }
        if cell == end {
            return None;
        }
        let axis = if next.x < next.y && next.x < next.z {
            0
        } else if next.y < next.z {
            1
        } else {
            2
        };
        if next[axis] > 1.0 {
            return None;
        }
        cell[axis] += step[axis];
        next[axis] += inv[axis];
    }
    None
}

/// `EndermanLookForPlayerGoal`'s state changes, run by the target selector.
impl Mob {
    /// `canUse`: the nearest player within its follow range
    /// (`forCombat`, sight needed) who stares at it or whom it is angry at,
    /// and who doesn't ride it.
    pub(super) fn look_for_player_can_use<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        universal_anger: bool,
    ) -> bool {
        if self.difficulty == crate::simulation::difficulty::Difficulty::Peaceful {
            self.enderman_goals_mut().pending = None;
            return false;
        }
        let range = self.follow_range();
        let eye = self.look_eye();
        let sees = |t: &Target| super::super::line_of_sight(world, eye, t.eye());
        let pick = ctx
            .players
            .iter()
            .filter(|t| t.alive && t.targetable)
            .filter(|t| t.pos.distance_squared(self.pos) <= t.detection_range_for(range, self.kind).powi(2))
            .filter(|t| self.enderman_stared_by(world, t) || self.enderman_angry_at(t, universal_anger))
            .filter(|t| sees(t))
            .min_by(|a, b| a.pos.distance_squared(eye).total_cmp(&b.pos.distance_squared(eye)))
            .map(|t| t.id);
        self.enderman_goals_mut().pending = pick;
        pick.is_some()
    }

    /// `start`: `aggroTime = adjustedTickDelay(5)`, `setBeingStaredAt`.
    pub(super) fn look_for_player_start(&mut self) {
        let g = self.enderman_goals_mut();
        g.aggro_time = super::reduced(5);
        g.teleport_time = 0;
        g.stared_at = true;
    }

    /// `canContinueToUse`: a pending player who still stares or angers it
    /// (it turns toward them, `lookAt(pending, 10, 10)`); else a target it
    /// can still attack, whatever the sight and range; else `None` for the
    /// shared `TargetGoal.canContinueToUse`.
    pub(super) fn look_for_player_can_continue<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        universal_anger: bool,
    ) -> Option<bool> {
        if let Some(id) = self.enderman_goals().pending {
            let Some(t) = ctx.players.iter().find(|t| t.id == id) else { return Some(false) };
            let inducing = (self.enderman_stared_by(world, t) || self.enderman_angry_at(t, universal_anger))
                && t.alive
                && t.targetable;
            if inducing {
                // `Mob.lookAt(pending, 10, 10)`: the body turns.
                let to = (t.pos - self.pos).with_y(0.0);
                if to.length_squared() > 1e-9 {
                    let yaw = (to.z as f32).atan2(to.x as f32);
                    self.yaw = super::super::turn_toward(self.yaw, yaw, 10f32.to_radians());
                }
            }
            return Some(inducing);
        }
        if let Some(Foe::Player(id)) = self.hostile_target() {
            let Some(t) = ctx.players.iter().find(|t| t.id == id) else { return Some(false) };
            if t.alive && t.targetable {
                return Some(true);
            }
        }
        None
    }

    /// `tick`: a pending player becomes the target after `aggroTime`
    /// updates (with the stare sound); a target that stares at it from
    /// within 4 blocks sends it away, and one beyond 16 blocks that doesn't
    /// draws it closer once `teleportTime` passes `adjustedTickDelay(30)`.
    /// Returns the target to set, if any.
    pub(super) fn look_for_player_tick<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx) -> Option<Foe> {
        let now = self.goals.ticks;
        let g = self.enderman_goals();
        if let Some(id) = g.pending {
            let g = self.enderman_goals_mut();
            g.aggro_time -= 1;
            if g.aggro_time <= 0 {
                g.pending = None;
                if g.stared_at && g.last_stare_sound.is_none_or(|t| now.wrapping_sub(t) >= STARE_SOUND_TICKS) {
                    g.last_stare_sound = Some(now);
                    g.stare_sound = true;
                }
                return Some(Foe::Player(id));
            }
            return None;
        }
        let Some(Foe::Player(id)) = self.hostile_target() else { return None };
        if self.riding.is_some() {
            return None;
        }
        let t = ctx.players.iter().find(|t| t.id == id)?;
        let d2 = t.pos.distance_squared(self.pos);
        if self.enderman_stared_by(world, t) {
            if d2 < FLEE_DIST_SQR {
                self.enderman_goals_mut().teleport = Some(Teleport::Away);
            }
            self.enderman_goals_mut().teleport_time = 0;
        } else if d2 > FREEZE_DIST_SQR {
            let g = self.enderman_goals_mut();
            let due = g.teleport_time >= super::reduced(30);
            g.teleport_time += 1;
            if due {
                g.teleport = Some(Teleport::Towards(t.pos, t.eye_height()));
            }
        }
        None
    }

    /// `stop`: no pending target.
    pub(super) fn look_for_player_stop(&mut self) {
        self.enderman_goals_mut().pending = None;
    }

    /// `ResetUniversalAngerTargetGoal.canUse`: under `universal_anger`, a
    /// player hurt it since the goal last started.
    pub(super) fn reset_anger_can_use(&self, universal_anger: bool) -> bool {
        universal_anger
            && matches!(self.last_hurt_by(), Some((Foe::Player(_), stamp)) if stamp != self.enderman_goals().reset_stamp)
    }

    /// `ResetUniversalAngerTargetGoal.start`:
    /// `forgetCurrentTargetAndRefreshUniversalAnger` (it doesn't alert other
    /// endermen).
    pub(super) fn reset_anger_start(&mut self, rng: &mut Rng) {
        let stamp = self.last_hurt_by().map_or(0, |(_, s)| s);
        self.enderman_stop_being_angry();
        self.enderman_anger_timer(rng);
        self.neutral_universal = true;
        self.enderman_goals_mut().reset_stamp = stamp;
    }
}

impl crate::entity::Entities {
    /// v1.0 second gap round R12e: the world refused enderman `uid`'s
    /// block change from `from` to `to` (the cell changed first): a refused
    /// take (`to` air) empties its hands again, a refused put gives the
    /// block back.
    pub fn enderman_block_refused(&mut self, uid: u32, from: Block, to: Block) {
        use crate::world::java_feature::norm;
        let held = |b: Block| holdable_blocks().iter().copied().find(|h| norm(*h) == norm(b));
        let Some(m) = self.mobs.iter_mut().find(|m| m.uid == uid && m.kind == crate::entity::MobKind::Enderman) else {
            return;
        };
        if to == Block::AIR && held(from).is_some() && m.carried_block == held(from) {
            m.carried_block = None;
        } else if from == Block::AIR && m.carried_block.is_none() {
            // A snowy grass, podzol or mycelium block was the plain block
            // in its hands.
            m.carried_block = held(crate::world::snowy::with_snowy(to, false));
        }
    }
}
