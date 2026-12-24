//! Per-tick behaviour of the newer Nether mobs: admiring gold, fighting with
//! a golden sword or a crossbow, running away and fetching items. Goals come
//! from the periodic look around in `entity::nether`.

use glam::{DVec3, IVec3};

use super::brain_walk::{Walk, WalkTo};
use super::{ATTACK_RANGE, Ai, Ctx, EntityEvent, Mob, MobKind, MobSound, MobWorld, Rng, line_of_sight};
use crate::entity::nether::{Flee, Foe, Goal, LavaGoal, Weapon, ZOMBIFY_TIME};
use crate::world::block::Block;
#[cfg(test)]
use crate::world::terrain::Dimension;

/// Crossbow piglins shoot from Java's 8 blocks and back away inside 5.
const CROSSBOW_RANGE: f64 = 8.0;
const CROSSBOW_NEAR: f64 = 5.0;
/// Seconds to load (Java's 25 ticks), then a pause before the shot (Java's
/// 20-40 ticks after charging).
const CROSSBOW_CHARGE: f32 = 1.25;
const CROSSBOW_AIM: (f32, f32) = (1.0, 2.0);
/// Java's 20-tick melee cooldown.
const MELEE_COOLDOWN: f32 = 1.0;
/// Hoglin and zoglin attack cooldowns (Java's 40 ticks, 15 for babies).
const TUSK_COOLDOWN: f32 = 2.0;
const BABY_TUSK_COOLDOWN: f32 = 0.75;
/// Baby piglins are 20% faster (Java's speed modifier).
pub(super) const BABY_SPEED: f64 = 1.2;
/// Height of `LiquidBlock.STABLE_SHAPE` (8/16), which a lava source offers
/// mobs that can stand on lava.
pub(crate) const STABLE_LAVA_HEIGHT: f64 = 0.5;
/// `StriderGoToLavaGoal`'s `MoveToBlockGoal(range 8, vertical 2)`.
const LAVA_RANGE: i32 = 8;
const LAVA_VERTICAL: i32 = 2;

/// A lava goal target: lava under a LAND-pathfindable block that isn't lava.
fn valid_lava<W: MobWorld + ?Sized>(world: &W, p: IVec3) -> bool {
    world.block(p).is_some_and(Block::is_lava)
        && world.block(p + IVec3::Y).is_some_and(|b| !b.is_lava() && crate::entity::path::pathfindable_on_land(b))
}

/// `Mob.maxUpStep` for a strider.
const STEP_HEIGHT: f64 = crate::player::STEP_HEIGHT;

