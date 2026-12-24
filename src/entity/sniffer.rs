//! Java 26.3 ancient-seed digging. The bounded activity scheduler uses shared
//! ground navigation and animal interaction adapters; see the verification record.
use super::{Ctx, Entities, EntityEvent, Mob, MobKind, MobSound, MobWorld, Rng};
use crate::{
    inventory::Stack,
    item::Item,
    world::{World, block::Block, terrain::Dimension},
};
use glam::{DVec3, IVec3};
use serde_json::{Value, json};
pub const IDLE: u8 = 0;
pub const HAPPY: u8 = 1;
pub const SCENTING: u8 = 2;
pub const SNIFFING: u8 = 3;
pub const SEARCHING: u8 = 4;
pub const DIGGING: u8 = 5;
pub const RISING: u8 = 6;
/// Sniffer and sniffer egg sound events (`entity.sniffer.*`, `block.sniffer_egg.*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    Scenting,
    Sniffing,
    Searching,
    Digging,
    DiggingStop,
    DropSeed,
    Happy,
    EggCrack,
    EggHatch,
    EggPlop,
}
impl Cue {
    pub const ALL: [Cue; 10] = [
        Cue::Scenting,
        Cue::Sniffing,
        Cue::Searching,
        Cue::Digging,
        Cue::DiggingStop,
        Cue::DropSeed,
        Cue::Happy,
        Cue::EggCrack,
        Cue::EggHatch,
        Cue::EggPlop,
    ];
}
/// R11d: the `SnifferAi` behaviour running besides the idle `RunOne`'s
/// scent and sniff (which `mob::brain_walk` starts).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Behaviour {
    #[default]
    None,
    /// `Searching` (600 ticks): walking to the sniffed spot.
    Searching,
    /// `Digging(160, 180)`.
    Digging,
    /// `FinishedDigging(40)`.
    Finished,
    /// `FeelingHappy(40, 100)`.
    Happy,
}
#[derive(Clone, Debug)]
pub struct State {
    /// `Sniffer.State` (`DATA_STATE`).
    pub pose: u8,
    /// Ticks since the pose changed (the animation clock) and the running
    /// scent or sniff's length.
    pub elapsed: u16,
    pub duration: u16,
    /// `SNIFF_COOLDOWN`'s remaining ticks (saved, as Java's brain saves it).
    pub cooldown: u16,
    /// `SNIFFER_SNIFFING_TARGET`.
    pub target: Option<IVec3>,
    /// `SNIFFER_EXPLORED_POSITIONS` (saved).
    pub explored: Vec<(Dimension, IVec3)>,
    /// The gift of this dig has dropped (`DATA_DROP_SEED_AT_TICK` passed).
    pub dropped: bool,
    /// R11d: `SNIFFER_DIGGING` and `SNIFFER_HAPPY` (not saved, as in Java).
    pub digging: bool,
    pub happy: bool,
    /// R11d: the running behaviour and the ticks before it times out.
    pub(crate) behaviour: Behaviour,
    pub(crate) left: u16,
    carry: f64,
    /// The cue `Sniffer.transitionTo` plays for the state just entered.
    entered: Option<Cue>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            pose: IDLE,
            elapsed: 0,
            duration: 100,
            cooldown: 0,
            target: None,
            explored: Vec::new(),
            dropped: false,
            digging: false,
            happy: false,
            behaviour: Behaviour::None,
            left: 0,
            carry: 0.0,
            entered: None,
        }
    }
}
fn pos(v: &Value) -> Option<IVec3> {
    Some(IVec3::new(
        i32::try_from(v[0].as_i64()?).ok()?,
        i32::try_from(v[1].as_i64()?).ok()?,
        i32::try_from(v[2].as_i64()?).ok()?,
    ))
}
impl State {
    pub fn save(&self) -> Value {
        json!({"pose":self.pose,"elapsed":self.elapsed,"duration":self.duration,"cooldown":self.cooldown,
            "target":self.target.map(|p|p.to_array()),"explored":self.explored.iter().map(|(d,p)|json!([d.builtin_code().map_or_else(|| Value::from(d.name()), Value::from),p.to_array()])).collect::<Vec<_>>(),"dropped":self.dropped})
    }
    /// R11d: Java saves only the brain's `SNIFF_COOLDOWN` and
    /// `SNIFFER_EXPLORED_POSITIONS`; the state (`DATA_STATE`), the sniffing
    /// target and the digging are not saved, so a loaded sniffer starts
    /// idle. The other fields are still written for older builds.
    pub fn load(&mut self, v: &Value) {
        self.cooldown = v["cooldown"].as_u64().unwrap_or(0).min(9600) as u16;
        self.explored = v["explored"]
            .as_array()
            .into_iter()
            .flatten()
            .take(21)
            .filter_map(|v| {
                let d = match v[0].as_str() {
                    Some(id) => crate::world::custom_dimension::saved_reference(id)?,
                    None => *Dimension::BUILTINS.get(usize::try_from(v[0].as_u64()?).ok()?)?,
                };
                Some((d, pos(&v[1])?))
            })
            .collect();
    }
    /// `Sniffer.transitionTo`: the state and its cue.
    fn switch(&mut self, pose: u8, duration: u16) {
        self.entered = match pose {
            SCENTING => Some(Cue::Scenting),
            SNIFFING => Some(Cue::Sniffing),
            RISING => Some(Cue::DiggingStop),
            HAPPY => Some(Cue::Happy),
            _ => None,
        };
        // `onDiggingStart`: the gift drops 120 ticks on.
        if pose == DIGGING {
            self.dropped = false;
        }
        self.pose = pose;
        self.elapsed = 0;
        self.duration = duration;
    }
    /// v1.0 gap Track 2e: the idle `RunOne` starts `Scenting` or
    /// `Sniffing` (`transitionTo`) for `duration` ticks.
    pub(crate) fn start(&mut self, pose: u8, duration: u16) {
        self.switch(pose, duration);
    }

