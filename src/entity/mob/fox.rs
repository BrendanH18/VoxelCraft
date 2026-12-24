//! The fox's goals (`Fox.registerGoals`). R11e (v1.0 second gap round)
//! moved them onto the shared selector ([`super::selector`]); the table is
//! [`FOX`], in Java 26.3's registration order:
//!
//! | Priority | Goal | Flags |
//! |---|---|---|
//! | 0 | `FoxFloatGoal` | jump (every tick) |
//! | 0 | `ClimbOnTopOfPowderSnowGoal` | jump (every tick) |
//! | 1 | `FaceplantGoal` | look, jump, move |
//! | 2 | `FoxPanicGoal(2.2)` | move |
//! | 3 | `FoxBreedGoal(1.0)` | move, look |
//! | 4 | `AvoidEntityGoal<Player>(16, 1.6, 1.4)` | move |
//! | 4 | `AvoidEntityGoal<Wolf>(8, 1.6, 1.4)` | move |
//! | 4 | `AvoidEntityGoal<PolarBear>(8, 1.6, 1.4)` | move |
//! | 5 | `StalkPreyGoal` | move, look |
//! | 6 | `FoxPounceGoal` (not interruptable) | move, jump |
//! | 6 | `SeekShelterGoal(1.25)` | move |
//! | 7 | `FoxMeleeAttackGoal(1.2)` | move, look (every tick) |
//! | 7 | `SleepGoal` | move, look, jump |
//! | 8 | `FoxFollowParentGoal(1.25)` | none |
//! | 9 | `FoxStrollThroughVillageGoal(32, 200)` | move |
//! | 10 | `FoxEatBerriesGoal(1.2, 12, 1)` | move, jump (every tick) |
//! | 10 | `LeapAtTargetGoal(0.4)` | jump, move |
//! | 11 | `WaterAvoidingRandomStrollGoal(1.0)` | move |
//! | 11 | `FoxSearchForItemsGoal` | move |
//! | 12 | `FoxLookAtPlayerGoal(24)` | look |
//! | 13 | `PerchAndSearchGoal` | move, look |
//!
//! Every own goal but the float and the climb holds `MOVE`, so at most one
//! runs at a time and its state is `fox::State::running`. Its `tick` runs
//! on the updates the selector ticks it, and its path every tick
//! ([`Mob::fox_goal_wish`]). The target selector is in
//! [`crate::entity::fox`].
use super::registered::{Reg, Slot as S, r};
use super::selector::{JUMP, LOOK, MOVE, Spec, every_tick, spec};
use super::*;
use crate::entity::fox::{Prey, Running};

/// `BlockPos.closerToCenterThan(pos, d)`.
fn closer_to_centre(block: IVec3, pos: DVec3, d: f64) -> bool {
    (block.as_dvec3() + 0.5).distance_squared(pos) < d * d
}

/// `Mth.rotLerp`.
fn rot_lerp(delta: f32, from: f32, to: f32) -> f32 {
    from + delta * super::head::wrap_degrees(to - from)
}

/// `adjustedTickDelay` for a goal ticked on full updates.
fn adjusted(ticks: i32) -> i32 {
    (ticks + 1) / 2
}

/// `Fox.isPathClear`: six steps toward the target, one to three blocks up,
/// all replaceable.
pub(crate) fn path_clear<W: MobWorld + ?Sized>(world: &W, fox: DVec3, target: DVec3) -> bool {
    let (zd, xd) = (target.z - fox.z, target.x - fox.x);
    let slope = zd / xd;
    for i in 0..6 {
        let f = f64::from(i as f32 / 6.0);
        let z = if slope == 0.0 { 0.0 } else { zd * f };
        let x = if slope == 0.0 { xd * f } else { z / slope };
        for j in 1..4 {
            let p = DVec3::new(fox.x + x, fox.y + f64::from(j), fox.z + z).floor().as_ivec3();
            if !world.block(p).is_some_and(Block::is_replaceable) {
                return false;
            }
        }
    }
    true
}

impl Mob {
    fn fox_asleep(&self) -> bool {
        self.animal.as_ref().is_some_and(|a| a.sleeping)
    }

    fn set_fox_asleep(&mut self, sleeping: bool) {
        if let Some(a) = &mut self.animal {
            a.sleeping = sleeping;
        }
    }

    /// v1.0 gap Track 2f: `Fox.getAmbientSound`'s own calls: a sleeping
    /// fox's breathing (`FOX_SLEEP`), and at night, one call in ten with no
    /// player within 16 blocks of its box, the screech (`FOX_SCREECH`,
    /// played at volume 2). `None` is its usual `FOX_AMBIENT`.
    pub(crate) fn fox_ambient(&self, ctx: &Ctx, rng: &mut Rng) -> Option<MobSound> {
        use crate::entity::fox::Cue;
        self.fox.as_ref()?;
        if self.fox_asleep() {
            return Some(MobSound::Fox(Cue::Sleep));
        }
        if !ctx.bright_for_goals() && rng.next_f32() < 0.1 {
            let (lo, hi) = self.aabb();
            let (lo, hi) = (lo - DVec3::splat(16.0), hi + DVec3::splat(16.0));
            let near = ctx.players.iter().any(|t| {
                !t.spectator
                    && t.pos.cmpge(lo - DVec3::new(0.3, 1.8, 0.3)).all()
                    && t.pos.cmple(hi + DVec3::new(0.3, 0.0, 0.3)).all()
            });
            if !near {
                return Some(MobSound::Fox(Cue::Screech));
            }
        }
        None
    }

