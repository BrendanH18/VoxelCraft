//! Original painted skins on the humanoid and skeletal nets. Keep the
//! equipment indices together across age, costume and swimming changes.
//! Nets measured from 26.4 HumanoidModel, SkeletonModel, BoggedModel,
//! BabyZombieModel and LayerDefinitions.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

use super::super::rig::{Bone, ROOT, Rig, bone, jtex, jtexg};
use super::skins as s;
use super::*;

const BODY: usize = 0;
const LEFT_LEG: usize = 1;
const RIGHT_LEG: usize = 2;
const LEFT_ARM: usize = 3;
const RIGHT_ARM: usize = 4;
const HEAD: usize = 5;
const ZERO: [f32; 3] = [0.; 3];
const fn joint(boxes: &'static [Cuboid], x: f32, y: f32) -> Bone {
    bone(boxes, ROOT, [x, y, 0.], ZERO)
}

const fn head(g: f32) -> [Cuboid; 2] {
    [jtexg([-4., -8., -4.], [8.; 3], g, [0, 0]), jtexg([-4., -8., -4.], [8.; 3], g + 0.5, [32, 0])]
}
const fn arm(g: f32, left: bool, unique: bool) -> Cuboid {
    let o = [if left { -1. } else { -3. }, -2., -2.];
    let c = jtexg(o, [4., 12., 4.], g, if left && unique { [32, 48] } else { [40, 16] });
    if left && !unique { c.mirrored() } else { c }
}
const fn leg(g: f32, left: bool, unique: bool) -> Cuboid {
    let c = jtexg([-2., 0., -2.], [4., 12., 4.], g, if left && unique { [16, 48] } else { [0, 16] });
    if left && !unique { c.mirrored() } else { c }
}

// Static tables share one layout at the base, 0.20 and 0.25 growths.
// The torso turns about the spine at y=24, where armour attaches.
macro_rules! humanoid {
    ($growth:expr, $unique:expr) => {
        &[
            joint(&[jtexg([-4., 0., -2.], [8., 12., 4.], $growth, [16, 16])], 0., 0.),
            joint(&[leg($growth, true, $unique)], 1.9, 12.),
            joint(&[leg($growth, false, $unique)], -1.9, 12.),
            joint(&[arm($growth, true, $unique)], 5., 2.),
            joint(&[arm($growth, false, $unique)], -5., 2.),
            joint(&head($growth), 0., 0.),
        ]
    };
}
static ADULT: &[Bone] = humanoid!(0., false);
static CUSTOM: &[Bone] = humanoid!(0., true);
static CRUST: &[Bone] = humanoid!(0.25, true);
static RAGS: &[Bone] = humanoid!(0.25, false);
static MOSS: &[Bone] = humanoid!(0.2, false);

macro_rules! small {
    ($growth:expr) => {
        &[
            joint(&[jtexg([-2., -2.5, -1.], [4., 5., 2.], $growth, [16, 16])], 0., 17.5),
            joint(&[jtexg([-1., 0., -1.], [2., 4., 2.], $growth, [0, 16])], 1., 20.),
            joint(&[jtexg([-1., 0., -1.], [2., 4., 2.], $growth, [8, 16])], -1., 20.),
            joint(&[jtexg([-1., -0.5, -1.], [2., 5., 2.], $growth, [28, 16])], 3., 15.5),
            joint(&[jtexg([-1., -0.5, -1.], [2., 5., 2.], $growth, [36, 16])], -3., 15.5),
            joint(
                &[jtex([-3., -6.25, -3.], [6.; 3], [3, 3]), jtexg([-3., -6.15, -3.], [6.; 3], 0.25, [35, 3])],
                0.,
                15.25,
            ),
        ]
    };
}

static BABY: &[Bone] = small!(0.);
static BABY_CRUST: &[Bone] = small!(0.25);

