//! v1.14 Track 1 through the shared session path every adapter calls
//! (desktop, controller, LAN and CLI): torches on walls, pillars on their
//! side, petals and leaf litter, and barrels. The expected states are
//! Java 26.4.1's `StandingAndWallBlockItem`, `WallTorchBlock`,
//! `RotatedPillarBlock`, `SegmentableBlock` and `BarrelBlock`.
use glam::{DVec3, IVec3};
use std::sync::Arc;
use voxelcraft::{
    entity::{Entities, PlayerId},
    inventory::Stack,
    item::Item,
    player::EYE_HEIGHT,
    session::{PlayerSession, interact::UseContext, mining},
    world::{
        World,
        biome_plants::{LEAF_LITTER, WILDFLOWERS},
        block::{Block, Facing},
        chunk::ChunkData,
        nether_biome_blocks::SOUL_TORCH,
        overworld_blocks::{MUDDY_MANGROVE_ROOTS, PINK_PETALS},
        petals, redstone_blocks as r,
        storage::{LevelInfo, Storage},
        terrain::Generator,
        turned_blocks, wall_torches,
    },
};

const WALL: IVec3 = IVec3::new(10, 145, 10);

fn world() -> World {
    let mut w = World::new_remote(Arc::new(Generator::new(7)), 2);
    for c in [IVec3::new(0, 4, 0), IVec3::new(0, 3, 0)] {
        w.receive_chunk(c, Arc::new(ChunkData::Uniform(Block::AIR)));
    }
    w
}

fn session(item: Item, count: u8) -> PlayerSession {
    let mut s = PlayerSession::new(PlayerId::HOST, DVec3::new(4.5, 145., 4.5));
    s.inventory.slots[0] = Some(Stack::new(item, count));
    s
}

/// Looks from `eye` at `point`.
fn aim(s: &mut PlayerSession, eye: DVec3, point: DVec3) {
    let d = (point - eye).normalize();
    s.player.pos = eye - DVec3::Y * EYE_HEIGHT;
    s.player.yaw = d.z.atan2(d.x) as f32;
    s.player.pitch = d.y.asin() as f32;
}

/// Places the held item from `eye` at `point`.
fn place(w: &mut World, s: &mut PlayerSession, eye: DVec3, point: DVec3) -> bool {
    aim(s, eye, point);
    s.place_held(0, w, &[]).is_ok()
}

/// Places against the middle of the side `d` of `at`, looking straight at it.
fn place_on_side(w: &mut World, s: &mut PlayerSession, at: IVec3, d: IVec3) -> bool {
    let face = at.as_dvec3() + DVec3::splat(0.5) + d.as_dvec3() * 0.5;
    place(w, s, face + d.as_dvec3() * 2.0 + DVec3::new(0.0, 0.1, 0.0), face)
}

fn count(s: &PlayerSession) -> u8 {
    s.inventory.get(0).map_or(0, |s| s.count)
}

fn dropped(w: &World, item: Item) -> u32 {
    w.drops.iter().filter(|(_, s)| s.item == item).map(|(_, s)| u32::from(s.count)).sum()
}

const SIDES: [(IVec3, Facing); 4] =
    [(IVec3::NEG_Z, Facing::North), (IVec3::X, Facing::East), (IVec3::Z, Facing::South), (IVec3::NEG_X, Facing::West)];

#[test]
fn torches_go_on_every_side_and_the_floor_and_never_under_a_ceiling() {
    for (item, standing, soul) in [(Block::TORCH, Block::TORCH, false), (SOUL_TORCH, SOUL_TORCH, true)] {
        let mut w = world();
        let mut s = session(Item::from_block(item), 6);
        w.set_block(WALL, Block::STONE);
        for (d, facing) in SIDES {
            assert!(place_on_side(&mut w, &mut s, WALL, d), "{facing:?}");
            assert_eq!(w.get_block(WALL + d), Some(wall_torches::block(soul, facing)));
        }
        // The top holds a standing torch.
        let top = WALL.as_dvec3() + DVec3::new(0.5, 1.0, 0.5);
        assert!(place(&mut w, &mut s, top + DVec3::new(0.2, 2.0, 0.0), top));
        assert_eq!(w.get_block(WALL + IVec3::Y), Some(standing));
        assert_eq!(count(&s), 1);
        // The underside holds none, and there is no wall beside that cell.
        let under = WALL.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        assert!(!place(&mut w, &mut s, under - DVec3::new(0.2, 2.0, 0.0), under));
        assert_eq!(count(&s), 1, "nothing was spent");
        // Light, as the standing torch gives.
        assert_eq!(wall_torches::block(soul, Facing::East).emission(), if soul { 10 } else { 14 });
    }
}