    /// `Fox.clearStates`.
    pub(crate) fn fox_clear_states(&mut self) {
        if let Some(s) = &mut self.fox {
            s.clear();
        }
        self.set_fox_asleep(false);
    }

    fn fox_target(&self) -> Option<Prey> {
        self.fox.as_ref()?.target
    }

    /// `Fox.tick` and `Fox.aiStep` around the goal selectors (the fox's
    /// tick count, the eased crouch and interest, the snarl and the
    /// faceplant's block particles, losing the crouch without a target, and
    /// water, a target or thunder waking it). The goals run on the shared
    /// selector ([`FOX`]).
    pub(crate) fn fox_ai_step(&mut self, rng: &mut Rng, events: &mut Vec<EntityEvent>) {
        let in_water = self.in_water;
        let at = self.pos + DVec3::Y * (self.shape().height * 0.8);
        let cell = self.pos.floor().as_ivec3();
        let Some(s) = self.fox.as_mut() else { return };
        s.ticks = s.ticks.wrapping_add(1);
        s.animate();
        // v1.0 gap Track 2f: `aiStep`: one tick in 20 a defending fox
        // snarls; `tick`: a faceplanted one kicks up the block it is in
        // (level event 2001) one tick in five.
        if s.defending && rng.next_f32() < 0.05 {
            events.push(EntityEvent::Sound { sound: MobSound::Fox(crate::entity::fox::Cue::Aggro), pos: at });
        }
        if s.faceplanted && rng.next_f32() < 0.2 {
            events.push(EntityEvent::DestroyEffect { cell });
        }
        // `aiStep`: no living target ends the crouch and the interest.
        if s.target.is_none() {
            s.crouching = false;
            s.interested = false;
        }
        // `tick`: water, a target or thunder wakes it; water or sleep ends
        // sitting.
        let woken = in_water || s.target.is_some() || s.thundering;
        if woken {
            self.set_fox_asleep(false);
        }
        if in_water || self.fox_asleep() {
            self.fox.as_mut().unwrap().sitting = false;
        }
        let s = self.fox.as_ref().unwrap();
        // `travelInAir`'s 0.91 a tick on a leap's or pounce's flight, which
        // the game's air steering leaves undamped.
        if matches!(s.running, Some(Running::Pounce | Running::Leap)) && !self.on_ground {
            self.vel.x *= 0.91;
            self.vel.z *= 0.91;
        }
    }

    /// R11e: this tick's movement from the fox's own goal holding `MOVE`,
    /// after the selector ran: its `tick` on the updates the selector ticked
    /// it (`ticked`), and its path every tick.
    pub(super) fn fox_goal_wish<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> Option<(Option<DVec3>, f64)> {
        let s = self.fox.as_mut()?;
        let ticked = std::mem::take(&mut s.ticked);
        let r = s.running?;
        let wish = self.fox_tick(world, ctx, rng, ticked, r, events);
        if matches!(r, Running::Faceplant { .. }) {
            self.stop_navigation();
            self.hold_look();
        }
        Some(wish)
    }

    /// R11e: `FoxFloatGoal.canUse`: deeper than 0.25 in water, or in lava.
    fn fox_float_can_use<W: MobWorld + ?Sized>(&self, world: &W) -> bool {
        let c = self.fluid_contact(world, false);
        c.water_height > 0.25 || c.in_lava()
    }