    /// A scent or sniff stopped before its time (`transitionTo(IDLING)`).
    pub(crate) fn stop_early(&mut self) {
        self.switch(IDLE, 100);
    }

    /// `SnifferAi.resetSniffing`: no digging, no sniffing target, idle.
    fn reset(&mut self) {
        self.digging = false;
        self.target = None;
        self.switch(IDLE, 100);
    }

    /// Tests: a `Digging` behaviour of `duration` ticks at the start of its
    /// dig.
    #[cfg(test)]
    pub(crate) fn start_dig(&mut self, duration: u16) {
        self.digging = true;
        self.behaviour = Behaviour::Digging;
        self.left = duration;
        self.switch(DIGGING, duration);
    }

    pub(super) fn look(&self) -> Value {
        json!({"pose":self.pose,"elapsed":self.elapsed})
    }
    pub(super) fn apply_look(&mut self, v: &Value) {
        self.pose = v["pose"].as_u64().unwrap_or(0).min(6) as u8;
        self.elapsed = v["elapsed"].as_u64().unwrap_or(0).min(600) as u16;
    }
}
/// Expanded `sniffer_diggable_block`: dirt, mud, moss_blocks, grass and podzol.
pub fn diggable(b: Block) -> bool {
    if let Some(v) = crate::datapack::game_tags::block(crate::datapack::game_tags::BlockTag::SnifferDiggableBlock, b) {
        return v;
    }
    use crate::world::overworld_blocks as o;
    matches!(
        crate::world::turned_blocks::plain(b),
        Block::DIRT
            | Block::GRASS
            | Block::SNOWY_GRASS
            | o::COARSE_DIRT
            | o::ROOTED_DIRT
            | o::PODZOL
            | o::MUD
            | o::MUDDY_MANGROVE_ROOTS
            | o::MOSS_BLOCK
            | o::PALE_MOSS_BLOCK
    )
}
/// `Sniffer.canDig(pos)` short of its path: the dig tag, and not
/// explored in this dimension.
fn valid(w: &World, s: &State, p: IVec3, d: Dimension) -> bool {
    w.get_block(p).is_some_and(diggable) && !s.explored.contains(&(d, p))
}
/// `Sniffer.getHeadBlock`: 2.25 blocks ahead (`getForward`), 0.2 up.
pub(crate) fn head_block(m: &Mob) -> IVec3 {
    let ahead = m.pos + DVec3::new(f64::from(m.yaw.cos()), 0.0, f64::from(m.yaw.sin())) * 2.25;
    DVec3::new(ahead.x, m.pos.y + f64::from(0.2_f32), ahead.z).floor().as_ivec3()
}
/// `Sniffer.isTempted`: a player within 10 blocks holding its food (the
/// `FOOD_TEMPTATIONS` sensor).
fn tempted(m: &Mob, ctx: &Ctx) -> bool {
    ctx.players.iter().any(|p| {
        p.alive && !p.spectator && p.pos.distance_squared(m.pos) < 100.0 && p.holds(|i| m.kind.breeding_food(i))
    })
}
/// `Sniffer.canSniff`: not tempted, panicking, in water or in love, on the
/// ground, not riding and not leashed.
pub(super) fn can_sniff(m: &Mob, ctx: &Ctx) -> bool {
    !tempted(m, ctx)
        && m.ai != super::mob::Ai::Panic
        && !m.in_water
        && m.animal.as_ref().is_none_or(|a| a.love <= 0.0)
        && m.on_ground
        && m.riding.is_none()
        && m.leash.is_none()
}
/// `Sniffer.canDig()`: not panicking, tempted, a baby or in water, on the
/// ground and not riding, with the block below its head diggable,
/// unexplored and reachable (`createPath(pos, 1).canReach()`).
fn can_dig(w: &World, m: &Mob, s: &State, ctx: &Ctx, d: Dimension) -> bool {
    if m.ai == super::mob::Ai::Panic || tempted(m, ctx) || m.baby || m.in_water || !m.on_ground || m.riding.is_some() {
        return false;
    }
    let p = head_block(m) - IVec3::Y;
    valid(w, s, p, d) && reachable(w, m, p)
}
/// `createPath(pos, 1).canReach()`.
fn reachable(w: &World, m: &Mob, p: IVec3) -> bool {
    let start = super::path::Start { pos: m.pos, on_ground: m.on_ground, in_water: m.in_water };
    super::path::find_path(w, &m.caps(false), start, &[p], 1).is_some_and(|path| path.reached)
}
/// Per-tick effects of the current state (R18: `SnifferSoundInstance` is a
/// sound instance, [`Mob::sniffer_digging_sound`]); `playSearchingSound`
/// adds `SNIFFER_SEARCHING` every 20 ticks; `emitDiggingParticles` sprays 30 particles of the block below
/// the head a tick between 1.7 s and 6 s of the dig (R11d: at Java's spot,
/// 0.65 below the head block's centre), with its hit sound every 10 ticks.
fn effects(w: &mut World, s: &State, head: IVec3, pos: DVec3, sounds: &mut Vec<EntityEvent>) {
    let mut cue = |sound| sounds.push(EntityEvent::Sound { sound, pos });
    if s.pose == SEARCHING && s.elapsed % 20 == 11 {
        cue(MobSound::Sniffer(Cue::Searching));
    }
    if s.pose != DIGGING || !(35..120).contains(&s.elapsed) {
        return;
    }
    let Some(block) = w.get_block(head - IVec3::Y).filter(|&b| b != Block::AIR) else { return };
    let at = head.as_dvec3() + DVec3::new(0.5, 0.5 - f64::from(0.65_f32), 0.5);
    w.particles.push(crate::particles::Request::Terrain { pos: at, block, count: 30 });
    if s.elapsed.is_multiple_of(10) {
        cue(MobSound::SnifferDigHit(block));
    }
}
impl Mob {
    /// R18: `SnifferSoundInstance`: `Some` while it plays on (searching or
    /// digging, `canPlayDiggingSound`), `Some(true)` on the dig's first tick
    /// (`onDiggingStart`'s entity event 63 begins it; it plays once).
    pub fn sniffer_digging_sound(&self) -> Option<bool> {
        let s = self.sniffer.as_ref()?;
        matches!(s.pose, SEARCHING | DIGGING).then_some(s.pose == DIGGING && s.elapsed <= 1)
    }

