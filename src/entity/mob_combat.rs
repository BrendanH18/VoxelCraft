//! MOB-02d (v0.15 Track A): what a mob's equipment does in a fight, after
//! Java 26.3 `Mob` and `LivingEntity`.
//!
//! - The main-hand item's `ATTACK_DAMAGE` modifier adds to the mob's attack
//!   damage attribute, its Sharpness to the hit (`EnchantmentHelper.
//!   modifyDamage`; Smite and Bane of Arthropods against a mob that is
//!   sensitive to them, with Bane's Slowness), its Knockback to `getKnockback` and its Fire Aspect sets
//!   the target alight (`doPostAttackEffects`), all in `Mob.doHurtTarget`.
//! - Worn humanoid armor counts in `getDamageAfterArmorAbsorb` and its
//!   protection enchantments in `getDamageAfterMagicAbsorb`. Mobs' armor
//!   takes no wear (`LivingEntity.hurtArmor` is empty).
//! - `CanPickUpLoot`: `Mob.aiStep`'s looting pass under `mobGriefing`, with
//!   `pickUpItem`, `equipItemIfPossible`, `canReplaceCurrentItem` and the
//!   kinds' `wantsToPickUp` and preferred weapons.
//!
//! The constants are checked against `tests/fixtures/java/26.3/illagers.json`
//! (`mob_combat`).
use glam::DVec3;

use super::equipment::Slot;
use super::{Entities, EntityEvent, Mob, MobKind};
use crate::enchant::{Creature, Enchantment};
use crate::inventory::Stack;
use crate::item::Item;
use crate::simulation::damage::{Cause, DamageTag, DamageType};

/// The damage type of a melee hit from a mob or player (`mob_attack`),
/// which armor and Protection reduce.
pub const ATTACK_CAUSE: Cause = Cause::new(DamageType::MobAttack, "was slain by a mob");
/// `Mob.ITEM_PICKUP_REACH`: the box a mob picks items up from grows this
/// much on each axis.
pub const PICKUP_REACH: [f64; 3] = [1.0, 0.0, 1.0];
/// `Zombie` and `AbstractSkeleton.finalizeSpawn`: `CanPickUpLoot` with
/// chance `0.55 * specialMultiplier`.
pub const CAN_PICK_UP_LOOT_CHANCE: f32 = 0.55;
/// `equipItemIfPossible`: the replaced item drops if
/// `max(nextFloat() - 0.1, 0) < dropChance`.
pub const REPLACE_DROP_OFFSET: f32 = 0.1;

impl Mob {
    /// The main-hand stack, if any.
    pub fn main_hand(&self) -> Option<Stack> {
        self.equipment.main_hand().copied()
    }

    /// v1.0 second gap round R3: the weapon this mob holds in its main hand
    /// (`getWeaponItem`): its equipment's (a piglin's or brute's too since
    /// R12b), or a zombified piglin's own weapon, which it keeps apart.
    pub fn weapon_item(&self) -> Option<Item> {
        self.main_hand().map(|s| s.item).or_else(|| self.held.and_then(|w| w.item()))
    }

    /// v1.1 Track 3: `ProjectileUtil.getWeaponHoldingHand(mob, CROSSBOW)`
    /// finds one: the crossbow a pillager or piglin shoots with
    /// (`CrossbowAttackMob.performCrossbowAttack`), in either hand.
    pub fn holds_crossbow(&self) -> bool {
        let is = |i: Item| i == Item::CROSSBOW || i == Item::CHARGED_CROSSBOW;
        self.weapon_item().is_some_and(is) || self.equipment.get(Slot::OffHand).is_some_and(|s| is(s.item))
    }

