//! v1.0 second gap round R11d: bees on the shared goal selector
//! ([`super::selector`]), from Java 26.3's `Bee`, replacing the condensed
//! steering `entity::bee::steer` used to do.
//!
//! `Bee.registerGoals`, in registration order:
//!
//! | Priority | Goal | Flags |
//! |---|---|---|
//! | 0 | `BeeAttackGoal` (`MeleeAttackGoal(1.4, true)`, every tick) | move, look |
//! | 1 | `BeeEnterHiveGoal` | none |
//! | 2 | `BreedGoal(1.0)` | move, look |
//! | 3 | `TemptGoal(1.25, #bee_food, false)` | move, look |
//! | 3 | `ValidateHiveGoal` | none |
//! | 3 | `ValidateFlowerGoal` | none |
//! | 4 | `BeePollinateGoal` (every tick) | move |
//! | 5 | `FollowParentGoal(1.25)` | none |
//! | 5 | `BeeLocateHiveGoal` | none |
//! | 5 | `BeeGoToHiveGoal` | move |
//! | 6 | `BeeGoToKnownFlowerGoal` | move |
//! | 7 | `BeeGrowCropGoal` | none |
//! | 8 | `BeeWanderGoal` | move |
//! | 9 | `FloatGoal` (every tick) | jump |
//!
//! The target selector: `BeeHurtByOtherGoal` (1, `HurtByTargetGoal` with
//! `setAlertOthers()`; other bees take the attacker only when this bee can
//! see it), `BeeBecomeAngryTargetGoal` (2, `NearestAttackableTargetGoal
//! <Player>(10, true, false, isAngryAt)` while angry and unstung) and
//! `ResetUniversalAngerTargetGoal(true)` (3, no flags). The entity pass runs
//! it before the bees think ([`Entities::bee_upkeep`]), as
//! `Mob.serverAiStep` runs the target selector before the goal selector.
//!
//! Every `BaseBeeGoal` (entering, validating, pollinating, the hive and
//! flower goals, growing crops) refuses to start or go on while the bee is
//! angry. The navigation doesn't tick while `BeePollinateGoal` pollinates
//! (`Bee.createNavigation`'s override): the bee flies straight to its hover
//! spot by the move control at 0.35. Anger follows `NeutralMob`: a target
//! starts the persistent anger timer (`updatePersistentAnger`, in
//! `customServerAiStep`, [`Mob::bee_after_goals`]), and a sting ends it.
//!
//! The goals' state isn't saved, as in Java; the bee's own fields are
//! ([`crate::entity::bee::State`]). `remainingCooldownBeforeLocatingNewFlower`
//! is rolled 20 to 60 and the hive cooldown cleared when the bee is made or
//! loaded, as Java's constructor does.
use glam::{DVec3, IVec3};

use super::goals::Foe;
use super::registered::{Reg, Slot as S, r};
use super::selector::{self, Host, JUMP, LOOK, MOVE, Selector, Spec, TARGET, every_tick, reduced, spec};
use super::{JavaGoals, Mob, MobKind, line_of_sight};
use crate::entity::path;
use crate::entity::{Ctx, Entities, EntityEvent, MobSound, MobWorld, PlayerId, Rng, bee};
use crate::physics::Shape;

/// The bee's own goals ([`S::Own`]).
pub(super) const ATTACK: u8 = 0;
pub(super) const ENTER: u8 = 1;
pub(super) const VALIDATE_HIVE: u8 = 2;
pub(super) const VALIDATE_FLOWER: u8 = 3;
pub(super) const POLLINATE: u8 = 4;
pub(super) const LOCATE_HIVE: u8 = 5;
pub(super) const GO_TO_HIVE: u8 = 6;
pub(super) const GO_TO_FLOWER: u8 = 7;
pub(super) const GROW: u8 = 8;
pub(super) const WANDER: u8 = 9;

/// `Bee.registerGoals` (`goals::BEE` is breed, tempt, follow parent).
pub(super) const BEE: &[Reg] = &[
    r(every_tick(0, MOVE | LOOK), S::Own(ATTACK)),
    r(spec(1, 0), S::Own(ENTER)),
    r(spec(2, MOVE | LOOK), S::Table(0)),
    r(spec(3, MOVE | LOOK), S::Table(1)),
    r(spec(3, 0), S::Own(VALIDATE_HIVE)),
    r(spec(3, 0), S::Own(VALIDATE_FLOWER)),
    r(every_tick(4, MOVE), S::Own(POLLINATE)),
    r(spec(5, 0), S::Table(2)),
    r(spec(5, 0), S::Own(LOCATE_HIVE)),
    r(spec(5, MOVE), S::Own(GO_TO_HIVE)),
    r(spec(6, MOVE), S::Own(GO_TO_FLOWER)),
    r(spec(7, 0), S::Own(GROW)),
    r(spec(8, MOVE), S::Own(WANDER)),
    r(every_tick(9, JUMP), S::Float),
];

/// The target selector's goals.
const HURT_BY: usize = 0;
const ANGRY: usize = 1;
const RESET: usize = 2;
const TARGET_SPECS: [Spec; 3] = [spec(1, TARGET), spec(2, TARGET), spec(3, 0)];

/// `Bee`'s distances: `TOO_FAR_DISTANCE`, `HIVE_CLOSE_ENOUGH_DISTANCE`,
/// `PATHFIND_TO_HIVE_WHEN_CLOSER_THAN`, `HIVE_SEARCH_DISTANCE`.
const TOO_FAR: i32 = 48;
const PATHFIND_CLOSER: i32 = 16;
const HIVE_SEARCH: i32 = 20;
/// `FOLLOW_RANGE` (the default 16).
const FOLLOW: f64 = 16.0;
/// `LivingEntity.baseTick` forgets `lastHurtByMob` 100 ticks after the hurt.
const HURT_BY_MEMORY: u32 = 100;
/// `BeePollinateGoal.SPEED_MODIFIER`.
const POLLINATE_SPEED: f64 = 0.35;

/// What a bee knows of a mob it may target, refreshed by the entity pass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct View {
    pub pos: DVec3,
    pub eye: f64,
    pub shape: Shape,
    pub alive: bool,
}

