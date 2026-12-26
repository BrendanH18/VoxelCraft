//! Java 26.3 `PistonBaseBlock`: `checkIfExtend`, `triggerEvent` and
//! `moveBlocks`. Piston events go through the level's block-event queue
//! (`World::queue_block_event`, run by `World::run_block_events` at the end
//! of the tick), which dispatches them to [`World::piston_trigger_event`].
//! Edits use Java's `Level.setBlock` flags and explicit updates, so the
//! neighbour and shape updates a move causes follow Java's order.
use glam::IVec3;

use super::super::{
    World,
    block::Block,
    redstone_blocks::{self as r, Component},
    redstone_order::{UPDATE_SHAPE_ORDER, java_direction_value, java_hash_bucket},
    vibration::{EventSource, GameEvent},
};
use super::moving::SPIT_PROGRESS;
use super::reaction::{PushReaction, is_piston, push_reaction};
use super::resolver::Resolver;

// `TRIGGER_EXTEND`, `TRIGGER_CONTRACT` and `TRIGGER_DROP`.
use super::super::automation::{PISTON_EXTEND as EXTEND, PISTON_RETRACT as CONTRACT, PISTON_RETRACT_SHORT as DROP};

/// Java's `Level.setBlock` flag values the piston code passes.
pub(super) mod flags {
    /// `UPDATE_ALL`.
    pub const ALL: u16 = 3;
    /// `UPDATE_CLIENTS`.
    pub const CLIENTS: u16 = 2;
    /// `UPDATE_CLIENTS | UPDATE_KNOWN_SHAPE`: a destroyed block.
    pub const DESTROYED: u16 = 18;
    /// `UPDATE_INVISIBLE | UPDATE_MOVE_BY_PISTON | 256`: a cell set moving.
    pub const MOVING: u16 = 324;
    /// `UPDATE_CLIENTS | UPDATE_KNOWN_SHAPE | UPDATE_MOVE_BY_PISTON`: a vacated cell.
    pub const VACATED: u16 = 82;
    /// `UPDATE_INVISIBLE | UPDATE_KNOWN_SHAPE | 256`: a retracting base, or
    /// the arm removed before a pull.
    pub const KNOWN: u16 = 276;
    /// `UPDATE_ALL | UPDATE_MOVE_BY_PISTON`: an extended base, a landed block.
    pub const PLACED: u16 = 67;
}

/// Our facing from Java's `Direction.get3DDataValue` (the event's `b1`).
fn facing_of_java(value: i32) -> Option<u8> {
    (0..6u8).find(|&f| java_direction_value(r::direction(f)) == value & 7)
}

impl World {
    /// v1.1 Track 6 (AUT-02): `PistonStructureResolver.resolve`, with the
    /// chunk loads Java's `getBlockState` makes: when it reads a cell in an
    /// unloaded chunk, that chunk is loaded ([`World::load_chunk_now`]) and
    /// the structure resolved again, until every cell it read was loaded.
    /// A push reads at most 13 cells from its start, so a few chunks at
    /// most; where nothing can load (a LAN replica), an unloaded cell
    /// refuses the push as before.
    pub(super) fn piston_resolve(&mut self, resolver: &mut Resolver) -> bool {
        for _ in 0..8 {
            let ok = resolver.resolve(self);
            match resolver.unloaded() {
                Some(cell) if self.load_chunk_now(super::super::chunk::chunk_of(cell)) => continue,
                _ => return ok,
            }
        }
        resolver.resolve(self)
    }

    /// `PistonBaseBlock.checkIfExtend`, from placement and neighbour changes:
    /// queues a block event for the end of the tick.
    pub(crate) fn check_piston(&mut self, p: IVec3) {
        let Some(b) = self.get_block(p) else { return };
        let Some(Component::Piston { facing, extended, .. }) = r::component(b) else { return };
        let dir = r::direction(facing);
        let java_dir = java_direction_value(dir);
        let powered = self.piston_powered(p, facing);
        if powered && !extended {
            if self.piston_resolve(&mut Resolver::new(p, dir, true)) {
                self.queue_block_event(p, b, EXTEND, java_dir);
            }
        } else if !powered && extended {
            let pushed = p + dir * 2;
            let drop = self.get_block(pushed) == Some(r::MOVING)
                && self.moving_piston(pushed).is_some_and(|m| {
                    m.facing == facing
                        && m.extending
                        && (m.progress < SPIT_PROGRESS
                            || self.redstone.tick == m.last_ticked
                            || self.pistons.handling_tick)
                });
            self.queue_block_event(p, b, if drop { DROP } else { CONTRACT }, java_dir);
        }
    }

