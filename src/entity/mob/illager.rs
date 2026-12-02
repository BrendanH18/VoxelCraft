//! v0.15 Track A: the goals of the illagers, the vex and the ravager
//! (Java 26.3). v1.2 Track 1 (MOB-02d): vindicators, pillagers, evokers,
//! illusioners and ravagers run their whole `registerGoals` tables on the
//! shared [`selector`](super::selector) through [`super::hostile`] (their
//! goal and target tables are there, with the witch's); this module holds
//! the bodies those tables call: `Raider.HoldGroundAttackGoal`, the
//! vindicator's and ravager's `MeleeAttackGoal` attack, the pillager's
//! `RangedCrossbowAttackGoal`, `SpellcasterCastingSpellGoal` and the
//! `SpellcasterUseSpellGoal`s (the evoker's summon, fangs and `wololo`, the
//! illusioner's mirror and blindness), the illusioner's arrows and the
//! ravager's `aiStep`.
//!
//! The vex still runs its older selector from `Mob::think` (its own track
//! moves it): `HurtByTargetGoal(Raider)` first (a mob attacker in
//! `illager::State::hurt_by`, a player through the shared player target),
//! then its owner's target ([`crate::entity::illager`]'s upkeep), then its
//! charge and random move goals.
use super::*;
use crate::entity::illager::{
    self as il, Action, BLINDNESS, Crossbow, Cue, INVISIBILITY_TICKS, MIRROR, SUMMON, SpellGoal, WOLOLO,
};
use crate::entity::nether::Foe;
use crate::entity::{PlayerId, Target};
use crate::simulation::effects::Effect;

/// What an illager is after this tick.
#[derive(Clone, Copy)]
enum Aim<'a> {
    Player(&'a Target),
    /// uid, feet, box and eye height.
    Mob(u32, DVec3, Shape, f64),
}

impl Aim<'_> {
    fn pos(&self) -> DVec3 {
        match self {
            Aim::Player(t) => t.pos,
            Aim::Mob(_, p, ..) => *p,
        }
    }
    fn shape(&self) -> Shape {
        match self {
            Aim::Player(t) => t.shape,
            Aim::Mob(_, _, s, _) => *s,
        }
    }
    fn eye(&self) -> DVec3 {
        match self {
            Aim::Player(t) => t.eye(),
            Aim::Mob(_, p, _, e) => *p + DVec3::Y * *e,
        }
    }
    fn foe(&self) -> Foe {
        match self {
            Aim::Player(t) => Foe::Player(t.id),
            Aim::Mob(uid, ..) => Foe::Mob(*uid),
        }
    }
}

/// `Mob.isWithinMeleeAttackRange`: the attack box (its own, or its own and
/// its mount's together, grown by `DEFAULT_ATTACK_REACH` and, for the
/// ravager, shrunk 0.05) overlaps the target's box.
fn in_reach(pos: DVec3, half_width: f64, height: f64, deflate: f64, other: DVec3, other_shape: Shape) -> bool {
    let reach = crate::entity::endermite::ATTACK_REACH - deflate;
    (pos.x - other.x).abs() < half_width + other_shape.half_width + reach
        && (pos.z - other.z).abs() < half_width + other_shape.half_width + reach
        && pos.y < other.y + other_shape.height
        && pos.y + height > other.y
}

impl Mob {
    /// `HurtByTargetGoal.start` against a player, for the entity pass.
    pub(in crate::entity) fn hurt_by_target_player(&mut self, player: PlayerId) {
        self.hurt_by_target(player);
    }

