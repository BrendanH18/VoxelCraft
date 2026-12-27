//! PhantomSpawner and phantom flight, originally based on Java 26.3.
use super::mob::selector::{self, Host, MOVE, Selector, Spec, reduced, spec};
use super::{Ctx, Entities, EntityEvent, Mob, MobKind, MobWorld, PlayerId, Rng, Target};
use crate::{physics, world::terrain::Dimension};
use glam::DVec3;
use serde_json::{Value, json};

/// v1.2 Track 2c: `Phantom.registerGoals` on the shared
/// [`selector`](super::mob::selector), in registration order:
///
/// | Priority | Goal | Flags |
/// | --- | --- | --- |
/// | 1 | `PhantomAttackStrategyGoal` | – |
/// | 2 | `PhantomSweepAttackGoal` | `MOVE` |
/// | 3 | `PhantomCircleAroundAnchorGoal` | `MOVE` |
///
/// and its target selector's `PhantomAttackPlayerTargetGoal` (1, no flags).
/// None of them `requiresUpdateEveryTick`, so they tick on the selectors'
/// full updates only; `PhantomMoveControl` steers every tick.
pub(crate) const GOALS: [Goal; 3] = [Goal::Strategy, Goal::Sweep, Goal::Circle];
pub(crate) const GOAL_SPECS: [Spec; 3] = [spec(1, 0), spec(2, MOVE), spec(3, MOVE)];
/// `targetSelector.addGoal(1, PhantomAttackPlayerTargetGoal)`.
pub(crate) const TARGET_SPECS: [Spec; 1] = [spec(1, 0)];

/// The phantom's goals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Goal {
    /// `PhantomAttackStrategyGoal`.
    Strategy,
    /// `PhantomSweepAttackGoal`.
    Sweep,
    /// `PhantomCircleAroundAnchorGoal`.
    Circle,
}

/// `Phantom.AttackPhase`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Phase {
    #[default]
    Circle,
    Swoop,
}

#[derive(Clone, Debug)]
pub struct State {
    pub size: u8,
    /// `anchorPoint` (a block position's lower corner).
    pub anchor: DVec3,
    /// `attackPhase == SWOOP`.
    pub swooping: bool,
    /// A cat's box meets this phantom's grown by 16, sensed each update
    /// for `PhantomSweepAttackGoal`'s cat search.
    pub cat_near: bool,
    /// R16b: the sweep's cat search found cats, which hiss
    /// (`PhantomSweepAttackGoal.canContinueToUse`'s `Cat.hiss`).
    pub cat_scare: bool,
    /// `Mob.target`.
    target: Option<PlayerId>,
    /// v1.2 Track 2c: the goal and target selectors.
    sel: Selector,
    tsel: Selector,
    /// `PhantomAttackStrategyGoal.nextSweepTick`.
    next_sweep: i32,
    /// `PhantomAttackPlayerTargetGoal.nextScanTick`.
    scan: i32,
    /// `PhantomSweepAttackGoal.catSearchTick` and `isScaredOfCat`.
    cat_search: u32,
    scared_of_cat: bool,
    /// `PhantomCircleAroundAnchorGoal`'s `distance`, `height`, `angle` and
    /// `clockwise`.
    radius: f64,
    height: f64,
    angle: f64,
    clockwise: f64,
    /// `moveTargetPoint`.
    point: DVec3,
    /// `PhantomMoveControl.speed`.
    speed: f64,
    clock: f64,
    /// `horizontalCollision` from the last move.
    collision: bool,
    /// R16c: `tickCount`, for its wing beat's `PHANTOM_FLAP` (v1.2 Track
    /// 2c: and the selectors' full updates). Not saved.
    ticks: u32,
}
impl State {
    pub fn new(pos: DVec3) -> Self {
        Self {
            size: 0,
            anchor: pos.floor() + DVec3::Y * 5.,
            swooping: false,
            cat_near: false,
            cat_scare: false,
            target: None,
            sel: Selector::default(),
            tsel: Selector::default(),
            next_sweep: 0,
            // `nextScanTick = reducedTickDelay(20)`.
            scan: reduced(20),
            cat_search: 0,
            scared_of_cat: false,
            radius: 0.,
            height: 0.,
            angle: 0.,
            clockwise: 0.,
            // `moveTargetPoint` until the circle goal starts on the first
            // update.
            point: pos,
            speed: 0.1,
            clock: 0.,
            collision: false,
            ticks: 0,
        }
    }
    pub fn save(&self) -> Value {
        json!({"size":self.size,"anchor":self.anchor.to_array()})
    }
    pub fn load(&mut self, v: &Value) {
        self.size = v["size"].as_u64().unwrap_or(0).min(64) as u8;
        if let Some(a) = v["anchor"].as_array().filter(|a| a.len() == 3) {
            let p = DVec3::new(a[0].as_f64().unwrap_or(0.), a[1].as_f64().unwrap_or(0.), a[2].as_f64().unwrap_or(0.));
            if p.is_finite() {
                self.anchor = p;
            }
        }
    }
    /// `attackPhase`.
    fn phase(&self) -> Phase {
        if self.swooping { Phase::Swoop } else { Phase::Circle }
    }
    fn set_phase(&mut self, phase: Phase) {
        self.swooping = phase == Phase::Swoop;
    }
    /// `Mob.getTarget`.
    #[cfg(test)]
    pub(crate) fn target(&self) -> Option<PlayerId> {
        self.target
    }
    /// Whether goal `i` of [`GOALS`] runs.
    #[cfg(test)]
    pub(crate) fn running(&self, goal: Goal) -> bool {
        GOALS.iter().position(|&g| g == goal).is_some_and(|i| self.sel.running(i))
    }
    /// Whether the target goal runs.
    #[cfg(test)]
    pub(crate) fn targeting(&self) -> bool {
        self.tsel.running(0)
    }
    /// `PhantomCircleAroundAnchorGoal.selectNext`.
    fn select_next(&mut self) {
        self.angle += self.clockwise * f64::from(15f32.to_radians());
        let (a, r) = (self.angle as f32, self.radius as f32);
        self.point = self.anchor
            + DVec3::new(f64::from(r * a.cos()), f64::from(-4.0 + self.height as f32), f64::from(r * a.sin()));
    }
}

