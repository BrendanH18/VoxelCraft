//! v1.12 Track 5 (MOB-02d): the ghastling's brain, Java 26.4 `HappyGhastAi`
//! with the `HappyGhast` brain provider and `BabyFlyingPathNavigation`.
//!
//! Sensors (`NEAREST_LIVING_ENTITIES`, `HURT_BY`, `FOOD_TEMPTATIONS`,
//! `NEAREST_ADULT_ANY_TYPE`, `NEAREST_PLAYERS`), each scanning every 20
//! ticks from its own random phase:
//!
//! - `HURT_BY`: a `#panic_causes` hit within the last 40 ticks (the hurt
//!   path's panic memory, `getLastDamageSource`);
//! - `TEMPTING_PLAYER`: the nearest non-spectator within the tempt range
//!   (16, scaled by the player's visibility) holding ghastling food in
//!   either hand and not aboard it (`TemptingSensor`, no line of sight);
//! - `NEAREST_VISIBLE_PLAYER`: the nearest non-spectator within the 16-block
//!   follow range it can see (`PlayerSensor`, `forNonCombat`);
//! - `NEAREST_VISIBLE_ADULT`: the nearest visible adult of
//!   `#followable_friendly_mobs` within 16 (`AdultSensorAnyType`, read in
//!   [`super::Entities::happy_ghast_upkeep`], which also tracks it).
//!
//! Activities, by priority (core first at equal priority):
//!
//! | Priority | Core | Idle |
//! |---|---|---|
//! | 0 | `Swim(0.8)` | |
//! | 1 | `AnimalPanic(2.0, 0)` | `FollowTemptation(1.25, 3.0, eyes)` |
//! | 2 | `LookAtTargetSink(45, 90)` | `BabyFollowAdult(3–16, 1.1, NEAREST_VISIBLE_PLAYER, eyes)` |
//! | 3 | `MoveToTargetSink` | `BabyFollowAdult(3–16, 1.1, NEAREST_VISIBLE_ADULT, eyes)` |
//! | 4 | `CountDownCooldownTicks(TEMPTATION_COOLDOWN_TICKS)` | `RunOne(RandomStroll.fly(1.0), SetWalkTargetFromLookTarget(1.0, 3))` |
//!
//! `PANIC` (no behaviours) is active while `IS_PANICKING` is set, `IDLE`
//! otherwise (`updateActivity` after each brain tick). `MoveToTargetSink`
//! plans flying paths (`FlyingPathNavigation`) and the path's next node is
//! the wanted position of the ghastling's `FlyingMoveControl(180, true)`
//! ([`Mob::happy_ghast_tick`]). `IS_PANICKING` and
//! `TEMPTATION_COOLDOWN_TICKS` are saved, as Java's brain saves them; the
//! rest starts afresh on load.
use super::{
    ADULT_FOLLOW_MAX as FOLLOW_MAX, ADULT_FOLLOW_MIN as FOLLOW_MIN, BABY_CLOSE_ENOUGH, BABY_FOLLOW_SPEED,
    BABY_PANIC_SPEED, BABY_TEMPT_SPEED, FOLLOW_RANGE, TEMPT_RANGE, is_food,
};
use crate::entity::mob::brain_walk::{Walk, WalkTo};
use crate::entity::{Ctx, Mob, MobKind, MobWorld, PlayerId, Rng};
use glam::DVec3;

/// `Sensor`'s default scan rate.
const SCAN_RATE: u32 = 20;
/// `FollowTemptation.TEMPTATION_COOLDOWN`.
pub(crate) const TEMPTATION_COOLDOWN: i32 = 100;

/// An `EntityTracker`: whom a walk or look target follows, and whether it
/// aims at their eyes (`targetEyeHeight`) rather than their feet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Track {
    Player(PlayerId, bool),
    /// The followed adult (its uid), tracked by the upkeep pass.
    Adult(u32, bool),
}