const SHIN: Cuboid = jtex([-1., 0., -1.], [2., 12., 2.], [0, 16]);
const BONE_ARM: Cuboid = jtex([-1., -2., -1.], [2., 12., 2.], [40, 16]);
const RIBS: Cuboid = jtex([-4., 0., -2.], [8., 12., 4.], [16, 16]);
const BONES: [Bone; 6] = [
    joint(&[RIBS], 0., 0.),
    joint(&[SHIN.mirrored()], 2., 12.),
    joint(&[SHIN], -2., 12.),
    joint(&[BONE_ARM.mirrored()], 5., 2.),
    joint(&[BONE_ARM], -5., 2.),
    joint(&head(0.), 0., 0.),
];
const CAP: [f32; 3] = [6., 4., 0.];
const CAP_A: Cuboid = jtex([-3., -3., 0.], CAP, [50, 16]);
const CAP_B: Cuboid = jtex([-3., -3., 0.], CAP, [50, 22]);
const CAP_C: Cuboid = jtex([-3., -4., 0.], CAP, [50, 28]);
const fn cap(c: &'static [Cuboid], at: [f32; 3], rot: [f32; 3]) -> Bone {
    bone(c, HEAD as u8, at, rot)
}
static BOGGED: &[Bone] = &[
    BONES[0],
    BONES[1],
    BONES[2],
    BONES[3],
    BONES[4],
    BONES[5],
    cap(&[CAP_A], [3., -8., 3.], [0., FRAC_PI_4, 0.]),
    cap(&[CAP_A], [3., -8., 3.], [0., 3. * FRAC_PI_4, 0.]),
    cap(&[CAP_B], [-3., -8., -3.], [0., FRAC_PI_4, 0.]),
    cap(&[CAP_B], [-3., -8., -3.], [0., 3. * FRAC_PI_4, 0.]),
    cap(&[CAP_C], [-2., -1., 4.], [-FRAC_PI_2, 0., FRAC_PI_4]),
    cap(&[CAP_C], [-2., -1., 4.], [-FRAC_PI_2, 0., 3. * FRAC_PI_4]),
];
static PARCHED: &[Bone] = &[
    joint(
        &[RIBS, jtex([-4., 10., -2.], [8., 1., 4.], [28, 0]), jtexg([-4., 0., -2.], [8., 12., 4.], 0.025, [16, 48])],
        0.,
        0.,
    ),
    joint(&[SHIN, jtex([-1.5, 0., -1.5], [3., 12., 3.], [4, 49])], 2., 12.),
    joint(&[SHIN, jtex([-1.5, 0., -1.5], [3., 12., 3.], [0, 49])], -2., 12.),
    joint(
        &[jtex([-1., -2., -1.], [2., 12., 2.], [56, 16]), jtex([-1.45, -2.025, -1.5], [3., 12., 3.], [40, 48])],
        5.5,
        2.,
    ),
    joint(&[BONE_ARM, jtex([-1.55, -2.025, -1.5], [3., 12., 3.], [42, 33])], -5.5, 2.),
    joint(&[jtex([-4., -8., -4.], [8.; 3], [0, 0]), jtexg([-4., -8., -4.], [8.; 3], 0.2, [0, 32])], 0., 0.),
];

fn bones(t: Tex) -> &'static [Bone] {
    match t {
        s::SKELETON | s::WITHER_SKELETON | s::STRAY => &BONES,
        s::BOGGED => BOGGED,
        s::PARCHED => PARCHED,
        s::STRAY_OVERLAY => RAGS,
        s::BOGGED_OVERLAY => MOSS,
        s::ZOMBIE | s::HUSK => ADULT,
        s::DROWNED | s::FROSTBITE => CUSTOM,
        s::ZOMBIE_BABY | s::HUSK_BABY | s::DROWNED_BABY | s::FROSTBITE_BABY => BABY,
        s::DROWNED_OUTER_LAYER | s::FROSTBITE_OUTER_LAYER => CRUST,
        s::DROWNED_OUTER_LAYER_BABY => BABY_CRUST,
        _ => unreachable!(),
    }
}

