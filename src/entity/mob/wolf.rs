//! v1.0 second gap round R11: the wolf's target selector, its
//! `LeapAtTargetGoal` and its `MeleeAttackGoal`, from Java 26.3's `Wolf`.
//!
//! `Wolf.registerGoals`' target selector, in order (each holds `TARGET`
//! but the last, which has no flags):
//!
//! 1. `OwnerHurtByTargetGoal`: a tame wolf not ordered to sit takes its
//!    owner's `getLastHurtByMob` (within 100 ticks of the owner's last
//!    damage, once per hurt: the goal keeps the owner's timestamp), if
//!    `wantsToAttack` allows it.
//! 2. `OwnerHurtTargetGoal`: likewise its owner's `getLastHurtMob`.
//! 3. `HurtByTargetGoal(this).setAlertOthers()`: the wolf's own
//!    `getLastHurtByMob` (`forCombat` ignoring sight and invisibility; not
//!    its owner, `TamableAnimal.canAttack`); every wolf of the same owner
//!    in the box its follow range spans (10 up and down) without a target
//!    takes it too. Unseen memory 300 ticks.
//! 4. `NearestAttackableTargetGoal<Player>(10, true, false, isAngryAt)`.
//! 5. `NonTameRandomTargetGoal<Animal>(PREY_SELECTOR)`: a wild wolf hunts
//!    sheep, rabbits and foxes.
//! 6. `NonTameRandomTargetGoal<Turtle>(BABY_ON_LAND_SELECTOR)`.
//! 7. `NearestAttackableTargetGoal<AbstractSkeleton>(false)`.
//! 8. `ResetUniversalAngerTargetGoal(true)`: taken on the hit itself by
//!    [`super::super::neutral`] (`universal_anger_hit`), as before.
//!
//! `TargetGoal.canContinueToUse` keeps a target it can still attack within
//! the 16-block follow range (and, for goals that must see it, seen within
//! `reducedTickDelay(unseenMemoryTicks)` full updates). `aiStep`'s
//! `updatePersistentAnger(level, true)` turns the target into the
//! persistent anger target and restarts the 20–39 second anger while it
//! lasts; a dead mob target ends the anger.
//!
//! The goal selector's `LeapAtTargetGoal` (4, `JUMP` and `MOVE`) and
//! `MeleeAttackGoal(1.0, true)` (5, `MOVE` and `LOOK`, every tick) act on
//! that target ([`super::registered`] holds their flags).
use glam::DVec3;

use super::goals::Foe;
use super::selector::{self, Host, Selector, Spec, TARGET};
use super::{Mob, MobKind, line_of_sight};
use crate::entity::{Ctx, Entities, EntityEvent, MobWorld, PlayerId, Rng};
use crate::physics::Shape;

/// Wolves' `FOLLOW_RANGE` (the `Mob` default, 16).
pub(crate) const FOLLOW_RANGE: f64 = 16.0;
/// `TargetGoal.unseenMemoryTicks`' default.
const UNSEEN_MEMORY: i32 = 60;
/// `MeleeAttackGoal.COOLDOWN_BETWEEN_CAN_USE_CHECKS`.
const CAN_USE_COOLDOWN: u32 = 20;
/// `Wolf.createAttributes`' `ATTACK_DAMAGE`.
pub(crate) const ATTACK_DAMAGE: f32 = 4.0;
/// `LeapAtTargetGoal(this, 0.4F)`'s vertical speed (blocks a tick).
const LEAP_Y: f64 = 0.4;
/// `Wolf.PERSISTENT_ANGER_TIME`: `rangeOfSeconds(20, 39)`, in ticks.
const ANGER_TICKS: (u32, u32) = (400, 780);

/// The target selector (`TARGET` for all but the flagless reset goal, which
/// runs outside it).
const TARGET_SPECS: [Spec; 7] = [
    selector::spec(1, TARGET),
    selector::spec(2, TARGET),
    selector::spec(3, TARGET),
    selector::spec(4, TARGET),
    selector::spec(5, TARGET),
    selector::spec(6, TARGET),
    selector::spec(7, TARGET),
];

/// What the wolf knows of a mob it may target, refreshed by the entity pass
/// before the mobs think.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct View {
    pub pos: DVec3,
    pub eye: f64,
    pub shape: Shape,
    pub alive: bool,
}

