//! Block ticks copied by CloneCommands, separate from block entity data.
//! Capture before a move can clear the source and install after all the
//! normal placement callbacks. Template files contain no scheduled ticks.

use super::{Block, IVec3, PendingTick, TickKey, World, family, priority};
use crate::world::fire;

#[derive(Default)]
pub(crate) struct CopiedTicks {
    source: Vec<CopiedTick>,
    overlapping: Vec<(IVec3, ExistingTick)>,
}

/// The heap still holds the original entry. Restore its index, preserving
/// the existing deadline, priority and sub-tick order across the barrier.
enum ExistingTick {
    Block(PendingTick),
    Fire(fire::Scheduled),
}

impl World {
    fn existing_tick(&self, p: IVec3, next: Block) -> Option<ExistingTick> {
        if next.fire_age().is_some() {
            self.fire.pending.get(&p).copied().map(ExistingTick::Fire)
        } else {
            let key = TickKey::of(p, next.0);
            self.redstone.pending.get(&key).copied().filter(|t| t.family == family(next).0).map(ExistingTick::Block)
        }
    }

    fn retain_tick(&mut self, p: IVec3, tick: ExistingTick) {
        match tick {
            ExistingTick::Block(tick) => {
                self.redstone.pending.insert(TickKey::of(p, tick.family), tick);
            }
            ExistingTick::Fire(tick) => {
                self.fire.pending.insert(p, tick);
            }
        }
    }

    /// StructureTemplate and CloneCommands replace a cell with a barrier
    /// before installing its final state. LevelTicks keeps any existing
    /// (position, block) entry, so a copied tick cannot replace it.
    pub(crate) fn place_copy_barrier(&mut self, p: IVec3, next: Block, strict: bool) {
        // Natural leaves remember connectivity, not exact distances.
        // Only the final state sends updates, by which time the previous
        // route through this cell is no longer visible.
        if !strict
            && next != Block::BARRIER
            && let Some(old) = self.get_block(p)
        {
            self.track_lost_leaf_support(p, old, next);
        }
        let tick = self.existing_tick(p, next);
        self.place_by_command(p, Block::BARRIER, true);
        if let Some(tick) = tick {
            self.retain_tick(p, tick);
        }
    }
}

struct CopiedTick {
    to: IVec3,
    block: Block,
    priority: i8,
    delay: u64,
    sequence: u64,
}

impl CopiedTicks {
    /// An overlapping move may already have cleared this destination as
    /// part of its source when the destination barriers go in.
    pub(crate) fn keep_destination(&mut self, world: &World, p: IVec3, block: Block) {
        if let Some(tick) = world.existing_tick(p, block) {
            self.overlapping.push((p, tick));
        }
    }

    pub(crate) fn restore_destinations(&mut self, world: &mut World) {
        for (p, tick) in self.overlapping.drain(..) {
            world.retain_tick(p, tick);
        }
    }

    /// LevelTicks.copyAreaFrom visits the whole box, including cells the
    /// block filter skips. Look up each cell during the existing traversal.
    pub(crate) fn capture(&mut self, world: &World, from: IVec3, to: IVec3, block: Block) {
        let ticks = &world.redstone;
        let key = TickKey::of(from, block.0);
        let tick = if block.fire_age().is_some() {
            let Some(fire) = world.fire.pending.get(&from) else { return };
            CopiedTick {
                to,
                block: Block::FIRE,
                priority: priority::NORMAL,
                delay: fire.due.saturating_sub(world.fire.tick),
                sequence: fire.sequence,
            }
        } else if let Some(&collected) = ticks.order.this_tick.get(&key) {
            CopiedTick { to, block: Block(collected), priority: priority::NORMAL, delay: 0, sequence: 0 }
        } else if let Some(tick) = ticks.pending.get(&key) {
            CopiedTick {
                to,
                block: Block(tick.family),
                priority: tick.priority,
                delay: tick.due.saturating_sub(ticks.tick),
                sequence: tick.sequence,
            }
        } else {
            return;
        };
        self.source.push(tick);
    }

    pub(crate) fn apply(mut self, world: &mut World) {
        // Fresh sequence numbers after all existing work, in the source
        // order even when it differs from the order of the copied cells.
        self.source.sort_unstable_by_key(|tick| tick.sequence);
        for CopiedTick { to, block, delay, priority, .. } in self.source {
            let Some(now) = world.get_block(to).filter(|_| world.contains_y(to.y)) else { continue };
            if block == Block::FIRE && now.fire_age().is_some() {
                world.schedule_fire_in(to, u32::try_from(delay).unwrap_or(u32::MAX));
            } else if family(now) == block {
                world.schedule_redstone_for(to, block, delay, priority);
            }
        }
    }
}
