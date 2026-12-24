//! v1.14 Track 12: the land and air mobs against Java 26.4.1: every box,
//! pivot, turn, net and scale of their models
//! (`tests/fixtures/java/26.4.1/land_air_models.json`, written by Java's
//! own `LayerDefinitions`), what each variant and state wears, what of
//! each net is see-through, and the poses `setupAnim` gives them.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, FRAC_PI_6, PI};

use glam::DVec3;

use super::super::rig::{Bone, ROOT, java_quat};
use super::super::{Parts, build, pose};
use super::tests::opaque;
use super::*;
use crate::entity::land_air_look;
use skins::{Face, Skin, land_air as la};

const FACES: [Face; 6] = [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South];

fn mob(kind: MobKind, baby: bool, look: &str) -> Mob {
    let mut m = Mob::new(kind, DVec3::ZERO, 0.0);
    m.on_ground = true;
    if baby {
        m.baby = true;
        m.age = crate::entity::animals::BABY_AGE;
    }
    if !look.is_empty() {
        assert!(land_air_look::pose(&mut m, look).is_some(), "{kind:?} {look}");
    }
    m
}

/// [`mob`] once its eased poses have settled.
fn settled(kind: MobKind, baby: bool, look: &str) -> Mob {
    let mut m = mob(kind, baby, look);
    for _ in 0..40 {
        m.tick_count += 1;
        m.tick_anim(DVec3::ZERO);
    }
    m
}

/// One box where it hangs: the poses of the parts above it (those that move
/// or turn anything), then its origin, size, deformation, `texOffs` and
/// whether it is mirrored.
#[derive(Debug)]
pub(super) struct Placed {
    chain: Vec<[f32; 6]>,
    pub(super) numbers: [f32; 11],
    mirror: bool,
}

impl Placed {
    pub(super) fn is(&self, other: &Placed) -> bool {
        let near = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 6e-4);
        self.mirror == other.mirror
            && self.chain.len() == other.chain.len()
            && self.chain.iter().zip(&other.chain).all(|(a, b)| near(a, b))
            && near(&self.numbers, &other.numbers)
    }
}

/// A model's boxes, its texture's nets `scale` times Java's layer's.
pub(super) fn ours(bones: &[Bone], range: std::ops::Range<usize>, scale: f32) -> Vec<Placed> {
    let mut out = Vec::new();
    for b in &bones[range] {
        let mut chain = Vec::new();
        let mut at = Some(b);
        while let Some(b) = at {
            let [x, y, z] = b.at;
            let [a, h, r] = b.rot;
            if b.at != [0.0; 3] || b.rot != [0.0; 3] {
                chain.push([x, y, z, a, h, r]);
            }
            at = (b.parent != ROOT).then(|| &bones[usize::from(b.parent)]);
        }
        for c in b.boxes {
            let tex = c.tex.expect("a textured box");
            let size = tex.size.map(|v| v / scale);
            let grow = [0, 1, 2].map(|k| (c.max[k] - c.min[k] - size[k]) / 2.0);
            let origin = [c.min[0] + grow[0], grow[1] - c.max[1], grow[2] - c.max[2]];
            let uv = tex.uv.map(|v| f32::from(v) / scale);
            let mut numbers = [0.0; 11];
            for (i, v) in origin.into_iter().chain(size).chain(grow).chain(uv).enumerate() {
                numbers[i] = v;
            }
            out.push(Placed { chain: chain.clone(), numbers, mirror: tex.mirror });
        }
    }
    out
}

/// Java's layer's boxes and its root's scale.
pub(super) fn java(models: &serde_json::Value, layer: &str) -> (Vec<Placed>, f32) {
    let parts = models[layer]["parts"].as_array().unwrap_or_else(|| panic!("{layer}"));
    let num = |v: &serde_json::Value| v.as_f64().unwrap() as f32;
    let list = |v: &serde_json::Value| v.as_array().unwrap().iter().map(num).collect::<Vec<f32>>();
    let mut out = Vec::new();
    for part in parts {
        let path = part["part"].as_str().unwrap();
        let mut chain = Vec::new();
        let mut at = path;
        while !at.is_empty() {
            let p = parts.iter().find(|p| p["part"] == at).unwrap();
            let pose: Vec<f32> = list(&p["at"]).into_iter().chain(list(&p["rot"])).collect();
            assert_eq!(list(&p["scale"]), [1.0; 3], "{layer} {at}: only roots are scaled");
            if pose.iter().any(|&v| v != 0.0) {
                chain.push(pose.try_into().unwrap());
            }
            at = at.rsplit_once('/').map_or("", |(up, _)| up);
        }
        for b in part["boxes"].as_array().unwrap() {
            let numbers: Vec<f32> = (0..4).flat_map(|i| list(&b[i])).collect();
            out.push(Placed { chain: chain.clone(), numbers: numbers.try_into().unwrap(), mirror: b[4] == true });
        }
    }
    (out, num(&parts[0]["scale"][0]))
}

fn models() -> serde_json::Value {
    serde_json::from_str(include_str!("../../../../tests/fixtures/java/26.4.1/land_air_models.json")).unwrap()
}