/// The wolf's goal state outside the shared tables (never saved, as Java's
/// goals aren't; the anger it leads to is saved with `neutral_anger`).
#[derive(Clone, Debug, Default)]
pub(crate) struct WolfAi {
    /// `Mob.target`.
    pub target: Option<Foe>,
    /// The target's latest position when it is a mob.
    pub view: Option<View>,
    /// The target selector.
    pub tsel: Selector,
    /// `OwnerHurtByTargetGoal.timestamp`, `OwnerHurtTargetGoal.timestamp`,
    /// `HurtByTargetGoal.timestamp`.
    pub owner_hurt_by_stamp: u32,
    pub owner_hurt_stamp: u32,
    pub hurt_by_stamp: u32,
    /// `TargetGoal.unseenTicks` and `unseenMemoryTicks` of the running goal.
    pub unseen: i32,
    pub unseen_memory: i32,
    /// `NearestAttackableTargetGoal.target` found by `canUse`.
    pub found: Option<Foe>,
    /// The running target goal's own target: `HurtByTargetGoal.targetMob`
    /// (`TargetGoal.canContinueToUse` falls back to it and sets it again),
    /// or a `NearestAttackableTargetGoal`'s `target`. On a snow golem this
    /// holds `RangedAttackGoal.target` independently of `Mob.target`.
    pub goal_target: Option<Foe>,
    /// The wolf's own `lastHurtByMob` and its timestamp (a hurt counter).
    pub hurt_by: Option<(Foe, u32)>,
    /// Ticks since `hurt_by` (forgotten after 100, `LivingEntity.baseTick`).
    pub hurt_by_age: u32,
    /// The persistent anger target when it is a mob (a player's is
    /// `Mob::angry_player`).
    pub angry_mob: Option<u32>,
    /// The owner is near enough (12 blocks) and was hurt by a mob within
    /// 100 ticks: `SitWhenOrderedToGoal` doesn't start.
    pub owner_attacked: bool,
    /// `MeleeAttackGoal.lastCanUseCheck` (the wolf's own tick count) and
    /// `ticksUntilNextAttack`.
    pub melee_check: Option<u32>,
    pub next_attack: i32,
    /// `Mob.isAggressive`.
    pub aggressive: bool,
    /// `HurtByTargetGoal.start` asks the entity pass to alert the wolves
    /// around (`alertOthers`).
    pub alert: Option<Foe>,
    /// v1.1 Track 4: a snow golem's `RangedAttackGoal.seeTime`, and the
    /// throw its `performRangedAttack` asked the entity pass for (the
    /// target's feet and eye height).
    pub see_time: i32,
    pub throw: Option<(DVec3, f64)>,
}

/// `Wolf.wantsToAttack(target, owner)`.
fn wants_to_attack(kind: MobKind, target: &Mob, owner: PlayerId) -> bool {
    let _ = kind;
    match target.kind {
        MobKind::Creeper | MobKind::Ghast => false,
        MobKind::Wolf => target.animal.as_ref().is_none_or(|a| a.owner != Some(owner)),
        // `AbstractHorse.isTamed` and `TamableAnimal.isTame`.
        _ if target.mount.as_ref().is_some_and(|s| s.tame) => false,
        _ => target.animal.as_ref().is_none_or(|a| a.owner.is_none()),
    }
}

/// `Wolf.PREY_SELECTOR`.
fn prey(kind: MobKind) -> bool {
    matches!(kind, MobKind::Sheep | MobKind::Rabbit | MobKind::Fox)
}

/// `AbstractSkeleton`'s kinds.
fn skeleton(kind: MobKind) -> bool {
    matches!(kind, MobKind::Skeleton | MobKind::Stray | MobKind::WitherSkeleton | MobKind::Bogged | MobKind::Parched)
}

impl Mob {
    pub(crate) fn wolf_ai(&self) -> Option<&WolfAi> {
        self.goals.wolf.as_deref()
    }

    fn wolf_ai_mut(&mut self) -> &mut WolfAi {
        self.goals.wolf.get_or_insert_with(Default::default)
    }

    /// v1.1 Track 4: the killer bunny keeps its targets in the same state.
    pub(super) fn wolf_ai_mut_pub(&mut self) -> &mut WolfAi {
        self.wolf_ai_mut()
    }

    /// `Mob.getTarget` of a wolf.
    pub(crate) fn wolf_target(&self) -> Option<Foe> {
        self.wolf_ai().and_then(|w| w.target)
    }

    /// The uid of the mob a wolf targets (`getTarget`), if it is a mob.
    pub fn wolf_target_mob(&self) -> Option<u32> {
        match self.wolf_target() {
            Some(Foe::Mob(uid)) => Some(uid),
            _ => None,
        }
    }

    /// `Mob.setTarget`.
    pub(crate) fn set_wolf_target(&mut self, target: Option<Foe>) {
        let w = self.wolf_ai_mut();
        if w.target != target {
            w.view = None;
        }
        w.target = target;
    }

    /// The wolf's target's feet, eye height, box and whether it lives.
    fn wolf_target_view(&self, ctx: &Ctx) -> Option<(Foe, View)> {
        let w = self.wolf_ai()?;
        match w.target? {
            Foe::Player(id) => {
                let t = ctx.players.iter().find(|t| t.id == id)?;
                Some((
                    Foe::Player(id),
                    View { pos: t.pos, eye: t.eye_height(), shape: t.shape, alive: t.alive && !t.spectator },
                ))
            }
            Foe::Mob(uid) => w.view.map(|v| (Foe::Mob(uid), v)),
        }
    }

