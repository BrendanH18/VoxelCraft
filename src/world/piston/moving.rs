//! Java 26.3 `MovingPistonBlock` and `PistonMovingBlockEntity`: a cell in
//! motion keeps its moved state, direction, extending and source flags and
//! progress, ticks after block events, and lands (`tick`) or is completed
//! at once (`finalTick`).
use glam::{DVec3, IVec3};

use super::super::{
    World,
    block::Block,
    redstone_blocks::{self as r, Component},
};
use super::reaction::is_piston;

/// `PistonMovingBlockEntity.tick` adds this much progress per game tick
/// (`TICKS_TO_EXTEND` is 2).
pub const STEP: f32 = 0.5;
/// `getCollisionRelatedBlockState`: a retracting head turns short past this.
pub const SHORT_HEAD: f32 = 0.25;
/// `PistonBaseBlock.checkIfExtend`: below this progress an extension
/// interrupted by a falling edge drops its block (event 2).
pub const SPIT_PROGRESS: f32 = 0.5;

/// `PistonHeadBlock`'s collision boxes for a head facing `facing`, relative
/// to its cell: the 4-pixel platform on the facing side and the 4 × 4 arm
/// behind it, 16 pixels long (`SHAPES`: 4 of them inside the base's cell)
/// or 12 when `short` (`SHAPES_SHORT`).
pub fn head_boxes(facing: u8, short: bool, mut f: impl FnMut(DVec3, DVec3)) {
    let d = r::direction(facing);
    let axis = if d.x != 0 {
        0
    } else if d.y != 0 {
        1
    } else {
        2
    };
    // Along the axis, `t` runs from the side away from `facing` (0) to its
    // face (1).
    let span = |lo: f64, hi: f64| if d[axis] > 0 { (lo, hi) } else { (1.0 - hi, 1.0 - lo) };
    let mut boxed = |(lo, hi): (f64, f64), cross: f64| {
        let mut min = DVec3::splat(cross);
        let mut max = DVec3::splat(1.0 - cross);
        min[axis] = lo;
        max[axis] = hi;
        f(min, max);
    };
    boxed(span(0.75, 1.0), 0.0);
    boxed(span(if short { 0.0 } else { -0.25 }, 0.75), 6.0 / 16.0);
}

/// R15d (AUT-02): the part of a static head's long arm outside its own
/// cell (`PistonHeadBlock.SHAPES`, not `SHORT`), relative to the head's
/// cell: 4 pixels into the base's cell behind it.
pub fn head_arm_outside(facing: u8) -> (DVec3, DVec3) {
    let d = r::direction(facing);
    let mut min = DVec3::splat(6.0 / 16.0);
    let mut max = DVec3::splat(10.0 / 16.0);
    for axis in 0..3 {
        if d[axis] > 0 {
            (min[axis], max[axis]) = (-0.25, 0.0);
        } else if d[axis] < 0 {
            (min[axis], max[axis]) = (1.0, 1.25);
        }
    }
    (min, max)
}

/// One `PistonMovingBlockEntity`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moving {
    /// `movedState`.
    pub moved: Block,
    /// `direction`: the piston's facing (also the `facing` of the cell's
    /// `moving_piston` state).
    pub facing: u8,
    pub extending: bool,
    /// `isSourcePiston`: a piston's arm or retracting base.
    pub source: bool,
    pub progress: f32,
    pub progress_o: f32,
    /// `lastTicked` on the redstone clock.
    pub last_ticked: u64,
    /// Ticker order: Java ticks block entities in the order they were added.
    pub order: u64,
}

/// One part of a moving piston at render time. The short arm is a
/// transient model choice, independent of collision and the saved state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawnBlock {
    pub block: Block,
    /// Interpolated lower corner, in world coordinates.
    pub min: DVec3,
    /// Moving block entity's cell, used to pick a model variant.
    pub cell: IVec3,
    pub short_head: bool,
}

impl Moving {
    pub fn direction(&self) -> IVec3 {
        r::direction(self.facing)
    }

