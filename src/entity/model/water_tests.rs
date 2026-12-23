//! v1.14 Track 13: the water mobs', boats' and cushions' models against the
//! numbers Java 26.4.1 builds its own from
//! (`tests/fixtures/java/26.4/water_boat_models.txt`), and what each kind,
//! variant and state draws.

use super::mob_skins::{axolotl, boats as boat_rigs, cushion, dolphin, fish, frog, squid, turtle};
use super::rig::{Bone, MODEL_ROOT, Rig};
use super::*;
use crate::color::DyeColor;
use crate::content::fish_variant::{Pattern, SalmonSize, Tropical};
use crate::entity::minecart::{CartKind, Minecart};
use glam::{Affine3A, Mat4};

const MODELS: &str = include_str!("../../../tests/fixtures/java/26.4/water_boat_models.txt");

/// A box as it stands: its net and its corner and edges in Java's model
/// space (pixels, y down).
#[derive(Debug, Clone, PartialEq)]
struct Stood {
    uv: [i32; 2],
    size: [f32; 3],
    mirror: bool,
    /// The low corner, then the three edges from it.
    at: [Vec3; 4],
}

fn sorted(mut v: Vec<Stood>) -> Vec<Stood> {
    let key = |s: &Stood| {
        let c = s.at[0] + (s.at[1] + s.at[2] + s.at[3]) / 2.0;
        (s.uv, s.size.map(|v| v as i32), [c.x, c.y, c.z].map(|v| (v * 20.0).round() as i32))
    };
    v.sort_by_key(key);
    v
}

/// A layer's boxes in the fixture, standing under `root`.
fn java(layer: &str, root: Affine3A) -> Vec<Stood> {
    let mut lines = MODELS.lines().skip_while(|l| !(l.starts_with("layer ") && l.split(' ').any(|w| w == layer)));
    assert!(lines.next().is_some(), "{layer} is in the fixture");
    let mut placed: Vec<(String, Affine3A)> = Vec::new();
    let mut out = Vec::new();
    for line in lines.take_while(|l| !l.starts_with("layer ")) {
        let words: Vec<&str> = line.split(' ').collect();
        let n: Vec<f32> = words.iter().filter_map(|w| w.parse().ok()).collect();
        match words[0] {
            "part" => {
                let parent =
                    words[1].rsplit_once('/').map_or(root, |(p, _)| placed.iter().find(|q| q.0 == p).unwrap().1);
                let own = Affine3A::from_translation(Vec3::new(n[0], n[1], n[2]))
                    * Affine3A::from_rotation_z(n[5])
                    * Affine3A::from_rotation_y(n[4])
                    * Affine3A::from_rotation_x(n[3])
                    * Affine3A::from_scale(Vec3::new(n[6], n[7], n[8]));
                placed.push((words[1].to_owned(), parent * own));
            }
            "cube" => {
                let m = placed.last().unwrap().1;
                let (o, s, g) = (Vec3::new(n[0], n[1], n[2]), Vec3::new(n[3], n[4], n[5]), Vec3::new(n[6], n[7], n[8]));
                let (lo, d) = (o - g, s + 2.0 * g);
                let edge = |v: Vec3| m.transform_vector3(v);
                out.push(Stood {
                    uv: [n[9] as i32, n[10] as i32],
                    size: s.to_array(),
                    mirror: words.contains(&"true"),
                    at: [m.transform_point3(lo), edge(Vec3::X * d.x), edge(Vec3::Y * d.y), edge(Vec3::Z * d.z)],
                });
            }
            _ => {}
        }
    }
    sorted(out)
}

/// A rig's boxes, turned back into Java's model space.
fn ours(r: &Rig) -> Vec<Stood> {
    let back = |v: Vec3| Vec3::new(v.x, 24.0 - v.y, -v.z);
    let mut out = Vec::new();
    for p in r.parts().iter() {
        for c in p.boxes {
            let tex = c.tex.expect("a textured box");
            let stand = |v: Vec3| back(p.pivot + p.rot * (p.stretch * v));
            // Java's low corner: y and z are turned over.
            let (lo, hi) = (Vec3::from(c.min), Vec3::from(c.max));
            let from = Vec3::new(lo.x, hi.y, hi.z);
            let o = stand(from);
            let edge = |to: Vec3| stand(to) - o;
            out.push(Stood {
                uv: tex.uv.map(i32::from),
                size: tex.size,
                mirror: tex.mirror,
                at: [
                    o,
                    edge(Vec3::new(hi.x, hi.y, hi.z)),
                    edge(Vec3::new(lo.x, lo.y, hi.z)),
                    edge(Vec3::new(lo.x, hi.y, lo.z)),
                ],
            });
        }
    }
    sorted(out)
}

