//! v0.18 Track 5: the recipe book's per-tick unlock criteria for one player.

use glam::IVec3;

use super::PlayerSession;
use super::events::{Fact, Trigger, java_id};
use crate::crafting::{Grid, book::grid_recipe};
use crate::inventory::Stack;
use crate::item::Item;
use crate::rules::GameMode;
use crate::world::World;

impl PlayerSession {
    /// Checks this tick's recipe unlock criteria (`crafting::book::state`):
    /// the inventory slots that changed, and whether the player's box is
    /// inside water (`enter_block`, from `Entity.checkInsideBlocks`, which
    /// spectators skip).
    pub fn tick_recipe_book(&mut self, world: &World) {
        let in_water = self.mode != GameMode::Spectator && self.inside_water(world);
        for stack in self.recipe_book.tick(&self.inventory, in_water) {
            self.record(Trigger::InventoryChanged.item(stack));
        }
        // v1.7 Track 1: `RECIPE_UNLOCKED` for what the book learnt since
        // the last tick (unlock criteria, crafting, `/recipe`, rewards).
        for id in self.recipe_book.take_unlocked() {
            if self.wants(Trigger::RecipeUnlocked) {
                self.record(Fact { id: id.name().into_owned(), ..Trigger::RecipeUnlocked.fact() });
            }
        }
    }

    /// `RecipeCraftingHolder.awardUsedRecipes`: taking what `grid` makes
    /// teaches its recipe and fires `RECIPE_CRAFTED`. Call before the grid's
    /// items are used up.
    pub fn crafted(&mut self, grid: &Grid) {
        self.recipe_book.crafted(grid);
        let pot = Item::from(crate::world::utilities::DECORATED_POT);
        let id = match grid_recipe(grid) {
            Some(id) => id.name().into_owned(),
            // A special recipe, which the book doesn't list.
            None if grid.result().is_some_and(|s| s.item == pot) => "decorated_pot".to_string(),
            None => return,
        };
        self.used_recipe(id, grid.cells.iter().flatten().copied().collect());
    }

    /// A smithing take teaches the recipe and fires `RECIPE_CRAFTED`.
    /// Upgrades are named for the result, trims for the template. A pack
    /// supplies its own ID and can omit the template or addition.
    pub(super) fn smithed(&mut self, result: Stack, pack: Option<String>, inputs: [Option<Stack>; 3]) {
        let id = match (pack, inputs[0]) {
            (Some(id), _) => crate::datapack::bare(&id).to_string(),
            (_, Some(t)) if t.item == Item::NETHERITE_UPGRADE => java_id(&result) + "_smithing",
            (_, Some(t)) => java_id(&t) + "_smithing_trim",
            _ => return,
        };
        self.recipe_book.unlock_names(&[&id]);
        self.used_recipe(id, inputs.into_iter().flatten().collect());
    }

    fn used_recipe(&mut self, id: String, items: Vec<Stack>) {
        if self.wants(Trigger::RecipeCrafted) {
            self.record(Fact { id, items, ..Trigger::RecipeCrafted.fact() });
        }
    }

    /// Whether a water cell (not a bubble column or waterlogged block, which
    /// are other block states in Java) overlaps the player's box, shrunk by
    /// Java's 1.0E-5 margin.
    fn inside_water(&self, world: &World) -> bool {
        let (min, max) = self.player.collision_shape().aabb(self.player.pos);
        let lo = (min + 1.0e-5).floor().as_ivec3();
        let hi = (max - 1.0e-5).floor().as_ivec3();
        (lo.x..=hi.x).any(|x| {
            (lo.y..=hi.y).any(|y| {
                (lo.z..=hi.z).any(|z| {
                    world
                        .get_block(IVec3::new(x, y, z))
                        .is_some_and(|b| b.is_water() && !crate::world::bubble::is_column(b))
                })
            })
        })
    }
}
