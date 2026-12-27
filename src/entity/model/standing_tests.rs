//! v1.14 Track 19: minecarts, frames, paintings, stands and crystals as
//! Java draws them.
use super::*;
use crate::entity::Entities;
use crate::entity::decor::Decor;
use crate::entity::minecart::{CartKind, Minecart};
use crate::world::World;
use crate::world::block::{Block, Facing};
use crate::world::chunk::ChunkData;
use crate::world::terrain::Generator;
use glam::{DVec3, IVec3};
use std::sync::Arc;

/// Five hundred of one kind over the square before the camera.
fn crowd(add: impl Fn(&mut Entities, DVec3)) -> Entities {
    let mut e = Entities::new(1);
    for i in 0..500 {
        add(&mut e, DVec3::new(f64::from(i % 25) * 1.5 - 18.0, 64.0, f64::from(i / 25) * 1.5 + 2.0));
    }
    e
}

#[test]
#[ignore = "a measurement"]
fn time_five_hundred_of_each() {
    let maps = crate::world::maps::MapStorage::default();
    let decor = |line: fn(i32, i32, i32) -> String| {
        crowd(move |e, p| {
            let c = p.floor().as_ivec3();
            e.decor.push(Decor::deserialize(&line(c.x, c.y, c.z)).unwrap());
        })
    };
    let cart = |kind: CartKind| {
        crowd(move |e, p| {
            let id = e.minecarts.len() as u32;
            e.minecarts.push(Minecart::new(id, kind, p));
        })
    };
    let scenes: [(&str, Entities); 7] = [
        ("minecarts", cart(CartKind::Rideable)),
        ("chest minecarts", cart(CartKind::Chest)),
        (
            "end crystals",
            crowd(|e, p| {
                e.crystals.spawn(p, None, true, false);
            }),
        ),
        ("armour stands", decor(|x, y, z| format!("S,{x},{y},{z},0,-,-,-,-"))),
        ("item frames", decor(|x, y, z| format!("F,0,{x},{y},{z},0,0,1,0,-"))),
        ("1x1 paintings", decor(|x, y, z| format!("P,{x},{y},{z},0,1,kebab"))),
        ("4x4 paintings", decor(|x, y, z| format!("P,{x},{y},{z},0,1,pointer"))),
    ];
    for (name, mut e) in scenes {
        let mut best = std::time::Duration::MAX;
        let mut size = (0, 0, 0, 0);
        for round in 0..200 {
            let start = std::time::Instant::now();
            let mesh = e.mesh(&maps, DVec3::new(0.0, 66.0, 0.0), Vec3::Z, 512.0, round as f32 * 0.05, 0.5);
            best = best.min(start.elapsed());
            size = (mesh.boxes().len(), mesh.skinned().len(), mesh.len(), mesh.translucent().len());
        }
        let (boxes, skinned, verts, blended) = size;
        let bytes = boxes * size_of::<BoxInstance>()
            + skinned * size_of::<skins::SkinnedBox>()
            + (verts + blended) * size_of::<EntityVertex>();
        println!(
            "500 {name}: {:.0} us, {boxes} boxes, {skinned} textured, {verts} vertices, {blended} blended, {} KB",
            best.as_secs_f64() * 1e6,
            bytes / 1024
        );
    }
}

/// What [`Entities::settle`] adds to a view of 500 carts on rails, stands
/// and large paintings.
#[test]
#[ignore = "a measurement"]
fn time_settling_five_hundred_of_each() {
    let mut w = World::new_headless(Arc::new(Generator::new(3)), Default::default(), 2);
    for (x, z) in [(-1, 0), (0, 0), (-1, 1), (0, 1)] {
        w.insert_chunk(IVec3::new(x, 2, z), Arc::new(ChunkData::Uniform(Block::AIR)), false);
    }
    let cart = |e: &mut Entities, p: DVec3| {
        let id = e.minecarts.len() as u32;
        e.minecarts.push(Minecart::new(id, CartKind::Rideable, p + DVec3::Y * 0.0625));
    };
    let decor = |e: &mut Entities, line: String| e.decor.push(Decor::deserialize(&line).unwrap());
    let carts = crowd(cart);
    for c in &carts.minecarts {
        w.place_by_command(c.pos.floor().as_ivec3(), Block::RAIL, true);
    }
    let scenes = [
        ("minecarts on rails", carts),
        ("armour stands", crowd(|e, p| decor(e, format!("S,{},{},{},0,-,-,-,-", p.x, p.y, p.z)))),
        (
            "4x4 paintings",
            crowd(|e, p| decor(e, format!("P,{},{},{},0,1,pointer", p.x.floor(), p.y.floor(), p.z.floor()))),
        ),
    ];
    for (name, mut e) in scenes {
        let mut best = std::time::Duration::MAX;
        for _ in 0..200 {
            let start = std::time::Instant::now();
            e.settle(&w, DVec3::new(0.0, 66.0, 0.0), &[], 0.5);
            best = best.min(start.elapsed());
        }
        assert_eq!(e.minecarts.iter().filter(|c| c.rail.is_some()).count(), e.minecarts.len());
        println!("settling 500 {name}: {:.0} us", best.as_secs_f64() * 1e6);
    }
}