    /// `getNeighborSignal`: any side but the front, and quasi-connectivity
    /// through the cell above (all but its downward side).
    pub(super) fn piston_powered(&self, p: IVec3, facing: u8) -> bool {
        const SIDES: [IVec3; 6] = super::resolver::JAVA_DIRECTIONS;
        let front = r::direction(facing);
        SIDES.into_iter().any(|d| d != front && self.signal_from(p + d, -d, true) > 0)
            || SIDES.into_iter().any(|d| d != IVec3::NEG_Y && self.signal_from(p + IVec3::Y + d, -d, true) > 0)
    }

    /// `PistonBaseBlock.triggerEvent` for a queued piston event (`b` is the
    /// piston state, `b1` the facing's `get3DDataValue`).
    pub(crate) fn piston_trigger_event(&mut self, p: IVec3, b: Block, b0: i32, b1: i32) -> bool {
        let Some(Component::Piston { facing, sticky, .. }) = r::component(b) else { return false };
        let dir = r::direction(facing);
        let extended = r::piston(facing, sticky, true);
        let powered = self.piston_powered(p, facing);
        // A retraction that finds power again only marks the piston extended.
        if powered && (b0 == CONTRACT || b0 == DROP) {
            self.set_block_flags(p, extended, flags::CLIENTS);
            return false;
        }
        if !powered && b0 == EXTEND {
            return false;
        }
        if b0 == EXTEND {
            if !self.move_piston_blocks(p, facing, sticky, true) {
                return false;
            }
            self.set_block_flags(p, extended, flags::PLACED);
            // R16c: `PISTON_EXTEND`.
            self.block_cue_sound(p, crate::event_cues::Cue::PistonExtend);
            // v0.17 Track E1: the extended base is the context.
            self.emit_block_event(p, GameEvent::BlockActivate, EventSource::NONE, Some(extended));
            return true;
        }
        // Retraction: an arm still extending completes at once.
        self.final_tick(p + dir);
        let moved = r::piston(facing_of_java(b1).unwrap_or(facing), sticky, false);
        self.add_moving(p, moved, facing, false, true, flags::KNOWN);
        self.update_neighbors_from(p, r::MOVING);
        self.piston_shape_updates(p, b, r::MOVING);
        if sticky {
            let two = p + dir * 2;
            // v1.1: the pull's `getBlockState` loads an unloaded chunk too
            // (as `piston_resolve` does for the push).
            if self.get_block(two).is_none() {
                self.load_chunk_now(super::super::chunk::chunk_of(two));
            }
            let state = self.get_block(two);
            let mut piston_piece = false;
            if state == Some(r::MOVING)
                && let Some(m) = self.moving_piston(two)
                && m.facing == facing
                && m.extending
            {
                self.final_tick(two);
                piston_piece = true;
            }
            if !piston_piece {
                let pull = b0 == CONTRACT
                    && state.is_some_and(|b| {
                        b != Block::AIR && (push_reaction(b) == PushReaction::PushPull || is_piston(b))
                    })
                    && self.piston_pushable(two, -dir, false, dir);
                if pull {
                    self.move_piston_blocks(p, facing, sticky, false);
                } else {
                    self.remove_piston_arm(p + dir);
                }
            }
        } else {
            self.remove_piston_arm(p + dir);
        }
        // R16c: `PISTON_CONTRACT`.
        self.block_cue_sound(p, crate::event_cues::Cue::PistonContract);
        // v0.17 Track E1: the moving piston is the context.
        self.emit_block_event(p, GameEvent::BlockDeactivate, EventSource::NONE, Some(r::MOVING));
        true
    }

