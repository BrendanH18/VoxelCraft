//! v0.16 Track D player actions, shared by every input path through the
//! session's draw/release calls (`start_draw`, `tick_draw`, `release_draw`)
//! and its fixed tick (`tick_weapons`): charging and throwing a trident or
//! riding its Riptide spin, charging a spear (`KineticWeapon`), and the
//! spear's jab with Lunge (`PiercingWeapon`, through `attack`).

use super::events::Trigger;
use crate::entity::targets::Key;
use crate::inventory::HOTBAR_SLOTS;
use glam::DVec3;

use super::PlayerSession;
use super::ranged::{Ranged, Shot};
use crate::{
    entity::{Entities, PlayerId},
    inventory::Stack,
    item::Item,
    knockback::TICK_RATE,
    weapons::{self, Cue, spear, trident as tr},
    world::World,
};

#[derive(Default)]
pub(super) struct State {
    /// The hotbar slot whose trident or spear is in use, and ticks used.
    using: Option<(usize, u32)>,
    /// Riptide's auto spin attack.
    spin: Option<Spin>,
    /// `recentKineticEnemies`: living entity and tick of last contact.
    stabbed: Vec<(KineticTarget, u64)>,
    /// Interactions are not living targets. Use their UUID so removing a
    /// box and reusing its index never transfers this charge's cooldown.
    stabbed_boxes: rustc_hash::FxHashMap<crate::entity::holder::Uuid, u64>,
    /// Fixed ticks this session has run (`level.getGameTime()` stand-in).
    clock: u64,
    /// Feet at the previous weapon tick, for the spin's swept box.
    last_pos: Option<DVec3>,
    /// `lastKineticHitFeedbackTime`.
    last_feedback: Option<u64>,
    /// The single advancement fact for this tick, shared by mobs and players.
    spear_event: Option<usize>,
}

/// Stable within a charge, even when the entity lists change order.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum KineticTarget {
    Mob(u32),
    Player(PlayerId),
    Dragon,
    WildDragon(u32),
}

impl State {
    /// Java's `KineticWeapon.damageEntities` remembers even a target too
    /// slow for any effect. When there is an attack, defer remembering
    /// it until both the attack and the damage have passed the mod hooks.
    fn contact(
        &mut self,
        key: KineticTarget,
        kinetic: spear::Kinetic,
        used: u32,
        along: f64,
        target_along: f64,
    ) -> Option<spear::Contact> {
        if self.stabbed.iter().any(|&(u, at)| u == key && self.clock - at < u64::from(kinetic.contact_cooldown)) {
            return None;
        }
        let contact = kinetic.contact(used, along, target_along, 1.0, true);
        if contact.is_none() {
            self.remember_stabbed(key);
        }
        contact
    }

    fn remember_stabbed(&mut self, key: KineticTarget) {
        if let Some((_, at)) = self.stabbed.iter_mut().find(|(u, _)| *u == key) {
            *at = self.clock;
        } else {
            self.stabbed.push((key, self.clock));
        }
    }
}

#[derive(Clone, Copy)]
struct Spin {
    ticks: u32,
    stack: Stack,
}

/// Which v0.16 weapon a held item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    Trident,
    Spear,
}

fn held_weapon(item: Option<Item>) -> Option<Held> {
    match item {
        Some(weapons::TRIDENT) => Some(Held::Trident),
        Some(i) if weapons::is_spear(i) => Some(Held::Spear),
        _ => None,
    }
}

pub(super) fn spear_bonus(held: Option<Stack>) -> f32 {
    held.map_or(0., |s| crate::enchant::damage_bonus(s.active_enchants(), crate::enchant::Creature::Other))
}

impl PlayerSession {
    /// `Entity.isInWaterOrRain`: touching water, or rain falling at the feet
    /// or the top of the box.
    pub fn in_water_or_rain(&self, world: &World) -> bool {
        let p = &self.player;
        let top = p.pos + DVec3::Y * p.collision_shape().height;
        p.in_water || world.rains_on(p.pos.floor().as_ivec3()) || world.rains_on(top.floor().as_ivec3())
    }

    /// Whether `use` on `slot` would start charging a trident or spear
    /// (`TridentItem.use`, `Item.use` with a kinetic weapon): a trident
    /// one use from breaking fails, and so does Riptide away from water and rain.
    pub(super) fn can_charge_weapon(&self, slot: usize, world: &World) -> bool {
        let Some(stack) = self.inventory.get(slot) else { return false };
        match held_weapon(Some(stack.item)) {
            Some(Held::Trident) => {
                let max = stack.durability().unwrap_or(u16::MAX);
                let next_breaks = stack.damage.saturating_add(1) >= max;
                let riptide = tr::riptide_strength(stack.active_enchants()) > 0.0;
                !next_breaks && (!riptide || self.in_water_or_rain(world))
            }
            Some(Held::Spear) => true,
            None => false,
        }
    }

    /// Starts charging the weapon in `slot`; the spear plays its use sound.
    pub(super) fn start_weapon_charge(&mut self, slot: usize) -> Shot {
        let item = self.inventory.get(slot).map_or(Item::default(), |s| s.item);
        self.weapons.using = Some((slot, 0));
        self.weapons.stabbed.clear();
        self.weapons.stabbed_boxes.clear();
        let cue = weapons::is_spear(item).then(|| Cue::spear(item, true, false));
        self.shot(Ranged::Charging { from: self.player.pos, cue }, None)
    }

    /// Whether a trident or spear is being charged.
    pub fn charging_weapon(&self) -> bool {
        self.weapons.using.is_some()
    }

    /// Whether the charge is a spear's (which neither slows nor stops a sprint:
    /// `UseEffects(true, false, 1.0)`).
    pub fn charging_spear(&self) -> bool {
        self.weapons.using.is_some_and(|(slot, _)| self.inventory.get(slot).is_some_and(|s| weapons::is_spear(s.item)))
    }

    /// Ticks the current trident or spear has been charged.
    pub fn weapon_charge_ticks(&self) -> Option<u32> {
        self.weapons.using.map(|(_, t)| t)
    }
    pub(super) fn weapon_use(&self) -> Option<(usize, u32)> {
        self.weapons.using
    }

    /// v1.14 Track 7: `LivingEntity.getTicksSinceLastKineticHitFeedback`,
    /// for the jolt of a charged spear that hit (`SpearAnimations`); `None`
    /// before the first hit.
    pub fn ticks_since_kinetic_hit(&self) -> Option<u32> {
        let last = self.weapons.last_feedback?;
        Some(self.weapons.clock.saturating_sub(last).min(u64::from(u32::MAX)) as u32)
    }

    pub(super) fn cancel_weapon_charge(&mut self) {
        self.weapons.using = None;
    }

    /// One fixed tick of holding use with a trident or spear. A spear's
    /// charge stabs what it runs into (`KineticWeapon.damageEntities`).
    pub(super) fn tick_weapon_charge(
        &mut self,
        slot: usize,
        using: bool,
        world: &World,
        entities: &mut Entities,
    ) -> (Option<Shot>, Option<super::combat::ChargeReach>) {
        let Some((charged, ticks)) = self.weapons.using else { return (None, None) };
        let Some(stack) =
            self.inventory.get(slot).filter(|s| using && charged == slot && held_weapon(Some(s.item)).is_some())
        else {
            self.weapons.using = None;
            return (None, None);
        };
        let result = if let Some(tier) = weapons::spear_tier(stack.item) {
            self.kinetic_tick(slot, stack, tier, ticks, world, entities)
        } else {
            (None, None)
        };
        if let Some((s, t)) = &mut self.weapons.using
            && *s == slot
        {
            *t = t.saturating_add(1);
        }
        result
    }

