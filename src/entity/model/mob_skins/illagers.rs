//! v1.14 Track 10: the pillager, vindicator, evoker and illusioner on Java
//! 26.4.1's textured `IllagerModel` (64 × 64), drawn at the villagers'
//! 0.9375 (`villagerLikeScale`): one body with a coat over it, folded
//! arms and a pair of free ones of which only one set shows, and a hood
//! only the illusioner wears (`IllusionerRenderer`).
//!
//! `AbstractIllager.IllagerArmPose` picks the arms: folded, swinging a
//! weapon or bare hands, casting a spell, drawing a bow, holding or
//! loading a crossbow, or cheering. The held item, worn heads and a raid
//! captain's banner hang from the parts in the humanoids' order.

use std::f32::consts::{FRAC_PI_2, PI};

use super::super::rig::{Bone, ROOT, Rig, bone, jtex, jtexg};
use super::*;
use crate::entity::illager::ArmPose;

const BODY: usize = 0;
const LEFT_LEG: usize = 1;
const RIGHT_LEG: usize = 2;
const LEFT_ARM: usize = 3;
const RIGHT_ARM: usize = 4;
pub(in crate::entity::model) const HEAD: usize = 5;
const NOSE: usize = 6;
const HOOD: usize = 7;
const FOLDED: usize = 8;
const ZERO: [f32; 3] = [0.0; 3];

static L_HEAD: &[Cuboid] = &[jtex([-4.0, -10.0, -4.0], [8.0, 10.0, 8.0], [0, 0])];
static L_NOSE: &[Cuboid] = &[jtex([-1.0, -1.0, -6.0], [2.0, 4.0, 2.0], [24, 0])];
static L_HOOD: &[Cuboid] = &[jtexg([-4.0, -10.0, -4.0], [8.0, 12.0, 8.0], 0.45, [32, 0])];
/// The body and the coat over it.
static L_BODY: &[Cuboid] =
    &[jtex([-4.0, 0.0, -3.0], [8.0, 12.0, 6.0], [16, 20]), jtexg([-4.0, 0.0, -3.0], [8.0, 20.0, 6.0], 0.5, [0, 38])];
/// The folded arms: the right sleeve, the forearms across, then
/// `left_shoulder`.
static L_FOLDED: &[Cuboid] = &[
    jtex([-8.0, -2.0, -2.0], [4.0, 8.0, 4.0], [44, 22]),
    jtex([-4.0, 2.0, -2.0], [8.0, 4.0, 4.0], [40, 38]),
    jtex([4.0, -2.0, -2.0], [4.0, 8.0, 4.0], [44, 22]).mirrored(),
];
static L_RIGHT_LEG: &[Cuboid] = &[jtex([-2.0, 0.0, -2.0], [4.0, 12.0, 4.0], [0, 22])];
static L_LEFT_LEG: &[Cuboid] = &[jtex([-2.0, 0.0, -2.0], [4.0, 12.0, 4.0], [0, 22]).mirrored()];
static L_RIGHT_ARM: &[Cuboid] = &[jtex([-3.0, -2.0, -2.0], [4.0, 12.0, 4.0], [40, 46])];
static L_LEFT_ARM: &[Cuboid] = &[jtex([-1.0, -2.0, -2.0], [4.0, 12.0, 4.0], [40, 46]).mirrored()];

/// `IllagerModel.createBodyLayer`, body, legs, arms and head first.
pub(in crate::entity::model) static ILLAGER_BONES: &[Bone] = &[
    bone(L_BODY, ROOT, ZERO, ZERO),
    bone(L_LEFT_LEG, ROOT, [2.0, 12.0, 0.0], ZERO),
    bone(L_RIGHT_LEG, ROOT, [-2.0, 12.0, 0.0], ZERO),
    bone(L_LEFT_ARM, ROOT, [5.0, 2.0, 0.0], ZERO),
    bone(L_RIGHT_ARM, ROOT, [-5.0, 2.0, 0.0], ZERO),
    bone(L_HEAD, ROOT, ZERO, ZERO),
    bone(L_NOSE, HEAD as u8, [0.0, -2.0, 0.0], ZERO),
    bone(L_HOOD, HEAD as u8, ZERO, ZERO),
    bone(L_FOLDED, ROOT, [0.0, 3.0, -1.0], [-0.75, 0.0, 0.0]),
];

