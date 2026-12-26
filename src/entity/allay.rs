//! Java 26.3 allay: one liked hand item, one inventory slot and bounded flying AI.
//! See docs/verification/2026-11-05-v0.15-allays.md for reference and gaps;
//! v1.12 Track 5 gave it Java 26.4's `AllayAi` brain ([`brain`];
//! docs/verification/2026-12-14-v1.12-track-5-mob-ai.md).
use super::{Ctx, Entities, EntityEvent, ItemEntity, Mob, MobKind, MobWorld, PlayerId, Rng};
use crate::particles::{Burst, Detail, Kind, Request};
use crate::session::events::Trigger;
use crate::{
    inventory::{Stack, stack_from_str, stack_to_string},
    physics,
    world::{World, block::Block},
};
use glam::{DVec3, IVec3};
use serde_json::{Value, json};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub liked: Option<Stack>,
    pub cargo: Option<Stack>,
    pub player: Option<PlayerId>,
    pub note: Option<IVec3>,
    pub note_ticks: u16,
    pub pickup_ticks: u16,
    pub duplication_ticks: u16,
    pub dancing: bool,
    pub jukebox: Option<IVec3>,
    pub ground_speed: Option<f64>,
    ticks: u64,
    remainder: f64,
    vibration: Option<(IVec3, u16)>,
    sensor: u8,
    wanted: Option<DVec3>,
    pub(super) deposit: Option<DVec3>,
    /// A running `GoAndGiveItemsToTarget`: its start tick and 20 more, then
    /// a tick to stop (0 when stopped).
    give_ticks: u8,
    /// v1.12 Track 5: the `AllayAi` brain; `IS_PANICKING` is saved.
    pub(crate) brain: brain::Brain,
}
impl State {
    pub fn save(&self) -> Value {
        json!({"liked":stack_to_string(self.liked),"cargo":stack_to_string(self.cargo),
            "player":self.player.map(|p|p.0),"note":self.note.map(|p|p.to_array()),
            "note_ticks":self.note_ticks,"pickup_ticks":self.pickup_ticks,
            "duplication_ticks":self.duplication_ticks,"dancing":self.dancing,
            "jukebox":self.jukebox.map(|p|p.to_array()),"ground_speed":self.ground_speed,"ticks":self.ticks,
            "remainder":self.remainder,"vibration":self.vibration.map(|(p,t)|(p.to_array(),t)),
            "give_ticks":self.give_ticks,"is_panicking":self.brain.panicking})
    }
    pub fn load(v: &Value) -> Self {
        let small = |key: &str, max: u64| v[key].as_u64().unwrap_or(0).min(max) as u16;
        let pos = |v: &Value| serde_json::from_value::<[i32; 3]>(v.clone()).ok().map(IVec3::from_array);
        Self {
            liked: v["liked"].as_str().and_then(stack_from_str).flatten().map(|s| Stack { count: 1, ..s }),
            cargo: v["cargo"].as_str().and_then(stack_from_str).flatten(),
            player: v["player"].as_u64().and_then(|p| p.try_into().ok()).map(PlayerId),
            note: pos(&v["note"]),
            note_ticks: small("note_ticks", 600),
            pickup_ticks: small("pickup_ticks", 60),
            duplication_ticks: small("duplication_ticks", 6000),
            dancing: v["dancing"] == true,
            jukebox: pos(&v["jukebox"]),
            ground_speed: v["ground_speed"].as_f64().filter(|x| x.is_finite() && (0.0..=16.0).contains(x)),
            ticks: v["ticks"].as_u64().unwrap_or(0),
            remainder: v["remainder"].as_f64().filter(|r| (0.0..0.05).contains(r)).unwrap_or(0.),
            vibration: pos(&v["vibration"][0]).zip(v["vibration"][1].as_u64().map(|t| t.min(17) as u16)),
            give_ticks: small("give_ticks", u64::from(GIVE_RUN)) as u8,
            brain: brain::Brain::load(v["is_panicking"] == true),
            ..Self::default()
        }
    }
    /// `Allay.wantsToPickUp`: `allayConsidersItemEqual` (same item and equal
    /// potion contents, every other component ignored) against the liked item,
    /// then `SimpleContainer.canAddItem` (empty slot, or same item and
    /// components below the stack maximum) for the single inventory slot.
    fn accepts(&self, stack: Stack) -> bool {
        self.liked.is_some_and(|s| considers_equal(s, stack))
            && self.cargo.is_none_or(|s| s.stacks_with(&stack) && s.count < s.max())
    }
    pub fn hear_note(&mut self, note: IVec3) {
        if self.note.is_none_or(|p| p == note) {
            self.note = Some(note);
            self.note_ticks = 600;
        }
    }
    /// `Allay.setJukeboxPlaying`, called by [`Entities::hear_jukeboxes`].
    pub fn set_jukebox_playing(&mut self, at: IVec3, playing: bool) {
        if playing && !self.dancing {
            self.jukebox = Some(at);
            self.dancing = true;
        } else if !playing && self.jukebox.is_none_or(|p| p == at) {
            self.jukebox = None;
            self.dancing = false;
        }
    }
}
/// `Allay.allayConsidersItemEqual`: `ItemStack.isSameItem` and no
/// mismatching `potion_contents`. Plain, splash and lingering-free potions are
/// distinct item IDs here; tipped arrows and lingering potions carry their
/// potion in `entity_data`.
pub fn considers_equal(a: Stack, b: Stack) -> bool {
    a.item == b.item
        && (!matches!(a.item, crate::item::Item::TIPPED_ARROW | crate::item::Item::LINGERING_POTION)
            || a.entity_data == b.entity_data)
}
/// `GoAndGiveItemsToTarget`'s 20-tick run: the start tick, 20 more and the
/// tick that stops it.
const GIVE_RUN: u8 = 22;
fn bucket(pos: DVec3) -> IVec3 {
    (pos / 8.).floor().as_ivec3()
}
impl Entities {
    /// `Allay.JukeboxListener`: `jukebox_play` within the event's 10-block
    /// notification radius of an allay's eye sets it dancing by that
    /// jukebox; `jukebox_stop_play` stops it. Each event is also offered to
    /// the vibration system ([`crate::world::jukebox::vibration_hook`]).
    pub(super) fn hear_jukeboxes(&mut self, world: &mut World) {
        use crate::world::jukebox::JukeboxEvent;
        for (p, event) in std::mem::take(&mut world.jukebox_events) {
            crate::world::jukebox::vibration_hook(world, p, event);
            let source = p.as_dvec3() + DVec3::splat(0.5);
            for m in &mut self.mobs {
                if !m.alive() {
                    continue;
                }
                let Some(s) = &mut m.allay else { continue };
                if (m.pos + DVec3::Y * 0.36).distance_squared(source) <= 100. {
                    s.set_jukebox_playing(p, event == JukeboxEvent::Play);
                }
            }
        }
    }

