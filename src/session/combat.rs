//! Actor-owned melee following Java 26.3 `Player.attack`; adapters present outcomes.
//!
//! Java has no hard attack cooldown: every attack lands, scaled by the
//! attack-strength charge. The charge counts fixed ticks since the last
//! attack, miss or main-hand item change, over `20 / attack_speed` ticks.
use super::PlayerSession;
use crate::{
    enchant::{self, Creature},
    entity::{Entities, MobKind, PlayerId, PlayerMelee, PlayerSound},
    event_cues::Cue,
    inventory::HOTBAR_SLOTS,
    item::{Item, ToolKind},
    knockback, mining,
    simulation::survival,
    world::World,
};
use glam::{DVec3, IVec3};

#[derive(Default)]
pub(super) struct State {
    ticker: u32,
    /// Java's `itemSwapTicker`: the client-side count the first-person hand
    /// lowers by; it restarts with the charge (attack, miss, item change).
    swap_ticker: u32,
    last_held: Option<Item>,
    /// v1.0 second gap round R3: the armor and off-hand stacks as the last
    /// tick left them (`None` before the first tick, Java's `firstTick`),
    /// for the equip sounds of `LivingEntity.onEquipItem`.
    equip_seen: Option<[Option<crate::inventory::Stack>; 5]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Interaction {
        index: usize,
        response: bool,
    },
    FenceKnot,
    Cart,
    /// An item frame, painting or armor stand, and what the hit did to it.
    Decor(Option<crate::entity::decor::Effect>),
    Fireball,
    /// An End crystal or dragon part.
    Fight,
    Mob(usize),
}

/// What the crosshair attack indicator shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AttackIndicator {
    /// The charge, 0..1, as a filling bar.
    Charging(f32),
    /// Aimed at a living target with a full charge.
    Full,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Hit {
        player: PlayerId,
        target: Target,
        /// Where the hit landed, for sounds and particles.
        at: DVec3,
        strength: f32,
        critical: bool,
        /// Java's `strong` attack (charge above 0.9).
        strong: bool,
        /// A sprinting, strong attack: Java's extra half level of knockback and its sound.
        sprint_knockback: bool,
        /// A sword sweep struck (and `doSweepAttack` ran): its sound and particle.
        sweep: bool,
        /// v1.0 second gap round R3: the target took the hit (`Player.attack`'s
        /// `wasHurt`); a refused hit plays `entity.player.attack.nodamage`.
        hurt: bool,
        /// v1.0 second gap round R3: the struck entity's box a sweep spread
        /// from, for adapters that sweep other players (LAN PvP).
        sweep_box: Option<(DVec3, DVec3)>,
        /// The hit's extra knockback stopped the attacker's sprint and slowed its motion
        /// (`causeExtraKnockback`); adapters holding a sprint flag clear it.
        sprint_cancelled: bool,
        killed: Option<MobKind>,
        tool_broken: Option<Item>,
        /// A mace smash: its sound and, with Wind Burst, the blast's centre.
        smash: Option<Smash>,
    },
    /// A spear's jab (`PiercingWeapon.attack`), which always swings: what it
    /// struck along its reach and whether Lunge carried the player on.
    Jab {
        player: PlayerId,
        /// Mobs struck.
        hits: u8,
        killed: Option<MobKind>,
        tool_broken: Option<Item>,
        /// The jab's sound, and the hit sound when something was struck.
        attack: crate::weapons::Cue,
        hit: Option<crate::weapons::Cue>,
        /// Lunge's level when it fired.
        lunge: Option<u8>,
        from: DVec3,
        /// v1.0 round 2 R1: the segment the jab reached, for other players.
        reach: Option<JabReach>,
    },
    /// Nothing attackable within reach; the charge restarts as in Java.
    Missed { player: PlayerId },
}

/// v1.0 round 2 R1: a spear jab's reach and stab (`PiercingWeapon.attack`,
/// `Player.stabAttack`), for the players along it, whom the session can't
/// see. The attack damage is captured once. Each stab reads the hand
/// again for Sharpness, Knockback and Fire Aspect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JabReach {
    pub from: DVec3,
    pub span: DVec3,
    pub margin: f64,
    pub damage: f32,
    /// Attack strength for the enchantment bonus.
    pub strength: f32,
    /// The attacker's feet and Java yaw, for the hurt and facing pushes.
    pub origin: DVec3,
    pub yaw: f32,
    /// Original spear for the sounds, even if a stab broke it.
    pub item: Item,
    pub slot: usize,
    /// Whether a non-player contact landed and whether it broke the spear.
    pub hit: bool,
    pub broken: bool,
}

/// v1.1 Track 3: one tick of a spear's charge past its delay
/// (`KineticWeapon.damageEntities`, which takes every entity
/// `ProjectileUtil.getHitEntitiesAlong` finds), for the players along it,
/// whom the session can't see: their boxes grown by `margin` that cross
/// `from..from + span` meet it. [`PlayerSession::charge_contact`] decides
/// what a contact does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChargeReach {
    pub from: DVec3,
    pub span: DVec3,
    pub margin: f64,
    /// The attacker's look and its speed along it in blocks a second
    /// (`KineticWeapon.getMotion`), and the ticks the spear has been used.
    pub look: DVec3,
    pub along: f64,
    pub used: u32,
    /// Original spear for its kinetic conditions and sound. A break this
    /// tick ends use but does not cancel other targets of this contact.
    pub item: Item,
    pub slot: usize,
    pub broken: bool,
    /// The attacker's feet and Java yaw, for the hurt push and
    /// `causeExtraKnockback`'s.
    pub origin: DVec3,
    pub yaw: f32,
}

/// What one jab or charge contact does to another player (`Player.stabAttack`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerStab {
    /// This attack's base damage plus the current hand's bonus.
    pub damage: Option<f32>,
    /// `causeExtraKnockback`'s two pushes along the attacker's yaw, 0.4 and
    /// `getKnockback` (both zero when the contact doesn't knock back).
    pub pushes: [f32; 2],
    pub dismount: bool,
    /// Fire Aspect's seconds of fire, for a hurt.
    pub fire: f32,
}

/// v1.12 Track 7: how a hit of 0 went ([`PlayerSession::zero_hit`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZeroHit {
    /// Turned away (creative, death, Fire Resistance, the hurt cooldown):
    /// nothing happens.
    Refused,
    /// It landed: the hurt flash and the push; the caller plays the hurt
    /// sound.
    Landed,
    /// A raised shield stopped it: no flash or push; the caller plays the
    /// shield's block sound (`BlocksAttacks.onBlocked`).
    Blocked,
}

/// v1.0 round 2 R1: what a mace struck.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaceTarget {
    Mob(usize),
    Player(PlayerId),
}