/// A little ground at y 139 with nothing over it.
fn world() -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(3)), Default::default(), 2);
    w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
    w
}

/// A rail as `/setblock .. strict` lays it, which doesn't bend to those
/// beside it.
fn rail(w: &mut World, p: IVec3, shape: &str) {
    w.set_block(p - IVec3::Y, Block::STONE);
    w.place_by_command(p, crate::commands::blocks::with_property(Block::RAIL, "shape", shape).unwrap(), true);
}

/// One cart where it stands in `w`, drawn from a few blocks off.
fn drawn(w: &World, cart: Minecart, alpha: f64) -> EntityMesh {
    let mut e = Entities::new(1);
    e.minecarts.push(cart);
    let camera = DVec3::new(3.0, 143.0, 12.0);
    e.settle(w, camera, &[], alpha);
    let maps = crate::world::maps::MapStorage::default();
    std::mem::take(e.mesh(&maps, camera, Vec3::NEG_Z, 128.0, 0.0, alpha))
}

/// The direction in the world of one of the floor's axes: its length, its
/// width or its depth.
fn floor_axis(mesh: &EntityMesh, axis: usize) -> Vec3 {
    let floor = mesh.skinned().iter().find(|b| b.net[0] == 20.0).expect("the floor");
    Vec3::from_array(floor.rows.map(|r| r[axis])).normalize()
}

/// `AbstractMinecartRenderer`: a cart lies along its rails: level and
/// straight, 45 degrees up a slope (Java's own `atan(y) * 73`), and turned
/// half way round a bend.
#[test]
fn a_cart_follows_its_rails() {
    let mut w = world();
    let at = |x: i32| DVec3::new(f64::from(x) + 0.5, 140.0625, 3.5);
    rail(&mut w, IVec3::new(2, 140, 3), "east_west");
    rail(&mut w, IVec3::new(7, 141, 3), "east_west");
    rail(&mut w, IVec3::new(6, 140, 3), "ascending_east");
    rail(&mut w, IVec3::new(10, 140, 3), "south_east");
    let place = |x: i32, up: f64| Minecart::new(1, CartKind::Rideable, at(x) + DVec3::Y * up);
    // The floor's own x runs along the cart, its z through its depth.
    let level = drawn(&w, place(2, 0.0), 1.0);
    assert!(floor_axis(&level, 0).x.abs() > 0.9999, "{}", floor_axis(&level, 0));
    assert!(floor_axis(&level, 2).y.abs() > 0.9999);
    let mut cart = place(6, 0.5);
    cart.pose_on_rail(&w, 1.0);
    let rail = cart.rail.expect("on its rail");
    assert!((rail.front.y - rail.back.y - 0.6).abs() < 1e-6, "{rail:?}");
    let slope = drawn(&w, place(6, 0.5), 1.0);
    let along = floor_axis(&slope, 0);
    let climb = (along.y / along.x).atan().to_degrees();
    assert!((climb - (0.5f32.sqrt().atan() * 73.0)).abs() < 0.01, "{climb} degrees up to the east");
    let bend = drawn(&w, place(10, 0.0), 1.0);
    let along = floor_axis(&bend, 0);
    assert!((along.x.abs() - along.z.abs()).abs() < 1e-3 && along.x * along.z < 0.0, "south to east: {along}");
    // Off its rails it keeps its own way.
    let mut loose = Minecart::new(1, CartKind::Rideable, DVec3::new(4.5, 140.0, 8.5));
    (loose.yaw, loose.previous_yaw) = (0.6, 0.2);
    let along = floor_axis(&drawn(&w, loose, 0.5), 0);
    assert!((along.x.abs() - 0.4f32.cos()).abs() < 1e-3 && (along.z.abs() - 0.4f32.sin()).abs() < 1e-3, "{along}");
}

#[test]
fn blast_rocking_reaches_the_host_and_guest_vehicle_models() {
    let w = world();
    let at = DVec3::new(4.5, 140., 8.5);
    let pose = |cart| drawn(&w, cart, 0.5).skinned().iter().map(|b| b.rows).collect::<Vec<_>>();
    for kind in [CartKind::Rideable, CartKind::Boat { wood: 0, chest: false }, CartKind::Tnt] {
        let mut e = Entities::new(7);
        let id = e.spawn_cart(kind, at);
        // Ordinary vehicles just catch the edge. A TNT cart survives
        // even the full 29 damage at the centre, with its fuse lit.
        let center = if kind == CartKind::Tnt { at } else { at + DVec3::X * 4. };
        e.explode(&w, center, 2.);
        let host = e.minecarts.pop().unwrap();
        let mut guest = Minecart::deserialize(&host.serialize_for_lan()).unwrap();
        let mut row = serde_json::json!({});
        host.write_boat_look(&mut row);
        guest.apply_boat_look(&row);
        let rocked = pose(host);
        assert_ne!(rocked, pose(Minecart::new(id, kind, at)), "{kind:?} should rock");
        assert_eq!(rocked, pose(guest), "{kind:?} should look the same on a guest");
    }
}

