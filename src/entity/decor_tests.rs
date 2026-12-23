//! Placement, use, breaking and saving of item frames, paintings and
//! armor stands.
use super::*;
use crate::world::{World, terrain::Generator};
use glam::IVec2;
use std::sync::Arc;

const GROUND: i32 = 64;

fn world() -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(3)), Default::default(), 2);
    for x in -1..=1 {
        for z in -1..=1 {
            w.load_test_column(IVec2::new(x, z), GROUND);
        }
    }
    w
}

/// A stone wall along x = 0..8, y = 65..69, its east face open at x = 8.
fn walled() -> World {
    let mut w = world();
    for y in GROUND + 1..GROUND + 5 {
        for z in 0..8 {
            w.set_block(IVec3::new(7, y, z), Block::STONE);
        }
    }
    w
}

fn inventory(item: Item, count: u8) -> Inventory {
    let mut inv = Inventory::default();
    inv.slots[0] = Some(Stack::new(item, count));
    inv
}

/// Looking west at the wall's east face, at height `y`, z = 2.5.
fn aim(y: f64) -> (DVec3, DVec3) {
    (DVec3::new(9.5, y, 2.5), DVec3::NEG_X)
}

#[test]
fn frames_hang_on_solid_faces_hold_and_turn_items_and_pop_them() {
    let w = walled();
    let mut e = Entities::new(1);
    let wall = IVec3::new(7, GROUND + 2, 2);
    // Nothing to hang on in the open air.
    assert_eq!(e.place_decor(&w, Item::ITEM_FRAME, wall + IVec3::X * 3, IVec3::X, 0.0, &[]), Some(None));
    assert_eq!(e.place_decor(&w, Item::STICK, wall, IVec3::X, 0.0, &[]), None);
    let placed = e.place_decor(&w, Item::ITEM_FRAME, wall, IVec3::X, 0.0, &[]);
    assert_eq!(placed, Some(Some(Effect::Placed(Kind::Frame { glow: false }))));
    assert_eq!((e.decor[0].cell, e.decor[0].facing), (wall + IVec3::X, IVec3::X));
    // A second frame on the same face can't overlap it; a floor frame can go up.
    assert_eq!(e.place_decor(&w, Item::GLOW_ITEM_FRAME, wall, IVec3::X, 0.0, &[]), Some(None));
    let floor = IVec3::new(2, GROUND, 2);
    assert!(e.place_decor(&w, Item::GLOW_ITEM_FRAME, floor, IVec3::Y, 0.0, &[]).unwrap().is_some());
    // Its box: 12/16 square, a sixteenth deep, against the wall.
    let (min, max) = e.decor[0].aabb();
    assert!((min - DVec3::new(8.0, 66.125, 2.125)).abs().max_element() < 1e-9, "{min}");
    assert!((max - DVec3::new(8.0625, 66.875, 2.875)).abs().max_element() < 1e-9, "{max}");

    let (eye, dir) = aim(GROUND as f64 + 2.5);
    let mut inv = inventory(Item::DIAMOND, 3);
    assert_eq!(e.use_decor(eye, dir, 3.0, &mut inv, 0, false).map(|u| u.1), Some(Effect::ItemAdded { glow: false }));
    assert_eq!(inv.slots[0].map(|s| s.count), Some(2));
    assert_eq!(e.decor[0].item.map(|s| (s.item, s.count)), Some((Item::DIAMOND, 1)));
    // A full frame turns its item an eighth each click, eight to a turn.
    for turn in 1..=9 {
        assert_eq!(
            e.use_decor(eye, dir, 3.0, &mut inv, 0, false).map(|u| u.1),
            Some(Effect::ItemRotated { glow: false })
        );
        assert_eq!(e.decor[0].rotation, turn % ROTATIONS);
    }
    // A hit pops the item out and leaves the frame; the next breaks it.
    assert_eq!(e.hurt_decor(eye, dir, 3.0, false).map(|h| h.1), Some(Effect::ItemRemoved { glow: false }));
    assert_eq!(e.items.last().map(|i| i.stack.item), Some(Item::DIAMOND));
    assert_eq!(e.hurt_decor(eye, dir, 3.0, false).map(|h| h.1), Some(Effect::Broken(Kind::Frame { glow: false })));
    assert_eq!(e.items.last().map(|i| i.stack.item), Some(Item::ITEM_FRAME));
    assert_eq!(e.decor.len(), 1, "the floor frame stays");
}

#[test]
fn creative_hits_drop_nothing() {
    let w = walled();
    let mut e = Entities::new(1);
    let wall = IVec3::new(7, GROUND + 2, 2);
    e.place_decor(&w, Item::ITEM_FRAME, wall, IVec3::X, 0.0, &[]);
    let (eye, dir) = aim(GROUND as f64 + 2.5);
    let mut inv = inventory(Item::APPLE, 1);
    e.use_decor(eye, dir, 5.0, &mut inv, 0, true);
    assert_eq!(inv.slots[0].map(|s| s.count), Some(1), "creative keeps the item");
    e.hurt_decor(eye, dir, 5.0, true);
    e.hurt_decor(eye, dir, 5.0, true);
    assert!(e.decor.is_empty() && e.items.is_empty());
}

