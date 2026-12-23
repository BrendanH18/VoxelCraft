//! Gravity blocks (sand, gravel). When nothing holds one up it leaves the
//! grid and falls as a free block, then lands back into the grid on the
//! first cell it can't fall into. Plants and fluids don't hold it up; it
//! replaces them when it lands.

use glam::{DVec3, IVec3};

use super::World;
use super::block::{Block, Facing, RenderKind, Shaped};

/// Blocks per second squared (Minecraft's 0.04 per tick², with drag).
const GRAVITY: f64 = 32.0;
const TERMINAL_SPEED: f64 = 40.0;

#[derive(Clone, Copy, Debug)]
pub struct FallingBlock {
    pub block: Block,
    /// Minimum corner; x and z stay on the grid unless a piston pushed it.
    pub pos: DVec3,
    pub previous_pos: DVec3,
    speed: f64,
    /// v1.0 final F9: sideways speed (blocks a second, y unused) a slime
    /// block's horizontal push gave it (`deltaMovement`, 0.98 drag a tick).
    /// v1.0 round 2 R1: saved in `falling_motion`.
    side: DVec3,
    /// Damage per block fallen to whatever it lands on
    /// (`FallingBlockEntity.setHurtsEntities`; only a stalactite's tip).
    pub(super) hurt: f32,
    /// Where it started falling, for the fall distance.
    pub(super) from_y: f64,
    /// v1.0 second gap round R8b: ticks until it can use a portal again
    /// (`Entity.portalCooldown`), saved as Java's `PortalCooldown` (the
    /// fourth number of its `falling_motion` entry, while it runs).
    pub portal_cooldown: u16,
    /// v1.0 second gap round R8c: it came to rest inside a portal block
    /// (which has no collision, so Java's falls into it) and waits for its
    /// portal step (`onGround`; not saved).
    pub(super) resting: bool,
    /// v1.2 Track 4 (GEN-04c): ticks since it began to fall
    /// (`FallingBlockEntity.time`, counted at the start of each of its
    /// ticks), saved as Java's `Time` (the fifth number of its
    /// `falling_motion` entry, while it is above 0).
    pub(super) time: u32,
    /// What a spectator watching it knows it by
    /// ([`crate::entity::targets::Watch`]). Not saved.
    pub(crate) watch: u32,
}

impl FallingBlock {
    /// v1.8 Track 3: the cell it started falling from
    /// (`FallingBlockEntity.getStartPos`), which seeds a resource pack's
    /// random pick of its model.
    pub fn start_pos(&self) -> IVec3 {
        IVec3::new(self.pos.x.round() as i32, self.from_y.round() as i32, self.pos.z.round() as i32)
    }

    pub(super) fn new(block: Block, pos: DVec3, speed: f64) -> Self {
        FallingBlock {
            block,
            pos,
            previous_pos: pos,
            speed,
            side: DVec3::ZERO,
            hurt: 0.0,
            from_y: pos.y,
            portal_cooldown: 0,
            resting: false,
            time: 0,
            watch: crate::entity::targets::next_watch(),
        }
    }

    /// v1.0 second gap round R8b: its box (`EntityType.FALLING_BLOCK`'s
    /// 0.98 square, centred on its cell).
    pub fn aabb(&self) -> (DVec3, DVec3) {
        FALLING_SHAPE.aabb(self.pos + DVec3::new(0.5, 0.0, 0.5))
    }

    /// v1.0 second gap round R8b: its motion in blocks a second (sideways
    /// speed, and the fall as negative y), for a portal trip.
    pub fn motion(&self) -> DVec3 {
        DVec3::new(self.side.x, -self.speed, self.side.z)
    }

    /// v1.0 second gap round R8b: its entry of the `falling` property and
    /// of `falling_motion`, as [`World::falling_to_string`] and
    /// [`World::falling_motion_to_string`] write them, for a portal batch.
    pub fn entry(&self) -> (String, String) {
        let block = crate::mods::content::saved::block_text(self.block);
        let entry = format!("{},{},{},{},{}", block, self.pos.x, self.pos.y, self.pos.z, self.speed);
        // A stalactite's tip also keeps its damage and start height.
        let entry = if self.hurt > 0.0 { format!("{entry},{},{}", self.hurt, self.from_y) } else { entry };
        let motion =
            if self.side == DVec3::ZERO && self.from_y == self.pos.y && self.portal_cooldown == 0 && self.time == 0 {
                String::new()
            } else if self.time > 0 {
                // v1.2 Track 4: `Time` after the cooldown (0 when none runs).
                format!("{},{},{},{},{}", self.side.x, self.side.z, self.from_y, self.portal_cooldown, self.time)
            } else if self.portal_cooldown > 0 {
                format!("{},{},{},{}", self.side.x, self.side.z, self.from_y, self.portal_cooldown)
            } else {
                format!("{},{},{}", self.side.x, self.side.z, self.from_y)
            };
        (entry, motion)
    }

    /// Reads one [`FallingBlock::entry`]; `None` for a malformed or
    /// impossible block. A malformed motion is ignored.
    pub fn parse(entry: &str, motion: &str) -> Option<FallingBlock> {
        let fields: Vec<_> = entry.split(',').collect();
        let (&[block, x, y, z, speed], tip) = fields.split_at_checked(5)? else {
            return None;
        };
        let block = crate::mods::content::saved::block_from_text(block)?;
        let pos = DVec3::new(x.parse().ok()?, y.parse().ok()?, z.parse().ok()?);
        let speed: f64 = speed.parse().ok()?;
        let mut f = FallingBlock::new(block, pos, speed);
        if let &[hurt, from_y] = tip {
            (f.hurt, f.from_y) = (hurt.parse().ok()?, from_y.parse().ok()?);
        } else if !tip.is_empty() {
            return None;
        }
        // v1.13 Track 1: a mod's block falls on to its landing, whatever
        // the mod says of it now, or if it is missing.
        let valid = (block.has_gravity()
            || crate::mods::content::owns_state(block.0)
            || super::scaffolding::is_scaffolding(block)
            || super::overworld_blocks::dripstone_of(block.canonical()).is_some())
            && pos.is_finite()
            && speed.is_finite()
            && f.hurt.is_finite()
            && f.from_y.is_finite()
            && (0.0..=TERMINAL_SPEED).contains(&speed);
        if !valid {
            return None;
        }
        let n: Vec<f64> = motion.split(',').filter_map(|v| v.parse().ok()).filter(|v: &f64| v.is_finite()).collect();
        if let &[sx, sz, from_y, ..] = &n[..]
            && n.len() <= 5
        {
            f.side = DVec3::new(sx, 0.0, sz);
            f.from_y = from_y;
            f.portal_cooldown = n.get(3).map_or(0, |&c| c.clamp(0.0, f64::from(u16::MAX)) as u16);
            f.time = n.get(4).map_or(0, |&t| t.clamp(0.0, f64::from(i32::MAX)) as u32);
        }
        Some(f)
    }
}

