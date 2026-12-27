//! Shared AABB-vs-voxel physics used by the player and mobs.
//!
//! Boxes are described by their feet position (bottom centre) plus a
//! [`Shape`]. Movement is resolved one axis at a time against solid blocks;
//! unloaded chunks count as solid, so nothing falls through land that isn't
//! there yet. Under the world's bottom there is only air to fall through
//! ([`below_world`]).

use glam::{DVec3, IVec3};

use crate::world::World;
use crate::world::block::{Block, Facing, RenderKind, Shaped};
use crate::world::shape;

/// Anything that can answer block queries (the world, or a test grid).
pub trait BlockSource {
    /// Block at a position; `None` if it isn't loaded. Air (Java's
    /// `void_air`) below and above the world, loaded or not.
    fn block(&self, p: IVec3) -> Option<Block>;

    /// The neighbour at `p` for `block`'s collision and selection boxes.
    /// A world can supply a stationary support face during a piston move.
    fn shape_neighbour(&self, _block: Block, p: IVec3) -> Block {
        self.block(p).unwrap_or(Block::AIR)
    }

    /// `Level.getMinY`: the lowest block y of this world.
    fn min_y(&self) -> i32 {
        crate::world::chunk::WORLD_MIN_Y
    }

    /// Java `MovingPistonBlock.getCollisionShape`: the collision boxes of
    /// piston-moved blocks that may reach into `min..max`, with the cell
    /// each belongs to. They follow their progress, so a box can lie
    /// partly in a neighbouring cell. Only worlds have moving blocks.
    /// v1.1 Track 5: also each shulker box whose lid is up
    /// (`ShulkerBoxBlock.getShape`), as its own cell's box.
    fn moving_boxes(&self, _min: DVec3, _max: DVec3, _f: &mut dyn FnMut(IVec3, DVec3, DVec3)) {}

    /// v1.0 gap Track 2c: the dimension's `FAST_LAVA` environment
    /// attribute (the Nether), which scales lava currents (`Entity`'s
    /// `LAVA_FAST_FLOW_SCALE` 0.007 against 0.0023). Only worlds know it.
    fn fast_lava(&self) -> bool {
        false
    }

    /// v1.3 Track 1: the Overworld/surface biome at `p`, when this source
    /// carries one (used by `Rabbit.finalizeSpawn` / `getBreedOffspring`).
    fn block_biome(&self, _p: IVec3) -> Option<crate::world::terrain::Biome> {
        None
    }

    /// v1.14 Track 0: `Level.getSeaLevel`. Only worlds know the dimension's.
    fn sea_level(&self) -> i32 {
        crate::world::terrain::SEA_LEVEL
    }

    /// v1.7 Track 5: the world border's collision boxes near `min..max`,
    /// the box an entity moves within, when the entity (taken at the box's
    /// centre) is inside and close to the border
    /// (`Entity.collectCollidersIgnoringWorldBorder`'s
    /// `isInsideCloseToBorder`). Only worlds have a border.
    fn border_boxes(&self, _min: DVec3, _max: DVec3, _f: &mut dyn FnMut(DVec3, DVec3)) {}

    /// `WorldBorder.isWithinBounds(AABB)` for stand-up positions and target
    /// selectors. A dismount can start outside the movement collision walls.
    fn within_world_border(&self, min: DVec3, max: DVec3) -> bool {
        crate::world::portal::BORDER.contains_box(min, max)
    }
}

impl BlockSource for World {
    #[inline]
    fn block(&self, p: IVec3) -> Option<Block> {
        self.block_or_void(p)
    }

    #[inline]
    fn shape_neighbour(&self, block: Block, p: IVec3) -> Block {
        match block.shaped() {
            Some(Shaped::Wall | Shaped::Fence | Shaped::Pane) => self.block_with_piston_base(p),
            _ => self.block_or_void(p),
        }
        .unwrap_or(Block::AIR)
    }

    #[inline]
    fn min_y(&self) -> i32 {
        World::min_y(self)
    }

    fn moving_boxes(&self, min: DVec3, max: DVec3, f: &mut dyn FnMut(IVec3, DVec3, DVec3)) {
        self.piston_collision_boxes(min, max, None, f);
        self.shulker_lid_boxes(min, max, f);
    }

    fn fast_lava(&self) -> bool {
        self.generator.dimension.fast_lava()
    }

    fn block_biome(&self, p: IVec3) -> Option<crate::world::terrain::Biome> {
        Some(self.biome_at(p))
    }

    fn sea_level(&self) -> i32 {
        self.generator.sea_level()
    }

    fn border_boxes(&self, min: DVec3, max: DVec3, f: &mut dyn FnMut(DVec3, DVec3)) {
        let c = (min + max) * 0.5;
        if self.border.close_inside(c.x, c.z, min, max) {
            self.border.collision_boxes(min, max, f);
        }
    }

    fn within_world_border(&self, min: DVec3, max: DVec3) -> bool {
        self.border.contains_box(min, max)
    }
}

/// A block alone in an empty world, for its standalone collision shape.
struct Lone(Block);

impl BlockSource for Lone {
    fn block(&self, p: IVec3) -> Option<Block> {
        Some(if p == IVec3::ZERO { self.0 } else { Block::AIR })
    }
}

/// The collision boxes of `b` on its own, relative to its cell (a moving
/// piston's moved state carries no neighbour connections).
pub fn block_collision_boxes(b: Block, f: impl FnMut(DVec3, DVec3)) {
    cell_boxes(&Lone(b), IVec3::ZERO, f);
}

/// Whether anything collides with `b` on its own, Java's
/// `!getCollisionShape(..).isEmpty()`: a layer of snow has a box without a
/// height, which `Shapes.create` makes an empty shape.
pub fn has_collision(b: Block) -> bool {
    let mut solid = false;
    block_collision_boxes(b, |lo, hi| solid |= hi.cmpgt(lo).all());
    solid
}

/// Moving-block boxes whose cell lies outside the scanned cells `lo..=hi`
/// (those inside came from the cell scan) and that overlap `min..max`.
fn moving_outside<W: BlockSource + ?Sized>(
    world: &W,
    min: DVec3,
    max: DVec3,
    lo: IVec3,
    hi: IVec3,
    f: &mut dyn FnMut(IVec3, DVec3, DVec3),
) {
    world.moving_boxes(min, max, &mut |cell, bmin, bmax| {
        let scanned = cell.cmpge(lo).all() && cell.cmple(hi).all();
        if !scanned && bmin.cmplt(max).all() && bmax.cmpgt(min).all() {
            f(cell, bmin, bmax);
        }
    });
}

/// `Entity.checkBelowWorld`: more than 64 blocks under the world's bottom,
/// where living things are hurt every tick (`onBelowWorld`) and everything
/// else is gone.
#[inline]
pub fn below_world<W: BlockSource + ?Sized>(world: &W, pos: DVec3) -> bool {
    pos.y < f64::from(world.min_y() - VOID_DEPTH)
}

/// How far under the world's bottom the void starts to kill.
pub const VOID_DEPTH: i32 = 64;

/// Axis-aligned box size: half width on X/Z, full height on Y.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub half_width: f64,
    pub height: f64,
}

impl Shape {
    pub const fn new(half_width: f64, height: f64) -> Self {
        Self { half_width, height }
    }

    /// (min, max) corners of the box standing at `pos`.
    pub fn aabb(self, pos: DVec3) -> (DVec3, DVec3) {
        (
            pos - DVec3::new(self.half_width, 0.0, self.half_width),
            pos + DVec3::new(self.half_width, self.height, self.half_width),
        )
    }
}

/// Separation left between a moving box and the face it collided with.
pub(crate) const EPS: f64 = 1e-5;

/// Which axes were blocked by a [`move_box`] call.
#[derive(Clone, Copy, Default, Debug)]
pub struct Collision {
    /// Landed on (or is resting on) something while moving down.
    pub on_ground: bool,
    /// Blocked moving along X or Z.
    pub horizontal: bool,
    /// Bumped a ceiling.
    pub ceiling: bool,
}

/// Calls `f` with the (min, max) of every solid box in cell `p`: the whole
/// cell for unloaded chunks, a lowered box for low blocks (beds, slabs) and
/// a few smaller ones for shaped blocks (stairs, fences, doors).
pub(crate) fn cell_boxes<W: BlockSource + ?Sized>(world: &W, p: IVec3, f: impl FnMut(DVec3, DVec3)) {
    cell_boxes_context(world, p, None, f);
}