/// The ghastling's brain: memories, sensor phases and running behaviours.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Brain {
    /// `IS_PANICKING` (saved).
    pub(crate) panicking: bool,
    /// `TEMPTATION_COOLDOWN_TICKS` (saved; 0 when absent).
    pub(crate) tempt_cooldown: i32,
    /// `HURT_BY` holds a `#panic_causes` damage source.
    hurt_by: bool,
    /// `TEMPTING_PLAYER`.
    pub(crate) tempting: Option<PlayerId>,
    /// `NEAREST_VISIBLE_PLAYER`.
    pub(crate) nearest_player: Option<PlayerId>,
    /// `NEAREST_VISIBLE_ADULT`: its uid and position (eyes), refreshed every
    /// tick by the upkeep pass while it lives.
    pub(crate) adult: Option<(u32, DVec3, f64)>,
    /// The sensors' countdowns (`timeToTick`): hurt, temptations, players
    /// and adults; `None` until the first tick rolls their phases.
    pub(crate) phases: Option<[u32; 4]>,
    /// `LOOK_TARGET`.
    look: Option<Track>,
    /// The walk target's tracker (`WALK_TARGET` follows an entity); `None`
    /// for a fixed point.
    walk_track: Option<Track>,
    /// A running `AnimalPanic`: ticks before it times out.
    panic_left: Option<i32>,
    /// A running `FollowTemptation`.
    tempted: bool,
    /// A running `LookAtTargetSink`: ticks before it times out.
    look_left: Option<i32>,
    /// `IDLE` is the active activity (from the last `updateActivity`).
    idle: bool,
    /// The adult sensor's scan is due (the upkeep pass runs it).
    pub(crate) adult_due: bool,
}

impl Brain {
    /// The saved memories (`IS_PANICKING`, `TEMPTATION_COOLDOWN_TICKS`).
    pub(crate) fn load(panicking: bool, cooldown: i32) -> Self {
        Self { panicking, tempt_cooldown: cooldown.clamp(0, TEMPTATION_COOLDOWN), idle: !panicking, ..Self::default() }
    }

    /// Whether `AnimalPanic` runs.
    #[cfg(test)]
    pub(crate) fn panic_running(&self) -> bool {
        self.panic_left.is_some()
    }

    /// Whether `FollowTemptation` runs.
    #[cfg(test)]
    pub(crate) fn tempt_running(&self) -> bool {
        self.tempted
    }
}

/// Where tracker `t` is now: a player in `ctx`, or the followed adult the
/// upkeep pass tracks.
fn track_pos(adult: Option<(u32, DVec3, f64)>, ctx: &Ctx, t: Track) -> Option<DVec3> {
    match t {
        Track::Player(id, eyes) => {
            let p = ctx.players.iter().find(|p| p.id == id && p.alive && !p.spectator)?;
            Some(if eyes { p.eye() } else { p.pos })
        }
        Track::Adult(uid, eyes) => {
            let (u, pos, eye) = adult?;
            (u == uid).then_some(if eyes { pos + DVec3::Y * eye } else { pos })
        }
    }
}

