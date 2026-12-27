//! Fixed-tick, actor-owned food/drink validation and consumption transactions.
use super::PlayerSession;
use super::events::Trigger;
use super::hands::Hand;
use crate::{
    content::consumption::{Meal, meal},
    entity::{Entities, PlayerId, PlayerSound},
    event_cues::Cue,
    inventory::{HOTBAR_SLOTS, OFFHAND, Stack},
    item::Item,
};

#[derive(Default)]
pub(super) struct State {
    key: Option<(usize, Item)>,
    ticks: u32,
    duration: u32,
    /// Ticks before another stack that is used up at once can be.
    rest: u32,
}

/// `Minecraft.startUseItem`'s `rightClickDelay`: a button held down uses
/// again every four ticks what takes no time to use.
const INSTANT_REST: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Consumed {
    pub player: PlayerId,
    pub item: Item,
    /// Deliver through the caller's existing damage/death route after inventory exchange.
    pub magic_damage: f32,
}

#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub progress: f32,
    pub completed: Option<Consumed>,
    /// v1.0 gap Track 2h: this tick's `ItemStack.onUseTick` emits the use
    /// effects (`Consumable.shouldEmitParticlesAndSounds`): the eating or
    /// drinking sound, and five item particles for food.
    pub effects: bool,
    /// v1.14 Track 6: what is being eaten or drunk, for its sound and crumbs.
    pub meal: Option<Meal>,
}

/// v1.0 gap Track 2h: `Consumable.shouldEmitParticlesAndSounds` on the
/// tick whose use had `remaining` ticks left before it of `duration`: past
/// the first 21.875% of the use (`CONSUME_EFFECTS_START_FRACTION`), every
/// fourth tick (`CONSUME_EFFECTS_INTERVAL`).
pub fn use_effects(duration: u32, remaining: u32) -> bool {
    let used = duration.saturating_sub(remaining);
    let wait = (duration as f32 * 0.21875) as u32;
    used > wait && remaining.is_multiple_of(4)
}

impl PlayerSession {
    /// v0.16 Track A: after eating chorus fruit (`Consumed::item`), the
    /// consume effect `TeleportRandomlyConsumeEffect` moves the player to
    /// a random spot within eight blocks with ground under it, resetting
    /// the fall. Returns where they left from, or `None` when no try fitted.
    pub fn chorus_teleport(&mut self, world: &crate::world::World, entities: &mut Entities) -> Option<glam::DVec3> {
        self.random_teleport(world, entities, crate::content::chorus::DIAMETER)
    }

    /// [`Self::chorus_teleport`] within half of `diameter` each way.
    pub(super) fn random_teleport(
        &mut self,
        world: &crate::world::World,
        entities: &mut Entities,
        diameter: f64,
    ) -> Option<glam::DVec3> {
        self.forget_teleport();
        // `TeleportRandomlyConsumeEffect`: `stopRiding` first, or the seat
        // would pull the player back.
        self.stop_riding(entities);
        // v1.2 Track 4: boats, shulkers and still happy ghasts block a spot.
        let solids = entities.collidable_boxes();
        let blocked = |min: glam::DVec3, max: glam::DVec3| {
            let (lo, hi) = (min - glam::DVec3::splat(1.0e-7), max + glam::DVec3::splat(1.0e-7));
            solids.iter().any(|&(a, b)| a.cmplt(hi).all() && b.cmpgt(lo).all())
        };
        let mut next = || f64::from(entities.roll());
        let to = crate::content::chorus::teleport_target_within(
            world,
            self.player.pos,
            crate::player::SHAPE,
            diameter,
            &mut next,
            &blocked,
        )?;
        let from = self.player.pos;
        self.player.pos = to;
        self.player.vel = glam::DVec3::ZERO;
        self.vitals.reset_fall_at(to.y);
        // `TeleportRandomlyConsumeEffect.apply`: `teleport` where they left.
        let source = crate::world::vibration::EventSource::player(self.id, self.player.sneaking);
        entities.sculk.post(from, crate::world::vibration::GameEvent::Teleport, source, None);
        Some(from)
    }

    pub fn cancel_consumption(&mut self) {
        self.consumption = State { rest: self.consumption.rest, ..State::default() };
        self.hands.eating_off = false;
    }
    /// One tick of the wait after a stack that was used up at once.
    pub(super) fn tick_consumption_rest(&mut self) {
        self.consumption.rest = self.consumption.rest.saturating_sub(1);
    }