    /// `KineticWeapon.damageEntities` for one tick of a player's charge.
    fn kinetic_tick(
        &mut self,
        slot: usize,
        stack: Stack,
        tier: crate::item::Tier,
        used: u32,
        world: &World,
        entities: &mut Entities,
    ) -> (Option<Shot>, Option<super::combat::ChargeReach>) {
        let kinetic = spear::kinetic(tier);
        if used < kinetic.delay_ticks {
            return (None, None);
        }
        self.weapons.spear_event = None;
        let look = self.player.forward().as_dvec3();
        let own_motion = self.motion(entities);
        let along = look.dot(own_motion);
        let eye = self.player.eye();
        let range = spear::player_range(self.mode.is_creative());
        let block = self.spear_block_distance(world, eye, look, range.reach(along / TICK_RATE));
        let mut targets = entities.spear_targets(world, eye, look, range, along / TICK_RATE, block, None);
        let mounts = entities.spear_mounts(&mut targets, self.player.vehicle);
        let mut affected = 0u8;
        let mut broken = None;
        let mut sprint_cancelled = false;
        let yaw = crate::knockback::java_yaw_degrees(self.player.yaw);
        // v1.1 Track 3: the same segment `spear_targets` tests, via
        // `spear::segment`, for the players along it.
        let mut reach =
            spear::segment(eye, look, range, along / TICK_RATE, block).map(|(from, span)| super::combat::ChargeReach {
                from,
                span,
                margin: range.margin,
                look,
                along,
                used,
                item: stack.item,
                slot,
                broken: false,
                origin: self.player.pos,
                yaw,
            });
        for i in targets {
            let Some(m) = entities.mobs.get(i) else { continue };
            let target = KineticTarget::Mob(m.uid);
            let target_along = look.dot(mounts.mob_motion(m));
            let Some(contact) = self.weapons.contact(target, kinetic, used, along, target_along) else { continue };
            // v1.13 Track 5: a mod can spare it from this contact.
            if self.attack_refused(entities, super::mod_events::Struck::Entity(Key::Mob(i)), slot) {
                continue;
            }
            let held = self.inventory.get(slot);
            let stab = crate::entity::weapon_hits::Stab {
                held,
                damage: contact.damage.then_some(contact.amount),
                knockback: contact.knockback,
                dismount: contact.dismount,
                origin: self.player.pos,
                yaw,
                strength: 1.0,
                owner: self.id,
            };
            let extra = self.melee_knockback(held, false);
            let Some(out) = self.stab_mob(entities, i, stab, extra) else { continue };
            self.weapons.remember_stabbed(target);
            if out.affected {
                affected = affected.saturating_add(1);
                sprint_cancelled |= out.knocked;
                broken = self.after_stab(slot, out.knocked, extra).or(broken);
            }
        }
        // KineticWeapon.damageEntities resolves a part to the living
        // parent before checking contact, speed or calling stabAttack.
        // EnderDragon.hurtServer treats a hit on the parent as a body hit.
        use crate::entity::dragon::{Hit, Part};
        // A veto allows a retry next tick, never a second attempt on an
        // overlapping part of the same dragon in this tick.
        let mut checked = rustc_hash::FxHashSet::default();
        for hit in entities.spear_dragon_parts(world, eye, look, range, along / TICK_RATE, block) {
            let (target, body) = match hit {
                Hit::Dragon(_) => (KineticTarget::Dragon, Hit::Dragon(Part::Body)),
                Hit::Wild(id, _) => (KineticTarget::WildDragon(id), Hit::Wild(id, Part::Body)),
                Hit::Crystal(_) => continue,
            };
            if !checked.insert(target) {
                continue;
            }
            let Some((key, dragon)) = entities.dragon_parent(hit) else { continue };
            let health = dragon.health;
            let speed = look.dot(dragon.pos - dragon.previous_pos) * TICK_RATE;
            let Some(contact) = self.weapons.contact(target, kinetic, used, along, speed) else { continue };
            if self.attack_refused(entities, super::mod_events::Struck::Entity(key), slot) {
                continue;
            }
            let held = self.inventory.get(slot);
            let hurt = if contact.damage {
                let blow = crate::entity::dragon::Blow::stab(contact.amount + spear_bonus(held), held);
                let Some(hurt) = entities.try_strike_as(body, blow, self.id, self.mode.is_creative()) else {
                    continue;
                };
                // Unlike a jab at a part, a charge targets the living parent.
                if let Some((_, dragon)) = entities.dragon_parent(body) {
                    self.record_damage_dealt(health - dragon.health, 0.0, 0.0);
                }
                hurt
            } else {
                false
            };
            self.weapons.remember_stabbed(target);
            if hurt || contact.knockback {
                affected = affected.saturating_add(1);
                sprint_cancelled |= contact.knockback;
                let extra = self.melee_knockback(held, false);
                broken = self.after_stab(slot, contact.knockback, extra).or(broken);
            }
        }
        if let Some(reach) = reach {
            let boxes = self.stab_interactions(
                world,
                entities,
                slot,
                (reach.from, reach.span),
                reach.margin,
                Some((kinetic, used, along)),
            );
            affected = affected.saturating_add(boxes);
            sprint_cancelled |= boxes > 0;
        }
        if affected == 0 {
            return (None, reach);
        }
        self.finish_charge_contacts(true);
        if let Some(reach) = &mut reach {
            reach.broken = broken.is_some();
        }
        let shot = Shot {
            player: self.id,
            ranged: Ranged::WeaponCue { from: self.player.pos, cue: self.kinetic_feedback(stack.item) },
            tool_broken: broken,
            sprint_cancelled,
        };
        (Some(shot), reach)
    }

    /// `LivingEntity.onKineticHit` starts with no previous hit, then
    /// suppresses repeats through the next ten ticks, across all targets.
    fn kinetic_feedback(&mut self, item: Item) -> Option<Cue> {
        if self.ticks_since_kinetic_hit().is_some_and(|ticks| ticks <= 10) {
            return None;
        }
        self.weapons.last_feedback = Some(self.weapons.clock);
        Some(Cue::spear(item, false, true))
    }

    /// The same ray and cooldown as a jab or charged stab on a mob.
    /// Interaction.skipAttackInteraction records even a silent attack.
    /// A responding box counts as affected only when the stab pushes it.
    /// It stores the impulse in Motion but never ticks physics or wears
    /// down the player's spear (Player.itemAttackInteraction).
    pub(super) fn stab_interactions(
        &mut self,
        world: &World,
        entities: &mut Entities,
        slot: usize,
        (from, span): (DVec3, DVec3),
        margin: f64,
        charge: Option<(spear::Kinetic, u32, f64)>,
    ) -> u8 {
        let clock = self.weapons.clock;
        if let Some((kinetic, ..)) = charge {
            self.weapons.stabbed_boxes.retain(|_, at| clock - *at < u64::from(kinetic.contact_cooldown));
        }
        let mut affected = 0u8;
        for i in 0..entities.displays.len() {
            let entity = &entities.displays[i];
            if !entity.spear_target() {
                continue;
            }
            let (min, max) = entity.placement().aabb;
            if !spear::stab_hits(world, from, span, min, max, margin) {
                continue;
            }
            let uuid = entity.uuid;
            let pushes = if let Some((kinetic, used, along)) = charge {
                if self.weapons.stabbed_boxes.contains_key(&uuid) {
                    continue;
                }
                let Some(contact) = kinetic.contact(used, along, 0., 1., true) else {
                    self.weapons.stabbed_boxes.insert(uuid, clock);
                    continue;
                };
                contact.knockback
            } else {
                true
            };
            let key = Key::Display(i);
            if self.attack_refused(entities, super::mod_events::Struck::Entity(key), slot) {
                continue;
            }
            if charge.is_some() {
                self.weapons.stabbed_boxes.insert(uuid, clock);
            }
            let stack = self.inventory.get(slot);
            if !self.touch_interaction(world, entities, i, stack, true) || !pushes {
                continue;
            }
            let extra = self.melee_knockback(stack, false);
            let (sin, cos) = self.player.yaw.sin_cos();
            let mut motion = entities.target_velocity(key).unwrap_or_default();
            for force in [crate::knockback::DEFAULT_STRENGTH, f64::from(extra)] {
                if force > 0. {
                    motion += DVec3::new(f64::from(cos) * force, 0.1, f64::from(sin) * force);
                    self.slow_after_knockback();
                }
            }
            entities.set_target_velocity(key, motion);
            if self.mode.is_survival() {
                self.vitals.hunger.exhaust(crate::simulation::survival::EXHAUST_ATTACK);
            }
            affected = affected.saturating_add(1);
        }
        affected
    }