fn assert_same(layer: &str, java: &[Stood], ours: &[Stood]) {
    assert_eq!(java.len(), ours.len(), "{layer}: boxes");
    for (j, o) in java.iter().zip(ours) {
        assert_eq!((j.uv, j.size, j.mirror), (o.uv, o.size, o.mirror), "{layer}");
        for (a, b) in j.at.iter().zip(&o.at) {
            assert!((*a - *b).length() < 2e-3, "{layer} {:?}: Java {:?}, here {:?}", j.uv, j.at, o.at);
        }
    }
}

/// Every box of every model stands where Java's does at rest, as large,
/// turned and grown as it is, with the same net: geometry, pivots, texture
/// offsets, mirroring and `CubeDeformation` against the parts Java's
/// `createBodyLayer`s make.
#[test]
fn every_box_stands_where_java_s_does() {
    let still = Affine3A::IDENTITY;
    let plain: [(&str, &'static [Bone]); 20] = [
        ("cod#main", fish::COD_BONES),
        ("salmon#main", fish::SALMON_BONES),
        ("tropical_fish_small#main", fish::TROPICAL_A_BONES),
        ("tropical_fish_small#pattern", fish::TROPICAL_A_PATTERN_BONES),
        ("tropical_fish_large#main", fish::TROPICAL_B_BONES),
        ("tropical_fish_large#pattern", fish::TROPICAL_B_PATTERN_BONES),
        ("pufferfish_small#main", fish::PUFFER_SMALL_BONES),
        ("pufferfish_medium#main", fish::PUFFER_MID_BONES),
        ("pufferfish_big#main", fish::PUFFER_BIG_BONES),
        ("tadpole#main", fish::TADPOLE_BONES),
        ("squid#main", squid::SQUID_BONES),
        ("glow_squid#main", squid::SQUID_BONES),
        ("squid_baby#main", squid::SQUID_BABY_BONES),
        ("glow_squid_baby#main", squid::SQUID_BABY_BONES),
        ("dolphin#main", dolphin::DOLPHIN_BONES),
        ("dolphin_baby#main", dolphin::DOLPHIN_BABY_BONES),
        ("axolotl#main", axolotl::AXOLOTL_BONES),
        ("axolotl_baby#main", axolotl::AXOLOTL_BABY_BONES),
        ("turtle#main", turtle::TURTLE_BONES),
        ("turtle_baby#main", turtle::TURTLE_BABY_BONES),
    ];
    for (layer, bones) in plain {
        assert_same(layer, &java(&format!("minecraft:{layer}"), still), &ours(&Rig::new(bones)));
    }
    assert_same("frog", &java("minecraft:frog#main", still), &ours(&Rig::new(frog::FROG_BONES)));
    // `CushionRenderer` turns the model over a quarter of a block up, which
    // the bones hold as 20 pixels under Java's origin for mobs.
    let turned = Affine3A::from_translation(Vec3::new(0.0, 20.0, 0.0));
    assert_same("cushion", &java("minecraft:cushion#main", turned), &ours(&Rig::new(cushion::CUSHION_BONES)));
    // `AbstractBoatRenderer`: 6 pixels up, a quarter turn round.
    let hull = Affine3A::from_translation(Vec3::new(0.0, 18.0, 0.0)) * Affine3A::from_rotation_y(FRAC_PI_2);
    for (i, wood) in skins::water::WOODS.iter().enumerate() {
        for (chest, folder) in [(false, "boat"), (true, "chest_boat")] {
            let layer = format!("minecraft:{folder}/{wood}#main");
            assert_same(&layer, &java(&layer, hull), &ours(&Rig::new(boat_rigs::bones(i as u8, chest))));
        }
    }
    let patch = java("minecraft:boat#water_patch", hull);
    assert_same("water patch", &patch, &ours(&Rig::new(boat_rigs::WATER_PATCH_BONES)));
}

/// `SalmonModel`'s two scaled layers are the medium one about its feet.
#[test]
fn small_and_large_salmon_are_scaled_about_their_feet() {
    for (size, layer) in [(SalmonSize::Small, "salmon_small"), (SalmonSize::Large, "salmon_large")] {
        let mut m = Mob::new(MobKind::Salmon, DVec3::ZERO, 0.0);
        m.in_water = true;
        m.aquatic.as_mut().unwrap().salmon = Some(size);
        let mut r = Rig::new(fish::SALMON_BONES);
        let k = size.scale();
        (r.at[MODEL_ROOT], r.scale[MODEL_ROOT]) = ([0.0, 24.016 * (1.0 - k), 0.0], [k; 3]);
        assert_same(layer, &java(&format!("minecraft:{layer}#main"), Affine3A::IDENTITY), &ours(&r));
        // The drawn fish is that one.
        let (drawn, rig) = (water_mobs::pose(&m, 0.0, 0.0), r.parts());
        for (a, b) in drawn.iter().zip(rig.iter()) {
            assert!((a.pivot - b.pivot).length() < 1e-4 && a.stretch.abs_diff_eq(b.stretch, 1e-5), "{layer}");
        }
    }
}

/// How much of a face Java's sheets leave clear on purpose, by the note in
/// each art module: the far side of a plane, the frog's head from below and
/// its body where the head sits on it, a pattern where it has no mark, a
/// pufferfish's spines from all but the front.
fn may_be_clear(t: skins::Tex, c: &Cuboid) -> bool {
    let plane = c.tex.unwrap().size.contains(&0.0);
    let frog = (skins::FROG..skins::FROG + 3).contains(&t);
    let pattern = (skins::TROPICAL_A_PATTERN..skins::TROPICAL_B_PATTERN + 6).contains(&t);
    // A row of spines is a pixel thick in two places, and shows in front.
    let spines = t == skins::PUFFERFISH && matches!(c.tex.unwrap().size, [5.0 | 8.0, 1.0, _]);
    plane || frog || pattern || spines
}

/// Every face of every box finds paint in its texture: a solid box's six
/// sides are whole, a fin shows on one side at least.
#[test]
fn every_face_has_its_texels() {
    use skins::Face::*;
    let sheets = skins::textures();
    let mut faces = 0;
    for (t, bones) in mob_skins::water_rigs() {
        let img = &sheets[usize::from(t)];
        for (b, c) in bones.iter().enumerate().flat_map(|(b, bone)| bone.boxes.iter().map(move |c| (b, c))) {
            let tex = c.tex.unwrap();
            let mut shown = 0;
            for face in [Down, Up, West, North, East, South] {
                let [x, y, w, h] = skins::rect(face, &tex).map(|v| v as i32);
                if w * h == 0 {
                    continue;
                }
                let texel = |x: i32, y: i32| img.px[y as usize * img.w + x.rem_euclid(img.w as i32) as usize][3] > 25;
                let n = (y..y + h).flat_map(|v| (x..x + w).map(move |u| (u, v))).filter(|&(u, v)| texel(u, v)).count();
                let share = n as f32 / (w * h) as f32;
                assert!(
                    may_be_clear(t, c) || share > 0.9,
                    "{} bone {b} {tex:?} {face:?}: {share}",
                    skins::java_path(t)
                );
                shown += i32::from(n > 0);
                faces += 1;
            }
            let pattern = (skins::TROPICAL_A_PATTERN..skins::TROPICAL_B_PATTERN + 6).contains(&t);
            assert!(shown > 0 || pattern, "{} bone {b} {tex:?} is clear", skins::java_path(t));
        }
    }
    assert!(faces > 2500, "{faces}");
}

fn mob(kind: MobKind) -> Mob {
    let mut m = Mob::new(kind, DVec3::new(0.0, 0.0, 4.0), 0.0);
    m.in_water = true;
    m
}

/// The textures `m`'s boxes draw with, in order, each once.
fn drawn(m: &Mob) -> Vec<skins::Tex> {
    let mut out = EntityMesh::default();
    build(std::slice::from_ref(m), DVec3::ZERO, Vec3::Z, 100.0, 1.0, &mut out);
    assert!(out.boxes().is_empty(), "{:?} still draws plain boxes", m.kind);
    let mut seen = Vec::new();
    for b in out.skinned() {
        let t = skins::ORIGINS.iter().position(|o| *o == [b.skins[0] as u16, (b.skins[0] >> 16) as u16]);
        let t = t.expect("a texture of the atlas") as skins::Tex;
        if !seen.contains(&t) {
            seen.push(t);
        }
    }
    seen
}

/// Every kind of this track draws from its own textures alone, each variant
/// and age its own.
#[test]
fn every_kind_and_variant_draws_its_own_texture() {
    let one = |kind, set: &dyn Fn(&mut Mob)| {
        let mut m = mob(kind);
        set(&mut m);
        drawn(&m)
    };
    let as_is = |_: &mut Mob| {};
    let baby = |m: &mut Mob| (m.baby, m.age) = (true, crate::entity::animals::BABY_AGE);
    assert_eq!(one(MobKind::Cod, &as_is), [skins::COD]);
    assert_eq!(one(MobKind::Salmon, &as_is), [skins::SALMON]);
    assert_eq!(one(MobKind::Tadpole, &as_is), [skins::TADPOLE]);
    for (kind, adult, young) in [
        (MobKind::Squid, skins::SQUID, skins::SQUID_BABY),
        (MobKind::GlowSquid, skins::GLOW_SQUID, skins::GLOW_SQUID_BABY),
        (MobKind::Dolphin, skins::DOLPHIN, skins::DOLPHIN_BABY),
        (MobKind::Turtle, skins::TURTLE, skins::TURTLE_BABY),
    ] {
        assert_eq!((one(kind, &as_is), one(kind, &baby)), (vec![adult], vec![young]), "{kind:?}");
    }
    for v in 0..5u8 {
        let colour = |m: &mut Mob| m.aquatic.as_mut().unwrap().variant = v;
        assert_eq!(one(MobKind::Axolotl, &colour), [skins::AXOLOTL + u16::from(v)]);
        let young = |m: &mut Mob| (colour(m), baby(m)).0;
        assert_eq!(one(MobKind::Axolotl, &young), [skins::AXOLOTL_BABY + u16::from(v)]);
    }
    for v in 0..3u8 {
        assert_eq!(one(MobKind::Frog, &|m| m.frog.as_mut().unwrap().variant = v), [skins::FROG + u16::from(v)]);
    }
    for puff in 0..3 {
        assert_eq!(one(MobKind::Pufferfish, &|m| m.aquatic.as_mut().unwrap().puff = puff), [skins::PUFFERFISH]);
    }
}

/// A tropical fish is its body in one dye and its pattern, a little larger,
/// in another: two draws of the same boxes with their own tints, for each of
/// the twelve patterns.
#[test]
fn tropical_fish_wear_their_pattern_in_its_own_colour() {
    for pattern in Pattern::ALL {
        let mut m = mob(MobKind::TropicalFish);
        let look = Tropical { pattern, base: DyeColor::Orange, pattern_color: DyeColor::Cyan };
        m.aquatic.as_mut().unwrap().tropical = Some(look);
        let (body, marks) = if pattern.large() {
            (skins::TROPICAL_B, skins::TROPICAL_B_PATTERN)
        } else {
            (skins::TROPICAL_A, skins::TROPICAL_A_PATTERN)
        };
        assert_eq!(drawn(&m), [body, marks + u16::from(pattern.index())], "{pattern:?}");
        let mut out = EntityMesh::default();
        build(std::slice::from_ref(&m), DVec3::ZERO, Vec3::Z, 100.0, 1.0, &mut out);
        let (base, over) = out.skinned().split_at(out.skinned().len() / 2);
        assert!(base.iter().all(|b| b.color[..3] == DyeColor::Orange.rgb()));
        assert!(over.iter().all(|b| b.color[..3] == DyeColor::Cyan.rgb()));
        // `CubeDeformation(0.008)`.
        assert!((over[0].max[0] - base[0].max[0] - 0.008).abs() < 1e-5);
    }
}

fn turn(p: &Parts, boxes: &'static [Cuboid]) -> Quat {
    p[mob_skins::find(p, boxes).expect("the part")].rot
}

/// `CodModel.setupAnim` and `CodRenderer.setupRotations`: the tail swings
/// `-0.45 sin(0.6 t)`, half as hard again out of the water, where the fish
/// lies on its side.
#[test]
fn a_cod_swings_its_tail_and_lies_on_its_side_out_of_water() {
    let tail = fish::COD_BONES[fish::COD_TAIL_BONE].boxes;
    let mut m = mob(MobKind::Cod);
    let time = 0.5;
    let age = age_ticks(time);
    let (sway, swing) = ((4.3f32.to_radians()) * (0.6 * age).sin(), -0.45 * (0.6 * age).sin());
    let p = water_mobs::pose(&m, time, 0.0);
    let want = Quat::from_rotation_y(sway) * Quat::from_rotation_y(-swing);
    assert!(turn(&p, tail).abs_diff_eq(want, 1e-4), "{} vs {want}", turn(&p, tail));
    m.in_water = false;
    let p = water_mobs::pose(&m, 0.0, 0.0);
    let up = p.root * Vec3::Y;
    assert!(up.y.abs() < 1e-4 && up.x.abs() > 0.99, "on its side: {up}");
}

/// `FrogModel.setupAnim`: the throat is there only while the frog croaks,
/// swelling by `FROG_CROAK`, and the tongue shoots out by `FROG_TONGUE`.
#[test]
fn a_frog_s_throat_swells_and_its_tongue_shoots_out() {
    let throat = frog::FROG_BONES[frog::part::CROAKING_BODY].boxes;
    let tongue = frog::FROG_BONES[frog::part::TONGUE].boxes;
    let mut m = mob(MobKind::Frog);
    (m.in_water, m.tick_count) = (false, 100);
    let size = |m: &Mob, boxes| {
        let p = water_mobs::pose(m, 0.0, 0.0);
        mob_skins::find(&p, boxes)
            .map(|i| Vec3::new(p[i].stretch.x_axis.x, p[i].stretch.y_axis.y, p[i].stretch.z_axis.z))
    };
    assert_eq!(size(&m, throat), None);
    assert_eq!(size(&m, tongue), Some(Vec3::ONE));
    // Half a second in: halfway from (1, 1, 1) to (1.3, 2.1, 1.6).
    m.anim.water.croak = Some(90);
    assert!(size(&m, throat).unwrap().abs_diff_eq(Vec3::new(1.15, 1.55, 1.3), 2e-3));
    // 0.15 s in: four fifths of the way from (1, 1, 1) to (0.5, 1, 5).
    m.anim.water.croak = None;
    m.anim.water.tongue = Some(97);
    assert!(size(&m, tongue).unwrap().abs_diff_eq(Vec3::new(0.6, 1.0, 4.2), 5e-3));
}

/// The egg belly shows only while a turtle carries eggs, and lifts it a
/// pixel (`AdultTurtleModel`).
#[test]
fn a_turtle_with_eggs_shows_them() {
    let mut m = mob(MobKind::Turtle);
    let belly = turtle::TURTLE_BONES[turtle::EGG_BELLY].boxes;
    let head = turtle::TURTLE_BONES[turtle::HEAD_BONE].boxes;
    let without = water_mobs::pose(&m, 0.0, 0.0);
    assert!(mob_skins::find(&without, belly).is_none());
    m.show_eggs(true, false);
    let with = water_mobs::pose(&m, 0.0, 0.0);
    assert!(mob_skins::find(&with, belly).is_some());
    let at = |p: &Parts| p[mob_skins::find(p, head).unwrap()].pivot.y;
    assert!((at(&with) - at(&without) - 1.0).abs() < 1e-5);
}

/// `DolphinCarryingItemLayer`: what a dolphin holds is drawn ahead of its
/// snout, level with it.
#[test]
fn a_dolphin_carries_its_item_in_front() {
    let mut m = mob(MobKind::Dolphin);
    let held = |m: &Mob| {
        let mut out = EntityMesh::default();
        build(std::slice::from_ref(m), DVec3::ZERO, Vec3::Z, 100.0, 1.0, &mut out);
        out.held_items().to_vec()
    };
    assert!(held(&m).is_empty());
    let cod = crate::inventory::Stack::new(crate::item::Item::from_name("cod").unwrap(), 1);
    m.equipment.set(crate::entity::equipment::Slot::MainHand, Some(cod));
    let [item] = held(&m)[..] else { panic!("one item") };
    let at = item.transform.transform_point3(Vec3::ZERO) - m.pos.as_vec3();
    let ahead = Vec3::new(m.yaw.cos(), 0.0, m.yaw.sin());
    assert!(at.dot(ahead) > 0.8 && at.dot(ahead) < 1.6, "{at}");
    assert!(at.y > 0.0 && at.y < 1.0, "{at}");
}

/// The glow squid is lit in the dark and goes dim when it's hurt; the squid
/// is as dark as the water.
#[test]
fn a_glow_squid_is_bright_in_the_dark() {
    let torch = |m: &Mob| {
        let mut out = EntityMesh::default();
        build(std::slice::from_ref(m), DVec3::ZERO, Vec3::Z, 100.0, 1.0, &mut out);
        out.skinned()[0].light[1]
    };
    let dark = |kind| {
        let mut m = mob(kind);
        (m.sky_light, m.block_light) = (0.0, 0.0);
        m
    };
    assert_eq!(torch(&dark(MobKind::Squid)), 0);
    let mut m = dark(MobKind::GlowSquid);
    assert!(torch(&m) >= 250, "{}", torch(&m));
    m.aquatic.as_mut().unwrap().dark = 100;
    assert_eq!(torch(&m), 0);
}

fn vehicles(cart: Minecart) -> EntityMesh {
    let mut out = EntityMesh::default();
    let view = crate::entity::draw_distance::DrawDistance::fog_only(64.0);
    build_minecarts(&[cart], DVec3::new(0.0, 1.0, -4.0), &view, 1.0, &mut out);
    out
}

fn vehicle(kind: CartKind) -> Minecart {
    Minecart::new(1, kind, DVec3::ZERO)
}

/// Each wood's boat and chest boat, bamboo's rafts and each dye's cushion
/// draws its own texture and no plain boxes; only a boat keeps the water out
/// (`BoatRenderer.submitTypeAdditions`), and not under water.
#[test]
fn every_boat_and_cushion_draws_its_own_texture() {
    let mut seen = std::collections::HashSet::new();
    for wood in 0..11u8 {
        for chest in [false, true] {
            let mut boat = vehicle(CartKind::Boat { wood, chest });
            let mesh = vehicles(boat);
            assert!(mesh.boxes().is_empty());
            assert!(seen.insert(mesh.skinned()[0].skins[0]), "wood {wood}");
            let raft = wood == boat_rigs::BAMBOO;
            let hull = if raft { 2 } else { 5 };
            assert_eq!(mesh.skinned().len(), hull + 4 + if chest { 3 } else { 0 });
            assert_eq!(mesh.water_patches().len(), usize::from(!raft));
            boat = vehicle(CartKind::Boat { wood, chest });
            boat.boat.eye_under = true;
            assert!(vehicles(boat).water_patches().is_empty());
        }
    }
    for colour in 0..16 {
        let mesh = vehicles(vehicle(CartKind::Cushion { colour }));
        assert!(mesh.boxes().is_empty());
        assert_eq!(mesh.skinned().len(), 1);
        assert!(seen.insert(mesh.skinned()[0].skins[0]), "colour {colour}");
        // 16 x 4 x 16 pixels on the block below.
        let v: Vec<Vec3> = (0..36).map(|i| Vec3::from(mesh.skinned()[0].vertex(i, 0).pos)).collect();
        let (lo, hi) = v.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(*p), h.max(*p)));
        assert!((lo - Vec3::new(-0.5, -1.0, 3.5)).length() < 2e-3, "{lo}");
        assert!((hi - Vec3::new(0.5, -0.75, 4.5)).length() < 2e-3, "{hi}");
    }
    assert_eq!(seen.len(), 38);
}