fn skin(kind: MobKind) -> Tex {
    match kind {
        MobKind::Pillager => skins::PILLAGER,
        MobKind::Evoker => skins::EVOKER,
        MobKind::Illusioner => skins::ILLUSIONER,
        _ => skins::VINDICATOR,
    }
}

/// `IllagerModel.setupAnim`: the arms swing with the walk and the legs at
/// half the usual stride, or the riding pose on a ravager; then the arm
/// pose. The first six parts are always there (body, legs, arms, head):
/// folded arms leave the free ones empty.
pub(in crate::entity::model) fn pose(m: &Mob, time: f32, alpha: f32) -> Parts {
    let s = m.illager.as_deref();
    let arm_pose = s.map_or(ArmPose::Crossed, |s| s.arm_pose(m.kind, m.main_hand().map(|h| h.item)));
    let age = age_ticks(time);
    let (hx, hy) = (head_x(m), m.head_yaw);
    let mut h = Humanoid::walk(m, 0.5);
    let (mut right_leg, mut left_leg) =
        (Limb { x: h.right_leg, ..Limb::default() }, Limb { x: h.left_leg, ..Limb::default() });
    if m.riding.is_some() {
        h.right_arm = Limb { x: -PI / 5.0, ..Limb::default() };
        h.left_arm = h.right_arm;
        right_leg = Limb { x: -1.413_716_7, y: PI / 10.0, z: 0.078_539_82 };
        left_leg = Limb { x: -1.413_716_7, y: -PI / 10.0, z: -0.078_539_82 };
    }
    let swing = m.swing.anim;
    match arm_pose {
        ArmPose::Crossed | ArmPose::Neutral => {}
        ArmPose::Attacking if m.main_hand().is_none() => {
            let (x, y) = motion::zombie_arms(true, true, swing);
            h.right_arm = Limb { x, y: -y, z: 0.0 };
            h.left_arm = Limb { x, y, z: 0.0 };
            h.bob(age);
        }
        ArmPose::Attacking => {
            let (weapon, other) = motion::weapon_down(swing, age);
            h.right_arm = Limb { x: weapon, y: PI / 20.0, z: 0.0 };
            h.left_arm = Limb { x: other, y: -PI / 20.0, z: 0.0 };
            h.bob(age);
        }
        ArmPose::Spellcasting => {
            let wave = (age * 0.6662).cos() * 0.25;
            h.right_arm = Limb { x: wave, y: 0.0, z: PI * 0.75 };
            h.left_arm = Limb { x: wave, y: 0.0, z: -PI * 0.75 };
        }
        ArmPose::BowAndArrow => {
            h.right_arm = Limb { x: -FRAC_PI_2 + hx, y: -0.1 + hy, z: h.right_arm.z };
            h.left_arm = Limb { x: -0.942_477_9 + hx, y: hy - 0.4, z: FRAC_PI_2 };
        }
        ArmPose::CrossbowHold => {
            h.right_arm = Limb { x: -FRAC_PI_2 + hx + 0.1, y: -0.3 + hy, z: h.right_arm.z };
            h.left_arm = Limb { x: -1.5 + hx, y: 0.6 + hy, z: h.left_arm.z };
        }
        ArmPose::CrossbowCharge => {
            // `AnimationUtils.animateCrossbowCharge`: the pulling arm draws
            // back from 0.4 to 0.85 and up to level over the charge
            // (`ticksUsingItem` over the crossbow's charge duration).
            let quick =
                m.main_hand().map_or(0, |c| c.active_enchants().level(crate::enchant::Enchantment::QuickCharge));
            let max = crate::entity::illager::charge_ticks(quick).max(1) as f32;
            let used = s.map_or(0.0, |s| s.use_ticks as f32 + alpha).clamp(0.0, max) / max;
            h.right_arm = Limb { x: -0.970_796_35, y: -0.8, z: h.right_arm.z };
            h.left_arm = Limb {
                x: -0.970_796_35 + (-FRAC_PI_2 + 0.970_796_35) * used,
                y: 0.4 + (0.85 - 0.4) * used,
                z: h.left_arm.z,
            };
        }
        ArmPose::Celebrating => {
            let wave = (age * 0.6662).cos() * 0.05;
            h.right_arm = Limb { x: wave, y: 0.0, z: 2.670_354 };
            h.left_arm = Limb { x: wave, y: 0.0, z: -PI * 0.75 };
        }
    }
    let mut r = Rig::new(ILLAGER_BONES);
    r.look(HEAD, m);
    for (i, l) in [(LEFT_LEG, left_leg), (RIGHT_LEG, right_leg), (LEFT_ARM, h.left_arm), (RIGHT_ARM, h.right_arm)] {
        r.rot[i] = [l.x, l.y, l.z];
    }
    let folded = arm_pose == ArmPose::Crossed;
    r.shown[FOLDED] = folded;
    r.shown[HOOD] = m.kind == MobKind::Illusioner;
    let mut p = r.parts();
    if folded {
        for arm in [LEFT_ARM, RIGHT_ARM] {
            p.data[arm].boxes = &[];
        }
    }
    p.skin_all(skins::Skin::one(skin(m.kind)));
    p
}