/// What a mace smash did beyond the hit (`MaceItem.hurtEnemy`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Smash {
    pub cue: crate::weapons::Cue,
    pub at: DVec3,
    /// Wind Burst's blast centre; block interaction is Track C's wind charge
    /// explosion (`crate::weapons::mace::wind_burst_blocks` is the hook).
    pub wind_burst: Option<DVec3>,
    /// v1.0 round 2 R1: the smash's centre (the target's feet) and whether
    /// it was heavy, for `MaceItem.knockback` on the players around it;
    /// `None` without a smash (Wind Burst alone).
    pub knockback: Option<(DVec3, bool)>,
    /// v1.0 round 2 R1: the player struck, whom the area knockback skips.
    pub target_player: Option<PlayerId>,
    /// v1.0 round 2 R1: Wind Burst's `knockback_multiplier`.
    pub wind_multiplier: f32,
}

impl Outcome {
    /// Adapters must release held sprint when `causeExtraKnockback` ran.
    /// Every affected jab target gets the fixed push, even at full resistance.
    pub fn sprint_cancelled(&self) -> bool {
        match *self {
            Self::Hit { sprint_cancelled, .. } => sprint_cancelled,
            Self::Jab { hits, .. } => hits > 0,
            Self::Missed { .. } => false,
        }
    }

    /// The sounds Java's `Player.attack` plays for this hit, in order. A
    /// deflected fireball plays only `nodamage` (`deflectProjectile`); a
    /// fence knot, item frame or painting none (`skipAttackInteraction`).
    pub fn sounds(&self) -> Vec<crate::knockback::AttackSound> {
        match *self {
            Outcome::Hit { target: Target::Fireball, .. } => vec![crate::knockback::AttackSound::NoDamage],
            Outcome::Hit { target: Target::FenceKnot, .. } => Vec::new(),
            Outcome::Hit { target: Target::Interaction { response: false, .. }, .. } => Vec::new(),
            Outcome::Hit { target: Target::Decor(effect), .. } if !effect.is_some_and(stand_hit) => Vec::new(),
            Outcome::Hit { critical, strong, sprint_knockback, sweep, hurt, .. } => {
                crate::knockback::attack_sounds(strong, sprint_knockback, critical, sweep, hurt)
            }
            Outcome::Jab { .. } | Outcome::Missed { .. } => Vec::new(),
        }
    }
}

/// v1.0 second gap round R3: a punch an armor stand took (`ArmorStand.hurtServer`
/// returning true: a wobble or a break), unlike an item frame's or painting's,
/// which `skipAttackInteraction` keeps out of `Player.attack`.
fn stand_hit(effect: crate::entity::decor::Effect) -> bool {
    use crate::entity::decor::{Effect, Kind};
    matches!(effect, Effect::Wobbled | Effect::HurtMannequin | Effect::Broken(Kind::Stand | Kind::Mannequin))
}

impl PlayerSession {
    /// Java 26.3 entity interaction range, including Creative's +2 modifier.
    pub fn entity_reach(&self) -> f64 {
        let own = if self.mode.is_creative() { 5.0 } else { 3.0 };
        // v1.7 Track 6: `entity_interaction_range`, Creative's +2 an
        // `add_value` modifier on Java's 3.
        if self.vitals.attributes.is_empty() {
            return own;
        }
        let d = crate::entity::attributes::by_id("entity_interaction_range").expect("an attribute");
        self.vitals.attributes.value(d, 3.0, &[(own - 3.0, crate::entity::attributes::Operation::AddValue)])
    }

    /// Advance the attack-strength charge by one fixed tick. Switching to a
    /// different main-hand item restarts it (Java `Player.tick`).
    pub fn tick_attack_strength(&mut self, slot: usize) {
        let held = self.inventory.get(slot).map(|s| s.item);
        self.combat.ticker = self.combat.ticker.saturating_add(1);
        self.combat.swap_ticker = self.combat.swap_ticker.saturating_add(1);
        if held != self.combat.last_held {
            self.combat.ticker = 0;
            self.combat.swap_ticker = 0;
            self.combat.last_held = held;
        }
        self.sync_gear(slot);
        self.tick_consumption_rest();
    }

    /// v1.14 Track 6: `LivingEntity.detectEquipmentUpdates` for the stacks
    /// with `attribute_modifiers` of their own, as the player holds `slot`.
    pub fn sync_gear(&mut self, slot: usize) {
        let inv = &self.inventory;
        let held = inv.get(slot);
        let [head, chest, legs, feet] = &inv.armor;
        let worn = [held.as_ref(), inv.offhand.as_ref(), feet.as_ref(), legs.as_ref(), chest.as_ref(), head.as_ref()];
        let [hand, off, feet, legs, chest, head] = worn;
        if self.vitals.attributes.wear([hand, off, feet, legs, chest, head, None, None]) {
            self.sync_attributes();
        }
    }

    /// v1.14 Track 6: `getAttributeValue(ATTACK_DAMAGE)` with `held` in the
    /// main hand: the item's own number and the effects', or what
    /// `/attribute` and the equipment's modifiers make of them.
    pub fn attack_damage(&self, held: Option<crate::inventory::Stack>) -> f32 {
        let weapon = mining::attack_damage(held.and_then(|s| s.stat_item()));
        if !self.vitals.attributes.touches("attack_damage") {
            return (weapon + self.vitals.effects.attack_bonus()).max(0.0);
        }
        let own = [(f64::from(weapon - 1.0), crate::entity::attributes::Operation::AddValue)];
        self.vitals.attribute("attack_damage", &own) as f32
    }

    /// Java's `getCurrentItemAttackStrengthDelay` for the item in `slot`,
    /// including Haste and Mining Fatigue.
    pub fn attack_strength_delay(&self, slot: usize) -> f32 {
        let held = self.inventory.get(slot).and_then(|s| s.stat_item());
        // v1.8 Track 6: `attack_speed` with `/attribute`'s changes: the
        // weapon's own speed is an `add_value` on the base 4.
        if self.vitals.attributes.touches("attack_speed") {
            let own = [(mining::attack_speed(held) - 4.0, crate::entity::attributes::Operation::AddValue)];
            return (1.0 / self.vitals.attribute("attack_speed", &own) * 20.0) as f32;
        }
        mining::attack_strength_delay_with(held, &self.vitals.effects)
    }

    /// The player's `attack_knockback`, including command and equipment modifiers.
    pub fn attack_knockback(&self) -> f64 {
        self.vitals.attribute("attack_knockback", &[])
    }

    /// `LivingEntity.getKnockback` plus `Player.attack`'s sprint bonus.
    pub(super) fn melee_knockback(&self, held: Option<crate::inventory::Stack>, sprint: bool) -> f32 {
        let level = mining::weapon_extras(held).0;
        knockback::attack_strength(self.attack_knockback(), u32::from(level), sprint)
    }

    /// Each positive `Player.causeExtraKnockback` slows the attacker once.
    pub(super) fn slow_after_knockback(&mut self) {
        self.player.vel = knockback::slow_attacker(self.player.vel);
        self.player.sprinting = false;
    }

