//! R4 (BLD-03b, ENV-02): which states burn, and how readily, as Java 26.3
//! decides it: `FireBlock.bootStrap`'s ignite and burn odds and the
//! `ignitedByLava` property, from the table in `java_fire_table.rs`
//! (generated from the jar's fixture). Each registered state finds its Java
//! block by name once, the way the fixture tests resolve them
//! ([`crate::java_registry::state_java_ids`]); after that a lookup is an
//! index into a per-state array. VoxelCraft-only states (a few stone
//! shapes Java doesn't have) burn nothing.

use std::collections::HashMap;
use std::sync::OnceLock;

use super::block::{Block, STATE_CAPACITY};
use super::java_fire_table::{FIRE, IGNITED_BY_LAVA};

struct Tables {
    /// `(ignite, burn)` per state (dry odds; the caller zeroes waterlogged states).
    odds: Box<[(u8, u8)]>,
    lava: Box<[bool]>,
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| {
        crate::mods::content::seal();
        let fire_ids = crate::java_registry::state_java_ids(FIRE.iter().map(|&(id, english, _, _)| (id, english)));
        let lava_ids = crate::java_registry::state_java_ids(IGNITED_BY_LAVA.iter().copied());
        let odds_by_id: HashMap<&str, (u8, u8)> = FIRE.iter().map(|&(id, _, i, b)| (id, (i, b))).collect();
        let lava_by_id: std::collections::HashSet<&str> = IGNITED_BY_LAVA.iter().map(|&(id, _)| id).collect();
        let mut odds = vec![(0, 0); STATE_CAPACITY].into_boxed_slice();
        let mut lava = vec![false; STATE_CAPACITY].into_boxed_slice();
        for i in 0..STATE_CAPACITY {
            // v1.13 Track 1: a mod's `flammable` block burns as planks do.
            if let Some(ty) = crate::mods::content::block_type(Block(i as u16)) {
                if ty.def.flammable {
                    odds[i] = (5, 20);
                    lava[i] = true;
                }
                continue;
            }
            let name = Block(i as u16).name();
            if name.is_empty() {
                continue;
            }
            if let Some(o) = fire_ids.get(name).and_then(|id| odds_by_id.get(id.as_str())) {
                odds[i] = *o;
            }
            lava[i] = lava_ids.get(name).is_some_and(|id| lava_by_id.contains(id.as_str()));
        }
        Tables { odds, lava }
    })
}

/// Java's `(igniteOdds, burnOdds)` for the block of state `b`, ignoring
/// waterlogging.
pub(super) fn odds(b: Block) -> (u8, u8) {
    tables().odds.get(b.0 as usize).copied().unwrap_or((0, 0))
}

/// Java's `BlockStateBase.ignitedByLava` for state `b`.
pub(super) fn ignited_by_lava(b: Block) -> bool {
    tables().lava.get(b.0 as usize).copied().unwrap_or(false)
}