/// The hull points where the boat goes, `(cos, sin)` of its yaw: the chest,
/// whose middle Java sets 8 pixels astern, lies that far behind.
#[test]
fn a_boat_points_where_it_goes() {
    for yaw in [0.0, FRAC_PI_2, 2.0] {
        let mut boat = vehicle(CartKind::Boat { wood: 0, chest: true });
        boat.yaw = yaw;
        let mesh = vehicles(boat);
        let bottom = mesh.skinned().iter().find(|b| b.net[..3] == [12.0, 8.0, 12.0]).expect("the chest");
        let mid = std::array::from_fn::<f32, 3, _>(|i| (bottom.min[i] + bottom.max[i]) / 2.0);
        let at = Vec3::from_array(bottom.rows.map(|r| r[0] * mid[0] + r[1] * mid[1] + r[2] * mid[2] + r[3]));
        let from_boat = at + Vec3::new(0.0, 1.0, -4.0);
        let ahead = Vec3::new(yaw.cos(), 0.0, yaw.sin());
        assert!((from_boat.dot(ahead) + 0.5).abs() < 1e-3, "{yaw}: {from_boat}");
        assert!(from_boat.dot(ahead.cross(Vec3::Y)).abs() < 1e-3, "{yaw}: {from_boat}");
    }
}