/// `EntityType.FALLING_BLOCK`'s 0.98 × 0.98 box, for piston pushes.
pub const FALLING_SHAPE: crate::physics::Shape = crate::physics::Shape { half_width: 0.49, height: 0.98 };

/// v1.0 second gap round R8c: Nether portals, End portals and End gateways
/// have no collision (`Blocks`' `noCollision`), so a falling block falls
/// into them, but they can't be replaced: one landing in them drops as an
/// item (`canBeReplaced` fails), unless it goes through first.
pub fn is_portal_cell(b: Block) -> bool {
    b.is_nether_portal() || b == Block::END_PORTAL || b == Block::END_GATEWAY
}

/// `FallingBlock.isFree`: what a block starts to fall into, and takes the
/// place of where it lands. Frogspawn breaks as one falls in
/// (`FrogspawnBlock.entityInside`).
pub fn can_fall_into(b: Block) -> bool {
    b.is_replaceable() || b == super::frog_blocks::FROGSPAWN
}

/// Whether a falling block goes on through this block. Plants, torches and
/// flower beds have no collision either, but only what can be replaced
/// gives way to a block that lands in it ([`can_fall_into`]): on the
/// others, as in a portal, it breaks into its item (v1.14 Track 1).
fn falls_through(b: Block) -> bool {
    can_fall_into(b)
        || is_portal_cell(b)
        || b.kind() == RenderKind::Cross
        || super::wall_torches::owns(b.0)
        || super::copper::is_wall_torch(b)
        || super::petals::state(b).is_some()
}

impl World {
    /// v1.0 final F7: `PistonMovingBlockEntity.moveCollidedEntities` for
    /// falling blocks, right after the moving blocks advance. A slime
    /// block's launch becomes its fall speed (v1.0 final F9: or, pushing
    /// sideways, its sideways speed); a horizontal push moves it off the
    /// grid, and it then moves as its box does ([`World::tick_falling`]).
    pub(super) fn push_falling_blocks(&mut self) {
        if self.falling.is_empty() {
            return;
        }
        let mut falling = std::mem::take(&mut self.falling);
        for f in &mut falling {
            let half = DVec3::new(0.5, 0.0, 0.5);
            let mut feet = f.pos + half;
            let mut vel = DVec3::new(f.side.x, -f.speed, f.side.z);
            let body = super::piston::PushBody {
                pos: &mut feet,
                vel: &mut vel,
                vel_per_tick: 20.0,
                shape: FALLING_SHAPE,
                on_ground: Some(false),
                noclip: false,
                step: 0.0,
            };
            if super::piston::push_body(self, body) {
                f.pos = feet - half;
                f.speed = -vel.y;
                f.side = DVec3::new(vel.x, 0.0, vel.z);
            }
        }
        self.falling = falling;
    }

    /// `FallingBlockEntity.fall`: the cell keeps its fluid, the entity is dry.
    pub(super) fn start_scaffolding_fall(&mut self, p: IVec3, block: Block, wet: bool) {
        self.set_block(p, if wet { Block::WATER } else { Block::AIR });
        self.falling.push(FallingBlock::new(block, p.as_dvec3(), 0.0));
    }

    /// Optional dimension property. Removed source cells and these in-flight
    /// blocks are saved in the same world snapshot, preventing loss mid-fall.
    pub fn falling_to_string(&self) -> String {
        let mut entries = vec!["v1".to_string()];
        let mut stored: Vec<_> = self.stored_falling.iter().collect();
        stored.sort_unstable_by_key(|(p, _)| (p.x, p.y, p.z));
        entries
            .extend(self.falling.iter().chain(stored.into_iter().flat_map(|(_, blocks)| blocks)).map(|f| f.entry().0));
        entries.join("|")
    }

    /// v1.0 round 2 R1: the `falling_motion` dimension property, one `;`
    /// entry per [`World::falling_to_string`] block in the same order: the
    /// sideways speed and the height the fall began at (Java's `Motion` and
    /// `fall_distance`), empty for a block falling straight from where it
    /// is. Empty when every entry is.
    pub fn falling_motion_to_string(&self) -> String {
        let mut stored: Vec<_> = self.stored_falling.iter().collect();
        stored.sort_unstable_by_key(|(p, _)| (p.x, p.y, p.z));
        let entries: Vec<String> =
            self.falling.iter().chain(stored.into_iter().flat_map(|(_, blocks)| blocks)).map(|f| f.entry().1).collect();
        if entries.iter().all(String::is_empty) { String::new() } else { entries.join(";") }
    }

    /// Moves the falling blocks of chunk `pos`, which is unloading, into
    /// storage until the chunk loads again.
    pub(super) fn store_falling(&mut self, pos: IVec3) {
        if self.falling.is_empty() {
            return;
        }
        let mut kept = Vec::with_capacity(self.falling.len());
        for f in std::mem::take(&mut self.falling) {
            if self.entity_chunk(f.pos) == pos {
                self.stored_falling.entry(pos).or_default().push(f);
            } else {
                kept.push(f);
            }
        }
        self.falling = kept;
    }

    /// Falling blocks waiting in unloaded chunks.
    pub fn stored_falling_blocks(&self) -> usize {
        self.stored_falling.values().map(Vec::len).sum()
    }

