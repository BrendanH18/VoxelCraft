//! Smithing recipes. Netherite transforms are deliberately separate from
//! crafting: one upgrade template, one piece of diamond gear and one
//! Netherite ingot make the matching Netherite item. v0.15 Track D adds
//! Java's `smithing_trim` recipes: a trim template, a piece of trimmable
//! armor and a trim material give the armor that trim
//! ([`crate::content::trim::apply`]).

use crate::inventory::Stack;
use crate::item::{ArmorMaterial, Item, Tier};

/// v1.7 Track 1: whether a data pack's smithing recipe takes `item` in
/// `slot` (0 template, 1 base, 2 addition).
fn pack_accepts(slot: usize, item: Item) -> bool {
    crate::datapack::active::active().is_some_and(|a| a.recipes.smithing_accepts(slot, item))
}

pub fn is_template(item: Item) -> bool {
    item == Item::NETHERITE_UPGRADE || crate::content::trim::template_pattern(item).is_some() || pack_accepts(0, item)
}

/// The Netherite upgrade's bases: diamond gear.
pub fn is_upgrade_base(item: Item) -> bool {
    // v1.13 Track 1: a mod's tool only borrows its tier.
    if crate::mods::content::owns_item(item.0) {
        return false;
    }
    matches!(item.as_tool(), Some((_, Tier::Diamond)))
        || matches!(item.as_armor(), Some((_, ArmorMaterial::Diamond)))
        || item == crate::weapons::spear(Tier::Diamond)
        || netherite_body_armor(item).is_some()
}

/// Any smithing base: the Netherite upgrade's, or `#trimmable_armor`.
pub fn is_base(item: Item) -> bool {
    crate::inventory::components::trimmable(item) || is_upgrade_base(item) || pack_accepts(1, item)
}

/// `recipe/netherite_{horse,nautilus}_armor_smithing.json`: diamond horse or
/// nautilus armor becomes the netherite one.
fn netherite_body_armor(item: Item) -> Option<Item> {
    use crate::equipment::{BodyArmor, horse_armor, nautilus_armor};
    match item.body_armor()? {
        (BodyArmor::Horse, ArmorMaterial::Diamond) => horse_armor(ArmorMaterial::Netherite),
        (BodyArmor::Nautilus, ArmorMaterial::Diamond) => nautilus_armor(ArmorMaterial::Netherite),
        _ => None,
    }
}

pub fn is_addition(item: Item) -> bool {
    item == Item::NETHERITE_INGOT || crate::content::trim::provides_material(item).is_some() || pack_accepts(2, item)
}

/// The smithing table's result for its three slots (`SmithingMenu.createResult`):
/// a data pack's recipe first (v1.7 Track 1; its template or addition may
/// be absent), then the built-in ones unless a pack replaced the one that
/// matches. With the pack recipe's id when one matched.
pub fn result(
    template: Option<Stack>,
    base: Option<Stack>,
    addition: Option<Stack>,
) -> Option<(Stack, Option<String>)> {
    if let Some(a) = crate::datapack::active::active()
        && let Some(found) = a.recipes.smith(template, base, addition)
    {
        let (i, out) = found?;
        return Some((out, Some(a.recipes.recipes[i].id.clone())));
    }
    upgrade(template?, base?, addition?).map(|s| (s, None))
}

/// Applies the Netherite upgrade recipe. The result copies the base stack's
/// damage, enchantments, prior-work penalty and custom name, like Java's
/// `SmithingTransformRecipe`.
pub fn upgrade(template: Stack, base: Stack, addition: Stack) -> Option<Stack> {
    if crate::content::trim::template_pattern(template.item).is_some() {
        return crate::content::trim::apply(template, base, addition);
    }
    if template.item != Item::NETHERITE_UPGRADE || addition.item != Item::NETHERITE_INGOT {
        return None;
    }
    // `recipe/netherite_spear_smithing.json`.
    if base.item == crate::weapons::spear(Tier::Diamond) {
        return Some(Stack { item: crate::weapons::spear(Tier::Netherite), count: 1, ..base });
    }
    if let Some(item) = netherite_body_armor(base.item) {
        return Some(Stack { item, count: 1, ..base });
    }
    let item = match base.item.as_tool() {
        _ if !is_upgrade_base(base.item) => return None,
        Some((kind, Tier::Diamond)) => Item::tool(kind, Tier::Netherite),
        _ => match base.item.as_armor() {
            Some((piece, ArmorMaterial::Diamond)) => Item::armor(piece, ArmorMaterial::Netherite),
            _ => return None,
        },
    };
    Some(Stack { item, count: 1, ..base })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enchant::{Enchantment, Enchants};
    use crate::item::{ArmorPiece, ToolKind};

    fn ingredients(base: Stack) -> (Stack, Stack, Stack) {
        (Stack::new(Item::NETHERITE_UPGRADE, 1), base, Stack::new(Item::NETHERITE_INGOT, 1))
    }

    #[test]
    fn upgrades_every_diamond_tool_and_armor_piece_only() {
        for kind in [ToolKind::Sword, ToolKind::Shovel, ToolKind::Pickaxe, ToolKind::Axe, ToolKind::Hoe] {
            let input = Stack::new(Item::tool(kind, Tier::Diamond), 1);
            let (template, base, addition) = ingredients(input);
            assert_eq!(upgrade(template, base, addition).unwrap().item, Item::tool(kind, Tier::Netherite));
        }
        for piece in ArmorPiece::ALL {
            let input = Stack::new(Item::armor(piece, ArmorMaterial::Diamond), 1);
            let (template, base, addition) = ingredients(input);
            assert_eq!(upgrade(template, base, addition).unwrap().item, Item::armor(piece, ArmorMaterial::Netherite));
        }

        let diamond = Stack::new(Item::DIAMOND, 1);
        let (template, _, addition) = ingredients(diamond);
        assert_eq!(upgrade(template, diamond, addition), None);
        assert_eq!(upgrade(Stack::new(Item::PAPER, 1), diamond, addition), None);
        assert_eq!(upgrade(template, diamond, Stack::new(Item::GOLD_INGOT, 1)), None);
    }

    #[test]
    fn transform_preserves_every_base_stack_component() {
        let base = Stack {
            damage: 417,
            enchants: Enchants::NONE
                .with(Enchantment::Efficiency, 5)
                .with(Enchantment::Unbreaking, 3)
                .with(Enchantment::Mending, 1),
            repair_cost: 31,
            ..Stack::new(Item::tool(ToolKind::Pickaxe, Tier::Diamond), 1).with_name("Silk Digger").unwrap()
        };
        let (template, base, addition) = ingredients(base);
        let result = upgrade(template, base, addition).unwrap();
        assert_eq!(result.item, Item::tool(ToolKind::Pickaxe, Tier::Netherite));
        assert_eq!(
            (result.damage, result.enchants, result.repair_cost),
            (base.damage, base.enchants, base.repair_cost)
        );
        assert_eq!(result.display_name(), "Silk Digger");
    }
}