/// The goals' state (never saved, as Java's goals aren't).
#[derive(Clone, Debug, Default)]
pub(crate) struct Goals {
    /// `bee.getRandom()`, seeded from the uid when first used.
    rng: Option<Rng>,
    /// `Mob.target`.
    pub(crate) target: Option<Foe>,
    /// The target's latest view when it is a mob.
    view: Option<View>,
    /// The target selector and its goals' state.
    tsel: Selector,
    /// `TargetGoal.targetMob` of the running target goal.
    goal_target: Option<Foe>,
    /// `NearestAttackableTargetGoal.target`, found by `canUse`.
    found: Option<Foe>,
    /// `HurtByTargetGoal.timestamp`.
    hurt_stamp: u32,
    /// `ResetUniversalAngerTargetGoal.lastHurtByPlayerTimestamp`.
    universal_stamp: u32,
    /// `TargetGoal.unseenTicks` and `unseenMemoryTicks`.
    unseen: i32,
    unseen_memory: i32,
    /// `HurtByTargetGoal.start`'s `alertOthers`, for the entity pass.
    alert: Option<Foe>,
    /// `ResetUniversalAngerTargetGoal.start`, for the entity pass.
    universal: bool,
    /// `MeleeAttackGoal`: `lastCanUseCheck`, `ticksUntilNextAttack`,
    /// `ticksUntilNextPathRecalculation` and `pathedTargetX/Y/Z`.
    melee_check: Option<u32>,
    next_attack: i32,
    repath: i32,
    pathed: Option<DVec3>,
    /// `BeePollinateGoal`: `successfulPollinatingTicks`, `lastSoundPlayedTick`,
    /// `hoverPos`, `pollinatingTicks` and `unreachableFlowerCache` (flower,
    /// game time until which it is skipped).
    successful: i32,
    last_sound: i32,
    hover: Option<DVec3>,
    pollinating_ticks: i32,
    unreachable: Vec<(IVec3, u32)>,
    /// The move control's wanted position this tick (`setWantedPosition`).
    wanted: Option<(DVec3, f64)>,
    /// `BeeGoToHiveGoal`: `travellingTicks`, `blacklistedTargets`,
    /// `lastPath` and `ticksStuck`.
    hive_travel: i32,
    blacklist: Vec<IVec3>,
    last_path: Option<Vec<IVec3>>,
    stuck: i32,
    /// `BeeGoToKnownFlowerGoal.travellingTicks`.
    flower_travel: i32,
    /// `ValidateHiveGoal` and `ValidateFlowerGoal`: the cooldown (20 to 40,
    /// rolled once) and `lastValidateTick`.
    hive_check: (u32, Option<u32>),
    flower_check: (u32, Option<u32>),
    /// `PathNavigation.maxVisitedNodesMultiplier`.
    node_mult: f32,
    /// `BeeGrowCropGoal.tick` rolled a growth: the entity pass grows the
    /// crops under the bee.
    pub(crate) grow: bool,
    /// The wander spot `BeeWanderGoal` picked as it started.
    wander_to: Option<DVec3>,
    /// `MeleeAttackGoal.path`, found by `canUse` for `start`.
    melee_path: Option<path::Path>,
    /// `MeleeAttackGoal.stop` ran: the creative check follows the goals.
    melee_stop: bool,
}

/// Whether the persistent anger target is `foe`.
fn persistent_is(s: &bee::State, foe: Foe) -> bool {
    match foe {
        Foe::Player(p) => s.target == Some(p.0),
        Foe::Mob(u) => s.angry_mob == Some(u),
    }
}

impl Mob {
    pub(crate) fn bee_goals(&self) -> Option<&Goals> {
        match self.java_goals.as_deref() {
            Some(JavaGoals::Bee(b)) => Some(b),
            _ => None,
        }
    }

    pub(crate) fn bee_goals_mut(&mut self) -> &mut Goals {
        let fresh = !matches!(self.java_goals.as_deref(), Some(JavaGoals::Bee(_)));
        if fresh {
            self.java_goals = Some(Box::new(JavaGoals::Bee(Goals::default())));
        }
        let uid = self.uid;
        let first = matches!(self.java_goals.as_deref(), Some(JavaGoals::Bee(g)) if g.rng.is_none());
        if first {
            // The constructor's rolls: the validate goals' cooldowns and the
            // flower search cooldown; the hive search cooldown starts at 0.
            let mut rng = Rng::new(u64::from(uid).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xB2EE_5EED);
            let hive = 20 + rng.next_int(21);
            let flower = 20 + rng.next_int(21);
            let flower_cooldown = 20 + rng.next_int(41) as u16;
            if let Some(s) = &mut self.bee {
                s.flower_cooldown = flower_cooldown;
                s.search = 0;
                // `readPersistentAngerSaveData`: the target is the saved
                // `angry_at`, if it is around.
                let target = s.target.map(|p| Foe::Player(PlayerId(p))).or(s.angry_mob.map(Foe::Mob));
                if let Some(JavaGoals::Bee(g)) = self.java_goals.as_deref_mut() {
                    g.target = if s.anger > 0 { target } else { None };
                }
            }
            if let Some(JavaGoals::Bee(g)) = self.java_goals.as_deref_mut() {
                g.hive_check = (hive, None);
                g.flower_check = (flower, None);
                g.node_mult = 1.0;
                g.rng = Some(rng);
            }
        }
        match self.java_goals.as_deref_mut() {
            Some(JavaGoals::Bee(b)) => b,
            _ => unreachable!(),
        }
    }

    fn bee(&self) -> bee::State {
        self.bee.unwrap_or_default()
    }

    fn bee_mut(&mut self) -> &mut bee::State {
        self.bee.get_or_insert_with(Default::default)
    }

    /// One draw from the bee's own random source.
    fn bee_rng(&mut self) -> &mut Rng {
        self.bee_goals_mut().rng.as_mut().expect("seeded")
    }

    /// `Mob.getTarget`.
    pub(crate) fn bee_target(&self) -> Option<Foe> {
        self.bee_goals().and_then(|g| g.target)
    }

    /// `Mob.setTarget(player)` (the hive's anger and release).
    pub(crate) fn set_bee_target_player(&mut self, player: PlayerId) {
        self.set_bee_target(Some(Foe::Player(player)));
    }

    /// The target when it is a player.
    #[cfg(test)]
    pub(crate) fn bee_target_player(&self) -> Option<PlayerId> {
        match self.bee_target() {
            Some(Foe::Player(p)) => Some(p),
            _ => None,
        }
    }

    /// `Mob.setTarget`.
    pub(crate) fn set_bee_target(&mut self, target: Option<Foe>) {
        let g = self.bee_goals_mut();
        if g.target != target {
            g.view = None;
        }
        g.target = target;
    }

    /// `NeutralMob.stopBeingAngry`: no last attacker, no persistent target,
    /// no target, no anger.
    pub(crate) fn bee_stop_being_angry(&mut self) {
        self.hurt_by = None;
        if let Some(s) = &mut self.bee {
            s.anger = 0;
            s.target = None;
            s.angry_mob = None;
        }
        if self.bee_goals().is_some() {
            self.set_bee_target(None);
        }
    }

    /// `isAngry`.
    fn bee_angry(&self) -> bool {
        self.bee.is_some_and(|s| s.anger > 0)
    }

    /// The bee's block (`blockPosition`).
    fn bee_block(&self) -> IVec3 {
        self.pos.floor().as_ivec3()
    }

    /// `Bee.closerThan(pos, d)`: block distance under `d`.
    fn bee_closer(&self, p: IVec3, d: i32) -> bool {
        (p - self.bee_block()).as_i64vec3().length_squared() < i64::from(d) * i64::from(d)
    }

    /// `getBeehiveBlockEntity() != null` (`isHiveValid`): a hive within 48
    /// blocks with its block entity.
    fn bee_hive_valid<W: MobWorld + ?Sized>(&self, w: &W) -> bool {
        self.bee().hive.map(IVec3::from_array).is_some_and(|p| {
            self.bee_closer(p, TOO_FAR) && w.block(p).is_some_and(|b| crate::world::bees::hive(b).is_some())
        })
    }

    /// `dropHive`.
    fn bee_drop_hive(&mut self) {
        let s = self.bee_mut();
        s.hive = None;
        s.search = 200;
    }

    /// `dropFlower`.
    fn bee_drop_flower(&mut self) {
        let roll = 20 + self.bee_rng().next_int(41) as u16;
        let s = self.bee_mut();
        s.flower = None;
        s.flower_cooldown = roll;
    }

    /// `wantsToEnterHive`.
    fn bee_wants_hive<W: MobWorld + ?Sized>(&self, w: &W, ctx: &Ctx) -> bool {
        let s = self.bee();
        if s.cannot_enter > 0 || s.pollinating || s.stung || self.bee_target().is_some() {
            return false;
        }
        // `BEES_STAY_IN_HIVE` (the night and, R18, the rain level above 0)
        // or 3600 ticks without nectar.
        let wants =
            s.nectar || s.since_pollination > 3600 || w.bees_stay_for_rain(ctx.raining) || w.bee_night(ctx.daylight);
        wants && !s.hive.is_some_and(|p| bee::near_fire(w, IVec3::from_array(p)))
    }

