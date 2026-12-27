//! Off-hand, shield and totem rules (PLY-05b), actor-owned so the desktop,
//! controller, LAN and CLI paths all share them.
//!
//! The off-hand is [`Inventory::offhand`](crate::inventory::Inventory). Java
//! tries the main hand first and the off-hand when the main hand's use passes;
//! [`PlayerSession::use_held`] and [`PlayerSession::tick_consumption_either`]
//! do that by trading the two stacks for the length of one call, so every
//! existing item rule works unchanged from the off-hand.
//!
//! A raised shield blocks after [`SHIELD_DELAY`] ticks. It stops attacks
//! that come from the front (within 90 degrees of the view, horizontally):
//! melee, arrows and explosions. Hits of 3 or more half-hearts wear it by
//! `1 + floor(damage)` (Unbreaking can save points), and an axe hit disables it
//! for [`DISABLE_TICKS`]. Fall, drowning, fire, lava, starvation and magic
//! have no source position and bypass it.
use super::events::{Blow, Fact, Trigger};
use glam::{DVec3, IVec3};

use super::PlayerSession;
use crate::{
    content::consumption::Meal,
    content::item_use::{UseAnimation, Using},
    enchant,
    inventory::{
        HOTBAR_SLOTS, OFFHAND, Stack,
        own::{Blocks, Protection},
    },
    item::Item,
    knockback,
    simulation::damage::{Cause, DamageTag, DamageType},
    simulation::effects::Effect,
    world::{World, block::Block},
};

/// Ticks a shield must be raised before it blocks (`BlocksAttacks.blockDelaySeconds` 0.25).
pub const SHIELD_DELAY: u32 = 5;
/// Ticks an axe hit disables a shield (`disable_cooldown_scale` 1.0, five seconds).
pub const DISABLE_TICKS: u32 = 100;
/// Damage below this does not wear the shield.
pub const WEAR_THRESHOLD: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hand {
    Main,
    Off,
}

/// `Minecraft.startUseItem` only swings on a successful use that requests
/// one. Failing to start a held use leaves the next hand free to act.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PredictedUse {
    Hold {
        hand: Hand,
        animation: UseAnimation,
    },
    Eat {
        hand: Hand,
        drink: bool,
    },
    Swing(Hand),
    /// The empty-click animation does not mean the main hand acted.
    Pass,
    Unavailable,
}

#[derive(Default)]
pub(super) struct State {
    raised: Option<Hand>,
    /// What the raised stack blocks and how (`blocks_attacks`).
    blocks: Option<Blocks>,
    /// What the hit being resolved is ([`PlayerSession::expect_hit`]).
    pub(super) hit_cause: Option<Cause>,
    ticks: u32,
    cooldown: u32,
    /// Eating from the off-hand (see [`PlayerSession::tick_consumption_either`]).
    pub(super) eating_off: bool,
    /// Seconds the attack being resolved disables a shield for: an axe's 5.
    disables: f32,
    /// Shared device hands advanced held use this step (see
    /// [`PlayerSession::tick_blocking_unless_ticked`]).
    ticked: bool,
    /// v0.15 Track B: the hand holding a spyglass up and the ticks it has
    /// been held (`LivingEntity.useItem` for `SpyglassItem`).
    scoping: Option<(Hand, u32)>,
    /// v1.0 final Track F4: ticks a goat horn has been held up after it was
    /// blown (`InstrumentItem.use`'s `startUsingItem`, up to its 140-tick
    /// use duration), and the hand that holds it.
    tooting: Option<(Hand, u32)>,
    /// v1.14 Track 7: what a LAN guest was told this player is using, in
    /// place of its own answer ([`PlayerSession::show_using`]).
    shown: Option<Using>,
    /// v1.14: what last saved this player from death
    /// ([`PlayerSession::saved_by`]). Not saved.
    saved_by: Option<Stack>,
}

/// What a shield did to one attack.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShieldHit {
    /// The attack was stopped: no damage, no knockback.
    pub blocked: bool,
    /// The hit wore the shield out and it broke.
    pub broke: bool,
    /// v1.0 second gap round R3: the attacker's axe disabled the shield
    /// (`BlocksAttacks.disable`, which plays its `disabled_sound`).
    pub disabled: bool,
    /// v1.14 Track 6: the damage a stack with weaker `blocks_attacks` of its
    /// own lets through. A shield lets none.
    pub left: f32,
    /// Its `blocks_attacks`, when it isn't a shield's, for the sounds.
    pub own: Option<&'static crate::inventory::own::BlocksAttacks>,
    /// The hurt cooldown suppresses the block cue, but a shield can
    /// still break or be disabled before that check.
    pub silent_block: bool,
}

impl ShieldHit {
    /// Nothing of the attack is left.
    pub fn stopped(&self) -> bool {
        self.blocked && self.left <= 0.0
    }
}

/// Kinds of held use, also used to defer mod events until the item acts.
/// For hand priority use [`PlayerSession::main_holds_use`], which checks
/// cooldowns and whether a trident can actually start charging.
pub(super) fn claims_use(stack: &Stack, consumes: bool) -> bool {
    let item = stack.item;
    consumes
        || stack.blocks_attacks().is_some()
        || matches!(item, Item::BOW | Item::CROSSBOW | Item::CHARGED_CROSSBOW | Item::SPYGLASS)
        || item == crate::weapons::TRIDENT
        || crate::weapons::is_spear(item)
}

