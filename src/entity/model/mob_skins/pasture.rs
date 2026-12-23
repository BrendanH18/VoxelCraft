//! Cattle, sheep and chickens. The attachment points, cuboid extents and
//! texture nets follow the 26.4 model definitions. The paint is original.
//! The same posed parts feed the colour, outline and sun passes.

use std::f32::consts::{FRAC_PI_2, PI};

use super::super::rig::{Bone, ROOT, Rig, bone, jtex, jtexg};
use super::skins::Skin;
use super::*;
use crate::color::DyeColor;

const ZERO: [f32; 3] = [0.0; 3];
const BACK: [f32; 3] = [FRAC_PI_2, 0.0, 0.0];
pub(in crate::entity::model) const HEAD: usize = 0;
const BODY: usize = 1;
const LEGS: [usize; 4] = [2, 3, 4, 5];

// CowModel, WarmCowModel, ColdCowModel. On the cold form the horns
// turn about their own joints, children of the looking head.
const FACE: Cuboid = jtex([-4., -4., -6.], [8., 8., 6.], [0, 0]);
const MUZZLE: Cuboid = jtex([-3., 1., -7.], [6., 3., 1.], [1, 33]);
const COW_BODY: Cuboid = jtex([-6., -10., -7.], [12., 18., 10.], [18, 4]);
const UDDER: Cuboid = jtex([-2., 2., -8.], [4., 6., 1.], [52, 0]);
const LEG: Cuboid = jtex([-2., 0., -2.], [4., 12., 4.], [0, 16]);
const COW: [Bone; 6] = [
    bone(
        &[FACE, MUZZLE, jtex([-5., -5., -5.], [1., 3., 1.], [22, 0]), jtex([4., -5., -5.], [1., 3., 1.], [22, 0])],
        ROOT,
        [0., 4., -8.],
        ZERO,
    ),
    bone(&[COW_BODY, UDDER], ROOT, [0., 5., 2.], BACK),
    bone(&[LEG], ROOT, [-4., 12., 7.], ZERO),
    bone(&[LEG.mirrored()], ROOT, [4., 12., 7.], ZERO),
    bone(&[LEG], ROOT, [-4., 12., -5.], ZERO),
    bone(&[LEG.mirrored()], ROOT, [4., 12., -5.], ZERO),
];
const WARM: [Bone; 6] = {
    let mut bones = COW;
    bones[0].boxes = &[
        FACE,
        MUZZLE,
        jtex([-8., -3., -5.], [4., 2., 2.], [27, 0]),
        jtex([-8., -5., -5.], [2., 2., 2.], [39, 0]),
        jtex([4., -3., -5.], [4., 2., 2.], [27, 0]).mirrored(),
        jtex([6., -5., -5.], [2., 2., 2.], [39, 0]).mirrored(),
    ];
    bones
};
const COLD: [Bone; 8] = [
    bone(&[FACE, jtex([-3., 1., -7.], [6., 3., 1.], [9, 33])], ROOT, [0., 4., -8.], ZERO),
    bone(&[jtexg([-6., -10., -7.], [12., 18., 10.], 0.5, [20, 32]), COW_BODY, UDDER], ROOT, [0., 5., 2.], BACK),
    COW[2],
    COW[3],
    COW[4],
    COW[5],
    bone(&[jtex([-1.5, -4.5, -0.5], [2., 6., 2.], [0, 40])], 0, [-4.5, -2.5, -3.5], BACK),
    bone(&[jtex([-1.5, -3., -0.5], [2., 6., 2.], [0, 32])], 0, [5.5, -2.5, -5.], BACK),
];

const fn calf_leg(uv: [i16; 2]) -> Cuboid {
    jtex([-1.5, 0., -1.5], [3., 6., 3.], uv)
}
static CALF: &[Bone] = &[
    bone(
        &[
            jtex([-3., -4.569, -4.8333], [6., 6., 5.], [0, 18]),
            jtex([3., -5.569, -3.8333], [1., 2., 1.], [8, 29]),
            jtex([-4., -5.569, -3.8333], [1., 2., 1.], [4, 29]).mirrored(),
            jtex([-2., -1.569, -5.8333], [4., 3., 1.], [12, 29]),
        ],
        ROOT,
        [0., 13.569, -5.1667],
        ZERO,
    ),
    bone(&[jtex([-7., -7., -1.], [8., 6., 12.], [0, 0])], ROOT, [3., 19., -5.], ZERO),
    bone(&[calf_leg([22, 27])], ROOT, [-2.5, 18., 3.5], ZERO),
    bone(&[calf_leg([34, 27])], ROOT, [2.5, 18., 3.5], ZERO),
    bone(&[calf_leg([22, 18])], ROOT, [-2.5, 18., -3.5], ZERO),
    bone(&[calf_leg([34, 18])], ROOT, [2.5, 18., -3.5], ZERO),
];

