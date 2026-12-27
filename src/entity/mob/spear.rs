//! v1.0 gap Track 2b: mob spears as Java 26.3 runs them.
//!
//! - **Look** (`LookControl`, `Mob.lookAt`): a mob aiming a spear keeps
//!   Java's `yHeadRot` and `xRot`. `SpearUseGoal` turns the body by
//!   `Mob.lookAt(target, 30, 30)` on its updates and asks the look control
//!   for 30° a tick; the piglin's `LookAtTargetSink` asks for the default
//!   10° a tick and 40° of pitch. Each tick the pitch restarts from level
//!   (`resetXRotOnTick`) and turns toward the wanted point by at most the
//!   pitch limit; the head turns by the yaw limit while the request lasts
//!   (two ticks), then back toward the body by 10°, and stays within 75° of
//!   the body while the mob walks a path. The charge's ray follows the head
//!   (`getHeadLookAngle`); its speeds are taken along the body's look
//!   (`getLookAngle`).
//! - **Stabs** (`KineticWeapon.damageEntities`, `LivingEntity.stabAttack`):
//!   every tick a spear is lowered, the ray from the eye stabs every player
//!   and mob whose box (grown by the 0.125 margin) it crosses between 1 and
//!   2.25 blocks plus the mob's own forward motion, short of the first block,
//!   skipping the mob's own vehicle and its passengers. Each target is
//!   remembered for the 10-tick contact cooldown, checked before the
//!   conditions. In Java 26.4.1 the spear's damage type suppresses the
//!   default hurt push. A contact that knocks back pushes 0.4 along the
//!   mob's facing, then applies attack knockback, even when it deals no
//!   damage. A dismount takes the target off its vehicle. Mob stabs don't
//!   wear the spear. `LivingEntity.stabAttack` calls only `ItemStack.hurtEnemy`, and the
//!   wear is in `postHurtEnemy`, which only `Player.attack` and
//!   `Player.stabAttack` call.
//! - **Piglins** fight with a golden spear through `SpearApproach(1, 10)`,
//!   `SpearAttack(1, 1, 2)` and `SpearRetreat(1)` in their fight activity,
//!   ticked every tick as brain behaviours (see [`PiglinSpear`]).
use glam::DVec3;

use super::{Mob, MobKind, MobWorld, Rng};
use crate::enchant::{Enchantment, Enchants};
use crate::entity::loot_context::Striker;
use crate::entity::trident::Owner;
use crate::entity::weapon_hits::MobStab;
use crate::entity::{Ctx, Entities, EntityEvent, PlayerId};
use crate::inventory::Stack;
use crate::knockback::{Push, TICK_RATE};
use crate::session::events::Blow;
use crate::simulation::damage::{Cause, DamageTag, DamageType};
use crate::weapons::spear;

mod player;
pub use player::MobSpearHit;

pub use super::head::{HEAD_ROT_SPEED, MAX_HEAD_X_ROT};
/// `SpearUseGoal`: `mob.lookAt(target, 30, 30)` and
/// `getLookControl().setLookAt(target, 30, 30)`.
pub const SPEAR_GOAL_TURN: f32 = 30.0;
/// `SpearRetreat`'s `MAX_FLEEING_TIME` and its behaviour timeout.
pub const PIGLIN_MAX_FLEEING: i32 = 100;
/// `PiglinAi.initFightActivity`: `SpearApproach(1.0, 10.0F)`,
/// `SpearAttack(1.0, 1.0, 2.0F)`, `SpearRetreat(1.0)`.
pub const PIGLIN_APPROACH: f64 = 10.0;
pub const PIGLIN_IN_RANGE: f64 = 2.0;

use super::head::{wrap_degrees, yaw_toward};

/// Java 26.4.1 `LivingEntity.stabAttack` asks the stack for its damage
/// source. Every spear tier sets DAMAGE_TYPE, ahead of the mob's fallback.
fn spear_cause(uid: u32, kind: Option<MobKind>, enchants: Enchants) -> Cause {
    let text = match kind {
        Some(MobKind::Zombie) => "was speared by a zombie",
        Some(MobKind::Husk) => "was speared by a husk",
        Some(MobKind::ZombieVillager) => "was speared by a zombie villager",
        Some(MobKind::ZombifiedPiglin) => "was speared by a zombified piglin",
        Some(MobKind::Piglin) => "was speared by a piglin",
        _ => "was speared",
    };
    Cause::new(DamageType::Spear, text).by(Some(Owner::Mob(uid))).with_breach(enchants.level(Enchantment::Breach))
}