    /// v1.8 Track 6: the `sweeping_damage_ratio` where `/attribute` changed
    /// it, with the held weapon's Sweeping Edge (`level / (level + 1)`) as
    /// its modifier; `None` while unchanged.
    pub fn sweep_ratio(&self, held: Option<crate::inventory::Stack>) -> Option<f32> {
        if !self.vitals.attributes.touches("sweeping_damage_ratio") {
            return None;
        }
        let level = held.map_or(0, |s| u32::from(s.active_enchants().level(crate::enchant::Enchantment::SweepingEdge)));
        let own =
            [(f64::from(crate::knockback::sweeping_ratio(level)), crate::entity::attributes::Operation::AddValue)];
        Some(self.vitals.attribute("sweeping_damage_ratio", &own) as f32)
    }

    /// Java's `getAttackStrengthScale(partial)` for the item in `slot`.
    pub fn attack_strength(&self, slot: usize, partial: f32) -> f32 {
        ((self.combat.ticker as f32 + partial) / self.attack_strength_delay(slot)).clamp(0.0, 1.0)
    }

    /// Java's `getItemSwapScale(partial)`: how far the first-person hand has
    /// risen again since the last attack, miss or item change.
    pub fn item_swap_scale(&self, slot: usize, partial: f32) -> f32 {
        ((self.combat.swap_ticker as f32 + partial) / self.attack_strength_delay(slot)).clamp(0.0, 1.0)
    }

    /// Java's `cannotAttackWithItem(stack, lead)`: an item with a minimum
    /// attack charge refuses attacks until the charge, `lead` ticks ahead, reaches it.
    pub fn cannot_attack_with(&self, slot: usize, lead: u32) -> bool {
        let minimum = mining::minimum_attack_charge(self.inventory.get(slot).map(|s| s.item));
        mining::charge_refuses_attack(minimum, self.combat.ticker, lead, self.attack_strength_delay(slot))
    }

    /// Java's crosshair attack indicator: a filling bar while the charge is
    /// below full, or the "full" mark when aimed at a living target with a
    /// fully charged weapon slower than 5 ticks. `None` when neither shows.
    pub fn attack_indicator(&self, slot: usize, aiming_at_living: bool) -> Option<AttackIndicator> {
        let scale = self.attack_strength(slot, 0.0);
        if aiming_at_living && scale >= 1.0 && self.attack_strength_delay(slot) > 5.0 {
            Some(AttackIndicator::Full)
        } else if scale < 1.0 {
            Some(AttackIndicator::Charging(scale))
        } else {
            None
        }
    }

    /// Java's `Player.canCriticalAttack`: the player has fallen some distance
    /// since the ground (`fallDistance > 0`, which Water, ladders, flight and
    /// Slow Falling clear), is airborne, not riding, not sprinting
    /// and hits a living target. The charge check is the caller's.
    pub fn can_critical_attack(&self, living: bool, sprinting: bool) -> bool {
        let p = &self.player;
        self.vitals.fall_distance(p.pos.y) > 0.0
            && !p.on_ground
            && !p.climbing
            && !p.in_water
            && !self.vitals.effects.mobility_restricted()
            && p.vehicle.is_none()
            && living
            && !sprinting
    }

    /// Java's knockback on this player: each push halves the motion and adds the
    /// push, a grounded player rises up to 0.4, and armor's knockback resistance
    /// scales it. `jitter` supplies `nextDouble()` for a zero-length direction.
    /// Call it after the hit's damage lands: a stronger hit inside an immunity
    /// window skips the default push and the hurt direction, as `hurtServer` does.
    pub fn knocked_back(&mut self, hit: &knockback::Hit, jitter: &mut dyn FnMut() -> f64) {
        let fresh = self.vitals.last_hit_fresh();
        let hit = if fresh { *hit } else { hit.without_default() };
        if fresh && let Some(away) = hit.away() {
            self.player.hurt_from(away);
        }
        let resistance = f64::from(self.knockback_resistance());
        let motion = hit.apply(self.player.vel / knockback::TICK_RATE, resistance, self.player.on_ground, jitter);
        self.player.vel = motion * knockback::TICK_RATE;
    }

    /// `hurtServer` broadcasts a fresh hit before checking for a totem.
    /// The victim's `handleDamageEvent` plays the cry even on that lethal
    /// hit. Only a nonlethal hit also plays it to the surrounding players.
    pub fn hurt_sound(&self, cause: crate::simulation::damage::Cause, entities: &mut Entities) {
        use crate::simulation::damage::DamageTag;
        if self.vitals.last_hit_fresh() && !cause.is(DamageTag::NoHurtSound) {
            let cry =
                PlayerSound::Hurt { player: self.id, effects: cause.kind.effects(), lethal: self.vitals.is_dead() };
            entities.player_sound(self.player.pos, cry);
        }
    }

    /// `Entity.lavaHurt` adds a burn on successful contact, even if the
    /// hit was absorbed or only its excess got through the cooldown.
    /// A command with the lava damage type doesn't call `lavaHurt`.
    pub fn lava_burn_sound(&self, hits_before: u32, entities: &mut Entities) {
        if self.vitals.hits_landed() != hits_before {
            entities.player_sound(self.player.pos, PlayerSound::Event(Cue::GenericBurn));
        }
    }

    /// v1.0 gap Track 2b: `causeExtraKnockback` pushes on this player with
    /// no damage, or after a hit whatever it did (a mob's spear contact).
    /// v1.10 Track 5: a hit of 0 that still lands ([`Vitals::zero_hit`]:
    /// a snowball's, from a weapon in
    /// `#knocks_back_players_even_with_zero_damage`): the hurt flash and
    /// direction, and the push; the caller plays the hurt sound.
    /// v1.12 Track 7: `applyItemBlocking` (26.4) lets a raised shield
    /// facing the first push's source stop it ([`ZeroHit::Blocked`]):
    /// `resolveBlockedDamage(source, 1.0F, angle)` with none of a blocked
    /// hit's wear, statistic or `Used` count, no push or flash, and the
    /// caller plays the shield's block sound.
    ///
    /// [`Vitals::zero_hit`]: crate::simulation::survival::Vitals::zero_hit
    pub fn zero_hit(
        &mut self,
        cause: crate::simulation::damage::Cause,
        pushes: [Option<knockback::Push>; 2],
        jitter: &mut dyn FnMut() -> f64,
    ) -> ZeroHit {
        let creative = self.mode.invulnerable();
        if self.vitals.refuses_zero_hit(cause, creative) {
            return ZeroHit::Refused;
        }
        self.expect_hit(cause);
        if self.vitals.mods_refuse(0.0, cause) {
            return ZeroHit::Refused;
        }
        self.sleeping = None;
        // applyItemBlocking tests one point against the blocker's
        // reductions for a zero-damage hit, then reports zero.
        if pushes[0].is_some_and(|p| self.blocked_damage(1., DVec3::new(p.x, 0.0, p.z)) > 0.) {
            self.vitals.blocked_zero_hit(cause);
            self.report_blocked(cause.kind, 0.);
            return ZeroHit::Blocked;
        }
        self.vitals.zero_hit(cause, creative);
        self.vitals.mods_hear_hit(0.0, 0.0, cause);
        self.player.animation.hurt_direction = 0.0;
        self.shoved(pushes, jitter);
        ZeroHit::Landed
    }