/// Every model is Java's, box by box: where each hangs, its size,
/// deformation, texture offset and mirroring.
#[test]
fn land_and_air_models_are_java_s_box_by_box() {
    let models = models();
    let whole = |b: &'static [Bone]| (b, 0..b.len(), 1.0);
    for (layer, (bones, range, scale)) in [
        ("cat#main", whole(feline::ADULT)),
        ("cat_baby#main", whole(feline::BABY)),
        ("ocelot#main", whole(feline::ADULT)),
        ("ocelot_baby#main", whole(feline::BABY)),
        ("fox#main", whole(fox::ADULT)),
        ("fox_baby#main", whole(fox::BABY)),
        ("parrot#main", whole(parrot::BONES)),
        ("goat#main", whole(goat::ADULT)),
        ("goat_baby#main", whole(goat::BABY)),
        ("bee#main", whole(bee::ADULT)),
        ("bee_baby#main", whole(bee::BABY)),
        ("bee_stinger#main", whole(bee::STINGER)),
        ("bat#main", whole(bat::BONES)),
        ("polar_bear#main", whole(polar_bear::ADULT)),
        ("polar_bear_baby#main", whole(polar_bear::BABY)),
        ("panda#main", whole(panda::ADULT)),
        ("panda_baby#main", whole(panda::BABY)),
        ("armadillo#main", whole(armadillo::ADULT)),
        ("armadillo_baby#main", whole(armadillo::BABY)),
        ("allay#main", whole(allay::BONES)),
        ("sniffer#main", whole(sniffer::ADULT)),
        ("sniffer_baby#main", whole(sniffer::BABY)),
        // Java's harness textures are twice their layer's size.
        ("happy_ghast#main", (happy_ghast::ADULT, 0..10, 2.0)),
        ("happy_ghast_harness#main", (happy_ghast::ADULT, 10..12, 2.0)),
        ("happy_ghast_baby#main", whole(happy_ghast::BABY)),
        ("wolf_armor#main", whole(wolf_armor::BONES)),
    ] {
        let mut mine = ours(bones, range, scale);
        let (mut want, _) = java(&models, layer);
        if layer == "goat_baby#main" {
            // `HeadMain` is the head's own box over again: same place, same
            // net. One is drawn.
            want.retain(|b| b.chain.first() != Some(&[0.0, -1.3126, -1.1548, 0.0, 0.0, 0.0]));
        }
        for b in &want {
            let i = mine.iter().position(|p| p.is(b)).unwrap_or_else(|| panic!("{layer}: no {b:?} in {mine:#?}"));
            mine.swap_remove(i);
        }
        assert!(mine.is_empty(), "{layer}: more than Java's: {mine:?}");
    }
    // The ropes' sheet leaves the tentacles bare, so only the body is kept.
    let ropes = ours(happy_ghast::ADULT, 12..13, 2.0);
    let (want, _) = java(&models, "happy_ghast_ropes#main");
    assert!(ropes.len() == 1 && want.iter().any(|b| b.is(&ropes[0])), "{ropes:?}");
}

/// How tall `m` is drawn, in blocks, and how tall its posed parts are.
fn heights(m: &Mob) -> (f32, f32) {
    let span = |ys: &mut dyn Iterator<Item = f32>| {
        let (lo, hi) = ys.fold((f32::MAX, f32::MIN), |(lo, hi), y| (lo.min(y), hi.max(y)));
        hi - lo
    };
    let mut mesh = EntityMesh::flat();
    build(std::slice::from_ref(m), m.pos, Vec3::X, 64.0, 0.0, &mut mesh);
    let parts = pose(m, 0.0, 0.0);
    let mut corners = parts.iter().flat_map(|p| {
        p.boxes.iter().flat_map(move |c| {
            (0..8).map(move |i| {
                let v = Vec3::from_array([0, 1, 2].map(|k| if i >> k & 1 == 0 { c.min[k] } else { c.max[k] }));
                (p.pivot + p.rot * (p.stretch * v)).y / 16.0
            })
        })
    });
    (span(&mut mesh.iter().map(|v| v.pos[1])), span(&mut corners))
}

/// Each model is drawn at its Java root's scale.
#[test]
fn land_and_air_models_are_drawn_at_java_s_scale() {
    let models = models();
    for (layer, kind, baby) in [
        ("cat#main", MobKind::Cat, false),
        ("cat_baby#main", MobKind::Cat, true),
        ("ocelot#main", MobKind::Ocelot, false),
        ("fox#main", MobKind::Fox, false),
        ("fox_baby#main", MobKind::Fox, true),
        ("parrot#main", MobKind::Parrot, false),
        ("goat#main", MobKind::Goat, false),
        ("goat_baby#main", MobKind::Goat, true),
        ("bee#main", MobKind::Bee, false),
        ("bee_baby#main", MobKind::Bee, true),
        ("bat#main", MobKind::Bat, false),
        ("polar_bear#main", MobKind::PolarBear, false),
        ("polar_bear_baby#main", MobKind::PolarBear, true),
        ("panda#main", MobKind::Panda, false),
        ("panda_baby#main", MobKind::Panda, true),
        ("armadillo#main", MobKind::Armadillo, false),
        ("armadillo_baby#main", MobKind::Armadillo, true),
        ("allay#main", MobKind::Allay, false),
        ("sniffer#main", MobKind::Sniffer, false),
        ("sniffer_baby#main", MobKind::Sniffer, true),
        ("happy_ghast#main", MobKind::HappyGhast, false),
        ("happy_ghast_baby#main", MobKind::HappyGhast, true),
    ] {
        let m = mob(kind, baby, "");
        let (_, want) = java(&models, layer);
        let (drawn, posed) = heights(&m);
        let whole = drawn / posed;
        let got = pose(&m, 0.0, 0.0).iter().map(|p| p.stretch.x_axis.length() * whole).fold(f32::MAX, f32::min);
        assert!((got - want).abs() < 1e-3, "{layer}: {got}, Java {want}");
    }
}

/// The faces of `bones` that texture `t` leaves partly or wholly clear:
/// `(bone, box, face)` with how much is painted.
fn clear_faces(t: Tex, bones: &[Bone]) -> Vec<(usize, usize, Face, f32)> {
    let mut out = Vec::new();
    for (b, bone) in bones.iter().enumerate() {
        for (i, c) in bone.boxes.iter().enumerate() {
            let size = c.tex.unwrap().size;
            for face in FACES {
                let (w, h) = match face {
                    Face::Down | Face::Up => (size[0], size[2]),
                    Face::West | Face::East => (size[2], size[1]),
                    _ => (size[0], size[1]),
                };
                // A flat box has no net on its edges.
                let painted = opaque(t, c, face);
                if w * h > 0.0 && painted < 1.0 {
                    out.push((b, i, face, painted));
                }
            }
        }
    }
    out
}