/// `LivingEntity.hurtServer` tests the damage source before calling
/// `dealDefaultKnockback`, which also controls the hurt direction.
fn hurt_push(cause: Cause, origin: DVec3, target: DVec3) -> Option<Push> {
    (!cause.is(DamageTag::NoKnockback)).then(|| Push::hurt(origin, target))
}

/// `Entity.calculateViewVector(xRot, yRot)`, degrees.
pub fn view_vector(x_rot: f32, y_rot: f32) -> DVec3 {
    let (x, y) = (x_rot.to_radians(), -y_rot.to_radians());
    let (y_cos, y_sin, x_cos, x_sin) = (y.cos(), y.sin(), x.cos(), x.sin());
    DVec3::new(f64::from(y_sin * x_cos), f64::from(-x_sin), f64::from(y_cos * x_cos))
}

/// What a stab remembered (`recentKineticEnemies`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stabbed {
    Player(PlayerId),
    Mob(u32),
    /// v1.0 gap Track 2c: a minecart or boat, a decoration (by its
    /// position to a sixteenth; decorations have no ids) and an End crystal.
    Cart(u32),
    Decor([i32; 3]),
    Crystal(u32),
    /// KineticWeapon remembers the living dragon, even on a head hit.
    /// Its body represents the parent for both identity and hurtServer.
    Dragon(crate::entity::dragon::Hit),
}

/// Other targets hit during a mob's stab pass.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Other {
    Cart(u32),
    Decor(usize),
    Crystal(u32),
    Dragon(crate::entity::dragon::Hit),
}

/// `SpearAttack.SpearStatus`, the piglin's `SPEAR_STATUS` memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SpearStatus {
    Approach,
    Charging,
    Retreat,
}

/// A piglin's spear behaviours and their memories (never saved, as Java
/// doesn't save `SPEAR_*`). The status outlives a fight, as Java's does:
/// only `ATTACK_TARGET` is erased when the fight activity ends.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PiglinSpear {
    pub status: Option<SpearStatus>,
    /// Which of `SpearApproach`, `SpearAttack` and `SpearRetreat` run.
    pub running: [bool; 3],
    /// `SPEAR_ENGAGE_TIME`.
    pub engage: i32,
    /// `SPEAR_CHARGE_POSITION`.
    pub charge_pos: Option<DVec3>,
    /// `SPEAR_FLEEING_TIME` and `SPEAR_FLEEING_POSITION`.
    pub flee_time: i32,
    pub flee_pos: Option<DVec3>,
}

const APPROACH: usize = 0;
const ATTACK: usize = 1;
const RETREAT: usize = 2;

/// Only a mod veto cancels the contact. A refused hurt still allows
/// knockback and dismount, and an absorbed hit still triggers enchantments.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StabHurt {
    Vetoed,
    Refused,
    Accepted { killed: bool },
}

impl Mob {
    /// The stab or its Thorns response. Both are direct hits even if a
    /// projectile has already queued its own source on this victim.
    fn hurt_from_stab(
        &mut self,
        damage: f32,
        origin: DVec3,
        attacker: u32,
        cause: Cause,
        blow: Blow,
        rng: &mut Rng,
    ) -> StabHurt {
        let previous = self.hit_cause.replace(cause);
        self.expect_hit(cause.kind.id(), cause.by);
        // SulfurCube.hurtServer accepts an immune hit before the living
        // hurt cooldown, even on a primed cube. Mods can still veto it.
        let immune = self.sulfur_shrugs_off(cause.kind);
        let result = if !immune
            && (self.refuses_hit_itself(damage)
                || self.creaking.as_ref().is_some_and(|s| s.home.is_some() && s.hit_cooldown > 0.0))
        {
            self.hurt_server_entry();
            StabHurt::Refused
        } else if self.mods_refuse_hit(damage, true) {
            StabHurt::Vetoed
        } else if immune {
            StabHurt::Accepted { killed: false }
        } else {
            let player = self.hit_player.take();
            let blow = self.blow.replace(blow);
            let shot = self.striker.replace(Striker::mob(attacker, cause.kind.id()));
            let killed = self.damage_knocked(damage, hurt_push(cause, origin, self.pos), &[], rng);
            (self.hit_player, self.blow, self.striker) = (player, blow, shot);
            StabHurt::Accepted { killed }
        };
        // Immune targets can return before consuming the source.
        self.end_hit();
        self.hit_cause = previous;
        result
    }