impl PlayerSession {
    /// A ready stack's held use. Java's item-specific overrides run before
    /// `Item.use`, which tries a consumable before equipping or blocking.
    pub(super) fn stack_holds_use(&self, slot: usize, stack: &Stack, world: &World, sneaking: bool) -> bool {
        match UseAnimation::of(stack.item) {
            UseAnimation::Trident => self.can_charge_weapon(slot, world),
            UseAnimation::Brush => self.can_brush(slot, world, sneaking),
            UseAnimation::Bundle | UseAnimation::TootHorn => true,
            _ if crate::content::consumption::meal(stack).is_some() => self.consumes(stack),
            _ => stack.equip_piece().is_none() && claims_use(stack, false),
        }
    }

    /// `Minecraft.startUseItem` tries each hand in order. A cooling stack
    /// passes even when both hands hold the same kind of item.
    pub(super) fn hand_for_use(
        &self,
        slot: usize,
        world: &World,
        accepts: impl Fn(&Stack) -> bool,
    ) -> Option<(Hand, Stack)> {
        if self.player.hands_busy {
            return None;
        }
        let eligible = |i| self.inventory.get(i).filter(|s| accepts(s) && !self.item_cooling_down(i));
        if let Some(main) = eligible(slot) {
            return Some((Hand::Main, main));
        }
        let off = eligible(OFFHAND)?;
        (!self.main_holds_use(slot, world)).then_some((Hand::Off, off))
    }

    /// The hand whose shield a right-click raises: a shield in the main hand, else one in the off-hand
    /// when the main hand's item does not claim the use.
    pub fn shield_hand(&self, slot: usize, world: &World) -> Option<Hand> {
        // `Item.use` tries `consumable`, then `equippable`, before
        // `blocks_attacks`.
        self.hand_for_use(slot, world, |s| {
            s.blocks_attacks().is_some() && crate::content::consumption::meal(s).is_none() && s.equip_piece().is_none()
        })
        .map(|(hand, _)| hand)
    }

    /// Starts raising a shield after a right-click nothing else answered.
    /// Refused while the shield is disabled or no shield is in reach.
    pub fn start_blocking(&mut self, slot: usize, world: &World) -> bool {
        if self.hands.raised.is_some() || self.vitals.is_dead() || self.sleeping.is_some() || !self.mode.can_interact()
        {
            return false;
        }
        let Some(hand) = self.shield_hand(slot, world) else { return false };
        let off = hand == Hand::Off;
        let shield = if off { self.inventory.offhand } else { self.inventory.get(slot) };
        if self.refuses_item(shield, off, None) {
            return false;
        }
        self.tell_item_used(shield, off, None, true);
        self.hands.raised = Some(hand);
        self.hands.blocks = shield.and_then(|s| s.blocks_attacks());
        self.hands.ticks = 0;
        true
    }

    /// One fixed tick of shield state: the raise delay counts up and the
    /// disable cooldown down. Releasing the button, losing the shield or
    /// switching hotbar slot lowers it.
    pub fn tick_blocking(&mut self, slot: usize, held: bool) {
        self.hands.ticked = true;
        self.hands.cooldown = self.hands.cooldown.saturating_sub(1);
        let Some(hand) = self.hands.raised else { return };
        let slot = if hand == Hand::Off { OFFHAND } else { slot };
        let there = self.inventory.get(slot).is_some_and(|s| s.blocks_attacks() == self.hands.blocks)
            && !self.item_cooling_down(slot);
        if !held || !there || self.vitals.is_dead() {
            self.stop_blocking();
        } else {
            self.hands.ticks = self.hands.ticks.saturating_add(1);
        }
    }

    /// Tick the shield unless a controller seat or LAN peer already did.
    /// Returns true when the agent should advance the other held uses too.
    pub fn tick_blocking_unless_ticked(&mut self, slot: usize, held: bool) -> bool {
        if std::mem::take(&mut self.hands.ticked) {
            return false;
        }
        self.tick_blocking(slot, held);
        self.hands.ticked = false;
        true
    }

    /// `SpyglassItem.use`: a right-click with a spyglass in the main hand
    /// (or in the off-hand while the main hand claims nothing) raises it.
    pub fn start_scoping(&mut self, slot: usize, world: &World) -> bool {
        if self.hands.scoping.is_some() || self.vitals.is_dead() || !self.mode.can_interact() {
            return false;
        }
        let Some((hand, glass)) = self.hand_for_use(slot, world, |s| s.item == Item::SPYGLASS) else {
            return false;
        };
        let off = hand == Hand::Off;
        if self.refuses_item(Some(glass), off, None) {
            return false;
        }
        self.tell_item_used(Some(glass), off, None, true);
        self.hands.scoping = Some((hand, 0));
        self.record(super::events::PlayerEvent::Used(Item::SPYGLASS));
        true
    }

    /// One tick of scoping: releasing use, losing the spyglass or
    /// `USE_DURATION` ticks (`finishUsingItem`) lower it. Returns whether it
    /// was lowered this tick.
    pub fn tick_scoping(&mut self, slot: usize, held: bool) -> bool {
        let Some((hand, ticks)) = self.hands.scoping else { return false };
        let there = match hand {
            Hand::Main => self.inventory.get(slot).is_some_and(|s| s.item == Item::SPYGLASS),
            Hand::Off => self.inventory.offhand.is_some_and(|s| s.item == Item::SPYGLASS),
        };
        let ticks = ticks + 1;
        if !held || !there || self.vitals.is_dead() || ticks >= crate::content::spyglass::USE_DURATION {
            self.hands.scoping = None;
            return true;
        }
        self.hands.scoping = Some((hand, ticks));
        if self.wants(Trigger::UsingItem) {
            self.record(Trigger::UsingItem.item(Stack::new(Item::SPYGLASS, 1)));
        }
        false
    }

    pub fn stop_scoping(&mut self) -> bool {
        self.hands.scoping.take().is_some()
    }

    /// v1.0 final Track F4: `InstrumentItem.use` starts using the horn, in
    /// the hand whose click it is.
    pub(super) fn start_tooting(&mut self) {
        self.hands.tooting = Some((if self.clicks.off { Hand::Off } else { Hand::Main }, 0));
    }