    /// `SitWhenOrderedToGoal.canUse`: ordered to sit (or tame with its owner
    /// away), out of water and on the ground; a nearby owner (within 12
    /// blocks) whose `getLastHurtByMob` is set keeps it standing.
    pub(crate) fn wolf_sit_can_use(&self, ctx: &Ctx) -> bool {
        let Some(a) = self.animal.as_ref() else { return false };
        if !a.sitting && a.owner.is_none() || self.in_water || !self.on_ground {
            return false;
        }
        match a.owner.and_then(|o| ctx.players.iter().find(|t| t.id == o)) {
            None => true,
            // R11c: cats too (`mob::feline` gathers it).
            Some(t)
                if t.pos.distance_squared(self.pos) < 144.0
                    && (self.wolf_ai().is_some_and(|w| w.owner_attacked) || self.feline_owner_attacked()) =>
            {
                false
            }
            Some(_) => a.sitting,
        }
    }

    /// `LeapAtTargetGoal.canUse`: no passenger steering, a target between 2
    /// and 4 blocks away, on the ground, one chance in `reducedTickDelay(5)`.
    pub(crate) fn wolf_leap_can_use(&self, ctx: &Ctx, rng: &mut Rng) -> bool {
        if self.head.carrying_mob {
            return false;
        }
        let Some((_, v)) = self.wolf_target_view(ctx) else { return false };
        let d = self.pos.distance_squared(v.pos);
        if !(4.0..=16.0).contains(&d) || !self.on_ground {
            return false;
        }
        rng.next_int(selector::reduced(5) as u32) == 0
    }

    /// `LeapAtTargetGoal.start`: 0.4 a tick toward the target plus a fifth
    /// of the motion, and 0.4 up.
    pub(crate) fn wolf_leap_start(&mut self, ctx: &Ctx) {
        let Some((_, v)) = self.wolf_target_view(ctx) else { return };
        let tick = f64::from(crate::entity::motion::TICK);
        let mut d = DVec3::new(v.pos.x - self.pos.x, 0.0, v.pos.z - self.pos.z);
        if d.length_squared() > 1.0e-7 {
            d = d.normalize() * 0.4 + self.vel * tick * 0.2;
        }
        self.vel = DVec3::new(d.x, LEAP_Y, d.z) / tick;
        self.on_ground = false;
    }