fn cattle(t: Tex) -> &'static [Bone] {
    match t {
        t if (skins::CALF..skins::FUNGAL).contains(&t) || t >= skins::FUNGAL_CALF => CALF,
        t if t == skins::COW + 1 => &WARM,
        t if t == skins::COW + 2 => &COLD,
        _ => &COW,
    }
}

pub(in crate::entity::model) fn cow(m: &Mob, baby: bool) -> Parts {
    let t = if m.kind == MobKind::Mooshroom {
        let brown = m.mooshroom.as_ref().is_some_and(|s| s.brown);
        (if baby { skins::FUNGAL_CALF } else { skins::FUNGAL }) + Tex::from(brown)
    } else {
        (if baby { skins::CALF } else { skins::COW }) + farm::variant_index(m)
    };
    let mut r = Rig::new(cattle(t));
    r.look(HEAD, m);
    r.quadruped_walk(m, LEGS, motion::LEG_SWING);
    let mut p = r.parts();
    p.skin_all(Skin::one(t));
    p
}

// SheepModel, SheepFurModel and BabySheepModel. The wool on a lamb and
// the shorn adult's undercoat use exactly the underlying net and pose.
static SHEEP: &[Bone] = &[
    bone(&[jtex([-3., -4., -6.], [6., 6., 8.], [0, 0])], ROOT, [0., 6., -8.], ZERO),
    bone(&[jtex([-4., -10., -7.], [8., 16., 6.], [28, 8])], ROOT, [0., 5., 2.], BACK),
    bone(&[LEG], ROOT, [-3., 12., 7.], ZERO),
    bone(&[LEG.mirrored()], ROOT, [3., 12., 7.], ZERO),
    bone(&[LEG], ROOT, [-3., 12., -5.], ZERO),
    bone(&[LEG.mirrored()], ROOT, [3., 12., -5.], ZERO),
];
const CUFF: Cuboid = jtexg([-2., 0., -2.], [4., 6., 4.], 0.5, [0, 16]);
static FLEECE: &[Bone] = &[
    bone(&[jtexg([-3., -4., -4.], [6., 6., 6.], 0.6, [0, 0])], ROOT, [0., 6., -8.], ZERO),
    bone(&[jtexg([-4., -10., -7.], [8., 16., 6.], 1.75, [28, 8])], ROOT, [0., 5., 2.], BACK),
    bone(&[CUFF], ROOT, [-3., 12., 7.], ZERO),
    bone(&[CUFF], ROOT, [3., 12., 7.], ZERO),
    bone(&[CUFF], ROOT, [-3., 12., -5.], ZERO),
    bone(&[CUFF], ROOT, [3., 12., -5.], ZERO),
];
const fn lamb_leg(uv: [i16; 2]) -> Cuboid {
    jtex([-1., 0., -1.], [2., 5., 2.], uv)
}
static LAMB: &[Bone] = &[
    bone(&[jtex([-2.5, -4.5, -3.5], [5., 5., 5.], [0, 0])], ROOT, [0., 15.5, -2.5], ZERO),
    bone(&[jtex([-3., -2., -4.5], [6., 4., 9.], [0, 10])], ROOT, [0., 17., 0.5], ZERO),
    bone(&[lamb_leg([0, 23])], ROOT, [-2., 19., 3.], ZERO),
    bone(&[lamb_leg([24, 12])], ROOT, [2., 19., 3.], ZERO),
    bone(&[lamb_leg([8, 23])], ROOT, [-2., 19., -2.], ZERO),
    bone(&[lamb_leg([24, 5])], ROOT, [2., 19., -2.], ZERO),
];

