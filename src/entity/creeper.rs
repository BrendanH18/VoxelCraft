//! v1.14 Track 5: lighting a creeper by hand (`Creeper.mobInteract`).
//!
//! An item in `#creeper_igniters` (flint and steel, a fire charge) lights
//! it. `Creeper.tick` then puts the swell back up each tick, so neither its
//! `SwellGoal` nor a target that walks away puts the fuse out.
use super::*;
use crate::datapack::game_tags::{ItemTag, item_or};
use crate::event_cues::Cue;
use crate::inventory::Stack;
use crate::item::Item;

/// What lighting it takes from the hand: `shrink(1)` for a stack that
/// doesn't wear (`isDamageableItem`), else a point of wear.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lit {
    Spent,
    Worn,
}

/// `#creeper_igniters`, as the packs leave it.
fn igniter(item: Item) -> bool {
    item_or(ItemTag::CreeperIgniters, item, || matches!(item, Item::FLINT_AND_STEEL | Item::FIRE_CHARGE))
}

impl Entities {
    /// `Creeper.mobInteract` for a player holding `held` on mob `index`.
    /// A creeper already lit takes it again, as Java's does.
    pub fn light_creeper(&mut self, index: usize, held: Option<Stack>) -> Option<Lit> {
        let m = self.mobs.get_mut(index)?;
        let held = held?;
        if m.kind != MobKind::Creeper || !m.alive() || !igniter(held.item) {
            return None;
        }
        m.ignited = true;
        let cue = if held.item == Item::FIRE_CHARGE { Cue::FireChargeUse } else { Cue::FlintAndSteelUse };
        // `getSoundSource`: the creeper's, not the item's.
        let (sound, pos) = (MobSound::EventFrom(cue, m.kind), m.pos);
        self.play_sound_at(sound, pos);
        Some(if held.durability().is_some() { Lit::Worn } else { Lit::Spent })
    }
}