fn costume(kind: MobKind, baby: bool) -> (Tex, Option<Tex>) {
    let small = Tex::from(baby);
    match kind {
        MobKind::Skeleton => (s::SKELETON, None),
        MobKind::WitherSkeleton => (s::WITHER_SKELETON, None),
        MobKind::Stray => (s::STRAY, Some(s::STRAY_OVERLAY)),
        MobKind::Bogged => (s::BOGGED, Some(s::BOGGED_OVERLAY)),
        MobKind::Parched => (s::PARCHED, None),
        MobKind::Husk => (s::HUSK + small, None),
        MobKind::Drowned => (s::DROWNED + small, Some(s::DROWNED_OUTER_LAYER + small)),
        MobKind::Frostbite => (s::FROSTBITE + small, (!baby).then_some(s::FROSTBITE_OUTER_LAYER)),
        MobKind::Zombie => (s::ZOMBIE + small, None),
        MobKind::Giant => (s::ZOMBIE, None),
        _ => unreachable!(),
    }
}

fn layer(t: Tex, m: &Mob, h: &Humanoid, swim: f32) -> Parts {
    let mut r = Rig::new(bones(t));
    r.look(HEAD, m);
    if swim > 0. {
        r.x_rot(HEAD, 0.);
    }
    r.y_rot(BODY, h.body_y);
    r.x_rot(LEFT_LEG, h.left_leg);
    r.x_rot(RIGHT_LEG, h.right_leg);
    for (i, arm) in [(LEFT_ARM, h.left_arm), (RIGHT_ARM, h.right_arm)] {
        let x = r.at[i][0];
        let (sin, cos) = h.body_y.sin_cos();
        r.at[i][0] = x * cos;
        r.at[i][2] = -x * sin;
        r.rot[i] = [arm.x, arm.y, arm.z];
    }
    if t == s::BOGGED && m.sheared {
        r.shown[6..12].fill(false);
    }
    let mut p = r.parts();
    p.skin_all(s::Skin::one(t));
    p
}

pub(in crate::entity::model) fn pose(m: &Mob, time: f32, alpha: f32, baby: bool) -> Parts {
    let (base, outer) = costume(m.kind, baby);
    let skeletal = base <= s::PARCHED;
    let mut h = if skeletal {
        let holding_bow = m.main_hand().is_some_and(|s| s.item == crate::item::Item::BOW);
        hostiles::skeleton_limbs(m, time, !holding_bow)
    } else {
        zombie_limbs(m, time, m.main_hand().is_none())
    };
    let swim = if skeletal { 0. } else { mob_anim_lerp(alpha, m.anim.o_swim, m.anim.swim) };
    if swim > 0. {
        drowned_swim(&mut h, swim, age_ticks(time));
    }
    let mut parts = layer(base, m, &h, swim);
    if let Some(t) = outer {
        for (i, &part) in layer(t, m, &h, swim).iter().enumerate() {
            // Copy the underlying joints as well as their orientations.
            // A skeletal leg pivots at ±2, the humanoid coat at ±1.9.
            parts.push(Part { pivot: parts[i].pivot, rot: parts[i].rot, ..part });
        }
    }
    if swim > 0. {
        let tip = swim * (-10. - head_x(m).to_degrees());
        parts.turn_about(Vec3::new(0., m.shape().height as f32 * 8., 0.), Quat::from_rotation_x(-tip.to_radians()));
    }
    parts
}

// -------------------------------------------------------------- art

