//! v1.1 Track 4 (MOB-03a): the killer bunny's target selector, from Java
//! 26.3's `Rabbit.setVariant(EVIL)`:
//!
//! 1. `HurtByTargetGoal(this).setAlertOthers()`: its own `getLastHurtByMob`
//!    once per hurt (`HURT_BY_TARGETING`: no range, sight or invisibility
//!    check); the killer bunnies around it (the box its 16-block follow
//!    range spans, 10 up and down) without a target take the attacker.
//!    Unseen memory 300 ticks.
//! 2. `NearestAttackableTargetGoal<Player>(this, Player.class, true)`.
//! 3. `NearestAttackableTargetGoal<Wolf>(this, Wolf.class, true)`.
//!
//! Each holds `TARGET`; the nearest goals roll one in `reducedTickDelay(10)`
//! and take the nearest match to the eyes within the follow range that it
//! sees (a player's range scaled by its visibility); `TargetGoal` keeps a
//! target it can attack within the follow range, seen within
//! `reducedTickDelay(unseenMemoryTicks)` full updates (all three goals must
//! see). `Mob.canAttack` refuses creative and spectating players and every
//! player on Peaceful. Its state is the wolf's
//! ([`super::wolf::WolfAi`]), and the wolf's `MeleeAttackGoal` code bites
//! (at 1.4 and its own damage).
//!
//! `alertOthers` in Java alerts every rabbit (`getClass()`); a plain
//! rabbit has no goal that reads a target, so only killer bunnies take it
//! here, which nothing can tell apart.
use glam::DVec3;

use super::goals::Foe;
use super::selector::{self, Host, Spec, TARGET};
use super::wolf::{FOLLOW_RANGE, View};
use super::{Mob, MobKind, line_of_sight};
use crate::entity::allies::{Ally, allied, allied_for_target};
use crate::entity::{Ctx, Entities, MobWorld, Rng};

const TARGET_SPECS: [Spec; 3] = [selector::spec(1, TARGET), selector::spec(2, TARGET), selector::spec(2, TARGET)];
/// `TargetGoal.unseenMemoryTicks`' default, and `HurtByTargetGoal`'s.
const UNSEEN_MEMORY: i32 = 60;
const HURT_UNSEEN_MEMORY: i32 = 300;

/// A possible target. Only wolves qualify for the third goal.
#[derive(Clone, Copy)]
struct Cand {
    uid: u32,
    kind: MobKind,
    ally: Ally,
    view: View,
}

struct Targets<'a, W: MobWorld + ?Sized> {
    m: &'a mut Mob,
    world: &'a W,
    ctx: &'a Ctx,
    rng: &'a mut Rng,
    /// Wolves near it, and its target and attacker wherever they are.
    cands: &'a [Cand],
    peaceful: bool,
}

impl<W: MobWorld + ?Sized> Targets<'_, W> {
    /// A living target that passes `Mob.canAttack` and the goal's team check.
    fn view_of(&self, foe: Foe, continuing: bool) -> Option<View> {
        match foe {
            Foe::Player(id) => {
                let t = self
                    .ctx
                    .players
                    .iter()
                    .find(|t| t.id == id && t.alive && t.targetable && !self.peaceful && !self.m.allied_to(t))?;
                Some(View { pos: t.pos, eye: t.eye_height(), shape: t.shape, alive: t.alive })
            }
            Foe::Mob(uid) => {
                let c = self.cands.iter().find(|c| c.uid == uid && c.view.alive)?;
                (!allied_for_target(self.m.ally(self.ctx), c.ally, continuing)).then_some(c.view)
            }
        }
    }

    fn sees(&self, v: &View) -> bool {
        line_of_sight(self.world, self.m.look_eye(), v.pos + DVec3::Y * v.eye)
    }

    /// `TargetingConditions.test` for combat.
    fn conditions(&self, foe: Foe, range: Option<f64>, sight: bool) -> bool {
        let Some(v) = self.view_of(foe, false) else { return false };
        if let Some(r) = range {
            let r = match foe {
                Foe::Player(id) => self
                    .ctx
                    .players
                    .iter()
                    .find(|t| t.id == id)
                    .map_or(r, |t| t.detection_range_for(r, MobKind::Rabbit)),
                Foe::Mob(_) => r,
            };
            if self.m.pos.distance_squared(v.pos) > r * r {
                return false;
            }
        }
        !sight || self.sees(&v)
    }

    fn roll(&mut self) -> bool {
        self.rng.next_int(selector::reduced(10) as u32) == 0
    }
}