    /// Eating or drinking is under way (Java's `isUsingItem` for food).
    pub fn consuming(&self) -> bool {
        self.consumption.key.is_some()
    }
    /// The slot being eaten or drunk from, the ticks so far and the item's
    /// use duration.
    pub(super) fn consumption_use(&self) -> Option<(usize, u32, u32)> {
        self.consumption.key.map(|(slot, _)| (slot, self.consumption.ticks, self.consumption.duration))
    }
    /// Whether the active use slows movement.
    pub fn using_item(&self) -> bool {
        // A spear's charge keeps full speed and the sprint (`UseEffects(true, false, 1.0)`).
        self.has_active_use() && !self.scoping() && !self.charging_spear()
    }
    pub fn consumption_progress(&self) -> f32 {
        if self.consumption.duration == 0 {
            0.
        } else {
            self.consumption.ticks as f32 / self.consumption.duration as f32
        }
    }
    pub fn consumption_elapsed(&self) -> f64 {
        f64::from(self.consumption.ticks) * crate::simulation::TICK_SECONDS
    }

    /// Validate starting or continuing use without changing player or world state.
    pub fn consumption_duration(&self, slot: usize) -> Result<u32, &'static str> {
        self.held_meal(slot, Hand::Main).map(|meal| meal.ticks)
    }

    /// Validate either hand without swapping stacks just to inspect a meal.
    pub(super) fn held_meal(&self, slot: usize, hand: Hand) -> Result<Meal, &'static str> {
        if self.vitals.is_dead() || self.sleeping.is_some() || !self.mode.can_interact() {
            return Err("player cannot consume now");
        }
        if slot >= HOTBAR_SLOTS {
            return Err("selected slot out of range");
        }
        // `LivingEntity.startUsingItem` cannot take over an existing use.
        // The off-hand stack is temporarily in the hotbar during its tick.
        let off = hand == Hand::Off || self.clicks.off;
        if self.has_active_use() && (!self.consuming() || self.hands.eating_off != off) {
            return Err("already using another item");
        }
        let slot = if hand == Hand::Off { OFFHAND } else { slot };
        let held = self.inventory.get(slot).ok_or("selected slot empty")?;
        if held.count == 0 || held.count > held.max() {
            return Err("invalid held stack");
        }
        let meal = meal(&held).ok_or("selected item is not food or a drink")?;
        // `UseCooldown`: chorus fruit can't be eaten again for a second.
        if held.item == crate::content::chorus::CHORUS_FRUIT && self.vitals.chorus_cooldown > 0.0 {
            return Err("chorus fruit is cooling down");
        }
        if self.item_cooling_down(slot) || meal.ticks == 0 && self.consumption.rest > 0 {
            return Err("the item is cooling down");
        }
        if !self.consumes(&held) {
            return Err("not hungry");
        }
        Ok(meal)
    }

    /// Advance one authoritative gameplay tick, never a caller-supplied duration.
    /// Invalid requests validate before inventory, effects or entity RNG mutation.
    pub fn tick_consumption(
        &mut self,
        slot: usize,
        active: bool,
        entities: &mut Entities,
    ) -> Result<Step, &'static str> {
        use crate::world::vibration::GameEvent as Use;
        if !active {
            // v1.0 Track 9: `stopUsingItem` while eating posts `item_interact_finish`.
            if self.consuming() {
                self.use_vibration(entities, Use::ItemInteractFinish);
            }
            self.cancel_consumption();
            return Ok(Step::default());
        }
        let meal = self.held_meal(slot, Hand::Main)?;
        let duration = meal.ticks;
        let held = self.inventory.get(slot).expect("validated held stack");
        // Java 26.4.1 LivingEntity.updatingUsingItem follows the used hand.
        // An off-hand stack only borrows the selected slot for this tick.
        let key = Some((if self.clicks.off { OFFHAND } else { slot }, held.item));
        if self.consumption.key != key {
            // v1.13 Track 5: a mod can refuse it before the first bite.
            if self.refuses_item(Some(held), self.clicks.off, None) {
                return Err(super::mod_events::REFUSED);
            }
            // v1.0 Track 9: `startUsingItem` posts `item_interact_start`.
            self.consumption = State { key, ticks: 0, duration, rest: 0 };
            self.use_vibration(entities, Use::ItemInteractStart);
        }
        // `updateUsingItem`: `onUseTick` with the ticks left, then one fewer.
        let effects = use_effects(duration, duration.saturating_sub(self.consumption.ticks));
        self.consumption.ticks += 1;
        if self.consumption.ticks < duration {
            return Ok(Step { progress: self.consumption_progress(), completed: None, effects, meal: Some(meal) });
        }
        self.cancel_consumption();
        self.consumption.rest = if duration == 0 { INSTANT_REST } else { 0 };
        self.tell_item_used(Some(held), self.clicks.off, None, true);
        self.record(super::events::PlayerEvent::Used(held.item));
        self.record(Trigger::ConsumeItem.item(held));
        let magic_damage = self.eat_or_drink(&meal, held, entities);
        // `stack.consume(1)`, then the use's side effects. Creative
        // (infinite materials) keeps the stack and gets nothing for it.
        if !self.mode.is_creative() {
            self.inventory.take_one(slot);
            self.leave_remainder(slot, &held, entities);
        }
        self.start_cooldown(&held);
        // `Consumable.onConsume` and `LivingEntity.completeUsingItem`.
        let ominous = crate::world::trial::ominous_amplifier(held.item).is_some() && meal.own.is_none();
        let drink = meal.drink && !ominous;
        let source = crate::world::vibration::EventSource::player(self.id, self.player.sneaking);
        use crate::world::vibration::GameEvent;
        let event = if drink { GameEvent::Drink } else { GameEvent::Eat };
        entities.sculk.post(self.player.pos, event, source, None);
        entities.sculk.post(self.player.pos, GameEvent::ItemInteractFinish, source, None);
        let completed = Some(Consumed { player: self.id, item: held.item, magic_damage });
        Ok(Step { progress: 0., completed, effects, meal: Some(meal) })
    }

    /// `Consumable.onConsume`: what the stack's `ConsumableListener`s (its
    /// food, its potion, a stew's effects, an ominous bottle) and its
    /// consume effects do. Returns the magic damage among them.
    fn eat_or_drink(&mut self, meal: &Meal, held: Stack, entities: &mut Entities) -> f32 {
        let mut magic_damage = 0.;
        // The item's own effects are rolled for as they were before a stack
        // could bring its own.
        let effects = if held.item.food().is_some() && meal.own.is_none() {
            held.item.food_effect_roll(entities.roll())
        } else {
            &[]
        };
        if let Some(food) = held.food() {
            self.vitals.hunger.eat(food.nutrition.min(20) as u8, food.saturation);
            // `FoodProperties.onConsume` includes food that is drunk (honey)
            // and runs before any teleport from the consume effects.
            entities.player_sound(self.player.pos, PlayerSound::Event(Cue::PlayerBurp));
        }
        if let Some(contents) = held.potion_contents() {
            for a in contents.scaled(held.potion_duration_scale()) {
                magic_damage += self.vitals.give_effect(a).0;
            }
        }
        for (effect, ticks) in held.stew_effects() {
            magic_damage += self.vitals.apply_effect(effect, 0, ticks);
        }
        if let Some(amplifier) = crate::world::trial::ominous_amplifier(held.item) {
            // `OminousBottleAmplifier.onConsume`: Bad Omen for 120000 ticks.
            let omen = crate::simulation::effects::Effect::BadOmen;
            self.vitals.apply_effect(omen, amplifier, crate::world::trial::BAD_OMEN_TICKS);
        }
        if let Some(own) = meal.own {
            return magic_damage + self.apply_effects(&own.on_consume_effects, entities.roll());
        }
        match held.item {
            Item::MILK_BUCKET => self.vitals.effects.clear(),
            Item::HONEY_BOTTLE => _ = self.vitals.effects.remove(crate::simulation::effects::Effect::Poison),
            crate::content::chorus::CHORUS_FRUIT => {
                self.teleport_within(crate::content::chorus::DIAMETER as f32);
            }
            _ => {}
        }
        for &(effect, amplifier, ticks) in effects {
            magic_damage += self.vitals.apply_effect(effect, amplifier, ticks);
        }
        magic_damage
    }

    /// `UseCooldown.apply` after a meal: the stack's own, or chorus fruit's
    /// second.
    fn start_cooldown(&mut self, held: &Stack) {
        match held.own() {
            Some(own) if own.removes("use_cooldown") => {}
            Some(crate::inventory::own::Own { use_cooldown: Some(own), .. }) => {
                self.vitals.cooldowns.start(held, own.ticks());
            }
            _ if held.item == crate::content::chorus::CHORUS_FRUIT => {
                self.vitals.chorus_cooldown = crate::content::chorus::COOLDOWN;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod rhythm_tests {
    /// v1.0 gap Track 2h: `shouldEmitParticlesAndSounds` over a 32-tick
    /// meal: past its first 7 ticks, every fourth (with 24, 20, ... 4 left),
    /// and over a 16-tick one (dried kelp) with 12, 8 and 4 left.
    #[test]
    fn use_effects_follow_javas_rhythm() {
        let left = |duration: u32| -> Vec<u32> {
            (1..=duration).rev().filter(|&remaining| super::use_effects(duration, remaining)).collect()
        };
        assert_eq!(left(32), vec![24, 20, 16, 12, 8, 4]);
        assert_eq!(left(16), vec![12, 8, 4]);
        assert_eq!(left(40), vec![28, 24, 20, 16, 12, 8, 4]);
    }
}
