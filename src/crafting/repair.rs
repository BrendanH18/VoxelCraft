//! v1.0 second gap round R5: Java 26.3's `RepairItemRecipe`
//! (`crafting_special_repairitem`): two worn stacks of one damageable item
//! combine into a fresh one.

use crate::inventory::Stack;
use crate::item::Item;

/// Java has one crossbow item; the game's loaded crossbow is a second item
/// that Java tells apart only by its `charged_projectiles`.
fn base(item: Item) -> Item {
    if item == Item::CHARGED_CROSSBOW { Item::CROSSBOW } else { item }
}

/// `RepairItemRecipe.assemble` for the grid's occupied stacks in reading
/// order: exactly two (`ingredientCount() == 2`), the same item, one each,
/// both with `max_damage`. The result restores both stacks' remaining uses
/// plus 5% of the maximum, keeps only the curses (each at the higher
/// level) and drops every other component, a name and repair cost too.
pub fn result(stacks: &[Stack]) -> Option<Stack> {
    let [first, second] = stacks else { return None };
    let item = base(first.item);
    if base(second.item) != item || first.count != 1 || second.count != 1 {
        return None;
    }
    let max = item.durability()?;
    let remaining = |s: &Stack| i32::from(max) - i32::from(s.damage);
    let restored = remaining(first) + remaining(second) + i32::from(max) * 5 / 100;
    let mut out = Stack::new(item, 1);
    out.damage = (i32::from(max) - restored).max(0) as u16;
    for (e, _) in first.enchants.iter().chain(second.enchants.iter()) {
        if e.def().curse {
            out.enchants.set(e, first.enchants.level(e).max(second.enchants.level(e)));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enchant::{Enchantment, Enchants};

    #[test]
    fn two_worn_tools_combine_with_a_five_percent_bonus_and_only_their_curses() {
        let mut a = Stack::new(Item::tool(crate::item::ToolKind::Pickaxe, crate::item::Tier::Diamond), 1);
        let mut b = a;
        let max = Item::tool(crate::item::ToolKind::Pickaxe, crate::item::Tier::Diamond).durability().unwrap();
        assert_eq!(max, 1561);
        a.damage = 1000;
        b.damage = 1200;
        a.enchants = Enchants::NONE.with(Enchantment::Efficiency, 5).with(Enchantment::VanishingCurse, 1);
        b.enchants = Enchants::NONE.with(Enchantment::BindingCurse, 1);
        a.repair_cost = 3;
        let out = result(&[a, b]).unwrap();
        // 561 + 361 + 78 = 1000 remaining.
        assert_eq!(out.damage, 561);
        assert_eq!(out.repair_cost, 0);
        assert_eq!(
            out.enchants,
            Enchants::NONE.with(Enchantment::VanishingCurse, 1).with(Enchantment::BindingCurse, 1)
        );
        // Nearly whole tools give a whole one, never negative wear.
        a.damage = 1;
        b.damage = 0;
        assert_eq!(result(&[a, b]).unwrap().damage, 0);
        // Unworn ones combine too (Java needs only the components).
        assert!(result(&[Stack::new(Item::SHEARS, 1), Stack::new(Item::SHEARS, 1)]).is_some());
        // Different items, three stacks, stacked or undamageable items don't.
        assert!(
            result(&[a, Stack::new(Item::tool(crate::item::ToolKind::Pickaxe, crate::item::Tier::Iron), 1)]).is_none()
        );
        assert!(result(&[a, b, b]).is_none());
        assert!(result(&[Stack::new(Item::STICK, 1), Stack::new(Item::STICK, 1)]).is_none());
        assert!(result(&[Stack::new(Item::BUCKET, 1), Stack::new(Item::BUCKET, 1)]).is_none());
        // A loaded crossbow is Java's crossbow: the result is unloaded.
        let mut loaded = Stack::new(Item::CHARGED_CROSSBOW, 1);
        loaded.entity_data = 1;
        let out = result(&[loaded, Stack::new(Item::CROSSBOW, 1)]).unwrap();
        assert_eq!((out.item, out.entity_data), (Item::CROSSBOW, 0));
    }
}