    /// `MeleeAttackGoal.canUse`, at most every 20 ticks: a living target the
    /// wolf has a path to, or is within reach of.
    pub(crate) fn wolf_melee_can_use<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx) -> bool {
        // v1.1 Track 4: a rabbit's goal is registered only for the killer
        // bunny (`Rabbit.setVariant`).
        if self.kind != MobKind::Wolf && !self.is_killer_bunny() {
            return false;
        }
        let now = self.goals.ticks;
        if self.wolf_ai().and_then(|w| w.melee_check).is_some_and(|t| now.wrapping_sub(t) < CAN_USE_COOLDOWN) {
            return false;
        }
        self.wolf_ai_mut().melee_check = Some(now);
        let Some((_, v)) = self.wolf_target_view(ctx) else { return false };
        if !v.alive {
            return false;
        }
        let speed = self.goal_speed(self.melee_modifier());
        self.walk_to(world, v.pos.floor().as_ivec3(), 0, speed, true)
            || super::super::endermite::within_melee(self.pos, self.shape(), v.pos, v.shape)
    }

    /// `MeleeAttackGoal.canContinueToUse` (`followingTargetEvenIfNotSeen`): a
    /// living target that isn't a creative or spectating player.
    pub(crate) fn wolf_melee_can_continue(&self, ctx: &Ctx) -> bool {
        match self.wolf_target_view(ctx) {
            Some((Foe::Player(id), v)) => v.alive && ctx.players.iter().any(|t| t.id == id && t.targetable),
            Some((Foe::Mob(_), v)) => v.alive,
            None => false,
        }
    }

    /// `MeleeAttackGoal.start`.
    pub(crate) fn wolf_melee_start(&mut self) {
        let w = self.wolf_ai_mut();
        w.aggressive = true;
        w.next_attack = 0;
        self.repath_in = 0;
        self.pathed = None;
    }

    /// `MeleeAttackGoal.stop`: a creative or spectating player target is
    /// dropped; navigation stops.
    pub(crate) fn wolf_melee_stop(&mut self, ctx: &Ctx) {
        let drop = match self.wolf_target() {
            Some(Foe::Player(id)) => !ctx.players.iter().any(|t| t.id == id && t.targetable),
            Some(Foe::Mob(_)) => false,
            None => true,
        };
        if drop {
            self.set_wolf_target(None);
        }
        self.wolf_ai_mut().aggressive = false;
        self.stop_navigation();
    }

    /// `MeleeAttackGoal.tick`, every tick: look at the target, follow it
    /// (`pursue` recalculates the path as the goal does) and bite when the
    /// 20-tick wait is over, within reach and in sight.
    pub(crate) fn wolf_melee_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> (Option<DVec3>, f64) {
        let Some((foe, v)) = self.wolf_target_view(ctx) else { return (None, 0.0) };
        self.set_look_at(v.pos + DVec3::Y * v.eye, super::head::ATTACK_LOOK, super::head::ATTACK_LOOK);
        let speed = self.goal_speed(self.melee_modifier());
        let wish = self.pursue(world, v.pos, speed, true, true, rng);
        let w = self.wolf_ai_mut();
        w.next_attack = (w.next_attack - 1).max(0);
        let ready = w.next_attack <= 0;
        if ready
            && super::super::endermite::within_melee(self.pos, self.shape(), v.pos, v.shape)
            && line_of_sight(world, self.look_eye(), v.pos + DVec3::Y * v.eye)
        {
            self.wolf_ai_mut().next_attack = 20;
            self.attack_anim = 0.3;
            let flat = (v.pos - self.pos) * DVec3::new(1.0, 0.0, 1.0);
            // v1.1 Track 4: the killer bunny bites for its attack damage
            // (3 and `EVIL_ATTACK_POWER_INCREMENT`), as itself (its name
            // in the death message), with `playAttackSound`'s
            // `RABBIT_ATTACK`.
            if self.is_killer_bunny() {
                let (base, cause) = self.melee_attack();
                let damage = base + super::rabbit::EVIL_ATTACK_BONUS;
                match foe {
                    Foe::Player(id) => {
                        let extra = crate::knockback::attack_strength(self.attack_knockback(), 0, false);
                        let yaw = (-flat.x).atan2(flat.z).to_degrees() as f32;
                        events.push(EntityEvent::PlayerHit {
                            java: Some(crate::knockback::Hit::melee(self.pos, v.pos, yaw, extra)),
                            player: id,
                            damage,
                            knockback: (flat.normalize_or(DVec3::X) * 4.0 + DVec3::Y * 3.0).as_vec3(),
                            cause,
                        });
                    }
                    Foe::Mob(target) => events.push(EntityEvent::MobHit {
                        target,
                        attacker: self.uid,
                        damage,
                        knockback: flat.normalize_or(DVec3::X) * 4.0 + DVec3::Y * 2.0,
                        melee: true,
                    }),
                }
                // v1.2 Track 7: `playAttackSound` once the bite lands.
                let bite = crate::entity::MobSound::Event(crate::event_cues::Cue::RabbitAttack);
                let target = match foe {
                    Foe::Player(id) => crate::entity::nether::Foe::Player(id),
                    Foe::Mob(uid) => crate::entity::nether::Foe::Mob(uid),
                };
                events.push(EntityEvent::AttackSound { attacker: self.uid, target, sound: bite, pos: self.pos });
                return (wish, speed);
            }
            match foe {
                Foe::Player(id) => {
                    // Wolves inherit `Mob.doHurtTarget`: the default push away
                    // from the wolf, then its attack knockback (none).
                    let extra = crate::knockback::attack_strength(self.attack_knockback(), 0, false);
                    let yaw = (-flat.x).atan2(flat.z).to_degrees() as f32;
                    events.push(EntityEvent::PlayerHit {
                        java: Some(crate::knockback::Hit::melee(self.pos, v.pos, yaw, extra)),
                        player: id,
                        damage: ATTACK_DAMAGE,
                        knockback: (flat.normalize_or(DVec3::X) * 4.0 + DVec3::Y * 3.0).as_vec3(),
                        // v1.0 final F8: a tamed wolf's owner takes the kill
                        // credit (`resolvePlayerResponsibleForDamage`).
                        cause: crate::simulation::damage::Cause::mob("was slain by a wolf")
                            .by(Some(crate::entity::trident::Owner::Mob(self.uid)))
                            .credited(self.animal.as_ref().and_then(|a| a.owner)),
                    });
                }
                Foe::Mob(target) => events.push(EntityEvent::MobHit {
                    target,
                    attacker: self.uid,
                    damage: ATTACK_DAMAGE,
                    knockback: flat.normalize_or(DVec3::X) * 4.0 + DVec3::Y * 2.0,
                    melee: true,
                }),
            }
        }
        (wish, speed)
    }

    /// `MeleeAttackGoal`'s speed modifier: the wolf's 1, the killer
    /// bunny's 1.4 (v1.1 Track 4).
    fn melee_modifier(&self) -> f64 {
        if self.kind == MobKind::Rabbit { 1.4 } else { 1.0 }
    }

    /// The wolf was hurt by `by` (`setLastHurtByMob`); `stamp` is a fresh
    /// hurt counter.
    pub(crate) fn wolf_hurt_by(&mut self, by: Foe, stamp: u32) {
        // v1.1 Track 4: the killer bunny's `HurtByTargetGoal` reads it too.
        if self.kind != MobKind::Wolf && !self.is_killer_bunny() {
            return;
        }
        let w = self.wolf_ai_mut();
        w.hurt_by = Some((by, stamp));
        w.hurt_by_age = 0;
    }

    /// `NeutralMob.stopBeingAngry` for a wolf: also forgets its
    /// `lastHurtByMob`, its target and a mob anger target.
    pub(crate) fn wolf_forget_anger(&mut self) {
        if let Some(w) = self.goals.wolf.as_deref_mut() {
            w.hurt_by = None;
            w.target = None;
            w.view = None;
            w.angry_mob = None;
        }
    }

    /// `startPersistentAngerTimer`: 20 to 39 seconds.
    pub(crate) fn wolf_anger_timer(&mut self, rng: &mut Rng) {
        let ticks = ANGER_TICKS.0 + rng.next_int(ANGER_TICKS.1 - ANGER_TICKS.0 + 1);
        self.provoked = ticks as f32 / 20.0;
    }

    /// The persistent anger target when it is a mob.
    pub(crate) fn wolf_angry_mob(&self) -> Option<u32> {
        self.wolf_ai().and_then(|w| w.angry_mob)
    }

    pub(crate) fn set_wolf_angry_mob(&mut self, uid: Option<u32>) {
        if uid.is_some() || self.goals.wolf.is_some() {
            self.wolf_ai_mut().angry_mob = uid;
        }
    }
}