/// Minimal Java `EntityCollisionContext` (`CollisionContext.of(entity)`),
/// which Java 26.3's `Entity.collide` builds for every entity, mobs and
/// items included. `descending` is the sneak key (`isShiftKeyDown`, only
/// ever set for players), not negative velocity. Above checks use the
/// entity's original feet position, even when querying a swept/step-up box.
/// `None` stands for Java's `CollisionContext.empty()`, for queries no
/// entity makes.
#[derive(Clone, Copy, Debug)]
pub struct CollisionContext {
    pub feet_y: f64,
    pub descending: bool,
    pub fall_distance: f64,
    /// `PowderSnowBlock.canEntityWalkOnPowderSnow`: leather boots in the
    /// feet slot, or the `powder_snow_walkable_mobs` tag (rabbits,
    /// endermites, silverfish and foxes).
    pub leather_boots: bool,
    /// A `FallingBlockEntity`, which powder snow always holds up.
    pub falling_block: bool,
}
impl CollisionContext {
    /// v1.0 final F7: the context of a mob, item or other non-player entity
    /// standing with its feet at `feet_y` (`isDescending` is false).
    pub const fn entity(feet_y: f64, fall_distance: f64, walks_on_powder_snow: bool) -> Self {
        CollisionContext {
            feet_y,
            descending: false,
            fall_distance,
            leather_boots: walks_on_powder_snow,
            falling_block: false,
        }
    }
    fn above(self, p: IVec3, top: f64) -> bool {
        self.feet_y > p.y as f64 + top - f64::from(1.0e-5_f32)
    }
}
/// [`cell_boxes_context`]'s per-state collision class (2026-11-30
/// performance work): `CELL_EMPTY` for states with no collision and
/// `CELL_BLOCK` for a plain box (`Block::height` tall), both meeting none
/// of the special shapes below; `CELL_GENERAL` for every state one of them
/// may take (extended pistons, scaffolding, powder snow, bamboo,
/// speleothems, pitcher plants, moving blocks, honey and shaped blocks).
const CELL_GENERAL: u8 = 0;
const CELL_EMPTY: u8 = 1;
const CELL_BLOCK: u8 = 2;
/// v1.14 Track 3: a cactus, whose box (`CactusBlock.SHAPE_COLLISION`, a
/// column 14 wide and 15 high, as a honey block's) leaves room to touch it
/// in its own cell.
const CELL_INSET: u8 = 3;

/// A cactus of any age. (`world::hazards` has the quick answer, and asks
/// here for its shapes.)
fn is_cactus(b: Block) -> bool {
    crate::commands::blocks::state_java_id(b) == Some("cactus")
}

fn cell_classes() -> &'static [u8] {
    static CLASSES: std::sync::OnceLock<Box<[u8]>> = std::sync::OnceLock::new();
    CLASSES.get_or_init(|| {
        use crate::world::redstone_blocks as r;
        crate::mods::content::seal();
        (0..crate::world::block::STATE_CAPACITY)
            .map(|id| {
                let b = Block(id as u16);
                let special = matches!(r::component(b), Some(r::Component::Piston { extended: true, .. }))
                    || crate::world::scaffolding::properties(b).is_some()
                    || b == crate::world::scaffolding::POWDER_SNOW
                    || crate::world::overworld_blocks::bamboo_stalk(b.canonical()).is_some()
                    || crate::world::speleothem::of(b).is_some()
                    || crate::world::sniffer_plants::pitcher_state(b).is_some()
                    || b == r::MOVING
                    || b == Block::HONEY_BLOCK
                    || b.kind() == RenderKind::Shaped;
                if is_cactus(b) {
                    CELL_INSET
                } else if special {
                    CELL_GENERAL
                } else if b.is_solid() && crate::world::petals::state(b).is_none() {
                    CELL_BLOCK
                } else {
                    CELL_EMPTY
                }
            })
            .collect()
    })
}

pub(crate) fn cell_boxes_context<W: BlockSource + ?Sized>(
    world: &W,
    p: IVec3,
    context: Option<CollisionContext>,
    mut f: impl FnMut(DVec3, DVec3),
) {
    let lo = p.as_dvec3();
    let b = world.block(p);
    // Air and plain blocks skip the special shapes' tests.
    if let Some(block) = b {
        match cell_classes()[usize::from(block.0)] {
            CELL_EMPTY => return,
            CELL_BLOCK => return f(lo, lo + DVec3::new(1.0, block.height(), 1.0)),
            CELL_INSET => return f(lo + DVec3::new(1.0, 0.0, 1.0) / 16.0, lo + DVec3::splat(15.0 / 16.0)),
            _ => {}
        }
    }
    cell_boxes_general(world, p, b, context, f);
}

/// [`cell_boxes_context`] for any state, `b` being the block at `p`.
fn cell_boxes_general<W: BlockSource + ?Sized>(
    world: &W,
    p: IVec3,
    b: Option<Block>,
    context: Option<CollisionContext>,
    mut f: impl FnMut(DVec3, DVec3),
) {
    use crate::world::scaffolding as sc;
    let lo = p.as_dvec3();
    // R15d (AUT-02): `PistonHeadBlock`'s long arm reaches 4 pixels into the
    // extended base's cell (`SHAPES`). Java's `BlockCollisions` meets it
    // through the head's large collision shape; here the base's cell
    // carries it, so the scan that finds the gap finds the arm.
    {
        use crate::world::redstone_blocks::{self as r, Component};
        if let Some(Component::Piston { facing, extended: true, .. }) = b.and_then(r::component) {
            let head = p + r::direction(facing);
            if matches!(world.block(head).and_then(r::component), Some(Component::PistonHead { facing: h, .. }) if h == facing)
            {
                let (a, c) = crate::world::piston::head_arm_outside(facing);
                f(head.as_dvec3() + a, head.as_dvec3() + c);
            }
        }
    }
    if let Some(b) = b {
        if let Some((distance, bottom, _)) = sc::properties(b) {
            let stable = context.is_none_or(|c| c.above(p, 1.0) && !c.descending);
            if stable {
                for bx in sc::STABLE {
                    f(
                        lo + DVec3::from_array(bx.min.map(|n| n as f64 / 16.0)),
                        lo + DVec3::from_array(bx.max.map(|n| n as f64 / 16.0)),
                    );
                }
            } else if distance != 0 && bottom && context.is_none_or(|c| c.above(p, 0.0)) {
                f(lo, lo + DVec3::new(1.0, 0.125, 1.0));
            }
            return;
        }
        if b == sc::POWDER_SNOW {
            if let Some(c) = context {
                let height = if c.fall_distance > 2.5 {
                    Some(f64::from(0.9_f32))
                } else if c.falling_block || c.leather_boots && c.above(p, 1.0) && !c.descending {
                    Some(1.0)
                } else {
                    None
                };
                if let Some(height) = height {
                    f(lo, lo + DVec3::new(1.0, height, 1.0));
                }
            }
            return;
        }
    }
    // v1.0 gap track 6c: bamboo collides as Java's `SHAPE_COLLISION`, a
    // 3-wide column, moved by the stalk's offset (`world::offset`).
    if let Some(b) = b.filter(|&b| crate::world::overworld_blocks::bamboo_stalk(b.canonical()).is_some()) {
        let o = crate::world::offset::offset(b, p.x, p.z);
        let (a, c) = (6.5 / 16., 9.5 / 16.);
        f(lo + o + DVec3::new(a, 0., a), lo + o + DVec3::new(c, 1., c));
        return;
    }
    // v1.0 gap Track 1: pointed dripstone and sulfur spikes collide as
    // Java's `SpeleothemBlock` columns, so things stand and land on them
    // (v1.0 gap track 6c: moved by their offset).
    if let Some((s, b)) = b.and_then(|b| crate::world::speleothem::of(b).map(|s| (s, b))) {
        let (width, bottom, top) = crate::world::speleothem::column(s);
        let side = f64::from(8 - width / 2) / 16.;
        let o = crate::world::offset::offset(b, p.x, p.z);
        f(
            lo + o + DVec3::new(side, f64::from(bottom) / 16., side),
            lo + o + DVec3::new(1. - side, f64::from(top) / 16., 1. - side),
        );
        return;
    }
    if let Some((age, false)) = b.and_then(crate::world::sniffer_plants::pitcher_state) {
        let (width, height) = if age == 0 { (6., 3.) } else { (10., 5.) };
        f(
            lo + DVec3::new((8. - width / 2.) / 16., -1. / 16., (8. - width / 2.) / 16.),
            lo + DVec3::new((8. + width / 2.) / 16., height / 16., (8. + width / 2.) / 16.),
        );
        return;
    }
    // v1.1 Track 5: a shulker box's shape grows with its lid; a shut box is
    // a full cube.
    if let Some(b) = b.filter(|b| crate::world::shulker_box::owns(b.0)) {
        let mut open = false;
        world.moving_boxes(lo, lo + DVec3::ONE, &mut |cell, bmin, bmax| {
            if cell == p && world.block(cell) == Some(b) {
                open = true;
                f(bmin, bmax);
            }
        });
        if !open {
            f(lo, lo + DVec3::ONE);
        }
        return;
    }
    match b {
        None => f(lo, lo + DVec3::ONE),
        Some(crate::world::redstone_blocks::MOVING) => {
            world.moving_boxes(lo, lo + DVec3::ONE, &mut |cell, bmin, bmax| {
                if cell == p {
                    f(bmin, bmax);
                }
            });
        }
        // v1.14 Track 1: petals and leaf litter are `noCollision`.
        Some(b) if !b.is_solid() || crate::world::petals::state(b).is_some() => {}
        Some(Block::HONEY_BLOCK) => f(lo + DVec3::new(1.0, 0.0, 1.0) / 16.0, lo + DVec3::splat(15.0 / 16.0)),
        Some(b) if b.kind() == RenderKind::Shaped => {
            let neighbour = |side: Facing| world.shape_neighbour(b, p + side.offset());
            let below = world.block(p - IVec3::Y).unwrap_or(Block::AIR);
            let above = shape::Above::read(b, |d| world.shape_neighbour(b, p + d));
            for bx in shape::collision_with(b, neighbour, below, above).as_slice() {
                let v = |c: [u8; 3]| DVec3::new(c[0] as f64, c[1] as f64, c[2] as f64) / 16.0;
                f(lo + v(bx.min), lo + v(bx.max));
            }
        }
        Some(b) if is_cactus(b) => f(lo + DVec3::new(1.0, 0.0, 1.0) / 16.0, lo + DVec3::splat(15.0 / 16.0)),
        Some(b) => f(lo, lo + DVec3::new(1.0, b.height(), 1.0)),
    }
}

