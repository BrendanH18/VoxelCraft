//! v1.2 Track 2 (MOB-02d): the iron golem's 26.3 goal and target tables on
//! the shared selector (`IronGolem.registerGoals`), replacing the entity
//! pass's hunt and strike (`assign_hunts`, `resolve_strikes`) and its
//! five-second retaliation:
//!
//! | Priority | Goal | Flags |
//! | --- | --- | --- |
//! | 1 | `MeleeAttackGoal(1.0, true)` (every tick) | `MOVE`, `LOOK` |
//! | 2 | `MoveTowardsTargetGoal(0.9, 32)` | `MOVE` |
//! | 2 | `MoveBackToVillageGoal(0.6, false)` | `MOVE` |
//! | 4 | `GolemRandomStrollInVillageGoal(0.6)` | `MOVE` |
//! | 5 | `OfferFlowerGoal` | `MOVE`, `LOOK` |
//! | 7 | `LookAtPlayerGoal(Player, 6)` | `LOOK` |
//! | 8 | `RandomLookAroundGoal` (every tick) | `MOVE`, `LOOK` |
//!
//! Targets: `DefendVillageTargetGoal` (1), `HurtByTargetGoal` (2),
//! `NearestAttackableTargetGoal<Player>(10, mustSee, isAngryAt)` (3),
//! `<Mob>(5, mustSee false, Enemy and not a creeper)` (3) and
//! `ResetUniversalAngerTargetGoal(false)` (4). `IronGolem.canAttack`
//! refuses creepers, and players for a golem a player built. Its anger is
//! `NeutralMob`'s (20 to 39 seconds, `updatePersistentAnger(level, true)`
//! in `aiStep`), shared with the enderman's code, and saved.
//!
//! The entity pass senses what the goals read (`Entities::golem_sense`):
//! the player `DefendVillageTargetGoal` would pick, the village around the
//! golem, the villagers that want a golem, and the gift candidates.
use glam::{DVec3, IVec3};

use super::{Foe, Mob, MobWorld, Rng, View, bright_outside, reduced};
use crate::entity::{Ctx, EntityEvent, MobKind, MobSound, PlayerId, Target};

/// The golem's own goals ([`super::G::Golem`]).
pub(super) const TOWARDS_TARGET: u8 = 0;
pub(super) const BACK_TO_VILLAGE: u8 = 1;
pub(super) const VILLAGE_STROLL: u8 = 2;
pub(super) const OFFER_FLOWER: u8 = 3;

/// `MoveTowardsTargetGoal(this, 0.9, 32.0F)`.
const TOWARDS_SPEED: f64 = 0.9;
const TOWARDS_WITHIN: f64 = 32.0;
/// The village strolls' speed modifier (0.6).
const STROLL_SPEED: f64 = 0.6;
/// `OfferFlowerGoal.OFFER_TICKS`.
pub(crate) const OFFER_TICKS: i32 = 400;

/// What the golem's goals keep (never saved, as Java's goals aren't), and
/// what the entity pass senses for them.
#[derive(Clone, Debug, Default)]
pub(crate) struct GolemGoals {
    /// `OfferFlowerGoal.entity` (a mob uid) and `tick`.
    offer_to: Option<u32>,
    offer_tick: i32,
    /// `IronGolem.offerFlowerTick`: the poppy in its hand.
    pub(crate) offer_flower: i32,
    /// The copper golem `OfferFlowerGoal.stop` gives a poppy, applied by the
    /// entity pass.
    pub(crate) gift: Option<u32>,
    /// `RandomStrollGoal`'s and `MoveTowardsTargetGoal`'s `wanted` spot.
    wanted: Option<DVec3>,
    /// `DefendVillageTargetGoal.potentialTarget`, which Java never clears.
    defend: Option<PlayerId>,
    /// Sensed: the player the villagers' reputation picks this tick.
    pub(crate) defend_found: Option<PlayerId>,
    /// Sensed: `level.isVillage(blockPosition())`, and
    /// `findSectionClosestToVillage`'s bottom centre outside a village.
    pub(crate) in_village: bool,
    pub(crate) toward_village: Option<DVec3>,
    /// Sensed: the village sections within two (`sectionsToVillage == 0`),
    /// and the occupied village POIs within 8 of each one's centre.
    pub(crate) village_sections: Vec<IVec3>,
    pub(crate) pois: Vec<IVec3>,
    /// Sensed: the villagers within 32 (`inflate(32)`) that want a golem.
    pub(crate) wanting: Vec<DVec3>,
    /// Sensed: `#candidate_for_iron_golem_gift` mobs in the golem's box
    /// grown by (6, 2, 6), with whether each accepts a gift (a copper golem
    /// with an empty antenna) and its box.
    pub(crate) gift_cands: Vec<GiftCand>,
}