/// The patch fills the hull between its floor and its rim, inside its
/// sides.
#[test]
fn the_water_patch_fills_the_hull() {
    let mesh = vehicles(vehicle(CartKind::Boat { wood: 0, chest: false }));
    let [patch] = mesh.water_patches() else { panic!("one patch") };
    let m = Mat4::from_cols_array_2d(&[
        [patch.rows[0][0], patch.rows[1][0], patch.rows[2][0], 0.0],
        [patch.rows[0][1], patch.rows[1][1], patch.rows[2][1], 0.0],
        [patch.rows[0][2], patch.rows[1][2], patch.rows[2][2], 0.0],
        [patch.rows[0][3], patch.rows[1][3], patch.rows[2][3], 1.0],
    ]);
    let corner = |v: [f32; 4]| m.transform_point3(Vec3::new(v[0], v[1], v[2])) + Vec3::new(0.0, 1.0, -4.0);
    let (a, b) = (corner(patch.min), corner(patch.max));
    let (lo, hi) = (a.min(b) * 16.0, a.max(b) * 16.0);
    assert!((lo.y - 6.0).abs() < 1e-3 && (hi.y - 9.0).abs() < 1e-3, "{lo} {hi}");
    let (x, z) = (hi.x - lo.x, hi.z - lo.z);
    assert!((x.min(z) - 16.0).abs() < 1e-3 && (x.max(z) - 28.0).abs() < 1e-3, "{lo} {hi}");
}

