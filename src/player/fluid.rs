//! Java's `EntityFluidInteraction` for the player: how deep it stands in
//! water and lava, whether its eyes are under, and the current pushing it
//! (`FlowingFluid.getFlow`, `CurrentAccumulator.applyTo`).

use glam::{DVec3, IVec3};

use crate::physics::BlockSource;
use crate::world::block::{Block, Fluid};

/// A cell's fluid as Java's `FluidState`: kind, amount (1..=8) and whether
/// it is a source or falling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FluidCell {
    pub fluid: Fluid,
    pub amount: u8,
    pub source: bool,
    pub falling: bool,
}

/// Java's fluid state of a block. Flowing fluid of level `n` holds `8 - n`.
/// Waterlogged blocks hold a source.
pub fn fluid_at(b: Block) -> Option<FluidCell> {
    let cell = |fluid, amount, source, falling| Some(FluidCell { fluid, amount, source, falling });
    match b {
        Block::WATER => cell(Fluid::Water, 8, true, false),
        Block::FALLING_WATER => cell(Fluid::Water, 8, false, true),
        Block::LAVA => cell(Fluid::Lava, 8, true, false),
        Block::FALLING_LAVA => cell(Fluid::Lava, 8, false, true),
        _ if b.is_waterlogged() || crate::world::bubble::is_column(b) => cell(Fluid::Water, 8, true, false),
        _ => match (b.fluid(), b.fluid_level()) {
            (Some(fluid), Some(n)) => cell(fluid, 8 - n, false, false),
            _ => None,
        },
    }
}

fn fluid_of<W: BlockSource + ?Sized>(world: &W, p: IVec3) -> Option<FluidCell> {
    world.block(p).and_then(fluid_at)
}

/// `FluidState.getOwnHeight`: the amount over nine, as a float.
fn own_height(cell: Option<FluidCell>) -> f32 {
    cell.map_or(0.0, |c| c.amount as f32 / 9.0)
}

/// `FlowingFluid.getHeight`: full when the same fluid is above.
pub fn height<W: BlockSource + ?Sized>(world: &W, p: IVec3, cell: FluidCell) -> f32 {
    if fluid_of(world, p + IVec3::Y).is_some_and(|a| a.fluid == cell.fluid) { 1.0 } else { own_height(Some(cell)) }
}

/// Java 26.4.1 `Entity.collidedWithFluid` for a lava cell the box visits.
/// `Fluid.getAABB` adds the height to the cell's Y as a float. Damage uses
/// this volume, independently of the 0.001 margin for swimming and currents.
pub(super) fn hits_lava<W: BlockSource + ?Sized>(
    world: &W,
    p: IVec3,
    block: Block,
    min: DVec3,
    max: DVec3,
    delta: DVec3,
) -> bool {
    let Some(lava) = fluid_at(block).filter(|c| c.fluid == Fluid::Lava) else { return false };
    let top = f64::from(p.y as f32 + height(world, p, lava));
    if delta.y == 0.0 || (delta.x == 0.0 && delta.z == 0.0) {
        // For a stationary or axis-aligned step the cell scan established
        // overlap on the other axes. Only the top can exclude the box.
        return min.y + delta.y.min(0.0) + crate::physics::JAVA_EPSILON < top;
    }
    // AABB.collidedAlongVector: trace the box's low corner against the
    // fluid expanded by the box's size, excluding mere face contact.
    let margin = DVec3::splat(crate::physics::JAVA_EPSILON);
    let lo = p.as_dvec3() - (max - min) + margin;
    let hi = (p.as_dvec3() + DVec3::ONE).with_y(top) - margin;
    crate::physics::ray_aabb(min, delta, lo, hi).is_some_and(|t| t <= 1.0)
}

/// `FluidState.getHeightForCamera`: a source under a sturdy bottom face fills its cell.
pub(super) fn camera_height<W: BlockSource + ?Sized>(world: &W, p: IVec3, cell: FluidCell) -> f32 {
    let above = p + IVec3::Y;
    if cell.source && world.block(above).is_some_and(|b| crate::world::mount_states::face_sturdy(b, IVec3::NEG_Y)) {
        return 1.0;
    }
    height(world, p, cell)
}