/// Height of the highest collision box in cell `p`, relative to the cell's floor
/// (`None` when the cell has no collision; unloaded cells count as full blocks).
pub fn collision_top<W: BlockSource + ?Sized>(world: &W, p: IVec3) -> Option<f64> {
    let mut top: Option<f64> = None;
    cell_boxes(world, p, |_, max| top = Some(top.map_or(max.y, |t| t.max(max.y))));
    top.map(|t| t - p.y as f64)
}

/// Calls `f` with every solid box that could touch the box (min, max):
/// those in the cells it covers, and in the row below (fences reach up
/// into the next cell).
fn boxes_near<W: BlockSource + ?Sized>(world: &W, min: DVec3, max: DVec3, f: impl FnMut(DVec3, DVec3)) {
    boxes_near_context(world, min, max, None, f);
}
pub(crate) fn boxes_near_context<W: BlockSource + ?Sized>(
    world: &W,
    min: DVec3,
    max: DVec3,
    context: Option<CollisionContext>,
    mut f: impl FnMut(DVec3, DVec3),
) {
    let lo = (min + DVec3::splat(EPS)).floor().as_ivec3();
    let hi = (max - DVec3::splat(EPS)).floor().as_ivec3();
    for y in lo.y - 1..=hi.y {
        for z in lo.z..=hi.z {
            for x in lo.x..=hi.x {
                cell_boxes_context(world, IVec3::new(x, y, z), context, |bmin, bmax| {
                    if bmin.cmplt(max - DVec3::splat(EPS)).all() && bmax.cmpgt(min + DVec3::splat(EPS)).all() {
                        f(bmin, bmax);
                    }
                });
            }
        }
    }
    let (inner_min, inner_max) = (min + DVec3::splat(EPS), max - DVec3::splat(EPS));
    moving_outside(world, inner_min, inner_max, lo - IVec3::Y, hi, &mut |_, bmin, bmax| f(bmin, bmax));
}

/// Java's `BlockState.isCollisionShapeFullBlock`: the block at `p` has one
/// collision box filling its whole cell (unloaded cells count as full).
pub fn full_collision<W: BlockSource + ?Sized>(world: &W, p: IVec3) -> bool {
    let (lo, hi) = (p.as_dvec3(), p.as_dvec3() + DVec3::ONE);
    let mut full = false;
    cell_boxes(world, p, |min, max| {
        full |= min.abs_diff_eq(lo, 1e-9) && max.abs_diff_eq(hi, 1e-9);
    });
    full
}

/// [`full_collision`] of `b` on its own.
pub fn fills_cell(b: Block) -> bool {
    full_collision(&Lone(b), IVec3::ZERO)
}

/// Whether the box at `pos` overlaps any solid (or unloaded) block.
pub fn overlaps_solid<W: BlockSource + ?Sized>(world: &W, pos: DVec3, shape: Shape) -> bool {
    overlaps_solid_context(world, pos, shape, None)
}
/// [`overlaps_solid`] with an entity's collision context.
pub fn overlaps_solid_context<W: BlockSource + ?Sized>(
    world: &W,
    pos: DVec3,
    shape: Shape,
    context: Option<CollisionContext>,
) -> bool {
    let (min, max) = shape.aabb(pos);
    let mut hit = false;
    boxes_near_context(world, min, max, context, |_, _| hit = true);
    hit
}

/// Whether the box (min, max) overlaps any solid (or unloaded) block's
/// collision, as Java's `noCollision` checks for a box.
pub fn box_overlaps_solid<W: BlockSource + ?Sized>(world: &W, min: DVec3, max: DVec3) -> bool {
    let mut hit = false;
    boxes_near(world, min, max, |_, _| hit = true);
    hit
}

/// Whether the box at `pos` can sweep by `travel` without meeting a solid
/// box, ignoring blocks whose cell it already overlaps (Java's
/// `GhastMoveControl.canReach`). The sweep is sampled at half the box's
/// smallest extent (at most a block), so consecutive samples overlap.
pub fn sweep_clear<W: BlockSource + ?Sized>(world: &W, pos: DVec3, shape: Shape, travel: DVec3) -> bool {
    let (min0, max0) = shape.aabb(pos);
    let step = (shape.half_width.min(shape.height * 0.5)).clamp(0.05, 1.0);
    let steps = (travel.length() / step).ceil().max(1.0) as u32;
    for i in 1..=steps {
        let (min, max) = shape.aabb(pos + travel * (i as f64 / steps as f64));
        let mut blocked = false;
        boxes_near(world, min, max, |bmin, _| {
            let cell = bmin.floor();
            let touches = cell.cmplt(max0).all() && (cell + DVec3::ONE).cmpgt(min0).all();
            blocked |= !touches;
        });
        if blocked {
            return false;
        }
    }
    true
}

/// v1.1 Track 2: whether two boxes overlap with some volume
/// (`AABB.intersects`).
fn boxes_overlap((amin, amax): EntityBox, (bmin, bmax): EntityBox) -> bool {
    amin.cmplt(bmax).all() && amax.cmpgt(bmin).all()
}

/// Pushes the box at `pos` back against solid blocks along `axis`, and
/// against the entity boxes in `entities`
/// (`EntityGetter.getEntityCollisions`), leaving out any the box already
/// overlapped at `from`, its place before this axis' move: Java's
/// `Shapes.collide` only stops a box at shapes ahead of it.
#[allow(clippy::too_many_arguments)]
fn collide_entities<W: BlockSource + ?Sized>(
    world: &W,
    pos: DVec3,
    shape: Shape,
    axis: usize,
    dir: f64,
    context: Option<CollisionContext>,
    entities: &[EntityBox],
    from: EntityBox,
) -> Option<DVec3> {
    let (min, max) = shape.aabb(pos);
    let mut hit: Option<f64> = None;
    let mut meet = |bmin: DVec3, bmax: DVec3| {
        let edge = if dir > 0.0 { bmin[axis] } else { bmax[axis] };
        hit = Some(match hit {
            Some(h) if dir > 0.0 => h.min(edge),
            Some(h) => h.max(edge),
            None => edge,
        });
    };
    boxes_near_context(world, min, max, context, &mut meet);
    // The same tolerance as the blocks': a box flush with the mover (as a
    // collision leaves it) neither stops it nor counts as overlapped.
    let e = DVec3::splat(EPS);
    // v1.2 Track 4: the whole sweep along the axis, as `Shapes.collide`
    // meets a box anywhere ahead within the move, so a fast faller (an
    // item, TNT, a falling block) can't pass through a boat's thin box.
    let (inner, start) = ((min.min(from.0) + e, max.max(from.1) - e), (from.0 + e, from.1 - e));
    for &b in entities {
        if boxes_overlap(b, inner) && !boxes_overlap(b, start) {
            meet(b.0, b.1);
        }
    }
    // v1.7 Track 5: the world border, ahead of the mover as entities are.
    world.border_boxes(from.0.min(min), from.1.max(max), &mut |bmin, bmax| {
        if boxes_overlap((bmin, bmax), inner) && !boxes_overlap((bmin, bmax), start) {
            meet(bmin, bmax);
        }
    });
    let edge = hit?;
    let mut out = pos;
    out[axis] = match axis {
        1 if dir > 0.0 => edge - shape.height - EPS,
        1 => edge + EPS,
        _ if dir > 0.0 => edge - shape.half_width - EPS,
        _ => edge + shape.half_width + EPS,
    };
    Some(out)
}

