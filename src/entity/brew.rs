//! v1.14 Track 6: what a thrown potion, a tipped arrow or a lingering
//! cloud does when its stack carried its own `potion_contents` (a colour,
//! effects of its own) or `potion_duration_scale`. Java's entities keep the
//! item itself (`ThrowableItemProjectile`, `AbstractArrow.pickupItemStack`,
//! `AreaEffectCloud.applyComponentsFromItemStack`); the game's keep a
//! potion's number, and beside it the stack only where it says more.

use serde_json::{Value, json};

use crate::inventory::Stack;
use crate::item::Item;
use crate::potion::Potion;
use crate::simulation::effects::Active;

/// One of `stack`, where what it holds isn't just its item's potion.
pub fn own(stack: &Stack) -> Option<Stack> {
    let own = stack.own()?;
    let holds = own.potion.is_some()
        || own.potion_duration_scale.is_some()
        || own.removes("potion_contents")
        || own.removes("potion_duration_scale");
    holds.then_some(Stack { count: 1, ..*stack })
}

/// v1.14 Track 19: one of `stack`, where it says more than `plain`, the
/// stack its entity is drawn as anyway. Java's thrown things keep what they
/// were thrown from and draw, drop and save that
/// (`ThrowableItemProjectile.getItem`, `EyeOfEnder.getItem`,
/// `FireworkRocketEntity.getItem`), so what a resource pack models by its
/// components keeps its model in the air.
pub(super) fn kept(stack: &Stack, plain: Stack) -> Option<Stack> {
    let one = Stack { count: 1, ..*stack };
    (one != plain).then_some(one)
}

/// `PotionContents.getAllEffects`: the stack's own contents', else
/// `potion`'s.
pub(super) fn effects(own: Option<Stack>, potion: Option<Potion>) -> impl Iterator<Item = Active> {
    let contents = own.and_then(|s| s.own()).and_then(|o| o.potion.as_ref());
    let bare = own.is_some_and(|s| s.removes("potion_contents"));
    let potion = potion.filter(|_| contents.is_none() && !bare);
    contents.into_iter().flat_map(|c| c.effects()).chain(
        potion.into_iter().flat_map(Potion::effects).map(|(e, amplifier, ticks)| Active::new(e, amplifier, ticks)),
    )
}

/// `POTION_DURATION_SCALE`: the stack's own, or `items`, what its item has.
pub(super) fn scale(own: Option<Stack>, items: f32) -> f32 {
    own.map_or(items, |s| s.potion_duration_scale())
}

/// `PotionContents.getColor`, where the stack's own contents have a say.
pub(super) fn colour(own: Option<Stack>) -> Option<[u8; 3]> {
    let own = own?;
    if own.removes("potion_contents") {
        return Some(crate::potion::WATER_COLOUR);
    }
    own.own()?.potion.as_ref().map(|c| c.colour())
}

/// Whether the potion the contents name works at once (`onHit` then sends
/// level event 2007, not 2002); effects beside it don't count.
pub(super) fn instant(own: Option<Stack>, potion: Potion) -> bool {
    match own.and_then(|s| s.own()) {
        Some(o) if o.removes("potion_contents") => false,
        Some(o) if o.potion.is_some() => {
            o.potion.as_ref().and_then(|c| c.potion).is_some_and(Potion::has_instant_effects)
        }
        _ => potion.has_instant_effects(),
    }
}

/// Whether the contents are a water bottle's.
pub(super) fn is_water(own: Option<Stack>, potion: Potion) -> bool {
    match own.and_then(|s| s.own()) {
        Some(o) if o.removes("potion_contents") => false,
        Some(o) if o.potion.is_some() => o.potion.as_ref().is_some_and(|c| c.potion == Some(Potion::WATER)),
        _ => potion.is_water(),
    }
}

/// Writes the stack beside a saved entity's potion.
pub(super) fn save(own: Option<Stack>, v: &mut Value) {
    if own.is_some() {
        v["item"] = crate::inventory::stack_to_string(own).into();
    }
}

/// The stack [`save`] wrote.
pub(super) fn saved(v: &Value) -> Option<Stack> {
    crate::inventory::stack_from_str(v["item"].as_str()?)?
}

pub(super) fn load(v: &Value) -> Option<Stack> {
    own(&saved(v)?)
}

/// What a guest needs of the stack: only the colour it draws in.
pub fn for_guests(own: Option<Stack>) -> Option<[u8; 3]> {
    colour(own)
}

/// A stand-in stack for what [`for_guests`] sent. v1.14 Track 19: an arrow
/// may send an alpha too ([`super::Arrow::looks_tipped`]).
pub fn from_host(v: &Value) -> Option<Stack> {
    let [r, g, b, a] = [0, 1, 2, 3].map(|i| v[i].as_u64().and_then(|c| u8::try_from(c).ok()));
    let colour = i32::from_be_bytes([a.unwrap_or(0), r?, g?, b?]);
    let water = Stack::new(Item::splash_potion(Potion::WATER), 1);
    water.with_own("potion_contents", Some(&json!({ "custom_color": colour }))).ok()
}
