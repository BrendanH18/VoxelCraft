use super::*;
use crate::content::shulker_box as item;
use crate::item::Item;
use crate::world::terrain::Generator;
use std::sync::Arc;

fn world() -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(42)), Default::default(), 2);
    w.load_test_column(glam::IVec2::ZERO, 0);
    w.set_tile_drops(true);
    w
}

const P: IVec3 = IVec3::new(3, 10, 3);

fn filled(colour: Option<DyeColor>) -> Stack {
    let mut slots = [None; SLOTS];
    slots[0] = Some(Stack::new(Item::DIAMOND, 12));
    slots[26] = Some(Stack::new(Item::APPLE, 3));
    item::with_contents(Stack::new(item::item(colour), 1), &slots)
}

#[test]
fn states_cover_seventeen_colours_and_six_facings() {
    let mut seen = std::collections::BTreeSet::new();
    for colour in std::iter::once(None).chain(DyeColor::ALL.map(Some)) {
        for facing in Dir::ALL {
            let b = block(State { colour, facing });
            assert_eq!(decode(b), Some(State { colour, facing }));
            assert!(seen.insert(b.0));
            assert_eq!(b.base(), item_state(colour));
            assert_eq!(b.drop(), Some(item::item(colour)));
            assert_eq!(b.hardness(), 2.0);
            assert!(b.is_solid());
            assert!(crate::world::chest::is_chest(b));
        }
    }
    assert_eq!(seen.len(), 102);
    assert_eq!((*seen.first().unwrap(), *seen.last().unwrap()), (FIRST, LAST));
    assert_eq!(Block::from_name("red shulker box"), Some(item_state(Some(DyeColor::Red))));
    assert_eq!(Block::from_name("shulker_box"), Some(item_state(None)));
    assert_eq!(Block::creative_palette().filter(|b| owns(b.0)).count(), 17);
    // Drawn as models only: the chunk shape is empty, the outline a cube.
    let b = item_state(None);
    assert!(crate::world::shape::shape(b, |_| Block::AIR, Block::AIR).is_empty());
    assert_eq!(crate::world::shape::outline(b, |_| Block::AIR, Block::AIR).as_slice().len(), 1);
}

#[test]
fn placed_boxes_face_away_from_the_clicked_face() {
    let raw = item_state(Some(DyeColor::Blue));
    assert_eq!(decode(placed(raw, IVec3::NEG_Z).unwrap()).unwrap().facing, Dir::North);
    assert_eq!(decode(placed(raw, IVec3::NEG_Y).unwrap()).unwrap().facing, Dir::Down);
    assert_eq!(decode(placed(raw, IVec3::X).unwrap()).unwrap().colour, Some(DyeColor::Blue));
    assert_eq!(placed(Block::STONE, IVec3::Y), None);
}

#[test]
fn breaking_keeps_contents_on_the_drop_instead_of_spilling() {
    let mut w = world();
    let stack = filled(Some(DyeColor::Lime));
    let b = item_state(Some(DyeColor::Lime));
    w.set_block(P, b);
    w.restore_shulker_box_item(P, &stack);
    assert_eq!(w.chest(P).unwrap().slots, item::contents(&stack));
    // Survival mining: removed, then its loot.
    w.drops.clear();
    w.set_block(P, Block::AIR);
    assert!(w.drops.is_empty(), "the contents never spill");
    w.spill_block(P, b);
    assert_eq!(w.drops, [(P, stack)]);
    // An explosion rolls the drop first and then removes the box.
    w.drops.clear();
    w.set_block(P, b);
    w.restore_shulker_box_item(P, &stack);
    let cells = [P];
    w.detonate(&cells, 4.0, true, true, false);
    assert_eq!(w.drops, [(P, stack)], "shulker box loot has no explosion condition");
    // An empty box drops a plain box.
    w.drops.clear();
    w.set_block(P, b);
    w.set_block(P, Block::AIR);
    w.spill_block(P, b);
    assert_eq!(w.drops, [(P, Stack::new(item::item(Some(DyeColor::Lime)), 1))]);
}

