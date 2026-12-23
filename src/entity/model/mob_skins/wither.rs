//! v1.14 Track 11: the wither on Java 26.4.1's `WitherBossModel`
//! (64 × 64, drawn at twice its size) in its two skins, `WitherArmorLayer`'s
//! energy at half health, and its skulls in flight.

use std::f32::consts::PI;

use super::super::rig::{Bone, ROOT, Rig, bone, jtex};
use super::*;
use skins::blended::{Blend, Mode};

const ZERO: [f32; 3] = [0.0; 3];
const RIBCAGE: usize = 1;
const TAIL: usize = 2;
const CENTER_HEAD: usize = 3;
const RIGHT_HEAD: usize = 4;
const LEFT_HEAD: usize = 5;

static W_SHOULDERS: &[Cuboid] = &[jtex([-10.0, 3.9, -0.5], [20.0, 3.0, 3.0], [0, 16])];
static W_RIBCAGE: &[Cuboid] = &[
    jtex([0.0, 0.0, 0.0], [3.0, 10.0, 3.0], [0, 22]),
    jtex([-4.0, 1.5, 0.5], [11.0, 2.0, 2.0], [24, 22]),
    jtex([-4.0, 4.0, 0.5], [11.0, 2.0, 2.0], [24, 22]),
    jtex([-4.0, 6.5, 0.5], [11.0, 2.0, 2.0], [24, 22]),
];
static W_TAIL: &[Cuboid] = &[jtex([0.0, 0.0, 0.0], [3.0, 6.0, 3.0], [12, 22])];
static W_CENTER: &[Cuboid] = &[jtex([-4.0; 3], [8.0; 3], [0, 0])];
static W_SIDE: &[Cuboid] = &[jtex([-4.0; 3], [6.0; 3], [32, 0])];

/// The ribcage's rest turn, whose end the tail hangs from.
const RIBCAGE_X: f32 = 0.204_203_52;

pub(in crate::entity::model) static BONES: &[Bone] = &[
    bone(W_SHOULDERS, ROOT, ZERO, ZERO),
    bone(W_RIBCAGE, ROOT, [-2.0, 6.9, -0.5], [RIBCAGE_X, 0.0, 0.0]),
    bone(W_TAIL, ROOT, [-2.0, 16.692_24, 1.527_87], [0.832_522, 0.0, 0.0]),
    bone(W_CENTER, ROOT, ZERO, ZERO),
    bone(W_SIDE, ROOT, [-8.0, 4.0, 0.0], ZERO),
    bone(W_SIDE, ROOT, [10.0, 4.0, 0.0], ZERO),
];

/// `WitherBossRenderer.getTextureLocation`: the blue skin while it
/// charges, blinking over the last 80 ticks.
fn skin(m: &Mob) -> Tex {
    match m.wither.as_ref().map_or(0, |s| s.invul) {
        t if t > 0 && (t > 80 || t / 5 % 2 != 1) => skins::WITHER_INVULNERABLE,
        _ => skins::WITHER,
    }
}

/// `WitherBossModel.setupAnim`: the ribcage sways `(0.065 + 0.05 *
/// cos(ageInTicks * 0.1)) * pi` with the tail from its end `(0.265 + 0.1 *
/// ..) * pi`; the middle head looks, the right and left ones at their own
/// targets.
pub(in crate::entity::model) fn pose(m: &Mob, time: f32) -> Parts {
    let sway = (age_ticks(time) * 0.1).cos();
    let mut r = Rig::new(BONES);
    let rib = (0.065 + 0.05 * sway) * PI;
    r.x_rot(RIBCAGE, rib);
    r.at[TAIL] = [-2.0, 6.9 + rib.cos() * 10.0, -0.5 + rib.sin() * 10.0];
    r.x_rot(TAIL, (0.265 + 0.1 * sway) * PI);
    r.look(CENTER_HEAD, m);
    let body = m.yaw.to_degrees() - 90.0;
    let heads = m.wither.as_ref().map_or([(body, 0.0); 2], |s| s.head_rot);
    for (bone, (y, x)) in [RIGHT_HEAD, LEFT_HEAD].into_iter().zip(heads) {
        r.rot[bone] = [x.to_radians(), (y - body).to_radians(), 0.0];
    }
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(skin(m)));
    p
}

