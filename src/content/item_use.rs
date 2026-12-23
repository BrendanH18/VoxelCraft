//! v1.14 Track 7: what a player does with the item it is using, for the
//! hands that draw it: Java's `ItemUseAnimation`, with the ticks
//! `LivingEntity` keeps (`getUseItemRemainingTicks`, `getUseDuration`).
//!
//! The session answers it for its own player
//! ([`crate::session::PlayerSession::using`]); a LAN guest gets everyone's
//! from the host, in the state's optional `use` field.

use crate::{inventory::Stack, item::Item};

/// `ItemUseAnimation`, in its id order (the order is on the wire).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UseAnimation {
    #[default]
    None,
    Eat,
    Drink,
    Block,
    Bow,
    Trident,
    Crossbow,
    Spyglass,
    TootHorn,
    Brush,
    Bundle,
    Spear,
}

impl UseAnimation {
    pub const ALL: [Self; 12] = [
        Self::None,
        Self::Eat,
        Self::Drink,
        Self::Block,
        Self::Bow,
        Self::Trident,
        Self::Crossbow,
        Self::Spyglass,
        Self::TootHorn,
        Self::Brush,
        Self::Bundle,
        Self::Spear,
    ];

    /// `ItemStack.getUseAnimation` for a plain stack of `item` being used.
    pub fn of(item: Item) -> Self {
        match item {
            Item::SHIELD => Self::Block,
            Item::BOW => Self::Bow,
            Item::CROSSBOW | Item::CHARGED_CROSSBOW => Self::Crossbow,
            Item::SPYGLASS => Self::Spyglass,
            _ if super::goat_horn::instrument(item).is_some() => Self::TootHorn,
            Item::BRUSH => Self::Brush,
            crate::weapons::TRIDENT => Self::Trident,
            _ if crate::weapons::is_spear(item) => Self::Spear,
            _ if crate::content::bundle::is_bundle(item) => Self::Bundle,
            _ if item.is_drink() => Self::Drink,
            _ if item.food().is_some() => Self::Eat,
            _ => Self::None,
        }
    }

    /// `ItemStack.getUseAnimation` for `stack` being used: the stack's
    /// `consumable`, its own or its item's, then `blocks_attacks`, then a
    /// spear's `kinetic_weapon` (`Item.getUseAnimation`). The items with a
    /// class of their own for it (`BowItem`, `BrushItem`, `BundleItem`, ...)
    /// answer for themselves, whatever the stack carries.
    pub fn of_stack(stack: &Stack) -> Self {
        let item = Self::of(stack.item);
        if !matches!(item, Self::None | Self::Eat | Self::Drink | Self::Block | Self::Spear) {
            return item;
        }
        match stack.own_consumable() {
            Some(Some(own)) => return Self::named(&own.animation),
            None if matches!(item, Self::Eat | Self::Drink) => return item,
            _ => {}
        }
        if stack.blocks_attacks().is_some() {
            Self::Block
        } else if item == Self::Spear {
            Self::Spear
        } else {
            Self::None
        }
    }

    /// By its name (`ItemUseAnimation.CODEC`).
    fn named(name: &str) -> Self {
        let i = crate::inventory::own::ANIMATIONS.iter().position(|n| *n == name);
        i.map_or(Self::None, |i| Self::ALL[i])
    }
}

/// The longest use (`Item.APPROXIMATELY_INFINITE_USE_DURATION`).
pub const LONGEST: u32 = 72_000;

/// An item in use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Using {
    pub animation: UseAnimation,
    /// The off-hand uses it (`getUsedItemHand`).
    pub off: bool,
    /// Ticks used so far (`getTicksUsingItem`).
    pub ticks: u32,
    /// `ItemStack.getUseDuration`.
    pub duration: u32,
}

impl Using {
    /// `stack` in use, or `None` once its use has run out (Java poses only
    /// with `useItemRemainingTicks > 0`).
    pub fn new(stack: &Stack, off: bool, ticks: u32, duration: u32) -> Option<Self> {
        (ticks < duration).then(|| Self { animation: UseAnimation::of_stack(stack), off, ticks, duration })
    }

    /// `getUseItemRemainingTicks`.
    pub fn remaining(&self) -> u32 {
        self.duration.saturating_sub(self.ticks)
    }

    /// For the LAN state: `[animation, off, ticks, duration]`.
    pub fn to_json(self) -> serde_json::Value {
        serde_json::json!([self.animation as u8, u8::from(self.off), self.ticks, self.duration])
    }

    /// Reads [`Self::to_json`]; anything out of range is no use at all.
    pub fn from_json(v: &serde_json::Value) -> Option<Self> {
        let v = v.as_array().filter(|v| v.len() == 4)?;
        let at = |i: usize| v[i].as_u64().and_then(|n| u32::try_from(n).ok());
        let animation = *UseAnimation::ALL.get(at(0)? as usize)?;
        let (ticks, duration) = (at(2)?, at(3)?);
        (duration <= LONGEST && ticks < duration).then_some(Self { animation, off: at(1)? != 0, ticks, duration })
    }
}