#[test]
fn creative_breaking_drops_only_a_box_that_holds_something() {
    let mut w = world();
    let b = item_state(None);
    w.set_block(P, b);
    w.drops.clear();
    w.set_block(P, Block::AIR);
    w.creative_shulker_box_drop(P, b);
    assert!(w.drops.is_empty());
    w.set_block(P, b);
    w.restore_shulker_box_item(P, &filled(None));
    w.set_block(P, Block::AIR);
    w.creative_shulker_box_drop(P, b);
    assert_eq!(w.drops, [(P, filled(None))]);
    // Unclaimed contents are forgotten next tick.
    w.set_block(P, b);
    w.restore_shulker_box_item(P, &filled(None));
    w.set_block(P, Block::AIR);
    w.clear_removed_shulker_boxes();
    w.drops.clear();
    w.spill_block(P, b);
    assert_eq!(w.drops, [(P, Stack::new(item::item(None), 1))]);
}

#[test]
fn contents_save_and_reload_with_the_chest_table() {
    let mut w = world();
    let stack = filled(Some(DyeColor::Purple));
    w.set_block(P, item_state(Some(DyeColor::Purple)));
    w.restore_shulker_box_item(P, &stack);
    let saved = w.chests_to_string();
    let mut other = world();
    other.set_block(P, item_state(Some(DyeColor::Purple)));
    other.load_chests(&saved);
    assert_eq!(other.chest(P).unwrap().slots, item::contents(&stack));
}

#[test]
fn shulker_boxes_take_no_shulker_box() {
    let mut w = world();
    w.set_block(P, item_state(None));
    w.set_block(P + IVec3::X, Block::CHEST);
    assert!(!w.container_accepts(P, &filled(None)));
    assert!(w.container_accepts(P, &Stack::new(Item::DIAMOND, 1)));
    assert!(w.container_accepts(P + IVec3::X, &filled(None)), "a chest takes a box");
    assert!(!crate::content::bundle::can_fit(&filled(None)));
}

#[test]
fn the_lid_needs_room_and_opens_over_ten_ticks() {
    let mut w = world();
    let up = item_state(None);
    w.set_block(P, up);
    assert!(w.shulker_box_opens(P));
    w.set_block(P + IVec3::Y, Block::STONE);
    assert!(!w.shulker_box_opens(P), "a block on the lid keeps it shut");
    // A box facing east opens past a block on top.
    w.set_block(P, block(State { colour: None, facing: Dir::East }));
    assert!(w.shulker_box_opens(P));
    // A bottom slab doesn't reach the half block above the lid.
    w.set_block(P, up);
    w.set_block(P + IVec3::Y, Block::slab_of(Block::STONE).unwrap());
    assert!(!w.shulker_box_opens(P), "the slab's lower half is in the way");
    w.set_block(P + IVec3::Y, Block::AIR);

    w.set_shulker_viewers(&[P]);
    assert_eq!(w.take_shulker_cues(), [Cue { pos: P, open: true }]);
    for i in 1..=10 {
        w.tick_shulker_boxes();
        assert!((w.shulker_lid(P, 1.0) - (i as f32 * 0.1).min(1.0)).abs() < 1e-5, "tick {i}");
    }
    assert_eq!(w.shulker_lids().next().unwrap().1.status, Status::Opened);
    // Still open with a second viewer; no new sound.
    w.set_shulker_viewers(&[P, P]);
    assert!(w.take_shulker_cues().is_empty());
    w.set_shulker_viewers(&[]);
    assert_eq!(w.take_shulker_cues(), [Cue { pos: P, open: false }]);
    for _ in 0..12 {
        w.tick_shulker_boxes();
    }
    assert_eq!(w.shulker_lid(P, 1.0), 0.0);
    assert_eq!(w.shulker_lids().count(), 0, "shut lids are forgotten");
}