#[test]
fn frames_fall_when_their_wall_goes() {
    let mut w = walled();
    let mut e = Entities::new(1);
    let wall = IVec3::new(7, GROUND + 2, 2);
    e.place_decor(&w, Item::ITEM_FRAME, wall, IVec3::X, 0.0, &[]);
    e.decor[0].item = Some(Stack::new(Item::BREAD, 1));
    w.set_block(wall, Block::AIR);
    // Checked every 100 ticks.
    for _ in 0..99 {
        e.tick_decor(&w);
    }
    assert_eq!(e.decor.len(), 1);
    e.tick_decor(&w);
    assert!(e.decor.is_empty());
    let dropped: Vec<Item> = e.items.iter().map(|i| i.stack.item).collect();
    assert_eq!(dropped, [Item::ITEM_FRAME, Item::BREAD]);
}

#[test]
fn paintings_take_the_largest_placeable_variant_that_fits() {
    let mut w = walled();
    let mut e = Entities::new(7);
    // The open wall is 8 wide and 4 tall: a 4x4 painting fits.
    let clicked = IVec3::new(7, GROUND + 2, 3);
    assert!(e.place_decor(&w, Item::PAINTING, clicked, IVec3::X, 0.0, &[]).unwrap().is_some());
    let Kind::Painting(v) = e.decor[0].kind else { panic!() };
    let (name, width, height, placeable) = PAINTINGS[v as usize];
    assert_eq!((width, height, placeable), (4, 4, true), "{name}");
    let (min, max) = e.decor[0].aabb();
    assert!((max - min - DVec3::new(0.0625, 4.0, 4.0)).abs().max_element() < 1e-9);
    // Every cell behind it is wall.
    assert!(e.decor[0].survives(&Wrapped(&w), &[]));
    // Paintings never go on floors or ceilings.
    assert_eq!(e.place_decor(&w, Item::PAINTING, IVec3::new(2, GROUND, 2), IVec3::Y, 0.0, &[]), Some(None));
    // A one-block niche takes a 1x1 painting.
    let mut e = Entities::new(9);
    for y in GROUND + 1..GROUND + 5 {
        for z in 0..8 {
            w.set_block(IVec3::new(8, y, z), if z == 2 && y == GROUND + 2 { Block::AIR } else { Block::STONE });
        }
    }
    assert!(e.place_decor(&w, Item::PAINTING, IVec3::new(7, GROUND + 2, 2), IVec3::X, 0.0, &[]).unwrap().is_some());
    let Kind::Painting(v) = e.decor[0].kind else { panic!() };
    assert_eq!((PAINTINGS[v as usize].1, PAINTINGS[v as usize].2), (1, 1));
}