    /// `pathfindRandomlyTowards`: a spot toward `target` by
    /// `AirRandomPos.getPosTowards`, then a path to it at half the node
    /// budget.
    fn bee_path_randomly<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, target: IVec3) {
        let to = target.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        let here = self.bee_block();
        let dy = to.y as i32 - here.y;
        let adjust = if dy > 2 {
            4
        } else if dy < -2 {
            -4
        } else {
            0
        };
        let dist = (target - here).abs().element_sum();
        let (h, v) = if dist < 15 { (dist / 2, dist / 2) } else { (6, 8) };
        let mut rng = self.bee_goals_mut().rng.take().expect("seeded");
        let spot = self.air_pos_towards(w, ctx, &mut rng, h, v, adjust, to, std::f64::consts::PI / 10.0);
        self.bee_goals_mut().rng = Some(rng);
        if let Some(at) = spot {
            self.bee_goals_mut().node_mult = 0.5;
            self.bee_move_to(w, at.floor().as_ivec3(), 1, 1.0);
        }
    }

    /// `AirRandomPos.getPosTowards(h, v, flying, towards, max)`: the best of
    /// ten `AirAndWaterRandomPos` spots toward `towards` out of water.
    #[allow(clippy::too_many_arguments)]
    fn air_pos_towards<W: MobWorld + ?Sized>(
        &self,
        w: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        h: i32,
        v: i32,
        flying: i32,
        towards: DVec3,
        max: f64,
    ) -> Option<DVec3> {
        let dir = towards - self.pos;
        let mut best: Option<(f32, IVec3)> = None;
        for _ in 0..10 {
            let Some(d) = Self::direction_within(rng, h, v, flying, dir, max) else { continue };
            let p = (self.pos + d.as_dvec3()).floor().as_ivec3();
            if !(w.min_y()..=319).contains(&p.y) || !self.within_home(p) {
                continue;
            }
            let mut q = p;
            while q.y <= 319 && w.block(q).is_some_and(|b| b.is_solid()) {
                q.y += 1;
            }
            if self.caps(false).malus.get(path::static_type(w, q)) != 0.0 {
                continue;
            }
            // `GoalUtils.isWater`.
            if w.block(q).is_some_and(|b| b.holds_water()) {
                continue;
            }
            let value = self.walk_value(w, ctx, q);
            if value > best.map_or(f32::NEG_INFINITY, |(b, _)| b) {
                best = Some((value, q));
            }
        }
        best.map(|(_, p)| p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5))
    }

    /// `navigation.moveTo(pos, reach, speed)` with the bee's node budget.
    /// Whether a path was set.
    fn bee_move_to<W: MobWorld + ?Sized>(&mut self, w: &W, goal: IVec3, reach: i32, speed: f64) -> bool {
        let path = self.bee_create_path(w, goal, reach);
        let mover = self.mover(speed);
        self.nav.move_to(w, path, &mover)
    }

    /// `navigation.createPath(pos, reach)`, leaving the navigation alone.
    fn bee_create_path<W: MobWorld + ?Sized>(&self, w: &W, goal: IVec3, reach: i32) -> Option<path::Path> {
        let mut caps = self.caps(false);
        let mult = self.bee_goals().map_or(1.0, |g| g.node_mult);
        caps.max_visited = (caps.max_visited as f32 * mult) as u32;
        let mover = self.mover(1.0);
        if !caps.evaluator.can_update(&mover, caps.can_float) || w.block(goal).is_none() {
            return None;
        }
        let start = path::Start { pos: self.pos, on_ground: self.on_ground, in_water: self.in_water };
        path::find_path(w, &caps, start, &[goal], reach)
    }

    /// `PathNavigation.resetMaxVisitedNodesMultiplier`.
    fn bee_reset_nodes(&mut self) {
        self.bee_goals_mut().node_mult = 1.0;
    }

    // ------------------------------------------------------------ attack

    /// The target's view this tick.
    fn bee_view(&self, ctx: &Ctx) -> Option<(Foe, View)> {
        let g = self.bee_goals()?;
        match g.target? {
            Foe::Player(id) => ctx.players.iter().find(|t| t.id == id).map(|t| (Foe::Player(id), player_view(t))),
            Foe::Mob(uid) => g.view.map(|v| (Foe::Mob(uid), v)),
        }
    }

    /// `BeeAttackGoal.canUse`: `MeleeAttackGoal.canUse` (every 20 ticks, a
    /// living target with a path to it or within reach), angry and
    /// unstung.
    fn bee_attack_can_use<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx) -> bool {
        let now = self.goals.ticks;
        if self.bee_goals().and_then(|g| g.melee_check).is_some_and(|t| now.wrapping_sub(t) < 20) {
            return false;
        }
        self.bee_goals_mut().melee_check = Some(now);
        let Some((_, v)) = self.bee_view(ctx) else { return false };
        if !v.alive {
            return false;
        }
        let path = self.bee_create_path(w, v.pos.floor().as_ivec3(), 0);
        let usable = path.is_some() || crate::entity::endermite::within_melee(self.pos, self.shape(), v.pos, v.shape);
        self.bee_goals_mut().melee_path = path;
        usable && self.bee_angry() && !self.bee().stung
    }

    /// `BeeAttackGoal.canContinueToUse`: a living target inside any home,
    /// not a creative or spectating player, while angry and unstung.
    fn bee_attack_can_continue(&self, ctx: &Ctx) -> bool {
        let Some((foe, v)) = self.bee_view(ctx) else { return false };
        if !v.alive || !self.within_home(v.pos.floor().as_ivec3()) {
            return false;
        }
        let creative = match foe {
            Foe::Player(id) => ctx.players.iter().any(|t| t.id == id && !t.targetable),
            Foe::Mob(_) => false,
        };
        !creative && self.bee_angry() && !self.bee().stung
    }

    /// `MeleeAttackGoal.start`: the path `canUse` found at 1.4.
    fn bee_attack_start<W: MobWorld + ?Sized>(&mut self, w: &W) {
        let path = self.bee_goals_mut().melee_path.take();
        let mover = self.mover(1.4);
        self.nav.move_to(w, path, &mover);
        let g = self.bee_goals_mut();
        g.repath = 0;
        g.next_attack = 0;
    }

    /// `MeleeAttackGoal.tick`: look at it (the bee's look control doesn't
    /// turn the head while angry), path to it on Java's cadence, sting when
    /// the 20-tick wait is over, within reach and in sight.
    fn bee_attack_tick<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, events: &mut Vec<EntityEvent>) {
        let Some((foe, v)) = self.bee_view(ctx) else { return };
        self.set_look_at(v.pos + DVec3::Y * v.eye, 30.0, 30.0);
        let (repath, pathed) = {
            let g = self.bee_goals_mut();
            g.repath = (g.repath - 1).max(0);
            (g.repath, g.pathed)
        };
        // `followingTargetEvenIfNotSeen`: no sight needed to repath.
        if repath <= 0 {
            let moved = pathed.is_none_or(|p| v.pos.distance_squared(p) >= 1.0);
            let roll = !moved && self.bee_rng().next_f32() < 0.05;
            if moved || roll {
                let mut next = 4 + self.bee_rng().next_int(7) as i32;
                let d2 = self.pos.distance_squared(v.pos);
                if d2 > 1024.0 {
                    next += 10;
                } else if d2 > 256.0 {
                    next += 5;
                }
                if !self.bee_move_to(w, v.pos.floor().as_ivec3(), 0, 1.4) {
                    next += 15;
                }
                let g = self.bee_goals_mut();
                g.pathed = Some(v.pos);
                g.repath = next;
            }
        }
        let g = self.bee_goals_mut();
        g.next_attack = (g.next_attack - 1).max(0);
        let ready = g.next_attack <= 0;
        let eye = self.look_eye();
        if ready
            && crate::entity::endermite::within_melee(self.pos, self.shape(), v.pos, v.shape)
            && line_of_sight(w, eye, v.pos + DVec3::Y * v.eye)
        {
            self.bee_goals_mut().next_attack = 20;
            self.attack_anim = 0.35;
            self.attack_cooldown = 1.0;
            match foe {
                Foe::Player(player) => {
                    // `Bee.doHurtTarget`: Poison for 10 seconds on Normal,
                    // 18 on Hard; the app confirms the hurt.
                    let poison = match self.difficulty {
                        crate::simulation::difficulty::Difficulty::Normal => 200,
                        crate::simulation::difficulty::Difficulty::Hard => 360,
                        _ => 0,
                    };
                    events.push(EntityEvent::BeeSting { uid: self.uid, player, poison });
                }
                Foe::Mob(target) => {
                    let dir = (v.pos - self.pos).with_y(0.0).normalize_or(DVec3::X);
                    events.push(EntityEvent::MobHit {
                        target,
                        attacker: self.uid,
                        damage: 2.0,
                        knockback: dir * 4.0 + DVec3::Y * 2.0,
                        melee: true,
                    });
                }
            }
        }
    }

    // ------------------------------------------------------------ hive

    /// `BeeEnterHiveGoal.canBeeUse`: a hive within 2 blocks of its centre
    /// the bee wants to enter, with room (a full one is forgotten).
    fn bee_enter_can_use<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx) -> bool {
        let Some(p) = self.bee().hive.map(IVec3::from_array) else { return false };
        if !self.bee_wants_hive(w, ctx) || (p.as_dvec3() + DVec3::splat(0.5)).distance_squared(self.pos) >= 4.0 {
            return false;
        }
        if !self.bee_hive_valid(w) {
            return false;
        }
        if w.bee_hive_full(p) {
            self.bee_mut().hive = None;
            return false;
        }
        true
    }

    /// `BeeLocateHiveGoal.start`: the nearest hive with room within 20
    /// blocks that isn't blacklisted; failing that the nearest, with the
    /// blacklist cleared.
    fn bee_locate_hive<W: MobWorld + ?Sized>(&mut self, w: &W) {
        self.bee_mut().search = 200;
        let here = self.bee_block();
        let mut hives = Vec::new();
        w.bee_hives(here, &mut |p, full| {
            let d = (p - here).as_i64vec3().length_squared();
            if !full && d <= i64::from(HIVE_SEARCH * HIVE_SEARCH) {
                hives.push((d, p));
            }
        });
        hives.sort_by_key(|&(d, _)| d);
        if hives.is_empty() {
            return;
        }
        let blacklist = self.bee_goals().map(|g| g.blacklist.clone()).unwrap_or_default();
        if let Some(&(_, p)) = hives.iter().find(|(_, p)| !blacklist.contains(p)) {
            self.bee_mut().hive = Some(p.to_array());
            return;
        }
        self.bee_goals_mut().blacklist.clear();
        self.bee_mut().hive = Some(hives[0].1.to_array());
    }

    /// `BeeGoToHiveGoal.hasReachedTarget`.
    fn bee_reached(&self, p: IVec3) -> bool {
        self.bee_closer(p, 2)
            || self.nav.path.as_ref().is_some_and(|path| path.target == p && path.reached && path.is_done())
    }

    /// `BeeGoToHiveGoal.canBeeUse`.
    fn bee_go_home_can_use<W: MobWorld + ?Sized>(&self, w: &W, ctx: &Ctx) -> bool {
        let Some(p) = self.bee().hive.map(IVec3::from_array) else { return false };
        self.bee_closer(p, TOO_FAR)
            && self.restrict.is_none()
            && self.bee_wants_hive(w, ctx)
            && !self.bee_reached(p)
            && w.block(p).is_some_and(|b| crate::world::bees::hive(b).is_some())
    }

    /// `dropAndBlacklistHive`: at most three blacklisted hives.
    fn bee_blacklist_hive(&mut self) {
        if let Some(p) = self.bee().hive.map(IVec3::from_array) {
            let g = self.bee_goals_mut();
            g.blacklist.push(p);
            while g.blacklist.len() > 3 {
                g.blacklist.remove(0);
            }
        }
        self.bee_drop_hive();
    }

    /// `BeeGoToHiveGoal.tick`: give up after `adjustedTickDelay(2400)`; when
    /// the navigation is idle, fly toward a far hive in hops, or path
    /// straight to a near one (blacklisting it if the path can't reach,
    /// dropping it after 60 updates on the same path).
    fn bee_go_home_tick<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx) {
        let Some(p) = self.bee().hive.map(IVec3::from_array) else { return };
        let g = self.bee_goals_mut();
        g.hive_travel += 1;
        if g.hive_travel > reduced(2400) {
            self.bee_blacklist_hive();
            return;
        }
        if !self.nav.is_done() {
            return;
        }
        if !self.bee_closer(p, PATHFIND_CLOSER) {
            if !self.bee_closer(p, TOO_FAR) {
                self.bee_drop_hive();
            } else {
                self.bee_path_randomly(w, ctx, p);
            }
            return;
        }
        // `pathfindDirectlyTowards`.
        let reach = if self.bee_closer(p, 3) { 1 } else { 2 };
        self.bee_goals_mut().node_mult = 10.0;
        self.bee_move_to(w, p, reach, 1.0);
        let path = self.nav.path.clone();
        if !path.as_ref().is_some_and(|p| p.reached) {
            self.bee_blacklist_hive();
            return;
        }
        let nodes: Vec<IVec3> = path.map(|p| p.nodes.iter().map(|n| n.pos).collect()).unwrap_or_default();
        let g = self.bee_goals_mut();
        if g.last_path.as_ref() == Some(&nodes) {
            g.stuck += 1;
            if g.stuck > 60 {
                g.stuck = 0;
                self.bee_drop_hive();
            }
        } else {
            g.last_path = Some(nodes);
        }
    }

    // ------------------------------------------------------------ flowers

    /// `BeeGoToKnownFlowerGoal.canBeeUse`: a saved flower, no home
    /// restriction, more than 600 ticks without nectar, and 2 blocks or
    /// more away.
    fn bee_go_flower_can_use(&self) -> bool {
        let s = self.bee();
        s.flower
            .map(IVec3::from_array)
            .is_some_and(|p| self.restrict.is_none() && s.since_pollination > 600 && !self.bee_closer(p, 2))
    }

    /// `BeeGoToKnownFlowerGoal.tick`.
    fn bee_go_flower_tick<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx) {
        let Some(p) = self.bee().flower.map(IVec3::from_array) else { return };
        let g = self.bee_goals_mut();
        g.flower_travel += 1;
        if g.flower_travel > reduced(2400) {
            self.bee_drop_flower();
        } else if self.nav.is_done() {
            if !self.bee_closer(p, TOO_FAR) {
                self.bee_drop_flower();
            } else {
                self.bee_path_randomly(w, ctx, p);
            }
        }
    }

    /// `BeePollinateGoal.findNearbyFlower`: the first flower bees like, in
    /// the Manhattan order of the box 5 around the bee
    /// (`BlockPos.withinBoxByManhattanDistance`), that the bee can path to;
    /// flowers it couldn't reach are skipped for 600 ticks.
    fn bee_find_flower<W: MobWorld + ?Sized>(&mut self, w: &W) -> Option<IVec3> {
        let now = self.goals.ticks;
        let old = std::mem::take(&mut self.bee_goals_mut().unreachable);
        let mut cache = Vec::new();
        let mut found = None;
        let here = self.bee_block();
        'search: for d in 0..=15i32 {
            let mx = d.min(5);
            for x in -mx..=mx {
                let my = (d - x.abs()).min(5);
                for y in -my..=my {
                    let z = d - x.abs() - y.abs();
                    if z > 5 {
                        continue;
                    }
                    let zs = [z, -z];
                    for &z in &zs[..if z == 0 { 1 } else { 2 }] {
                        let p = here + IVec3::new(x, y, z);
                        if !w.block(p).is_some_and(bee::attracts) {
                            continue;
                        }
                        if let Some(&(_, until)) = old.iter().find(|(q, _)| *q == p)
                            && now < until
                        {
                            cache.push((p, until));
                            continue;
                        }
                        if self.bee_create_path(w, p, 1).is_some_and(|path| path.reached) {
                            found = Some(p);
                            break 'search;
                        }
                        cache.push((p, now.wrapping_add(600)));
                    }
                }
            }
        }
        self.bee_goals_mut().unreachable = cache;
        found
    }

    /// `BeePollinateGoal.canBeeUse`.
    fn bee_pollinate_can_use<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx) -> bool {
        let s = self.bee();
        if s.flower_cooldown > 0 || s.nectar || ctx.raining {
            return false;
        }
        match self.bee_find_flower(w) {
            Some(p) => {
                self.bee_mut().flower = Some(p.to_array());
                // `navigation.moveTo(flower + 0.5, 1.2)`; the navigation
                // doesn't tick while it pollinates.
                self.bee_move_to(w, p, 1, 1.2);
                true
            }
            None => {
                let roll = 20 + self.bee_rng().next_int(41) as u16;
                self.bee_mut().flower_cooldown = roll;
                false
            }
        }
    }

    /// `BeePollinateGoal.canBeeContinueToUse`.
    fn bee_pollinate_can_continue(&mut self, ctx: &Ctx) -> bool {
        let s = self.bee();
        if !s.pollinating || s.flower.is_none() || ctx.raining {
            return false;
        }
        if self.bee_goals().is_some_and(|g| g.successful > 400) {
            return self.bee_rng().next_f32() < 0.2;
        }
        true
    }

    /// `BeePollinateGoal.tick` (every tick).
    fn bee_pollinate_tick(&mut self, events: &mut Vec<EntityEvent>) {
        let Some(flower) = self.bee().flower.map(IVec3::from_array) else { return };
        let g = self.bee_goals_mut();
        g.pollinating_ticks += 1;
        if g.pollinating_ticks > 600 {
            self.bee_drop_flower();
            self.bee_mut().pollinating = false;
            self.bee_mut().flower_cooldown = 200;
            return;
        }
        let at = flower.as_dvec3() + DVec3::new(0.5, f64::from(0.6_f32), 0.5);
        if at.distance(self.pos) > 1.0 {
            self.bee_goals_mut().hover = Some(at);
            self.bee_goals_mut().wanted = Some((at, POLLINATE_SPEED));
            return;
        }
        let hover = *self.bee_goals_mut().hover.get_or_insert(at);
        let arrived = self.pos.distance(hover) <= 0.1;
        let ticks = self.bee_goals().map_or(0, |g| g.pollinating_ticks);
        if !arrived && ticks > 600 {
            self.bee_drop_flower();
            return;
        }
        let mut set_wanted = true;
        if arrived {
            if self.bee_rng().next_int(25) == 0 {
                let offset = |rng: &mut Rng| f64::from((rng.next_f32() * 2.0 - 1.0) * 0.333_333_34);
                let ox = offset(self.bee_rng());
                let oz = offset(self.bee_rng());
                self.bee_goals_mut().hover = Some(DVec3::new(at.x + ox, at.y, at.z + oz));
                self.nav.stop();
            } else {
                set_wanted = false;
            }
            // `getLookControl().setLookAt(flowerPos)`.
            let x = self.max_head_x_rot();
            self.set_look_at(at, 10.0, x);
        }
        if set_wanted && let Some(h) = self.bee_goals().and_then(|g| g.hover) {
            self.bee_goals_mut().wanted = Some((h, POLLINATE_SPEED));
        }
        let g = self.bee_goals_mut();
        g.successful += 1;
        let (successful, last) = (g.successful, g.last_sound);
        if self.bee_rng().next_f32() < 0.05 && successful > last + 60 {
            self.bee_goals_mut().last_sound = successful;
            events.push(EntityEvent::Sound {
                sound: MobSound::Event(crate::event_cues::Cue::BeePollinate),
                pos: self.pos,
            });
        }
    }

    // ------------------------------------------------------------ wander

    /// `BeeWanderGoal.findPos`: toward the hive once 24 blocks or more from
    /// it, else along the view; `HoverRandomPos.getPos(8, 7, .., pi/2, 3,
    /// 1)`, then `AirAndWaterRandomPos.getPos(8, 4, -2, .., pi/2)`.
    fn bee_wander_pos<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx) -> Option<DVec3> {
        let s = self.bee();
        let threshold = 48 - if s.hive.is_none() && s.flower.is_none() { 16 } else { 24 };
        let hive = s.hive.map(IVec3::from_array);
        let dir = match hive {
            Some(p) if self.bee_hive_valid(w) && !self.bee_closer(p, threshold) => {
                (p.as_dvec3() + DVec3::splat(0.5) - self.pos).normalize_or_zero()
            }
            // `getViewVector(0)`: this game's yaw runs from +X.
            _ => DVec3::new(f64::from(self.yaw.cos()), 0.0, f64::from(self.yaw.sin())),
        };
        let mut rng = self.bee_goals_mut().rng.take().expect("seeded");
        let pos = self.hover_random_pos(w, ctx, &mut rng, dir).or_else(|| self.air_random_pos(w, ctx, &mut rng, dir));
        self.bee_goals_mut().rng = Some(rng);
        pos
    }

    // ------------------------------------------------------------ host

    pub(super) fn bee_can_use<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, goal: u8) -> bool {
        // `BaseBeeGoal.canUse`: never while angry.
        let base = !matches!(goal, ATTACK | WANDER);
        if base && self.bee_angry() {
            return false;
        }
        let now = self.goals.ticks;
        match goal {
            ATTACK => self.bee_attack_can_use(w, ctx),
            ENTER => self.bee_enter_can_use(w, ctx),
            VALIDATE_HIVE => {
                let (cd, last) = self.bee_goals_mut().hive_check;
                last.is_none_or(|l| now > l.wrapping_add(cd))
            }
            VALIDATE_FLOWER => {
                let (cd, last) = self.bee_goals_mut().flower_check;
                last.is_none_or(|l| now > l.wrapping_add(cd))
            }
            POLLINATE => self.bee_pollinate_can_use(w, ctx),
            LOCATE_HIVE => self.bee().search == 0 && self.bee().hive.is_none() && self.bee_wants_hive(w, ctx),
            GO_TO_HIVE => self.bee_go_home_can_use(w, ctx),
            GO_TO_FLOWER => self.bee_go_flower_can_use(),
            GROW => {
                if self.bee().crops >= 10 {
                    return false;
                }
                if self.bee_rng().next_f32() < 0.3 {
                    return false;
                }
                self.bee().nectar && self.bee_hive_valid(w)
            }
            WANDER => {
                if !self.nav.is_done() || self.bee_rng().next_int(10) != 0 {
                    return false;
                }
                // `start`'s `findPos`, rolled right after the chance.
                let at = self.bee_wander_pos(w, ctx);
                self.bee_goals_mut().wander_to = at;
                true
            }
            _ => false,
        }
    }

    pub(super) fn bee_can_continue<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, goal: u8) -> bool {
        let base = !matches!(goal, ATTACK | WANDER);
        if base && self.bee_angry() {
            return false;
        }
        match goal {
            ATTACK => self.bee_attack_can_continue(ctx),
            POLLINATE => self.bee_pollinate_can_continue(ctx),
            GO_TO_HIVE => self.bee_go_home_can_use(w, ctx),
            GO_TO_FLOWER => self.bee_go_flower_can_use(),
            GROW => self.bee_can_use(w, ctx, GROW),
            // `canContinueToUse`: the navigation is in progress.
            WANDER => !self.nav.is_done(),
            // Entering, validating and locating are one-shot.
            _ => false,
        }
    }

    pub(super) fn bee_start<W: MobWorld + ?Sized>(&mut self, w: &W, goal: u8) {
        let now = self.goals.ticks;
        match goal {
            ATTACK => self.bee_attack_start(w),
            // `addOccupant`: the entity pass puts it in the hive.
            ENTER => self.bee_mut().enter = true,
            VALIDATE_HIVE => {
                // A loaded hive cell that isn't a hive any more.
                if let Some(p) = self.bee().hive.map(IVec3::from_array)
                    && w.block(p).is_some()
                    && !self.bee_hive_valid(w)
                {
                    self.bee_drop_hive();
                }
                self.bee_goals_mut().hive_check.1 = Some(now);
            }
            VALIDATE_FLOWER => {
                if let Some(p) = self.bee().flower.map(IVec3::from_array)
                    && w.block(p).is_some_and(|b| !bee::attracts(b))
                {
                    self.bee_drop_flower();
                }
                self.bee_goals_mut().flower_check.1 = Some(now);
            }
            POLLINATE => {
                let g = self.bee_goals_mut();
                g.successful = 0;
                g.pollinating_ticks = 0;
                g.last_sound = 0;
                let s = self.bee_mut();
                s.pollinating = true;
                s.since_pollination = 0;
            }
            LOCATE_HIVE => self.bee_locate_hive(w),
            GO_TO_HIVE => {
                let g = self.bee_goals_mut();
                g.hive_travel = 0;
                g.stuck = 0;
            }
            GO_TO_FLOWER => self.bee_goals_mut().flower_travel = 0,
            WANDER => {
                if let Some(at) = self.bee_goals_mut().wander_to.take() {
                    self.bee_move_to(w, at.floor().as_ivec3(), 1, 1.0);
                }
            }
            _ => {}
        }
    }

    pub(super) fn bee_stop(&mut self, goal: u8) {
        match goal {
            ATTACK => {
                // `MeleeAttackGoal.stop` needs the players; the creative
                // check runs in `bee_after_goals`.
                self.bee_goals_mut().melee_stop = true;
                self.nav.stop();
            }
            POLLINATE => {
                if self.bee_goals().is_some_and(|g| g.successful > 400) {
                    // `setHasNectar(true)` resets the nectarless ticks.
                    let s = self.bee_mut();
                    s.nectar = true;
                    s.since_pollination = 0;
                }
                let s = self.bee_mut();
                s.pollinating = false;
                s.flower_cooldown = 200;
                self.nav.stop();
            }
            GO_TO_HIVE => {
                let g = self.bee_goals_mut();
                g.hive_travel = 0;
                g.stuck = 0;
                self.nav.stop();
                self.bee_reset_nodes();
            }
            GO_TO_FLOWER => {
                self.bee_goals_mut().flower_travel = 0;
                self.nav.stop();
                self.bee_reset_nodes();
            }
            _ => {}
        }
    }

    pub(super) fn bee_tick<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, goal: u8) {
        match goal {
            ATTACK => {
                let mut events = std::mem::take(&mut self.goals.raid_events);
                self.bee_attack_tick(w, ctx, &mut events);
                self.goals.raid_events = events;
            }
            POLLINATE => {
                let mut events = std::mem::take(&mut self.goals.raid_events);
                self.bee_pollinate_tick(&mut events);
                self.goals.raid_events = events;
            }
            GO_TO_HIVE => self.bee_go_home_tick(w, ctx),
            GO_TO_FLOWER => self.bee_go_flower_tick(w, ctx),
            GROW if self.bee_rng().next_int(reduced(30) as u32) == 0 => self.bee_goals_mut().grow = true,
            _ => {}
        }
    }

    /// This tick's movement: while pollinating, the move control's wanted
    /// spot (the navigation is held); otherwise the navigation's path.
    pub(super) fn bee_wish<W: MobWorld + ?Sized>(&mut self, w: &W) -> Option<(Option<DVec3>, f64)> {
        let wanted = self.bee_goals_mut().wanted.take();
        if self.bee().pollinating || wanted.is_some() && self.nav.is_done() {
            return Some(match wanted {
                // `FlyingMoveControl`: close enough, it stops.
                Some((at, speed)) if at.distance_squared(self.pos) >= f64::from(2.500_000_3e-7_f32) => {
                    (Some((at - self.pos).normalize_or_zero()), speed)
                }
                _ => (None, 0.0),
            });
        }
        if !self.nav.is_done() {
            let speed = self.nav.speed;
            return Some((self.follow_path(w, speed, false), speed));
        }
        Some((None, 0.0))
    }

    /// After the goals: the sting and pollination events, the attack's
    /// stop, then `customServerAiStep`'s `updatePersistentAnger(false)` and
    /// `aiStep`'s roll.
    pub(super) fn bee_after_goals<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, events: &mut Vec<EntityEvent>) {
        events.append(&mut self.goals.raid_events);
        // `aiStep`: every 20 ticks a hive that is gone is forgotten.
        if self.goals.ticks.is_multiple_of(20) && self.bee().hive.is_some() && !self.bee_hive_valid(w) {
            self.bee_mut().hive = None;
        }
        if std::mem::take(&mut self.bee_goals_mut().melee_stop)
            && let Some(Foe::Player(id)) = self.bee_target()
            && !ctx.players.iter().any(|t| t.id == id && t.targetable)
        {
            self.set_bee_target(None);
        }
        self.bee_update_anger(ctx);
        let roll = self.bee_angry()
            && !self.bee().stung
            && self.bee_view(ctx).is_some_and(|(_, v)| v.pos.distance_squared(self.pos) < 4.0);
        self.bee_mut().rolling = roll;
    }

    /// `NeutralMob.updatePersistentAnger(level, false)`.
    fn bee_update_anger(&mut self, ctx: &Ctx) {
        let s = self.bee();
        let target = self.bee_target();
        let persistent = s.target.map(|p| Foe::Player(PlayerId(p))).or(s.angry_mob.map(Foe::Mob));
        // A dead mob target that was the persistent one ends the anger.
        if let Some(Foe::Mob(u)) = target
            && persistent == Some(Foe::Mob(u))
            && self.bee_goals().and_then(|g| g.view).is_some_and(|v| !v.alive)
        {
            self.bee_stop_being_angry();
            return;
        }
        if let Some(t) = target
            && !persistent_is(&s, t)
        {
            let ticks = 400 + self.bee_rng().next_int(381) as u16;
            let s = self.bee_mut();
            match t {
                Foe::Player(p) => {
                    s.target = Some(p.0);
                    s.angry_mob = None;
                }
                Foe::Mob(u) => {
                    s.target = None;
                    s.angry_mob = Some(u);
                }
            }
            s.anger = ticks;
            self.neutral_universal = false;
        }
        let s = self.bee();
        if persistent.is_some() && s.anger == 0 {
            self.bee_stop_being_angry();
        }
        // A creative or spectating persistent player, or peaceful.
        if let Some(p) = self.bee().target {
            let peaceful = self.difficulty == crate::simulation::difficulty::Difficulty::Peaceful;
            let out = ctx.players.iter().find(|t| t.id.0 == p).is_some_and(|t| !t.targetable && t.alive);
            if peaceful || out {
                self.bee_stop_being_angry();
            }
        }
    }
}