    pub fn shoved(&mut self, pushes: [Option<knockback::Push>; 2], jitter: &mut dyn FnMut() -> f64) {
        let hit = knockback::Hit { pushes, punch: None, throw: None };
        let resistance = f64::from(self.knockback_resistance());
        let motion = hit.apply(self.player.vel / knockback::TICK_RATE, resistance, self.player.on_ground, jitter);
        self.player.vel = motion * knockback::TICK_RATE;
    }

    /// Java 26.4.1 EnchantmentHelper.doPostAttackEffects runs the victim's
    /// surviving equipment first (Thorns, slots "any"), then Fire Aspect.
    pub fn mob_stab_effects(&mut self, attacker: u32, fire: f32, selected: usize, entities: &mut Entities) {
        use crate::enchant::Enchantment;
        use crate::entity::equipment::Slot;
        for slot in Slot::ALL {
            let held = self.inventory.get(selected);
            let cell = match slot {
                Slot::MainHand => self.inventory.slot_mut(selected),
                Slot::OffHand => &mut self.inventory.offhand,
                _ => {
                    let Some(piece) = slot.piece() else { continue };
                    &mut self.inventory.armor[piece as usize]
                }
            };
            let Some(stack) = cell else { continue };
            let enchants = stack.active_enchants();
            let level = enchants.level(Enchantment::Thorns);
            if level == 0 || !entities.roll_chance(0.15 * f32::from(level)) {
                continue;
            }
            entities.player_thorns(attacker, self.id, self.player.pos, held);
            let Some(max) = stack.durability() else { continue };
            let armor = stack.item.as_armor().is_some();
            let wear = (0..2).filter(|_| enchant::wears(enchants, armor, enchant::roll())).count();
            stack.damage = stack.damage.saturating_add(wear as u16);
            if stack.damage >= max {
                let item = stack.item;
                *cell = None;
                self.record(super::events::PlayerEvent::Broke(item));
                entities.player_sound(self.player.pos, PlayerSound::Event(Cue::ItemBreak));
            }
        }
        if fire > 0.0 {
            // Either the stab or Thorns can have broken protective gear.
            self.sync_gear(selected);
            self.vitals.fire_protection = enchant::armor_levels(&self.inventory.armor, Enchantment::FireProtection);
            self.vitals.ignite(fire);
        }
    }

    /// v1.0 second gap round R3: the items that went into this player's
    /// armor slots or off-hand since the last call, each into the slot its
    /// `Equippable` names: `LivingEntity.onEquipItem` plays their equip
    /// sound whenever a slot is set to a stack that isn't the same item
    /// with the same components, however it got there (using it, an
    /// inventory click or shift-click, the swap key, a dispenser, a
    /// command). Wear and repair change only the damage and play nothing;
    /// taking a piece off plays nothing; nothing plays on the first call
    /// (`firstTick`, a world just loaded) or for a spectator.
    pub fn newly_equipped(&mut self) -> Vec<crate::inventory::Stack> {
        use crate::inventory::Stack;
        let inv = &self.inventory;
        let now = [inv.armor[0], inv.armor[1], inv.armor[2], inv.armor[3], inv.offhand];
        let Some(seen) = self.combat.equip_seen.replace(now) else { return Vec::new() };
        if self.mode == crate::rules::GameMode::Spectator {
            return Vec::new();
        }
        let unworn = |s: Stack| Stack { damage: 0, ..s };
        now.into_iter()
            .zip(seen)
            .enumerate()
            .filter_map(|(slot, (new, old))| {
                let new = new?;
                if old.is_some_and(|old| unworn(old) == unworn(new)) {
                    return None;
                }
                let fits = match (slot, new.equippable()) {
                    (4, Some(own)) => own.slot == crate::entity::equipment::Slot::OffHand,
                    (4, None) => new.item == Item::SHIELD && !new.removes("equippable"),
                    (piece, _) => new.wear_slot().is_some_and(|p| p as usize == piece),
                };
                fits.then_some(new)
            })
            .collect()
    }

    /// v1.0 second gap round R3: [`Self::newly_equipped`]'s sounds, queued at
    /// this player's feet with the entity sounds: `Equippable.equipSound`,
    /// the elytra's `item.armor.equip_elytra` among them.
    pub fn equip_sounds(&mut self, entities: &mut Entities) {
        self.named_sounds(entities);
        let at = self.player.pos;
        for stack in self.newly_equipped() {
            let item = stack.item;
            if let Some(own) = stack.equippable() {
                entities.named_sound(own.equip_sound(), at);
            } else if item == crate::content::elytra::ELYTRA {
                entities.flight_sound(crate::content::fireworks::Cue::EquipElytra, at);
            } else if let Some(cue) = crate::combat_cues::Cue::equip(item) {
                entities.combat_sound(cue, at);
            }
        }
    }

    /// Restart the charge, as an attack or a swing at nothing does.
    pub fn reset_attack_strength(&mut self) {
        self.combat.ticker = 0;
        self.combat.swap_ticker = 0;
    }

