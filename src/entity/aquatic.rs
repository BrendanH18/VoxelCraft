//! Water creatures and structure residents. Timers are in seconds; bucket
//! components and one-time population markers survive save/load.
use super::mob::Ai;
use super::{Ctx, Entities, EntityEvent, Mob, MobKind, MobWorld, Rng};
#[cfg(test)]
use crate::world::{
    temples::Kind,
    terrain::{Biome, SEA_LEVEL},
};
use crate::{
    inventory::{Inventory, Stack},
    item::Item,
    physics,
    simulation::difficulty::Difficulty,
    world::{World, block::Block, terrain::Dimension},
};
use glam::{DVec3, IVec3};

pub mod variant;

#[derive(Clone, Debug)]
pub struct State {
    /// `AbstractFish` and `Axolotl` remember being released even when
    /// `PersistenceRequired` is false.
    pub from_bucket: bool,
    /// An axolotl's colour. A fish saved before v1.14 has only this number;
    /// `salmon` and `tropical` say more since.
    pub variant: u8,
    /// v1.14 Track 13: `Salmon.Variant` and `TropicalFish.Variant`, `None`
    /// on fish from before ([`State::salmon_size`],
    /// [`State::tropical_fish`]).
    pub salmon: Option<crate::content::fish_variant::SalmonSize>,
    pub tropical: Option<crate::content::fish_variant::Tropical>,
    /// v1.14 Track 13: `GlowSquid.DATA_DARK_TICKS_REMAINING`: ticks until a
    /// hurt glow squid shines again.
    pub dark: u8,
    pub puff: u8,
    /// A guardian's beam end while `GuardianAttackGoal` shows it
    /// (`setActiveAttackTarget`), and its `attackTime` in seconds.
    pub beam: Option<DVec3>,
    /// v1.14 Track 19, second review: where it ended a tick ago, while it
    /// showed then too.
    pub(super) beam_was: Option<DVec3>,
    pub charge: f32,
    /// v1.2 Track 2b: `GuardianAttackGoal.attackTime`, its
    /// `RandomStrollGoal`'s `forceTrigger` (`trigger()`) and wanted spot.
    pub(crate) attack_time: i32,
    pub(crate) force_stroll: bool,
    pub(crate) stroll_to: Option<glam::IVec3>,
    prey: Option<(u32, DVec3)>,
    /// `HAS_HUNTING_COOLDOWN` remaining brain ticks, saved in an axolotl
    /// bucket as a long. MemorySlot removes an expired value on its next tick.
    pub(super) hunting_cooldown: Option<i64>,
    hunting_tick: f32,
    sense_timer: f32,
    pub(super) play_dead: f32,
    /// Seconds of air left (dolphins).
    pub(crate) air: f32,
    dry: f32,
    damage_tick: f32,
    /// Squid: `movementVector` (blocks a tick) and the tentacle cycle.
    pub(super) vector: DVec3,
    pub(super) tentacle: f32,
    pub(super) tentacle_speed: f32,
    /// Schooling fish: the leader followed (uid and position), and the
    /// school this fish leads, itself included (`schoolSize`).
    pub(super) leader: Option<(u32, DVec3)>,
    pub(super) school: u8,
    /// `FollowFlockLeaderGoal.nextStartTick` and `timeToRecalcPath`, in
    /// selector updates.
    pub(super) flock_start: i32,
    pub(super) flock_recalc: i32,
    /// R16b: the pufferfish's `inflateCounter` and `deflateTimer`, and
    /// which tick its puff goal's selector update falls on.
    pub(super) inflate: i32,
    pub(super) deflate: i32,
    pub(super) puff_parity: bool,
    /// R11e: where a squid's attacker (a mob) is, from the entity pass;
    /// `SquidFleeGoal.fleeTicks`.
    pub(super) attacker_at: Option<DVec3>,
    pub(super) flee_ticks: i32,
}
impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}
impl State {
    /// R14: `Axolotl.rehydrate` (a splash of water): 1800 ticks more air,
    /// up to the 6000 of `getMaxAirSupply`, here 90 seconds off the time
    /// spent dry.
    pub(super) fn rehydrate(&mut self) {
        self.dry = (self.dry - 90.0).max(0.0);
    }

    /// R14: seconds spent out of water (tests).
    #[cfg(test)]
    pub(super) fn dry(&self) -> f32 {
        self.dry
    }

    #[cfg(test)]
    pub(super) fn set_dry(&mut self, secs: f32) {
        self.dry = secs;
    }

    pub fn new() -> Self {
        Self {
            from_bucket: false,
            attack_time: 0,
            force_stroll: false,
            stroll_to: None,
            prey: None,
            hunting_cooldown: None,
            hunting_tick: 0.0,
            sense_timer: 0.0,
            play_dead: 0.0,
            variant: 0,
            salmon: None,
            tropical: None,
            dark: 0,
            puff: 0,
            beam: None,
            beam_was: None,
            charge: 0.0,
            air: 240.0,
            dry: 0.0,
            damage_tick: 0.0,
            vector: DVec3::ZERO,
            tentacle: 0.0,
            tentacle_speed: 0.1,
            leader: None,
            school: 1,
            flock_start: 0,
            flock_recalc: 0,
            inflate: 0,
            deflate: 0,
            puff_parity: false,
            attacker_at: None,
            flee_ticks: 0,
        }
    }
}
pub(super) fn on_spawn(m: &mut Mob, rng: &mut Rng) {
    if let Some(a) = &mut m.aquatic {
        a.variant = rng.next_int(if m.kind == MobKind::Axolotl { 4 } else { 12 }) as u8;
    }
    variant::on_spawn(m, rng);
}
fn wet<W: physics::BlockSource + ?Sized>(w: &W, p: DVec3) -> bool {
    w.block(p.floor().as_ivec3()).is_some_and(Block::holds_water)
}

pub(super) fn environment<W: MobWorld + ?Sized>(m: &mut Mob, dt: f32, w: &W, rng: &mut super::Rng) {
    if !m.alive() {
        return;
    }
    let dolphin = m.kind == MobKind::Dolphin;
    // v1.0 gap Track 3b: a dolphin breathes at its own eyes
    // (`isEyeInFluid`, `updateFluidOnEyes` 0.11111111 under `getEyeY`):
    // 0.3 up, a calf's 0.09375 (`BABY_DIMENSIONS`), and dries by its box
    // (`isInWaterOrRain`).
    let eye = if dolphin {
        super::mob::dolphin::eye_height(m.baby || m.age < 0) - 0.111_111_11
    } else {
        m.kind.shape().height * 0.8
    };
    let box_wet = dolphin && m.touching_water(w);
    let Some(a) = &mut m.aquatic else { return };
    let submerged = wet(w, m.pos + DVec3::Y * eye);
    let axolotl = m.kind == MobKind::Axolotl;
    let guardian = matches!(m.kind, MobKind::Guardian | MobKind::ElderGuardian);
    if guardian {
        return;
    }
    if dolphin {
        a.air = if submerged { a.air - dt } else { 240.0 };
        a.dry = if box_wet || w.rains_on(m.pos.floor().as_ivec3()) { 0.0 } else { a.dry + dt };
    } else {
        a.dry = if submerged || (axolotl && w.rains_on(m.pos.floor().as_ivec3())) { 0.0 } else { a.dry + dt };
    }
    let suffocating =
        if dolphin { a.air <= 0.0 || a.dry >= 120.0 } else { a.dry >= if axolotl { 300.0 } else { 15.0 } };
    if suffocating {
        a.damage_tick += dt;
        if a.damage_tick >= 1.0 {
            a.damage_tick %= 1.0;
            // v1.0 gap Track 8d: `hurtServer(dryOut, 2)`, through the hurt
            // cooldown and the rest of `hurtServer`.
            m.damage_from(2.0, crate::simulation::damage::Cause::DRY_OUT, rng);
        }
    } else {
        a.damage_tick = 0.0;
    }
}