fn sheep_rig(m: &Mob, alpha: f32, baby: bool, bones: &'static [Bone]) -> Parts {
    let mut r = Rig::new(bones);
    r.quadruped_walk(m, LEGS, motion::LEG_SWING);
    r.look(HEAD, m);
    // EatBlockGoal runs for forty ticks. Interpolate the four-tick lead
    // in and recovery; the chewing nod belongs only to the middle.
    let ticks = m.animal.as_ref().map_or(0., |s| (s.grazing * 20.).round());
    if ticks > 0. {
        let elapsed = ticks - alpha;
        let drop = if ticks == 4. { 1. } else { (elapsed.min(40. - elapsed) * 0.25).clamp(0., 1.) };
        r.at[HEAD][1] += (if baby { 4.5 } else { 9. }) * drop;
        let chew = if ticks > 4. && ticks <= 36. { 0.21991149 * ((elapsed - 4.) * 28.7 / 32.).sin() } else { 0. };
        r.x_rot(HEAD, PI / 5. + chew);
    }
    r.parts()
}

pub(in crate::entity::model) fn wool_color(m: &Mob, alpha: f32) -> Rgb {
    if m.name.as_str() != Some("jeb_") {
        return m.wool_color.sheep_rgb();
    }
    let i = (m.tick_count / 25).wrapping_add(m.uid) as usize % 16;
    mix(
        DyeColor::ALL[i].sheep_rgb(),
        DyeColor::ALL[(i + 1) % 16].sheep_rgb(),
        ((m.tick_count % 25) as f32 + alpha) / 25.,
    )
}

pub(in crate::entity::model) fn sheep(m: &Mob, alpha: f32, baby: bool) -> Parts {
    let mut base = sheep_rig(m, alpha, baby, if baby { LAMB } else { SHEEP });
    let mut out = Parts::new();
    if !baby && !m.sheared {
        out = sheep_rig(m, alpha, false, FLEECE);
        out.skin_all(Skin::one(skins::WOOL));
    }
    // The dyeable undercoat shares the base net. Resolve the two layers
    // in one instance so the result is independent of depth ties.
    let overlay = if baby {
        (!m.sheared).then_some(skins::LAMB_WOOL)
    } else {
        (m.wool_color != DyeColor::White || m.name.as_str() == Some("jeb_")).then_some(skins::UNDERCOAT)
    };
    base.skin_all(Skin::layers(&[Some(if baby { skins::LAMB } else { skins::SHEEP }), overlay]));
    for &part in base.iter() {
        out.push(part);
    }
    out
}

// The chick's face is part of its body. The adult's beak and wattle
// inherit the head's yaw and pitch. Wings and legs keep separate pivots.
const HEAD_BOX: Cuboid = jtex([-2., -6., -2.], [4., 6., 3.], [0, 0]);
const BREAST: Cuboid = jtex([-3., -4., -3.], [6., 8., 6.], [0, 9]);
const SHANK: Cuboid = jtex([-1., 0., -3.], [3., 5., 3.], [26, 0]);
const CHICKEN: [Bone; 8] = [
    bone(&[HEAD_BOX], ROOT, [0., 15., -4.], ZERO),
    bone(&[BREAST], ROOT, [0., 16., 0.], BACK),
    bone(&[SHANK], ROOT, [-2., 19., 1.], ZERO),
    bone(&[SHANK], ROOT, [1., 19., 1.], ZERO),
    bone(&[jtex([0., 0., -3.], [1., 4., 6.], [24, 13])], ROOT, [-4., 13., 0.], ZERO),
    bone(&[jtex([-1., 0., -3.], [1., 4., 6.], [24, 13])], ROOT, [4., 13., 0.], ZERO),
    bone(&[jtex([-2., -4., -4.], [4., 2., 2.], [14, 0])], 0, ZERO, ZERO),
    bone(&[jtex([-1., -2., -3.], [2., 2., 2.], [14, 4])], 0, ZERO, ZERO),
];
const CRESTED: [Bone; 8] = {
    let mut bones = CHICKEN;
    bones[0].boxes = &[HEAD_BOX, jtex([-3., -7., -2.015], [6., 3., 4.], [44, 0])];
    bones[1].boxes = &[BREAST, jtex([0., 3., -1.], [0., 3., 5.], [38, 9])];
    bones
};
static CHICK: &[Bone] = &[
    bone(
        &[jtex([-2., -2.25, -0.75], [4., 4., 4.], [0, 0]), jtex([-1., -0.25, -1.75], [2., 1., 1.], [10, 8])],
        ROOT,
        [0., 20.25, -1.25],
        ZERO,
    ),
    bone(
        &[jtex([-0.5, 0., 0.], [1., 2., 0.], [0, 2]), jtex([-0.5, 2., -1.], [1., 0., 1.], [0, 0])],
        ROOT,
        [-1., 22., 0.5],
        ZERO,
    ),
    bone(
        &[jtex([-0.5, 0., 0.], [1., 2., 0.], [2, 2]), jtex([-0.5, 2., -1.], [1., 0., 1.], [0, 1])],
        ROOT,
        [1., 22., 0.5],
        ZERO,
    ),
    bone(&[jtex([0., 0., -1.], [1., 0., 2.], [6, 8])], ROOT, [2., 20., 0.], ZERO),
    bone(&[jtex([-1., 0., -1.], [1., 0., 2.], [4, 8])], ROOT, [-2., 20., 0.], ZERO),
];

