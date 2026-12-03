use super::*;
use crate::session::placement::PlaceContext;
use crate::world::shape;
use glam::{DVec3, Vec3};

fn none(_: Facing) -> Block {
    Block::AIR
}

/// Every attachment and facing round-trips, is a bell to every property
/// lookup (base, name, item, hardness, POI) and keeps its attachment when
/// turned.
#[test]
fn states_are_bells_with_their_attachment() {
    let floor = Block::BELL;
    for attach in Attach::ALL {
        for facing in Facing::ALL {
            let b = state(attach, facing);
            assert_eq!(decode(b), Some((attach, facing)), "{b:?}");
            assert_eq!(b.base(), Block::BELL);
            assert_eq!(b.name(), floor.name());
            assert_eq!(b.drop(), floor.drop());
            assert_eq!(b.hardness(), floor.hardness());
            assert_eq!(b.oriented(), Some((Block::BELL, facing)));
            assert!(crate::entity::villager::is_poi(b));
            for turn in Facing::ALL {
                assert_eq!(decode(b.with_facing(turn)), Some((attach, turn)), "{b:?} turned {turn:?}");
            }
        }
    }
    let ids: Vec<u16> = (FIRST..=LAST).collect();
    assert_eq!(ids.len(), 12);
    assert!(ids.iter().all(|&id| decode(Block(id)).is_some_and(|(a, _)| a != Attach::Floor)));
}

/// `BellBlock`'s shapes: the bell with a ceiling rod, a bar to one wall
/// (facing it) or between two; the floor's slab across its facing's axis.
#[test]
fn shapes_are_javas() {
    let b = |min: [u8; 3], max: [u8; 3]| Box16 { min, max };
    let body = [b([5, 6, 5], [11, 13, 11]), b([4, 4, 4], [12, 6, 12])];
    let check = |block: Block, bar: Box16| {
        let want: Vec<Box16> = body.iter().copied().chain([bar]).collect();
        assert_eq!(shape::outline(block, none, Block::AIR).as_slice(), want, "{block:?}");
        assert_eq!(shape::collision(block, none, Block::AIR).as_slice(), want, "{block:?}");
    };
    for facing in Facing::ALL {
        check(state(Attach::Ceiling, facing), b([7, 13, 7], [9, 16, 9]));
    }
    check(state(Attach::SingleWall, Facing::North), b([7, 13, 0], [9, 15, 13]));
    check(state(Attach::SingleWall, Facing::South), b([7, 13, 3], [9, 15, 16]));
    check(state(Attach::SingleWall, Facing::East), b([3, 13, 7], [16, 15, 9]));
    check(state(Attach::SingleWall, Facing::West), b([0, 13, 7], [13, 15, 9]));
    check(state(Attach::DoubleWall, Facing::North), b([7, 13, 0], [9, 15, 16]));
    check(state(Attach::DoubleWall, Facing::West), b([0, 13, 7], [16, 15, 9]));
    assert_eq!(
        shape::outline(state(Attach::Floor, Facing::South), none, Block::AIR).as_slice(),
        [b([0, 0, 4], [16, 16, 12])]
    );
    assert_eq!(
        shape::collision(state(Attach::Floor, Facing::East), none, Block::AIR).as_slice(),
        [b([4, 0, 0], [12, 16, 16])]
    );
    // The model: the bar first (Java's baked frame stands in for it), then
    // the body (y 6–13) and lip (y 4–6), which swing.
    let m = shape::item_boxes(state(Attach::Ceiling, Facing::South));
    assert_eq!(m.as_slice()[0], b([7, 13, 7], [9, 16, 9]));
    assert_eq!(m.as_slice()[1], b([5, 6, 5], [11, 13, 11]));
    assert_eq!(m.as_slice()[2], b([4, 4, 4], [12, 6, 12]));
    let body: Vec<bool> = m.as_slice().iter().map(|x| crate::world::bell::is_body(x.min, x.max)).collect();
    assert_eq!(body, [false, true, true]);
    let floor_m = shape::item_boxes(Block::BELL);
    assert!(floor_m.as_slice().contains(&b([5, 6, 5], [11, 13, 11])));
    assert!(floor_m.as_slice().contains(&b([4, 4, 4], [12, 6, 12])));
    let floor_body: Vec<bool> = floor_m.as_slice().iter().map(|x| crate::world::bell::is_body(x.min, x.max)).collect();
    assert_eq!(floor_body, [false, false, false, true, true]);
}