impl Mob {
    /// One Java tick of the ghastling's brain (`Brain.tick` then
    /// `HappyGhastAi.updateActivity`); sets the move control's wanted
    /// position from the path `MoveToTargetSink` follows.
    pub(super) fn ghastling_brain<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx, rng: &mut Rng) {
        let Some(h) = self.happy_ghast.as_mut() else { return };
        let mut b = std::mem::take(&mut h.brain);

        // Sensors.
        let phases = b.phases.get_or_insert_with(|| std::array::from_fn(|_| rng.next_int(SCAN_RATE)));
        let mut due = [false; 4];
        for (i, left) in phases.iter_mut().enumerate() {
            if *left == 0 {
                *left = SCAN_RATE;
                due[i] = true;
            }
            *left -= 1;
        }
        if due[0] {
            // `HurtBySensor`: the hurt path keeps a panic-causing hit for 40
            // ticks (`getLastDamageSource`).
            b.hurt_by = self.ai == crate::entity::mob::Ai::Panic && self.ai_timer > 0.0;
        }
        if due[1] {
            let aboard = |id: PlayerId| self.mount.as_ref().is_some_and(|s| super::passengers(s).any(|q| q == id));
            b.tempting = ctx
                .players
                .iter()
                .filter(|p| p.alive && !p.spectator && !aboard(p.id))
                .filter(|p| {
                    let range = p.detection_range_for(TEMPT_RANGE, MobKind::HappyGhast);
                    p.pos.distance_squared(self.pos) <= range * range && p.holds(is_food)
                })
                .min_by(|a, b| a.pos.distance_squared(self.pos).total_cmp(&b.pos.distance_squared(self.pos)))
                .map(|p| p.id);
        }
        if due[2] {
            let eye = self.look_eye();
            b.nearest_player = ctx
                .players
                .iter()
                .filter(|p| p.alive && !p.spectator && p.pos.distance_squared(self.pos) < FOLLOW_RANGE * FOLLOW_RANGE)
                .filter(|p| {
                    let range = p.detection_range_for(FOLLOW_RANGE, MobKind::HappyGhast);
                    p.pos.distance_squared(self.pos) <= range * range
                        && crate::entity::mob::line_of_sight(world, eye, p.eye())
                })
                .min_by(|a, b| a.pos.distance_squared(self.pos).total_cmp(&b.pos.distance_squared(self.pos)))
                .map(|p| p.id);
        }
        // The adult sensor runs in the upkeep pass, which reads the other
        // mobs.
        b.adult_due |= due[3];

        // `startEachNonRunningBehavior`, by priority.
        let swim = self.happy_ghast_float_goal_can_use(world);
        // 1: `AnimalPanic`.
        if b.panic_left.is_none() && (b.hurt_by || b.panicking) {
            b.panicking = true;
            self.walking.walk = None;
            b.walk_track = None;
            self.stop_navigation();
            b.panic_left = Some(100 + rng.next_int(21) as i32);
        }
        // 1: `FollowTemptation`.
        if b.idle && !b.tempted && b.tempting.is_some() && b.tempt_cooldown == 0 && !b.panicking {
            b.tempted = true;
        }
        // 2: `LookAtTargetSink`.
        if b.look_left.is_none() && b.look.is_some_and(|t| track_pos(b.adult, ctx, t).is_some()) {
            b.look_left = Some(45 + rng.next_int(46) as i32);
        }
        // 2 and 3: `BabyFollowAdult`, the nearest visible player, then adult.
        if b.idle && self.baby {
            let follow = [b.nearest_player.map(|id| Track::Player(id, true)), b.adult.map(|a| Track::Adult(a.0, true))];
            for t in follow.into_iter().flatten() {
                if self.walking.walk.is_some() {
                    break;
                }
                let Some(at) = track_pos(b.adult, ctx, t) else { continue };
                let feet = match t {
                    Track::Player(id, _) => ctx.players.iter().find(|p| p.id == id).map(|p| p.pos),
                    Track::Adult(..) => b.adult.map(|a| a.1),
                };
                let d = feet.map_or(f64::INFINITY, |f| f.distance_squared(self.pos));
                if d < (FOLLOW_MAX + 1.0).powi(2) && d >= FOLLOW_MIN * FOLLOW_MIN {
                    self.walking.walk = Some(Walk { to: WalkTo::Point(at), speed: BABY_FOLLOW_SPEED as f32, close: 2 });
                    b.walk_track = Some(t);
                    b.look = Some(t);
                }
            }
        }
        // 4: the `RunOne` of `RandomStroll.fly(1.0)` and
        // `SetWalkTargetFromLookTarget(1.0, 3)`, shuffled at even weights.
        if b.idle && self.walking.walk.is_none() {
            let look_first = rng.next_int(2) == 0;
            let look = b.look.and_then(|t| track_pos(b.adult, ctx, t).map(|p| (t, p)));
            match look.filter(|_| look_first) {
                Some((t, at)) => {
                    self.walking.walk = Some(Walk { to: WalkTo::Point(at), speed: 1.0, close: 3 });
                    b.walk_track = Some(t);
                }
                None => {
                    // `getViewVector(0)`.
                    let view = DVec3::new(f64::from(self.yaw.cos()), 0.0, f64::from(self.yaw.sin()));
                    let to = self.air_and_water_random_pos(world, ctx, rng, view, (10, 7, -2));
                    self.walking.walk = to.map(|p| Walk { to: WalkTo::Point(p), speed: 1.0, close: 0 });
                    b.walk_track = None;
                }
            }
        }

        // `tickEachRunningBehavior`.
        if swim && rng.next_f32() < 0.8 {
            self.jump = true;
        }
        // `Behavior` runs until `gameTime > endTimestamp`: the start tick
        // and `duration` more.
        if let Some(left) = b.panic_left {
            if left < 0 {
                // `AnimalPanic.stop`.
                b.panic_left = None;
                b.panicking = false;
            } else {
                b.panic_left = Some(left - 1);
                if self.nav.is_done() {
                    let view = DVec3::new(f64::from(self.yaw.cos()), 0.0, f64::from(self.yaw.sin()));
                    if let Some(p) = self.air_and_water_random_pos(world, ctx, rng, view, (5, 4, 0)) {
                        self.walking.walk =
                            Some(Walk { to: WalkTo::Point(p), speed: BABY_PANIC_SPEED as f32, close: 0 });
                        b.walk_track = None;
                    }
                }
            }
        }
        if b.tempted {
            let player = b.tempting.and_then(|id| ctx.players.iter().find(|p| p.id == id && p.alive));
            match player.filter(|_| !b.panicking) {
                Some(p) => {
                    let t = Track::Player(p.id, true);
                    b.look = Some(Track::Player(p.id, false));
                    if self.pos.distance_squared(p.pos) < BABY_CLOSE_ENOUGH * BABY_CLOSE_ENOUGH {
                        self.walking.walk = None;
                        b.walk_track = None;
                    } else {
                        let walk = Walk { to: WalkTo::Point(p.eye()), speed: BABY_TEMPT_SPEED as f32, close: 2 };
                        self.walking.walk = Some(walk);
                        b.walk_track = Some(t);
                    }
                }
                None => {
                    // `FollowTemptation.stop`.
                    b.tempted = false;
                    b.tempt_cooldown = TEMPTATION_COOLDOWN;
                    self.walking.walk = None;
                    b.walk_track = None;
                    b.look = None;
                }
            }
        }
        if let Some(left) = b.look_left {
            if left < 0 || b.look.is_none_or(|t| track_pos(b.adult, ctx, t).is_none()) {
                b.look_left = None;
                b.look = None;
            } else {
                b.look_left = Some(left - 1);
            }
        }
        // `MoveToTargetSink`: the tracked entity's position, then the path.
        if let (Some(walk), Some(t)) = (self.walking.walk.as_mut(), b.walk_track) {
            match track_pos(b.adult, ctx, t) {
                Some(at) => walk.to = WalkTo::Point(at),
                None => {
                    self.walking.walk = None;
                    b.walk_track = None;
                }
            }
        }
        let modifier = self.walking.walk.map(|w| f64::from(w.speed));
        let wish = self.walk_sink(world, ctx, rng, (150, 250));
        if self.walking.walk.is_none() {
            b.walk_track = None;
        }
        match (wish, modifier) {
            (Some((Some(dir), _)), Some(m)) => {
                self.move_ctl.wanted = Some(self.pos + dir);
                self.move_ctl.speed = m;
            }
            _ => self.move_ctl.wanted = None,
        }
        // `CountDownCooldownTicks`.
        if b.tempt_cooldown > 0 {
            b.tempt_cooldown -= 1;
        }
        // `updateActivity`.
        b.idle = !b.panicking;
        if let Some(h) = self.happy_ghast.as_mut() {
            h.brain = b;
        }
    }
}