fn hen(variant: Tex) -> &'static [Bone] {
    if variant == 2 { &CRESTED } else { &CHICKEN }
}

pub(in crate::entity::model) fn chicken(m: &Mob, alpha: f32, baby: bool) -> Parts {
    let v = farm::variant_index(m);
    let mut r = Rig::new(if baby { CHICK } else { hen(v) });
    if !baby {
        r.look(HEAD, m);
    }
    let leg = if baby { 1 } else { 2 };
    let swing = walk_cos(m) * motion::LEG_SWING;
    r.x_rot(leg, swing);
    r.x_rot(leg + 1, -swing);
    let flap = flap_angle(m, alpha);
    r.z_rot(leg + 2, flap);
    r.z_rot(leg + 3, -flap);
    let mut p = r.parts();
    p.skin_all(Skin::one((if baby { skins::CHICK } else { skins::CHICKEN }) + v));
    p
}

// ------------------------------------------------------------- paint

const EYE: Rgb = [36, 27, 32];
const MILK: Rgb = [248, 241, 224];
const HOOF: Rgb = [57, 44, 43];

struct Hide {
    hair: Rgb,
    shadow: Rgb,
    patch: Rgb,
    nose: Rgb,
}

const HIDES: [Hide; 5] = [
    Hide { hair: [91, 58, 42], shadow: [55, 37, 34], patch: [244, 234, 211], nose: [211, 145, 134] },
    Hide { hair: [177, 89, 49], shadow: [109, 57, 37], patch: [245, 189, 118], nose: [217, 159, 121] },
    Hide { hair: [177, 118, 69], shadow: [96, 59, 43], patch: [244, 218, 165], nose: [108, 73, 64] },
    Hide { hair: [190, 53, 43], shadow: [124, 34, 42], patch: [255, 229, 190], nose: [207, 150, 123] },
    Hide { hair: [124, 77, 54], shadow: [72, 46, 38], patch: [249, 205, 162], nose: [189, 137, 113] },
];

