//! Java 26.3 `PistonMovingBlockEntity.moveCollidedEntities` and
//! `moveStuckEntities`, with `Entity.move(MoverType.PISTON)`.
//!
//! The moving-block tick records what each block sweeps this tick
//! ([`PistonPush`]); every entity collection then runs [`push_body`] on its
//! bodies after the world tick. Java runs the same steps per block entity
//! over the entities it finds, after entities moved; the per-entity order
//! of pushes is the block-entity order in both.
use glam::{DVec3, IVec3};

use super::super::{World, block::Block, stone_blocks::SLIME_BLOCK};
use super::moving::Moving;
use crate::physics::{self, BlockSource, Shape};

/// `PUSH_OFFSET`: how far past a moving shape a pushed entity ends up.
pub const PUSH_OFFSET: f64 = 0.01;
/// `PistonMovingBlockEntity.TICK_MOVEMENT` and `Entity.applyPistonMovementRestriction`:
/// piston movement per axis per game tick.
pub const TICK_MOVEMENT: f64 = 0.51;
/// `moveStuckEntities`: honey carries entities whose feet are below this
/// height above the moving cell.
pub const STICKY_TOP: f64 = 1.500_001_000_000_000_1;

/// What one moving block did to entities this tick.
#[derive(Clone, Debug, PartialEq)]
pub struct PistonPush {
    pub cell: IVec3,
    /// `getMovementDirection`.
    pub movement: IVec3,
    /// `newProgress - progress`.
    pub delta: f64,
    /// The pushing shape's bounds at the old progress, or for a stuck
    /// (honey) record the region whose entities ride along.
    pub min: DVec3,
    pub max: DVec3,
    boxes: std::ops::Range<usize>,
    /// Slime: entities in the swept area take the movement as velocity.
    pub bounce: bool,
    /// A retracting base: entities in its cell slide out its front
    /// (`fixEntityWithinPistonBase`).
    pub fix_base: bool,
    /// A `moveStuckEntities` record.
    pub stuck: bool,
    /// v1.1 Track 5: a shulker box lid's `moveCollidedEntities`: entities
    /// in `min..max` move `delta` (the slab's thickness) plus 0.01 along
    /// `movement`, an ordinary `Entity.move(SHULKER_BOX)`.
    pub shulker: bool,
}

impl PistonPush {
    /// v1.1 Track 5: an opening shulker box's sweep (see [`PistonPush::shulker`]).
    pub fn shulker(cell: IVec3, movement: IVec3, delta: f64, min: DVec3, max: DVec3) -> Self {
        Self {
            cell,
            movement,
            delta,
            min,
            max,
            boxes: 0..0,
            bounce: false,
            fix_base: false,
            stuck: false,
            shulker: true,
        }
    }
}

/// An entity a piston can move. Velocities are in the entity's own units;
/// `vel_per_tick` converts one block per tick into them (20 for blocks per
/// second).
pub struct PushBody<'a> {
    /// Feet (bottom centre).
    pub pos: &'a mut DVec3,
    pub vel: &'a mut DVec3,
    pub vel_per_tick: f64,
    pub shape: Shape,
    /// `onGround`; `None` derives it from collision under the feet.
    pub on_ground: Option<bool>,
    /// `noPhysics` (spectators): moved without collision.
    pub noclip: bool,
    /// v1.0 second gap round R15 (AUT-02): `maxUpStep` (the
    /// `step_height` attribute: 0.6 for players and most mobs, 0 for
    /// items, orbs, vehicles and projectiles). `Entity.move(PISTON)` runs
    /// `collide`, which steps a grounded body up onto what it is pushed
    /// into.
    pub step: f64,
}

/// The world's blocks as Java's `NOCLIP` sees them while a piston pushes:
/// blocks moving the same way don't collide.
struct NoClip<'a> {
    world: &'a World,
    dir: IVec3,
}

impl BlockSource for NoClip<'_> {
    fn block(&self, p: IVec3) -> Option<Block> {
        self.world.block_or_void(p)
    }

    fn shape_neighbour(&self, block: Block, p: IVec3) -> Block {
        self.world.shape_neighbour(block, p)
    }

    fn min_y(&self) -> i32 {
        self.world.min_y()
    }

    fn moving_boxes(&self, min: DVec3, max: DVec3, f: &mut dyn FnMut(IVec3, DVec3, DVec3)) {
        self.world.piston_collision_boxes(min, max, Some(self.dir), f);
        self.world.shulker_lid_boxes(min, max, f);
    }

    fn fast_lava(&self) -> bool {
        self.world.fast_lava()
    }
}

fn intersects(a: (DVec3, DVec3), b: (DVec3, DVec3)) -> bool {
    a.0.cmplt(b.1).all() && a.1.cmpgt(b.0).all()
}