/// `AbstractBoatModel.animatePaddle` at the start and an eighth of a turn
/// in, and each paddle on its own.
#[test]
fn each_paddle_rows_by_java_s_stroke() {
    let mut r = Rig::new(boat_rigs::BOAT_BONES);
    boats::set_paddle(&mut r, 0, 0.0);
    boats::set_paddle(&mut r, 1, 0.0);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let y = lerp(-PI / 4.0, PI / 4.0, (1f32.sin() + 1.0) / 2.0);
    let close = |a: f32, b: f32| assert!((a - b).abs() < 1e-5, "{a} {b}");
    close(r.rot[boat_rigs::LEFT_PADDLE][0], lerp(-PI / 3.0, -PI / 12.0, 0.5));
    close(r.rot[boat_rigs::LEFT_PADDLE][1], y);
    close(r.rot[boat_rigs::RIGHT_PADDLE][1], PI - y);
    let t = PI / 4.0;
    boats::set_paddle(&mut r, 0, t);
    close(r.rot[boat_rigs::LEFT_PADDLE][0], lerp(-PI / 3.0, -PI / 12.0, ((-t).sin() + 1.0) / 2.0));
    // One rowing paddle leaves the other at rest.
    let mut boat = vehicle(CartKind::Boat { wood: 0, chest: false });
    let still = vehicles(vehicle(CartKind::Boat { wood: 0, chest: false }));
    (boat.boat.rowing, boat.boat.paddles) = ([true, false], [2.0, 0.0]);
    let rowed = vehicles(boat);
    let moved: Vec<bool> = rowed.skinned().iter().zip(still.skinned()).map(|(a, b)| a.rows != b.rows).collect();
    assert_eq!(moved[..5], [true, true, false, false, false], "the left paddle's two boxes");
}

