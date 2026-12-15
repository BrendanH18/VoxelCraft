//! Java 26.3 polar bear targeting, persistent anger and family sensing.
use super::{Ctx, Entities, MobKind, MobWorld, PlayerId, Rng, nether::Foe};
use crate::{physics::Shape, simulation::difficulty::Difficulty};
use glam::DVec3;
use serde_json::{Value, json};
#[derive(Clone, Copy, Debug)]
pub(super) struct Aim {
    pub foe: Foe,
    pub pos: DVec3,
    pub shape: Shape,
    /// The target's eye height (Track 2d: `getEyeY`).
    pub eye: f64,
}
#[derive(Clone, Debug)]
pub struct State {
    pub standing: bool,
    pub animation: f32,
    pub(super) angry_at: Option<Foe>,
    pub(super) anger_end: i64,
    pub(super) current: Option<Aim>,
    pub(super) pending: Option<Foe>,
    pub(super) unseen: u16,
    pub(super) warning: u16,
    carry: f64,
    /// R11c: the target selector (never saved, as in Java), the last hurt
    /// (`getLastHurtByMob` and its timestamp) and the one
    /// `HurtByTargetGoal` took, a target goal's find, and the running
    /// goal's own target and unseen memory.
    tsel: super::mob::selector::Selector,
    hurt: Option<(Foe, u32)>,
    hurt_seen: u32,
    found: Option<Foe>,
    goal_target: Option<Foe>,
    memory: u16,
    /// R11e: `ResetUniversalAngerTargetGoal.lastHurtByPlayerTimestamp`.
    reset_seen: u32,
}
impl Default for State {
    fn default() -> Self {
        Self {
            standing: false,
            animation: 0.0,
            angry_at: None,
            anger_end: -1,
            current: None,
            pending: None,
            unseen: 0,
            warning: 0,
            carry: 0.0,
            tsel: Default::default(),
            hurt: None,
            hurt_seen: 0,
            found: None,
            goal_target: None,
            memory: 60,
            reset_seen: 0,
        }
    }
}
impl State {
    pub fn save(&self) -> Value {
        json!({"anger_end":self.anger_end,"player":self.angry_at.and_then(|f|if let Foe::Player(p)=f{Some(p.0)}else{None}),"mob":self.angry_at.and_then(|f|if let Foe::Mob(p)=f{Some(p)}else{None})})
    }
    pub fn load(&mut self, v: &Value) {
        self.anger_end = v["anger_end"].as_i64().unwrap_or(-1);
        self.angry_at = v["player"]
            .as_u64()
            .and_then(|p| u32::try_from(p).ok())
            .map(|p| Foe::Player(PlayerId(p)))
            .or_else(|| v["mob"].as_u64().and_then(|p| u32::try_from(p).ok()).map(Foe::Mob));
    }
    pub(super) fn calm(&mut self) {
        self.angry_at = None;
        self.current = None;
        self.pending = None;
        self.anger_end = -1;
        self.standing = false;
    }
}
fn end(now: i64, rng: &mut Rng) -> i64 {
    now.saturating_add(400 + i64::from(rng.next_int(381)))
}
fn intersects(a: DVec3, ashape: Shape, b: DVec3, bshape: Shape, xz: f64, y: f64) -> bool {
    (a.x - b.x).abs() < ashape.half_width + bshape.half_width + xz
        && (a.z - b.z).abs() < ashape.half_width + bshape.half_width + xz
        && a.y - y < b.y + bshape.height
        && a.y + ashape.height + y > b.y
}
/// R11c: `PolarBear.registerGoals`' target selector (each holds `TARGET`;
/// R11e: `ResetUniversalAngerTargetGoal`, 5, which has no flags, too).
const POLAR_TARGET_SPECS: [super::mob::selector::Spec; 5] = [
    super::mob::selector::spec(1, super::mob::selector::TARGET),
    super::mob::selector::spec(2, super::mob::selector::TARGET),
    super::mob::selector::spec(3, super::mob::selector::TARGET),
    super::mob::selector::spec(4, super::mob::selector::TARGET),
    super::mob::selector::spec(5, 0),
];