/// `StandingAndWallBlockItem.getPlacementState` tries the look directions
/// nearest first, after the side that was clicked
/// (`BlockPlaceContext.getNearestLookingDirections`), and takes the first
/// that holds a torch.
#[test]
fn the_clicked_side_comes_first_and_then_the_way_the_player_looks() {
    let mut w = world();
    let mut s = session(Item::from_block(Block::TORCH), 8);
    let floor = WALL - IVec3::Y;
    w.set_block(floor, Block::GRASS);
    w.set_block(WALL + IVec3::X, Block::STONE);
    let top = floor.as_dvec3() + DVec3::new(0.6, 1.0, 0.5);
    let level = DVec3::new(-2.0, 1.0, 0.0);
    // The floor was clicked, though the player looks more at the wall.
    assert!(place(&mut w, &mut s, top + level, top));
    assert_eq!(w.get_block(WALL), Some(Block::TORCH));
    // Grass gives way to the torch, so only the look counts.
    w.set_block(WALL, Block::TALL_GRASS);
    assert!(place(&mut w, &mut s, top + level, top));
    assert_eq!(w.get_block(WALL), Some(wall_torches::block(false, Facing::West)));
    w.set_block(WALL, Block::TALL_GRASS);
    assert!(place(&mut w, &mut s, top + DVec3::new(-0.6, 1.5, 0.0), top));
    assert_eq!(w.get_block(WALL), Some(Block::TORCH));
    // The side of a slab holds none; the floor beside it does.
    w.set_block(WALL, Block::AIR);
    w.set_block(WALL + IVec3::X, Block::slab_of(Block::STONE).unwrap());
    let side = (WALL + IVec3::X).as_dvec3() + DVec3::new(0.0, 0.25, 0.5);
    assert!(place(&mut w, &mut s, side + level, side));
    assert_eq!(w.get_block(WALL), Some(Block::TORCH));
}

#[test]
fn a_wall_torch_falls_with_its_wall_and_washes_away() {
    let torch = Item::from_block(Block::TORCH);
    let mut w = world();
    let mut s = session(torch, 4);
    w.set_block(WALL, Block::STONE);
    for (d, _) in SIDES {
        assert!(place_on_side(&mut w, &mut s, WALL, d));
    }
    // The floor under one doesn't hold it, and taking it away changes nothing.
    w.set_block(WALL + IVec3::X - IVec3::Y, Block::STONE);
    w.set_block(WALL + IVec3::X - IVec3::Y, Block::AIR);
    assert_eq!(w.get_block(WALL + IVec3::X), Some(wall_torches::block(false, Facing::East)));
    w.drops.clear();
    w.set_block(WALL, Block::AIR);
    for (d, _) in SIDES {
        assert_eq!(w.get_block(WALL + d), Some(Block::AIR), "{d}");
    }
    assert_eq!(dropped(&w, torch), 4);

    // Water takes the cell and drops what hung or lay there
    // (`#washed_away_by_fluids`).
    let south = petals::block(PINK_PETALS, Facing::South, 3);
    for (washed, drop, n) in [
        (wall_torches::block(false, Facing::East), torch, 1),
        (wall_torches::block(true, Facing::East), Item::from_block(SOUL_TORCH), 1),
        (south, Item::from_block(PINK_PETALS), 3),
    ] {
        let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        w.load_test_column(glam::IVec2::ZERO, 0);
        let at = WALL + IVec3::X;
        w.set_block(WALL, Block::STONE);
        w.set_block(at - IVec3::Y, Block::DIRT);
        // A floor on every side of the source, or it would run to the drop.
        for d in [IVec3::ZERO, IVec3::X, IVec3::Z, IVec3::NEG_Z] {
            w.set_block(at + IVec3::X + d - IVec3::Y, Block::STONE);
        }
        w.set_block(at, washed);
        w.set_block(at + IVec3::X, Block::WATER);
        for _ in 0..40 {
            w.tick_fluids(0.25);
        }
        assert!(w.get_block(at).unwrap().is_water(), "{}", washed.name());
        assert_eq!(dropped(&w, drop), n, "{}", washed.name());
    }
}