    /// [`PlayerSession::attack`] with the world's random sequences lent to
    /// the entities for the hit, so a kill rolls a data pack's mob table
    /// from the table's own sequence (`getLootTableSeed` 0), as Java's
    /// deaths do (v1.8 Track 1).
    pub fn attack_in(
        &mut self,
        slot: usize,
        world: &mut World,
        entities: &mut Entities,
        sprinting: bool,
    ) -> Result<Outcome, &'static str> {
        let outcome = self.begin_attack_in(slot, world, entities, sprinting)?;
        Ok(self.finish_attack(outcome))
    }

    /// Like [`Self::attack_in`], leaving a jab with a reach open for
    /// player contacts. Resolve them and call [`Self::finish_jab`] before
    /// processing any further hand input.
    pub fn begin_attack_in(
        &mut self,
        slot: usize,
        world: &mut World,
        entities: &mut Entities,
        sprinting: bool,
    ) -> Result<Outcome, &'static str> {
        let lent = entities.trade_sequences.is_none();
        if lent {
            entities.lend_sequences(world);
        }
        let outcome = self.begin_attack(slot, world, entities, sprinting);
        if lent {
            entities.return_sequences(world);
        }
        outcome
    }

    /// Melee whatever is under the crosshair within entity reach and in front
    /// of the targeted block. `sprinting` is the adapter's current sprint state.
    pub fn attack(
        &mut self,
        slot: usize,
        world: &World,
        entities: &mut Entities,
        sprinting: bool,
    ) -> Result<Outcome, &'static str> {
        let outcome = self.begin_attack(slot, world, entities, sprinting)?;
        Ok(self.finish_attack(outcome))
    }

    fn finish_attack(&mut self, mut outcome: Outcome) -> Outcome {
        if let Outcome::Jab { reach: Some(reach), lunge, tool_broken, .. } = &mut outcome {
            *lunge = self.finish_jab(reach.slot, tool_broken);
        }
        outcome
    }

    fn begin_attack(
        &mut self,
        slot: usize,
        world: &World,
        entities: &mut Entities,
        sprinting: bool,
    ) -> Result<Outcome, &'static str> {
        if !self.mode.can_interact() || self.vitals.is_dead() || self.sleeping.is_some() {
            return Err("player cannot attack now");
        }
        // v1.0 R15b: `Minecraft.startAttack` refuses while steering a boat.
        if self.player.hands_busy {
            return Err("hands are busy steering");
        }
        if slot >= HOTBAR_SLOTS {
            return Err("selected slot out of range");
        }
        if !self.player.pos.is_finite() || !self.player.yaw.is_finite() || !self.player.pitch.is_finite() {
            return Err("player view is unavailable");
        }
        let stack = self.inventory.get(slot);
        if stack.is_some_and(|s| s.count == 0 || s.count > s.max()) {
            return Err("invalid held stack");
        }
        // The server refuses attacks with an item that needs a minimum charge.
        if self.cannot_attack_with(slot, 5) {
            return Err("the held item is not charged enough to attack");
        }
        let held = stack.map(|s| s.item);
        // A spear's attack key always jabs along its own reach (`Minecraft.startAttack`).
        if held.is_some_and(crate::weapons::is_spear) {
            if self.charging_spear() {
                return Err("already charging a spear");
            }
            return Ok(self.jab(slot, world, entities));
        }
        let (eye, dir) = (self.player.eye(), self.player.forward().as_dvec3());
        let ray = self.crosshair_with(world, slot);
        let reach = ray.entity_reach;
        use super::interact::InteractionPick;
        let interaction = self.interaction_pick(world, entities, slot);
        if interaction == InteractionPick::Blocked {
            self.reset_attack_strength();
            return Ok(Outcome::Missed { player: self.id });
        }
        let knot = crate::survival_items::knot_at(&self.player, world, entities, ray);
        let target = if let InteractionPick::Hit(index) = interaction {
            let response = entities.displays[index].interaction().is_some_and(|i| i.response);
            Target::Interaction { index, response }
        } else if knot.is_some() {
            Target::FenceKnot
        } else if entities.cart_ray(eye, dir, reach).is_some() {
            Target::Cart
        } else if entities
            .decor_ray(eye, dir, reach)
            .is_some_and(|(_, t)| entities.raycast(eye, dir, reach).is_none_or(|(_, mob)| t < mob))
        {
            Target::Decor(None)
        } else if entities.large_fireball(eye, dir, reach).is_some() {
            Target::Fireball
        } else if entities.fight_raycast(eye, dir, reach).is_some() {
            Target::Fight
        } else if let Some((i, _)) = entities.raycast(eye, dir, reach) {
            Target::Mob(i)
        } else {
            self.reset_attack_strength();
            return Ok(Outcome::Missed { player: self.id });
        };
        // v1.13 Track 5: a mod can refuse the attack before anything changes.
        if self.mods.is_on() {
            use super::mod_events::{Struck, struck_in_fight};
            use crate::entity::targets::Key;
            let at = eye + dir * reach;
            let struck = match target {
                Target::Interaction { index, .. } => Struck::Entity(Key::Display(index)),
                Target::FenceKnot => Struck::Nameless("leash_knot", at),
                Target::Cart => {
                    let cart = entities.cart_ray(eye, dir, reach);
                    cart.map_or(Struck::Nameless("minecart", at), |i| Struck::Entity(Key::Cart(i)))
                }
                Target::Decor(_) => {
                    let decor = entities.decor_ray(eye, dir, reach);
                    decor.map_or(Struck::Nameless("item_frame", at), |(i, _)| Struck::Entity(Key::Decor(i)))
                }
                Target::Fireball => Struck::Nameless("fireball", at),
                Target::Fight => entities
                    .fight_raycast(eye, dir, reach)
                    .map_or(Struck::Nameless("ender_dragon", at), |(hit, _)| struck_in_fight(entities, hit, at)),
                Target::Mob(i) => Struck::Entity(Key::Mob(i)),
            };
            if self.attack_refused(entities, struck, slot) {
                return Err(super::mod_events::REFUSED);
            }
        }

        // Java `Player.attack`, evaluated before the charge restarts.
        let strength = self.attack_strength(slot, 0.5);
        let strong = strength > 0.9;
        let sprint_knockback = sprinting && strong;
        let p = &self.player;
        let living = matches!(target, Target::Mob(_));
        let critical = strong && self.can_critical_attack(living, sprinting);
        // `isSweepAttack`: last tick's horizontal movement against 2.5x the movement speed.
        let (speed_level, slowness_level) = self.vitals.effects.movement_speed_levels();
        let speed = knockback::movement_speed(speed_level, slowness_level, sprinting);
        let moved_sqr = (p.vel.with_y(0.0) / knockback::TICK_RATE).length_squared();
        // v1.10 Track 7: `getItemInHand(MAIN_HAND).is(ItemTags.SWORDS)`, as a
        // data pack changes the tag.
        let sword = held.is_some_and(|item| {
            crate::datapack::game_tags::item_or(crate::datapack::game_tags::ItemTag::Swords, item, || {
                item.as_tool().is_some_and(|(k, _)| k == ToolKind::Sword)
            })
        });
        let sweep = knockback::sweep_allowed(strong, critical, sprint_knockback, p.on_ground, moved_sqr, speed, sword);
        let attack = self.attack_damage(stack);
        // What the shared hit code adds to the item's own number.
        let bonus = attack - mining::attack_damage(held);
        let base = attack * (0.2 + strength * strength * 0.8) * if critical { 1.5 } else { 1.0 };
        let enchants = stack.map_or(Default::default(), |s| s.active_enchants());
        let other = enchant::damage_bonus(enchants, Creature::Other) * strength;
        let extra = self.melee_knockback(stack, sprint_knockback);
        let (origin, yaw) = (p.pos, knockback::java_yaw_degrees(p.yaw));
        // `MaceItem`: the smash bonus from the fall so far, and Breach.
        let mace = held == Some(crate::weapons::MACE);
        let fall = self.vitals.fall_distance(p.pos.y);
        let smash_bonus = if mace { crate::weapons::mace::smash_bonus(fall, false, enchants) } else { 0.0 };
        let armor_effectiveness = if mace { crate::weapons::mace::breach_effectiveness(enchants) } else { 0.0 };
        let mut smash = None;
        self.reset_attack_strength();

        let mut killed = None;
        let mut decor_effect = None;
        let landed;
        let mut swept = false;
        // v1.0 second gap round R3: the struck entity's box, which a sweep
        // spreads from (`doSweepAttack` runs after any hit the target took).
        let mut target_box = None;
        let mut mob_target = None;
        // Java `itemAttackInteraction` wears the weapon only against a
        // LivingEntity (a dragon part counts as its dragon), never a crystal or cart.
        let mut living_hit = false;
        let at = match target {
            Target::Interaction { index, .. } => {
                self.touch_interaction(world, entities, index, stack, true);
                landed = false;
                entities.displays[index].pos
            }
            Target::FenceKnot => {
                landed = knot.is_some_and(|cell| entities.break_fence_knot(cell));
                knot.map_or(eye + dir, |c: IVec3| c.as_dvec3() + DVec3::splat(0.5))
            }
            Target::Cart => {
                let target = entities.cart_ray(eye, dir, reach).map(|i| &entities.minecarts[i]);
                // `Cushion.isBreakingDeniedFor`: only players who may build break cushions.
                let denied = !self.mode.can_build() && target.is_some_and(|c| c.kind.cushion().is_some());
                let cart = target.map(|c| c.pos);
                let struck = target.map(|c| c.id);
                target_box = target.map(|c| c.aabb());
                // `VehicleEntity.hurtServer` takes the attack's damage (v1.0 Track 7).
                landed = !denied
                    && entities.hurt_cart_as(eye, dir, reach, self.mode.is_creative(), base + other, Some(self.id));
                // v1.0 second gap round R3: `causeExtraKnockback` pushes a
                // vehicle it didn't break (`Entity.push`, it isn't living):
                // `(-sin(yaw) * k, 0.1, cos(yaw) * k)` blocks a tick.
                if landed
                    && extra > 0.0
                    && let Some(c) = entities.minecarts.iter_mut().find(|c| Some(c.id) == struck)
                {
                    let (sin, minus_cos) = knockback::facing_vector(yaw);
                    let k = f64::from(extra);
                    c.vel += DVec3::new(-sin * k, 0.1, -minus_cos * k);
                }
                // v1.0 Track 9: `VehicleEntity.hurtServer` posts `entity_damage`
                // from the attacker.
                if landed && let Some(at) = cart {
                    entities.sculk.post(
                        at,
                        crate::world::vibration::GameEvent::EntityDamage,
                        self.event_source(),
                        None,
                    );
                }
                eye + dir * 2.0
            }
            Target::Fireball => {
                landed = entities.punch_fireball(eye, dir, reach, self.id);
                eye + dir * 2.0
            }
            Target::Decor(_) => {
                let decor = entities.decor_ray(eye, dir, reach).map(|(i, _)| entities.decor[i].pos);
                target_box = entities.decor_ray(eye, dir, reach).map(|(i, _)| entities.decor[i].aabb());
                let hit = entities.hurt_decor_by(eye, dir, reach, self.mode.is_creative(), base + other);
                landed = hit.is_some_and(|(_, e)| e != crate::entity::decor::Effect::Refused);
                // v1.0 Track 9: a framed item knocked out posts `block_change`
                // (`ItemFrame.hurtServer`), an armor stand's first hit
                // `entity_damage`, and a break `entity_die` (`kill`), from the player.
                if let (Some((_, effect)), Some(at)) = (hit, decor)
                    && let Some(event) = effect.damage_event()
                {
                    entities.sculk.post(at, event, self.event_source(), None);
                }
                decor_effect = hit.map(|(_, effect)| effect);
                // An armor stand is a `LivingEntity`: the hit wears the
                // weapon (`itemAttackInteraction`). Frames and paintings
                // never reach `Player.attack` (`skipAttackInteraction`).
                living_hit = decor_effect.is_some_and(stand_hit);
                hit.map_or(eye + dir * 2.0, |(at, _)| at)
            }
            Target::Fight => {
                let (hit, t) = entities.fight_raycast(eye, dir, reach).ok_or("target vanished")?;
                target_box = entities.fight_box(hit);
                living_hit = hit.is_dragon();
                landed = entities.strike_as(hit, base + other, self.id, self.mode.is_creative());
                if landed && other > 0.0 {
                    let mut burst = crate::particles::Burst::new(crate::particles::Kind::MagicCrit, eye + dir * t, 16);
                    burst.spread = DVec3::splat(0.4);
                    entities.particles.push(crate::particles::Request::Tracking(burst));
                }
                eye + dir * t
            }
            Target::Mob(i) => {
                let at = entities.mobs[i].pos + DVec3::Y * 0.5;
                mob_target = Some(i);
                target_box = Some(entities.mobs[i].aabb());
                let before = entities.mobs[i].health;
                let before_abs = entities.mobs[i].effects.absorption();
                let middle = entities.mobs[i].pos + DVec3::Y * entities.mobs[i].shape().height * 0.5;
                let hit = PlayerMelee {
                    held: stack,
                    bonus,
                    strength,
                    critical,
                    sprint_knockback,
                    origin,
                    yaw,
                    sweep,
                    owner: self.id,
                    smash: smash_bonus,
                    armor_effectiveness,
                    pitch: -self.player.pitch.to_degrees(),
                    sweep_ratio: self.sweep_ratio(stack),
                };
                // v1.0 second gap round R3: `landed` is `hurtServer`'s answer
                // (the hurt cooldown and other refusals say no).
                (killed, landed) = entities.player_melee_as(i, hit, self.mode.is_creative(), extra);
                living_hit = true;
                swept = landed && sweep;
                let after = if killed.is_some() { 0.0 } else { entities.mobs.get(i).map_or(0.0, |m| m.health) };
                let after_abs =
                    if killed.is_some() { 0.0 } else { entities.mobs.get(i).map_or(0.0, |m| m.effects.absorption()) };
                if landed {
                    let resisted = entities.mobs.get_mut(i).map_or(0.0, |m| std::mem::take(&mut m.last_resisted));
                    self.record_damage_dealt((before - after).max(0.0), (before_abs - after_abs).max(0.0), resisted);
                    entities.particles.extend(crate::particles::damage_hearts(middle, before - after));
                }
                let hurt = killed.is_some() || entities.mobs.get(i).is_some_and(|m| m.health < before);
                if mace && hurt {
                    smash = self.after_mace_hit(i, fall, enchants, world, entities);
                }
                at
            }
        };
        // v1.0 second gap round R3: `Player.attack` sweeps after a sword hit
        // on any entity the hit hurt, not only a mob: a minecart or boat, an
        // End crystal, a dragon part or an armor stand.
        let hurt_any = landed && (!matches!(target, Target::Decor(_)) || living_hit);
        let attacking = !matches!(target, Target::FenceKnot | Target::Fireball)
            && (!matches!(target, Target::Decor(_)) || living_hit);
        if sweep && hurt_any && mob_target.is_none() && attacking {
            swept = true;
            if let Some(target_box) = target_box {
                let sweep = crate::entity::PlayerSweep {
                    held: stack,
                    base: base + smash_bonus,
                    strength,
                    origin,
                    yaw,
                    owner: self.id,
                    ratio: self.sweep_ratio(stack),
                };
                entities.player_sweep_as(target_box, None, sweep, self.mode.is_creative());
            }
        }
        // Swept armor stands (`ArmorStand.hurtServer`), round any target.
        if swept && let Some(target_box) = target_box {
            entities.sweep_stands_by(target_box, origin, self.mode.is_creative(), self.event_source());
        }
        if swept {
            // `doSweepAttack`'s particle, one block ahead of the attacker:
            // (x - sin, y + height / 2, z + cos), Java's `sweep_attack`.
            let (sin, cos) = knockback::facing_vector(yaw);
            let at = DVec3::new(origin.x - sin, origin.y + 0.5 * self.player.collision_shape().height, origin.z - cos);
            entities.particles.push(crate::particles::Request::Burst(crate::particles::Burst::new(
                crate::particles::Kind::SweepAttack,
                at,
                1,
            )));
        }
        // v1.0 second gap round R3: `Player.attack`'s sounds, at the
        // attacker's feet, for every player and input path.
        let outcome_sounds = Outcome::Hit {
            player: self.id,
            target: if let Target::Decor(_) = target { Target::Decor(decor_effect) } else { target },
            at: origin,
            strength,
            critical,
            strong,
            sprint_knockback,
            sweep: swept,
            hurt: landed,
            sweep_box: None,
            sprint_cancelled: false,
            killed: None,
            tool_broken: None,
            smash: None,
        }
        .sounds();
        // Nothing plays when the attack has no damage at all (`baseDamage > 0 || magicBoost > 0`).
        if base + smash_bonus > 0.0 || other > 0.0 {
            for sound in outcome_sounds {
                entities.combat_sound(crate::combat_cues::Cue::attack(sound), origin);
            }
        }
        // `causeExtraKnockback`: any hit that pushes stops the sprint and slows the attacker.
        // A deflected fireball, a leash knot, an item frame and a painting return before any hurt.
        let sprint_cancelled = landed && extra > 0.0 && attacking;
        if sprint_cancelled {
            self.slow_after_knockback();
        }
        let mut tool_broken = None;
        if landed && living_hit {
            self.count_hit(stack);
        }
        if landed && self.mode.is_survival() {
            // A fireball is only deflected (Java returns before exhaustion);
            // an armor stand's hit costs it like any other.
            if attacking {
                self.vitals.hunger.exhaust(survival::EXHAUST_ATTACK);
            }
            if let Some(item) = held
                && living_hit
                && self.inventory.wear(slot, stack.map_or(0, |s| s.attack_wear()))
            {
                tool_broken = Some(item);
            }
        }
        let target = if let Target::Decor(_) = target { Target::Decor(decor_effect) } else { target };
        Ok(Outcome::Hit {
            player: self.id,
            target,
            at,
            strength,
            critical,
            strong,
            sprint_knockback,
            sweep: swept,
            hurt: landed,
            sweep_box: target_box.filter(|_| swept),
            sprint_cancelled,
            killed,
            tool_broken,
            smash,
        })
    }

    /// `MaceItem.hurtEnemy`, Wind Burst's `post_attack` and `postHurtEnemy`
    /// after a mace hit on mob `i` that hurt, with `fall` fallen.
    fn after_mace_hit(
        &mut self,
        i: usize,
        fall: f64,
        enchants: crate::enchant::Enchants,
        world: &World,
        entities: &mut Entities,
    ) -> Option<Smash> {
        let target = entities.mobs.get(i)?;
        let (target_pos, target_on_ground) = (target.pos, target.on_ground);
        self.mace_aftermath(MaceTarget::Mob(i), target_pos, target_on_ground, fall, enchants, world, entities)
    }

    /// v1.0 round 2 R1: [`Self::after_mace_hit`] for any target at
    /// `target_pos` (a mob, or another player struck through LAN PvP). The
    /// players around the target are pushed by the game ([`Smash::knockback`]).
    #[allow(clippy::too_many_arguments)]
    pub fn mace_aftermath(
        &mut self,
        target: MaceTarget,
        target_pos: DVec3,
        target_on_ground: bool,
        fall: f64,
        enchants: crate::enchant::Enchants,
        world: &World,
        entities: &mut Entities,
    ) -> Option<Smash> {
        use crate::weapons::mace;
        let smashing = mace::can_smash(fall, false);
        let wind = mace::wind_burst_applies(enchants, fall, self.player.flying);
        if !smashing && !wind {
            return None;
        }
        let mut cue = crate::weapons::Cue::SmashAir;
        if smashing {
            self.player.vel.y = mace::BOUNCE * knockback::TICK_RATE;
            cue = crate::weapons::Cue::smash(mace::SmashSound::of(target_on_ground, fall));
            let mob = if let MaceTarget::Mob(i) = target { Some(i) } else { None };
            entities.smash_knockback_at(target_pos, mob, self.id, fall > mace::HEAVY_THRESHOLD);
            // Level event 2013: dust of the block under the target.
            let below = (target_pos - DVec3::Y * 0.2).floor().as_ivec3();
            if world.get_block(below).is_some_and(|b| b != crate::world::block::Block::AIR) {
                let smash = crate::particles::Request::event(below, crate::particles::Event::Smash, 750);
                entities.particles.push(smash);
            }
            self.player.smash_dust |= target_on_ground;
            self.vitals.smash_impulse(self.player.pos.y);
        }
        let mut wind_burst = None;
        if wind {
            let level = enchants.level(crate::enchant::Enchantment::WindBurst);
            let multiplier = mace::wind_burst_multiplier(level);
            let center = self.player.pos;
            let (min, max) = self.player.collision_shape().aabb(self.player.pos);
            let seen = crate::world::explosion::seen_percent(world, center, min, max);
            let resistance = self.explosion_knockback_resistance();
            let pushed =
                !(self.mode.is_creative() && self.player.flying) && self.mode != crate::rules::GameMode::Spectator;
            if pushed
                && let Some(push) =
                    mace::wind_burst_push(center, self.player.pos, self.player.eye(), seen, multiplier, resistance)
            {
                self.player.vel += push * knockback::TICK_RATE;
            }
            entities.wind_burst_mobs(center, multiplier, |min, max| {
                crate::world::explosion::seen_percent(world, center, min, max)
            });
            self.vitals.end_impulse_grace();
            wind_burst = Some(center);
        }
        if !smashing {
            cue = crate::weapons::Cue::WindBurst;
        }
        Some(Smash {
            cue,
            at: self.player.pos,
            wind_burst,
            knockback: smashing.then_some((target_pos, fall > mace::HEAVY_THRESHOLD)),
            target_player: if let MaceTarget::Player(id) = target { Some(id) } else { None },
            wind_multiplier: mace::wind_burst_multiplier(enchants.level(crate::enchant::Enchantment::WindBurst)),
        })
    }

    /// v1.3 Track 4 (PLY-03a): records `DAMAGE_DEALT`,
    /// `DAMAGE_DEALT_ABSORBED` and `DAMAGE_DEALT_RESISTED` in tenths.
    pub(super) fn record_damage_dealt(&mut self, dealt: f32, absorbed: f32, resisted: f32) {
        let tenths = |v: f32| if v > 0.0 && v < f32::MAX { (v * 10.0).round() as u32 } else { 0 };
        self.stats.add(super::stats::Custom::DamageDealt, tenths(dealt));
        self.stats.add(super::stats::Custom::DamageDealtAbsorbed, tenths(absorbed));
        self.stats.add(super::stats::Custom::DamageDealtResisted, tenths(resisted));
    }

    /// Both a jab and a charge award the health actually lost on each
    /// contact. LivingEntity records resistance and absorption even if
    /// those two effects together prevent all health loss.
    pub(super) fn stab_mob(
        &mut self,
        entities: &mut Entities,
        index: usize,
        stab: crate::entity::weapon_hits::Stab,
        extra: f32,
    ) -> Option<crate::entity::weapon_hits::Stabbed> {
        let mob = &mut entities.mobs[index];
        let before = (mob.health, mob.effects.absorption());
        mob.last_resisted = 0.0;
        let result = entities.stab_mob_with_knockback(index, stab, extra)?;
        let mob = &mut entities.mobs[index];
        self.record_damage_dealt(
            before.0 - mob.health.max(0.0),
            before.1 - mob.effects.absorption(),
            std::mem::take(&mut mob.last_resisted),
        );
        Some(result)
    }

    /// Java 26.4.1 `PiercingWeapon.attack` collects all targets and the
    /// damage before the first hit. `Player.stabAttack` rereads the hand
    /// on each one, even after `postHurtEnemy` broke the spear.
    fn jab(&mut self, slot: usize, world: &World, entities: &mut Entities) -> Outcome {
        let stack = self.inventory.get(slot).expect("held spear");
        let strength = self.attack_strength(slot, 0.5);
        let (eye, look) = (self.player.eye(), self.player.forward().as_dvec3());
        let range = crate::weapons::spear::player_range(self.mode.is_creative());
        let (along, _) = self.spear_motion(entities, look);
        let block = self.spear_block_distance(world, eye, look, range.reach(along));
        let mut targets = entities.spear_targets(world, eye, look, range, along, block, None);
        entities.spear_mounts(&mut targets, self.player.vehicle);
        // `getAttributeValue(ATTACK_DAMAGE)` scaled by the charge, as an attack
        // with the hand not in use.
        let base = self.attack_damage(Some(stack)) * (0.2 + strength * strength * 0.8);
        let yaw = knockback::java_yaw_degrees(self.player.yaw);
        let (mut hits, mut killed, mut tool_broken) = (0u8, None, None);
        for i in targets {
            // v1.13 Track 5: a mod can spare it.
            let struck = super::mod_events::Struck::Entity(crate::entity::targets::Key::Mob(i));
            if self.attack_refused(entities, struck, slot) {
                continue;
            }
            let held = self.inventory.get(slot);
            let extra = self.melee_knockback(held, false);
            let stab = crate::entity::weapon_hits::Stab {
                held,
                damage: Some(base),
                knockback: true,
                dismount: false,
                origin: self.player.pos,
                yaw,
                eye,
                look,
                strength,
                owner: self.id,
            };
            let Some(out) = self.stab_mob(entities, i, stab, extra) else { continue };
            if out.affected {
                hits = hits.saturating_add(1);
                killed = killed.or(out.killed);
                tool_broken = self.after_stab(slot, out.knocked, extra).or(tool_broken);
            }
        }
        // v1.0 gap Track 2d: the dragon's parts in reach (`EnderDragonPart`
        // is pickable): `stabAttack` hurts them with the spear's damage and
        // its Sharpness (`hurtOrSimulate`, the dragon's part damage), and its
        // knockback still counts unless a mod cancels the attack.
        for hit in entities.spear_dragon_parts(world, eye, look, range, along, block) {
            // PiercingWeapon calls stabAttack on each part it reaches.
            if self.mods.is_on() {
                let struck = super::mod_events::struck_in_fight(entities, hit, eye);
                if self.attack_refused(entities, struck, slot) {
                    continue;
                }
            }
            let held = self.inventory.get(slot);
            let damage = base + super::weapons::spear_bonus(held) * strength;
            let blow = crate::entity::dragon::Blow::stab(damage, held);
            if entities.try_strike_as(hit, blow, self.id, self.mode.is_creative()).is_none() {
                continue;
            }
            hits = hits.saturating_add(1);
            let extra = self.melee_knockback(held, false);
            tool_broken = self.after_stab(slot, true, extra).or(tool_broken);
        }
        let segment = crate::weapons::spear::segment(eye, look, range, along, block);
        if let Some(segment) = segment {
            hits = hits.saturating_add(self.stab_interactions(world, entities, slot, segment, range.margin, None));
        }
        // With a wall inside minimum range there can be no player targets.
        let lunge = if segment.is_none() { self.finish_jab(slot, &mut tool_broken) } else { None };
        let reach = segment.map(|(from, span)| JabReach {
            from,
            span,
            margin: range.margin,
            damage: base,
            strength,
            origin: self.player.pos,
            yaw,
            item: stack.item,
            slot,
            hit: hits > 0,
            broken: tool_broken.is_some(),
        });
        Outcome::Jab {
            player: self.id,
            hits,
            killed,
            tool_broken,
            attack: crate::weapons::Cue::spear(stack.item, false, false),
            hit: (hits > 0).then(|| crate::weapons::Cue::spear(stack.item, false, true)),
            lunge,
            from: self.player.pos,
            reach,
        }
    }

    /// Motion along the look in blocks per tick for `getHitEntitiesAlong`
    /// and blocks per second for `KineticWeapon.getMotion`. Both attacks
    /// follow the vehicle while the seated player's own velocity is zero.
    pub(super) fn spear_motion(&self, entities: &Entities, look: DVec3) -> (f64, f64) {
        let speed = self.motion(entities);
        let mut movement = speed / knockback::TICK_RATE;
        // Java 26.4.1 OldMinecartBehavior.getKnownMovement limits each
        // horizontal axis for reach alone. Boats share our cart storage.
        const CART_LIMIT: f64 = 0.4;
        if let Some(id) = self.player.vehicle
            && id & crate::entity::mounts::MOB_VEHICLE == 0
            && (movement.x.abs() > CART_LIMIT || movement.z.abs() > CART_LIMIT)
            && entities.cart(id).is_some_and(|c| c.kind.is_minecart())
        {
            movement.x = movement.x.clamp(-CART_LIMIT, CART_LIMIT);
            movement.z = movement.z.clamp(-CART_LIMIT, CART_LIMIT);
        }
        (look.dot(movement), look.dot(speed))
    }
}