/// Every face of every box is painted, but for the shapes the sheets cut
/// out of a box or a plane (wings, ears, hair, ropes, armour), and those
/// are neither empty where something shows nor full where it's cut.
#[test]
fn land_and_air_textures_cover_every_box() {
    let solid: Vec<(Tex, &'static [Bone])> = (0..la::CATS)
        .flat_map(|i| [(la::CAT + i, feline::ADULT), (la::CAT_BABY + i, feline::BABY)])
        .chain([(la::OCELOT, feline::ADULT), (la::OCELOT_BABY, feline::BABY)])
        .chain((0..4).flat_map(|i| [(la::FOX + i, fox::ADULT), (la::FOX_BABY + i, fox::BABY)]))
        .chain([(la::POLAR_BEAR, polar_bear::ADULT), (la::POLAR_BEAR_BABY, polar_bear::BABY)])
        .chain((0..7).flat_map(|i| [(la::PANDA + i, panda::ADULT), (la::PANDA_BABY + i, panda::BABY)]))
        .collect();
    for (t, bones) in solid {
        let mut clear = clear_faces(t, bones);
        if t < la::FOX {
            // An adult's muzzle's back, inside the head, is bare, as in
            // Java's; a persian's flat face has no muzzle at all.
            let kitten = std::ptr::eq(bones, feline::BABY);
            let muzzle = if kitten { (0, 3) } else { (0, 1) };
            let bare = clear.extract_if(.., |(b, i, ..)| (*b, *i) == muzzle).collect::<Vec<_>>();
            let flat = t == la::CAT + 7 || t == la::CAT_BABY + 7;
            assert!(bare.iter().all(|&(_, _, face, painted)| painted == 0.0 && (flat || face == Face::South)));
            assert_eq!(bare.len(), if flat { 6 } else { usize::from(!kitten) }, "{}", skins::java_path(t));
        }
        assert!(clear.is_empty(), "{}: {clear:?}", skins::java_path(t));
    }
    // What the others leave clear, box by box as `part.box`: a capital for a
    // face with nothing on it, a small letter for one cut to a shape. Java's
    // own sheets leave the same faces bare.
    for (t, bones, want) in [
        (la::PARROT, parrot::BONES, "8.0Ew"),
        (la::GOAT, goat::ADULT, "0.2we 4.1Uwnes"),
        (la::GOAT_BABY, goat::BABY, "4.0Uwnes"),
        (la::BEE, bee::ADULT, "2.0E 3.0DUNESw 4.0DUWNSe 5.0Ud 6.0Ud 7.0Sn 8.0Sn 9.0Sn"),
        (la::BEE_BABY, bee::BABY, "0.0DUNESw 0.1DUWNSe 2.0E 3.0Ud 4.0Ud 5.0Sn 6.0Sn 7.0Sn"),
        (la::BEE_STINGER, bee::STINGER, ""),
        (la::BAT, bat::BONES, "2.0ns 3.0ns 4.0ns 5.0ns 6.0ns 7.0ns 8.0ns"),
        (la::ARMADILLO, armadillo::ADULT, "0.0Uwnes 5.0ns 7.0ns"),
        (la::ARMADILLO_BABY, armadillo::BABY, "0.0Uwnes"),
        (la::ALLAY, allay::BONES, "2.0Uwnes 2.1DUwnes 5.0we 6.0we"),
        (la::SNIFFER, sniffer::ADULT, "1.0Uwnes 1.1Uwnes 1.2D 2.0Uwnes 2.1D 3.0Uwnes 4.0Uwnes 5.0U 6.0DS"),
        (la::SNIFFLET, sniffer::BABY, "1.0Uwnes 1.1Uwnes 2.0Uwnes 3.0Uwnes 4.0Uwnes 5.0U 6.0DS"),
        (la::HAPPY_GHAST, &happy_ghast::ADULT[..10], ""),
        (la::HAPPY_GHAST_BABY, happy_ghast::BABY, "0.0we"),
        (la::HARNESS, &happy_ghast::ADULT[10..12], "0.0Uwnes 1.0DUSwne"),
        (la::HAPPY_GHAST_ROPES, &happy_ghast::ADULT[12..], "0.0Nduwes"),
        (
            la::WOLF_ARMOR,
            wolf_armor::BONES,
            "1.0Uwnes 1.1DUWNES 1.2DUWNES 1.3DUWNES 2.0Duwne 3.0Duwne \
             4.0DUwnes 5.0DUwnes 6.0DUwnes 7.0DUwnes 9.0DUWNES",
        ),
        (
            la::CAT_COLLAR,
            feline::ADULT,
            "0.0DUWNES 0.1DUWNES 0.2DUWNES 0.3DUWNES 1.0Udwnes 2.0DUWNES 3.0DUWNES \
             4.0DUWNES 5.0DUWNES 6.0DUWNES 7.0DUWNES",
        ),
        (
            la::CAT_COLLAR_BABY,
            feline::BABY,
            "0.0DUWNES 0.1DUWNES 0.2DUWNES 0.3DUWNES 1.0DUWNES 2.0DUWNES 3.0DUWNES \
             4.0Sduwne 5.0DUWNES 6.0DUWNES",
        ),
    ] {
        let clear = clear_faces(t, bones);
        let mut got: Vec<String> = Vec::new();
        for of_box in clear.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
            let letter = |f: Face| char::from(b"DUWNES"[FACES.iter().position(|&g| g == f).unwrap()]);
            let bare = of_box.iter().filter(|c| c.3 == 0.0).map(|c| letter(c.2));
            let cut = of_box.iter().filter(|c| c.3 > 0.0).map(|c| letter(c.2).to_ascii_lowercase());
            got.push(format!("{}.{}{}", of_box[0].0, of_box[0].1, bare.chain(cut).collect::<String>()));
        }
        assert_eq!(got.join(" "), want, "{}", skins::java_path(t));
    }
    // Every harness is cut as the white one is, and every bee as the plain
    // one of its age.
    for i in 0..16 {
        assert_eq!(cut_out(la::HARNESS + i), cut_out(la::HARNESS), "harness {i}");
    }
    for i in 0..4 {
        assert_eq!(cut_out(la::BEE + i), cut_out(la::BEE), "bee {i}");
        assert_eq!(cut_out(la::BEE_BABY + i), cut_out(la::BEE_BABY), "young bee {i}");
    }
    // The armour's dye and its cracks lie only on its scutes, and each
    // stage breaks it further.
    let scutes = cut_out(la::WOLF_ARMOR);
    let on_them = |t: Tex| {
        let layer = cut_out(t);
        assert!(layer.iter().zip(&scutes).all(|(&l, &s)| s || !l), "{}", skins::java_path(t));
        layer.iter().filter(|&&l| l).count()
    };
    let cracks = [0, 1, 2].map(|i| on_them(la::WOLF_ARMOR_CRACKS + i));
    assert!(0 < cracks[0] && cracks[0] < cracks[1] && cracks[1] < cracks[2], "{cracks:?}");
    let dyed = on_them(la::WOLF_ARMOR_OVERLAY);
    assert!(0 < dyed && dyed < scutes.iter().filter(|&&s| s).count(), "{dyed}");
}