#[test]
fn the_model_lifts_and_turns_its_lid() {
    let s = State { colour: Some(DyeColor::Red), facing: Dir::Up };
    let mut shut = Vec::new();
    quads(s, 0.0, |q| shut.push(q));
    assert_eq!(shut.len(), 12);
    let top = |qs: &[Quad]| qs.iter().flat_map(|q| q.corners).map(|c| c.y).fold(f32::MIN, f32::max);
    assert!((top(&shut) - 1.0).abs() < 1e-5);
    let mut open = Vec::new();
    quads(s, 1.0, |q| open.push(q));
    assert!((top(&open) - 1.5).abs() < 1e-5, "the lid rises half a block");
    // Facing north, the lid lifts toward -Z.
    let mut north = Vec::new();
    quads(State { facing: Dir::North, ..s }, 1.0, |q| north.push(q));
    let low_z = north.iter().flat_map(|q| q.corners).map(|c| c.z).fold(f32::MAX, f32::min);
    assert!((low_z + 0.5).abs() < 1e-5, "{low_z}");
    assert!(pixel(TEX, 4, 4)[3] == 255 && pixel(TEX_END - 1, 8, 8)[3] == 255);
}

#[test]
fn chunk_loads_index_boxes_for_the_renderer() {
    let mut w = world();
    w.set_block(P, item_state(None));
    assert_eq!(w.shulker_boxes_near(P.as_dvec3()).count(), 1);
    assert_eq!(w.shulker_boxes_near(P.as_dvec3() + DVec3::X * 100.0).count(), 0);
    w.unload_test_column(glam::IVec2::ZERO);
    assert_eq!(w.shulker_boxes_near(P.as_dvec3()).count(), 0);
    w.load_test_column(glam::IVec2::ZERO, 0);
    assert_eq!(w.shulker_boxes_near(P.as_dvec3()).count(), 1, "re-indexed from the saved chunk");
}

/// v1.1 Track 5: `ShulkerBoxBlock.getShape` follows the lid
/// (`getBoundingBox`: the cell grown by half the progress), and an opening
/// lid pushes what it sweeps (`moveCollidedEntities`).
#[test]
fn the_shape_grows_with_the_lid_and_the_lid_pushes() {
    let mut w = world();
    w.set_block(P, item_state(None));
    let top = |w: &World| crate::physics::collision_top(w, P).unwrap();
    assert_eq!(top(&w), 1.0);
    w.set_shulker_viewers(&[P]);
    w.tick_shulker_boxes();
    w.tick_shulker_boxes();
    // Two ticks: progress 0.2, the shape half that above the cell.
    assert!((top(&w) - 1.1).abs() < 1e-6, "{}", top(&w));
    // The second tick swept 0.1..0.2 of a block above the lid face (raw
    // progress, as Java's `moveCollidedEntities` passes it).
    let push = &w.shulker_pushes()[0];
    assert!(push.shulker && push.movement == IVec3::Y);
    assert!((push.min.y - (P.y as f64 + 1.1)).abs() < 1e-6 && (push.max.y - (P.y as f64 + 1.2)).abs() < 1e-6);
    // A body standing on the lid is lifted by the slab and 0.01.
    let mut pos = DVec3::new(P.x as f64 + 0.5, P.y as f64 + 1.15, P.z as f64 + 0.5);
    let mut vel = DVec3::ZERO;
    let shape = crate::physics::Shape::new(0.3, 1.8);
    let pushed = crate::world::piston::push_body(
        &w,
        crate::world::piston::PushBody {
            pos: &mut pos,
            vel: &mut vel,
            vel_per_tick: 20.0,
            shape,
            on_ground: Some(true),
            noclip: false,
            step: 0.6,
        },
    );
    assert!(pushed);
    assert!((pos.y - (P.y as f64 + 1.15 + 0.11)).abs() < 1e-6, "{}", pos.y);
    // Open, the box reaches half a block out; a box facing east grows east.
    for _ in 0..10 {
        w.tick_shulker_boxes();
    }
    assert!(w.shulker_pushes().is_empty(), "an open lid pushes nothing");
    assert!((top(&w) - 1.5).abs() < 1e-6);
    let east = P + IVec3::new(0, 0, 4);
    w.set_block(east, block(State { colour: None, facing: Dir::East }));
    w.set_shulker_viewers(&[P, east]);
    for _ in 0..10 {
        w.tick_shulker_boxes();
    }
    // A query wholly in the east neighbour's cell finds the box's lid.
    let mut found = Vec::new();
    let probe = east.as_dvec3() + DVec3::new(1.2, 0.2, 0.2);
    crate::physics::colliders(&w, probe, probe + DVec3::splat(0.1), &mut found);
    let far = found.iter().filter(|c| c.cell == east).map(|c| c.max.x).fold(0.0f64, f64::max);
    assert!((far - (east.x as f64 + 1.5)).abs() < 1e-6, "{found:?}");
    assert!(!crate::physics::no_collision(&w, probe, probe + DVec3::splat(0.1)));
}