    /// `getMovementDirection`.
    pub fn movement(&self) -> IVec3 {
        if self.extending { self.direction() } else { -self.direction() }
    }

    /// `getExtendedProgress`: how far the moved block sits from its cell.
    pub fn extended_progress(&self, progress: f32) -> f32 {
        if self.extending { progress - 1.0 } else { 1.0 - progress }
    }

    /// Whether this is a retracting piston base (its head slides home).
    pub fn retracting_base(&self) -> bool {
        !self.extending && self.source && is_piston(self.moved)
    }

    /// The part of a moving piston that stays in its cell throughout retraction.
    fn stationary_base(&self) -> Option<Block> {
        self.retracting_base().then(|| r::piston(self.facing, self.sticky_piston(), true))
    }

    fn sticky_piston(&self) -> bool {
        matches!(
            r::component(self.moved),
            Some(Component::Piston { sticky: true, .. } | Component::PistonHead { sticky: true, .. })
        )
    }

    /// The `type` of the cell's `moving_piston` state: a source takes its
    /// piston's type; pushed and pulled blocks are `default`.
    pub fn sticky_type(&self) -> bool {
        self.source && self.sticky_piston()
    }

    /// `getCollisionRelatedBlockState` (which pushes entities): a retracting
    /// base pushes with its head.
    pub fn push_state(&self) -> Block {
        if self.retracting_base() { r::piston_head(self.facing, self.sticky_piston()) } else { self.moved }
    }

    /// The collision boxes of [`Moving::push_state`], relative to the cell:
    /// a retracting base's head is `SHORT` past progress 0.25; a moving
    /// head (`movedState`) has its long arm (R15c).
    pub fn push_boxes(&self, mut f: impl FnMut(DVec3, DVec3)) {
        if self.retracting_base() {
            head_boxes(self.facing, self.progress > SHORT_HEAD, f);
        } else if let Some(Component::PistonHead { facing, .. }) = r::component(self.moved) {
            head_boxes(facing, false, f);
        } else {
            crate::physics::block_collision_boxes(self.moved, &mut f);
        }
    }

    /// The block drawn in motion.
    pub fn drawn(&self) -> Block {
        self.push_state()
    }

    /// v1.12 Track 8 (owner decision 6): the block entity as Java 26.4
    /// reads it back from a save or from a chunk that unloaded.
    /// `PistonMovingBlockEntity.saveAdditional` writes `progressO` as
    /// `progress`, and `loadAdditional` reads that into both `progress` and
    /// `progressO`, so the block repeats its last step: its next tick moves
    /// it from `progressO` again (pushing what it meets on the way) and it
    /// lands a tick later than it would have. `lastTicked` isn't saved
    /// and starts at 0, which no game tick after a load equals.
    pub fn reloaded(self) -> Self {
        Self { progress: self.progress_o, last_ticked: 0, ..self }
    }

    /// `getCollisionShape` in world space, excluding the moving part when
    /// `noclip` is its movement (`NOCLIP` while entities are being pushed).
    pub fn collision(&self, p: IVec3, noclip: Option<IVec3>, f: &mut dyn FnMut(DVec3, DVec3)) {
        let lo = p.as_dvec3();
        if let Some(extended) = self.stationary_base() {
            crate::physics::block_collision_boxes(extended, |a, b| f(lo + a, lo + b));
        }
        if self.progress < 1.0 && noclip == Some(self.movement()) {
            return;
        }
        let off = lo + self.direction().as_dvec3() * f64::from(self.extended_progress(self.progress));
        if self.source {
            // `getCollisionShape`: the head, `SHORT` while
            // `extending != (1 - progress < 0.25)` (R15c).
            let short = self.extending != (1.0 - self.progress < SHORT_HEAD);
            head_boxes(self.facing, short, |a, b| f(off + a, off + b));
        } else {
            crate::physics::block_collision_boxes(self.moved, |a, b| f(off + a, off + b));
        }
    }
}