/// A mob `OfferFlowerGoal` may offer to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GiftCand {
    pub uid: u32,
    pub view: View,
    pub accepts: bool,
    pub aabb: (DVec3, DVec3),
}

impl Mob {
    pub(crate) fn golem_goals(&self) -> Option<&GolemGoals> {
        self.hostile_goals().map(|h| &h.golem)
    }

    fn golem_mut(&mut self) -> &mut GolemGoals {
        &mut self.hostile_goals_mut().golem
    }

    /// `IronGolem.getOfferFlowerTick() > 0`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn offering_flower(&self) -> bool {
        self.offer_flower_tick() > 0
    }

    /// v1.10 Track 3: `IronGolem.getOfferFlowerTick()` (`offerFlowerTick`,
    /// synced to clients by entity event 11 and drawn by
    /// `IronGolemFlowerLayer`); 0 for any other mob.
    pub fn offer_flower_tick(&self) -> i32 {
        if self.kind != MobKind::IronGolem {
            return 0;
        }
        self.golem_goals().map_or(0, |g| g.offer_flower)
    }

    /// v1.10 Track 3: a LAN guest's copy of the host's `offerFlowerTick`.
    pub fn set_offer_flower_tick(&mut self, tick: i32) {
        if self.kind == MobKind::IronGolem && (tick > 0 || self.offer_flower_tick() > 0) {
            self.golem_mut().offer_flower = tick.clamp(0, OFFER_TICKS);
        }
    }

    /// `IronGolem.aiStep`: the flower's countdown.
    pub(super) fn golem_ai_step(&mut self) {
        let g = self.golem_mut();
        g.offer_flower = (g.offer_flower - 1).max(0);
    }

    /// `IronGolem.canAttack` for a player: never for a golem a player built.
    pub(super) fn golem_may_attack_players(&self) -> bool {
        self.kind != MobKind::IronGolem || !self.built
    }

    /// `NeutralMob.isAngryAt(player)`: one it can attack that is its
    /// persistent anger target, or any while it is angry at every player
    /// (`universal_anger`, angry, no persistent target).
    pub(super) fn golem_angry_at(&self, t: &Target, universal_anger: bool) -> bool {
        if !self.golem_may_attack_players()
            || !(t.alive && t.targetable)
            || self.difficulty == crate::simulation::difficulty::Difficulty::Peaceful
        {
            return false;
        }
        let all = universal_anger
            && self.provoked > 0.0
            && self.angry_player.is_none()
            && self.enderman_angry_mob().is_none();
        all || self.angry_player == Some(t.id)
    }

    /// `DefendVillageTargetGoal.canUse`: the last villager–player pair the
    /// entity pass found becomes `potentialTarget`, which stays once set;
    /// it starts unless that player is spectating or creative.
    pub(super) fn defend_village_can_use(&mut self, ctx: &Ctx) -> bool {
        let g = self.golem_mut();
        if let Some(p) = g.defend_found {
            g.defend = Some(p);
        }
        let Some(p) = g.defend else { return false };
        // A player not in the world counts as no longer one to skip.
        !ctx.players.iter().any(|t| t.id == p && (t.spectator || t.invulnerable))
    }

    // ------------------------------------------------------------ goals

    pub(super) fn golem_can_use<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        goal: u8,
    ) -> bool {
        match goal {
            TOWARDS_TARGET => self.towards_target_can_use(world, ctx, rng),
            BACK_TO_VILLAGE => {
                // `MoveBackToVillageGoal.canUse`: outside a village, then
                // `RandomStrollGoal(0.6, 10, false).canUse`.
                if self.golem_goals().is_none_or(|g| g.in_village) {
                    return false;
                }
                if self.head.carrying_mob || rng.next_int(reduced(10) as u32) != 0 {
                    return false;
                }
                let toward = self.golem_goals().and_then(|g| g.toward_village);
                let at = toward.and_then(|c| self.pos_towards(world, ctx, rng, 10, 7, c, std::f64::consts::FRAC_PI_2));
                self.golem_set_wanted(at.map(|p| p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)))
            }
            VILLAGE_STROLL => {
                // `RandomStrollGoal(0.6, 240, false).canUse`.
                if self.head.carrying_mob || rng.next_int(reduced(240) as u32) != 0 {
                    return false;
                }
                let at = self.village_stroll_position(world, ctx, rng);
                self.golem_set_wanted(at)
            }
            OFFER_FLOWER => self.offer_flower_can_use(world, ctx, rng),
            _ => false,
        }
    }

    pub(super) fn golem_can_continue(&mut self, ctx: &Ctx, goal: u8) -> bool {
        match goal {
            // `MoveTowardsTargetGoal.canContinueToUse`.
            TOWARDS_TARGET => {
                !self.nav.is_done()
                    && self.hostile_view(ctx).is_some_and(|(_, v)| {
                        v.alive && self.pos.distance_squared(v.pos) < TOWARDS_WITHIN * TOWARDS_WITHIN
                    })
            }
            // `RandomStrollGoal.canContinueToUse`.
            BACK_TO_VILLAGE | VILLAGE_STROLL => !self.nav.is_done() && !self.head.carrying_mob,
            OFFER_FLOWER => self.golem_goals().is_some_and(|g| g.offer_tick > 0),
            _ => false,
        }
    }

    /// `start`: the strolls and the move toward the target set off with
    /// `navigation.moveTo(wanted, speedModifier)`; the offer holds its
    /// flower for `adjustedTickDelay(400)` updates.
    pub(super) fn golem_start<W: MobWorld + ?Sized>(&mut self, world: &W, goal: u8) {
        match goal {
            TOWARDS_TARGET | BACK_TO_VILLAGE | VILLAGE_STROLL => {
                let speed = self.goal_speed(golem_speed(goal));
                if let Some(at) = self.golem_goals().and_then(|g| g.wanted) {
                    self.walk_to(world, at.floor().as_ivec3(), 1, speed, false);
                }
            }
            OFFER_FLOWER => {
                let g = self.golem_mut();
                g.offer_tick = reduced(OFFER_TICKS);
                g.offer_flower = OFFER_TICKS;
            }
            _ => {}
        }
    }

    pub(super) fn golem_stop(&mut self, goal: u8) {
        match goal {
            // `MoveTowardsTargetGoal.stop` forgets its target only.
            TOWARDS_TARGET => {}
            // `RandomStrollGoal.stop`: the navigation stops.
            BACK_TO_VILLAGE | VILLAGE_STROLL => self.stop_navigation(),
            // `OfferFlowerGoal.stop`: the flower goes; a copper golem with an
            // empty antenna whose box meets the golem's grown by (6, 2, 6)
            // gets a poppy when the offer ran its full time.
            OFFER_FLOWER => {
                let grown = self.golem_box();
                let g = self.golem_mut();
                g.offer_flower = 0;
                if g.offer_tick == 0
                    && let Some(uid) = g.offer_to
                    && let Some(c) = g.gift_cands.iter().find(|c| c.uid == uid)
                    && c.accepts
                    && boxes_meet(grown, c.aabb)
                {
                    g.gift = Some(uid);
                }
                g.offer_to = None;
            }
            _ => {}
        }
    }

    /// `OfferFlowerGoal.tick`: look at the mob (30°, 30°) and count down.
    pub(super) fn golem_tick(&mut self, goal: u8) {
        if goal != OFFER_FLOWER {
            return;
        }
        let g = self.golem_mut();
        g.offer_tick -= 1;
        let to = g.offer_to.and_then(|u| g.gift_cands.iter().find(|c| c.uid == u)).map(|c| c.view);
        if let Some(v) = to {
            self.set_look_at(v.pos + DVec3::Y * v.eye, 30.0, 30.0);
        }
    }

    /// This tick's walk while one of the golem's walking goals holds `MOVE`.
    pub(super) fn golem_walk<W: MobWorld + ?Sized>(&mut self, world: &W, goal: u8) -> (Option<DVec3>, f64) {
        if goal == OFFER_FLOWER || self.nav.is_done() {
            return (None, 0.0);
        }
        let speed = self.goal_speed(golem_speed(goal));
        (self.follow_path(world, speed, false), speed)
    }

    /// `MoveTowardsTargetGoal.canUse`: a target within 32 blocks, and
    /// `DefaultRandomPos.getPosTowards(16, 7, its position, pi/2)`.
    fn towards_target_can_use<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx, rng: &mut Rng) -> bool {
        let Some((_, v)) = self.hostile_view(ctx) else { return false };
        if self.pos.distance_squared(v.pos) > TOWARDS_WITHIN * TOWARDS_WITHIN {
            return false;
        }
        let at = self.pos_towards(world, ctx, rng, 16, 7, v.pos, std::f64::consts::FRAC_PI_2);
        self.golem_set_wanted(at.map(|p| p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)))
    }

    fn golem_set_wanted(&mut self, at: Option<DVec3>) -> bool {
        self.golem_mut().wanted = at;
        at.is_some()
    }

    /// `GolemRandomStrollInVillageGoal.getPosition`: three times in ten
    /// anywhere (`LandRandomPos.getPos(10, 7)`); otherwise toward a
    /// villager that wants a golem or a village POI (seven in ten the
    /// villager first), and anywhere when neither gives a spot.
    fn village_stroll_position<W: MobWorld + ?Sized>(&self, world: &W, ctx: &Ctx, rng: &mut Rng) -> Option<DVec3> {
        let anywhere = |rng: &mut Rng| {
            self.random_pos(world, ctx, rng, 10, 7, true).map(|p| p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5))
        };
        if rng.next_f32() < 0.3 {
            return anywhere(rng);
        }
        let target = if rng.next_f32() < 0.7 {
            self.toward_wanting_villager(world, ctx, rng).or_else(|| self.toward_poi(world, ctx, rng))
        } else {
            self.toward_poi(world, ctx, rng).or_else(|| self.toward_wanting_villager(world, ctx, rng))
        };
        target.or_else(|| anywhere(rng))
    }

    /// `getPositionTowardsVillagerWhoWantsGolem`.
    fn toward_wanting_villager<W: MobWorld + ?Sized>(&self, world: &W, ctx: &Ctx, rng: &mut Rng) -> Option<DVec3> {
        let wanting = &self.golem_goals()?.wanting;
        if wanting.is_empty() {
            return None;
        }
        let at = wanting[rng.next_int(wanting.len() as u32) as usize];
        self.land_pos_towards(world, ctx, rng, 10, 7, at)
    }

    /// `getPositionTowardsPoi`: a random village section within two, then
    /// a random occupied POI within 8 of its centre.
    fn toward_poi<W: MobWorld + ?Sized>(&self, world: &W, ctx: &Ctx, rng: &mut Rng) -> Option<DVec3> {
        let g = self.golem_goals()?;
        if g.village_sections.is_empty() {
            return None;
        }
        let s = g.village_sections[rng.next_int(g.village_sections.len() as u32) as usize];
        let centre = s * 16 + IVec3::splat(8);
        let pois: Vec<IVec3> =
            g.pois.iter().copied().filter(|p| (*p - centre).as_i64vec3().length_squared() <= 64).collect();
        if pois.is_empty() {
            return None;
        }
        let p = pois[rng.next_int(pois.len() as u32) as usize];
        self.land_pos_towards(world, ctx, rng, 10, 7, p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5))
    }

    /// `OfferFlowerGoal.canUse`: by day, one chance in 8000, the nearest
    /// villager or copper golem in its box grown by (6, 2, 6) within 6
    /// blocks that it sees (`forNonCombat().range(6)`).
    fn offer_flower_can_use<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx, rng: &mut Rng) -> bool {
        if !bright_outside(ctx) || rng.next_int(8000) != 0 {
            return false;
        }
        let (pos, eye) = (self.pos, self.look_eye());
        let pick = self.golem_goals().and_then(|g| {
            g.gift_cands
                .iter()
                .filter(|c| c.view.alive && c.view.pos.distance_squared(pos) <= 36.0)
                .filter(|c| super::super::line_of_sight(world, eye, c.view.pos + DVec3::Y * c.view.eye))
                .min_by(|a, b| a.view.pos.distance_squared(pos).total_cmp(&b.view.pos.distance_squared(pos)))
                .map(|c| c.uid)
        });
        self.golem_mut().offer_to = pick;
        pick.is_some()
    }

    /// The golem's box grown by (6, 2, 6).
    fn golem_box(&self) -> (DVec3, DVec3) {
        let (lo, hi) = self.aabb();
        (lo - DVec3::new(6.0, 2.0, 6.0), hi + DVec3::new(6.0, 2.0, 6.0))
    }

    /// `IronGolem.doHurtTarget`: `attackAnimationTick = 10`, damage
    /// `attack / 2 + nextInt(attack)` (7.5 to 21.5), a hit that lands lifts
    /// the target by 0.4 (less its knockback resistance), and
    /// `IRON_GOLEM_ATTACK` (1, 1).
    pub(super) fn golem_hit(&mut self, foe: Foe, ctx: &Ctx, rng: &mut Rng, events: &mut Vec<EntityEvent>) {
        self.attack_anim = 10.0 * crate::entity::motion::TICK;
        let pos = self.pos;
        let damage = crate::entity::golem::iron_damage(rng);
        match foe {
            Foe::Player(id) => {
                let Some(player) = ctx.players.iter().find(|t| t.id == id) else { return };
                let dir = (player.pos - pos).normalize_or_zero();
                events.push(EntityEvent::PlayerHit {
                    // v1.0 second gap round R3: `hurtServer`'s push, then
                    // `0.4F * max(0, 1 - knockback_resistance)` upward for
                    // a hit that landed.
                    java: Some(crate::knockback::Hit {
                        pushes: [Some(crate::knockback::Push::hurt(pos, player.pos)), None],
                        punch: None,
                        throw: Some(crate::knockback::Throw {
                            strength: 1.0,
                            dx: 0.0,
                            dz: 0.0,
                            turn: 0.0,
                            reach: 0.0,
                            lift: 0.8,
                        }),
                    }),
                    player: id,
                    damage,
                    knockback: (dir * 6.0 + DVec3::Y * 8.0).as_vec3(),
                    cause: crate::simulation::damage::Cause::mob("was slain by an iron golem")
                        .by(Some(crate::entity::trident::Owner::Mob(self.uid))),
                });
            }
            Foe::Mob(target) => {
                let to = self.hostile_goals().and_then(|h| h.view).map_or(pos, |v| v.pos);
                let dir = (to - pos).normalize_or_zero();
                events.push(EntityEvent::MobHit {
                    target,
                    attacker: self.uid,
                    damage,
                    knockback: dir * 6.0 + DVec3::Y * 8.0,
                    melee: true,
                });
            }
        }
        // R16c: `doHurtTarget`'s `IRON_GOLEM_ATTACK` (1, 1).
        events.push(EntityEvent::Sound { sound: MobSound::Event(crate::event_cues::Cue::IronGolemAttack), pos });
    }
}