    pub(super) fn fox_own_can_use<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, rng: &mut Rng, i: u8) -> bool {
        match i {
            FLOAT => self.fox_float_can_use(w),
            CLIMB => self.climb_snow_can_use(w),
            // `FaceplantGoal.canUse`.
            FACEPLANT => self.fox.as_ref().is_some_and(|s| s.faceplanted),
            _ => {
                let Some(goal) = candidate(i) else { return false };
                let found = self.fox_can_use(w, ctx, rng, goal);
                if let Some(s) = self.fox.as_mut() {
                    s.pending = found;
                }
                found.is_some()
            }
        }
    }

    pub(super) fn fox_own_can_continue<W: MobWorld + ?Sized>(
        &mut self,
        w: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        i: u8,
    ) -> bool {
        match i {
            FLOAT => self.fox_float_can_use(w),
            CLIMB => self.climb_snow_can_use(w),
            // `canUse() && countdown > 0`.
            FACEPLANT => {
                let s = self.fox.as_ref();
                s.is_some_and(|s| {
                    s.faceplanted && matches!(s.running, Some(Running::Faceplant { countdown }) if countdown > 0)
                })
            }
            POUNCE => self.pounce_continues(),
            _ => match self.fox.as_ref().and_then(|s| s.running).filter(|&r| own_of(r) == i) {
                Some(r) => self.fox_continues(w, ctx, rng, r),
                None => false,
            },
        }
    }

    pub(super) fn fox_own_start<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, rng: &mut Rng, i: u8) {
        match i {
            // `FoxFloatGoal.start`: `clearStates`.
            FLOAT => self.fox_clear_states(),
            CLIMB => {}
            // `countdown = adjustedTickDelay(40)`.
            FACEPLANT => {
                self.stop_navigation();
                if let Some(s) = self.fox.as_mut() {
                    s.running = Some(Running::Faceplant { countdown: adjusted(40) });
                }
            }
            _ => {
                if let Some(r) = self.fox.as_mut().and_then(|s| s.pending.take()) {
                    self.fox_start(w, ctx, rng, r);
                }
            }
        }
    }

    pub(super) fn fox_own_stop<W: MobWorld + ?Sized>(&mut self, w: &W, rng: &mut Rng, i: u8) {
        if matches!(i, FLOAT | CLIMB) {
            return;
        }
        if self.fox.as_ref().and_then(|s| s.running).is_some_and(|r| own_of(r) == i) {
            self.fox_stop(w, rng);
        }
    }

    pub(super) fn fox_own_tick(&mut self, rng: &mut Rng, i: u8) {
        match i {
            // `FloatGoal.tick`: jump 4 ticks in 5.
            FLOAT => {
                if rng.next_f32() < 0.8 {
                    self.jump = true;
                }
            }
            // `jumpControl.jump()` (see the rabbit's).
            CLIMB => self.goals.climb_snow = true,
            _ => {
                if let Some(s) = self.fox.as_mut() {
                    if let Some(Running::Faceplant { countdown }) = &mut s.running {
                        // `FaceplantGoal.tick`.
                        *countdown -= 1;
                    } else {
                        s.ticked = true;
                    }
                }
            }
        }
    }

    /// After the goals: `wasInPowderSnow` for the next tick's climb goal.
    pub(super) fn fox_after_goals<W: MobWorld + ?Sized>(&mut self, w: &W) {
        self.was_in_powder_snow = self.in_powder_snow(w);
    }

    fn fox_can_use<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        goal: Candidate,
    ) -> Option<Running> {
        let asleep = self.fox_asleep();
        let target = self.fox_target();
        let s = self.fox.as_ref().unwrap();
        match goal {
            Candidate::Stalk => {
                let t = target?;
                (!asleep
                    && matches!(t.kind, MobKind::Chicken | MobKind::Rabbit)
                    && self.pos.distance_squared(t.pos) > 36.0
                    && !s.crouching
                    && !s.interested
                    && !self.jump)
                    .then_some(Running::Stalk)
            }
            Candidate::Pounce => {
                if !s.fully_crouched() {
                    return None;
                }
                let t = target?;
                // `getMotionDirection` is `getDirection` for every animal.
                if path_clear(world, self.pos, t.pos) {
                    Some(Running::Pounce)
                } else {
                    let _ = self.walk_to(world, t.pos.floor().as_ivec3(), 0, 0.0, true);
                    self.nav.stop();
                    let s = self.fox.as_mut().unwrap();
                    s.crouching = false;
                    s.interested = false;
                    None
                }
            }
            Candidate::Shelter => {
                if asleep || target.is_some() {
                    return None;
                }
                let s = self.fox.as_mut().unwrap();
                let here = self.pos.floor().as_ivec3();
                // v1.0 gap Track 2f: under open sky in a thunderstorm it
                // looks for shelter at once, without the interval.
                let storm = s.thundering && world.exposed(here);
                if !storm {
                    let interval = s.shelter_interval.get_or_insert(selector::reduced(100));
                    if *interval > 0 {
                        *interval -= 1;
                        return None;
                    }
                    *interval = 100;
                    if !ctx.bright_for_goals() || !world.exposed(here) || s.in_village {
                        return None;
                    }
                }
                // `FleeSunGoal.getHidePos`: ten tries for a dark spot under cover.
                for _ in 0..10 {
                    let p = here
                        + IVec3::new(
                            rng.next_int(20) as i32 - 10,
                            rng.next_int(6) as i32 - 3,
                            rng.next_int(20) as i32 - 10,
                        );
                    if !world.exposed(p) && self.walk_value(world, ctx, p) < 0.0 {
                        self.fox.as_mut().unwrap().shelter_at = Some(p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
                        return Some(Running::Shelter);
                    }
                }
                None
            }
            Candidate::Melee => {
                if s.sitting || asleep || s.crouching || s.faceplanted {
                    return None;
                }
                // `MeleeAttackGoal.canUse` checks at most every 20 ticks.
                let now = s.ticks;
                if s.melee_check.is_some_and(|t| now.wrapping_sub(t) < 20) {
                    return None;
                }
                self.fox.as_mut().unwrap().melee_check = Some(now);
                let t = target?;
                let speed = self.goal_speed(1.2);
                let reaches = self.walk_to(world, t.pos.floor().as_ivec3(), 0, speed, true);
                (reaches || self.fox_in_reach(t)).then_some(Running::Melee { repath: 0, attack: 0 })
            }
            Candidate::Sleep => {
                // `xxa == yya == zza == 0`: it didn't move last tick.
                if !s.still {
                    return None;
                }
                (self.fox_can_sleep(world, ctx, rng) || asleep).then_some(Running::Sleep)
            }
            Candidate::VillageStroll => {
                // `StrollThroughVillageGoal.canUse` (its roll and spot from the
                // entity pass) and `canFoxMove`.
                let wanted = self.fox.as_mut().unwrap().village_stroll.take()?;
                let s = self.fox.as_ref().unwrap();
                (!asleep && !s.sitting && !s.defending && target.is_none() && self.riding.is_none())
                    .then_some(Running::VillageStroll { wanted })
            }
            Candidate::Berries => {
                if asleep {
                    return None;
                }
                // `MoveToBlockGoal.canUse`.
                let s = self.fox.as_mut().unwrap();
                if s.berries_next > 0 {
                    s.berries_next -= 1;
                    return None;
                }
                s.berries_next = selector::reduced(200 + rng.next_int(200) as i32);
                let block = self.nearest_berries(world)?;
                Some(Running::Berries { block, tries: 0, stay: 0, waited: 0, reached: false })
            }
            Candidate::Leap => {
                let t = target?;
                let d = self.pos.distance_squared(t.pos);
                ((4.0..=16.0).contains(&d)
                    && self.on_ground
                    && self.riding.is_none()
                    && rng.next_int(selector::reduced(5) as u32) == 0)
                    .then_some(Running::Leap)
            }
            Candidate::Items => {
                let mouth = self.animal.as_ref().is_some_and(|a| a.mouth.is_some());
                if mouth || target.is_some() || self.hurt_age < 100 || !s.can_move(asleep) {
                    return None;
                }
                if rng.next_int(selector::reduced(10) as u32) != 0 {
                    return None;
                }
                s.item_near.map(|_| Running::Items)
            }
            Candidate::Perch => {
                let ok = self.hurt_age >= 100
                    && rng.next_f32() < 0.02
                    && !asleep
                    && target.is_none()
                    && self.nav.is_done()
                    && !s.alertable
                    && !s.pouncing
                    && !s.crouching;
                ok.then_some(Running::Perch { rel: (0.0, 0.0), look: 0, looks: 0 })
            }
        }
    }

    /// `SleepGoal.canSleep`: after its countdown, in daylight under cover
    /// with nothing alerting it and out of powder snow.
    fn fox_can_sleep<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx, rng: &mut Rng) -> bool {
        let s = self.fox.as_mut().unwrap();
        let countdown = s.sleep_countdown.get_or_insert_with(|| rng.next_int(selector::reduced(140) as u32) as i32);
        if *countdown > 0 {
            *countdown -= 1;
            return false;
        }
        let alertable = s.alertable;
        // `hasShelter`: no sky over the top of its box, and a walk value
        // of at least 0 there.
        let top = DVec3::new(self.pos.x, self.pos.y + self.shape().height, self.pos.z).floor().as_ivec3();
        let shelter = !world.exposed(top) && self.walk_value(world, ctx, top) >= 0.0;
        let powder = world.block(self.pos.floor().as_ivec3()) == Some(crate::world::scaffolding::POWDER_SNOW);
        ctx.bright_for_goals() && shelter && !alertable && !powder
    }

    fn fox_in_reach(&self, t: Prey) -> bool {
        // `Mob.isWithinMeleeAttackRange`: the box inflated by
        // `DEFAULT_ATTACK_REACH` (sqrt(2.04) - 0.6) across the target's box.
        let reach = 2.04_f64.sqrt() - 0.6;
        let (lo, hi) = self.aabb();
        let (lo, hi) = (lo - DVec3::new(reach, 0.0, reach), hi + DVec3::new(reach, 0.0, reach));
        let (tl, th) = (
            t.pos - DVec3::new(t.half_width, 0.0, t.half_width),
            t.pos + DVec3::new(t.half_width, t.height, t.half_width),
        );
        lo.x < th.x && hi.x > tl.x && lo.y < th.y && hi.y > tl.y && lo.z < th.z && hi.z > tl.z
    }

    fn fox_continues<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx, rng: &mut Rng, r: Running) -> bool {
        let target = self.fox_target();
        match r {
            // `canContinueToUse` is `canUse`.
            Running::Stalk => self.fox_can_use(world, ctx, rng, Candidate::Stalk).is_some(),
            Running::Items => self.fox_can_use(world, ctx, rng, Candidate::Items).is_some(),
            Running::Shelter => !self.nav.is_done(),
            Running::Melee { .. } => target.is_some(),
            Running::Sleep => self.fox_can_sleep(world, ctx, rng),
            Running::Leap => !self.on_ground,
            Running::Berries { block, tries, stay, .. } => {
                tries >= -stay && tries <= 1200 && world.block(block).is_some_and(ripe_berries)
            }
            Running::Perch { looks, .. } => looks > 0,
            // Java's goal ends at its next update, but leaves the path it
            // set walking; here it holds while that path lasts.
            Running::VillageStroll { .. } => {
                let s = self.fox.as_ref().unwrap();
                !self.nav.is_done() && !self.fox_asleep() && !s.sitting && !s.defending && s.target.is_none()
            }
            Running::Faceplant { .. } | Running::Pounce => true,
        }
    }

    /// `FoxPounceGoal.canContinueToUse`.
    fn pounce_continues(&self) -> bool {
        let Some(s) = &self.fox else { return false };
        if s.target.is_none() {
            return false;
        }
        let yd = self.vel.y * f64::from(crate::entity::motion::TICK);
        let pitch = self.look.pitch;
        (yd * yd >= f64::from(0.05_f32) || pitch.abs() >= 15.0 || !self.on_ground) && !s.faceplanted
    }

    fn fox_start<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx, rng: &mut Rng, r: Running) {
        let target = self.fox_target();
        let mut r = r;
        match r {
            Running::Stalk => {
                let s = self.fox.as_mut().unwrap();
                s.sitting = false;
                s.faceplanted = false;
            }
            Running::Pounce => {
                let s = self.fox.as_mut().unwrap();
                s.pouncing = true;
                s.interested = false;
                if let Some(t) = target {
                    self.set_look_at(t.pos + DVec3::Y * t.eye, 60.0, 30.0);
                    let uv = (t.pos - self.pos).normalize_or_zero();
                    self.vel += DVec3::new(uv.x * 0.8, 0.9, uv.z * 0.8) / f64::from(crate::entity::motion::TICK);
                    self.on_ground = false;
                }
                self.stop_navigation();
            }
            Running::Shelter => {
                self.fox_clear_states();
                if let Some(at) = self.fox.as_ref().unwrap().shelter_at {
                    let speed = self.goal_speed(1.25);
                    self.walk_to(world, at.floor().as_ivec3(), 0, speed, false);
                }
            }
            Running::Melee { .. } => {
                self.fox.as_mut().unwrap().interested = false;
                self.pathed = None;
                self.repath_in = 0;
            }
            Running::Sleep => {
                let s = self.fox.as_mut().unwrap();
                s.sitting = false;
                s.crouching = false;
                s.interested = false;
                self.jump = false;
                self.set_fox_asleep(true);
                self.stop_navigation();
            }
            Running::Leap => {
                if let Some(t) = target {
                    // `LeapAtTargetGoal.start`.
                    let tick = f64::from(crate::entity::motion::TICK);
                    let mut v = DVec3::new(t.pos.x - self.pos.x, 0.0, t.pos.z - self.pos.z);
                    let dm = self.vel * tick;
                    if v.length_squared() > 1.0e-7 {
                        v = v.normalize() * 0.4 + dm * 0.2;
                    }
                    self.vel = DVec3::new(v.x, 0.4, v.z) / tick;
                    self.on_ground = false;
                }
            }
            Running::Berries { block, .. } => {
                // `start`: no longer sitting; `moveMobToBlock`.
                self.fox.as_mut().unwrap().sitting = false;
                let stay = {
                    let bound = rng.next_int(1200) + 1200;
                    rng.next_int(bound) as i32 + 1200
                };
                let speed = self.goal_speed(1.2);
                self.walk_to(world, block + IVec3::Y, 1, speed, false);
                r = Running::Berries { block, tries: 0, stay, waited: 0, reached: false };
            }
            Running::Items => {
                if let Some(at) = self.fox.as_ref().unwrap().item_near {
                    let speed = self.goal_speed(1.2);
                    self.walk_to(world, at.floor().as_ivec3(), 0, speed, false);
                }
            }
            Running::VillageStroll { wanted } => {
                // `start`: `clearStates`; the first `tick` sets the path.
                self.fox_clear_states();
                self.village_stroll_tick(world, rng, wanted);
            }
            Running::Perch { .. } => {
                let rel = perch_look(rng);
                let looks = 2 + rng.next_int(3) as i32;
                r = Running::Perch { rel: rel.0, look: rel.1, looks };
                self.fox.as_mut().unwrap().sitting = true;
                self.stop_navigation();
            }
            Running::Faceplant { .. } => {}
        }
        let _ = ctx;
        self.fox.as_mut().unwrap().running = Some(r);
    }

    /// `Goal.stop` for the running fox goal.
    fn fox_stop<W: MobWorld + ?Sized>(&mut self, world: &W, rng: &mut Rng) {
        let Some(r) = self.fox.as_mut().and_then(|s| s.running.take()) else { return };
        let target = self.fox_target();
        match r {
            Running::Faceplant { .. } => self.fox.as_mut().unwrap().faceplanted = false,
            Running::Stalk => {
                let clear = target.is_some_and(|t| path_clear(world, self.pos, t.pos));
                let s = self.fox.as_mut().unwrap();
                s.interested = clear;
                s.crouching = clear;
                if let Some(t) = target.filter(|_| clear) {
                    self.stop_navigation();
                    let (y, x) = (self.max_head_y_rot(), self.max_head_x_rot());
                    self.set_look_at(t.pos + DVec3::Y * t.eye, y, x);
                }
            }
            Running::Pounce => {
                let s = self.fox.as_mut().unwrap();
                s.crouching = false;
                s.crouch_amount = 0.0;
                s.crouch_amount_o = 0.0;
                s.interested = false;
                s.pouncing = false;
            }
            // `SleepGoal.stop`: a new countdown, `clearStates`.
            Running::Sleep => {
                let s = self.fox.as_mut().unwrap();
                s.sleep_countdown = Some(rng.next_int(selector::reduced(140) as u32) as i32);
                self.fox_clear_states();
            }
            Running::Perch { .. } => self.fox.as_mut().unwrap().sitting = false,
            Running::Melee { .. } | Running::Shelter | Running::Items | Running::Berries { .. } => {
                self.stop_navigation()
            }
            Running::Leap | Running::VillageStroll { .. } => {}
        }
    }

    fn fox_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        full: bool,
        r: Running,
        events: &mut Vec<EntityEvent>,
    ) -> (Option<DVec3>, f64) {
        let target = self.fox_target();
        match r {
            Running::Stalk => {
                let Some(t) = target else { return (None, 0.0) };
                let speed = self.goal_speed(1.5);
                if full {
                    let (y, x) = (self.max_head_y_rot(), self.max_head_x_rot());
                    self.set_look_at(t.pos + DVec3::Y * t.eye, y, x);
                    if self.pos.distance_squared(t.pos) <= 36.0 {
                        let s = self.fox.as_mut().unwrap();
                        s.interested = true;
                        s.crouching = true;
                        self.stop_navigation();
                        return (None, 0.0);
                    }
                    // `getNavigation().moveTo(target, 1.5)` plans again
                    // when the target moved.
                    if self.nav.is_done() || self.pathed.is_none_or(|p| p.distance_squared(t.pos) >= 1.0) {
                        self.pathed = Some(t.pos);
                        self.walk_to(world, t.pos.floor().as_ivec3(), 0, speed, true);
                    }
                } else {
                    self.hold_look();
                }
                (self.follow_path(world, speed, true), speed)
            }
            Running::VillageStroll { .. } => {
                let speed = self.goal_speed(1.0);
                match self.follow_path(world, speed, false) {
                    Some(dir) => (Some(dir), speed),
                    None => (None, 0.0),
                }
            }
            Running::Shelter | Running::Items => {
                let speed = self.goal_speed(if r == Running::Shelter { 1.25 } else { 1.2 });
                if r == Running::Items
                    && full
                    && let Some(at) = self.fox.as_ref().unwrap().item_near
                    && self.animal.as_ref().is_some_and(|a| a.mouth.is_none())
                {
                    self.walk_to(world, at.floor().as_ivec3(), 0, speed, false);
                }
                match self.follow_path(world, speed, false) {
                    Some(dir) => (Some(dir), speed),
                    None => (None, 0.0),
                }
            }
            Running::Melee { attack, .. } => {
                let Some(t) = target else { return (None, 0.0) };
                // `MeleeAttackGoal.tick` (every tick): look, chase, bite.
                let eye = t.pos + DVec3::Y * t.eye;
                self.set_look_at(eye, super::head::ATTACK_LOOK, super::head::ATTACK_LOOK);
                let speed = self.goal_speed(1.2);
                let sees = line_of_sight(world, self.look_eye(), eye);
                let wish = self.pursue(world, t.pos, speed, sees, true, rng);
                let attack = (attack - 1).max(0);
                let attack = if attack <= 0 && sees && self.fox_in_reach(t) {
                    self.fox_bite(t, events);
                    // v1.0 gap Track 2f: `FOX_BITE`.
                    let at = self.pos + DVec3::Y * (self.shape().height * 0.8);
                    events.push(EntityEvent::Sound { sound: MobSound::Fox(crate::entity::fox::Cue::Bite), pos: at });
                    20
                } else {
                    attack
                };
                self.fox.as_mut().unwrap().running = Some(Running::Melee { repath: 0, attack });
                (wish, speed)
            }
            Running::Sleep => {
                self.hold_look();
                (None, 0.0)
            }
            Running::Leap => (None, 0.0),
            Running::Berries { block, tries, stay, waited, reached } => {
                // `FoxEatBerriesGoal.tick` (every tick) reads the last
                // tick's `isReachedTarget`, then `MoveToBlockGoal.tick`
                // (accepted distance 2, a new path every 100 tries).
                let speed = self.goal_speed(1.2);
                let above = block + IVec3::Y;
                let mut waited = waited;
                if reached {
                    if waited >= 40 {
                        self.eat_berries(world, block, rng, events);
                    } else {
                        waited += 1;
                    }
                } else if rng.next_f32() < 0.05 {
                    // v1.0 gap Track 2f: `FOX_SNIFF` on the way.
                    let at = self.pos + DVec3::Y * (self.shape().height * 0.8);
                    events.push(EntityEvent::Sound { sound: MobSound::Fox(crate::entity::fox::Cue::Sniff), pos: at });
                }
                let reached = (above.as_dvec3() + 0.5).distance_squared(self.pos) < 4.0;
                let tries = if reached { tries - 1 } else { tries + 1 };
                if !reached && tries % 100 == 0 {
                    self.walk_to(world, above, 1, speed, false);
                }
                self.fox.as_mut().unwrap().running = Some(Running::Berries { block, tries, stay, waited, reached });
                if reached {
                    return (None, 0.0);
                }
                (self.follow_path(world, speed, false), speed)
            }
            Running::Perch { rel, look, looks } => {
                if full {
                    let (mut rel, mut look, mut looks) = (rel, look - 1, looks);
                    if look <= 0 {
                        looks -= 1;
                        (rel, look) = perch_look(rng);
                    }
                    self.fox.as_mut().unwrap().running = Some(Running::Perch { rel, look, looks });
                    let at = DVec3::new(self.pos.x + rel.0, self.look_eye().y, self.pos.z + rel.1);
                    let (y, x) = (self.max_head_y_rot(), self.max_head_x_rot());
                    self.set_look_at(at, y, x);
                } else {
                    self.hold_look();
                }
                (None, 0.0)
            }
            Running::Pounce => {
                // A pounce that started this update ticks with it.
                if full {
                    self.pounce_tick(world, events);
                }
                (None, 0.0)
            }
            Running::Faceplant { .. } => {
                let _ = ctx;
                (None, 0.0)
            }
        }
    }

    /// `FoxPounceGoal.tick`: look at the target, tilt with the leap, bite
    /// within 2 blocks, or land face first in snow.
    fn pounce_tick<W: MobWorld + ?Sized>(&mut self, world: &W, events: &mut Vec<EntityEvent>) {
        let target = self.fox_target();
        if let Some(t) = target {
            self.set_look_at(t.pos + DVec3::Y * t.eye, 60.0, 30.0);
        }
        let dm = self.vel * f64::from(crate::entity::motion::TICK);
        if !self.fox.as_ref().unwrap().faceplanted {
            if dm.y * dm.y < f64::from(0.03_f32) && self.look.pitch != 0.0 {
                self.look.pitch = rot_lerp(0.2, self.look.pitch, 0.0);
            } else {
                let h = dm.with_y(0.0).length();
                // `jumping` is false by the goal's tick (`JumpControl`).
                let biased = dm.y;
                let len = (h * h + biased * biased).sqrt();
                if len > f64::from(1.0e-5_f32) {
                    let rotation = (-biased).signum() * (h / len).acos() * 180.0 / std::f64::consts::PI;
                    self.look.pitch = rotation as f32;
                }
            }
        }
        if let Some(t) = target
            && self.pos.distance(t.pos) <= 2.0
        {
            self.fox_bite(t, events);
        } else if self.look.pitch > 0.0
            && self.on_ground
            && dm.y as f32 != 0.0
            && world
                .block(self.pos.floor().as_ivec3())
                .is_some_and(|b| crate::world::overworld_blocks::snow_layers(b).is_some())
        {
            self.look.pitch = 60.0;
            let s = self.fox.as_mut().unwrap();
            s.target = None;
            s.faceplanted = true;
        }
    }

    /// v1.0 gap Track 2f: `StrollThroughVillageGoal.tick`: with no path and
    /// `wantedPos` more than 10 away, a path at speed 1 to the surface 10
    /// blocks toward a point 60% of the way there, else to a random surface
    /// spot within 8 (`moveRandomly`).
    fn village_stroll_tick<W: MobWorld + ?Sized>(&mut self, world: &W, rng: &mut Rng, wanted: IVec3) {
        if !self.nav.is_done() || closer_to_centre(wanted, self.pos, 10.0) {
            return;
        }
        let speed = self.goal_speed(1.0);
        let far = wanted.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        let mid = (self.pos - far) * 0.4 + far;
        let to = (mid - self.pos).normalize_or_zero() * 10.0 + self.pos;
        let surface = |x: i32, z: i32| world.surface(x, z).map(|y| IVec3::new(x, y + 1, z));
        let to = to.floor().as_ivec3();
        let reaches =
            surface(to.x, to.z).is_some_and(|p| self.walk_to(world, p, 0, speed, false) || self.nav.path.is_some());
        if !reaches {
            let here = self.pos.floor().as_ivec3();
            let (dx, dz) = (rng.next_int(16) as i32 - 8, rng.next_int(16) as i32 - 8);
            if let Some(p) = surface(here.x + dx, here.z + dz) {
                self.walk_to(world, p, 0, speed, false);
            }
        }
    }

    /// `MoveToBlockGoal.findNearestBlock` (search range 12, vertical 1):
    /// rings outward from the fox, one block down, level, then two down.
    fn nearest_berries<W: MobWorld + ?Sized>(&self, world: &W) -> Option<IVec3> {
        let at = self.pos.floor().as_ivec3();
        let next = |v: i32| if v > 0 { -v } else { 1 - v };
        let mut k = 0;
        while k <= 1 {
            for l in 0..12 {
                let mut m = 0;
                while m <= l {
                    let mut n = if m < l && m > -l { l } else { 0 };
                    while n <= l {
                        let p = at + IVec3::new(m, k - 1, n);
                        if self.within_home(p) && world.block(p).is_some_and(ripe_berries) {
                            return Some(p);
                        }
                        n = next(n);
                    }
                    m = next(m);
                }
            }
            k = next(k);
        }
        None
    }

    /// `FoxEatBerriesGoal.onReachedTarget` (with `mobGriefing`): a ripe bush
    /// gives one to three berries (one more at age 3), the first into an
    /// empty mouth, and goes back to age 1; glow berries drop off the vine.
    fn eat_berries<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        cell: IVec3,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) {
        use crate::{inventory::Stack, item::Item, world::overworld_blocks as ob};
        if !self.griefing {
            return;
        }
        let Some(b) = world.block(cell) else { return };
        let pos = cell.as_dvec3() + 0.5;
        if let Some(age) = ob::berry_age(b).filter(|&a| a >= 2) {
            let mut count = 1 + rng.next_int(2) as u8 + u8::from(age == 3);
            if let Some(a) = self.animal.as_mut().filter(|a| a.mouth.is_none()) {
                a.mouth = Some(Stack::new(Item::SWEET_BERRIES, 1));
                a.mouth_time = 0.0;
                count -= 1;
            }
            if count > 0 {
                events.push(EntityEvent::DropEquipment { stack: Stack::new(Item::SWEET_BERRIES, count), pos });
            }
            // R11e: `SWEET_BERRY_BUSH_PICK_BERRIES` at the fox (1, 1) and
            // `gameEvent(BLOCK_CHANGE, fox)`.
            use crate::event_cues::Cue;
            events.push(EntityEvent::Sound {
                sound: MobSound::EventWith(Cue::SweetBerryBushPickBerries, 1000, 1000),
                pos: self.pos,
            });
            events.push(EntityEvent::AnimalBlock { cell, from: b, to: ob::berry_bush(1), by: Some(self.uid) });
        } else if glow_berries(b) {
            // R11e: `CaveVines.use`: the berry, `CAVE_VINES_PICK_BERRIES` at
            // the vine, `gameEvent(BLOCK_CHANGE, fox)`.
            events.push(EntityEvent::DropEquipment { stack: Stack::new(Item::GLOW_BERRIES, 1), pos });
            let cue = crate::event_cues::Cue::CaveVinesPickBerries;
            events.push(EntityEvent::Sound { sound: MobSound::Event(cue), pos });
            // v1.2 Track 8: a head keeps its age.
            let to = crate::world::plant_ages::with_berries(b, false).unwrap_or(b);
            events.push(EntityEvent::AnimalBlock { cell, from: b, to, by: Some(self.uid) });
        }
    }

    /// `doHurtTarget` with the fox's 2 attack damage.
    fn fox_bite(&mut self, t: Prey, events: &mut Vec<EntityEvent>) {
        let flat = (t.pos - self.pos).with_y(0.0);
        self.attack_anim = 0.3;
        if let Some(player) = t.player {
            // v1.0 gap Track 2g: biting the player it defends against
            // (`Mob.doHurtTarget`: 2 damage, Java's melee knockback).
            let dir = flat.normalize_or(DVec3::X);
            let yaw = (-dir.x).atan2(dir.z).to_degrees() as f32;
            let extra = crate::knockback::attack_strength(self.attack_knockback(), 0, false);
            events.push(EntityEvent::PlayerHit {
                java: Some(crate::knockback::Hit::melee(self.pos, t.pos, yaw, extra)),
                player,
                damage: 2.0,
                knockback: (dir * 6.0 + DVec3::Y * 5.0).as_vec3(),
                cause: self.melee_attack().1,
            });
            events.push(EntityEvent::OwnerHurt { player, attacker: self.uid });
            return;
        }
        events.push(EntityEvent::MobHit {
            target: t.uid,
            attacker: self.uid,
            damage: 2.0,
            knockback: flat.normalize_or_zero() * 8.0,
            melee: true,
        });
    }
}

