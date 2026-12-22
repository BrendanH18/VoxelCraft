//! Actor-owned bow drawing and crossbow loading, in fixed ticks.
//!
//! Hold use to draw a bow and release to shoot; hold use until a crossbow
//! loads, then use again to fire. Power follows Java's
//! `BowItem.getPowerForTime`.
use super::PlayerSession;
use super::events::Trigger;
use crate::{
    enchant::{Enchantment, Enchants},
    entity::{Entities, PlayerId},
    item::Item,
    simulation::survival,
    world::World,
};
use glam::DVec3;

/// Ticks to draw a bow fully.
pub const FULL_DRAW_TICKS: u32 = 20;
/// Ticks to load a crossbow (Java's 25 without Quick Charge).
pub const CROSSBOW_CHARGE_TICKS: u32 = 25;
/// Multishot's spread between neighbouring arrows, in degrees.
const MULTISHOT_SPREAD: f32 = 10.0;
/// Weaker draws than this don't shoot.
const MIN_POWER: f32 = 0.1;
/// A crossbow bolt leaves at 3.15 blocks a tick against a full bow's 3.0.
const CROSSBOW_POWER: f32 = 3.15 / 3.0;

/// Bow power 0..1 after drawing for `ticks`.
pub fn power(ticks: u32) -> f32 {
    let f = ticks as f32 / FULL_DRAW_TICKS as f32;
    ((f * f + 2.0 * f) / 3.0).min(1.0)
}

/// Java's `CrossbowItem.getChargeDuration`: 1.25 seconds less 0.25 per Quick
/// Charge level (`crossbow_charge_time`), times 20, floored.
pub fn crossbow_charge_ticks(enchants: Enchants) -> u32 {
    let seconds = (1.25f32 - 0.25 * f32::from(enchants.level(Enchantment::QuickCharge))).max(0.0);
    (seconds * 20.0).floor() as u32
}

/// The directions a crossbow shot leaves in (`ProjectileWeaponItem.shoot`):
/// one arrow straight ahead, or with Multishot (`projectile_count` +2, spread
/// 10 degrees) the middle arrow then one to each side, turned about the
/// shooter's up vector. Returns the direction and whether the arrow can be picked up.
pub fn crossbow_volley(enchants: Enchants, forward: DVec3) -> Vec<(DVec3, bool)> {
    let count = if enchants.has(Enchantment::Multishot) { 3 } else { 1 };
    let spread = if count == 1 { 0.0 } else { MULTISHOT_SPREAD };
    let step = if count == 1 { 0.0 } else { 2.0 * spread / (count - 1) as f32 };
    let start = ((count - 1) % 2) as f32 * step / 2.0;
    let right = forward.cross(DVec3::Y).normalize_or_zero();
    let up = if right == DVec3::ZERO { DVec3::X } else { right.cross(forward).normalize_or_zero() };
    let mut sign = 1.0f32;
    (0..count)
        .map(|i| {
            let angle = start + sign * ((i + 1) / 2) as f32 * step;
            sign = -sign;
            // Rodrigues' rotation about `up`; `forward` is perpendicular to it.
            let theta = f64::from(angle).to_radians();
            let turned = forward * theta.cos() + up.cross(forward) * theta.sin();
            // Only the first arrow is a real ammunition item; the others are intangible.
            (turned.normalize_or_zero(), i == 0)
        })
        .collect()
}

