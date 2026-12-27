//! Operator-initiated jigsaw placement. This only *reads* VoxelCraft's
//! catalogues. Pack data and player edits never enter terrain generation.
//! Plan every piece and check the whole edit before writing any of it.

mod assemble;
mod builtin;
mod paint;
mod pool;
#[cfg(test)]
mod tests;

use std::rc::Rc;
use std::sync::Arc;

use glam::IVec3;

use super::{Mirror, Rotation, Server, block_seed, structure::Stored, transform};
use crate::commands::run;
use crate::datapack::DataPacks;
use crate::enchant::JavaRandom;
use crate::world::jigsaw::rules::Compiled;
use crate::world::jigsaw_block::{self, Entity, Feature, Joint, MAX_LEVELS};
use crate::world::structure::Bounds;

const FAILED: &str = "Failed to generate jigsaw";
const ROTATIONS: [Rotation; 4] =
    [Rotation::None, Rotation::Clockwise90, Rotation::Clockwise180, Rotation::Counterclockwise90];

pub(in crate::commands) fn pool_ids() -> Vec<String> {
    let mut ids = crate::datapack::active::active().map_or_else(Vec::new, |a| a.packs.ids(pool::FOLDER));
    ids.extend_from_slice(builtin::pool_ids());
    ids.sort();
    ids.dedup();
    ids
}

struct Connector {
    pos: IVec3,
    front: IVec3,
    top: IVec3,
    data: Entity,
}

/// A parsed pool holds locations until they are tried, then shares the
/// decoded templates across repeats of that element.
enum Layer<T> {
    Template(TemplateLayer<T>),
    Builtin(builtin::Entry),
    Feature(Feature),
    Empty,
}

struct TemplateLayer<T> {
    template: T,
    legacy: bool,
    waterlog: bool,
    processor: Option<&'static Compiled>,
}

/// One selectable pool element. A list element takes its connectors from
/// its first template, and its box encloses every layer.
struct Model {
    size: IVec3,
    terrain: bool,
    connectors: Vec<Vec<Connector>>,
    layers: Vec<Layer<Arc<Stored>>>,
    cost: u64,
    entities: usize,
}

struct Piece {
    model: Rc<Model>,
    origin: IVec3,
    rotation: Rotation,
    bounds: Bounds,
}

impl Piece {
    fn new(model: &Rc<Model>, origin: IVec3, rotation: Rotation) -> Self {
        let corner = transform(model.size - IVec3::ONE, Mirror::None, rotation) + origin;
        let bounds = Bounds { min: origin.min(corner), max: origin.max(corner) };
        Self { model: Rc::clone(model), origin, rotation, bounds }
    }

    fn at(&self, pos: IVec3) -> IVec3 {
        self.origin + transform(pos, Mirror::None, self.rotation)
    }
}

fn palette<T>(palettes: &[T], at: IVec3) -> &T {
    let i = JavaRandom::new(block_seed(at.x, at.y, at.z)).next_bounded(palettes.len() as i32);
    &palettes[i as usize]
}

/// Work includes attempts that lose a connection, not just accepted blocks.
/// A huge weighted pool or a branching cycle can otherwise stall a tick
/// without placing a single block.
struct Budget {
    left: u64,
}

impl Budget {
    fn pay(&mut self, amount: u64) -> Result<(), String> {
        if amount > self.left {
            self.left = 0;
            return Err(run::TOO_MUCH.into());
        }
        self.left -= amount;
        Ok(())
    }
}

impl Server<'_> {
    /// The host has already checked the editor's current permissions. The
    /// client cannot choose the pool, target or origin of this generation
    /// separately from the settings now stored at the connector.
    pub fn generate_from_jigsaw(&mut self, cell: IVec3, levels: u8, keep: bool) -> Result<(), String> {
        let level = self.level_of(self.dimension).ok_or(FAILED)?;
        let world = &*self.levels[level].world;
        let (front, _) = world.get_block(cell).and_then(jigsaw_block::axes).ok_or(FAILED)?;
        let data = world.jigsaw_block(cell).ok_or(FAILED)?.clone();
        self.place_jigsaw(level, &data.pool, &data.target, levels, cell + front, keep)
    }

    pub(in crate::commands) fn place_jigsaw(
        &mut self,
        level: usize,
        pool: &str,
        target: &str,
        levels: u8,
        pos: IVec3,
        keep: bool,
    ) -> Result<(), String> {
        if levels > MAX_LEVELS {
            return Err(FAILED.into());
        }
        self.loaded_cell(level, pos)?;
        let packs = match self.packs.as_deref() {
            Some(manager) => Arc::clone(manager.packs()),
            None => crate::datapack::active::active()
                .map_or_else(|| Arc::new(DataPacks::default()), |a| Arc::clone(&a.packs)),
        };
        let limit = self.within().min(run::BUDGET.saturating_sub(self.spent));
        let mut budget = Budget { left: limit };
        let library = pool::Library::new(self, packs);
        let plan = assemble::plan(library, level, pool, target, levels, pos, &mut budget);
        // Charge failures too, including attempts made from a mod.
        self.spend(limit - budget.left)?;
        self.mod_pays(|| 0)?;
        let pieces = plan?;
        self.paint_jigsaw(level, &pieces, pos, keep)
    }
}
