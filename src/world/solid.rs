//! v1.14 Track 2: Java's `BlockState.isSolid()`, which decides whether a
//! cactus stands beside a block and whether a dirt path lies under one.
//!
//! It isn't the game's [`Block::is_solid`] (a collision shape): Java works it
//! out from the collision shape's size and forces it for some blocks, so a
//! ladder, a chest and a sign count and a carpet and a rail don't.
//! `not_solid.txt` is Java 26.4.1's own answer for each of its blocks,
//! printed by running it. No block has states that differ.

use std::sync::LazyLock;

use super::block::{Block, StateSet};

/// `BlockState.isSolid()`. A mod's block goes by the shape it has.
pub fn is_solid(b: Block) -> bool {
    static SOLID: LazyLock<StateSet> = LazyLock::new(|| {
        let not: rustc_hash::FxHashSet<&str> = include_str!("not_solid.txt").split_whitespace().collect();
        StateSet::of(|b| match crate::commands::blocks::state_java_id(b).filter(|id| !id.contains(':')) {
            Some(id) => !not.contains(id),
            None => crate::entity::legacy_solid(b),
        })
    });
    SOLID.has(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows of Java 26.4.1's answers, one for each way it decides: the size
    /// of the shape, `forceSolidOn` and `forceSolidOff`.
    #[test]
    fn solid_is_javas_answer_and_not_the_collision_shape() {
        for id in ["stone", "glass", "oak_slab", "ladder", "chest", "oak_sign", "oak_fence_gate", "cactus", "ice"] {
            assert!(is_solid(crate::java_registry::block(id, "").unwrap()), "{id}");
        }
        for id in ["air", "water", "white_carpet", "rail", "torch", "short_grass", "snow", "lily_pad", "bamboo_sapling"]
        {
            assert!(!is_solid(crate::java_registry::block(id, "").unwrap()), "{id}");
        }
        // Every name in the list is a block of Java's.
        for id in include_str!("not_solid.txt").split_whitespace() {
            assert!(crate::commands::blocks::property_names(id).is_some(), "{id}");
        }
    }
}