#[test]
fn armor_stands_face_the_player_wear_armor_and_break_on_a_double_hit() {
    let mut w = world();
    let mut e = Entities::new(1);
    let ground = IVec3::new(3, GROUND, 3);
    assert_eq!(e.place_decor(&w, Item::ARMOR_STAND, ground, IVec3::NEG_Y, 0.0, &[]), Some(None));
    // A player standing in the spot blocks it.
    let spot = DVec3::new(3.5, GROUND as f64 + 1.0, 3.5);
    assert_eq!(e.place_decor(&w, Item::ARMOR_STAND, ground, IVec3::Y, 0.0, &[spot]), Some(None));
    // Facing back at a player looking (Java yaw) 100 degrees: 100 - 180 = -80, snapped to -90.
    assert!(e.place_decor(&w, Item::ARMOR_STAND, ground, IVec3::Y, 100.0, &[]).unwrap().is_some());
    assert_eq!(e.decor[0].yaw, -90.0);
    assert_eq!(e.decor[0].pos, spot);

    let (eye, dir) = (DVec3::new(3.5, GROUND as f64 + 2.4, 6.0), DVec3::NEG_Z);
    let mut inv = inventory(Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Diamond), 1);
    assert!(matches!(e.use_decor(eye, dir, 4.0, &mut inv, 0, false).map(|u| u.1), Some(Effect::Equipped(_))));
    assert!(inv.slots[0].is_none());
    assert_eq!(
        e.decor[0].armor[ArmorPiece::Chestplate as usize].map(|s| s.item),
        Some(Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Diamond))
    );
    // Other items find no hands to go in.
    let mut stick = inventory(Item::STICK, 1);
    assert_eq!(e.use_decor(eye, dir, 4.0, &mut stick, 0, false).map(|u| u.1), Some(Effect::Refused));
    // Empty-handed at chest height takes the chestplate back.
    let chest = (DVec3::new(3.5, GROUND as f64 + 2.2, 6.0), DVec3::NEG_Z);
    assert!(matches!(e.use_decor(chest.0, chest.1, 4.0, &mut inv, 0, false).map(|u| u.1), Some(Effect::Equipped(_))));
    assert_eq!(inv.slots[0].map(|s| s.item), Some(Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Diamond)));
    e.use_decor(eye, dir, 4.0, &mut inv, 0, false);

    // A first hit wobbles; one within five ticks breaks it.
    assert_eq!(e.hurt_decor(eye, dir, 4.0, false).map(|h| h.1), Some(Effect::Wobbled));
    for _ in 0..6 {
        e.tick_decor(&w);
    }
    assert_eq!(e.hurt_decor(eye, dir, 4.0, false).map(|h| h.1), Some(Effect::Wobbled), "too late: wobbles again");
    e.tick_decor(&w);
    assert_eq!(e.hurt_decor(eye, dir, 4.0, false).map(|h| h.1), Some(Effect::Broken(Kind::Stand)));
    let mut dropped: Vec<Item> = e.items.iter().map(|i| i.stack.item).collect();
    dropped.sort_by_key(|i| i.0);
    let mut expected = vec![Item::ARMOR_STAND, Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Diamond)];
    expected.sort_by_key(|i| i.0);
    assert_eq!(dropped, expected);

    // Stands fall to the ground.
    w.set_block(ground + IVec3::new(2, 3, 0), Block::STONE);
    let mut e = Entities::new(1);
    e.place_decor(&w, Item::ARMOR_STAND, ground + IVec3::new(2, 3, 0), IVec3::Y, 0.0, &[]);
    w.set_block(ground + IVec3::new(2, 3, 0), Block::AIR);
    for _ in 0..60 {
        e.tick_decor(&w);
    }
    assert!((e.decor[0].pos.y - (GROUND as f64 + 1.0)).abs() < 0.01, "{}", e.decor[0].pos);
}

#[test]
fn decorations_save_reload_and_go_to_chunk_storage() {
    let w = walled();
    let mut e = Entities::new(3);
    let wall = IVec3::new(7, GROUND + 2, 2);
    e.place_decor(&w, Item::GLOW_ITEM_FRAME, wall, IVec3::X, 0.0, &[]);
    e.decor[0].item = Some(Stack::new(Item::GOLDEN_APPLE, 1));
    e.decor[0].rotation = 5;
    e.place_decor(&w, Item::PAINTING, IVec3::new(7, GROUND + 3, 6), IVec3::X, 0.0, &[]);
    e.place_decor(&w, Item::ARMOR_STAND, IVec3::new(2, GROUND, 2), IVec3::Y, 33.0, &[]);
    e.decor[2].armor[0] = Some(Stack::new(Item::armor(ArmorPiece::Helmet, ArmorMaterial::Iron), 1));
    let saved = e.decor_to_string();
    let mut other = Entities::new(4);
    other.load_decor(&saved);
    other.load_decor("F,1,2|junk;S,nan,1,2,0,-,-,-,-;P,0,0,0,1,0,no_such_art");
    assert_eq!(other.decor.len(), 3);
    for (a, b) in e.decor.iter().zip(&other.decor) {
        assert_eq!(
            (a.kind, a.cell, a.facing, a.item, a.rotation, a.armor),
            (b.kind, b.cell, b.facing, b.item, b.rotation, b.armor)
        );
        assert!((a.pos - b.pos).length() < 1e-3 && a.yaw == b.yaw);
    }
    // Unloading their chunk stores them; the save still has them.
    let mut w = w;
    w.unload_test_column(IVec2::new(0, 0));
    other.sync_chunk_entities(&mut w);
    assert!(other.decor.is_empty());
    assert_eq!(other.stored_entities(), 3);
    assert_eq!(other.decor_to_string().split(';').count(), 3);
}

#[test]
fn every_painting_has_art_and_the_items_have_recipes() {
    for (v, (name, w, h, _)) in PAINTINGS.iter().enumerate() {
        let (cw, ch) = (*w as usize * 4, *h as usize * 4);
        let colours: std::collections::HashSet<[u8; 3]> =
            (0..cw * ch).map(|i| painting_colour(v as u8, cw, ch, i % cw, i / cw)).collect();
        assert!(colours.len() > 3, "{name} is more than a frame");
    }
    let makes = |item: Item| crate::crafting::recipes().iter().any(|r| r.result.item == item);
    for item in [Item::ITEM_FRAME, Item::GLOW_ITEM_FRAME, Item::PAINTING, Item::ARMOR_STAND] {
        assert!(makes(item), "{}", item.name());
        assert_eq!(Item::from_name(item.name()), Some(item));
        assert!(Item::creative_palette().any(|i| i == item));
    }
    assert_eq!(Item::ARMOR_STAND.max_stack(), 16);
}