impl Mob {
    /// Movement for a mob with a [`crate::entity::nether::NetherMob`], or
    /// `None` to idle and wander as usual.
    pub(super) fn nether_think<W: MobWorld + ?Sized>(
        &mut self,
        dt: f32,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> Option<(Option<DVec3>, f64)> {
        let speed = self.kind.chase_speed() * if self.baby && self.kind == MobKind::Piglin { BABY_SPEED } else { 1.0 };
        if self.kind == MobKind::Strider {
            // Its lava goal runs in the goal selector (`goals`).
            return None;
        }
        // v1.0 gap Track 2b: out of the fight activity the attack target is
        // erased, so running spear behaviours stop (`ableToAttack`).
        if self.nether.as_ref().is_some_and(|n| n.offhand.is_some() || !matches!(n.goal, Goal::Attack { .. })) {
            self.stop_piglin_spear();
        }
        let n = self.nether.as_mut()?;
        n.admire_disabled = (n.admire_disabled - dt).max(0.0);
        n.hunt_cooldown = (n.hunt_cooldown - dt).max(0.0);
        n.ate = (n.ate - dt).max(0.0);
        n.celebrate_left = (n.celebrate_left - dt).max(0.0);
        n.dancing &= n.celebrate_left > 0.0;
        n.flee_left = (n.flee_left - dt).max(0.0);
        n.pacified = (n.pacified - dt).max(0.0);
        n.universal = (n.universal - dt).max(0.0);
        n.foe_left -= dt;
        if n.foe_left <= 0.0 {
            n.foe = None;
        }
        // Java's `isConverting`: outside a piglin-safe dimension.
        if ctx.dimension.gameplay().piglins_zombify && !n.immune {
            n.zombify += dt;
            if n.zombify >= ZOMBIFY_TIME {
                n.convert = true;
            }
        } else {
            n.zombify = 0.0;
        }
        if n.offhand.is_some() {
            // Standing still, gazing at the gold in its hand.
            n.charge = 0.0;
            n.admire_left -= dt;
            if n.admire_left <= 0.0 {
                n.barter = true;
            }
            self.ai = Ai::Idle;
            self.head.target = None;
            self.stop_brain_walk();
            // The admiring pose holds the head down (`PiglinModel`'s
            // `ADMIRING_ITEM`); the game draws it from the look.
            let ahead = super::spear::view_vector(34.4, self.yrot());
            let eye = self.look_eye();
            self.set_look_at(eye + ahead, super::head::HEAD_ROT_SPEED, super::head::MAX_HEAD_X_ROT);
            return Some((None, 0.0));
        }
        let goal = n.goal;
        let left_fight = self.ai == Ai::Chase && !matches!(goal, Goal::Attack { .. });
        if left_fight {
            self.head.target = None;
            n.charge = 0.0;
        }
        // Crossbow pursuit uses the brain walk across ticks. On leaving
        // the fight, release its entity tracker before idle movement runs.
        if left_fight
            || self.walk_pending()
                && (matches!(goal, Goal::Walk(_) | Goal::Fetch(_))
                    || matches!(goal, Goal::Attack { .. }) && self.nether_weapon() != Weapon::Crossbow)
        {
            self.stop_brain_walk();
        }
        match goal {
            Goal::None => {
                // v1.12 Track 5 (MOB-02a): a fight, fetch or flee that ended
                // leaves no direction to wander or panic along without a path.
                if self.ai == Ai::Chase || matches!(self.ai, Ai::Wander | Ai::Panic) && !self.path_move {
                    self.ai = Ai::Idle;
                    self.ai_timer = 1.0;
                }
                // v1.0 gap Track 2e: an idle or celebrating piglin walks its
                // movement `RunOne`'s walk targets (`MoveToTargetSink`)
                // instead of wandering.
                // v1.0 gap Track 2f: and an idle brute its own `RunOne`'s.
                if matches!(self.kind, MobKind::Piglin | MobKind::PiglinBrute) {
                    return Some(self.walk_sink(world, ctx, rng, (150, 250)).unwrap_or((None, 0.0)));
                }
                // v1.12 Track 5 (MOB-02a): the core `MoveToTargetSink` walks
                // out a hoglin's flee target after its avoid activity ends.
                if self.walk_pending() {
                    return self.walk_sink(world, ctx, rng, (150, 250));
                }
                None
            }
            Goal::Fetch(at) | Goal::Walk(at) => {
                self.ai = Ai::Wander;
                let flat = (at - self.pos) * DVec3::new(1.0, 0.0, 1.0);
                if flat.length_squared() < 0.04 {
                    return Some((None, 0.0));
                }
                // `GoToWantedItem` sets only the walk target.
                Some((self.pursue(world, at, speed, true, false, rng), speed))
            }
            Goal::Flee(flee) => {
                self.ai = Ai::Panic;
                // SetWalkTargetAwayFrom. The desired distance bounds the
                // choice of a new walk, never how far the sink may take it.
                let hoglin = self.kind == MobKind::Hoglin;
                let (from, modifier, distance, interrupt) = match flee {
                    Flee::Repellent(from) => (from, 1.0, 8.0, hoglin),
                    Flee::AdultPiglin(_, from) => (from, 0.4, 8.0, false),
                    Flee::Threat(_, from) if hoglin => (from, 1.3, 15.0, false),
                    Flee::Threat(_, from) => (from, 1.0, 12.0, true),
                };
                let keep = self.walking.walk.is_some_and(|w| {
                    if !interrupt {
                        return true;
                    }
                    let dest = match w.to {
                        WalkTo::Point(p) => Some(p.floor() + DVec3::splat(0.5)),
                        WalkTo::Mob(_, at) => Some(at),
                        WalkTo::Player(id) => ctx.players.iter().find(|t| t.id == id).map(|t| t.pos),
                    };
                    w.speed == modifier && dest.is_some_and(|p| (p - self.pos).dot(from - self.pos) < 0.0)
                });
                if !keep && from.distance_squared(self.pos) < distance * distance {
                    for _ in 0..10 {
                        if let Some(p) = self.land_pos_away(world, ctx, rng, 0.0, 16.0, 7, from) {
                            self.set_walk(Some(Walk { to: WalkTo::Point(p), speed: modifier, close: 0 }));
                            break;
                        }
                    }
                }
                Some(self.walk_sink(world, ctx, rng, (150, 250)).unwrap_or((None, 0.0)))
            }
            Goal::Attack { foe, pos } => Some(self.nether_attack(foe, pos, speed, dt, world, ctx, rng, events)),
        }
    }

    /// Java's `StriderGoToLavaGoal`, a `MoveToBlockGoal` with an 8-block
    /// search range and 2 up or down: a strider out of lava finds the
    /// nearest lava under open space in Java's search order and walks a path
    /// there. This is its `canUse`, evaluated on the goal selector's full
    /// updates: it searches again `reducedTickDelay(200 + nextInt(200))`
    /// updates (200–400 ticks) after the last search.
    pub(super) fn go_to_lava_can_use<W: MobWorld + ?Sized>(&mut self, world: &W, rng: &mut Rng) -> bool {
        let in_lava = self.nether.as_ref().is_some_and(|n| n.on_lava);
        let panicking = self.ai == Ai::Panic;
        let speed = self.goal_speed(1.0);
        let Some(n) = self.nether.as_mut() else { return false };
        if n.lava_goal.is_some() {
            return true;
        }
        if in_lava || panicking {
            return false;
        }
        if n.lava_next_start > 0 {
            n.lava_next_start -= 1;
            return false;
        }
        n.lava_next_start = (200 + rng.next_int(200) as i32 + 1) / 2;
        let Some(target) =
            nearest_block(self.pos.floor().as_ivec3(), LAVA_RANGE, LAVA_VERTICAL, |p| valid_lava(world, p))
        else {
            return false;
        };
        n.lava_goal = Some(LavaGoal { target, try_ticks: 0 });
        // `moveMobToBlock`: the cell above the lava.
        self.walk_to(world, target + IVec3::Y, 1, speed, false);
        true
    }

    /// The lava goal's tick, every tick (`MoveToBlockGoal.requiresUpdateEveryTick`):
    /// within a block of the lava cell's centre counts as there; otherwise it
    /// replans to the lava cell every 20 ticks. Unlike its parent goal it has
    /// no give-up or stay timer: it runs until the strider is in lava or the
    /// lava is gone (Strider's `canContinueToUse`). `None` once it stops.
    pub(super) fn go_to_lava_tick<W: MobWorld + ?Sized>(&mut self, world: &W) -> Option<(Option<DVec3>, f64)> {
        let in_lava = self.nether.as_ref().is_some_and(|n| n.on_lava);
        let panicking = self.ai == Ai::Panic;
        let speed = self.goal_speed(1.0);
        let n = self.nether.as_mut()?;
        let goal = n.lava_goal?;
        if in_lava || panicking || !valid_lava(world, goal.target) {
            n.lava_goal = None;
            self.stop_navigation();
            return None;
        }
        let goal = n.lava_goal.as_mut()?;
        let target = goal.target;
        if (target.as_dvec3() + DVec3::splat(0.5)).distance_squared(self.pos) < 1.0 {
            goal.try_ticks -= 1;
        } else {
            goal.try_ticks += 1;
            if goal.try_ticks % 20 == 0 {
                self.walk_to(world, target, 1, speed, false);
            }
        }
        // `MoveToBlockGoal` doesn't look (v1.0 gap Track 2c).
        let dir = self.follow_path(world, speed, false);
        Some((dir, speed))
    }

    /// `Strider.tick`: warmth inside or on a tagged block, and separately
    /// from lava contact even if a pack removes lava from the block tag.
    pub(super) fn update_strider_cold<W: MobWorld + ?Sized>(&mut self, world: &W) {
        use crate::datapack::game_tags::{BlockTag, block_or};
        let feet = self.pos.floor().as_ivec3();
        let warm = |b: Block| block_or(BlockTag::StriderWarmBlocks, b, || b.is_lava());
        let inside = world.block(feet);
        let below = world.block(feet - IVec3::Y);
        if let Some(n) = self.nether.as_mut() {
            n.on_lava = inside.is_some_and(Block::is_lava) || below.is_some_and(Block::is_lava);
            n.cold = !inside.is_some_and(|b| b.is_lava() || warm(b)) && !below.is_some_and(warm);
        }
    }

    /// Fights `foe` at its current feet position. A crossbow can charge and
    /// shoot during the last block of its approach.
    #[allow(clippy::too_many_arguments)]
    fn nether_attack<W: MobWorld + ?Sized>(
        &mut self,
        foe: Foe,
        at: DVec3,
        speed: f64,
        dt: f32,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> (Option<DVec3>, f64) {
        self.ai = Ai::Chase;
        let to = at - self.pos;
        let flat = DVec3::new(to.x, 0.0, to.z);
        let hdist = flat.length();
        let dir = if hdist > 1e-6 { flat / hdist } else { DVec3::X };
        // `MeleeAttack`, `CrossbowAttack` and
        // `SetWalkTargetFromAttackTargetIfTargetOutOfReach`: `LOOK_TARGET` on
        // the target's eyes, which `LookAtTargetSink` follows at the mob's
        // own speeds (Track 2d: through the sink, as Java does).
        let foe_eye = match foe {
            Foe::Player(id) => {
                ctx.players.iter().find(|t| t.id == id).map_or(crate::player::EYE_HEIGHT, |t| t.eye_height())
            }
            Foe::Mob(_) => self.nether.as_ref().map_or(1.2, |n| n.foe_eye),
        };
        if super::head::brain(self.kind) {
            self.set_look_target(match foe {
                Foe::Player(id) => super::head::Tracked::Player(id),
                Foe::Mob(uid) => super::head::Tracked::Mob(uid, at + DVec3::Y * foe_eye),
            });
        } else {
            // Goal mobs (a zombified piglin or strider rider) ask the look control.
            self.look_toward(at + DVec3::Y * foe_eye);
        }
        let weapon = self.nether_weapon();
        let eye = self.look_eye();
        if weapon == Weapon::Crossbow {
            let d2 = to.length_squared();
            let visible = line_of_sight(world, eye, at + DVec3::Y * foe_eye);
            let n = self.nether.as_mut().unwrap();
            if visible && d2 < CROSSBOW_RANGE.powi(2) {
                if n.charge == 0.0 {
                    n.aim_at = CROSSBOW_CHARGE + rng.range(CROSSBOW_AIM.0, CROSSBOW_AIM.1);
                }
                n.charge += dt;
                if n.charge >= n.aim_at {
                    n.charge = 0.0;
                    self.attack_anim = 0.35;
                    events.push(EntityEvent::Shoot {
                        from: eye + dir * 0.5,
                        target: at + DVec3::Y * 1.2,
                        cause: crate::simulation::damage::Cause::PIGLIN_ARROW,
                        shooter: self.uid,
                    });
                    // R16: `CrossbowItem.performShooting`'s `CROSSBOW_SHOOT`.
                    let cue = crate::entity::illager::Cue::CrossbowShoot;
                    events.push(EntityEvent::Sound { sound: MobSound::Illager(cue), pos: eye });
                }
            } else {
                n.charge = n.charge.min(CROSSBOW_CHARGE);
            }
            // BackUpIfTooClose runs before the range check that can clear
            // WALK_TARGET. Turn the body to the head and strafe backwards
            // through MoveControl, including its walkability check.
            if self.walking.walk.is_none() && visible && d2 < CROSSBOW_NEAR.powi(2) {
                if self.look.ready() {
                    self.put_java_yrot(self.look.head);
                }
                self.face = Some(self.yaw);
                self.set_ground_strafe(-0.75, 0.0);
            }
            // SetWalkTargetFromAttackTargetIfTargetOutOfReach uses a
            // one-block margin. Both ranges use Entity.closerThan in 3D.
            if visible && d2 < (CROSSBOW_RANGE - 1.0).powi(2) {
                self.stop_brain_walk();
                return (None, 0.0);
            }
            let to = match foe {
                Foe::Player(id) => WalkTo::Player(id),
                Foe::Mob(uid) => WalkTo::Mob(uid, at),
            };
            self.set_walk(Some(Walk { to, speed: 1.0, close: 0 }));
            return self.walk_sink(world, ctx, rng, (150, 250)).unwrap_or((None, 0.0));
        }
        if weapon == Weapon::GoldenSpear && self.kind == MobKind::Piglin {
            return self.piglin_spear_fight(at, at + DVec3::Y * foe_eye, speed, world, ctx, rng);
        }
        let tusks = matches!(self.kind, MobKind::Hoglin | MobKind::Zoglin);
        let reach = ATTACK_RANGE + if tusks { self.shape().half_width } else { 0.0 };
        let sees = line_of_sight(world, eye, at + DVec3::Y * foe_eye);
        if sees && hdist <= reach && to.y.abs() < 1.6 && self.attack_cooldown <= 0.0 {
            // `Hoglin.doHurtTarget`: `attackAnimationRemainingTicks = 10`.
            self.attack_anim = if tusks { 10.0 * crate::entity::motion::TICK } else { 0.35 };
            let (base, cause) = self.kind.melee();
            let base = self.attack_base(base);
            // v1.0 second gap round R3: `mobAttack(this)` names the attacker,
            // whose axe (a brute's) disables a shield and whose tusks (a
            // hoglin's, a zoglin's) toss a player who blocks them.
            let cause = cause.by(Some(crate::entity::trident::Owner::Mob(self.uid)));
            let mut knockback = dir * 6.0 + DVec3::Y * 5.0;
            let mut throw = None;
            let damage = if tusks {
                self.attack_cooldown = if self.baby { BABY_TUSK_COOLDOWN } else { TUSK_COOLDOWN };
                if self.baby {
                    0.5
                } else {
                    // Java's `HoglinBase.throwTarget`: a toss of attack_knockback less the
                    // victim's resistance, 0.2-0.7 blocks a tick along a direction turned by
                    // `nextInt(21) - 10` *radians* (Java passes it to `yRot` unconverted),
                    // and up to 0.5 blocks a tick upward.
                    let toss = crate::knockback::Throw {
                        strength: self.attack_knockback(),
                        dx: at.x - self.pos.x,
                        dz: at.z - self.pos.z,
                        turn: rng.next_int(21) as f32 - 10.0,
                        reach: rng.next_f32(),
                        lift: rng.next_f32(),
                    };
                    if let Some(shove) = toss.push(0.0) {
                        knockback += shove * crate::knockback::TICK_RATE;
                    }
                    throw = Some(toss);
                    // Java: half the attack damage plus a random part of it.
                    base / 2.0 + rng.next_int(base as u32) as f32
                }
            } else {
                self.attack_cooldown = MELEE_COOLDOWN;
                // R12b: the main-hand stack's attack damage modifier and
                // Sharpness (`ATTACK_DAMAGE` with its modifiers).
                let damage = base + self.weapon_attack_bonus();
                self.with_attribute_changes("attack_damage", f64::from(damage)) as f32
            };
            events.push(match foe {
                Foe::Player(player) => {
                    // `hurtServer`'s push away from the attacker; a hoglin's toss follows.
                    let hit = crate::knockback::Hit {
                        pushes: [Some(crate::knockback::Push::hurt(self.pos, at)), None],
                        throw,
                        ..Default::default()
                    };
                    EntityEvent::PlayerHit { player, damage, knockback: knockback.as_vec3(), java: Some(hit), cause }
                }
                Foe::Mob(target) => EntityEvent::MobHit { target, attacker: self.uid, damage, knockback, melee: true },
            });
            // R16c: `Hoglin.doHurtTarget`'s and `Zoglin.doHurtTarget`'s
            // `makeSound(…_ATTACK)` (the voice pitch).
            if tusks {
                let cue = if self.kind == MobKind::Zoglin {
                    crate::event_cues::Cue::ZoglinAttack
                } else {
                    crate::event_cues::Cue::HoglinAttack
                };
                let sound = self.voice_cue(cue);
                events.push(EntityEvent::Sound { sound, pos: self.pos });
            }
            if let Foe::Player(id) = foe
                && let Some(target) = ctx.players.iter().find(|t| t.id == id)
            {
                self.thorns_response(target, knockback, rng, events);
            }
        }
        if sees && hdist <= 0.8 + if tusks { self.shape().half_width } else { 0.0 } {
            return (None, 0.0);
        }
        (self.pursue(world, at, speed, sees, true, rng), speed)
    }

    /// v1.0 gap Track 2b: a piglin's fight with a golden spear. `MeleeAttack`
    /// never swings it (`Piglin.canUseNonMeleeWeapon` counts a kinetic
    /// weapon); `SpearApproach`, `SpearAttack` and `SpearRetreat` move the
    /// piglin, and when none of them moves it this tick the walk-target
    /// sink does (`SetWalkTargetFromAttackTargetIfTargetOutOfReach` and
    /// `MoveToTargetSink`): it keeps the current path, or heads for the
    /// target while it is out of melee reach.
    fn piglin_spear_fight<W: MobWorld + ?Sized>(
        &mut self,
        at: DVec3,
        eye: DVec3,
        speed: f64,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
    ) -> (Option<DVec3>, f64) {
        if let Some(wish) = self.piglin_spear(world, ctx, at, eye, rng) {
            return wish;
        }
        if !self.nav.is_done() {
            return (self.follow_path(world, speed, true), speed);
        }
        let sees = line_of_sight(world, self.look_eye(), eye);
        if sees && (at - self.pos).with_y(0.0).length() <= ATTACK_RANGE {
            return (None, 0.0);
        }
        (self.pursue(world, at, speed, sees, true, rng), speed)
    }

    /// Java's `attack_knockback` attribute (`combat.json`): 1 for hoglins and zoglins, 0 otherwise.
    /// v0.15 Track A: the ravager's 1.5, and the main-hand weapon's
    /// Knockback level, which `Mob.getKnockback` adds.
    /// v1.0 gap Track 7c: while a crossbow piglin loads its crossbow (the
    /// first 25 ticks of `charge`, `isChargingCrossbow`), the ticks it has
    /// been drawing (`getTicksUsingItem`), which `PiglinModel`'s
    /// `CROSSBOW_CHARGE` pose draws from.
    pub fn crossbow_draw(&self) -> Option<f32> {
        let n = self.nether.as_ref().filter(|_| self.nether_weapon() == Weapon::Crossbow && self.ai == Ai::Chase)?;
        (n.charge < CROSSBOW_CHARGE).then_some(n.charge / crate::entity::motion::TICK)
    }

    /// The draw a LAN host sent: `ticks` drawn so far, or none. A guest
    /// doesn't run the piglin's fight, so a draw marks it fighting while it
    /// lasts.
    pub fn set_crossbow_draw(&mut self, ticks: Option<f32>) {
        if self.nether_weapon() != Weapon::Crossbow {
            return;
        }
        let Some(n) = self.nether.as_mut() else { return };
        match ticks.filter(|t| t.is_finite()) {
            Some(t) => {
                n.charge = (t * crate::entity::motion::TICK).clamp(0.0, CROSSBOW_CHARGE - 1e-3);
                self.ai = Ai::Chase;
            }
            None if n.charge < CROSSBOW_CHARGE => {
                n.charge = CROSSBOW_CHARGE;
                self.ai = Ai::Idle;
            }
            None => {}
        }
    }

    /// v1.0 second gap round R6b (MOB-06): whether a piglin or brute is
    /// fighting (`Mob.isAggressive`, synched data in Java), which its arm
    /// poses draw from: a LAN host sends it with every tick's pose.
    pub fn piglin_fighting(&self) -> Option<bool> {
        matches!(self.kind, MobKind::Piglin | MobKind::PiglinBrute).then_some(self.ai == Ai::Chase)
    }

    /// The fight a LAN host sent for a piglin or brute (after
    /// [`Mob::set_crossbow_draw`]); other mobs are unchanged.
    pub fn set_piglin_fighting(&mut self, fighting: bool) {
        if matches!(self.kind, MobKind::Piglin | MobKind::PiglinBrute) {
            self.ai = if fighting { Ai::Chase } else { Ai::Idle };
        }
    }

    pub(crate) fn attack_knockback(&self) -> f64 {
        let base = match self.kind {
            MobKind::Hoglin | MobKind::Zoglin => 1.0,
            MobKind::Ravager => crate::entity::illager::RAVAGER_ATTACK_KNOCKBACK,
            _ => 0.0,
        };
        // v1.8 Track 6: with `/attribute`'s changes; Knockback is an
        // enchantment, not a modifier.
        self.with_attribute_changes("attack_knockback", base) + f64::from(self.weapon_knockback_level())
    }

    /// Java's `knockback_resistance` attribute (`combat.json`): 1 for iron golems,
    /// 0.6 (`0.6f`) for hoglins and zoglins.
    pub(crate) fn knockback_resistance(&self) -> f64 {
        let base = match self.kind {
            MobKind::IronGolem | MobKind::Warden => 1.0,
            MobKind::Hoglin | MobKind::Zoglin => 0.6000000238418579,
            MobKind::Ravager => crate::entity::illager::RAVAGER_KNOCKBACK_RESISTANCE,
            _ => 0.0,
        };
        // Netherite horse armor's BODY modifier adds 0.1, and so does each
        // worn netherite piece (v0.15 Track A).
        let body = self.mount.as_ref().and_then(|s| s.slots[1]).and_then(|s| s.stat_item());
        let worn: f64 = self
            .worn_stacks()
            .iter()
            .flatten()
            .filter_map(|s| s.as_armor())
            .map(|(_, m)| f64::from(m.knockback_resistance()))
            .sum();
        let armor = worn + body.map_or(0.0, |i| f64::from(crate::entity::mounts::armor_knockback_resistance(i)));
        // A zombie's spawn `random_spawn_bonus`, all `ADD_VALUE`, within the attribute's range.
        let (lo, hi) = crate::entity::zombie::KNOCKBACK_RESISTANCE_RANGE;
        let value = (base + armor + self.attributes().knockback_bonus).clamp(lo, hi);
        // v1.8 Track 6: with `/attribute`'s changes.
        self.with_attribute_changes("knockback_resistance", value)
    }

    /// Movement multiplier: a strider out of lava is 34% slower (Java's
    /// suffocating modifier).
    pub(super) fn speed_factor(&self) -> f64 {
        if self.nether.as_ref().is_some_and(|n| n.cold) { 0.66 } else { 1.0 }
    }

    /// Whether a step along `dir` is safe for a strider, which treats lava as
    /// floor and, once on lava, won't wander off it (Java scores lava 10
    /// and dry land unwalkable from lava). `None` for everyone else.
    pub(super) fn lava_step<W: MobWorld + ?Sized>(&self, world: &W, dir: DVec3) -> Option<bool> {
        if self.kind != MobKind::Strider {
            return None;
        }
        let ahead = self.pos + dir * (self.shape().half_width + 0.35);
        let (x, z) = (ahead.x.floor() as i32, ahead.z.floor() as i32);
        let y = (self.pos.y + 0.01).floor() as i32;
        let lava_ahead = (0..=4).any(|dy| world.block(glam::IVec3::new(x, y - dy, z)).is_some_and(|b| b.is_lava()));
        let on_lava = self.nether.as_ref().is_some_and(|n| n.on_lava);
        Some(if on_lava { lava_ahead } else { lava_ahead || !super::is_cliff(world, self.pos, dir, self.shape()) })
    }

    /// Java's `floatStrider` and `LiquidBlock.STABLE_SHAPE`: a strider stands
    /// on a lava source with no lava above it as on a bottom slab, half a
    /// block up with its legs in the lava; sunk deeper it rises. Returns
    /// whether it handled this physics step.
    pub(super) fn walk_on_lava<W: crate::physics::BlockSource + ?Sized>(
        &mut self,
        dt: f64,
        world: &W,
        wish: Option<DVec3>,
        speed: f64,
    ) -> bool {
        let cell = |p: DVec3| p.floor().as_ivec3();
        let support = cell(self.pos - DVec3::Y * 0.01);
        let surface = (world.block(support) == Some(Block::LAVA)
            && !world.block(support + IVec3::Y).is_some_and(Block::is_lava))
        .then_some(support.y as f64 + STABLE_LAVA_HEIGHT);
        // Anywhere in the lava cell above the stable shape it falls onto it,
        // as onto a bottom slab; below it, it floats up.
        let standing = surface.is_some_and(|s| self.pos.y >= s - 0.05);
        let sunk = !standing && world.block(cell(self.pos + DVec3::Y * 0.05)).is_some_and(Block::is_lava);
        if !self.alive() || !sunk && !standing || self.vel.y > 0.5 && !sunk {
            return false;
        }
        self.in_water = false;
        let target = wish.map_or(DVec3::ZERO, |d| d * speed);
        let k = (dt * 10.0).min(1.0);
        self.vel.x += (target.x - self.vel.x) * k;
        self.vel.z += (target.z - self.vel.z) * k;
        let shape = self.shape();
        let (hit, landed) = if let Some(s) = surface.filter(|_| standing) {
            // Fall onto the stable shape through the ordinary collision, so a
            // shore block under part of the box holds it up first.
            if !self.no_gravity() {
                self.vel.y = self.vel.y.min(0.0) - super::GRAVITY * dt;
            }
            let mut delta = self.vel * dt;
            delta.y = delta.y.max(s - self.pos.y);
            // On the stable shape it steps like ground: a shore whose top is
            // level with the lava cell's top is half a block up.
            let hit = if self.on_ground {
                {
                    let context = Some(self.collision_context());
                    crate::physics::move_box_stepping_with(
                        world,
                        &mut self.pos,
                        &mut self.vel,
                        delta,
                        shape,
                        STEP_HEIGHT,
                        context,
                        &self.solid_entities,
                    )
                }
            } else {
                {
                    let context = Some(self.collision_context());
                    crate::physics::move_box_with(
                        world,
                        &mut self.pos,
                        &mut self.vel,
                        delta,
                        shape,
                        context,
                        &self.solid_entities,
                    )
                }
            };
            let landed = self.pos.y <= s + 1e-9;
            if landed || hit.on_ground {
                self.vel.y = 0.0;
            }
            (hit, landed)
        } else {
            self.vel.y = 2.0;
            let delta = self.vel * dt;
            (
                {
                    let context = Some(self.collision_context());
                    crate::physics::move_box_with(
                        world,
                        &mut self.pos,
                        &mut self.vel,
                        delta,
                        shape,
                        context,
                        &self.solid_entities,
                    )
                },
                false,
            )
        };
        self.on_ground = landed || hit.on_ground;
        self.blocked = hit.horizontal;
        true
    }
}

/// `MoveToBlockGoal.findNearestBlock`: rings out from the mob's block, one
/// below its feet first, then level, two below, one above and three below,
/// alternating sides in each ring as Java does.
fn nearest_block(origin: IVec3, range: i32, vertical: i32, valid: impl Fn(IVec3) -> bool) -> Option<IVec3> {
    let alternate = |v: i32| if v > 0 { -v } else { 1 - v };
    let mut y = 0;
    while y <= vertical {
        for r in 0..range {
            let mut x = 0;
            while x <= r {
                let mut z = if x < r && x > -r { r } else { 0 };
                while z <= r {
                    let p = origin + IVec3::new(x, y - 1, z);
                    if valid(p) {
                        return Some(p);
                    }
                    z = alternate(z);
                }
                x = alternate(x);
            }
        }
        y = alternate(y);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{PlayerId, Target};
    use crate::physics::test_util::Grid;
    use glam::IVec3;

    fn crossbow_scene(offset: DVec3) -> (Mob, Ctx) {
        let mut m = Mob::new(MobKind::Piglin, DVec3::new(0.5, 10.0, 0.5), 0.0);
        m.on_ground = true;
        m.set_nether_weapon(Weapon::Crossbow);
        m.put_java_yrot(0.0);
        let pos = m.pos + offset;
        let ctx = Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::NIGHT,
            players: vec![Target::new(PlayerId::HOST, pos, true)],
            daylight: 0.0,
            spawning: false,
            raining: false,
            dimension: Dimension::Nether,
        };
        m.nether.as_mut().unwrap().goal = Goal::Attack { foe: Foe::Player(PlayerId::HOST), pos };
        (m, ctx)
    }

    #[test]
    fn a_remembered_melee_target_still_needs_a_clear_sight_line() {
        let (mut m, c) = crossbow_scene(DVec3::X * 1.55);
        m.set_nether_weapon(Weapon::GoldenSword);
        m.pos.x = 0.95;
        let mut w = Grid::flat(10);
        let mut rng = Rng::new(21);
        for (block, hit) in [(Block::IRON_BARS, false), (Block::AIR, true)] {
            for y in 10..12 {
                w.set(IVec3::new(1, y, 0), block);
            }
            let mut events = vec![];
            m.nether_think(0.05, &w, &c, &mut rng, &mut events);
            assert_eq!(events.iter().any(|e| matches!(e, EntityEvent::PlayerHit { .. })), hit);
        }
    }

    #[test]
    fn retreat_distance_and_walk_interruptions_depend_on_the_memory() {
        let w = Grid::flat(10);
        let (_, c) = crossbow_scene(DVec3::X * 30.);
        let at = DVec3::new(0.5, 10.0, 0.5);
        let threat = Foe::Mob(77);
        for (kind, source, distance, modifier, interrupt) in [
            (MobKind::Piglin, Flee::Threat(threat, at), 12.0, 1.0, true),
            (MobKind::Hoglin, Flee::Threat(threat, at), 15.0, 1.3, false),
            (MobKind::Hoglin, Flee::Repellent(at), 8.0, 1.0, true),
            (MobKind::Hoglin, Flee::AdultPiglin(77, at), 8.0, 0.4, false),
            (MobKind::Piglin, Flee::Repellent(at), 8.0, 1.0, false),
        ] {
            for (gap, existing) in [(distance, false), (distance - 0.25, false), (3.0, true)] {
                let mut m = Mob::new(kind, at + DVec3::X * gap, 0.0);
                m.on_ground = true;
                m.nether.as_mut().unwrap().goal = Goal::Flee(source);
                let old = Walk { to: WalkTo::Point(at), speed: 0.6, close: 0 };
                m.set_walk(existing.then_some(old));
                let mut rng = Rng::new(6);
                m.nether_think(0.05, &w, &c, &mut rng, &mut vec![]);
                if gap == distance {
                    assert!(!m.walk_pending(), "{kind:?} at {gap} from {source:?}");
                } else if existing && !interrupt {
                    assert_eq!(m.walking.walk, Some(old));
                } else {
                    let walk = m.walking.walk.expect("picked a retreat");
                    assert_eq!(walk.speed, modifier);
                    let WalkTo::Point(p) = walk.to else { panic!("expected a point") };
                    assert!(p.x > m.pos.x, "{kind:?} walks from {} to {p}", m.pos);
                    m.nether_think(0.05, &w, &c, &mut rng, &mut vec![]);
                    assert_eq!(m.walking.walk, Some(walk), "keeps the walk already leading away");
                }
            }
        }
    }

    #[test]
    fn crossbow_strafes_walks_and_shoots_at_separate_strict_ranges() {
        use super::super::ground::Operation;
        let w = Grid::flat(10);
        let mut rng = Rng::new(21);
        for (offset, back, chase, charge) in [
            (DVec3::Z * 4.99, true, false, true),
            (DVec3::new(0.0, 3.0, 4.0), false, false, true),
            (DVec3::Z * 6.99, false, false, true),
            (DVec3::Z * 7.0, false, true, true),
            (DVec3::Z * 8.0, false, true, false),
        ] {
            let (mut m, c) = crossbow_scene(offset);
            let (dir, speed) = m.nether_think(0.05, &w, &c, &mut rng, &mut vec![]).unwrap();
            assert_eq!(m.walk_pending(), chase, "{offset}");
            assert_eq!(m.nether.as_ref().unwrap().charge > 0.0, charge, "{offset}");
            assert_eq!(m.move_ctl.ground.op == Operation::Strafe { forwards: -0.75, right: 0.0 }, back);
            if chase {
                assert_eq!(m.walking.walk.unwrap().to, WalkTo::Player(PlayerId::HOST));
                assert!(dir.is_some() && speed == m.goal_speed(1.0));
            } else {
                assert!(dir.is_none());
            }
            if back {
                let before = m.pos;
                m.ground_tick(&w, dir, speed, true);
                assert!(m.pos.z < before.z, "actually backed up");
                assert_eq!(m.java_yrot(), 0.0, "still faces its target");
            }
        }
    }

    #[test]
    fn crossbow_approaches_behind_cover_and_only_strafes_after_releasing_the_walk() {
        use super::super::ground::Operation;
        let (mut m, c) = crossbow_scene(DVec3::Z * 4.0);
        let mut w = Grid::flat(10);
        let mut rng = Rng::new(21);
        for y in 10..=12 {
            w.set(IVec3::new(0, y, 2), Block::STONE);
        }
        m.nether_think(0.05, &w, &c, &mut rng, &mut vec![]);
        assert!(m.nav.path.as_ref().is_some_and(|p| p.reached && p.nodes.iter().any(|node| node.pos.x != 0)));
        assert_eq!(m.nether.as_ref().unwrap().charge, 0.0);
        let w = Grid::flat(10);
        m.nether_think(0.05, &w, &c, &mut rng, &mut vec![]);
        assert!(!m.walk_pending() && m.nav.is_done());
        assert!(!matches!(m.move_ctl.ground.op, Operation::Strafe { .. }));
        m.look_toward(c.players[0].eye());
        m.look.head = 0.0;
        m.put_java_yrot(60.0);
        m.nether_think(0.05, &w, &c, &mut rng, &mut vec![]);
        assert_eq!(m.java_yrot(), 0.0, "backs along the head direction");
        assert!(matches!(m.move_ctl.ground.op, Operation::Strafe { .. }));
        // A water border still has a solid floor. Only WALKABLE permits
        // strafing there, so MoveControl falls back to moving forwards.
        let mut w = w;
        w.set(IVec3::new(1, 10, 0), Block::WATER);
        let before = m.pos;
        m.ground_tick(&w, None, 0.0, true);
        assert!(m.pos.z > before.z);
    }

    #[test]
    fn crossbow_piglins_shoot_mob_targets_instead_of_switching_to_melee() {
        let world = Grid::flat(0);
        let ctx = Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::DAY,
            players: vec![],
            daylight: 1.,
            spawning: false,
            raining: false,
            dimension: Dimension::Nether,
        };
        let mut piglin = Mob::new(MobKind::Piglin, DVec3::new(0.5, 1., 0.5), 0.);
        piglin.uid = 1;
        piglin.set_nether_weapon(Weapon::Crossbow);
        let mut rng = Rng::new(7);
        let mut events = Vec::new();
        for _ in 0..80 {
            piglin.nether_attack(Foe::Mob(2), DVec3::new(6., 1., 0.5), 2., 0.05, &world, &ctx, &mut rng, &mut events);
        }
        assert!(events.iter().any(|e| matches!(e, EntityEvent::Shoot { shooter: 1, .. })));
        assert!(events.iter().all(|e| !matches!(e, EntityEvent::MobHit { .. })));
    }

    #[test]
    fn crossbow_samples_one_aim_delay_per_shot_and_keeps_it_when_sight_is_lost() {
        let mut world = Grid::flat(10);
        let at = DVec3::new(6.5, 10.0, 0.5);
        let ctx = Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::NIGHT,
            players: vec![Target::new(PlayerId::HOST, at, true)],
            daylight: 0.0,
            spawning: false,
            raining: false,
            dimension: Dimension::Nether,
        };
        let mut mob = Mob::new(MobKind::Piglin, DVec3::new(0.5, 10.0, 0.5), 0.0);
        mob.set_nether_weapon(Weapon::Crossbow);
        let mut rng = Rng::new(42);
        let mut expected = Rng::new(42);
        let mut events = Vec::new();
        let delay = CROSSBOW_CHARGE + expected.range(CROSSBOW_AIM.0, CROSSBOW_AIM.1);
        let dt = 0.05;
        for _ in 0..30 {
            mob.nether_attack(Foe::Player(PlayerId::HOST), at, 2.0, dt, &world, &ctx, &mut rng, &mut events);
        }
        assert!(events.is_empty(), "still aiming");
        assert_eq!(mob.nether.as_ref().unwrap().aim_at, delay);
        assert_eq!(rng.next_f32(), expected.next_f32(), "aiming only draws once");

        let wall = glam::IVec3::new(3, 11, 0);
        world.set(wall, crate::world::block::Block::STONE);
        mob.nether_attack(Foe::Player(PlayerId::HOST), at, 2.0, dt, &world, &ctx, &mut rng, &mut events);
        assert_eq!(mob.nether.as_ref().unwrap().charge, CROSSBOW_CHARGE);
        assert_eq!(mob.nether.as_ref().unwrap().aim_at, delay, "losing sight keeps this shot's delay");
        world.set(wall, crate::world::block::Block::AIR);
        let mut elapsed = CROSSBOW_CHARGE;
        while events.is_empty() {
            mob.nether_attack(Foe::Player(PlayerId::HOST), at, 2.0, dt, &world, &ctx, &mut rng, &mut events);
            elapsed += dt;
            assert!(elapsed < delay + dt * 2.0, "the shot fires at its sampled threshold");
        }
        assert!(elapsed >= delay && elapsed < delay + dt);
        assert!(matches!(events[0], EntityEvent::Shoot { cause: crate::simulation::damage::Cause::PIGLIN_ARROW, .. }));
        assert_eq!(mob.nether.as_ref().unwrap().charge, 0.0);

        // Movement while sight was lost may use RNG; compare from this point.
        let mut expected = Rng(rng.0);
        let next = CROSSBOW_CHARGE + expected.range(CROSSBOW_AIM.0, CROSSBOW_AIM.1);
        events.clear();
        mob.nether_attack(Foe::Player(PlayerId::HOST), at, 2.0, dt, &world, &ctx, &mut rng, &mut events);
        assert_eq!(mob.nether.as_ref().unwrap().aim_at, next, "the next load draws a new delay");
        assert_eq!(rng.next_f32(), expected.next_f32());
    }