    pub(super) fn illager_think<W: MobWorld + ?Sized>(
        &mut self,
        dt: f32,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> Option<(Option<DVec3>, f64)> {
        let full = self.goals.full(self.uid);
        let ticks = self.goal_ticks(dt);
        let wish = self.illager_goals(full, ticks, world, ctx, rng, events);
        // `run_goals` counts the selector's tick when the table runs.
        if wish.is_some() || goals::table(self.kind).is_empty() {
            self.goals.ticks = self.goals.ticks.wrapping_add(1);
        }
        wish
    }

    /// The target this tick, in the target selector's priority order.
    fn illager_aim<'a, W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &'a Ctx,
        rng: &mut Rng,
        full: bool,
    ) -> Option<Aim<'a>> {
        let s = self.illager.as_ref()?;
        if let Some((uid, pos, shape, eye)) = s.foe_at.filter(|f| s.hurt_by == Some(f.0)) {
            return Some(Aim::Mob(uid, pos, shape, eye));
        }
        let foe_at = s.foe_at;
        // Stunned or roaring ravagers see nothing (`hasLineOfSight`).
        if self.illager.as_ref().is_some_and(|s| s.stun_tick > 0 || s.roar_tick > 0) {
            return self.move_ctl.target.and_then(|id| ctx.players.iter().find(|t| t.id == id)).map(Aim::Player);
        }
        let range = il::follow_range(self.kind);
        let player = self.java_target(world, ctx, rng, range, full, |_| true);
        if player.is_some() && matches!(self.kind, MobKind::Evoker | MobKind::Illusioner) {
            // `setUnseenMemoryTicks(300)`.
            self.move_ctl.unseen_limit = selector::reduced(300);
        }
        if let Some(t) = player {
            return Some(Aim::Player(t));
        }
        foe_at.map(|(uid, pos, shape, eye)| Aim::Mob(uid, pos, shape, eye))
    }

    /// The vex's goals for this tick (its targets as [`Self::illager_aim`]
    /// finds them).
    fn illager_goals<W: MobWorld + ?Sized>(
        &mut self,
        full: bool,
        _ticks: u32,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> Option<(Option<DVec3>, f64)> {
        if self.kind != MobKind::Vex {
            return None;
        }
        let aim = self.illager_aim(world, ctx, rng, full);
        self.vex_goals(full, aim, world, rng, events);
        Some((None, 0.0))
    }

    /// Turn the head toward `at` (the attack goals' `setLookAt(target, 30,
    /// 30)`; v1.0 gap Track 2c).
    fn face(&mut self, at: DVec3) {
        self.set_look_at(at, super::head::ATTACK_LOOK, super::head::ATTACK_LOOK);
    }

    /// The melee hit `Mob.doHurtTarget` lands on `aim`: the attack damage
    /// attribute with the held weapon, its knockback and Fire Aspect.
    fn melee_hit(&mut self, aim: Aim, rng: &mut Rng, events: &mut Vec<EntityEvent>) {
        let dir = (aim.pos() - self.pos).with_y(0.0).normalize_or(DVec3::X);
        let (damage, cause) = self.melee_attack();
        let fire = self.weapon_fire_seconds();
        self.attack_anim = 0.35;
        match aim {
            Aim::Player(target) => {
                let knockback = dir * 6.0 + DVec3::Y * 5.0;
                let extra = crate::knockback::attack_strength(self.attack_knockback(), 0, false);
                let yaw = (-dir.x).atan2(dir.z).to_degrees() as f32;
                events.push(EntityEvent::PlayerHit {
                    java: Some(crate::knockback::Hit::melee(self.pos, target.pos, yaw, extra)),
                    player: target.id,
                    damage,
                    knockback: knockback.as_vec3(),
                    cause,
                });
                events.push(EntityEvent::OwnerHurt { player: target.id, attacker: self.uid });
                if fire > 0.0 {
                    events.push(EntityEvent::Ignite { player: target.id, secs: fire });
                }
                self.thorns_response(target, knockback, rng, events);
                // A raised shield facing the ravager blocks it
                // (`blockedByItem`).
                if self.kind == MobKind::Ravager && target.blocking && target.look.with_y(0.0).dot(-dir) > 0.0 {
                    self.illager.as_mut().unwrap().actions.push(Action::Blocked(target.id));
                }
            }
            Aim::Mob(uid, ..) => {
                let push = 2.0 + self.attack_knockback() * 2.0;
                events.push(EntityEvent::MobHit {
                    target: uid,
                    attacker: self.uid,
                    damage,
                    knockback: dir * (2.0 + push) + DVec3::Y * 2.0,
                    melee: true,
                });
                if fire > 0.0 {
                    self.illager.as_mut().unwrap().actions.push(Action::Ignite(uid, fire));
                }
            }
        }
        if self.kind == MobKind::Ravager {
            let s = self.illager.as_mut().unwrap();
            s.attack_tick = il::RAVAGER_ATTACK_TICKS;
            events.push(EntityEvent::Sound { sound: MobSound::Illager(Cue::RavagerAttack), pos: self.pos });
        }
    }

    /// The vex's `VexChargeAttackGoal` (4) and `VexRandomMoveGoal` (8),
    /// which aim its `MoveControl`; `illager::vex_travel` flies it.
    fn vex_goals<W: MobWorld + ?Sized>(
        &mut self,
        full: bool,
        aim: Option<Aim>,
        world: &W,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) {
        let pos = self.pos;
        let s = self.illager.as_mut().unwrap();
        if s.charging {
            match aim {
                Some(aim) if s.wanted.is_some() => {
                    let (min, max) = self.kind.shape().aabb(pos);
                    let (tmin, tmax) = aim.shape().aabb(aim.pos());
                    if min.cmplt(tmax).all() && max.cmpgt(tmin).all() {
                        s.charging = false;
                        self.melee_hit(aim, rng, events);
                    } else if pos.distance_squared(aim.pos()) < il::VEX_REAIM_SQR {
                        s.wanted = Some((aim.eye(), 1.0));
                    }
                }
                _ => s.charging = false,
            }
        }
        let s = self.illager.as_mut().unwrap();
        if !s.charging
            && s.wanted.is_none()
            && full
            && let Some(aim) = aim
            && rng.next_int(selector::reduced(il::VEX_CHARGE_ROLL as i32) as u32) == 0
            && pos.distance_squared(aim.pos()) > il::VEX_CHARGE_MIN_SQR
        {
            s.wanted = Some((aim.eye(), 1.0));
            s.charging = true;
            events.push(EntityEvent::Sound { sound: MobSound::Illager(Cue::VexCharge), pos });
        }
        let s = self.illager.as_mut().unwrap();
        if !s.charging && s.wanted.is_none() && full && rng.next_int(selector::reduced(7) as u32) == 0 {
            let origin = s.bound.unwrap_or(pos.floor().as_ivec3());
            for _ in 0..3 {
                let c = origin
                    + IVec3::new(rng.next_int(15) as i32 - 7, rng.next_int(11) as i32 - 5, rng.next_int(15) as i32 - 7);
                if world.block(c) == Some(crate::world::block::Block::AIR) {
                    s.wanted = Some((c.as_dvec3() + DVec3::splat(0.5), il::VEX_WANDER_SPEED));
                    break;
                }
            }
        }
        // `VexMoveControl`: face the target, or the way it flies.
        let s = self.illager.as_ref().unwrap();
        let toward = match (aim, s.wanted) {
            (Some(aim), Some(_)) => Some(aim.pos() - pos),
            (None, Some(_)) => Some(self.vel),
            _ => None,
        };
        if let Some(d) = toward.filter(|d| d.x != 0.0 || d.z != 0.0) {
            self.yaw = (d.z as f32).atan2(d.x as f32);
        }
        if let Some(aim) = aim {
            self.face(aim.eye());
        }
    }

    /// `performSpellCasting`.
    fn cast<W: MobWorld + ?Sized>(
        &mut self,
        goal: SpellGoal,
        aim: Option<Aim>,
        world: &W,
        ctx: &Ctx,
        events: &mut Vec<EntityEvent>,
    ) {
        let _ = ctx;
        // R16c: `getCastingSoundEvent`: the illusioner's own
        // `ILLUSIONER_CAST_SPELL` (1, 1; the evoker's stood in).
        let sound = if self.kind == MobKind::Illusioner {
            MobSound::Event(crate::event_cues::Cue::IllusionerCastSpell)
        } else {
            MobSound::Illager(Cue::Cast)
        };
        events.push(EntityEvent::Sound { sound, pos: self.pos });
        let s = self.illager.as_mut().unwrap();
        match goal.spell {
            il::Spell::SummonVex => s.actions.push(Action::SummonVexes),
            il::Spell::Wololo => {
                if let Some((uid, _)) = s.wololo {
                    s.actions.push(Action::Wololo(uid));
                }
            }
            il::Spell::Fangs => {
                let Some(aim) = aim else { return };
                let target = aim.pos();
                let min_y = target.y.min(self.pos.y);
                let max_y = target.y.max(self.pos.y) + 1.0;
                let angle = ((target.z - self.pos.z) as f32).atan2((target.x - self.pos.x) as f32);
                let dist = self.pos.distance_squared(target);
                for (dx, dz, yaw, warmup) in il::fang_layout(angle, dist) {
                    let (x, z) = (self.pos.x + dx, self.pos.z + dz);
                    if let Some(y) = il::fang_ground(world, x, z, min_y, max_y) {
                        s.actions.push(Action::Fang { pos: DVec3::new(x, y, z), yaw, warmup });
                    }
                }
            }
            il::Spell::Disappear => {
                self.effects.add(Effect::Invisibility, 0, INVISIBILITY_TICKS);
            }
            il::Spell::Blindness => match aim {
                Some(Aim::Player(t)) => events.push(EntityEvent::PlayerEffect {
                    player: t.id,
                    effect: Effect::Blindness,
                    amplifier: 0,
                    ticks: il::BLINDNESS_TICKS,
                }),
                Some(Aim::Mob(uid, ..)) => s.actions.push(Action::Blind(uid)),
                None => {}
            },
            il::Spell::None => {}
        }
    }

    /// Arrows Java's way (`Illusioner.performRangedAttack`,
    /// `CrossbowItem.shootProjectile`): from the eye less 0.1 toward the
    /// target's lower third, lifted by a fifth of the horizontal distance,
    /// at 1.6 blocks a tick with the difficulty's uncertainty; `count`
    /// arrows spread by Multishot's angles.
    fn loose_arrows(&mut self, aim: Aim, count: u32, ctx: &Ctx, rng: &mut Rng, events: &mut Vec<EntityEvent>) {
        let _ = ctx;
        let from = self.look_eye() - DVec3::Y * 0.1;
        let target = aim.pos() + DVec3::Y * (aim.shape().height / 3.0);
        let d = target - from;
        let horizontal = d.with_y(0.0).length();
        let aim_vec = DVec3::new(d.x, d.y + horizontal * f64::from(0.2_f32), d.z).normalize_or(DVec3::X);
        let inaccuracy = il::uncertainty(self.difficulty);
        let enchants = self.main_hand().map_or(Default::default(), |s| s.active_enchants());
        let cause = if self.kind == MobKind::Illusioner { il::ILLUSIONER_ARROW } else { Cause::PILLAGER_ARROW };
        let right = aim_vec.cross(DVec3::Y).normalize_or(DVec3::X);
        let up = right.cross(aim_vec);
        for angle in il::multishot_angles(count, il::MULTISHOT_SPREAD) {
            let dir = glam::DQuat::from_axis_angle(up, f64::from(angle).to_radians()) * aim_vec;
            let spread = 0.0172275 * inaccuracy;
            let noisy = dir.normalize()
                + DVec3::new(rng.triangle(0.0, spread), rng.triangle(0.0, spread), rng.triangle(0.0, spread));
            let vel = noisy * il::MOB_ARROW_POWER * crate::knockback::TICK_RATE;
            events.push(EntityEvent::MobArrow { from, vel, cause, shooter: self.uid, enchants });
        }
        self.attack_anim = 0.35;
        let cue = if self.kind == MobKind::Pillager { Cue::CrossbowShoot } else { Cue::Cast };
        if self.kind == MobKind::Pillager {
            events.push(EntityEvent::Sound { sound: MobSound::Illager(cue), pos: from });
        } else {
            events.push(EntityEvent::Sound { sound: MobSound::Bow, pos: from });
        }
    }

    // ------------------------------------------------------------------
    // v1.2 Track 1: the bodies the raiders' selector tables call.

    /// `Mob.getTarget` as an [`Aim`], with whether it is alive.
    fn raider_aim<'a>(&self, ctx: &'a Ctx) -> Option<(Aim<'a>, bool)> {
        let (foe, v) = self.hostile_view(ctx)?;
        match foe {
            goals::Foe::Player(id) => ctx.players.iter().find(|t| t.id == id).map(|t| (Aim::Player(t), v.alive)),
            goals::Foe::Mob(uid) => Some((Aim::Mob(uid, v.pos, v.shape, v.eye), v.alive)),
        }
    }

    /// `Raider.aiStep` before the goals: a raid member (`canJoinRaid`)
    /// targeting a player or an iron golem resets `noActionTime`. Then the
    /// ravager's `isImmobile` (attacking, stunned or roaring), which skips
    /// `serverAiStep`, both selectors included. Returns whether it is
    /// immobile.
    pub(super) fn raider_pre_goals(&mut self, golem_target: bool) -> bool {
        let in_raid = self.illager.as_ref().is_some_and(|s| s.raider.raid.is_some() && s.raider.can_join_raid);
        if in_raid && (matches!(self.hostile_target(), Some(goals::Foe::Player(_))) || golem_target) {
            self.idle = 0.0;
        }
        self.kind == MobKind::Ravager && self.illager.as_ref().is_some_and(|s| s.ravager_busy())
    }

    /// After the goals: `SpellcasterIllager.customServerAiStep`'s spell
    /// timer, and the ravager's `aiStep` (after `super.aiStep`).
    pub(super) fn raider_after_goals<W: MobWorld + ?Sized>(&mut self, world: &W, events: &mut Vec<EntityEvent>) {
        if let Some(s) = self.illager.as_mut()
            && s.spell_ticks > 0
        {
            s.spell_ticks -= 1;
        }
        if self.kind == MobKind::Ravager {
            self.ravager_ai_step(world, events);
        }
    }

    /// `Raider.getCelebrateSound` (`RaiderCelebration.tick`'s
    /// `makeSound`): each kind's own; the illusioner's is its ambient call.
    pub(super) fn celebrate_sound(&mut self) -> MobSound {
        match self.kind {
            MobKind::Witch => self.voice_cue(crate::event_cues::Cue::WitchCelebrate),
            MobKind::Ravager => self.voice_cue(crate::event_cues::Cue::RavagerCelebrate),
            MobKind::Illusioner => MobSound::Ambient(MobKind::Illusioner),
            MobKind::Evoker => MobSound::Illager(Cue::Celebrate(MobKind::Evoker)),
            MobKind::Pillager => MobSound::Illager(Cue::Celebrate(MobKind::Pillager)),
            _ => MobSound::Illager(Cue::Celebrate(MobKind::Vindicator)),
        }
    }

    // -------------------------------------------------- HoldGroundAttackGoal

    /// `HoldGroundAttackGoal.canUse` (and `canContinueToUse`): no raid, on
    /// patrol, a target, not aggressive, not last hurt by a player.
    pub(super) fn hold_ground_can_use(&self) -> bool {
        let hurt_by_player = self
            .hurt_by
            .filter(|_| self.hurt_by_mob_ticks <= HURT_BY_MEMORY)
            .is_some_and(|(foe, _)| matches!(foe, goals::Foe::Player(_)));
        self.hostile_target().is_some()
            && !hurt_by_player
            && self.illager.as_ref().is_some_and(|s| s.raider.raid.is_none() && s.raider.patrolling && !s.aggressive)
    }

    /// `start`: the navigation stops and every raider within 8 blocks takes
    /// the target (the entity pass hands the shout out).
    pub(super) fn hold_ground_start(&mut self) {
        self.stop_navigation();
        let target = self.hostile_target().map(nether_foe);
        if let Some(s) = self.illager.as_mut() {
            s.holding = true;
            s.shout = target.map(|foe| (foe, false));
        }
    }

    /// `stop`: with a target, it shouts it again with `setAggressive(true)`
    /// and turns aggressive itself.
    pub(super) fn hold_ground_stop(&mut self) {
        let target = self.hostile_target().map(nether_foe);
        if let Some(s) = self.illager.as_mut() {
            s.holding = false;
            if let Some(foe) = target {
                s.shout = Some((foe, true));
                s.aggressive = true;
            }
        }
    }

    /// `tick`, every tick: beyond 10 blocks it watches the target (30, 30)
    /// and grumbles one tick in 50; within, it turns aggressive.
    pub(super) fn hold_ground_tick(&mut self, ctx: &Ctx, rng: &mut Rng, events: &mut Vec<EntityEvent>) {
        let Some((aim, _)) = self.raider_aim(ctx) else { return };
        let (at, eye) = (aim.pos(), aim.eye());
        let radius = crate::entity::raid::HOLD_GROUND_RADIUS;
        if (at - self.pos).length_squared() > radius * radius {
            self.face(eye);
            if rng.next_int(50) == 0 {
                let sound = self.voiced(MobSound::Ambient(self.kind));
                events.push(EntityEvent::Sound { sound, pos: self.pos + DVec3::Y * (self.shape().height * 0.8) });
            }
        } else if let Some(s) = self.illager.as_mut() {
            s.aggressive = true;
        }
    }

    // -------------------------------------------------- MeleeAttackGoal

    /// `MeleeAttackGoal.start`/`stop`'s `setAggressive`.
    pub(super) fn set_raider_aggressive(&mut self, aggressive: bool) {
        if let Some(s) = self.illager.as_mut() {
            s.aggressive = aggressive;
        }
    }

    /// `MeleeAttackGoal.tick` for the vindicator (`(1.0, false)`) and the
    /// ravager (`(1.0, true)`), every tick: look at the target, walk at it
    /// (unseen too, for the ravager), and `checkAndPerformAttack`: once the
    /// 20-tick wait is over, within the attack box (the ravager's shrunk
    /// 0.05; a rider's spans its mount's) and in sight, `doHurtTarget`.
    pub(super) fn raider_melee_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        next_attack: &mut i32,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> (Option<DVec3>, f64) {
        let Some((aim, _)) = self.raider_aim(ctx) else { return (None, 0.0) };
        self.face(aim.eye());
        let sees = self.raider_sees(world, &aim);
        *next_attack = (*next_attack - 1).max(0);
        let (hw, deflate) = match (self.kind, self.riding) {
            (MobKind::Ravager, _) => (self.shape().half_width, il::RAVAGER_ATTACK_DEFLATE),
            (_, Some(_)) => (MobKind::Ravager.shape().half_width, 0.0),
            _ => (self.shape().half_width, 0.0),
        };
        let reach = in_reach(self.pos, hw, self.shape().height, deflate, aim.pos(), aim.shape());
        if *next_attack <= 0 && sees && reach {
            *next_attack = 20;
            self.attack_cooldown = 1.0;
            self.melee_hit(aim, rng, events);
        }
        if self.riding.is_some() {
            return (None, 0.0);
        }
        let follow_unseen = self.kind == MobKind::Ravager;
        let speed = self.goal_speed(1.0);
        (self.pursue(world, aim.pos(), speed, sees || follow_unseen, true, rng), speed)
    }

    /// `Sensing.hasLineOfSight` to `aim` (none for a stunned or roaring
    /// ravager).
    fn raider_sees<W: MobWorld + ?Sized>(&self, world: &W, aim: &Aim) -> bool {
        if self.illager.as_ref().is_some_and(|s| s.stun_tick > 0 || s.roar_tick > 0) {
            return false;
        }
        line_of_sight(world, self.look_eye(), aim.eye())
    }

    // -------------------------------------------------- RangedCrossbowAttackGoal

    /// `RangedCrossbowAttackGoal.canUse`: a living target, holding a
    /// crossbow. (`canContinueToUse` adds `|| !navigation.isDone()` to a
    /// condition that already holds whenever it does.)
    pub(super) fn crossbow_can_use(&self, ctx: &Ctx) -> bool {
        self.raider_aim(ctx).is_some_and(|(_, alive)| alive) && self.holds_crossbow()
    }

    /// `stop`: not aggressive, the target dropped (`setTarget(null)`), and a
    /// charge abandoned (`stopUsingItem`, `setChargingCrossbow(false)`).
    pub(super) fn crossbow_stop(&mut self) {
        self.set_hostile_target(None);
        if let Some(s) = self.illager.as_mut() {
            s.aggressive = false;
            s.see_time = 0;
            if s.charging_crossbow || s.crossbow == Crossbow::Charging {
                s.charging_crossbow = false;
                s.use_ticks = 0;
                // The next tick's `CHARGING` branch sees no item in use.
                s.crossbow = Crossbow::Uncharged;
            }
        }
    }

    /// `RangedCrossbowAttackGoal(1.0, 8).tick`, every tick: it moves in
    /// (a new path every 20 to 40 ticks; at half speed once loaded) while
    /// farther than 8 blocks or seen under 5 ticks, unless a loaded
    /// crossbow waits; it charges once it may stand, holds the loaded
    /// crossbow 20 to 39 ticks, then fires when in sight (three arrows with
    /// Multishot).
    pub(super) fn crossbow_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> (Option<DVec3>, f64) {
        let Some((aim, _)) = self.raider_aim(ctx) else { return (None, 0.0) };
        let Some(crossbow) = self.main_hand().filter(|s| s.item == Item::CROSSBOW || s.item == Item::CHARGED_CROSSBOW)
        else {
            return (None, 0.0);
        };
        let enchants = crossbow.active_enchants();
        let sees = self.raider_sees(world, &aim);
        let dist2 = self.pos.distance_squared(aim.pos());
        let charge = il::charge_ticks(enchants.level(crate::enchant::Enchantment::QuickCharge));
        let mut fire = false;
        let mut loaded = false;
        let path;
        {
            let Some(s) = self.illager.as_mut() else { return (None, 0.0) };
            if sees != (s.see_time > 0) {
                s.see_time = 0;
            }
            s.see_time += if sees { 1 } else { -1 };
            let needs_move = (dist2 > il::CROSSBOW_RADIUS * il::CROSSBOW_RADIUS || s.see_time < il::CROSSBOW_SEE_TIME)
                && s.attack_delay == 0;
            // `canRun`: full speed while uncharged.
            let walk = if s.crossbow == Crossbow::Uncharged { 1.0 } else { 0.5 };
            if needs_move {
                s.path_delay -= 1;
                if s.path_delay <= 0 {
                    let (lo, hi) = il::CROSSBOW_PATH_DELAY;
                    s.path_delay = (lo + rng.next_int(hi - lo + 1)) as i32;
                }
                path = Some(walk);
            } else {
                s.path_delay = 0;
                path = None;
            }
            match s.crossbow {
                Crossbow::Uncharged if !needs_move => {
                    s.crossbow = Crossbow::Charging;
                    s.charging_crossbow = true;
                    s.use_ticks = 0;
                }
                Crossbow::Charging => {
                    s.use_ticks += 1;
                    if s.use_ticks >= charge {
                        s.crossbow = Crossbow::Charged;
                        s.attack_delay = il::CROSSBOW_DELAY_BASE + rng.next_int(il::CROSSBOW_DELAY_SPREAD);
                        s.charging_crossbow = false;
                        s.use_ticks = 0;
                        loaded = true;
                    }
                }
                Crossbow::Charged => {
                    s.attack_delay = s.attack_delay.saturating_sub(1);
                    if s.attack_delay == 0 {
                        s.crossbow = Crossbow::ReadyToAttack;
                    }
                }
                Crossbow::ReadyToAttack if sees => {
                    s.crossbow = Crossbow::Uncharged;
                    fire = true;
                }
                _ => {}
            }
        }
        if loaded {
            events.push(EntityEvent::Sound { sound: MobSound::Illager(Cue::CrossbowLoaded), pos: self.pos });
        }
        self.face(aim.eye());
        if fire {
            let count = 1 + 2 * u32::from(enchants.level(crate::enchant::Enchantment::Multishot));
            self.loose_arrows(aim, count, ctx, rng, events);
            // `onCrossbowAttackPerformed`: `noActionTime = 0`.
            self.idle = 0.0;
        }
        match path {
            Some(modifier) => {
                let speed = self.goal_speed(modifier);
                (self.pursue(world, aim.pos(), speed, sees, true, rng), speed)
            }
            None => {
                self.stop_navigation();
                (None, 0.0)
            }
        }
    }

    // -------------------------------------------------- spellcasting

    /// `SpellcasterCastingSpellGoal.canUse` (and `canContinueToUse`):
    /// `getSpellCastingTime() > 0`.
    pub(super) fn casting_can_use(&self) -> bool {
        self.illager.as_ref().is_some_and(|s| s.casting_spell())
    }

    /// `SpellcasterCastingSpellGoal.stop`: `setIsCastingSpell(NONE)`.
    pub(super) fn casting_stop(&mut self) {
        if let Some(s) = self.illager.as_mut() {
            s.spell = il::Spell::None;
        }
    }

    /// `SpellcasterCastingSpellGoal.tick` (the evoker's
    /// `EvokerCastingSpellGoal`): look at the target (or the evoker's
    /// `wololo` sheep) at `getMaxHeadYRot`, `getMaxHeadXRot`.
    pub(super) fn casting_tick(&mut self, ctx: &Ctx) {
        let sheep = if self.kind == MobKind::Evoker {
            self.illager.as_ref().and_then(|s| s.wololo).map(|(_, p)| p + DVec3::Y)
        } else {
            None
        };
        let Some(at) = self.raider_aim(ctx).map(|(a, _)| a.eye()).or(sheep) else { return };
        let (y, x) = (self.max_head_y_rot(), self.max_head_x_rot());
        self.goal_look_at(at, y, x);
    }

    fn spell_goal(&self, k: u8) -> Option<SpellGoal> {
        il::spell_goals(self.kind).get(k as usize).copied()
    }

    /// Each `SpellcasterUseSpellGoal.canUse`: a living target, not casting,
    /// its interval over (`tickCount >= nextAttackTickCount`); then the
    /// summon's vex count roll, the mirror's lack of Invisibility, the
    /// blindness's new target and a difficulty above Normal. The `wololo`
    /// needs no target, `mobGriefing` and a blue sheep (the evoker's senses
    /// picked one).
    pub(super) fn spell_can_use(&mut self, k: u8, ctx: &Ctx) -> bool {
        let Some(goal) = self.spell_goal(k) else { return false };
        let aim = self.raider_aim(ctx);
        let Some(s) = self.illager.as_ref() else { return false };
        if s.casting_spell() || s.ticks < s.next_cast[k as usize] {
            return false;
        }
        if goal == WOLOLO {
            return aim.is_none() && s.wololo.is_some();
        }
        let Some((aim, alive)) = aim else { return false };
        if !alive {
            return false;
        }
        match goal {
            g if g == SUMMON => s.vexes_seen < s.summon_roll,
            g if g == MIRROR => !self.effects.has(Effect::Invisibility),
            g if g == BLINDNESS => {
                s.last_blind != Some(aim.foe())
                    && self.local_difficulty > crate::simulation::difficulty::Difficulty::Normal as u8 as f32
            }
            _ => true,
        }
    }

    /// `canContinueToUse`: the warmup not yet over and a living target (the
    /// `wololo`'s sheep instead).
    pub(super) fn spell_can_continue(&self, k: u8, ctx: &Ctx) -> bool {
        let Some(s) = self.illager.as_ref() else { return false };
        let warm = s.casting.is_some_and(|(g, w)| Some(g) == self.spell_goal(k) && w > 0);
        if self.spell_goal(k) == Some(WOLOLO) {
            return s.wololo.is_some() && warm;
        }
        warm && self.raider_aim(ctx).is_some_and(|(_, alive)| alive)
    }

    /// `start`: `attackWarmupDelay = adjustedTickDelay(getCastWarmupTime())`,
    /// the casting time, the next cast's tick, the prepare sound and
    /// `setIsCastingSpell`; the blindness remembers its target.
    pub(super) fn spell_start(&mut self, k: u8, ctx: &Ctx, events: &mut Vec<EntityEvent>) {
        let Some(goal) = self.spell_goal(k) else { return };
        let foe = self.raider_aim(ctx).map(|(a, _)| a.foe());
        let pos = self.pos;
        let Some(s) = self.illager.as_mut() else { return };
        s.casting = Some((goal, selector::reduced(goal.warmup as i32) as u32));
        s.spell_ticks = goal.casting;
        s.next_cast[k as usize] = s.ticks + goal.interval;
        s.spell = goal.spell;
        if goal == BLINDNESS
            && let Some(foe) = foe
        {
            s.last_blind = Some(foe);
        }
        events.push(EntityEvent::Sound { sound: MobSound::Illager(Cue::Prepare(goal.spell)), pos });
    }

    /// `stop` (the `wololo`'s forgets its sheep).
    pub(super) fn spell_stop(&mut self, k: u8) {
        let goal = self.spell_goal(k);
        if let Some(s) = self.illager.as_mut() {
            if goal == Some(WOLOLO) {
                s.wololo = None;
            }
            if s.casting.is_some_and(|(g, _)| Some(g) == goal) {
                s.casting = None;
            }
        }
    }

    /// `tick` (on the selector's full updates): the warmup counts down and
    /// at 0 the spell is cast, with the casting sound.
    pub(super) fn spell_tick<W: MobWorld + ?Sized>(
        &mut self,
        k: u8,
        world: &W,
        ctx: &Ctx,
        events: &mut Vec<EntityEvent>,
    ) {
        let Some(goal) = self.spell_goal(k) else { return };
        let Some(s) = self.illager.as_mut() else { return };
        let Some((g, warmup)) = s.casting.filter(|(g, _)| *g == goal) else { return };
        let left = warmup.saturating_sub(1);
        s.casting = Some((g, left));
        if left == 0 {
            let aim = self.raider_aim(ctx).map(|(a, _)| a);
            self.cast(goal, aim, world, ctx, events);
        }
    }

    // -------------------------------------------------- the illusioner's bow

    /// `Illusioner.performRangedAttack` at the target.
    pub(super) fn illusioner_shoot(&mut self, ctx: &Ctx, rng: &mut Rng, events: &mut Vec<EntityEvent>) {
        if let Some((aim, _)) = self.raider_aim(ctx) {
            self.loose_arrows(aim, 1, ctx, rng, events);
        }
    }

    // -------------------------------------------------- the ravager's aiStep

    /// `Ravager.aiStep` after the goals: its speed eases toward 0.35 with a
    /// target or 0.3 without (0 while immobile); with `mobGriefing` (where
    /// the world applies the event) leaves it pushes against break, else it
    /// jumps; the roar, attack and stun timers count down (the stun ends in
    /// a roar 20 ticks long, which strikes at 10); crops it stands in break
    /// (`CropBlock.entityInside`).
    fn ravager_ai_step<W: MobWorld + ?Sized>(&mut self, world: &W, events: &mut Vec<EntityEvent>) {
        let has_target = self.hostile_target().is_some();
        let s = self.illager.as_mut().unwrap();
        if s.ravager_busy() {
            s.ravager_speed = 0.0;
        } else {
            let max = if has_target { il::RAVAGER_ATTACK_SPEED } else { il::RAVAGER_BASE_SPEED };
            s.ravager_speed += (max - s.ravager_speed) * il::RAVAGER_SPEED_LERP;
        }
        if self.blocked {
            let (min, max) = self.aabb();
            let grow = DVec3::splat(il::RAVAGER_GRIEF_INFLATE);
            let (lo, hi) = ((min - grow).floor().as_ivec3(), (max + grow).floor().as_ivec3());
            let mut broke = false;
            for y in lo.y..=hi.y {
                for z in lo.z..=hi.z {
                    for x in lo.x..=hi.x {
                        let c = IVec3::new(x, y, z);
                        if let Some(block) = world.block(c).filter(|b| b.is_leaves()) {
                            events.push(EntityEvent::MobGrief { cell: c, block, drops: true, by: self.uid });
                            broke = true;
                        }
                    }
                }
            }
            if !broke && self.on_ground {
                self.jump = true;
            }
        }
        let s = self.illager.as_mut().unwrap();
        if s.roar_tick > 0 {
            s.roar_tick -= 1;
            if s.roar_tick == il::RAVAGER_ROAR_AT {
                s.actions.push(Action::Roar);
            }
        }
        if s.attack_tick > 0 {
            s.attack_tick -= 1;
        }
        if s.stun_tick > 0 {
            s.stun_tick -= 1;
            if s.stun_tick == 0 {
                s.roar_tick = il::RAVAGER_ROAR_TICKS;
                events.push(EntityEvent::Sound { sound: MobSound::Illager(Cue::Roar), pos: self.pos });
            }
        }
        let (min, max) = self.aabb();
        let eps = DVec3::splat(1e-5);
        let (lo, hi) = ((min + eps).floor().as_ivec3(), (max - eps).floor().as_ivec3());
        for y in lo.y..=hi.y {
            for z in lo.z..=hi.z {
                for x in lo.x..=hi.x {
                    let c = IVec3::new(x, y, z);
                    if let Some(block) = world.block(c).filter(|b| b.as_crop().is_some()) {
                        events.push(EntityEvent::MobGrief { cell: c, block, drops: true, by: self.uid });
                    }
                }
            }
        }
    }
}

/// `LivingEntity`'s 100 ticks of `lastHurtByMob`.
const HURT_BY_MEMORY: u32 = 100;

/// The selector's target as the entity pass's foe.
fn nether_foe(foe: goals::Foe) -> Foe {
    match foe {
        goals::Foe::Player(id) => Foe::Player(id),
        goals::Foe::Mob(uid) => Foe::Mob(uid),
    }
}
