//! v1.14 Track 19: what flies, as a player sees it through
//! [`crate::entity::Entities::mesh`]: Java 26.4.1's models, pictures, sizes
//! and light for arrows, tridents, thrown things, spit, wind charges,
//! rockets, bobbers and experience orbs.

use std::cell::RefCell;
use std::f32::consts::FRAC_PI_4;

use glam::{Affine3A, DVec3, Mat3, Quat, Vec3};

use super::flying::{self, orb_colour};
use super::skins::SkinnedBox;
use super::skins::{self, blended, flying as art};
use super::{EntityMesh, HeldItemModel, MobView};
use crate::entity::draw_distance::DrawDistance;
use crate::entity::projectile::Arrow;
use crate::entity::thrown::{Kind, Thrown};
use crate::entity::{Entities, PlayerId, Rng, XpOrb, bobber, eye, firework, pearl, potion, trident};
use crate::inventory::Stack;
use crate::item::Item;
use crate::potion::Potion;

/// The `i`th of 500 places in front of a camera at the origin looking along
/// -Z.
fn place(i: usize) -> DVec3 {
    DVec3::new((i % 25) as f64 - 12.0, (i / 25 % 5) as f64 * 1.5 - 3.0, -6.0 - (i / 125) as f64 * 3.0)
}

fn heading(i: usize) -> DVec3 {
    let a = i as f64 * 0.7;
    DVec3::new(a.sin(), (a * 1.7).sin() * 0.6, a.cos()).normalize()
}

/// 500 of one kind of thing that flies.
fn crowd(what: &str) -> Entities {
    let mut e = Entities::new(1);
    let mut rng = Rng::new(5);
    let host = PlayerId::HOST;
    for i in 0..500 {
        let (at, dir) = (place(i), heading(i));
        match what {
            "arrows" => e.arrows.push(Arrow::shot(at, dir, 1.0, true)),
            "tridents" => e.tridents.push(trident::Trident::stuck(at, dir, 0)),
            "spit" => e.thrown.push(Thrown::spit(at, at + dir * 8.0, 1, &mut rng)),
            "wind charges" => e.thrown.push(Thrown::launch(Kind::WindCharge, host, at, dir, DVec3::ZERO, &mut rng)),
            "snowballs" => e.thrown.push(Thrown::launch(Kind::Snowball, host, at, dir, DVec3::ZERO, &mut rng)),
            "pearls" => e.pearls.push(pearl::Pearl::thrown(host, at, dir, DVec3::ZERO, &mut rng)),
            "potions" => e.potions.push(potion::ThrownPotion::thrown(Potion::AWKWARD, host, at, dir, DVec3::ZERO)),
            "eyes" => e.eyes.push(eye::EnderEye::signalled(at, at + dir * 40.0, true)),
            "rockets" => e.fireworks.push(firework::Rocket::new(
                at,
                &Stack::new(crate::content::fireworks::FIREWORK_ROCKET, 1),
                None,
                &mut rng,
            )),
            "bobbers" => e.bobbers.push(bobber::Bobber::cast(host, at, dir, 0, 0, &mut rng)),
            "orbs" => e.orbs.push(XpOrb::new(1 + (i as u32 * 7) % 2600, at, &mut rng)),
            _ => unreachable!("{what}"),
        }
    }
    e
}

/// How long the mesh of 500 of each takes to build (`-- --ignored
/// --nocapture`), the fastest of many tries.
#[test]
#[ignore = "a measurement, not a check"]
fn time_to_build_500_of_each() {
    let kinds = [
        "arrows",
        "tridents",
        "spit",
        "wind charges",
        "snowballs",
        "pearls",
        "potions",
        "eyes",
        "rockets",
        "bobbers",
        "orbs",
    ];
    for what in kinds {
        let mut e = crowd(what);
        let mut best = std::time::Duration::MAX;
        let mut sizes = (0, 0, 0, 0, 0);
        for k in 0..400 {
            let start = std::time::Instant::now();
            let mesh = e.mesh(&Default::default(), DVec3::ZERO, Vec3::NEG_Z, 128.0, k as f32 * 0.05, 0.5);
            best = best.min(start.elapsed());
            sizes = (
                mesh.boxes().len(),
                mesh.skinned().len(),
                mesh.len(),
                mesh.translucent().len(),
                mesh.held_items().len(),
            );
        }
        let (boxes, skinned, verts, blended, items) = sizes;
        println!(
            "{what:>12}: {:7.1} us, {boxes} plain boxes, {skinned} textured boxes, {verts} vertices, {blended} blended, {items} items",
            best.as_secs_f64() * 1e6
        );
    }
}

/// The mesh a player at the origin looking along `forward` sees.
fn seen(e: &mut Entities, forward: Vec3) -> &EntityMesh {
    e.mesh(&Default::default(), DVec3::ZERO, forward, 128.0, 0.0, 1.0)
}

fn poison() -> Potion {
    Potion::from_id("poison").unwrap()
}

/// Every way a thing may fly: level, steep, and straight up and down.
const WAYS: [DVec3; 7] = [
    DVec3::new(1.0, 0.0, 0.0),
    DVec3::new(0.0, 0.0, 1.0),
    DVec3::new(-0.6, 0.0, -0.8),
    DVec3::new(0.3, 0.8, -0.52),
    DVec3::new(-0.7, -0.6, 0.38),
    DVec3::new(0.0, 1.0, 0.0),
    DVec3::new(0.0, -1.0, 0.0),
];

// ------------------------------------------- the models against Java's

/// A box as it stands: its net, and its low corner (in Java's axes) and the
/// three edges from it, in the world.
#[derive(Debug, Clone, PartialEq)]
struct Stood {
    uv: [i32; 2],
    size: [f32; 3],
    mirror: bool,
    at: [Vec3; 4],
}