/// A hit rocks it about its length: `sin(hurt) * hurt * damage / 10`
/// degrees, the way `hurtDir` says, less each tick.
#[test]
fn a_hit_rocks_a_cart() {
    let mut w = world();
    rail(&mut w, IVec3::new(2, 140, 3), "east_west");
    let hit = |time: u8, damage: f32, back: bool| {
        let mut cart = Minecart::new(1, CartKind::Rideable, DVec3::new(2.5, 140.0625, 3.5));
        (cart.hurt_time, cart.damage, cart.hurt_back) = (time, damage, back);
        let up = floor_axis(&drawn(&w, cart, 0.5), 2);
        up.z.atan2(up.y.abs()).to_degrees() * up.y.signum()
    };
    assert!(hit(0, 40.0, false).abs() < 1e-3);
    let want = 7.5f32.sin() * 7.5 * 39.5 / 10.0;
    assert!((hit(8, 40.0, false).abs() - want.abs()).abs() < 1e-2, "{} for {want}", hit(8, 40.0, false));
    assert!((hit(8, 40.0, true) + hit(8, 40.0, false)).abs() < 1e-3, "the other way");
}

/// Each kind's own block stands in it at three quarters size, its bottom
/// `getDefaultDisplayOffset` over the floor; a command's stands there
/// instead; the block takes the cart's light.
#[test]
fn a_cart_shows_its_block() {
    let w = world();
    let place = |kind| Minecart::new(1, kind, DVec3::new(4.5, 140.0, 8.5));
    let camera = Vec3::new(3.0, 143.0, 12.0);
    let shown = |cart: Minecart| {
        let mesh = drawn(&w, cart, 1.0);
        mesh.placed_blocks().first().map(|b| {
            let low = b.transform.transform_point3(Vec3::new(0.5, 0.0, 0.5)) + camera - Vec3::new(4.5, 140.0, 8.5);
            let high = b.transform.transform_point3(Vec3::new(0.5, 1.0, 0.5)) + camera - Vec3::new(4.5, 140.0, 8.5);
            assert!(low.x.abs() < 0.003 && low.z.abs() < 0.003, "in the middle: {low}");
            assert!((high.y - low.y - 0.75).abs() < 1e-3);
            (b.block, low.y, b.overlay)
        })
    };
    assert_eq!(shown(place(CartKind::Rideable)), None);
    for (kind, block, offset) in [
        (CartKind::Chest, Block::CHEST.with_facing(Facing::North), 8.0f32),
        (CartKind::Hopper, crate::world::redstone_blocks::HOPPER, 1.0),
        (CartKind::Tnt, Block::TNT, 6.0),
        (CartKind::Furnace, Block::FURNACE.with_facing(Facing::North), 6.0),
        (CartKind::CommandBlock, crate::world::command_block::IMPULSE, 6.0),
    ] {
        let (got, low, overlay) = shown(place(kind)).unwrap();
        assert_eq!(got, block, "{kind:?}");
        // 0.375 up, then (offset - 8) sixteenths at three quarters.
        assert!((low - (0.375 + (offset - 8.0) / 16.0 * 0.75)).abs() < 0.003, "{kind:?}: {low}");
        assert_eq!(overlay, Overlay::None);
    }
    let mut lit = place(CartKind::Furnace);
    lit.fuel = 100;
    assert_eq!(shown(lit).unwrap().0, Block::LIT_FURNACE.with_facing(Facing::North));
    let mut dressed = place(CartKind::Chest);
    dressed.set_display(Some(Block::GLOWSTONE), Some(16));
    let (got, low, _) = shown(dressed).unwrap();
    assert!(got == Block::GLOWSTONE && (low - (0.375 + 0.375)).abs() < 0.003, "{low}");
    // `TntMinecartRenderer`: white every other five ticks.
    let mut fused = place(CartKind::Tnt);
    fused.fuse = Some(80);
    assert_eq!(shown(fused).unwrap().2, Overlay::White(1.0));
    let mut fused = place(CartKind::Tnt);
    fused.fuse = Some(75);
    assert_eq!(shown(fused).unwrap().2, Overlay::None);
}