impl Entities {
    pub(super) fn spawn_phantoms<W: MobWorld + ?Sized>(&mut self, dt: f64, w: &W, c: &Ctx) {
        if !c.spawning || !self.monster_spawning || !self.phantom_spawning || c.dimension != Dimension::Overworld {
            return;
        }
        self.phantom_clock += dt * 20.;
        while self.phantom_clock >= 1. {
            self.phantom_clock -= 1.;
            self.phantom_next -= 1;
            if self.phantom_next > 0 {
                continue;
            }
            self.phantom_next += (60 + self.rng.next_int(60) as i32) * 20;
            if c.spawn_light.sky_darken < 5 {
                continue;
            }
            for t in c.players.iter().filter(|t| !t.spectator) {
                let cell = t.pos.floor().as_ivec3();
                // Java 26.4.1 `PhantomSpawner.tick` calls `BlockAndLightGetter.canSeeSky`
                // at the player's feet. Ordinary glass lets full skylight through.
                if cell.y < w.sea_level() || w.sky_light_level(cell) != Some(15) {
                    continue;
                }
                let local = self.local_difficulty_at(t.pos);
                if local <= self.rng.next_f32() * 3.
                    || self.rng.next_int(t.time_since_rest.clamp(1, i32::MAX as u32)) < 72000
                {
                    continue;
                }
                let p = cell
                    + glam::IVec3::new(
                        self.rng.next_int(21) as i32 - 10,
                        20 + self.rng.next_int(15) as i32,
                        self.rng.next_int(21) as i32 - 10,
                    );
                let Some(b) = w.block(p) else {
                    continue;
                };
                if !super::monster_spawns::valid_empty_cell(b, MobKind::Phantom) {
                    continue;
                }
                let count = 1 + self.rng.next_int(u32::from(self.difficulty.id()) + 1);
                for _ in 0..count {
                    self.spawn(MobKind::Phantom, p.as_dvec3() + DVec3::new(0.5, 0., 0.5));
                }
            }
        }
    }
    /// v1.2 Track 2c: what `PhantomSweepAttackGoal`'s cat search finds: a
    /// living cat whose box meets the phantom's grown by 16
    /// (`getEntitiesOfClass(Cat, inflate(16), ENTITY_STILL_ALIVE)`).
    pub(super) fn sense_phantoms(&mut self) {
        let cats: Vec<_> = self.mobs.iter().filter(|m| m.kind == MobKind::Cat && m.alive()).map(|m| m.aabb()).collect();
        for m in &mut self.mobs {
            if m.phantom.is_none() {
                continue;
            }
            let (lo, hi) = m.aabb();
            let (lo, hi) = (lo - DVec3::splat(16.), hi + DVec3::splat(16.));
            let near = cats.iter().any(|(a, b)| a.cmplt(hi).all() && b.cmpgt(lo).all());
            m.phantom.as_mut().unwrap().cat_near = near;
        }
    }
}
impl Mob {
    /// One phantom update in whole Java ticks: `Phantom.tick`'s wing beat,
    /// `Mob.serverAiStep`'s target selector and goal selector (v1.2 Track
    /// 2c), then `PhantomMoveControl` and `travelFlying`.
    pub(super) fn phantom_flight<W: MobWorld + ?Sized>(
        &mut self,
        dt: f64,
        w: &W,
        c: &Ctx,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) {
        let mut s = self.phantom.take().unwrap();
        s.clock += dt;
        while s.clock >= 0.05 - 1e-9 {
            s.clock -= 0.05;
            if !self.alive() {
                break;
            }
            let full = selector::full_update(s.ticks, self.uid);
            // R16c: `Phantom.tick`: a flap (`0.95 + r × 0.05` volume and
            // pitch) as the wing beat's cosine, offset by `getId() * 3`,
            // falls through 0.
            s.ticks = s.ticks.wrapping_add(1);
            let beat = |t: u32| {
                ((self.uid.wrapping_mul(3).wrapping_add(t)) as f32 * 7.448451_f32.to_radians() + std::f32::consts::PI)
                    .cos()
            };
            if beat(s.ticks) > 0.0 && beat(s.ticks + 1) <= 0.0 {
                let sound = super::MobSound::Event(crate::event_cues::Cue::PhantomFlap);
                events.push(EntityEvent::Sound { sound, pos: self.pos });
            }
            // `Mob.serverAiStep`: the target selector, then the goals.
            let (mut tsel, mut sel) = (s.tsel, s.sel);
            let mut host = Goals { m: self, s: &mut s, w, c, rng, events, targets: true };
            tsel.tick(&TARGET_SPECS, full, &mut host);
            host.targets = false;
            sel.tick(&GOAL_SPECS, full, &mut host);
            (s.tsel, s.sel) = (tsel, sel);
            self.phantom_move(w, &mut s);
        }
        self.phantom = Some(s);
    }

