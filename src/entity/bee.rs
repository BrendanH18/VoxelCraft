//! Bee lifecycle and goal rules from pinned Java 26.3. No natural spawn list:
//! bees originate in the tree decorator's nests, or shared animal breeding.
use super::{Ctx, Entities, EntityEvent, Mob, MobKind, MobWorld, PlayerId, Rng};
use crate::world::{World, block::Block};
use glam::{DVec3, IVec3};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    pub hive: Option<[i32; 3]>,
    pub flower: Option<[i32; 3]>,
    pub nectar: bool,
    pub stung: bool,
    pub sting_ticks: u16,
    pub anger: u16,
    pub target: Option<u32>,
    pub since_pollination: u32,
    pub cannot_enter: u16,
    pub flower_cooldown: u16,
    pub pollination: u16,
    pub crops: u8,
    pub underwater: u16,
    pub search: u16,
    pub buzz: u16,
    pub enter: bool,
    /// v1.0 gap Track 7b: `Bee.isRolling`, an angry bee within two blocks
    /// of its target (it tumbles as it stings). Not saved.
    pub rolling: bool,
    /// R11d: the persistent anger target (`angry_at`) when it is a mob, by
    /// uid (a player's is `target`). Saved.
    pub angry_mob: Option<u32>,
    /// R11d: `BeePollinateGoal.pollinating` (`mob::bee_goals`); a hurt
    /// clears it. Not saved, as in Java.
    pub pollinating: bool,
}
impl State {
    /// v1.0 gap Track 2d: `BeePollinateGoal.isPollinating` (its look control
    /// then keeps the pitch; the navigation holds still). R11d: the goal's
    /// own flag.
    pub fn pollinating(&self) -> bool {
        self.pollinating
    }
}