/// `TntRenderer`: white for five ticks in ten from the last, and a third
/// larger over the last ten.
#[test]
fn a_fuse_swells_and_flashes() {
    assert_eq!([0.0, 4.9, 5.0, 9.9, 10.0, 80.0].map(tnt_flashes), [true, true, false, false, true, true]);
    assert_eq!((tnt_swell(10.0), tnt_swell(80.0)), (0.0, 0.0));
    assert!((tnt_swell(0.0) - 0.3).abs() < 1e-6 && (tnt_swell(5.0) - 0.3 / 16.0).abs() < 1e-6);
    let tnt = crate::entity::tnt::PrimedTnt::new(DVec3::ZERO, DVec3::ZERO, 4.0);
    // 80 ticks left, half a tick in: 80.5.
    assert_eq!(tnt.drawn(0.5), (Overlay::White(1.0), 1.0));
}

/// Everything here is lit by where it is, a guest's copies too, which never
/// tick: `Entities::settle` reads the light for each view.
#[test]
fn things_are_lit_where_they_are() {
    let mut w = world();
    w.set_block(IVec3::new(3, 140, 3), Block::GLOWSTONE);
    w.settle_light();
    let mut e = Entities::new(1);
    let lit = DVec3::new(4.5, 140.0, 3.5);
    let dark = DVec3::new(25.5, 140.0, 25.5);
    for p in [lit, dark] {
        e.crystals.spawn(p, None, false, false);
        let c = p.floor().as_ivec3();
        e.replace_decor(&format!(
            "{};S,{},{},{},0,-,-,-,-;F,0,{},{},{},0,0,1,0,-;P,{},{},{},0,1,bouquet",
            e.decor_to_string(),
            p.x,
            p.y,
            p.z,
            c.x,
            c.y,
            c.z,
            c.x,
            c.y,
            c.z
        ));
    }
    e.settle(&w, lit, &[], 1.0);
    let level = |p: DVec3| f32::from(w.block_light(p.floor().as_ivec3())) / 15.0;
    assert_eq!(e.crystals.list[0].light.1, level(lit + DVec3::Y * 1.7));
    assert!(e.crystals.list[0].light.1 > 0.5 && e.crystals.list[1].light.1 == 0.0);
    let glow = e.decor.iter().map(|d| (d.kind, d.block_light)).collect::<Vec<_>>();
    assert_eq!(glow.len(), 6);
    for (i, (kind, light)) in glow.into_iter().enumerate() {
        assert_eq!(light > 0.5, i < 3, "{kind:?}: {light}");
    }
    // A painting's blocks each by the cell in front of them: brighter
    // toward the lamp.
    let mut mesh = EntityMesh::default();
    let maps = crate::world::maps::MapStorage::default();
    let view = crate::entity::draw_distance::DrawDistance::from(128.0);
    crate::entity::decor::build(&e.decor[2..3], &maps, lit + DVec3::Z * 4.0, Vec3::NEG_Z, &view, 1.0, &mut mesh);
    let mut lights = mesh.iter().map(|v| v.torch[0]).collect::<Vec<_>>();
    lights.sort_unstable();
    lights.dedup();
    assert!(lights.len() >= 3, "{lights:?}");
}

#[test]
fn command_stands_draw_their_pose_and_mannequins_draw_the_avatar_and_both_stacks() {
    use crate::entity::decor::{self, Kind};
    use crate::inventory::Stack;
    use crate::item::Item;
    let draw = |d: &Decor| {
        let mut mesh = EntityMesh::default();
        let maps = crate::world::maps::MapStorage::default();
        let view = crate::entity::draw_distance::DrawDistance::from(128.);
        decor::build(std::slice::from_ref(d), &maps, d.pos + DVec3::Z * 4., Vec3::NEG_Z, &view, 1., &mut mesh);
        mesh
    };
    let mut stand = Decor::new(Kind::Stand, IVec3::ZERO, IVec3::Y);
    let options = stand.settings_mut();
    options.show_arms = true;
    options.small = true;
    options.no_plate = true;
    options.hands[0] = Some(Stack::new(Item::STICK, 1));
    let start = draw(&stand);
    assert_eq!(start.skinned().len(), 9, "two arms added, one plate removed");
    assert!(start.skinned().iter().all(|b| b.net[..3] != [12., 1., 12.]));
    let hand = start.held_items()[0].transform;
    stand.settings_mut().joints[2] = [-90., 0., 0.];
    let turned = draw(&stand);
    assert_ne!(turned.held_items()[0].transform, hand);
    let mut avatar = Decor::new(Kind::Mannequin, IVec3::ZERO, IVec3::Y);
    avatar.settings_mut().hands = [Some(Stack::new(Item::BREAD, 1)), Some(Stack::new(Item::STICK, 1))];
    let body = draw(&avatar);
    assert!(!body.is_empty());
    assert_eq!(body.held_items().len(), 2);
    avatar.settings_mut().left_handed = true;
    let left = draw(&avatar);
    assert_ne!(body.held_items()[0].transform, left.held_items()[0].transform);
    assert!(left.held_items().iter().all(|i| i.transform.is_finite()));
}

