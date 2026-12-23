//! Original procedural wildlife geometry; no reference models or textures.
use super::*;
const CAP: Rgb = [181, 43, 36];
const MUSHROOM: &[Cuboid] = &[
    cube([-0.7, 0.0, -0.7], [0.7, 3.5, 0.7], [224, 213, 182], 24),
    cube([-3.0, 3.0, -3.0], [3.0, 4.5, 3.0], CAP, 45),
    cube([-2.0, 4.5, -2.0], [2.0, 5.5, 2.0], CAP, 40),
    cube([-2.5, 4.5, 0.0], [-1.4, 4.6, 1.4], [243, 224, 194], 12),
    cube([0.7, 5.5, -1.3], [1.6, 5.6, -0.3], [243, 224, 194], 12),
];
pub(super) fn mooshroom(m: &Mob) -> Parts {
    let mut p = mob_skins::pasture::cow(m, false);
    if !m.baby && m.age >= 0 {
        p.push(part(MUSHROOM, [-2.8, 22.0, -5.0], Quat::from_rotation_y(0.4)));
        p.push(part(MUSHROOM, [2.5, 22.0, 2.8], Quat::from_rotation_y(-0.6)));
        let head = p[0];
        let cap = head.pivot + head.rot * Vec3::new(0.0, 4.0, 2.0);
        p.push(part(MUSHROOM, cap.to_array(), head.rot));
    }
    p
}
pub(super) fn colour(m: &Mob, c: &mut Cuboid) {
    if c.color == WOLF_PLATE
        && let Some(color) = m.wolf_armor.as_ref().and_then(|s| s.armor).and_then(crate::entity::wolf_armor::color)
    {
        c.color = color;
    }

    if m.panda.as_ref().is_some_and(|s| s.variant() == crate::entity::panda::Gene::Brown) && c.color == [35, 33, 32] {
        c.color = [111, 75, 45];
    }
    if m.kind == MobKind::Cat {
        let variant = m.animal.as_ref().map_or(0, |a| a.variant) as usize % 11;
        // Original palette over the established cuboids; old all-black stays zero.
        if variant > 0 && matches!(c.color, [30, 29, 31] | [27, 27, 29] | [24, 24, 26]) {
            let palette: [[u8; 3]; 11] = [
                [27, 27, 29],
                [150, 120, 83],
                [27, 27, 29],
                [201, 116, 48],
                [190, 172, 145],
                [112, 125, 139],
                [219, 198, 159],
                [222, 203, 170],
                [202, 185, 159],
                [231, 230, 221],
                [154, 154, 148],
            ];
            let mut color = palette[variant];
            if matches!(variant, 2 | 6 | 10) && c.color == [30, 29, 31] {
                color = [223, 218, 204];
            }
            if matches!(variant, 4 | 8) && c.color != [30, 29, 31] {
                color = [85, 69, 59];
            }
            let shade = i16::from(c.color[0]) - 27;
            c.color = color.map(|v| (i16::from(v) + shade).clamp(0, 255) as u8);
        }
    }
    if m.kind != MobKind::Mooshroom {
        return;
    }
    let brown = m.mooshroom.as_ref().is_some_and(|s| s.brown);
    if c.color == CAP {
        c.color = if brown { [133, 102, 73] } else { [178, 43, 36] };
    }
}