/// The polar bear's target goals (all `mustSee`):
/// 0. `PolarBearHurtByTargetGoal`: the last hurt, once per timestamp;
///    unseen memory 300.
/// 1. `PolarBearAttackPlayersGoal`: an adult with a cub within 8 across and
///    4 up and down, one chance in `reducedTickDelay(20)`, the nearest
///    player within half the 20-block follow range that it sees and can
///    reach.
/// 2. `NearestAttackableTargetGoal<Player>(10, isAngryAt)`.
/// 3. `NearestAttackableTargetGoal<Fox>(10, mustReach)`, adults only.
/// 4. R11e: `ResetUniversalAngerTargetGoal(alertOthersOfSameType false)`:
///    under `universal_anger`, a player's hurt it hasn't answered makes it
///    forget its target and anger and start the timer again, angry at every
///    player (`forgetCurrentTargetAndRefreshUniversalAnger`).
///
/// `TargetGoal.canContinueToUse`: the target (or the hurt goal's
/// `targetMob`) attackable within the follow range, seen within
/// `reducedTickDelay(unseenMemoryTicks)` full updates.
struct PolarTargets<'a, W: MobWorld + ?Sized> {
    e: &'a Entities,
    i: usize,
    s: &'a mut State,
    w: &'a W,
    ctx: &'a Ctx,
    eye: DVec3,
    cub: bool,
    now: i64,
    rng: &'a mut Rng,
}

impl<W: MobWorld + ?Sized> PolarTargets<'_, W> {
    fn bear(&self) -> &super::Mob {
        &self.e.mobs[self.i]
    }

    fn sees(&self, a: &Aim) -> bool {
        super::mob::line_of_sight(self.w, self.eye, a.pos + DVec3::Y * a.eye)
    }

    /// `getFollowDistance`: 20, halved for the cub goal.
    fn follow(goal: usize) -> f64 {
        if goal == 1 { 10.0 } else { 20.0 }
    }

    fn player_ok(&self, p: &super::Target) -> bool {
        p.targetable && p.alive && self.e.difficulty != Difficulty::Peaceful
    }

    /// The nearest player to the eye within `range` matching `pick`.
    fn nearest_player(&self, range: f64, reach: bool, pick: impl Fn(&super::Target) -> bool) -> Option<Foe> {
        let pos = self.bear().pos;
        self.ctx
            .players
            .iter()
            .filter(|p| self.player_ok(p) && pick(p) && pos.distance_squared(p.pos) <= range * range)
            // v1.12 Track 5: `forCombat`'s `isAlliedTo`.
            .filter(|p| !self.bear().allied_to_player(self.ctx, p))
            .filter(|p| super::mob::line_of_sight(self.w, self.eye, p.eye()))
            .filter(|p| !reach || self.bear().polar_reachable(self.w, p.pos))
            .min_by(|a, b| a.pos.distance_squared(self.eye).total_cmp(&b.pos.distance_squared(self.eye)))
            .map(|p| Foe::Player(p.id))
    }
}