/// A player's view.
fn player_view(t: &crate::entity::Target) -> View {
    View { pos: t.pos, eye: t.eye_height(), shape: t.shape, alive: t.alive && !t.spectator }
}

// ------------------------------------------------------------------ targets

/// The bee's target selector.
struct Targets<'a, W: MobWorld + ?Sized> {
    m: &'a mut Mob,
    world: &'a W,
    ctx: &'a Ctx,
    cands: &'a [(u32, View)],
    /// v1.12 Track 5: the bee's and its mob candidates' sides of
    /// `isAlliedTo`.
    ally: crate::entity::allies::Ally,
    allies: &'a [(u32, crate::entity::allies::Ally)],
    universal_anger: bool,
}

impl<W: MobWorld + ?Sized> Targets<'_, W> {
    fn view_of(&self, foe: Foe) -> Option<View> {
        match foe {
            Foe::Player(id) => self.ctx.players.iter().find(|t| t.id == id).map(player_view),
            Foe::Mob(uid) => self.cands.iter().find(|(u, _)| *u == uid).map(|(_, v)| *v),
        }
    }

    /// `Mob.canAttack`: a living target, never a creative or spectating
    /// player, nor a player on peaceful.
    fn can_attack(&self, foe: Foe) -> bool {
        match foe {
            Foe::Player(id) => {
                self.m.difficulty != crate::simulation::difficulty::Difficulty::Peaceful
                    && self.ctx.players.iter().any(|t| t.id == id && t.alive && t.targetable)
            }
            Foe::Mob(uid) => uid != self.m.uid && self.cands.iter().any(|(u, v)| *u == uid && v.alive),
        }
    }

    /// v1.12 Track 5: `isAlliedTo(foe)`, which `forCombat` targeting
    /// (`HURT_BY_TARGETING`, the angry goal's `NearestAttackableTargetGoal`)
    /// refuses.
    fn allied(&self, foe: Foe) -> bool {
        let other = match foe {
            Foe::Player(id) => self.ctx.players.iter().find(|t| t.id == id).map(crate::entity::allies::Ally::of_player),
            Foe::Mob(uid) => self.allies.iter().find(|(u, _)| *u == uid).map(|(_, a)| *a),
        };
        other.is_some_and(|o| crate::entity::allies::allied(self.ally, o))
    }

    /// `TargetGoal.canContinueToUse`'s team check: a target on the bee's
    /// own scoreboard team is dropped.
    fn teammate(&self, foe: Foe) -> bool {
        let team = self.ally.team;
        let other = match foe {
            Foe::Player(id) => self.ctx.players.iter().find(|t| t.id == id).and_then(|t| t.team.map(|(i, _)| i)),
            Foe::Mob(uid) => self.allies.iter().find(|(u, _)| *u == uid).and_then(|(_, a)| a.team),
        };
        team.is_some() && other == team
    }

    /// `getLastHurtByMob` within its 100 ticks, with its timestamp.
    fn last_hurt_by(&self) -> Option<(Foe, u32)> {
        self.m.hurt_by.filter(|_| self.m.hurt_by_mob_ticks <= HURT_BY_MEMORY)
    }

    /// `NeutralMob.isAngryAt`.
    fn angry_at(&self, foe: Foe) -> bool {
        if !self.can_attack(foe) {
            return false;
        }
        let s = self.m.bee();
        let all = self.universal_anger && s.anger > 0 && s.target.is_none() && s.angry_mob.is_none();
        matches!(foe, Foe::Player(_)) && all || persistent_is(&s, foe)
    }

    /// `TargetGoal.canContinueToUse` (`mustSee`).
    fn keep(&mut self) -> bool {
        let own = self.m.bee_goals().and_then(|g| g.goal_target);
        let Some(target) = self.m.bee_target().or(own) else { return false };
        if !self.can_attack(target) || self.teammate(target) {
            return false;
        }
        let Some(v) = self.view_of(target) else { return false };
        if self.m.pos.distance_squared(v.pos) > FOLLOW * FOLLOW {
            return false;
        }
        let seen = line_of_sight(self.world, self.m.look_eye(), v.pos + DVec3::Y * v.eye);
        let g = self.m.bee_goals_mut();
        if seen {
            g.unseen = 0;
        } else {
            g.unseen += 1;
            if g.unseen > reduced(g.unseen_memory) {
                return false;
            }
        }
        self.m.set_bee_target(Some(target));
        true
    }
}