/// `PistonMath.getMovementArea`: the slab a box face sweeps moving `amount`.
fn movement_area(min: DVec3, max: DVec3, dir: IVec3, amount: f64) -> (DVec3, DVec3) {
    let axis = if dir.x != 0 {
        0
    } else if dir.y != 0 {
        1
    } else {
        2
    };
    let step = f64::from(dir[axis]);
    let delta = amount * step;
    let (lo, hi) = (delta.min(0.0), delta.max(0.0));
    let face = if step > 0.0 { max[axis] } else { min[axis] };
    let (mut a, mut b) = (min, max);
    a[axis] = face + lo;
    b[axis] = face + hi;
    (a, b)
}

/// `getMovement`: how far `aabb` must travel along `dir` to leave `outside`.
fn movement(outside: (DVec3, DVec3), dir: IVec3, aabb: (DVec3, DVec3)) -> f64 {
    match (dir.x, dir.y, dir.z) {
        (1, _, _) => outside.1.x - aabb.0.x,
        (-1, _, _) => aabb.1.x - outside.0.x,
        (_, -1, _) => aabb.1.y - outside.0.y,
        (_, _, 1) => outside.1.z - aabb.0.z,
        (_, _, -1) => aabb.1.z - outside.0.z,
        _ => outside.1.y - aabb.0.y,
    }
}

impl World {
    /// The entity pushes the last moving-block tick made.
    pub fn piston_pushes(&self) -> &[PistonPush] {
        &self.pistons.pushes
    }

    /// v1.1 Track 5: whether moving blocks or opening shulker box lids
    /// pushed anything this tick.
    pub fn has_entity_pushes(&self) -> bool {
        !self.pistons.pushes.is_empty() || !self.shulker_pushes().is_empty()
    }

    /// Records `moveCollidedEntities` and `moveStuckEntities` for the block
    /// at `p` advancing to `next` progress.
    pub(super) fn record_piston_pushes(&mut self, p: IVec3, m: &Moving, next: f32) {
        let delta = f64::from(next - m.progress);
        let mv = m.movement();
        let off = p.as_dvec3() + m.direction().as_dvec3() * f64::from(m.extended_progress(m.progress));
        let start = self.pistons.push_boxes.len();
        let boxes = &mut self.pistons.push_boxes;
        m.push_boxes(|a, b| boxes.push((off + a, off + b)));
        let end = boxes.len();
        if end > start {
            let (min, max) = boxes[start..end]
                .iter()
                .fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(lo, hi), &(a, b)| (lo.min(a), hi.max(b)));
            self.pistons.pushes.push(PistonPush {
                cell: p,
                movement: mv,
                delta,
                min,
                max,
                boxes: start..end,
                bounce: m.moved == SLIME_BLOCK,
                fix_base: !m.extending && m.source,
                stuck: false,
                shulker: false,
            });
        }
        if m.moved == Block::HONEY_BLOCK && mv.y == 0 {
            let mut top = 0.0f64;
            physics::block_collision_boxes(m.moved, |_, b| top = top.max(b.y));
            self.pistons.pushes.push(PistonPush {
                cell: p,
                movement: mv,
                delta,
                min: off + DVec3::new(0.0, top, 0.0),
                max: off + DVec3::new(1.0, STICKY_TOP, 1.0),
                boxes: 0..0,
                bounce: false,
                fix_base: false,
                stuck: true,
                shulker: false,
            });
        }
    }
}