    /// Whether the main hand holds a `KineticWeapon` (a spear): an equipped
    /// spear, or the golden spear of a piglin's or zombified piglin's
    /// [`crate::entity::nether::Weapon`].
    pub(crate) fn holds_spear(&self) -> Option<crate::item::Tier> {
        use crate::entity::nether::Weapon;
        if let Some(stack) = self.equipment.main_hand() {
            return crate::weapons::spear_tier(stack.item);
        }
        // R12b: a piglin's weapon is its main-hand stack (above).
        let weapon = match self.kind {
            MobKind::ZombifiedPiglin => self.held,
            _ => None,
        };
        (weapon == Some(Weapon::GoldenSpear)).then_some(crate::item::Tier::Gold)
    }

    /// The eye (`getEyePosition`, the kind's own height since Track 2d).
    pub(crate) fn spear_eye(&self) -> DVec3 {
        self.look_eye()
    }

    /// `Mob.lookAt(entity, yMax, xMax)` on the body's `yRot` (its `xRot`
    /// is overwritten by the look control the same tick).
    pub(crate) fn turn_body_to(&mut self, at: DVec3, max: f32) {
        if let Some(yaw) = yaw_toward(at - self.pos) {
            let r = self.yrot();
            self.set_yrot(r + wrap_degrees(yaw - r).clamp(-max, max));
        }
    }

    /// `getHeadLookAngle` and `getLookAngle` (v1.0 gap Track 2c: every
    /// mob keeps Java's `yHeadRot` and `xRot`).
    fn spear_looks(&self) -> (DVec3, DVec3) {
        let (pitch, head) = (self.look.pitch, self.look.head);
        (view_vector(pitch, head), view_vector(pitch, self.yrot()))
    }

    /// `startUsingItem(MAIN_HAND)` with a spear: a fresh contact memory.
    pub(crate) fn lower_spear(&mut self) {
        self.spear_use = Some(super::chase::SpearCharge::default());
    }
}

/// A living mob as a spear sees it during one stab pass.
#[derive(Clone, Copy, Debug)]
struct StabView {
    uid: u32,
    /// The root vehicle, or this mob's vehicle ID when on foot.
    root: u32,
    /// `getMotion`: the root vehicle's motion, blocks a second.
    motion: DVec3,
    riding: bool,
}