/// The wolf's own random draws for its target goals and anger (Java's
/// `mob.getRandom()`), kept out of the shared stream the other mobs draw
/// from.
/// `stream` picks one of the wolf's separate draw sequences, so two
/// uses in one tick draw independently.
fn own_rng(uid: u32, tick: u32, stream: u64) -> Rng {
    let base = (u64::from(uid) << 32) | u64::from(tick);
    Rng::new(base ^ stream.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x5EED_F00D_A11E_0001)
}

/// A mob the target goals may pick.
#[derive(Clone, Copy)]
struct Cand {
    uid: u32,
    kind: MobKind,
    view: View,
    baby: bool,
    in_water: bool,
    wanted_by_owner: bool,
    /// v1.12 Track 5: its side of `isAlliedTo`.
    ally: crate::entity::allies::Ally,
}

/// The target selector's goals for one wolf.
struct Targets<'a, W: MobWorld + ?Sized> {
    m: &'a mut Mob,
    world: &'a W,
    ctx: &'a Ctx,
    rng: &'a mut Rng,
    cands: &'a [Cand],
    /// The owner's `lastHurtByMob` (with its timestamp) and `lastHurtMob`.
    owner_hurt_by: Option<(Foe, u32)>,
    owner_hurt: Option<(u32, u32)>,
    peaceful: bool,
    universal_anger: bool,
}

impl<W: MobWorld + ?Sized> Targets<'_, W> {
    fn tame(&self) -> bool {
        self.m.animal.as_ref().is_some_and(|a| a.owner.is_some())
    }

    fn owner(&self) -> Option<PlayerId> {
        self.m.animal.as_ref().and_then(|a| a.owner)
    }

    fn view_of(&self, foe: Foe) -> Option<View> {
        match foe {
            Foe::Player(id) => {
                let t = self.ctx.players.iter().find(|t| t.id == id)?;
                Some(View { pos: t.pos, eye: t.eye_height(), shape: t.shape, alive: t.alive })
            }
            Foe::Mob(uid) => self.cands.iter().find(|c| c.uid == uid).map(|c| c.view),
        }
    }

    /// `Mob.canAttack` (`TamableAnimal`'s refuses the owner): a living
    /// target, never a creative or spectating player, nor any player on
    /// Peaceful.
    fn can_attack(&self, foe: Foe) -> bool {
        match foe {
            Foe::Player(id) => {
                !self.peaceful
                    && self.owner() != Some(id)
                    && self.ctx.players.iter().any(|t| t.id == id && t.alive && t.targetable)
            }
            Foe::Mob(uid) => {
                uid != self.m.uid
                    && self.cands.iter().any(|c| c.uid == uid && c.view.alive && c.kind.can_be_mob_target())
            }
        }
    }

    fn sees(&self, v: &View) -> bool {
        line_of_sight(self.world, self.m.look_eye(), v.pos + DVec3::Y * v.eye)
    }

    /// v1.12 Track 5: `isAlliedTo` the foe (the scoreboard teams, and a
    /// tame wolf's owner's).
    fn allied(&self, foe: Foe) -> bool {
        let other = match foe {
            Foe::Player(id) => self.ctx.players.iter().find(|t| t.id == id).map(crate::entity::allies::Ally::of_player),
            Foe::Mob(uid) => self.cands.iter().find(|c| c.uid == uid).map(|c| c.ally),
        };
        other.is_some_and(|o| crate::entity::allies::allied(self.m.ally(self.ctx), o))
    }

    /// `TargetingConditions.test` for combat: `canAttack`, `isAlliedTo`
    /// (v1.12 Track 5), range (scaled by a player's visibility unless
    /// ignored) and sight unless ignored.
    fn conditions(&self, foe: Foe, range: Option<f64>, sight: bool) -> bool {
        if !self.can_attack(foe) || self.allied(foe) {
            return false;
        }
        let Some(v) = self.view_of(foe) else { return false };
        if let Some(r) = range {
            let r = match foe {
                Foe::Player(id) => {
                    self.ctx.players.iter().find(|t| t.id == id).map_or(r, |t| t.detection_range_for(r, MobKind::Wolf))
                }
                Foe::Mob(_) => r,
            };
            if self.m.pos.distance_squared(v.pos) > r * r {
                return false;
            }
        }
        !sight || self.sees(&v)
    }

    /// The nearest candidate to the wolf's eye matching `pick` under
    /// `forCombat().range(16)` (`getNearestEntity`).
    fn nearest(&self, pick: impl Fn(&Cand) -> bool) -> Option<Foe> {
        let eye = self.m.look_eye();
        self.cands
            .iter()
            .filter(|c| pick(c) && self.conditions(Foe::Mob(c.uid), Some(FOLLOW_RANGE), true))
            .min_by(|a, b| a.view.pos.distance_squared(eye).total_cmp(&b.view.pos.distance_squared(eye)))
            .map(|c| Foe::Mob(c.uid))
    }

    /// `NearestAttackableTargetGoal.canUse`'s roll (`reducedTickDelay(10)`).
    fn roll(&mut self) -> bool {
        self.rng.next_int(selector::reduced(10) as u32) == 0
    }

    fn must_see(goal: usize) -> bool {
        // HurtBy and the angry-player goal must see; the others needn't.
        matches!(goal, 2 | 3)
    }
}