/// The illagers' item layers (`VindicatorRenderer`, `PillagerRenderer`,
/// `EvokerRenderer`, `IllusionerRenderer`): a vindicator shows its weapon
/// only when aggressive, the casters theirs while they cast (the
/// illusioner while aggressive too), the pillager always.
pub(in crate::entity::model) fn shows_item(m: &Mob) -> bool {
    let Some(s) = m.illager.as_deref() else { return false };
    match m.kind {
        MobKind::Vindicator => s.aggressive,
        MobKind::Evoker => s.casting_spell(),
        MobKind::Illusioner => s.aggressive || s.casting_spell(),
        _ => true,
    }
}

// ------------------------------------------------------------------- art

const SKIN: Rgb = [146, 153, 151];
const SKIN_SHADE: Rgb = [112, 118, 118];
const NOSE_SHADE: Rgb = [92, 98, 99];
const BROW: Rgb = [48, 45, 46];
const EYE_WHITE: Rgb = [226, 230, 224];
const IRIS: Rgb = [44, 118, 72];

/// What an illager wears.
struct Clothes {
    /// The shirt, and the coat or robe over it with its darker folds.
    shirt: Rgb,
    coat: Rgb,
    coat_dark: Rgb,
    /// The coat's edges, the belt, the trousers and the boots.
    trim: Rgb,
    belt: Rgb,
    legs: Rgb,
    boots: Rgb,
}

/// A drab shirt under crossed leather straps and a short skirt.
const PILLAGER: Clothes = Clothes {
    shirt: [70, 48, 46],
    coat: [92, 74, 62],
    coat_dark: [62, 46, 40],
    trim: [122, 98, 76],
    belt: [48, 34, 28],
    legs: [58, 48, 40],
    boots: [48, 28, 18],
};
/// A maroon shirt under an open grey waistcoat, teal trousers.
const VINDICATOR: Clothes = Clothes {
    shirt: [82, 52, 54],
    coat: [66, 62, 58],
    coat_dark: [46, 42, 40],
    trim: [92, 86, 78],
    belt: [38, 28, 24],
    legs: [38, 78, 80],
    boots: [32, 29, 29],
};
/// A black robe edged with gold over grey.
const EVOKER: Clothes = Clothes {
    shirt: [80, 88, 90],
    coat: [37, 34, 34],
    coat_dark: [23, 21, 22],
    trim: [206, 170, 74],
    belt: [152, 118, 48],
    legs: [70, 78, 80],
    boots: [30, 28, 29],
};
/// A blue robe and hood.
const ILLUSIONER: Clothes = Clothes {
    shirt: [78, 86, 92],
    coat: [28, 90, 146],
    coat_dark: [17, 62, 106],
    trim: [96, 162, 208],
    belt: [18, 48, 84],
    legs: [68, 76, 80],
    boots: [30, 30, 36],
};

fn face(row: i32, col: i32) -> Rgb {
    let side = col.min(7 - col);
    match (row, side) {
        // One heavy brow, lowest over the nose.
        (4, 0..=1) | (5, 1..=3) => BROW,
        (4, 2) => mix(SKIN, SKIN_SHADE, 0.8),
        (3, _) => mix(SKIN, SKIN_SHADE, 0.35),
        (6, 1) => EYE_WHITE,
        (6, 2) => IRIS,
        (6, 3) => mix(SKIN_SHADE, BROW, 0.3),
        (7, 1..=2) => mix(SKIN, SKIN_SHADE, 0.85),
        (8, 1..=2) => mix(SKIN, SKIN_SHADE, 0.35),
        // A long flat mouth on both sides of the nose.
        (9, 1..=2) => mix(BROW, SKIN_SHADE, 0.45),
        (9, _) => mix(SKIN, SKIN_SHADE, 0.6),
        _ => SKIN,
    }
}

