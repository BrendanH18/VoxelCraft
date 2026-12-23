//! Consumption durations in fixed gameplay ticks (Java 26.3 Consumables).
use crate::inventory::Stack;
use crate::inventory::own::Consumable;
use crate::item::Item;

pub fn ticks(item: Item) -> Option<u32> {
    if !item.is_drink() && item.food().is_none() {
        return None;
    }
    Some(match item {
        Item::DRIED_KELP => 16,
        Item::HONEY_BOTTLE => 40,
        _ => 32,
    })
}

/// v1.14 Track 6: how a stack is eaten or drunk (`Consumable`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Meal {
    pub item: Item,
    /// `consumeTicks`: 0 is used up at once.
    pub ticks: u32,
    /// `ItemUseAnimation.DRINK`.
    pub drink: bool,
    /// `hasConsumeParticles`.
    pub crumbs: bool,
    pub sound: MealSound,
    /// Its own component, whose effects replace the item's.
    pub own: Option<&'static Consumable>,
}

/// What it sounds like (`Consumable.sound`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MealSound {
    None,
    Eat,
    Drink,
    Honey,
    Named(&'static str),
}

/// The meal `stack` is, its own `consumable` first. `None` for what isn't
/// eaten or drunk.
pub fn meal(stack: &Stack) -> Option<Meal> {
    let item = stack.item;
    match stack.own_consumable() {
        Some(own) => own.map(|c| Meal {
            item,
            ticks: c.ticks(),
            drink: c.animation == "drink",
            crumbs: c.has_consume_particles,
            sound: match c.sound.as_deref() {
                None => MealSound::None,
                Some(name) => match name.strip_prefix("minecraft:").unwrap_or(name) {
                    "entity.generic.eat" => MealSound::Eat,
                    "entity.generic.drink" => MealSound::Drink,
                    "item.honey_bottle.drink" => MealSound::Honey,
                    _ => MealSound::Named(name),
                },
            },
            own: Some(c),
        }),
        None => {
            let drink = item.is_drink();
            let sound = match item {
                Item::HONEY_BOTTLE => MealSound::Honey,
                _ if drink => MealSound::Drink,
                _ => MealSound::Eat,
            };
            Some(Meal { item, ticks: ticks(item)?, drink, crumbs: !drink, sound, own: None })
        }
    }
}