    pub fn load_falling(&mut self, text: &str) {
        self.load_falling_with_motion(text, "");
    }

    /// [`World::load_falling`] with the `falling_motion` property
    /// ([`World::falling_motion_to_string`]; v1.0 round 2 R1), whose entries
    /// go with the blocks in order. A malformed motion entry is ignored.
    pub fn load_falling_with_motion(&mut self, text: &str, motion: &str) {
        let mut entries = text.split('|');
        if entries.next() != Some("v1") {
            return;
        }
        self.falling.clear();
        self.stored_falling.clear();
        let mut motions = motion.split(';');
        for entry in entries {
            let motion = motions.next().unwrap_or("");
            if let Some(block) = FallingBlock::parse(entry, motion) {
                // Blocks of chunks that aren't loaded wait in storage.
                let chunk = self.entity_chunk(block.pos);
                if self.chunk_loaded(chunk) {
                    self.falling.push(block);
                } else {
                    self.stored_falling.entry(chunk).or_default().push(block);
                }
            }
        }
    }

    /// A LAN client's copy of the host's falling blocks: drawn only.
    pub fn set_falling_replica(&mut self, blocks: impl IntoIterator<Item = (Block, DVec3, DVec3)>) {
        self.stored_falling.clear();
        self.falling = blocks
            .into_iter()
            .take(256)
            .map(|(block, pos, previous_pos)| FallingBlock { previous_pos, ..FallingBlock::new(block, pos, 0.0) })
            .collect();
    }

    /// Reacts to the block at `p` changing: wakes fluids, drops the block
    /// if it is an unsupported gravity block, and pops off or drops whatever
    /// rested on it, all the way up.
    pub(super) fn settle(&mut self, mut p: IVec3) {
        self.update_sponges(p);
        self.drop_unsupported_signs(p);
        self.drop_unhung_ladders(p);
        self.drop_unhung_lantern(p);
        self.update_bells(p);
        self.drop_unsupported_copper(p);
        self.drop_unsupported_wall_torches(p);
        self.drop_unhung_colour_blocks(p);
        self.solidify_nearby_powder(p);
        self.update_nether_vines(p);
        self.update_overworld_plants(p);
        // v1.2 Track 8: `VineBlock.updateShape` beside the change, and
        // `SnowyBlock.updateShape` under it.
        self.update_vines(p);
        self.update_snowy_below(p);
        self.update_sniffer_plants(p);
        // v1.0 Track 4: `FarmlandBlock.updateShape` and `CropBlock.canSurvive`'s light.
        self.update_farmland_below(p);
        self.update_crop_light(p);
        self.update_utilities(p);
        self.update_multiface(p);
        self.update_chorus(p);
        loop {
            self.wake_fluids(p);
            let Some(b) = self.get_block(p) else { return };
            if b.has_gravity()
                && !super::archaeology::owns(b.0)
                && self.block_or_void(p - IVec3::Y).is_some_and(can_fall_into)
            {
                self.edit(p, Block::AIR, true);
                self.falling.push(FallingBlock::new(b, p.as_dvec3(), 0.0));
                continue; // `p` is air now: look at what was on top of it
            }
            let above = p + IVec3::Y;
            match self.get_block(above) {
                // A cactus breaks on its own tick (`CactusBlock.updateShape`).
                Some(a) if !super::plant_soils::stands_on(a, b) && super::growth_states::cactus_age(a).is_none() => {
                    // A plant or torch that just lost its support pops off;
                    // kelp and seagrass leave their water behind.
                    self.edit(above, if a.is_waterlogged() { Block::WATER } else { Block::AIR }, true);
                    self.spill_block(above, a);
                    self.post_destroyed(above, a);
                    self.destroy_effects(above, a);
                    p = above;
                }
                Some(a) if super::archaeology::owns(a.0) && can_fall_into(b) => {
                    self.schedule_redstone(above, 2, 0);
                    return;
                }
                Some(a) if a.has_gravity() && can_fall_into(b) => p = above,
                _ => return,
            }
        }
    }

    fn touches_water(&self, p: IVec3) -> bool {
        [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z]
            .into_iter()
            .any(|d| self.get_block(p + d).is_some_and(Block::holds_water))
    }

    fn solidify_powder(&self, p: IVec3, block: Block) -> Block {
        match block.concrete_powder_color() {
            Some(c) if self.get_block(p).is_some_and(Block::is_water) || self.touches_water(p) => Block::concrete(c),
            _ => block,
        }
    }

    fn solidify_nearby_powder(&mut self, p: IVec3) {
        for d in [IVec3::ZERO, IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
            let at = p + d;
            if let Some(c) = self.get_block(at).and_then(Block::concrete_powder_color)
                && self.touches_water(at)
                && !self.block_or_void(at - IVec3::Y).is_some_and(can_fall_into)
            {
                self.edit(at, Block::concrete(c), true);
            }
        }
    }

    /// Ladders hung on `p` fall off once its face toward them is no longer
    /// sturdy (`LadderBlock.canAttachTo`: `isFaceSturdy`; v1.10 Track 5:
    /// it was opacity before, which dropped ladders from sturdy blocks
    /// that aren't opaque, such as shulker boxes, whenever their cell
    /// changed).
    fn drop_unhung_ladders(&mut self, p: IVec3) {
        let Some(wall) = self.get_block(p) else { return };
        if wall.is_opaque() {
            return;
        }
        for f in Facing::ALL {
            let at = p + f.offset();
            if let Some(ladder) = self.get_block(at)
                && ladder.shaped() == Some(Shaped::Ladder(f))
                && !super::mount_states::face_sturdy(wall, f.offset())
            {
                self.edit(at, Block::AIR, true);
                self.spill_block(at, ladder);
                self.post_destroyed(at, ladder);
                // v1.10 Track 5 (UX-02): `destroyBlock`'s level event 2001.
                self.destroy_effects(at, ladder);
            }
        }
    }