/// Moves a box by `delta`, one axis at a time (Y first so landing takes
/// priority), zeroing the velocity on each blocked axis.
pub fn move_box<W: BlockSource + ?Sized>(
    world: &W,
    pos: &mut DVec3,
    vel: &mut DVec3,
    delta: DVec3,
    shape: Shape,
) -> Collision {
    move_box_context(world, pos, vel, delta, shape, None)
}

/// v1.0 round 2 R1: `Entity.makeStuckInBlock` from the blocks an entity's
/// box is inside (`checkInsideBlocks`, the box deflated by `1.0E-5`; the
/// last block found wins, as each `entityInside` overwrites the last):
/// cobwebs (`WebBlock`: 0.25, 0.05, 0.25), powder snow (`PowderSnowBlock`:
/// 0.9, 1.5, 0.9; a living entity only when its feet's cell is powder snow)
/// and, for living entities, sweet berry bushes (0.8, 0.75, 0.8). `feet` is
/// a living entity's feet cell, `None` for other entities. The mover scales
/// its next move by the result and stops (`Entity.move`).
pub fn stuck_multiplier<W: BlockSource + ?Sized>(
    world: &W,
    min: DVec3,
    max: DVec3,
    feet: Option<IVec3>,
) -> Option<DVec3> {
    let (lo, hi) = ((min + DVec3::splat(1.0e-5)).floor().as_ivec3(), (max - DVec3::splat(1.0e-5)).floor().as_ivec3());
    let snow = crate::world::scaffolding::POWDER_SNOW;
    let mut stuck = None;
    for y in lo.y..=hi.y {
        for z in lo.z..=hi.z {
            for x in lo.x..=hi.x {
                let Some(b) = world.block(IVec3::new(x, y, z)) else { continue };
                if b == Block::COBWEB {
                    stuck = Some(DVec3::new(0.25, 0.05_f32 as f64, 0.25));
                } else if b == snow && feet.is_none_or(|f| world.block(f) == Some(snow)) {
                    stuck = Some(DVec3::new(f64::from(0.9_f32), 1.5, f64::from(0.9_f32)));
                } else if feet.is_some() && crate::world::overworld_blocks::berry_age(b).is_some() {
                    stuck = Some(DVec3::new(0.8_f32 as f64, 0.75, 0.8_f32 as f64));
                }
            }
        }
    }
    stuck
}

/// v1.1 Track 2 (PLY-02c): `HoneyBlock.entityInside` for any entity: the
/// motion (blocks a tick) a honey block whose cell the box (deflated by
/// `1.0E-5`) is in leaves an entity at `pos` sliding down its side
/// (`isSlidingDown`: not on the ground, its feet no higher than the block's
/// 15/16 top, falling faster than one tick of gravity from rest, its centre
/// more than 7/16 plus half its width out from the block's), as
/// `doSlideMovement` sets it: a fall of 0.05 before the tick's drag, and its
/// sideways motion scaled down when it fell faster than 0.13. `None` when no
/// honey slides it; the caller then resets its fall (`resetFallDistance`).
/// The player has its own copy in `player::travel::honey`.
pub fn honey_slide<W: BlockSource + ?Sized>(
    world: &W,
    pos: DVec3,
    shape: Shape,
    on_ground: bool,
    motion: DVec3,
) -> Option<DVec3> {
    let old_y = motion.y / f64::from(0.98_f32) + 0.08;
    if on_ground || old_y >= -0.08 {
        return None;
    }
    let (min, max) = shape.aabb(pos);
    let e = DVec3::splat(1.0e-5);
    let (lo, hi) = ((min + e).floor().as_ivec3(), (max - e).floor().as_ivec3());
    let overlap = 0.4375 + f64::from((shape.half_width * 2.0) as f32 / 2.0);
    for y in lo.y..=hi.y {
        for z in lo.z..=hi.z {
            for x in lo.x..=hi.x {
                if world.block(IVec3::new(x, y, z)) != Some(Block::HONEY_BLOCK)
                    || pos.y > y as f64 + 0.9375 - 1.0e-7
                    || (x as f64 + 0.5 - pos.x).abs() + 1.0e-7 <= overlap
                        && (z as f64 + 0.5 - pos.z).abs() + 1.0e-7 <= overlap
                {
                    continue;
                }
                let scale = if old_y < -0.13 { -0.05 / old_y } else { 1.0 };
                return Some(DVec3::new(motion.x * scale, (-0.05 - 0.08) * f64::from(0.98_f32), motion.z * scale));
            }
        }
    }
    None
}

/// [`move_box`] with an entity's collision context (v1.0 final F7: Java's
/// `Entity.collide` passes `CollisionContext.of(entity)`, so scaffolding
/// and powder snow treat mobs and items as they treat players).
pub fn move_box_context<W: BlockSource + ?Sized>(
    world: &W,
    pos: &mut DVec3,
    vel: &mut DVec3,
    delta: DVec3,
    shape: Shape,
    context: Option<CollisionContext>,
) -> Collision {
    move_box_with(world, pos, vel, delta, shape, context, &[])
}

/// v1.1 Track 2 (MOB-02a): [`move_box_context`] that also stops at the
/// boxes of the entities the mover collides with (`Entity.collide`'s
/// `getEntityCollisions`; see `Entities::mob_solid_boxes`).
pub fn move_box_with<W: BlockSource + ?Sized>(
    world: &W,
    pos: &mut DVec3,
    vel: &mut DVec3,
    delta: DVec3,
    shape: Shape,
    context: Option<CollisionContext>,
    entities: &[EntityBox],
) -> Collision {
    let mut out = Collision::default();
    for axis in [1usize, 0, 2] {
        if delta[axis] == 0.0 {
            continue;
        }
        let mut next = *pos;
        next[axis] += delta[axis];
        let from = shape.aabb(*pos);
        if let Some(resolved) = collide_entities(world, next, shape, axis, delta[axis], context, entities, from) {
            match axis {
                1 if delta[axis] < 0.0 => out.on_ground = true,
                1 => out.ceiling = true,
                _ => out.horizontal = true,
            }
            *pos = resolved;
            vel[axis] = 0.0;
        } else {
            *pos = next;
        }
    }
    out
}

/// Like [`move_box`], but a box on the ground that walks into something at
/// most `step` tall (a slab, a stair) steps up onto it, like Minecraft's
/// 0.6-block step height. `context` is the entity's, taken at the start of
/// the move (Java's above checks read the entity's feet before it moves).
/// v1.1 Track 2 (MOB-02a): it steps up onto `entities` as onto a block
/// (`Entity.collide` gathers the step's candidates from the entity
/// colliders as well).
#[allow(clippy::too_many_arguments)]
pub fn move_box_stepping_with<W: BlockSource + ?Sized>(
    world: &W,
    pos: &mut DVec3,
    vel: &mut DVec3,
    delta: DVec3,
    shape: Shape,
    step: f64,
    context: Option<CollisionContext>,
    entities: &[EntityBox],
) -> Collision {
    let (start, start_vel) = (*pos, *vel);
    let out = move_box_with(world, pos, vel, delta, shape, context, entities);
    if !out.horizontal || delta.y > 0.0 {
        return out;
    }
    // Retry: rise, move across, then settle back down onto whatever is there.
    let (mut p, mut v) = (start, start_vel);
    move_box_with(world, &mut p, &mut v, DVec3::new(0.0, step, 0.0), shape, context, entities);
    let across = move_box_with(world, &mut p, &mut v, DVec3::new(delta.x, 0.0, delta.z), shape, context, entities);
    let fall = DVec3::new(0.0, start.y - p.y + delta.y.min(0.0), 0.0);
    let down = move_box_with(world, &mut p, &mut v, fall, shape, context, entities);
    let gained = |q: DVec3| (q.x - start.x).powi(2) + (q.z - start.z).powi(2);
    if !down.on_ground || p.y <= start.y + EPS || gained(p) <= gained(*pos) + 1e-9 {
        return out;
    }
    *pos = p;
    vel.x = v.x;
    vel.z = v.z;
    vel.y = 0.0;
    Collision { on_ground: true, horizontal: across.horizontal, ceiling: false }
}

/// An entity's collision box, `(min, max)` (Java's
/// `Shapes.create(entity.getBoundingBox())`).
pub type EntityBox = (DVec3, DVec3);

/// Java's collision tolerance (`Shapes.EPSILON`).
pub const JAVA_EPSILON: f64 = 1.0e-7;

/// One block collision box, tagged with its cell: Java's per-block
/// `VoxelShape` as returned by `level.getBlockCollisions`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Collider {
    pub min: DVec3,
    pub max: DVec3,
    pub cell: IVec3,
}