/// `ItemFrameRenderer`: the block model's faces that show, the board from
/// the mob atlas, a glow frame's never darker than light 5.
#[test]
fn a_frame_is_its_block_model() {
    let draw = |glow: bool, map: bool| {
        let mut out = EntityMesh::default();
        let rel = Vec3::new(0.0, 0.0, -3.0);
        decorations::frame(rel, Quat::IDENTITY, (glow, map), ([0; 4], 17), &mut out);
        out
    };
    let front = |out: &EntityMesh, material: u8| {
        let quads = out.chunks(6).filter(|q| q[0].torch[1] == material);
        let span = quads.map(|q| {
            let p = q.iter().map(|v| Vec3::from_array(v.pos));
            let (lo, hi) = p.fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(p), h.max(p)));
            (lo * 16.0, hi * 16.0)
        });
        span.filter(|(lo, hi)| hi.z - lo.z < 1e-3).collect::<Vec<_>>()
    };
    let out = draw(false, false);
    assert!(out.boxes().is_empty() && out.skinned().is_empty());
    let [(lo, hi)] = front(&out, skins::SKIN_MATERIAL)[..] else { panic!("one board") };
    // Half a pixel off the wall, 10 wide.
    assert!((lo - Vec3::new(-5.0, -5.0, -55.5)).length() < 1e-2 && (hi.x - 5.0).abs() < 1e-2, "{lo} {hi}");
    let rim = front(&out, 2);
    assert_eq!(rim.len(), 4);
    let (lo, hi) = rim.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), (a, b)| (l.min(*a), h.max(*b)));
    assert!((lo - Vec3::new(-6.0, -6.0, -55.0)).length() < 1e-2 && (hi - Vec3::new(6.0, 6.0, -55.0)).length() < 1e-2);
    let rim = front(&draw(false, true), 2);
    let (lo, hi) = rim.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), (a, b)| (l.min(*a), h.max(*b)));
    assert!(lo.x < -7.99 && hi.x > 7.99 && hi.y > 7.99, "a map fills the block: {lo} {hi}");
    assert!(draw(false, false).iter().all(|v| v.torch[0] == 17));
    assert!(draw(true, false).iter().all(|v| v.torch[0] == 5 * 17 && v.light[3] == 0));
}

/// `PaintingRenderer`: the canvas a thirty-second out from the middle of
/// its box, read left to right, one face where every block of it is lit the
/// same and one a block where not, with the board's edges round it.
#[test]
fn a_painting_hangs_as_java_s() {
    let draw = |lights: &dyn Fn(usize, usize) -> [u8; 2]| {
        let mut out = EntityMesh::default();
        decorations::painting(Vec3::new(0.5, 0.0, -4.0), Vec3::Z, 7, (4, 4), lights, &mut out);
        out
    };
    let canvas = |out: &EntityMesh| {
        let front = |q: &&[EntityVertex]| q.iter().all(|v| (v.pos[2] + 4.0 - 0.03125).abs() < 1e-5);
        out.chunks(6).filter(front).map(|q| q.to_vec()).collect::<Vec<_>>()
    };
    let even = draw(&|_, _| [255, 0]);
    let [whole] = &canvas(&even)[..] else { panic!("one face") };
    let [x, y] = skins::ORIGINS[usize::from(skins::PAINTING + 7)].map(f32::from);
    let low = whole.iter().find(|v| v.pos[0] < -1.4 && v.pos[1] < -1.9).unwrap();
    assert!((low.uv[0] - x).abs() < 0.1 && (low.uv[1] - y - 64.0).abs() < 0.1, "{:?}", low.uv);
    let uneven = draw(&|x, _| [255, x as u8]);
    assert_eq!(canvas(&uneven).len(), 16);
    assert!(even.len() < uneven.len() && even.boxes().is_empty());
}