/// What runs whatever the mob is doing: an axolotl playing dead, which
/// returns `true` while it must hold still (R16b: the pufferfish's puffing
/// and stings are `entity::pufferfish`'s; v1.2 Track 2b: the guardians'
/// target, beam, hold and elder pulse run on their goal tables,
/// `mob::hostile::guardian`).
pub(super) fn upkeep(m: &mut Mob, dt: f32) -> bool {
    let a = m.aquatic.as_mut().unwrap();
    // R16b: the pufferfish puffs in `Entities::pufferfish_upkeep`.
    if m.kind == MobKind::Axolotl && a.play_dead > 0.0 {
        a.play_dead -= dt;
        m.health = (m.health + dt * 0.4).min(m.max_health());
        m.stop_navigation();
        return true;
    }
    false
}

/// `RandomStrollGoal.canUse` on the selector's full update: not idle for
/// 100 ticks, and a one in `reducedTickDelay(interval)` roll.
impl Mob {
    /// R18: a guardian's `getAttackAnimationScale(0)` while its beam
    /// charges (`clientSideAttackTime / getAttackDuration`, the charge so
    /// far over 80 ticks, an elder's 60), which `GuardianAttackSoundInstance`
    /// plays at; `None` while it charges nothing.
    pub fn guardian_beam_scale(&self) -> Option<f32> {
        if !matches!(self.kind, MobKind::Guardian | MobKind::ElderGuardian) {
            return None;
        }
        let a = self.aquatic.as_ref()?;
        let duration = if self.kind == MobKind::ElderGuardian { 3.0 } else { 4.0 };
        (a.beam.is_some() && a.charge > 0.0).then(|| (a.charge / duration).clamp(0.0, 1.0))
    }

    /// v1.14 Track 8: a charging guardian's beam, from its eye to its
    /// target's middle, for the bubbles along it.
    pub fn guardian_beam(&self) -> Option<(glam::DVec3, glam::DVec3)> {
        let a = self.aquatic.as_ref()?;
        let end = a.beam.filter(|_| a.charge > 0.0)?;
        Some((self.pos + glam::DVec3::Y * self.shape().height * 0.5, end))
    }
}

fn stroll_roll(m: &Mob, rng: &mut Rng, interval: u32) -> bool {
    m.idle < 5.0 && rng.next_int(interval.div_ceil(2)) == 0
}

/// Walk to `cell` (`moveTo(x, y, z, speed)`, within a block) and mark the
/// stroll as running.
fn start_stroll<W: MobWorld + ?Sized>(m: &mut Mob, w: &W, cell: IVec3, speed: f64) {
    if m.walk_to(w, cell, 1, speed, false) {
        m.ai = Ai::Wander;
        m.ai_timer = 30.0;
        m.path_move = true;
    }
}

/// The movement goals of swimmers with no running table goal, steering by
/// navigation into their `MoveControl` (`mob::swim`):
///
/// - dolphins: `BreathAirGoal` below 140 ticks of air, then
///   `RandomSwimmingGoal` (1.0 every 10 ticks);
/// - axolotls: the brain's attack (0.6 in water, 0.15 on land) and its idle
///   `RandomStroll.swim(0.5)` or `stroll(0.15)` whenever it has no walk target.
///
/// Returns the ground steering for axolotls on land.
pub(super) fn steer<W: MobWorld + ?Sized>(
    m: &mut Mob,
    dt: f32,
    w: &W,
    ctx: &Ctx,
    rng: &mut Rng,
    events: &mut Vec<EntityEvent>,
) -> (Option<DVec3>, f64) {
    // R11e: fish and squid run their whole tables on the shared selector
    // (`mob::fish`).
    if super::mob::registered::registered(m.kind) {
        return (None, 0.0);
    }
    // Kinds without a goal table count their own selector ticks.
    if super::mob::goals::table(m.kind).is_empty() {
        m.goals.ticks = m.goals.ticks.wrapping_add(1);
    }
    let t = m.goals.ticks.wrapping_sub(1);
    let full = t.wrapping_add(m.uid).is_multiple_of(2) || t <= 1;
    if m.kind == MobKind::Axolotl {
        return axolotl(m, w, ctx, rng, events);
    }
    if m.kind == MobKind::Dolphin {
        return m.dolphin_steer(w, ctx, rng, events, full);
    }
    if m.ai == Ai::Panic {
        m.ai = Ai::Idle;
    }
    if m.ai == Ai::Wander && m.path_move {
        let s = m.stroll_speed();
        match m.follow_path(w, s, false) {
            Some(dir) if m.ai_timer > 0.0 => {
                m.ai_timer -= dt;
                return (Some(dir), s);
            }
            _ => {
                m.ai = Ai::Idle;
                m.path_move = false;
                m.stop_navigation();
            }
        }
    }
    if m.ai == Ai::Idle
        && full
        && stroll_roll(m, rng, 40)
        && let Some(p) = m.swimmable_pos(w, ctx, rng, 10, 7)
    {
        let s = m.stroll_speed();
        start_stroll(m, w, p, s);
        return (m.follow_path(w, s, false), s);
    }
    (None, 0.0)
}

/// `BreathAirGoal.findAirPosition`: the first cell giving air in the
/// mob's column and the four beside it, up to 8 blocks up; else 8 up.
pub(crate) fn air_above<W: MobWorld + ?Sized>(w: &W, pos: DVec3) -> IVec3 {
    let base = pos.floor().as_ivec3();
    for step in [IVec3::ZERO, IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X] {
        for dy in 0..=8 {
            let p = base + step + IVec3::Y * dy;
            if w.block(p).is_some_and(|b| !b.is_fluid() && !b.is_waterlogged() && !b.is_solid()) {
                return p;
            }
        }
    }
    (pos + DVec3::Y * 8.0).floor().as_ivec3()
}

impl Mob {
    /// Whether it is an axolotl attacking the mob `uid`.
    pub(super) fn hunts(&self, uid: u32) -> bool {
        self.kind == MobKind::Axolotl && self.aquatic.as_ref().and_then(|a| a.prey).is_some_and(|(p, _)| p == uid)
    }
}

/// The axolotl brain's movement: `SetWalkTargetFromAttackTargetIfTargetOutOfReach`
/// and `MeleeAttack(20)` against prey, else an idle swim or stroll.
fn axolotl<W: MobWorld + ?Sized>(
    m: &mut Mob,
    w: &W,
    ctx: &Ctx,
    rng: &mut Rng,
    events: &mut Vec<EntityEvent>,
) -> (Option<DVec3>, f64) {
    let in_water = m.in_water;
    if let Some((uid, pos)) = m.aquatic.as_ref().and_then(|a| a.prey).filter(|(_, pos)| wet(w, *pos)) {
        let delta = pos - m.pos;
        if delta.length_squared() < 1.5 && m.attack_cooldown <= 0.0 {
            m.attack_cooldown = 1.0;
            events.push(EntityEvent::MobHit {
                target: uid,
                attacker: m.uid,
                damage: 2.0,
                knockback: delta.normalize_or_zero() * 0.3,
                melee: true,
            });
            // R16c: `playAttackSound`'s `AXOLOTL_ATTACK` (1, 1); v1.2
            // Track 7: once the hit lands.
            let sound = super::MobSound::Event(crate::event_cues::Cue::AxolotlAttack);
            let target = super::nether::Foe::Mob(uid);
            events.push(EntityEvent::AttackSound { attacker: m.uid, target, sound, pos: m.pos });
        }
        let s = m.goal_speed(0.6);
        return (m.pursue(w, pos, s, true, true, rng), s);
    }
    // `RandomStroll.swim(0.5)` in water, `stroll(0.15)` on land, whenever
    // there is no walk target (`MoveToTargetSink` erases it on arrival).
    let s = m.goal_speed(0.5);
    if m.nav.is_done() {
        let target = if in_water {
            m.swim_stroll_pos(w, ctx, rng).map(|p| p.floor().as_ivec3())
        } else {
            m.land_random_pos(w, ctx, rng)
        };
        if let Some(p) = target {
            m.walk_to(w, p, 0, s, false);
        }
    }
    (m.follow_path(w, s, false), s)
}