/// `PushReaction.POPPED`: a piston that reaches the torch breaks it, and
/// moving the wall away drops it.
#[test]
fn pistons_break_a_wall_torch() {
    let torch = Item::from_block(Block::TORCH);
    let east = (0..6).find(|&f| r::direction(f) == IVec3::X).unwrap();
    for (piston, name) in [(WALL + IVec3::new(0, 0, 1), "into it"), (WALL - IVec3::X, "its wall")] {
        let mut w = world();
        let mut s = session(torch, 1);
        w.set_block(WALL, Block::STONE);
        // On the south side, in front of the first piston.
        assert!(place_on_side(&mut w, &mut s, WALL, IVec3::Z));
        w.drops.clear();
        let piston = if name == "into it" { piston - IVec3::X } else { piston };
        w.set_block(piston, r::piston(east, false, false));
        w.set_block(piston - IVec3::X, r::REDSTONE_BLOCK);
        for _ in 0..8 {
            w.tick_redstone();
        }
        assert_ne!(w.get_block(WALL + IVec3::Z), Some(wall_torches::block(false, Facing::South)), "{name}");
        assert_eq!(dropped(&w, torch), 1, "{name}");
    }
}

#[test]
fn breaking_a_wall_torch_gives_the_torch_and_picking_it_too() {
    for (block, soul) in [(Block::TORCH, false), (SOUL_TORCH, true)] {
        let item = Item::from_block(block);
        let mut w = world();
        let mut s = session(item, 1);
        w.set_block(WALL, Block::STONE);
        assert!(place_on_side(&mut w, &mut s, WALL, IVec3::X));
        let hung = w.get_block(WALL + IVec3::X).unwrap();
        assert_eq!(voxelcraft::session::interact::picked_item(hung), item);
        w.drops.clear();
        s.inventory.slots[0] = None;
        // From above and outside, at the stick by the wall.
        let stick = WALL.as_dvec3() + DVec3::new(1.1, 0.5, 0.5);
        aim(&mut s, stick + DVec3::new(2.0, 0.0, 0.0), stick);
        assert_eq!(s.block_target(&w).map(|(p, _)| p), Some(WALL + IVec3::X));
        let mut e = Entities::new(7);
        let out = s.tick_mining(0, &mut w, &mut e, &Default::default()).unwrap();
        assert!(matches!(out, mining::Outcome::Broken { .. }), "a torch breaks at once: {out:?}");
        assert_eq!(w.get_block(WALL + IVec3::X), Some(Block::AIR));
        let items: u32 = e.items.iter().filter(|i| i.stack.item == item).map(|i| u32::from(i.stack.count)).sum();
        assert_eq!(items + dropped(&w, item), 1, "soul {soul}");
    }
}

#[test]
fn deepslate_and_muddy_roots_lie_along_the_side_they_are_placed_on() {
    for upright in [Block::DEEPSLATE, MUDDY_MANGROVE_ROOTS] {
        let mut w = world();
        let mut s = session(Item::from_block(upright), 8);
        w.set_block(WALL, Block::STONE);
        for (d, _) in SIDES {
            assert!(place_on_side(&mut w, &mut s, WALL, d));
            let axis = if d.x != 0 { 1 } else { 2 };
            assert_eq!(w.get_block(WALL + d), Some(turned_blocks::along(upright, axis)), "{d}");
        }
        let top = WALL.as_dvec3() + DVec3::new(0.5, 1.0, 0.5);
        assert!(place(&mut w, &mut s, top + DVec3::new(1.6, 2.0, 0.0), top));
        assert_eq!(w.get_block(WALL + IVec3::Y), Some(upright));
    }
}