/// `AbstractBoatRenderer`: a hit rocks the hull `sin(h) h d / 10` degrees
/// about its own side to side axis, the other way after the next.
#[test]
fn a_hit_rocks_the_boat() {
    let lean = |hits: u8| {
        let mut boat = vehicle(CartKind::Boat { wood: 0, chest: false });
        boat.yaw = FRAC_PI_2;
        for _ in 0..hits {
            boat.hurt_by(false, 1.0);
        }
        let mesh = vehicles(boat);
        let floor = mesh.skinned()[4];
        // The floor's normal, up at rest.
        Vec3::new(floor.rows[0][2], floor.rows[1][2], floor.rows[2][2]).normalize()
    };
    let level = lean(0);
    assert!(level.y.abs() > 0.999_99, "{level}");
    let angle = |v: Vec3| v.dot(level).clamp(-1.0, 1.0).acos().to_degrees();
    // The frame at the end of the tick: 9 ticks left and 9 of its damage.
    let want = |damage: f32| (9f32.sin() * 9.0 * (damage - 1.0) / 10.0).abs();
    assert!((angle(lean(1)) - want(10.0)).abs() < 0.02, "{} {}", angle(lean(1)), want(10.0));
    assert!((angle(lean(2)) - want(20.0)).abs() < 0.02);
    let side = |v: Vec3| v - level * v.dot(level);
    assert!(side(lean(1)).dot(side(lean(2))) < 0.0, "the other way round");
}