/// `layer`'s boxes in the fixture, standing under `root`.
fn java(layer: &str, root: Affine3A) -> Vec<Stood> {
    let text = include_str!("../../../tests/fixtures/java/26.4.1/flying_models.json");
    let fixture: serde_json::Value = serde_json::from_str(text).unwrap();
    let three = |v: &serde_json::Value| Vec3::from_array([0, 1, 2].map(|i| v[i].as_f64().unwrap() as f32));
    let mut placed: Vec<(String, Affine3A)> = Vec::new();
    let mut out = Vec::new();
    for part in fixture[layer]["parts"].as_array().unwrap() {
        let name = part["part"].as_str().unwrap();
        let parent = if name.is_empty() {
            root * Affine3A::from_scale(Vec3::splat(1.0 / 16.0))
        } else {
            let above = name.rsplit_once('/').map_or("", |(p, _)| p);
            placed.iter().find(|p| p.0 == above).unwrap().1
        };
        let turn = three(&part["rot"]);
        let own = parent
            * Affine3A::from_translation(three(&part["at"]))
            * Affine3A::from_mat3(Mat3::from_rotation_z(turn.z) * Mat3::from_rotation_y(turn.y))
            * Affine3A::from_rotation_x(turn.x)
            * Affine3A::from_scale(three(&part["scale"]));
        placed.push((name.to_owned(), own));
        for b in part["boxes"].as_array().unwrap() {
            let (o, d) = (three(&b[0]), three(&b[1]));
            assert_eq!(three(&b[2]), Vec3::ZERO, "no box is grown");
            // `ArrowModel`'s crossed planes have their texture's height
            // squeezed to 0.8 (`texScaleV`): four pixels take five rows.
            let rows = if name.starts_with("cross_") { d.y / 0.8 } else { d.y };
            let edge = |v: Vec3| own.transform_vector3(v);
            out.push(Stood {
                uv: [0, 1].map(|i| b[3][i].as_i64().unwrap() as i32),
                size: [d.x, rows, d.z],
                mirror: b[4] == true,
                at: [own.transform_point3(o), edge(Vec3::X * d.x), edge(Vec3::Y * d.y), edge(Vec3::Z * d.z)],
            });
        }
    }
    out
}

/// The textured boxes a mesh draws, in the same terms.
fn ours(boxes: &[SkinnedBox]) -> Vec<Stood> {
    let stand = |b: &SkinnedBox| {
        let at = |x: f32, y: f32, z: f32| {
            Vec3::from_array(b.rows.map(|r| Vec3::new(r[0], r[1], r[2]).dot(Vec3::new(x, y, z)) + r[3]))
        };
        let (lo, hi) = (b.min, b.max);
        // Java's y and z run the other way in a box of this game.
        let o = at(lo[0], hi[1], hi[2]);
        let tex = b.tex();
        Stood {
            uv: tex.uv.map(i32::from),
            size: tex.size,
            mirror: tex.mirror,
            at: [o, at(hi[0], hi[1], hi[2]) - o, at(lo[0], lo[1], hi[2]) - o, at(lo[0], hi[1], lo[2]) - o],
        }
    };
    boxes.iter().map(stand).collect()
}

fn assert_same(what: &str, java: &[Stood], ours: &[Stood]) {
    assert_eq!(java.len(), ours.len(), "{what}: boxes");
    for (j, o) in java.iter().zip(ours) {
        assert_eq!((j.uv, j.size, j.mirror), (o.uv, o.size, o.mirror), "{what}");
        for (a, b) in j.at.iter().zip(&o.at) {
            assert!((*a - *b).length() < 2e-4, "{what} {:?}: Java {:?}, here {:?}", j.uv, j.at, o.at);
        }
    }
}

/// `Axis.YP.rotationDegrees(yRot - 90) * Axis.ZP.rotationDegrees(xRot +
/// steeper)` at `at`, with `Projectile.updateRotation`'s angles for `dir`.
fn turned(at: DVec3, dir: DVec3, steeper: f32) -> Affine3A {
    let d = dir.as_vec3();
    let y_rot = d.x.atan2(d.z).to_degrees();
    let x_rot = d.y.atan2(d.x.hypot(d.z)).to_degrees();
    Affine3A::from_translation(at.as_vec3())
        * Affine3A::from_rotation_y((y_rot - 90.0).to_radians())
        * Affine3A::from_rotation_z((x_rot + steeper).to_radians())
}

/// The origins in the atlas of the pictures a mesh's textured boxes show.
fn sheets(mesh: &EntityMesh) -> Vec<u32> {
    let mut all: Vec<_> = mesh.skinned().iter().map(|b| b.skins[0]).collect();
    all.dedup();
    all
}

fn sheet(t: skins::Tex) -> u32 {
    let [x, y] = skins::ORIGINS[usize::from(t)].map(u32::from);
    x | y << 16
}

/// An arrow's planes, a trident's, and a llama's spit stand where Java's
/// do whichever way they fly, box by box: place, turn, size, net and
/// mirroring.
#[test]
fn every_box_stands_where_java_has_it() {
    let at = DVec3::new(1.0, 0.5, -4.0);
    for dir in WAYS {
        let mut e = Entities::new(1);
        let mut arrow = Arrow::shot(at, dir, 1.0, true);
        // `Arrow::shot` starts a little ahead of the eye it is given.
        (arrow.pos, arrow.previous_pos) = (at, at);
        e.arrows.push(arrow);
        assert_same("arrow", &java("arrow#main", turned(at, dir, 0.0)), &ours(seen(&mut e, Vec3::NEG_Z).skinned()));

        let mut e = Entities::new(1);
        e.tridents.push(trident::Trident::stuck(at, dir, 0));
        let java_s = java("trident#main", turned(at, dir, 90.0));
        assert_same("trident", &java_s, &ours(seen(&mut e, Vec3::NEG_Z).skinned()));

        let mut e = Entities::new(1);
        let mut spit = Thrown::spit(at, at + dir, 1, &mut Rng::new(1));
        spit.vel = dir * 12.0;
        e.thrown.push(spit);
        let up = Affine3A::from_translation(Vec3::Y * 0.15);
        let java_s = java("llama_spit#main", up * turned(at, dir, 0.0));
        assert_same("spit", &java_s, &ours(seen(&mut e, Vec3::NEG_Z).skinned()));
    }
}