/// `moveEntityByPiston`: `Entity.move(PISTON)` with `NOCLIP` set to
/// `noclip`, limited to [`TICK_MOVEMENT`] per axis per tick.
fn move_by_piston(world: &World, body: &mut PushBody, noclip: IVec3, v: DVec3, limit: &mut [f64; 3]) {
    let mut v = v;
    if v.length_squared() > 1.0e-7 {
        let axis = if v.x != 0.0 {
            0
        } else if v.y != 0.0 {
            1
        } else {
            2
        };
        let total = (v[axis] + limit[axis]).clamp(-TICK_MOVEMENT, TICK_MOVEMENT);
        let applied = total - limit[axis];
        limit[axis] = total;
        if applied.abs() <= 1.0e-5_f32 as f64 {
            return;
        }
        v = DVec3::ZERO;
        v[axis] = applied;
    }
    if body.noclip {
        *body.pos += v;
        return;
    }
    let shape = body.shape;
    let collide = |pos: DVec3, d: DVec3| {
        let (min, max) = shape.aabb(pos);
        let mut colliders = Vec::new();
        physics::colliders(&NoClip { world, dir: noclip }, min.min(min + d), max.max(max + d), &mut colliders);
        physics::collide_with(&colliders, min, max, d)
    };
    let start = *body.pos;
    let moved = collide(start, v);
    let mut end = start + moved;
    // `Entity.collide`'s step: on the ground, a horizontal push stopped by
    // something at most `maxUpStep` tall rises, moves across and settles
    // onto it, when that gets further.
    let blocked = (moved.x - v.x).abs() > 1.0e-7 || (moved.z - v.z).abs() > 1.0e-7;
    if body.step > 0.0 && v.y == 0.0 && blocked && body.on_ground.unwrap_or_else(|| grounded(world, start, shape)) {
        let up = collide(start, DVec3::Y * body.step);
        let raised = start + up;
        let across = raised + collide(raised, DVec3::new(v.x, 0.0, v.z));
        let stepped = across + collide(across, DVec3::new(0.0, -up.y, 0.0));
        let flat = |q: DVec3| (q.x - start.x).powi(2) + (q.z - start.z).powi(2);
        if stepped.y > start.y && flat(stepped) > flat(end) + 1.0e-9 {
            end = stepped;
        }
    }
    *body.pos = end;
    // R15c: `Entity.move`'s `setOnGroundWithMovement`: on the ground only
    // when a downward move was stopped (`verticalCollisionBelow`), so a
    // sideways or upward push, a step up included, leaves it in the air.
    body.on_ground = Some(v.y < 0.0 && ((end.y - start.y) - v.y).abs() > 1.0e-7);
}

/// `Entity.mainSupportingBlockPos` (`CollisionGetter.findSupportingBlock`):
/// of the cells whose collision meets the strip 1e-6 under the feet, the
/// one whose centre is nearest the feet, the greater position on a tie
/// (`Vec3i.compareTo`: y, then z, then x).
fn main_support(world: &World, pos: DVec3, shape: Shape) -> Option<IVec3> {
    let (min, max) = shape.aabb(pos);
    let strip = (DVec3::new(min.x, min.y - 1.0e-6, min.z), DVec3::new(max.x, min.y, max.z));
    let mut best: Option<(f64, IVec3)> = None;
    let mut consider = |cell: IVec3| {
        let d = (cell.as_dvec3() + DVec3::splat(0.5) - pos).length_squared();
        let greater = |c: IVec3| (cell.y, cell.z, cell.x) > (c.y, c.z, c.x);
        if best.is_none_or(|(bd, bc)| d < bd || (d == bd && greater(bc))) {
            best = Some((d, cell));
        }
    };
    let (lo, hi) = ((strip.0 - DVec3::ONE).floor().as_ivec3(), (strip.1 + DVec3::ONE).floor().as_ivec3());
    for y in lo.y..=hi.y {
        for z in lo.z..=hi.z {
            for x in lo.x..=hi.x {
                let cell = IVec3::new(x, y, z);
                if world.get_block(cell) == Some(super::super::redstone_blocks::MOVING) {
                    continue;
                }
                let mut hit = false;
                physics::cell_boxes_context(world, cell, None, |a, b| hit |= intersects((a, b), strip));
                if hit {
                    consider(cell);
                }
            }
        }
    }
    let mut moving = Vec::new();
    world.piston_collision_boxes(strip.0, strip.1, None, &mut |cell, a, b| {
        if intersects((a, b), strip) {
            moving.push(cell);
        }
    });
    for cell in moving {
        consider(cell);
    }
    best.map(|(_, cell)| cell)
}

fn grounded(world: &World, pos: DVec3, shape: Shape) -> bool {
    let (min, max) = shape.aabb(pos);
    !physics::no_collision(world, min - DVec3::new(0.0, 1.0e-3, 0.0), DVec3::new(max.x, min.y, max.z))
}

/// v1.0 final F7: whether a push the last moving-block tick recorded would
/// move the box `aabb` at all (`moveCollidedEntities`' `delta > 0`). Item
/// frames and paintings break then instead of moving; honey's carry needs
/// `onGround`, which they never are.
pub fn pushes_box(world: &World, aabb: (DVec3, DVec3)) -> bool {
    world.piston_pushes().iter().filter(|p| !p.stuck).any(|push| {
        let swept = movement_area(push.min, push.max, push.movement, push.delta);
        intersects((swept.0.min(push.min), swept.1.max(push.max)), aabb)
            && world.pistons.push_boxes[push.boxes.clone()].iter().any(|&(a, b)| {
                let moving = movement_area(a, b, push.movement, push.delta);
                intersects(moving, aabb) && movement(moving, push.movement, aabb) > 0.0
            })
    })
}

/// Applies every push the last moving-block tick recorded to one body.
/// Returns whether anything moved or launched it.
pub fn push_body(world: &World, body: PushBody) -> bool {
    push_body_grounded(world, body).0
}

