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
            // Its ticks stop when it dies (Java's draw goes on).
            let part = if m.alive() { alpha } else { 0.0 };
            let used = s.map_or(0.0, |s| s.use_ticks as f32 + part).clamp(0.0, max) / max;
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
        // The corners of a flat mouth show on both sides of the nose.
        (9, 2) => mix(BROW, SKIN_SHADE, 0.5),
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

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_model, assert_painted, assert_turn, held_at, mesh, opaque};
    use super::*;
    use crate::entity::equipment::Slot;
    use crate::entity::illager::{Spell, State};
    use crate::entity::model::skins::Face;
    use crate::inventory::Stack;
    use crate::item::{Item, Tier, ToolKind};
    use glam::DVec3;

    const ALL: [Face; 6] = [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South];
    const KINDS: [(MobKind, Tex); 4] = [
        (MobKind::Pillager, skins::PILLAGER),
        (MobKind::Vindicator, skins::VINDICATOR),
        (MobKind::Evoker, skins::EVOKER),
        (MobKind::Illusioner, skins::ILLUSIONER),
    ];

    fn illager(kind: MobKind, hand: Option<Item>, change: impl FnOnce(&mut State)) -> Mob {
        let mut m = Mob::new(kind, DVec3::ZERO, 0.0);
        m.equipment.set(Slot::MainHand, hand.map(|i| Stack::new(i, 1)));
        change(m.illager.as_mut().unwrap());
        m
    }

    fn axe() -> Option<Item> {
        Some(Item::tool(ToolKind::Axe, Tier::Iron))
    }

    /// `IllagerModel.createBodyLayer`.
    #[test]
    fn illagers_are_java_s_textured_model() {
        let sleeve = |x, mirror| ([x, -2.0, -2.0], [4.0, 8.0, 4.0], [44, 22], 0.0, mirror);
        let limb = |x, y, uv, mirror| ([x, y, -2.0], [4.0, 12.0, 4.0], uv, 0.0, mirror);
        assert_model(
            ILLAGER_BONES,
            &[
                (
                    ROOT,
                    ZERO,
                    ZERO,
                    &[
                        ([-4.0, 0.0, -3.0], [8.0, 12.0, 6.0], [16, 20], 0.0, false),
                        ([-4.0, 0.0, -3.0], [8.0, 20.0, 6.0], [0, 38], 0.5, false),
                    ],
                ),
                (ROOT, [2.0, 12.0, 0.0], ZERO, &[limb(-2.0, 0.0, [0, 22], true)]),
                (ROOT, [-2.0, 12.0, 0.0], ZERO, &[limb(-2.0, 0.0, [0, 22], false)]),
                (ROOT, [5.0, 2.0, 0.0], ZERO, &[limb(-1.0, -2.0, [40, 46], true)]),
                (ROOT, [-5.0, 2.0, 0.0], ZERO, &[limb(-3.0, -2.0, [40, 46], false)]),
                (ROOT, ZERO, ZERO, &[([-4.0, -10.0, -4.0], [8.0, 10.0, 8.0], [0, 0], 0.0, false)]),
                (5, [0.0, -2.0, 0.0], ZERO, &[([-1.0, -1.0, -6.0], [2.0, 4.0, 2.0], [24, 0], 0.0, false)]),
                (5, ZERO, ZERO, &[([-4.0, -10.0, -4.0], [8.0, 12.0, 8.0], [32, 0], 0.45, false)]),
                (
                    ROOT,
                    [0.0, 3.0, -1.0],
                    [-0.75, 0.0, 0.0],
                    &[
                        sleeve(-8.0, false),
                        ([-4.0, 2.0, -2.0], [8.0, 4.0, 4.0], [40, 38], 0.0, false),
                        sleeve(4.0, true),
                    ],
                ),
            ],
        );
    }

    /// Under the coat everything is covered. Each coat is cut as Java's:
    /// the pillager's straps and skirt, the vindicator's open waistcoat and
    /// the casters' robe; only the illusioner has a hood, and the pillager
    /// no folded arms.
    #[test]
    fn illager_coats_are_open_where_java_s_are() {
        for (_, t) in KINDS {
            let mut clear = vec![(BODY, 1, Face::Up)];
            clear.extend(ALL.iter().filter(|_| t != skins::ILLUSIONER).map(|&f| (HOOD, 0, f)));
            match t {
                skins::PILLAGER => {
                    clear.push((BODY, 1, Face::Down));
                    clear.extend((0..3).flat_map(|cube| ALL.map(|f| (FOLDED, cube, f))));
                }
                skins::ILLUSIONER => clear.push((HOOD, 0, Face::Up)),
                _ => {}
            }
            assert_painted(t, ILLAGER_BONES, &clear);
            for c in [L_HEAD, L_NOSE, L_LEFT_LEG, L_RIGHT_LEG, L_LEFT_ARM, L_RIGHT_ARM, &L_BODY[..1]] {
                assert!(ALL.iter().all(|&f| opaque(t, &c[0], f) == 1.0), "{}", skins::java_path(t));
            }
        }
        let robe = [(Face::Down, 0.25), (Face::West, 1.0), (Face::North, 0.88), (Face::South, 0.97)];
        let close = |t, c: &Cuboid, cut: &[(Face, f32)]| {
            for &(face, want) in cut {
                let got = opaque(t, c, face);
                assert!((got - want).abs() < 0.1, "{} {face:?}: {got}, Java {want}", skins::java_path(t));
            }
        };
        close(skins::EVOKER, &L_BODY[1], &robe);
        close(skins::ILLUSIONER, &L_BODY[1], &robe);
        let waistcoat = [(Face::Down, 0.25), (Face::West, 0.65), (Face::North, 0.53), (Face::South, 0.65)];
        close(skins::VINDICATOR, &L_BODY[1], &waistcoat);
        close(skins::PILLAGER, &L_BODY[1], &[(Face::West, 0.38), (Face::North, 0.30), (Face::South, 0.40)]);
        let hood = [(Face::Down, 1.0), (Face::West, 0.68), (Face::North, 0.35), (Face::South, 0.88)];
        close(skins::ILLUSIONER, &L_HOOD[0], &hood);
    }

    /// Each kind wears its own texture; only the illusioner draws its hood
    /// (`IllusionerRenderer`'s `getHat().visible`); folded arms and free
    /// ones never show together, and the humanoid order holds either way.
    #[test]
    fn illagers_show_their_own_skin_and_one_pair_of_arms() {
        for (kind, t) in KINDS {
            let m = illager(kind, None, |_| {});
            let p = pose(&m, 0.0, 0.0);
            assert!(p.iter().all(|p| p.skin == skins::Skin::one(t)), "{kind:?}");
            assert_eq!(find(&p, L_HOOD).is_some(), kind == MobKind::Illusioner);
            let folded = find(&p, L_FOLDED).is_some();
            assert_eq!(folded, kind != MobKind::Pillager);
            for (arm, boxes) in [(LEFT_ARM, L_LEFT_ARM), (RIGHT_ARM, L_RIGHT_ARM)] {
                assert_eq!(find(&p, boxes).is_some(), !folded);
                assert!((p[arm].pivot.y - 22.0).abs() < 1e-4);
            }
            assert!(std::ptr::eq(p[HEAD].boxes, L_HEAD));
        }
    }

    /// `IllagerModel.setupAnim`'s arm poses, at age 0 where every wave is
    /// at its height.
    #[test]
    fn illager_arms_follow_the_arm_pose() {
        let turned = |m: &Mob, right: [f32; 3], left: [f32; 3]| {
            let p = pose(m, 0.0, 0.0);
            assert_turn(&p[RIGHT_ARM], right);
            assert_turn(&p[LEFT_ARM], left);
            assert!(find(&p, L_FOLDED).is_none());
        };
        // `swingWeaponDown` and `animateZombieArms`, each with `bobArms`.
        let m = illager(MobKind::Vindicator, axe(), |s| s.aggressive = true);
        turned(&m, [-1.734_955_8, PI / 20.0, 0.1], [0.5, -PI / 20.0, -0.1]);
        let m = illager(MobKind::Vindicator, None, |s| s.aggressive = true);
        turned(&m, [-PI / 1.5, -0.1, 0.1], [-PI / 1.5, 0.1, -0.1]);
        for kind in [MobKind::Evoker, MobKind::Illusioner] {
            let m = illager(kind, None, |s| (s.spell, s.spell_ticks) = (Spell::Fangs, 20));
            turned(&m, [0.25, 0.0, PI * 0.75], [0.25, 0.0, -PI * 0.75]);
        }
        let mut m = illager(MobKind::Illusioner, Some(Item::BOW), |s| s.aggressive = true);
        m.head_yaw = 0.3;
        turned(&m, [-FRAC_PI_2, 0.2, 0.0], [-0.942_477_9, -0.1, FRAC_PI_2]);
        let mut m = illager(MobKind::Pillager, Some(Item::CROSSBOW), |_| {});
        m.head_yaw = 0.3;
        turned(&m, [-FRAC_PI_2 + 0.1, 0.0, 0.0], [-1.5, 0.9, 0.0]);
        // Drawing back over the crossbow's 25 ticks.
        for (ticks, x, y) in [(0, -0.970_796_35, 0.4), (25, -FRAC_PI_2, 0.85), (90, -FRAC_PI_2, 0.85)] {
            let load = |s: &mut State| (s.charging_crossbow, s.use_ticks) = (true, ticks);
            let m = illager(MobKind::Pillager, Some(Item::CROSSBOW), load);
            turned(&m, [-0.970_796_35, -0.8, 0.0], [x, y, 0.0]);
        }
        // Dying, the arm keeps still between ticks.
        let mut m =
            illager(MobKind::Pillager, Some(Item::CROSSBOW), |s| (s.charging_crossbow, s.use_ticks) = (true, 9));
        let arm = |m: &Mob, alpha| pose(m, 0.0, alpha)[LEFT_ARM].rot;
        assert_ne!(arm(&m, 0.0), arm(&m, 0.5));
        m.dying = Some(0.1);
        assert_eq!(arm(&m, 0.0), arm(&m, 0.5));
        let m = illager(MobKind::Vindicator, axe(), |s| s.raider.celebrating = true);
        turned(&m, [0.05, 0.0, 2.670_354], [0.05, 0.0, -PI * 0.75]);
        // `Illusioner.getArmPose` has no `CELEBRATING`: its arms stay folded.
        let m = illager(MobKind::Illusioner, Some(Item::BOW), |s| s.raider.celebrating = true);
        assert!(find(&pose(&m, 0.0, 0.0), L_FOLDED).is_some());
        let mut m = illager(MobKind::Pillager, None, |_| {});
        (m.limb_phase, m.limb_amp) = (0.0, 0.5);
        turned(&m, [-0.5, 0.0, 0.0], [0.5, 0.0, 0.0]);
    }

    /// `items/crossbow.json`: while its holder loads it (`using_item`), the
    /// crossbow's string is drawn back in three pictures, by the ticks used
    /// over its charge time (`crossbow/pull`): `crossbow_pulling_1` from
    /// 0.58 and `_2` from 1. A pillager's 25 ticks, 10 with Quick Charge
    /// III, and a piglin's the same.
    #[test]
    fn a_loading_crossbow_is_drawn_back() {
        use crate::item::Sprite;
        let picture = |m: &Mob| {
            let out = mesh(m);
            let [bow] = out.held_items() else { panic!("one crossbow") };
            let first = crate::item::pulling_layer(Item::CROSSBOW, 0, 25).unwrap();
            bow.icon.map(|layer| layer - first)
        };
        let loading = |ticks| {
            illager(MobKind::Pillager, Some(Item::CROSSBOW), move |s| {
                (s.charging_crossbow, s.use_ticks) = (true, ticks);
            })
        };
        let stages = [0, 14, 15, 24, 25].map(|ticks| picture(&loading(ticks)));
        assert_eq!(stages, [0, 0, 1, 1, 2].map(Some));
        let base = crate::item::track7_icon_base();
        assert_eq!(
            [3, 4, 5].map(|i| crate::item::track7_sprite(base + i)),
            [0, 1, 2].map(|i| Some(Sprite::CrossbowPulling(i)))
        );
        assert_eq!(picture(&illager(MobKind::Pillager, Some(Item::CROSSBOW), |_| {})), None);
        assert_eq!(picture(&illager(MobKind::Pillager, Some(Item::CHARGED_CROSSBOW), |_| {})), None);
        let quick = |ticks| {
            let mut m = loading(ticks);
            let mut bow = m.main_hand().unwrap();
            bow.enchants.set(crate::enchant::Enchantment::QuickCharge, 3);
            m.equipment.set(Slot::MainHand, Some(bow));
            picture(&m)
        };
        assert_eq!([5, 6, 10].map(quick), [0, 1, 2].map(Some));
        let mut m = Mob::new(MobKind::Piglin, DVec3::ZERO, 0.0);
        m.equipment.set(Slot::MainHand, Some(Stack::new(Item::CROSSBOW, 1)));
        assert_eq!(picture(&m), None);
        m.set_crossbow_draw(Some(20.0));
        assert_eq!(picture(&m), Some(1));
    }

    /// The legs take half a humanoid's stride, and on a ravager's back they
    /// are Java's riding legs.
    #[test]
    fn illagers_walk_at_half_stride_and_sit_astride() {
        let mut m = illager(MobKind::Evoker, None, |_| {});
        (m.limb_phase, m.limb_amp) = (0.0, 1.0);
        let p = pose(&m, 0.0, 0.0);
        assert_turn(&p[RIGHT_LEG], [0.7, 0.0, 0.0]);
        assert_turn(&p[LEFT_LEG], [-0.7, 0.0, 0.0]);
        let mut m = illager(MobKind::Pillager, None, |_| {});
        m.riding = Some(9);
        let p = pose(&m, 0.0, 0.0);
        assert_turn(&p[RIGHT_LEG], [-1.413_716_7, PI / 10.0, 0.078_539_82]);
        assert_turn(&p[LEFT_LEG], [-1.413_716_7, -PI / 10.0, -0.078_539_82]);
        assert_turn(&p[RIGHT_ARM], [-PI / 5.0, 0.0, 0.0]);
        assert_turn(&p[LEFT_ARM], [-PI / 5.0, 0.0, 0.0]);
    }

    /// The renderers' item layers: the vindicator's axe comes out with its
    /// temper, the casters' items while they cast, the pillager's crossbow
    /// always; each in the right hand.
    #[test]
    fn illagers_show_their_weapons_when_java_s_do() {
        let shown = |kind, item, change: fn(&mut State)| {
            let out = mesh(&illager(kind, item, change));
            for held in out.held_items() {
                let mid = held_at(held, Vec3::splat(0.5));
                assert!(mid.z < 2.0, "{kind:?} holds it on its right: {mid}");
            }
            out.held_items().len()
        };
        let cast: fn(&mut State) = |s| (s.spell, s.spell_ticks) = (Spell::Fangs, 20);
        let angry: fn(&mut State) = |s| s.aggressive = true;
        let calm: fn(&mut State) = |_| {};
        assert_eq!([calm, angry].map(|f| shown(MobKind::Vindicator, axe(), f)), [0, 1]);
        assert_eq!([calm, angry, cast].map(|f| shown(MobKind::Evoker, axe(), f)), [0, 0, 1]);
        assert_eq!([calm, angry, cast].map(|f| shown(MobKind::Illusioner, Some(Item::BOW), f)), [0, 1, 1]);
        assert_eq!([calm, angry].map(|f| shown(MobKind::Pillager, Some(Item::CROSSBOW), f)), [1, 1]);
    }

    /// A raid captain of any kind carries the ominous banner on its head,
    /// which turns with it.
    #[test]
    fn a_captain_s_banner_stands_on_the_textured_head() {
        for (kind, _) in KINDS {
            let mut m = illager(kind, None, |_| {});
            crate::entity::raid::make_captain(&mut m);
            let foot = |m: &Mob| {
                let out = mesh(m);
                let [banner] = out.held_items() else { panic!("{kind:?}: one banner") };
                assert!(crate::content::banner_patterns::is_ominous(&banner.stack));
                let (foot, top) =
                    (held_at(banner, Vec3::new(0.5, 0.0, 0.5)), held_at(banner, Vec3::new(0.5, 1.0, 0.5)));
                assert!((22.5..34.0).contains(&foot.y) && top.y > foot.y + 8.0, "{kind:?}: {foot} to {top}");
                foot
            };
            assert!(foot(&m).x < 0.0, "behind the face");
            m.head_yaw = FRAC_PI_2;
            let turned = foot(&m);
            assert!(turned.x.abs() < 0.1 && turned.z.abs() > 0.1, "{turned}");
        }
    }
}
