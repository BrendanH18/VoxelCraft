//! v1.1 Track 4 (MOB-02d): the snow golem's whole 26.3 goal and target
//! tables on the shared [`selector`](super::selector), replacing the old
//! once-a-second throw at the nearest hostile (`SnowGolem.registerGoals`):
//!
//! | Priority | Goal | Flags |
//! | --- | --- | --- |
//! | 1 | `RangedAttackGoal(1.25, 20, 10)` (every tick) | `MOVE`, `LOOK` |
//! | 2 | `WaterAvoidingRandomStrollGoal(1.0, 1.0000001E-5)` | `MOVE` |
//! | 3 | `LookAtPlayerGoal(Player, 6)` | `LOOK` |
//! | 4 | `RandomLookAroundGoal` (every tick) | `MOVE`, `LOOK` |
//!
//! Target selector: `NearestAttackableTargetGoal<Mob>(10, mustSee, Enemy)`
//! (1): one roll in `reducedTickDelay(10)`, the nearest `Enemy` (every
//! `Monster`, and slimes, magma cubes, ghasts, phantoms, shulkers and
//! hoglins: the game's hostile kinds but the sulfur cube) it can attack
//! and see within 16 blocks. `Mob.canAttack` excludes ghasts.
//! `TargetGoal` keeps it while it can be
//! attacked within that range, seen within `reducedTickDelay(60)` full
//! updates.
//!
//! `RangedAttackGoal.tick`: it counts the ticks it has seen the target;
//! within 10 blocks after 5 of them it stops, else it walks to it at 1.25;
//! it looks at it (30°, 30°); its attack time counts down from
//! `floor(lerp(d / 10, 20, 20))` (always 20) and at 0, if it sees the
//! target, `performRangedAttack` throws a snowball (the entity pass,
//! [`Entities::snow_golem_throws`]) with `SNOW_GOLEM_SHOOT`.
use glam::DVec3;

use super::goals::Foe;
use super::registered::{Reg, Slot as S, r};
use super::selector::{self, Host, LOOK, MOVE, Spec, TARGET, every_tick, spec};
use super::wolf::{FOLLOW_RANGE, View};
use super::{Mob, MobKind, line_of_sight};
use crate::entity::{Ctx, Entities, MobWorld, Rng};

/// The snow golem's own goal ([`S::Own`]).
const RANGED: u8 = 0;

pub(super) const SNOW_GOLEM: &[Reg] = &[
    r(every_tick(1, MOVE | LOOK), S::Own(RANGED)),
    r(spec(2, MOVE), S::Table(0)),
    r(spec(3, LOOK), S::Look(0)),
    r(every_tick(4, MOVE | LOOK), S::Look(1)),
];

const TARGET_SPECS: [Spec; 1] = [selector::spec(1, TARGET)];
/// `RangedAttackGoal(this, 1.25, 20, 10.0F)`.
const SPEED: f64 = 1.25;
const INTERVAL: i32 = 20;
const RADIUS: f64 = 10.0;
/// `TargetGoal.unseenMemoryTicks`' default.
const UNSEEN_MEMORY: i32 = 60;

/// Java's `Enemy`: every `Monster`, slimes and magma cubes, ghasts,
/// phantoms, shulkers and hoglins (the sulfur cube isn't one).
pub(crate) fn enemy(kind: MobKind) -> bool {
    kind.is_hostile() && kind != MobKind::SulfurCube
}

impl Mob {
    fn snow_target(&self) -> Option<View> {
        self.wolf_ai()?.view.filter(|v| v.alive)
    }

    /// `RangedAttackGoal.canUse` remembers the mob's living target. The
    /// ranged goal can outlast the target selector that picked it.
    pub(super) fn snow_golem_can_use(&mut self, _ctx: &Ctx, goal: u8) -> bool {
        if goal != RANGED || self.snow_target().is_none() || self.wolf_target_mob().is_none() {
            return false;
        }
        let w = self.wolf_ai_mut_pub();
        w.goal_target = w.target;
        true
    }

    /// `canContinueToUse`: `canUse`, or the goal's target alive with a path
    /// still running.
    pub(super) fn snow_golem_can_continue(&mut self, ctx: &Ctx, goal: u8) -> bool {
        self.snow_golem_can_use(ctx, goal) || goal == RANGED && self.snow_target().is_some() && !self.nav.is_done()
    }