impl Entities {
    /// One tick of every lowered mob spear (`LivingEntity.updatingUsingItem`
    /// → `KineticWeapon.damageEntities`), before the mobs move, as Java's
    /// `LivingEntity.tick` runs it before `aiStep`.
    pub(crate) fn mob_spear_stabs<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        events: &mut Vec<EntityEvent>,
    ) {
        if !self.mobs.iter().any(|m| m.spear_use.is_some()) {
            return;
        }
        self.ensure_mob_ids();
        let roots = self.vehicle_roots();
        let views: Vec<StabView> = self
            .mobs
            .iter()
            .map(|m| StabView {
                uid: m.uid,
                root: roots.root(crate::entity::mounts::MOB_VEHICLE | m.uid),
                motion: roots.mob_motion(m),
                riding: m.riding.is_some(),
            })
            .collect();
        for i in 0..self.mobs.len() {
            if self.mobs[i].spear_use.is_none() || !self.mobs[i].simulation_active || !self.mobs[i].alive() {
                continue;
            }
            let Some(tier) = self.mobs[i].holds_spear() else {
                self.mobs[i].spear_use = None;
                continue;
            };
            let Some(mut charge) = self.mobs[i].spear_use.take() else { continue };
            let used = charge.used;
            charge.used += 1;
            let kinetic = spear::kinetic(tier);
            // Nothing is touched, or remembered, before the delay.
            if used < kinetic.delay_ticks {
                self.mobs[i].spear_use = Some(charge);
                continue;
            }
            let me = views[i];
            let m = &self.mobs[i];
            let (head, body) = m.spear_looks();
            let eye = m.spear_eye();
            let along = body.dot(me.motion);
            // `getKnownMovement` is the mob's own motion (none while riding).
            let forward = head.dot(m.vel) / TICK_RATE;
            let range = spear::mob_range();
            let block = spear::block_distance(world, eye, head, range.reach(forward));
            let base = m.attack_base(m.kind.melee().0);
            let enchants = m.main_hand().map(|s| s.active_enchants()).unwrap_or_default();
            let sharpness = crate::enchant::damage_bonus(enchants, crate::enchant::Creature::Other);
            let extra = crate::knockback::attack_strength(m.attack_knockback(), 0, false);
            let fire = m.weapon_fire_seconds();
            let (origin, yaw, uid) = (m.pos, m.yrot(), m.uid);
            let cause = spear_cause(uid, Some(m.kind), enchants);
            let mut affected = false;
            let mut knocked = 0;
            let mut others: Vec<(Other, f32)> = Vec::new();
            let fresh = |charge: &mut super::chase::SpearCharge, key: Stabbed| {
                // `wasRecentlyStabbed`, then `rememberStabbedEntity`.
                if charge.stabbed.iter().any(|&(k, at)| k == key && used - at < kinetic.contact_cooldown) {
                    return false;
                }
                charge.stabbed.retain(|&(k, _)| k != key);
                charge.stabbed.push((key, used));
                true
            };
            if let Some((from, span)) = spear::segment(eye, head, range, forward, block) {
                // v1.0 gap Track 2c: the margin's block check.
                let crosses = |min: DVec3, max: DVec3| spear::stab_hits(world, from, span, min, max, range.margin);
                // Players (`canHitEntity`: alive and not spectating).
                for t in ctx.players.iter().filter(|t| t.alive && !t.spectator) {
                    let half = DVec3::new(t.shape.half_width, 0.0, t.shape.half_width);
                    if roots.of(Owner::Player(t.id)) == Some(me.root)
                        || !crosses(t.pos - half, t.pos + half + DVec3::Y * t.shape.height)
                        || !fresh(&mut charge, Stabbed::Player(t.id))
                    {
                        continue;
                    }
                    let Some(contact) = kinetic.contact(used, along, body.dot(t.vel), base, false) else { continue };
                    // Only the player's session knows whether a mod vetoes
                    // this hit. Keep all of its effects on the same event.
                    let dismount =
                        contact.dismount && t.passenger && crate::datapack::game_tags::spear_dismounts_player();
                    // A damage-only stab swings only if hurtServer accepts it.
                    let pending = contact.damage
                        && ((!contact.knockback && !dismount)
                            || self.mods.wants_before(crate::mods::events::Event::EntityHurt));
                    events.push(EntityEvent::PlayerStab(MobSpearHit {
                        player: t.id,
                        damage: contact.damage.then_some(contact.amount + sharpness),
                        cause,
                        toward: (origin - t.pos).with_y(0.0),
                        pushes: [
                            contact.knockback.then(|| Push::facing(crate::knockback::DEFAULT_STRENGTH, yaw)),
                            (contact.knockback && extra > 0.0).then(|| Push::facing(f64::from(extra), yaw)),
                        ],
                        dismount,
                        fire,
                        pending: pending.then_some(used),
                    }));
                    if !pending {
                        affected |= contact.knockback || dismount;
                        if contact.knockback {
                            knocked += 1 + usize::from(extra > 0.0);
                        }
                    }
                }
                // Mobs, nearest first, but never the spear's own mount or
                // its fellow passengers (`isPassengerOfSameVehicle`).
                use crate::entity::weapon_hits::CubeContact;
                let targets = self.spear_targets(world, eye, head, range, forward, block, Some(uid));
                for j in targets {
                    let v = views[j];
                    if v.root == me.root || !fresh(&mut charge, Stabbed::Mob(v.uid)) {
                        continue;
                    }
                    let Some(contact) = kinetic.contact(used, along, body.dot(v.motion), base, false) else {
                        continue;
                    };
                    let damage = contact.amount + sharpness;
                    let pending = contact.damage && self.mods.wants_before(crate::mods::events::Event::EntityHurt);
                    let cube = (contact.knockback && self.mobs[j].sulfur_has_block()).then(|| CubeContact {
                        pos: self.mobs[j].pos,
                        eye,
                        look: body,
                        power: damage.sqrt(),
                    });
                    let stab = MobStab {
                        target: v.uid,
                        attacker: uid,
                        damage: contact.damage.then_some(damage),
                        origin,
                        yaw,
                        knockback: contact.knockback,
                        extra,
                        dismount: contact.dismount && v.riding,
                        cube,
                        pending: pending.then_some(used),
                    };
                    // Without a possible veto, the attacker's slowdown and
                    // a loaded cube's impulse must precede this tick's step.
                    if contact.knockback && !pending {
                        knocked += 1 + usize::from(extra > 0.0);
                        affected = true;
                        if cube.is_some() {
                            self.push_stab_target(j, stab);
                        }
                    }
                    events.push(EntityEvent::MobStab(stab));
                }
                // v1.0 gap Track 2c: the entities that aren't living but are
                // pickable (`PiercingWeapon.canHitEntity`): vehicles,
                // decorations and End crystals. `stabAttack` only hurts them
                // (knockback and `hurtEnemy` are for living targets); the
                // mob's own cart is its vehicle (`isPassengerOfSameVehicle`).
                for c in &self.minecarts {
                    let (min, max) = c.aabb();
                    // A cushion (`BlockAttachedEntity`) refuses a mob's damage
                    // without mobGriefing.
                    let refused = c.kind.cushion().is_some() && !self.villager_griefing;
                    if c.id == me.root || refused || !crosses(min, max) || !fresh(&mut charge, Stabbed::Cart(c.id)) {
                        continue;
                    }
                    // Carts keep blocks a tick; mob speeds here are a second's.
                    let motion = c.vel * TICK_RATE;
                    let Some(contact) = kinetic.contact(used, along, body.dot(motion), base, false) else {
                        continue;
                    };
                    affected |= contact.damage || contact.knockback;
                    if contact.damage {
                        others.push((Other::Cart(c.id), contact.amount + sharpness));
                    }
                }
                for (k, d) in self.decor.iter().enumerate() {
                    // PiercingWeapon.canHitEntity runs before the spear
                    // remembers a contact, even one that would do no damage.
                    if d.settings().marker || d.map_data.has(crate::entity::flags::Flag::Invulnerable) {
                        continue;
                    }
                    let (min, max) = d.aabb();
                    let key = Stabbed::Decor((d.pos * 16.0).floor().as_ivec3().to_array());
                    if !crosses(min, max) || !fresh(&mut charge, key) {
                        continue;
                    }
                    let speed = body.dot(d.vel) * TICK_RATE;
                    let Some(contact) = kinetic.contact(used, along, speed, base, false) else { continue };
                    affected |= contact.damage || contact.knockback;
                    if contact.damage {
                        others.push((Other::Decor(k), contact.amount + sharpness));
                    }
                }
                for c in &self.crystals.list {
                    let (min, max) = c.aabb();
                    if !crosses(min, max) || !fresh(&mut charge, Stabbed::Crystal(c.id)) {
                        continue;
                    }
                    let Some(contact) = kinetic.contact(used, along, 0.0, base, false) else { continue };
                    affected |= contact.damage || contact.knockback;
                    if contact.damage {
                        others.push((Other::Crystal(c.id), contact.amount + sharpness));
                    }
                }
                // Java 26.4.1 KineticWeapon.damageEntities resolves a
                // pickable part to the parent before checking speed and
                // cooldown. A mob's hit lands but takes no dragon health.
                for hit in self.spear_dragon_parts(world, eye, head, range, forward, block) {
                    use crate::entity::dragon::{Hit, Part};
                    let parent = match hit {
                        Hit::Dragon(_) => Hit::Dragon(Part::Body),
                        Hit::Wild(id, _) => Hit::Wild(id, Part::Body),
                        Hit::Crystal(_) => continue,
                    };
                    if !fresh(&mut charge, Stabbed::Dragon(parent)) {
                        continue;
                    }
                    let Some((_, dragon)) = self.dragon_parent(parent) else { continue };
                    let speed = body.dot(dragon.pos - dragon.previous_pos) * TICK_RATE;
                    let Some(contact) = kinetic.contact(used, along, speed, base, false) else { continue };
                    affected |= contact.damage || contact.knockback;
                    if contact.knockback {
                        knocked += 1 + usize::from(extra > 0.0);
                    }
                    if contact.damage {
                        others.push((Other::Dragon(parent), contact.amount + sharpness));
                    }
                }
            }
            self.stab_others(uid, cause, std::mem::take(&mut others));
            let m = &mut self.mobs[i];
            // `causeExtraKnockback` slows the attacker for each push it makes.
            for _ in 0..knocked {
                m.vel = crate::knockback::slow_attacker(m.vel);
            }
            if affected {
                m.attack_anim = 0.35;
            }
            m.spear_use = Some(charge);
        }
    }

    /// Resolve damage from a mob's stab or the victim's Thorns. A kill
    /// drops equipment before doPostAttackEffects inspects the worn slots.
    fn deal_stab_damage(
        &mut self,
        i: usize,
        attacker: u32,
        source: Option<usize>,
        origin: DVec3,
        damage: f32,
        thorns: bool,
    ) -> StabHurt {
        let a = source.map(|j| &self.mobs[j]);
        let kind = self.mobs[i].kind;
        if kind == MobKind::Wither && a.is_some_and(|m| crate::entity::wither::friend(m.kind)) {
            return StabHurt::Refused;
        }
        // Zombified piglins keep their golden spear outside equipment.
        let weapon = a.and_then(|m| m.main_hand().or_else(|| m.weapon_item().map(|item| Stack::new(item, 1))));
        let direct = a.map(|m| m.kind);
        let (cause, damage) = if thorns {
            (Cause::THORNS.by(Some(Owner::Mob(attacker))), damage)
        } else {
            let enchants = weapon.map(|s| s.active_enchants()).unwrap_or_default();
            let bonus = crate::enchant::creature_damage_bonus(enchants, kind.enchant_target());
            (spear_cause(attacker, direct, enchants), damage + bonus)
        };
        let blow = Blow { weapon, ..Blow::new(cause.kind.id(), direct.map_or("", MobKind::name)) };
        let owner = a.filter(|m| m.kind == MobKind::Wolf).and_then(|m| m.animal.as_ref()?.owner);
        let result = self.mobs[i].hurt_from_stab(damage, origin, attacker, cause, blow, &mut self.rng);
        if let StabHurt::Accepted { killed } = result {
            if let Some(player) = owner {
                self.mobs[i].credit(player);
            }
            self.hurt_by_mob(i, attacker, true);
            if killed {
                let m = &self.mobs[i];
                let pos = m.pos;
                // The loot table also checks the direct attacker's main
                // hand for #smelts_loot, before post-attack ignition.
                let cooked = m.burning || weapon.is_some_and(|w| w.active_enchants().has(Enchantment::FireAspect));
                self.drop_loot_with_fire(kind, pos, 0, cooked, owner.is_some());
                self.creeper_disc(kind, pos, attacker);
            }
        }
        result
    }

    fn push_stab_target(&mut self, i: usize, stab: MobStab) {
        for (strength, effect) in [(crate::knockback::DEFAULT_STRENGTH, false), (f64::from(stab.extra), true)] {
            if strength <= 0.0 {
                continue;
            }
            let push = Push::facing(strength, stab.yaw);
            if let Some(cube) = stab.cube {
                // Keep the angle at contact even if the cube moved before resolution.
                let moved = self.mobs[i].pos - cube.pos;
                let power = cube.power * if effect { stab.extra * 0.25 } else { 1.0 };
                self.mobs[i].sulfur_push(cube.eye + moved, cube.look, stab.origin + moved, power, (push.x, push.z));
                if !self.mobs[i].silent() {
                    self.sulfur_sound(crate::entity::sulfur_cube::Cue::Hit, cube.pos);
                }
            } else {
                self.mobs[i].knock_back(push, &mut self.rng);
            }
        }
    }

    /// Java 26.4.1 LivingEntity.stabAttack: hurt, both facing pushes,
    /// dismount, then the victim's and attacker's enchantments, in order.
    pub(crate) fn finish_mob_stab(&mut self, stab: MobStab, events: &mut Vec<EntityEvent>) -> bool {
        let Some(i) = self.mobs.iter().position(|m| m.uid == stab.target) else { return false };
        let source = self.mobs.iter().position(|m| m.uid == stab.attacker);
        let hurt = match stab.damage.filter(|_| self.mobs[i].alive()) {
            Some(damage) => self.deal_stab_damage(i, stab.attacker, source, stab.origin, damage, false),
            None => StabHurt::Refused,
        };
        if hurt == StabHurt::Vetoed {
            if let Some(used) = stab.pending
                && let Some(charge) = source.and_then(|a| self.mobs[a].spear_use.as_mut())
            {
                charge.stabbed.retain(|&entry| entry != (Stabbed::Mob(stab.target), used));
            }
            return false;
        }
        // LivingEntity.stabAttack also pushes a target the stab just killed.
        if stab.knockback && (stab.cube.is_none() || stab.pending.is_some()) {
            self.push_stab_target(i, stab);
            if stab.pending.is_some()
                && let Some(a) = source
            {
                for _ in 0..1 + usize::from(stab.extra > 0.0) {
                    self.mobs[a].vel = crate::knockback::slow_attacker(self.mobs[a].vel);
                }
            }
        }
        let dismount = stab.dismount
            && self.mobs[i].riding.is_some()
            && crate::datapack::game_tags::spear_dismounts(self.mobs[i].kind);
        if dismount {
            self.mobs[i].riding = None;
        }
        let accepted = matches!(hurt, StabHurt::Accepted { .. });
        let affected = accepted || stab.knockback || dismount;
        if let Some(a) = source {
            if accepted {
                let weapon = self.mobs[a].main_hand();
                let fire = self.mobs[a].weapon_fire_seconds();
                self.apply_stab_thorns(i, |entities, damage| {
                    let full = entities.mobs[a].full_hit();
                    let at = entities.mobs[i].pos;
                    let back = entities.deal_stab_damage(a, stab.target, Some(i), at, damage, true);
                    if full && matches!(back, StabHurt::Accepted { .. }) && !entities.mobs[a].silent() {
                        events.push(EntityEvent::Sound {
                            sound: crate::entity::MobSound::Event(crate::event_cues::Cue::ThornsHit),
                            pos: entities.mobs[a].pos,
                        });
                    }
                });
                if let Some(weapon) = weapon {
                    self.bane_slowness(i, weapon.active_enchants());
                }
                if fire > 0.0 {
                    self.mobs[i].ignite(fire);
                }
            }
            if affected && (!stab.knockback || stab.pending.is_some()) {
                self.mobs[a].attack_anim = 0.35;
            }
        }
        affected
    }

    /// v1.0 gap Track 2c: `hurtServer` on the other entities mob
    /// `attacker`'s stab damaged: a vehicle (`VehicleEntity.hurtServer`, ten
    /// times the damage, breaking past 40), a decoration
    /// (`Entities::mob_hurt_decor`) and an End crystal (any blow but the
    /// dragon's sets it off).
    fn stab_others(&mut self, attacker: u32, cause: Cause, hits: Vec<(Other, f32)>) {
        let source = crate::world::vibration::EventSource::mob(attacker);
        let mut decor = Vec::new();
        for (hit, damage) in hits {
            match hit {
                Other::Cart(id) => {
                    if let Some(at) = self.cart(id).map(|c| c.pos) {
                        self.sculk.post(at, crate::world::vibration::GameEvent::EntityDamage, source, None);
                    }
                    self.shoot_cart(id, damage, cause, None);
                }
                Other::Decor(k) => decor.push((k, damage)),
                Other::Crystal(id) => {
                    self.crystals.hit(id, crate::entity::crystal::Blow::Other);
                }
                Other::Dragon(hit) => {
                    self.strike_blow(hit, crate::entity::dragon::Blow::mob(damage));
                }
            }
        }
        // Highest index first, so a removal never moves one still to come.
        decor.sort_unstable_by_key(|&(k, _)| std::cmp::Reverse(k));
        decor.dedup_by_key(|hit| hit.0);
        for (k, damage) in decor {
            self.mob_hurt_decor(k, damage, source);
        }
    }
}