    /// One tick of holding a blown horn up: releasing use, losing the horn
    /// from the hand or its 140-tick use duration lower it.
    pub fn tick_tooting(&mut self, slot: usize, held: bool) {
        let Some((hand, ticks)) = self.hands.tooting else { return };
        let horn = if hand == Hand::Off { self.inventory.offhand } else { self.inventory.get(slot) };
        let there = horn.is_some_and(|s| crate::content::goat_horn::instrument(s.item).is_some());
        let ticks = ticks + 1;
        self.hands.tooting = (held && there && !self.vitals.is_dead() && ticks < crate::content::goat_horn::USE_TICKS)
            .then_some((hand, ticks));
    }

    /// v1.0 final Track F4: a blown goat horn is held up (Java's
    /// `isUsingItem` with `ItemUseAnimation.TOOT_HORN`).
    pub fn tooting(&self) -> bool {
        self.hands.tooting.is_some()
    }

    /// Java's `isScoping`: using a spyglass.
    pub fn scoping(&self) -> bool {
        self.hands.scoping.is_some()
    }

    /// Ticks the spyglass has been up.
    pub fn scoping_ticks(&self) -> u32 {
        self.hands.scoping.map_or(0, |(_, t)| t)
    }

    pub fn stop_blocking(&mut self) {
        self.hands.raised = None;
        self.hands.blocks = None;
        self.hands.ticks = 0;
    }

    /// A shield is held up (Java's `isUsingItem` for a shield), blocking or not yet.
    pub fn shield_raised(&self) -> bool {
        self.hands.raised.is_some()
    }

    /// Java's `isBlocking`: raised for at least [`SHIELD_DELAY`] ticks.
    pub fn blocking(&self) -> bool {
        let delay = match self.hands.blocks {
            Some(Blocks::Own(own)) => own.delay_ticks(),
            _ => SHIELD_DELAY,
        };
        self.hands.raised.is_some() && self.hands.ticks >= delay
    }

    /// Ticks left before a disabled shield can be raised again.
    pub fn shield_cooldown(&self) -> u32 {
        self.hands.cooldown
    }

    /// Share of the disable cooldown left, for the cooldown overlay.
    pub fn shield_cooldown_fraction(&self) -> f32 {
        self.hands.cooldown as f32 / DISABLE_TICKS as f32
    }

    /// An axe hit (`Player.disableShield`): a raised shield is lowered and
    /// cannot be raised for [`DISABLE_TICKS`]. Returns whether it was blocking.
    pub fn disable_shield(&mut self) -> bool {
        self.disable_blocker(0, DISABLE_TICKS as f32 / 20.0)
    }

    /// `BlocksAttacks.disable`: what is raised (in hotbar slot `slot`, or
    /// the off hand) is lowered for `seconds`, scaled by its own
    /// `disable_cooldown_scale`, with its whole cooldown group.
    fn disable_blocker(&mut self, slot: usize, seconds: f32) -> bool {
        if !self.blocking() {
            return false;
        }
        let raised = match self.hands.raised {
            Some(Hand::Off) => self.inventory.offhand,
            _ => self.inventory.get(slot),
        };
        let ticks = match self.hands.blocks {
            Some(Blocks::Own(own)) => own.disabled_ticks(seconds),
            _ => crate::loot_data::number::java_round(seconds * 20.0).max(0) as u32,
        };
        if ticks == 0 {
            return false;
        }
        self.stop_blocking();
        match raised.filter(|s| s.own().is_some_and(|o| o.blocks_attacks.is_some() || o.use_cooldown.is_some())) {
            Some(stack) => self.vitals.cooldowns.start(&stack, ticks),
            None => self.hands.cooldown = ticks,
        }
        true
    }

    /// How much of `amount` what is raised blocks of a hit from `toward`
    /// (`BlocksAttacks.resolveBlockedDamage`).
    pub(super) fn blocked_damage(&self, amount: f32, toward: DVec3) -> f32 {
        if !self.blocking() {
            return 0.0;
        }
        let Some(Blocks::Own(own)) = self.hands.blocks else {
            // Items.SHIELD supplies #bypasses_shield. A custom blocker
            // below has its own (possibly absent) bypass tag.
            let bypasses = self.hands.hit_cause.is_some_and(|cause| cause.is(DamageTag::BypassesShield));
            return if !bypasses && self.shield_faces(toward) { amount } else { 0.0 };
        };
        let kind = self.hands.hit_cause.map_or(DamageType::Generic, |c| c.kind);
        if own.bypassed_by.as_ref().is_some_and(|types| types.holds_damage(kind)) {
            return 0.0;
        }
        own.blocked(kind, amount, self.angle_to(toward))
    }

    /// The horizontal angle between the view and `toward`, in radians.
    fn angle_to(&self, toward: DVec3) -> f64 {
        let flat = DVec3::new(toward.x, 0.0, toward.z).normalize_or_zero();
        let view = self.player.forward().as_dvec3();
        let facing = DVec3::new(view.x, 0.0, view.z).normalize_or_zero();
        flat.dot(facing).clamp(-1.0, 1.0).acos()
    }

    /// Lets a raised shield take an attack of `amount` half hearts from the
    /// horizontal direction `toward` (from this player to the attacker).
    /// Attacks from behind (more than 90 degrees off the view) and ones
    /// without a source are not blocked. Wear and breakage are handled here.
    pub fn shield_intercept(&mut self, slot: usize, amount: f32, toward: DVec3) -> ShieldHit {
        // v1.13 Track 5: a hit a mod refuses never reaches the shield.
        let blocked = if amount > 0.0 { self.blocked_damage(amount, toward) } else { 0.0 };
        if blocked <= 0.0 || self.vitals.mods_refuse_expected(amount) {
            return ShieldHit::default();
        }
        self.apply_block(slot, amount, blocked)
    }