pub fn flower(b: Block) -> bool {
    if let Some((lower, true)) = crate::world::overworld_blocks::double_of(b) {
        return flower(lower);
    }
    // The engine's registered members of Java's bee food/flower tags.
    matches!(
        b.name(),
        "dandelion"
            | "open eyeblossom"
            | "wither rose"
            | "mangrove propagule"
            | "hanging mangrove propagule"
            | "cherry leaves"
            | "chorus flower"
            | "spore blossom"
            | "cactus flower"
            | "poppy"
            | "blue orchid"
            | "allium"
            | "azure bluet"
            | "red tulip"
            | "orange tulip"
            | "white tulip"
            | "pink tulip"
            | "oxeye daisy"
            | "cornflower"
            | "lily of the valley"
            | "sunflower"
            | "lilac"
            | "rose bush"
            | "peony"
            | "flowering azalea"
            | "flowering azalea leaves"
            | "pink petals"
            | "wildflowers"
            | "torchflower"
            | "pitcher plant"
    )
}
/// R11d: `Bee.attractsBees`: `#bee_attractive`, not waterlogged, and only
/// the upper half of a sunflower (the other double flowers count whole).
pub fn attracts(b: Block) -> bool {
    if b.is_waterlogged() {
        return false;
    }
    if let Some(v) = crate::datapack::game_tags::block(crate::datapack::game_tags::BlockTag::BeeAttractive, b) {
        return v
            && crate::world::overworld_blocks::double_of(b)
                .is_none_or(|(lower, upper)| lower.name() != "sunflower" || upper);
    }
    if let Some((lower, upper)) = crate::world::overworld_blocks::double_of(b)
        && lower.name() == "sunflower"
    {
        return upper;
    }
    flower(b)
}
pub(crate) fn near_fire<W: MobWorld + ?Sized>(world: &W, p: IVec3) -> bool {
    (-1..=1).any(|x| {
        (-1..=1).any(|y| (-1..=1).any(|z| world.block(p + IVec3::new(x, y, z)).is_some_and(|b| b.fire_age().is_some())))
    })
}
impl State {
    pub fn save(self) -> serde_json::Value {
        serde_json::json!([
            self.hive,
            self.flower,
            self.nectar,
            self.stung,
            self.sting_ticks,
            self.anger,
            self.target,
            self.since_pollination,
            self.cannot_enter,
            self.flower_cooldown,
            self.pollination,
            self.crops,
            self.underwater,
            self.search,
            self.buzz,
            self.angry_mob
        ])
    }
    pub fn load(v: &serde_json::Value) -> Self {
        let n = |i: usize| v[i].as_u64().unwrap_or(0);
        let small = |i| n(i).min(u16::MAX as u64) as u16;
        Self {
            hive: serde_json::from_value(v[0].clone()).unwrap_or_default(),
            flower: serde_json::from_value(v[1].clone()).unwrap_or_default(),
            nectar: v[2] == true,
            stung: v[3] == true,
            sting_ticks: small(4),
            anger: small(5),
            target: v[6].as_u64().and_then(|v| v.try_into().ok()),
            since_pollination: n(7).min(u32::MAX as u64) as u32,
            cannot_enter: small(8),
            flower_cooldown: small(9),
            pollination: small(10),
            crops: n(11).min(10) as u8,
            underwater: small(12),
            search: small(13),
            buzz: small(14),
            enter: false,
            rolling: false,
            angry_mob: v[15].as_u64().and_then(|v| v.try_into().ok()),
            pollinating: false,
        }
    }
}
/// The same saved mob payload as a free bee, plus BeehiveBlockEntity's
/// ticks in hive. Names, effects and breeding data survive transport too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Occupant {
    /// The bee's saved mob record, or null for a natural nest bee that has
    /// never left (a fresh bee), so unvisited nests stay small in memory
    /// and in the `beehives` save.
    pub data: serde_json::Value,
    pub nectar: bool,
    pub ticks: u32,
}
impl Occupant {
    pub fn from_mob(m: &Mob) -> Self {
        let mut data = super::nether::save_mob(m);
        data["identity"]["leash"] = serde_json::Value::Null;
        data["riding"] = serde_json::Value::Null;
        Self { data, nectar: m.bee.is_some_and(|s| s.nectar), ticks: 0 }
    }
    pub fn natural(ticks: u32) -> Self {
        Self { data: serde_json::Value::Null, nectar: false, ticks }
    }
    pub fn save(&self) -> serde_json::Value {
        serde_json::json!({"data":self.data,"nectar":self.nectar,"ticks":self.ticks})
    }
    pub fn load(v: &serde_json::Value) -> Option<Self> {
        if !v["data"].is_null() {
            let m = super::nether::load_mob(&v["data"])?;
            if m.kind != MobKind::Bee || !m.alive() {
                return None;
            }
        }
        Some(Self {
            data: v["data"].clone(),
            nectar: v["nectar"].as_bool()?,
            ticks: v["ticks"].as_u64()?.try_into().ok()?,
        })
    }
    pub(crate) fn mob(&self) -> Option<Mob> {
        if self.data.is_null() {
            return Some(Mob::new(MobKind::Bee, DVec3::ZERO, 0.));
        }
        super::nether::load_mob(&self.data)
    }
}
impl Entities {
    /// Authoritative entity/world transaction. Existing event handling remains
    /// unchanged; this also commits bee entry/crop actions and ticks occupants.
    pub fn update_world(
        &mut self,
        dt: f64,
        world: &mut World,
        ctx: &Ctx,
        difficulty: crate::simulation::difficulty::Difficulty,
    ) -> Vec<EntityEvent> {
        self.update_world_with_levels(dt, world, ctx, difficulty, std::iter::empty())
    }