    /// v1.0 second gap round R3: `LivingEntity.getSecondsToDisableBlocking`
    /// is above zero: the main-hand weapon has a `Weapon` component whose
    /// `disable_blocking_for_seconds` is set, which in 26.3 only the axes'
    /// (`Item.Properties.axe`, 5 seconds) is. A vindicator's iron axe, a
    /// piglin brute's golden axe and any axe a mob picked up disable the
    /// shield they hit.
    pub fn disables_blocking(&self) -> f32 {
        self.main_hand().map_or(0.0, |s| s.disables_blocking_for())
    }

    /// What the main-hand weapon adds to a melee hit: its attack damage
    /// modifier (the player's attack damage with it, less the player's
    /// base 1) and Sharpness. Smite and Bane of Arthropods depend on the
    /// target, so a mob target's kind adds them when the hit lands
    /// (`Entities::resolve_mob_hits`, v1.0 gap Track 1); players are
    /// sensitive to neither.
    pub fn weapon_attack_bonus(&self) -> f32 {
        let Some(stack) = self.main_hand() else { return 0.0 };
        // v1.14 Track 6: a stack's own modifiers are the mob's attribute's
        // (`Mob::sync_gear`), and the item's then don't count.
        let modifier = crate::mining::attack_damage(stack.stat_item()) - 1.0;
        modifier + crate::enchant::damage_bonus(stack.active_enchants(), Creature::Other)
    }

    /// The main-hand weapon's Knockback level, which `getKnockback` adds to
    /// the attack knockback attribute.
    pub fn weapon_knockback_level(&self) -> u32 {
        self.main_hand().map_or(0, |s| u32::from(s.active_enchants().level(Enchantment::Knockback)))
    }

    /// Seconds of fire the main-hand weapon's Fire Aspect sets on a target it
    /// hurts (4 per level).
    pub fn weapon_fire_seconds(&self) -> f32 {
        self.main_hand().map_or(0.0, |s| 4.0 * f32::from(s.active_enchants().level(Enchantment::FireAspect)))
    }

    /// v1.14 Track 6: `LivingEntity.detectEquipmentUpdates` for the stacks
    /// with `attribute_modifiers` of their own. Nothing is looked at in a
    /// mob that wears and holds nothing.
    pub(super) fn sync_gear(&mut self) {
        if self.attributes.is_none()
            && self.equipment.is_empty()
            && self.worn(Slot::Body).is_none()
            && self.worn(Slot::Saddle).is_none()
        {
            return;
        }
        // Wolves and mounts keep their body armor outside `equipment`.
        let previous = self.attributes.take();
        let worn = Slot::ALL.map(|slot| self.worn(slot));
        if previous.is_none() && !worn.iter().flatten().any(|s| s.own_modifiers().is_some()) {
            return;
        }
        let mut attributes = previous.unwrap_or_default();
        let changed = attributes.wear(worn);
        self.attributes = (!attributes.is_empty()).then_some(attributes);
        if changed {
            self.health = self.health.min(self.max_health());
        }
    }

    /// The worn humanoid armor stacks (head, chest, legs, feet).
    pub(crate) fn worn_stacks(&self) -> [Option<Stack>; 4] {
        [Slot::Head, Slot::Chest, Slot::Legs, Slot::Feet].map(|slot| {
            self.equipment.get(slot).copied().filter(|s| s.as_armor().is_some_and(|(p, _)| Slot::of_piece(p) == slot))
        })
    }

    /// `Warden.ignoreExplosion` skips both the hurt and the push. Debug
    /// exhibits stay fixed on their grid.
    pub(super) fn ignores_explosion(&self) -> bool {
        !self.alive() || self.exhibit || self.warden.as_ref().is_some_and(|w| w.digging_or_emerging())
    }

    /// `Entity.isPushedByExplosions` exempts passengers from the impulse
    /// alone. Full resistance also leaves the current motion untouched.
    pub(super) fn explosion_push_resistance(&self) -> Option<f64> {
        if self.riding.is_some() {
            return None;
        }
        let resistance = self.explosion_knockback_resistance();
        (resistance < 1.0).then_some(resistance)
    }