impl<W: MobWorld + ?Sized> Host for Targets<'_, W> {
    fn can_use(&mut self, goal: usize) -> bool {
        let w = self.m.wolf_ai().cloned().unwrap_or_default();
        match goal {
            0 => {
                let Some((foe, stamp)) = w.hurt_by else { return false };
                stamp != w.hurt_by_stamp && self.conditions(foe, None, false)
            }
            1 => {
                if !self.roll() {
                    return false;
                }
                let eye = self.m.look_eye();
                let pick = self
                    .ctx
                    .players
                    .iter()
                    .filter(|t| self.conditions(Foe::Player(t.id), Some(FOLLOW_RANGE), true))
                    .min_by(|a, b| a.pos.distance_squared(eye).total_cmp(&b.pos.distance_squared(eye)))
                    .map(|t| Foe::Player(t.id));
                self.m.wolf_ai_mut_pub().found = pick;
                pick.is_some()
            }
            2 => {
                if !self.roll() {
                    return false;
                }
                let eye = self.m.look_eye();
                let pick = self
                    .cands
                    .iter()
                    .filter(|c| c.kind == MobKind::Wolf && self.conditions(Foe::Mob(c.uid), Some(FOLLOW_RANGE), true))
                    .min_by(|a, b| a.view.pos.distance_squared(eye).total_cmp(&b.view.pos.distance_squared(eye)))
                    .map(|c| Foe::Mob(c.uid));
                self.m.wolf_ai_mut_pub().found = pick;
                pick.is_some()
            }
            _ => false,
        }
    }

    fn can_continue(&mut self, goal: usize) -> bool {
        let own = self.m.wolf_ai().and_then(|w| w.goal_target);
        let held = if goal == 0 { own } else { None };
        let Some(target) = self.m.wolf_target().or(held) else { return false };
        let Some(v) = self.view_of(target, true) else { return false };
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
        self.m.set_wolf_target(Some(target));
        true
    }

    fn start(&mut self, goal: usize) {
        let w = self.m.wolf_ai_mut_pub();
        w.unseen = 0;
        w.unseen_memory = UNSEEN_MEMORY;
        let target = if goal == 0 {
            let (foe, stamp) = w.hurt_by.expect("canUse saw it");
            w.hurt_by_stamp = stamp;
            w.unseen_memory = HURT_UNSEEN_MEMORY;
            w.alert = Some(foe);
            Some(foe)
        } else {
            w.found
        };
        w.found = None;
        w.goal_target = target;
        self.m.set_wolf_target(target);
    }

    fn stop(&mut self, _goal: usize) {
        self.m.set_wolf_target(None);
        self.m.wolf_ai_mut_pub().goal_target = None;
    }

    fn tick(&mut self, _goal: usize) {}
}

impl Mob {
    /// The feet of the killer bunny's target (`getTarget`), if it has one.
    pub(super) fn bunny_target_feet(&self, ctx: &Ctx) -> Option<DVec3> {
        let w = self.wolf_ai()?;
        match w.target? {
            Foe::Player(id) => ctx.players.iter().find(|t| t.id == id && t.alive).map(|t| t.pos),
            Foe::Mob(_) => w.view.filter(|v| v.alive).map(|v| v.pos),
        }
    }
}