    /// A veto cancels a mob's entire spear contact. Ask about damage
    /// left by a partial block before wearing the shield or awarding the
    /// block. Vitals::hurt reuses that answer when it deals the remainder.
    /// Return the full amount in `left` if nothing blocked the hit.
    pub fn shield_mob_stab(&mut self, slot: usize, amount: f32, toward: DVec3, cause: Cause) -> Option<ShieldHit> {
        self.expect_hit(cause);
        let blocked = self.blocked_damage(amount, toward);
        if blocked > 0.0 && self.vitals.mods_refuse_expected(amount) {
            return None;
        }
        let left = amount - blocked;
        if left > 0.0
            && !self.vitals.refuses_blocked_hit(cause, self.mode.invulnerable(), left)
            && self.vitals.mods_refuse(left, cause)
        {
            return None;
        }
        Some(if blocked > 0.0 {
            self.apply_block(slot, amount, blocked)
        } else {
            ShieldHit { left, ..Default::default() }
        })
    }

    fn apply_block(&mut self, slot: usize, amount: f32, blocked: f32) -> ShieldHit {
        let own = match self.hands.blocks {
            Some(Blocks::Own(own)) => Some(own),
            _ => None,
        };
        let mut hit = ShieldHit { blocked: true, left: amount - blocked, own, ..Default::default() };
        // LivingEntity.hurtServer compares the remainder to lastHurt.
        // Only an accepted block earns the criterion and statistic. A
        // full block starts a zero-damage window here, since it never
        // reaches Vitals::hurt. Wear applies even inside that window.
        let cause = self.hands.hit_cause;
        let accepted = cause.is_none_or(|c| !self.vitals.refuses_blocked_hit(c, self.mode.invulnerable(), hit.left));
        // LivingEntity.hurtServer only calls BlocksAttacks.onBlocked for
        // a fresh hit. A stronger hit inside the window can still count.
        hit.silent_block = !accepted
            || cause.is_some_and(|c| !c.is(DamageTag::BypassesCooldown) && self.vitals.cooling_down().is_some());
        if accepted {
            if let Some(cause) = cause {
                if hit.stopped() {
                    self.vitals.blocked_zero_hit(cause);
                }
                self.report_blocked(cause.kind, amount);
            }
            let tenths = if blocked < f32::MAX { (blocked * 10.0).round() as u32 } else { 0 };
            self.stats.add(super::stats::Custom::DamageBlockedByShield, tenths);
        }
        // `BlocksAttacks.hurtBlockingItem`.
        let hand = self.hands.raised.expect("blocking implies raised");
        let raised = if hand == Hand::Off { self.inventory.offhand } else { self.inventory.get(slot) };
        self.record(super::events::PlayerEvent::Used(raised.map_or(Item::SHIELD, |s| s.item)));
        let disables = std::mem::take(&mut self.hands.disables);
        let points = match own {
            Some(own) => own.wear(blocked).min(u32::from(u16::MAX)) as u16,
            None if blocked >= WEAR_THRESHOLD => 1 + blocked.floor() as u16,
            None => 0,
        };
        if points > 0 && self.mode.is_survival() {
            let cell = match hand {
                Hand::Main => &mut self.inventory.slots[slot],
                Hand::Off => &mut self.inventory.offhand,
            };
            if let Some(s) = cell
                && let Some(most) = s.durability()
            {
                let worn = (0..points).filter(|_| enchant::wears(s.enchants, false, enchant::roll())).count() as u16;
                s.damage = s.damage.saturating_add(worn);
                if s.damage >= most {
                    *cell = None;
                    hit.broke = true;
                }
            }
            if hit.broke {
                self.stop_blocking();
            }
        }
        // `LivingEntity.applyItemBlocking`: a projectile disables nothing.
        if disables > 0.0 {
            hit.disabled = self.disable_blocker(slot, disables);
        }
        hit
    }

    /// Whether a blocking shield ([`Self::blocking`]) faces `toward` (from
    /// this player to the attack's source). A hit straight from above or
    /// below has no horizontal source: not blocked. `DamageReduction.resolve`
    /// blocks up to 90 degrees off the view, the boundary included (v1.0
    /// second gap round R3).
    fn shield_faces(&self, toward: DVec3) -> bool {
        let flat = DVec3::new(toward.x, 0.0, toward.z);
        let view = self.player.forward().as_dvec3();
        let facing = DVec3::new(view.x, 0.0, view.z).normalize_or_zero();
        self.blocking() && flat.length_squared() > 1e-9 && flat.normalize().dot(facing) >= 0.0
    }

    /// v1.0 second gap round R3: [`Self::shield_intercept`] for an attack by
    /// a living attacker whose weapon `disables` blocking
    /// (`LivingEntity.getSecondsToDisableBlocking`: an axe's 5 seconds,
    /// which `Player.blockUsingItem` passes to `BlocksAttacks.disable`):
    /// a mob's axe as much as a player's.
    pub fn shield_intercept_by(&mut self, slot: usize, amount: f32, toward: DVec3, disables: f32) -> ShieldHit {
        // A LAN player's axe marks the hit beforehand ([`Self::axe_incoming`]).
        if disables > 0.0 {
            self.axe_incoming(disables);
        }
        let hit = self.shield_intercept(slot, amount, toward);
        if disables > 0.0 {
            self.axe_incoming(0.0);
        }
        hit
    }