fn cow_texel(a: &At, v: usize, baby: bool) -> Option<Rgba> {
    let h = &HIDES[v];
    let cold = v == 2;
    let (row, col) = (a.row(), a.col());
    let muzzle = if baby { 3 } else { 1 };
    let hair = if baby { mix(h.hair, h.patch, 0.13) } else { h.hair };
    let color = match (a.bone, a.cube) {
        (HEAD, 0) => {
            let eyes = if baby { 2 } else { 3 };
            let margin = a.inset();
            if a.front() && row == eyes && margin < 2 {
                if margin == 0 { MILK } else { EYE }
            } else if a.side() && row == eyes && a.depth() == 0 {
                mix(h.shadow, EYE, 0.65)
            } else if cold && !baby && a.front() && row < eyes {
                // A tousled fringe, darker at each tip.
                if row == eyes - 1 && col % 3 != 0 { h.shadow } else { mix(hair, h.patch, a.noise(19) * 0.28) }
            } else if (a.front() && margin >= if baby { 2 } else { 3 } && row < eyes + 2)
                || (a.top() && margin >= 2 && a.depth() <= 1)
            {
                h.patch
            } else if a.bottom() || row > eyes + 1 || (row == eyes - 1 && margin == 1) {
                h.shadow
            } else {
                hair
            }
        }
        (HEAD, n) if n == muzzle => {
            if a.front() && row == 1 && a.inset() == i32::from(!baby) {
                mix(EYE, h.nose, 0.24)
            } else if a.bottom() || (a.front() && row == 2 && a.inset() >= 1) {
                mix(h.nose, h.shadow, 0.46)
            } else if a.top() {
                mix(h.nose, MILK, 0.27)
            } else {
                h.nose
            }
        }
        (HEAD, _) | (6.., _) => {
            let tip = if cold && !baby { a.front() || a.depth() < 2 } else { a.top() || row == 0 };
            if tip { [255, 237, 188] } else { [181, 145, 104] }
        }
        (BODY, n) if !baby && n == 1 + usize::from(cold) => [228, 164, 143],
        (BODY, 0) if cold && !baby => {
            // Leave the rough lower fringe open onto the darker short coat.
            let tuft = hash((a.p.x * 0.75).floor() as i32, (a.p.z * 0.75).floor() as i32, 0x7a1);
            if a.bottom() || row >= 7 + (tuft * 3.) as i32 {
                return None;
            }
            mix(hair, h.shadow, 0.09 * row.max(0) as f32 + tuft * 0.25)
        }
        (BODY, _) => {
            // A blaze winds around the forequarter, breaking into islands
            // across the back and the far flank. Model coordinates keep it
            // continuous at the edges of the net.
            let p = a.f * 2. - Vec3::ONE;
            let island = |x: f32, y: f32, z: f32, rx: f32, ry: f32, rz: f32| {
                ((p.x - x) / rx).powi(2) + ((p.y - y) / ry).powi(2) + ((p.z - z) / rz).powi(2)
            };
            let mark = island(-0.88, 0.5, 0.43, 0.84, 0.81, 0.34)
                .min(island(1., 0.32, -0.39, 0.89, 1.03, 0.38))
                .min(island(-0.28, 1., -0.32, 0.55, 0.45, 0.31))
                .min(island(0.86, -0.46, 0.84, 0.72, 0.74, 0.39))
                .min(island(-1., -0.44, -0.58, 0.45, 0.48, 0.26));
            if mark < (if v == 1 { 0.54 } else { 0.99 }) + (a.noise(0x616) - 0.5) * 0.48
                || p.y < -0.75 && p.z.abs() < 0.49
            {
                h.patch
            } else if a.back() && a.inset() >= (a.size.x as i32 / 2) - 1 && a.f.y > 0.22 {
                h.shadow
            } else if a.bottom() || cold && !baby {
                mix(hair, h.shadow, 0.67)
            } else {
                hair
            }
        }
        _ => {
            if a.bottom() || a.p.y < if baby { 1. } else { 2. } {
                HOOF
            } else if a.f.y < 0.48 + 0.16 * (a.noise(71) - 0.5) {
                h.patch
            } else if a.f.y > 0.84 {
                h.shadow
            } else {
                hair
            }
        }
    };
    Some(fur(color, a, if cold { 0.22 } else { 0.13 }))
}

fn fleece(a: &At, t: Tex) -> Option<Rgba> {
    let baby = t == skins::LAMB_WOOL;
    let under = t == skins::UNDERCOAT;
    let curl = hash(a.texel[0] / 2, (a.texel[1] + (a.texel[0] / 2) % 2) / 2, 0x4bc);
    let fringe = a.noise(31);
    let keep = match a.bone {
        HEAD if baby || under => {
            a.top()
                || (a.front() && a.row() < 1 + i32::from(fringe > 0.67))
                || (a.side() && (a.row() < 1 || a.depth() >= 3))
                || a.back()
        }
        HEAD => !a.bottom() && (!a.front() || a.row() < 2 || a.inset() == 0),
        BODY if under => a.top() || !a.bottom() && (a.f.y > 0.74 || curl > 0.74) && fringe > 0.24,
        BODY => true,
        _ if under => a.f.y > 0.74 && fringe > 0.36,
        _ if baby => a.f.y > 0.51,
        _ => !a.bottom() && (a.row() < 5 || fringe < 0.68),
    };
    if !keep {
        return None;
    }
    let edge = ((a.texel[1] + a.texel[0] / 2).rem_euclid(2) == 1 && curl < 0.51) as u8 as f32;
    Some(shade([255, 254, 250], (0.84 + curl * 0.15 - 0.075 * edge + 0.065 * (fringe - 0.5)).min(1.)))
}

