//! v1.14 Track 6: the icon of a potion, splash potion, lingering potion or
//! tipped arrow whose stack has its own `potion_contents`. Java draws them
//! all in two layers, the liquid (`potion_overlay`, `tipped_arrow_head`)
//! tinted by the contents' colour (the `minecraft:potion` tint source,
//! `PotionContents.getColorOr`) under the bottle or the shaft. The game bakes a sprite
//! for each potion instead, so a colour no potion has is drawn as a small
//! model: the item's own sprite, and over it the liquid's, which is white,
//! in that colour.

use crate::inventory::Stack;
use crate::item::Item;
use crate::potion::Potion;
use crate::resource_pack::models::sprite_quads;
use crate::world::block::tex;

use super::item_display::GENERATED;
use super::item_models::Mesh;

/// The liquid of the potion, the splash potion and the lingering potion,
/// then the tipped arrow's head and its shaft (`docs/architecture.md`).
pub const TEX: u16 = 5685;
pub const TEX_END: u16 = TEX + 5;

/// How far a liquid lies over its bottle, so that neither shows through.
const LIFT: f32 = 1.0 / 2048.0;

/// What layer `layer` is a part of, and whether it is the part the
/// contents colour.
pub fn part(layer: u16) -> Option<(crate::item::Sprite, bool)> {
    use crate::item::Sprite::*;
    const WHITE: [u8; 3] = [255; 3];
    Some(match layer.checked_sub(TEX)? {
        0 => (Bottle(Some(WHITE)), true),
        1 => (SplashBottle(WHITE), true),
        2 => (LingeringBottle(WHITE), true),
        3 => (TintedArrow(WHITE), true),
        4 => (TintedArrow(WHITE), false),
        _ => return None,
    })
}

/// The solid texels of the three bottles, the arrow's head and its shaft,
/// a row each with the leftmost in the lowest bit: the edges the sprites
/// are extruded along.
pub const MASKS: [[u16; 16]; 5] = [
    [
        0x03C0, 0x03C0, 0x03C0, 0x03C0, 0x03C0, 0x07E0, 0x0FF0, 0x1FF8, 0x1FF8, 0x1FF8, 0x1FF8, 0x1FF8, 0x1FF8, 0x0FF0,
        0x07E0, 0,
    ],
    [
        0, 0x03C0, 0x03C0, 0x03C0, 0x07E0, 0x0FF0, 0x1FF8, 0x3FFC, 0x3FFC, 0x3FFC, 0x3FFC, 0x3FFC, 0x3FFC, 0x1FF8,
        0x0FF0, 0x07E0,
    ],
    [
        0, 0, 0x07E0, 0x03C0, 0x03C0, 0x07E0, 0x0FF0, 0x1FF8, 0x1FF8, 0x3FFC, 0x3FFC, 0x3FFC, 0x1FF8, 0x1FF8, 0x0FF0,
        0x07E0,
    ],
    [0, 0, 0x3000, 0x3E00, 0x1C00, 0x1800, 0x1000, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0x0400, 0x0200, 0x0100, 0x0080, 0x0040, 0x0028, 0x001C, 0x003E, 0x001E, 0x000E, 0],
];

/// The colour `stack`'s own contents give its icon, `None` where its
/// item's sprite already has it.
pub fn colour(stack: &Stack) -> Option<[u8; 3]> {
    let own = stack.own()?;
    if !own.removes("potion_contents") {
        return own.potion.as_ref().map(|c| c.colour()).filter(|_| kind(stack.item).is_some());
    }
    kind(stack.item).map(|_| crate::potion::WATER_COLOUR)
}

/// Which of the four `item` is.
fn kind(item: Item) -> Option<usize> {
    if item.as_potion().is_some() {
        Some(0)
    } else if item.as_splash_potion().is_some() {
        Some(1)
    } else if item == Item::LINGERING_POTION {
        Some(2)
    } else {
        (item == Item::TIPPED_ARROW).then_some(3)
    }
}

/// The model `stack` is drawn with, `None` without a colour of its own.
pub fn mesh(stack: &Stack) -> Option<Mesh> {
    let ([r, g, b], kind) = (colour(stack)?, kind(stack.item)?);
    let bottle = match kind {
        0 => Item::potion(Potion::WATER).flat_layer()?,
        1 => Item::splash_potion(Potion::WATER).flat_layer()?,
        2 => crate::item::stack_flat_layer(&Stack::new(Item::LINGERING_POTION, 1))?,
        _ => TEX + 4,
    };
    let mut quads = Vec::with_capacity(96);
    sprite_quads(bottle, Some(&MASKS[if kind == 3 { 4 } else { kind }]), 0.0, &mut |q| quads.push(q));
    let first = quads.len();
    // The liquid lies inside the bottle's outline; the arrow's head has its own.
    let edges = (kind == 3).then_some(&MASKS[3]);
    sprite_quads(TEX + kind as u16, edges, LIFT, &mut |q| quads.push(q));
    quads[first..].iter_mut().for_each(|q| q.tint = Some([r, g, b, 255]));
    debug_assert!(tex::item_index(bottle).is_some() || bottle == TEX + 4);
    Some(Mesh { quads, display: GENERATED })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(text: &str) -> Stack {
        crate::agent::item_argument::parse(text).unwrap_or_else(|e| panic!("{text}: {e}"))
    }

    /// Java's `item/potion`, `item/splash_potion`, `item/lingering_potion`
    /// and `item/tipped_arrow` models: the first layer takes the contents'
    /// colour, the second none.
    #[test]
    fn a_colour_of_its_own_tints_only_the_liquid() {
        for (i, item) in ["potion", "splash_potion", "lingering_potion", "tipped_arrow"].iter().enumerate() {
            let own = stack(&format!("{item}[potion_contents={{custom_color:66051}}]"));
            assert_eq!(colour(&own), Some([1, 2, 3]), "{item}");
            let mesh = mesh(&own).unwrap();
            for q in &mesh.quads {
                let liquid = q.layer == TEX + i as u16;
                assert_eq!(q.tint, liquid.then_some([1, 2, 3, 255]), "{item}, layer {}", q.layer);
            }
            assert!(mesh.quads.iter().any(|q| q.layer == TEX + i as u16), "{item} has a liquid");
        }
        // Without contents Java falls back to water's colour; a brewed potion
        // keeps the sprite the game bakes for it.
        assert_eq!(colour(&stack("potion[!potion_contents]")), Some(crate::potion::WATER_COLOUR));
        for plain in ["potion", "potion[potion_contents={potion:\"healing\"}]", "stick[item_name=\"a\"]"] {
            assert_eq!(colour(&stack(plain)), None, "{plain}");
            assert!(mesh(&stack(plain)).is_none(), "{plain}");
        }
    }
}