    /// v1.0 second gap round R3: the sounds of a hit this player's shield
    /// stopped, queued at their feet: a broken shield's `item.shield.break`
    /// (its `BREAK_SOUND`, `breakItem`), a disabled one's
    /// `item.shield.break` (`BlocksAttacks.disable`'s `disabled_sound`) and
    /// `item.shield.block` (`onBlocked`).
    pub fn shield_sounds(&self, hit: ShieldHit, entities: &mut crate::entity::Entities) {
        use crate::combat_cues::Cue;
        if !hit.blocked {
            return;
        }
        let at = self.player.pos;
        if hit.broke {
            entities.combat_sound(Cue::ShieldBreak, at);
        }
        if let Some(own) = hit.own {
            let disabled = own.disabled_sound.as_deref().filter(|_| hit.disabled);
            let blocked = own.block_sound.as_deref().filter(|_| !hit.silent_block);
            for sound in [disabled, blocked].into_iter().flatten() {
                entities.named_sound(sound, at);
            }
            return;
        }
        if hit.disabled {
            entities.combat_sound(Cue::ShieldBreak, at);
        }
        if !hit.silent_block {
            entities.combat_sound(Cue::ShieldBlock, at);
        }
    }

    /// v1.0 second gap round R3: `blockedByItem` of a hoglin or zoglin whose
    /// attack this player's shield stopped: `HoglinBase.throwTarget` tosses
    /// the player all the same (other attackers push nothing on a full block).
    pub fn thrown_while_blocking(&mut self, hit: &knockback::Hit, jitter: &mut dyn FnMut() -> f64) {
        if hit.throw.is_none() {
            return;
        }
        let toss = knockback::Hit { pushes: [None, None], punch: None, throw: hit.throw };
        let resistance = f64::from(self.knockback_resistance());
        let motion = toss.apply(self.player.vel / knockback::TICK_RATE, resistance, self.player.on_ground, jitter);
        self.player.vel = motion * knockback::TICK_RATE;
    }

    /// `ENTITY_HURT_PLAYER` for a blocked hit, including zero-damage projectiles.
    pub(super) fn report_blocked(&mut self, kind: DamageType, dealt: f32) {
        let blow = Some(Blow { blocked: true, dealt, ..Blow::new(kind.id(), "") });
        self.record(Fact { blow, ..Trigger::EntityHurtPlayer.fact() });
    }

    /// Marks the next attack on this player as one that disables blocking for
    /// some seconds (an axe's 5), or clears the mark (0) once the attack has
    /// been resolved.
    pub fn axe_incoming(&mut self, seconds: f32) {
        self.hands.disables = seconds;
    }

    /// Swap-item-with-offhand: also ends whatever the hands were doing.
    pub fn swap_hands(&mut self, slot: usize) -> bool {
        if !self.mode.can_interact() || slot >= HOTBAR_SLOTS || self.vitals.is_dead() || self.sleeping.is_some() {
            return false;
        }
        self.cancel_consumption();
        self.cancel_draw();
        self.stop_blocking();
        self.inventory.swap_offhand(slot);
        true
    }

    /// `LivingEntity.checkTotemDeathProtection`: a lethal hit that left the
    /// player dead is undone by a totem of undying in either hand (main
    /// hand first). The totem is used up; health is 1 half heart with
    /// Regeneration II 45 s, Absorption II 5 s and Fire Resistance 40 s.
    /// `#bypasses_invulnerability` damage (the void, `/kill`) bypasses it.
    /// Returns whether it saved the player.
    pub fn totem_saves(&mut self, slot: usize) -> bool {
        if !self.vitals.is_dead() || self.vitals.killed_by().is_some_and(|t| t.is(DamageTag::BypassesInvulnerability)) {
            return false;
        }
        let saves = |s: Stack| s.death_protection().is_some();
        let hand = if self.inventory.get(slot).is_some_and(saves) {
            &mut self.inventory.slots[slot]
        } else {
            &mut self.inventory.offhand
        };
        let Some(totem) = hand.filter(|s| saves(*s)) else { return false };
        // Creative keeps nothing to lose; one of the stack is used up.
        *hand = (totem.count > 1).then(|| Stack { count: totem.count - 1, ..totem });
        self.record(super::events::PlayerEvent::Used(totem.item));
        self.record(Trigger::UsedTotem.item(totem));
        self.vitals.death = None;
        self.vitals.killer = None;
        self.vitals.use_totem();
        self.hands.saved_by = Some(Stack { count: 1, ..totem });
        self.vitals.health = 1.0;
        // v1.14 Track 6: `DeathProtection.applyEffects` of its own.
        if let Some(Protection::Own(effects)) = totem.death_protection() {
            // Instant Damage among them falls inside the lethal hit's own
            // immunity.
            let _ = self.apply_effects(effects, crate::enchant::roll());
            return true;
        }
        self.vitals.effects.clear();
        for (effect, amplifier, ticks) in
            [(Effect::Regeneration, 1, 900), (Effect::Absorption, 1, 100), (Effect::FireResistance, 0, 800)]
        {
            self.vitals.apply_effect(effect, amplifier, ticks);
        }
        self.vitals.extinguish();
        true
    }

    /// v1.14: the stack whose `death_protection` last saved this player
    /// (`ClientPacketListener.findTotem`), for the view it spins up over.
    pub fn saved_by(&self) -> Option<Stack> {
        self.hands.saved_by
    }

    /// v1.14: the same on a LAN guest, whose host tells.
    pub fn set_saved_by(&mut self, stack: Option<Stack>) {
        self.hands.saved_by = stack;
    }

    /// Java 26.4.1 `LivingEntity.isUsingItem` for the player's own actions.
    /// A spyglass and a spear occupy a hand even without slowing movement.
    pub fn has_active_use(&self) -> bool {
        self.consuming()
            || self.drawing()
            || self.shield_raised()
            || self.scoping()
            || self.brushing()
            || self.bundle_in_use()
            || self.tooting()
    }