    /// `LanternBlock.updateShape`: a hanging lantern under `p` breaks when
    /// `p` can no longer hold it (`canSupportCenter` on its underside),
    /// leaving its water if waterlogged.
    fn drop_unhung_lantern(&mut self, p: IVec3) {
        let below = p - IVec3::Y;
        let Some(lantern) = self.get_block(below) else { return };
        if !super::mount_states::lantern_of(lantern).is_some_and(|l| l.hanging)
            || self.get_block(p).is_some_and(|b| super::mount_states::supports_center(b, IVec3::NEG_Y))
        {
            return;
        }
        self.edit(below, if lantern.is_waterlogged() { Block::WATER } else { Block::AIR }, true);
        self.spill_block(below, lantern);
        self.post_destroyed(below, lantern);
        // v1.10 Track 5 (UX-02): `destroyBlock`'s level event 2001.
        self.destroy_effects(below, lantern);
    }

    /// v1.2 Track 4 (PLY-02c): the boxes of the entities falling blocks
    /// collide with during the next [`World::tick_falling`]
    /// (`Entities::collidable_boxes`: boats, living shulkers, still happy
    /// ghasts), as they are before the world's tick.
    pub fn set_falling_solids(&mut self, boxes: Vec<crate::physics::EntityBox>) {
        self.falling_solids = boxes;
    }

    /// Snap render interpolation when the offline game pauses.
    pub fn snapshot_falling_positions(&mut self) {
        for f in &mut self.falling {
            f.previous_pos = f.pos;
        }
    }

    /// Moves falling blocks and lands those that hit something.
    pub fn tick_falling(&mut self, dt: f64) {
        let mut landed = Vec::new();
        let mut falling = std::mem::take(&mut self.falling);
        let solids = std::mem::take(&mut self.falling_solids);
        falling.retain_mut(|f| {
            f.previous_pos = f.pos;
            if !self.is_entity_ticking(f.pos.floor().as_ivec3()) {
                return true;
            }
            // v1.2 Track 4 (GEN-04c): `time++` first.
            f.time = f.time.saturating_add(1);
            f.speed = (f.speed + GRAVITY * dt).min(TERMINAL_SPEED);
            // v1.0 final F9: off the grid, or moving sideways, it moves as
            // `FallingBlockEntity.tick`'s `move(SELF, deltaMovement)` does:
            // its 0.98 box against every block shape it meets. v1.2 Track 4
            // (PLY-02c): so does one near an entity it collides with.
            let on_grid = |v: f64| (v - v.round()).abs() < 1.0e-9;
            // Only a box in its own column can meet a block falling straight
            // down (v1.2 integration, review S3: a boat beside it kept it off
            // the cell-by-cell path, which is the one that finds water for
            // concrete powder).
            let near_entity = !solids.is_empty() && {
                let (min, max) = f.aabb();
                let reach = DVec3::new(0.0, f.speed * dt + 1.0, 0.0);
                solids.iter().any(|&(a, b)| a.cmplt(max + reach).all() && b.cmpgt(min - reach).all())
            };
            if f.side != DVec3::ZERO || !on_grid(f.pos.x) || !on_grid(f.pos.z) || near_entity {
                return match self.move_falling_box(f, dt, &solids) {
                    Some(Some(cell)) => {
                        landed.push((cell, *f));
                        false
                    }
                    Some(None) => false,
                    None => !self.falling_expired(f),
                };
            }
            let target = f.pos.y - f.speed * dt;
            // `blockPosition`: the cell under its centre (v1.0 final F7: a
            // piston can push it off the grid).
            let cell = (f.pos + DVec3::new(0.5, 0.0, 0.5)).floor().as_ivec3();
            // Launched up by a slime block: it stops under whatever it
            // would rise into.
            if target > f.pos.y {
                let top = IVec3::new(cell.x, (target + FALLING_SHAPE.height).floor() as i32, cell.z);
                if !self.get_block(top).is_some_and(can_fall_into) {
                    f.speed = 0.0;
                    return !self.falling_expired(f);
                }
                f.pos.y = target;
                return !self.falling_expired(f);
            }
            // Check every cell the bottom face is in or passes into, so fast
            // blocks never tunnel through a floor, and a block falling right
            // behind another stacks on it once that one lands.
            let mut y = cell.y;
            while y as f64 + 1.0 > target {
                // v1.14 Track 3: out of the world it falls on through the
                // void until `falling_expired`.
                match self.block_or_void(IVec3::new(cell.x, y, cell.z)) {
                    Some(b) if falls_through(b) => {
                        if b == super::frog_blocks::FROGSPAWN {
                            self.edit(IVec3::new(cell.x, y, cell.z), Block::AIR, false);
                        }
                        if f.block.concrete_powder_color().is_some() && b.is_water() {
                            landed.push((IVec3::new(cell.x, y, cell.z), *f));
                            return false;
                        }
                        y -= 1;
                    }
                    // Unloaded below: wait for the chunk rather than vanish.
                    None => return true,
                    Some(_) => {
                        // R8c: at rest inside a portal it waits a tick for
                        // its portal step (Java's goes in the same tick);
                        // still there after that, it lands (and drops).
                        let rest = IVec3::new(cell.x, y + 1, cell.z);
                        if !f.resting && f.portal_cooldown == 0 && self.get_block(rest).is_some_and(is_portal_cell) {
                            (f.pos.y, f.speed, f.resting) = (rest.y as f64, 0.0, true);
                            return true;
                        }
                        landed.push((rest, *f));
                        return false;
                    }
                }
            }
            f.pos.y = target;
            !self.falling_expired(f)
        });
        self.falling = falling;
        self.falling_solids = solids;
        self.clear_stalactite_hits();
        for (p, fell) in landed {
            let mut block = fell.block;
            // `FallingBlockEntity.causeFallDamage`: an anvil that fell more
            // than a block may land one step more worn, or break.
            // v1.0 second gap round R15: it hurts the living entities in
            // its box (2 a block past the first, at most 40, as the
            // `falling_anvil` damage type), and plays level event 1031 as it
            // lands (`AnvilBlock.onLand`) or 1029 as it breaks
            // (`onBrokenAfterFall`).
            if block.is_anvil() {
                let roll = (self.roll() >> 40) as f32 / (1u64 << 24) as f32;
                let (damage, wear) = crate::enchant::falling_anvil_landing(block, fell.from_y - p.y as f64, roll);
                if damage > 0.0 {
                    self.anvil_hit(p, damage);
                }
                match wear {
                    Some(None) => {
                        self.env_cue(p, crate::env_cues::Cue::AnvilDestroy);
                        continue;
                    }
                    Some(Some(worn)) => block = worn,
                    None => {}
                }
                if self.get_block(p).is_some_and(can_fall_into) {
                    self.env_cue(p, crate::env_cues::Cue::AnvilLand);
                }
            }
            // BrushableBlock disables placement and drops after falling.
            if super::archaeology::owns(block.0) {
                // v1.0 Track 9: `BrushableBlock.onBrokenAfterFall` posts
                // `block_destroy` at the falling block's centre.
                let centre = fell.pos + glam::DVec3::Y * 0.49;
                let none = super::vibration::EventSource::NONE;
                self.emit_game_event(centre, super::vibration::GameEvent::BlockDestroy, none, None);
                continue;
            }
            // Pointed dripstone breaks where it lands (`onBrokenAfterFall`).
            if self.stalactite_landed(p, &fell) {
                continue;
            }
            // FallingBlockEntity only places scaffolding when canSurvive succeeds.
            // An unloaded support neighbour isn't proof it can't: place it
            // and let its scheduled tick decide once the chunk loads.
            let scaffold = super::scaffolding::is_scaffolding(block);
            let unknown = [IVec3::NEG_Y, IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z]
                .into_iter()
                .any(|d| self.get_block(p + d).is_none());
            if scaffold && !unknown && super::scaffolding::distance(|q| self.get_block(q), p) == 7 {
                // v1.0 R2: `spawnAtLocation(block)` with `entity_drops`.
                self.drop_fallen(p, block);
                continue;
            }
            if scaffold && unknown {
                self.schedule_redstone(p, 1, 0);
            }
            // Something may have been built in the way since: v1.0 R2,
            // `mayReplace` fails and it drops as an item (`entity_drops`).
            match self.get_block(p) {
                Some(here) if can_fall_into(here) => {
                    self.edit(p, self.solidify_powder(p, block), true);
                    self.settle(p);
                }
                Some(_) => {
                    // v1.14 Track 1: `callOnBrokenAfterFall`, with the item.
                    if block.is_anvil() && self.rules.entity_drops {
                        self.env_cue(p, crate::env_cues::Cue::AnvilDestroy);
                    }
                    self.drop_fallen(p, block);
                }
                None => {}
            }
        }
    }