fn sheep_texel(a: &At, baby: bool) -> Rgba {
    let face = [212, 173, 144];
    let cream = [244, 225, 201];
    let (row, inset) = (a.row(), a.inset());
    let c = match a.bone {
        HEAD if a.front() => {
            if row == 2 && inset == 0 {
                EYE
            } else if row == 2 && inset == 1 {
                MILK
            } else if row == 3 && inset == 0 {
                [214, 141, 122]
            } else if row == 3 && inset >= 2 {
                [164, 91, 83]
            } else if row == 4 && inset >= 2 {
                [105, 64, 61]
            } else if row == 0 || row >= 3 && inset >= 1 {
                cream
            } else {
                face
            }
        }
        HEAD if a.side() && a.depth() < 3 => face,
        HEAD => cream,
        BODY => mix(cream, face, a.noise(87) * 0.48),
        _ if a.bottom() || a.p.y < if baby { 1. } else { 2. } => HOOF,
        _ if a.f.y < 0.47 => face,
        _ => cream,
    };
    speckle(c, a, 0.047)
}

fn bird_texel(a: &At, v: usize, baby: bool) -> Option<Rgba> {
    let plumage = if baby {
        [[255, 216, 97], [244, 165, 65], [240, 226, 185]][v]
    } else {
        [[246, 242, 223], [187, 85, 41], [68, 78, 85]][v]
    };
    let tips = if baby {
        [[231, 161, 48], [168, 87, 37], [143, 114, 82]][v]
    } else {
        [[188, 183, 170], [98, 47, 37], [201, 211, 210]][v]
    };
    let amber = [253, 177, 46];
    let ochre = [211, 116, 34];
    let row = a.row();
    let c = match (a.bone, a.cube) {
        (HEAD, 0) => {
            if row == 1 && (a.front() && a.inset() == 0 || a.side() && a.depth() == 0) {
                EYE
            } else if !baby && a.side() && a.depth() == 0 && row == 3 {
                [209, 61, 45]
            } else if a.bottom() || row >= 4 {
                mix(plumage, tips, 0.32)
            } else {
                plumage
            }
        }
        (HEAD, 1) if baby => amber,
        (HEAD, 1) => {
            if !a.top() && (row == 2 || row == 1 && a.inset() > 0 && a.front()) {
                return None;
            }
            if a.noise(0xb3) > 0.74 { tips } else { [104, 115, 121] }
        }
        (1 | 2, _) if baby => ochre,
        (3 | 4, _) if baby => mix(plumage, tips, 0.37),
        (BODY, 0) => {
            if a.bottom() || a.back() || row >= 4 && a.noise(32) > 0.48 {
                mix(plumage, tips, 0.44)
            } else {
                plumage
            }
        }
        (BODY, 1) => {
            if row >= 3 && a.depth() >= 1 || row < 1 && a.depth() == 0 {
                return None;
            }
            if a.depth() >= 1 { tips } else { plumage }
        }
        (2 | 3, _) => {
            // Narrow shank and three toes on the stock, cut-out foot net.
            if a.top() || a.bottom() {
                if a.depth() == 0 && a.col() == 1 || a.depth() == 2 && a.col() != 1 {
                    return None;
                }
            } else if a.side() {
                if row < 4 && a.depth() != 2 {
                    return None;
                }
            } else if a.inset() != 1 && (row < 4 || a.back()) || row == 4 && a.front() && a.inset() == 1 {
                return None;
            }
            if row < 3 { ochre } else { amber }
        }
        (4 | 5, _) => {
            if row >= 3 && a.depth() == 0 {
                return None;
            }
            if a.back() || a.bottom() || row >= 2 + a.depth().rem_euclid(2) {
                tips
            } else if row > 0 {
                mix(plumage, tips, 0.23)
            } else {
                plumage
            }
        }
        (6, _) => {
            if row == 1 || a.bottom() {
                ochre
            } else {
                amber
            }
        }
        (7, _) => {
            if row == 1 || a.bottom() {
                [161, 32, 36]
            } else {
                [226, 52, 46]
            }
        }
        _ => plumage,
    };
    Some(speckle(c, a, 0.055))
}