impl Mob {
    /// `ableToAttack`: an attack target and a kinetic weapon.
    fn piglin_spear_able(&self) -> bool {
        self.holds_spear().is_some()
    }

    /// Stops every running spear behaviour (the fight ended: `ableToAttack`
    /// fails without an attack target), with each behaviour's `stop`.
    pub(crate) fn stop_piglin_spear(&mut self) {
        let Some(mut s) = self.nether.as_ref().map(|n| n.spear) else { return };
        if !s.running.iter().any(|&r| r) {
            return;
        }
        self.piglin_spear_stop(&mut s);
        if let Some(n) = self.nether.as_mut() {
            n.spear = s;
        }
    }

    fn piglin_spear_stop(&mut self, s: &mut PiglinSpear) {
        if s.running[APPROACH] {
            s.running[APPROACH] = false;
            self.stop_navigation();
            s.status = Some(SpearStatus::Charging);
        }
        if s.running[ATTACK] {
            s.running[ATTACK] = false;
            self.stop_navigation();
            self.spear_use = None;
            s.charge_pos = None;
            s.engage = 0;
            s.status = Some(SpearStatus::Retreat);
        }
        if s.running[RETREAT] {
            s.running[RETREAT] = false;
            self.stop_navigation();
            self.spear_use = None;
            s.flee_time = 0;
            s.flee_pos = None;
            s.status = None;
        }
    }