/// v1.1 Track 5: `canOpen`'s `level.noCollision` also meets boats and
/// shulkers in the lid's way.
#[test]
fn boats_and_shulkers_on_the_lid_keep_it_shut() {
    let mut w = world();
    w.set_block(P, item_state(None));
    let mut e = crate::entity::Entities::new(1);
    assert!(w.shulker_box_opens_among(P, &e));
    e.spawn(crate::entity::MobKind::Shulker, P.as_dvec3() + DVec3::new(0.5, 1.0, 0.5));
    assert!(w.shulker_box_opens(P), "blocks alone leave room");
    assert!(!w.shulker_box_opens_among(P, &e));
    let mut e = crate::entity::Entities::new(1);
    e.spawn(crate::entity::MobKind::Cow, P.as_dvec3() + DVec3::new(0.5, 1.0, 0.5));
    assert!(w.shulker_box_opens_among(P, &e), "a cow is no obstacle");
    e.spawn_cart(
        crate::entity::minecart::CartKind::Boat { wood: 0, chest: false },
        P.as_dvec3() + DVec3::new(0.5, 1.0, 0.5),
    );
    assert!(!w.shulker_box_opens_among(P, &e));
}

/// v1.10 Track 5 (BLD-05a): `updateAnimation` calls `doNeighborUpdates`
/// four times a cycle: as the lid starts opening and once it is open, as
/// it starts closing and once it is shut.
#[test]
fn a_lid_cycle_has_four_neighbour_update_moments() {
    let mut lid = Lid { status: Status::Opening, ..Default::default() };
    let mut moments = Vec::new();
    for tick in 0..30 {
        if tick == 15 {
            lid.status = Status::Closing;
        }
        let before = lid.status;
        lid.tick();
        if lid.neighbour_update_moment(before) {
            moments.push((tick, lid.status));
        }
    }
    let statuses: Vec<Status> = moments.iter().map(|m| m.1).collect();
    assert_eq!(statuses, [Status::Opening, Status::Opened, Status::Closing, Status::Closed], "{moments:?}");
    assert_eq!((moments[0].0, moments[2].0), (0, 15));
}