#[test]
fn lan_clients_mirror_nearby_decor_and_frame_comparator_output() {
    let w = walled();
    let mut host = Entities::new(1);
    let wall = IVec3::new(7, GROUND + 2, 2);
    host.place_decor(&w, Item::ITEM_FRAME, wall, IVec3::X, 0.0, &[]);
    host.place_decor(&w, Item::PAINTING, wall + IVec3::Z * 3, IVec3::X, 0.0, &[]);
    let (eye, dir) = aim(GROUND as f64 + 2.5);
    let mut inv = inventory(Item::DIAMOND, 1);
    host.use_decor(eye, dir, 3.0, &mut inv, 0, false);
    host.use_decor(eye, dir, 3.0, &mut inv, 0, false);
    // `ItemFrame.getAnalogOutput`: one turn of a held item reads 2.
    let frame = host.decor.iter().find(|d| matches!(d.kind, Kind::Frame { .. })).unwrap();
    let signals: Vec<_> = host.frame_signals().collect();
    assert_eq!(signals, [((frame.cell, frame.facing), 2)]);

    let mut client = Entities::new(2);
    client.place_decor(&w, Item::ITEM_FRAME, wall + IVec3::Z * 5, IVec3::X, 0.0, &[]);
    client.replace_decor(&host.decor_near(eye, 160.0, 256));
    assert_eq!(client.decor, host.decor, "the client's stale frame is replaced");
    assert!(host.decor_near(eye + DVec3::X * 500.0, 160.0, 256).is_empty(), "far decor isn't sent");
}

/// Runs a second of entity updates with `arrow` in flight; the host is far
/// away (and in creative unless `survival`).
fn fly(e: &mut Entities, w: &World, arrow: crate::entity::Arrow, survival: bool) -> Vec<crate::entity::EntityEvent> {
    use crate::entity::{Ctx, PlayerId, Target};
    e.arrows.push(arrow);
    let ctx = Ctx {
        spawn_light: crate::simulation::lighting::SpawnLight::DAY,
        players: vec![Target::new(PlayerId::HOST, DVec3::new(9.5, GROUND as f64 + 1.0, 40.0), survival)],
        daylight: 1.0,
        spawning: false,
        raining: false,
        dimension: crate::world::terrain::Dimension::Overworld,
    };
    (0..20).flat_map(|_| e.update(0.05, w, &ctx)).collect()
}

/// A player's fully drawn arrow from the east, along the aim of [`aim`].
fn arrow_at(y: f64) -> crate::entity::Arrow {
    let (eye, dir) = aim(y);
    crate::entity::Arrow::shot(eye, dir, 1.0, true)
}

#[test]
fn arrows_pop_framed_items_and_break_frames_paintings_and_stands() {
    let w = walled();
    let mut e = Entities::new(1);
    let wall = IVec3::new(7, GROUND + 2, 2);
    e.place_decor(&w, Item::ITEM_FRAME, wall, IVec3::X, 0.0, &[]).unwrap().unwrap();
    let (eye, dir) = aim(GROUND as f64 + 2.5);
    e.use_decor(eye, dir, 3.0, &mut inventory(Item::DIAMOND, 1), 0, false).unwrap();
    // `ItemFrame.hurtServer`: the item pops out and the frame stays; the arrow is gone.
    let events = fly(&mut e, &w, arrow_at(GROUND as f64 + 2.5), true);
    assert!(events.iter().any(|e| matches!(e, crate::entity::EntityEvent::EntityShot { .. })));
    assert!(e.arrows.is_empty());
    assert_eq!((e.decor.len(), e.decor[0].item), (1, None));
    assert_eq!(e.items.iter().map(|i| i.stack.item).collect::<Vec<_>>(), [Item::DIAMOND]);
    // The next arrow breaks the empty frame.
    fly(&mut e, &w, arrow_at(GROUND as f64 + 2.5), true);
    assert!(e.decor.is_empty());
    assert!(e.items.iter().any(|i| i.stack.item == Item::ITEM_FRAME));

    // A painting breaks at once; a creative player's arrow leaves no drop.
    let mut e = Entities::new(1);
    e.place_decor(&w, Item::PAINTING, wall, IVec3::X, 0.0, &[]).unwrap().unwrap();
    fly(&mut e, &w, arrow_at(GROUND as f64 + 2.5), false);
    assert!(e.decor.is_empty() && e.items.is_empty());

    // `ALWAYS_KILLS_ARMOR_STANDS`: one arrow breaks a stand, dropping it and its armor.
    let w = world();
    let mut e = Entities::new(1);
    let ground = IVec3::new(3, GROUND, 2);
    e.place_decor(&w, Item::ARMOR_STAND, ground, IVec3::Y, 0.0, &[]).unwrap().unwrap();
    e.decor[0].armor[1] = Some(Stack::new(Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Iron), 1));
    fly(
        &mut e,
        &w,
        crate::entity::Arrow::shot(DVec3::new(9.5, GROUND as f64 + 1.8, 2.5), DVec3::NEG_X, 1.0, true),
        true,
    );
    assert!(e.decor.is_empty());
    let mut dropped: Vec<Item> = e.items.iter().map(|i| i.stack.item).collect();
    dropped.sort_by_key(|i| i.0);
    let mut expected = vec![Item::ARMOR_STAND, Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Iron)];
    expected.sort_by_key(|i| i.0);
    assert_eq!(dropped, expected);
}