impl<W: MobWorld + ?Sized> Host for Targets<'_, W> {
    fn can_use(&mut self, goal: usize) -> bool {
        match goal {
            HURT_BY => {
                let Some((foe, stamp)) = self.last_hurt_by() else { return false };
                if stamp == self.m.bee_goals_mut().hurt_stamp {
                    return false;
                }
                if matches!(foe, Foe::Player(_)) && self.universal_anger {
                    return false;
                }
                // `HURT_BY_TARGETING` ignores sight and invisibility; the
                // target must be inside any home.
                let home = self.view_of(foe).is_some_and(|v| self.m.within_home(v.pos.floor().as_ivec3()));
                self.can_attack(foe) && !self.allied(foe) && home
            }
            ANGRY => {
                let s = self.m.bee();
                if s.anger == 0 || s.stung {
                    return false;
                }
                if self.m.bee_rng().next_int(reduced(10) as u32) != 0 {
                    return false;
                }
                // `getNearestPlayer` to the eyes under `forCombat().range(16)`
                // (scaled by the player's visibility) and `isAngryAt`.
                let eye = self.m.look_eye();
                let pick = self
                    .ctx
                    .players
                    .iter()
                    .filter(|t| {
                        let foe = Foe::Player(t.id);
                        let range = t.detection_range_for(FOLLOW, MobKind::Bee);
                        self.angry_at(foe)
                            && !self.allied(foe)
                            && self.m.pos.distance_squared(t.pos) <= range * range
                            && line_of_sight(self.world, eye, t.eye())
                    })
                    .min_by(|a, b| a.pos.distance_squared(eye).total_cmp(&b.pos.distance_squared(eye)))
                    .map(|t| Foe::Player(t.id));
                self.m.bee_goals_mut().found = pick;
                pick.is_some()
            }
            RESET => {
                let Some((foe, stamp)) = self.last_hurt_by() else { return false };
                self.universal_anger && matches!(foe, Foe::Player(_)) && stamp > self.m.bee_goals_mut().universal_stamp
            }
            _ => false,
        }
    }

    fn can_continue(&mut self, goal: usize) -> bool {
        match goal {
            HURT_BY => self.m.bee_angry() && self.keep(),
            ANGRY => {
                let s = self.m.bee();
                if s.anger > 0 && !s.stung && self.m.bee_target().is_some() {
                    return self.keep();
                }
                self.m.bee_goals_mut().goal_target = None;
                false
            }
            RESET => self.can_use(RESET),
            _ => false,
        }
    }

    fn start(&mut self, goal: usize) {
        let hurt = self.last_hurt_by();
        let target = match goal {
            HURT_BY => {
                let (foe, stamp) = hurt.expect("canUse saw it");
                let g = self.m.bee_goals_mut();
                g.hurt_stamp = stamp;
                g.unseen_memory = 300;
                g.alert = Some(foe);
                Some(foe)
            }
            ANGRY => {
                let g = self.m.bee_goals_mut();
                g.unseen_memory = 60;
                g.found.take()
            }
            _ => {
                if let Some((_, stamp)) = hurt {
                    let g = self.m.bee_goals_mut();
                    g.universal_stamp = stamp;
                    g.universal = true;
                }
                return;
            }
        };
        let g = self.m.bee_goals_mut();
        g.unseen = 0;
        g.goal_target = target;
        self.m.set_bee_target(target);
    }

    fn stop(&mut self, goal: usize) {
        if goal != RESET {
            self.m.set_bee_target(None);
            self.m.bee_goals_mut().goal_target = None;
        }
    }

    fn tick(&mut self, _goal: usize) {}
}