fn bones_texel(t: Tex, a: &At) -> Option<Rgba> {
    let (light, dark, hollow) = match t {
        s::WITHER_SKELETON => ([89, 83, 90], [53, 49, 56], [23, 19, 25]),
        s::STRAY => ([183, 211, 214], [106, 141, 155], [28, 46, 61]),
        s::BOGGED => ([158, 171, 115], [85, 101, 74], [35, 40, 33]),
        s::PARCHED => ([243, 216, 166], [169, 124, 81], [54, 45, 42]),
        _ => ([230, 223, 206], [165, 153, 132], [45, 41, 47]),
    };
    let (x, y) = (a.col(), a.row());
    if a.bone > HEAD {
        // Paint both sides of the flat caps and stems. Their pairs of
        // crossed planes share one region of the net.
        if y >= 2 && !(2..4).contains(&x) || y == 0 && !(1..5).contains(&x) {
            return None;
        }
        let c = if y >= 2 {
            [219, 196, 137]
        } else if a.bone < 8 {
            [168, 62, 46]
        } else {
            [133, 80, 45]
        };
        return Some(speckle(c, a, 0.14));
    }
    if a.cube != 0 {
        if t != s::PARCHED {
            return None;
        }
        let edge = match a.bone {
            HEAD => a.top() || y < 2 || a.side() && a.depth() >= 3 && y < 6 || a.back(),
            BODY => a.cube == 1 || y < 5 || y == 5 && x < 3,
            LEFT_LEG | RIGHT_LEG => (3..=5).contains(&y) || y == 9,
            _ => y < 3 || (7..10).contains(&y),
        };
        if !edge {
            return None;
        }
        let band = if (x.div_euclid(3) + y).rem_euclid(4) == 0 { [153, 106, 68] } else { [207, 163, 102] };
        return Some(fur(band, a, 0.14));
    }
    let i = a.inset();
    let c = match a.bone {
        HEAD if a.front() => {
            if (3..=4).contains(&y) && (1..=2).contains(&i) {
                if t == s::STRAY && y == 4 && i == 2 { [189, 248, 246] } else { hollow }
            } else if y == 5 && i == 3 || y == 6 && i > 0 && x % 2 == 0 {
                hollow
            } else if y >= 6 || y == 2 && (1..=2).contains(&i) || y == 5 && i < 2 {
                dark
            } else {
                light
            }
        }
        HEAD if a.bottom() || (a.side() && (y >= 5 || (y == 2 && a.depth() > 4))) => dark,
        HEAD => light,
        BODY => {
            let spine = (a.front() || a.back()) && i >= 3;
            if !a.top() && !a.bottom() && !spine && (matches!(y, 2 | 5 | 8 | 9) || i == 0 && y == 7) {
                return None;
            }
            if a.bottom() || y % 3 == 1 || a.side() && a.depth() > 1 || spine && y % 3 == 2 { dark } else { light }
        }
        _ => {
            if y == 2 || y == 6 || y == 9 || a.bottom() {
                dark
            } else if a.side() || y % 3 == 1 {
                mix(light, dark, 0.32)
            } else {
                light
            }
        }
    };
    Some(speckle(c, a, 0.075))
}

fn coat_texel(t: Tex, a: &At) -> Option<Rgba> {
    let (c, stitch, thickness) = match t {
        s::STRAY_OVERLAY => ([97, 134, 151], [175, 198, 194], 0.46),
        s::BOGGED_OVERLAY => ([76, 105, 61], [160, 170, 76], 0.55),
        s::DROWNED_OUTER_LAYER | s::DROWNED_OUTER_LAYER_BABY => ([42, 107, 100], [138, 161, 94], 0.42),
        s::FROSTBITE_OUTER_LAYER => ([159, 210, 236], [228, 246, 252], 0.28),
        _ => unreachable!(),
    };
    let [x, y] = a.texel;
    let stripe = hash(x / 2, y / 3, 0x769);
    let level = a.f.y + 0.14 * (stripe - 0.5);
    let cover = match a.bone {
        HEAD if a.cube != 0 => false,
        HEAD if a.front() => level > 0.83 || (a.inset() == 0 && level > 0.57),
        HEAD => a.top() || !a.bottom() && level > 0.8 - thickness * stripe,
        BODY => a.top() || !a.bottom() && (level > 1. - thickness || stripe < thickness * 0.78),
        LEFT_ARM | RIGHT_ARM => level > 0.74 || (level > 0.23 && stripe < 0.26),
        _ => level > 0.83 || (level < 0.5 && stripe < 0.38),
    };
    if !cover {
        return None;
    }
    let edge = a.noise(0x722);
    let highlight =
        if t == s::FROSTBITE_OUTER_LAYER { edge > 0.51 } else { edge > 0.88 || (x + y * 2).rem_euclid(11) == 0 };
    Some(fur(if highlight { stitch } else { mix(c, stitch, stripe * 0.32) }, a, 0.19))
}