    /// v1.2 Track 4 (GEN-04c): `FallingBlockEntity.tick`'s limit for a
    /// block still in the air after its move (not on the ground, not a
    /// concrete powder stuck in water): past 600 ticks, or past 100 in or
    /// below the bottom row or above the top one (`getMinY`, `getMaxY`), it
    /// leaves the world, dropping its block's item with `entity_drops`
    /// (never suspicious sand or gravel, whose drop `BrushableBlock`
    /// disables). One inside a portal it may use this tick goes through it
    /// first (`handlePortal` comes before this check), so it stays for its
    /// portal step. Returns whether it left.
    fn falling_expired(&mut self, f: &FallingBlock) -> bool {
        let cell = (f.pos + DVec3::new(0.5, 0.0, 0.5)).floor().as_ivec3();
        let outside = cell.y <= self.min_y() || cell.y > self.max_y() - 1;
        if !(f.time > 600 || f.time > 100 && outside) {
            return false;
        }
        let (min, max) = f.aabb();
        if f.portal_cooldown == 0 && crate::entity::portal_travel::touched_portal(&*self, min, max).is_some() {
            return false;
        }
        if !super::archaeology::owns(f.block.0) {
            self.drop_fallen(cell, f.block);
        }
        true
    }

    /// v1.0 R2: `FallingBlockEntity`'s `spawnAtLocation(block)` for a block
    /// that couldn't settle: its own item, only with `entity_drops`.
    /// The item is the block's own (its loot, without a tool), whatever
    /// `block_drops` is.
    pub(in crate::world) fn drop_fallen(&mut self, p: IVec3, block: Block) {
        if self.rules.entity_drops {
            let tile = std::mem::replace(&mut self.tile_drops, true);
            self.spill_block(p, block);
            self.tile_drops = tile;
        }
    }

    /// A Java blast of `power` at `center` that breaks blocks
    /// ([`World::exploded_cells`] then [`World::detonate`]): each drop
    /// survives by its loot table's explosion rules. Chunks are remeshed on
    /// the workers; what rested on the blasted blocks falls or pops off.
    /// Returns how many blocks were destroyed. Hurt entities first with
    /// [`crate::entity::Entities::explode`].
    pub fn explode(&mut self, center: DVec3, power: f64) -> usize {
        self.explode_with_drops(center, power, true)
    }

    /// As [`World::explode`], with block drops controlled by `drop_blocks`.
    pub fn explode_with_drops(&mut self, center: DVec3, power: f64, drop_blocks: bool) -> usize {
        self.explode_with_decay(center, power, drop_blocks, true)
    }

    /// As [`World::explode_with_drops`]. With `decay` (Java's
    /// `DESTROY_WITH_DECAY`) drops are rolled with the explosion radius;
    /// without it (`DESTROY`, which TNT uses by default) every drop stays.
    pub fn explode_with_decay(&mut self, center: DVec3, power: f64, drop_blocks: bool, decay: bool) -> usize {
        let cells = self.exploded_cells(center, power as f32);
        self.detonate(&cells, power as f32, drop_blocks, decay, false)
    }