/// Which texels of texture `t` show.
fn cut_out(t: Tex) -> Vec<bool> {
    let ([ox, oy], [w, h]) = (skins::ORIGINS[usize::from(t)], skins::size(t));
    let texel = |x: usize, y: usize| skins::atlas_texel(i32::from(ox) + x as i32, i32::from(oy) + y as i32)[3] > 25;
    (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| texel(x, y)).collect()
}

/// The skin every drawn part wears.
fn worn(m: &Mob) -> Skin {
    let parts = pose(m, 0.0, 1.0);
    let first = parts[0].skin;
    assert!(parts.iter().all(|p| p.skin == first), "{:?}", m.kind);
    first
}

/// Each variant and state wears its own Java texture, the young theirs.
#[test]
fn every_variant_wears_its_own_texture() {
    let paths = |kind: MobKind, baby: bool, look: &str| {
        let skin = worn(&mob(kind, baby, look));
        let layers = skin.0.iter().filter(|&&t| t != Tex::MAX);
        layers.map(|&t| skins::java_path(t)).collect::<Vec<_>>().join(" + ")
    };
    use MobKind as K;
    for coat in crate::entity::cat_spawner::VARIANTS {
        assert_eq!(paths(K::Cat, false, coat), format!("cat/cat_{coat}"));
        assert_eq!(paths(K::Cat, true, coat), format!("cat/cat_{coat}_baby"));
    }
    for (kind, baby, look, want) in [
        (K::Cat, false, "persian:collar_blue", "cat/cat_persian + cat/cat_collar"),
        (K::Cat, true, "persian:collar_blue", "cat/cat_persian_baby + cat/cat_collar_baby"),
        (K::Ocelot, false, "", "cat/ocelot"),
        (K::Ocelot, true, "", "cat/ocelot_baby"),
        (K::Fox, false, "red", "fox/fox"),
        (K::Fox, false, "red:sleeping", "fox/fox_sleep"),
        (K::Fox, false, "snow", "fox/fox_snow"),
        (K::Fox, false, "snow:sleeping", "fox/fox_snow_sleep"),
        (K::Fox, true, "red", "fox/fox_baby"),
        (K::Fox, true, "red:sleeping", "fox/fox_sleep_baby"),
        (K::Fox, true, "snow", "fox/fox_snow_baby"),
        (K::Fox, true, "snow:sleeping", "fox/fox_snow_sleep_baby"),
        (K::Parrot, false, "red_blue", "parrot/parrot_red_blue"),
        (K::Parrot, false, "blue", "parrot/parrot_blue"),
        (K::Parrot, false, "green", "parrot/parrot_green"),
        (K::Parrot, false, "yellow_blue", "parrot/parrot_yellow_blue"),
        (K::Parrot, false, "grey", "parrot/parrot_grey"),
        (K::Goat, false, "", "goat/goat"),
        (K::Goat, true, "", "goat/goat_baby"),
        (K::Bee, false, "", "bee/bee"),
        (K::Bee, false, "angry", "bee/bee_angry"),
        (K::Bee, false, "nectar", "bee/bee_nectar"),
        (K::Bee, false, "angry:nectar", "bee/bee_angry_nectar"),
        (K::Bee, true, "", "bee/bee_baby"),
        (K::Bee, true, "angry:nectar", "bee/bee_angry_nectar_baby"),
        (K::Bat, false, "resting", "bat/bat"),
        (K::PolarBear, false, "standing", "bear/polarbear"),
        (K::PolarBear, true, "", "bear/polarbear_baby"),
        (K::Panda, false, "normal", "panda/panda"),
        (K::Panda, true, "normal", "panda/panda_baby"),
        (K::Armadillo, false, "", "armadillo/armadillo"),
        (K::Armadillo, true, "rolled", "armadillo/armadillo_baby"),
        (K::Allay, false, "", "allay/allay"),
        (K::Sniffer, false, "digging", "sniffer/sniffer"),
        (K::Sniffer, true, "", "sniffer/snifflet"),
        (K::HappyGhast, false, "", "ghast/happy_ghast"),
        (K::HappyGhast, true, "", "ghast/happy_ghast_baby"),
    ] {
        assert_eq!(paths(kind, baby, look), want, "{kind:?} {look}");
    }
    for gene in ["lazy", "worried", "playful", "brown", "weak", "aggressive"] {
        assert_eq!(paths(K::Panda, false, gene), format!("panda/panda_{gene}"));
        assert_eq!(paths(K::Panda, true, gene), format!("panda/{gene}_panda_baby"));
    }
}