/// How a hand draws the item it uses: [`Using`] within the frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UsePose {
    pub animation: UseAnimation,
    /// `useItemRemainingTicks - partialTicks + 1`.
    pub remaining: f32,
    pub duration: f32,
}

impl UsePose {
    /// `partial` is the part of the tick gone by, 0 to 1.
    pub fn new(using: Using, partial: f32) -> Self {
        let remaining = using.remaining() as f32 - partial + 1.0;
        Self { animation: using.animation, remaining, duration: using.duration as f32 }
    }

    /// Ticks the item has been held (`useDuration - remaining`), never
    /// below 0 in the first tick.
    pub fn held(&self) -> f32 {
        (self.duration - self.remaining).max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_use_javas_animations() {
        for (item, animation) in [
            (Item::SHIELD, UseAnimation::Block),
            (Item::BOW, UseAnimation::Bow),
            (Item::CROSSBOW, UseAnimation::Crossbow),
            (crate::weapons::TRIDENT, UseAnimation::Trident),
            (Item::SPYGLASS, UseAnimation::Spyglass),
            (Item::GOAT_HORN, UseAnimation::TootHorn),
            (Item::BRUSH, UseAnimation::Brush),
            (Item::BREAD, UseAnimation::Eat),
            (Item::HONEY_BOTTLE, UseAnimation::Drink),
            (Item::STICK, UseAnimation::None),
        ] {
            assert_eq!(UseAnimation::of(item), animation, "{item:?}");
        }
        // Each instrument's horn is an item of its own here.
        for i in 0..crate::content::goat_horn::INSTRUMENTS {
            let horn = Item(Item::GOAT_HORN.0 + u16::from(i));
            assert_eq!(UseAnimation::of(horn), UseAnimation::TootHorn, "{horn:?}");
        }
        // `ItemUseAnimation`'s ids.
        for (i, a) in UseAnimation::ALL.into_iter().enumerate() {
            assert_eq!(a as usize, i);
        }
    }

    /// `Item.getUseAnimation` and the classes that override it.
    #[test]
    fn a_stacks_own_components_change_its_animation() {
        use crate::agent::item_argument::parse;
        for (stack, animation) in [
            ("bread", UseAnimation::Eat),
            ("bread[!consumable]", UseAnimation::None),
            ("bread[consumable={animation:\"toot_horn\"}]", UseAnimation::TootHorn),
            ("stick[consumable={}]", UseAnimation::Eat),
            ("stick[consumable={animation:\"none\"},blocks_attacks={}]", UseAnimation::None),
            ("bread[!consumable,blocks_attacks={}]", UseAnimation::Block),
            ("diamond_sword[blocks_attacks={}]", UseAnimation::Block),
            ("shield[!blocks_attacks]", UseAnimation::None),
            ("iron_spear", UseAnimation::Spear),
            ("iron_spear[blocks_attacks={}]", UseAnimation::Block),
            ("bow[consumable={animation:\"drink\"}]", UseAnimation::Bow),
            ("spyglass[blocks_attacks={}]", UseAnimation::Spyglass),
            ("brush[consumable={}]", UseAnimation::Brush),
        ] {
            assert_eq!(UseAnimation::of_stack(&parse(stack).unwrap()), animation, "{stack}");
        }
        for (i, name) in crate::inventory::own::ANIMATIONS.into_iter().enumerate() {
            assert_eq!(UseAnimation::named(name) as usize, i, "{name}");
        }
    }

    #[test]
    fn a_guest_reads_back_what_the_host_sends_and_nothing_else() {
        let u = Using { animation: UseAnimation::Block, off: true, ticks: 7, duration: LONGEST };
        assert_eq!(Using::from_json(&u.to_json()), Some(u));
        for bad in [
            serde_json::json!(null),
            serde_json::json!([3, 0, 1]),
            serde_json::json!([12, 0, 1, 5]),
            serde_json::json!([3, 0, 5, 5]),
            serde_json::json!([3, 0, 5, 72_001]),
            serde_json::json!([3, 0, -1, 72_000]),
            serde_json::json!(["3", 0, 1, 5]),
        ] {
            assert_eq!(Using::from_json(&bad), None, "{bad}");
        }
    }

    #[test]
    fn a_pose_counts_as_java_does_within_the_tick() {
        let using = |ticks| Using { animation: UseAnimation::Bow, off: false, ticks, duration: 72_000 };
        // `useDuration - (useItemRemainingTicks - partialTicks + 1)`.
        assert_eq!(UsePose::new(using(10), 0.5).held(), 9.5);
        assert_eq!(UsePose::new(using(0), 0.5).held(), 0.0);
        assert_eq!(UsePose::new(Using { duration: 200, ..using(6) }, 0.25).remaining, 194.75);
    }
}