impl crate::entity::Entities {
    /// `AdultSensorAnyType` for each ghastling on its scan, from the
    /// visible living entities within 16 blocks; every tick the followed
    /// adult's position (`EntityTracker`), or none once it is gone.
    pub(super) fn ghastling_adults<W: MobWorld + ?Sized>(&mut self, world: &W) {
        if !self.mobs.iter().any(|m| m.kind == MobKind::HappyGhast && m.baby) {
            return;
        }
        self.ensure_mob_ids();
        // v1.8 Track 2: `#followable_friendly_mobs` where a pack changes it
        // (the game's own adults are happy ghasts).
        let followable = |k: MobKind| {
            use crate::datapack::game_tags::{EntityTag, entity};
            entity(EntityTag::FollowableFriendlyMobs, k).unwrap_or(k == MobKind::HappyGhast)
        };
        let adults: Vec<(u32, DVec3, f64)> = self
            .mobs
            .iter()
            .filter(|m| followable(m.kind) && m.alive() && !m.baby)
            .map(|m| (m.uid, m.pos, m.eye_height()))
            .collect();
        for m in &mut self.mobs {
            if m.kind != MobKind::HappyGhast || !m.baby || !m.alive() || !m.simulation_active {
                continue;
            }
            let (pos, eye) = (m.pos, m.look_eye());
            let Some(h) = m.happy_ghast.as_mut() else { continue };
            let b = &mut h.brain;
            if std::mem::take(&mut b.adult_due) {
                b.adult = adults
                    .iter()
                    .copied()
                    .filter(|&(_, p, e)| {
                        p.distance_squared(pos) <= FOLLOW_RANGE * FOLLOW_RANGE
                            && crate::entity::mob::line_of_sight(world, eye, p + DVec3::Y * e)
                    })
                    .min_by(|a, b| a.1.distance_squared(pos).total_cmp(&b.1.distance_squared(pos)));
            } else if let Some((uid, ..)) = b.adult {
                b.adult = adults.iter().copied().find(|a| a.0 == uid);
            }
        }
    }
}

#[cfg(test)]
mod tests;