    /// `ServerExplosion.hurtEntities` reads a separate attribute. Blast
    /// Protection adds 0.15F per level in every armor slot, including BODY.
    pub(super) fn explosion_knockback_resistance(&self) -> f64 {
        let armor: f64 = Slot::ALL
            .into_iter()
            .filter(|slot| slot.is_armor())
            .filter_map(|slot| self.worn(slot))
            .map(|s| f64::from(0.15 * f32::from(s.active_enchants().level(Enchantment::BlastProtection))))
            .sum();
        let base = armor + self.sulfur_resistance_modifier();
        self.with_attribute_changes("explosion_knockback_resistance", base).clamp(0.0, 1.0)
    }

    /// The `ARMOR` and `ARMOR_TOUGHNESS` the worn humanoid armor adds.
    pub fn worn_armor(&self) -> (u32, f32) {
        let (points, toughness) = self
            .worn_stacks()
            .iter()
            .flatten()
            .filter_map(|s| s.as_armor())
            .fold((0, 0.0), |(p, t), (piece, m)| (p + u32::from(m.defense(piece)), t + m.toughness()));
        if self.attributes.is_none() {
            return (points, toughness);
        }
        (
            self.with_attribute_changes("armor", f64::from(points)).floor() as u32,
            self.with_attribute_changes("armor_toughness", f64::from(toughness)) as f32,
        )
    }
}

/// `getDamageAfterArmorAbsorb` with the worn humanoid armor: `cause`s that
/// bypass armor keep their amount.
pub fn after_worn_armor(m: &Mob, amount: f32, cause: Cause) -> f32 {
    let (points, toughness) = m.worn_armor();
    if cause.is(DamageTag::BypassesArmor) || points == 0 && toughness == 0.0 {
        return amount;
    }
    crate::simulation::survival::armor_reduce_with(amount, points, toughness, m.armor_effectiveness)
}

/// `LivingEntity.getEquipmentSlotForItem` for a `kind`: what is worn goes
/// in its slot, anything else in the main hand.
pub fn slot_for(kind: MobKind, stack: &Stack) -> Slot {
    let piece = match stack.own() {
        None => stack.item.wear_slot(),
        Some(_) => stack.wear_slot_of(&crate::entity::draw_distance::java_name(kind)),
    };
    piece.map_or(Slot::MainHand, Slot::of_piece)
}

/// `getApproximateAttributeWith` of a stack whose own modifiers take the
/// place of its item's: what they add to `attribute` in `slot`.
fn own_attribute(stack: &Stack, attribute: &str, slot: Slot) -> Option<f32> {
    let own = stack.own_modifiers()?;
    let adds = own.iter().filter(|m| {
        m.attribute == attribute && m.slot.holds(slot) && m.operation == super::attributes::Operation::AddValue
    });
    Some(adds.map(|m| m.amount as f32).sum())
}

/// `getPreferredWeaponType`: `#pillager_preferred_weapons`,
/// `#skeleton_preferred_weapons`, `#drowned_preferred_weapons` and
/// `#piglin_preferred_weapons` and (Java 26.4, v1.10 Track 7)
/// `#frostbite_preferred_weapons`; no others.
pub fn prefers(kind: MobKind, item: Item) -> Option<bool> {
    use crate::datapack::game_tags::{ItemTag as T, item_or};
    let item = item.unloaded();
    Some(match kind {
        MobKind::Pillager => item_or(T::PillagerPreferredWeapons, item, || item == Item::CROSSBOW),
        // Parched inherits AbstractSkeleton's tag. WitherSkeleton overrides it with null.
        k if k.is_bow_skeleton() => item_or(T::SkeletonPreferredWeapons, item, || item == Item::BOW),
        MobKind::Drowned => item_or(T::DrownedPreferredWeapons, item, || item == crate::weapons::TRIDENT),
        MobKind::Piglin => item_or(T::PiglinPreferredWeapons, item, || {
            item == Item::CROSSBOW || item == crate::weapons::spear(crate::item::Tier::Gold)
        }),
        MobKind::Frostbite => item_or(T::FrostbitePreferredWeapons, item, || super::frostbite::is_ice_ball(item)),
        _ => return None,
    })
}