    /// R11d: the sniffer's movement is its brain's: the core
    /// `MoveToTargetSink` walks `WALK_TARGET` (the search's spot included);
    /// nothing else moves it while it scents, sniffs, digs or rises.
    pub(super) fn sniffer_steer<W: MobWorld + ?Sized>(
        &mut self,
        _dt: f32,
        _w: &W,
        _c: &Ctx,
        _r: &mut Rng,
    ) -> Option<(Option<DVec3>, f64)> {
        let s = self.sniffer.as_ref()?;
        if matches!(s.pose, DIGGING | RISING) && s.behaviour != Behaviour::None {
            self.stop_navigation();
            return Some((None, 0.0));
        }
        None
    }
}
impl Entities {
    /// Called from the same authoritative update_world transaction as bees and golems.
    ///
    /// R11d: `SnifferAi`'s activities as Java's brain runs them, a tick at a
    /// time: `DIG` (no walk target, `SNIFFER_DIGGING`), else `SNIFF` (a
    /// sniffing target and a walk target), else `IDLE` (no digging); each
    /// starts its behaviours (`Digging`, `FinishedDigging`; `Searching`;
    /// `FeelingHappy`, with the idle `RunOne` in `mob::brain_walk`), and the
    /// running ones tick or stop. `AnimalPanic`, `AnimalMakeLove` and
    /// `FollowTemptation` reset the sniffing as they start.
    pub fn tick_sniffers(&mut self, dt: f64, w: &mut World, ctx: &Ctx) {
        self.hatch_dried_ghasts(w);
        for (p, hatched) in std::mem::take(&mut w.sniffer_egg_events) {
            let pos = p.as_dvec3() + DVec3::splat(0.5);
            let cue = if hatched { Cue::EggHatch } else { Cue::EggCrack };
            self.pending_sounds.push(EntityEvent::Sound { sound: MobSound::Sniffer(cue), pos });
            if hatched {
                self.spawn(MobKind::Sniffer, pos);
                let m = self.mobs.last_mut().unwrap();
                m.age = -48000;
                m.baby = true;
            }
        }
        let d = ctx.dimension;
        for i in 0..self.mobs.len() {
            if self.mobs[i].sniffer.is_none()
                || !self.mobs[i].alive()
                || self.mobs[i].no_ai()
                || !w.entity_ticking(self.mobs[i].pos.floor().as_ivec3())
            {
                continue;
            }
            let start = self.pending_sounds.len();
            let mut s = self.mobs[i].sniffer.take().unwrap();
            s.carry += dt.clamp(0.0, 0.25) * 20.;
            let ticks = s.carry.floor() as u16;
            s.carry -= ticks as f64;
            for _ in 0..ticks {
                let m = &mut self.mobs[i];
                if let Some(cue) = s.entered.take() {
                    self.pending_sounds.push(EntityEvent::Sound { sound: MobSound::Sniffer(cue), pos: m.pos });
                }
                s.cooldown = s.cooldown.saturating_sub(1);
                s.elapsed = s.elapsed.saturating_add(1);
                let head = head_block(m);
                effects(w, &s, head, m.pos, &mut self.pending_sounds);
                // `dropSeed`: the gift at the head block, 120 ticks into the
                // dig (`DATA_DROP_SEED_AT_TICK`).
                if s.pose == DIGGING && s.elapsed == 120 && !s.dropped {
                    s.dropped = true;
                    // v1.8 Track 1: a pack's `gameplay/sniffer_digging`
                    // (`dropFromGiftLootTable`: the sniffer at its position).
                    let at = m.pos;
                    let id = "minecraft:gameplay/sniffer_digging";
                    let stacks = match self.pack_entity_table_in(id, Some(i), at, None, Some(&mut *w)) {
                        Some(stacks) => stacks,
                        None => {
                            use crate::world::loot::Random;
                            let rng = w.loot_sequences.get(w.generator.seed, id);
                            let item = if rng.bounded(2) == 0 { Item::TORCHFLOWER_SEEDS } else { Item::PITCHER_POD };
                            vec![Stack::new(item, 1)]
                        }
                    };
                    // Gift loot is independent of doMobLoot (LivingEntity.dropFromGiftLootTable).
                    // `new ItemEntity(level, head.x, head.y, head.z, ..)`: the
                    // block's corner, with the item's own toss.
                    for stack in stacks {
                        self.items.push(super::ItemEntity::new(
                            stack,
                            head.as_dvec3(),
                            DVec3::ZERO,
                            0.5,
                            &mut self.rng,
                        ));
                    }
                    let sound = MobSound::Sniffer(Cue::DropSeed);
                    self.pending_sounds.push(EntityEvent::Sound { sound, pos: at });
                }
                let m = &mut self.mobs[i];
                // v1.0 Track 9: `Sniffer.emitDiggingParticles` posts
                // `entity_action` at its head block every tenth tick of a dig.
                if s.pose == DIGGING && s.elapsed.is_multiple_of(10) {
                    let source = super::warden::mob_source(m);
                    w.emit_block_event(head, crate::world::vibration::GameEvent::EntityAction, source, None);
                }
                let panicking = m.ai == super::mob::Ai::Panic;
                // `resetSniffing` as `AnimalPanic`, `AnimalMakeLove` or
                // `FollowTemptation` starts (they run as long as their cause).
                let love = m.animal.as_ref().is_some_and(|a| a.partner.is_some());
                if (panicking || love || tempted(m, ctx) && m.goals.tempt_player.is_some())
                    && (s.digging || s.target.is_some())
                {
                    s.reset();
                }
                let walk = m.walking.walk;
                // `updateActivity`: `DIG`, `SNIFF`, else `IDLE`.
                let dig = !panicking && walk.is_none() && s.digging;
                let sniff = !panicking && s.target.is_some() && walk.is_some();
                // Start what the active activity may start (`updateActivity`
                // ran at the end of the last tick).
                if s.behaviour == Behaviour::None {
                    if dig && s.cooldown == 0 && can_sniff(m, ctx) {
                        // `Digging(160, 180)`.
                        s.behaviour = Behaviour::Digging;
                        s.left = 160 + self.rng.next_int(21) as u16;
                        s.switch(DIGGING, s.left);
                    } else if dig && s.cooldown > 0 {
                        // `FinishedDigging(40)`.
                        s.behaviour = Behaviour::Finished;
                        s.left = 40;
                        s.switch(RISING, 40);
                    } else if sniff && !dig && can_sniff(m, ctx) {
                        // `Searching` (600).
                        s.behaviour = Behaviour::Searching;
                        s.left = 600;
                        s.switch(SEARCHING, 600);
                    } else if !dig && !sniff && !s.digging && s.happy && !matches!(s.pose, SCENTING | SNIFFING) {
                        // `FeelingHappy(40, 100)`.
                        s.behaviour = Behaviour::Happy;
                        s.left = 40 + self.rng.next_int(61) as u16;
                        s.switch(HAPPY, s.left);
                    }
                } else {
                    // `tickOrStop`: time out, or `canStillUse`.
                    s.left = s.left.saturating_sub(1);
                    let timed_out = s.left == 0;
                    match s.behaviour {
                        Behaviour::Searching => {
                            let ok = can_sniff(m, ctx);
                            if !ok {
                                s.switch(IDLE, 100);
                            }
                            let on = walk
                                .and_then(|w| match w.to {
                                    super::mob::brain_walk::WalkTo::Point(p) => Some(p.floor().as_ivec3()),
                                    _ => None,
                                })
                                .is_some_and(|c| Some(c) == s.target);
                            if !ok || !on || timed_out {
                                // `Searching.stop`: dig if it can here.
                                if can_dig(w, m, &s, ctx, d) && can_sniff(m, ctx) {
                                    s.digging = true;
                                }
                                m.set_walk(None);
                                m.stop_navigation();
                                s.target = None;
                                s.behaviour = Behaviour::None;
                            }
                        }
                        Behaviour::Digging => {
                            let love = m.animal.as_ref().is_some_and(|a| a.love > 0.0);
                            if timed_out {
                                s.cooldown = 9600;
                                s.behaviour = Behaviour::None;
                            } else if !s.digging || !can_dig(w, m, &s, ctx, d) || love {
                                s.reset();
                                s.behaviour = Behaviour::None;
                            }
                        }
                        Behaviour::Finished => {
                            if timed_out || !s.digging {
                                // `onDiggingComplete`: the block under its feet
                                // (`getOnPos`) joins the explored, newest first.
                                s.switch(IDLE, 100);
                                if timed_out {
                                    let on = (m.pos - DVec3::Y * 0.2).floor().as_ivec3();
                                    s.explored.truncate(20);
                                    s.explored.insert(0, (d, on));
                                }
                                s.digging = false;
                                s.happy = true;
                                s.behaviour = Behaviour::None;
                            }
                        }
                        Behaviour::Happy => {
                            if timed_out {
                                s.switch(IDLE, 100);
                                s.happy = false;
                                s.behaviour = Behaviour::None;
                            }
                        }
                        Behaviour::None => {}
                    }
                }
                // Then the idle `RunOne`'s running scent or sniff ticks (Java's
                // brain starts behaviours before it ticks the running ones).
                if matches!(s.pose, SCENTING | SNIFFING) && s.behaviour == Behaviour::None {
                    let sniffing = s.pose == SNIFFING;
                    if sniffing && !can_sniff(m, ctx) {
                        s.switch(IDLE, 100);
                    } else if s.elapsed >= s.duration {
                        s.switch(IDLE, 100);
                        // `Sniffing.stop` on time: `calculateDigPosition`,
                        // five `LandRandomPos` spots (10 to 18 across, 3 up
                        // or down), the first diggable, unexplored and
                        // reachable block under one; it walks there at 1.25.
                        if sniffing {
                            for attempt in 0..5 {
                                let Some(feet) = m.random_pos(w, ctx, &mut self.rng, 10 + 2 * attempt, 3, true) else {
                                    continue;
                                };
                                let p = feet - IVec3::Y;
                                if valid(w, &s, p, d) && reachable(w, m, p) {
                                    s.target = Some(p);
                                    m.set_walk(Some(super::mob::brain_walk::Walk {
                                        to: super::mob::brain_walk::WalkTo::Point(p.as_dvec3() + DVec3::splat(0.5)),
                                        speed: 1.25,
                                        close: 0,
                                    }));
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            let m = &mut self.mobs[i];
            if let Some(cue) = s.entered.take() {
                self.pending_sounds.push(EntityEvent::Sound { sound: MobSound::Sniffer(cue), pos: m.pos });
            }
            m.sniffer = Some(s);
            m.filter_sounds(&mut self.pending_sounds, start);
        }
    }
}
#[cfg(test)]
mod tests;
