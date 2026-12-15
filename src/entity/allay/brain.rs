//! v1.12 Track 5 (MOB-02b): the allay's brain, Java 26.4 `AllayAi` (in place
//! of the earlier compact steering).
//!
//! Sensors (`NEAREST_LIVING_ENTITIES`, `NEAREST_PLAYERS`, `HURT_BY`,
//! `NEAREST_ITEMS`) scan every 20 ticks. The item and living-entity scans
//! read the other entities, so [`super::Entities::tick_allays`] runs them
//! before the mobs update, with the cooldown countdowns, the deposit
//! target (`getItemDepositPosition`), `GoAndGiveItemsToTarget` (which
//! throws) and `Mob.aiStep`'s pickup. [`Mob::allay_steer`] runs the rest
//! of the brain, in Java's priority order (core first at equal priority):
//!
//! | Priority | Core | Idle |
//! |---|---|---|
//! | 0 | `Swim(0.8)` | `GoToWantedItem(1.75, interrupt, 32)` |
//! | 1 | `AnimalPanic(2.5)` | `GoAndGiveItemsToTarget(deposit, 2.25, 20)` |
//! | 2 | `LookAtTargetSink(45, 90)` | `StayCloseToTarget(deposit, no wanted item, 4, 16, 2.25)` |
//! | 3 | `MoveToTargetSink` | `SetEntityLookTargetSometimes(6, 30–60)` |
//! | 4 | `CountDownCooldownTicks(LIKED_NOTEBLOCK_COOLDOWN_TICKS)` | `RunOne(RandomStroll.fly(1.0) 2, SetWalkTargetFromLookTarget(1.0, 3) 2, DoNothing(30, 60) 1)` |
//! | 5 | `CountDownCooldownTicks(ITEM_PICKUP_COOLDOWN_TICKS)` | |
//!
//! `IDLE` is the only activity (`updateActivity`), so the idle behaviours
//! run while it panics too. Dancing changes none of it: Java's brain never
//! reads `isDancing`, and a panicking allay stops dancing (`Allay.tick`).
//! `IS_PANICKING` is saved (`is_panicking`) beside the memories the allay
//! already saved; the rest starts afresh on load, as Java's does.
use super::{Ctx, Mob, MobWorld, PlayerId, Rng};
use crate::entity::mob::brain_walk::{Walk, WalkTo};
use glam::DVec3;

/// `Sensor`'s default scan rate.
pub(super) const SCAN_RATE: u8 = 20;
/// `AllayAi`'s speeds and distances.
const SPEED_RETRIEVING_ITEM: f32 = 1.75;
const SPEED_FOLLOWING_DEPOSIT_TARGET: f32 = 2.25;
const SPEED_PANICKING: f32 = 2.5;
const CLOSE_ENOUGH_TO_TARGET: i32 = 4;
const TOO_FAR_FROM_TARGET: f64 = 16.0;
const MAX_LOOK_DISTANCE: f64 = 6.0;
const DISTANCE_TO_WANTED_ITEM: f64 = 32.0;
/// `GoAndGiveItemsToTarget.CLOSE_ENOUGH_DISTANCE_TO_TARGET`, its walk's
/// `closeEnoughDist`.
pub(super) const GIVE_CLOSE: i32 = 3;
/// `EntityType.ITEM`'s eye height, which `EntityTracker(item, true)` aims at.
const ITEM_EYE: f64 = 0.2125;

/// What a look or walk target tracks (`EntityTracker`, `BlockPosTracker`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Track {
    /// A player, at their eyes or feet.
    Player(PlayerId, bool),
    /// A fixed point: a block's centre, or where an item or mob was seen.
    Point(DVec3),
}

/// The allay's brain beyond the memories [`super::State`] saves.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Brain {
    /// `IS_PANICKING` (saved).
    pub(crate) panicking: bool,
    /// `HURT_BY` holds a `#panic_causes` source, and the hurt sensor's
    /// phase (`None` until the first tick rolls it).
    hurt_by: bool,
    hurt_phase: Option<u8>,
    /// A running `AnimalPanic`: ticks before it times out.
    panic_left: Option<i32>,
    /// `LOOK_TARGET`, and a running `LookAtTargetSink`'s ticks left.
    pub(crate) look: Option<Track>,
    look_left: Option<i32>,
    /// `SetEntityLookTargetSometimes.Ticker.ticksUntilNextStart`.
    look_ticker: i32,
    /// The nearest entity in `NEAREST_VISIBLE_LIVING_ENTITIES` (set by the
    /// living-entity scan in [`super::Entities::tick_allays`]).
    pub(super) living: Option<Track>,
    /// The `RunOne`'s running `DoNothing`: ticks before it times out.
    hold: Option<i32>,
    /// The walk target's tracker when it follows a player.
    walk_track: Option<Track>,
    /// `GoAndGiveItemsToTarget` started this tick (its `start` sets the walk
    /// and look targets after `GoToWantedItem`'s).
    pub(super) give_started: bool,
}