#[test]
fn petals_face_the_player_and_fill_their_cell() {
    for family in [PINK_PETALS, WILDFLOWERS, LEAF_LITTER] {
        let item = Item::from_block(family);
        let mut w = world();
        let mut s = session(item, 8);
        w.set_block(WALL, Block::GRASS);
        w.set_block(WALL + IVec3::X, Block::GRASS);
        let top = WALL.as_dvec3() + DVec3::new(0.5, 1.0, 0.5);
        // Looking north, so the bed faces south.
        let from = top + DVec3::new(0.0, 1.5, 1.5);
        assert!(place(&mut w, &mut s, from, top), "{family:?}");
        let at = WALL + IVec3::Y;
        assert_eq!(w.get_block(at), Some(petals::block(family, Facing::South, 1)));
        // From the other side it keeps its facing, up to four.
        let bed = at.as_dvec3() + DVec3::new(0.75, 0.05, 0.75);
        for amount in 2..=4 {
            assert!(place(&mut w, &mut s, bed + DVec3::new(0.0, 2.0, -1.5), bed), "{family:?} {amount}");
            assert_eq!(w.get_block(at), Some(petals::block(family, Facing::South, amount)));
        }
        assert_eq!(count(&s), 4);
        // A full bed takes no more: the click is on its top, over which
        // nothing holds a flower.
        let spent = place(&mut w, &mut s, bed + DVec3::new(0.0, 2.0, -1.5), bed);
        assert!(!spent, "{family:?}");
        assert_eq!(count(&s), 4);
        // Sneaking never adds to a bed.
        w.set_block(at, petals::block(family, Facing::South, 2));
        s.player.sneaking = true;
        assert!(!place(&mut w, &mut s, bed + DVec3::new(0.0, 2.0, 0.0), bed));
        assert_eq!(w.get_block(at), Some(petals::block(family, Facing::South, 2)));
        s.player.sneaking = false;
        // Every segment drops one.
        w.drops.clear();
        w.set_block(at, petals::block(family, Facing::South, 3));
        w.set_block(WALL, Block::AIR);
        assert_eq!(w.get_block(at), Some(Block::AIR));
        assert_eq!(dropped(&w, item), 3, "{family:?}");
    }
}

/// `FlowerBedBlock.performBonemeal`: one more segment, or a flower popped
/// off a full bed.
#[test]
fn bone_meal_fills_a_flower_bed_and_then_gives_flowers() {
    for family in [PINK_PETALS, WILDFLOWERS] {
        let mut w = world();
        let mut e = Entities::new(7);
        let mut s = session(Item::BONE_MEAL, 8);
        w.set_block(WALL, Block::GRASS);
        let at = WALL + IVec3::Y;
        w.set_block(at, petals::block(family, Facing::East, 2));
        let bed = at.as_dvec3() + DVec3::new(0.5, 0.02, 0.25);
        aim(&mut s, bed + DVec3::new(0.0, 2.0, -0.5), bed);
        assert_eq!(s.block_target(&w).map(|(p, _)| p), Some(at));
        w.drops.clear();
        for amount in [3, 4, 4] {
            s.use_held(0, &mut w, &mut e, &UseContext { sneaking: false, others: &[], spare_block: false }).unwrap();
            assert_eq!(w.get_block(at), Some(petals::block(family, Facing::East, amount)));
        }
        assert_eq!(count(&s), 5);
        let items: u32 = e.items.iter().filter(|i| i.stack.item == Item::from_block(family)).count() as u32;
        assert_eq!(items + dropped(&w, Item::from_block(family)), 1);
    }
}