const BEAR_FUR: Rgb = [227, 225, 208];
const BEAR_BODY: &[Cuboid] = &[cube([-7.0, -1.0, -4.0], [7.0, 11.0, 18.0], BEAR_FUR, 20)];
const BEAR_HEAD: &[Cuboid] = &[
    cube([-5.5, -3.0, -1.0], [5.5, 4.4, 10.0], BEAR_FUR, 18),
    cube([-5.2, 4.4, 1.0], [-2.6, 6.4, 4.0], BEAR_FUR, 18),
    cube([2.6, 4.4, 1.0], [5.2, 6.4, 4.0], BEAR_FUR, 18),
    cube([-3.7, -3.0, 8.0], [3.7, 0.5, 14.0], [189, 186, 168], 16),
    cube([-2.1, -0.5, 13.7], [2.1, 1.0, 14.1], [43, 44, 39], 0),
    cube([-4.8, 1.4, 9.8], [-3.2, 2.6, 10.1], [31, 33, 28], 0),
    cube([3.2, 1.4, 9.8], [4.8, 2.6, 10.1], [31, 33, 28], 0),
    // v0.18 Track 6: eye glints, inner ears and a mouth under the nose.
    cube([-4.4, 2.0, 10.1], [-4.0, 2.4, 10.15], [222, 222, 212], 0),
    cube([4.0, 2.0, 10.1], [4.4, 2.4, 10.15], [222, 222, 212], 0),
    cube([-4.6, 4.8, 4.0], [-3.2, 6.0, 4.05], [170, 160, 140], 0),
    cube([3.2, 4.8, 4.0], [4.6, 6.0, 4.05], [170, 160, 140], 0),
    cube([-2.0, -2.2, 14.0], [2.0, -1.9, 14.05], [96, 92, 80], 0),
    cube([-0.3, -1.9, 14.0], [0.3, -0.5, 14.05], [96, 92, 80], 0),
];
const BEAR_LEG: &[Cuboid] = &[
    cube([-2.3, -8.0, -2.3], [2.3, 0.0, 2.3], BEAR_FUR, 18),
    cube([-2.2, -8.0, 1.9], [2.2, -7.2, 2.4], [87, 81, 66], 12),
];
pub(super) fn polar_bear(m: &Mob) -> Parts {
    let stand = m.polar_bear.as_ref().map_or(0.0, |s| s.animation / 6.0);
    let rot = Quat::from_rotation_x(-1.2 * stand);
    let hip = Vec3::new(0.0, 9.0, -8.0);
    let at = |v: [f32; 3]| (hip + rot * (Vec3::from_array(v) - hip)).to_array();
    // `PolarBearModel` walks as a `QuadrupedModel`, standing or not (v1.0
    // gap Track 7c: the right hind leg, on -X, on the walk's cosine).
    let swing = walk_cos(m) * motion::LEG_SWING;
    parts![
        part(BEAR_BODY, hip.to_array(), rot),
        part(
            BEAR_HEAD,
            at([0.0, 16.0, 11.0]),
            rot * Quat::from_rotation_y(-m.head_yaw) * Quat::from_rotation_x(-m.head_pitch)
        ),
        part(BEAR_LEG, [-5.0, 8.0, -8.0], Quat::from_rotation_x(swing)),
        part(BEAR_LEG, [5.0, 8.0, -8.0], Quat::from_rotation_x(-swing)),
        part(BEAR_LEG, at([-5.0, 8.0, 8.0]), rot * Quat::from_rotation_x(-swing)),
        part(BEAR_LEG, at([5.0, 8.0, 8.0]), rot * Quat::from_rotation_x(swing))
    ]
}