impl Entities {
    /// v1.0 second gap round R11d: each bee's target selector, before the
    /// bees think, with the mobs it may target (its target and its last
    /// attacker); then `HurtByTargetGoal`'s alert, `ResetUniversalAnger
    /// TargetGoal`'s, and the views of mob targets.
    pub(in crate::entity) fn bee_upkeep<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx) {
        if !self.mobs.iter().any(|m| m.kind == MobKind::Bee) {
            return;
        }
        self.ensure_mob_ids();
        let universal_anger = self.neutral_universal_anger;
        for i in 0..self.mobs.len() {
            let m = &self.mobs[i];
            if m.kind != MobKind::Bee || !m.alive() || !m.simulation_active || m.dying.is_some() {
                continue;
            }
            let uid = m.uid;
            let wanted = [
                match m.bee_target() {
                    Some(Foe::Mob(u)) => Some(u),
                    _ => None,
                },
                match m.hurt_by {
                    Some((Foe::Mob(u), _)) => Some(u),
                    _ => None,
                },
            ];
            let cands: Vec<(u32, View)> = wanted
                .into_iter()
                .flatten()
                .filter_map(|u| self.mobs.iter().find(|c| c.uid == u && c.uid != uid && c.kind.can_be_mob_target()))
                .map(|c| (c.uid, View { pos: c.pos, eye: c.eye_height(), shape: c.shape(), alive: c.alive() }))
                .collect();
            let allies: Vec<(u32, crate::entity::allies::Ally)> = cands
                .iter()
                .filter_map(|(u, _)| self.mobs.iter().find(|c| c.uid == *u).map(|c| (*u, c.ally(ctx))))
                .collect();
            let ally = self.mobs[i].ally(ctx);
            let full = selector::full_update(self.mobs[i].goals.ticks, uid);
            let m = &mut self.mobs[i];
            let mut sel = m.bee_goals_mut().tsel;
            let mut host = Targets { m, world, ctx, cands: &cands, ally, allies: &allies, universal_anger };
            sel.tick(&TARGET_SPECS, full, &mut host);
            self.mobs[i].bee_goals_mut().tsel = sel;
            // `BeeHurtByOtherGoal.alertOthers`: every other bee without a
            // target in the box the follow range spans (10 up and down)
            // from the bee's position takes the attacker, if this bee can
            // see it.
            if let Some(foe) = self.mobs[i].bee_goals_mut().alert.take() {
                let at = match foe {
                    Foe::Player(id) => ctx.players.iter().find(|t| t.id == id).map(|t| t.eye()),
                    Foe::Mob(u) => cands.iter().find(|(c, _)| *c == u).map(|(_, v)| v.pos + DVec3::Y * v.eye),
                };
                let eye = self.mobs[i].look_eye();
                let seen = at.is_some_and(|a| line_of_sight(world, eye, a));
                // v1.12 Track 5: `alertOthers` passes over the bees allied
                // to the attacker.
                let foe_ally = self.foe_ally(foe, ctx);
                let allied: Vec<bool> = self
                    .mobs
                    .iter()
                    .map(|o| foe_ally.is_some_and(|f| crate::entity::allies::allied(o.ally(ctx), f)))
                    .collect();
                let pos = self.mobs[i].pos;
                let reach = DVec3::new(FOLLOW, 10.0, FOLLOW);
                let (lo, hi) = (pos - reach, pos + DVec3::ONE + reach);
                for (j, o) in self.mobs.iter_mut().enumerate() {
                    let (a, b) = o.aabb();
                    if j != i
                        && seen
                        && o.kind == MobKind::Bee
                        && o.alive()
                        && a.cmplt(hi).all()
                        && b.cmpgt(lo).all()
                        && o.bee_target().is_none()
                        && foe != Foe::Mob(o.uid)
                        && !allied[j]
                    {
                        o.set_bee_target(Some(foe));
                    }
                }
            }
            if std::mem::take(&mut self.mobs[i].bee_goals_mut().universal) {
                self.universal_anger_hit(i);
            }
        }
        // The views of mob targets, read by the goals.
        for i in 0..self.mobs.len() {
            if self.mobs[i].kind != MobKind::Bee || !self.mobs[i].alive() {
                continue;
            }
            if let Some(Foe::Mob(u)) = self.mobs[i].bee_target() {
                let view = self.mobs.iter().find(|c| c.uid == u).map(|c| View {
                    pos: c.pos,
                    eye: c.eye_height(),
                    shape: c.shape(),
                    alive: c.alive(),
                });
                self.mobs[i].bee_goals_mut().view = view;
            }
        }
    }

    /// `Bee.doHurtTarget` on mob `target` after a sting hurt it: Poison for
    /// 10 seconds on Normal and 18 on Hard, the bee has stung and stops
    /// being angry, and the sting sound.
    pub(in crate::entity) fn bee_stung_mob(&mut self, target: usize, attacker: u32, events: &mut Vec<EntityEvent>) {
        let Some(b) = self.mobs.iter().position(|m| m.uid == attacker && m.kind == MobKind::Bee && m.alive()) else {
            return;
        };
        let poison = match self.mobs[b].difficulty {
            crate::simulation::difficulty::Difficulty::Normal => 200,
            crate::simulation::difficulty::Difficulty::Hard => 360,
            _ => 0,
        };
        let at = self.mobs[b].pos;
        self.mobs[b].bee_stung();
        if poison > 0 && self.mobs[target].kind.accepts_potion_effect(crate::simulation::effects::Effect::Poison) {
            self.mobs[target].effects.add(crate::simulation::effects::Effect::Poison, 0, poison);
        }
        events.push(EntityEvent::Sound { sound: MobSound::Event(crate::event_cues::Cue::BeeSting), pos: at });
    }
}

impl Entities {
    /// Tests: the bees' target selectors and `updatePersistentAnger`
    /// without their movement (the goal selector's tick count advances).
    #[cfg(test)]
    pub(crate) fn bee_targets_only<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx) {
        self.bee_upkeep(w, ctx);
        for m in self.mobs.iter_mut().filter(|m| m.kind == MobKind::Bee) {
            m.goals.ticks = m.goals.ticks.wrapping_add(1);
            m.bee_after_goals(w, ctx, &mut Vec::new());
        }
    }
}

impl Mob {
    /// A sting that hurt: `setHasStung(true)` and `stopBeingAngry`.
    pub(crate) fn bee_stung(&mut self) {
        if let Some(s) = &mut self.bee {
            s.stung = true;
        }
        self.bee_stop_being_angry();
    }
}

#[cfg(test)]
mod tests;