/// `ArmorStandRenderer`: the stand and its plate, square to the world
/// however it faces, its armour on its joints, folded wings, and three
/// degrees of rocking for five ticks after a hit.
#[test]
fn a_stand_is_java_s_and_wears_what_it_is_given() {
    use crate::inventory::Stack;
    use crate::item::{ArmorMaterial, ArmorPiece, Item};
    let draw = |yaw: f32, since: f32, armor: [Option<Stack>; 4]| {
        let mut out = EntityMesh::default();
        let mut stand = Decor::dispensed_stand(IVec3::ZERO, yaw);
        stand.armor = armor;
        decorations::armor_stand(Vec3::new(0.0, 0.0, -3.0), &stand, since, ([255, 0, 0, 0], 0), &mut out);
        out
    };
    let bare = draw(30.0, 9.0, [None; 4]);
    assert!(bare.boxes().is_empty() && bare.is_empty());
    assert_eq!(bare.skinned().len(), 8);
    let plate = |m: &EntityMesh| {
        let b = m.skinned().iter().find(|b| b.net[..3] == [12.0, 1.0, 12.0]).expect("a plate");
        Vec3::from_array(b.rows.map(|r| r[0])).normalize()
    };
    assert!(plate(&bare).x.abs() > 0.9999, "{}", plate(&bare));
    let struck = plate(&draw(30.0, 0.75, [None; 4]));
    assert!((struck.x.abs().acos().to_degrees() - 3.0).abs() < 0.02, "{struck}");
    let piece = |p| Some(Stack::new(Item::armor(p, ArmorMaterial::Iron), 1));
    let mut armor = ArmorPiece::ALL.map(piece);
    let iron = draw(0.0, 9.0, armor);
    // A head; a body and arms; a waist and legs; two boots.
    assert_eq!(iron.len(), (1 + 3 + 3 + 2) * 36);
    assert!(iron.iter().all(|v| v.torch[1] == 3));
    let top = iron.iter().map(|v| v.pos[1]).fold(f32::MIN, f32::max);
    assert!((top - 32.0 / 16.0).abs() < 1e-3, "the helmet, 23 pixels up, 8 high and grown by one: {top}");
    armor[ArmorPiece::Chestplate as usize] = Some(Stack::new(crate::content::elytra::ELYTRA, 1));
    let winged = draw(0.0, 9.0, armor);
    assert_eq!(winged.iter().filter(|v| v.torch[1] == 2).count(), 72, "two wings");
    assert_eq!(winged.iter().filter(|v| v.torch[1] == 3).count(), 6 * 36, "and no chestplate");
}

/// `HumanoidModel.createArmorMeshSet` over `ArmorStandArmorModel`: the
/// armour's boxes hang on the stand's joints where Java's do.
#[test]
fn stand_armour_hangs_on_java_s_joints() {
    let models: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/java/26.4.1/standing_models.json")).unwrap();
    let limbs = decorations::dressed([Quat::IDENTITY; 4]);
    let names = ["head", "body", "right_arm", "left_arm", "right_leg", "left_leg"];
    let mut seen = 0;
    for piece in ["helmet", "chestplate", "leggings", "boots"] {
        for part in models[format!("armor_stand#{piece}")]["parts"].as_array().unwrap() {
            let Some(i) = names.iter().position(|n| part["part"] == *n) else { continue };
            for b in part["boxes"].as_array().unwrap() {
                let n = |v: &serde_json::Value, k: usize| v[k].as_f64().unwrap() as f32;
                let l = &limbs[i];
                let pivot = Vec3::new(n(&part["at"], 0), 24.0 - n(&part["at"], 1), -n(&part["at"], 2));
                assert!((l.pivot - pivot).length() < 1e-5, "{piece} {i}: {} {pivot}", l.pivot);
                let (o, s) = (&b[0], &b[1]);
                let min = [n(o, 0), -n(o, 1) - n(s, 1), -n(o, 2) - n(s, 2)];
                let max = [n(o, 0) + n(s, 0), -n(o, 1), -n(o, 2)];
                assert_eq!((l.min, l.max), (min, max), "{piece} {}", names[i]);
                seen += 1;
            }
        }
    }
    assert_eq!(seen, 1 + 3 + 3 + 2);
}

/// `LeashFeatureRenderer`: two ribbons of 24 pieces, all its slack toward
/// its lower end, taking the light of both ends, and the fence's knot
/// under the higher of them (`LeashKnotRenderer`).
#[test]
fn a_lead_sags_to_its_lower_end() {
    let (a, b) = (Vec3::new(-2.0, 0.0, -5.0), Vec3::new(4.0, 2.0, -5.0));
    let mut out = EntityMesh::default();
    labels::rope(&mut out, a, b, true, [(1.0, 0.0), (0.0, 1.0)]);
    assert_eq!(out.len(), 2 * 24 * 6);
    let middle = out.iter().filter(|v| (v.pos[0] - 1.0).abs() < 1e-3).map(|v| v.pos[1]);
    let (lo, hi) = middle.fold((f32::MAX, f32::MIN), |(l, h), y| (l.min(y), h.max(y)));
    assert!((lo - 0.5).abs() < 1e-4 && (hi - 0.55).abs() < 1e-4, "a quarter of the way up half way along: {lo} {hi}");
    assert!(out.iter().any(|v| v.light[0] == 255 && v.torch[0] == 0), "daylight at the near end");
    assert!(out.iter().any(|v| v.light[0] == 0 && v.torch[0] == 255), "dark sky and a lamp at the far end");
    let [knot] = out.skinned() else { panic!("one knot") };
    assert_eq!(knot.net[..3], [6.0, 8.0, 6.0]);
    let feet = Vec3::from_array(knot.rows.map(|r| r[3]));
    assert!((feet - (b - Vec3::Y * 0.2)).length() < 1e-4, "{feet}");
}