impl super::HostileGoals {
    /// `DefendVillageTargetGoal.start`'s `setTarget(potentialTarget)`.
    pub(super) fn golem_defend_target(&self) -> Option<Foe> {
        self.golem.defend.map(Foe::Player)
    }
}

fn golem_speed(goal: u8) -> f64 {
    if goal == TOWARDS_TARGET { TOWARDS_SPEED } else { STROLL_SPEED }
}

fn boxes_meet(a: (DVec3, DVec3), b: (DVec3, DVec3)) -> bool {
    a.0.cmplt(b.1).all() && b.0.cmplt(a.1).all()
}

impl crate::entity::Entities {
    /// v1.2 Track 2: what iron golem `i`'s goals read, before its target
    /// selector (`full`: the selectors' full update, when its goals look):
    ///
    /// - `IronGolem.aiStep`: the flower's countdown, and
    ///   `updatePersistentAnger(level, true)` (the enderman's code);
    /// - `doPush`: an `Enemy` (not a creeper) whose box meets the golem's
    ///   becomes its target one time in 20 (Java pushes after the
    ///   selectors; here just before them);
    /// - `DefendVillageTargetGoal.canUse`'s scan: villagers in the golem's
    ///   box grown by (10, 8, 10) that it sees within 64 blocks
    ///   (`forCombat().range(64)`), and the players there it can attack and
    ///   sees; the last pair whose reputation is -100 or worse names the
    ///   player;
    /// - on full updates, the village (`isVillage`,
    ///   `findSectionClosestToVillage`, the village sections within two and
    ///   their occupied POIs), the villagers within 32 that want a golem,
    ///   and the gift candidates in its box grown by (6, 2, 6);
    /// - a gift a stopped `OfferFlowerGoal` left: the copper golem's poppy.
    pub(in crate::entity) fn golem_sense<W: MobWorld + ?Sized>(
        &mut self,
        i: usize,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        full: bool,
    ) {
        use crate::entity::golem::HOSTILE_REPUTATION;
        debug_assert_eq!(self.golem_index.len(), self.mobs.len());
        let target_alive = match self.mobs[i].hostile_target() {
            Some(Foe::Mob(u)) => self.golem_index.uid_alive(u),
            _ => true,
        };
        let m = &mut self.mobs[i];
        m.golem_ai_step();
        m.enderman_update_anger(ctx, rng, |_| target_alive);
        let (uid, pos, eye) = (m.uid, m.pos, m.look_eye());
        let (lo, hi) = m.aabb();
        let builder = m.golem_may_attack_players();
        let peaceful = m.difficulty == crate::simulation::difficulty::Difficulty::Peaceful;
        // `doPush`.
        let mut near = Vec::new();
        self.golem_index.meeting(lo, hi, &mut near);
        for &j in &near {
            let o = &self.mobs[j];
            let (a, b) = o.aabb();
            if o.uid != uid
                && o.alive()
                && super::super::snow_golem::enemy(o.kind)
                && o.kind != MobKind::Creeper
                && a.cmplt(hi).all()
                && lo.cmplt(b).all()
                && rng.next_int(20) == 0
            {
                // A ghast is an Enemy, so doPush still rolls. Mob.setTarget
                // applies asValidTarget to the result of that roll.
                let target = o.kind.can_be_mob_target().then_some(Foe::Mob(o.uid));
                self.mobs[i].set_hostile_target(target);
            }
        }
        // `DefendVillageTargetGoal.canUse`'s scan.
        let grow = DVec3::new(10.0, 8.0, 10.0);
        let (blo, bhi) = (lo - grow, hi + grow);
        let in_box = |p: DVec3, shape: crate::physics::Shape| {
            let a = p - DVec3::new(shape.half_width, 0.0, shape.half_width);
            let b = p + DVec3::new(shape.half_width, shape.height, shape.half_width);
            a.cmplt(bhi).all() && blo.cmplt(b).all()
        };
        let sees = |to: DVec3| super::super::line_of_sight(world, eye, to);
        let players: Vec<&Target> = ctx
            .players
            .iter()
            .filter(|p| {
                builder
                    && !peaceful
                    && p.alive
                    && p.targetable
                    && in_box(p.pos, p.shape)
                    && p.pos.distance_squared(pos) <= p.detection_range_for(64.0, MobKind::IronGolem).powi(2)
                    && sees(p.eye())
            })
            .collect();
        let mut found = None;
        if !players.is_empty() {
            self.golem_index.meeting(blo, bhi, &mut near);
            for v in near.iter().map(|&j| &self.mobs[j]) {
                let Some(villager) = v.villager.as_ref().filter(|_| v.kind == MobKind::Villager && v.alive()) else {
                    continue;
                };
                if !in_box(v.pos, v.shape())
                    || v.pos.distance_squared(pos) > 64.0 * 64.0
                    || !sees(v.pos + DVec3::Y * v.eye_height())
                {
                    continue;
                }
                for p in &players {
                    if villager.reputation_of(p.id) <= HOSTILE_REPUTATION {
                        found = Some(p.id);
                    }
                }
            }
        }
        // The village, the villagers that want a golem and the gift
        // candidates, for the goals' full update.
        let sensed = full.then(|| {
            let feet = pos.floor().as_ivec3();
            let villages = &self.raids.villages;
            let in_village = villages.is_village(feet);
            let toward = if in_village { None } else { villages.toward_village(feet) };
            let sections = villages.sections_near(feet, 2);
            let pois: Vec<IVec3> = {
                let mut p: Vec<IVec3> = villages
                    .occupied
                    .iter()
                    .copied()
                    .filter(|o| {
                        sections.iter().any(|s| (*o - (*s * 16 + IVec3::splat(8))).as_i64vec3().length_squared() <= 64)
                    })
                    .collect();
                p.sort_unstable_by_key(|v| v.to_array());
                p.dedup();
                p
            };
            let now = self.game_time;
            let reach = DVec3::splat(32.0);
            self.golem_index.meeting(lo - reach, hi + reach, &mut near);
            let wanting: Vec<DVec3> = near
                .iter()
                .map(|&j| &self.mobs[j])
                .filter(|v| {
                    let (a, b) = v.aabb();
                    v.kind == MobKind::Villager
                        && v.alive()
                        && a.cmplt(hi + reach).all()
                        && (lo - reach).cmplt(b).all()
                        && v.villager.as_ref().is_some_and(|s| {
                            s.active
                                && s.golem_seen <= 0.0
                                && s.last_slept
                                    .is_some_and(|t| (0..crate::entity::golem::GOLEM_SLEEP_TICKS).contains(&(now - t)))
                        })
                })
                .map(|v| v.pos)
                .collect();
            use crate::datapack::game_tags::{EntityTag, entity};
            let gift_grow = DVec3::new(6.0, 2.0, 6.0);
            self.golem_index.meeting(lo - gift_grow, hi + gift_grow, &mut near);
            let gifts: Vec<GiftCand> = near
                .iter()
                .map(|&j| &self.mobs[j])
                .filter(|c| {
                    let (a, b) = c.aabb();
                    // v1.8 Track 2: the tag as a pack changes it.
                    entity(EntityTag::CandidateForIronGolemGift, c.kind)
                        .unwrap_or(matches!(c.kind, MobKind::Villager | MobKind::CopperGolem))
                        && c.uid != uid
                        && a.cmplt(hi + gift_grow).all()
                        && (lo - gift_grow).cmplt(b).all()
                })
                .map(|c| GiftCand {
                    uid: c.uid,
                    view: View { pos: c.pos, eye: c.eye_height(), shape: c.shape(), alive: c.alive() },
                    // `#accepts_iron_golem_gift` and an empty antenna slot
                    // (which only copper golems have here).
                    accepts: c.copper_golem.as_ref().is_some_and(|s| s.antenna.is_none())
                        && entity(EntityTag::AcceptsIronGolemGift, c.kind) != Some(false),
                    aabb: c.aabb(),
                })
                .collect();
            (in_village, toward, sections, pois, wanting, gifts)
        });
        let g = self.mobs[i].golem_mut();
        g.defend_found = found;
        if let Some((in_village, toward, sections, pois, wanting, gifts)) = sensed {
            g.in_village = in_village;
            g.toward_village = toward;
            g.village_sections = sections;
            g.pois = pois;
            g.wanting = wanting;
            g.gift_cands = gifts;
        }
        // `OfferFlowerGoal.stop`'s gift: `setItemSlot(ANTENNA, poppy)` and
        // `setGuaranteedDrop`.
        if let Some(to) = g.gift.take()
            && let Some(c) = self.mobs.iter_mut().find(|c| c.uid == to && c.alive())
            && let Some(s) = c.copper_golem.as_mut()
            && s.antenna.is_none()
        {
            s.antenna =
                Some(crate::inventory::Stack::new(crate::item::Item::from(crate::world::block::Block::POPPY), 1));
        }
    }
}