/// Everything here survives leaving the world, and a barrel somebody was
/// looking into comes back shut once the world sees nobody is there.
#[test]
fn every_new_state_survives_save_and_reload() {
    let mut w = world();
    let mut s = session(Item::from_block(Block::TORCH), 8);
    w.set_block(WALL, Block::STONE);
    for (d, _) in SIDES {
        assert!(place_on_side(&mut w, &mut s, WALL, d));
    }
    s.inventory.slots[0] = Some(Stack::new(Item::from_block(Block::DEEPSLATE), 1));
    w.set_block(WALL + IVec3::Y * 4, Block::STONE);
    assert!(place_on_side(&mut w, &mut s, WALL + IVec3::Y * 4, IVec3::Z));
    let row = IVec3::new(0, 150, 20);
    for id in 32550..=32606 {
        let p = row + IVec3::new(i32::from(id - 32550) % 30, 0, i32::from(id - 32550) / 30 * 3);
        w.set_block(p - IVec3::Y, Block::GRASS);
        if let Some((_, facing)) = wall_torches::state(Block(id)) {
            w.set_block(p - facing.offset(), Block::GRASS);
        }
    }
    let mut kept = Vec::new();
    for id in 32558..=32606 {
        let p = row + IVec3::new(i32::from(id - 32550) % 30, 0, i32::from(id - 32550) / 30 * 3);
        w.set_block(p, Block(id));
        kept.push((p, Block(id)));
    }
    for (d, facing) in SIDES {
        kept.push((WALL + d, wall_torches::block(false, facing)));
    }
    kept.push((WALL + IVec3::new(0, 4, 1), turned_blocks::along(Block::DEEPSLATE, 2)));
    let dir = std::env::temp_dir().join(format!("voxelcraft-hanging-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let storage = Storage::new(&dir);
    storage.save(&LevelInfo { seed: 7, player: None, props: Default::default() }, &w.modified_chunks()).unwrap();
    let mut again = World::new_remote(Arc::new(Generator::new(7)), 2);
    for (pos, data) in storage.load_chunks().unwrap() {
        again.receive_chunk(pos, data);
    }
    std::fs::remove_dir_all(dir).unwrap();
    for (p, b) in kept {
        assert_eq!(again.get_block(p), Some(b), "{p}");
    }
    // Its wall still holds a torch, and only its wall.
    again.set_block(WALL, Block::AIR);
    assert_eq!(again.get_block(WALL + IVec3::X), Some(Block::AIR));
}

/// Every new state, and the state it was turned, hung or thinned from.
fn new_states() -> impl Iterator<Item = (Block, Block)> {
    (32550..=32606).map(|id| (Block(id), Block(id).base()))
}

/// Torches, petals and leaf litter are `noCollision`: everybody walks
/// through them on the ground itself.
#[test]
fn nothing_stands_on_a_torch_or_a_flower_bed() {
    use voxelcraft::physics;
    for (b, _) in new_states().chain([PINK_PETALS, WILDFLOWERS, LEAF_LITTER].map(|b| (b, b))) {
        if wall_torches::state(b).is_none() && petals::state(b).is_none() {
            continue;
        }
        let mut boxes = 0;
        physics::block_collision_boxes(b, |_, _| boxes += 1);
        assert_eq!(boxes, 0, "{b:?} {}", b.name());
        for d in [IVec3::Y, IVec3::NEG_Y, IVec3::X, IVec3::Z] {
            assert!(!voxelcraft::world::mount_states::face_sturdy(b, d), "{b:?} {d}");
            assert!(!voxelcraft::world::mount_states::supports_center(b, d), "{b:?} {d}");
        }
    }
}

/// `FallingBlockEntity.tick`: torches and flower beds have no collision, so
/// sand falls through them to the floor, but they can't be replaced
/// (`canBeReplaced`), so it breaks there and they stay. Leaf litter is
/// `replaceable`. `FallingBlock.isFree` lets no sand start falling into a
/// torch.
#[test]
fn sand_breaks_on_torches_and_flower_beds_and_covers_leaf_litter() {
    let sand = Item::from_block(Block::SAND);
    let copper = voxelcraft::world::copper::block(
        voxelcraft::world::copper::Family::Torch,
        voxelcraft::world::copper::Stage::Unaffected,
        1 + Facing::East as u16,
    );
    for (what, covered) in [
        (wall_torches::block(false, Facing::East), false),
        (wall_torches::block(true, Facing::East), false),
        (copper, false),
        (Block::TORCH, false),
        (SOUL_TORCH, false),
        (Block::POPPY, false),
        (petals::block(PINK_PETALS, Facing::East, 1), false),
        (petals::block(WILDFLOWERS, Facing::North, 4), false),
        (petals::block(LEAF_LITTER, Facing::West, 3), true),
        (Block::TALL_GRASS, true),
    ] {
        let mut w = world();
        let at = WALL + IVec3::X;
        w.set_block(WALL, Block::STONE);
        w.set_block(at - IVec3::Y, Block::GRASS);
        w.set_block(at, what);
        assert_eq!(w.get_block(at), Some(what));
        w.drops.clear();
        w.set_block(at + IVec3::Y * 5, Block::SAND);
        for _ in 0..200 {
            w.tick_falling(0.05);
        }
        assert!(w.falling_blocks().is_empty(), "{}", what.name());
        assert_eq!(w.get_block(at + IVec3::Y), Some(Block::AIR), "{} holds no sand up", what.name());
        assert_eq!(w.get_block(at), Some(if covered { Block::SAND } else { what }), "{}", what.name());
        assert_eq!(dropped(&w, sand), u32::from(!covered), "{}", what.name());
        // Right on top of it, sand only starts to fall into what it can replace.
        w.set_block(at, what);
        w.set_block(at + IVec3::Y, Block::SAND);
        for _ in 0..40 {
            w.tick_falling(0.05);
        }
        assert_eq!(w.get_block(at), Some(if covered { Block::SAND } else { what }), "{}", what.name());
        assert_eq!(w.get_block(at + IVec3::Y), Some(if covered { Block::AIR } else { Block::SAND }), "{}", what.name());
    }
}

/// `FallingBlockEntity` calls `onBrokenAfterFall` for a block that can't
/// take the cell it comes to rest in: an anvil breaks with its sound
/// (level event 1029), and not the one it lands with.
#[test]
fn an_anvil_breaks_with_a_crash_on_a_torch() {
    use voxelcraft::env_cues::Cue;
    for (what, cue) in [(Block::TORCH, Cue::AnvilDestroy), (Block::AIR, Cue::AnvilLand)] {
        let mut w = world();
        let at = WALL + IVec3::Y;
        w.set_block(WALL, Block::STONE);
        w.set_block(at, what);
        w.set_block(at + IVec3::Y * 5, Block::ANVIL);
        for _ in 0..200 {
            w.tick_falling(0.05);
        }
        assert_eq!(w.take_env_cues(), [(at, cue)], "{}", what.name());
    }
}

/// Java has no item of a torch on a wall: `/give` calls it unknown, and
/// none can be put down away from a wall.
#[test]
fn a_wall_torch_is_no_item() {
    for name in ["wall_torch", "minecraft:wall_torch", "soul_wall_torch", "wall torch", "copper_wall_torch"] {
        assert_eq!(Item::from_name(name), None, "{name}");
        assert!(voxelcraft::agent::item_argument::parse(name).is_err(), "{name}");
    }
    for soul in [false, true] {
        let hung = wall_torches::block(soul, Facing::East);
        assert_eq!(Item::from_block(hung.base()).block(), Some(hung.base()));
    }
}

/// A bed has no collision, so a player who stands in its cell is no obstacle.
#[test]
fn a_flower_bed_goes_down_under_a_player() {
    let mut w = world();
    let mut s = session(Item::from_block(PINK_PETALS), 2);
    w.set_block(WALL, Block::GRASS);
    let top = WALL.as_dvec3() + DVec3::new(0.5, 1.0, 0.5);
    s.player.pos = top;
    s.player.yaw = 0.0;
    s.player.pitch = -1.5;
    assert!(s.place_held(0, &mut w, &[]).is_ok());
    assert_eq!(petals::state(w.get_block(WALL + IVec3::Y).unwrap()).map(|p| p.amount), Some(1));
}