/// `MushroomCowMushroomLayer`: two mushrooms on a grown one's back and one
/// on its head, blocks of its own colour, none on a calf; hurt, they turn
/// red with it, and a glowing one's are outlined.
#[test]
fn a_mooshroom_wears_blocks() {
    let draw = |set: &dyn Fn(&mut Mob)| {
        let mut m = Mob::new(MobKind::Mooshroom, DVec3::new(6.0, 64.0, 0.0), 0.0);
        set(&mut m);
        let mut out = EntityMesh::default();
        build(std::slice::from_ref(&m), DVec3::new(0.0, 65.0, 0.0), Vec3::X, 64.0, 0.4, &mut out);
        out
    };
    let red = draw(&|_| {});
    let blocks = red.placed_blocks();
    assert_eq!(blocks.iter().map(|b| b.block).collect::<Vec<_>>(), [Block::RED_MUSHROOM; 3]);
    // Each stands upright on it: the back is 22 pixels up, the head 25.
    for (b, foot) in blocks.iter().zip([1.35, 1.35, 1.5]) {
        let low = b.transform.transform_point3(Vec3::new(0.5, 0.0, 0.5)) + Vec3::new(-6.0, 1.0, 0.0);
        let high = b.transform.transform_point3(Vec3::new(0.5, 1.0, 0.5)) + Vec3::new(-6.0, 1.0, 0.0);
        assert!((high.y - low.y - 1.0).abs() < 1e-3 && (low.y - foot).abs() < 0.15, "{low} {high}");
        assert!(low.x.abs() < 0.9 && low.z.abs() < 0.3, "{low}");
        assert_eq!(b.overlay, Overlay::None);
    }
    let brown = draw(&|m| m.mooshroom.as_mut().unwrap().brown = true);
    assert!(brown.placed_blocks().iter().all(|b| b.block == Block::BROWN_MUSHROOM));
    assert!(draw(&|m| m.baby = true).placed_blocks().is_empty());
    let hurt = draw(&|m| m.hurt = crate::entity::mob::HURT_TIME);
    assert!(hurt.placed_blocks().iter().all(|b| b.overlay == Overlay::Hurt));
}

/// `GuardianRenderer.renderBeam`: the beam starts at the guardian's eye and
/// goes a block past its target, violet and then yellow, its sheet cut
/// where it repeats, with one flare across its end.
#[test]
fn a_guardian_s_beam_is_java_s() {
    let mut m = Mob::new(MobKind::Guardian, DVec3::new(0.0, 64.0, 6.0), 0.0);
    let draw = |m: &Mob, alpha: f64| {
        let mut out = EntityMesh::default();
        build(std::slice::from_ref(m), DVec3::new(0.0, 65.0, 0.0), Vec3::Z, 64.0, alpha, &mut out);
        assert!(out.boxes().is_empty(), "no plain box");
        out
    };
    let bare = draw(&m, 0.0).len();
    let eye = DVec3::Y * m.shape().height * 0.5;
    let end = DVec3::new(0.0, 64.0, 16.0) + eye;
    let a = m.aquatic.as_mut().unwrap();
    (a.beam, a.charge) = (Some(end), 0.05);
    let out = draw(&m, 0.0);
    let beam = &out[bare..];
    // A tick in: half a sheet along, so 11 blocks take 27.5 sheets in 28.
    assert_eq!(beam.len(), (28 * 2 + 1) * 6);
    assert!(beam.iter().all(|v| v.torch == [255, skins::SKIN_MATERIAL, 0, v.torch[3]] && v.light[3] == 255));
    assert!(beam.iter().all(|v| v.color == [64, 32, 128, 0]), "{:?}", beam[0].color);
    let at = |v: &EntityVertex| DVec3::from(Vec3::from_array(v.pos)) + DVec3::Y * 65.0;
    for v in beam {
        let off = (at(v) - m.pos - eye).with_z(0.0).length();
        assert!((off - 0.2).abs() < 1e-3 || (off - 0.282).abs() < 1e-3, "{off}");
        assert!((5.999..17.001).contains(&at(v).z), "{}", at(v));
    }
    m.aquatic.as_mut().unwrap().charge = 4.0;
    let out = draw(&m, 0.0);
    assert_eq!(out.last().unwrap().color, [255, 223, 64, 0]);
}

/// Second review: `GuardianRenderer.getPosition` takes the target's place
/// part way through the tick, so the beam's end moves as smoothly as they do.
#[test]
fn a_guardian_s_beam_follows_its_target() {
    let mut e = Entities::new(1);
    e.mobs.push(Mob::new(MobKind::Guardian, DVec3::new(0.0, 64.0, 6.0), 0.0));
    let aim = |e: &mut Entities, x: f64| {
        e.snapshot_positions();
        let a = e.mobs[0].aquatic.as_mut().unwrap();
        (a.beam, a.charge) = (Some(DVec3::new(x, 64.0, 16.0)), 0.05);
    };
    let end = |e: &Entities, alpha| aquatic::beam_segment(&e.mobs[0], alpha).unwrap().1.x;
    aim(&mut e, 2.0);
    assert_eq!(end(&e, 0.25), 2.0, "there at once");
    aim(&mut e, 3.0);
    assert_eq!([0.0, 0.25, 1.0].map(|alpha| end(&e, alpha)), [2.0, 2.25, 3.0]);
}