/// The wind charge's bands and core are Java's boxes, turning against each
/// other 16 degrees a tick, and its texture slides 0.03 of the sheet a tick.
#[test]
fn a_wind_charge_turns_as_java_s_does() {
    let boxes = super::mob_skins::projectiles::wind_model();
    let java_s = java("wind_charge#main", Affine3A::from_scale(Vec3::splat(16.0)));
    assert_eq!(java_s.len(), boxes.len());
    for (j, c) in java_s.iter().zip(boxes) {
        let tex = c.tex.unwrap();
        assert_eq!((j.uv, j.size, j.mirror), (tex.uv.map(i32::from), tex.size, tex.mirror));
        let low = Vec3::new(c.min[0], -c.max[1], -c.max[2]);
        // The rings rest an eighth round; `setupAnim` sets their turn anew.
        let rest = if tex.uv == [0, 0] { 0.0 } else { FRAC_PI_4 };
        let at = Quat::from_rotation_y(rest) * j.at[0];
        assert!((at - low).length() < 1e-4, "{:?} {low}", j.at);
    }
    let at = DVec3::new(0.0, 0.0, -5.0);
    let mesh = |ticks: u32| {
        let mut e = Entities::new(1);
        let mut wind =
            Thrown::launch(Kind::BreezeWindCharge, PlayerId::HOST, at, DVec3::X, DVec3::ZERO, &mut Rng::new(1));
        wind.set_ticks(ticks);
        (wind.pos, wind.previous_pos) = (at, at);
        e.thrown.push(wind);
        let mesh = seen(&mut e, Vec3::NEG_Z);
        assert!(mesh.skinned().is_empty() && mesh.held_items().is_empty());
        mesh.translucent().to_vec()
    };
    // `ageInTicks` is the count and the whole of the tick on (`alpha` 1).
    let (still, on) = (mesh(4), mesh(7));
    assert_eq!(still.len(), on.len());
    let around = |v: &super::EntityVertex| {
        let p = Vec3::from_array(v.pos) - at.as_vec3();
        p.z.atan2(p.x)
    };
    let turn = |a: f32| (a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    let (core, band) = (turn(around(&on[0]) - around(&still[0])), turn(around(&on[40]) - around(&still[40])));
    assert!(core * band < 0.0, "the core turns one way, the bands the other: {core} {band}");
    assert!((core.abs() - 48f32.to_radians()).abs() < 1e-3 && (core + band).abs() < 1e-3, "{core} {band}");
    let mut kinds: Vec<_> = still.iter().map(|v| v.torch[1]).collect();
    kinds.dedup();
    assert_eq!(kinds, [blended::BLENDED_MATERIAL]);
}

/// `ArrowModel` cuts away the far side of each plane, whose half of the net
/// isn't the arrow's.
#[test]
fn an_arrow_s_planes_show_one_side_each() {
    for dir in WAYS {
        for eye in [Vec3::ZERO, Vec3::new(2.0, 3.0, -9.0)] {
            let mut e = Entities::new(1);
            e.arrows.push(Arrow::shot(DVec3::new(1.0, 0.5, -4.0), dir, 1.0, true));
            let mesh = e.mesh(&Default::default(), eye.as_dvec3(), Vec3::NEG_Z, 128.0, 0.0, 1.0);
            assert_eq!(mesh.skinned().len(), flying::ARROW_BOXES);
            for b in mesh.skinned() {
                let faces: Vec<_> = (0..6u32)
                    .filter(|f| {
                        let [a, b, c] = [0, 1, 2].map(|i| Vec3::from_array(b.vertex(f * 6 + i, 0).pos));
                        (b - a).cross(c - a).length() > 1e-6
                    })
                    .collect();
                assert_eq!(faces.len(), 1, "one side of a plane: {faces:?}");
                let [a, b, c] = [0, 1, 2].map(|i| Vec3::from_array(b.vertex(faces[0] * 6 + i, 0).pos));
                assert!((b - a).cross(c - a).dot(a) < 0.0, "the side turned to the eye");
            }
        }
    }
}

// ------------------------------------------------------------- pictures

/// Plain, spectral and tipped arrows. Java 26.4.1 draws a brewed arrow as
/// a plain one, its colour being an opaque (negative) number; a
/// `custom_color` in plain RGB is tipped.
#[test]
fn each_arrow_shows_its_own_picture() {
    let at = DVec3::new(0.0, 0.0, -4.0);
    let plain = || Arrow::shot(at, DVec3::X, 1.0, true);
    let (mut spectral, mut brewed) = (plain(), plain());
    spectral.spectral = true;
    (brewed.tipped, brewed.potion) = (true, Some(poison()));
    let coloured = |colour: i64| {
        let stack = Stack::new(Item::splash_potion(Potion::WATER), 1);
        let own = stack.with_own("potion_contents", Some(&serde_json::json!({ "custom_color": colour }))).unwrap();
        let mut a = plain();
        (a.tipped, a.own) = (true, Some(own));
        a
    };
    let look = |a: Arrow| {
        let mut e = Entities::new(1);
        e.arrows.push(a);
        sheets(seen(&mut e, Vec3::NEG_Z))
    };
    assert_eq!(look(plain()), [sheet(art::ARROW)]);
    assert_eq!(look(spectral), [sheet(art::ARROW_SPECTRAL)]);
    assert_eq!(look(brewed), [sheet(art::ARROW)]);
    assert_eq!(look(coloured(0x30_a0_ff)), [sheet(art::ARROW_TIPPED)]);
    assert_eq!(look(coloured(-13_083_194)), [sheet(art::ARROW)], "an opaque colour");
}

/// An enchanted trident glints (`foil`), a plain one doesn't.
#[test]
fn an_enchanted_trident_glints() {
    for foil in [false, true] {
        let mut e = Entities::new(1);
        let at = DVec3::new(0.0, 0.0, -4.0);
        let t = trident::Trident::replica(at, at, Vec3::X, foil);
        assert_eq!(t.foil(), foil);
        e.tridents.push(t);
        let mesh = seen(&mut e, Vec3::NEG_Z);
        assert!(mesh.skinned().iter().all(|b| (b.shade[7] == skins::GLINT) == foil));
        assert_eq!(sheets(mesh), [sheet(art::TRIDENT)]);
    }
}

/// One thing thrown from the origin's front, its last two ticks in place.
fn thrown(kind: Kind, at: DVec3, ticks: u32) -> Thrown {
    let mut t = Thrown::launch(kind, PlayerId::HOST, at, DVec3::X, DVec3::ZERO, &mut Rng::new(1));
    (t.pos, t.previous_pos) = (at, at);
    t.set_ticks(ticks);
    t
}

/// A bare rocket flying up from `at`.
fn rocket(at: DVec3, shot_at_angle: bool) -> firework::Rocket {
    let stack = Stack::new(crate::content::fireworks::FIREWORK_ROCKET, 1);
    let mut r = firework::Rocket::new(at, &stack, None, &mut Rng::new(1));
    (r.pos, r.previous_pos, r.shot_at_angle) = (at, at, shot_at_angle);
    r
}

/// A picture `held` stands with its middle 2/16 over its place, half a
/// block wide, square to a view along `forward`.
fn assert_faces(held: &HeldItemModel, at: DVec3, forward: Vec3) {
    let right = forward.cross(Vec3::Y).normalize();
    let up = right.cross(forward);
    let middle = held.transform.transform_point3(Vec3::splat(0.5)) - at.as_vec3();
    assert!((middle - up * 0.125).length() < 1e-4, "{middle}");
    let [x, y, z] = [Vec3::X, Vec3::Y, Vec3::Z].map(|v| held.transform.transform_vector3(v));
    assert!((x - right * 0.5).length() < 1e-4 && (y - up * 0.5).length() < 1e-4, "{x} {y}");
    assert!((z + forward * 0.5).length() < 1e-4, "{z}");
}

/// `ThrownItemRenderer`: the item itself, turned to the camera whichever
/// way it looks, in the dropped item's display.
#[test]
fn thrown_things_are_their_items_turned_to_the_camera() {
    let at = DVec3::new(1.0, 0.5, -4.0);
    let items = [
        (Kind::Snowball, Item::SNOWBALL),
        (Kind::Egg, Item::EGG),
        (Kind::BlueEgg, crate::content::farm_variant::BLUE_EGG),
        (Kind::BrownEgg, crate::content::farm_variant::BROWN_EGG),
        (Kind::ExperienceBottle, Item::EXPERIENCE_BOTTLE),
        (Kind::IceBall, crate::content::ice_ball::ICE_BALL),
    ];
    for forward in [Vec3::NEG_Z, Vec3::new(0.4, -0.5, -0.8).normalize()] {
        for (kind, item) in items {
            let mut e = Entities::new(1);
            e.thrown.push(thrown(kind, at, 5));
            let mesh = seen(&mut e, forward);
            assert!(mesh.skinned().is_empty() && mesh.boxes().is_empty() && mesh.is_empty());
            let [held] = mesh.held_items() else { panic!("{kind:?}") };
            assert_eq!(held.stack.item, item);
            assert_faces(held, at, forward);
        }
        let mut e = Entities::new(1);
        let mut pearl = pearl::Pearl::replica(at, at);
        pearl.set_ticks(5);
        e.pearls.push(pearl);
        let mut eye = eye::EnderEye::signalled(at, at + DVec3::X * 40.0, true);
        (eye.pos, eye.previous_pos) = (at, at);
        eye.set_ticks(5);
        e.eyes.push(eye);
        for lingering in [false, true] {
            let mut p = potion::ThrownPotion::thrown(poison(), PlayerId::HOST, at, DVec3::X, DVec3::ZERO);
            (p.pos, p.previous_pos, p.lingering) = (at, at, lingering);
            p.set_ticks(5);
            e.potions.push(p);
        }
        e.fireworks.push(rocket(at, false));
        let held = seen(&mut e, forward).held_items().to_vec();
        let stacks: Vec<_> = held.iter().map(|h| h.stack).collect();
        let rocket = Stack::new(crate::content::fireworks::FIREWORK_ROCKET, 1);
        let potions = [Stack::new(Item::splash_potion(poison()), 1), Stack::lingering_potion(poison())];
        let [splash, lingering] = potions;
        let eye = Stack::new(Item::EYE_OF_ENDER, 1);
        assert_eq!(stacks, [Stack::new(Item::ENDER_PEARL, 1), rocket, splash, lingering, eye]);
        for h in &held {
            assert_faces(h, at, forward);
        }
    }
}

/// `FireworkEntityRenderer`: one shot at an angle is turned half round
/// twice and laid down in the camera's frame.
#[test]
fn a_rocket_shot_at_an_angle_lies_down() {
    let at = DVec3::new(0.0, 0.0, -5.0);
    let mut e = Entities::new(1);
    e.fireworks.push(rocket(at, true));
    let held = seen(&mut e, Vec3::NEG_Z).held_items()[0];
    // Its nose points away from the viewer, its picture up.
    let nose = held.transform.transform_vector3(Vec3::Y);
    let picture = held.transform.transform_vector3(Vec3::Z);
    assert!((nose - Vec3::NEG_Z * 0.5).length() < 1e-4, "{nose}");
    assert!((picture - Vec3::Y * 0.5).length() < 1e-4, "{picture}");
    // A glider's own isn't drawn.
    e.fireworks[0].attached = Some(PlayerId::HOST);
    assert!(seen(&mut e, Vec3::NEG_Z).held_items().is_empty());
}

/// `ThrowableProjectile`, `EyeOfEnder` and a player's wind charge aren't
/// drawn within 3.5 blocks of the camera in their first two ticks; the rest
/// always are.
#[test]
fn what_was_just_thrown_does_not_fill_the_view() {
    let drawn = |put: &dyn Fn(&mut Entities, DVec3, u32), far: f64, ticks: u32| {
        let mut e = Entities::new(1);
        put(&mut e, DVec3::new(0.0, 0.0, -far), ticks);
        let mesh = seen(&mut e, Vec3::NEG_Z);
        !mesh.held_items().is_empty() || !mesh.skinned().is_empty() || !mesh.translucent().is_empty()
    };
    type Put = Box<dyn Fn(&mut Entities, DVec3, u32)>;
    let throw = |kind: Kind| -> Put { Box::new(move |e, at, ticks| e.thrown.push(thrown(kind, at, ticks))) };
    let pearl: Put = Box::new(|e, at, ticks| {
        let mut p = pearl::Pearl::replica(at, at);
        p.set_ticks(ticks);
        e.pearls.push(p);
    });
    let eye: Put = Box::new(|e, at, ticks| {
        let mut p = eye::EnderEye::replica(at, at);
        p.set_ticks(ticks);
        e.eyes.push(p);
    });
    for put in [throw(Kind::Snowball), throw(Kind::ExperienceBottle), throw(Kind::WindCharge), pearl, eye] {
        assert!(!drawn(&put, 3.4, 0) && !drawn(&put, 3.4, 1), "hidden in its first ticks");
        assert!(drawn(&put, 3.4, 2) && drawn(&put, 3.6, 0));
    }
    let shot: Put = Box::new(|e, at, _| e.fireworks.push(rocket(at, true)));
    for put in [throw(Kind::LlamaSpit), throw(Kind::BreezeWindCharge), shot] {
        assert!(drawn(&put, 1.0, 0));
    }
}

/// Each type's distance, whatever the Entity Distance option says for a
/// thrown item: 64 blocks for its quarter-block box.
#[test]
fn what_flies_is_drawn_as_far_as_java_draws_it() {
    let count = |scale: f64, far: f64| {
        let at = DVec3::new(0.0, 0.0, -far);
        let mut e = Entities::new(1);
        e.arrows.push(Arrow::shot(at, DVec3::X, 1.0, true));
        e.orbs.push(XpOrb::new(3, at, &mut Rng::new(1)));
        e.thrown.push(thrown(Kind::Snowball, at, 5));
        e.thrown.push(thrown(Kind::LlamaSpit, at, 5));
        let view = DrawDistance::new(DVec3::ZERO, 4, 400.0, 400.0).scaled(scale);
        let mesh = e.mesh(&Default::default(), DVec3::ZERO, Vec3::NEG_Z, view, 0.0, 1.0);
        let arrows = mesh.skinned().iter().filter(|b| b.skins[0] == sheet(art::ARROW)).count() / 3;
        let spit = mesh.skinned().iter().filter(|b| b.skins[0] == sheet(art::LLAMA_SPIT)).count() / 7;
        [arrows, spit, mesh.held_items().len(), mesh.translucent().len() / 6]
    };
    // Eight chunks: `viewScale` 1, so a spit is drawn to 16 blocks and an
    // orb to 32. An arrow and a snowball stop at their tracking range.
    assert_eq!(count(1.0, 15.0), [1, 1, 1, 1]);
    assert_eq!(count(1.0, 17.0), [1, 0, 1, 1]);
    assert_eq!(count(1.0, 33.0), [1, 0, 1, 0]);
    assert_eq!(count(1.0, 63.0), [1, 0, 1, 0]);
    assert_eq!(count(1.0, 65.0), [0, 0, 0, 0]);
    // Entity Distance at a half: a snowball's doesn't scale.
    assert_eq!(count(0.5, 15.0), [1, 0, 1, 1]);
    assert_eq!(count(0.5, 63.0), [1, 0, 1, 0]);
}

// ---------------------------------------------------------------- light

/// Each takes the sky and block light of its eyes' place; an eye of ender
/// and one on fire shine at 15, and an orb 7 levels over its place.
#[test]
fn each_takes_the_light_of_its_place() {
    let at = DVec3::new(0.0, 0.0, -5.0);
    let asked = RefCell::new(Vec::new());
    let light = |p: DVec3| {
        asked.borrow_mut().push(p.y);
        [85, 51]
    };
    let look = |put: &dyn Fn(&mut Entities)| -> (Vec<f64>, [f32; 2]) {
        let mut e = Entities::new(1);
        put(&mut e);
        let sight = MobView { forward: Vec3::NEG_Z, visible: None, light: Some(&light) };
        let mesh = e.mesh(&Default::default(), DVec3::ZERO, sight, 128.0, 0.0, 1.0);
        let byte = |b: u8| f32::from(b);
        let lit = if let Some(h) = mesh.held_items().first() {
            [h.sky_light * 255.0, h.block_light * 255.0].map(f32::round)
        } else if let Some(b) = mesh.skinned().first() {
            [byte(b.light[0]), byte(b.light[1])]
        } else {
            let v = mesh.translucent().first().or(mesh.first()).unwrap();
            [byte(v.light[0]), byte(v.torch[0])]
        };
        (asked.take(), lit)
    };
    let place = [85.0, 51.0];
    let arrow = |fire: bool| {
        let mut a = Arrow::shot(at, DVec3::X, 1.0, true);
        if fire {
            a.set_burning(true);
        }
        a
    };
    let near = |(eyes, lit): (Vec<f64>, [f32; 2]), eye: f64, want: [f32; 2]| {
        assert!(eyes.len() == 1 && (eyes[0] - eye).abs() < 1e-6, "{eyes:?} {eye}");
        assert_eq!(lit, want);
    };
    near(look(&|e| e.arrows.push(arrow(false))), 0.13, place);
    near(look(&|e| e.arrows.push(arrow(true))), 0.13, [85.0, 255.0]);
    near(look(&|e| e.tridents.push(trident::Trident::stuck(at, DVec3::X, 0))), 0.13, place);
    near(look(&|e| e.thrown.push(thrown(Kind::Snowball, at, 5))), 0.2125, place);
    near(look(&|e| e.thrown.push(thrown(Kind::LlamaSpit, at, 5))), 0.2125, place);
    near(look(&|e| e.thrown.push(thrown(Kind::WindCharge, at, 5))), 0.0, place);
    near(look(&|e| e.fireworks.push(rocket(at, false))), 0.2125, place);
    near(look(&|e| e.bobbers.push(bobber::Bobber::replica(PlayerId::HOST, at, at, true))), 0.2125, place);
    near(look(&|e| e.eyes.push(eye::EnderEye::replica(at, at))), 0.2125, [85.0, 255.0]);
    near(look(&|e| e.orbs.push(XpOrb::new(3, at, &mut Rng::new(1)))), 0.425, [85.0, 170.0]);
}

// ----------------------------------------------------- the hook and orbs

/// `ExperienceOrb.getIcon`'s eleven pictures, each its own cell, 0.3 of a
/// block across, half see-through, in Java's shimmer.
#[test]
fn experience_orbs_are_java_s_eleven_pictures() {
    let at = DVec3::new(0.0, 0.0, -5.0);
    let values = [1, 3, 7, 17, 37, 73, 149, 307, 617, 1237, 2477];
    let [ox, oy] = skins::ORIGINS[usize::from(art::EXPERIENCE_ORB)].map(f32::from);
    for (icon, value) in values.into_iter().enumerate() {
        let mut e = Entities::new(1);
        let mut orb = XpOrb::new(value, at, &mut Rng::new(1));
        orb.ticks = 9;
        e.orbs.push(orb);
        let quad = seen(&mut e, Vec3::NEG_Z).translucent();
        assert_eq!(quad.len(), 6);
        assert!(quad.iter().all(|v| v.torch[3] == super::CAMERA_UP));
        let low = |i: usize| quad.iter().map(|v| v.uv[i]).fold(f32::MAX, f32::min);
        let cell = [ox + (icon % 4 * 16) as f32, oy + (icon / 4 * 16) as f32];
        assert_eq!([low(0), low(1)], cell, "{value}");
        let ys: Vec<_> = quad.iter().map(|v| v.pos[1]).collect();
        let (lo, hi) = (ys.iter().copied().fold(f32::MAX, f32::min), ys.iter().copied().fold(f32::MIN, f32::max));
        assert!((lo - 0.025).abs() < 1e-5 && (hi - 0.325).abs() < 1e-5, "{lo} {hi}");
        let [r, g, b] = orb_colour(10.0);
        assert!(quad.iter().all(|v| v.color == [r, g, b, 128]));
    }
    // `(int)((Mth.sin(age / 2 + phase) + 1) * k * 255)`: at rest, and at
    // red's crest.
    assert_eq!(orb_colour(0.0), [127, 255, 3]);
    assert_eq!(orb_colour(std::f32::consts::PI)[0], 255);
    assert!((0..200).all(|t| orb_colour(t as f32)[2] <= 51), "little blue");
}

/// `FishingHookRenderer`'s hook: a half-block square about its place.
#[test]
fn the_hook_is_a_picture_turned_to_the_camera() {
    let at = DVec3::new(0.0, 0.0, -5.0);
    let mut e = Entities::new(1);
    e.bobbers.push(bobber::Bobber::replica(PlayerId::HOST, at, at, false));
    let mesh = seen(&mut e, Vec3::NEG_Z);
    assert_eq!(mesh.len(), 6);
    let [ox, oy] = skins::ORIGINS[usize::from(art::FISHING_HOOK)].map(f32::from);
    for v in mesh.iter() {
        assert!((v.pos[0].abs() - 0.25).abs() < 1e-5 && (v.pos[1].abs() - 0.25).abs() < 1e-5);
        assert_eq!(v.pos[2], -5.0);
        assert!((ox..=ox + 8.0).contains(&v.uv[0]) && (oy..=oy + 8.0).contains(&v.uv[1]));
        // Upright: the picture's top row is the higher one.
        assert_eq!(v.pos[1] > 0.0, v.uv[1] < oy + 1.0);
        assert_eq!(v.torch[1], skins::SKIN_MATERIAL);
        assert_eq!(v.torch[3], super::CAMERA_UP);
    }
}

// --------------------------------------------------------------- guests

/// What flies looks the same to a LAN guest, from what its host sends.
#[test]
fn a_guest_sees_what_its_host_does() {
    let at = |i: i32| DVec3::new(f64::from(i) - 6.0, 0.25, -6.0);
    let mut host = Entities::new(1);
    let stuck = |i: i32, shake: u8| {
        let mut a = Arrow::shot(at(i), DVec3::new(0.0, -0.6, -0.8), 1.0, true);
        a.set_stuck(shake);
        a
    };
    let flying = |i: i32| Arrow::shot(at(i), DVec3::X, 1.0, true);
    host.arrows = vec![stuck(0, 0), stuck(1, 5), flying(2), flying(3)];
    host.arrows[2].spectral = true;
    (host.arrows[3].tipped, host.arrows[3].potion) = (true, Some(poison()));
    host.tridents.push(trident::Trident::replica(at(4), at(4), Vec3::NEG_Y, true));
    host.thrown = vec![thrown(Kind::Snowball, at(5), 7), thrown(Kind::WindCharge, at(6), 7)];
    let mut spit = thrown(Kind::LlamaSpit, at(7), 7);
    (spit.previous_pos, spit.vel) = (at(7) - DVec3::new(0.3, 0.1, 0.0), DVec3::new(6.0, 2.0, 0.0));
    host.thrown.push(spit);
    host.pearls.push(pearl::Pearl::replica(at(8), at(8)));
    host.eyes.push(eye::EnderEye::replica(at(9), at(9)));
    let mut brew = potion::ThrownPotion::thrown(poison(), PlayerId::HOST, at(10), DVec3::X, DVec3::ZERO);
    (brew.pos, brew.previous_pos, brew.lingering) = (at(10), at(10), true);
    host.potions.push(brew);
    host.fireworks = vec![rocket(at(11), true), rocket(at(12), false)];
    host.bobbers.push(bobber::Bobber::replica(PlayerId(3), at(13), at(13), false));
    let mut orb = XpOrb::new(40, at(14), &mut Rng::new(1));
    (orb.ticks, orb.age) = (31, 1.55);
    host.orbs.push(orb);

    let mut guest = Entities::new(2);
    let sent = |v: &serde_json::Value| serde_json::from_str::<serde_json::Value>(&v.to_string()).unwrap();
    guest.apply_replica_extras(&sent(&host.replica_extras(DVec3::ZERO, 64.0)));
    let point = |v: &serde_json::Value| Some(DVec3::new(v[0].as_f64()?, v[1].as_f64()?, v[2].as_f64()?));
    guest.arrows = host.arrows.iter().map(|a| Arrow::from_replica(&sent(&a.replica()), point).unwrap()).collect();
    assert_eq!(guest.bobbers[0].owner, PlayerId(3), "whose rod the line runs to");

    let (host, guest) = (seen(&mut host, Vec3::NEG_Z), seen(&mut guest, Vec3::NEG_Z));
    assert_eq!(host.skinned().len(), 4 * 3 + 5 + 7);
    for (a, b) in host.skinned().iter().zip(guest.skinned()) {
        assert_eq!((a.skins, a.shade[7], a.light), (b.skins, b.shade[7], b.light));
        for (a, b) in a.rows.iter().flatten().zip(b.rows.iter().flatten()) {
            assert!((a - b).abs() < 1e-4, "{a} {b}");
        }
    }
    assert_eq!(host.skinned().len(), guest.skinned().len());
    let items = |m: &EntityMesh| m.held_items().iter().map(|h| (h.stack, h.transform)).collect::<Vec<_>>();
    assert_eq!(items(host).len(), 6);
    assert_eq!(items(host), items(guest));
    assert_eq!(host.translucent(), guest.translucent(), "the orb and the wind charge");
    assert_eq!(host.iter().collect::<Vec<_>>(), guest.iter().collect::<Vec<_>>(), "the hook");
}

/// A snowball in its first ticks is hidden from a guest close by too.
#[test]
fn a_guest_does_not_see_what_was_just_thrown() {
    let at = DVec3::new(0.0, 0.0, -2.0);
    for ticks in [0, 1, 2] {
        let mut host = Entities::new(1);
        host.thrown.push(thrown(Kind::Snowball, at, ticks));
        let mut pearl = pearl::Pearl::replica(at, at);
        pearl.set_ticks(ticks);
        host.pearls.push(pearl);
        let mut eye = eye::EnderEye::replica(at, at);
        eye.set_ticks(ticks);
        host.eyes.push(eye);
        let mut guest = Entities::new(2);
        guest.apply_replica_extras(&host.replica_extras(DVec3::ZERO, 64.0));
        let drawn = if ticks < 2 { 0 } else { 3 };
        assert_eq!(seen(&mut guest, Vec3::NEG_Z).held_items().len(), drawn, "{ticks}");
        assert_eq!(seen(&mut host, Vec3::NEG_Z).held_items().len(), drawn, "{ticks}");
    }
}

// ------------------------------------------------------- second review

/// `EntityRenderer.shouldRender` looks for a type's box, grown by half a
/// block, in the view; `ThrownTridentRenderer.getBoundingBoxForCulling`
/// grows it by a block and a half first, as the shaft trails 27 pixels
/// behind its place.
#[test]
fn a_trident_is_looked_for_as_far_round_as_java_looks() {
    let at = DVec3::new(0.0, 0.0, -5.0);
    let looked = |put: &dyn Fn(&mut Entities)| -> (Vec3, Vec3) {
        let mut e = Entities::new(1);
        put(&mut e);
        let boxes = RefCell::new(Vec::new());
        let visible = |lo: Vec3, hi: Vec3| {
            boxes.borrow_mut().push((lo - at.as_vec3(), hi - at.as_vec3()));
            super::PoseVisibility::Camera
        };
        let sight = MobView { forward: Vec3::NEG_Z, visible: Some(&visible), light: None };
        e.mesh(&Default::default(), DVec3::ZERO, sight, 128.0, 0.0, 1.0);
        let [one] = boxes.take()[..] else { panic!("one box") };
        one
    };
    let near = |(lo, hi): (Vec3, Vec3), size: f32, grown: f32| {
        let (side, up) = (size * 0.5 + grown, size + grown);
        assert!((lo + Vec3::new(side, grown, side)).length() < 1e-5, "{lo}");
        assert!((hi - Vec3::new(side, up, side)).length() < 1e-5, "{hi}");
    };
    let arrow = |e: &mut Entities| {
        let mut arrow = Arrow::shot(at, DVec3::X, 1.0, true);
        (arrow.pos, arrow.previous_pos) = (at, at);
        e.arrows.push(arrow);
    };
    near(looked(&arrow), 0.5, 0.5);
    near(looked(&|e| e.thrown.push(thrown(Kind::Snowball, at, 5))), 0.25, 0.5);
    near(looked(&|e| e.tridents.push(trident::Trident::stuck(at, DVec3::X, 0))), 0.5, 2.0);
}

/// In the tick an arrow hits a block it comes from where it flew, which was
/// in no block: only the end of that tick is drawn back to Java's 0.05 off
/// the face.
#[test]
fn an_arrow_flies_up_to_where_it_sticks_without_a_jump() {
    let (from, at) = (DVec3::new(-1.0, 0.0, -5.0), DVec3::new(0.0, 0.0, -5.0));
    let drawn = |previous: DVec3, alpha: f64| {
        let mut e = Entities::new(1);
        let mut a = Arrow::shot(at, DVec3::X, 1.0, true);
        a.set_stuck(7);
        (a.pos, a.previous_pos) = (at, previous);
        e.arrows.push(a);
        let mesh = e.mesh(&Default::default(), DVec3::ZERO, Vec3::NEG_Z, 128.0, 0.0, alpha);
        Vec3::from_array(mesh.skinned()[1].rows.map(|r| r[3]))
    };
    let off = |a: Vec3, b: DVec3| (a - b.as_vec3()).length();
    let still = at - DVec3::X * 0.06;
    assert!(off(drawn(from, 0.0), from) < 1e-4, "{}", drawn(from, 0.0));
    assert!(off(drawn(from, 1.0), still) < 1e-4);
    // Still since the last tick, it stays put.
    assert!(off(drawn(at, 0.0), still) < 1e-4 && off(drawn(at, 1.0), still) < 1e-4);
}

/// A stack a resource pack's item definitions could tell from a plain one.
fn marked(stack: Stack) -> Stack {
    let look = crate::inventory::extra::CustomModelData::from_json(&serde_json::json!({"floats": [7.0]})).unwrap();
    let stack = crate::inventory::extra::with_extra(stack, |e| e.custom_model_data = Some(look));
    Stack { count: 1, ..stack.with_name("Comet").unwrap() }
}

/// Java's thrown entities draw the stack they were thrown from
/// (`ThrowableItemProjectile.getItem`, `EyeOfEnder.getItem`,
/// `FireworkRocketEntity.getItem`), so one a resource pack models by its
/// components keeps its model in the air, after a reload and on a guest.
#[test]
fn a_thrown_stack_is_drawn_as_the_stack_it_was() {
    use crate::content::fireworks::FIREWORK_ROCKET;
    let at = DVec3::new(0.0, 0.0, -6.0);
    let put_there = |e: &mut Entities| {
        for t in &mut e.thrown {
            (t.pos, t.previous_pos) = (at, at);
            t.set_ticks(5);
        }
        for p in &mut e.potions {
            (p.pos, p.previous_pos) = (at, at);
            p.set_ticks(5);
        }
        for p in &mut e.pearls {
            (p.pos, p.previous_pos) = (at, at);
            p.set_ticks(5);
        }
        for p in &mut e.eyes {
            (p.pos, p.previous_pos) = (at, at);
            p.set_ticks(5);
        }
        for r in &mut e.fireworks {
            (r.pos, r.previous_pos) = (at, at);
        }
    };
    let shown = |e: &mut Entities| -> Vec<Stack> {
        put_there(e);
        let mut stacks: Vec<_> = seen(e, Vec3::NEG_Z).held_items().iter().map(|h| h.stack).collect();
        stacks.sort_by_key(|s| s.item.0);
        stacks
    };
    let step = glam::IVec3::X;
    let shot = [
        Stack::new(Item::SNOWBALL, 1),
        Stack::new(crate::content::farm_variant::BLUE_EGG, 1),
        Stack::new(Item::EXPERIENCE_BOTTLE, 1),
        Stack::new(Item::splash_potion(poison()), 1),
        Stack::lingering_potion(poison()),
    ];
    for plain in shot {
        for stack in [plain, marked(plain)] {
            let mut e = Entities::new(1);
            assert!(e.dispense_projectile(Stack { count: 5, ..stack }, glam::IVec3::ZERO, step));
            assert_eq!(shown(&mut e), [stack], "from a dispenser");
            let mut e = Entities::new(1);
            assert!(e.dispense_shot(stack, DVec3::ZERO, step, 1.0, 0.0));
            assert_eq!(shown(&mut e), [stack], "from a pack's dispenser");
        }
    }
    let stacks =
        [Item::SNOWBALL, Item::ENDER_PEARL, Item::EYE_OF_ENDER, FIREWORK_ROCKET].map(|i| marked(Stack::new(i, 1)));
    let [snowball, pearl, eye, fired] = stacks;
    let mut e = Entities::new(1);
    e.throw_stack(&snowball, PlayerId::HOST, DVec3::ZERO, DVec3::X, DVec3::ZERO);
    e.throw_pearl_stack(&pearl, PlayerId::HOST, DVec3::ZERO, DVec3::X, DVec3::ZERO);
    e.release_eye_stack(&eye, DVec3::ZERO, DVec3::X * 500.0);
    e.launch_firework(&fired, DVec3::ZERO, None);
    e.throw_potion_stack(PlayerId::HOST, &marked(shot[3]), DVec3::ZERO, DVec3::X, DVec3::ZERO);
    let mut all = [snowball, pearl, fired, marked(shot[3]), eye];
    all.sort_by_key(|s| s.item.0);
    assert_eq!(shown(&mut e), all);

    // Saved and loaded, and on a guest.
    let mut props = Default::default();
    e.save_projectiles(&mut props);
    let pearls: Vec<_> = e.pearls.iter().map(|p| pearl::Pearl::load(&p.save()).unwrap()).collect();
    let mut loaded = Entities::new(2);
    loaded.load_projectiles(&props);
    loaded.pearls = pearls;
    assert_eq!(shown(&mut loaded), all);
    let mut guest = Entities::new(3);
    let sent = e.replica_extras(DVec3::ZERO, 64.0).to_string();
    guest.apply_replica_extras(&serde_json::from_str(&sent).unwrap());
    assert_eq!(shown(&mut guest), all);

    // A plain one still saves and sends nothing about its stack.
    let mut e = Entities::new(1);
    e.throw_stack(&Stack::new(Item::SNOWBALL, 16), PlayerId::HOST, DVec3::ZERO, DVec3::X, DVec3::ZERO);
    e.throw_potion_stack(PlayerId::HOST, &shot[4], DVec3::ZERO, DVec3::X, DVec3::ZERO);
    assert!(e.thrown[0].save().get("item").is_none() && e.potions[0].save().get("item").is_none());
    assert!(e.replica_extras(DVec3::ZERO, 64.0).get("stacks").is_none());
}

/// `LlamaSpit.tick` runs `Projectile.updateRotation`: a spit turns after
/// its fall by a fifth of what is left a tick, so it trails its flight, and
/// it is drawn part of the way through each turn.
#[test]
fn a_spit_turns_after_its_fall_as_java_s_does() {
    use crate::entity::projectile_tick::ProjectileTick;
    let world = crate::physics::test_util::Grid::flat(-40);
    let ctx = crate::entity::Ctx {
        players: Vec::new(),
        daylight: 1.0,
        spawn_light: crate::simulation::lighting::SpawnLight::DAY,
        spawning: false,
        raining: false,
        dimension: crate::world::terrain::Dimension::Overworld,
    };
    let boss = Default::default();
    let pitch = |v: DVec3| v.y.atan2(v.x.hypot(v.z)).to_degrees() as f32;
    let mut e = Entities::new(1);
    let mut spit = Thrown::spit(DVec3::new(-3.0, 0.0, -8.0), DVec3::ZERO, 1, &mut Rng::new(1));
    spit.vel = DVec3::new(9.0, 12.0, 0.0);
    e.thrown.push(spit);
    let mut now = pitch(spit.vel);
    let mut trails = 0.0f32;
    for tick in 0..12 {
        e.snapshot_positions();
        let (mut rng, mut events) = (Rng::new(1), Vec::new());
        let mut at = ProjectileTick::at(&world, &ctx, &mut [], &boss, &mut rng, &mut events);
        assert!(e.thrown[0].update(&mut at, &Default::default()), "it flies on");
        let was = now;
        now = was + 0.2 * (pitch(e.thrown[0].vel) - was);
        trails = trails.max((now - pitch(e.thrown[0].vel)).abs());
        let mut guest = Entities::new(2);
        let sent = e.replica_extras(DVec3::ZERO, 64.0).to_string();
        guest.apply_replica_extras(&serde_json::from_str(&sent).unwrap());
        for alpha in [0.0, 0.5, 1.0] {
            let place = e.thrown[0].previous_pos.lerp(e.thrown[0].pos, alpha).as_vec3() + Vec3::Y * 0.15;
            let root = Affine3A::from_translation(place)
                * Affine3A::from_rotation_z((was + (now - was) * alpha as f32).to_radians());
            let java_s = java("llama_spit#main", root);
            for (whose, e) in [("host", &mut e), ("guest", &mut guest)] {
                let mesh = e.mesh(&Default::default(), DVec3::ZERO, Vec3::NEG_Z, 128.0, 0.0, alpha);
                assert_same(&format!("{whose}'s spit, tick {tick} and {alpha}"), &java_s, &ours(mesh.skinned()));
            }
        }
    }
    assert!(trails > 10.0, "{trails}");
}

/// A guest sees an arrow and a trident turn between ticks as its host does.
#[test]
fn a_guest_sees_arrows_turn_between_ticks() {
    let at = DVec3::new(0.0, 0.0, -5.0);
    let mut host = Entities::new(1);
    let mut arrow = Arrow::shot(at, DVec3::X, 1.0, true);
    arrow.previous_dir = Vec3::new(0.8, 0.6, 0.0);
    host.arrows.push(arrow);
    let mut trident = trident::Trident::replica(at, at, Vec3::X, false);
    trident.previous_dir = Vec3::new(0.6, 0.8, 0.0);
    host.tridents.push(trident);
    let mut guest = Entities::new(2);
    let sent = |v: serde_json::Value| serde_json::from_str::<serde_json::Value>(&v.to_string()).unwrap();
    guest.apply_replica_extras(&sent(host.replica_extras(DVec3::ZERO, 64.0)));
    let point = |v: &serde_json::Value| Some(DVec3::new(v[0].as_f64()?, v[1].as_f64()?, v[2].as_f64()?));
    guest.arrows = host.arrows.iter().map(|a| Arrow::from_replica(&sent(a.replica()), point).unwrap()).collect();
    for alpha in [0.0, 0.5, 1.0] {
        let rows = |e: &mut Entities| {
            let mesh = e.mesh(&Default::default(), DVec3::ZERO, Vec3::NEG_Z, 128.0, 0.0, alpha);
            mesh.skinned().iter().flat_map(|b| b.rows.into_iter().flatten()).collect::<Vec<_>>()
        };
        let (host, guest) = (rows(&mut host), rows(&mut guest));
        assert_eq!(host.len(), (3 + 5) * 12);
        assert!(host.iter().zip(&guest).all(|(a, b)| (a - b).abs() < 1e-5), "{alpha}: {host:?} {guest:?}");
    }
}