#[cfg(test)]
pub(super) fn spawn_spot<W: MobWorld + ?Sized>(
    w: &W,
    kind: MobKind,
    x: i32,
    z: i32,
    center_y: i32,
    rng: &mut Rng,
) -> Option<DVec3> {
    let underground =
        matches!(kind, MobKind::GlowSquid | MobKind::Axolotl) || (kind == MobKind::TropicalFish && center_y < 40);
    let (lo, hi) = if underground {
        ((center_y - 12).max(-63), (center_y + 12).min(if kind == MobKind::GlowSquid { 29 } else { 62 }))
    } else if kind == MobKind::Guardian {
        (39, 62)
    } else {
        (50, SEA_LEVEL - 1)
    };
    if lo > hi {
        return None;
    }
    let y = lo + rng.next_int((hi - lo + 1) as u32) as i32;
    let p = IVec3::new(x, y, z);
    let pos = p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    if !w.loaded(p)
        || !wet(w, pos)
        || !wet(w, pos + DVec3::Y * kind.shape().height)
        || physics::overlaps_solid(w, pos, kind.shape())
    {
        return None;
    }
    match kind {
        MobKind::Guardian
            if !w.structures_near(p, 0).iter().any(|b| b.kind == Kind::Monument && b.spawns.contains(p)) =>
        {
            return None;
        }
        MobKind::GlowSquid
            if w.block_light(p) != 0
                || super::sky_light(w, pos) > 0.0
                || !(1..=5).any(|dy| {
                    w.block(p - IVec3::Y * dy).is_some_and(|b| {
                        matches!(crate::world::turned_blocks::plain(b), Block::STONE | Block::DEEPSLATE)
                    })
                }) =>
        {
            return None;
        }
        MobKind::Axolotl
            if w.cave_biome(p) != Biome::LushCaves
                || !(1..=5).any(|dy| w.block(p - IVec3::Y * dy) == Some(Block::CLAY)) =>
        {
            return None;
        }
        MobKind::TropicalFish if underground && w.cave_biome(p) != Biome::LushCaves => return None,
        _ => {}
    }
    Some(pos)
}

/// `getMaxSchoolSize`: salmon 5, other schooling fish their spawn cluster of 8.
fn max_school(kind: MobKind) -> u8 {
    if kind == MobKind::Salmon { 5 } else { 8 }
}

pub fn bucket_kind(item: Item) -> Option<MobKind> {
    Some(match item {
        Item::COD_BUCKET => MobKind::Cod,
        Item::SALMON_BUCKET => MobKind::Salmon,
        Item::TROPICAL_FISH_BUCKET => MobKind::TropicalFish,
        Item::PUFFERFISH_BUCKET => MobKind::Pufferfish,
        Item::AXOLOTL_BUCKET => MobKind::Axolotl,
        Item::TADPOLE_BUCKET => MobKind::Tadpole,
        _ => return None,
    })
}
pub(crate) fn bucket_item(kind: MobKind) -> Option<Item> {
    Some(match kind {
        MobKind::Cod => Item::COD_BUCKET,
        MobKind::Salmon => Item::SALMON_BUCKET,
        MobKind::TropicalFish => Item::TROPICAL_FISH_BUCKET,
        MobKind::Pufferfish => Item::PUFFERFISH_BUCKET,
        MobKind::Axolotl => Item::AXOLOTL_BUCKET,
        MobKind::Tadpole => Item::TADPOLE_BUCKET,
        _ => return None,
    })
}

/// Java's baby turtle growing time: 20 minutes.
pub const TURTLE_GROW_SECS: f32 = 1200.0;

impl Entities {
    /// Baby turtles grow up after twenty minutes and shed a scute.
    #[cfg(test)]
    pub(super) fn grow_turtles(&mut self, dt: f32) {
        self.grow_turtles_matching(dt, |_| true);
    }
    pub(super) fn grow_loaded_turtles<W: MobWorld + ?Sized>(&mut self, dt: f32, w: &W, _ctx: &Ctx) {
        self.grow_turtles_matching(dt, |m| w.entity_ticking(m.pos.floor().as_ivec3()));
    }
    fn grow_turtles_matching(&mut self, dt: f32, mut active: impl FnMut(&Mob) -> bool) {
        let mut scutes = Vec::new();
        for (i, m) in self.mobs.iter_mut().enumerate() {
            if m.kind == MobKind::Turtle && m.baby && !m.age_locked && m.alive() && active(m) {
                m.grow += dt;
                m.age = -((TURTLE_GROW_SECS - m.grow).max(0.0) * 20.0) as i32;
                if m.grow >= TURTLE_GROW_SECS {
                    m.baby = false;
                    m.age = 0;
                    scutes.push((i, m.pos));
                }
            }
        }
        // `Turtle.ageBoundaryReached` drops only with `doMobLoot` (v1.8
        // Track 1).
        if !self.mob_loot {
            return;
        }
        for (i, pos) in scutes {
            // v1.8 Track 1: a pack's `gameplay/turtle_grow` replaces the scute
            // (`ageBoundaryReached`'s gift table).
            let stacks = self
                .pack_entity_table("minecraft:gameplay/turtle_grow", Some(i), pos, None)
                .unwrap_or_else(|| vec![Stack::new(Item::TURTLE_SCUTE, 1)]);
            for stack in stacks {
                self.drop_from_block(stack, pos.floor().as_ivec3());
            }
        }
    }

    /// Turtles hatching from eggs at `cell`.
    pub fn hatch_turtles(&mut self, cell: glam::IVec3, count: u8) {
        for i in 0..count {
            let pos = cell.as_dvec3() + DVec3::new(0.3 + i as f64 * 0.15, 0.0, 0.5);
            self.spawn(MobKind::Turtle, pos);
            let m = self.mobs.last_mut().unwrap();
            m.baby = true;
            m.age = -24000;
            m.persistent = true;
        }
    }