    /// v1.1 Track 3: `KineticWeapon.damageEntities` on another player,
    /// `target`, in `reach` and moving at `motion` blocks a second: `None`
    /// when this charge stabbed it within the contact cooldown
    /// (`wasRecentlyStabbed`) or when no condition holds for its speed
    /// along the look. For a stab, call [`Self::accept_charge_contact`]
    /// unless a mod vetoes it.
    pub fn charge_contact(
        &mut self,
        reach: &super::combat::ChargeReach,
        target: PlayerId,
        motion: DVec3,
    ) -> Option<super::combat::PlayerStab> {
        let kinetic = spear::kinetic(weapons::spear_tier(reach.item)?);
        let contact = self.weapons.contact(
            KineticTarget::Player(target),
            kinetic,
            reach.used,
            reach.along,
            reach.look.dot(motion),
        )?;
        Some(self.player_stab(
            reach.slot,
            contact.damage.then_some(contact.amount),
            1.0,
            contact.knockback,
            contact.dismount,
        ))
    }

    /// `Player.stabAttack` reads the slot again for each target. In
    /// particular, no enchantment survives a break on an earlier target.
    pub fn jab_contact(&self, reach: &super::combat::JabReach) -> super::combat::PlayerStab {
        self.player_stab(reach.slot, Some(reach.damage), reach.strength, true, false)
    }

    fn player_stab(
        &self,
        slot: usize,
        damage: Option<f32>,
        strength: f32,
        knockback: bool,
        dismount: bool,
    ) -> super::combat::PlayerStab {
        let held = self.inventory.get(slot);
        let pushes = if knockback {
            [crate::knockback::DEFAULT_STRENGTH as f32, self.melee_knockback(held, false)]
        } else {
            [0.0; 2]
        };
        super::combat::PlayerStab {
            damage: damage.map(|base| base + spear_bonus(held) * strength),
            pushes,
            dismount,
            fire: crate::mining::weapon_extras(held).1,
        }
    }

    /// `rememberStabbedEntity` for an allowed player contact, even if a
    /// shield or the hurt cooldown stopped its damage.
    pub fn accept_charge_contact(&mut self, target: PlayerId) {
        self.weapons.remember_stabbed(KineticTarget::Player(target));
    }

    /// `KineticWeapon.damageEntities` fires one advancement trigger if any
    /// target was affected. The session handles mobs before LAN knows which
    /// players were spared, so finish that same fact with the final count.
    pub fn finish_charge_contacts(&mut self, affected: bool) {
        use super::events::{Fact, PlayerEvent};
        if !affected && self.weapons.spear_event.is_none() {
            return;
        }
        // Dragon parts resolve to living parents. Display boxes have a
        // separate cooldown and never contribute to the count.
        let count = self.weapons.stabbed.len() as u32;
        if let Some(PlayerEvent::Trigger(fact)) = self.weapons.spear_event.and_then(|i| self.events.get_mut(i))
            && fact.trigger == Trigger::SpearMobs
        {
            fact.count = count;
        } else if affected {
            self.weapons.spear_event = Some(self.events.len());
            self.record(Fact { count, ..Trigger::SpearMobs.fact() });
        }
    }

    /// The fixed push always runs on a jab, including a blocked one.
    pub fn jab_landed(&mut self, reach: &super::combat::JabReach, pushes: [f32; 2]) -> Option<Item> {
        self.after_stab(reach.slot, true, pushes[1])
    }

    /// v1.1 Track 3: a charge contact with another player hurt, knocked
    /// back or dismounted it: the wear, exhaustion and slowing of every
    /// landed stab, and `onKineticHit`'s hit cue at most every 10 ticks.
    pub fn charge_landed(
        &mut self,
        reach: &super::combat::ChargeReach,
        pushes: [f32; 2],
    ) -> (Option<Cue>, Option<Item>) {
        let broken = self.after_stab(reach.slot, pushes[0] > 0.0, pushes[1]);
        (self.kinetic_feedback(reach.item), broken)
    }

    /// `Player.stabAttack` slows for each positive facing push but applies
    /// exhaustion and `itemAttackInteraction` only once per affected target.
    pub(super) fn after_stab(&mut self, slot: usize, knocked: bool, extra: f32) -> Option<Item> {
        if knocked {
            self.slow_after_knockback();
            if extra > 0.0 {
                self.slow_after_knockback();
            }
        }
        let held = self.inventory.get(slot);
        self.count_hit(held);
        if self.mode.is_survival() {
            self.vitals.hunger.exhaust(crate::simulation::survival::EXHAUST_ATTACK);
            let stack = held?;
            if self.inventory.wear(slot, stack.attack_wear()) {
                self.weapons.using = None;
                return Some(stack.item);
            }
        }
        None
    }

    /// The player's known motion in blocks per second. A player follows
    /// the direct vehicle (`ServerPlayer.getKnownSpeed`).
    pub fn motion(&self, entities: &Entities) -> DVec3 {
        match self.player.vehicle {
            Some(id) => entities
                .mount(id)
                .map(|m| m.vel)
                .or_else(|| entities.cart(id).map(|c| c.vel * TICK_RATE))
                .unwrap_or(self.player.vel),
            None => self.player.vel,
        }
    }

    /// How far along `look` from `eye` the first block collision box is,
    /// within `max` (`ClipContext.Block.COLLIDER`).
    pub(super) fn spear_block_distance(&self, world: &World, eye: DVec3, look: DVec3, max: f64) -> Option<f64> {
        spear::block_distance(world, eye, look, max)
    }