impl<W: MobWorld + ?Sized> super::mob::selector::Host for PolarTargets<'_, W> {
    fn can_use(&mut self, goal: usize) -> bool {
        let baby = self.bear().baby;
        let found = match goal {
            0 => {
                let Some((foe, stamp)) = self.s.hurt else { return false };
                let universal = self.e.neutral_universal_anger && matches!(foe, Foe::Player(_));
                // `canAttack`: no player on Peaceful.
                let peaceful = self.e.difficulty == Difficulty::Peaceful && matches!(foe, Foe::Player(_));
                // v1.12 Track 5: `HURT_BY_TARGETING` (`forCombat`) refuses
                // an attacker the bear `isAlliedTo`.
                return stamp != self.s.hurt_seen
                    && !universal
                    && !peaceful
                    && !self.e.allied_to_foe(self.i, foe, self.ctx)
                    && self.e.polar_aim(foe, self.ctx).is_some();
            }
            1 => {
                if baby || self.rng.next_int(super::mob::selector::reduced(20) as u32) != 0 || !self.cub {
                    return false;
                }
                self.nearest_player(10.0, true, |_| true)
            }
            2 => {
                if self.rng.next_int(super::mob::selector::reduced(10) as u32) != 0 {
                    return false;
                }
                // `isAngryAt`: angry (`getRemainingPersistentAngerTime`) at
                // this player, or at every player under `universal_anger`
                // with no anger target.
                let angry_now = self.s.anger_end > self.now;
                let universal = self.e.neutral_universal_anger && angry_now && self.s.angry_at.is_none();
                let angry = self.s.angry_at;
                let pick = |p: &super::Target| universal || angry_now && angry == Some(Foe::Player(p.id));
                self.nearest_player(20.0, false, pick)
            }
            // `ResetUniversalAngerTargetGoal.canUse`: `universal_anger` and
            // `wasHurtByPlayer` (a player's hurt newer than the last answered).
            4 => {
                return self.e.neutral_universal_anger
                    && matches!(self.s.hurt, Some((Foe::Player(_), stamp)) if stamp != self.s.reset_seen);
            }
            _ => {
                if baby || self.rng.next_int(super::mob::selector::reduced(10) as u32) != 0 {
                    return false;
                }
                let pos = self.bear().pos;
                self.e
                    .mob_index
                    .nearest(&self.e.mobs, pos, 20.0, |b| {
                        b.kind == MobKind::Fox
                            && b.alive()
                            && !self.bear().allied_to_mob(self.ctx, b)
                            && super::mob::line_of_sight(self.w, self.eye, b.look_eye())
                            && self.bear().polar_reachable(self.w, b.pos)
                    })
                    .map(|j| Foe::Mob(self.e.mobs[j].uid))
            }
        };
        self.s.found = found;
        found.is_some()
    }

    fn can_continue(&mut self, goal: usize) -> bool {
        // `Goal.canContinueToUse` is `canUse`, false once answered.
        if goal == 4 {
            return false;
        }
        let held = if goal == 0 { self.s.goal_target } else { None };
        let Some(foe) = self.s.current.map(|a| a.foe).or(held) else { return false };
        let Some(a) = self.e.polar_aim(foe, self.ctx) else { return false };
        if self.e.difficulty == Difficulty::Peaceful && matches!(foe, Foe::Player(_)) {
            return false;
        }
        // v1.12 Track 5: `TargetGoal.canContinueToUse` drops a teammate.
        if self.e.teammate(self.i, foe, self.ctx) {
            return false;
        }
        let r = Self::follow(goal);
        if self.bear().pos.distance_squared(a.pos) > r * r {
            return false;
        }
        if self.sees(&a) {
            self.s.unseen = 0;
        } else {
            self.s.unseen += 1;
            if i32::from(self.s.unseen) > super::mob::selector::reduced(i32::from(self.s.memory)) {
                return false;
            }
        }
        self.s.current = Some(a);
        true
    }

    fn start(&mut self, goal: usize) {
        if goal == 4 {
            // `forgetCurrentTargetAndRefreshUniversalAnger`: `stopBeingAngry`
            // (no hurt, anger target or target) and `startPersistentAngerTimer`.
            if let Some((_, stamp)) = self.s.hurt.take() {
                self.s.reset_seen = stamp;
            }
            self.s.angry_at = None;
            self.s.current = None;
            self.s.pending = None;
            self.s.anger_end = end(self.now, self.rng);
            return;
        }
        self.s.unseen = 0;
        self.s.memory = 60;
        let target = if goal == 0 {
            let (foe, stamp) = self.s.hurt.expect("canUse saw it");
            self.s.hurt_seen = stamp;
            self.s.memory = 300;
            Some(foe)
        } else {
            self.s.found.take()
        };
        self.s.goal_target = target;
        self.s.current = target.and_then(|f| self.e.polar_aim(f, self.ctx));
    }

    fn stop(&mut self, goal: usize) {
        if goal == 4 {
            return;
        }
        self.s.current = None;
        self.s.goal_target = None;
    }

    fn tick(&mut self, _goal: usize) {}
}