/// Java's `level.getBlockCollisions(entity, area)`: the collision boxes of
/// every block whose shape overlaps `min..max` (an unloaded cell counts as a
/// full block). Shapes are kept whole, so step-up sees every height of a
/// stair that only partly overlaps. The row below is searched for shapes
/// taller than a block (fences, walls).
pub fn colliders<W: BlockSource + ?Sized>(world: &W, min: DVec3, max: DVec3, out: &mut Vec<Collider>) {
    colliders_context(world, min, max, None, out);
}

/// Player-aware variant; legacy mob callers retain the empty context.
pub fn colliders_context<W: BlockSource + ?Sized>(
    world: &W,
    min: DVec3,
    max: DVec3,
    context: Option<CollisionContext>,
    out: &mut Vec<Collider>,
) {
    out.clear();
    let lo = (min - DVec3::splat(JAVA_EPSILON)).floor().as_ivec3();
    let hi = (max + DVec3::splat(JAVA_EPSILON)).floor().as_ivec3();
    for y in lo.y - 1..=hi.y {
        for z in lo.z..=hi.z {
            for x in lo.x..=hi.x {
                let cell = IVec3::new(x, y, z);
                let start = out.len();
                let mut overlaps = false;
                cell_boxes_context(world, cell, context, |bmin, bmax| {
                    overlaps |= bmin.cmplt(max).all() && bmax.cmpgt(min).all();
                    out.push(Collider { min: bmin, max: bmax, cell });
                });
                if !overlaps {
                    out.truncate(start);
                }
            }
        }
    }
    let scanned_lo = lo - IVec3::Y;
    moving_outside(world, min, max, scanned_lo, hi, &mut |cell, bmin, bmax| {
        out.push(Collider { min: bmin, max: bmax, cell })
    });
    // v1.7 Track 5: the world border, for an entity inside close to it,
    // each slab with a cell of its own far from any block's (and from the
    // player's own border colliders, `Player::extra_colliders`).
    let mut slab = 0;
    world.border_boxes(min, max, &mut |bmin, bmax| {
        out.push(Collider { min: bmin, max: bmax, cell: IVec3::new(i32::MAX, i32::MAX - 8 - slab, i32::MAX) });
        slab += 1;
    });
}

/// Java's `level.noCollision` for a box: no block shape overlaps it.
pub fn no_collision<W: BlockSource + ?Sized>(world: &W, min: DVec3, max: DVec3) -> bool {
    no_collision_context(world, min, max, None)
}
pub fn no_collision_context<W: BlockSource + ?Sized>(
    world: &W,
    min: DVec3,
    max: DVec3,
    context: Option<CollisionContext>,
) -> bool {
    let lo = (min - DVec3::splat(JAVA_EPSILON)).floor().as_ivec3();
    let hi = (max + DVec3::splat(JAVA_EPSILON)).floor().as_ivec3();
    let mut hit = false;
    for y in lo.y - 1..=hi.y {
        for z in lo.z..=hi.z {
            for x in lo.x..=hi.x {
                cell_boxes_context(world, IVec3::new(x, y, z), context, |bmin, bmax| {
                    hit |= bmin.cmplt(max).all() && bmax.cmpgt(min).all();
                });
                if hit {
                    return false;
                }
            }
        }
    }
    moving_outside(world, min, max, lo - IVec3::Y, hi, &mut |_, _, _| hit = true);
    !hit
}

/// Java's `Shapes.collide(axis, box, shapes, distance)`: how far the box
/// `min..max` can move along `axis` before meeting a collider ahead of it.
/// Colliders it already overlaps along the axis don't stop it.
pub fn collide_axis(colliders: &[Collider], min: DVec3, max: DVec3, axis: usize, mut distance: f64) -> f64 {
    let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
    for c in colliders {
        if distance.abs() < JAVA_EPSILON {
            return 0.0;
        }
        // `VoxelShape.collideX`: the shape's cells across the other two axes.
        let across = |o: usize| c.max[o] > min[o] + JAVA_EPSILON && c.min[o] <= max[o] - JAVA_EPSILON;
        if !across(a) || !across(b) {
            continue;
        }
        if distance > 0.0 && c.min[axis] > max[axis] - JAVA_EPSILON {
            let gap = c.min[axis] - max[axis];
            if gap >= -JAVA_EPSILON {
                distance = distance.min(gap);
            }
        } else if distance < 0.0 && c.max[axis] <= min[axis] + JAVA_EPSILON {
            let gap = c.max[axis] - min[axis];
            if gap <= JAVA_EPSILON {
                distance = distance.max(gap);
            }
        }
    }
    if distance.abs() < JAVA_EPSILON { 0.0 } else { distance }
}

/// Java's `Entity.collideWithShapes`: Y first, then the larger of X and Z
/// (`Direction.axisStepOrder`), each against the box moved so far.
pub fn collide_with(colliders: &[Collider], min: DVec3, max: DVec3, movement: DVec3) -> DVec3 {
    if colliders.is_empty() {
        return movement;
    }
    let order = if movement.x.abs() < movement.z.abs() { [1, 2, 0] } else { [1, 0, 2] };
    let mut resolved = DVec3::ZERO;
    for axis in order {
        if movement[axis] != 0.0 {
            resolved[axis] = collide_axis(colliders, min + resolved, max + resolved, axis, movement[axis]);
        }
    }
    resolved
}

/// v1.1 Track 2 (PLY-02a): the cells a box `min..max` meets as it moves by
/// `delta` (`BlockGetter.forEachBlockIntersectedBetween`, which
/// `Entity.checkInsideBlocks` walks): each cell of the start and end boxes'
/// bounds whose unit cube the moving box overlaps at some point of the move,
/// in the order the box reaches them (the start box's first). Cells reached
/// together go in the move's direction, Y first, then the larger of X and Z
/// (`Direction.axisStepOrder`).
pub fn cells_swept(min: DVec3, max: DVec3, delta: DVec3) -> Vec<IVec3> {
    let (lo, hi) = (min.min(min + delta).floor().as_ivec3(), max.max(max + delta).floor().as_ivec3());
    // The times in [0, 1] at which [a + t d, b + t d] overlaps [c, c + 1].
    let span = |a: f64, b: f64, d: f64, c: f64| -> Option<(f64, f64)> {
        if d == 0.0 {
            return (b > c && a < c + 1.0).then_some((0.0, 1.0));
        }
        let (t1, t2) = ((c - b) / d, (c + 1.0 - a) / d);
        let (lo, hi) = (t1.min(t2), t1.max(t2));
        (hi > 0.0 && lo < 1.0).then_some((lo.max(0.0), hi.min(1.0)))
    };
    let mut out: Vec<(f64, IVec3)> = Vec::new();
    for y in lo.y..=hi.y {
        for z in lo.z..=hi.z {
            for x in lo.x..=hi.x {
                let p = IVec3::new(x, y, z);
                let c = p.as_dvec3();
                let t = [
                    span(min.x, max.x, delta.x, c.x),
                    span(min.y, max.y, delta.y, c.y),
                    span(min.z, max.z, delta.z, c.z),
                ];
                if let [Some(a), Some(b), Some(d)] = t {
                    let enter = a.0.max(b.0).max(d.0);
                    if enter <= a.1.min(b.1).min(d.1) {
                        out.push((enter, p));
                    }
                }
            }
        }
    }
    let order = if delta.x.abs() < delta.z.abs() { [1, 2, 0] } else { [1, 0, 2] };
    let along = |p: IVec3, axis: usize| if delta[axis] >= 0.0 { p[axis] } else { -p[axis] };
    out.sort_by(|(ta, a), (tb, b)| {
        ta.total_cmp(tb).then_with(|| order.map(|axis| along(*a, axis)).cmp(&order.map(|axis| along(*b, axis))))
    });
    out.into_iter().map(|(_, p)| p).collect()
}

/// Whether the cell containing `p` holds water or lava.
pub fn is_fluid_at<W: BlockSource + ?Sized>(world: &W, p: DVec3) -> bool {
    world.block(p.floor().as_ivec3()).is_some_and(|b| b.is_fluid() || b.is_waterlogged())
}

/// `LivingEntity.randomTeleport` stops descending at the first such
/// block. A forbidden or obstructed landing there fails this attempt.
pub(crate) fn teleport_floor(b: Block) -> bool {
    use crate::datapack::game_tags::{BlockTag, block_or};
    block_or(BlockTag::EntitiesCanTeleportTo, b, || b.is_solid())
}

/// Whether any part of an entity's box touches a block matching `test`.
/// The epsilon excludes cells whose face is merely flush with the box.
pub fn touches_block<W: BlockSource + ?Sized>(world: &W, pos: DVec3, shape: Shape, test: fn(Block) -> bool) -> bool {
    let (min, max) = shape.aabb(pos);
    let (lo, hi) = (min.floor().as_ivec3(), (max - DVec3::splat(1e-6)).floor().as_ivec3());
    (lo.y..=hi.y)
        .any(|y| (lo.z..=hi.z).any(|z| (lo.x..=hi.x).any(|x| world.block(IVec3::new(x, y, z)).is_some_and(test))))
}