/// `FlowingFluid.isSolidFace` for falling fluid beside `p`.
fn solid_face<W: BlockSource + ?Sized>(world: &W, p: IVec3, side: IVec3, fluid: Fluid) -> bool {
    let Some(b) = world.block(p) else { return false };
    // Java 26.4.1 excludes every IceBlock subclass and tests the
    // neighbour's far face, in the direction the neighbour was found.
    fluid_at(b).is_none_or(|c| c.fluid != fluid)
        && !crate::world::ice_blocks::is_ice_block(b)
        && crate::world::mount_states::face_sturdy(b, side)
}

/// `FlowingFluid.getFlow`: the normalised direction the fluid at `p` pushes.
pub fn flow<W: BlockSource + ?Sized>(world: &W, p: IVec3, cell: FluidCell) -> DVec3 {
    const SIDES: [IVec3; 4] = [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X];
    let (mut fx, mut fz) = (0.0f64, 0.0f64);
    let own = own_height(Some(cell));
    let affects = |c: Option<FluidCell>| c.is_none_or(|c| c.fluid == cell.fluid);
    for side in SIDES {
        let n = p + side;
        let neighbour = fluid_of(world, n);
        if !affects(neighbour) {
            continue;
        }
        let mut neighbour_height = own_height(neighbour);
        let mut distance = 0.0f32;
        if neighbour_height == 0.0 {
            // `BLOCKS_FLUID_FLOW` is the colliding (`blocks_motion`) blocks
            // and signs, as a data pack changes it.
            if !world.block(n).is_some_and(|b| {
                crate::datapack::game_tags::block_or(crate::datapack::game_tags::BlockTag::BlocksFluidFlow, b, || {
                    b.is_solid()
                })
            }) {
                let below = fluid_of(world, n - IVec3::Y);
                if affects(below) {
                    neighbour_height = own_height(below);
                    if neighbour_height > 0.0 {
                        distance = own - (neighbour_height - 0.8888889);
                    }
                }
            }
        } else if neighbour_height > 0.0 {
            distance = own - neighbour_height;
        }
        if distance != 0.0 {
            fx += side.x as f64 * distance as f64;
            fz += side.z as f64 * distance as f64;
        }
    }
    let mut flow = DVec3::new(fx, 0.0, fz);
    if cell.falling
        && SIDES.iter().any(|&side| {
            solid_face(world, p + side, side, cell.fluid) || solid_face(world, p + side + IVec3::Y, side, cell.fluid)
        })
    {
        flow = normalize(flow) + DVec3::new(0.0, -6.0, 0.0);
    }
    normalize(flow)
}

/// `Vec3.normalize`: zero below `1.0E-5`.
fn normalize(v: DVec3) -> DVec3 {
    let len = v.length();
    if len < 1.0e-5 { DVec3::ZERO } else { v / len }
}

/// What one `EntityFluidInteraction.update` found.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FluidContact {
    /// How far the deepest fluid of each kind rises above the feet.
    pub water_height: f64,
    pub lava_height: f64,
    pub eye_in_water: bool,
    pub eye_in_lava: bool,
    /// v1.12 Track 7: `EntityFluidInteraction`'s tracked water cell
    /// (`getFluidPos(WATER)`): the last cell, in x, y, z order, whose water
    /// reaches the box's bottom; `None` out of water.
    pub water_pos: Option<IVec3>,
    water_current: Current,
    lava_current: Current,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Current {
    height: f64,
    sum: DVec3,
    count: u32,
}

impl Current {
    /// `CurrentAccumulator.applyTo` for a player: the average flow.
    fn impulse(&self, movement: DVec3, scale: f64) -> DVec3 {
        self.impulse_for(movement, scale, true)
    }

    /// `CurrentAccumulator.applyTo`: a player takes the average flow, any
    /// other entity the normalised sum.
    fn impulse_for(&self, movement: DVec3, scale: f64, player: bool) -> DVec3 {
        if self.count == 0 || self.sum.length_squared() < 1.0e-5_f32 as f64 {
            return DVec3::ZERO;
        }
        let flow = if player { self.sum * (1.0 / self.count as f64) } else { normalize(self.sum) };
        let mut impulse = flow * scale;
        if movement.x.abs() < 0.003 && movement.z.abs() < 0.003 && impulse.length() < 0.0045000000000000005 {
            impulse = normalize(impulse) * 0.0045000000000000005;
        }
        impulse
    }
}