impl Entities {
    pub(super) fn polar_hurt(&mut self, index: usize, foe: Foe) {
        if !self.mobs.get(index).is_some_and(|m| m.kind == MobKind::PolarBear && m.alive()) {
            return;
        }
        let now = self.spawn_ticks.min(i64::MAX as u64) as i64;
        // R11c: its own `HurtByTargetGoal` takes the hurt on the next full
        // update (`getLastHurtByMobTimestamp`). R11e: so does the anger:
        // `updatePersistentAnger` starts it once that goal has set the
        // target (or, under `universal_anger`, `ResetUniversalAngerTargetGoal`
        // starts it for every player). R11f: a cub's goal, on its own next
        // full update, alerts the adults (`polar_cub_alert`).
        if let Some(s) = self.mobs[index].polar_bear.as_mut() {
            s.hurt = Some((foe, now as u32 ^ 0x8000_0000));
        }
    }

    /// R11f: a cub's `PolarBearHurtByTargetGoal` on its full update: unless
    /// a player's hurt under `universal_anger` (no hurt goal starts) or a
    /// foe it can't attack, `start` alerts every adult bear without a
    /// target whose box meets the cub's block grown by 20 across and 10 up
    /// and down (`alertOthers`, `alertOther`: `setTarget`), then stops.
    fn polar_cub_alert(&mut self, cub: usize, foe: Foe, ctx: &Ctx) {
        let universal = self.neutral_universal_anger && matches!(foe, Foe::Player(_));
        if universal || self.polar_aim(foe, ctx).is_none() {
            return;
        }
        let cell = self.mobs[cub].pos;
        let (lo, hi) = (cell - DVec3::new(20.0, 10.0, 20.0), cell + DVec3::new(21.0, 11.0, 21.0));
        // v1.12 Track 5: `alertOthers` passes over bears `isAlliedTo` the
        // attacker.
        let foe_ally = self.foe_ally(foe, ctx);
        for (i, m) in self.mobs.iter_mut().enumerate() {
            if i == cub || m.kind != MobKind::PolarBear || !m.alive() || m.baby || !m.simulation_active {
                continue;
            }
            if foe_ally.is_some_and(|o| super::allies::allied(m.ally(ctx), o)) {
                continue;
            }
            let (a, b) = m.aabb();
            if !(a.cmplt(hi).all() && b.cmpgt(lo).all()) || foe == Foe::Mob(m.uid) {
                continue;
            }
            let Some(s) = m.polar_bear.as_mut() else { continue };
            if s.current.is_none() && s.pending.is_none() {
                s.pending = Some(foe);
                s.unseen = 0;
            }
        }
    }
    fn polar_aim(&self, foe: Foe, ctx: &Ctx) -> Option<Aim> {
        match foe {
            Foe::Player(id) => ctx.players.iter().find(|p| p.id == id && p.targetable && p.alive).map(|p| Aim {
                foe,
                pos: p.pos,
                shape: p.shape,
                eye: p.eye_height(),
            }),
            Foe::Mob(id) => self.mobs.iter().find(|m| m.uid == id && m.alive() && m.simulation_active).map(|m| Aim {
                foe,
                pos: m.pos,
                shape: m.shape(),
                eye: m.eye_height(),
            }),
        }
    }
    pub(super) fn polar_sense<W: MobWorld + ?Sized>(&mut self, dt: f64, w: &W, ctx: &Ctx) {
        if !self.mobs.iter().any(|m| m.polar_bear.is_some()) {
            return;
        }
        self.ensure_mob_ids();
        self.mob_index.rebuild(&self.mobs);
        let now = self.spawn_ticks.min(i64::MAX as u64) as i64;
        for i in 0..self.mobs.len() {
            if self.mobs[i].kind != MobKind::PolarBear || !self.mobs[i].alive() || !self.mobs[i].simulation_active {
                continue;
            }
            let mut s = self.mobs[i].polar_bear.take().unwrap();
            if !self.mobs[i].alive() {
                s.calm();
                s.animation = (s.animation - (dt.max(0.0) * 20.0) as f32).max(0.0);
                self.mobs[i].polar_bear = Some(s);
                continue;
            }
            s.carry += dt.max(0.0);
            let ticks = ((s.carry + 1e-9) / 0.05).floor() as u16;
            s.carry -= f64::from(ticks) * 0.05;
            s.warning = s.warning.saturating_sub(ticks);
            s.animation = (s.animation + if s.standing { f32::from(ticks) } else { -f32::from(ticks) }).clamp(0.0, 6.0);
            let m = &self.mobs[i];
            let pos = m.pos;
            let shape = m.shape();
            let eye = m.look_eye();
            if m.baby {
                s.calm();
                let full = (self.spawn_ticks + u64::from(m.uid)).is_multiple_of(2);
                let hurt = if full { s.hurt.take() } else { None };
                self.mobs[i].polar_bear = Some(s);
                if let Some((foe, _)) = hurt {
                    self.polar_cub_alert(i, foe, ctx);
                }
                continue;
            }
            // A dead player is forgiven by `Entities::player_died` alone.
            if let Some(Foe::Player(id)) = s.angry_at
                && (ctx.players.iter().find(|p| p.id == id).is_some_and(|p| p.spectator || p.alive && !p.targetable)
                    || self.difficulty == Difficulty::Peaceful)
            {
                s.calm();
            }
            if let Some(Foe::Mob(id)) = s.angry_at
                && self.mobs.iter().find(|m| m.uid == id).is_some_and(|m| !m.alive())
            {
                s.calm();
            }
            // R11c: the target selector (`PolarBearHurtByTargetGoal` 1,
            // `PolarBearAttackPlayersGoal` 2, the angry-player goal 3, the
            // fox goal 4), before the goal selector as `serverAiStep` runs
            // them. An alert sets the target directly (`setTarget`).
            if let Some(f) = s.pending.take()
                && let Some(a) = self.polar_aim(f, ctx)
            {
                s.current = Some(a);
            }
            s.current = s.current.and_then(|a| self.polar_aim(a.foe, ctx));
            let full = (self.spawn_ticks + u64::from(self.mobs[i].uid)).is_multiple_of(2);
            let mut cub = false;
            self.mob_index.visit(pos, 10.0, |j| {
                let b = &self.mobs[j];
                if b.kind == MobKind::PolarBear && b.baby && intersects(pos, shape, b.pos, b.shape(), 8.0, 4.0) {
                    cub = true;
                }
            });
            let mut sel = s.tsel;
            {
                let mut rng = Rng::new(u64::from(self.mobs[i].uid) << 32 ^ self.spawn_ticks ^ 0x0B1A_5BEA_2000_0001);
                let mut host = PolarTargets { e: self, i, s: &mut s, w, ctx, eye, cub, now, rng: &mut rng };
                sel.tick(&POLAR_TARGET_SPECS, full, &mut host);
            }
            s.tsel = sel;
            let target = s.current;
            if target.is_none() && s.anger_end <= now {
                s.angry_at = None;
                s.anger_end = -1;
            }
            // NeutralMob.updatePersistentAnger(level,true) resamples while a target exists.
            if let Some(t) = target {
                s.angry_at = Some(t.foe);
                s.anger_end = end(now, &mut self.rng);
            }
            s.current = target;
            if target.is_none() {
                s.standing = false;
            }
            self.mobs[i].polar_bear = Some(s);
        }
    }
}
#[cfg(test)]
mod tests;