    /// Keep the chosen hand while eating, even if a cooldown ends or it
    /// starts raining. `held_meal` excludes competing uses in either hand.
    fn meal_for_use(&self, slot: usize, world: &World) -> Result<(Hand, Meal), &'static str> {
        if self.hands.eating_off {
            return self.held_meal(slot, Hand::Off).map(|meal| (Hand::Off, meal));
        }
        let main = self.held_meal(slot, Hand::Main);
        if main.is_err()
            && let Ok(meal) = self.held_meal(slot, Hand::Off)
            && !self.main_holds_use(slot, world)
        {
            return Ok((Hand::Off, meal));
        }
        main.map(|meal| (Hand::Main, meal))
    }

    /// [`PlayerSession::tick_consumption`] that falls back to the off-hand
    /// when the main hand holds nothing to eat or drink, as Java's use does.
    /// The hand chosen at the start stays chosen until the use ends.
    pub fn tick_consumption_either(
        &mut self,
        slot: usize,
        active: bool,
        world: &World,
        entities: &mut crate::entity::Entities,
    ) -> Result<super::consumption::Step, &'static str> {
        if !active || self.meal_for_use(slot, world)?.0 == Hand::Main {
            self.hands.eating_off = false;
            return self.tick_consumption(slot, active, entities);
        }
        self.inventory.swap_offhand(slot);
        self.clicks.off = true;
        let result = self.tick_consumption(slot, active, entities);
        self.clicks.off = false;
        self.inventory.swap_offhand(slot);
        self.hands.eating_off = result.is_ok() && self.consuming();
        result
    }

    /// [`PlayerSession::consumption_duration`] for whichever hand would be used.
    pub fn consumption_duration_either(&self, slot: usize, world: &World) -> Result<u32, &'static str> {
        self.meal_for_use(slot, world).map(|(_, meal)| meal.ticks)
    }

    /// Whether the active consumption is using the off-hand (`eating_off`).
    pub fn consuming_offhand(&self) -> bool {
        self.hands.eating_off
    }

    /// v1.8 Track 3: `LivingEntity.getUseItem` with the ticks it has been
    /// used and `ItemStack.getUseDuration` (a consumable's ticks; 72000 for
    /// a bow, crossbow, trident, spear or shield; 1200 a spyglass; 200 a
    /// brush; 140 a goat horn), which a resource pack's item models read
    /// (`using_item`, `use_duration`, `use_cycle`, `crossbow/pull`).
    pub fn item_in_use(&self, selected: usize) -> Option<(Stack, u32, u32)> {
        let (slot, used, duration) = self.use_slot(selected)?;
        let stack = if slot == OFFHAND { self.inventory.offhand } else { self.inventory.get(slot) }?;
        Some((stack, used, duration))
    }

    /// The slot of the item in use (`OFFHAND` for the off-hand's), the ticks
    /// so far and its use duration.
    fn use_slot(&self, selected: usize) -> Option<(usize, u32, u32)> {
        let hand = |h: Hand| if h == Hand::Off { OFFHAND } else { selected };
        if let Some(u) = self.hands.shown {
            return Some((if u.off { OFFHAND } else { selected }, u.ticks, u.duration));
        }
        Some(if let Some(slot) = self.drawing_slot() {
            (slot, self.draw_ticks().unwrap_or(0), 72_000)
        } else if let Some((slot, used)) = self.weapon_use() {
            (slot, used, 72_000)
        } else if let Some((slot, used, duration)) = self.consumption_use() {
            (if self.hands.eating_off { OFFHAND } else { slot }, used, duration)
        } else if let Some(h) = self.hands.raised {
            (hand(h), self.hands.ticks, 72_000)
        } else if let Some((h, used)) = self.hands.scoping {
            (hand(h), used, 1200)
        } else if let Some((slot, off, used)) = self.brush_use() {
            (if off { OFFHAND } else { slot }, used, 200)
        } else if let Some((slot, off, used)) = self.bundle_in_hand() {
            (if off { OFFHAND } else { slot }, used, super::bundles::USE_TICKS)
        } else {
            let (h, used) = self.hands.tooting?;
            (hand(h), used, crate::content::goat_horn::USE_TICKS)
        })
    }

    /// v1.14 Track 7: the item in use as the hands draw it: Java's
    /// `isUsingItem` with `getUseItemRemainingTicks`, `getUsedItemHand` and
    /// the item's `ItemUseAnimation`.
    pub fn using(&self, selected: usize) -> Option<Using> {
        if self.hands.shown.is_some() {
            return self.hands.shown;
        }
        let (slot, used, duration) = self.use_slot(selected)?;
        let stack = if slot == OFFHAND { self.inventory.offhand } else { self.inventory.get(slot) }?;
        Using::new(&stack, slot == OFFHAND, used, duration)
    }

    /// v1.14 Track 7: what the host says this player is using, on a LAN
    /// guest, whose own copy of a player runs none of these uses.
    pub fn show_using(&mut self, using: Option<Using>) {
        self.hands.shown = using;
    }

    /// Whether either hand would start holding up an item (`CONSUME`).
    pub fn held_up_by_use(&self, selected: usize, world: &World, sneaking: bool) -> bool {
        matches!(
            self.predict_use(selected, world, sneaking, None),
            PredictedUse::Hold { .. } | PredictedUse::Eat { .. }
        )
    }

    /// The guest predicts the swing before the host answers. Locally, use
    /// the actual click result first, and consult this only if it passed.
    pub fn use_swing_hand(&self, selected: usize, world: &World, sneaking: bool) -> Option<Hand> {
        match self.predict_use(selected, world, sneaking, None) {
            PredictedUse::Swing(hand) => Some(hand),
            PredictedUse::Pass => Some(Hand::Main),
            PredictedUse::Hold { .. } | PredictedUse::Eat { .. } | PredictedUse::Unavailable => None,
        }
    }

    /// The host's shield disable timer for the guest's next use prediction.
    /// Unlike other built-in cooldowns it lives in the hands, outside vitals.
    pub fn show_shield_cooldown(&mut self, ticks: u32) {
        self.hands.cooldown = ticks;
    }

    /// The same choice for a guest's arm and movement. An active use keeps
    /// its hand even if the other hand becomes ready.
    pub fn predict_use(&self, selected: usize, world: &World, sneaking: bool, eating: Option<Hand>) -> PredictedUse {
        if self.player.hands_busy || self.vitals.is_dead() || self.sleeping.is_some() || !self.mode.can_interact() {
            return PredictedUse::Unavailable;
        }
        let bite = |hand| self.held_meal(selected, hand).ok().map(|meal| PredictedUse::Eat { hand, drink: meal.drink });
        // Only a locally running use owns the hand here. A guest's shown
        // pose can predate a release and a new press, so the guest tracks
        // the acknowledged use and subsequent inputs itself.
        if self.has_active_use() {
            let Some(active) = self.using(selected) else { return PredictedUse::Unavailable };
            let hand = if active.off { Hand::Off } else { Hand::Main };
            return if self.consuming() {
                bite(hand).unwrap_or(PredictedUse::Unavailable)
            } else {
                PredictedUse::Hold { hand, animation: active.animation }
            };
        }
        if let Some(hand) = eating {
            return bite(hand).unwrap_or(PredictedUse::Unavailable);
        }
        if self.block_takes_use(selected, world, sneaking) {
            return PredictedUse::Swing(Hand::Main);
        }
        // Keep the existing empty-click animation unless an item refused
        // use. A later success always chooses its own hand.
        let mut fallback = PredictedUse::Pass;
        for (slot, hand) in [(selected, Hand::Main), (OFFHAND, Hand::Off)] {
            let Some(stack) = self.inventory.get(slot) else { continue };
            if self.item_cooling_down(slot) {
                fallback = PredictedUse::Unavailable;
                continue;
            }
            // A bundle starts using with SUCCESS. A water bottle can act
            // on the block before it can be drunk.
            if crate::content::bundle::is_bundle(stack.item) || self.water_potion_makes_mud(slot, world) {
                return PredictedUse::Swing(hand);
            }
            if let Some(acts) = self.tool_swing(selected, &stack, world, sneaking) {
                if acts {
                    return PredictedUse::Swing(hand);
                }
                fallback = PredictedUse::Unavailable;
            }
            if self.stack_holds_use(slot, &stack, world, sneaking) {
                return bite(hand)
                    .unwrap_or_else(|| PredictedUse::Hold { hand, animation: UseAnimation::of_stack(&stack) });
            }
            // Full hunger, a trident that cannot charge, or a brush
            // without a target all pass without a swing of their own.
            if matches!(stack.item, crate::weapons::TRIDENT | Item::BRUSH)
                || crate::content::consumption::meal(&stack).is_some()
            {
                fallback = PredictedUse::Unavailable;
            } else if let Some(acts) = self.swings_on_use(selected, &stack, world) {
                if acts {
                    return PredictedUse::Swing(hand);
                }
                fallback = PredictedUse::Unavailable;
            }
        }
        fallback
    }

    /// Immediate uses. A missed block use passes to the next hand. A
    /// passive item (`None`) still allows the ordinary empty-click gesture.
    fn swings_on_use(&self, selected: usize, stack: &Stack, world: &World) -> Option<bool> {
        use crate::{content::fireworks::FIREWORK_ROCKET, entity::crystal::END_CRYSTAL};
        let item = stack.item;
        if stack.equip_piece().is_some()
            || crate::entity::thrown::Kind::from_item(item).is_some()
            || item.as_splash_potion().is_some()
            || item == FIREWORK_ROCKET && self.player.fall_flying
            || matches!(
                item,
                Item::ENDER_PEARL
                    | Item::EYE_OF_ENDER
                    | Item::FISHING_ROD
                    | Item::LINGERING_POTION
                    | Item::WRITABLE_BOOK
                    | Item::WRITTEN_BOOK
                    | Item::MAP
            )
        {
            return Some(true);
        }
        if matches!(item, Item::BUCKET | Item::GLASS_BOTTLE) {
            use crate::world::{bubble, scaffolding::POWDER_SNOW, waterlog};
            // BucketItem and BottleItem trace sources, including water
            // above the block the ordinary crosshair points at.
            let hit = world.raycast_sources(self.player.eye(), self.player.forward().as_dvec3(), self.block_reach());
            return Some(hit.is_some_and(|(pos, _)| {
                if !world.border.contains_block(pos) {
                    return false;
                }
                let Some(b) = world.get_block(pos) else { return false };
                if item == Item::GLASS_BOTTLE {
                    return waterlog::holds_source(b);
                }
                self.may_use_item_on_at(Some(*stack), world, pos)
                    && (matches!(b, Block::WATER | Block::LAVA | POWDER_SNOW)
                        || bubble::is_column(b)
                        || waterlog::wet(b.0))
            }));
        }
        if crate::entity::decor::Kind::from_item(item).is_some()
            || crate::entity::minecart::CartKind::from_item(item).is_some()
            || crate::survival_items::bucket::handles(item)
            || matches!(
                item,
                Item::FLINT_AND_STEEL | Item::FIRE_CHARGE | Item::BONE_MEAL | FIREWORK_ROCKET | END_CRYSTAL
            )
        {
            return Some(self.use_target(selected, stack, world).is_some());
        }
        if crate::content::spawn_egg::spawns(item).is_some() {
            return Some(
                self.use_target(selected, stack, world).is_some()
                    || world
                        .raycast_sources(self.player.eye(), self.player.forward().as_dvec3(), self.block_reach())
                        .is_some_and(|(pos, _)| {
                            matches!(world.get_block(pos), Some(Block::WATER | Block::LAVA))
                                && self.may_use_item_on_at(Some(*stack), world, pos)
                        }),
            );
        }
        (item.places().is_some() || item.bed_color().is_some()).then(|| self.placement_swing(selected, stack, world))
    }

    /// Both hands use the main hand's pick, but Adventure checks the
    /// `can_place_on` of the stack actually used.
    fn use_target(&self, selected: usize, stack: &Stack, world: &World) -> Option<(IVec3, IVec3, Block)> {
        let (pos, face) = self.block_target_with(world, selected)?;
        if !world.border.contains_block(pos)
            || self.spawn_protects(pos)
            || !self.may_use_item_on_at(Some(*stack), world, pos)
        {
            return None;
        }
        Some((pos, face, world.get_block(pos)?))
    }

    /// `place_held` passes while riding or on a miss. For a full cube we
    /// can also reject an occupied cell without constructing a placed state.
    fn placement_swing(&self, selected: usize, stack: &Stack, world: &World) -> bool {
        if self.player.vehicle.is_some() {
            return false;
        }
        let Some((pos, face, clicked)) = self.use_target(selected, stack, world) else { return false };
        let Some(block) = stack.item.places() else { return true };
        if block.is_game_master_block() && !self.can_use_game_master_blocks() {
            return false;
        }
        if !block.is_opaque() {
            return true;
        }
        let at = if clicked.is_replaceable() { pos } else { pos + face };
        world.contains_y(at.y)
            && world.get_block(at).is_some_and(Block::is_replaceable)
            && !self.player.intersects_block(at)
    }

    /// Read-only counterpart of the tool cases in `use_item_on`. A tool
    /// that passes leaves the other hand free, including on a miss.
    fn tool_swing(&self, selected: usize, stack: &Stack, world: &World, sneaking: bool) -> Option<bool> {
        use crate::{
            datapack::game_tags::{BlockTag, block_or},
            item::ToolKind::{Axe, Hoe, Shovel},
            world::{
                copper, copper_golem_statue, nether_biome_blocks as nether, overworld_blocks as ob, plant_ages, snowy,
                wood,
            },
        };
        let tool = stack.item.as_tool().map(|(kind, _)| kind);
        if !matches!(tool, Some(Axe | Hoe | Shovel)) && !matches!(stack.item, Item::SHEARS | Item::HONEYCOMB) {
            return None;
        }
        let Some((pos, face, block)) = self.use_target(selected, stack, world) else { return Some(false) };
        let open = || face != IVec3::NEG_Y && world.get_block(pos + IVec3::Y).is_some_and(Block::in_air_tag);
        Some(match tool {
            Some(Hoe) => {
                block == ob::ROOTED_DIRT
                    || open()
                        && (block == ob::COARSE_DIRT
                            || block_or(BlockTag::TurnsIntoFarmland, block, || {
                                matches!(block, Block::GRASS | Block::SNOWY_GRASS | Block::DIRT_PATH | Block::DIRT)
                            }))
            }
            Some(Shovel) => {
                open()
                    && block_or(BlockTag::TurnsIntoDirtPath, block, || {
                        matches!(
                            snowy::with_snowy(block, false),
                            Block::GRASS | Block::DIRT | ob::PODZOL | ob::COARSE_DIRT | ob::MYCELIUM | ob::ROOTED_DIRT
                        )
                    })
            }
            Some(Axe) => {
                nether::stripped(block).or_else(|| wood::stripped(block)).is_some()
                    || copper::state(block)
                        .is_some_and(|c| c.family.weathers() && (c.waxed || c.stage.previous().is_some()))
                    || copper_golem_statue::decode(block).is_some_and(|s| s.scrape().is_some())
            }
            _ if stack.item == Item::HONEYCOMB => {
                copper::state(block).is_some_and(|c| c.family.weathers() && !c.waxed)
                    || copper_golem_statue::decode(block).is_some_and(|s| s.wax().is_some())
            }
            _ => {
                block == Block::PUMPKIN && !sneaking
                    || plant_ages::head(block.canonical()).is_some_and(|(_, age)| age < plant_ages::MAX_AGE)
                    || nether::Vine::of(block).is_some_and(|(_, age)| age.is_some_and(|a| a < nether::VINE_MAX_AGE))
            }
        })
    }

    /// v1.14 Track 7: looking through a spyglass, on a LAN guest too (Java's
    /// `isScoping`, for the view). Only the spyglass does this, not whatever
    /// is used with its animation.
    pub fn view_scoping(&self, selected: usize) -> bool {
        self.view_scoping_ticks(selected).is_some()
    }

    /// v1.14 Track 7: ticks the spyglass looked through has been up.
    pub fn view_scoping_ticks(&self, selected: usize) -> Option<u32> {
        let (stack, used, _) = self.item_in_use(selected)?;
        (stack.item == Item::SPYGLASS).then_some(used)
    }

    /// v1.14 Track 6: what an eat or drink would use right now
    /// ([`Self::consumable_in_hands`]), as its consumable has it.
    pub fn meal_in_hands(&self, slot: usize, world: &World) -> Option<Meal> {
        self.meal_for_use(slot, world).ok().map(|(_, meal)| meal)
    }

    /// The item an eat or drink would use right now: the main hand's if it
    /// can be consumed, else the off-hand's.
    pub fn consumable_in_hands(&self, slot: usize, world: &World) -> Option<Item> {
        self.meal_in_hands(slot, world).map(|meal| meal.item)
    }
}

#[cfg(test)]
mod tests;