/// [`push_body`], also returning the body's `onGround` after its last
/// push moved it (`None` when nothing moved it).
pub fn push_body_grounded(world: &World, mut body: PushBody) -> (bool, Option<bool>) {
    if !world.has_entity_pushes() {
        return (false, None);
    }
    let mut ground = None;
    let mut limit = [0.0; 3];
    let mut acted = false;
    for push in world.piston_pushes().iter().chain(world.shulker_pushes()) {
        let before = *body.pos;
        let entity = body.shape.aabb(*body.pos);
        let mv = push.movement.as_dvec3();
        if push.shulker {
            if intersects((push.min, push.max), entity) {
                // `Entity.move(SHULKER_BOX)` has no piston limit.
                let mut unlimited = [0.0; 3];
                move_by_piston(world, &mut body, IVec3::ZERO, mv * (push.delta + PUSH_OFFSET), &mut unlimited);
            }
            if *body.pos != before {
                acted = true;
                ground = body.on_ground;
            }
            continue;
        }
        if push.stuck {
            if !intersects((push.min, push.max), entity) {
                continue;
            }
            if !body.on_ground.unwrap_or_else(|| grounded(world, *body.pos, body.shape)) {
                continue;
            }
            // `isSupportedBy(pos)`: the moving cell is the entity's main
            // supporting block (R15c).
            let supported = main_support(world, *body.pos, body.shape) == Some(push.cell);
            let centre =
                (push.min.x..=push.max.x).contains(&body.pos.x) && (push.min.z..=push.max.z).contains(&body.pos.z);
            if supported || centre {
                move_by_piston(world, &mut body, push.movement, mv * push.delta, &mut limit);
            }
            if *body.pos != before {
                acted = true;
                ground = body.on_ground;
            }
            continue;
        }
        let swept = movement_area(push.min, push.max, push.movement, push.delta);
        if !intersects((swept.0.min(push.min), swept.1.max(push.max)), entity) {
            continue;
        }
        if push.bounce {
            let axis = if push.movement.x != 0 {
                0
            } else if push.movement.y != 0 {
                1
            } else {
                2
            };
            body.vel[axis] = mv[axis] * body.vel_per_tick;
            acted = true;
        }
        let mut delta = 0.0f64;
        for &(a, b) in &world.pistons.push_boxes[push.boxes.clone()] {
            let moving = movement_area(a, b, push.movement, push.delta);
            if intersects(moving, entity) {
                delta = delta.max(movement(moving, push.movement, entity));
                if delta >= push.delta {
                    break;
                }
            }
        }
        if delta > 0.0 {
            let delta = delta.min(push.delta) + PUSH_OFFSET;
            move_by_piston(world, &mut body, push.movement, mv * delta, &mut limit);
            if push.fix_base {
                fix_within_base(world, &mut body, push, &mut limit);
            }
        }
        if *body.pos != before {
            acted = true;
            ground = body.on_ground;
        }
    }
    (acted, ground)
}

/// `fixEntityWithinPistonBase`: an entity left inside a retracting base's
/// cell is moved out of its front.
fn fix_within_base(world: &World, body: &mut PushBody, push: &PistonPush, limit: &mut [f64; 3]) {
    let entity = body.shape.aabb(*body.pos);
    let cell = (push.cell.as_dvec3(), push.cell.as_dvec3() + DVec3::ONE);
    if !intersects(entity, cell) {
        return;
    }
    let opposite = -push.movement;
    let inside = (entity.0.max(cell.0), entity.1.min(cell.1));
    let delta = movement(cell, opposite, entity) + PUSH_OFFSET;
    let intersected = movement(cell, opposite, inside) + PUSH_OFFSET;
    if (delta - intersected).abs() < PUSH_OFFSET {
        let delta = delta.min(push.delta) + PUSH_OFFSET;
        move_by_piston(world, body, push.movement, opposite.as_dvec3() * delta, limit);
    }
}

/// [`push_body`] for a player (host, controller or CLI agent). Riders move
/// with their vehicle instead. A push leaves `onGround` as its move did.
pub fn push_player(world: &World, player: &mut crate::player::Player) -> bool {
    if player.vehicle.is_some() {
        return false;
    }
    let shape = player.collision_shape();
    let (acted, ground) = push_body_grounded(
        world,
        PushBody {
            pos: &mut player.pos,
            vel: &mut player.vel,
            vel_per_tick: 20.0,
            shape,
            on_ground: Some(player.on_ground),
            noclip: player.noclip,
            step: crate::player::STEP_HEIGHT,
        },
    );
    if let Some(ground) = ground {
        player.on_ground = ground;
    }
    acted
}