    /// Releasing use with a trident (`TridentItem.releaseUsing`): after at
    /// least 10 ticks it is thrown, or with Riptide in water or rain the
    /// player launches into a spin. Letting go of a spear just lowers it.
    pub(super) fn release_weapon(&mut self, slot: usize, world: &World, entities: &mut Entities) -> Option<Shot> {
        let (charged, ticks) = self.weapons.using.take()?;
        let stack = self.inventory.get(slot)?;
        if charged != slot || stack.item != weapons::TRIDENT || ticks < tr::THROW_THRESHOLD {
            return None;
        }
        let enchants = stack.active_enchants();
        let strength = tr::riptide_strength(enchants);
        let riding = self.player.vehicle.is_some();
        if strength > 0.0 && !(self.in_water_or_rain(world) && !riding) {
            return None;
        }
        let max = stack.durability().unwrap_or(u16::MAX);
        if stack.damage.saturating_add(1) >= max {
            return None;
        }
        self.tell_item_used(Some(stack), false, None, true);
        let survival = self.mode.is_survival();
        // `hurtWithoutBreaking(1)`: Unbreaking may spare it; it never breaks here.
        if survival
            && let Some(s) = &mut self.inventory.slots[slot]
            && crate::enchant::wears(s.enchants, false, crate::enchant::roll())
        {
            s.damage = (s.damage + 1).min(max - 1);
        }
        let stack = self.inventory.get(slot)?;
        self.record(super::events::PlayerEvent::Used(stack.item));
        let eye = self.player.eye();
        if strength == 0.0 {
            let creative = self.mode.is_creative();
            if !creative {
                self.inventory.slots[slot] = None;
            }
            let (y_rot, x_rot) = self.java_rotation();
            let carry = self.motion(entities) / TICK_RATE;
            let throw = crate::entity::trident::Throw {
                owner: self.id,
                eye,
                y_rot,
                x_rot,
                carry,
                on_ground: self.player.on_ground,
                creative,
            };
            entities.throw_trident(Stack { count: 1, ..stack }, throw);
            return Some(self.shot(Ranged::WeaponCue { from: eye, cue: Some(Cue::TridentThrow) }, None));
        }
        // Riptide: a push along the view, a 20-tick spin attack, and a lift off the ground.
        let level = enchants.level(crate::enchant::Enchantment::Riptide);
        let (y_rot, x_rot) = self.java_rotation();
        let push = tr::rotation_vector(y_rot, x_rot).normalize_or_zero() * f64::from(strength);
        self.player.vel += push * TICK_RATE;
        self.weapons.spin = Some(Spin { ticks: tr::SPIN_TICKS, stack });
        // v1.0 round 2 R1: `isAutoSpinAttack` gives the `SPIN_ATTACK` pose.
        self.player.spin_attack = true;
        self.weapons.last_pos = Some(self.player.pos);
        if self.player.on_ground {
            let lifted = self.player.pos + DVec3::Y * tr::RIPTIDE_LIFT;
            if !crate::physics::overlaps_solid(world, lifted, self.player.collision_shape()) {
                self.player.pos = lifted;
                self.player.on_ground = false;
            }
        }
        Some(self.shot(Ranged::WeaponCue { from: eye, cue: Some(Cue::riptide(level)) }, None))
    }

    /// Java's `(yRot, xRot)` in degrees for this player's view.
    fn java_rotation(&self) -> (f32, f32) {
        (crate::knockback::java_yaw_degrees(self.player.yaw), -self.player.pitch.to_degrees())
    }

    /// Whether Riptide's spin attack is running (`isAutoSpinAttack`).
    pub fn spinning(&self) -> bool {
        self.weapons.spin.is_some()
    }

    /// Once per fixed tick for every player: the session clock and Riptide's
    /// spin attack (`LivingEntity.checkAutoSpinAttack`), which strikes the
    /// first mob its swept box touches with 8 damage and bounces back, or
    /// stops on a wall.
    pub fn tick_weapons(&mut self, entities: &mut Entities) -> Option<Shot> {
        let shot = self.tick_spin(entities);
        // v1.0 round 2 R1: the pose follows `isAutoSpinAttack`.
        self.player.spin_attack = self.weapons.spin.is_some();
        shot
    }

    fn tick_spin(&mut self, entities: &mut Entities) -> Option<Shot> {
        self.weapons.clock = self.weapons.clock.wrapping_add(1);
        let from = self.weapons.last_pos.replace(self.player.pos);
        let mut spin = self.weapons.spin?;
        if self.vitals.is_dead() {
            self.weapons.spin = None;
            return None;
        }
        spin.ticks = spin.ticks.saturating_sub(1);
        let shape = self.player.collision_shape();
        let (a0, a1) = shape.aabb(from.unwrap_or(self.player.pos));
        let (b0, b1) = shape.aabb(self.player.pos);
        let (min, max) = (a0.min(b0), a1.max(b1));
        let hit = entities.mobs.iter().position(|m| {
            let (m0, m1) = m.aabb();
            m.alive() && m0.cmplt(max).all() && m1.cmpgt(min).all()
        });
        let mut shot = None;
        // v1.13 Track 5: a mob a mod spares is spun past.
        let trident = (0..HOTBAR_SLOTS).find(|&s| self.inventory.get(s) == Some(spin.stack)).unwrap_or(0);
        let hit =
            hit.filter(|&i| !self.attack_refused(entities, super::mod_events::Struck::Entity(Key::Mob(i)), trident));
        if let Some(i) = hit {
            let strength = self.attack_strength_for_spin();
            let held = Some(spin.stack);
            let hit = crate::entity::PlayerMelee {
                held,
                // `autoSpinAttackDmg` replaces the attack-damage attribute.
                bonus: tr::SPIN_DAMAGE - crate::mining::attack_damage(Some(weapons::TRIDENT)),
                strength,
                critical: false,
                sprint_knockback: false,
                origin: self.player.pos,
                yaw: crate::knockback::java_yaw_degrees(self.player.yaw),
                sweep: false,
                owner: self.id,
                smash: 0.0,
                armor_effectiveness: 0.0,
                pitch: -self.player.pitch.to_degrees(),
                sweep_ratio: None,
            };
            let at = entities.mobs[i].pos + DVec3::Y * 0.5;
            let extra = self.melee_knockback(held, false);
            let (_, landed) = entities.player_melee_as(i, hit, self.mode.is_creative(), extra);
            let sprint_cancelled = landed && extra > 0.0;
            if sprint_cancelled {
                self.slow_after_knockback();
            }
            self.reset_attack_strength();
            spin.ticks = 0;
            self.player.vel *= -0.2;
            shot = Some(Shot {
                player: self.id,
                ranged: Ranged::WeaponCue { from: at, cue: Some(Cue::TridentHit) },
                tool_broken: None,
                sprint_cancelled,
            });
        } else if self.player.horizontal_collision() {
            spin.ticks = 0;
        }
        self.weapons.spin = (spin.ticks > 0).then_some(spin);
        shot
    }

    fn attack_strength_for_spin(&self) -> f32 {
        // `Player.attack` scales by the charge of whatever is in the main hand.
        let slot = (0..crate::inventory::HOTBAR_SLOTS)
            .find(|&s| self.inventory.get(s).is_some_and(|s| s.item == weapons::TRIDENT))
            .unwrap_or(0);
        self.attack_strength(slot, 0.5)
    }

    /// `PiercingWeapon.attack` runs `postPiercingAttack` once after all
    /// contacts, even on a miss, then resets the attack strength.
    pub fn finish_jab(&mut self, slot: usize, broken: &mut Option<Item>) -> Option<u8> {
        let level = self.lunge(slot, broken);
        self.reset_attack_strength();
        level
    }

