//! v1.9 Track 1 recipes: the 52 Java 26.4 adds for its ice, snow brick and
//! calcite blocks (`data/minecraft/recipe`; `tests/fixtures/java/26.4/recipes.json`).
//! The calcite stairs, slab and wall's crafting recipes are the v0.7 ones
//! (`crafting::STONE_SHAPES`), which match Java's and return now that those
//! forms are no longer retired; their stonecutting is here.
//!
//! - Packed ice bricks from four packed ice, chiseled packed ice from two
//!   packed ice brick slabs; snow bricks from four snow blocks; polished
//!   calcite from four calcite and its bricks from four polished calcite;
//!   two calcite pillars from two calcite.
//! - Each family's stairs (4), slab (6) and wall (6).
//! - Stonecutting: packed ice cuts into packed ice bricks, chiseled packed
//!   ice and the brick shapes, the bricks into their shapes and chiseled
//!   packed ice; calcite into its own shapes, the pillar, polished calcite,
//!   polished calcite bricks and both their shapes; polished calcite into
//!   its shapes, the bricks and theirs; the bricks into their shapes. A
//!   slab is two. Snow bricks have no stonecutter recipes.

use super::{Recipe, b, ingredient, shaped};
use crate::item::Item;
use crate::world::block::Block;
use crate::world::forms;
use crate::world::gadgets::PACKED_ICE;
use crate::world::ice_calcite as ic;

const STAIRS: &[&str] = &["#  ", "## ", "###"];
const SLAB: &[&str] = &["###"];
const WALL: &[&str] = &["###", "###"];
const SQUARE: &[&str] = &["##", "##"];
const COLUMN: &[&str] = &["#", "#"];

pub(super) fn add(r: &mut Vec<Recipe>) {
    let one = |block: Block| ingredient(b(block));
    r.push(shaped(SQUARE, &[('#', one(PACKED_ICE))], b(ic::PACKED_ICE_BRICKS), 4));
    r.push(shaped(COLUMN, &[('#', one(ic::slab(0)))], b(ic::CHISELED_PACKED_ICE), 1));
    r.push(shaped(SQUARE, &[('#', one(Block::SNOW))], b(ic::SNOW_BRICKS), 4));
    r.push(shaped(COLUMN, &[('#', one(Block::CALCITE))], b(ic::CALCITE_PILLAR), 2));
    r.push(shaped(&["SS", "SS"], &[('S', one(Block::CALCITE))], b(ic::POLISHED_CALCITE), 4));
    r.push(shaped(SQUARE, &[('#', one(ic::POLISHED_CALCITE))], b(ic::POLISHED_CALCITE_BRICKS), 4));
    for f in 0..4u16 {
        let mat = one(ic::SHAPE_BASES[f as usize]);
        r.push(shaped(STAIRS, &[('#', mat)], b(ic::stairs(f)), 4));
        r.push(shaped(SLAB, &[('#', mat)], b(ic::slab(f)), 6));
        r.push(shaped(WALL, &[('#', mat)], b(ic::wall(f)), 6));
    }
}

/// Java 26.4's stonecutting recipes for these blocks and the calcite
/// shapes: input, output and count.
pub fn stonecutting() -> Vec<(Item, Item, u8)> {
    let mut out = Vec::new();
    // Family `f`'s stairs, slab (two) and wall from `input`.
    let shapes = |out: &mut Vec<(Item, Item, u8)>, input: Block, f: u16| {
        out.push((b(input), b(ic::stairs(f)), 1));
        out.push((b(input), b(ic::slab(f)), 2));
        out.push((b(input), b(ic::wall(f)), 1));
    };
    for input in [PACKED_ICE, ic::PACKED_ICE_BRICKS] {
        if input == PACKED_ICE {
            out.push((b(input), b(ic::PACKED_ICE_BRICKS), 1));
        }
        out.push((b(input), b(ic::CHISELED_PACKED_ICE), 1));
        shapes(&mut out, input, 0);
    }
    let calcite = Block::CALCITE;
    out.push((b(calcite), b(ic::CALCITE_PILLAR), 1));
    out.push((b(calcite), b(forms::stone_id(8, 0)), 1));
    out.push((b(calcite), b(forms::stone_id(8, 4)), 2));
    out.push((b(calcite), b(forms::stone_id(8, 5)), 1));
    for (i, input) in [calcite, ic::POLISHED_CALCITE, ic::POLISHED_CALCITE_BRICKS].into_iter().enumerate() {
        // Polished calcite (family 2) and its bricks (family 3), from
        // every form above them.
        for f in (i as u16).max(1) + 1..4 {
            let full = ic::SHAPE_BASES[f as usize];
            if full != input {
                out.push((b(input), b(full), 1));
            }
            shapes(&mut out, input, f);
        }
    }
    out
}