/// `getApproximateAttributeWith(stack, ATTACK_DAMAGE, MAINHAND)` less the
/// shared base: the item's attack damage modifier.
pub(crate) fn attack_modifier(stack: &Stack) -> f32 {
    own_attribute(stack, "attack_damage", Slot::MainHand)
        .unwrap_or_else(|| crate::mining::attack_damage(Some(stack.item)) - 1.0)
}

/// The `ARMOR` and `ARMOR_TOUGHNESS` a stack gives in `slot`.
fn armor_in(stack: &Stack, slot: Slot) -> (f32, f32) {
    if let Some(armor) = own_attribute(stack, "armor", slot) {
        return (armor, own_attribute(stack, "armor_toughness", slot).unwrap_or(0.0));
    }
    match stack.item.as_armor() {
        Some((piece, m)) if Slot::of_piece(piece) == slot => (f32::from(m.defense(piece)), m.toughness()),
        _ => (0.0, 0.0),
    }
}

/// `Mob.canReplaceEqualItem`: more enchantments, then less damage, then a
/// custom name over none.
pub fn can_replace_equal(new: &Stack, current: &Stack) -> bool {
    let (n, c) = (new.enchants.iter().count(), current.enchants.iter().count());
    if n != c {
        return n > c;
    }
    if new.damage != current.damage {
        return new.damage < current.damage;
    }
    new.name.as_str().is_some() && current.name.as_str().is_none()
}

/// `Mob.canReplaceCurrentItem` (and the drowned's refusal to give up a
/// nautilus shell): an empty slot takes anything; armor compares defense,
/// then toughness; the main hand compares the preferred weapon type, then
/// attack damage; ties fall to [`can_replace_equal`]. Armor under Curse of
/// Binding stays.
pub fn can_replace(kind: MobKind, new: &Stack, current: Option<&Stack>, slot: Slot) -> bool {
    let Some(current) = current else { return true };
    if kind == MobKind::Drowned && current.item == Item::NAUTILUS_SHELL {
        return false;
    }
    if slot.is_armor() {
        if current.enchants.has(Enchantment::BindingCurse) {
            return false;
        }
        let (nd, nt) = armor_in(new, slot);
        let (cd, ct) = armor_in(current, slot);
        return if nd != cd {
            nd > cd
        } else if nt != ct {
            nt > ct
        } else {
            can_replace_equal(new, current)
        };
    }
    if slot != Slot::MainHand {
        return false;
    }
    compare_weapons(new, current, |item| prefers(kind, item) == Some(true))
}

/// `Mob.compareWeapons` uses the mob's preferred weapon tag before
/// comparing damage. Piglins also need the mob's age to choose that tag.
pub(super) fn compare_weapons(new: &Stack, current: &Stack, preferred: impl Fn(Item) -> bool) -> bool {
    let (np, cp) = (preferred(new.item), preferred(current.item));
    if np != cp {
        return np;
    }
    let (n, c) = (attack_modifier(new), attack_modifier(current));
    if n != c { n > c } else { can_replace_equal(new, current) }
}

/// `wantsToPickUp` (`canHoldItem` for the rest): zombies refuse glow ink
/// sacs, drowned and skeletons spears, and a riding baby zombie eggs.
/// Wither skeletons also refuse `#wither_skeleton_disliked_weapons`.
pub fn wants(kind: MobKind, item: Item, baby: bool, riding: bool) -> bool {
    use crate::datapack::game_tags::{ItemTag, item_or};
    match kind {
        // R12b: `PiglinBrute.wantsToPickUp`: golden axes only.
        MobKind::PiglinBrute => item == Item::tool(crate::item::ToolKind::Axe, crate::item::Tier::Gold),
        k if k.is_bow_skeleton() || matches!(k, MobKind::Drowned | MobKind::WitherSkeleton) => {
            let item = item.unloaded();
            !item_or(ItemTag::Spears, item, || crate::weapons::is_spear(item))
                && !(k == MobKind::WitherSkeleton
                    && item_or(ItemTag::WitherSkeletonDislikedWeapons, item, || {
                        matches!(item, Item::BOW | Item::CROSSBOW)
                    }))
        }
        k if k.is_zombie() => item != Item::GLOW_INK_SAC && !(baby && riding && item == Item::EGG),
        _ => true,
    }
}