/// Squared distance from `p` to the nearest point of a box (0 inside), as
/// Java's `AABB.distanceToSqr`.
pub fn box_distance_squared(p: DVec3, min: DVec3, max: DVec3) -> f64 {
    p.clamp(min, max).distance_squared(p)
}

/// Slab test: distance along `dir` (not necessarily normalised; the result
/// is in units of `dir`) at which the ray enters the box, or `None` if it
/// misses. A ray starting inside the box hits at 0.
pub fn ray_aabb(origin: DVec3, dir: DVec3, min: DVec3, max: DVec3) -> Option<f64> {
    ray_aabb_face(origin, dir, min, max).map(|(t, _)| t)
}

/// `VoxelShape.clip` reports the face opposite the dominant look
/// direction for an inside hit. Ties go to Y, then Z, then X.
pub(crate) fn inside_hit_face(dir: DVec3) -> IVec3 {
    let a = dir.abs();
    let axis = if a.x > a.y && a.x > a.z {
        0
    } else if a.y >= a.z {
        1
    } else {
        2
    };
    let mut face = IVec3::ZERO;
    face[axis] = if dir[axis] > 0.0 { -1 } else { 1 };
    face
}

/// Like [`ray_aabb`], plus the outward normal of the face the ray enters
/// through (zero if it starts inside).
pub fn ray_aabb_face(origin: DVec3, dir: DVec3, min: DVec3, max: DVec3) -> Option<(f64, IVec3)> {
    let mut t_near = 0.0f64;
    let mut t_far = f64::INFINITY;
    let mut normal = IVec3::ZERO;
    for axis in 0..3 {
        let (o, d) = (origin[axis], dir[axis]);
        if d.abs() < 1e-12 {
            if o < min[axis] || o > max[axis] {
                return None;
            }
            continue;
        }
        let inv = 1.0 / d;
        let (mut t0, mut t1) = ((min[axis] - o) * inv, (max[axis] - o) * inv);
        if t0 > t1 {
            std::mem::swap(&mut t0, &mut t1);
        }
        if t0 > t_near {
            t_near = t0;
            normal = IVec3::ZERO;
            normal[axis] = if d > 0.0 { -1 } else { 1 };
        }
        t_far = t_far.min(t1);
        if t_near > t_far {
            return None;
        }
    }
    Some((t_near, normal))
}

/// First hit on a cell's collision boxes, in units of `dir`.
/// Shares the exact low-block and shaped collision boxes used by movement.
pub fn ray_collision<W: BlockSource + ?Sized>(world: &W, cell: IVec3, origin: DVec3, dir: DVec3) -> Option<f64> {
    let mut first: Option<f64> = None;
    cell_boxes(world, cell, |min, max| {
        if let Some(t) = ray_aabb(origin, dir, min, max) {
            first = Some(first.map_or(t, |f| f.min(t)));
        }
    });
    first
}

/// Where a ray first hits the outline boxes of the block at `cell`: the
/// distance (in units of `dir`) and the face normal.
pub fn ray_shape<W: BlockSource + ?Sized>(world: &W, cell: IVec3, origin: DVec3, dir: DVec3) -> Option<(f64, IVec3)> {
    let b = world.block(cell)?;
    if b == crate::world::frog_blocks::FROGSPAWN {
        return ray_aabb_face(
            origin,
            dir,
            cell.as_dvec3(),
            cell.as_dvec3() + DVec3::new(1.0, crate::world::frog_blocks::HEIGHT, 1.0),
        );
    }
    let neighbour = |side: Facing| world.shape_neighbour(b, cell + side.offset());
    // v1.0 gap track 6c: the outlines Java moves by the block's offset.
    let lo = cell.as_dvec3() + crate::world::offset::outline_offset(b, cell);
    if let Some((min, max)) = crate::world::offset::bamboo_outline(b) {
        return ray_aabb_face(origin, dir, lo + min, lo + max);
    }
    // v1.2 Track 6: the wall torch's half-pixel box.
    if let Some((min, max)) = crate::world::offset::wall_torch_outline(b) {
        return ray_aabb_face(origin, dir, lo + min, lo + max);
    }
    // v1.2 Track 6 (BLD-05a): an open shulker box's `getShape` is its
    // `getBoundingBox`, grown toward its lid (the box `moving_boxes` gives).
    if crate::world::shulker_box::owns(b.0) {
        let mut grown = None;
        world.moving_boxes(cell.as_dvec3(), cell.as_dvec3() + DVec3::ONE, &mut |at, a, c| {
            if at == cell {
                grown = Some((a, c));
            }
        });
        if let Some((a, c)) = grown {
            return ray_aabb_face(origin, dir, a, c);
        }
    }
    let v = |c: [u8; 3]| DVec3::new(c[0] as f64, c[1] as f64, c[2] as f64) / 16.0;
    let below = world.block(cell - IVec3::Y).unwrap_or(Block::AIR);
    let above = shape::Above::read(b, |d| world.shape_neighbour(b, cell + d));
    // R15d (AUT-02): a static head's shape reaches into the base's cell,
    // and Java's clip tests the whole of it from the head's cell.
    let arm = match crate::world::redstone_blocks::component(b) {
        Some(crate::world::redstone_blocks::Component::PistonHead { facing, .. }) => {
            let (a, c) = crate::world::piston::head_arm_outside(facing);
            ray_aabb_face(origin, dir, lo + a, lo + c)
        }
        _ => None,
    };
    shape::outline_with(b, neighbour, below, above)
        .as_slice()
        .iter()
        .filter_map(|bx| ray_aabb_face(origin, dir, lo + v(bx.min), lo + v(bx.max)))
        .chain(arm)
        .min_by(|a, b| a.0.total_cmp(&b.0))
}

#[cfg(test)]
pub mod test_util {
    //! A tiny in-memory block grid for physics tests.

    use super::*;
    use rustc_hash::FxHashMap;

    /// Everything below `floor_y` (exclusive) is stone, above is air,
    /// plus explicit overrides.
    pub struct Grid {
        pub floor_y: i32,
        blocks: FxHashMap<IVec3, Block>,
        tops: std::sync::OnceLock<FxHashMap<(i32, i32), i32>>,
    }

    impl Grid {
        pub fn flat(floor_y: i32) -> Self {
            Self { floor_y, blocks: FxHashMap::default(), tops: Default::default() }
        }

        pub fn set(&mut self, p: IVec3, b: Block) {
            self.blocks.insert(p, b);
            self.tops.take();
        }

        /// Spawning samples many columns between edits. Index the explicit
        /// non-air blocks once, including transparent roofs like glass.
        pub fn surface_height(&self, x: i32, z: i32) -> i32 {
            let tops = self.tops.get_or_init(|| {
                let mut tops = FxHashMap::default();
                for (p, &b) in &self.blocks {
                    if b != Block::AIR {
                        let top = tops.entry((p.x, p.z)).or_insert(p.y);
                        *top = (*top).max(p.y);
                    }
                }
                tops
            });
            let floor = self.floor_y - 1;
            tops.get(&(x, z)).copied().unwrap_or(floor).max(floor)
        }
    }