#[test]
fn mob_arrows_spare_decorations_without_mob_griefing_but_still_pop_framed_items() {
    let w = walled();
    let wall = IVec3::new(7, GROUND + 2, 2);
    let skeleton = |y: f64| {
        let mut a = arrow_at(y);
        a.from_player = false;
        a.owner = None;
        a.shooter = Some(9);
        a
    };
    let mut e = Entities::new(1);
    e.villager_griefing = false;
    e.place_decor(&w, Item::PAINTING, wall, IVec3::X, 0.0, &[]).unwrap().unwrap();
    fly(&mut e, &w, skeleton(GROUND as f64 + 2.5), true);
    assert_eq!(e.decor.len(), 1, "BlockAttachedEntity refuses a mob's damage");
    // The refused arrow bounced back off the painting, east, and keeps going.
    assert!(e.arrows.iter().all(|a| a.pos.x > 9.0), "{:?}", e.arrows.iter().map(|a| a.pos).collect::<Vec<_>>());

    let mut e = Entities::new(1);
    e.villager_griefing = false;
    e.place_decor(&w, Item::ITEM_FRAME, wall, IVec3::X, 0.0, &[]).unwrap().unwrap();
    let (eye, dir) = aim(GROUND as f64 + 2.5);
    e.use_decor(eye, dir, 3.0, &mut inventory(Item::DIAMOND, 1), 0, false).unwrap();
    fly(&mut e, &w, skeleton(GROUND as f64 + 2.5), true);
    assert_eq!((e.decor.len(), e.decor[0].item), (1, None), "the item pops out before the griefing check");
}

#[test]
fn piercing_arrows_go_on_through_decorations() {
    // `AbstractArrow.onHitEntity` keeps a piercing arrow for `level + 1` entities.
    let w = world();
    let stands = |level: u8| {
        let mut e = Entities::new(1);
        for x in [3, 5] {
            e.place_decor(&w, Item::ARMOR_STAND, IVec3::new(x, GROUND, 2), IVec3::Y, 0.0, &[]).unwrap().unwrap();
        }
        let mut arrow = crate::entity::Arrow::shot(DVec3::new(9.5, GROUND as f64 + 1.8, 2.5), DVec3::NEG_X, 1.0, true);
        arrow.enchants = crate::enchant::Enchants::NONE.with(crate::enchant::Enchantment::Piercing, level);
        fly(&mut e, &w, arrow, true);
        e.decor.len()
    };
    assert_eq!(stands(0), 1, "a plain arrow stops at the first stand");
    assert_eq!(stands(1), 0, "a piercing arrow breaks both");
}

#[test]
fn arrows_pass_the_vehicle_their_shooter_rides() {
    // `Projectile.canHitEntity`: not the vehicle carrying the arrow's owner.
    let w = world();
    let shot_at_own_boat = |riding: bool| {
        let mut e = Entities::new(1);
        let id = e.spawn_cart(
            crate::entity::minecart::CartKind::Boat { wood: 0, chest: false },
            DVec3::new(3.5, GROUND as f64 + 1.0, 2.5),
        );
        if riding {
            e.minecarts[0].rider = Some(crate::entity::PlayerId::HOST);
        }
        let arrow = crate::entity::Arrow::shot(DVec3::new(3.5, GROUND as f64 + 4.0, 2.5), DVec3::NEG_Y, 1.0, true);
        fly(&mut e, &w, arrow, true);
        e.cart(id).is_some()
    };
    assert!(shot_at_own_boat(true), "the rider's own arrow passes its boat");
    assert!(!shot_at_own_boat(false), "anyone else's breaks it");
}

