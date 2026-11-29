//! Wolf armor's shaped craft and dye recipe entry (the dye grid itself is
//! the shared [`super::dyed::dynamic`]; paired repair is the general
//! [`super::repair`]).
use super::*;
use crate::{color::DyeColor, entity::wolf_armor};
pub(super) fn add(recipes: &mut Vec<Recipe>) {
    recipes.push(shaped(&["X  ", "XXX", "X X"], &[('X', &[Item::ARMADILLO_SCUTE])], Item::WOLF_ARMOR, 1));
    let mut dyed = shapeless(&[&[Item::WOLF_ARMOR], super::dyed::DYES], Item::WOLF_ARMOR, 1);
    dyed.result = wolf_armor::dye(dyed.result, &[DyeColor::White]).expect("wolf armor dye preview");
    recipes.push(dyed);
}