/// v1.10 Track 5 (BLD-05a): `getBlockSupportShape`: while its lid isn't
/// shut, a box holds things only by a one-pixel plate on the side away
/// from the lid, so a ladder on its side and a torch on its lid fall as
/// it starts opening, and a lantern hanging under it stays; the box is
/// untouched. Shut, it holds them all.
#[test]
fn an_opening_box_drops_what_its_open_shape_cant_hold() {
    use crate::world::block::Facing;
    use crate::world::mount_states::lantern_block;
    let mut w = world();
    w.set_entity_listeners(true);
    let up = block(State { colour: None, facing: Dir::Up });
    w.set_block(P, up);
    let ladder = Block::LADDER.with_facing(Facing::East);
    let lantern = lantern_block(false, true, false);
    w.set_block(P + IVec3::X, ladder);
    w.set_block(P - IVec3::Y, lantern);
    // Shut, the box is a full support: a change to its cell (here a turn)
    // drops nothing.
    let east = block(State { colour: None, facing: Dir::East });
    w.set_block(P, east);
    w.set_block(P, up);
    assert_eq!(w.get_block(P + IVec3::X), Some(ladder), "a shut box holds a ladder");
    assert_eq!(w.get_block(P - IVec3::Y), Some(lantern));
    w.set_shulker_viewers(&[P]);
    w.take_entity_game_events();
    w.tick_shulker_boxes();
    assert_eq!(w.get_block(P + IVec3::X), Some(Block::AIR), "the side isn't sturdy while open");
    assert_eq!(w.get_block(P - IVec3::Y), Some(lantern), "the plate under it holds the lantern");
    assert_eq!(w.get_block(P), Some(up), "the box is back");
    assert!(w.drops.iter().any(|(_, s)| s.item == crate::item::Item::from_block(Block::LADDER)));
    // UX-02: `destroyBlock`'s level event 2001: its break sound and
    // particles.
    assert_eq!(w.take_break_sounds(), [(P + IVec3::X, ladder)]);
    assert!(
        w.particles.drain().any(|r| matches!(r, crate::particles::Request::Break { cell, .. } if cell == P + IVec3::X))
    );
    let destroyed = w.take_entity_game_events();
    assert!(
        destroyed
            .iter()
            .any(|e| e.event == crate::world::vibration::GameEvent::BlockDestroy
                && e.pos.floor().as_ivec3() == P + IVec3::X),
        "{destroyed:?}"
    );
    // A box facing east keeps its west face's plate: a ladder there stays,
    // one on its south face falls, and that fall's neighbour update leaves
    // the stand-in (an iron trapdoor, which follows power) open.
    let mut w = world();
    w.set_block(P, east);
    // The open shape's stand-in is sturdy only on the plate's face.
    let stand_in = super::open_support(Dir::East);
    assert!(crate::world::mount_states::face_sturdy(stand_in, IVec3::NEG_X));
    assert!(!crate::world::mount_states::face_sturdy(stand_in, IVec3::Z));
    let west = Block::LADDER.with_facing(Facing::West);
    w.set_block(P - IVec3::X, west);
    assert_eq!(w.get_block(P - IVec3::X), Some(west), "the shut box holds it");
    w.set_block(P + IVec3::Z, Block::LADDER.with_facing(Facing::South));
    w.set_shulker_viewers(&[P]);
    w.tick_shulker_boxes();
    assert_eq!(w.get_block(P - IVec3::X), Some(west), "the plate's face is sturdy");
    assert_eq!(w.get_block(P + IVec3::Z), Some(Block::AIR));
}

/// v1.10 Track 5 (UX-02): a block that loses its support breaks as
/// `Block.updateOrDestroy`'s `destroyBlock` does, with level event 2001
/// (its break particles and sound) as well as `block_destroy`: a hanging
/// lantern and a ladder whose block is mined.
#[test]
fn blocks_that_lose_their_support_break_with_effects() {
    use crate::world::block::Facing;
    use crate::world::mount_states::lantern_block;
    let mut w = world();
    w.set_entity_listeners(true);
    let lantern = lantern_block(false, true, false);
    let ladder = Block::LADDER.with_facing(Facing::East);
    w.set_block(P, Block::STONE);
    w.set_block(P - IVec3::Y, lantern);
    w.set_block(P + IVec3::X, ladder);
    w.take_break_sounds();
    w.particles.drain().for_each(drop);
    w.take_entity_game_events();
    w.set_block(P, Block::AIR);
    assert_eq!(w.get_block(P - IVec3::Y), Some(Block::AIR));
    assert_eq!(w.get_block(P + IVec3::X), Some(Block::AIR));
    let mut sounds = w.take_break_sounds();
    sounds.sort_by_key(|(p, _)| (p.x, p.y, p.z));
    assert_eq!(sounds, [(P - IVec3::Y, lantern), (P + IVec3::X, ladder)]);
    let bursts: Vec<IVec3> = w
        .particles
        .drain()
        .filter_map(|r| match r {
            crate::particles::Request::Break { cell, .. } => Some(cell),
            _ => None,
        })
        .collect();
    for cell in [P - IVec3::Y, P + IVec3::X] {
        assert!(bursts.contains(&cell), "{cell} {bursts:?}");
    }
    let events = w.take_entity_game_events();
    for cell in [P - IVec3::Y, P + IVec3::X] {
        assert!(
            events.iter().any(
                |e| e.event == crate::world::vibration::GameEvent::BlockDestroy && e.pos.floor().as_ivec3() == cell
            )
        );
    }
}