    #[test]
    fn strider_lava_search_follows_javas_ring_order() {
        let within = |set: &'static [(i32, i32, i32)]| move |p: IVec3| set.contains(&(p.x, p.y, p.z));
        let o = IVec3::ZERO;
        // One below the feet first, then level, two below, one above, three below.
        assert_eq!(nearest_block(o, 8, 2, |_| true), Some(IVec3::new(0, -1, 0)));
        assert_eq!(nearest_block(o, 8, 2, within(&[(0, 0, 0), (0, -2, 0)])), Some(IVec3::ZERO));
        assert_eq!(nearest_block(o, 8, 2, within(&[(0, 1, 0), (0, -2, 0)])), Some(IVec3::new(0, -2, 0)));
        assert_eq!(nearest_block(o, 8, 2, within(&[(0, -3, 0), (0, 1, 0)])), Some(IVec3::new(0, 1, 0)));
        // A ring before its layer's next ring; +z before -x in ring one.
        assert_eq!(nearest_block(o, 8, 2, within(&[(1, -1, 0), (0, -1, 1), (-1, -1, 0)])), Some(IVec3::new(0, -1, 1)));
        assert_eq!(nearest_block(o, 8, 2, within(&[(2, -1, 0), (1, 0, 1)])), Some(IVec3::new(2, -1, 0)));
        // Java's range is exclusive: ring 7 is the last.
        assert_eq!(nearest_block(o, 8, 2, within(&[(8, -1, 0)])), None);
        assert_eq!(nearest_block(o, 8, 2, within(&[(7, -1, -7)])), Some(IVec3::new(7, -1, -7)));
    }
}