    fn lunge(&mut self, slot: usize, broken: &mut Option<Item>) -> Option<u8> {
        let stack = self.inventory.get(slot)?;
        let level = stack.active_enchants().level(crate::enchant::Enchantment::Lunge);
        if level == 0 {
            return None;
        }
        let food = self.vitals.hunger.food as u32;
        let creative = self.mode.is_creative();
        let p = &self.player;
        if !spear::lunge_allowed(p.vehicle.is_some(), p.fall_flying, p.in_water, food, creative) {
            return None;
        }
        // lunge.json's all_of continues through exhaustion, impulse and
        // sound even when its own change_item_damage breaks the weapon.
        if self.mode.is_survival() {
            if self.inventory.wear(slot, 1) {
                *broken = Some(stack.item);
            }
            self.vitals.hunger.exhaust(spear::lunge_exhaustion(level));
        }
        self.player.vel += spear::lunge_impulse(level, self.player.forward().as_dvec3()) * TICK_RATE;
        self.vitals.impulse_grace = self.vitals.impulse_grace.max(10);
        Some(level)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::{DVec3, IVec3};

    use crate::{
        enchant::Enchantment,
        entity::{Entities, MobKind, PlayerId},
        inventory::Stack,
        item::Tier,
        rules::GameMode,
        session::{PlayerSession, combat::Outcome, ranged::Ranged},
        simulation::survival::Env,
        weapons::{self, Cue},
        world::{World, block::Block, chunk::ChunkData, terrain::Generator},
    };

    const P: IVec3 = IVec3::new(8, 140, 8);

    fn world() -> World {
        let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        for x in 0..32 {
            for z in 0..32 {
                w.set_block(IVec3::new(x, P.y - 1, z), Block::STONE);
            }
        }
        w
    }

    fn session(held: Stack) -> PlayerSession {
        let mut s = PlayerSession::new(PlayerId::HOST, P.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
        s.mode = GameMode::Survival;
        s.player.yaw = 0.0;
        s.player.pitch = 0.0;
        s.inventory.slots[0] = Some(held);
        s
    }

    fn charge(s: &mut PlayerSession, ticks: u32) {
        for _ in 0..ticks {
            s.tick_attack_strength(0);
        }
    }

    #[test]
    fn a_falling_mace_smashes_bounces_and_resets_the_fall() {
        let w = world();
        let mut e = Entities::new(5);
        let mut s = session(Stack::new(weapons::MACE, 1));
        e.spawn(MobKind::Zombie, s.player.pos + DVec3::new(2.0, 0.0, 0.0));
        e.spawn(MobKind::Zombie, s.player.pos + DVec3::new(2.0, 0.0, 2.5));
        e.mobs[0].equipment = Default::default();
        charge(&mut s, 40);
        let y = s.player.pos.y;
        s.player.on_ground = false;
        s.vitals.tick(0.05, &Env { y: y + 10.0, ..Default::default() }, false);
        s.vitals.tick(0.05, &Env { y, ..Default::default() }, false);
        assert!((s.vitals.fall_distance(y) - 10.0).abs() < 1e-6);
        let out = s.attack(0, &w, &mut e, false).unwrap();
        let Outcome::Hit { smash: Some(smash), critical, killed, .. } = out else { panic!("{out:?}") };
        assert!(critical);
        assert_eq!(smash.cue, Cue::SmashAir, "the zombie stood in the air");
        assert!(killed.is_some(), "(6 + 24) x 1.5 kills a zombie");
        assert!((s.player.vel.y - 0.2).abs() < 1e-3, "bounced at 0.01 blocks a tick");
        assert_eq!(s.vitals.fall_distance(y), 0.0);
        assert!(e.mobs[1].vel.y > 10.0, "the neighbour is thrown up");
        assert_eq!(s.inventory.get(0).unwrap().damage, 1);
    }

    #[test]
    fn wind_burst_launches_the_attacker_after_a_smash() {
        let w = world();
        let mut e = Entities::new(5);
        let mut mace = Stack::new(weapons::MACE, 1);
        mace.enchants = mace.enchants.with(Enchantment::WindBurst, 1);
        let mut s = session(mace);
        e.spawn(MobKind::IronGolem, s.player.pos + DVec3::new(2.0, 0.0, 0.0));
        charge(&mut s, 40);
        let y = s.player.pos.y;
        s.player.on_ground = false;
        s.vitals.tick(0.05, &Env { y: y + 3.0, ..Default::default() }, false);
        s.vitals.tick(0.05, &Env { y, ..Default::default() }, false);
        let out = s.attack(0, &w, &mut e, false).unwrap();
        let Outcome::Hit { smash: Some(smash), .. } = out else { panic!("{out:?}") };
        assert!(smash.wind_burst.is_some());
        // 0.01 + 1.2 blocks a tick upward.
        assert!(s.player.vel.y > 20.0, "{}", s.player.vel.y);
        assert_eq!(s.vitals.impulse_impact_y(), Some(y));
    }

    /// v1.0 round 2 R1: a mace hit on another player (LAN PvP) has the
    /// smash's aftermath too: the bounce, the impulse and the knockback of
    /// the mobs around the struck player, whom the area knockback skips.
    #[test]
    fn a_smash_on_a_player_bounces_and_pushes_the_mobs_around_them() {
        use crate::session::combat::MaceTarget;
        let w = world();
        let mut e = Entities::new(5);
        let mut s = session(Stack::new(weapons::MACE, 1));
        let target = s.player.pos + DVec3::new(2.0, 0.0, 0.0);
        e.spawn(MobKind::Zombie, target + DVec3::new(0.0, 0.0, 2.5));
        let y = s.player.pos.y;
        let smash = s
            .mace_aftermath(MaceTarget::Player(PlayerId(7)), target, true, 6.0, Default::default(), &w, &mut e)
            .expect("a 6-block fall smashes");
        assert_eq!(smash.knockback, Some((target, true)), "heavy past 5 blocks");
        assert_eq!(smash.target_player, Some(PlayerId(7)));
        assert!((s.player.vel.y - 0.2).abs() < 1e-3, "bounced");
        assert_eq!(s.vitals.impulse_impact_y(), Some(y));
        assert!(e.mobs[0].vel.y > 10.0, "the zombie beside the player is thrown up");
        assert!(
            s.mace_aftermath(MaceTarget::Player(PlayerId(7)), target, true, 1.0, Default::default(), &w, &mut e)
                .is_none(),
            "no smash below 1.5 blocks"
        );
    }

    #[test]
    fn display_entities_a_spear_registers_each_box_once_per_contact_without_wear() {
        use crate::entity::{display::Kind, targets::Key};
        use crate::session::events::{PlayerEvent, Trigger};
        let mut w = world();
        let mut e = Entities::new(2);
        let spear = Stack::new(weapons::spear(Tier::Wood), 1);
        let mut s = session(spear);
        s.profile_uuid = crate::waypoints::player_uuid("Ada");
        for (distance, data) in [
            (2.5, "{response:true}"),
            (3.5, "{}"),
            (3.0, "{Invulnerable:true}"),
            (3.0, "{invulnerable_time:10}"),
            (0.5, "{}"),
            (6.0, "{}"),
        ] {
            let crate::nbt::Tag::Compound(c) = crate::nbt::parse(data).unwrap() else { panic!() };
            e.spawn_display(Kind::Interaction, s.player.pos + DVec3::new(distance, 1., 0.));
            e.displays.last_mut().unwrap().apply(&c, None, true);
        }
        charge(&mut s, 40);
        w.maps.game_ticks = 10;
        let hit = s.attack(0, &w, &mut e, false).unwrap();
        assert!(matches!(hit, Outcome::Jab { hits: 1, hit: Some(_), .. }), "{hit:?}");
        let time = |e: &Entities, i: usize| e.displays[i].interaction().unwrap().attack.map(|a| a.timestamp);
        assert_eq!((time(&e, 0), time(&e, 1)), (Some(10), Some(10)));
        assert!((2..6).all(|i| time(&e, i).is_none()));
        assert!(e.target_velocity(Key::Display(0)).unwrap().x > 0.);
        assert_eq!(e.target_velocity(Key::Display(1)), Some(DVec3::ZERO));
        let blows: Vec<_> = s
            .events
            .iter()
            .filter_map(|event| match event {
                PlayerEvent::Trigger(f) if f.trigger == Trigger::PlayerHurtEntity => f.blow,
                _ => None,
            })
            .collect();
        assert_eq!(blows.len(), 2);
        assert!(blows.iter().all(|b| b.damage == "generic" && b.dealt == 1. && !b.blocked));

        let k = weapons::spear::kinetic(Tier::Wood);
        s.start_weapon_charge(0);
        for (clock, last, pushed) in [(20, 20, true), (29, 20, false), (30, 30, true)] {
            w.maps.game_ticks = clock;
            s.weapons.clock = clock;
            s.player.vel = DVec3::X * 8.;
            let (shot, _) = s.kinetic_tick(0, spear, Tier::Wood, k.delay_ticks, &w, &mut e);
            assert_eq!(shot.map(|shot| shot.sprint_cancelled), pushed.then_some(true));
            assert_eq!((time(&e, 0), time(&e, 1)), (Some(last), Some(last)));
            assert!((2..6).all(|i| time(&e, i).is_none()));
            assert_eq!(s.inventory.get(0), Some(spear));
        }
        w.set_block(IVec3::new(10, 141, 8), Block::STONE);
        s.release_draw(0, &w, &mut e);
        charge(&mut s, 40);
        w.maps.game_ticks = 100;
        s.attack(0, &w, &mut e, false).unwrap();
        assert_eq!((time(&e, 0), time(&e, 1)), (Some(30), Some(30)));
    }

    /// v1.0 round 2 R1: a jab reports its reach and stab, so the game can
    /// stab the players along it (LAN PvP) as it stabbed the mobs.
    #[test]
    fn a_jab_reports_its_reach_for_other_players() {
        let w = world();
        let mut e = Entities::new(5);
        let mut s = session(Stack::new(weapons::spear(Tier::Iron), 1));
        charge(&mut s, 25);
        let eye = s.player.eye();
        let out = s.attack(0, &w, &mut e, false).unwrap();
        let Outcome::Jab { reach: Some(reach), .. } = out else { panic!("{out:?}") };
        let range = weapons::spear::player_range(false);
        assert!((reach.from - (eye + DVec3::X * range.min)).length() < 1e-6, "{reach:?}");
        assert!((reach.span.length() - (range.max - range.min)).abs() < 1e-6);
        assert_eq!(reach.damage, 3.0, "the iron spear's charged attack, as on a zombie");
        assert_eq!(s.jab_contact(&reach).pushes, [0.4, 0.0]);
    }

    #[test]
    fn a_spear_jab_reaches_two_to_four_and_a_half_blocks() {
        let w = world();
        let mut e = Entities::new(5);
        let mut spear = Stack::new(weapons::spear(Tier::Iron), 1);
        spear.enchants = spear.enchants.with(Enchantment::Lunge, 1);
        let mut s = session(spear);
        e.spawn(MobKind::Zombie, s.player.pos + DVec3::new(1.5, 0.0, 0.0));
        e.spawn(MobKind::Zombie, s.player.pos + DVec3::new(4.0, 0.0, 0.0));
        e.mobs[0].equipment = Default::default();
        e.mobs[1].equipment = Default::default();
        // An uncharged spear refuses to attack at all.
        assert!(s.attack(0, &w, &mut e, false).is_err());
        charge(&mut s, 25);
        let out = s.attack(0, &w, &mut e, false).unwrap();
        let Outcome::Jab { hits, lunge, attack, hit, .. } = out else { panic!("{out:?}") };
        assert_eq!(hits, 1);
        assert_eq!(e.mobs[0].health, MobKind::Zombie.max_health(), "inside the minimum reach");
        assert_eq!(e.mobs[1].health, MobKind::Zombie.max_health() - 3.0);
        assert_eq!((attack, hit), (Cue::SpearAttack, Some(Cue::SpearHit)));
        assert_eq!(lunge, Some(1));
        assert!(s.player.vel.x > 8.0, "Lunge I pushes 0.458 blocks a tick forward");
        // The jab and Lunge each wore it once.
        assert_eq!(s.inventory.get(0).unwrap().damage, 2);
    }

    #[test]
    fn a_broken_spear_keeps_only_base_damage_for_the_rest_of_the_same_attack() {
        let w = world();
        for kinetic in [false, true] {
            let mut e = Entities::new(5);
            let mut spear = Stack::new(weapons::spear(Tier::Iron), 1);
            spear.damage = spear.durability().unwrap() - 1;
            spear.enchants = spear
                .enchants
                .with(Enchantment::Sharpness, 3)
                .with(Enchantment::Knockback, 1)
                .with(Enchantment::Lunge, 1);
            let mut s = session(spear);
            for distance in [2.5, 4.0] {
                e.spawn(MobKind::Zombie, s.player.pos + DVec3::X * distance);
                e.mobs.last_mut().unwrap().equipment = Default::default();
            }
            e.ensure_mob_ids();
            charge(&mut s, 25);
            s.player.vel = DVec3::X * 6.;
            let base = if kinetic {
                s.start_draw(0, &w, &mut e).unwrap();
                let ticks = weapons::spear::kinetic(Tier::Iron).delay_ticks;
                for _ in 0..ticks {
                    assert!(s.tick_draw(0, true, &w, &mut e).is_none());
                }
                let (hit, reach) = s.tick_draw_with_reach(0, true, &w, &mut e);
                assert_eq!(hit.unwrap().tool_broken, Some(spear.item));
                assert!(reach.unwrap().broken);
                assert!(!s.charging_weapon());
                let (hit, reach) = s.tick_draw_with_reach(0, true, &w, &mut e);
                assert!(hit.is_none() && reach.is_none(), "no reach into the next tick");
                6.
            } else {
                let out = s.attack(0, &w, &mut e, false).unwrap();
                assert!(matches!(out, Outcome::Jab { hits: 2, tool_broken: Some(_), lunge: None, .. }), "{out:?}");
                3.
            };
            assert_eq!(e.mobs[0].health, MobKind::Zombie.max_health() - base - 2.);
            assert_eq!(e.mobs[1].health, MobKind::Zombie.max_health() - base);
            assert!((s.player.vel.x - 6. * 0.6_f64.powi(3)).abs() < 1e-9);
            assert!((s.vitals.hunger.exhaustion - 0.2).abs() < 1e-6);
            assert_eq!(s.inventory.take_broken(), [spear.item]);
        }
    }

    #[test]
    fn a_spear_lunge_can_break_on_a_miss_but_never_fires_while_gliding_or_charging() {
        let w = world();
        let mut e = Entities::new(5);
        let mut spear = Stack::new(weapons::spear(Tier::Iron), 1);
        spear.damage = spear.durability().unwrap() - 1;
        spear.enchants = spear.enchants.with(Enchantment::Lunge, 2);
        let mut s = session(spear);
        charge(&mut s, 25);
        s.start_draw(0, &w, &mut e).unwrap();
        assert!(s.attack(0, &w, &mut e, false).is_err());
        assert_eq!(s.attack_strength(0, 0.), 1.);
        s.release_draw(0, &w, &mut e);
        s.player.fall_flying = true;
        let out = s.attack(0, &w, &mut e, false).unwrap();
        assert!(matches!(out, Outcome::Jab { lunge: None, tool_broken: None, .. }));
        assert_eq!(s.inventory.get(0), Some(spear));
        assert_eq!(s.player.vel, DVec3::ZERO);
        s.player.fall_flying = false;
        s.player.pitch = 0.5;
        let look = s.player.forward().as_dvec3();
        let saturation = s.vitals.hunger.saturation;
        charge(&mut s, 25);
        let out = s.attack(0, &w, &mut e, false).unwrap();
        assert!(matches!(out, Outcome::Jab { hits: 0, lunge: Some(2), tool_broken: Some(_), .. }), "{out:?}");
        assert_eq!(s.inventory.get(0), None);
        assert_eq!(s.vitals.hunger.saturation, saturation - 2.);
        assert_eq!(s.vitals.hunger.exhaustion, 0.);
        assert_eq!(s.vitals.impulse_grace, 10);
        assert!(s.player.vel.abs_diff_eq(look.with_y(0.) * (f64::from(0.916_f32) * 20.), 1e-9));
    }

    #[test]
    fn a_spear_jab_and_charge_slow_twice_on_a_dragon_part_with_extra_knockback() {
        let w = world();
        for kinetic in [false, true] {
            let mut e = Entities::new(5);
            let mut spear = Stack::new(weapons::spear(Tier::Iron), 1);
            if !kinetic {
                spear.enchants = spear.enchants.with(Enchantment::Knockback, 1);
            }
            let mut s = session(spear);
            charge(&mut s, 25);
            s.player.vel = DVec3::new(6., -1., 2.);
            s.player.sprinting = true;
            e.wild_dragons.spawn(s.player.pos + DVec3::X * 4., 0.);
            if kinetic {
                let knockback = crate::entity::attributes::by_id("attack_knockback").unwrap();
                s.vitals.attributes.set_base(knockback, 0.5);
                s.start_draw(0, &w, &mut e).unwrap();
                s.kinetic_tick(0, spear, Tier::Iron, weapons::spear::kinetic(Tier::Iron).delay_ticks, &w, &mut e)
                    .0
                    .unwrap();
            } else {
                let out = s.attack(0, &w, &mut e, true).unwrap();
                assert!(matches!(out, Outcome::Jab { hits: 1, .. }), "{out:?}");
            }
            assert_eq!(s.inventory.get(0).unwrap().damage, 1);
            assert!(!s.player.sprinting);
            assert!(s.player.vel.abs_diff_eq(DVec3::new(6. * 0.36, -1., 2. * 0.36), 1e-9), "{:?}", s.player.vel);
        }
    }

    /// v1.1 Track 3: a charge past its delay reports its reach for the
    /// other players (LAN PvP), whose contact follows
    /// `KineticWeapon.damageEntities`: by the target's own speed along the
    /// look, once a contact cooldown, with the in-use damage unscaled.
    #[test]
    fn a_charge_reports_its_reach_and_stabs_other_players_once_a_cooldown() {
        let w = world();
        let mut e = Entities::new(5);
        let mut s = session(Stack::new(weapons::spear(Tier::Wood), 1));
        s.start_draw(0, &w, &mut e).unwrap();
        s.player.vel = DVec3::X * 6.0;
        let mut ticks = 0;
        let reach = loop {
            let (_, reach) = s.tick_draw_with_reach(0, true, &w, &mut e);
            ticks += 1;
            if let Some(reach) = reach {
                break reach;
            }
            assert!(ticks < 30, "the charge never reached past its delay");
        };
        assert!(ticks >= 15, "no reach inside the delay ({ticks})");
        let range = weapons::spear::player_range(false);
        let eye = s.player.eye();
        assert!((reach.from - (eye + DVec3::X * range.min)).length() < 1e-6, "{reach:?}");
        // A standing player: 1 + floor(6 × 0.7) = 5, as on the zombie.
        let stab = s.charge_contact(&reach, PlayerId(3), DVec3::ZERO).expect("a contact");
        assert_eq!(stab.damage, Some(5.0));
        s.accept_charge_contact(PlayerId(3));
        assert!(s.charge_contact(&reach, PlayerId(3), DVec3::ZERO).is_none(), "once per contact cooldown");
        // A player running ahead as fast: no relative speed, no damage.
        let ahead = s.charge_contact(&reach, PlayerId(4), DVec3::X * 6.0);
        assert!(ahead.is_none_or(|c| c.damage.is_none()), "{ahead:?}");
        // Java still remembers a target when no speed condition holds.
        let mut slow = reach;
        slow.along = 0.0;
        assert!(s.charge_contact(&slow, PlayerId(5), DVec3::ZERO).is_none());
        assert!(s.charge_contact(&reach, PlayerId(5), DVec3::ZERO).is_none());
        // A landed contact wears the spear once and sounds the hit (the
        // session clock runs in `tick_weapons`).
        for _ in 0..11 {
            s.tick_weapons(&mut e);
        }
        let before = s.inventory.get(0).unwrap().damage;
        assert_eq!(s.charge_landed(&reach, stab.pushes), (Some(Cue::SpearWoodHit), None));
        assert_eq!(s.inventory.get(0).unwrap().damage, before + 1);
        assert_eq!(s.charge_landed(&reach, stab.pushes), (None, None), "the hit cue at most every 10 ticks");
    }

    /// v1.4: "Mob Kabob" takes five mobs in one charge.
    #[test]
    fn a_charge_counts_a_mob_and_a_player_in_one_advancement_trigger() {
        use crate::session::events::{PlayerEvent, Trigger};
        let w = world();
        let mut e = Entities::new(5);
        let mut s = session(Stack::new(weapons::spear(Tier::Wood), 1));
        e.spawn(MobKind::Zombie, s.player.pos + DVec3::X * 3.0);
        e.ensure_mob_ids();
        s.start_draw(0, &w, &mut e).unwrap();
        s.player.vel = DVec3::X * 6.0;
        for _ in 0..weapons::spear::kinetic(Tier::Wood).delay_ticks {
            s.tick_draw(0, true, &w, &mut e);
        }
        let (_, reach) = s.tick_draw_with_reach(0, true, &w, &mut e);
        let reach = reach.unwrap();
        let stab = s.charge_contact(&reach, PlayerId(3), DVec3::ZERO).unwrap();
        s.accept_charge_contact(PlayerId(3));
        s.charge_landed(&reach, stab.pushes);
        s.finish_charge_contacts(true);
        let counts: Vec<_> = s
            .events
            .iter()
            .filter_map(|event| match event {
                PlayerEvent::Trigger(f) if f.trigger == Trigger::SpearMobs => Some(f.count),
                _ => None,
            })
            .collect();
        assert_eq!(counts, [2]);
    }

    #[test]
    fn a_charge_through_five_mobs_earns_its_advancement() {
        let w = world();
        for n in [4, 5] {
            let mut e = Entities::new(5);
            let mut s = session(Stack::new(weapons::spear(Tier::Wood), 1));
            for _ in 0..n {
                e.spawn(MobKind::Zombie, s.player.pos + DVec3::new(3.0, 0.0, 0.0));
            }
            e.ensure_mob_ids();
            s.start_draw(0, &w, &mut e).unwrap();
            s.player.vel = DVec3::X * 6.0;
            for _ in 0..17 {
                s.tick_draw(0, true, &w, &mut e);
            }
            s.tick_progress(&w, &e);
            let id = crate::advancement::by_key("adventure/spear_many_mobs").unwrap();
            assert_eq!(s.advancements.is_done(id), n == 5);
        }
    }

    #[test]
    fn a_charge_counts_only_health_absorption_and_resistance_spent_per_target() {
        use crate::session::stats::Custom;
        use crate::simulation::effects::Effect;

        let w = world();
        let mut e = Entities::new(5);
        let mut s = session(Stack::new(weapons::spear(Tier::Iron), 1));
        for distance in [3., 4.] {
            e.spawn(MobKind::Villager, s.player.pos + DVec3::X * distance);
        }
        e.ensure_mob_ids();
        e.mobs[0].effects.add(Effect::Resistance, 0, 200);
        e.mobs[0].effects.add(Effect::Absorption, 0, 200);
        e.mobs[1].health = 1.;
        s.start_draw(0, &w, &mut e).unwrap();
        s.player.vel = DVec3::X * 6.;
        for _ in 0..=weapons::spear::kinetic(Tier::Iron).delay_ticks {
            s.tick_draw(0, true, &w, &mut e);
        }
        // Six damage each. The first resists 1.2, absorbs 4 and loses
        // 0.8 health. The second can lose only the one point it had.
        assert_eq!(s.stats.get(Custom::DamageDealtResisted), 12);
        assert_eq!(s.stats.get(Custom::DamageDealtAbsorbed), 40);
        assert_eq!(s.stats.get(Custom::DamageDealt), 18);
        let previous = s.stats.clone();
        s.player.vel = DVec3::X * 6.;
        s.tick_draw(0, true, &w, &mut e);
        assert_eq!(s.stats, previous);
    }

    #[test]
    fn a_charge_uses_the_dragons_motion_and_stabs_its_body_once() {
        use crate::entity::dragon::{Fight, MAX_HEALTH};
        use crate::session::events::{PlayerEvent, Trigger};

        let w = world();
        for wild in [false, true] {
            let mut e = Entities::new(5);
            let mut s = session(Stack::new(weapons::spear(Tier::Wood), 1));
            // Both head and neck intersect the ray. The player stands
            // still while the dragon flies towards the point at 6 m/s.
            let pos = s.player.pos + DVec3::new(10., 2., 0.);
            e.wild_dragons.spawn(pos, -90.);
            e.wild_dragons.dragons[0].dragon.previous_pos = pos + DVec3::X * 0.3;
            if !wild {
                let mut fight = Fight::new(&crate::world::end::EndGen::new(5));
                fight.dragon = Some(e.wild_dragons.dragons.pop().unwrap().dragon);
                e.fight = Some(fight);
            }
            s.start_draw(0, &w, &mut e).unwrap();
            let hits = (0..18).filter(|_| s.tick_draw(0, true, &w, &mut e).is_some()).count();
            assert_eq!(hits, 1);
            let dragon = match &e.fight {
                Some(fight) => fight.dragon.as_ref().unwrap(),
                None => &e.wild_dragons.dragons[0].dragon,
            };
            // Five damage on the parent goes through the body reduction.
            assert_eq!(dragon.health, MAX_HEALTH - (5. / 4. + 1.));
            assert_eq!(s.stats.get(crate::session::stats::Custom::DamageDealt), 23);
            assert_eq!(s.inventory.get(0).unwrap().damage, 1);
            assert!(
                s.events
                    .iter()
                    .any(|e| matches!(e, PlayerEvent::Trigger(f) if f.trigger == Trigger::SpearMobs && f.count == 1))
            );
        }
    }

    #[test]
    fn a_charge_compares_cart_speeds_in_blocks_per_second() {
        use crate::entity::minecart::CartKind;
        let w = world();
        for (same_cart, target_speed, damage) in [(false, 0., 5.), (false, 0.3, 0.), (true, 0., 0.)] {
            let mut e = Entities::new(5);
            let mut s = session(Stack::new(weapons::spear(Tier::Wood), 1));
            let attacker = e.spawn_cart(CartKind::Rideable, s.player.pos);
            e.minecarts[0].vel = DVec3::X * 0.3;
            s.player.vehicle = Some(attacker);
            let at = s.player.pos + DVec3::X * 3.;
            let target = if same_cart {
                attacker
            } else {
                let id = e.spawn_cart(CartKind::Rideable, at);
                e.minecarts[1].vel = DVec3::X * target_speed;
                id
            };
            e.spawn(MobKind::Zombie, at);
            e.ensure_mob_ids();
            e.mobs[0].equipment = Default::default();
            e.mobs[0].riding = Some(target);
            s.start_draw(0, &w, &mut e).unwrap();
            for _ in 0..17 {
                s.tick_draw(0, true, &w, &mut e);
            }
            assert_eq!(e.mobs[0].health, MobKind::Zombie.max_health() - damage);
            assert_eq!(s.inventory.get(0).unwrap().damage, u16::from(!same_cart));
        }
    }

    #[test]
    fn a_charging_spear_stabs_what_a_fast_rider_runs_into() {
        let w = world();
        let mut e = Entities::new(5);
        let mut s = session(Stack::new(weapons::spear(Tier::Wood), 1));
        e.spawn(MobKind::Zombie, s.player.pos + DVec3::new(3.0, 0.0, 0.0));
        e.mobs[0].equipment = Default::default();
        let start = s.start_draw(0, &w, &mut e).unwrap();
        assert!(matches!(start.ranged, Ranged::Charging { cue: Some(Cue::SpearWoodUse), .. }));
        assert!(!s.using_item(), "a spear charge doesn't slow the player");
        s.player.vel = DVec3::X * 6.0;
        for _ in 0..14 {
            assert!(s.tick_draw(0, true, &w, &mut e).is_none(), "still in the delay");
        }
        let mut hit = false;
        for _ in 0..3 {
            hit |= s.tick_draw(0, true, &w, &mut e).is_some();
        }
        assert!(hit);
        // 1 + floor(6 * 0.7) = 5 damage.
        assert_eq!(e.mobs[0].health, MobKind::Zombie.max_health() - 5.0);
        // Only once per contact cooldown.
        s.tick_draw(0, true, &w, &mut e);
        assert_eq!(e.mobs[0].health, MobKind::Zombie.max_health() - 5.0);
        assert!(s.release_draw(0, &w, &mut e).is_none());
        assert!(!s.drawing());
    }

    #[test]
    fn tridents_are_thrown_after_ten_ticks_and_riptide_needs_water() {
        let w = world();
        let mut e = Entities::new(5);
        let mut s = session(Stack::new(weapons::TRIDENT, 1));
        let start = s.start_draw(0, &w, &mut e).unwrap();
        assert!(matches!(start.ranged, Ranged::Charging { cue: None, .. }));
        assert!(s.using_item(), "a trident charge slows like a bow");
        for _ in 0..9 {
            s.tick_draw(0, true, &w, &mut e);
        }
        assert!(s.release_draw(0, &w, &mut e).is_none(), "nine ticks is too short");
        assert!(s.inventory.get(0).is_some());
        s.start_draw(0, &w, &mut e).unwrap();
        for _ in 0..10 {
            s.tick_draw(0, true, &w, &mut e);
        }
        let shot = s.release_draw(0, &w, &mut e).unwrap();
        assert!(matches!(shot.ranged, Ranged::WeaponCue { cue: Some(Cue::TridentThrow), .. }));
        assert!(s.inventory.get(0).is_none(), "the trident left the hand");
        assert_eq!(e.tridents.len(), 1);
        assert!((e.tridents[0].vel.length() - 2.5).abs() < 0.1);
        assert_eq!(e.tridents[0].stack.damage, 1);

        // Riptide: not on dry land; in water it launches the player instead.
        let mut riptide = Stack::new(weapons::TRIDENT, 1);
        riptide.enchants = riptide.enchants.with(Enchantment::Riptide, 3);
        let mut s = session(riptide);
        assert!(s.start_draw(0, &w, &mut e).is_none());
        s.player.in_water = true;
        s.start_draw(0, &w, &mut e).unwrap();
        for _ in 0..12 {
            s.tick_draw(0, true, &w, &mut e);
        }
        let shot = s.release_draw(0, &w, &mut e).unwrap();
        assert!(matches!(shot.ranged, Ranged::WeaponCue { cue: Some(Cue::Riptide3), .. }));
        assert!(s.inventory.get(0).is_some(), "Riptide keeps the trident");
        assert!(s.spinning());
        assert!((s.player.vel.x - 60.0).abs() < 0.5, "3 blocks a tick along the view");
        assert_eq!(e.tridents.len(), 1, "nothing thrown");
    }
}