/// v1.0 Track 8 (BLD-05b): a frame holding a filled map draws Java's map
/// frame and the map's image over the whole face, 1/128 block a pixel,
/// map north at the top and west at the left as seen from the front, a
/// little off the wall, turned by quarter turns with the frame's rotation.
#[test]
fn framed_maps_draw_their_image_at_javas_scale_and_turn() {
    use crate::world::maps::{MapData, MapStorage, rgba};
    use crate::world::terrain::Dimension;
    let mut maps = MapStorage::default();
    let mut data = MapData::fresh(0, 0, 0, Dimension::Overworld, true, false);
    let red = 28 * 4 + 2;
    data.colors[0] = red;
    let stack = maps.create(data, Item::FILLED_MAP);
    let mut d = Decor::new(Kind::Frame { glow: false }, IVec3::new(0, 64, 0), IVec3::Z);
    d.item = Some(stack);
    let red_rgb = &rgba(red)[..3];
    let tile = |d: &Decor, maps: &MapStorage| {
        let mut mesh = EntityMesh::flat();
        build(std::slice::from_ref(d), maps, DVec3::ZERO, &256.0.into(), 1.0, &mut mesh);
        let verts: Vec<_> = mesh.expanded().into_iter().filter(|v| v.color[..3] == *red_rgb).collect();
        let lo = verts.iter().fold(Vec3::splat(f32::MAX), |a, v| a.min(Vec3::from_array(v.pos)));
        let hi = verts.iter().fold(Vec3::splat(f32::MIN), |a, v| a.max(Vec3::from_array(v.pos)));
        (verts.len(), lo, hi)
    };
    let (n, lo, hi) = tile(&d, &maps);
    assert_eq!(n, 6, "one quad for the one red pixel");
    let close = |a: f32, b: f32| (a - b).abs() < 1e-4;
    // Pixel (0, 0): the top-left sixteenth-of-an-eighth of the frame's face.
    assert!(close(lo.x, 0.0) && close(hi.x, 0.0078125), "{lo} {hi}");
    assert!(close(hi.y, 65.0) && close(lo.y, 65.0 - 0.0078125), "{lo} {hi}");
    // 0.4375 + 1/128 from the cell centre toward the wall.
    assert!(close(lo.z, 0.5 - 0.4375 + 0.0078125) && close(hi.z, lo.z), "{lo} {hi}");
    // One quarter turn clockwise: the pixel moves to the top-right corner.
    d.rotation = 1;
    let (_, lo, hi) = tile(&d, &maps);
    assert!(close(hi.x, 1.0) && close(hi.y, 65.0), "{lo} {hi}");
    // Five eighths of a turn: a map turns by quarters only (rotation % 4).
    d.rotation = 5;
    assert_eq!(tile(&d, &maps).1, lo);
    // Without the map's data the frame keeps the item path (no image).
    assert_eq!(tile(&d, &MapStorage::default()).0, 0);
    assert_eq!(framed_maps(std::slice::from_ref(&d)), vec![(stack.map_id.unwrap(), IVec3::new(0, 64, 0), IVec3::Z)]);
}

/// Review fix S5: a framed item is drawn exactly where its frame is: past
/// the frame's 10-chunk tracking range (160 blocks) neither shows.
#[test]
fn a_framed_item_is_culled_with_its_frame() {
    use crate::entity::draw_distance::DrawDistance;
    let w = walled();
    let mut e = Entities::new(1);
    let wall = IVec3::new(7, GROUND + 2, 2);
    e.place_decor(&w, Item::ITEM_FRAME, wall, IVec3::X, 0.0, &[]).unwrap().unwrap();
    e.decor[0].item = Some(Stack::new(Item::DIAMOND, 1));
    let maps = crate::world::maps::MapStorage::default();
    for (far, shown) in [(100.0, true), (170.0, false)] {
        let player = DVec3::new(8.5 + far, f64::from(GROUND) + 2.0, 2.5);
        // Render distance 8 (16 Java chunks): only the tracking range cuts.
        let view = DrawDistance::new(player, 8, 1.0e6, 1.0e6);
        let mut mesh = crate::entity::model::EntityMesh::default();
        build(&e.decor, &maps, player, &view, 1.0, &mut mesh);
        let frame = !mesh.expanded().is_empty();
        let items = framed_items(&e.decor, player, &view).count();
        assert_eq!((frame, items), (shown, usize::from(shown)), "{far} blocks away");
    }
}

/// v1.0 gap Track 2c: a mob's spear stab (`DamageTypes.SPEAR`, in
/// `#can_break_armor_stand`) on an armor stand: nothing without
/// mobGriefing (`ArmorStand.hurtServer` refuses a mob's damage); with it a
/// wobble, and a second hit within five ticks breaks it.
#[test]
fn mob_stabs_wobble_and_break_armor_stands_only_with_mob_griefing() {
    let w = world();
    let mut e = Entities::new(1);
    let ground = IVec3::new(3, GROUND, 3);
    assert!(e.place_decor(&w, Item::ARMOR_STAND, ground, IVec3::Y, 0.0, &[]).unwrap().is_some());
    let source = EventSource::mob(1);
    e.villager_griefing = false;
    e.mob_hurt_decor(0, source);
    assert_eq!((e.decor.len(), e.decor[0].wobble), (1, 0), "refused without mobGriefing");
    e.villager_griefing = true;
    e.mob_hurt_decor(0, source);
    assert_eq!((e.decor.len(), e.decor[0].wobble), (1, WOBBLE_TICKS), "a first hit wobbles");
    e.tick_decor(&w);
    e.mob_hurt_decor(0, source);
    assert!(e.decor.is_empty(), "a second within five ticks breaks it");
    assert!(e.items.iter().any(|i| i.stack.item == Item::ARMOR_STAND));
}

