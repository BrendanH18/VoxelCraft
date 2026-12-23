//! v1.14 Track 7: which block covers a view whose eye is inside it
//! (`LevelExtractor.getViewBlockingState`, Java 26.4.1). The camera's near
//! plane is a small rectangle 0.05 blocks ahead of the eye; the first block
//! its bounds reach that `isViewBlocking` there is drawn over the screen.

use glam::{DVec3, IVec3, Vec3};

use super::block::{Block, Facing, RenderKind};
use super::overworld_blocks as ob;
use crate::datapack::game_tags::{self, BlockTag};
use crate::physics::{self, BlockSource};

/// `Camera.PROJECTION_Z_NEAR`.
const NEAR: f32 = 0.05;

/// The block covering the view from `camera` along `forward`, `fov_y`
/// radians high and `aspect` times as wide.
pub fn covering<W: BlockSource + ?Sized>(
    world: &W,
    camera: DVec3,
    forward: Vec3,
    fov_y: f32,
    aspect: f32,
) -> Option<Block> {
    let (min, max) = near_plane(camera, forward, fov_y, aspect);
    let (lo, hi) = (min.floor().as_ivec3(), max.floor().as_ivec3());
    // `BlockPos.betweenClosed`: x fastest, then y, then z.
    for z in lo.z..=hi.z {
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                let p = IVec3::new(x, y, z);
                if let Some(b) = world.block(p).filter(|&b| blocks_view(world, p, b, min, max)) {
                    return Some(b);
                }
            }
        }
    }
    None
}

/// The box around the near plane's four corners (`Frustum.getNearPlaneBounds`).
fn near_plane(camera: DVec3, forward: Vec3, fov_y: f32, aspect: f32) -> (DVec3, DVec3) {
    let f = forward.normalize_or(Vec3::NEG_Z);
    let right = f.cross(Vec3::Y).normalize_or(Vec3::X);
    let up = right.cross(f);
    let height = (fov_y / 2.0).tan() * NEAR;
    let reach = (right * height * aspect).abs() + (up * height).abs();
    let centre = camera + (f * NEAR).as_dvec3();
    (centre - reach.as_dvec3(), centre + reach.as_dvec3())
}

/// `BlockState.isViewBlocking` for a near plane between `min` and `max`.
fn blocks_view<W: BlockSource + ?Sized>(world: &W, p: IVec3, b: Block, min: DVec3, max: DVec3) -> bool {
    if b == Block::AIR || b.is_water() || b.is_lava() {
        return false;
    }
    let meets = |lo: [u8; 3], hi: [u8; 3]| {
        let v = |c: [u8; 3]| p.as_dvec3() + DVec3::from(c.map(|c| f64::from(c) / 16.0));
        v(lo).cmplt(max).all() && v(hi).cmpgt(min).all()
    };
    let shape = || {
        let at = |q: IVec3| world.block(q).unwrap_or(Block::AIR);
        super::shape::shape(b, |side: Facing| at(p + side.offset()), at(p - IVec3::Y))
    };
    // `NEAR_PLANE_INTERSECTS_OUTLINE`: each box of a stair.
    if super::slab_stair_states::stairs(b).is_some() || b.stairs_base().is_some() {
        return shape().as_slice().iter().any(|s| meets(s.min, s.max));
    }
    // `NEAR_PLANE_INTERSECTS_BOUNDS`.
    let base = b.base();
    if b.is_slab()
        || ob::snow_layers(b).is_some()
        || matches!(base, Block::ENCHANTING_TABLE | Block::END_PORTAL_FRAME | Block::STONECUTTER)
    {
        return match shape().bounds() {
            Some(s) => meets(s.min, s.max),
            None => meets([0; 3], [16; 3]),
        };
    }
    suffocates(world, p, b)
}