#[derive(Default)]
pub(super) struct State {
    /// The hotbar slot drawing and ticks drawn. Selecting another slot lets go.
    draw: Option<(usize, u32)>,
    /// v1.0 second gap round R5: the main hand's hotbar slot while the
    /// off-hand draws, which `Player.getProjectile` searches after the
    /// off-hand and before the inventory (`ProjectileWeaponItem.getHeldProjectile`).
    main: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ranged {
    Drawing,
    CrossbowLoaded {
        from: DVec3,
    },
    CrossbowFired {
        from: DVec3,
    },
    ArrowShot {
        from: DVec3,
        power: f32,
    },
    /// A trident or spear started charging (a spear plays its use sound).
    Charging {
        from: DVec3,
        cue: Option<crate::weapons::Cue>,
    },
    /// A v0.16 weapon action with a sound: a throw, a Riptide launch, a
    /// spear contact or a spin hit.
    WeaponCue {
        from: DVec3,
        cue: Option<crate::weapons::Cue>,
    },
    /// R16c: a crossbow's charging sound (`CrossbowItem.onUseTick`): the
    /// start at a fifth of the charge (the Quick Charge level's own, 1 to
    /// 3, else `loading_start`), the middle at half (`loading_middle`,
    /// none with Quick Charge).
    CrossbowCharging {
        from: DVec3,
        quick: u8,
        middle: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub player: PlayerId,
    pub ranged: Ranged,
    /// The bow or crossbow broke.
    pub tool_broken: Option<Item>,
}

/// v0.16 Track B: the charged-crossbow `entity_data` of a loaded firework
/// rocket (its `fireworks` ride in the stack's payload).
pub const FIREWORK_BOLT: u32 = u32::MAX - 2;
/// `CrossbowItem.getDurabilityUse`: a rocket wears a crossbow three uses.
pub const FIREWORK_DURABILITY_USE: u16 = 3;

use crate::inventory::OFFHAND;

impl PlayerSession {
    /// `Player.getProjectile` for a crossbow: a rocket or arrow held in the
    /// off-hand (`ARROW_OR_FIREWORK`), else arrows as a bow finds them.
    fn crossbow_ammo(&self) -> Option<(Option<usize>, crate::inventory::Stack)> {
        if let Some(s) = self.inventory.offhand.filter(|s| s.item == crate::content::fireworks::FIREWORK_ROCKET) {
            return Some((None, s));
        }
        // v1.0 second gap round R5: with the crossbow in the off-hand, a
        // main-hand rocket comes before an inventory arrow (an off-hand
        // arrow still comes first, as the off-hand is searched first).
        let offhand_arrow = self
            .inventory
            .offhand
            .is_some_and(|s| matches!(s.item, Item::ARROW | Item::TIPPED_ARROW | Item::SPECTRAL_ARROW));
        if !offhand_arrow
            && let Some(main) = self.ranged.main
            && let Some(s) = self.inventory.get(main).filter(|s| s.item == crate::content::fireworks::FIREWORK_ROCKET)
        {
            return Some((Some(main), s));
        }
        self.arrow_ammo()
    }

    /// `Player.getProjectile`: Java prefers projectiles held in the
    /// off-hand, then the main hand (`getHeldProjectile`; only an off-hand
    /// weapon leaves the main hand free for them), then inventory order.
    fn arrow_ammo(&self) -> Option<(Option<usize>, crate::inventory::Stack)> {
        let is_arrow =
            |s: crate::inventory::Stack| matches!(s.item, Item::ARROW | Item::TIPPED_ARROW | Item::SPECTRAL_ARROW);
        if let Some(s) = self.inventory.offhand.filter(|s| is_arrow(*s)) {
            return Some((None, s));
        }
        if let Some(main) = self.ranged.main
            && let Some(s) = self.inventory.get(main).filter(|s| is_arrow(*s))
        {
            return Some((Some(main), s));
        }
        self.inventory.slots.iter().enumerate().find_map(|(i, s)| s.filter(|s| is_arrow(*s)).map(|s| (Some(i), s)))
    }
    fn take_arrow(&mut self) -> Option<crate::inventory::Stack> {
        let (slot, stack) = self.arrow_ammo()?;
        if let Some(i) = slot {
            self.inventory.take_one(i);
        } else {
            let mut s = stack;
            s.count -= 1;
            self.inventory.offhand = (s.count > 0).then_some(s);
        }
        Some(stack)
    }
    /// Start drawing a held bow or crossbow, or fire a charged crossbow.
    /// Aiming at a block that takes right-clicks defers to it.
    /// Whether using `slot` would start drawing a bow or loading a
    /// crossbow: one is held, an arrow is available (or Creative), and no
    /// targeted block takes the use first.
    pub fn can_draw(&self, slot: usize, world: &World) -> bool {
        let held = self.inventory.get(slot).map(|s| s.item);
        let ammo = if held == Some(Item::CROSSBOW) { self.crossbow_ammo() } else { self.arrow_ammo() };
        let has_arrow = self.mode.is_creative() || ammo.is_some();
        let bow = matches!(held, Some(Item::BOW | Item::CROSSBOW)) && has_arrow;
        self.mode.can_interact()
            && !self.vitals.is_dead()
            && self.sleeping.is_none()
            && (bow || self.can_charge_weapon(slot, world))
            && !self.block_takes_use(slot, world, self.player.sneaking)
    }

    pub fn start_draw(&mut self, slot: usize, world: &World, entities: &mut Entities) -> Option<Shot> {
        if !self.mode.can_interact() || self.vitals.is_dead() || self.sleeping.is_some() {
            return None;
        }
        if self.block_takes_use(slot, world, self.player.sneaking) {
            return None;
        }
        let stack = self.inventory.get(slot);
        let held = stack.map(|s| s.item);
        // v1.13 Track 5: a mod can refuse the draw before it starts.
        if held == Some(Item::CHARGED_CROSSBOW) {
            if self.refuses_item(stack, slot == OFFHAND, None) {
                return None;
            }
            return Some(self.fire_crossbow(slot, entities));
        }
        if self.can_charge_weapon(slot, world) {
            if self.refuses_item(stack, slot == OFFHAND, None) {
                return None;
            }
            // A trident is used when it is thrown, a spear from now on.
            if stack.is_some_and(|s| crate::weapons::is_spear(s.item)) {
                self.tell_item_used(stack, slot == OFFHAND, None, true);
            }
            return Some(self.start_weapon_charge(slot));
        }
        if slot != OFFHAND {
            self.ranged.main = None;
        }
        if !self.can_draw(slot, world) || self.refuses_item(stack, slot == OFFHAND, None) {
            return None;
        }
        self.ranged.draw = Some((slot, 0));
        self.use_vibration(entities, crate::world::vibration::GameEvent::ItemInteractStart);
        Some(self.shot(Ranged::Drawing, None))
    }

    /// v1.0 final track F1: `BowItem.use` and `CrossbowItem.use` for the
    /// off-hand (`InteractionHand.OFF_HAND`), reached when the main hand's
    /// use in hotbar slot `main` passed: a main hand that draws, eats,
    /// drinks, scopes, blocks or charges keeps the use.
    pub fn start_offhand_draw(&mut self, main: usize, world: &World, entities: &mut Entities) -> Option<Shot> {
        let off = self.inventory.offhand?.item;
        if !matches!(off, Item::BOW | Item::CROSSBOW | Item::CHARGED_CROSSBOW) || self.drawing() {
            return None;
        }
        let holds = self.inventory.get(main).is_some_and(|s| {
            matches!(s.item, Item::BOW | Item::CROSSBOW | Item::CHARGED_CROSSBOW | Item::SPYGLASS | Item::SHIELD)
                || s.item.is_drink()
                || s.item.food().is_some() && self.can_eat(s.item)
        });
        if holds || self.can_charge_weapon(main, world) {
            return None;
        }
        self.ranged.main = Some(main);
        let shot = self.start_draw(OFFHAND, world, entities);
        if self.ranged.draw.is_none() {
            self.ranged.main = None;
        }
        shot
    }

    /// v1.0 Track 9: `ItemStack.causeUseVibration` from `startUsingItem`
    /// and `stopUsingItem`, queued from this player.
    pub fn use_vibration(&self, entities: &mut Entities, event: crate::world::vibration::GameEvent) {
        let source = crate::world::vibration::EventSource::player(self.id, self.player.sneaking);
        entities.sculk.post(self.player.pos, event, source, None);
    }

    /// One fixed tick of holding use. Switching away from the bow lets the
    /// string go without shooting; a crossbow loads when fully drawn.
    pub fn tick_draw(&mut self, slot: usize, using: bool, world: &World, entities: &mut Entities) -> Option<Shot> {
        if self.charging_weapon() {
            return self.tick_weapon_charge(slot, using, world, entities);
        }
        let (drawn_slot, ticks) = self.ranged.draw?;
        // v1.0 final track F1: an off-hand draw goes on whatever the
        // hotbar selects (`updatingUsingItem` watches the used hand).
        if drawn_slot == OFFHAND {
            self.ranged.main = Some(slot);
        }
        let slot = if drawn_slot == OFFHAND { OFFHAND } else { slot };
        let held = self.inventory.get(slot).map(|s| s.item);
        if !using || drawn_slot != slot || !matches!(held, Some(Item::BOW | Item::CROSSBOW)) {
            self.ranged.draw = None;
            self.use_vibration(entities, crate::world::vibration::GameEvent::ItemInteractFinish);
            return None;
        }
        let charge = crossbow_charge_ticks(self.inventory.get(slot).map_or(Enchants::NONE, |s| s.active_enchants()));
        if held == Some(Item::CROSSBOW) && ticks + 1 >= charge {
            self.ranged.draw = None;
            self.use_vibration(entities, crate::world::vibration::GameEvent::ItemInteractFinish);
            let crossbow = self.inventory.get(slot);
            let shot = self.load_crossbow(slot);
            if shot.is_some() {
                self.tell_item_used(crossbow, slot == OFFHAND, None, true);
            }
            return shot;
        }
        self.ranged.draw = Some((slot, ticks + 1));
        // R16c: `onUseTick`'s charging sounds, by the share of the charge
        // the ticks used so far make.
        if held == Some(Item::CROSSBOW) && charge > 0 {
            let quick =
                self.inventory.get(slot).map_or(0, |s| s.active_enchants().level(Enchantment::QuickCharge)).min(3);
            let share = |t: u32| t as f32 / charge as f32;
            let crossed = |at: f32| share(ticks) >= at && (ticks == 0 || share(ticks - 1) < at);
            let middle = quick == 0 && crossed(0.5);
            if crossed(0.2) || middle {
                return Some(self.shot(Ranged::CrossbowCharging { from: self.player.pos, quick, middle }, None));
            }
        }
        None
    }

    /// Releasing use looses an arrow if the bow was drawn enough. Letting go
    /// of a crossbow before it loads just lowers it.
    pub fn release_draw(&mut self, slot: usize, world: &World, entities: &mut Entities) -> Option<Shot> {
        if self.charging_weapon() {
            return self.release_weapon(slot, world, entities);
        }
        let (drawn_slot, ticks) = self.ranged.draw.take()?;
        self.use_vibration(entities, crate::world::vibration::GameEvent::ItemInteractFinish);
        if drawn_slot == OFFHAND {
            self.ranged.main = Some(slot);
        }
        let slot = if drawn_slot == OFFHAND { OFFHAND } else { slot };
        let power = power(ticks);
        if drawn_slot != slot || power < MIN_POWER || self.inventory.get(slot).map(|s| s.item) != Some(Item::BOW) {
            return None;
        }
        let survival = self.mode.is_survival();
        let bow = self.inventory.get(slot);
        let enchants = bow.map_or(Default::default(), |s| s.enchants);
        // Infinity needs one arrow but never uses it up (the shot can't be
        // picked up, like Creative's).
        let ammo = self.arrow_ammo().map(|(_, s)| s);
        let potion = ammo.and_then(|s| s.arrow_potion());
        let infinite = enchants.has(Enchantment::Infinity) && ammo.is_some_and(|s| s.item == Item::ARROW);
        let mut broken = None;
        if survival {
            self.arrow_ammo()?;
            if !infinite {
                self.take_arrow()?;
            }
            if self.inventory.wear(slot, 1) {
                broken = Some(Item::BOW);
            }
        }
        let (eye, dir) = (self.player.eye(), self.player.forward().as_dvec3());
        entities.shoot_enchanted_for(eye, dir, power, survival && !infinite, enchants, self.id);
        entities.arrows.last_mut().unwrap().potion = potion;
        entities.arrows.last_mut().unwrap().tipped = ammo.is_some_and(|s| s.item == Item::TIPPED_ARROW);
        entities.arrows.last_mut().unwrap().spectral = ammo.is_some_and(|s| s.item == Item::SPECTRAL_ARROW);
        if survival {
            self.vitals.hunger.exhaust(survival::EXHAUST_ATTACK);
        }
        self.tell_item_used(bow, slot == OFFHAND, None, true);
        self.record(super::events::PlayerEvent::Used(Item::BOW));
        Some(self.shot(Ranged::ArrowShot { from: eye, power }, broken))
    }

    /// The hotbar slot whose bow or crossbow is being drawn, if any.
    pub fn drawing_slot(&self) -> Option<usize> {
        self.ranged.draw.map(|(slot, _)| slot)
    }

    /// Ticks the held bow, crossbow, trident or spear has been drawn or charged.
    pub fn draw_ticks(&self) -> Option<u32> {
        self.ranged.draw.map(|(_, ticks)| ticks).or(self.weapon_charge_ticks())
    }

    /// Drawing a bow or crossbow, or charging a trident or spear.
    pub fn drawing(&self) -> bool {
        self.ranged.draw.is_some() || self.charging_weapon()
    }

    pub fn cancel_draw(&mut self) {
        self.ranged.draw = None;
        self.cancel_weapon_charge();
    }

    /// Current bow draw strength for the HUD and field of view. Loading a
    /// crossbow doesn't zoom the view like a drawn bow.
    pub fn draw_power(&self, slot: usize) -> Option<f32> {
        let (drawn_slot, ticks) = self.ranged.draw?;
        let slot = if drawn_slot == OFFHAND { OFFHAND } else { slot };
        (drawn_slot == slot && self.inventory.get(slot).map(|s| s.item) == Some(Item::BOW)).then(|| power(ticks))
    }

    /// A loaded crossbow holds its bolt: the held item becomes the charged
    /// crossbow (keeping wear and enchantments) and an arrow is used up.
    fn load_crossbow(&mut self, slot: usize) -> Option<Shot> {
        // v0.16 Track B: a rocket in the off-hand loads first.
        if let Some((from, rocket)) =
            self.crossbow_ammo().filter(|(_, s)| s.item == crate::content::fireworks::FIREWORK_ROCKET)
        {
            if self.mode.is_survival() {
                if let Some(i) = from {
                    self.inventory.take_one(i);
                } else {
                    let mut s = rocket;
                    s.count -= 1;
                    self.inventory.offhand = (s.count > 0).then_some(s);
                }
            }
            if let Some(stack) = self.inventory.slot_mut(slot) {
                stack.item = Item::CHARGED_CROSSBOW;
                stack.entity_data = FIREWORK_BOLT;
                stack.payload = rocket.payload;
            }
            return Some(self.shot(Ranged::CrossbowLoaded { from: self.player.eye() }, None));
        }
        let ammo = self.arrow_ammo().map(|(_, s)| s);
        let potion = ammo.and_then(|s| s.arrow_potion());
        if self.mode.is_survival() {
            self.take_arrow()?;
        }
        if let Some(stack) = self.inventory.slot_mut(slot) {
            stack.item = Item::CHARGED_CROSSBOW;
            stack.entity_data = potion.map_or_else(
                || match ammo.map(|s| s.item) {
                    Some(Item::TIPPED_ARROW) => u32::MAX,
                    Some(Item::SPECTRAL_ARROW) => crate::entity::SPECTRAL_BOLT,
                    _ => 0,
                },
                |p| u32::from(p.0) + 1,
            );
        }
        Some(self.shot(Ranged::CrossbowLoaded { from: self.player.eye() }, None))
    }

    /// Shoots the bolt in a charged crossbow, which then needs loading again.
    /// Multishot looses three arrows and every arrow wears the crossbow by one
    /// (`ProjectileWeaponItem.shoot`); Piercing lets each pass through mobs.
    fn fire_crossbow(&mut self, slot: usize, entities: &mut Entities) -> Shot {
        self.tell_item_used(self.inventory.get(slot), slot == OFFHAND, None, true);
        self.record(super::events::PlayerEvent::Used(Item::CROSSBOW));
        let survival = self.mode.is_survival();
        let (eye, forward) = (self.player.eye(), self.player.forward().as_dvec3());
        let held = self.inventory.get(slot).map_or(Enchants::NONE, |s| s.active_enchants());
        if let Some(crossbow) = self.inventory.get(slot) {
            self.record(Trigger::ShotCrossbow.item(crossbow));
        }
        // v0.16 Track B: a loaded rocket flies at 1.6 (`FIREWORK_POWER`),
        // one per Multishot direction, each wearing the crossbow three uses;
        // rockets don't pierce.
        if let Some(loaded) = self.inventory.get(slot).filter(|s| s.entity_data == FIREWORK_BOLT) {
            let rocket = crate::inventory::Stack {
                payload: loaded.payload,
                ..crate::inventory::Stack::new(crate::content::fireworks::FIREWORK_ROCKET, 1)
            };
            if let Some(stack) = self.inventory.slot_mut(slot) {
                stack.item = Item::CROSSBOW;
                stack.entity_data = 0;
                stack.payload = None;
            }
            let mut broken = None;
            for (dir, _) in crossbow_volley(held, forward) {
                entities.shoot_firework(&rocket, eye, dir, self.id);
                if survival && self.inventory.wear(slot, FIREWORK_DURABILITY_USE) {
                    broken = Some(Item::CROSSBOW);
                    break;
                }
            }
            return self.shot(Ranged::CrossbowFired { from: eye }, broken);
        }
        let spectral = self.inventory.get(slot).is_some_and(|s| s.entity_data == crate::entity::SPECTRAL_BOLT);
        let tipped = self.inventory.get(slot).is_some_and(|s| s.entity_data != 0) && !spectral;
        let potion = self.inventory.get(slot).and_then(|s| s.arrow_potion());
        let piercing = Enchants::NONE.with(Enchantment::Piercing, held.level(Enchantment::Piercing));
        if let Some(stack) = self.inventory.slot_mut(slot) {
            stack.item = Item::CROSSBOW;
            stack.entity_data = 0;
        }
        let mut broken = None;
        for (dir, real) in crossbow_volley(held, forward) {
            entities.shoot_enchanted_for(eye, dir, CROSSBOW_POWER, survival && real, piercing, self.id);
            entities.arrows.last_mut().unwrap().potion = potion;
            entities.arrows.last_mut().unwrap().tipped = tipped;
            entities.arrows.last_mut().unwrap().spectral = spectral;
            // v1.1 Track 3: `CrossbowItem.createProjectile`'s `CROSSBOW_HIT`.
            entities.arrows.last_mut().unwrap().crossbow = true;
            if survival && self.inventory.wear(slot, 1) {
                broken = Some(Item::CROSSBOW);
                break;
            }
        }
        self.shot(Ranged::CrossbowFired { from: eye }, broken)
    }

    fn shot(&self, ranged: Ranged, tool_broken: Option<Item>) -> Shot {
        Shot { player: self.id, ranged, tool_broken }
    }
}

#[cfg(test)]
mod tests {
    fn test_world() -> crate::world::World {
        let generator = std::sync::Arc::new(crate::world::terrain::Generator::new(7));
        crate::world::World::new_headless(generator, Default::default(), 2)
    }

    use super::*;

    #[test]
    fn power_rises_to_full_after_twenty_ticks() {
        assert_eq!(power(0), 0.0);
        assert!(power(1) < MIN_POWER, "a tap doesn't shoot");
        assert!((power(10) - 0.4167).abs() < 1e-3);
        assert_eq!(power(FULL_DRAW_TICKS), 1.0);
        assert_eq!(power(40), 1.0);
    }

    #[test]
    fn quick_charge_shortens_loading_by_five_ticks_a_level() {
        let ticks: Vec<_> =
            (0..=3).map(|l| crossbow_charge_ticks(Enchants::NONE.with(Enchantment::QuickCharge, l))).collect();
        assert_eq!(ticks, [25, 20, 15, 10]);
    }

    #[test]
    fn multishot_turns_two_extra_arrows_ten_degrees_about_the_up_vector() {
        let forward = DVec3::new(0.6, 0.3, 0.74).normalize();
        let single = crossbow_volley(Enchants::NONE, forward);
        assert_eq!(single.len(), 1);
        assert!((single[0].0 - forward).length() < 1e-12 && single[0].1);
        let volley = crossbow_volley(Enchants::NONE.with(Enchantment::Multishot, 1), forward);
        assert_eq!(volley.len(), 3);
        // The first arrow is straight and the only recoverable one; the others turn +-10 degrees.
        assert!((volley[0].0 - forward).length() < 1e-12);
        assert_eq!(volley.iter().map(|v| v.1).collect::<Vec<_>>(), [true, false, false]);
        for (dir, _) in &volley[1..] {
            let angle = dir.dot(forward).clamp(-1.0, 1.0).acos().to_degrees();
            assert!((angle - 10.0).abs() < 1e-9, "{angle}");
        }
        // The side arrows lie on opposite sides and keep the aim's pitch plane (about the up vector).
        let right = forward.cross(DVec3::Y).normalize();
        let up = right.cross(forward);
        assert!(volley[1].0.dot(up).abs() < 1e-9 && volley[2].0.dot(up).abs() < 1e-9);
        assert!(volley[1].0.dot(right) * volley[2].0.dot(right) < 0.0);
    }

    #[test]
    fn crossbows_keep_their_wear_when_loaded_and_take_java_durability() {
        assert_eq!(Item::CROSSBOW.durability(), Some(465));
        assert_eq!(Item::CHARGED_CROSSBOW.durability(), Some(465));
        assert_eq!(Item::CROSSBOW.max_stack(), 1);
        assert_eq!(Item::from_name("crossbow"), Some(Item::CROSSBOW));
        assert_ne!(Item::CROSSBOW.icon_layer(), Item::CHARGED_CROSSBOW.icon_layer());
        const { assert!(CROSSBOW_POWER > 1.0 && CROSSBOW_CHARGE_TICKS == 25) };
    }

    /// v1.0 second gap round R3: a loaded crossbow shows Java's
    /// `charge_type` icon (`items/crossbow.json`): `crossbow_arrow` for an
    /// arrow, spectral or tipped arrow, `crossbow_firework` for a rocket.
    /// Its load, enchantments and wear survive a save and reload, and the
    /// reloaded crossbow fires what it held.
    #[test]
    fn loaded_crossbows_show_their_charge_type_and_survive_a_save() {
        use crate::{enchant::Enchantment, inventory::Inventory, inventory::Stack, item::stack_flat_layer};
        let (world, mut e) = (test_world(), Entities::new(8));
        let rocket = crate::content::fireworks::FIREWORK_ROCKET;
        let load = |ammo: Stack| {
            let mut s = PlayerSession::new(PlayerId(30), DVec3::new(0., 140., 0.));
            let mut bow = Stack::new(Item::CROSSBOW, 1);
            bow.enchants = bow.enchants.with(Enchantment::Multishot, 1).with(Enchantment::QuickCharge, 2);
            bow.damage = 7;
            s.inventory.slots[0] = Some(bow);
            s.inventory.offhand = Some(ammo);
            s
        };
        let mut shown = Vec::new();
        for ammo in [Stack::new(Item::ARROW, 4), Stack::new(rocket, 4), Stack::new(Item::SPECTRAL_ARROW, 4)] {
            let mut s = load(ammo);
            let (world, mut e) = (test_world(), Entities::new(8));
            assert!(s.start_draw(0, &world, &mut e).is_some());
            for _ in 0..30 {
                s.tick_draw(0, true, &world, &mut e);
            }
            let loaded = s.inventory.get(0).unwrap();
            assert_eq!(loaded.item, Item::CHARGED_CROSSBOW);
            shown.push(stack_flat_layer(&loaded));
            // Saved and reloaded with the inventory, the load, wear and
            // enchantments stay; the icon with them.
            let back = Inventory::deserialize(&s.inventory.serialize()).unwrap();
            assert_eq!(back.slots[0], s.inventory.slots[0]);
            assert_eq!(stack_flat_layer(&back.slots[0].unwrap()), stack_flat_layer(&loaded));
        }
        let arrow = Item::CHARGED_CROSSBOW.flat_layer();
        assert_eq!(
            shown,
            vec![arrow, Some(crate::world::block::tex::item_layer(crate::item::crossbow_firework_icon())), arrow]
        );
        assert_ne!(shown[1], Item::CROSSBOW.flat_layer());
        assert_eq!(stack_flat_layer(&Stack::new(Item::CROSSBOW, 1)), Item::CROSSBOW.flat_layer());

        // A rocket-loaded crossbow reloaded from its save fires rockets: three with Multishot.
        let mut s = load(Stack::new(rocket, 4));
        assert!(s.start_draw(0, &world, &mut e).is_some());
        for _ in 0..30 {
            s.tick_draw(0, true, &world, &mut e);
        }
        let mut reloaded = PlayerSession::new(PlayerId(31), DVec3::new(0., 140., 0.));
        reloaded.inventory = Inventory::deserialize(&s.inventory.serialize()).unwrap();
        assert!(reloaded.start_draw(0, &world, &mut e).is_some());
        assert_eq!(e.fireworks.len(), 3);
        assert_eq!(reloaded.inventory.get(0).unwrap().item, Item::CROSSBOW);
        assert_eq!(stack_flat_layer(&reloaded.inventory.get(0).unwrap()), Item::CROSSBOW.flat_layer());
    }
    #[test]
    fn tipped_bow_ammo_is_consumed_with_infinity_and_keeps_its_potion() {
        use crate::{inventory::Stack, potion::Potion};
        let mut s = PlayerSession::new(PlayerId(12), DVec3::new(0., 140., 0.));
        let mut bow = Stack::new(Item::BOW, 1);
        bow.enchants = Enchants::NONE.with(Enchantment::Infinity, 1);
        s.inventory.slots[0] = Some(bow);
        let p = Potion::from_id("long_poison").unwrap();
        s.inventory.slots[1] = Some(Stack::tipped_arrow(p, 2));
        s.ranged.draw = Some((0, 20));
        let mut e = Entities::new(8);
        assert!(s.release_draw(0, &test_world(), &mut e).is_some());
        assert_eq!(s.inventory.get(1).unwrap().count, 1);
        assert_eq!(e.arrows[0].potion, Some(p));
        assert!(e.arrows[0].pickup);
        assert_eq!(e.arrows[0].owner, Some(PlayerId(12)));
    }
    #[test]
    fn charged_multishot_crossbow_saves_its_tipped_bolt_and_clears_it_when_fired() {
        use crate::{
            inventory::{Inventory, Stack},
            potion::Potion,
        };
        let mut s = PlayerSession::new(PlayerId(13), DVec3::new(0., 140., 0.));
        let mut bow = Stack::new(Item::CROSSBOW, 1);
        bow.enchants = Enchants::NONE.with(Enchantment::Multishot, 1);
        bow.damage = 17;
        s.inventory.slots[0] = Some(bow);
        let p = Potion::from_id("slowness").unwrap();
        s.inventory.slots[1] = Some(Stack::tipped_arrow(p, 2));
        s.ranged.draw = Some((0, 24));
        assert!(s.tick_draw(0, true, &test_world(), &mut Entities::new(8)).is_some());
        assert_eq!(s.inventory.get(1).unwrap().count, 1);
        s.inventory = Inventory::deserialize(&s.inventory.serialize()).unwrap();
        assert_eq!(s.inventory.get(0).unwrap().arrow_potion(), Some(p));
        let mut e = Entities::new(8);
        s.fire_crossbow(0, &mut e);
        assert_eq!(e.arrows.len(), 3);
        assert!(e.arrows.iter().all(|a| a.potion == Some(p)));
        assert_eq!(e.arrows.iter().filter(|a| a.pickup).count(), 1);
        assert_eq!(s.inventory.get(0).unwrap().entity_data, 0);
        assert_eq!(s.inventory.get(0).unwrap().damage, 20);
    }
    #[test]
    fn offhand_tipped_ammunition_has_priority_over_inventory_arrows() {
        use crate::{inventory::Stack, potion::Potion};
        let mut s = PlayerSession::new(PlayerId::HOST, DVec3::new(0., 140., 0.));
        s.inventory.slots[0] = Some(Stack::new(Item::BOW, 1));
        s.inventory.slots[1] = Some(Stack::new(Item::ARROW, 8));
        let p = Potion::from_id("poison").unwrap();
        s.inventory.offhand = Some(Stack::tipped_arrow(p, 1));
        s.ranged.draw = Some((0, 20));
        let mut e = Entities::new(8);
        assert!(s.release_draw(0, &test_world(), &mut e).is_some());
        assert!(s.inventory.offhand.is_none());
        assert_eq!(s.inventory.get(1).unwrap().count, 8);
        assert_eq!(e.arrows[0].potion, Some(p));
    }

    /// v1.0 second gap round R5: `Player.getProjectile` for an off-hand bow
    /// takes the main hand's arrows before the inventory's, and an
    /// off-hand crossbow a main-hand rocket.
    #[test]
    fn an_offhand_bow_shoots_the_main_hands_arrows_before_the_inventorys() {
        use crate::{inventory::Stack, potion::Potion};
        let mut s = PlayerSession::new(PlayerId::HOST, DVec3::new(0., 140., 0.));
        let p = Potion::from_id("poison").unwrap();
        s.inventory.slots[0] = Some(Stack::new(Item::ARROW, 8));
        s.inventory.slots[4] = Some(Stack::tipped_arrow(p, 3));
        s.inventory.offhand = Some(Stack::new(Item::BOW, 1));
        let (world, mut e) = (test_world(), Entities::new(8));
        assert!(s.start_offhand_draw(4, &world, &mut e).is_some());
        for _ in 0..20 {
            s.tick_draw(4, true, &world, &mut e);
        }
        assert!(s.release_draw(4, &world, &mut e).is_some());
        assert_eq!(s.inventory.get(4).unwrap().count, 2, "the main hand's tipped arrow");
        assert_eq!(s.inventory.get(0).unwrap().count, 8);
        assert_eq!(e.arrows[0].potion, Some(p));
        // A main-hand bow keeps Java's off-hand, then inventory order.
        s.inventory.offhand = None;
        s.inventory.slots[4] = Some(Stack::new(Item::BOW, 1));
        s.ranged.draw = Some((4, 20));
        assert!(s.release_draw(4, &world, &mut e).is_some());
        assert_eq!(s.inventory.get(0).unwrap().count, 7);
        // An off-hand crossbow loads a main-hand rocket first.
        let rocket = crate::content::fireworks::FIREWORK_ROCKET;
        s.inventory.offhand = Some(Stack::new(Item::CROSSBOW, 1));
        s.inventory.slots[4] = Some(Stack::new(rocket, 2));
        assert!(s.start_offhand_draw(4, &world, &mut e).is_some());
        for _ in 0..30 {
            s.tick_draw(4, true, &world, &mut e);
        }
        assert_eq!(s.inventory.offhand.unwrap().item, Item::CHARGED_CROSSBOW);
        assert_eq!(s.inventory.offhand.unwrap().entity_data, FIREWORK_BOLT);
        assert_eq!(s.inventory.get(4).unwrap().count, 1);
        assert_eq!(s.inventory.get(0).unwrap().count, 7);
    }
}