    /// Removes many blocks at once without drops (the dragon smashing
    /// through), remeshing on the workers and relighting once.
    pub fn break_blocks(&mut self, cells: &[IVec3]) {
        // `Level.removeBlock` leaves the cell's fluid: a waterlogged block's
        // water ([`World::edit`]), and (v1.0 gap Track 8b) a bubble column's
        // source, from which the column re-forms on the next bubble tick.
        let to = |w: &Self, p: IVec3| {
            if w.get_block(p).is_some_and(super::bubble::is_column) { Block::WATER } else { Block::AIR }
        };
        let removed: Vec<IVec3> = cells
            .iter()
            .copied()
            .filter(|&p| {
                let to = to(self, p);
                self.edit(p, to, false)
            })
            .collect();
        for &p in &removed {
            self.settle(p);
        }
        self.update_block_light();
    }

    /// v1.0 final F9: one step of a falling block that left the grid: its
    /// 0.98 box moves through `physics` with the falling block's collision
    /// context (powder snow holds it), then 0.98 drag a tick on its
    /// sideways speed. Returns the cell it lands in (`blockPosition`, the
    /// cell its bottom centre is in) once it is on the ground, or a
    /// concrete powder's in water; `Some(None)` when it landed with that
    /// cell's floor free (on a ledge's edge): `wouldContinueFalling`, so
    /// Java drops it as an item. It waits while the cell below it isn't
    /// loaded.
    fn move_falling_box(
        &mut self,
        f: &mut FallingBlock,
        dt: f64,
        solids: &[crate::physics::EntityBox],
    ) -> Option<Option<IVec3>> {
        let half = DVec3::new(0.5, 0.0, 0.5);
        let mut feet = f.pos + half;
        let cell = feet.floor().as_ivec3();
        if self.get_block(cell - IVec3::Y).is_none() || self.get_block(cell).is_none() {
            f.speed = 0.0;
            return None;
        }
        let mut vel = DVec3::new(f.side.x, -f.speed, f.side.z);
        let context = crate::physics::CollisionContext {
            falling_block: true,
            ..crate::physics::CollisionContext::entity(feet.y, 0.0, false)
        };
        let delta = vel * dt;
        let start = feet;
        // v1.2 Track 4 (PLY-02c): `Entity.collide` meets the boxes of the
        // entities it collides with too (boats, living shulkers, still
        // happy ghasts).
        let hit =
            crate::physics::move_box_with(&*self, &mut feet, &mut vel, delta, FALLING_SHAPE, Some(context), solids);
        // v1.2 Track 4 (PLY-02c): `applyEffectsFromBlocks` after the move:
        // honey's side slows its fall (`HoneyBlock.entityInside`; a falling
        // block plays no slide effects).
        if let Some(slide) = crate::physics::honey_slide(&*self, feet, FALLING_SHAPE, hit.on_ground, vel / 20.0) {
            vel = slide * 20.0;
            f.from_y = feet.y;
        }
        f.pos = feet - half;
        f.speed = -vel.y;
        f.side = DVec3::new(vel.x, 0.0, vel.z) * 0.98f64.powf(dt * 20.0);
        if f.side.length_squared() < 1.0e-10 {
            f.side = DVec3::ZERO;
        }
        let mut cell = feet.floor().as_ivec3();
        let mut here = self.get_block(cell);
        // `FallingBlockEntity.tick`: concrete powder moving over a block a
        // tick clips its move (`ClipContext.Fluid.SOURCE_ONLY`: a water
        // source or bubble column; a waterlogged block's own shape stops it
        // first) and lands in the first it crossed (v1.2 integration,
        // review S3 and S8).
        if f.block.concrete_powder_color().is_some() && (vel / 20.0).length_squared() > 1.0 {
            let steps = ((feet - start).length() * 8.0).ceil().max(1.0) as u32;
            if let Some((c, b)) =
                (1..=steps).map(|i| start.lerp(feet, f64::from(i) / f64::from(steps)).floor().as_ivec3()).find_map(
                    |c| self.get_block(c).filter(|&b| b == Block::WATER || super::bubble::is_column(b)).map(|b| (c, b)),
                )
            {
                (cell, here) = (c, Some(b));
            }
        }
        if here == Some(super::frog_blocks::FROGSPAWN) {
            self.edit(cell, Block::AIR, false);
        }
        let wet = f.block.concrete_powder_color().is_some() && here.is_some_and(Block::is_water);
        if !hit.on_ground && !wet {
            return None;
        }
        if !wet && self.block_or_void(cell - IVec3::Y).is_some_and(can_fall_into) {
            // `spawnAtLocation(block)`: the block's own item, with
            // `entity_drops` (v1.0 R2).
            self.drop_fallen(cell, f.block);
            return Some(None);
        }
        Some(Some(cell))
    }

    pub fn falling_blocks(&self) -> &[FallingBlock] {
        &self.falling
    }

    /// v1.0 second gap round R8b: every falling block's portal step
    /// (`FallingBlockEntity.tick` calls `handlePortal`): `step` marks it
    /// or counts its cooldown down, and those that go leave the world.
    pub fn falling_portal_departures(
        &mut self,
        mut step: impl FnMut(&World, (DVec3, DVec3), &mut u16) -> Option<(super::portal::PortalKind, IVec3)>,
    ) -> Vec<(super::portal::PortalKind, IVec3, FallingBlock)> {
        if self.falling.is_empty() {
            return Vec::new();
        }
        let mut falling = std::mem::take(&mut self.falling);
        let mut out = Vec::new();
        falling.retain_mut(|f| match step(self, f.aabb(), &mut f.portal_cooldown) {
            Some((kind, cell)) => {
                out.push((kind, cell, *f));
                false
            }
            None => true,
        });
        self.falling = falling;
        out
    }

    /// v1.0 second gap round R8c: the rest of the tick of a falling block
    /// that just crossed to or from the End (`FallingBlockEntity.teleport`
    /// sets `forceTickAfterTeleportToDuplicate`, so the departed entity
    /// finishes `tick` in the old level): on the ground it lands where it
    /// is, which in a portal it can't (`canBeReplaced` fails), so it drops
    /// as an item with `entity_drops`, while its copy goes on. In the air
    /// nothing more happens (its 600-tick limit isn't modelled).
    pub fn finish_departed_falling(&mut self, f: &FallingBlock) {
        if !f.resting {
            return;
        }
        let p = (f.pos + DVec3::new(0.5, 0.0, 0.5)).floor().as_ivec3();
        match self.get_block(p) {
            Some(here) if can_fall_into(here) && !self.block_or_void(p - IVec3::Y).is_some_and(can_fall_into) => {
                self.edit(p, self.solidify_powder(p, f.block), true);
                self.settle(p);
            }
            Some(_) => self.drop_fallen(p, f.block),
            None => {}
        }
    }