/// A part's turn is Java's `xRot`, `yRot` and `zRot`.
fn turned(p: &Parts, i: usize, java: [f32; 3]) {
    let want = java_quat(java);
    assert!(p[i].rot.angle_between(want) < 2e-3, "part {i}: {} for {java:?} ({want})", p[i].rot);
}

fn moved(from: &Parts, to: &Parts, i: usize, by: [f32; 3]) {
    let d = to[i].pivot - from[i].pivot;
    assert!((d - Vec3::from_array(by)).length() < 2e-3, "part {i} moved {d}, not {by:?}");
}

/// `ParrotModel.setupAnim`: sitting it sinks a pixel with its wings shut,
/// its tail up by 30 degrees and its feet a radian further forward;
/// dancing its feet splay 20 degrees and it circles; in the air its feet
/// tuck by 40 degrees. `GoatModel.setupAnim`: a ram lowers the head to 30
/// degrees, a kid's to 52.5, and a lost horn is not drawn.
#[test]
fn parrots_and_goats_pose_as_java_s() {
    let stand = pose(&mob(MobKind::Parrot, false, ""), 0.0, 1.0);
    let sit = pose(&mob(MobKind::Parrot, false, "sitting"), 0.0, 1.0);
    let dance = pose(&mob(MobKind::Parrot, false, "dancing"), 0.0, 1.0);
    let part = |boxes: &'static [Cuboid], p: &Parts| find(p, boxes).unwrap();
    let bone = |i: usize| parrot::BONES[i];
    let (body, tail, wing, leg) = (0, 1, 2, 9);
    for i in [body, tail, wing] {
        moved(&stand, &sit, i, [0.0, -1.0, 0.0]);
        // At age 0 the circle starts a pixel to its left.
        moved(&stand, &dance, i, [1.0, 0.0, 0.0]);
    }
    let [x, y, _] = bone(wing).rot;
    turned(&sit, wing, [x, y, -0.0873]);
    turned(&sit, tail, [bone(tail).rot[0] + FRAC_PI_6, 0.0, 0.0]);
    let i = part(bone(leg).boxes, &sit);
    turned(&sit, i, [bone(leg).rot[0] + 1.0, 0.0, 0.0]);
    turned(&dance, i, [bone(leg).rot[0], 0.0, -PI / 9.0]);
    let mut air = mob(MobKind::Parrot, false, "");
    air.on_ground = false;
    turned(&pose(&air, 0.0, 1.0), i, [bone(leg).rot[0] + PI * 2.0 / 9.0, 0.0, 0.0]);

    for (baby, head, down) in [(false, 0, 30f32), (true, 5, 52.5)] {
        let whole = pose(&mob(MobKind::Goat, baby, ""), 0.0, 1.0);
        turned(&pose(&mob(MobKind::Goat, baby, "ramming"), 0.0, 1.0), head, [down.to_radians(), 0.0, 0.0]);
        for (look, lost) in [("one_horn", 1), ("no_horns", 2)] {
            assert_eq!(pose(&mob(MobKind::Goat, baby, look), 0.0, 1.0).len(), whole.len() - lost, "{look}");
        }
    }
}

/// `BeeModel.setupAnim`: flying, the legs tuck and the body bobs unless it
/// is angry; the stinger goes once used, an adult's and a baby's.
#[test]
fn bees_pose_as_java_s() {
    for baby in [false, true] {
        let whole = pose(&mob(MobKind::Bee, baby, ""), 0.0, 1.0);
        assert_eq!(pose(&mob(MobKind::Bee, baby, "stung"), 0.0, 1.0).len(), whole.len() - 1);
        let mut m = mob(MobKind::Bee, baby, "");
        m.on_ground = false;
        // At age 0 `cos(age * 0.18)` is 1.
        turned(&pose(&m, 0.0, 1.0), 0, [0.1 + PI * 0.025, 0.0, 0.0]);
        m.bee.as_mut().unwrap().anger = 40;
        turned(&pose(&m, 0.0, 1.0), 0, [0.0; 3]);
    }
}

/// `PolarBearModel.setupAnim` at full height: the body rears 63 degrees,
/// the head rises 24 pixels and comes 13 back, the front legs rise 20 and
/// turn 81 degrees, all at the model's 1.2.
#[test]
fn a_polar_bear_rears_up_as_java_s() {
    let four = pose(&settled(MobKind::PolarBear, false, ""), 0.0, 1.0);
    let up = pose(&settled(MobKind::PolarBear, false, "standing"), 0.0, 1.0);
    turned(&up, 1, [FRAC_PI_2 - PI * 0.35, 0.0, 0.0]);
    moved(&four, &up, 1, [0.0, -2.0 * 1.2, 0.0]);
    moved(&four, &up, 0, [0.0, 24.0 * 1.2, -13.0 * 1.2]);
    turned(&up, 0, [PI * 0.15, 0.0, 0.0]);
    for leg in [4, 5] {
        moved(&four, &up, leg, [0.0, 20.0 * 1.2, -4.0 * 1.2]);
        turned(&up, leg, [-PI * 0.45, 0.0, 0.0]);
    }
}