    /// `stop`: `seeTime` 0, `attackTime` -1.
    pub(super) fn snow_golem_stop(&mut self, goal: u8) {
        if goal == RANGED {
            let w = self.wolf_ai_mut_pub();
            w.goal_target = None;
            w.see_time = 0;
            w.next_attack = -1;
        }
    }

    /// `RangedAttackGoal.tick`.
    pub(super) fn snow_golem_tick<W: MobWorld + ?Sized>(&mut self, world: &W, _ctx: &Ctx, goal: u8) {
        if goal != RANGED {
            return;
        }
        let Some(v) = self.snow_target() else { return };
        let dist2 = self.pos.distance_squared(v.pos);
        let eye = v.pos + DVec3::Y * v.eye;
        let sees = line_of_sight(world, self.look_eye(), eye);
        let w = self.wolf_ai_mut_pub();
        w.see_time = if sees { w.see_time + 1 } else { 0 };
        let see_time = w.see_time;
        if dist2 <= RADIUS * RADIUS && see_time >= 5 {
            self.stop_navigation();
        } else {
            let speed = self.goal_speed(SPEED);
            self.walk_to(world, v.pos.floor().as_ivec3(), 0, speed, true);
        }
        self.set_look_at(eye, 30.0, 30.0);
        let w = self.wolf_ai_mut_pub();
        w.next_attack -= 1;
        if w.next_attack == 0 {
            if !sees {
                return;
            }
            // `power` only sets the next wait, which is 20 whatever it is.
            w.throw = Some((v.pos, v.eye));
            w.next_attack = INTERVAL;
        } else if w.next_attack < 0 {
            w.next_attack = INTERVAL;
        }
    }

    /// The ranged goal's walk while it holds `MOVE`.
    pub(super) fn snow_golem_wish<W: MobWorld + ?Sized>(&mut self, w: &W) -> Option<(Option<DVec3>, f64)> {
        let table = super::registered::table(self.kind)?;
        let g = self.goals.sel.holder(MOVE)?;
        if table[g].slot != S::Own(RANGED) {
            return None;
        }
        let speed = self.goal_speed(SPEED);
        if self.snow_target().is_none() || self.nav.is_done() {
            return Some((None, 0.0));
        }
        Some((self.follow_path(w, speed, true), speed))
    }
}

struct Targets<'a, W: MobWorld + ?Sized> {
    m: &'a mut Mob,
    world: &'a W,
    rng: &'a mut Rng,
    cands: &'a [(u32, View)],
}

impl<W: MobWorld + ?Sized> Targets<'_, W> {
    fn view(&self, uid: u32) -> Option<View> {
        self.cands.iter().find(|c| c.0 == uid).map(|c| c.1)
    }

    fn sees(&self, v: &View) -> bool {
        line_of_sight(self.world, self.m.look_eye(), v.pos + DVec3::Y * v.eye)
    }
}

impl<W: MobWorld + ?Sized> Host for Targets<'_, W> {
    fn can_use(&mut self, _goal: usize) -> bool {
        if self.rng.next_int(selector::reduced(10) as u32) != 0 {
            return false;
        }
        let eye = self.m.look_eye();
        let pick = self
            .cands
            .iter()
            .filter(|(uid, v)| {
                *uid != self.m.uid
                    && v.alive
                    && self.m.pos.distance_squared(v.pos) <= FOLLOW_RANGE * FOLLOW_RANGE
                    && self.sees(v)
            })
            .min_by(|a, b| a.1.pos.distance_squared(eye).total_cmp(&b.1.pos.distance_squared(eye)))
            .map(|c| Foe::Mob(c.0));
        self.m.wolf_ai_mut_pub().found = pick;
        pick.is_some()
    }

    fn can_continue(&mut self, _goal: usize) -> bool {
        let Some(Foe::Mob(uid)) = self.m.wolf_target() else { return false };
        let Some(v) = self.view(uid).filter(|v| v.alive) else { return false };
        if self.m.pos.distance_squared(v.pos) > FOLLOW_RANGE * FOLLOW_RANGE {
            return false;
        }
        let seen = self.sees(&v);
        let w = self.m.wolf_ai_mut_pub();
        if seen {
            w.unseen = 0;
        } else {
            w.unseen += 1;
            if w.unseen > selector::reduced(w.unseen_memory) {
                return false;
            }
        }
        true
    }

    fn start(&mut self, _goal: usize) {
        let w = self.m.wolf_ai_mut_pub();
        w.unseen = 0;
        w.unseen_memory = UNSEEN_MEMORY;
        let target = w.found.take();
        self.m.set_wolf_target(target);
    }

    fn stop(&mut self, _goal: usize) {
        self.m.set_wolf_target(None);
    }

    fn tick(&mut self, _goal: usize) {}
}