pub(super) fn paint(t: Tex, img: &mut Image) {
    match t {
        t if t < skins::CHICKEN => {
            let (v, baby) = match t {
                t if t < skins::CALF => (t - skins::COW, false),
                t if t < skins::FUNGAL => (t - skins::CALF, true),
                t if t < skins::FUNGAL_CALF => (3 + t - skins::FUNGAL, false),
                _ => (3 + t - skins::FUNGAL_CALF, true),
            };
            paint_bones(img, cattle(t), |a| cow_texel(a, usize::from(v), baby));
        }
        t if t < skins::CHICK => {
            let v = t - skins::CHICKEN;
            paint_bones(img, hen(v), |a| bird_texel(a, usize::from(v), false));
        }
        t if t < skins::SHEEP => paint_bones(img, CHICK, |a| bird_texel(a, usize::from(t - skins::CHICK), true)),
        skins::SHEEP | skins::LAMB => {
            paint_bones(img, if t == skins::SHEEP { SHEEP } else { LAMB }, |a| Some(sheep_texel(a, t == skins::LAMB)))
        }
        skins::UNDERCOAT | skins::WOOL | skins::LAMB_WOOL => {
            let bones = match t {
                skins::WOOL => FLEECE,
                skins::UNDERCOAT => SHEEP,
                _ => LAMB,
            };
            paint_bones(img, bones, |a| fleece(a, t));
        }
        _ => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::farm_variant::FarmVariant;
    use crate::inventory::StackName;

    fn bounds(part: &Part) -> (Vec3, Vec3) {
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = -lo;
        for c in part.boxes {
            for corner in 0..8 {
                let v =
                    Vec3::from_array(std::array::from_fn(|i| if corner & (1 << i) == 0 { c.min[i] } else { c.max[i] }));
                let p = part.pivot + part.rot * (part.stretch * v);
                lo = lo.min(p);
                hi = hi.max(p);
            }
        }
        (lo, hi)
    }

    #[test]
    fn climate_silhouettes_and_baby_nets() {
        for variant in FarmVariant::ALL {
            let mut m = Mob::new(MobKind::Cow, DVec3::ZERO, 0.);
            m.set_farm_variant(variant);
            let v = farm::variant_index(&m);
            let p = cow(&m, false);
            let cold = variant == FarmVariant::Cold;
            assert_eq!(p.len(), if cold { 8 } else { 6 });
            assert_eq!(p[0].skin, Skin::one(skins::COW + v));
            assert_eq!(
                bounds(&p[0]).1.x,
                match variant {
                    FarmVariant::Warm => 8.,
                    FarmVariant::Temperate => 5.,
                    FarmVariant::Cold => 4.,
                }
            );
            let half_width = if cold { 6.5 } else { 6. };
            assert!((bounds(&p[BODY]).1.x - half_width).abs() < 1e-4);
            if !cold {
                // Head pivot 4, horn tip -5 and ground at y = 24.
                assert!((bounds(&p[HEAD]).1.y - 25.).abs() < 1e-4);
            }
            if cold {
                assert!((bounds(&p[6]).1.z - 16.).abs() < 0.001);
                m.head_yaw = 0.7;
                let turned = cow(&m, false);
                let offset = |p: &Parts| p[HEAD].rot.inverse() * (p[6].pivot - p[HEAD].pivot);
                assert!((offset(&p) - offset(&turned)).length() < 0.0001);
            }
            let calf = cow(&m, true);
            assert!(calf.iter().all(|p| p.skin == Skin::one(skins::CALF + v)));
            assert_eq!(bounds(&calf[2]).0.y, 0.);
            let mut hen = Mob::new(MobKind::Chicken, DVec3::ZERO, 0.);
            hen.set_farm_variant(variant);
            let adult = chicken(&hen, 0., false);
            let count = if cold { 2 } else { 1 };
            assert_eq!((adult[HEAD].boxes.len(), adult[BODY].boxes.len()), (count, count));
            assert_eq!(adult[0].skin, Skin::one(skins::CHICKEN + v));
            let chick = chicken(&hen, 0., true);
            assert_eq!(chick[0].skin, Skin::one(skins::CHICK + v));
            assert_eq!(bounds(&chick[1]).0.y, 0.);
        }
        assert_eq!(skins::java_path(skins::FUNGAL_CALF + 1), "cow/mooshroom_brown_baby");
        assert_eq!(skins::java_path(skins::CHICKEN + 2), "chicken/chicken_cold");
        assert_eq!(skins::java_path(skins::LAMB_WOOL), "sheep/sheep_wool_baby");
    }

    #[test]
    fn dyed_layers_stay_registered_during_grazing_shearing_and_walk() {
        let mut m = Mob::new(MobKind::Sheep, DVec3::ZERO, 0.);
        m.limb_amp = 0.7;
        m.limb_phase = 1.1;
        m.animal.as_mut().unwrap().grazing = 1.;
        for dye in DyeColor::ALL {
            m.wool_color = dye;
            assert_eq!(wool_color(&m, 0.5), dye.sheep_rgb());
            for baby in [false, true] {
                for shorn in [false, true] {
                    m.sheared = shorn;
                    let p = sheep(&m, 0.5, baby);
                    assert_eq!(p[0].pivot.y, if baby { 4.0 } else { 9.0 });
                    let has = |t| p.iter().any(|part| part.skin.textures().any(|layer| layer == t));
                    assert_eq!(p.len(), if !baby && !shorn { 12 } else { 6 });
                    assert_eq!(has(skins::WOOL), !baby && !shorn);
                    assert_eq!(has(skins::LAMB_WOOL), baby && !shorn);
                    assert_eq!(has(skins::UNDERCOAT), !baby && dye != DyeColor::White);
                    for (i, part) in p.iter().enumerate().skip(6) {
                        assert_eq!(part.pivot, p[i % 6].pivot);
                        assert_eq!(part.rot, p[i % 6].rot);
                    }
                }
            }
        }
        m.name = StackName::new("jeb_").unwrap();
        m.uid = 15;
        m.tick_count = 24;
        let next = wool_color(&m, 1.);
        m.tick_count = 25;
        assert_eq!(wool_color(&m, 0.), next);
        assert_eq!(next, DyeColor::White.sheep_rgb());
    }

    #[test]
    fn a_full_stride_and_flap_interpolate_without_advancing_the_mob() {
        let mut m = Mob::new(MobKind::Chicken, DVec3::ZERO, 0.);
        m.anim.flap_speed = 1.;
        m.anim.o_flap_speed = 0.;
        m.head_yaw = 0.5;
        m.head_pitch = 0.35;
        for baby in [false, true] {
            let leg = if baby { 1 } else { 2 };
            for i in 0..=8 {
                m.limb_phase = (i as f32 / 8.) * (2. * PI) / 0.6662;
                m.limb_amp = 0.75;
                let p = chicken(&m, 0.5, baby);
                let foot = |i: usize| p[i].rot * Vec3::NEG_Y;
                assert!((foot(leg).z + foot(leg + 1).z).abs() < 1e-5);
                assert!((foot(leg).z + (walk_cos(&m) * motion::LEG_SWING).sin()).abs() < 1e-5);
                assert!((foot(leg + 2).x + foot(leg + 3).x).abs() < 1e-5);
                assert!((foot(leg + 2).x.abs() - 0.5_f32.sin()).abs() < 1e-5);
                if baby {
                    assert_eq!(p[HEAD].rot, Quat::IDENTITY);
                } else {
                    assert_eq!(p[HEAD].rot, p[6].rot);
                    assert_eq!(p[HEAD].rot, p[7].rot);
                }
            }
        }
    }

    #[test]
    fn horns_muzzles_cuffs_and_the_thin_chick_faces_have_valid_nets() {
        for t in skins::COW..=skins::LAMB_WOOL {
            let bones = match t {
                t if t < skins::CHICKEN => cattle(t),
                t if t < skins::CHICK => hen(t - skins::CHICKEN),
                t if t < skins::SHEEP => CHICK,
                skins::SHEEP | skins::UNDERCOAT => SHEEP,
                skins::WOOL => FLEECE,
                _ => LAMB,
            };
            let [x, y] = skins::ORIGINS[usize::from(t)].map(i32::from);
            let [w, h] = skins::size(t).map(|v| v as i32);
            for c in bones.iter().flat_map(|b| b.boxes) {
                let mut count = 0;
                for (_, [u, v], _) in skins::texels(c, &c.tex.unwrap()) {
                    assert!((0..w).contains(&u) && (0..h).contains(&v), "{} {u} {v}", skins::java_path(t));
                    count += usize::from(skins::atlas_texel(x + u, y + v)[3] > 25);
                }
                assert!(count > 0, "{} at {:?}", skins::java_path(t), c.tex.unwrap().uv);
            }
        }
    }
}