/// v1.0 R15b (AUT-01b): `ArmorStand.hurtServer` for fire. Standing in fire
/// sets a stand alight (8 s) and each tick's `in_fire` takes 0.15 from it;
/// every 20th burning tick `on_fire` takes 4 (`#burns_armor_stands`), each
/// posting `entity_damage`; at half a heart it breaks, dropping only what it
/// wears, posting `entity_die`. A burning stand saves its health and fire,
/// and water puts it out.
#[test]
fn armor_stands_burn_down_in_fire_and_save_their_burns() {
    use crate::world::vibration::GameEvent;
    let mut w = world();
    let cell = IVec3::new(2, GROUND, 2);
    w.set_block(cell, Block::FIRE);
    let mut e = Entities::new(1);
    let mut stand = Decor::dispensed_stand(cell, 0.0);
    let helmet = Item::armor(ArmorPiece::Helmet, ArmorMaterial::Iron);
    stand.armor[ArmorPiece::Helmet as usize] = Some(Stack::new(helmet, 1));
    e.decor.push(stand);
    e.tick_decor(&w);
    assert!(e.decor[0].burning(), "fire sets it alight");
    assert_eq!(e.decor[0].fire, 160);
    assert!((e.decor[0].health - 19.85).abs() < 1e-4, "{}", e.decor[0].health);
    // A save mid-burn keeps its health and fire.
    let saved = e.decor_to_string();
    let mut back = Entities::new(2);
    back.load_decor(&saved);
    assert_eq!((back.decor[0].health, back.decor[0].fire), (e.decor[0].health, e.decor[0].fire));
    // An old record (no health or fire) loads fresh.
    let old: Vec<&str> = saved.split(',').take(9).collect();
    let fresh = Decor::deserialize(&old.join(",")).unwrap();
    assert_eq!((fresh.health, fresh.fire), (STAND_HEALTH, -1));
    let mut ticks = 1;
    while !e.decor.is_empty() && ticks < 400 {
        e.tick_decor(&w);
        ticks += 1;
    }
    assert!(e.decor.is_empty(), "burnt down");
    // Standing in fire re-ignites it to 160 every tick, so every tick's
    // `baseTick` finds the fire at a multiple of 20 and burns 4 off, with
    // 0.15 from the fire itself: 19.85, 15.7, 11.55, 7.4, 3.25, gone.
    assert_eq!(ticks, 6);
    assert_eq!(e.items.len(), 1, "only the helmet drops");
    let events: Vec<_> = e.sculk.events.iter().map(|p| p.1).collect();
    assert!(events.contains(&GameEvent::EntityDamage) && events.last() == Some(&GameEvent::EntityDie), "{events:?}");

    // Water puts a burning stand out.
    let mut e = Entities::new(3);
    let wet = IVec3::new(5, GROUND, 5);
    w.set_block(wet, Block::WATER);
    let mut stand = Decor::dispensed_stand(wet, 0.0);
    stand.fire = 100;
    e.decor.push(stand);
    e.tick_decor(&w);
    assert!(!e.decor[0].burning());
}

/// v1.0 R15b (AUT-04b): `LivingEntity.hurtServer` takes a quarter off a
/// falling anvil's hit (`#damages_helmet`) on a mob with anything on its
/// head; without a head item the whole hit lands.
#[test]
fn falling_anvils_lose_a_quarter_on_mob_heads() {
    use crate::entity::equipment::Slot;
    use crate::simulation::damage::Cause;
    let mut e = Entities::new(5);
    let (bare, capped) = (DVec3::new(2.5, 70.0, 2.5), DVec3::new(6.5, 70.0, 2.5));
    e.spawn(crate::entity::MobKind::Skeleton, bare);
    e.spawn(crate::entity::MobKind::Skeleton, capped);
    let pumpkin = Stack::new(Item::from_block(crate::world::block::Block::CARVED_PUMPKIN), 1);
    e.mobs[1].equipment.set(Slot::Head, Some(pumpkin));
    let before = (e.mobs[0].health, e.mobs[1].health);
    let hits = [(bare.floor().as_ivec3(), 8.0), (capped.floor().as_ivec3(), 8.0)];
    e.falling_block_hits(&hits, Cause::FALLING_ANVIL);
    assert!((before.0 - e.mobs[0].health - 8.0).abs() < 1e-4, "{}", e.mobs[0].health);
    assert!((before.1 - e.mobs[1].health - 6.0).abs() < 1e-4, "{}", e.mobs[1].health);
}