/// `Mob.equipItemIfPossible` on `m` for `stack`: the slot it goes in, or
/// `None` when the mob doesn't take it. An armor piece the slot won't take
/// may go in an empty main hand instead.
pub fn equip_slot(m: &Mob, stack: &Stack) -> Option<Slot> {
    let mut slot = slot_for(m.kind, stack);
    let mut replace = if m.kind == MobKind::Piglin {
        super::nether::piglin_can_replace(m, stack, slot)
    } else {
        can_replace(m.kind, stack, m.equipment.get(slot), slot)
    };
    if slot.is_armor() && !replace {
        slot = Slot::MainHand;
        replace = m.equipment.get(slot).is_none();
    }
    replace.then_some(slot)
}

impl Entities {
    /// v1.0 second gap round R3: whether a hit with `cause` on a player is a
    /// mob's melee attack (`mobAttack`, never a projectile) by a mob whose
    /// weapon disables blocking ([`Mob::disables_blocking`]), so a shield
    /// that stops it is disabled (`Player.blockUsingItem`), and for how many
    /// seconds; 0 for no such hit.
    pub fn hit_disables_shield(&self, cause: Cause) -> f32 {
        let Some(crate::entity::trident::Owner::Mob(uid)) = cause.by else { return 0.0 };
        if cause.kind != DamageType::MobAttack || cause.is(DamageTag::IsProjectile) {
            return 0.0;
        }
        self.mobs.iter().find(|m| m.uid == uid).map_or(0.0, Mob::disables_blocking)
    }

    /// v1.0 second gap round R3: whether the attacker behind `cause`
    /// overrides `blockedByItem` to toss a player whose shield stopped its
    /// melee hit: an adult hoglin or a zoglin that isn't a baby
    /// (`HoglinBase.throwTarget`). Every other attacker's `blockedByItem`
    /// pushes only after a partial block, which a shield never makes; the
    /// ravager's stun is its own (`entity::illager`).
    pub fn blocked_attacker_tosses(&self, cause: Cause) -> bool {
        let Some(crate::entity::trident::Owner::Mob(uid)) = cause.by else { return false };
        cause.kind == DamageType::MobAttack
            && self
                .mobs
                .iter()
                .find(|m| m.uid == uid)
                .is_some_and(|m| matches!(m.kind, MobKind::Hoglin | MobKind::Zoglin) && !m.baby)
    }

    /// v1.14 Track 6: queues a player's sound by its event's name at `pos`,
    /// which every player near enough hears.
    pub fn named_sound(&mut self, event: &'static str, pos: DVec3) {
        self.pending_sounds.push(EntityEvent::Sound { sound: super::MobSound::Named(event), pos });
    }

    /// v1.0 second gap round R3: queues a combat sound (an attack, a
    /// shield's block or break, an equip) at `pos`, which the client plays
    /// with the entity update's other sounds.
    pub fn combat_sound(&mut self, cue: crate::combat_cues::Cue, pos: DVec3) {
        self.pending_sounds.push(EntityEvent::Sound { sound: super::MobSound::Combat(cue), pos });
    }