impl FluidContact {
    pub fn in_water(&self) -> bool {
        self.water_height > 0.0
    }

    pub fn in_lava(&self) -> bool {
        self.lava_height > 0.0
    }

    /// v1.0 Track 7: [`FluidContact::current_impulse`] for an entity that
    /// isn't a player (a boat): Java normalises the summed flow instead of
    /// averaging it.
    pub fn entity_current_impulse(&self, movement: DVec3, fast_lava: bool) -> DVec3 {
        let mut push = DVec3::ZERO;
        if self.in_water() {
            push += self.water_current.impulse_for(movement, 0.014, false);
        }
        if self.in_lava() {
            let scale = if fast_lava { 0.007 } else { 0.0023333333333333335 };
            push += self.lava_current.impulse_for(movement + push, scale, false);
        }
        push
    }

    /// The push water (0.014) and lava give this tick, given the movement before it.
    pub fn current_impulse(&self, movement: DVec3, fast_lava: bool) -> DVec3 {
        let mut push = DVec3::ZERO;
        if self.in_water() {
            push += self.water_current.impulse(movement, 0.014);
        }
        if self.in_lava() {
            let scale = if fast_lava { 0.007 } else { 0.0023333333333333335 };
            push += self.lava_current.impulse(movement + push, scale);
        }
        push
    }
}

/// `EntityFluidInteraction.update` for a box `min..max` (the bounding box)
/// with eyes at `eye`. Currents are gathered only when `pushed`.
pub fn contact<W: BlockSource + ?Sized>(world: &W, min: DVec3, max: DVec3, eye: DVec3, pushed: bool) -> FluidContact {
    let margin = DVec3::splat(0.001);
    let (bmin, bmax) = (min + margin, max - margin);
    let lo = bmin.floor().as_ivec3();
    let hi = bmax.ceil().as_ivec3() - IVec3::ONE;
    let eye_cell = IVec3::new(eye.x.floor() as i32, 0, eye.z.floor() as i32);
    let mut out = FluidContact::default();
    for x in lo.x..=hi.x {
        for y in lo.y..=hi.y {
            for z in lo.z..=hi.z {
                let p = IVec3::new(x, y, z);
                let Some(cell) = fluid_of(world, p) else { continue };
                let bottom = y as f64;
                let top = bottom + height(world, p, cell) as f64;
                if top < bmin.y {
                    continue;
                }
                if x == eye_cell.x
                    && z == eye_cell.z
                    && eye.y >= bottom
                    && eye.y <= bottom + camera_height(world, p, cell) as f64
                {
                    match cell.fluid {
                        Fluid::Water => out.eye_in_water = true,
                        Fluid::Lava => out.eye_in_lava = true,
                    }
                }
                let (tracked, current) = match cell.fluid {
                    Fluid::Water => {
                        out.water_pos = Some(p);
                        (&mut out.water_height, &mut out.water_current)
                    }
                    Fluid::Lava => (&mut out.lava_height, &mut out.lava_current),
                };
                *tracked = tracked.max(top - min.y);
                if pushed {
                    let mut push = flow(world, p, cell);
                    current.height = current.height.max(*tracked);
                    if current.height < 0.4 {
                        push *= current.height;
                    }
                    current.sum += push;
                    current.count += 1;
                }
            }
        }
    }
    out
}