/// `WitherArmorLayer` (`EnergySwirlLayer`): below half health the model
/// again, half a pixel larger, its `wither_armor` sliding and half added to
/// what is behind it.
pub(super) fn armor(m: &Mob, posed: &Parts, time: f32, draw: &mut dyn FnMut(&Part, &Blend)) {
    if !crate::entity::wither::powered(m) {
        return;
    }
    let age = age_ticks(time);
    let layer = Blend {
        color: [128, 128, 128, 255],
        emissive: true,
        shaded: false,
        // Java grows it 0.5, which lays the ribs' armour in the spine's own
        // front; a hair more keeps the two from flickering.
        grow: 0.51,
        scroll: [((age * 0.02).cos() * 3.0) % 1.0, (age * 0.01) % 1.0],
        ..Blend::new(skins::WITHER_ARMOR, Mode::Add)
    };
    for p in posed.iter() {
        draw(p, &layer);
    }
}

// ---------------------------------------------------------------- skulls

/// `WitherSkullRenderer.createSkullLayer`.
static SKULL: &[Cuboid] = &[jtex([-4.0, -8.0, -4.0], [8.0; 3], [0, 35])];
static SKULL_BONES: &[Bone] = &[bone(SKULL, ROOT, ZERO, ZERO)];

/// `WitherSkullRenderer`: a full-size skull standing on the projectile's
/// position, facing its flight, at block light 15; a dangerous one in the
/// invulnerable skin.
pub fn build_wither_skulls(skulls: &[crate::entity::wither::Skull], camera: DVec3, alpha: f64, out: &mut EntityMesh) {
    for k in skulls {
        let origin = (k.previous_pos.lerp(k.pos, alpha) - camera).as_vec3();
        let d = k.heading().normalize_or(Vec3::Z);
        let rot = Quat::from_rotation_y(d.x.atan2(d.z)) * Quat::from_rotation_x(-d.y.clamp(-1.0, 1.0).asin());
        let frame = BoxFrame::new(&|v: Vec3| origin + rot * v / 16.0, rot);
        let t = if k.dangerous { skins::WITHER_INVULNERABLE } else { skins::WITHER };
        for c in SKULL {
            let tex = c.tex.as_ref().expect("a textured box");
            skins::push(out, c, tex, (skins::Skin::one(t), None), &frame, ([255, 0, 0, 0], 255), ([0.0; 3], 0.0));
        }
    }
}

// ---------------------------------------------------------------- art

/// One skin's bone, from its darkest cracks to its worn edges.
struct Bones {
    crack: Rgb,
    dark: Rgb,
    bone: Rgb,
    worn: Rgb,
    socket: Rgb,
    glint: Rgb,
    tooth: Rgb,
}
const CHARRED: Bones = Bones {
    crack: [16, 16, 18],
    dark: [27, 27, 29],
    bone: [36, 36, 38],
    worn: [54, 54, 57],
    socket: [6, 6, 8],
    glint: [214, 220, 224],
    tooth: [128, 132, 136],
};
const CHARGED: Bones = Bones {
    crack: [40, 66, 106],
    dark: [58, 92, 138],
    bone: [80, 122, 172],
    worn: [130, 174, 218],
    socket: [22, 38, 72],
    glint: [255, 255, 255],
    tooth: [222, 236, 250],
};

fn bone_grain(b: &Bones, at: &At) -> Rgb {
    let [x, y] = at.texel;
    let n = hash(x / 2, y / 2, 0x3171) * 0.5 + hash(x, y, 0x3172) * 0.5;
    if n > 0.72 {
        b.worn
    } else if n < 0.2 {
        b.crack
    } else if n < 0.42 {
        b.dark
    } else {
        b.bone
    }
}

/// A skull's face, `rows` by `rows` texels: brow, sockets with a glint,
/// nose hole and a row of teeth.
fn face(b: &Bones, at: &At) -> Option<Rgb> {
    let (row, inset, small) = (at.row(), at.inset(), at.size.x < 7.0);
    if small {
        return match (row, inset) {
            (1, 0..=1) => Some(b.worn),
            (2, 1) => Some(b.glint),
            (2, 0) => Some(mix(b.glint, b.socket, 0.35)),
            (3, 0..=1) | (5, 1..=2) => Some(b.socket),
            (4, 1..=2) => Some(if at.col() % 2 == 0 { b.tooth } else { mix(b.tooth, b.socket, 0.5) }),
            _ => None,
        };
    }
    match (row, inset) {
        (2, 0..=2) | (3, 2) => Some(b.worn),
        // Narrow eyes, low at the nose.
        (3, 1) | (4, 2) => Some(b.glint),
        (4, 1) => Some(mix(b.glint, b.socket, 0.35)),
        (4, 0) | (5, 1..=2) | (7, 2..=3) | (6, 1) => Some(b.socket),
        (5, 3) => Some(b.crack),
        (6, 2..=3) => Some(if at.col() % 2 == 1 { b.tooth } else { mix(b.tooth, b.socket, 0.5) }),
        _ => None,
    }
}