impl<W: MobWorld + ?Sized> Host for Targets<'_, W> {
    fn can_use(&mut self, goal: usize) -> bool {
        let sitting = self.m.animal.as_ref().is_some_and(|a| a.sitting);
        let w = self.m.wolf_ai().cloned().unwrap_or_default();
        match goal {
            0 => {
                let Some(owner) = self.owner() else { return false };
                let Some((foe, stamp)) = self.owner_hurt_by.filter(|_| !sitting) else { return false };
                stamp != w.owner_hurt_by_stamp
                    && self.conditions(foe, None, false)
                    && match foe {
                        Foe::Mob(uid) => self.cands.iter().any(|c| c.uid == uid && c.wanted_by_owner),
                        // `canHarmPlayer`: single player has no teams; PvP is on.
                        Foe::Player(p) => p != owner,
                    }
                    && {
                        self.m.wolf_ai_mut().found = Some(foe);
                        true
                    }
            }
            1 => {
                if self.owner().is_none() || sitting {
                    return false;
                }
                let Some((uid, stamp)) = self.owner_hurt else { return false };
                stamp != w.owner_hurt_stamp
                    && self.conditions(Foe::Mob(uid), None, false)
                    && self.cands.iter().any(|c| c.uid == uid && c.wanted_by_owner)
                    && {
                        self.m.wolf_ai_mut().found = Some(Foe::Mob(uid));
                        true
                    }
            }
            2 => {
                let Some((foe, stamp)) = w.hurt_by else { return false };
                if stamp == w.hurt_by_stamp {
                    return false;
                }
                // Under `universal_anger` a player's hit goes to the reset goal.
                if matches!(foe, Foe::Player(_)) && self.universal_anger {
                    return false;
                }
                // `HURT_BY_TARGETING` ignores sight and invisibility, and has
                // no range.
                self.conditions(foe, None, false)
            }
            3 => {
                if !self.roll() {
                    return false;
                }
                // `isAngryAt`: the persistent anger target, or any player
                // when angry at all of them.
                let eye = self.m.look_eye();
                let all = self.m.angry_at_all_players();
                let angry = self.m.angry_player;
                let pick = self
                    .ctx
                    .players
                    .iter()
                    .filter(|t| {
                        (all && t.targetable || angry == Some(t.id))
                            && self.conditions(Foe::Player(t.id), Some(FOLLOW_RANGE), true)
                    })
                    .min_by(|a, b| a.pos.distance_squared(eye).total_cmp(&b.pos.distance_squared(eye)))
                    .map(|t| Foe::Player(t.id));
                self.m.wolf_ai_mut().found = pick;
                pick.is_some()
            }
            4..=6 => {
                if goal != 6 && self.tame() || !self.roll() {
                    return false;
                }
                let pick = match goal {
                    4 => self.nearest(|c| prey(c.kind)),
                    // `Turtle.BABY_ON_LAND_SELECTOR`.
                    5 => self.nearest(|c| c.kind == MobKind::Turtle && c.baby && !c.in_water),
                    _ => self.nearest(|c| skeleton(c.kind)),
                };
                self.m.wolf_ai_mut().found = pick;
                pick.is_some()
            }
            _ => false,
        }
    }

    fn can_continue(&mut self, goal: usize) -> bool {
        let own = self.m.wolf_ai().and_then(|w| w.goal_target);
        // `NonTameRandomTargetGoal.canContinueToUse`: its conditions again
        // on its own target (`forCombat().range(16)` with sight and the
        // selector), whatever the mob's target now is.
        if matches!(goal, 4 | 5) {
            let Some(target) = own else { return false };
            let ok = match target {
                Foe::Mob(uid) => self.cands.iter().any(|c| {
                    c.uid == uid
                        && if goal == 4 { prey(c.kind) } else { c.kind == MobKind::Turtle && c.baby && !c.in_water }
                }),
                Foe::Player(_) => false,
            };
            return ok && self.conditions(target, Some(FOLLOW_RANGE), true);
        }
        // `TargetGoal.canContinueToUse`: the mob's target, else
        // `HurtByTargetGoal`'s `targetMob`, set as the target again.
        let held = if goal == 2 { own } else { None };
        let Some(target) = self.m.wolf_target().or(held) else { return false };
        if !self.can_attack(target) {
            return false;
        }
        // v1.12 Track 5: and drops one on its own team (`getTeam`).
        let team = match target {
            Foe::Player(id) => self.ctx.players.iter().find(|t| t.id == id).and_then(|t| t.team).map(|(i, _)| i),
            Foe::Mob(uid) => self.cands.iter().find(|c| c.uid == uid).and_then(|c| c.ally.team),
        };
        if self.m.team.is_some() && team == self.m.team {
            return false;
        }
        let Some(v) = self.view_of(target) else { return false };
        if self.m.pos.distance_squared(v.pos) > FOLLOW_RANGE * FOLLOW_RANGE {
            return false;
        }
        if Self::must_see(goal) {
            let seen = self.sees(&v);
            let w = self.m.wolf_ai_mut();
            if seen {
                w.unseen = 0;
            } else {
                w.unseen += 1;
                if w.unseen > selector::reduced(w.unseen_memory) {
                    return false;
                }
            }
        }
        self.m.set_wolf_target(Some(target));
        true
    }

    fn start(&mut self, goal: usize) {
        let owner_stamps = (self.owner_hurt_by.map(|(_, s)| s), self.owner_hurt.map(|(_, s)| s));
        let w = self.m.wolf_ai_mut();
        w.unseen = 0;
        w.unseen_memory = UNSEEN_MEMORY;
        let target = match goal {
            0 => {
                w.owner_hurt_by_stamp = owner_stamps.0.unwrap_or(0);
                w.found
            }
            1 => {
                w.owner_hurt_stamp = owner_stamps.1.unwrap_or(0);
                w.found
            }
            2 => {
                let (foe, stamp) = w.hurt_by.expect("canUse saw it");
                w.hurt_by_stamp = stamp;
                w.unseen_memory = 300;
                w.alert = Some(foe);
                Some(foe)
            }
            _ => w.found,
        };
        w.found = None;
        w.goal_target = target;
        self.m.set_wolf_target(target);
    }

    fn stop(&mut self, _goal: usize) {
        self.m.set_wolf_target(None);
        self.m.wolf_ai_mut().goal_target = None;
    }

    fn tick(&mut self, _goal: usize) {}
}