/// Second review: a guest sees what a guardian aims at and how far its
/// charge has come (`DATA_ID_ATTACK_TARGET`, `clientSideAttackTime`).
#[test]
fn a_guest_sees_a_guardian_s_beam() {
    for kind in [MobKind::Guardian, MobKind::ElderGuardian] {
        let mut host = Mob::new(kind, DVec3::new(0.0, 64.0, 6.0), 0.0);
        let mut guest = Mob::new(kind, host.pos, 0.0);
        let end = DVec3::new(1.5, 65.25, 16.0);
        let a = host.aquatic.as_mut().unwrap();
        (a.beam, a.charge) = (Some(end), 1.25);
        let row = |m: &Mob| {
            let mut row = serde_json::json!({});
            m.write_lan_look(&mut row, false);
            row
        };
        guest.apply_lan_look(&row(&host));
        assert_eq!(aquatic::beam_segment(&guest, 1.0).map(|b| b.1), Some(end));
        assert_eq!(guest.guardian_beam_scale(), host.guardian_beam_scale());
        // As it goes on, between the two snapshots.
        host.aquatic.as_mut().unwrap().beam = Some(end + DVec3::X);
        guest.apply_lan_look(&row(&host));
        assert_eq!(aquatic::beam_segment(&guest, 0.5).map(|b| b.1), Some(end + DVec3::X * 0.5));
        host.aquatic.as_mut().unwrap().beam = None;
        assert!(row(&host)["beam"].is_null());
        guest.apply_lan_look(&row(&host));
        assert_eq!(aquatic::beam_segment(&guest, 0.0), None);
    }
}

/// Second review: `ArmorStandModel.setupAnim`: `showArms` is off for every
/// stand placed (`ArmorStand.DEFAULT_SHOW_ARMS`), so its arms are hidden;
/// a chestplate's sleeves are the armour model's own and show.
#[test]
fn a_stand_s_arms_are_hidden() {
    use crate::inventory::Stack;
    use crate::item::{ArmorMaterial, ArmorPiece, Item};
    let draw = |armor: [Option<Stack>; 4]| {
        let mut out = EntityMesh::default();
        let mut stand = Decor::dispensed_stand(IVec3::ZERO, 0.0);
        stand.armor = armor;
        decorations::armor_stand(Vec3::new(0.0, 0.0, -3.0), &stand, 9.0, ([255, 0, 0, 0], 0), &mut out);
        out
    };
    let bare = draw([None; 4]);
    let boxes = |size: [f32; 3]| bare.skinned().iter().filter(|b| b.net[..3] == size).count();
    assert_eq!(boxes([2.0, 12.0, 2.0]), 0, "arms");
    assert_eq!((boxes([2.0, 11.0, 2.0]), boxes([2.0, 7.0, 2.0])), (2, 3), "legs, the neck and two sticks");
    assert_eq!(bare.skinned().len(), 8);
    let mut armor = [None; 4];
    armor[ArmorPiece::Chestplate as usize] =
        Some(Stack::new(Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Iron), 1));
    assert_eq!(draw(armor).len(), 3 * 36, "a body and two sleeves");
}

/// Second review: `EntityRenderer.getBlockLightLevel` gives block light 15 to
/// whatever burns, a mooshroom's mushrooms with the rest of it.
#[test]
fn what_burns_is_lit_fully() {
    let draw = |burning: bool| {
        let mut m = Mob::new(MobKind::Mooshroom, DVec3::new(0.0, 64.0, 4.0), 0.0);
        (m.burning, m.sky_light, m.block_light) = (burning, 0.2, 0.2);
        let mut out = EntityMesh::default();
        build(std::slice::from_ref(&m), DVec3::Y * 65.0, Vec3::Z, 64.0, 1.0, &mut out);
        let mut lights: Vec<_> = out.skinned().iter().map(|b| [b.light[0], b.light[1]]).collect();
        let byte = |v: f32| (v * 255.0).round() as u8;
        lights.extend(out.placed_blocks().iter().map(|b| [byte(b.sky_light), byte(b.block_light)]));
        lights.sort_unstable();
        lights.dedup();
        lights
    };
    assert_eq!((draw(false), draw(true)), (vec![[51, 51]], vec![[51, 255]]));

    let draw = |burning: bool| {
        let look = crate::entity::player_model::PlayerAppearance { burning, ..Default::default() };
        let mut out = EntityMesh::default();
        let player = crate::player::Player::new(DVec3::new(0.0, 64.0, 4.0));
        crate::entity::player_model::build_player(
            &player,
            player.pos,
            DVec3::Y * 65.0,
            (0.2, 0.2),
            0.0,
            look,
            &mut out,
        );
        out.iter().map(|v| v.torch[0]).min()
    };
    assert_eq!((draw(false), draw(true)), (Some(51), Some(255)));
}