impl Entities {
    /// v1.1 Track 4: each snow golem's target selector (before its goals)
    /// and its target's view.
    pub(in crate::entity) fn snow_golem_upkeep<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx) {
        if !self.mobs.iter().any(|m| m.kind == MobKind::SnowGolem) {
            return;
        }
        self.ensure_mob_ids();
        self.mob_index.rebuild(&self.mobs);
        for i in 0..self.mobs.len() {
            let m = &self.mobs[i];
            if m.kind != MobKind::SnowGolem || !m.alive() || !m.simulation_active {
                continue;
            }
            let (pos, uid) = (m.pos, m.uid);
            let target = m.wolf_ai().and_then(|w| w.target.or(w.goal_target));
            let view = |c: &Mob| View { pos: c.pos, eye: c.eye_height(), shape: c.shape(), alive: c.alive() };
            let eligible = |c: &Mob| enemy(c.kind) && c.kind.can_be_mob_target() && !m.allied_to_mob(ctx, c);
            let mut cands: Vec<(u32, View)> = Vec::new();
            self.mob_index.visit(pos, FOLLOW_RANGE + 2.0, |j| {
                let c = &self.mobs[j];
                if eligible(c) && c.alive() && c.uid != uid {
                    cands.push((c.uid, view(c)));
                }
            });
            if let Some(Foe::Mob(t)) = target
                && !cands.iter().any(|c| c.0 == t)
                && let Some(c) = self.mobs.iter().find(|c| c.uid == t && eligible(c))
            {
                cands.push((t, view(c)));
            }
            let full = selector::full_update(self.mobs[i].goals.ticks, uid);
            let mut rng =
                Rng::new((u64::from(uid) << 32 | u64::from(self.mobs[i].goals.ticks)) ^ 0x5E0E_601E_0000_0001);
            let m = &mut self.mobs[i];
            let mut sel = m.wolf_ai_mut_pub().tsel;
            let mut host = Targets { m, world, rng: &mut rng, cands: &cands };
            sel.tick(&TARGET_SPECS, full, &mut host);
            let w = self.mobs[i].wolf_ai_mut_pub();
            w.tsel = sel;
            // Refresh even the ranged goal's fallback by uid. A stale view
            // cannot tell us whether a lost target is still alive.
            w.view = match w.target.or(w.goal_target) {
                Some(Foe::Mob(u)) => cands.iter().find(|c| c.0 == u).map(|c| c.1),
                _ => None,
            };
        }
    }

    /// `SnowGolem.performRangedAttack`: a snowball from the golem's eyes
    /// less 0.1 (`ThrowableItemProjectile`'s spawn), shot at
    /// `(dx, target eye - 1.1 + 0.2 × horizontal distance - its height,
    /// dz)` at 1.6 with uncertainty 12 (`rangedAttackUncertainty`), and
    /// `SNOW_GOLEM_SHOOT`.
    pub(in crate::entity) fn snow_golem_throws(&mut self) {
        for i in 0..self.mobs.len() {
            if self.mobs[i].kind != MobKind::SnowGolem {
                continue;
            }
            let Some((feet, eye_height)) = self.mobs[i].goals.wolf.as_deref_mut().and_then(|w| w.throw.take()) else {
                continue;
            };
            let m = &self.mobs[i];
            if !m.alive() {
                continue;
            }
            let from = m.pos + DVec3::Y * (m.eye_height() - f64::from(0.1_f32));
            let (dx, dz) = (feet.x - m.pos.x, feet.z - m.pos.z);
            let lift = (dx * dx + dz * dz).sqrt() * f64::from(0.2_f32);
            let dy = feet.y + eye_height - f64::from(1.1_f32) + lift - from.y;
            let uid = m.uid;
            let mut snow = crate::entity::thrown::Thrown::dispensed(
                crate::entity::thrown::Kind::Snowball,
                from,
                DVec3::new(dx, dy, dz),
                1.6,
                12.0,
                &mut self.rng,
            );
            snow.shooter = Some(uid);
            self.sculk.shot(from, crate::world::vibration::EventSource::mob(uid));
            self.thrown.push(snow);
            let at = self.mobs[i].pos;
            self.play_sound_at(crate::entity::MobSound::Event(crate::event_cues::Cue::SnowGolemShoot), at);
        }
    }
}