    /// v1.0 second gap round R8b: a falling block arrives through a portal
    /// with its feet at `feet` and motion `vel` (blocks a second; see
    /// [`FallingBlock::motion`]), on its cooldown. Its fall so far goes
    /// with it.
    pub fn arrive_falling(&mut self, mut f: FallingBlock, feet: DVec3, vel: DVec3, cooldown: u16) {
        let pos = feet - DVec3::new(0.5, 0.0, 0.5);
        f.from_y += pos.y - f.pos.y;
        (f.pos, f.previous_pos) = (pos, pos);
        f.speed = (-vel.y).clamp(0.0, TERMINAL_SPEED);
        f.side = DVec3::new(vel.x, 0.0, vel.z);
        f.portal_cooldown = cooldown;
        f.resting = false;
        let chunk = self.entity_chunk(f.pos);
        if self.chunk_loaded(chunk) {
            self.falling.push(f);
        } else {
            self.stored_falling.entry(chunk).or_default().push(f);
        }
    }
}

#[cfg(test)]
mod piston_tests {
    //! v1.0 final F7: moving blocks push falling blocks
    //! (`FallingBlockEntity` is `PushReaction.PUSH_PULL`).
    use super::*;
    use crate::world::{chunk::ChunkData, redstone_blocks as r, terrain::Generator};
    use std::sync::Arc;

    const O: IVec3 = IVec3::new(8, 140, 8);

    /// v1.0 round 2 R1: a save keeps a pushed block's sideways speed and
    /// where its fall began (`falling_motion`); `falling` keeps its format.
    #[test]
    fn a_saved_falling_block_keeps_its_sideways_speed_and_fall() {
        let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        let mut f = FallingBlock::new(Block::SAND, O.as_dvec3(), 3.0);
        f.side = DVec3::new(2.5, 0.0, -1.0);
        f.from_y = O.y as f64 + 6.0;
        w.falling.push(FallingBlock::new(Block::GRAVEL, O.as_dvec3() + DVec3::X, 0.0));
        w.falling.push(f);
        let (blocks, motion) = (w.falling_to_string(), w.falling_motion_to_string());
        assert_eq!(blocks.split('|').count(), 3, "v1 and two plain entries");
        assert!(!blocks.contains(&format!("{}", O.y + 6)), "the old key's format is unchanged");
        let mut loaded = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        loaded.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        loaded.load_falling_with_motion(&blocks, &motion);
        let sand = loaded.falling.iter().find(|b| b.block == Block::SAND).unwrap();
        assert_eq!((sand.side, sand.from_y, sand.speed), (f.side, f.from_y, 3.0));
        let gravel = loaded.falling.iter().find(|b| b.block == Block::GRAVEL).unwrap();
        assert_eq!((gravel.side, gravel.from_y), (DVec3::ZERO, gravel.pos.y));
        // Without the key (an older save), they fall from where they are.
        loaded.load_falling(&blocks);
        assert!(loaded.falling.iter().all(|b| b.side == DVec3::ZERO && b.from_y == b.pos.y));
    }

    #[test]
    fn a_falling_block_in_front_of_a_pushed_stone_moves_with_it_and_lands_in_its_new_column() {
        let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        for c in [IVec3::new(0, 4, 0), IVec3::new(0, 3, 0)] {
            w.insert_chunk(c, Arc::new(ChunkData::Uniform(Block::AIR)), false);
        }
        assert!(w.set_block(O, r::piston(2, false, false)));
        assert!(w.set_block(O + IVec3::X, Block::STONE));
        // Sand in the stone's destination cell, hanging there mid-fall.
        w.falling.push(FallingBlock::new(Block::SAND, (O + IVec3::X * 2).as_dvec3(), 0.0));
        assert!(w.set_block(O - IVec3::Z, r::REDSTONE_BLOCK));
        for _ in 0..3 {
            w.tick_redstone();
        }
        // 0.98 wide from x + 2.01: two pushes of 0.5 put it 0.01 past the
        // stone's face, back on the grid one cell east.
        let f = w.falling[0];
        assert!((f.pos.x - (O.x as f64 + 3.0)).abs() < 1e-9, "{:?}", f.pos);
        assert_eq!(f.pos.y, O.y as f64);
        assert!(w.set_block(O + IVec3::X * 3 - IVec3::Y * 2, Block::STONE));
        for _ in 0..40 {
            w.tick_falling(0.05);
        }
        assert_eq!(w.get_block(O + IVec3::X * 3 - IVec3::Y), Some(Block::SAND));
    }

    /// v1.0 final F9: a slime block's sideways push leaves the sand moving
    /// at a block a tick (`deltaMovement`, 0.98 drag a tick); off the grid
    /// it collides as its 0.98 box does, so it stops against a pillar,
    /// falls down its face and lands in the column under its centre.
    #[test]
    fn sand_a_slime_block_launches_sideways_flies_on_and_lands_against_a_pillar() {
        let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        for c in [IVec3::new(0, 4, 0), IVec3::new(1, 4, 0)] {
            w.insert_chunk(c, Arc::new(ChunkData::Uniform(Block::AIR)), false);
        }
        assert!(w.set_block(O, r::piston(2, false, false)));
        assert!(w.set_block(O + IVec3::X, crate::world::stone_blocks::SLIME_BLOCK));
        w.falling.push(FallingBlock::new(Block::SAND, (O + IVec3::X * 2).as_dvec3(), 0.0));
        let floor = O.y - 3;
        for x in O.x..O.x + 12 {
            assert!(w.set_block(IVec3::new(x, floor, O.z), Block::STONE));
        }
        for y in floor..O.y + 2 {
            assert!(w.set_block(IVec3::new(O.x + 6, y, O.z), Block::STONE));
        }
        assert!(w.set_block(O - IVec3::Z, r::REDSTONE_BLOCK));
        for _ in 0..3 {
            w.tick_redstone();
        }
        let f = w.falling[0];
        assert!((f.side.x - 20.0).abs() < 1e-9, "launched east: {:?}", f.side);
        for _ in 0..60 {
            w.tick_falling(0.05);
        }
        assert!(w.falling.is_empty(), "landed");
        assert_eq!(w.get_block(IVec3::new(O.x + 5, floor + 1, O.z)), Some(Block::SAND));
    }
}