/// The coat's cut: `None` where it is open and the body shows, else
/// whether the texel is on one of its edges.
fn coat(t: Tex, at: &At) -> Option<bool> {
    let (row, col, depth) = (at.row(), at.col(), at.depth());
    if at.bottom() {
        return None;
    }
    match t {
        skins::PILLAGER => {
            if at.top() {
                return None;
            }
            // A strap over the right shoulder and one under it, and a
            // skirt of leather from the belt down.
            let strap = if at.front() {
                (0..=2).contains(&(row - col))
            } else if at.back() {
                (0..=2).contains(&(row - (7 - col)))
            } else {
                at.n.x > 0.0 && (6..=8).contains(&row)
            };
            let skirt = match row {
                9..=12 => true,
                13 => at.side() || at.back() || col % 7 < 2,
                14 => at.side() && (1..=4).contains(&depth) || at.back() && (1..=6).contains(&col),
                _ => false,
            };
            (row < 9 && strap || skirt).then_some(row == 9 || row < 9 && at.front() && row - col == 0)
        }
        skins::VINDICATOR => {
            if at.top() {
                return (at.inset() == 0).then_some(true);
            }
            // A waistcoat open down the front.
            let open = at.front() && (3 - i32::from(row < 3)..=4 + i32::from(row < 3)).contains(&col);
            (row <= 12 && !open).then_some(row == 12 || at.front() && matches!(col, 2 | 5) && row >= 3)
        }
        _ => {
            if at.top() {
                return (at.inset() == 0).then_some(true);
            }
            // A long robe, open at the throat, the nape and the foot.
            let open = at.back() && row == 0 && (2..=5).contains(&col)
                || at.front()
                    && match row {
                        0 | 1 => (2..=5).contains(&col),
                        2..=4 | 17..=19 => (3..=4).contains(&col),
                        _ => false,
                    };
            let edge = at.front()
                && match row {
                    0 | 1 => matches!(col, 1 | 6),
                    2..=4 | 17..=19 => matches!(col, 2 | 5),
                    _ => matches!(col, 3 | 4),
                };
            (!open).then_some(edge || row == 19)
        }
    }
}

/// The illusioner's hood: whole behind and above, cut back round the face
/// and hanging to the shoulders at the sides.
fn hood(at: &At) -> Option<bool> {
    let (row, col, depth) = (at.row(), at.col(), at.depth());
    if at.top() {
        Some(depth == 0)
    } else if at.bottom() {
        None
    } else if at.front() {
        let edge = at.inset() == 0;
        (row <= 2 || edge && row <= 8).then_some(row == 2 || edge && row > 2)
    } else if at.back() {
        (row <= 10 && (row <= 9 || (1..=6).contains(&col))).then_some(row == 10)
    } else {
        // Falling back from the brow to the nape.
        let foot = 6 + depth / 2;
        (row <= foot).then_some(row == foot || depth == 0)
    }
}