    impl BlockSource for Grid {
        fn block(&self, p: IVec3) -> Option<Block> {
            Some(self.blocks.get(&p).copied().unwrap_or(if p.y < self.floor_y { Block::STONE } else { Block::AIR }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_util::Grid;
    use super::*;

    /// Every state the collision class table settles gets the boxes the
    /// general path gives it, in any context.
    #[test]
    fn collision_classes_match_the_general_path() {
        let p = IVec3::new(3, 5, -7);
        let contexts =
            [None, Some(CollisionContext::entity(6.0, 0.0, false)), Some(CollisionContext::entity(5.2, 3.0, true))];
        let (mut empty, mut plain) = (0, 0);
        for id in 0..crate::world::block::STATE_CAPACITY {
            let b = Block(id as u16);
            let class = cell_classes()[id];
            if class == CELL_GENERAL {
                continue;
            }
            let mut world = Grid::flat(0);
            world.set(p, b);
            for context in contexts {
                let (mut fast, mut general) = (Vec::new(), Vec::new());
                cell_boxes_context(&world, p, context, |a, c| fast.push((a, c)));
                cell_boxes_general(&world, p, Some(b), context, |a, c| general.push((a, c)));
                assert_eq!(fast, general, "{b:?}");
            }
            empty += (class == CELL_EMPTY) as u32;
            plain += (class == CELL_BLOCK) as u32;
        }
        assert!(empty > 100 && plain > 100, "{empty} empty and {plain} plain states");
        assert_eq!(cell_classes()[usize::from(Block::AIR.0)], CELL_EMPTY);
        assert_eq!(cell_classes()[usize::from(Block::STONE.0)], CELL_BLOCK);
    }

    /// v1.1 Track 2 (PLY-02c): `HoneyBlock.isSlidingDown` and
    /// `doSlideMovement` for any entity: beside a honey block, in the air,
    /// falling faster than gravity's first tick, the motion becomes a 0.05
    /// fall before drag, sideways scaled by `-0.05 / oldDeltaY` past 0.13.
    #[test]
    fn honey_slides_any_entity_down_its_side() {
        let mut world = Grid::flat(0);
        for y in 0..6 {
            world.set(IVec3::new(0, y, 0), Block::HONEY_BLOCK);
        }
        let shape = Shape::new(0.3, 1.95);
        let beside = DVec3::new(1.25, 3.0, 0.5);
        let falling = DVec3::new(0.1, -0.5, 0.0);
        let slide = honey_slide(&world, beside, shape, false, falling).expect("sliding");
        let old_y = -0.5 / f64::from(0.98_f32) + 0.08;
        assert!((slide.y - (-0.13 * f64::from(0.98_f32))).abs() < 1e-12);
        assert!((slide.x - 0.1 * (-0.05 / old_y)).abs() < 1e-12);
        // On the ground, rising, merely starting to fall, over the block's
        // top or too far in (on top of it): no slide.
        assert!(honey_slide(&world, beside, shape, true, falling).is_none());
        assert!(honey_slide(&world, beside, shape, false, DVec3::new(0.0, -0.0784, 0.0)).is_none());
        assert!(honey_slide(&world, beside + DVec3::Y * 3.0, shape, false, falling).is_none());
        assert!(honey_slide(&world, DVec3::new(1.2, 3.0, 0.5), shape, false, falling).is_none(), "within 7/16 + half");
        assert!(honey_slide(&world, DVec3::new(2.5, 3.0, 0.5), shape, false, falling).is_none(), "not touching it");
    }

    /// v1.1 Track 2: the swept cells come in the order the box reaches
    /// them, the start box's first, and a cell the box never meets (a
    /// diagonal move's corner) isn't among them.
    #[test]
    fn swept_cells_come_in_the_order_the_box_meets_them() {
        let c = cells_swept(DVec3::new(0.2, 5.2, 0.2), DVec3::new(0.8, 6.8, 0.8), DVec3::new(0.0, -3.0, 0.0));
        let ys: Vec<i32> = c.iter().map(|p| p.y).collect();
        assert_eq!(ys, vec![6, 5, 4, 3, 2], "down, from the start box: {c:?}");
        let c = cells_swept(DVec3::new(0.1, 0.1, 0.1), DVec3::new(0.4, 0.4, 0.4), DVec3::new(2.0, 0.0, 2.0));
        assert!(c.contains(&IVec3::new(1, 0, 1)) && !c.contains(&IVec3::new(0, 0, 2)), "{c:?}");
        assert_eq!(c.first(), Some(&IVec3::ZERO));
        assert_eq!(c.last(), Some(&IVec3::new(2, 0, 2)));
        // Standing still: the box's own cells.
        assert_eq!(cells_swept(DVec3::new(0.2, 0.2, 0.2), DVec3::new(0.8, 1.6, 0.8), DVec3::ZERO).len(), 2);
    }

    /// v1.1 Track 2 (MOB-02a): the per-axis mover stops at entity boxes
    /// ahead (flush, as at a block), ignores one it already overlaps, and
    /// steps up onto one no taller than its step.
    #[test]
    fn the_box_mover_meets_entity_boxes() {
        let world = Grid::flat(0);
        let shape = Shape::new(0.3, 1.8);
        let wall = (DVec3::new(2.0, 0.0, -1.0), DVec3::new(3.0, 1.0, 2.0));
        let mut pos = DVec3::new(0.5, 0.0, 0.5);
        let mut vel = DVec3::new(1.0, 0.0, 0.0);
        // A tick's worth at a time, as the mobs' steps move.
        let mut hit = Collision::default();
        for _ in 0..12 {
            hit = move_box_with(&world, &mut pos, &mut vel, DVec3::new(0.25, 0.0, 0.0), shape, None, &[wall]);
        }
        assert!(hit.horizontal && vel.x == 0.0);
        assert!((pos.x + 0.3 - 2.0).abs() < 1e-4, "{}", pos.x);
        // Already inside it: it doesn't hold the mover.
        let mut inside = DVec3::new(2.5, 0.0, 0.5);
        move_box_with(&world, &mut inside, &mut vel, DVec3::new(1.0, 0.0, 0.0), shape, None, &[wall]);
        assert!((inside.x - 3.5).abs() < 1e-9);
        // A boat-high box is stepped onto.
        let boat = (DVec3::new(2.0, 0.0, -1.0), DVec3::new(3.0, 0.5625, 2.0));
        let (mut p, mut v) = (DVec3::new(1.5, 0.0, 0.5), DVec3::ZERO);
        let hit =
            move_box_stepping_with(&world, &mut p, &mut v, DVec3::new(0.5, -0.01, 0.0), shape, 0.6, None, &[boat]);
        assert!(hit.on_ground && (p.y - 0.5625).abs() < 1e-4, "{p}");
    }

    /// v1.0 round 2 R1: `makeStuckInBlock` for entities other than players:
    /// cobwebs and powder snow anywhere in the box; berry bushes, and powder
    /// snow only at the feet, for living ones (armor stands).
    #[test]
    fn cobwebs_powder_snow_and_berry_bushes_make_entities_stuck() {
        let mut world = Grid::flat(0);
        let (min, max) = Shape::new(0.125, 0.25).aabb(DVec3::new(0.5, 1.0, 0.5));
        assert_eq!(stuck_multiplier(&world, min, max, None), None);
        world.set(IVec3::new(0, 1, 0), Block::COBWEB);
        assert_eq!(stuck_multiplier(&world, min, max, None), Some(DVec3::new(0.25, 0.05_f32 as f64, 0.25)));
        world.set(IVec3::new(0, 1, 0), crate::world::scaffolding::POWDER_SNOW);
        let snow = Some(DVec3::new(f64::from(0.9_f32), 1.5, f64::from(0.9_f32)));
        assert_eq!(stuck_multiplier(&world, min, max, None), snow);
        // A living entity whose feet are above the snow isn't slowed.
        let (tall_min, tall_max) = Shape::new(0.25, 1.975).aabb(DVec3::new(0.5, 1.5, 0.5));
        assert_eq!(stuck_multiplier(&world, tall_min, tall_max, Some(IVec3::new(0, 1, 0))), snow);
        assert_eq!(stuck_multiplier(&world, tall_min - DVec3::Y * 0.6, tall_max, Some(IVec3::new(0, 2, 0))), None);
    }

    /// v1.0 gap track 6c: bamboo collides as Java's 3-wide column and is
    /// outlined as its 6- or 10-wide one, both moved by the column's offset;
    /// a flower's outline moves with it, a grass tuft's doesn't.
    #[test]
    fn bamboo_collides_and_outlines_where_javas_offset_moves_it() {
        use crate::world::overworld_blocks::{BAMBOO, BAMBOO_LARGE_LEAVES};
        let mut world = Grid::flat(0);
        for (at, b) in [(IVec3::new(3, 1, -7), BAMBOO), (IVec3::new(-11, 1, 40), BAMBOO_LARGE_LEAVES)] {
            world.set(at, b);
            let o = crate::world::offset::offset(b, at.x, at.z);
            assert!(o.x != 0.0 || o.z != 0.0, "pick columns with an offset");
            let mut boxes = Vec::new();
            cell_boxes(&world, at, |a, b| boxes.push((a, b)));
            let [(lo, hi)] = boxes[..] else { panic!("{boxes:?}") };
            let rel = |p: DVec3| p - at.as_dvec3() - o;
            assert!((rel(lo) - DVec3::new(6.5, 0.0, 6.5) / 16.0).length() < 1e-9, "{lo}");
            assert!((rel(hi) - DVec3::new(9.5, 16.0, 9.5) / 16.0).length() < 1e-9, "{hi}");
            let half = if b == BAMBOO { 3.0 } else { 5.0 } / 16.0;
            let centre = at.as_dvec3() + DVec3::new(0.5, 0.0, 0.5) + o;
            let from = centre + DVec3::new(-2.0, 0.5, 0.0);
            let (t, _) = ray_shape(&world, at, from, DVec3::X).expect("the ray meets the stalk");
            assert!((t - (2.0 - half)).abs() < 1e-9, "{t}");
        }
        assert!(crate::world::offset::moves_outline(Block::POPPY));
        assert!(!crate::world::offset::moves_outline(Block::TALL_GRASS));
    }

    #[test]
    fn fire_contact_checks_the_whole_body_and_excludes_flush_faces() {
        let mut world = Grid::flat(0);
        let shape = Shape::new(0.3, 1.8);
        let feet = DVec3::new(0.5, 0.0, 0.5);
        world.set(IVec3::new(0, 1, 0), Block::FIRE);
        assert!(touches_block(&world, feet, shape, Block::is_fire), "head touches fire");
        assert!(!touches_block(&world, feet, Shape::new(0.3, 1.0), Block::is_fire), "flush below");
        assert!(!touches_block(&world, feet + DVec3::X, shape, Block::is_fire));
        assert!(touches_block(&world, feet + DVec3::X * 0.7, shape, Block::is_fire), "body edge touches");
        assert!(!touches_block(&world, feet + DVec3::X * 0.8, shape, Block::is_fire), "flush beside");
    }
    #[test]
    fn ray_hits_box_from_outside_and_inside() {
        let (min, max) = (DVec3::new(1.0, 0.0, -0.5), DVec3::new(2.0, 1.0, 0.5));
        let t = ray_aabb(DVec3::new(0.0, 0.5, 0.0), DVec3::X, min, max).unwrap();
        assert!((t - 1.0).abs() < 1e-9);
        // Diagonal ray, unnormalised direction: t is in units of `dir`.
        let t = ray_aabb(DVec3::new(0.0, 0.5, -1.0), DVec3::new(2.0, 0.0, 1.0), min, max).unwrap();
        assert!((t - 0.5).abs() < 1e-9, "t = {t}");
        assert_eq!(ray_aabb(DVec3::new(1.5, 0.5, 0.0), DVec3::Y, min, max), Some(0.0), "inside");
        assert_eq!(ray_aabb(DVec3::new(0.0, 0.5, 0.0), DVec3::NEG_X, min, max), None, "behind");
        assert_eq!(ray_aabb(DVec3::new(0.0, 1.5, 0.0), DVec3::X, min, max), None, "above");
        assert_eq!(ray_aabb(DVec3::new(0.0, 0.5, 2.0), DVec3::X, min, max), None, "parallel, outside");
    }

    #[test]
    fn box_lands_and_is_stopped_by_walls() {
        let mut grid = Grid::flat(10);
        grid.set(IVec3::new(3, 10, 0), Block::STONE);
        let shape = Shape::new(0.3, 1.8);
        let mut pos = DVec3::new(0.5, 12.0, 0.5);
        let mut vel = DVec3::ZERO;
        let mut c = Collision::default();
        for _ in 0..50 {
            c = move_box(&grid, &mut pos, &mut vel, DVec3::new(0.0, -0.1, 0.0), shape);
        }
        assert!(c.on_ground);
        assert!((pos.y - 10.0).abs() < 1e-3);
        for _ in 0..50 {
            c = move_box(&grid, &mut pos, &mut vel, DVec3::new(0.1, 0.0, 0.0), shape);
        }
        assert!(c.horizontal);
        assert!((pos.x - 2.7).abs() < 1e-3, "x = {}", pos.x);
        assert!(!overlaps_solid(&grid, pos, shape));
        assert!(overlaps_solid(&grid, pos + DVec3::X * 0.1, shape));
    }

    #[test]
    fn beds_are_stood_on_at_their_height() {
        let mut grid = Grid::flat(10);
        grid.set(IVec3::new(0, 10, 0), Block::BED_FOOT);
        let shape = Shape::new(0.3, 1.8);
        let (mut pos, mut vel) = (DVec3::new(0.5, 12.0, 0.5), DVec3::ZERO);
        for _ in 0..50 {
            move_box(&grid, &mut pos, &mut vel, DVec3::new(0.0, -0.1, 0.0), shape);
        }
        assert!((pos.y - 10.5625).abs() < 1e-3, "y = {}", pos.y);
        // Walking off the bed isn't blocked by the bed itself.
        let c = move_box(&grid, &mut pos, &mut vel, DVec3::new(1.0, 0.0, 0.0), shape);
        assert!(!c.horizontal);
    }

    /// `SnowLayerBlock.getCollisionShape` is `SHAPES[layers - 1]`: a single layer
    /// is walked through and each further layer stands two sixteenths taller.
    #[test]
    fn snow_layers_are_stood_on_one_layer_below_their_outline() {
        use crate::world::overworld_blocks::snow_layer;
        let shape = Shape::new(0.3, 1.8);
        for layers in 1..=8u8 {
            let mut grid = Grid::flat(10);
            grid.set(IVec3::new(0, 10, 0), snow_layer(layers));
            let (mut pos, mut vel) = (DVec3::new(0.5, 12.0, 0.5), DVec3::ZERO);
            for _ in 0..50 {
                move_box(&grid, &mut pos, &mut vel, DVec3::new(0.0, -0.1, 0.0), shape);
            }
            // `Grid::flat(10)` fills y < 10, so the floor is y = 10.
            let expected = 10.0 + f64::from(layers - 1) * 0.125;
            assert!((pos.y - expected).abs() < 1e-3, "{layers} layers: y = {}", pos.y);
        }
    }

    #[test]
    fn soul_sand_and_mud_are_stood_on_at_java_collision_height() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/java/26.3/building.json")).unwrap();
        let shape = Shape::new(0.3, 1.8);
        for (name, block) in [("soul_sand", Block::SOUL_SAND), ("mud", crate::world::overworld_blocks::MUD)] {
            let expected = fixture["collision_height"][name].as_f64().unwrap();
            assert_eq!(block.height(), expected, "{name}");
            let mut grid = Grid::flat(10);
            grid.set(IVec3::new(0, 10, 0), block);
            let (mut pos, mut vel) = (DVec3::new(0.5, 12.0, 0.5), DVec3::ZERO);
            for _ in 0..50 {
                move_box(&grid, &mut pos, &mut vel, DVec3::new(0.0, -0.1, 0.0), shape);
            }
            assert!((pos.y - (10.0 + expected)).abs() < 1e-3, "{name} y = {}", pos.y);
        }
    }

    #[test]
    fn walking_steps_up_slabs_and_stairs_but_not_blocks() {
        use crate::world::block::Facing;
        let shape = Shape::new(0.3, 1.8);
        for (block, rise) in [
            (Block::slab_of(Block::STONE).unwrap(), Some(0.5)),
            // Stairs climb in two half steps.
            (Block::STONE_STAIRS.with_facing(Facing::West), Some(1.0)),
            (Block::STONE, None),
        ] {
            let mut grid = Grid::flat(10);
            grid.set(IVec3::new(1, 10, 0), block);
            let (mut pos, mut vel) = (DVec3::new(0.5, 10.0, 0.5), DVec3::ZERO);
            for _ in 0..20 {
                move_box_stepping_with(&grid, &mut pos, &mut vel, DVec3::new(0.05, -0.01, 0.0), shape, 0.6, None, &[]);
            }
            match rise {
                Some(r) => assert!((pos.y - 10.0 - r).abs() < 1e-3 && pos.x > 1.0, "{}: {pos}", block.name()),
                None => assert!(pos.y < 10.01 && pos.x < 0.71, "{}: {pos}", block.name()),
            }
        }
    }

    #[test]
    fn fences_are_too_tall_to_jump_but_open_gates_let_you_by() {
        use crate::world::block::Facing;
        let shape = Shape::new(0.3, 1.8);
        let mut grid = Grid::flat(10);
        grid.set(IVec3::new(1, 10, 0), Block::OAK_FENCE);
        // Even 1.2 blocks up (the top of a jump), the fence is in the way.
        assert!(overlaps_solid(&grid, DVec3::new(1.5, 11.2, 0.5), shape));
        assert!(!overlaps_solid(&grid, DVec3::new(1.5, 11.6, 0.5), shape));
        // Beside the thin post there's room.
        assert!(!overlaps_solid(&grid, DVec3::new(1.5, 10.0, 1.5), shape));
        grid.set(IVec3::new(1, 10, 0), Block::gate(Facing::South, false));
        assert!(overlaps_solid(&grid, DVec3::new(1.5, 10.0, 0.5), shape));
        grid.set(IVec3::new(1, 10, 0), Block::gate(Facing::South, true));
        assert!(!overlaps_solid(&grid, DVec3::new(1.5, 10.0, 0.5), shape));
    }

    #[test]
    fn rays_pass_through_the_open_part_of_shaped_blocks() {
        use crate::world::block::Facing;
        let mut grid = Grid::flat(0);
        // A closed door facing south: the panel is on the south side.
        let door = IVec3::new(0, 5, 0);
        grid.set(door, Block::door(Facing::South, false, false));
        let hit = ray_shape(&grid, door, DVec3::new(0.5, 5.5, 3.0), DVec3::NEG_Z).unwrap();
        assert!((hit.0 - 2.0).abs() < 1e-9 && hit.1 == IVec3::Z, "{hit:?}");
        // From the side, a ray just north of the panel misses it.
        assert!(ray_shape(&grid, door, DVec3::new(-1.0, 5.5, 0.5), DVec3::X).is_none());
        assert!(ray_shape(&grid, door, DVec3::new(-1.0, 5.5, 0.9), DVec3::X).is_some());
    }
}