    /// A shulker bullet can keep a target in any other open level, even
    /// though only a local target can guide its flight.
    pub fn update_world_with_levels<'a>(
        &mut self,
        dt: f64,
        world: &mut World,
        ctx: &Ctx,
        difficulty: crate::simulation::difficulty::Difficulty,
        others: impl Iterator<Item = (&'a Entities, &'a World)>,
    ) -> Vec<EntityEvent> {
        self.sculk_before(world);
        // v1.0 second gap round R13: merchants' due trade sets.
        self.fill_trades(world);
        self.tick_wardens(dt, world, ctx);
        self.tick_sniffers(dt, world, ctx);
        self.tick_creaking_hearts(dt, world, ctx, difficulty);
        self.hear_allay_notes(world);
        self.hear_jukeboxes(world);
        // R4: sitting cats keep the chests under them shut.
        world.set_sitting_cat_cells(self.sitting_cat_cells());
        self.tick_copper_golems(dt, world);
        self.finish_copper_statues(world);
        // v1.14 Track 5: zombified piglins out of Nether portals.
        self.emerge_from_portals(world, ctx, difficulty);
        world.tick_beehives(self, dt, ctx);
        // R13b: villagers draw their offers when Java's `getOffers` reads
        // them, from the world's sequences.
        self.lend_sequences(world);
        let mut events =
            self.update_with_targets(dt, world, ctx, difficulty, &mut Self::other_bullet_targets(world, others));
        self.return_sequences(world);
        // R14 (PRO-03): Soul Speed boots on mobs.
        self.tick_mob_soul_speed(world);
        // v0.15 Track D: Wind Charged, Weaving, Oozing and Infested.
        self.settle_effect_hooks(world, &mut events);
        self.mob_game_events(world);
        self.settle_sculk_deaths(world);
        self.flush_sculk_events(world);
        let mut i = 0;
        while i < self.mobs.len() {
            let m = &mut self.mobs[i];
            if m.bee.is_none() || m.no_ai() {
                i += 1;
                continue;
            }
            // R11d: `Bee.tick`: a bee with nectar that hasn't grown ten
            // crops drips one or two `FALLING_NECTAR` one tick in twenty,
            // within 0.3 across of it at half its height.
            if m.alive() && m.bee.is_some_and(|s| s.nectar && s.crops < 10) {
                let (pos, half) = (m.pos, m.shape().height * 0.5);
                for _ in 0..((dt * 20.0).round() as u32).max(1) {
                    if self.rng.next_f32() < 0.05 {
                        for _ in 0..self.rng.next_int(2) + 1 {
                            let x = pos.x - 0.3 + self.rng.next_f64() * 0.6;
                            let z = pos.z - 0.3 + self.rng.next_f64() * 0.6;
                            let at = DVec3::new(x, pos.y + half, z);
                            self.particles.push(crate::particles::Request::Nectar { pos: at });
                        }
                    }
                }
            }
            let m = &mut self.mobs[i];
            // R11d: `BeeGrowCropGoal.tick`'s roll (`mob::bee_goals`) grows
            // what bees grow one and two blocks below.
            let grow = std::mem::take(&mut m.bee_goals_mut().grow);
            if grow {
                for d in 1..=2 {
                    let p = self.mobs[i].pos.floor().as_ivec3() - IVec3::Y * d;
                    if world.bee_grow_crop(p) {
                        self.mobs[i].bee.as_mut().unwrap().crops += 1;
                    }
                }
            }
            let m = &mut self.mobs[i];
            let s = m.bee.as_mut().unwrap();
            if std::mem::take(&mut s.enter) && m.alive() {
                let at = m.bee.and_then(|s| s.hive).map(IVec3::from_array);
                let lead = m.leash.is_some();
                let pos = m.pos;
                let source = crate::world::vibration::EventSource::mob(m.uid);
                if let Some(p) = at
                    && world.bee_enter(p, Occupant::from_mob(m))
                {
                    // v1.0 Track 9: `BeehiveBlockEntity.addOccupant` posts
                    // `block_change` from the bee.
                    let hive = world.get_block(p);
                    world.emit_block_event(p, crate::world::vibration::GameEvent::BlockChange, source, hive);
                    self.mobs.swap_remove(i);
                    if lead {
                        self.scatter(crate::inventory::Stack::new(crate::item::Item::LEAD, 1), pos);
                    }
                    continue;
                }
            }
            i += 1;
        }
        events
    }
    /// `Bee.doHurtTarget` on a player after the app applied the sting:
    /// when it hurt, the bee has stung, stops being angry and plays
    /// `entity.bee.sting` (R11d).
    pub fn confirm_bee_sting(&mut self, uid: u32, hurt: bool) {
        if hurt && let Some(m) = self.mobs.iter_mut().find(|m| m.uid == uid && m.alive() && m.bee.is_some()) {
            m.bee_stung();
            if m.silent() {
                return;
            }
            let pos = m.pos;
            self.pending_sounds
                .push(EntityEvent::Sound { sound: super::MobSound::Event(crate::event_cues::Cue::BeeSting), pos });
        }
    }
    /// R11d: where `player` was at the last update (for the hive's
    /// `emptyAllLivingFromHive`).
    pub(crate) fn player_spot(&self, player: PlayerId) -> Option<DVec3> {
        self.player_spots.iter().find(|(id, _)| *id == player).map(|&(_, p)| p)
    }
    /// Tests: where `player` stands for the hive's release.
    #[cfg(test)]
    pub(crate) fn set_player_spot(&mut self, player: PlayerId, at: DVec3) {
        self.player_spots.retain(|(id, _)| *id != player);
        self.player_spots.push((player, at));
    }
    /// `BeehiveBlock.angerNearbyBees`: every bee in the hive's box grown 8
    /// across and 6 up and down without a target takes a random player of
    /// those in the box as its target (none in it: nothing happens); the
    /// anger follows (`updatePersistentAnger`, R11d). The box holds the
    /// players `getEntitiesOfClass(Player.class, box)` finds, spectators
    /// left out (`EntitySelector.NO_SPECTATORS`): `actor`, who acted, with
    /// its collision box now, and the others where the last update saw them
    /// (v1.1 Track 3).
    pub fn anger_bees(&mut self, p: IVec3, actor: PlayerId, actor_box: (DVec3, DVec3)) {
        self.anger_bees_around(p, Some((actor, actor_box)));
    }
    /// [`Entities::anger_bees`] with `actor` when a player acted, or none
    /// (an explosion: v1.2 Track 6, FOO-01b), when every player in the box
    /// is where the last update saw it.
    pub fn anger_bees_around(&mut self, p: IVec3, actor: Option<(PlayerId, (DVec3, DVec3))>) {
        let min = p.as_dvec3() - DVec3::new(8., 6., 8.);
        let max = (p + IVec3::ONE).as_dvec3() + DVec3::new(8., 6., 8.);
        let inside = |lo: DVec3, hi: DVec3| lo.cmplt(max).all() && hi.cmpgt(min).all();
        // `level.getEntitiesOfClass(Bee.class, box)`: nothing to do with no bees.
        let bees: Vec<usize> = (0..self.mobs.len())
            .filter(|&i| {
                let m = &self.mobs[i];
                let (lo, hi) = m.aabb();
                m.alive() && m.bee.is_some() && inside(lo, hi)
            })
            .collect();
        if bees.is_empty() {
            return;
        }
        let mut players: Vec<PlayerId> = Vec::new();
        if let Some((actor, (lo, hi))) = actor
            && inside(lo, hi)
        {
            players.push(actor);
        }
        let acted = actor.map(|(id, _)| id);
        players.extend(
            self.bee_box_players
                .iter()
                .filter(|&&(id, lo, hi)| Some(id) != acted && inside(lo, hi))
                .map(|&(id, _, _)| id),
        );
        if players.is_empty() {
            return;
        }
        for i in bees {
            if self.mobs[i].bee_target().is_none() {
                // `Util.getRandom(players, level.getRandom())`.
                let pick = players[self.rng.next_int(players.len() as u32) as usize];
                self.mobs[i].set_bee_target_player(pick);
            }
        }
    }
    /// Tests: the players' boxes as the last update saw them.
    #[cfg(test)]
    pub(crate) fn set_bee_box_players(&mut self, boxes: Vec<(PlayerId, DVec3, DVec3)>) {
        self.bee_box_players = boxes;
    }
}
/// Server AI counters advance independently of the movement goal.
pub(crate) fn upkeep(m: &mut Mob, dt: f32, rng: &mut Rng, _events: &mut Vec<EntityEvent>) {
    if dt <= 0. || !m.alive() || m.bee.is_none() {
        return;
    }
    let mut s = m.bee.unwrap_or_default();
    let ticks = (dt * 20.).round().max(1.) as u16;
    s.cannot_enter = s.cannot_enter.saturating_sub(ticks);
    s.flower_cooldown = s.flower_cooldown.saturating_sub(ticks);
    s.search = s.search.saturating_sub(ticks);
    s.anger = s.anger.saturating_sub(ticks);
    // R18: the bee's loops are sound instances (`BeeFlyingSoundInstance`,
    // `BeeAggressiveSoundInstance`); `buzz` is kept for saves.
    if m.in_water {
        s.underwater = s.underwater.saturating_add(ticks);
        // `Bee.customServerAiStep`: `hurtServer(drown, 1)` each tick past
        // 20 under water, which the hurt cooldown spaces (v1.0 gap Track 8d).
        if s.underwater > 20 {
            m.damage_from(1., crate::simulation::damage::Cause::DROWN, rng);
            // `hurtServer` stopped the pollinating on the live state.
            s.pollinating = m.bee.is_some_and(|b| b.pollinating);
        }
    } else {
        s.underwater = 0;
    }
    if s.stung {
        s.sting_ticks = s.sting_ticks.saturating_add(ticks);
        if s.sting_ticks.is_multiple_of(5)
            && rng.next_int(1200u32.saturating_sub(s.sting_ticks as u32).clamp(1, 1200)) == 0
        {
            m.damage(m.health, None, rng);
        }
    }
    if !s.nectar {
        s.since_pollination = s.since_pollination.saturating_add(ticks as u32);
    }
    m.bee = Some(s);
}
/// v1.2 Track 3 + v1.3 Track 2 (MOB-02b): `Bee` uses `FlyingMoveControl(20,
/// true)` and `LivingEntity.travelInAir` (it overrides neither `travel` nor
/// `getFlyingSpeed`): whole 50 ms Java ticks, with the move control's fresh
/// `zza` and `yya` (no 0.98: `LivingEntity.aiStep` runs `applyInput` before
/// `serverAiStep` sets them, as for the allay), and `FlyingMoveControl`'s
/// vertical input (`yd > 0 ? speed : -speed` whenever `|yd| > 1e-5 || horizontal > 1e-5`,
/// plus 20° pitch turn). `getFrictionInfluencedSpeed` is 0.02 in the air and
/// the move control's own speed (`MOVEMENT_SPEED` 0.3 times the modifier) on
/// the ground, where the drag is the block's friction times 0.91 across (0.98
/// up and down).
pub(crate) fn travel<W: MobWorld + ?Sized>(m: &mut Mob, dt: f64, world: &W, wish: Option<DVec3>, speed: f64) {
    m.move_ctl.time += dt;
    while m.move_ctl.time >= 0.05 - 1e-9 {
        m.move_ctl.time -= 0.05;
        bee_tick(m, world, wish, speed);
    }
}