/// `CaveVines.hasGlowBerries`: the cave vine states with berries (heads
/// of every age, v1.2 Track 8).
fn glow_berries(b: Block) -> bool {
    crate::world::plant_ages::has_berries(b)
}

/// `FoxEatBerriesGoal.isValidTarget`: a sweet berry bush of age 2 or more,
/// or a cave vine with glow berries.
fn ripe_berries(b: Block) -> bool {
    crate::world::overworld_blocks::berry_age(b).is_some_and(|a| a >= 2) || glow_berries(b)
}

/// `PerchAndSearchGoal.resetLook`: a random direction and
/// `adjustedTickDelay(80 + nextInt(20))` full updates.
fn perch_look(rng: &mut Rng) -> ((f64, f64), i32) {
    let a = std::f64::consts::TAU * f64::from(rng.next_f32());
    ((a.cos(), a.sin()), adjusted(80 + rng.next_int(20) as i32))
}

/// The fox's own goals the shared selector runs through `fox_can_use`
/// and its siblings.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Candidate {
    Stalk,
    Pounce,
    Shelter,
    Melee,
    Sleep,
    VillageStroll,
    Berries,
    Leap,
    Items,
    Perch,
}

/// R11e: the fox's own goals ([`S::Own`]).
pub(super) const FLOAT: u8 = 0;
pub(super) const CLIMB: u8 = 1;
pub(super) const FACEPLANT: u8 = 2;
pub(super) const STALK: u8 = 3;
pub(super) const POUNCE: u8 = 4;
pub(super) const SHELTER: u8 = 5;
pub(super) const MELEE: u8 = 6;
pub(super) const SLEEP: u8 = 7;
pub(super) const VILLAGE: u8 = 8;
pub(super) const BERRIES: u8 = 9;
pub(super) const LEAP: u8 = 10;
pub(super) const ITEMS: u8 = 11;
pub(super) const PERCH: u8 = 12;