    /// `PhantomMoveControl.tick`: four degrees of turn a tick toward
    /// `moveTargetPoint`, the speed approaching 1.8 while aligned (within
    /// three degrees) and 0.2 while turning, a fifth of the way to the
    /// wanted motion; then `travelFlying`'s move and 0.91 drag.
    fn phantom_move<W: MobWorld + ?Sized>(&mut self, w: &W, s: &mut State) {
        if s.collision {
            self.yaw += std::f32::consts::PI;
            s.speed = 0.1;
        }
        let mut d = s.point - self.pos;
        let horizontal = d.with_y(0.).length();
        if horizontal <= 1e-5 {
            return;
        }
        let f = 1. - (d.y * 0.7).abs() / horizontal;
        d.x *= f;
        d.z *= f;
        let length = d.length();
        let desired = d.z.atan2(d.x) as f32;
        let delta = super::mob::wrap(desired - self.yaw);
        self.yaw += delta.clamp(-4f32.to_radians(), 4f32.to_radians());
        let aligned = delta.abs() < 3f32.to_radians();
        let speed = if aligned { 1.8 } else { 0.2 };
        let step = if aligned { 0.005 * 1.8 / s.speed } else { 0.025 };
        s.speed += (speed - s.speed).clamp(-step, step);
        self.head_pitch = (d.y.atan2(horizontal)) as f32;
        let wanted = DVec3::new(
            f64::from(self.yaw.cos()) * (d.x / length).abs(),
            self.head_pitch.sin() as f64 * (d.y / length).abs(),
            f64::from(self.yaw.sin()) * (d.z / length).abs(),
        ) * s.speed;
        let mut vel = self.vel / 20.;
        vel += (wanted - vel) * 0.2;
        let shape = self.kind.shape();
        let shape = physics::Shape::new(
            shape.half_width * (1. + f64::from(s.size) * 0.15),
            shape.height * (1. + f64::from(s.size) * 0.15),
        );
        let delta = vel;
        s.collision = {
            let context = Some(self.collision_context());
            physics::move_box_with(w, &mut self.pos, &mut vel, delta, shape, context, &self.solid_entities)
        }
        .horizontal;
        self.vel = vel * 0.91 * 20.;
        self.on_ground = false;
    }
}

/// The phantom's goals and target goal for one selector tick.
struct Goals<'a, W: MobWorld + ?Sized> {
    m: &'a mut Mob,
    s: &'a mut State,
    w: &'a W,
    c: &'a Ctx,
    rng: &'a mut Rng,
    events: &'a mut Vec<EntityEvent>,
    /// Ticking the target selector ([`TARGET_SPECS`]) rather than the goals.
    targets: bool,
}

