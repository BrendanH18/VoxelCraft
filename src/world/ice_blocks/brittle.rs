//! v1.9 Track 2: brittle ice (Java 26.4 `BrittleIceBlock` and its
//! `CrackingIceBlock` base).
//!
//! A living entity standing on brittle ice (`stepOn`) cracks it one age,
//! unless the block's scheduled tick is still pending: each crack schedules
//! a 24-tick tick that does nothing but hold the next crack off. A crack
//! (`slightlyMelt`) plays `block.brittle_ice.crack`, shows the block's break
//! particles when it leaves age 0 (level event 2014) and posts
//! `block_change`; at age 3 the ice instead breaks without drops
//! (`destroyBlock(pos, false)`), and each brittle ice neighbour of the
//! broken block cracks too, scheduling its own tick when it survives
//! (`propagateMelting`). Brittle ice has no random ticks, so light never
//! melts it, and it breaks into air (`meltsInto`).
//!
//! Who cracks it (`shouldEntityIncreaseCracking`): a living entity not in
//! `#does_not_break_brittle_ice` (frostbite and strays); players always
//! (single-player has no spawn protection), mobs under `mob_griefing`.
//!
//! Water beside blue ice freezes into brittle ice (`LiquidBlock`'s
//! `shouldSpreadLiquid`, in `world::fluid`).

use glam::IVec3;

use super::{DIRECTIONS, MAX_AGE, brittle, brittle_age};
use crate::datapack::game_tags::{self, EntityTag};
use crate::entity::MobKind;
use crate::world::World;
use crate::world::block::Block;
use crate::world::vibration::{EventSource, GameEvent};

/// `BrittleIceBlock.TICK_DELAY`.
pub const TICK_DELAY: u64 = 24;

/// `shouldEntityIncreaseCracking` for a mob of `kind` (mobs are all living
/// entities): only under `mob_griefing`, and not for a member of
/// `#does_not_break_brittle_ice`. A pack's change to the tag decides;
/// otherwise the built-in tag (`commands/tags.json`: the frostbite and the
/// stray) does, so a kind added to that file joins it.
pub fn mob_cracks(kind: MobKind, mob_griefing: bool) -> bool {
    mob_griefing
        && !game_tags::entity(EntityTag::DoesNotBreakBrittleIce, kind).unwrap_or_else(|| {
            let id = crate::entity::draw_distance::java_name(kind);
            crate::commands::tags::builtin_values("entity_type", EntityTag::DoesNotBreakBrittleIce.name())
                .iter()
                .any(|v| v.strip_prefix("minecraft:").unwrap_or(v) == id)
        })
}

/// [`mob_cracks`] for a player: always (single-player has no spawn
/// protection), unless a pack puts `player` in the tag.
pub fn player_cracks() -> bool {
    game_tags::player(EntityTag::DoesNotBreakBrittleIce) != Some(true)
}

impl World {
    /// `BrittleIceBlock.stepOn`: an entity stands on the block at `p`;
    /// `cracks` answers `shouldEntityIncreaseCracking` for it, asked only
    /// on brittle ice.
    pub fn brittle_ice_step_on(&mut self, p: IVec3, cracks: impl FnOnce() -> bool) {
        if self.remote || !self.get_block(p).is_some_and(|b| brittle_age(b).is_some()) {
            return;
        }
        if !cracks() || self.redstone_tick_scheduled(p) {
            return;
        }
        if self.crack_brittle_ice(p) {
            self.propagate_brittle_cracking(p);
        }
        // v1.10 Track 5: the cooldown is scheduled even when the ice just
        // broke (Java's `stepOn` schedules after `slightlyMelt` either way),
        // so brittle ice put back in the cell within 24 ticks waits it out.
        self.schedule_redstone_for(p, brittle(0), TICK_DELAY, 0);
    }

    /// `slightlyMelt`: one age more, or the ice breaks at age 3 (true).
    fn crack_brittle_ice(&mut self, p: IVec3) -> bool {
        let Some(old) = self.get_block(p) else { return false };
        let Some(age) = brittle_age(old) else { return false };
        if age < MAX_AGE {
            // `setBlock(pos, …, UPDATE_CLIENTS)`.
            self.set_block_flags(p, brittle(age + 1), crate::world::redstone_order::flags::UPDATE_CLIENTS);
            self.block_cue_sound(p, crate::event_cues::Cue::BrittleIceCrack);
            if age == 0 {
                // Level event 2014: the break particles, without a sound.
                self.particles.push(crate::particles::Request::Break { cell: p, block: old });
            }
            self.emit_block_event(p, GameEvent::BlockChange, EventSource::NONE, Some(old));
            false
        } else {
            // `melt`: `destroyBlock(pos, false)`, whose particles
            // `set_block` makes.
            if self.destroy_block(p, false) {
                self.queue_break_sound(p, old);
            }
            true
        }
    }

    /// `propagateMelting`: every brittle ice neighbour cracks, and one that
    /// survives schedules its tick.
    fn propagate_brittle_cracking(&mut self, p: IVec3) {
        for d in DIRECTIONS {
            let q = p + d;
            if self.get_block(q).is_some_and(|b| brittle_age(b).is_some()) && !self.crack_brittle_ice(q) {
                self.schedule_redstone(q, TICK_DELAY, 0);
            }
        }
    }
}

/// Whether `b` is brittle ice (any age).
pub fn is_brittle(b: Block) -> bool {
    brittle_age(b).is_some()
}