fn texel(t: Tex, at: &At) -> Option<Rgba> {
    let k = match t {
        skins::PILLAGER => &PILLAGER,
        skins::VINDICATOR => &VINDICATOR,
        skins::EVOKER => &EVOKER,
        _ => &ILLUSIONER,
    };
    let robed = matches!(t, skins::EVOKER | skins::ILLUSIONER);
    let (row, col, depth) = (at.row(), at.col(), at.depth());
    let rows = at.size.y.round() as i32;
    let across = if at.side() { depth } else { col };
    // Cloth hangs in soft folds.
    let fold = hash(across + if at.side() { 9 } else { 0 }, row / 5, 0x111 + u32::from(t));
    let cloth = mix(k.coat, k.coat_dark, if fold > 0.6 { 0.6 } else { fold * 0.4 });
    let c = match (at.bone, at.cube) {
        (HEAD, _) => {
            if at.front() {
                face(row, col)
            } else if at.bottom() {
                SKIN_SHADE
            } else if at.side() && depth == 4 && (5..=7).contains(&row) {
                mix(SKIN, SKIN_SHADE, 0.8)
            } else if at.side() && row == 4 && depth <= 1 {
                // The brow carries on round the temple.
                mix(SKIN_SHADE, BROW, 0.5)
            } else if at.back() && row >= rows - 2 {
                mix(SKIN, SKIN_SHADE, 0.6)
            } else {
                SKIN
            }
        }
        (NOSE, _) => {
            if at.front() {
                mix(SKIN_SHADE, SKIN, if row == 3 { 0.35 } else { 0.0 })
            } else {
                NOSE_SHADE
            }
        }
        (HOOD, _) => {
            if t != skins::ILLUSIONER {
                return None;
            }
            if hood(at)? { k.trim } else { cloth }
        }
        (BODY, 0) => {
            if at.top() {
                mix(SKIN_SHADE, k.shirt, 0.4)
            } else if at.bottom() {
                k.boots
            } else if at.front() && row == 0 && (3..=4).contains(&col) {
                SKIN_SHADE
            } else if row == 9 || row == 10 {
                let buckle = at.front() && (3..=4).contains(&col);
                if buckle && row == 9 { [172, 158, 122] } else { k.belt }
            } else if at.front() && (col == 3 || col == 4) {
                // Buttons down the shirt.
                if col == 4 && row % 3 == 1 { mix(k.shirt, [220, 214, 196], 0.5) } else { mix(k.shirt, k.boots, 0.25) }
            } else {
                mix(k.shirt, k.boots, if fold > 0.6 { 0.3 } else { 0.05 })
            }
        }
        (BODY, _) => {
            let edge = coat(t, at)?;
            if edge {
                k.trim
            } else if robed && !at.top() && (10..=11).contains(&row) {
                if row == 10 { k.belt } else { k.coat_dark }
            } else {
                cloth
            }
        }
        (FOLDED, cube) => {
            if t == skins::PILLAGER {
                // A pillager never folds its arms; Java's texture is empty.
                return None;
            }
            let (face, x, y) = net_face(&L_FOLDED[cube], at.texel);
            let side = matches!(face, skins::Face::West | skins::Face::East);
            let cap = matches!(face, skins::Face::Down | skins::Face::Up);
            if cube == 1 {
                // The forearms across: a waistcoat's bare below the elbow,
                // a robe's sleeves meeting in the middle.
                if side {
                    cloth
                } else if robed {
                    match x {
                        2 | 5 => k.trim,
                        3 | 4 => mix(SKIN, SKIN_SHADE, 0.4),
                        _ => cloth,
                    }
                } else if x == 3 || x == 4 && y == 3 {
                    SKIN_SHADE
                } else {
                    mix(SKIN, SKIN_SHADE, 0.2)
                }
            } else if !cap && y == 7 {
                k.trim
            } else {
                cloth
            }
        }
        (LEFT_ARM | RIGHT_ARM, _) => {
            if at.bottom() {
                SKIN_SHADE
            } else if at.top() {
                if t == skins::PILLAGER { k.trim } else { cloth }
            } else {
                // A robe's sleeves are wide and edged; a pillager's have
                // leather at the shoulder and wrist.
                let cuff = if robed { 8 } else { 7 };
                match row {
                    r if r > cuff => mix(SKIN, SKIN_SHADE, if r == rows - 1 { 0.5 } else { 0.1 }),
                    r if r == cuff => k.trim,
                    r if r == cuff - 1 && robed => mix(k.trim, k.coat, 0.4),
                    0..=2 if t == skins::PILLAGER => {
                        if row == 2 {
                            k.belt
                        } else {
                            k.coat
                        }
                    }
                    5..=6 if t == skins::PILLAGER => k.belt,
                    _ if t == skins::PILLAGER => mix(k.shirt, k.boots, if fold > 0.6 { 0.35 } else { 0.0 }),
                    _ => cloth,
                }
            }
        }
        _ => {
            if at.bottom() || row >= rows - 4 {
                if row == rows - 4 { mix(k.boots, k.trim, 0.25) } else { k.boots }
            } else if !at.side() && col == 1 && row < 8 {
                // A crease down each leg.
                mix(k.legs, k.boots, 0.35)
            } else {
                mix(k.legs, k.boots, if fold > 0.6 { 0.22 } else { 0.0 })
            }
        }
    };
    Some(speckle(c, at, 0.045))
}

/// Paints an illager's texture.
pub(super) fn paint(t: Tex, img: &mut Image) {
    paint_bones(img, ILLAGER_BONES, |at| texel(t, at));
}
