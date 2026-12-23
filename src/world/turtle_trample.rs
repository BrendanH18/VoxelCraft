//! v1.14 Track 5: turtle eggs underfoot (Java 26.4.1 `TurtleEggBlock`).
//!
//! Whoever stands on turtle eggs breaks one with a chance of 1 in 100 each
//! tick (`stepOn`), unless it steps carefully: a sneaking player, a stalking
//! cat or ocelot. Whoever falls on them, however little, breaks one with a
//! chance of 1 in 3 (`fallOn`); the zombie family doesn't. Turtles and bats
//! never break any, players always may except under a server's spawn
//! protection, and other mobs only under `mob_griefing` (`canDestroyEgg`).
//!
//! Breaking one (`decreaseEggs`) plays `TURTLE_EGG_BREAK`, shows the block's
//! break particles with its break sound (level event 2001) and posts
//! `block_destroy`; the last egg takes the block, with no drops.

use glam::IVec3;

use super::World;
use super::overworld_blocks::{egg_count, egg_stage, turtle_eggs_stage};
use crate::entity::MobKind;
use crate::world::block::Block;

/// `stepOn`'s and `fallOn`'s `randomness`.
pub const STEP_ODDS: u64 = 100;
pub const FALL_ODDS: u64 = 3;

/// `canDestroyEgg` for a mob.
pub fn mob_may(kind: MobKind, mob_griefing: bool) -> bool {
    mob_griefing && !matches!(kind, MobKind::Turtle | MobKind::Bat)
}

/// Whether a mob's landing reaches `fallOn` and may break an egg: not for
/// the `Zombie` classes, nor for the fliers whose `checkFallDamage` does
/// nothing.
pub fn mob_falls_on(kind: MobKind, mob_griefing: bool) -> bool {
    mob_may(kind, mob_griefing)
        && !crate::entity::zombie::calls_reinforcements(kind)
        && !matches!(
            kind,
            MobKind::Ghast | MobKind::HappyGhast | MobKind::Phantom | MobKind::Bee | MobKind::Allay | MobKind::Parrot
        )
}

/// `TurtleEggBlock.decreaseEggs`: what one egg less leaves of `eggs`.
pub fn one_less(eggs: Block) -> Block {
    match egg_count(eggs) {
        Some(count) if count > 1 => turtle_eggs_stage(count - 1, egg_stage(eggs).unwrap_or(0)),
        _ => Block::AIR,
    }
}

impl World {
    /// `TurtleEggBlock.destroyEgg` for an entity on the block at `p`: `may`
    /// answers `canDestroyEgg`, asked only on eggs. Returns whether an egg
    /// broke.
    pub fn tread_on_turtle_eggs(&mut self, p: IVec3, odds: u64, may: impl FnOnce() -> bool) -> bool {
        if self.remote {
            return false;
        }
        let Some(eggs) = self.get_block(p).filter(|&b| egg_count(b).is_some()) else { return false };
        may() && self.roll().is_multiple_of(odds) && self.animal_block(p, eggs, one_less(eggs))
    }
}