fn texel(b: &Bones, at: &At) -> Option<Rgba> {
    let skull = at.bone >= CENTER_HEAD;
    let c = if skull
        && at.front()
        && let Some(c) = face(b, at)
    {
        c
    } else if at.bone == 0 && at.top() && at.depth() == 1 && at.col() % 3 == 1 {
        // Knuckles along the shoulders.
        b.worn
    } else if (at.bone == RIBCAGE && at.cube == 0 || at.bone == TAIL) && at.row() % 3 == 2 {
        // The spine's joints.
        b.crack
    } else if at.bone == RIBCAGE && at.cube > 0 && at.inset() == 0 {
        b.worn
    } else {
        bone_grain(b, at)
    };
    Some(speckle(c, at, 0.06))
}

/// The skull it throws, in its own corner of the same sheet.
fn skull_texel(b: &Bones, at: &At) -> Option<Rgba> {
    let c = if at.front() { face(b, at) } else { None };
    Some(speckle(c.unwrap_or_else(|| bone_grain(b, at)), at, 0.06))
}

/// The armour's energy: bright veins, white with a sallow green fringe, of
/// a noise that repeats round the sheet, so it slides past its edges
/// unseen.
fn paint_armor(img: &mut Image) {
    let wave = |x: f32, y: f32| {
        let t = TAU / 64.0;
        let a = (x * t * 2.0 + (y * t * 3.0).sin() * 1.7).sin();
        let b = (y * t * 3.0 + (x * t * 2.0).cos() * 1.9 + 1.0).sin();
        let c = ((x + y) * t * 2.0 + (x * t - y * t).sin() * 2.3).cos();
        (a + b + c).abs()
    };
    for y in 0..64 {
        for x in 0..64 {
            let v = wave(x as f32 + 0.5, y as f32 + 0.5) + hash(x, y, 0xA7) * 0.16;
            if v < 0.5 {
                let k = 1.0 - v / 0.5;
                let c = mix([58, 70, 34], [240, 246, 214], k);
                img.set(x, y, [c[0], c[1], c[2], 255]);
            }
        }
    }
}