impl<W: MobWorld + ?Sized> Goals<'_, W> {
    /// The target player, if still in the world.
    fn target(&self) -> Option<&Target> {
        let id = self.s.target?;
        self.c.players.iter().find(|t| t.id == id)
    }

    /// `canAttack(level, target, TargetingConditions.DEFAULT)`
    /// (`forCombat()`): alive, not a spectator, attackable (not creative)
    /// and in sight.
    fn can_attack(&self, t: &Target) -> bool {
        t.alive && !t.spectator && t.targetable && super::mob::line_of_sight(self.w, self.m.look_eye(), t.eye())
    }

    /// `PhantomAttackPlayerTargetGoal.canUse`: every
    /// `reducedTickDelay(60)` updates (the first after
    /// `reducedTickDelay(20)`), the highest player standing in the
    /// phantom's box grown by 16, 64, 16 who passes `forCombat().range(64)`.
    fn scan(&mut self) -> bool {
        if self.s.scan > 0 {
            self.s.scan -= 1;
            return false;
        }
        self.s.scan = reduced(60);
        let (lo, hi) = self.m.aabb();
        let grow = DVec3::new(16., 64., 16.);
        let (lo, hi) = (lo - grow, hi + grow);
        let c = self.c;
        let mut best: Option<&Target> = None;
        for t in &c.players {
            // `AABB.contains` is half-open.
            let inside = t.pos.cmpge(lo).all() && t.pos.cmplt(hi).all();
            let range = t.detection_range_for(64., MobKind::Phantom);
            if inside
                && t.pos.distance_squared(self.m.pos) <= range * range
                && self.can_attack(t)
                && best.is_none_or(|b| t.pos.y > b.pos.y)
            {
                best = Some(t);
            }
        }
        self.s.target = best.map(|t| t.id);
        best.is_some()
    }

    /// `PhantomAttackStrategyGoal.setAnchorAboveTarget`: 20 to 39 blocks
    /// above the target's block, at least one above sea level when below it.
    fn anchor_above_target(&mut self) {
        let Some(pos) = self.target().map(|t| t.pos) else { return };
        let mut anchor = pos.floor() + DVec3::Y * f64::from(20 + self.rng.next_int(20) as i32);
        let sea = self.w.sea_level();
        if anchor.y < f64::from(sea) {
            anchor.y = f64::from(sea + 1);
        }
        self.s.anchor = anchor;
    }

    /// `PhantomSweepAttackGoal.canContinueToUse`: a living target that is
    /// no spectator nor creative, still swooping, and no cat found by the
    /// search every 20 ticks (which makes the cats hiss).
    fn sweep_can_continue(&mut self) -> bool {
        let attackable = self.target().is_some_and(|t| t.alive && !t.spectator && t.targetable);
        if !attackable || self.s.phase() != Phase::Swoop {
            return false;
        }
        if self.s.ticks > self.s.cat_search {
            self.s.cat_search = self.s.ticks.wrapping_add(20);
            if self.s.cat_near {
                self.s.cat_scare = true;
            }
            self.s.scared_of_cat = self.s.cat_near;
        }
        !self.s.scared_of_cat
    }

    /// `PhantomSweepAttackGoal.tick`: aim at the target's middle; touching
    /// it (the phantom's box grown by 0.2) bites and circles again, as a
    /// wall or a recent hurt does.
    fn sweep_tick(&mut self) {
        let Some(t) = self.target().copied() else { return };
        self.s.point = t.pos + DVec3::Y * (t.shape.height * 0.5);
        let (a, b) = self.m.aabb();
        let (p, q) = t.shape.aabb(t.pos);
        if (b + DVec3::splat(0.2)).cmpgt(p).all() && (a - DVec3::splat(0.2)).cmplt(q).all() {
            let m = &*self.m;
            self.events.push(EntityEvent::PlayerHit {
                // v1.0 second gap round R12: `Mob.doHurtTarget`:
                // `hurtServer`'s push away from the phantom, and no
                // extra (its `attack_knockback` is 0).
                java: Some(crate::knockback::Hit::melee(m.pos, t.pos, 0.0, 0.0)),
                player: t.id,
                damage: (6. + f32::from(self.s.size) + m.effects.attack_bonus()).max(0.),
                knockback: (t.pos - m.pos).normalize_or_zero().as_vec3() * 4.,
                cause: crate::simulation::damage::Cause::mob("was slain by a phantom"),
            });
            self.events.push(EntityEvent::OwnerHurt { player: t.id, attacker: m.uid });
            // R16c: level event 1039, `PHANTOM_BITE` (0.3, 0.9–1.0).
            let sound = super::MobSound::Event(crate::event_cues::Cue::PhantomBite);
            self.events.push(EntityEvent::Sound { sound, pos: m.pos.floor() + DVec3::splat(0.5) });
            self.s.set_phase(Phase::Circle);
        } else if self.s.collision || self.m.hurt > 0. {
            self.s.set_phase(Phase::Circle);
        }
    }

    /// `PhantomCircleAroundAnchorGoal.start`.
    fn circle_start(&mut self) {
        self.s.radius = f64::from(5.0 + self.rng.next_f32() * 10.0);
        self.s.height = f64::from(-4.0 + self.rng.next_f32() * 9.0);
        self.s.clockwise = if self.rng.chance(0.5) { 1. } else { -1. };
        self.s.select_next();
    }

    /// `PhantomCircleAroundAnchorGoal.tick` (its rolls in
    /// `adjustedTickDelay`s: one in 175, 125 and 225 updates).
    fn circle_tick(&mut self) {
        let (rng, s) = (&mut *self.rng, &mut *self.s);
        if rng.next_int(reduced(350) as u32) == 0 {
            s.height = f64::from(-4.0 + rng.next_f32() * 9.0);
        }
        if rng.next_int(reduced(250) as u32) == 0 {
            s.radius += 1.;
            if s.radius > 15. {
                s.radius = 5.;
                s.clockwise = -s.clockwise;
            }
        }
        if rng.next_int(reduced(450) as u32) == 0 {
            s.angle = f64::from(rng.next_f32() * 2.0 * std::f32::consts::PI);
            s.select_next();
        }
        let pos = self.m.pos;
        if s.point.distance_squared(pos) < 4. {
            s.select_next();
        }
        let cell = pos.floor().as_ivec3();
        let air = |p: glam::IVec3| self.w.block(p).is_none_or(|b| b == crate::world::block::Block::AIR);
        if s.point.y < pos.y && !air(cell - glam::IVec3::Y) {
            s.height = s.height.max(1.);
            s.select_next();
        }
        if s.point.y > pos.y && !air(cell + glam::IVec3::Y) {
            s.height = s.height.min(-1.);
            s.select_next();
        }
    }
}