/// R15c (ENV-03): snow growing into a decoration's cell teleports it
/// (`Block.pushEntitiesUp`, `BlockAttachedEntity.setPos`): an item frame's
/// centre stays in its cell, so it stays put; a two-tall painting's centre
/// sits on its top edge, so it moves a block up.
#[test]
fn snow_pushes_hanging_decorations_as_java_teleports_them() {
    let cell = IVec3::new(4, 100, 4);
    let tall = PAINTINGS.iter().position(|&(_, w, h, _)| w == 1 && h == 2).expect("a 1 × 2 painting") as u8;
    let mut e = Entities::new(1);
    e.decor.push(Decor::new(Kind::Painting(tall), cell, IVec3::Z));
    e.decor.push(Decor::new(Kind::Frame { glow: false }, cell + IVec3::X * 3, IVec3::Y));
    let frame_cell = cell + IVec3::X * 3;
    // A layer of snow becoming two (collision 0 → 2 pixels) in each cell.
    e.apply_block_pushes(&[(cell, 0.0, 0.125), (frame_cell, 0.0, 0.125)]);
    assert_eq!(e.decor[0].cell, cell + IVec3::Y, "the painting moves up a block");
    assert_eq!(e.decor[1].cell, frame_cell, "a frame's centre stays in its cell");
    // Snow that doesn't reach the painting's box leaves it.
    e.apply_block_pushes(&[(cell + IVec3::Z, 0.0, 0.125)]);
    assert_eq!(e.decor[0].cell, cell + IVec3::Y);
}

/// `ArmorStandRenderer`'s `CustomHeadLayer`: what isn't armor on a stand's
/// head is drawn on its head part, 23 px up (`ArmorStandArmorModel`), at the
/// stand's own size. A block is 10 px wide there and its centre 4 px above
/// the pivot (`translateToHead`: down -0.25, scale 0.625); a skull stands
/// on the pivot, 9.5 px high.
#[test]
fn a_pumpkin_or_skull_on_an_armor_stand_sits_on_its_head() {
    let skull = crate::world::skulls::item(crate::world::skulls::Kind::Skeleton);
    let pumpkin = Item::from_block(Block::CARVED_PUMPKIN);
    // The part of the item's unit cell each fills, and where that lands.
    for (item, top, low, high) in [(pumpkin, 1.0, 22.0, 32.0), (skull, 0.5, 23.0, 32.5)] {
        let mut stand = Decor::dispensed_stand(IVec3::ZERO, 90.0);
        stand.armor[ArmorPiece::Helmet as usize] = Some(Stack::new(item, 1));
        let feet = Vec3::new(3.0, -1.0, 7.0);
        let mut mesh = EntityMesh::default();
        build_stand(&stand, feet, ([255; 4], 0), &mut mesh);
        let [worn] = mesh.held_items() else { panic!("one worn model, not {}", mesh.held_items().len()) };
        let at = |x, y, z| (worn.transform.transform_point3(Vec3::new(x, y, z)) - feet) * 16.0;
        let (a, b) = (at(0.0, 0.0, 0.0), at(1.0, top, 1.0));
        let (min, max) = (a.min(b), a.max(b));
        assert!((min.y - low).abs() < 0.01 && (max.y - high).abs() < 0.01, "{item:?}: {min} to {max}");
        let centre = (min + max) / 2.0;
        assert!(centre.x.abs() < 0.01 && centre.z.abs() < 0.01, "{item:?}: {centre}");
    }
}

/// A stack's own `equippable` names what a stand shows of it, as it does on
/// a player (`HumanoidArmorLayer.shouldRender`): the material its
/// `asset_id` names, or nothing.
#[test]
fn a_stand_shows_the_material_a_stacks_own_equippable_names() {
    let drawn = |stack: Option<Stack>| {
        let mut stand = Decor::dispensed_stand(IVec3::ZERO, 0.0);
        stand.armor[ArmorPiece::Chestplate as usize] = stack;
        let mut mesh = EntityMesh::flat();
        build_stand(&stand, Vec3::ZERO, ([255; 4], 0), &mut mesh);
        assert!(mesh.held_items().is_empty());
        mesh.iter().map(|v| (v.pos.map(f32::to_bits), v.color)).collect::<Vec<_>>()
    };
    let own = |equippable: &str| {
        let components = serde_json::from_str(&format!(r#"{{"minecraft:equippable":{equippable}}}"#)).unwrap();
        Some(crate::datapack::recipes::with_components(Stack::new(Item::STICK, 1), Some(&components)))
    };
    let bare = drawn(None);
    let diamond = drawn(Some(Stack::new(Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Diamond), 1)));
    assert_ne!(bare, diamond);
    assert_eq!(drawn(own(r#"{"slot":"chest","asset_id":"minecraft:diamond"}"#)), diamond);
    assert_eq!(drawn(own(r#"{"slot":"chest"}"#)), bare);
}
