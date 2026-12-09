//! v1.9 Track 3: Java 26.4's ice ball (`Items.ICE_BALL`, `IceBallItem`).
//! Thrown, it flies as a snowball does and hurts what it hits by
//! `ceil(speed * 1.3)` (`IceBall.getDamage`); it brews awkward potions
//! into Potions of Freezing. The projectile is `entity::thrown::Kind::IceBall`.

use crate::item::{Item, ItemInfo, ItemKind, Sprite};

/// `Items.ICE_BALL` (reserved 2271..=2279; 2271..=2274 are the freezing
/// potions and their splash potions).
pub const ICE_BALL: Item = Item(2275);

/// `Items.ICE_BALL`'s properties: `stacksTo(16)`, no cooldown.
pub const MAX_STACK: u8 = 16;

/// `IceBall.BASE_DAMAGE`.
pub const BASE_DAMAGE: f32 = 1.3;

/// `IceBall.getDamage`: `ceil(clamp(|motion| * 1.3, 0, 2147483647))`,
/// with the motion in blocks a tick (the thrower's own motion is in it).
pub fn damage(speed_per_tick: f64) -> f32 {
    // `(float) getDeltaMovement().length()`, then float arithmetic.
    (speed_per_tick as f32 * BASE_DAMAGE).clamp(0.0, 2.147_483_6e9).ceil()
}

pub(crate) fn item_info(item: Item) -> Option<ItemInfo> {
    (item == ICE_BALL).then_some(ItemInfo {
        name: "ice ball",
        kind: ItemKind::Material,
        max_stack: MAX_STACK,
        sprite: Sprite::IceBall,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ice_ball_is_an_item_that_stacks_to_sixteen() {
        assert_eq!(ICE_BALL.name(), "ice ball");
        assert_eq!(Item::from_name("ice_ball"), Some(ICE_BALL));
        assert_eq!(ICE_BALL.max_stack(), 16);
        // A thrown ball's 1.5 blocks a tick: ceil(1.95) = 2.
        assert_eq!(damage(1.5), 2.0);
        assert_eq!(damage(0.0), 0.0);
        assert_eq!(damage(2.4), 4.0);
    }
}