    /// `level.removeBlock(arm, false)`: the cell's fluid stays.
    fn remove_piston_arm(&mut self, arm: IVec3) {
        self.set_block_flags(arm, Block::AIR, flags::ALL);
    }

    /// `BlockState.updateNeighbourShapes` after a known-shape write.
    /// Include the local support and wall checks skipped by that write.
    fn piston_shape_updates(&mut self, p: IVec3, old: Block, new: Block) {
        self.update_support_shapes(p, old, new);
        self.reshape_walls_beside(p, old, new, false);
        for d in UPDATE_SHAPE_ORDER {
            self.neighbor_shape_changed(p + d, -d, new);
        }
    }

    /// `PistonBaseBlock.moveBlocks`.
    fn move_piston_blocks(&mut self, p: IVec3, facing: u8, sticky: bool, extending: bool) -> bool {
        let dir = r::direction(facing);
        let arm = p + dir;
        if !extending && matches!(self.get_block(arm).and_then(r::component), Some(Component::PistonHead { .. })) {
            self.edit_exact_flags(arm, Block::AIR, flags::KNOWN);
        }
        let mut resolver = Resolver::new(p, dir, extending);
        if !self.piston_resolve(&mut resolver) {
            return false;
        }
        let push = resolver.push_direction();
        // States before anything changes (`toPushShapes`, `deleteAfterMove`).
        let shapes: Vec<Block> = resolver.to_push.iter().map(|&q| self.get_block(q).unwrap_or(Block::AIR)).collect();
        let mut destroyed = Vec::with_capacity(resolver.to_destroy.len());
        for &q in resolver.to_destroy.iter().rev() {
            let b = self.get_block(q).unwrap_or(Block::AIR);
            if !b.is_fluid() {
                self.spill_block(q, b);
            }
            self.edit_exact_flags(q, Block::AIR, flags::DESTROYED);
            // The moving cell sends the shape update, but the old
            // leaf or log is already gone by then.
            self.track_lost_leaf_support(q, b, r::MOVING);
            // v0.17 Track E1: the destroyed block is the context.
            self.emit_block_event(q, GameEvent::BlockDestroy, EventSource::NONE, Some(b));
            destroyed.push((q, b));
        }
        let mut vacated: Vec<(IVec3, Block)> = resolver.to_push.iter().copied().zip(shapes.iter().copied()).collect();
        for (i, &q) in resolver.to_push.iter().enumerate().rev() {
            let to = q + push;
            vacated.retain(|&(v, _)| v != to);
            self.add_moving(to, shapes[i], facing, extending, false, flags::MOVING);
        }
        if extending {
            vacated.retain(|&(v, _)| v != arm);
            self.add_moving(arm, r::piston_head(facing, sticky), facing, true, true, flags::MOVING);
        }
        // `deleteAfterMove` is a `HashMap`: Java visits it in bucket order.
        vacated.sort_by_key(|&(q, _)| java_hash_bucket(q));
        // `moveBlocks` leaves air, not the moved block's water.
        for &(q, _) in &vacated {
            self.edit_exact_flags(q, Block::AIR, flags::VACATED);
        }
        for &(q, old) in &vacated {
            self.wire_indirect_shapes(q, old);
            self.piston_shape_updates(q, old, Block::AIR);
        }
        for &(q, old) in &destroyed {
            self.affect_neighbors_after_removal(q, old, false);
            self.wire_indirect_shapes(q, old);
            self.update_neighbors_from(q, old);
        }
        for (&q, &moved) in resolver.to_push.iter().zip(&shapes).rev() {
            self.update_neighbors_from(q, moved);
        }
        if extending {
            self.update_neighbors_from(arm, r::piston_head(facing, sticky));
        }
        // VoxelCraft's support reactions of non-redstone blocks (cane, sand,
        // plants), which stand in for their Java `updateShape`.
        for &(q, _) in destroyed.iter().chain(&vacated) {
            self.settle(q);
        }
        if extending {
            self.settle(arm);
        }
        true
    }