/// A mod's own tropical fish is laid out for the small body, and shows
/// neither a pattern nor a dye over its texture.
#[test]
fn a_mod_s_tropical_fish_wears_its_own_texture_plainly() {
    use crate::mods::mobs::{self, textures};
    let file = r#"{"name": "Koi", "base": "minecraft:tropical_fish", "texture": "ponds:entity/koi"}"#;
    let def = mobs::register("ponds", "koi", file).unwrap();
    let mut m = mob(MobKind::TropicalFish);
    let look = Tropical { pattern: Pattern::Betty, base: DyeColor::Red, pattern_color: DyeColor::White };
    m.aquatic.as_mut().unwrap().tropical = Some(look);
    m.custom = Some(Box::new(mobs::Custom::new(def)));
    // Without a picture of its own it looks like any tropical fish.
    assert_eq!(drawn(&m), [skins::TROPICAL_B, skins::TROPICAL_B_PATTERN + u16::from(Pattern::Betty.index())]);
    let [w, h] = textures::size(MobKind::TropicalFish, false).unwrap();
    textures::supply(def, false, [w, h], vec![200u8; w * h * 4]).unwrap();
    assert_eq!(textures::layout(8192).left_out, 0);
    let mut out = EntityMesh::default();
    build(std::slice::from_ref(&m), DVec3::ZERO, Vec3::Z, 100.0, 1.0, &mut out);
    let own: Vec<_> = out.skinned().iter().filter(|b| b.skins[0] != skins::NO_ORIGIN).collect();
    let small = fish::TROPICAL_A_BONES.iter().map(|b| b.boxes.len()).sum::<usize>();
    assert_eq!(own.len(), small, "the small body alone");
    for b in own {
        assert!((b.skins[0] >> 16) as usize >= skins::ATLAS_H, "drawn from its own texture");
        assert_eq!(b.color[..3], [255; 3]);
    }
}