fn walker_texel(t: Tex, a: &At) -> Option<Rgba> {
    let (skin, cloth, trousers, eye) = match t {
        s::HUSK | s::HUSK_BABY => ([167, 137, 94], [139, 114, 81], [87, 69, 51], [50, 34, 36]),
        s::DROWNED | s::DROWNED_BABY => ([95, 158, 142], [43, 102, 103], [54, 77, 101], [181, 246, 213]),
        s::FROSTBITE | s::FROSTBITE_BABY => ([153, 181, 207], [63, 93, 134], [51, 65, 92], [207, 244, 255]),
        _ => ([103, 153, 80], [28, 152, 151], [77, 70, 144], [30, 41, 35]),
    };
    let shade = [37, 42, 43];
    let scuff = mix(skin, shade, 0.34);
    let (x, y) = (a.col(), a.row());
    let baby = matches!(t, s::ZOMBIE_BABY | s::HUSK_BABY | s::DROWNED_BABY | s::FROSTBITE_BABY);
    let (eyes, mouth) = if baby { (3, 5) } else { (4, 6) };
    let grain = a.noise(0x57a);
    let c = match a.bone {
        HEAD if a.cube == 1 => {
            if !(a.top() || y < 1 || a.back() && y < eyes || a.side() && y < 2 && grain < 0.52) {
                return None;
            }
            if t == s::FROSTBITE_BABY { eye } else { scuff }
        }
        HEAD if a.front() => {
            let i = a.inset();
            if y == eyes && (1..=if baby { 1 } else { 2 }).contains(&i) {
                eye
            } else if y == mouth && i >= if baby { 1 } else { 2 } {
                shade
            } else if y == eyes - 1 && i > 0 || y == mouth - 1 && i >= 2 || y == mouth && i == 1 {
                scuff
            } else if y == 2 && x == 1 {
                mix(skin, trousers, 0.44)
            } else {
                skin
            }
        }
        HEAD => {
            if a.bottom() || grain < 0.18 {
                scuff
            } else {
                skin
            }
        }
        BODY => {
            let collar = a.front() && a.f.y > 0.80 && (a.f.x - 0.5).abs() < 0.21;
            let tear = a.front() && ((a.f.y < 0.31 && x == if baby { 2 } else { 5 }) || (y == 4 && x == 1));
            if tear || collar {
                skin
            } else if a.bottom() || a.f.y < 0.1 && grain > 0.44 {
                trousers
            } else if a.inset() == 0 || grain < 0.14 {
                mix(cloth, shade, 0.27)
            } else {
                cloth
            }
        }
        LEFT_ARM | RIGHT_ARM => {
            if a.f.y > 0.64 + grain * 0.09 {
                cloth
            } else if a.bottom() || grain < 0.28 {
                scuff
            } else {
                skin
            }
        }
        _ => {
            if a.f.y < 0.16 || a.bottom() {
                [62, 54, 59]
            } else if a.front() && a.f.y < 0.56 && a.f.y > 0.36 && grain > 0.67 {
                scuff
            } else if a.f.y < 0.29 || grain < 0.24 {
                mix(trousers, shade, 0.32)
            } else {
                trousers
            }
        }
    };
    Some(speckle(c, a, if a.bone == HEAD { 0.085 } else { 0.07 }))
}