fn bee_tick<W: MobWorld + ?Sized>(m: &mut Mob, world: &W, wish: Option<DVec3>, speed: f64) {
    let mut dm = m.vel * 0.05;
    let friction =
        if m.on_ground { crate::player::travel::friction(world.block(super::item::below_pos(m.pos))) } else { 1.0_f32 };
    if let Some(dir) = wish {
        let target = dir.z.atan2(dir.x) as f32;
        let turn = (target - m.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        m.yaw += turn.clamp(-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2);
        let forward = DVec3::new(m.yaw.cos() as f64, 0., m.yaw.sin() as f64);
        // `(float) (speedModifier × MOVEMENT_SPEED)` on the ground,
        // `FLYING_SPEED` in the air.
        let ratio = if m.on_ground { m.speed_ratio() } else { m.flying_ratio() };
        let cur = f64::from(((if m.on_ground { 0.3_f32 } else { 0.6_f32 }) as f64 * speed * ratio) as f32);
        let horizontal = dir.x.hypot(dir.z);
        let up = if dir.y.abs() > 1e-5 || horizontal > 1e-5 {
            let pitch = -dir.y.atan2(horizontal) as f32;
            m.move_ctl.pitch += (pitch - m.move_ctl.pitch).clamp(-20_f32.to_radians(), 20_f32.to_radians());
            if dir.y > 0.0 { cur } else { -cur }
        } else {
            0.0
        };
        let input = forward * cur + DVec3::Y * up;
        let accel = if m.on_ground {
            let s = cur as f32;
            f64::from(if f64::from(friction) > 0.6 {
                s * (0.21600002_f32 / (friction * friction * friction))
            } else {
                s
            })
        } else {
            f64::from(0.02_f32)
        };
        dm += input.normalize_or_zero() * input.length().min(1.) * accel;
    }
    let delta = dm;
    let shape = m.shape();
    let hit = {
        let context = Some(m.collision_context());
        crate::physics::move_box_with(world, &mut m.pos, &mut dm, delta, shape, context, &m.solid_entities)
    };
    m.on_ground = hit.on_ground;
    m.in_water = world.block(m.pos.floor().as_ivec3()).is_some_and(Block::holds_water);
    let across = f64::from(friction * 0.91_f32);
    m.vel = dm * DVec3::new(across, f64::from(0.98_f32), across) / 0.05;
}