/// `PandaModel` and `PandaRenderer.setupRotations`: a sitting panda is
/// tipped back a quarter turn about its rump, 0.8 blocks up; one on its
/// back is turned over 1.3 up; a roll ends upright where it began.
#[test]
fn pandas_sit_lie_and_roll_as_java_s() {
    let stand = pose(&settled(MobKind::Panda, false, ""), 0.0, 1.0);
    let sit = pose(&settled(MobKind::Panda, false, "sitting"), 0.0, 1.0);
    // The hind legs' pivots, turned with the whole panda: Java's
    // `translate(0, 0.8, 0)`, 90 degrees about x, `translate(0, -1, 0)`.
    for leg in [2, 3] {
        let p = stand[leg].pivot - Vec3::Y * 16.0;
        let want = Vec3::new(p.x, 12.8 + p.z, -p.y);
        assert!((sit[leg].pivot - want).length() < 1e-2, "{} {want}", sit[leg].pivot);
    }
    assert!(sit[0].pivot.y > sit[1].pivot.y, "the head is over the body");
    let back = pose(&settled(MobKind::Panda, false, "on_back"), 0.0, 1.0);
    for i in 0..stand.len() {
        let p = stand[i].pivot;
        let want = Vec3::new(p.x, 20.8 - p.y, -p.z);
        assert!((back[i].pivot - want).length() < 1e-2, "{i}: {} {want}", back[i].pivot);
    }
    for baby in [false, true] {
        let mut m = settled(MobKind::Panda, baby, "");
        let stand = pose(&m, 0.0, 0.0);
        let at = |m: &mut Mob, tick: u8| {
            m.panda.as_mut().unwrap().rolling = tick;
            pose(m, 0.0, 0.0)
        };
        // Half way it is upside down (`rollCounter` 16: two quarters).
        let over = at(&mut m, 16);
        let body = usize::from(!baby);
        let up = over[body].rot * stand[body].rot.inverse() * Vec3::Y;
        assert!(up.y < -0.99, "{baby}: {up}");
        // Java holds a quarter's end for a tick, then it is upright.
        let done = at(&mut m, 32);
        assert!((done[body].pivot - stand[body].pivot).length() < 1e-2, "{baby}");
    }
    // A cub sits only to hide from thunder. Java moves it 0.8 down and 0.55
    // ahead in the turned frame then, which sets it on the ground.
    let hiding = pose(&settled(MobKind::Panda, true, "worried:scared"), 0.0, 1.0);
    for leg in [2, 3] {
        assert!((hiding[leg].pivot.y - (12.8 - 8.8 - 3.0)).abs() < 0.05, "{}", hiding[leg].pivot);
    }
    // Eating raises the head and paws; what it eats is drawn at its paws.
    let mut eater = settled(MobKind::Panda, false, "eating");
    let mut mesh = EntityMesh::flat();
    build(std::slice::from_ref(&eater), eater.pos, Vec3::X, 64.0, 1.0, &mut mesh);
    let held = mesh.held_items();
    assert_eq!(held.len(), 1);
    let at = held[0].transform.transform_point3(Vec3::ZERO);
    // It faces +x here. Java's (0.1, 1.4, -0.6), chewing, through the
    // quarter turn: 1.6 blocks up and 0.9 ahead, `sin(age * 0.6)` lifting
    // it by 0.2 and drawing it in by 0.09, before the item's own `ground`
    // transform.
    let chew = (at.y - 1.6) / 0.2;
    assert!(chew.abs() <= 1.0 && (at.x - (0.899 - 0.09 * chew)).abs() < 0.02, "{at}");
    eater.panda.as_mut().unwrap().sitting = false;
    let mut mesh = EntityMesh::flat();
    build(std::slice::from_ref(&eater), eater.pos, Vec3::X, 64.0, 1.0, &mut mesh);
    assert!(mesh.held_items().is_empty(), "`PandaHoldsItemLayer`: only while it sits");
}

/// `ArmadilloModel.setupAnim`: hidden, only the ball, the head and the
/// front legs draw. `SnifferModel`: digging, its body sinks to the ground.
#[test]
fn armadillos_hide_and_sniffers_dig_as_java_s() {
    for (baby, bones) in [(false, armadillo::ADULT), (true, armadillo::BABY)] {
        let open = pose(&mob(MobKind::Armadillo, baby, ""), 0.0, 1.0);
        let shut = pose(&mob(MobKind::Armadillo, baby, "rolled"), 0.0, 1.0);
        let ball = bones.last().unwrap().boxes;
        assert!(find(&open, ball).is_none() && find(&shut, ball).is_some(), "{baby}");
        assert!(find(&shut, bones[0].boxes).is_none(), "the body's own boxes hide");
        assert!(shut.len() < open.len());
    }
    let stand = pose(&mob(MobKind::Sniffer, false, ""), 0.0, 1.0);
    let dig = pose(&mob(MobKind::Sniffer, false, "digging"), 0.0, 1.0);
    let body = find(&stand, sniffer::ADULT[1].boxes).unwrap();
    assert!(dig[body].pivot.y < stand[body].pivot.y - 2.0);
}

/// `AllayModel.setupAnim`: idle, the wings are tipped 25 degrees and beat
/// from 27 degrees off, the arms hang 25 degrees out and it bobs a quarter
/// pixel; holding, the arms reach forward 60 degrees. It glows at block
/// light 15 (`AllayRenderer.getBlockLightLevel`).
#[test]
fn allays_pose_as_java_s() {
    let idle = pose(&settled(MobKind::Allay, false, ""), 0.0, 1.0);
    let part = |i: usize| find(&idle, allay::BONES[i].boxes).unwrap();
    let head = part(1);
    turned(&idle, head, [0.0; 3]);
    // The root's pivot is 23.5, the head's 3.99 above it, both lowered a
    // quarter pixel in Java's y.
    assert!((idle[head].pivot.y - (24.0 - 23.5 + 3.99 - 0.25)).abs() < 1e-3, "{}", idle[head].pivot);
    let arms = [part(3), part(3) + 1];
    let out = 0.436_332_32;
    turned(&idle, arms[0], [0.0, 0.0, out]);
    turned(&idle, arms[1], [0.0, 0.0, -out]);
    let wing = arms[1] + 1;
    turned(&idle, wing, [out, -FRAC_PI_4 + PI * 0.15, 0.0]);
    let holding = pose(&settled(MobKind::Allay, false, "holding"), 0.0, 1.0);
    turned(&holding, arms[0], [-PI / 3.0, 0.279_252_68, out]);
    let mut m = settled(MobKind::Allay, false, "");
    (m.sky_light, m.block_light) = (0.0, 0.0);
    let mut mesh = EntityMesh::flat();
    build(std::slice::from_ref(&m), m.pos, Vec3::X, 64.0, 1.0, &mut mesh);
    assert!(!mesh.is_empty() && mesh.iter().all(|v| v.torch[0] == 255));
}