    pub(super) fn hear_allay_notes(&mut self, world: &mut World) {
        if world.allay_notes.is_empty() {
            return;
        }
        let mut notes = std::mem::take(&mut world.allay_notes);
        for m in &mut self.mobs {
            if !m.alive() || !world.is_entity_ticking(m.pos.floor().as_ivec3()) {
                continue;
            }
            let Some(s) = &mut m.allay else { continue };
            if s.vibration.is_some() {
                continue;
            }
            let eye = m.pos + DVec3::Y * 0.36;
            // VibrationSelector chooses the nearest eligible note this tick.
            let selected = notes
                .iter()
                .filter(|&&p| {
                    s.note.is_none_or(|liked| liked == p)
                        && eye.distance_squared(p.as_dvec3() + DVec3::splat(0.5)) <= 256.
                        && !occluded(world, p, eye)
                })
                .min_by(|a, b| {
                    eye.distance_squared(a.as_dvec3() + DVec3::splat(0.5))
                        .total_cmp(&eye.distance_squared(b.as_dvec3() + DVec3::splat(0.5)))
                });
            if let Some(&p) = selected {
                let source = p.as_dvec3() + DVec3::splat(0.5);
                let ticks = eye.distance(source).floor() as u16;
                s.vibration = Some((p, ticks + 1));
                // v1.14 Track 8: `VibrationParticleOption`, as a sculk
                // listener's ([`crate::world::vibration::VibrationData::signal`]).
                let detail = Detail::Target { to: eye, ticks };
                self.particles.push(Request::Burst(Burst::new(Kind::Vibration, source, 1).with(detail)));
            }
        }
        notes.clear();
        world.allay_notes = notes;
    }
    pub(super) fn tick_allays<W: MobWorld + ?Sized>(
        &mut self,
        dt: f64,
        world: &W,
        ctx: &Ctx,
        events: &mut Vec<EntityEvent>,
    ) {
        if !self.mobs.iter().any(|m| m.allay.is_some() && m.simulation_active && m.alive()) {
            return;
        }
        let mut buckets: rustc_hash::FxHashMap<IVec3, Vec<usize>> = Default::default();
        for (i, item) in self.items.iter().enumerate() {
            if world.loaded(item.pos.floor().as_ivec3()) {
                buckets.entry(bucket(item.pos)).or_default().push(i);
            }
        }
        // v1.12 Track 5: `NEAREST_LIVING_ENTITIES`' candidates (eyes).
        let living: Vec<(u32, DVec3)> =
            self.mobs.iter().filter(|m| m.alive()).map(|m| (m.uid, m.pos + DVec3::Y * m.eye_height())).collect();
        for m in &mut self.mobs {
            if !m.simulation_active || !m.alive() {
                continue;
            }
            let (uid, eye) = (m.uid, m.pos + DVec3::Y * 0.36);
            let silent = m.silent();
            let Some(s) = &mut m.allay else { continue };
            s.remainder += dt.max(0.);
            while s.remainder + 1e-9 >= 0.05 {
                s.remainder = (s.remainder - 0.05).max(0.);
                s.ticks = s.ticks.wrapping_add(1);
                if s.ticks.is_multiple_of(10) {
                    m.health = (m.health + 1.).min(20.);
                }
                s.duplication_ticks = s.duplication_ticks.saturating_sub(1);
                s.pickup_ticks = s.pickup_ticks.saturating_sub(1);
                s.note_ticks = s.note_ticks.saturating_sub(1);
                if s.note_ticks == 0
                    || s.note.is_some_and(|p| {
                        !world.block(p).is_some_and(crate::world::gadgets::is_note)
                            || p.as_dvec3().distance_squared(m.pos) > 1024. * 1024.
                    })
                {
                    s.note = None;
                }
                if let Some((p, left)) = &mut s.vibration {
                    *left = left.saturating_sub(1);
                    if *left == 0 {
                        let p = *p;
                        s.vibration = None;
                        s.hear_note(p);
                    }
                }
                // `Allay.tick`: a panicking allay stops dancing.
                if s.brain.panicking
                    || s.ticks.is_multiple_of(20)
                        && s.dancing
                        && s.jukebox.is_none_or(|p| {
                            // `shouldStopDancing`: out of range, or no longer a jukebox.
                            (p.as_dvec3() + DVec3::splat(0.5)).distance_squared(m.pos) >= 100.
                                || !world.block(p).is_some_and(crate::world::jukebox::is_jukebox)
                        })
                {
                    s.dancing = false;
                    s.jukebox = None;
                }
                s.deposit = s.note.map(|p| p.as_dvec3() + DVec3::new(0.5, 1.5, 0.5)).or_else(|| {
                    ctx.players
                        .iter()
                        .find(|p| {
                            Some(p.id) == s.player
                                && p.alive
                                && !p.spectator
                                && p.pos.distance_squared(m.pos) < 64. * 64.
                        })
                        .map(|p| p.eye())
                });
                if s.sensor == 0 {
                    s.sensor = 20;
                    s.wanted = None;
                    // v1.12 Track 5: `NearestItemSensor` asks only
                    // `wantsToPickUp` (a hand item, mob griefing, room and
                    // a matching item); the cooldown gates the walk and the
                    // pickup instead, and neither panic nor dancing stops it.
                    if self.villager_griefing {
                        let center = bucket(m.pos);
                        let mut best = 32. * 32.;
                        for x in -4..=4 {
                            for y in -3..=3 {
                                for z in -4..=4 {
                                    if let Some(items) = buckets.get(&(center + IVec3::new(x, y, z))) {
                                        for &i in items {
                                            let item = &self.items[i];
                                            let d = m.pos.distance_squared(item.pos);
                                            if item.stack.count > 0
                                                && (item.pos.y - m.pos.y).abs() <= 16.6
                                                && d < best
                                                && s.accepts(item.stack)
                                                && super::mob::line_of_sight(world, m.pos + DVec3::Y * 0.36, item.pos)
                                            {
                                                best = d;
                                                s.wanted = Some(item.pos);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                // `NearestLivingEntitySensor`: the nearest living entity in
                // its 16-block box the allay can see, for
                // `SetEntityLookTargetSometimes`.
                if s.sensor == 20 {
                    let near = |p: DVec3| (p - m.pos).abs().cmple(DVec3::splat(16.)).all();
                    let mut seen: Vec<(f64, brain::Track, DVec3)> = ctx
                        .players
                        .iter()
                        .filter(|p| p.alive && !p.spectator && near(p.pos))
                        .map(|p| (p.pos.distance_squared(m.pos), brain::Track::Player(p.id, true), p.eye()))
                        .chain(
                            living
                                .iter()
                                .filter(|&&(u, e)| u != uid && near(e))
                                .map(|&(_, e)| (e.distance_squared(eye), brain::Track::Point(e), e)),
                        )
                        .collect();
                    seen.sort_by(|a, b| a.0.total_cmp(&b.0));
                    s.brain.living =
                        seen.into_iter().find(|&(_, _, e)| super::mob::line_of_sight(world, eye, e)).map(|(_, t, _)| t);
                }
                s.sensor = s.sensor.saturating_sub(1);
                // `Mob.aiStep`'s pickup (`canPickUpLoot`: no pickup
                // cooldown and a hand item; v1.12 Track 5: panic and
                // dancing don't stop it).
                if self.villager_griefing && s.pickup_ticks == 0 {
                    let center = bucket(m.pos);
                    let (lo, hi) = MobKind::Allay.shape().aabb(m.pos);
                    for x in -1..=1 {
                        for y in -1..=1 {
                            for z in -1..=1 {
                                if let Some(items) = buckets.get(&(center + IVec3::new(x, y, z))) {
                                    for &i in items {
                                        let item = &mut self.items[i];
                                        let (a, b) = item.aabb();
                                        if item.stack.count == 0
                                            || item.pickup_delay > 0.
                                            || !s.accepts(item.stack)
                                            || !a.cmplt(hi + DVec3::ONE).all()
                                            || !b.cmpgt(lo - DVec3::ONE).all()
                                        {
                                            continue;
                                        }
                                        let n = item.stack.count.min(item.stack.max() - s.cargo.map_or(0, |s| s.count));
                                        let count = s.cargo.map_or(0, |s| s.count) + n;
                                        s.cargo = Some(Stack { count, ..item.stack });
                                        item.stack.count -= n;
                                        s.wanted = None;
                                        s.sensor = 0;
                                    }
                                }
                            }
                        }
                    }
                }
                // `GoAndGiveItemsToTarget` (v1.12 Track 5: neither panic nor
                // dancing stops it): it starts with items and a deposit
                // target, runs its start tick and 20 more, and each tick
                // within 3 blocks of the target (from the eyes) throws one
                // item and sets the 60-tick pickup cooldown.
                let can_give = s.cargo.is_some() && s.deposit.is_some();
                if s.give_ticks == 0 && can_give {
                    s.give_ticks = GIVE_RUN;
                    s.brain.give_started = true;
                }
                if s.give_ticks == 1 || s.give_ticks > 0 && !can_give {
                    s.give_ticks = 0;
                } else if s.give_ticks > 0
                    && let (Some(cargo), Some(target)) = (s.cargo, s.deposit)
                {
                    s.give_ticks -= 1;
                    if target.distance_squared(eye) < 9. {
                        // `BehaviorUtils.throwItem` toward the target plus a
                        // block, from the hand (eyes less 0.2), aimed from
                        // the feet.
                        let pos = m.pos + DVec3::Y * 0.16;
                        let vel = (target + DVec3::Y - m.pos).normalize_or_zero() * DVec3::new(0.2, 0.3, 0.2) * 20.;
                        let given = Stack { count: 1, ..cargo };
                        let mut item = ItemEntity::new(given, pos, vel, 0.5, &mut self.rng);
                        item.thrower = Some(super::trident::Owner::Mob(m.uid));
                        self.items.push(item);
                        // `ALLAY_DROP_ITEM_ON_BLOCK` at the block below the
                        // target.
                        let liked = ctx.players.iter().find(|p| {
                            Some(p.id) == s.player
                                && p.alive
                                && !p.spectator
                                && p.pos.distance_squared(m.pos) < 64. * 64.
                        });
                        if let Some(p) = liked {
                            let cell = target.floor().as_ivec3() - IVec3::Y;
                            let mut fact = Trigger::AllayDropItemOnBlock.item(given);
                            fact.at = world.block(cell).map(|b| (cell, b));
                            self.reports.to(p.id, fact);
                        }
                        s.cargo = (cargo.count > 1).then_some(Stack { count: cargo.count.saturating_sub(1), ..cargo });
                        s.pickup_ticks = 60;
                        if s.ticks.is_multiple_of(7) && self.rng.chance(0.9) && !silent {
                            events.push(EntityEvent::Sound { sound: super::MobSound::Allay(Sound::Throw), pos: m.pos });
                        }
                    }
                }
            }
        }
        self.items.retain(|i| i.stack.count > 0);
    }
    pub(super) fn allay_equipment_drops(&mut self, kind: MobKind, pos: DVec3) {
        if kind != MobKind::Allay {
            return;
        }
        let Some(s) = self
            .mobs
            .iter_mut()
            .find(|m| m.kind == kind && !m.alive() && m.pos.distance_squared(pos) < 0.01)
            .and_then(|m| m.allay.as_mut())
        else {
            return;
        };
        let drops =
            [s.cargo.take(), s.liked.take().filter(|s| !s.enchants.has(crate::enchant::Enchantment::VanishingCurse))];
        for stack in drops.into_iter().flatten() {
            self.items.push(ItemEntity::new(stack, pos, DVec3::ZERO, 0.5, &mut self.rng));
        }
    }
    pub fn allay_sound(&mut self, pos: DVec3, sound: Sound) {
        self.pending_sounds.push(EntityEvent::Sound { sound: super::MobSound::Allay(sound), pos });
    }
    pub fn duplicate_allay(&mut self, index: usize) -> bool {
        let Some(m) = self.mobs.get_mut(index).filter(|m| m.alive()) else { return false };
        let Some(s) = &mut m.allay else { return false };
        if !s.dancing || s.duplication_ticks > 0 {
            return false;
        }
        s.duplication_ticks = 6000;
        let pos = m.pos;
        self.spawn(MobKind::Allay, pos);
        self.mobs.last_mut().unwrap().allay.as_mut().unwrap().duplication_ticks = 6000;
        if !self.mobs[index].silent() {
            self.allay_sound(pos, Sound::Duplicate);
        }
        let shape = MobKind::Allay.shape();
        self.particles.push(crate::particles::about_body(crate::particles::Kind::Heart, pos, shape, 3, 0.5));
        true
    }
}
impl Mob {
    /// v1.12 Track 5: the allay's movement each tick is its `AllayAi`
    /// brain's ([`brain`]); the hurt path's panic memory counts down here.
    pub(super) fn allay_steer<W: MobWorld + ?Sized>(
        &mut self,
        dt: f32,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
    ) -> (Option<DVec3>, f64) {
        self.ai_timer -= dt;
        self.allay_brain(world, ctx, rng)
    }
}
/// FlyingMoveControl(20,true), travelFlying: both attributes are .1;
/// no gravity/fall damage, 90 degree yaw limit, 20 degree pitch limit.
/// v1.1 Track 4: the input is the move control's fresh `zza`/`yya`, with no
/// 0.98: `LivingEntity.aiStep` runs `applyInput` (its 0.98) before
/// `serverAiStep` sets them, so Java's allay never loses it.
pub(super) fn travel<W: MobWorld + ?Sized>(m: &mut Mob, dt: f64, world: &W, wish: Option<DVec3>, modifier: f64) {
    let mut dm = m.vel * 0.05;
    let mut input = DVec3::ZERO;
    let attribute = if m.on_ground {
        m.allay.as_ref().and_then(|s| s.ground_speed).unwrap_or(f64::from(0.1_f32))
    } else {
        f64::from(0.1_f32)
    };
    let ratio = if m.on_ground { m.speed_ratio() } else { m.flying_ratio() };
    let speed = attribute * m.effects.speed_factor() * modifier * ratio;
    if let Some(dir) = wish {
        let yaw = dir.z.atan2(dir.x) as f32;
        let turn = (yaw - m.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        m.yaw += turn.clamp(-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2);
        let horizontal = dir.x.hypot(dir.z);
        // `FlyingMoveControl`: pitch and `yya = yd > 0 ? speed : -speed`
        // whenever `|yd| > 1e-5 || horizontal > 1e-5`.
        let up = if dir.y.abs() > 1e-5 || horizontal > 1e-5 {
            let pitch = -dir.y.atan2(horizontal) as f32;
            m.move_ctl.pitch += (pitch - m.move_ctl.pitch).clamp(-20_f32.to_radians(), 20_f32.to_radians());
            if dir.y > 0.0 { 1.0 } else { -1.0 }
        } else {
            0.0
        };
        input = DVec3::new(m.yaw.cos() as f64, up, m.yaw.sin() as f64) * speed;
    }
    let water = physics::touches_block(world, m.pos, m.shape(), Block::holds_water);
    let lava = physics::touches_block(world, m.pos, m.shape(), Block::is_lava);
    dm += input.normalize_or_zero() * input.length().min(1.) * if water || lava { 0.02 } else { speed };
    let delta = dm * (dt / 0.05);
    let shape = m.shape();
    let hit = {
        let context = Some(m.collision_context());
        physics::move_box_with(world, &mut m.pos, &mut dm, delta, shape, context, &m.solid_entities)
    };
    m.on_ground = hit.on_ground;
    m.blocked = hit.horizontal;
    m.in_water = water;
    m.vel =
        dm * if water {
            0.8
        } else if lava {
            0.5
        } else {
            0.91
        } * 20.;
}
/// VibrationSystem.Listener: six rays between cell centers, each offset
/// 1e-5 toward one face. Block tags, rather than collision shapes, occlude.
fn occluded<W: MobWorld + ?Sized>(world: &W, p: IVec3, to: DVec3) -> bool {
    let to = to.floor() + DVec3::splat(0.5);
    [DVec3::X, DVec3::NEG_X, DVec3::Y, DVec3::NEG_Y, DVec3::Z, DVec3::NEG_Z]
        .into_iter()
        .all(|side| wool_in_line(world, p.as_dvec3() + DVec3::splat(0.5) + side * f64::from(1e-5_f32), to))
}
fn wool_in_line<W: MobWorld + ?Sized>(world: &W, from: DVec3, to: DVec3) -> bool {
    let delta = to - from;
    let step = IVec3::from_array(delta.to_array().map(|v| {
        if v > 0. {
            1
        } else if v < 0. {
            -1
        } else {
            0
        }
    }));
    let inv = DVec3::from_array(delta.to_array().map(|v| if v == 0. { f64::INFINITY } else { 1. / v.abs() }));
    let mut cell = from.floor().as_ivec3();
    let end = to.floor().as_ivec3();
    let mut next = DVec3::ZERO;
    for axis in 0..3 {
        next[axis] =
            if step[axis] > 0 { f64::from(cell[axis] + 1) - from[axis] } else { from[axis] - f64::from(cell[axis]) }
                * inv[axis];
    }
    // A listener is at most 16 blocks away: even diagonal voxel traversal
    // visits fewer than 96 cells. Keep the event hot path explicitly bounded.
    for _ in 0..96 {
        if world.block(cell).is_some_and(|b| b.wool_color().is_some()) {
            return true;
        }
        if cell == end {
            return false;
        }
        let axis = if next.x < next.y && next.x < next.z {
            0
        } else if next.y < next.z {
            1
        } else {
            2
        };
        cell[axis] += step[axis];
        next[axis] += inv[axis];
    }
    false
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Sound {
    Give,
    Take,
    Throw,
    Duplicate,
}
mod brain;
#[cfg(test)]
mod tests;