    /// v1.0 second gap round R3: the combat sounds queued for the next
    /// update ([`Entities::combat_sound`]), in order, with where they play.
    pub fn queued_combat_sounds(&self) -> Vec<(crate::combat_cues::Cue, DVec3)> {
        self.pending_sounds
            .iter()
            .filter_map(|e| match *e {
                EntityEvent::Sound { sound: super::MobSound::Combat(cue), pos } => Some((cue, pos)),
                EntityEvent::Sound { sound: super::MobSound::MobEquip(cue, _), pos } => Some((cue, pos)),
                _ => None,
            })
            .collect()
    }

    /// v1.0 second gap round R3: queues a flight cue (the elytra's equip
    /// sound) at `pos`.
    pub fn flight_sound(&mut self, cue: crate::content::fireworks::Cue, pos: DVec3) {
        self.pending_sounds.push(EntityEvent::Sound { sound: super::MobSound::Flight(cue), pos });
    }

    /// `Mob.aiStep`'s looting pass for every mob with `CanPickUpLoot`, under
    /// `mobGriefing`: each item without a pickup delay whose box touches
    /// the mob's box grown by [`PICKUP_REACH`] is equipped if the mob wants
    /// it (`pickUpItem`). The replaced item may drop; the new one always
    /// drops on death (`setGuaranteedDrop`) and the mob turns persistent.
    pub(super) fn mobs_pick_up_loot(&mut self, events: &mut Vec<EntityEvent>) {
        if !self.villager_griefing || self.items.is_empty() {
            return;
        }
        for i in 0..self.mobs.len() {
            let m = &self.mobs[i];
            if !m.can_pick_up_loot || !m.alive() || !m.ticking() {
                continue;
            }
            let (min, max) = m.aabb();
            let reach = DVec3::from_array(PICKUP_REACH);
            let (min, max) = (min - reach, max + reach);
            let mut j = 0;
            while j < self.items.len() {
                let item = &self.items[j];
                let (imin, imax) = item.aabb();
                let touches = imin.cmplt(max).all() && imax.cmpgt(min).all();
                let m = &self.mobs[i];
                if !touches
                    || item.pickup_delay > 0.0
                    || item.stack.count == 0
                    || !wants(m.kind, item.stack.item, m.baby, m.riding.is_some())
                {
                    j += 1;
                    continue;
                }
                // Piglin overrides both wantsToPickUp and pickUpItem, even
                // when CanPickUpLoot brings it through this shared pass.
                if m.kind == MobKind::Piglin {
                    if !super::nether::piglin_wants(m, &item.stack) || !self.piglin_take_item(i, j, events) {
                        j += 1;
                    }
                    continue;
                }
                let Some(slot) = equip_slot(m, &item.stack) else {
                    j += 1;
                    continue;
                };
                let mut taken = item.stack;
                if slot.count_limit() > 0 {
                    taken.count = taken.count.min(slot.count_limit());
                }
                let m = &mut self.mobs[i];
                if let Some(old) = m.equipment.get(slot).copied() {
                    let chance = m.equipment.drop_chance(slot);
                    if (self.rng.next_f32() - REPLACE_DROP_OFFSET).max(0.0) < chance {
                        events.push(EntityEvent::DropEquipment { stack: old, pos: m.pos });
                    }
                }
                m.equipment.set(slot, Some(taken));
                m.equipment.set_guaranteed_drop(slot);
                m.persistent = true;
                // v1.0 second gap round R3: `onEquipItem` plays the piece's
                // equip sound in the mob's category (`Monster`: hostile).
                if !m.silent()
                    && !matches!(slot, Slot::MainHand | Slot::OffHand)
                    && let Some(cue) = crate::combat_cues::Cue::equip(taken.item)
                {
                    let (pos, hostile) = (m.pos, m.kind.is_hostile());
                    self.pending_sounds
                        .push(EntityEvent::Sound { sound: super::MobSound::MobEquip(cue, hostile), pos });
                }
                let left = self.items[j].stack.count - taken.count;
                if left == 0 {
                    self.items.swap_remove(j);
                } else {
                    self.items[j].stack.count = left;
                    j += 1;
                }
            }
        }
    }
}