    /// Java `Bucketable.bucketMobPickup`: a water bucket used on a bucketable
    /// creature stores its variant and health in the filled bucket. It is an
    /// entity interaction, so it has no build-permission check. Walls stop the
    /// capture ray; the shared bucket action releases payloads.
    #[allow(clippy::too_many_arguments)]
    pub fn capture_water_creature(
        &mut self,
        world: &World,
        inventory: &mut Inventory,
        slot: usize,
        creative: bool,
        eye: DVec3,
        dir: DVec3,
        reach: f64,
    ) -> bool {
        if inventory.get(slot).is_none_or(|stack| stack.item != Item::WATER_BUCKET) {
            return false;
        }
        let distance =
            world.raycast(eye, dir, reach).map_or(reach, |(p, _)| (p.as_dvec3() + DVec3::splat(0.5)).distance(eye));
        let Some((i, _)) = self.raycast(eye, dir, distance) else { return false };
        let m = &self.mobs[i];
        let Some(item) = bucket_item(m.kind) else { return false };
        // v1.13 Track 3: the bucket would let out the base.
        if !m.alive() || m.custom().is_some() {
            return false;
        }
        let data = m.frog.as_ref().map_or_else(|| variant::to_bucket(m), |s| s.bucket(m.health));
        // R16b: `Bucketable.bucketMobPickup`'s `getPickupSound`, at the creature.
        let cue = match m.kind {
            MobKind::Axolotl => crate::event_cues::Cue::BucketFillAxolotl,
            MobKind::Tadpole => crate::event_cues::Cue::BucketFillTadpole,
            _ => crate::event_cues::Cue::BucketFillFish,
        };
        if !m.silent() {
            self.play_cue_at(cue, m.pos);
        }
        let filled = self.take_bucketed(i, item, data);
        if !creative {
            inventory.slots[slot] = Some(filled);
        } else if inventory.add_stack(filled) > 0 {
            self.throw(filled, eye, dir);
        }
        true
    }
    /// Dispensers use the same bucket payload as players.
    pub fn release_water_creature(&mut self, stack: Stack, pos: DVec3) -> bool {
        let Some(kind) = bucket_kind(stack.item) else { return false };
        self.spawn(kind, pos);
        let m = self.mobs.last_mut().unwrap();
        if kind == MobKind::Tadpole {
            if let Some(health) = m.frog.as_mut().unwrap().from_bucket(stack.entity_data) {
                m.health = health;
            }
        } else {
            variant::from_bucket(m, stack.entity_data);
        }
        m.load_bucket_data(stack, &mut self.rng);
        true
    }
    pub(super) fn aquatic_sense<W: MobWorld + ?Sized>(&mut self, dt: f32, w: &W) {
        if !self.mobs.iter().any(|m| m.aquatic.is_some()) {
            return;
        }
        if self.nether_view.is_empty() {
            self.nether_view
                .extend(self.mobs.iter().filter(|m| m.ticking() && m.alive()).map(super::nether::Seen::from));
        }
        for m in &mut self.mobs {
            if m.no_ai() || !w.entity_ticking(m.pos.floor().as_ivec3()) {
                continue;
            }
            let Some(a) = &mut m.aquatic else { continue };
            // R11e: a squid's attacker, if a mob (`getLastHurtByMob`).
            if matches!(m.kind, MobKind::Squid | MobKind::GlowSquid) {
                a.attacker_at = match m.hurt_by {
                    Some((super::mob::goals::Foe::Mob(uid), _)) => {
                        self.nether_view.iter().find(|v| v.uid == uid).map(|v| v.pos)
                    }
                    _ => None,
                };
            }
            if let Some(left) = a.hunting_cooldown
                && left != i64::MAX
            {
                a.hunting_tick += dt * 20.;
                let ticks = a.hunting_tick as i64;
                a.hunting_tick -= ticks as f32;
                a.hunting_cooldown = (left >= ticks).then_some(left.saturating_sub(ticks));
            }
            // v1.2 Track 2b: a guardian's targets are its target selector's
            // (`Entities::hostile_upkeep`).
            a.sense_timer -= dt;
            if a.sense_timer > 0.0 {
                continue;
            }
            a.sense_timer = 0.5;
            if m.kind == MobKind::Axolotl {
                let fighting = a.prey.map(|(id, _)| id);
                a.prey = self
                    .nether_view
                    .iter()
                    .filter(|v| {
                        a.play_dead <= 0.
                            && fighting.is_none_or(|id| id == v.uid)
                            && v.uid != m.uid
                            && axolotl_prey(v.kind, a.hunting_cooldown.is_none())
                            // v1.12 Track 5: `AxolotlAttackablesSensor`'s
                            // `isEntityAttackable` (`isAlliedTo`).
                            && !(m.team.is_some() && v.team == m.team)
                            && v.pos.distance_squared(m.pos) < 64.0
                            && wet(w, v.pos)
                    })
                    .min_by(|l, r| l.pos.distance_squared(m.pos).total_cmp(&r.pos.distance_squared(m.pos)))
                    .map(|v| (v.uid, v.pos));
                // `AxolotlAi.updateActivity` sets the memory on leaving FIGHT.
                if fighting.is_some() && a.prey.is_none() {
                    a.hunting_cooldown = Some(2400);
                    a.hunting_tick = 0.;
                }
            }
        }
    }
    /// `AbstractSchoolingFish` schools, after the goal searches and before
    /// fish think. Followers track their leader and drop one that died, left
    /// the level or swam past 11 blocks (`FollowFlockLeaderGoal`'s
    /// `canContinueToUse`); each leader's `schoolSize` is recounted from its
    /// followers. On its selector's full update, a fish that neither leads
    /// nor follows counts down `nextStartTick`, then joins a leader with room
    /// within 8 blocks or gathers the loose fish around it (`canUse`).
    pub(super) fn sense_schools(&mut self) {
        let schooling = |k: MobKind| matches!(k, MobKind::Cod | MobKind::Salmon | MobKind::TropicalFish);
        if !self.mobs.iter().any(|m| schooling(m.kind)) {
            return;
        }
        let by_uid: rustc_hash::FxHashMap<u32, usize> = self
            .mobs
            .iter()
            .enumerate()
            .filter(|(_, m)| schooling(m.kind) && m.alive())
            .map(|(j, m)| (m.uid, j))
            .collect();
        let mut counts: rustc_hash::FxHashMap<u32, u8> = Default::default();
        for i in 0..self.mobs.len() {
            let pos = self.mobs[i].pos;
            let Some(a) = self.mobs[i].aquatic.as_deref() else { continue };
            let Some((uid, _)) = a.leader else { continue };
            let leader = by_uid.get(&uid).map(|&j| self.mobs[j].pos).filter(|p| p.distance_squared(pos) <= 121.0);
            let a = self.mobs[i].aquatic.as_mut().unwrap();
            a.leader = leader.map(|p| (uid, p));
            if leader.is_some() {
                *counts.entry(uid).or_default() += 1;
            }
        }
        for m in &mut self.mobs {
            if let Some(a) = &mut m.aquatic {
                a.school = 1 + counts.get(&m.uid).copied().unwrap_or(0);
            }
        }
        for i in 0..self.mobs.len() {
            let m = &self.mobs[i];
            if !schooling(m.kind) || !m.alive() || !m.simulation_active || !m.goals.full(m.uid) {
                continue;
            }
            let a = m.aquatic.as_deref().unwrap();
            if a.school > 1 || a.leader.is_some() {
                continue;
            }
            if a.flock_start > 0 {
                self.mobs[i].aquatic.as_mut().unwrap().flock_start -= 1;
                continue;
            }
            let (kind, pos, shape) = (m.kind, m.pos, m.shape());
            // `reducedTickDelay(200 + nextInt(200) % 20)`.
            let next = (200 + self.rng.next_int(200) % 20).div_ceil(2) as i32;
            self.mobs[i].aquatic.as_mut().unwrap().flock_start = next;
            let max = max_school(kind);
            let mut near = Vec::new();
            self.mob_index.visit(pos, 9.0, |j| {
                let b = &self.mobs[j];
                if b.kind != kind || !b.alive() {
                    return;
                }
                let d = b.pos - pos;
                let across = 8.0 + shape.half_width + b.shape().half_width;
                let a = b.aquatic.as_deref().unwrap();
                if d.x.abs() < across
                    && d.z.abs() < across
                    && b.pos.y < pos.y + shape.height + 8.0
                    && b.pos.y + b.shape().height > pos.y - 8.0
                    && (a.school > 1 && a.school < max || a.leader.is_none())
                {
                    near.push(j);
                }
            });
            near.sort_unstable();
            let followed = |j: usize| self.mobs[j].aquatic.as_deref().unwrap();
            let leader =
                near.iter().copied().find(|&j| followed(j).school > 1 && followed(j).school < max).unwrap_or(i);
            // `addFollowers`: `limit(max - schoolSize)` before dropping the leader.
            let room = max.saturating_sub(followed(leader).school) as usize;
            let joining: Vec<usize> = near
                .iter()
                .copied()
                .filter(|&j| followed(j).leader.is_none())
                .take(room)
                .filter(|&j| j != leader)
                .collect();
            let (luid, lpos) = (self.mobs[leader].uid, self.mobs[leader].pos);
            for j in joining {
                let a = self.mobs[j].aquatic.as_mut().unwrap();
                a.leader = Some((luid, lpos));
                a.flock_recalc = 0;
                self.mobs[leader].aquatic.as_mut().unwrap().school += 1;
            }
        }
    }