/// v1.3 Track 3 (BLD-05c): `FenceGateBlock.getShape` lowers the selection
/// outline to y 0–13 when beside a wall (`SHAPES_WALL`), while collision stays
/// 0–24 (`SHAPE_COLLISION`).
#[test]
fn fence_gates_lower_their_outline_when_in_a_wall() {
    let b = |min: [u8; 3], max: [u8; 3]| Box16 { min, max };
    let gate_s = Block::from_name("oak fence gate").unwrap();
    let gate_e = gate_s.with_facing(Facing::East);
    let wall = Block::from_name("cobblestone wall").unwrap();
    let none = |_: Facing| Block::AIR;
    assert_eq!(shape::outline(gate_s, none, Block::AIR).as_slice(), [b([0, 0, 6], [16, 16, 10])]);
    assert_eq!(
        shape::outline(gate_s, |f| if f == Facing::East { wall } else { Block::AIR }, Block::AIR).as_slice(),
        [b([0, 0, 6], [16, 13, 10])]
    );
    assert_eq!(
        shape::outline(gate_e, |f| if f == Facing::North { wall } else { Block::AIR }, Block::AIR).as_slice(),
        [b([6, 0, 0], [10, 13, 16])]
    );
    assert_eq!(
        shape::collision(gate_s, |f| if f == Facing::East { wall } else { Block::AIR }, Block::AIR).as_slice(),
        [b([0, 0, 6], [16, 24, 10])]
    );
}

fn ctx(at: IVec3, face: IVec3, facing: Facing) -> PlaceContext {
    PlaceContext {
        clicked: at - face,
        clicked_block: Block::STONE,
        face,
        click: DVec3::splat(0.5),
        at,
        facing,
        look: Vec3::new(facing.offset().x as f32, -0.3, facing.offset().z as f32).normalize(),
        sneaking: false,
    }
}

/// `getStateForPlacement`: tops are floors and undersides ceilings facing
/// the player's way; a side hangs it on that wall facing the wall, between
/// two walls when the opposite side is sturdy, else on the floor or from
/// the ceiling.
#[test]
fn placement_follows_the_clicked_face() {
    let at = IVec3::new(0, 10, 0);
    let grid = |solid: &'static [IVec3]| {
        move |p: IVec3| Some(if solid.contains(&(p - at)) { Block::STONE } else { Block::AIR })
    };
    let place = |solid: &'static [IVec3], face: IVec3, facing| placed(Block::BELL, &ctx(at, face, facing), grid(solid));
    const BELOW: &[IVec3] = &[IVec3::NEG_Y];
    const ABOVE: &[IVec3] = &[IVec3::Y];
    const NORTH: &[IVec3] = &[IVec3::NEG_Z];
    const NORTH_SOUTH: &[IVec3] = &[IVec3::NEG_Z, IVec3::Z];
    const NORTH_BELOW: &[IVec3] = &[IVec3::NEG_Z, IVec3::NEG_Y];
    assert_eq!(place(BELOW, IVec3::Y, Facing::East), Some(Some(state(Attach::Floor, Facing::East))));
    assert_eq!(place(ABOVE, IVec3::NEG_Y, Facing::West), Some(Some(state(Attach::Ceiling, Facing::West))));
    // Clicking the south face of the block to the north.
    assert_eq!(place(NORTH, IVec3::Z, Facing::North), Some(Some(state(Attach::SingleWall, Facing::North))));
    assert_eq!(place(NORTH_SOUTH, IVec3::Z, Facing::North), Some(Some(state(Attach::DoubleWall, Facing::North))));
    // No floor under a top click: nothing.
    assert_eq!(place(&[], IVec3::Y, Facing::East), Some(None));
    // A side click on air (as a replaceable cell): the floor below, if any.
    assert_eq!(place(&[IVec3::NEG_Y], IVec3::Z, Facing::North), Some(Some(state(Attach::Floor, Facing::North))));
    assert_eq!(place(NORTH_BELOW, IVec3::Z, Facing::North), Some(Some(state(Attach::SingleWall, Facing::North))));
    assert_eq!(placed(Block::STONE, &ctx(at, IVec3::Y, Facing::East), grid(BELOW)), None);
}