/// `BlockState.isSuffocating`, which the blocks without a rule of their own
/// cover the view by.
pub fn suffocates<W: BlockSource + ?Sized>(world: &W, p: IVec3, b: Block) -> bool {
    let base = b.base();
    if super::farmland::is_farmland(b) || matches!(base, Block::SOUL_SAND | Block::DIRT_PATH | ob::MUD) {
        return true;
    }
    let never = b.is_leaves()
        || base == Block::GLASS
        || base == super::stone_blocks::TINTED_GLASS
        || base == ob::MANGROVE_ROOTS
        || base == super::redstone_blocks::MOVING
        || b.stained_glass_color().is_some()
        || super::copper::self_culls(b.0);
    if never || b.kind() == RenderKind::Shaped && b.is_glass_pane() {
        return false;
    }
    game_tags::block_or(BlockTag::CausesSuffocation, b, || b.is_solid()) && physics::full_collision(world, p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustc_hash::FxHashMap;

    struct Cells(FxHashMap<IVec3, Block>);
    impl BlockSource for Cells {
        fn block(&self, p: IVec3) -> Option<Block> {
            Some(self.0.get(&p).copied().unwrap_or(Block::AIR))
        }
    }

    fn seen(block: Block, eye: DVec3) -> Option<Block> {
        let world = Cells([(IVec3::ZERO, block)].into_iter().collect());
        covering(&world, eye, Vec3::X, 70f32.to_radians(), 16.0 / 9.0)
    }

    #[test]
    fn a_full_block_covers_the_eye_inside_it_and_glass_does_not() {
        let middle = DVec3::splat(0.5);
        for block in [Block::STONE, Block::SAND, Block::GRAVEL, Block::ICE, Block::SOUL_SAND, ob::MUD, Block::FARMLAND]
        {
            assert_eq!(seen(block, middle), Some(block), "{}", block.name());
            assert_eq!(seen(block, middle + DVec3::Y), None, "{}: above it", block.name());
        }
        for block in [
            Block::AIR,
            Block::WATER,
            Block::GLASS,
            Block::LEAVES,
            Block::TORCH,
            Block::OAK_FENCE,
            super::super::stone_blocks::TINTED_GLASS,
            ob::MANGROVE_ROOTS,
            Block::stained_glass(crate::color::DyeColor::Red),
        ] {
            assert_eq!(seen(block, middle), None, "{}", block.name());
        }
    }

    /// The near plane reaches 0.05 ahead and a little to each side: a block
    /// covers the view just before the eye is in it.
    #[test]
    fn the_near_plane_reaches_the_block_before_the_eye_does() {
        assert_eq!(seen(Block::STONE, DVec3::new(-0.04, 0.5, 0.5)), Some(Block::STONE));
        assert_eq!(seen(Block::STONE, DVec3::new(-0.06, 0.5, 0.5)), None);
        // 0.05 x tan 35 x 16/9 to the side.
        assert_eq!(seen(Block::STONE, DVec3::new(0.5, 0.5, 1.06)), Some(Block::STONE));
        assert_eq!(seen(Block::STONE, DVec3::new(0.5, 0.5, 1.07)), None);
    }

    /// Slabs and snow cover it by their bounds, stairs by each of their
    /// boxes.
    #[test]
    fn partial_blocks_cover_the_view_where_they_are() {
        let slab = Block::slab_of(Block::STONE).unwrap();
        assert_eq!(seen(slab, DVec3::new(0.5, 0.3, 0.5)), Some(slab));
        assert_eq!(seen(slab, DVec3::new(0.5, 0.6, 0.5)), None);
        let snow = ob::snow_layer(3);
        assert_eq!(seen(snow, DVec3::new(0.5, 0.2, 0.5)), Some(snow));
        assert_eq!(seen(snow, DVec3::new(0.5, 0.6, 0.5)), None);
        let stairs = Block::STONE_STAIRS;
        let covered = |x: f64, z: f64| seen(stairs, DVec3::new(x, 0.75, z)).is_some();
        let quarters = [covered(0.2, 0.2), covered(0.8, 0.2), covered(0.2, 0.8), covered(0.8, 0.8)];
        assert_eq!(quarters.iter().filter(|c| **c).count(), 2, "the step's half: {quarters:?}");
        assert!(seen(stairs, DVec3::new(0.5, 0.25, 0.5)).is_some(), "under the step");
    }
}