    /// `PistonHeadBlock.canSurvive`: a head stands on an extended piston of
    /// its kind and facing, or on a moving cell moving its way.
    pub(crate) fn head_survives(&self, head: IVec3, facing: u8, sticky: bool) -> bool {
        let base = head - r::direction(facing);
        match self.get_block(base) {
            Some(b) if b == r::piston(facing, sticky, true) => true,
            Some(r::MOVING) => self.moving_piston(base).is_some_and(|m| m.facing == facing),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::world::chunk::ChunkData;
    use crate::world::terrain::Generator;

    const EAST: u8 = 2;

    /// v1.1 Track 6 (AUT-02): a piston at a loaded chunk's edge pushing
    /// into an unloaded one loads it, as Java's `getBlockState` does, and
    /// the push goes ahead (it used to be refused). The chunk comes from the
    /// generator (the sky over the terrain here), so the stone lands in air.
    #[test]
    fn a_push_into_an_unloaded_chunk_loads_it() {
        let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        w.insert_chunk(IVec3::new(0, 9, 0), Arc::new(ChunkData::Uniform(Block::AIR)), true);
        let (piston, stone, beyond) = (IVec3::new(30, 300, 8), IVec3::new(31, 300, 8), IVec3::new(32, 300, 8));
        assert!(!w.is_loaded(beyond));
        assert!(w.set_block(stone, Block::STONE));
        assert!(w.set_block(piston, r::piston(EAST, false, false)));
        assert!(w.set_block(piston - IVec3::X, r::REDSTONE_BLOCK));
        for _ in 0..5 {
            w.tick_redstone();
        }
        assert!(w.is_loaded(beyond), "the push loaded the chunk it reads");
        assert_eq!(w.get_block(beyond), Some(Block::STONE), "and moved the stone into it");
        assert!(matches!(w.get_block(stone).and_then(r::component), Some(Component::PistonHead { .. })));
        // A LAN replica loads nothing: its push into an unloaded cell is refused.
        let mut remote = World::new_remote(Arc::new(Generator::new(7)), 2);
        remote.receive_chunk(IVec3::new(0, 9, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        assert!(!remote.load_chunk_now(IVec3::new(1, 9, 0)));
        let mut resolver = Resolver::new(piston, r::direction(EAST), true);
        remote.set_block(stone, Block::STONE);
        assert!(!remote.piston_resolve(&mut resolver), "the cell beyond isn't there");
        assert_eq!(resolver.unloaded(), Some(beyond));
    }

    /// v1.1 review: a sticky piston's pull reads its target with
    /// `getBlockState` too, so a target in an unloaded chunk is loaded and
    /// pulled rather than left behind.
    #[test]
    fn a_sticky_pull_from_an_unloaded_chunk_loads_it() {
        let mut saved = rustc_hash::FxHashMap::default();
        saved.insert(IVec3::new(1, 9, 0), Arc::new(ChunkData::Uniform(Block::STONE)));
        let mut w = World::new_headless(Arc::new(Generator::new(7)), saved, 2);
        w.insert_chunk(IVec3::new(0, 9, 0), Arc::new(ChunkData::Uniform(Block::AIR)), true);
        let (piston, head, target) = (IVec3::new(30, 300, 8), IVec3::new(31, 300, 8), IVec3::new(32, 300, 8));
        let power = piston - IVec3::X;
        assert!(w.set_block(piston, r::piston(EAST, true, false)));
        assert!(w.set_block(power, r::REDSTONE_BLOCK));
        for _ in 0..5 {
            w.tick_redstone();
        }
        assert!(matches!(w.get_block(head).and_then(r::component), Some(Component::PistonHead { .. })));
        assert!(!w.is_loaded(target), "extending into air read nothing beyond the head");
        assert!(w.set_block(power, Block::AIR));
        for _ in 0..5 {
            w.tick_redstone();
        }
        assert!(w.is_loaded(target), "the pull loaded the chunk it reads");
        assert_eq!(w.get_block(head), Some(Block::STONE), "and pulled the stone");
        assert_eq!(w.get_block(target), Some(Block::AIR));
    }
}
