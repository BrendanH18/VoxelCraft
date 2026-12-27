//! v0.14 harnesses (Java 26.3 `data/minecraft/recipe`): `white_harness.json`
//! and the other colours, three leather over glass, the colour's wool and
//! glass; `dye_white_harness.json` and the others, any other colour's
//! harness and a dye.

use super::{GLASS, Ingredient, Recipe, color_ingredients, other_colors, shaped, shapeless};
use crate::color::DyeColor;
use crate::content::harness::harness;
use crate::item::Item;

pub(super) fn add(r: &mut Vec<Recipe>) {
    static DYES: [[Item; 1]; 16] = color_ingredients(0);
    static WOOLS: [[Item; 1]; 16] = color_ingredients(1);
    // For each colour, the other fifteen harnesses (the recipe leaves out
    // the result's own colour).
    static OTHER_HARNESSES: [[Item; 15]; 16] = other_colors(8);
    const LEATHER: Ingredient = &[Item::LEATHER];
    for (i, c) in DyeColor::ALL.into_iter().enumerate() {
        r.push(shaped(&["LLL", "G#G"], &[('L', LEATHER), ('G', GLASS), ('#', &WOOLS[i])], harness(c), 1));
        r.push(shapeless(&[&DYES[i], &OTHER_HARNESSES[i]], harness(c), 1));
    }
}