    /// One brain tick of the piglin's spear behaviours toward a target with
    /// feet at `at` and eyes at `eye`: each behaviour that isn't running
    /// tries to start, in the activity's order, then each running one stops
    /// (`canStillUse`, the retreat's 100-tick timeout) or ticks. Returns the
    /// movement when a behaviour moved the piglin this tick.
    pub(crate) fn piglin_spear<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        at: DVec3,
        eye: DVec3,
        rng: &mut Rng,
    ) -> Option<(Option<DVec3>, f64)> {
        let mut s = self.nether.as_ref()?.spear;
        let able = self.piglin_spear_able();
        let dist2 = self.pos.distance_squared(at);
        let mount = if self.riding.is_some() { 2.0 } else { 0.0 };
        // `startEachNonRunningBehavior`.
        if !s.running[APPROACH] && s.status.is_none() && able && self.spear_use.is_none() {
            s.status = Some(SpearStatus::Approach);
            s.running[APPROACH] = true;
        }
        if !s.running[ATTACK] && s.status == Some(SpearStatus::Charging) && able && self.spear_use.is_none() {
            let kinetic = spear::kinetic(self.holds_spear()?);
            s.engage = kinetic.damage_use_duration() as i32;
            s.charge_pos = None;
            self.lower_spear();
            s.running[ATTACK] = true;
        }
        if !s.running[RETREAT] && s.status == Some(SpearStatus::Retreat) && able && self.spear_use.is_none() {
            let d = dist2.sqrt();
            if let Some(away) =
                self.land_pos_away(world, ctx, rng, (9.0 + mount - d).max(0.0), (11.0 + mount - d).max(1.0), 7, at)
            {
                s.flee_pos = Some(away);
                s.flee_time = 0;
                s.running[RETREAT] = true;
            }
        }
        // `tickEachRunningBehavior`.
        let mut wish = None;
        if s.running[APPROACH] {
            if !(able && dist2 > PIGLIN_APPROACH * PIGLIN_APPROACH) {
                s.running[APPROACH] = false;
                self.stop_navigation();
                s.status = Some(SpearStatus::Charging);
            } else {
                self.set_look_at(eye, HEAD_ROT_SPEED, MAX_HEAD_X_ROT);
                wish = Some(self.spear_move(world, at, 1.0));
            }
        }
        if s.running[ATTACK] {
            if !(s.engage > 0 && able) {
                s.running[ATTACK] = false;
                self.stop_navigation();
                self.spear_use = None;
                s.charge_pos = None;
                s.engage = 0;
                s.status = Some(SpearStatus::Retreat);
            } else {
                self.set_look_at(eye, HEAD_ROT_SPEED, MAX_HEAD_X_ROT);
                s.engage -= 1;
                if let Some(away) = s.charge_pos {
                    wish = Some(self.spear_move(world, away, 1.0));
                    if self.nav.is_done() {
                        s.charge_pos = None;
                    }
                } else {
                    wish = Some(self.spear_move(world, at, 1.0));
                    if dist2 < PIGLIN_IN_RANGE * PIGLIN_IN_RANGE || self.nav.is_done() {
                        let d = dist2.sqrt();
                        s.charge_pos = self.land_pos_away(world, ctx, rng, 6.0 + mount - d, 7.0 + mount - d, 7, at);
                    }
                }
            }
        }
        if s.running[RETREAT] {
            // `canStillUse` (fleeing time under 100, which comes before the
            // behaviour's own 100-tick timeout): the navigation it checks on
            // its first tick is the walk-target sink's path to the target,
            // which [`Mob::nether_attack`] keeps when no behaviour moves.
            if !(s.flee_time < PIGLIN_MAX_FLEEING && s.flee_pos.is_some() && !self.nav.is_done() && able) {
                s.running[RETREAT] = false;
                self.stop_navigation();
                self.spear_use = None;
                s.flee_time = 0;
                s.flee_pos = None;
                s.status = None;
            } else {
                self.set_look_at(eye, HEAD_ROT_SPEED, MAX_HEAD_X_ROT);
                s.flee_time += 1;
                if let Some(flee) = s.flee_pos {
                    wish = Some(self.spear_move(world, flee, 1.0));
                }
            }
        }
        if let Some(n) = self.nether.as_mut() {
            n.spear = s;
        }
        wish
    }
}

#[cfg(test)]
mod tests;