pub(super) fn paint(t: Tex, img: &mut Image) {
    paint_bones(img, bones(t), |a| match t {
        s::BOGGED_OVERLAY
        | s::STRAY_OVERLAY
        | s::DROWNED_OUTER_LAYER
        | s::DROWNED_OUTER_LAYER_BABY
        | s::FROSTBITE_OUTER_LAYER => coat_texel(t, a),
        t if t <= s::PARCHED => bones_texel(t, a),
        _ => walker_texel(t, a),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::armor::ArmorKind;

    #[test]
    fn outerwear_follows_walk_and_swim_without_overwriting_the_base() {
        for kind in [
            MobKind::Zombie,
            MobKind::Giant,
            MobKind::Husk,
            MobKind::Drowned,
            MobKind::Frostbite,
            MobKind::Skeleton,
            MobKind::WitherSkeleton,
            MobKind::Stray,
            MobKind::Parched,
            MobKind::Bogged,
        ] {
            for baby in [false, true] {
                if baby && !babies::has_model(kind) {
                    continue;
                }
                let mut m = Mob::new(kind, DVec3::new(5., 0., 0.), 0.);
                m.baby = baby;
                m.tick_count = 87;
                m.head_yaw = 0.42;
                m.head_pitch = 0.15;
                m.limb_amp = 0.56;
                m.limb_phase = 1.8;
                m.anim.swim = if kind == MobKind::Drowned { 0.6 } else { 0. };
                let (base, outer) = costume(kind, baby);
                let p = pose(&m, 1., 0.5, baby);
                assert!(p[LEFT_ARM].pivot.x > 0. && p[RIGHT_ARM].pivot.x < 0.);
                assert!(p.iter().take(6).all(|layer| layer.skin == s::Skin::one(base)));
                if let Some(overlay) = outer {
                    for (i, layer) in p.iter().skip(p.len() - 6).enumerate() {
                        assert_eq!(layer.skin, s::Skin::one(overlay));
                        assert!((p[i].pivot - layer.pivot).length() < 1e-5);
                        assert!(p[i].rot.abs_diff_eq(layer.rot, 1e-5));
                    }
                }
                if kind == MobKind::Frostbite && baby {
                    assert!(outer.is_none());
                }
                m.equipment.wear_set(ArmorKind::Iron, false);
                let mut mesh = EntityMesh::default();
                build(&[m], DVec3::ZERO, Vec3::X, 64., 0.5, &mut mesh);
                assert!(mesh.skinned().len() >= 6, "{kind:?}");
                assert!(mesh.iter().any(|v| v.torch[1] == 3), "{kind:?}");
            }
        }
    }

    #[test]
    fn shearing_removes_only_the_six_crossed_cap_planes() {
        let mut m = Mob::new(MobKind::Bogged, DVec3::ZERO, 0.);
        let before = pose(&m, 0., 0., false);
        m.sheared = true;
        let after = pose(&m, 0., 0., false);
        assert_eq!((before.len(), after.len()), (18, 12));
        for (i, x) in after.iter().enumerate() {
            let expected = before[if i < 6 { i } else { i + 6 }];
            assert_eq!(x.pivot, expected.pivot);
            assert_eq!(x.skin, expected.skin);
        }
    }

    #[test]
    fn rib_gaps_and_separate_coats_are_painted_within_their_own_nets() {
        for t in s::SKELETON..=s::FROSTBITE_OUTER_LAYER {
            let [w, h] = s::size(t).map(|x| x as i32);
            for c in bones(t).iter().flat_map(|b| b.boxes) {
                for (_, [u, v], _) in s::texels(c, &c.tex.unwrap()) {
                    assert!((0..w).contains(&u) && (0..h).contains(&v), "{} {u} {v}", s::java_path(t));
                }
            }
        }
        let fraction = super::super::tests::opaque(s::SKELETON, &RIBS, s::Face::North);
        assert!((0.4..0.95).contains(&fraction));
        assert_eq!(s::size(s::BOGGED), [64, 32]);
        assert_eq!(s::size(s::PARCHED), [64, 64]);
        assert_eq!(s::java_path(s::DROWNED_OUTER_LAYER_BABY), "zombie/drowned_outer_layer_baby");
    }
}
