//! v1.14 Track 6: what a stack's own components do in a player's hands
//! (Java 26.4.1's `ConsumeEffect`s, `UseCooldown` and `UseRemainder`), for
//! the desktop, a controller, a guest and an agent alike.

use super::PlayerSession;
use crate::entity::Entities;
use crate::inventory::Stack;
use crate::inventory::own::ConsumeEffect;
use crate::simulation::effects::Effect;
use crate::survival_items::HeldSlot;

/// Named sounds one player may have waiting.
const MOST_SOUNDS: usize = 16;

/// What the player's body still has to do for a stack's effects, which
/// needs the world or its entities.
#[derive(Default)]
pub(super) struct State {
    /// `TeleportRandomlyConsumeEffect`'s diameter.
    teleport: Option<f32>,
    sounds: Vec<&'static str>,
}

impl PlayerSession {
    /// `Consumable.canConsume` for a stack in this player's hand: false too
    /// for one that isn't eaten or drunk.
    pub fn consumes(&self, stack: &Stack) -> bool {
        crate::content::consumption::meal(stack).is_some()
            && stack.food().is_none_or(|f| self.mode.is_creative() || f.can_always_eat || self.vitals.hunger.can_eat())
    }

    /// `ConsumeEffect.apply` of each, `roll` deciding the first chance.
    /// Returns the magic damage they deal, for the caller to deliver.
    pub(super) fn apply_effects(&mut self, effects: &'static [ConsumeEffect], roll: f32) -> f32 {
        let mut damage = 0.0;
        let mut roll = Some(roll);
        for effect in effects {
            match effect {
                ConsumeEffect::Apply(all, chance) => {
                    if roll.take().unwrap_or_else(crate::enchant::roll) < *chance {
                        damage += all.iter().map(|a| self.vitals.give_effect(*a).0).sum::<f32>();
                    }
                }
                ConsumeEffect::Clear => self.vitals.effects.clear(),
                ConsumeEffect::Remove(_) => {
                    for e in Effect::ALL.into_iter().filter(|e| effect.removes(*e)) {
                        self.vitals.effects.remove(e);
                    }
                }
                ConsumeEffect::Teleport { diameter, .. } => self.components.teleport = Some(*diameter),
                ConsumeEffect::Sound(sound) => self.play_named(sound),
            }
        }
        damage
    }

    /// Queues a sound at this player's feet by its event's name.
    pub(super) fn play_named(&mut self, sound: &'static str) {
        if self.components.sounds.len() < MOST_SOUNDS {
            self.components.sounds.push(sound);
        }
    }

    pub(super) fn named_sounds(&mut self, entities: &mut Entities) {
        for sound in self.components.sounds.drain(..) {
            entities.named_sound(sound, self.player.pos);
        }
    }

    pub(super) fn teleport_within(&mut self, diameter: f32) {
        self.components.teleport = Some(diameter);
    }

    pub(super) fn forget_teleport(&mut self) {
        self.components.teleport = None;
    }

    /// The random teleport something eaten, or a stack that saved the
    /// player's life, asked for: where they left from, when a spot fitted.
    pub fn finish_teleport(&mut self, world: &crate::world::World, entities: &mut Entities) -> Option<glam::DVec3> {
        let diameter = self.components.teleport.take()?;
        self.random_teleport(world, entities, f64::from(diameter))
    }

    /// `ItemStack.applyAfterUseComponentSideEffects`: `before`, the stack in
    /// `slot` before it was used, leaves its `use_remainder` and starts its
    /// `use_cooldown`. Only what a stack sets itself counts here; the items'
    /// own are with their rules.
    pub(super) fn after_use(&mut self, slot: usize, before: &Stack, entities: &mut Entities) {
        let Some(own) = before.own() else { return };
        if own.use_remainder.is_some() && !self.mode.is_creative() {
            self.leave_remainder(slot, before, entities);
        }
        if let Some(cooldown) = &own.use_cooldown {
            self.vitals.cooldowns.start(before, cooldown.ticks());
        }
    }

    /// `UseRemainder.convertIntoRemainder`: in the emptied hand, else in the
    /// inventory, else on the ground.
    pub(super) fn leave_remainder(&mut self, slot: usize, before: &Stack, entities: &mut Entities) {
        let Some(left) = before.remainder() else { return };
        if self.inventory.get(slot).is_some_and(|now| now.count >= before.count) {
            return;
        }
        let hand = HeldSlot { inventory: &mut self.inventory, slot, hands_swapped: self.clicks.off };
        hand.place_result(left, false, entities, &self.player);
    }
}