impl Brain {
    pub(crate) fn load(panicking: bool) -> Self {
        Self { panicking, ..Self::default() }
    }

    /// Whether `AnimalPanic` runs.
    #[cfg(test)]
    pub(crate) fn panic_running(&self) -> bool {
        self.panic_left.is_some()
    }
}

/// Where `t` is now.
fn track_pos(ctx: &Ctx, t: Track) -> Option<DVec3> {
    match t {
        Track::Player(id, eyes) => {
            let p = ctx.players.iter().find(|p| p.id == id && p.alive && !p.spectator)?;
            Some(if eyes { p.eye() } else { p.pos })
        }
        Track::Point(p) => Some(p),
    }
}

/// `getItemDepositPosition`'s tracker: the liked note block's
/// `BlockPosTracker(pos.above())`, else `EntityTracker(likedPlayer, true)`.
pub(super) fn deposit_track(s: &super::State) -> Option<Track> {
    s.deposit?;
    Some(match s.note {
        Some(p) => Track::Point(p.as_dvec3() + DVec3::new(0.5, 1.5, 0.5)),
        None => Track::Player(s.player?, true),
    })
}

impl Mob {
    /// `BehaviorUtils.setWalkAndLookTargetMemories` with tracker `t`.
    fn allay_walk_and_look(&mut self, b: &mut Brain, ctx: &Ctx, t: Track, speed: f32, close: i32) {
        let Some(at) = track_pos(ctx, t) else { return };
        self.walking.walk = Some(Walk { to: WalkTo::Point(at), speed, close });
        b.walk_track = Some(t);
        b.look = Some(t);
    }