impl<W: MobWorld + ?Sized> Host for Goals<'_, W> {
    fn can_use(&mut self, goal: usize) -> bool {
        if self.targets {
            return self.scan();
        }
        match GOALS[goal] {
            Goal::Strategy => self.target().is_some_and(|t| self.can_attack(t)),
            Goal::Sweep => self.s.target.is_some() && self.s.phase() == Phase::Swoop,
            Goal::Circle => self.s.target.is_none() || self.s.phase() == Phase::Circle,
        }
    }
    fn can_continue(&mut self, goal: usize) -> bool {
        if self.targets {
            return self.target().is_some_and(|t| self.can_attack(t));
        }
        match GOALS[goal] {
            Goal::Sweep => self.sweep_can_continue(),
            _ => self.can_use(goal),
        }
    }
    fn start(&mut self, goal: usize) {
        if self.targets {
            return;
        }
        match GOALS[goal] {
            Goal::Strategy => {
                self.s.next_sweep = reduced(10);
                self.s.set_phase(Phase::Circle);
                self.anchor_above_target();
            }
            Goal::Sweep => {}
            Goal::Circle => self.circle_start(),
        }
    }
    fn stop(&mut self, goal: usize) {
        if self.targets {
            return;
        }
        match GOALS[goal] {
            // The anchor climbs to 10 to 29 above the `MOTION_BLOCKING`
            // heightmap at its column (falling back to the world's bottom in
            // an unloaded or empty column, as `Level.getHeightmapPos` does).
            Goal::Strategy => {
                let a = self.s.anchor.floor().as_ivec3();
                let top = self.w.motion_blocking_height(a.x, a.z);
                self.s.anchor.y = f64::from(top + 10 + self.rng.next_int(20) as i32);
            }
            Goal::Sweep => {
                self.s.target = None;
                self.s.set_phase(Phase::Circle);
            }
            Goal::Circle => {}
        }
    }
    fn tick(&mut self, goal: usize) {
        if self.targets {
            return;
        }
        match GOALS[goal] {
            Goal::Strategy => {
                if self.s.phase() == Phase::Circle {
                    self.s.next_sweep -= 1;
                    if self.s.next_sweep <= 0 {
                        self.s.set_phase(Phase::Swoop);
                        self.anchor_above_target();
                        self.s.next_sweep = reduced((8 + self.rng.next_int(4) as i32) * 20);
                        // R16c: `PHANTOM_SWOOP` (10, `0.95 + r × 0.1`).
                        let sound = super::MobSound::Event(crate::event_cues::Cue::PhantomSwoop);
                        self.events.push(EntityEvent::Sound { sound, pos: self.m.pos });
                    }
                }
            }
            Goal::Sweep => self.sweep_tick(),
            Goal::Circle => self.circle_tick(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::terrain::SEA_LEVEL;
    use crate::{
        entity::Target,
        physics::test_util::Grid,
        session::PlayerSession,
        simulation::{difficulty::Difficulty, survival::Env},
    };
    fn context(rest: u32) -> Ctx {
        let mut t = Target::new(PlayerId(7), DVec3::new(0., 80., 0.), true);
        t.time_since_rest = rest;
        Ctx { spawning: true, ..Ctx::overworld(vec![t], 0.) }
    }
    #[test]
    fn phantom_spawner_obeys_rule_rest_threshold_and_reference_group_sizes() {
        let w = Grid::flat(64);
        let mut e = Entities::new(17);
        e.difficulty = Difficulty::Hard;
        e.clock_time = 2_000_000;
        for rest in [0, 1, 72000] {
            for _ in 0..100 {
                e.phantom_next = 0;
                e.spawn_phantoms(0.05, &w, &context(rest));
                assert!(e.mobs.is_empty());
            }
        }
        let mut max = 0;
        for _ in 0..100 {
            e.phantom_next = 0;
            e.spawn_phantoms(0.05, &w, &context(i32::MAX as u32));
            max = max.max(e.mobs.len());
            assert!(e.mobs.len() <= 4);
            for m in &e.mobs {
                assert!((100.0..=114.0).contains(&m.pos.y));
                assert_eq!(m.kind, MobKind::Phantom);
            }
            e.mobs.clear();
        }
        assert_eq!(max, 4);
        e.phantom_spawning = false;
        e.phantom_next = 300;
        for _ in 0..40 {
            e.spawn_phantoms(0.05, &w, &context(i32::MAX as u32));
        }
        assert_eq!(e.phantom_next, 300);
        assert!(e.mobs.is_empty());
    }

    #[test]
    fn phantom_spawner_requires_full_skylight_at_the_player() {
        use crate::world::{World, block::Block, lighting::flat_test_world, stone_blocks::TINTED_GLASS};
        use glam::IVec2;

        // Grid ignores roof edits for skylight. Load the full neighbourhood
        // for World::sky_light and replay the same spawn roll under each roof.
        let mut w = flat_test_world((-1..=1).flat_map(|x| (-1..=1).map(move |z| IVec2::new(x, z))), 63);
        let c = context(i32::MAX as u32);
        let cell = c.players[0].pos.floor().as_ivec3();
        let roof = cell + glam::IVec3::Y * 10;
        let spawns = |world: &World| {
            let mut e = Entities::new(17);
            e.difficulty = Difficulty::Hard;
            e.clock_time = 2_000_000;
            e.spawn_phantoms(0.05, world, &c);
            !e.mobs.is_empty()
        };
        for (block, sky, expected) in [(Block::STONE, 14, false), (TINTED_GLASS, 14, false), (Block::GLASS, 15, true)] {
            assert!(w.set_block(roof, block));
            assert_eq!(w.world_surface(cell.x, cell.z), Some(roof.y));
            assert_eq!(w.sky_light(cell), Some(sky), "{block:?}");
            assert_eq!(spawns(&w), expected, "{block:?}");
        }

        // The entire spawn range remains loaded, but the skylight is unknown.
        w.unload_test_column(IVec2::ONE);
        assert_eq!(w.sky_light(cell), None);
        assert!(!spawns(&w));
    }

    #[test]
    fn rest_clock_advances_per_tick_and_sleep_resets_it() {
        let mut s = PlayerSession::new(PlayerId(8), DVec3::ZERO);
        for _ in 0..60 {
            s.vitals.tick(0.05, &Env::default(), true);
        }
        assert_eq!(s.vitals.time_since_rest, 60);
        s.begin_sleep(None, DVec3::ZERO);
        assert_eq!(s.vitals.time_since_rest, 0);
    }
    #[test]
    fn phantom_size_anchor_and_membrane_drop_survive_the_shared_paths() {
        let mut e = Entities::new(8);
        e.spawn(MobKind::Phantom, DVec3::new(0., 100., 0.));
        let p = e.mobs[0].phantom.as_mut().unwrap();
        p.size = 7;
        p.anchor = DVec3::new(4., 120., 8.);
        let json = e.nether_mobs_to_string();
        let mut copy = Entities::new(1);
        copy.load_nether_mobs(&json);
        let p = copy.mobs[0].phantom.as_ref().unwrap();
        assert_eq!(p.size, 7);
        assert_eq!(p.anchor, DVec3::new(4., 120., 8.));
        assert!((copy.mobs[0].shape().height - 1.025).abs() < 1e-6);
        let mut drops = 0;
        for _ in 0..40 {
            e.drop_loot(MobKind::Phantom, DVec3::ZERO);
            drops += e.items.iter().filter(|i| i.stack.item == crate::item::Item::PHANTOM_MEMBRANE).count();
            e.items.clear();
        }
        assert!(drops > 0);
    }
    /// v1.2 Track 2c: `Phantom.registerGoals` (Java 26.3).
    #[test]
    fn phantom_goal_tables_match_register_goals() {
        assert_eq!(GOALS, [Goal::Strategy, Goal::Sweep, Goal::Circle]);
        let pf: Vec<_> = GOAL_SPECS.iter().map(|s| (s.priority, s.flags, s.every_tick, s.interruptable)).collect();
        assert_eq!(pf, [(1, 0, false, true), (2, MOVE, false, true), (3, MOVE, false, true)]);
        // `PhantomAttackPlayerTargetGoal` is a plain `Goal`: no flags.
        assert_eq!(TARGET_SPECS.map(|s| (s.priority, s.flags, s.every_tick)), [(1, 0, false)]);
        let s = State::new(DVec3::new(0.3, 70.0, 0.6));
        assert_eq!(s.scan, 10, "nextScanTick = reducedTickDelay(20)");
        assert_eq!(s.anchor, DVec3::new(0.0, 75.0, 0.0), "finalizeSpawn: blockPosition().above(5)");
    }

    /// Runs `ticks` Java ticks of one phantom.
    fn fly(m: &mut Mob, w: &Grid, c: &Ctx, rng: &mut Rng, ticks: u32, ev: &mut Vec<EntityEvent>) {
        for _ in 0..ticks {
            m.phantom_flight(0.05, w, c, rng, ev);
        }
    }

    /// The target goal scans after `reducedTickDelay(20)` updates, then
    /// every 30; it takes the highest player in sight within its box,
    /// never a creative one, and none through a wall.
    #[test]
    fn target_goal_scans_on_its_delay_and_takes_the_highest_player_in_sight() {
        let w = Grid::flat(64);
        let mut m = Mob::new(MobKind::Phantom, DVec3::new(0., 90., 0.), 0.);
        let low = Target::new(PlayerId(1), DVec3::new(3., 64., 0.), true);
        let high = Target::new(PlayerId(2), DVec3::new(-3., 70., 2.), true);
        let creative = Target::new(PlayerId(3), DVec3::new(0., 80., 0.), false);
        let far = Target::new(PlayerId(4), DVec3::new(30., 85., 0.), true);
        let mut c = context(0);
        c.players = vec![low, high, creative, far];
        let mut rng = Rng::new(5);
        let mut ev = Vec::new();
        // Ten full updates of `nextScanTick` (one every other tick).
        fly(&mut m, &w, &c, &mut rng, 18, &mut ev);
        assert_eq!(m.phantom.as_ref().unwrap().target(), None, "still counting down");
        fly(&mut m, &w, &c, &mut rng, 4, &mut ev);
        let s = m.phantom.as_ref().unwrap();
        assert_eq!(s.target(), Some(PlayerId(2)), "the highest attackable player in the box");
        assert!(s.targeting() && s.running(Goal::Strategy));
        // A wall between them: no target for the strategy goal, which
        // stops; the target goal lets go too.
        let mut walled = Grid::flat(64);
        for x in -10..=10 {
            for z in -10..=10 {
                walled.set(glam::IVec3::new(x, 85, z), crate::world::block::Block::STONE);
            }
        }
        let mut m = Mob::new(MobKind::Phantom, DVec3::new(0., 90., 0.), 0.);
        fly(&mut m, &walled, &c, &mut rng, 40, &mut ev);
        assert_eq!(m.phantom.as_ref().unwrap().target(), None, "no line of sight, no target");
    }

    /// The strategy goal circles above the target for five updates, then
    /// swoops (with `PHANTOM_SWOOP`); the sweep bites the player and ends,
    /// which drops the target, and the phantom circles its anchor again.
    #[test]
    fn swoop_hits_target_then_returns_to_circling() {
        let w = Grid::flat(64);
        let mut m = Mob::new(MobKind::Phantom, DVec3::new(0., 72., 0.), 0.);
        let c = context(90000);
        let mut rng = Rng::new(3);
        let mut ev = Vec::new();
        fly(&mut m, &w, &c, &mut rng, 22, &mut ev);
        let s = m.phantom.as_ref().unwrap();
        assert_eq!(s.target(), Some(PlayerId(7)));
        assert!(s.running(Goal::Strategy) && s.running(Goal::Circle) && !s.swooping);
        assert!((100.0..120.0).contains(&s.anchor.y), "20 to 39 above the target: {}", s.anchor.y);
        let mut swooped = false;
        let mut hit = None;
        for t in 0..400 {
            ev.clear();
            fly(&mut m, &w, &c, &mut rng, 1, &mut ev);
            let s = m.phantom.as_ref().unwrap();
            swooped |= s.swooping && s.running(Goal::Sweep);
            if ev.iter().any(|e| matches!(e, EntityEvent::PlayerHit { player: PlayerId(7), damage: 6., .. })) {
                hit = Some(t);
                break;
            }
        }
        assert!(swooped && hit.is_some(), "the swoop reaches the player");
        // The sweep stops on the next update, dropping the target; the
        // strategy goal stops on the one after.
        fly(&mut m, &w, &c, &mut rng, 4, &mut ev);
        let s = m.phantom.as_ref().unwrap();
        assert!(!s.swooping && s.target().is_none() && !s.running(Goal::Sweep));
        assert!(s.running(Goal::Circle) && !s.running(Goal::Strategy));
    }

    /// A cat near a swooping phantom ends the swoop at the next search and
    /// makes the cats hiss; with no target the phantom only circles.
    #[test]
    fn cats_end_a_swoop_and_hiss() {
        let w = Grid::flat(64);
        let c = context(90000);
        let mut rng = Rng::new(11);
        let mut ev = Vec::new();
        let mut m = Mob::new(MobKind::Phantom, DVec3::new(0., 72., 0.), 0.);
        // Wait for the swoop to begin.
        for _ in 0..400 {
            fly(&mut m, &w, &c, &mut rng, 1, &mut ev);
            if m.phantom.as_ref().unwrap().running(Goal::Sweep) {
                break;
            }
        }
        assert!(m.phantom.as_ref().unwrap().running(Goal::Sweep));
        m.phantom.as_mut().unwrap().cat_near = true;
        fly(&mut m, &w, &c, &mut rng, 2, &mut ev);
        let s = m.phantom.as_ref().unwrap();
        assert!(s.cat_scare, "the cats hiss");
        assert!(!s.running(Goal::Sweep) && s.target().is_none() && !s.swooping);
        // Cats sensed by box: a cat 17 blocks away still meets the box
        // grown by 16 (the phantom is 0.9 wide).
        let mut e = Entities::new(2);
        e.spawn(MobKind::Phantom, DVec3::new(0., 80., 0.));
        e.spawn(MobKind::Cat, DVec3::new(16.6, 80., 0.));
        e.sense_phantoms();
        assert!(e.mobs[0].phantom.as_ref().unwrap().cat_near);
        e.mobs[1].pos.x = 18.0;
        e.sense_phantoms();
        assert!(!e.mobs[0].phantom.as_ref().unwrap().cat_near);
    }

    /// `setAnchorAboveTarget` lifts an anchor below sea level to one above
    /// it, and the strategy goal's `stop` sets the anchor 10 to 29 above
    /// the `MOTION_BLOCKING` height of its column.
    #[test]
    fn anchor_rules_follow_the_strategy_goal() {
        let w = Grid::flat(0);
        let mut m = Mob::new(MobKind::Phantom, DVec3::new(0., 30., 0.), 0.);
        let mut c = context(90000);
        c.players[0].pos = DVec3::new(0., 1., 0.);
        let mut rng = Rng::new(9);
        let mut ev = Vec::new();
        fly(&mut m, &w, &c, &mut rng, 22, &mut ev);
        let s = m.phantom.as_ref().unwrap();
        assert!(s.running(Goal::Strategy));
        assert!(s.anchor.y == f64::from(SEA_LEVEL + 1), "below sea level the anchor goes to sea level + 1");
        // The player turns creative: the strategy goal stops.
        c.players[0].targetable = false;
        fly(&mut m, &w, &c, &mut rng, 2, &mut ev);
        let s = m.phantom.as_ref().unwrap();
        assert!(!s.running(Goal::Strategy));
        assert!((10.0..30.0).contains(&s.anchor.y), "above the ground's heightmap: {}", s.anchor.y);
    }

    #[test]
    fn stopping_the_strategy_above_a_tall_roof_uses_the_tagged_height() {
        let mut w = Grid::flat(0);
        let mut m = Mob::new(MobKind::Phantom, DVec3::new(0., 90., 0.), 0.);
        let mut c = context(90000);
        let mut rng = Rng::new(9);
        fly(&mut m, &w, &c, &mut rng, 22, &mut Vec::new());
        let anchor = m.phantom.as_ref().unwrap().anchor.floor().as_ivec3();
        w.set(anchor.with_y(207), crate::world::block::Block::LEAVES.with_water(true));
        w.set(anchor.with_y(250), crate::world::overworld_blocks::snow_layer(8));
        c.players[0].targetable = false;
        fly(&mut m, &w, &c, &mut rng, 2, &mut Vec::new());
        let y = m.phantom.as_ref().unwrap().anchor.y;
        assert!((218.0..238.0).contains(&y), "10 to 29 above 208, got {y}");
    }
}
