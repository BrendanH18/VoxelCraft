//! v1.14 Track 2: a dirt path under a solid block turns to dirt (Java 26.4.1
//! `PathBlock`).
//!
//! The block above is asked only when it changes: [`super::solid`] ones but
//! for fence gates cover a path, which becomes dirt on its next tick and
//! lifts what stood in its lower top. A path placed under one is dirt from
//! the start. Paths that were covered before v1.14, or by generation, stay
//! until the block on them changes.

use glam::IVec3;

use super::World;
use super::block::Block;
use super::vibration::{EventSource, GameEvent};

/// `PathBlock.canSurvive` under `above`.
pub fn survives_under(above: Block) -> bool {
    !super::solid::is_solid(above) || above.is_gate()
}

impl World {
    pub fn path_survives(&self, p: IVec3) -> bool {
        self.get_block(p + IVec3::Y).is_none_or(survives_under)
    }

    /// `PathBlock.tick`: `turnToBaseBlock`, which doesn't look above again.
    pub(super) fn path_to_dirt(&mut self, p: IVec3) {
        self.queue_block_push(p, 15. / 16., 1.);
        self.set_block(p, Block::DIRT);
        self.emit_block_event(p, GameEvent::BlockChange, EventSource::NONE, Some(Block::DIRT));
    }
}

#[cfg(test)]
mod tests;