impl Entities {
    /// v1.0 second gap round R11: each wolf's target selector (before the
    /// goal selector, as `Mob.serverAiStep` runs them), the alerts its
    /// `HurtByTargetGoal` sends, and `updatePersistentAnger`.
    pub(in crate::entity) fn wolf_upkeep<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx) {
        // The owners' `lastHurtMob` stays until replaced; their
        // `lastHurtByMob` is `player_hurt_by` (100 ticks).
        if !self.mobs.iter().any(|m| m.kind == MobKind::Wolf) {
            return;
        }
        self.ensure_mob_ids();
        self.mob_index.rebuild(&self.mobs);
        let peaceful = self.difficulty == crate::simulation::difficulty::Difficulty::Peaceful;
        let universal_anger = self.neutral_universal_anger;
        for i in 0..self.mobs.len() {
            let m = &self.mobs[i];
            if m.kind != MobKind::Wolf || !m.alive() || !m.simulation_active {
                continue;
            }
            let (pos, uid) = (m.pos, m.uid);
            let owner = m.animal.as_ref().and_then(|a| a.owner);
            // Candidates within the follow range (and the current target,
            // wherever it is, so it can be kept or dropped).
            let target_uid = match m.wolf_target() {
                Some(Foe::Mob(u)) => Some(u),
                _ => None,
            };
            let hurt_uid = m.wolf_ai().and_then(|w| match w.hurt_by {
                Some((Foe::Mob(u), _)) => Some(u),
                _ => None,
            });
            let owner_by = owner.and_then(|o| self.player_hurt_by.get(&o).copied());
            let owner_by_uid = owner_by.and_then(|(a, _, _)| match a {
                super::super::fox::Attacker::Mob(u) => Some(u),
                super::super::fox::Attacker::Player(_) => None,
            });
            let owner_hurt = owner.and_then(|o| self.player_hurt_mob.get(&o).copied());
            let mut cands = Vec::new();
            let mut push = |j: usize, mobs: &[Mob]| {
                let c = &mobs[j];
                if c.uid == uid || cands.iter().any(|k: &Cand| k.uid == c.uid) {
                    return;
                }
                cands.push(Cand {
                    uid: c.uid,
                    kind: c.kind,
                    view: View { pos: c.pos, eye: c.eye_height(), shape: c.shape(), alive: c.alive() },
                    baby: c.baby,
                    in_water: c.in_water,
                    wanted_by_owner: owner.is_some_and(|o| wants_to_attack(MobKind::Wolf, c, o)),
                    ally: c.ally(ctx),
                });
            };
            self.mob_index.visit(pos, FOLLOW_RANGE + 2.0, |j| push(j, &self.mobs));
            for want in [target_uid, hurt_uid, owner_by_uid, owner_hurt.map(|(u, _)| u)].into_iter().flatten() {
                if let Some(j) = self.mobs.iter().position(|c| c.uid == want) {
                    push(j, &self.mobs);
                }
            }
            let owner_hurt_by = owner_by.map(|(a, seq, _)| {
                (
                    match a {
                        super::super::fox::Attacker::Mob(u) => Foe::Mob(u),
                        super::super::fox::Attacker::Player(p) => Foe::Player(p),
                    },
                    seq,
                )
            });
            // `aiStep`'s `updatePersistentAnger` at the end of the tick that
            // killed a mob target ends the anger before the target selector
            // next looks (this game applies the bite after the mobs think).
            if let Some(Foe::Mob(t)) = self.mobs[i].wolf_target()
                && self.mobs[i].wolf_angry_mob() == Some(t)
                && !self.mobs.iter().any(|c| c.uid == t && c.alive())
            {
                self.mobs[i].stop_being_angry();
            }
            let full = selector::full_update(self.mobs[i].goals.ticks, uid);
            let mut rng = own_rng(uid, self.mobs[i].goals.ticks, 0);
            {
                let m = &mut self.mobs[i];
                let w = m.wolf_ai_mut();
                w.hurt_by_age = w.hurt_by_age.saturating_add(1);
                if w.hurt_by_age > 100 {
                    w.hurt_by = None;
                }
                // `SitWhenOrderedToGoal`: the owner's `getLastHurtByMob`.
                w.owner_attacked = owner_by.is_some();
                let mut sel = w.tsel;
                let mut host = Targets {
                    m,
                    world,
                    ctx,
                    rng: &mut rng,
                    cands: &cands,
                    owner_hurt_by,
                    owner_hurt,
                    peaceful,
                    universal_anger,
                };
                sel.tick(&TARGET_SPECS, full, &mut host);
                self.mobs[i].wolf_ai_mut().tsel = sel;
            }
            // `HurtByTargetGoal.alertOthers` when it started this tick: every
            // wolf of the same owner without a target in the box the follow
            // range spans (10 up and down) takes the attacker, unless it is
            // allied to it (its owner).
            if let Some(foe) = self.mobs[i].goals.wolf.as_deref_mut().and_then(|w| w.alert.take()) {
                let reach = DVec3::new(FOLLOW_RANGE, 10.0, FOLLOW_RANGE);
                let (lo, hi) = (pos.floor() - reach, pos.floor() + DVec3::ONE + reach);
                for (j, o) in self.mobs.iter_mut().enumerate() {
                    let (a, b) = o.aabb();
                    let o_owner = o.animal.as_ref().and_then(|a| a.owner);
                    if j != i
                        && o.kind == MobKind::Wolf
                        && o.alive()
                        && a.cmplt(hi).all()
                        && b.cmpgt(lo).all()
                        && o.wolf_target().is_none()
                        && o_owner == owner
                        && o_owner.map(Foe::Player) != Some(foe)
                    {
                        o.set_wolf_target(Some(foe));
                    }
                }
            }
        }
        // Refresh mob targets' views and `updatePersistentAnger(level, true)`.
        for i in 0..self.mobs.len() {
            if self.mobs[i].kind != MobKind::Wolf || !self.mobs[i].alive() || !self.mobs[i].simulation_active {
                continue;
            }
            let target = self.mobs[i].wolf_target();
            let view = match target {
                Some(Foe::Mob(u)) => self.mobs.iter().find(|c| c.uid == u).map(|c| View {
                    pos: c.pos,
                    eye: c.eye_height(),
                    shape: c.shape(),
                    alive: c.alive(),
                }),
                _ => None,
            };
            let m = &mut self.mobs[i];
            let mut rng = own_rng(m.uid, m.goals.ticks, 1);
            if let Some(w) = m.goals.wolf.as_deref_mut() {
                w.view = view;
            }
            m.wolf_update_anger(target, view, ctx, peaceful, &mut rng);
        }
    }
}