/// `SquidRenderer.setupRotations` leaves out `LivingEntityRenderer`'s, which
/// tips the dying over; every other water mob falls on its side.
#[test]
fn a_dying_squid_stays_as_it_was() {
    let rows = |m: &Mob| {
        let mut out = EntityMesh::default();
        build(std::slice::from_ref(m), DVec3::ZERO, Vec3::Z, 100.0, 1.0, &mut out);
        out.skinned().iter().map(|b| b.rows).collect::<Vec<_>>()
    };
    for kind in [MobKind::Squid, MobKind::GlowSquid, MobKind::Dolphin, MobKind::Turtle] {
        for baby in [false, true] {
            let mut m = mob(kind);
            m.baby = baby;
            let alive = rows(&m);
            m.dying = Some(0.7);
            let squid = matches!(kind, MobKind::Squid | MobKind::GlowSquid);
            assert_eq!(rows(&m) == alive, squid, "{kind:?} {baby}");
        }
    }
}

/// `CushionRenderer.submit`: turned by its own yaw, to the nearest of the
/// four sides.
#[test]
fn a_cushion_turns_with_the_player_who_placed_it() {
    let side = |yaw: f32| {
        let mut c = vehicle(CartKind::Cushion { colour: 3 });
        c.yaw = yaw;
        let b = vehicles(c).skinned()[0];
        // Java's `NORTH` face, its model's -z: ours is +z.
        Vec3::new(b.rows[0][2], b.rows[1][2], b.rows[2][2]).normalize()
    };
    for quarter in 0..4 {
        let yaw = quarter as f32 * FRAC_PI_2;
        // `180 - toYRot()` about y, then over about x: the face that is
        // Java's -z ends up toward the yaw.
        let ahead = Vec3::new(yaw.cos(), 0.0, yaw.sin());
        assert!((side(yaw).dot(ahead).abs() - 1.0).abs() < 1e-5, "{quarter}: {}", side(yaw));
        assert_eq!(side(yaw + 0.6), side(yaw), "the nearest side");
        assert!(side(yaw).dot(side(yaw + FRAC_PI_2)).abs() < 1e-5);
    }
}
