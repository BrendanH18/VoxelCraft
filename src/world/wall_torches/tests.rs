use super::*;
use crate::item::Item;
use crate::world::block::Block;

#[test]
fn a_wall_torch_answers_as_its_standing_torch() {
    for id in FIRST..=LAST {
        let b = Block(id);
        let (soul, facing) = state(b).unwrap();
        let standing = if soul { SOUL_TORCH } else { Block::TORCH };
        assert_eq!(block(soul, facing), b);
        assert_eq!(b.name(), if soul { "soul wall torch" } else { "wall torch" });
        assert_eq!(b.base(), standing);
        assert_eq!(b.drop(), Some(Item::from_block(standing)), "wallVariant keeps the loot table");
        assert_eq!(b.emission(), standing.emission());
        assert_eq!(b.hardness(), standing.hardness());
        assert!(!b.is_solid() && !b.is_opaque());
        assert_eq!(b.with_facing(facing.opposite()), block(soul, facing.opposite()));
    }
    // The name alone is Java's default state.
    assert_eq!(state(Block(FIRST)), Some((false, Facing::North)));
    assert_eq!(state(Block(SOUL_FIRST)), Some((true, Facing::North)));
    assert_eq!(state(Block::TORCH), None);
}

#[test]
fn the_shape_and_the_flame_sit_against_the_wall() {
    // `WallTorchBlock.SHAPES`: `Shapes.rotateHorizontal(Block.boxZ(5, 3, 13, 11, 16))`,
    // the north state's against the wall south of it.
    let north = outline(block(false, Facing::North)).unwrap();
    assert_eq!(north.as_slice(), [b16([5, 3, 11], [11, 13, 16])]);
    let east = outline(block(true, Facing::East)).unwrap();
    assert_eq!(east.as_slice(), [b16([0, 3, 5], [5, 13, 11])]);
    // `WallTorchBlock.animateTick`: 0.27 toward the wall and 0.22 up.
    let near = |a: DVec3, b: DVec3| assert!((a - b).length() < 1e-9, "{a} {b}");
    near(flame_place(Some(Facing::East)), DVec3::new(0.23, 0.92, 0.5));
    near(flame_place(Some(Facing::North)), DVec3::new(0.5, 0.92, 0.77));
    near(flame_place(None), DVec3::new(0.5, 0.7, 0.5));
}

/// `TorchBlock.SHAPE`, `Block.column(4, 0, 10)`, for both torches: the
/// crosshair passes beside the stick to what is behind it.
#[test]
fn a_standing_torch_is_picked_by_its_stick() {
    use crate::world::shape;
    for torch in [Block::TORCH, SOUL_TORCH] {
        let boxes = shape::outline(torch, |_| Block::AIR, Block::AIR);
        assert_eq!(boxes.as_slice(), [b16([6, 0, 6], [10, 10, 10])], "{}", torch.name());
    }
}