const PANDA_BODY: &[Cuboid] = &[
    cube([-7.0, 0.0, -9.0], [7.0, 13.0, 8.0], [235, 232, 219], 14),
    cube([-7.2, 0.0, 1.5], [7.2, 13.0, 7.0], [35, 33, 32], 15),
    cube([-1.5, 3.0, -10.5], [1.5, 6.0, -9.0], [235, 232, 219], 12),
];
const PANDA_HEAD: &[Cuboid] = &[
    cube([-6.0, -3.0, -2.0], [6.0, 6.0, 7.0], [235, 232, 219], 12),
    cube([-6.0, 5.0, -0.5], [-3.0, 8.0, 2.5], [35, 33, 32], 12),
    cube([3.0, 5.0, -0.5], [6.0, 8.0, 2.5], [35, 33, 32], 12),
    cube([-5.2, 0.0, 7.0], [-1.7, 3.8, 7.3], [35, 33, 32], 4),
    cube([1.7, 0.0, 7.0], [5.2, 3.8, 7.3], [35, 33, 32], 4),
    cube([-3.2, 1.5, 7.3], [-2.1, 2.5, 7.5], [219, 216, 198], 0),
    cube([2.1, 1.5, 7.3], [3.2, 2.5, 7.5], [219, 216, 198], 0),
    cube([-2.8, -2.8, 6.5], [2.8, -0.3, 9.0], [211, 207, 189], 12),
    cube([-1.5, -1.0, 8.8], [1.5, 0.2, 9.2], [35, 33, 32], 0),
];
const PANDA_LEG: &[Cuboid] = &[cube([-2.7, -7.0, -2.7], [2.7, 0.0, 2.7], [35, 33, 32], 14)];
const PANDA_CAKE: &[Cuboid] = &[
    cube([-3.0, -2.0, -3.0], [3.0, 0.0, 3.0], [147, 101, 61], 12),
    cube([-3.0, 0.0, -3.0], [3.0, 0.7, 3.0], [237, 228, 207], 10),
    cube([-1.0, 0.7, -1.0], [0.0, 1.0, 0.0], [159, 43, 37], 0),
];
const PANDA_BAMBOO: &[Cuboid] = &[
    cube([-0.6, -5.0, -0.6], [0.6, 5.0, 0.6], [112, 146, 51], 16),
    cube([-0.8, 0.0, -0.8], [0.8, 0.6, 0.8], [69, 105, 34], 8),
];
/// v0.18 Track 6: the personality on a panda's face, over its head.
const PANDA_LAZY: &[Cuboid] = &[
    // Heavy lids over the eye glints.
    cube([-3.3, 2.0, 7.5], [-2.0, 2.6, 7.55], [35, 33, 32], 0),
    cube([2.0, 2.0, 7.5], [3.3, 2.6, 7.55], [35, 33, 32], 0),
];
const PANDA_WORRIED: &[Cuboid] = &[
    // Brows raised toward the middle.
    cube([-2.6, 4.4, 7.0], [-1.4, 4.9, 7.05], [70, 66, 62], 0),
    cube([-4.2, 4.0, 7.0], [-2.6, 4.5, 7.05], [70, 66, 62], 0),
    cube([1.4, 4.4, 7.0], [2.6, 4.9, 7.05], [70, 66, 62], 0),
    cube([2.6, 4.0, 7.0], [4.2, 4.5, 7.05], [70, 66, 62], 0),
];
const PANDA_PLAYFUL: &[Cuboid] = &[cube([-0.7, -2.9, 8.8], [0.7, -2.0, 9.4], [222, 120, 132], 0)];
const PANDA_AGGRESSIVE: &[Cuboid] = &[
    // Brows lowered toward the middle.
    cube([-2.6, 3.9, 7.0], [-1.4, 4.4, 7.05], [40, 36, 34], 0),
    cube([-4.2, 4.3, 7.0], [-2.6, 4.8, 7.05], [40, 36, 34], 0),
    cube([1.4, 3.9, 7.0], [2.6, 4.4, 7.05], [40, 36, 34], 0),
    cube([2.6, 4.3, 7.0], [4.2, 4.8, 7.05], [40, 36, 34], 0),
];
const PANDA_WEAK: &[Cuboid] = &[
    // A runny nose and watery eyes.
    cube([0.5, -2.4, 9.2], [1.1, -1.0, 9.3], [176, 206, 150], 0),
    cube([-3.0, 0.4, 7.3], [-2.4, 1.4, 7.35], [150, 190, 214], 0),
    cube([2.4, 0.4, 7.3], [3.0, 1.4, 7.35], [150, 190, 214], 0),
];
pub(super) fn panda(m: &Mob, time: f32) -> Parts {
    let s = m.panda.as_ref().unwrap();
    let sit = if s.sitting { 1.0 } else { 0.0 };
    let rot = if s.rolling > 0 {
        Quat::from_rotation_x(-f32::from(s.rolling) * std::f32::consts::TAU / 32.0)
    } else {
        Quat::from_rotation_x(if s.on_back { PI } else { -1.15 * sit })
    };
    let center = Vec3::new(0.0, 10.0, 0.0);
    let at = |p: [f32; 3]| (center + rot * (Vec3::from_array(p) - center)).to_array();
    // `PandaModel` walks as a `QuadrupedModel` (v1.0 gap Track 7c: on
    // Java's sides).
    let swing = walk_cos(m) * motion::LEG_SWING;
    let head = Quat::from_rotation_y(-m.head_yaw)
        * Quat::from_rotation_x(
            -m.head_pitch
                + if s.eating > 0 {
                    (time * 12.0).sin() * 0.1
                } else if s.scared {
                    (time * 21.0).sin() * 0.04
                } else if s.sneezing > 0 {
                    -f32::from(s.sneezing) / 100.0
                } else {
                    0.0
                },
        );
    let mut p = parts![part(PANDA_BODY, at([0.0, 7.0, 0.0]), rot), part(PANDA_HEAD, at([0.0, 13.0, 8.0]), rot * head)];
    use crate::entity::panda::Gene;
    let face: &'static [Cuboid] = match s.variant() {
        Gene::Lazy => PANDA_LAZY,
        Gene::Worried => PANDA_WORRIED,
        Gene::Playful => PANDA_PLAYFUL,
        Gene::Aggressive => PANDA_AGGRESSIVE,
        Gene::Weak => PANDA_WEAK,
        Gene::Normal | Gene::Brown => &[],
    };
    if !face.is_empty() {
        p.push(part(face, at([0.0, 13.0, 8.0]), rot * head));
    }
    for (x, z, phase) in [(-5.0, -6.0, swing), (5.0, -6.0, -swing), (-5.0, 5.0, -swing), (5.0, 5.0, swing)] {
        p.push(part(
            PANDA_LEG,
            at([x, 7.0, z]),
            rot * Quat::from_rotation_x(if s.sitting && z > 0.0 { -1.0 } else { phase }),
        ));
    }
    if m.animal.as_ref().is_some_and(|a| a.mouth.is_some()) {
        p.push(part(
            if m.animal.as_ref().and_then(|a| a.mouth).is_some_and(|h| h.item == crate::item::Item::CAKE) {
                PANDA_CAKE
            } else {
                PANDA_BAMBOO
            },
            at([0.0, 6.0, 9.0]),
            rot * Quat::from_rotation_z(0.65),
        ));
    }
    p
}

/// The wolf armor plate's key colour, dyed by [`colour`] (v1.5 Track 1:
/// the plates are drawn on `AdultWolfModel` in `wolf`).
pub(super) const WOLF_PLATE: Rgb = [210, 170, 153];