#[cfg(test)]
mod portal_tests {
    //! v1.0 second gap round R8b: falling blocks through portals
    //! (`FallingBlockEntity.tick`'s `handlePortal`).
    use super::*;
    use crate::world::portal::PortalKind;
    use crate::world::{chunk::ChunkData, terrain::Generator};
    use std::sync::Arc;

    #[test]
    fn a_falling_block_leaves_through_a_portal_and_arrives_with_its_fall_and_cooldown() {
        let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        let cell = IVec3::new(8, 140, 8);
        w.set_block(cell, Block::NETHER_PORTAL);
        let mut f = FallingBlock::new(Block::SAND, cell.as_dvec3() + DVec3::Y * 0.3, 12.0);
        f.from_y = cell.y as f64 + 10.0;
        w.falling.push(f);
        let gone = w.falling_portal_departures(|world, aabb, cooldown| {
            crate::entity::portal_travel::step(world, aabb, true, cooldown, &mut |_| true)
        });
        assert_eq!(gone.len(), 1);
        assert!(w.falling.is_empty());
        let (kind, entry, f) = gone[0];
        assert_eq!((kind, entry), (PortalKind::Nether, cell));
        assert_eq!(f.motion(), DVec3::new(0.0, -12.0, 0.0));
        // Its batch entries read back as the same block.
        let (text, motion) = f.entry();
        let back = FallingBlock::parse(&text, &motion).expect("its entry");
        assert_eq!((back.block, back.pos, back.from_y), (f.block, f.pos, f.from_y));
        let feet = DVec3::new(8.5, 150.0, 8.5);
        w.arrive_falling(back, feet, f.motion(), 300);
        let a = w.falling[0];
        assert_eq!((a.pos, a.portal_cooldown), (DVec3::new(8.0, 150.0, 8.0), 300));
        assert!((a.from_y - (150.0 + 9.7)).abs() < 1e-9, "its fall so far goes with it: {}", a.from_y);
        assert_eq!(a.speed, 12.0);
        // The cooldown is saved (`PortalCooldown`) and read back.
        let (text, motion) = (w.falling_to_string(), w.falling_motion_to_string());
        let mut again = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        again.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        again.load_falling_with_motion(&text, &motion);
        assert_eq!(again.falling[0].portal_cooldown, 300);
        // On cooldown, it stays.
        let gone = again.falling_portal_departures(|world, aabb, cooldown| {
            crate::entity::portal_travel::step(world, aabb, true, cooldown, &mut |_| true)
        });
        assert!(gone.is_empty());
    }
    /// R8c: a falling block falls into an End portal (no collision), rests
    /// there a tick, leaves through it, and the departed block finishes its
    /// tick in the old level: on the ground in a portal it can't replace,
    /// so it drops as an item while its copy travels (Java's End duplicate,
    /// `forceTickAfterTeleportToDuplicate`). Arriving on its cooldown, one
    /// landing in a portal drops instead of waiting.
    #[test]
    fn a_falling_block_crossing_to_the_end_leaves_its_item_behind() {
        let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        let cell = IVec3::new(8, 140, 8);
        w.set_block(cell - IVec3::Y, Block::BEDROCK);
        w.set_block(cell, Block::END_PORTAL);
        w.falling.push(FallingBlock::new(Block::SAND, (cell + IVec3::Y * 2).as_dvec3(), 12.0));
        // The game's portal step follows each tick's fall.
        for _ in 0..10 {
            w.tick_falling(0.05);
            if w.falling.first().is_some_and(|f| f.resting) {
                break;
            }
        }
        assert_eq!(w.falling.len(), 1, "it rests in the portal");
        assert!(w.falling[0].resting);
        assert_eq!(w.falling[0].pos.y, cell.y as f64);
        assert_eq!(w.get_block(cell), Some(Block::END_PORTAL), "the portal stays");
        let gone = w.falling_portal_departures(|world, aabb, cooldown| {
            crate::entity::portal_travel::step(world, aabb, true, cooldown, &mut |_| true)
        });
        assert_eq!(gone.len(), 1);
        let (kind, _, f) = gone[0];
        assert_eq!(kind, PortalKind::End);
        w.drops.clear();
        w.finish_departed_falling(&f);
        assert!(w.drops.iter().any(|(_, s)| s.item == crate::item::Item::from(Block::SAND)), "the item stays behind");
        assert_eq!(w.get_block(cell), Some(Block::END_PORTAL));
        // Without `entity_drops` nothing stays.
        w.drops.clear();
        w.rules.entity_drops = false;
        w.finish_departed_falling(&f);
        assert!(w.drops.is_empty());
        w.rules.entity_drops = true;
        // In the air, the departed block leaves nothing.
        let mut airborne = f;
        airborne.resting = false;
        w.finish_departed_falling(&airborne);
        assert!(w.drops.is_empty());
        // Arriving on its cooldown, one that lands in the portal drops.
        let mut back = FallingBlock::new(Block::SAND, (cell + IVec3::Y).as_dvec3(), 4.0);
        back.portal_cooldown = 300;
        w.falling.push(back);
        for _ in 0..10 {
            w.tick_falling(0.05);
        }
        assert!(w.falling.is_empty());
        assert_eq!(w.get_block(cell), Some(Block::END_PORTAL));
        assert!(w.drops.iter().any(|(_, s)| s.item == crate::item::Item::from(Block::SAND)));
    }
}