    pub(super) fn populate_structures<W: MobWorld + ?Sized>(
        &mut self,
        dt: f32,
        w: &W,
        ctx: &Ctx,
        difficulty: Difficulty,
    ) {
        // These residents belong to the generated pieces. Unlike an
        // Overworld-only special spawner, they follow the terrain.
        if ctx.dimension.shape() != Dimension::Overworld {
            return;
        }
        self.structure_timer -= dt;
        if self.structure_timer > 0.0 {
            return;
        }
        self.structure_timer = 1.0;
        for t in &ctx.players {
            for b in w.structures_near(t.pos.floor().as_ivec3(), 80) {
                if self.structures_populated.contains(&b.bounds.min) {
                    continue;
                }
                if b.residents.is_empty() || !b.residents.iter().all(|(_, p)| w.loaded(*p)) {
                    continue;
                }
                // Wait for blocks, not just the chunk addresses, before
                // recording it. Java spawns structure mobs where the piece
                // puts them without a collision check (an elder guardian's
                // 2x2 box can reach into a monument wall), so only every
                // cell under each box has to be loaded, not empty.
                if !b.residents.iter().all(|(k, p)| cells_loaded(w, p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), *k)) {
                    continue;
                }
                // Residents are recorded one by one, so hostiles skipped on
                // Peaceful still arrive once the difficulty goes up. The
                // structure counts as populated only when all have spawned.
                let mut complete = true;
                let markers = resident_markers(&b.residents);
                for (&(kind, p), &marker) in b.residents.iter().zip(&markers) {
                    if kind == MobKind::Cat
                        && let Some(old) = super::cat_spawner::legacy_hut_marker(&b, p)
                        && self.structures_populated.remove(&old)
                    {
                        self.structures_populated.insert(p);
                    }
                    if self.structures_populated.contains(&marker) {
                        continue;
                    }
                    if difficulty == Difficulty::Peaceful && kind.is_hostile() {
                        complete = false;
                        continue;
                    }
                    self.structures_populated.insert(marker);
                    // R9: residents listed on one block (a generation 7
                    // mansion's group of allays) all spawn there at once.
                    let group = b.residents.iter().filter(|r| r.1 == p && r.0 == kind).count();
                    for _ in 1..group {
                        self.spawn(kind, p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
                        self.mobs.last_mut().unwrap().persistent = kind != MobKind::Pillager;
                    }
                    self.spawn(kind, p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
                    let m = self.mobs.last_mut().unwrap();
                    m.persistent = kind != MobKind::Pillager;
                    if let Some(s) = &mut m.allay
                        && b.kind == crate::world::temples::Kind::Outpost
                    {
                        // Pinned cage NBT: Health 10 and movement_speed .3.
                        m.health = 10.;
                        s.ground_speed = Some(f64::from(0.3_f32));
                    }
                    if kind == MobKind::Cat {
                        m.wool_color = crate::color::DyeColor::Black;
                        m.animal.as_mut().unwrap().variant = 0;
                    }
                    // v1.14 Track 5: `OceanRuinPieces` finalizes its
                    // drowned, so a baby may ride a chicken.
                    if kind == MobKind::Drowned {
                        let last = self.mobs.len() - 1;
                        self.finalize_company(Some(w.cave_biome(p)), last);
                    }
                }
                if complete {
                    for marker in &markers {
                        self.structures_populated.remove(marker);
                    }
                    self.structures_populated.insert(b.bounds.min);
                }
            }
        }
    }
}

/// Each resident's saved population marker: its cell, shared by every
/// resident of its kind there (R9's groups spawn together), or, for a
/// different kind sharing the cell (R8: a generation 7 swamp hut's witch
/// and cat both stand at `SwampHutPiece`'s (2, 2, 5)), that cell moved
/// 4096 blocks down per kind listed there before it, below any world, so
/// the two are recorded apart (a Peaceful world spawns the cat and still
/// owes the witch).
fn resident_markers(residents: &[(MobKind, IVec3)]) -> Vec<IVec3> {
    residents
        .iter()
        .map(|&(kind, p)| {
            let mut kinds: Vec<MobKind> = Vec::new();
            for &(k, q) in residents {
                if q == p && !kinds.contains(&k) {
                    kinds.push(k);
                }
            }
            let before = kinds.iter().position(|&k| k == kind).unwrap_or(0);
            p - IVec3::Y * 4096 * before as i32
        })
        .collect()
}

/// Whether every block cell a `kind` standing at `pos` would cover is loaded.
fn cells_loaded<W: MobWorld + ?Sized>(w: &W, pos: DVec3, kind: MobKind) -> bool {
    let (lo, hi) = kind.shape().aabb(pos);
    let (lo, hi) = (lo.floor().as_ivec3(), (hi - DVec3::splat(1e-7)).floor().as_ivec3());
    (lo.x..=hi.x).all(|x| (lo.y..=hi.y).all(|y| (lo.z..=hi.z).all(|z| w.block(IVec3::new(x, y, z)).is_some())))
}

/// What an axolotl goes for (`AxolotlAttackablesSensor`): its
/// `#axolotl_hunt_targets` and `#axolotl_always_hostiles`, each a pack's
/// change (v1.8 Track 2) or else the game's own list.
fn axolotl_prey(kind: MobKind, can_hunt: bool) -> bool {
    use crate::datapack::game_tags::{EntityTag, entity};
    let hunt = entity(EntityTag::AxolotlHuntTargets, kind).unwrap_or(matches!(
        kind,
        MobKind::Cod | MobKind::Salmon | MobKind::TropicalFish | MobKind::Squid | MobKind::GlowSquid
    ));
    can_hunt && hunt
        || entity(EntityTag::AxolotlAlwaysHostiles, kind)
            .unwrap_or(matches!(kind, MobKind::Guardian | MobKind::Drowned))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        entity::{PlayerId, Target},
        physics::test_util::Grid,
        world::terrain::Generator,
    };
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };
    fn water() -> Grid {
        let mut w = Grid::flat(-64);
        for x in -5..=20 {
            for y in -2..=8 {
                for z in -5..=5 {
                    w.set(IVec3::new(x, y, z), Block::WATER);
                }
            }
        }
        w
    }
    /// A walled pool on a stone floor: water from y = -2 to 8 over
    /// x -10..=30 and z -10..=10.
    fn pool() -> Grid {
        let mut w = Grid::flat(-3);
        for x in -11..=31 {
            for y in -3..=11 {
                for z in -11..=11 {
                    let wall = x == -11 || x == 31 || z == -11 || z == 11 || y == -3;
                    let b = if wall {
                        Block::STONE
                    } else if y <= 8 {
                        Block::WATER
                    } else {
                        Block::AIR
                    };
                    w.set(IVec3::new(x, y, z), b);
                }
            }
        }
        w
    }
    fn ctx(p: DVec3) -> Ctx {
        Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::DAY,
            players: vec![Target::new(PlayerId(7), p, true)],
            daylight: 1.0,
            spawning: false,
            raining: false,
            dimension: Dimension::Overworld,
        }
    }
    #[test]
    fn swimming_fish_stay_in_the_water() {
        let w = water();
        let mut m = Mob::new(MobKind::Cod, DVec3::new(0.5, 0.0, 0.5), 0.0);
        let mut r = Rng::new(4);
        let mut e = vec![];
        for _ in 0..400 {
            m.update(0.05, &w, &Ctx { players: vec![], ..ctx(DVec3::ZERO) }, &mut r, &mut e);
            // At most its eye leaves the surface at y = 9.
            assert!(m.pos.y < 9.0 && m.in_water, "{}", m.pos);
        }
        assert_eq!(m.health, 3.0);
        assert!(m.pos.distance(DVec3::new(0.5, 0.0, 0.5)) > 0.5);
    }
    #[test]
    fn fish_suffocate_and_water_resets_the_air_timer() {
        let mut m = Mob::new(MobKind::Cod, DVec3::ZERO, 0.0);
        let dry = Grid::flat(-64);
        environment(&mut m, 15.5, &dry, &mut super::super::Rng::new(1));
        assert_eq!(m.health, 1.0);
        environment(&mut m, 1.0, &water(), &mut super::super::Rng::new(1));
        assert_eq!(m.aquatic.as_ref().unwrap().dry, 0.0);
        environment(&mut m, 14.0, &dry, &mut super::super::Rng::new(1));
        assert_eq!(m.health, 1.0);
    }

    // R16b: the pufferfish's puff and stings are `entity::pufferfish`'s.

    #[test]
    fn axolotl_bucket_carries_the_remaining_hunt_cooldown_until_the_brain_expires_it() {
        use crate::commands::entity_nbt::stack_tag;
        use crate::nbt::Tag;

        let w = water();
        let mut e = Entities::new(611);
        e.spawn(MobKind::Axolotl, DVec3::ZERO);
        e.spawn(MobKind::Cod, DVec3::X);
        e.ensure_mob_ids();
        e.aquatic_sense(0.05, &w);
        assert!(e.mobs[0].hunts(e.mobs[1].uid));
        e.mobs.pop();
        e.nether_view.clear();
        e.aquatic_sense(0.5, &w);
        e.aquatic_sense(0.25, &w);
        let bucket = e.take_bucketed(0, Item::AXOLOTL_BUCKET, 0);
        let tag = stack_tag(&bucket);
        let data = tag.compound("components").unwrap().compound("minecraft:bucket_entity_data").unwrap();
        assert_eq!(data.get("HuntingCooldown"), Some(&Tag::Long(2395)));
        assert!(e.release_water_creature(bucket, DVec3::ZERO));
        let mut loaded = Entities::new(612);
        loaded.load_nether_mobs(&e.nether_mobs_to_string());
        loaded.spawn(MobKind::Cod, DVec3::X);
        loaded.ensure_mob_ids();
        let fish = loaded.mobs[1].uid;
        loaded.aquatic_sense(119.75, &w);
        assert!(!loaded.mobs[0].hunts(fish));
        assert!(axolotl_prey(MobKind::Guardian, false), "always-hostile targets ignore the cooldown");
        loaded.aquatic_sense(0.5, &w);
        assert!(loaded.mobs[0].hunts(fish));
    }

    #[test]
    fn axolotls_hunt_fish_and_loose_fish_gather_a_school() {
        let w = water();
        let mut e = Entities::new(4);
        for x in [0.5, 3.5, 5.5] {
            e.spawn(MobKind::Cod, DVec3::new(x, 0.0, 0.0));
        }
        e.spawn(MobKind::Axolotl, DVec3::ZERO);
        e.ensure_mob_ids();
        e.nether_sense(0.05, &w, &ctx(DVec3::ZERO));
        e.aquatic_sense(0.05, &w);
        e.sense_goals(&w);
        e.sense_schools();
        // The first loose fish leads; the others within 8 blocks follow it.
        let leader = e.mobs[0].uid;
        assert_eq!(e.mobs[0].aquatic.as_ref().unwrap().school, 3);
        for i in [1, 2] {
            assert_eq!(e.mobs[i].aquatic.as_ref().unwrap().leader.map(|l| l.0), Some(leader));
        }
        // A follower that swims past 11 blocks drops out, and the school shrinks.
        e.mobs[2].pos.x = 20.0;
        e.sense_schools();
        assert!(e.mobs[2].aquatic.as_ref().unwrap().leader.is_none());
        assert_eq!(e.mobs[0].aquatic.as_ref().unwrap().school, 2);
        assert_eq!(e.mobs[3].aquatic.as_ref().unwrap().prey.unwrap().0, e.mobs[0].uid);
        let mut events = vec![];
        steer(&mut e.mobs[3], 0.05, &w, &ctx(DVec3::ZERO), &mut Rng::new(1), &mut events);
        assert!(events.iter().any(|e| matches!(e, EntityEvent::MobHit { damage: 2.0, .. })));
    }

    /// R11e: on the shared selector a school's followers run
    /// `FollowFlockLeaderGoal` (5, no flags) and never `FishSwimGoal`
    /// (`canRandomSwim` is false for a follower), while the leader swims;
    /// a follower whose leader swims past 11 blocks stops following.
    #[test]
    fn school_followers_follow_their_leader_on_the_selector() {
        use crate::entity::mob::registered::{Slot, index_of};
        let w = pool();
        let mut e = Entities::new(4);
        for x in [0.5, 3.5, 5.5] {
            e.spawn(MobKind::Cod, DVec3::new(x, 2.0, 0.5));
        }
        e.ensure_mob_ids();
        // A player far off keeps the fish acting (`noActionTime`).
        let c = ctx(DVec3::new(0.5, 30.0, 0.5));
        let flock = index_of(MobKind::Cod, Slot::Own(2));
        let swim = index_of(MobKind::Cod, Slot::Own(1));
        let mut followed = false;
        for _ in 0..200 {
            e.update(0.05, &w, &c);
            for m in &e.mobs[1..] {
                if m.aquatic.as_ref().unwrap().leader.is_some() {
                    assert!(!swim.is_some_and(|g| m.goals.sel.running(g)), "followers don't swim at random");
                    followed |= flock.is_some_and(|g| m.goals.sel.running(g));
                }
            }
        }
        assert!(followed, "a follower runs the flock goal");
    }

    /// R11e: `SquidFleeGoal` flees `getLastHurtByMob` within 10 blocks, a
    /// mob too (an axolotl's or guardian's hit), at up to 3 blocks a second
    /// (`movementVector`, 0.15 a tick at 5 blocks); the random movement goal
    /// runs beside it. R11f: its bubble every tenth tick is
    /// `level().addParticle` on the server, which draws nothing (only
    /// `ClientLevel` overrides it), so no bubble shows.
    #[test]
    fn squid_flee_the_mob_that_hurt_them() {
        let w = pool();
        let mut e = Entities::new(8);
        e.spawn(MobKind::Squid, DVec3::new(10.5, 3.0, 0.5));
        e.spawn(MobKind::Guardian, DVec3::new(5.5, 3.0, 0.5));
        e.ensure_mob_ids();
        let guardian = e.mobs[1].uid;
        e.mobs[0].set_last_hurt_by(crate::entity::mob::goals::Foe::Mob(guardian));
        let c = ctx(DVec3::new(0.5, 30.0, 0.5));
        for _ in 0..4 {
            e.update(0.05, &w, &c);
        }
        let v = e.mobs[0].aquatic.as_ref().unwrap().vector;
        assert!(v.x > 0.05, "flees east, away from the guardian: {v}");
        e.particles.drain().for_each(drop);
        let bubbles = (0..20)
            .filter(|_| {
                e.update(0.05, &w, &c);
                e.particles.drain().any(
                    |r| matches!(r, crate::particles::Request::Burst(b) if b.kind == crate::particles::Kind::Bubble),
                )
            })
            .count();
        assert_eq!(bubbles, 0, "Java's server-side `addParticle` draws no bubble");
        // Past 100 ticks the hurt is forgotten and the flee ends.
        for _ in 0..120 {
            e.update(0.05, &w, &c);
        }
        let flee =
            crate::entity::mob::registered::index_of(MobKind::Squid, crate::entity::mob::registered::Slot::Own(1));
        assert!(!flee.is_some_and(|g| e.mobs[0].goals.sel.running(g)));
    }

    /// `AvoidEntityGoal(Player, 8, 1.6, 1.4)`: fish swim away from a
    /// survival player within 8 blocks; creative players don't count.
    #[test]
    fn fish_flee_survival_players_but_not_creative_ones() {
        let w = pool();
        for (survival, flees) in [(true, true), (false, false)] {
            let mut e = Entities::new(9);
            e.spawn(MobKind::Pufferfish, DVec3::new(6.5, 3.0, 0.5));
            e.ensure_mob_ids();
            let p = DVec3::new(2.5, 3.0, 0.5);
            let c = Ctx { players: vec![Target::new(PlayerId(7), p, survival)], ..ctx(p) };
            let mut fled = false;
            for _ in 0..100 {
                e.update(0.05, &w, &c);
                fled |= e.mobs[0].goals.avoiding.is_some();
            }
            assert_eq!(fled, flees);
            if flees {
                // About 1.4 blocks a second once up to speed.
                assert!(e.mobs[0].pos.distance(p) > 7.0, "{}", e.mobs[0].pos);
            }
        }
    }

    /// `BreathAirGoal`: below 140 ticks of air a dolphin heads for the air
    /// above it, and the extra stroke speeds it there.
    #[test]
    fn dolphins_short_of_air_swim_up_to_breathe() {
        let w = pool();
        let mut e = Entities::new(9);
        e.spawn(MobKind::Dolphin, DVec3::new(5.5, -1.0, 0.5));
        e.ensure_mob_ids();
        e.mobs[0].aquatic.as_mut().unwrap().air = 5.0;
        let c = Ctx { players: vec![], ..ctx(DVec3::ZERO) };
        let mut breathed = false;
        for _ in 0..40 {
            e.update(0.05, &w, &c);
            breathed |= e.mobs[0].aquatic.as_ref().unwrap().air == 240.0;
        }
        assert!(breathed, "{}", e.mobs[0].pos);
    }

    #[test]
    fn salmon_schools_hold_at_most_five() {
        let w = water();
        let mut e = Entities::new(4);
        for i in 0..7 {
            e.spawn(MobKind::Salmon, DVec3::new(0.5 + i as f64 * 0.5, 0.0, 0.0));
        }
        e.ensure_mob_ids();
        e.sense_goals(&w);
        e.sense_schools();
        // `addFollowers` limits the loose fish to `max - schoolSize` before
        // dropping the leader itself, which is one of them: three join.
        assert_eq!(e.mobs[0].aquatic.as_ref().unwrap().school, 4);
        let loose = e.mobs.iter().filter(|m| m.aquatic.as_ref().unwrap().leader.is_none()).count();
        assert_eq!(loose, 4, "the leader and three fish left over");
        // Later searches never grow a school past five.
        for _ in 0..400 {
            for m in &mut e.mobs {
                m.goals.ticks = m.goals.ticks.wrapping_add(1);
            }
            e.sense_goals(&w);
            e.sense_schools();
            assert!(e.mobs.iter().all(|m| m.aquatic.as_ref().unwrap().school <= 5));
        }
    }

    fn world() -> World {
        let mut w = World::new_headless(Arc::new(Generator::new(1)), Default::default(), 2);
        let end = Instant::now() + Duration::from_secs(20);
        while !w.column_loaded(0, 0) || w.pending_jobs() > 0 {
            w.update(DVec3::new(0.0, 150.0, 0.0));
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(1));
        }
        w
    }
    #[test]
    fn bucket_components_round_trip_and_capture_cannot_pass_through_walls() {
        let mut w = world();
        let eye = DVec3::new(0.5, 151.2, 0.5);
        let mut e = Entities::new(1);
        e.spawn(MobKind::Axolotl, DVec3::new(2.5, 151.0, 0.5));
        e.mobs[0].aquatic.as_mut().unwrap().variant = 3;
        e.mobs[0].health = 6.253;
        e.mobs[0].age = -137;
        e.mobs[0].baby = true;
        e.mobs[0].age_locked = true;
        e.mobs[0].flags.set(crate::entity::flags::Flag::Silent, true);
        let mut inv = Inventory::default();
        inv.slots[0] = Some(Stack::new(Item::WATER_BUCKET, 1));
        w.set_block(IVec3::new(1, 151, 0), Block::STONE);
        assert!(!e.capture_water_creature(&w, &mut inv, 0, false, eye, DVec3::X, 6.0));
        w.set_block(IVec3::new(1, 151, 0), Block::AIR);
        assert!(e.capture_water_creature(&w, &mut inv, 0, false, eye, DVec3::X, 6.0));
        assert!(e.mobs.is_empty());
        let encoded = crate::inventory::stack_to_string(inv.get(0));
        assert_eq!(crate::inventory::stack_from_str(&encoded), Some(inv.get(0)));
        assert!(e.release_water_creature(inv.get(0).unwrap(), DVec3::new(3.5, 151.0, 0.5)));
        let m = &e.mobs[0];
        assert!(m.persistent && m.came_from_bucket() && m.silent());
        assert_eq!(m.health, 6.253);
        assert!(m.age_locked && m.is_baby());
        assert_eq!(m.age, -137, "the exact age overrides the packed 200-tick steps");
        assert_eq!(m.aquatic.as_ref().unwrap().variant, 3);
        let saved = e.nether_mobs_to_string();
        let mut restored = Entities::new(2);
        restored.load_nether_mobs(&saved);
        assert_eq!(restored.mobs[0].aquatic.as_ref().unwrap().variant, 3);
        assert_eq!(restored.mobs[0].health, 6.253);
        assert!(restored.mobs[0].came_from_bucket() && restored.mobs[0].silent());
    }
    #[test]
    fn guardian_beam_keeps_magic_damage_when_armor_reduces_the_physical_hit() {
        let mut e = Entities::new(1);
        let mut a = crate::agent::Agent::new(DVec3::ZERO);
        a.inventory.armor = [
            Some(Stack::new(Item::armor(crate::item::ArmorPiece::Helmet, crate::item::ArmorMaterial::Diamond), 1)),
            Some(Stack::new(Item::armor(crate::item::ArmorPiece::Chestplate, crate::item::ArmorMaterial::Diamond), 1)),
            Some(Stack::new(Item::armor(crate::item::ArmorPiece::Leggings, crate::item::ArmorMaterial::Diamond), 1)),
            Some(Stack::new(Item::armor(crate::item::ArmorPiece::Boots, crate::item::ArmorMaterial::Diamond), 1)),
        ];
        // v1.0 gap Track 8d: the magic lands whole (no armor), then the
        // attack inside the hurt cooldown by its excess, 5, through armor.
        let expected =
            crate::simulation::survival::armor_reduce(5.0, a.inventory.armor_points(), a.inventory.armor_toughness())
                + 1.0;
        let taken = a.hurt_beam(6.0, 1.0, None, &mut e);
        assert!((taken - expected).abs() < 1e-5);
        let mut bare = crate::agent::Agent::new(DVec3::ZERO);
        assert_eq!(bare.hurt_beam(6.0, 1.0, None, &mut e), 6.0);
    }

    #[test]
    fn guardian_spikes_are_fixed_contact_damage_and_credit_the_actual_hitter() {
        let mut e = Entities::new(1);
        e.spawn(MobKind::Guardian, DVec3::ZERO);
        e.melee_for(0, DVec3::X, None, 0.0, false, None, PlayerId(12));
        assert!(
            e.pending_sounds
                .iter()
                .any(|e| matches!(e, EntityEvent::PlayerSting { player: PlayerId(12), damage: 2.0, .. }))
        );
    }

    #[test]
    fn water_creatures_require_water_and_only_monuments_spawn_guardians() {
        let mut r = Rng::new(1);
        let mut w = water();
        assert!(spawn_spot(&w, MobKind::Cod, 0, 0, 60, &mut r).is_none());
        for y in 50..=63 {
            w.set(IVec3::new(0, y, 0), Block::WATER);
        }
        assert!(spawn_spot(&w, MobKind::Cod, 0, 0, 60, &mut r).is_some());
        assert!(spawn_spot(&w, MobKind::Guardian, 0, 0, 60, &mut r).is_none());
    }
    #[test]
    fn a_custom_swamp_hut_gets_its_residents_only_once() {
        use crate::world::custom_dimension::Registry;
        use crate::world::temples::Kind;
        use crate::world::terrain::Generation;
        let levels = Registry::from_text(
            r#"{"marsh:huts":{"type":"overworld","generator":{"type":"noise","settings":"overworld",
                "biome_source":{"type":"fixed","biome":"swamp"}}}}"#,
        )
        .unwrap();
        let dimension = levels.custom()[0];
        let g = Generator::with_generation(42, dimension, Generation::LATEST);
        let at = g.temples.nearest(&g, Kind::SwampHut, glam::IVec2::ZERO, 4_096).unwrap();
        let hut = g.temples.near(&g, at, 64).into_iter().find(|s| s.kind == Kind::SwampHut).unwrap();
        let mut world = World::new_headless(Arc::new(g), Default::default(), 2);
        for &(_, pos) in &hut.residents {
            world.load_ground_now(pos, 2);
        }
        let mut context = ctx(at.as_dvec3());
        context.dimension = dimension;
        let mut e = Entities::new(42);
        e.populate_structures(1., &world, &context, Difficulty::Normal);
        assert_eq!(e.count(MobKind::Witch), 1);
        assert_eq!(e.count(MobKind::Cat), 1);
        e.mobs.retain(|m| m.kind != MobKind::Witch);
        let mut saved = Entities::new(42);
        saved.load_nether_mobs(&e.nether_mobs_to_string());
        saved.populate_structures(1., &world, &context, Difficulty::Normal);
        assert_eq!(saved.count(MobKind::Witch), 0);
        assert_eq!(saved.count(MobKind::Cat), 1);
    }

    #[test]
    fn persistent_structure_markers_prevent_resurrection_after_reload() {
        let mut e = Entities::new(1);
        e.structures_populated.insert(IVec3::new(-10, 39, 20));
        e.spawn(MobKind::ElderGuardian, DVec3::ZERO);
        e.mobs[0].persistent = true;
        let mut restored = Entities::new(2);
        restored.load_nether_mobs(&e.nether_mobs_to_string());
        assert_eq!(restored.count(MobKind::ElderGuardian), 1);
        assert_eq!(restored.structures_populated, e.structures_populated);
        e.mobs.clear();
        let mut dead = Entities::new(2);
        dead.load_nether_mobs(&e.nether_mobs_to_string());
        assert!(dead.mobs.is_empty());
        assert_eq!(dead.structures_populated, e.structures_populated);
    }

    #[test]
    fn turtles_hatch_as_babies_and_grow_up_shedding_a_scute() {
        let mut e = Entities::new(3);
        e.hatch_turtles(glam::IVec3::new(0, 64, 0), 2);
        assert_eq!(e.mobs.iter().filter(|m| m.kind == MobKind::Turtle && m.baby).count(), 2);
        // Growth survives a save and reload.
        e.grow_turtles(TURTLE_GROW_SECS - 1.0);
        let mut e2 = Entities::new(3);
        e2.load_nether_mobs(&e.nether_mobs_to_string());
        assert!(e2.mobs.iter().all(|m| m.baby && m.grow >= TURTLE_GROW_SECS - 1.0));
        e = e2;
        e.grow_turtles(2.0);
        assert!(e.mobs.iter().all(|m| !m.baby));
        assert_eq!(e.items.iter().filter(|i| i.stack.item == Item::TURTLE_SCUTE).count(), 2);
        assert!(crate::entity::can_spawn_on(MobKind::Turtle, Block::SAND, 1.0));
        assert!(!crate::entity::can_spawn_on(MobKind::Turtle, Block::GRASS, 1.0));
        assert!(MobKind::Turtle.biome_chance(crate::world::terrain::Biome::Beach) > 0.0);
        assert_eq!(MobKind::Turtle.biome_chance(crate::world::terrain::Biome::Plains), 0.0);
    }

    /// Timing for a busy ocean and a Nether sky (`cargo test --release --lib
    /// mob_movement_cost -- --ignored --nocapture`): 186 swimmers in a
    /// 64 x 16 x 64 sea, then 8 ghasts and 8 blazes, 400 ticks each.
    #[test]
    #[ignore]
    fn mob_movement_cost() {
        let mut sea = Grid::flat(-64);
        for x in -32..32 {
            for y in -8..8 {
                for z in -32..32 {
                    sea.set(IVec3::new(x, y, z), Block::WATER);
                }
            }
        }
        let mut e = Entities::new(11);
        let mut r = Rng::new(5);
        for (kind, n) in [
            (MobKind::Cod, 120),
            (MobKind::Salmon, 30),
            (MobKind::Dolphin, 10),
            (MobKind::Guardian, 10),
            (MobKind::Squid, 10),
            (MobKind::Axolotl, 6),
        ] {
            for _ in 0..n {
                e.spawn(
                    kind,
                    DVec3::new(r.range(-28.0, 28.0) as f64, r.range(-6.0, 5.0) as f64, r.range(-28.0, 28.0) as f64),
                );
            }
        }
        let c = Ctx { players: vec![Target::new(PlayerId(7), DVec3::new(0.0, 9.0, 0.0), false)], ..ctx(DVec3::ZERO) };
        let start = std::time::Instant::now();
        for _ in 0..400 {
            e.update(0.05, &sea, &c);
        }
        let swim = start.elapsed().as_secs_f64() * 1000.0 / 400.0;
        let mut sky = Grid::flat(0);
        for x in -40..40 {
            for z in -40..40 {
                sky.set(IVec3::new(x, 60, z), Block::NETHERRACK);
            }
        }
        let mut e = Entities::new(12);
        for i in 0..8 {
            e.spawn(MobKind::Ghast, DVec3::new(i as f64 * 6.0 - 20.0, 30.0, 10.0));
            e.spawn(MobKind::Blaze, DVec3::new(i as f64 * 3.0 - 10.0, 1.0, -10.0));
        }
        let c = Ctx {
            dimension: Dimension::Nether,
            players: vec![Target::new(PlayerId(7), DVec3::new(0.0, 1.0, 0.0), true)],
            ..ctx(DVec3::ZERO)
        };
        let start = std::time::Instant::now();
        for _ in 0..400 {
            e.update(0.05, &sky, &c);
        }
        let fly = start.elapsed().as_secs_f64() * 1000.0 / 400.0;
        // 40 dolphins and 10 turtles at sea, 10 turtles on a sand beach.
        let mut coast = Grid::flat(-9);
        for x in -32..32 {
            for z in -32..32 {
                for y in -9..8 {
                    let b = if y == -9 {
                        Block::STONE
                    } else if x < -20 {
                        Block::SAND
                    } else {
                        Block::WATER
                    };
                    coast.set(IVec3::new(x, y, z), b);
                }
            }
        }
        let mut e = Entities::new(13);
        let mut r = Rng::new(6);
        for i in 0..60 {
            let (kind, x, y) = match i {
                0..40 => (MobKind::Dolphin, r.range(-18.0, 28.0) as f64, r.range(-6.0, 5.0) as f64),
                40..50 => (MobKind::Turtle, r.range(-18.0, 28.0) as f64, r.range(-6.0, 5.0) as f64),
                _ => (MobKind::Turtle, r.range(-30.0, -22.0) as f64, 8.0),
            };
            e.spawn(kind, DVec3::new(x, y, r.range(-28.0, 28.0) as f64));
        }
        let c = Ctx { players: vec![Target::new(PlayerId(7), DVec3::new(0.0, 9.0, 0.0), false)], ..ctx(DVec3::ZERO) };
        let start = std::time::Instant::now();
        for _ in 0..400 {
            e.update(0.05, &coast, &c);
        }
        let coastal = start.elapsed().as_secs_f64() * 1000.0 / 400.0;
        eprintln!(
            "mob_movement_cost: swimmers {swim:.3} ms/tick, ghasts and blazes {fly:.3} ms/tick, dolphins and turtles {coastal:.3} ms/tick"
        );
    }

    /// v1.0 gap Track 3b: a dolphin breathes at its eyes, 0.3 up, a calf's
    /// at 0.09375 (`updateFluidOnEyes`, 0.11111111 below them).
    #[test]
    fn a_calf_breathes_at_its_own_eye_height() {
        let mut w = Grid::flat(-64);
        for x in -3..=3 {
            for y in -3..=8 {
                for z in -3..=3 {
                    w.set(IVec3::new(x, y, z), Block::WATER);
                }
            }
        }
        // Feet at 8.85: the adult's eyes (8.85 + 0.3 - 0.111) are out of the
        // water; the calf's (8.85 + 0.094 - 0.111) still in it.
        for (baby, under) in [(false, false), (true, true)] {
            let mut m = Mob::new(MobKind::Dolphin, DVec3::new(0.5, 8.85, 0.5), 0.0);
            m.baby = baby;
            m.age = if baby { -24000 } else { 0 };
            environment(&mut m, 1.0, &w, &mut super::super::Rng::new(1));
            let air = m.aquatic.as_ref().unwrap().air;
            assert_eq!(air < 240.0, under, "baby {baby}: {air}");
        }
    }
}