/// `HappyGhastModel` and `HappyGhastHarnessModel`: a harness draws the
/// body in to 0.9375 inside it and brings its goggles, over the eyes while
/// ridden and turned up 45 degrees on the brow otherwise; the ropes go
/// round it while something is leashed to a harnessed ghast.
#[test]
fn a_happy_ghast_wears_its_harness_goggles_and_ropes() {
    let bare = pose(&mob(MobKind::HappyGhast, false, ""), 0.0, 1.0);
    assert_eq!(bare.len(), 10, "a body and nine tentacles");
    assert_eq!(pose(&mob(MobKind::HappyGhast, false, "ropes"), 0.0, 1.0).len(), 10, "no ropes without a harness");
    for (i, dye) in skins::DYE_NAMES.iter().enumerate() {
        let p = pose(&mob(MobKind::HappyGhast, false, &format!("harness_{dye}")), 0.0, 1.0);
        assert_eq!(p.len(), 12);
        for part in &p.data[10..12] {
            let Skin([t, ..]) = part.skin;
            assert_eq!(t, la::HARNESS + i as Tex);
            assert_eq!(skins::java_path(t), format!("equipment/happy_ghast_body/{dye}_harness"));
        }
        assert_eq!(p[0].skin, Skin::one(la::HAPPY_GHAST));
    }
    let parked = pose(&mob(MobKind::HappyGhast, false, "harness_red"), 0.0, 1.0);
    let ridden = pose(&mob(MobKind::HappyGhast, false, "harness_red:ridden:ropes"), 0.0, 1.0);
    assert!((parked[0].stretch.x_axis.x - 4.0 * 0.9375).abs() < 1e-4);
    assert!((parked[10].stretch.x_axis.x - 4.0).abs() < 1e-4);
    turned(&parked, 11, [-FRAC_PI_4, 0.0, 0.0]);
    turned(&ridden, 11, [0.0; 3]);
    moved(&parked, &ridden, 11, [0.0, -5.0 * 4.0, 0.0]);
    assert_eq!(ridden.len(), 13);
    assert_eq!(ridden[12].skin, Skin::one(la::HAPPY_GHAST_ROPES));
    assert_eq!(ridden[12].pivot, ridden[0].pivot);
}

/// `WolfArmorLayer`: the armour over an adult wolf's body, head and legs
/// where they are, its scutes, then the dyed overlay in its colour, then
/// how cracked it is; a pup wears none.
#[test]
fn wolf_armour_is_scutes_its_dye_and_its_cracks() {
    let armour = |look: &str| {
        let m = mob(MobKind::Wolf, false, look);
        let (skin, dye) = (wolf_armor::skin(&m), wolf_armor::dye(&m));
        let p = pose(&m, 0.0, 1.0);
        let bare = pose(&mob(MobKind::Wolf, false, look.split(':').next().unwrap()), 0.0, 1.0);
        (skin, dye, p, bare)
    };
    let (skin, _, _, _) = armour("pale");
    assert!(skin.is_none());
    for (look, want, colour) in [
        ("pale:armor", vec![la::WOLF_ARMOR], [255; 3]),
        ("pale:armor:low", vec![la::WOLF_ARMOR, la::WOLF_ARMOR_CRACKS], [255; 3]),
        (
            "pale:armor_red:medium",
            vec![la::WOLF_ARMOR, la::WOLF_ARMOR_OVERLAY, la::WOLF_ARMOR_CRACKS + 1],
            crate::color::DyeColor::Red.rgb(),
        ),
        (
            "pale:armor_blue:high",
            vec![la::WOLF_ARMOR, la::WOLF_ARMOR_OVERLAY, la::WOLF_ARMOR_CRACKS + 2],
            crate::color::DyeColor::Blue.rgb(),
        ),
    ] {
        let (skin, dye, p, bare) = armour(look);
        let layers: Vec<Option<Tex>> = want.iter().map(|&t| Some(t)).collect();
        assert_eq!(skin, Some(Skin::layers(&layers)), "{look}");
        assert_eq!(dye, colour, "{look}");
        let worn: Vec<_> = p.iter().filter(|q| Some(q.skin) == skin).collect();
        assert_eq!(worn.len(), 7, "head, body, mane and four legs; nothing on the tail");
        assert_eq!(p.len(), bare.len() + worn.len());
        for q in worn {
            // Each on a part of the wolf, a fifth of a pixel out from it.
            let on = bare.iter().any(|b| {
                b.pivot == q.pivot
                    && b.rot == q.rot
                    && b.boxes
                        .iter()
                        .zip(q.boxes)
                        .all(|(b, q)| (0..3).all(|k| (b.min[k] - q.min[k] - 0.2).abs() < 1e-4))
            });
            assert!(on, "{look}: {:?}", q.pivot);
        }
    }
    // Only the overlay takes the dye.
    let dyed = Skin::layers(&[Some(la::WOLF_ARMOR), Some(la::WOLF_ARMOR_OVERLAY), Some(la::WOLF_ARMOR_CRACKS)]);
    assert_eq!(la::tint_layers(dyed), Some(0b0010));
    assert_eq!(la::tint_layers(Skin::one(la::WOLF_ARMOR)), None);
    let mut pup = mob(MobKind::Wolf, true, "");
    pup.wolf_armor.as_mut().unwrap().armor = Some(crate::inventory::Stack::new(crate::item::Item::WOLF_ARMOR, 1));
    assert!(pose(&pup, 0.0, 1.0).iter().all(|p| p.skin.0[0] < skins::LAND_AIR));
}

