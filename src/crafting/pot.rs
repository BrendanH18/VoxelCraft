//! v1.0 second gap round R5: Java 26.3's `DecoratedPotRecipe`
//! (`crafting_decorated_pot`): a brick or pottery sherd above, left, right
//! and below the grid's centre makes a decorated pot with those sides.

use crate::inventory::Stack;
use crate::inventory::components::PotDecorations;
use crate::item::Item;

/// `#decorated_pot_ingredients`: bricks and `#decorated_pot_sherds` (the
/// sherds the game registers).
pub fn is_ingredient(item: Item) -> bool {
    item == Item::BRICK || is_sherd(item)
}

/// `#decorated_pot_sherds`.
pub fn is_sherd(item: Item) -> bool {
    crate::world::archaeology::sherd_index(item).is_some()
}

/// `DecoratedPotRecipe.matches` and `assemble` on a 3 x 3 grid: the four
/// occupied cells trim to 3 x 3 (`ingredientCount() == 4`), back at the top
/// middle, left and right beside the centre, front at the bottom middle.
/// Each side keeps one of its stack (`ItemStackTemplate.fromNonEmptyStack`,
/// components and all). Java's registry lists `decorated_pot` before
/// `decorated_pot_simple`, so four bricks make a pot with four brick sides.
pub fn result(size: usize, cells: &[Option<Stack>; 9]) -> Option<Stack> {
    if size != 3 || cells.iter().flatten().count() != 4 {
        return None;
    }
    let side = |i: usize| cells[i].filter(|s| is_ingredient(s.item)).map(|s| Stack { count: 1, ..s });
    let sides = [side(1)?, side(3)?, side(5)?, side(7)?];
    Some(crate::world::utilities::pots::pot_item(PotDecorations { sides: sides.map(Some) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sherds_and_bricks_around_the_centre_make_a_decorated_pot() {
        let sherd = Item::from_name("angler pottery sherd").unwrap();
        let brick = Stack::new(Item::BRICK, 5);
        let mut cells = [None; 9];
        cells[1] = Some(Stack::new(sherd, 2));
        cells[3] = Some(brick);
        cells[5] = Some(brick);
        cells[7] = Some(brick);
        let pot = result(3, &cells).unwrap();
        let d = PotDecorations::of(&pot);
        assert_eq!(d.sides[PotDecorations::BACK], Some(Stack::new(sherd, 1)));
        assert_eq!(d.sides[PotDecorations::FRONT], Some(Stack::new(Item::BRICK, 1)));
        // The 2 x 2 grid, a filled centre, a wrong item or a missing side fail.
        assert!(result(2, &cells).is_none());
        let mut centre = cells;
        centre[4] = Some(brick);
        assert!(result(3, &centre).is_none());
        let mut stick = cells;
        stick[7] = Some(Stack::new(Item::STICK, 1));
        assert!(result(3, &stick).is_none());
        let mut moved = cells;
        moved[7] = None;
        moved[8] = Some(brick);
        assert!(result(3, &moved).is_none());
        // Four bricks: the special recipe, with four brick sides.
        let mut bricks = [None; 9];
        for i in [1, 3, 5, 7] {
            bricks[i] = Some(brick);
        }
        assert_eq!(PotDecorations::of(&result(3, &bricks).unwrap()), PotDecorations::all_brick());
        assert_eq!(crate::world::block::Block::from_name("decorated pot").map(Item::from), Some(pot.item));
    }
}
