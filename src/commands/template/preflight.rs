//! Check the whole placement before replacing any destination block.

use std::collections::BTreeSet;

use glam::IVec3;

use super::{BlockInfo, EntityInfo, Server, TemplateCmd, game_block, transform, transform_vec};
use crate::commands::{block_nbt, run};
use crate::world::{World, chunk::chunk_of};

/// Keep synchronous generation bounded, including a file with sparse
/// positions or entities just beyond the edge of the saved box.
const MAX_NEW_CHUNKS: usize = 64;

/// A run of redstone edges shares the same allowance as a single edit.
/// A valid operation that would spill into the next pass stays queued in
/// full. Invalid inputs still fail immediately, even on the first edge.
#[derive(Default)]
pub(super) struct Budget {
    used: usize,
    pub(super) deferred: bool,
}

#[derive(Default)]
pub(super) struct Missing(BTreeSet<[i32; 3]>);

impl Missing {
    pub(super) fn require(&mut self, world: &World, chunk: IVec3) -> Result<(), String> {
        if !world.chunk_loaded(chunk) {
            self.0.insert(chunk.to_array());
            if self.0.len() > MAX_NEW_CHUNKS {
                return Err(run::TOO_MUCH.into());
            }
        }
        Ok(())
    }

    pub(super) fn load(self, server: &mut Server<'_>, level: usize) -> Result<(), String> {
        self.load_within(server, level, &mut Budget::default())
    }

    pub(super) fn load_within(self, server: &mut Server<'_>, level: usize, budget: &mut Budget) -> Result<(), String> {
        if budget.used + self.0.len() > MAX_NEW_CHUNKS {
            budget.deferred = true;
            return Err(run::TOO_MUCH.into());
        }
        server.mod_pays(|| self.0.len() as u64 * crate::world::chunk::CHUNK_VOLUME as u64)?;
        budget.used += self.0.len();
        for pos in self.0 {
            if !server.levels[level].world.load_chunk_now(IVec3::from_array(pos)) {
                return Err("That position is not loaded".into());
            }
        }
        Ok(())
    }
}

impl BlockInfo {
    /// Some predicates, including locks, can cease to resolve after a
    /// pack change. Apply the same validation as /setblock before clearing
    /// a container or painting the first piece of a connected build.
    pub(super) fn check_input(&self) -> Result<(), String> {
        if let Some(data) = &self.nbt {
            block_nbt::check_input(game_block(&self.state), data)?;
        }
        Ok(())
    }
}

impl Server<'_> {
    /// PlaceCommand first checks the unrotated area. Level.setBlock then
    /// obtains the actual chunk for each write. Do that up front so an
    /// unloaded rotated edge cannot silently disappear from the result.
    pub(super) fn template_chunks(
        &self,
        level: usize,
        origin: IVec3,
        size: IVec3,
        cmd: &TemplateCmd,
        blocks: &[BlockInfo],
        entities: &[EntityInfo],
    ) -> Result<Missing, String> {
        let world = &*self.levels[level].world;
        let mut missing = Missing::default();
        let mut require = |p: IVec3| {
            if p.x.unsigned_abs().max(p.z.unsigned_abs()) >= 30_000_000 {
                return Err("That position is out of this world!".into());
            }
            missing.require(world, chunk_of(p))
        };
        for info in blocks {
            if info.pos.min_element() < 0 || !info.pos.cmplt(size).all() {
                return Err("Invalid block position in template".into());
            }
            info.check_input()?;
            let p = origin.wrapping_add(transform(info.pos, cmd.mirror, cmd.rotation));
            if world.contains_y(p.y) {
                require(p)?;
            }
        }
        for e in entities {
            // A captured body's bounds may overlap the box while its
            // centre lies outside it, as for a large hanging painting.
            if e.pos.min_element() < -16.0 || !e.pos.cmple(size.as_dvec3() + 16.0).all() {
                return Err("Invalid entity position in template".into());
            }
            let at = transform_vec(e.pos, cmd.mirror, cmd.rotation) + origin.as_dvec3();
            run::check_spawn_bounds(at)?;
            missing.require(world, world.entity_chunk(at))?;
        }
        Ok(missing)
    }
}