/// A stinger in a player is Java's two crossed planes on its own texture.
#[test]
fn a_stinger_is_two_textured_planes() {
    let mut out = EntityMesh::flat();
    bee::stinger(&mut out, Vec3::ZERO, Quat::IDENTITY, 1.0, ([255, 0, 0, 0], 0));
    assert_eq!(out.len(), 2 * 36);
    assert!(out.iter().all(|v| v.torch[1] == skins::SKIN_MATERIAL));
    let far = out.iter().map(|v| Vec3::from(v.pos).abs().max_element()).fold(0.0, f32::max);
    assert!((far - 1.0).abs() < 1e-4, "two pixels long: {far}");
}

/// Every one of these mobs draws in the skinned pass alone, in at most the
/// boxes Java's model has: a crowd is one batch, as the other textured
/// mobs are.
#[test]
fn a_crowd_of_them_is_one_batch_of_skinned_boxes() {
    use MobKind as K;
    let kinds = [
        K::Cat,
        K::Ocelot,
        K::Fox,
        K::Parrot,
        K::Goat,
        K::Bee,
        K::Bat,
        K::PolarBear,
        K::Panda,
        K::Armadillo,
        K::Allay,
        K::Sniffer,
        K::HappyGhast,
    ];
    let mobs: Vec<Mob> = kinds.iter().flat_map(|&k| [mob(k, false, ""), mob(k, true, "")]).collect();
    let mut mesh = EntityMesh::default();
    build(&mobs, DVec3::ZERO, Vec3::X, 64.0, 1.0, &mut mesh);
    assert!(mesh.is_empty() && mesh.boxes().is_empty(), "no plain boxes are left");
    assert!(mesh.skinned().len() > kinds.len());
}

/// The horn a goat has left is on its own side (`hasLeftHorn`,
/// `hasRightHorn`), for a guest as well.
#[test]
fn a_one_horned_goat_shows_the_horn_it_has() {
    // The left and right horns' places in `GoatModel` and `BabyGoatModel`.
    for (baby, bones, horns) in [(false, goat::ADULT, [1, 2]), (true, goat::BABY, [7, 6])] {
        for left in [true, false] {
            let mut goat = mob(MobKind::Goat, baby, "one_horn");
            goat.animal.as_mut().unwrap().left_horn = left;
            let mut guest = mob(MobKind::Goat, baby, "");
            guest.apply_look(&goat.look());
            for (m, who) in [(&goat, "host"), (&guest, "guest")] {
                let p = pose(m, 0.0, 1.0);
                let shown = horns.map(|i| find(&p, bones[i].boxes).is_some());
                assert_eq!(shown, [left, !left], "{who}: left, right (baby: {baby})");
            }
        }
    }
}

/// Invisibility hides the wolf and the ghast, not what they wear:
/// `WolfArmorLayer`, `SimpleEquipmentLayer` and `RopesLayer` don't ask
/// (`CatCollarLayer` does, so a cat's collar goes with its coat).
#[test]
fn an_unseen_mob_s_armour_and_harness_still_show() {
    use crate::simulation::effects::Effect;
    for (kind, look, worn) in [
        (MobKind::Wolf, "pale:tame:armor_red:low", 7),
        (MobKind::Wolf, "pale:tame", 0),
        (MobKind::HappyGhast, "harness_red:ropes", 3),
        (MobKind::HappyGhast, "", 0),
        (MobKind::Cat, "tabby:collar_red", 0),
    ] {
        let mut m = mob(kind, false, look);
        let parts = pose(&m, 0.0, 1.0);
        let boxes = |m: &Mob| {
            let mut mesh = EntityMesh::default();
            build(std::slice::from_ref(m), DVec3::NEG_X * 8.0, Vec3::X, 100.0, 1.0, &mut mesh);
            assert!(mesh.boxes().is_empty());
            mesh.skinned().to_vec()
        };
        let seen = boxes(&m);
        m.effects.add(Effect::Invisibility, 0, 200);
        let unseen = boxes(&m);
        // The worn parts come last, as they are drawn over the mob.
        let want: usize = parts.data[parts.len() - worn..parts.len()].iter().map(|p| p.boxes.len()).sum();
        assert_eq!(unseen.len(), want, "{kind:?} {look}");
        assert_eq!(unseen[..], seen[seen.len() - want..], "{kind:?} {look}");
    }
}

/// `CatRenderer.setupRotations` rolls a lying cat onto its left side
/// (`Axis.ZP` by 90 degrees, before the model is turned over), and the
/// models' `head.zRot` turns the head most of the way back: its crown is up
/// and its chin on the ground.
#[test]
fn a_lying_cat_rests_on_its_left_side_with_its_head_upright() {
    for (baby, bones, head, body) in [(false, feline::ADULT, 0, 1), (true, feline::BABY, 0, 4)] {
        let mut cat = mob(MobKind::Cat, baby, "tabby");
        let standing = pose(&cat, 0.0, 1.0);
        cat.pose_cat_for_capture(true);
        let lying = pose(&cat, 0.0, 1.0);
        let turned = |bone: usize, of: Vec3| {
            let i = find(&lying, bones[bone].boxes).expect("drawn");
            lying[i].rot * standing[i].rot.inverse() * of
        };
        // The mob's right is this game's -X.
        let right = turned(body, Vec3::NEG_X);
        assert!(right.y > 0.99, "its right side is up (baby: {baby}): {right}");
        let crown = turned(head, Vec3::Y);
        assert!(crown.y > 0.9, "the top of its head is up (baby: {baby}): {crown}");
    }
}