impl Entities {
    /// v1.1 Track 4: each killer bunny's target selector (before its goal
    /// selector), the alerts its `HurtByTargetGoal` sends, and its mob
    /// target's view for the melee goal.
    pub(in crate::entity) fn killer_bunny_upkeep<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx) {
        if !self.mobs.iter().any(Mob::is_killer_bunny) {
            return;
        }
        self.ensure_mob_ids();
        self.mob_index.rebuild(&self.mobs);
        let peaceful = self.difficulty == crate::simulation::difficulty::Difficulty::Peaceful;
        for i in 0..self.mobs.len() {
            let m = &self.mobs[i];
            if !m.is_killer_bunny() || !m.alive() || !m.simulation_active {
                continue;
            }
            let (pos, uid) = (m.pos, m.uid);
            let want = |f: Option<Foe>| match f {
                Some(Foe::Mob(u)) => Some(u),
                _ => None,
            };
            let target_uid = want(m.wolf_target());
            let hurt_uid = want(m.wolf_ai().and_then(|w| w.hurt_by.map(|(f, _)| f)));
            let mut cands: Vec<Cand> = Vec::new();
            let mut push = |c: &Mob, any: bool| {
                if c.uid != uid
                    && (any || c.kind == MobKind::Wolf)
                    && c.kind.can_be_mob_target()
                    && !cands.iter().any(|k| k.uid == c.uid)
                {
                    cands.push(Cand {
                        uid: c.uid,
                        kind: c.kind,
                        ally: c.ally(ctx),
                        view: View { pos: c.pos, eye: c.eye_height(), shape: c.shape(), alive: c.alive() },
                    });
                }
            };
            self.mob_index.visit(pos, FOLLOW_RANGE + 2.0, |j| push(&self.mobs[j], false));
            for u in [target_uid, hurt_uid].into_iter().flatten() {
                if let Some(c) = self.mobs.iter().find(|c| c.uid == u) {
                    push(c, true);
                }
            }
            let full = selector::full_update(self.mobs[i].goals.ticks, uid);
            let mut rng = Rng::new((u64::from(uid) << 32 | u64::from(self.mobs[i].goals.ticks)) ^ 0xB0_77E5_C0DE_0001);
            {
                let m = &mut self.mobs[i];
                let w = m.wolf_ai_mut_pub();
                w.hurt_by_age = w.hurt_by_age.saturating_add(1);
                if w.hurt_by_age > 100 {
                    w.hurt_by = None;
                }
                let mut sel = w.tsel;
                let mut host = Targets { m, world, ctx, rng: &mut rng, cands: &cands, peaceful };
                // An alert sets a target without starting a target goal.
                if full && host.m.wolf_target().is_some_and(|foe| host.view_of(foe, true).is_none()) {
                    host.m.set_wolf_target(None);
                }
                sel.tick(&TARGET_SPECS, full, &mut host);
                self.mobs[i].wolf_ai_mut_pub().tsel = sel;
            }
            if let Some(foe) = self.mobs[i].goals.wolf.as_deref_mut().and_then(|w| w.alert.take()) {
                let reach = DVec3::new(FOLLOW_RANGE, 10.0, FOLLOW_RANGE);
                let (lo, hi) = (pos.floor() - reach, pos.floor() + DVec3::ONE + reach);
                let foe_ally = self.foe_ally(foe, ctx);
                for (j, o) in self.mobs.iter_mut().enumerate() {
                    let (a, b) = o.aabb();
                    if j != i
                        && o.is_killer_bunny()
                        && o.alive()
                        && a.cmplt(hi).all()
                        && b.cmpgt(lo).all()
                        && o.wolf_target().is_none()
                        && foe != Foe::Mob(o.uid)
                        && !foe_ally.is_some_and(|a| allied(o.ally(ctx), a))
                    {
                        o.set_wolf_target(Some(foe));
                    }
                }
            }
        }
        // The mob targets' views, for the melee goal and the hop.
        for i in 0..self.mobs.len() {
            if !self.mobs[i].is_killer_bunny() {
                continue;
            }
            let view = match self.mobs[i].wolf_target() {
                Some(Foe::Mob(u)) => self.mobs.iter().find(|c| c.uid == u).map(|c| View {
                    pos: c.pos,
                    eye: c.eye_height(),
                    shape: c.shape(),
                    alive: c.alive(),
                }),
                _ => None,
            };
            if let Some(w) = self.mobs[i].goals.wolf.as_deref_mut() {
                w.view = view;
            }
        }
    }
}

impl Entities {
    /// v1.1 Track 4: `/summon rabbit … {RabbitType:N}`: the rabbit just
    /// spawned loads that variant (`readAdditionalSaveData`'s
    /// `setVariant`), named as a killer bunny for 99.
    pub fn summoned_rabbit_variant(&mut self, variant: u8) {
        if let Some(m) = self.mobs.last_mut().filter(|m| m.kind == MobKind::Rabbit) {
            m.set_rabbit_variant(variant);
        }
    }
}