impl World {
    /// The moving block entity at `p`, if any.
    pub fn moving_piston(&self, p: IVec3) -> Option<Moving> {
        self.pistons.moving.get(&p).copied()
    }

    /// Mesh snapshots usually have only a few moving blocks to check.
    /// Walking a hash map costs its capacity, even after most blocks land.
    /// Let the caller switch to a local scan if that would cost too much.
    pub(in crate::world) fn retracting_bases(
        &self,
        budget: usize,
    ) -> Option<impl Iterator<Item = (IVec3, Block)> + '_> {
        let moving = &self.pistons.moving;
        if !moving.is_empty() && moving.capacity() > budget {
            return None;
        }
        Some(moving.iter().filter_map(|(&p, m)| Some((p, m.stationary_base()?))))
    }

    /// For support and wall shapes, a retracting source still has the
    /// extended base's sturdy back face. The stored state and the state
    /// sent to observers both remain `moving_piston`.
    pub(crate) fn block_with_piston_base(&self, p: IVec3) -> Option<Block> {
        let block = self.get_block(p)?;
        if block == r::MOVING
            && let Some(base) = self.moving_piston(p).and_then(|m| m.stationary_base())
        {
            return Some(base);
        }
        Some(block)
    }

    /// The `facing` and sticky `type` of the `moving_piston` state at `p`,
    /// from its block entity (the chunk stores one state, 1470).
    pub fn moving_piston_state(&self, p: IVec3) -> Option<(u8, bool)> {
        (self.get_block(p) == Some(r::MOVING))
            .then(|| self.moving_piston(p))
            .flatten()
            .map(|m| (m.facing, m.sticky_type()))
    }

    /// Places a `moving_piston` cell with its block entity. The entity
    /// exists before the edit, so a head watching this cell sees its base.
    /// `flags` are the `Level.setBlock` flags Java places the cell with.
    pub(super) fn add_moving(&mut self, p: IVec3, moved: Block, facing: u8, extending: bool, source: bool, flags: u16) {
        let order = self.pistons.sequence;
        self.pistons.sequence += 1;
        self.pistons.moving.insert(
            p,
            Moving {
                moved,
                facing,
                extending,
                source,
                progress: 0.0,
                progress_o: 0.0,
                last_ticked: self.redstone.tick.wrapping_sub(1),
                order,
            },
        );
        if !self.edit_exact_flags(p, r::MOVING, flags) {
            self.pistons.moving.remove(&p);
        }
    }

    /// Java's `tickBlockEntities` for moving pistons, after block events
    /// (`tick_redstone` and `simulation::tick_world_rules` call it). Each
    /// block lands the tick after it reaches full progress; landing
    /// neighbour updates run at once, as Java's do inside the ticker. It
    /// also ends Java's `handlingTick`.
    /// `ServerLevel.isHandlingTick` ends with the block events, whether or
    /// not the moving blocks tick next.
    pub fn end_block_event_phase(&mut self) {
        self.pistons.handling_tick = false;
    }

    pub fn tick_moving_pistons(&mut self) {
        self.pistons.handling_tick = false;
        self.pistons.pushes.clear();
        self.pistons.push_boxes.clear();
        if self.pistons.moving.is_empty() {
            return;
        }
        let mut order = std::mem::take(&mut self.pistons.order_scratch);
        order.clear();
        order
            .extend(self.pistons.moving.iter().filter(|(p, _)| self.is_block_ticking(**p)).map(|(&p, m)| (m.order, p)));
        order.sort_unstable_by_key(|&(o, _)| o);
        let now = self.redstone.tick;
        for &(_, p) in &order {
            let Some(m) = self.pistons.moving.get_mut(&p) else { continue };
            m.last_ticked = now;
            m.progress_o = m.progress;
            if m.progress_o >= 1.0 {
                let m = self.pistons.moving.remove(&p).unwrap();
                if self.get_block(p) == Some(r::MOVING) {
                    let landed = self.landing_state(p, &m, true);
                    let flags =
                        if landed == Block::AIR { super::events::flags::ALL } else { super::events::flags::PLACED };
                    self.edit_exact_flags(p, landed, flags);
                    self.landed_shape_updates(p, landed);
                    self.neighbor_changed_from(p, m.moved);
                    self.settle(p);
                    self.flush_redstone_changes();
                }
            } else {
                let m = *m;
                let next = m.progress + STEP;
                self.record_piston_pushes(p, &m, next);
                if let Some(m) = self.pistons.moving.get_mut(&p) {
                    m.progress = next.min(1.0);
                }
            }
        }
        self.pistons.order_scratch = order;
        // v1.0 final F7: falling blocks are entities Java's moving blocks
        // push like any other (`PushReaction.PUSH_PULL`).
        if !self.pistons.pushes.is_empty() {
            self.push_falling_blocks();
        }
    }

    /// What a moving cell becomes: `updateFromNeighbourShapes` of the moved
    /// state. A head whose base is gone can't survive and lands as air, and
    /// `tick` lands a waterlogged block dry (`finalTick` does not).
    fn landing_state(&self, p: IVec3, m: &Moving, dry: bool) -> Block {
        if let Some(Component::PistonHead { facing, sticky }) = r::component(m.moved)
            && !self.head_survives(p, facing, sticky)
        {
            return Block::AIR;
        }
        let block = if dry { m.moved.with_water(false) } else { m.moved };
        self.shaped_by_neighbours(p, block)
    }

    /// The rest of `Block.updateFromNeighbourShapes` for a landed block: its
    /// own `updateShape` from each side, so an observer facing a cell that
    /// changed while it moved starts its pulse and an attached block without
    /// support breaks (VoxelCraft runs it once the cell holds the block).
    fn landed_shape_updates(&mut self, p: IVec3, landed: Block) {
        for d in super::super::redstone_order::UPDATE_SHAPE_ORDER {
            if self.get_block(p) != Some(landed) {
                return;
            }
            self.redstone_shape_update(p, landed, super::super::redstone_order::ShapeUpdate::direct(d));
        }
    }

    /// `PistonMovingBlockEntity.finalTick`: completes a move at once; a
    /// source's cell becomes air.
    pub(super) fn final_tick(&mut self, p: IVec3) {
        let Some(m) = self.moving_piston(p) else { return };
        if m.progress_o >= 1.0 {
            return;
        }
        self.pistons.moving.remove(&p);
        if self.get_block(p) == Some(r::MOVING) {
            let landed = if m.source { Block::AIR } else { self.landing_state(p, &m, false) };
            // `setBlockAndUpdate`, then `neighborChanged` at the cell.
            self.edit_exact_flags(p, landed, super::events::flags::ALL);
            if !m.source {
                self.landed_shape_updates(p, landed);
            }
            self.neighbor_changed_from(p, landed);
        }
    }

    /// `MovingPistonBlock.getDrops`: a moving cell drops its moved block.
    pub(crate) fn moving_piston_drop(&self, p: IVec3) -> Option<Block> {
        self.moving_piston(p).map(|m| m.moved)
    }

    /// Calls `f` with every moving block collision box that may reach into
    /// `min..max`, offset by its progress (it can cross into a neighbouring
    /// cell). `noclip` is Java's `NOCLIP` direction while pistons push.
    pub(crate) fn piston_collision_boxes(
        &self,
        min: DVec3,
        max: DVec3,
        noclip: Option<IVec3>,
        f: &mut dyn FnMut(IVec3, DVec3, DVec3),
    ) {
        if self.pistons.moving.is_empty() {
            return;
        }
        let lo = (min - DVec3::splat(2.0)).floor().as_ivec3();
        let hi = (max + DVec3::splat(1.0)).floor().as_ivec3();
        for (&p, m) in &self.pistons.moving {
            if p.cmplt(lo).any() || p.cmpgt(hi).any() || self.get_block(p) != Some(r::MOVING) {
                continue;
            }
            m.collision(p, noclip, &mut |a, b| f(p, a, b));
        }
    }

    /// Interpolated moving blocks for the free-block renderer, one per
    /// moving cell: a retracting base stays in its cell as an extended base
    /// while its head slides home.
    pub fn moving_piston_blocks(&self, alpha: f64) -> impl Iterator<Item = (Block, DVec3)> + '_ {
        let a = alpha.clamp(0.0, 1.0) as f32;
        self.pistons.moving.iter().map(move |(&p, m)| {
            if m.retracting_base() {
                return (r::piston(m.facing, m.sticky_type(), true), p.as_dvec3());
            }
            let progress = m.progress_o + (m.progress - m.progress_o) * a;
            (m.drawn(), p.as_dvec3() + m.direction().as_dvec3() * f64::from(m.extended_progress(progress)))
        })
    }

    /// v1.8 Track 3: [`World::moving_piston_blocks`] with the heads of
    /// retracting pistons sliding home, each with its moving cell
    /// (`PistonHeadRenderer.createMovingBlock`'s `randomSeedPos`), for a
    /// resource pack's model of the block.
    pub fn moving_piston_drawn(&self, alpha: f64) -> impl Iterator<Item = DrawnBlock> + '_ {
        let a = alpha.clamp(0.0, 1.0) as f32;
        self.pistons
            .moving
            .iter()
            .flat_map(move |(&p, m)| {
                let progress = m.progress_o + (m.progress - m.progress_o) * a;
                let slid = p.as_dvec3() + m.direction().as_dvec3() * f64::from(m.extended_progress(progress));
                let base = m.stationary_base().map(|block| DrawnBlock {
                    block,
                    min: p.as_dvec3(),
                    cell: p,
                    short_head: false,
                });
                // In 26.4.1 PistonHeadRenderer.extractRenderState the head
                // is short at half travel in both directions.
                let short_head = if base.is_some() {
                    progress >= 0.5
                } else {
                    progress <= 0.5 && matches!(r::component(m.moved), Some(Component::PistonHead { .. }))
                };
                [base, Some(DrawnBlock { block: m.drawn(), min: slid, cell: p, short_head })]
            })
            .flatten()
    }

    /// R15c (AUT-02): the moving cells within `radius` of `here` for a LAN
    /// guest's snapshot (`ClientboundBlockEntityDataPacket` carries Java's),
    /// each `[x, y, z, moved, facing, extending, source, progress_o,
    /// progress]`, in ticker order.
    pub fn moving_pistons_near(&self, here: DVec3, radius: f64) -> serde_json::Value {
        let mut cells: Vec<_> = self
            .pistons
            .moving
            .iter()
            .filter(|(p, _)| (p.as_dvec3() + DVec3::splat(0.5)).distance_squared(here) <= radius * radius)
            .collect();
        cells.sort_unstable_by_key(|(_, m)| m.order);
        serde_json::Value::Array(
            cells
                .into_iter()
                .map(|(p, m)| {
                    serde_json::json!([
                        p.x,
                        p.y,
                        p.z,
                        m.moved.0,
                        m.facing,
                        m.extending,
                        m.source,
                        m.progress_o,
                        m.progress
                    ])
                })
                .collect(),
        )
    }

    /// A LAN guest's copy of the host's moving cells
    /// ([`World::moving_pistons_near`]): drawn and collided with as the
    /// host's, never ticked here.
    pub fn apply_moving_pistons(&mut self, list: &serde_json::Value) {
        let Some(list) = list.as_array() else { return };
        self.pistons.moving.clear();
        for (order, v) in list.iter().enumerate() {
            let Some(a) = v.as_array() else { continue };
            let int = |i: usize| a.get(i).and_then(serde_json::Value::as_i64);
            let float = |i: usize| a.get(i).and_then(serde_json::Value::as_f64).map(|f| f.clamp(0.0, 1.0) as f32);
            let flag = |i: usize| a.get(i).and_then(serde_json::Value::as_bool);
            let (Some(x), Some(y), Some(z), Some(moved), Some(facing)) = (int(0), int(1), int(2), int(3), int(4))
            else {
                continue;
            };
            let (Some(extending), Some(source), Some(progress_o), Some(progress)) =
                (flag(5), flag(6), float(7), float(8))
            else {
                continue;
            };
            let (Ok(moved), Ok(facing)) = (u16::try_from(moved), u8::try_from(facing)) else { continue };
            if (moved as usize) >= crate::world::block::STATE_CAPACITY || facing >= 6 {
                continue;
            }
            let p = IVec3::new(x as i32, y as i32, z as i32);
            self.pistons.moving.insert(
                p,
                Moving {
                    moved: Block(moved),
                    facing,
                    extending,
                    source,
                    progress,
                    progress_o,
                    last_ticked: 0,
                    order: order as u64,
                },
            );
        }
    }

    /// Save records: `M` for each moving cell, in ticker order. Queued
    /// piston events are block events, saved with the `redstone` property.
    ///
    /// The record is `x, y, z, moved, facing, extending, source, progress,
    /// progressO, ticks since lastTicked`. Since v1.12 (owner decision 6)
    /// it holds what Java's `saveAdditional` keeps: `progressO`, in both
    /// progress fields, and 1 tick since `lastTicked` (Java doesn't save
    /// it). 1.11, which read every field back, loads the same state.
    pub(crate) fn piston_save_entries(&self, out: &mut Vec<String>) {
        let mut cells: Vec<_> = self.pistons.moving.iter().collect();
        cells.sort_unstable_by_key(|(_, m)| m.order);
        for (p, m) in cells {
            out.push(format!(
                "M,{},{},{},{},{},{},{},{},{},1",
                p.x,
                p.y,
                p.z,
                // v1.13 Track 1: a mod's block by name.
                crate::mods::content::saved::block_text(m.moved),
                m.facing,
                m.extending as u8,
                m.source as u8,
                m.progress_o,
                m.progress_o,
            ));
        }
    }

    /// v1.12 Track 8 (owner decision 6): a chunk leaving memory. Java saves
    /// its block entities with it (`SerializableChunkData`) and makes them
    /// again from that record when it loads (`LevelChunk`, through
    /// `BlockEntity.loadStatic`), so its moving blocks come back as a
    /// save's do ([`Moving::reloaded`]). VoxelCraft keeps them in the
    /// level's table (they are level file state, with the scheduled ticks)
    /// and pauses them while their chunk is away; this applies the reload
    /// as it goes. A LAN replica's come from the host's snapshots.
    pub(crate) fn unload_moving_pistons(&mut self, chunk: IVec3) {
        if self.remote || self.pistons.moving.is_empty() {
            return;
        }
        for (p, m) in &mut self.pistons.moving {
            if super::super::chunk::chunk_of(*p) == chunk {
                *m = m.reloaded();
            }
        }
    }

    /// Loads one `M` record, or migrates a v1 `m` record, as Java loads a
    /// moving block ([`Moving::reloaded`]): records 1.11 and older wrote
    /// keep only their `progressO`. Returns whether the entry was a piston
    /// record.
    pub(crate) fn load_piston_entry(&mut self, entry: &str) -> bool {
        let (kind, rest) = match entry.split_once(',') {
            Some((k @ ("M" | "m"), rest)) => (k, rest),
            _ => return false,
        };
        let fields: Vec<&str> = rest.split(',').collect();
        let int = |i: usize| fields.get(i).and_then(|s| s.parse::<i32>().ok());
        let pos = |i: usize| Some(IVec3::new(int(i)?, int(i + 1)?, int(i + 2)?));
        let flag = |i: usize| int(i).filter(|v| (0..=1).contains(v)).map(|v| v == 1);
        let block = |i: usize| fields.get(i).and_then(|s| crate::mods::content::saved::block_from_text(s));
        match kind {
            "M" => {
                let parsed = (|| {
                    let progress: f32 = fields.get(7)?.parse().ok()?;
                    let progress_o: f32 = fields.get(8)?.parse().ok()?;
                    // Ticks since `lastTicked`: still checked, no longer used.
                    int(9).filter(|v| (0..=1).contains(v))?;
                    (fields.len() == 10 && (0.0..=1.0).contains(&progress) && (0.0..=1.0).contains(&progress_o))
                        .then_some(())?;
                    Some((
                        pos(0)?,
                        block(3)?,
                        int(4).filter(|f| (0..6).contains(f))? as u8,
                        flag(5)?,
                        flag(6)?,
                        progress,
                        progress_o,
                    ))
                })();
                if let Some((p, moved, facing, extending, source, progress, progress_o)) = parsed {
                    let order = self.pistons.sequence;
                    self.pistons.sequence += 1;
                    let saved =
                        Moving { moved, facing, extending, source, progress, progress_o, last_ticked: 0, order };
                    self.pistons.moving.insert(p, saved.reloaded());
                }
            }
            _ => self.migrate_v1_moving(&fields),
        }
        true
    }

    /// A v1 `m` record (`to, block, from, base, age, install`): installed
    /// cells become block entities with their age as progress, loaded as
    /// Java loads one (from the step before it); a retracting head (not
    /// installed) was drawn only and is dropped, since v1 had already
    /// placed its retracted base.
    fn migrate_v1_moving(&mut self, fields: &[&str]) {
        let Ok(n) = fields.iter().map(|s| s.parse::<i64>()).collect::<Result<Vec<_>, _>>() else { return };
        let &[x, y, z, block, fx, fy, fz, bx, by, bz, age, install] = n.as_slice() else { return };
        if !(0..crate::world::block::STATE_CAPACITY as i64).contains(&block) || !(0..=2).contains(&age) || install != 1
        {
            return;
        }
        if [x, y, z, fx, fy, fz, bx, by, bz].into_iter().any(|v| i32::try_from(v).is_err()) {
            return;
        }
        let v = |a: i64, b: i64, c: i64| IVec3::new(a as i32, b as i32, c as i32);
        let (to, from, base) = (v(x, y, z), v(fx, fy, fz), v(bx, by, bz));
        let dir = (to - base).signum();
        let Some(facing) = (0..6u8).find(|&f| r::direction(f) == dir) else { return };
        let moved = crate::mods::content::saved::block_from_number(block as u16);
        let progress = age as f32 * STEP;
        let order = self.pistons.sequence;
        self.pistons.sequence += 1;
        let saved = Moving {
            moved,
            facing,
            extending: to - from == dir,
            source: matches!(r::component(moved), Some(Component::PistonHead { .. })),
            progress,
            progress_o: (progress - STEP).max(0.0),
            last_ticked: 0,
            order,
        };
        self.pistons.moving.insert(to, saved.reloaded());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{chunk::ChunkData, terrain::Generator};
    use glam::IVec2;
    use std::sync::Arc;

    const P: IVec3 = IVec3::new(4, 145, 8);
    const EAST: u8 = 2;

    /// A sticky piston at `P` that has just pushed a gold block: one step
    /// taken, `(progressO, progress)` = (0, 0.5).
    fn pushed_once() -> World {
        let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        for (p, b) in
            [(P, r::piston(EAST, true, false)), (P + IVec3::X, Block::GOLD_BLOCK), (P - IVec3::X, r::REDSTONE_BLOCK)]
        {
            assert!(w.edit(p, b, false));
        }
        w.tick_redstone();
        let m = w.moving_piston(P + IVec3::X * 2).unwrap();
        assert_eq!((m.moved, m.progress_o, m.progress), (Block::GOLD_BLOCK, 0.0, 0.5));
        w
    }

    /// The gold block lands this many ticks from now.
    fn lands_in(w: &mut World) -> usize {
        (1..=4)
            .find(|_| {
                w.tick_redstone();
                w.get_block(P + IVec3::X * 2) == Some(Block::GOLD_BLOCK)
            })
            .expect("the gold block never landed")
    }

    #[test]
    fn drawn_head_changes_length_at_interpolated_half_travel() {
        let mut w = pushed_once();
        let mut guest = World::new_remote(Arc::new(Generator::new(7)), 2);
        let head = r::piston_head(EAST, true);
        let mut check = |w: &World, alpha, travel: f64, short| {
            guest.apply_moving_pistons(&w.moving_pistons_near(P.as_dvec3(), 16.0));
            for view in [w, &guest] {
                let mut parts = view.moving_piston_drawn(alpha);
                let drawn = parts.find(|m| m.block == head).expect("moving head");
                assert_eq!(drawn.min, P.as_dvec3() + DVec3::X * travel);
                assert_eq!(drawn.short_head, short);
                assert!(view.moving_piston_drawn(alpha).all(|m| !m.short_head || m.block == head));
            }
        };
        check(&w, 0.5, 0.25, true);
        check(&w, 1.0, 0.5, true);
        w.tick_redstone();
        check(&w, 0.0, 0.5, true);
        check(&w, 0.5, 0.75, false);
        w.tick_redstone();
        assert!(w.edit(P - IVec3::X, Block::AIR, false));
        w.tick_redstone();
        check(&w, 0.5, 0.75, false);
        check(&w, 1.0, 0.5, true);
        w.tick_redstone();
        check(&w, 0.0, 0.5, true);
        check(&w, 0.5, 0.25, true);
    }

    /// v1.12 Track 8 (owner decision 6): a world 1.11 saved mid-push wrote
    /// both progress values and the tick since `lastTicked`, and resumed
    /// them exactly. It still loads, as Java loads a save: from `progressO`
    /// alone, with `lastTicked` 0, so the push lands a tick later. The
    /// record written back holds Java's saved state.
    #[test]
    fn a_save_from_1_11_loads_from_its_progress_o() {
        let mut w = pushed_once();
        let mut text = vec!["v2".to_string()];
        for p in [P + IVec3::X, P + IVec3::X * 2] {
            let m = w.moving_piston(p).unwrap();
            // 1.11's writer: `progress`, `progressO`, ticks since `lastTicked`.
            text.push(format!(
                "M,{},{},{},{},{},{},{},{},{},{}",
                p.x,
                p.y,
                p.z,
                m.moved.0,
                m.facing,
                m.extending as u8,
                m.source as u8,
                m.progress,
                m.progress_o,
                w.redstone.tick - m.last_ticked
            ));
        }
        let text = text.join("|");
        assert!(text.ends_with(&format!(",{},2,1,0,0.5,0,0", Block::GOLD_BLOCK.0)), "{text}");
        w.load_automation(&text);
        let m = w.moving_piston(P + IVec3::X * 2).unwrap();
        assert_eq!((m.progress_o, m.progress, m.last_ticked), (0.0, 0.0, 0));
        let gold = P + IVec3::X * 2;
        let record = format!("M,{},{},{},{},2,1,0,0,0,1", gold.x, gold.y, gold.z, Block::GOLD_BLOCK.0);
        assert!(w.automation_to_string().split('|').any(|e| e == record), "{}", w.automation_to_string());
        assert_eq!(lands_in(&mut w), 3, "unsaved, it lands in 2");
        assert_eq!(lands_in(&mut pushed_once()), 2);
    }

    /// Java saves an unloading chunk's block entities and makes them again
    /// from the record when it loads, so a chunk unloaded mid-push repeats
    /// the step too, however long it was away.
    #[test]
    fn a_chunk_unloaded_mid_push_repeats_its_last_step() {
        let mut w = pushed_once();
        w.unload_test_column(IVec2::ZERO);
        assert!(!w.is_loaded(P));
        for _ in 0..5 {
            w.tick_redstone();
        }
        w.load_test_column(IVec2::ZERO, i32::MIN);
        let m = w.moving_piston(P + IVec3::X * 2).unwrap();
        assert_eq!((m.progress_o, m.progress), (0.0, 0.0));
        assert_eq!(lands_in(&mut w), 3);
        assert_eq!(w.get_block(P + IVec3::X), Some(r::piston_head(EAST, true)));
    }
}