/// `updateShape`: a bell that loses its support breaks, a double-wall bell
/// losing a wall hangs on the other, a single-wall bell gaining the wall
/// behind it hangs between them.
#[test]
fn neighbours_change_the_attachment() {
    let at = IVec3::ZERO;
    let stone = |solid: Vec<IVec3>| move |p: IVec3| Some(if solid.contains(&p) { Block::STONE } else { Block::AIR });
    let north = IVec3::NEG_Z;
    let south = IVec3::Z;
    let double = state(Attach::DoubleWall, Facing::North);
    assert_eq!(updated(double, at, south, stone(vec![north])), Some(state(Attach::SingleWall, Facing::North)));
    assert_eq!(updated(double, at, north, stone(vec![south])), Some(state(Attach::SingleWall, Facing::South)));
    assert_eq!(updated(double, at, north, stone(vec![north, south])), Some(double));
    let single = state(Attach::SingleWall, Facing::North);
    assert_eq!(updated(single, at, south, stone(vec![north, south])), Some(double));
    assert_eq!(updated(single, at, north, stone(vec![])), None);
    assert_eq!(updated(single, at, IVec3::X, stone(vec![north])), Some(single));
    let ceiling = state(Attach::Ceiling, Facing::East);
    assert_eq!(updated(ceiling, at, IVec3::Y, stone(vec![])), None);
    assert_eq!(updated(ceiling, at, IVec3::Y, stone(vec![IVec3::Y])), Some(ceiling));
    let floor = state(Attach::Floor, Facing::East);
    assert_eq!(updated(floor, at, IVec3::NEG_Y, stone(vec![])), None);
    assert_eq!(updated(floor, at, IVec3::NEG_Y, stone(vec![IVec3::NEG_Y])), Some(floor));
}

/// In the world: breaking a wall a double-wall bell hangs between leaves it
/// on the other; breaking that drops the bell.
#[test]
fn the_world_rehangs_and_drops_bells() {
    use crate::world::{World, chunk::ChunkData, terrain::Generator};
    use std::sync::Arc;
    let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
    w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
    let p = IVec3::new(8, 145, 8);
    w.set_block(p + IVec3::NEG_Z, Block::STONE);
    w.set_block(p + IVec3::Z, Block::STONE);
    w.set_block(p, state(Attach::DoubleWall, Facing::North));
    w.edit(p + IVec3::Z, Block::AIR, true);
    w.settle(p + IVec3::Z);
    assert_eq!(w.get_block(p), Some(state(Attach::SingleWall, Facing::North)));
    w.edit(p + IVec3::NEG_Z, Block::AIR, true);
    w.settle(p + IVec3::NEG_Z);
    assert_eq!(w.get_block(p), Some(Block::AIR));
    assert!(w.drops.iter().any(|(_, s)| s.item == Block::BELL.drop().unwrap()), "{:?}", w.drops);
}

/// `isProperHit`: never the top or bottom or above the beam; a floor bell
/// on its facing's axis, a wall bell across it, a ceiling bell any side.
#[test]
fn proper_hits_follow_the_attachment() {
    let (x, z) = (IVec3::X, IVec3::Z);
    let floor = state(Attach::Floor, Facing::North);
    assert!(proper_hit(floor, z, 0.5) && proper_hit(floor, -z, 0.5) && !proper_hit(floor, x, 0.5));
    assert!(!proper_hit(floor, z, 0.82) && !proper_hit(floor, IVec3::Y, 0.5));
    let wall = state(Attach::SingleWall, Facing::North);
    assert!(proper_hit(wall, x, 0.5) && !proper_hit(wall, z, 0.5));
    let double = state(Attach::DoubleWall, Facing::East);
    assert!(proper_hit(double, z, 0.5) && !proper_hit(double, x, 0.5));
    let ceiling = state(Attach::Ceiling, Facing::South);
    assert!(proper_hit(ceiling, x, 0.5) && proper_hit(ceiling, -z, 0.8));
}