pub(super) fn paint(t: Tex, img: &mut Image) {
    if t == skins::WITHER_ARMOR {
        return paint_armor(img);
    }
    let b = if t == skins::WITHER { &CHARRED } else { &CHARGED };
    paint_bones(img, BONES, |at| texel(b, at));
    paint_bones(img, SKULL_BONES, |at| skull_texel(b, at));
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_nets, opaque};
    use super::*;
    use crate::entity::model::skins::Face;

    fn wither(invul: i32) -> Mob {
        let mut m = Mob::new(MobKind::Wither, DVec3::ZERO, 0.0);
        m.wither.as_mut().unwrap().invul = invul;
        m
    }

    /// `WitherBossModel.createBodyLayer`'s and
    /// `WitherSkullRenderer.createSkullLayer`'s numbers.
    #[test]
    fn the_wither_and_its_skulls_are_java_s_textured_models() {
        assert_nets(
            BONES,
            &[
                ([-10.0, 3.9, -0.5], [20.0, 3.0, 3.0], [0, 16]),
                ([0.0, 0.0, 0.0], [3.0, 10.0, 3.0], [0, 22]),
                ([-4.0, 1.5, 0.5], [11.0, 2.0, 2.0], [24, 22]),
                ([-4.0, 4.0, 0.5], [11.0, 2.0, 2.0], [24, 22]),
                ([-4.0, 6.5, 0.5], [11.0, 2.0, 2.0], [24, 22]),
                ([0.0, 0.0, 0.0], [3.0, 6.0, 3.0], [12, 22]),
                ([-4.0; 3], [8.0; 3], [0, 0]),
                ([-4.0; 3], [6.0; 3], [32, 0]),
                ([-4.0; 3], [6.0; 3], [32, 0]),
            ],
        );
        assert_nets(SKULL_BONES, &[([-4.0, -8.0, -4.0], [8.0; 3], [0, 35])]);
        // The tail's rest place: 10 pixels along the leaning ribcage.
        let tail = BONES[TAIL].at;
        assert!((tail[1] - (6.9 + RIBCAGE_X.cos() * 10.0)).abs() < 1e-3);
        assert!((tail[2] - (-0.5 + RIBCAGE_X.sin() * 10.0)).abs() < 1e-3);
    }

    /// The side heads turn to their own targets: the right is `yHeadRots`'
    /// first, which counts from the world as the body's yaw does.
    #[test]
    fn three_heads_look_three_ways() {
        let mut m = wither(0);
        m.yaw = PI / 2.0;
        m.wither.as_mut().unwrap().head_rot = [(30.0, 10.0), (-40.0, -20.0)];
        m.head_yaw = 0.2;
        let p = pose(&m, 0.0);
        let look = |i: usize| p[i].rot * Vec3::Z;
        // Java's +y turn is toward the mob's right (-X here); +x looks down.
        let want = |y: f32, x: f32| {
            let (y, x) = (y.to_radians(), x.to_radians());
            Vec3::new(-y.sin() * x.cos(), -x.sin(), y.cos() * x.cos())
        };
        assert!((look(RIGHT_HEAD) - want(30.0, 10.0)).length() < 1e-4, "{}", look(RIGHT_HEAD));
        assert!((look(LEFT_HEAD) - want(-40.0, -20.0)).length() < 1e-4, "{}", look(LEFT_HEAD));
        assert!((look(CENTER_HEAD) - want(0.2f32.to_degrees(), 0.0)).length() < 1e-4);
        assert!(p[RIGHT_HEAD].pivot.x < 0.0 && p[LEFT_HEAD].pivot.x > 0.0);
    }

    /// `getTextureLocation` over the charge: blue, then blinking in its
    /// last 80 ticks, then charred.
    #[test]
    fn it_charges_in_its_blue_skin() {
        for (invul, blue) in
            [(220, true), (81, true), (80, true), (79, false), (75, false), (74, true), (4, true), (0, false)]
        {
            let want = if blue { skins::WITHER_INVULNERABLE } else { skins::WITHER };
            assert_eq!(pose(&wither(invul), 0.0)[0].skin, skins::Skin::one(want), "{invul}");
        }
    }

    /// Its armour comes at half health, half a pixel off every box and
    /// sliding.
    #[test]
    fn its_armour_shimmers_below_half_health() {
        let mut m = wither(0);
        let layers = |m: &Mob, time: f32| {
            let mut out = Vec::new();
            armor(m, &pose(m, time), time, &mut |_, b| out.push(*b));
            out
        };
        assert!(layers(&m, 0.0).is_empty());
        m.health = crate::entity::wither::MAX_HEALTH / 2.0;
        let on = layers(&m, 2.0);
        assert_eq!(on.len(), 6);
        let b = on[0];
        assert!((b.scroll[0] - ((40.0f32 * 0.02).cos() * 3.0) % 1.0).abs() < 1e-5);
        assert!((b.scroll[1] - 0.4).abs() < 1e-5);
        assert!(b.mode == Mode::Add && b.emissive && !b.shaded && b.color == [128, 128, 128, 255]);
        assert!((b.grow - 0.5).abs() < 0.02, "`INNER_ARMOR_DEFORMATION`, and a hair");
    }

    /// A skull flies face first, its base on its position, in the skin of
    /// its kind.
    #[test]
    fn skulls_fly_face_first() {
        use crate::entity::wither::Skull;
        for (dir, dangerous) in [(DVec3::X, false), (DVec3::new(0.0, -1.0, -1.0), true)] {
            let mut skull = Skull::replica(DVec3::ZERO, DVec3::ZERO, dangerous);
            skull.motion = dir;
            let mut out = EntityMesh::default();
            build_wither_skulls(&[skull], DVec3::ZERO, 1.0, &mut out);
            let [b] = out.skinned() else { panic!("one box") };
            let row = |r: [f32; 4]| Vec3::new(r[0], r[1], r[2]);
            let front = Vec3::from_array(b.rows.map(|r| row(r).dot(Vec3::Z))) * 16.0;
            assert!((front - dir.normalize().as_vec3()).length() < 1e-4, "{front}");
            let t = if dangerous { skins::WITHER_INVULNERABLE } else { skins::WITHER };
            assert_eq!(b.skins[0], skins::Skin::one(t).origins()[0]);
            assert_eq!(b.light[1], 255);
            assert_eq!([b.min[1], b.max[1]], [0.0, 8.0]);
        }
    }

    #[test]
    fn both_skins_are_solid_and_the_armour_is_veins() {
        for face_ in [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South] {
            for t in [skins::WITHER, skins::WITHER_INVULNERABLE] {
                for c in BONES.iter().flat_map(|b| b.boxes).chain(SKULL) {
                    assert_eq!(opaque(t, c, face_), 1.0, "{face_:?}");
                }
            }
        }
        let all = &skins::textures()[usize::from(skins::WITHER_ARMOR)];
        let k = all.px.iter().filter(|p| p[3] != 0).count() as f32 / all.px.len() as f32;
        assert!((0.1..0.45).contains(&k), "{k}");
    }
}