impl Mob {
    /// `NeutralMob.updatePersistentAnger(level, true)`.
    fn wolf_update_anger(&mut self, target: Option<Foe>, view: Option<View>, ctx: &Ctx, peaceful: bool, rng: &mut Rng) {
        let persistent = self.angry_player.map(Foe::Player).or(self.wolf_angry_mob().map(Foe::Mob));
        // A dead mob target that was the anger target ends the anger.
        if let (Some(Foe::Mob(u)), Some(v)) = (target, view)
            && !v.alive
            && persistent == Some(Foe::Mob(u))
        {
            self.stop_being_angry();
            return;
        }
        if let Some(t) = target {
            let new = persistent != Some(t);
            if new {
                match t {
                    Foe::Player(p) => {
                        self.angry_player = Some(p);
                        self.set_wolf_angry_mob(None);
                    }
                    Foe::Mob(u) => {
                        self.angry_player = None;
                        self.set_wolf_angry_mob(Some(u));
                    }
                }
                self.neutral_universal = false;
            }
            self.wolf_anger_timer(rng);
        }
        let persistent = self.angry_player.map(Foe::Player).or(self.wolf_angry_mob().map(Foe::Mob));
        let valid_player = |f: Option<Foe>| match f {
            Some(Foe::Player(id)) => !peaceful && ctx.players.iter().any(|t| t.id == id && t.targetable),
            _ => false,
        };
        if persistent.is_some() && self.provoked <= 0.0 && (target.is_none() || !valid_player(target)) {
            self.stop_being_angry();
        }
        if let Some(Foe::Player(id)) = persistent
            && (peaceful || ctx.players.iter().any(|t| t.id == id && !t.targetable))
        {
            self.stop_being_angry();
        }
    }
}

#[cfg(test)]
mod tests;

// v1.5 Track 1: wolf coats.
#[cfg(test)]
mod coats;