/// The candidate behind own goal `i`.
fn candidate(i: u8) -> Option<Candidate> {
    Some(match i {
        STALK => Candidate::Stalk,
        POUNCE => Candidate::Pounce,
        SHELTER => Candidate::Shelter,
        MELEE => Candidate::Melee,
        SLEEP => Candidate::Sleep,
        VILLAGE => Candidate::VillageStroll,
        BERRIES => Candidate::Berries,
        LEAP => Candidate::Leap,
        ITEMS => Candidate::Items,
        PERCH => Candidate::Perch,
        _ => return None,
    })
}

/// The own goal a running state belongs to.
fn own_of(r: Running) -> u8 {
    match r {
        Running::Faceplant { .. } => FACEPLANT,
        Running::Stalk => STALK,
        Running::Pounce => POUNCE,
        Running::Shelter => SHELTER,
        Running::Melee { .. } => MELEE,
        Running::Sleep => SLEEP,
        Running::VillageStroll { .. } => VILLAGE,
        Running::Berries { .. } => BERRIES,
        Running::Leap => LEAP,
        Running::Items => ITEMS,
        Running::Perch { .. } => PERCH,
    }
}

/// R11e: `Fox.registerGoals` in registration order (`goals::FOX` is panic,
/// breed, the three avoid goals, follow parent, stroll). Flags from each
/// goal's `setFlags`: `MoveToBlockGoal`, `MeleeAttackGoal` and the jump
/// goals tick every update; `FoxPounceGoal` can't be interrupted.
pub(super) const FOX: &[Reg] = &[
    r(every_tick(0, JUMP), S::Own(FLOAT)),
    r(every_tick(0, JUMP), S::Own(CLIMB)),
    r(spec(1, LOOK | JUMP | MOVE), S::Own(FACEPLANT)),
    r(spec(2, MOVE), S::Table(0)),
    r(spec(3, MOVE | LOOK), S::Table(1)),
    r(spec(4, MOVE), S::Table(2)),
    r(spec(4, MOVE), S::Table(3)),
    r(spec(4, MOVE), S::Table(4)),
    r(spec(5, MOVE | LOOK), S::Own(STALK)),
    r(Spec { priority: 6, flags: MOVE | JUMP, interruptable: false, every_tick: false }, S::Own(POUNCE)),
    r(spec(6, MOVE), S::Own(SHELTER)),
    r(every_tick(7, MOVE | LOOK), S::Own(MELEE)),
    r(spec(7, MOVE | LOOK | JUMP), S::Own(SLEEP)),
    r(spec(8, 0), S::Table(5)),
    r(spec(9, MOVE), S::Own(VILLAGE)),
    r(every_tick(10, MOVE | JUMP), S::Own(BERRIES)),
    r(spec(10, JUMP | MOVE), S::Own(LEAP)),
    r(spec(11, MOVE), S::Table(6)),
    r(spec(11, MOVE), S::Own(ITEMS)),
    r(spec(12, LOOK), S::Look(0)),
    r(spec(13, MOVE | LOOK), S::Own(PERCH)),
];

#[cfg(test)]
mod tests;