    /// One Java tick of the allay's brain past the sensors and the item
    /// passes: the walk and look targets, then `MoveToTargetSink`'s path.
    pub(super) fn allay_brain<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
    ) -> (Option<DVec3>, f64) {
        let Some(s) = self.allay.as_mut() else { return (None, 0.0) };
        let mut b = std::mem::take(&mut s.brain);
        let s = self.allay.as_ref().unwrap();
        let (wanted, deposit, cooldown, hand) = (s.wanted, deposit_track(s), s.pickup_ticks, s.liked.is_some());

        // `HurtBySensor`: a `#panic_causes` hit within 40 ticks.
        let phase = b.hurt_phase.get_or_insert_with(|| rng.next_int(u32::from(SCAN_RATE)) as u8);
        if *phase == 0 {
            *phase = SCAN_RATE;
            b.hurt_by = self.ai == crate::entity::mob::Ai::Panic && self.ai_timer > 0.0;
        }
        *phase -= 1;

        // 0: `GoToWantedItem` (`canPickUpLoot`: no pickup cooldown and an
        // item in hand).
        if let Some(item) = wanted
            && cooldown == 0
            && hand
            && item.distance_squared(self.pos) < DISTANCE_TO_WANTED_ITEM * DISTANCE_TO_WANTED_ITEM
        {
            self.walking.walk = Some(Walk { to: WalkTo::Point(item), speed: SPEED_RETRIEVING_ITEM, close: 0 });
            b.walk_track = None;
            b.look = Some(Track::Point(item + DVec3::Y * ITEM_EYE));
        }
        // 1: `AnimalPanic`.
        if b.panic_left.is_none() && (b.hurt_by || b.panicking) {
            b.panicking = true;
            self.walking.walk = None;
            b.walk_track = None;
            self.stop_navigation();
            b.panic_left = Some(100 + rng.next_int(21) as i32);
        }
        // 1: `GoAndGiveItemsToTarget.start`.
        if std::mem::take(&mut b.give_started)
            && let Some(t) = deposit
        {
            self.allay_walk_and_look(&mut b, ctx, t, SPEED_FOLLOWING_DEPOSIT_TARGET, GIVE_CLOSE);
        }
        // 2: `LookAtTargetSink`.
        if b.look_left.is_none() && b.look.is_some_and(|t| track_pos(ctx, t).is_some()) {
            b.look_left = Some(45 + rng.next_int(46) as i32);
        }
        // 2: `StayCloseToTarget`, with no wanted item in sight.
        if wanted.is_none()
            && let Some(t) = deposit
            && track_pos(ctx, t).is_some_and(|at| self.pos.distance_squared(at) >= TOO_FAR_FROM_TARGET.powi(2))
        {
            self.allay_walk_and_look(&mut b, ctx, t, SPEED_FOLLOWING_DEPOSIT_TARGET, CLOSE_ENOUGH_TO_TARGET);
        }
        // 3: `SetEntityLookTargetSometimes(6, 30–60)`.
        if b.look.is_none()
            && let Some(t) = b.living
            && track_pos(ctx, t).is_some_and(|at| at.distance_squared(self.pos) <= MAX_LOOK_DISTANCE.powi(2))
        {
            // `Ticker.tickDownAndCheck`.
            let due = if b.look_ticker == 0 {
                b.look_ticker = 30 + rng.next_int(31) as i32 - 1;
                false
            } else {
                b.look_ticker -= 1;
                b.look_ticker == 0
            };
            if due {
                b.look = Some(t);
            }
        }
        // 4: the `RunOne` (`SHUFFLED`, `RUN_ONE`): a running `DoNothing`
        // holds it; otherwise its options in weighted random order.
        match b.hold {
            Some(left) if left >= 0 => b.hold = Some(left - 1),
            Some(_) => b.hold = None,
            None => {
                let mut order: Vec<(f32, u8)> =
                    [(2, 0u8), (2, 1), (1, 2)].map(|(w, i)| (-rng.next_f32().powf(1.0 / w as f32), i)).to_vec();
                order.sort_by(|a, b| a.0.total_cmp(&b.0));
                for (_, option) in order {
                    let started = match option {
                        // `RandomStroll.fly(1.0)`.
                        0 if self.walking.walk.is_none() => {
                            let view = DVec3::new(f64::from(self.yaw.cos()), 0.0, f64::from(self.yaw.sin()));
                            let to = self.air_and_water_random_pos(world, ctx, rng, view, (10, 7, -2));
                            self.walking.walk = to.map(|p| Walk { to: WalkTo::Point(p), speed: 1.0, close: 0 });
                            b.walk_track = None;
                            true
                        }
                        // `SetWalkTargetFromLookTarget(1.0, 3)`.
                        1 if self.walking.walk.is_none() => match b.look.and_then(|t| track_pos(ctx, t)) {
                            Some(at) => {
                                self.walking.walk = Some(Walk { to: WalkTo::Point(at), speed: 1.0, close: 3 });
                                b.walk_track = b.look;
                                true
                            }
                            None => false,
                        },
                        // `DoNothing(30, 60)`.
                        2 => {
                            b.hold = Some(30 + rng.next_int(31) as i32 - 1);
                            true
                        }
                        _ => false,
                    };
                    if started {
                        break;
                    }
                }
            }
        }

        // The running behaviours' ticks: `AnimalPanic` walks to
        // `LandRandomPos.getPos(5, 4)` whenever its path is done.
        if let Some(left) = b.panic_left {
            if left < 0 {
                b.panic_left = None;
                b.panicking = false;
            } else {
                b.panic_left = Some(left - 1);
                if self.nav.is_done()
                    && let Some(p) = self.random_pos(world, ctx, rng, 5, 4, true)
                {
                    let to = p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
                    self.walking.walk = Some(Walk { to: WalkTo::Point(to), speed: SPEED_PANICKING, close: 0 });
                    b.walk_track = None;
                }
            }
        }
        if let Some(left) = b.look_left {
            if left < 0 || b.look.is_none_or(|t| track_pos(ctx, t).is_none()) {
                b.look_left = None;
                b.look = None;
            } else {
                b.look_left = Some(left - 1);
            }
        }
        // `MoveToTargetSink`: a tracked player's position, then the path.
        if let Some(t) = b.walk_track
            && self.walking.walk.is_some()
        {
            match track_pos(ctx, t) {
                Some(at) => {
                    if let Some(w) = self.walking.walk.as_mut() {
                        w.to = WalkTo::Point(at);
                    }
                }
                None => {
                    self.walking.walk = None;
                    b.walk_track = None;
                }
            }
        }
        let wish = self.walk_sink(world, ctx, rng, (150, 250)).unwrap_or((None, 0.0));
        if self.walking.walk.is_none() {
            b.walk_track = None;
        }
        // `Allay.tick`: a panicking allay stops dancing.
        let s = self.allay.as_mut().unwrap();
        if b.panicking {
            s.dancing = false;
            s.jukebox = None;
        }
        s.brain = b;
        wish
    }
}

#[cfg(test)]
mod tests;