/// v1.2 Track 6 (BLD-05a): an open box's outline is its `getShape`, the
/// cell grown toward the lid by half its progress, for the crosshair and
/// the drawn outline; shut, the cell.
#[test]
fn the_outline_grows_with_the_lid() {
    let mut w = world();
    w.set_block(P, item_state(None));
    assert_eq!(w.outline(P), ([0.0; 3], [1.0; 3]));
    w.set_shulker_viewers(&[P]);
    for _ in 0..12 {
        w.tick_shulker_boxes();
    }
    let (lo, hi) = w.outline(P);
    assert_eq!(lo, [0.0; 3]);
    assert!((hi[1] - 1.5).abs() < 1e-6 && hi[0] == 1.0 && hi[2] == 1.0, "{hi:?}");
    // A look down the column from above meets the grown top at 1.5.
    let eye = P.as_dvec3() + DVec3::new(0.5, 3.0, 0.5);
    let (t, normal) = crate::physics::ray_shape(&w, P, eye, DVec3::NEG_Y).unwrap();
    assert!((t - 1.5).abs() < 1e-6 && normal == IVec3::Y, "{t} {normal}");
    // A ray just above the cell but under the lid's reach hits it from the side.
    let side = P.as_dvec3() + DVec3::new(-2.0, 1.25, 0.5);
    assert!(crate::physics::ray_shape(&w, P, side, DVec3::X).is_some());
}

/// v1.12 Track 7 (BLD-05a): the open support shape's stand-in answers
/// every support test as Java's one-pixel plate (`Block.boxZ(16, 0, 1)`
/// turned to the side away from the lid) does: its own face is full,
/// rigid and centred, and no other face is any of them (a pixel-thin rim
/// or nothing at all).
#[test]
fn the_stand_in_supports_as_the_one_pixel_plate_does() {
    use crate::world::mount_states::{face_sturdy, supports_center, supports_rigid};
    for facing in Dir::ALL {
        let stand_in = open_support(facing);
        let plate = -facing.offset();
        for face in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
            assert_eq!(face_sturdy(stand_in, face), face == plate, "{facing:?} {face}");
            assert_eq!(supports_center(stand_in, face), face == plate, "{facing:?} {face}");
        }
        assert_eq!(supports_rigid(stand_in), plate == IVec3::Y, "{facing:?}");
    }
}

/// v1.12 Track 7 (BLD-05a): [`World::support_block`] reads a box whose
/// lid is up, opening or closing as its open support shape, and a shut
/// box, or any other block, as itself.
#[test]
fn support_reads_a_box_open_only_while_its_lid_is_up() {
    let mut w = world();
    let east = block(State { colour: None, facing: Dir::East });
    w.set_block(P, east);
    w.set_block(P - IVec3::Y, Block::STONE);
    assert_eq!(w.support_block(P), Some(east));
    assert_eq!(w.support_block(P - IVec3::Y), Some(Block::STONE));
    w.set_shulker_viewers(&[P]);
    for _ in 0..5 {
        w.tick_shulker_boxes();
    }
    assert_eq!(w.shulker_lids().next().map(|(_, l)| l.status), Some(Status::Opening));
    assert_eq!(w.support_block(P), Some(open_support(Dir::East)), "opening");
    w.set_shulker_viewers(&[]);
    w.tick_shulker_boxes();
    assert_eq!(w.shulker_lids().next().map(|(_, l)| l.status), Some(Status::Closing));
    assert_eq!(w.support_block(P), Some(open_support(Dir::East)), "closing");
    for _ in 0..12 {
        w.tick_shulker_boxes();
    }
    assert_eq!(w.support_block(P), Some(east), "shut");
}