/// v1.12 Track 7: where `Entity.doWaterSplashEffect` (26.4) puts its
/// bubbles and splashes for a box `min..max` standing at `feet`: the
/// tracked water cell ([`FluidContact::water_pos`]), or the feet's cell
/// without one, at `floor(y)` plus its fluid's height (`FluidState
/// .getHeight`: 8/9 for a still surface, 1 under more of it, 0 with no
/// fluid). 26.3 and earlier builds used the top of the feet's cell.
pub fn splash_top<W: BlockSource + ?Sized>(world: &W, min: DVec3, max: DVec3, feet: DVec3) -> f64 {
    let cell = contact(world, min, max, feet, false).water_pos.unwrap_or_else(|| feet.floor().as_ivec3());
    f64::from(cell.y) + fluid_of(world, cell).map_or(0.0, |c| f64::from(height(world, cell, c)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::test_util::Grid;

    /// v1.12 Track 7: the splash height is the tracked water cell's
    /// surface: 8/9 up a still source, the whole cell under more water,
    /// and the cell's own height for flowing water; the cell tracked is
    /// the last one the box's bottom reaches, in x, y, z order.
    #[test]
    fn splashes_start_at_the_water_surface() {
        let mut world = Grid::flat(0);
        let p = IVec3::new(0, 4, 0);
        world.set(p, Block::WATER);
        let boxed = |feet: DVec3, h: f64| (feet - DVec3::new(0.125, 0.0, 0.125), feet + DVec3::new(0.125, h, 0.125));
        let feet = DVec3::new(0.5, 4.5, 0.5);
        let (min, max) = boxed(feet, 0.25);
        assert_eq!(contact(&world, min, max, feet, false).water_pos, Some(p));
        assert_eq!(splash_top(&world, min, max, feet), 4.0 + f64::from(8.0f32 / 9.0), "a still source");
        world.set(p + IVec3::Y, Block::WATER);
        assert_eq!(splash_top(&world, min, max, feet), 5.0, "under more water");
        let (min, max) = boxed(feet, 1.0);
        assert_eq!(
            splash_top(&world, min, max, feet),
            5.0 + f64::from(8.0f32 / 9.0),
            "the higher cell is tracked last"
        );
        world.set(p + IVec3::Y, Block::AIR);
        world.set(p, Block(30));
        let low = DVec3::new(0.5, 4.05, 0.5);
        let (min, max) = boxed(low, 0.25);
        assert_eq!(splash_top(&world, min, max, low), 4.0 + f64::from(1.0f32 / 9.0), "water level 7");
        world.set(p, Block::AIR);
        assert_eq!(contact(&world, min, max, low, false).water_pos, None);
        assert_eq!(splash_top(&world, min, max, low), 4.0, "no water: the feet's cell, at height 0");
    }

    #[test]
    fn java_fluid_amounts_and_heights() {
        let water = fluid_at(Block::WATER).unwrap();
        assert_eq!((water.amount, water.source), (8, true));
        assert_eq!(fluid_at(Block(24)).unwrap().amount, 7, "water level 1");
        assert_eq!(fluid_at(Block(30)).unwrap().amount, 1, "water level 7");
        assert_eq!(fluid_at(Block(38)).unwrap().amount, 6, "lava level 2 in Java");
        assert_eq!(fluid_at(Block(40)).unwrap().amount, 2, "lava level 6 in Java");
        let mut world = Grid::flat(0);
        let p = IVec3::new(0, 0, 0);
        world.set(p, Block::WATER);
        assert_eq!(height(&world, p, water), 8.0 / 9.0);
        world.set(p + IVec3::Y, Block::WATER);
        assert_eq!(height(&world, p, water), 1.0);
    }

    #[test]
    fn flow_runs_downhill_from_a_source() {
        let mut world = Grid::flat(0);
        let p = IVec3::new(0, 0, 0);
        world.set(p, Block::WATER);
        world.set(p + IVec3::X, Block(24));
        let f = flow(&world, p + IVec3::X, fluid_at(Block(24)).unwrap());
        // Air on three sides with stone below is level ground: only the
        // source pushes, along +X.
        assert!((f - DVec3::X).length() < 1e-9, "{f:?}");
    }

    #[test]
    fn falling_currents_ignore_ice_block_subclasses_beside_and_above() {
        use crate::world::{
            frosted_ice::frosted_ice, gadgets::PACKED_ICE, ice_blocks::brittle, overworld_blocks::BLUE_ICE,
        };

        let p = IVec3::new(0, 4, 0);
        for falling in [Block::FALLING_WATER, Block::FALLING_LAVA] {
            let cell = fluid_at(falling).unwrap();
            for side in [p + IVec3::X, p + IVec3::X + IVec3::Y] {
                let mut world = Grid::flat(0);
                world.set(p, falling);
                for ice in [Block::ICE].into_iter().chain((0..=3).flat_map(|age| [frosted_ice(age), brittle(age)])) {
                    world.set(side, ice);
                    assert_eq!(flow(&world, p, cell), DVec3::ZERO, "{falling:?} beside {ice:?} at {side}");
                }
                for solid in [Block::STONE, PACKED_ICE, BLUE_ICE] {
                    world.set(side, solid);
                    assert_eq!(flow(&world, p, cell), DVec3::NEG_Y, "{falling:?} beside {solid:?} at {side}");
                }
            }
        }
    }

    /// Java 26.4.1 Fluid.getAABB, AABB.collidedAlongVector and LavaFluid.entityInside.
    #[test]
    fn lava_damage_starts_below_each_surface_even_when_only_the_body_edge_reaches_it() {
        use crate::player::Player;
        use crate::simulation::{player_environment, survival::Vitals};
        use crate::world::{World, chunk::ChunkData, terrain::Generator};
        use std::sync::Arc;

        let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
        world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        let p = IVec3::new(4, 145, 4);
        let lava = [(Block::LAVA, 8), (Block::FALLING_LAVA, 8)]
            .into_iter()
            .chain((1..=7).map(|level| (Block::flowing_lava(level), 8 - level)));
        for (block, amount) in lava {
            world.set_block(p, block);
            let surface = f64::from(145.0_f32 + f32::from(amount) / 9.0);
            for (offset, burns) in [(0.01, false), (0.0, false), (-5.0e-8, false), (-2.0e-7, true), (-0.0001, true)] {
                let player = Player::new(DVec3::new(3.75, surface + offset, 4.5));
                let env = player_environment(&player, &world, 0.0);
                let mut vitals = Vitals::default();
                let hurts = vitals.tick(0.05, &env, false);
                assert_eq!(hurts.lava, if burns { 4.0 } else { 0.0 }, "{block:?} at {offset}");
                assert_eq!(vitals.burning(), burns, "{block:?} at {offset}");
            }
        }
        let mut player = Player::new(DVec3::new(4.5, 145.95, 4.5));
        let (min, max) = player.collision_shape().aabb(player.pos);
        let shallow = world.get_block(p).unwrap();
        assert!(!hits_lava(&world, p, shallow, min, max, DVec3::ZERO));
        world.set_block(p + IVec3::Y, Block::LAVA);
        assert!(hits_lava(&world, p, shallow, min, max, DVec3::ZERO));
        assert!(player.in_lava(&world));
        // The cell scan deflates the horizontal bounds by 1e-5.
        let edge = 4.0 - player.collision_shape().half_width;
        player.pos.x = edge + 0.000_005;
        assert!(!player.in_lava(&world));
        player.pos.x = edge + 0.000_02;
        assert!(player.in_lava(&world));
        player.noclip = true;
        assert!(!player.in_lava(&world));
    }

    #[test]
    fn a_diagonal_sweep_must_be_low_enough_while_it_crosses_the_lava() {
        let mut world = Grid::flat(0);
        let p = IVec3::new(0, 4, 0);
        let shallow = Block::flowing_lava(7);
        world.set(p, shallow);
        let min = DVec3::new(-2.6, 4.9, 0.2);
        let max = min + DVec3::new(0.6, 1.8, 0.6);
        let crosses = |dx| hits_lava(&world, p, shallow, min, max, DVec3::new(dx, -0.9, 0.0));
        assert!(crosses(3.0));
        assert!(!crosses(6.0), "the box leaves the cell before dropping below the surface");
    }

    #[test]
    fn standing_in_a_source_reports_its_depth_and_eyes() {
        let mut world = Grid::flat(0);
        world.set(IVec3::new(0, 0, 0), Block::WATER);
        world.set(IVec3::new(0, 1, 0), Block::WATER);
        let feet = DVec3::new(0.5, 0.0, 0.5);
        let c = contact(
            &world,
            feet - DVec3::new(0.3, 0.0, 0.3),
            feet + DVec3::new(0.3, 1.8, 0.3),
            feet + DVec3::Y * 1.62,
            true,
        );
        assert!((c.water_height - (1.0 + 8.0 / 9.0f32 as f64)).abs() < 1e-6);
        assert!(c.eye_in_water);
        assert!(!c.in_lava());
    }
}
