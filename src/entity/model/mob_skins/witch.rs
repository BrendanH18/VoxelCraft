//! v1.14 Track 10: the witch on Java 26.4.1's textured `WitchModel`
//! (64 × 128): `VillagerModel`'s body, folded arms and legs under a tall
//! crooked hat, with a wart on her nose, drawn at the villagers' 0.9375
//! (`villagerLikeScale`).
//!
//! Her nose is always twitching, each witch's at her own pace. While she
//! drinks, it lifts out of the bottle's way and `WitchItemLayer` hangs the
//! potion from it; anything else she holds lies in her folded arms
//! (`CrossedArmsItemLayer`).

use std::f32::consts::PI;

use glam::Mat4;

use super::super::rig::{Bone, ROOT, Rig, bone, jtex, jtexg};
use super::*;
use crate::inventory::Stack;

const HEAD: usize = 0;
const NOSE: usize = 1;
const MOLE: usize = 2;
const BRIM: usize = 3;
const HAT_LOW: usize = 4;
const HAT_HIGH: usize = 5;
const HAT_TIP: usize = 6;
const BODY: usize = 7;
const ARMS: usize = 8;
const RIGHT_LEG: usize = 9;
const LEFT_LEG: usize = 10;
const ZERO: [f32; 3] = [0.0; 3];

static W_HEAD: &[Cuboid] = &[jtex([-4.0, -10.0, -4.0], [8.0, 10.0, 8.0], [0, 0])];
static W_NOSE: &[Cuboid] = &[jtex([-1.0, -1.0, -6.0], [2.0, 4.0, 2.0], [24, 0])];
static W_MOLE: &[Cuboid] = &[jtexg([0.0, 3.0, -6.75], [1.0, 1.0, 1.0], -0.25, [0, 0])];
static W_BRIM: &[Cuboid] = &[jtex(ZERO, [10.0, 2.0, 10.0], [0, 64])];
static W_HAT_LOW: &[Cuboid] = &[jtex(ZERO, [7.0, 4.0, 7.0], [0, 76])];
static W_HAT_HIGH: &[Cuboid] = &[jtex(ZERO, [4.0, 4.0, 4.0], [0, 87])];
static W_HAT_TIP: &[Cuboid] = &[jtexg(ZERO, [1.0, 2.0, 1.0], 0.25, [0, 95])];
/// The body and the robe over it.
static W_BODY: &[Cuboid] =
    &[jtex([-4.0, 0.0, -3.0], [8.0, 12.0, 6.0], [16, 20]), jtexg([-4.0, 0.0, -3.0], [8.0, 20.0, 6.0], 0.5, [0, 38])];
/// The folded arms: both sleeves (the left mirrored) and the cuffs across.
static W_ARMS: &[Cuboid] = &[
    jtex([-8.0, -2.0, -2.0], [4.0, 8.0, 4.0], [44, 22]),
    jtex([4.0, -2.0, -2.0], [4.0, 8.0, 4.0], [44, 22]).mirrored(),
    jtex([-4.0, 2.0, -2.0], [8.0, 4.0, 4.0], [40, 38]),
];
static W_RIGHT_LEG: &[Cuboid] = &[jtex([-2.0, 0.0, -2.0], [4.0, 12.0, 4.0], [0, 22])];
static W_LEFT_LEG: &[Cuboid] = &[jtex([-2.0, 0.0, -2.0], [4.0, 12.0, 4.0], [0, 22]).mirrored()];

/// `WitchModel.createBodyLayer`: `VillagerModel.createBodyModel` with the
/// four-piece hat in place of the villager's and the mole on the nose.
pub(in crate::entity::model) static WITCH_BONES: &[Bone] = &[
    bone(W_HEAD, ROOT, ZERO, ZERO),
    bone(W_NOSE, HEAD as u8, [0.0, -2.0, 0.0], ZERO),
    bone(W_MOLE, NOSE as u8, [0.0, -2.0, 0.0], ZERO),
    bone(W_BRIM, HEAD as u8, [-5.0, -10.03125, -5.0], ZERO),
    bone(W_HAT_LOW, BRIM as u8, [1.75, -4.0, 2.0], [-0.052_359_88, 0.0, 0.026_179_94]),
    bone(W_HAT_HIGH, HAT_LOW as u8, [1.75, -4.0, 2.0], [-0.104_719_76, 0.0, 0.052_359_88]),
    bone(W_HAT_TIP, HAT_HIGH as u8, [1.75, -2.0, 2.0], [-PI / 15.0, 0.0, 0.104_719_76]),
    bone(W_BODY, ROOT, ZERO, ZERO),
    bone(W_ARMS, ROOT, [0.0, 3.0, -1.0], [-0.75, 0.0, 0.0]),
    bone(W_RIGHT_LEG, ROOT, [-2.0, 12.0, 0.0], ZERO),
    bone(W_LEFT_LEG, ROOT, [2.0, 12.0, 0.0], ZERO),
];

/// What she holds: the potion she is drinking (Java puts it in her main
/// hand), or whatever that hand has.
pub(super) fn held_stack(m: &Mob) -> Option<Stack> {
    (m.kind == MobKind::Witch)
        .then(|| m.witch_potion().map(|p| Stack::new(crate::item::Item::potion(p), 1)).or_else(|| m.main_hand()))?
}

/// `WitchModel.setupAnim` over `VillagerModel`'s.
pub(in crate::entity::model) fn pose(m: &Mob, time: f32) -> Parts {
    let mut r = Rig::new(WITCH_BONES);
    r.look(HEAD, m);
    let leg = walk_cos(m) * motion::LEG_SWING * 0.5;
    r.x_rot(RIGHT_LEG, leg);
    r.x_rot(LEFT_LEG, -leg);
    let twitch = age_ticks(time) * 0.01 * (m.uid % 10) as f32;
    r.x_rot(NOSE, twitch.sin() * 4.5f32.to_radians());
    r.z_rot(NOSE, twitch.cos() * 2.5f32.to_radians());
    if held_stack(m).is_some() {
        r.at[NOSE] = [0.0, 1.0, -1.5];
        r.x_rot(NOSE, -0.9);
    }
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(skins::WITCH));
    p
}

/// `WitchItemLayer`: a potion hangs at the end of her nose, anything else
/// lies in her arms.
pub(super) fn held(
    m: &Mob,
    posed: &Parts,
    origin: Vec3,
    body: Quat,
    scale: f32,
    light: ([u8; 4], u8),
    out: &mut EntityMesh,
) {
    let Some(stack) = held_stack(m) else { return };
    if stack.item.as_potion().is_none() {
        villager_outfit::crossed_arms_item(out, m, stack, &posed[ARMS], (origin, body, scale), light);
        return;
    }
    let hand = java_frame(&posed[NOSE], origin, body, scale)
        * Mat4::from_translation(Vec3::new(0.0625, 0.25, 0.0))
        * Mat4::from_rotation_z(PI)
        * Mat4::from_rotation_x(140f32.to_radians())
        * Mat4::from_rotation_z(10f32.to_radians())
        * Mat4::from_rotation_x(PI);
    villager_outfit::ground_item(out, m, stack, hand, light);
}

// ------------------------------------------------------------------- art

const SKIN: Rgb = [178, 164, 142];
const SKIN_SHADE: Rgb = [146, 131, 110];
const SKIN_NOSE: Rgb = [150, 100, 74];
const WART: Rgb = [116, 70, 56];
const EYE_WHITE: Rgb = [232, 228, 218];
const IRIS: Rgb = [116, 58, 150];
const BROW: Rgb = [74, 66, 62];
const ROBE: Rgb = [56, 25, 88];
const ROBE_LIT: Rgb = [84, 44, 122];
const ROBE_DARK: Rgb = [33, 14, 54];
const DRESS: Rgb = [92, 78, 54];
const DRESS_DARK: Rgb = [62, 52, 34];
const SHOE: Rgb = [42, 38, 40];
const FELT: Rgb = [40, 37, 43];
const FELT_LIT: Rgb = [58, 54, 63];
const FELT_DARK: Rgb = [22, 21, 25];
const BAND: Rgb = [74, 58, 36];
const GEM: Rgb = [58, 160, 84];
const GOLD: Rgb = [210, 172, 66];

/// The robe's folds: long soft pleats, some texels darker or paler.
fn robe(at: &At, across: i32) -> Rgb {
    let fold = hash(across, at.row() / 6, 0x3B1);
    let c = if fold > 0.7 { mix(ROBE, ROBE_LIT, 0.5) } else { mix(ROBE, ROBE_DARK, (0.55 - fold).max(0.0) * 1.3) };
    mix(c, ROBE_DARK, at.noise(0x3B2) * 0.2)
}

fn witch_face(row: i32, col: i32) -> Rgb {
    let side = col.min(7 - col);
    match (row, side) {
        (2, _) => mix(SKIN, SKIN_SHADE, 0.7),
        // Brows drawn together over the nose.
        (4, 1) | (5, 2) => BROW,
        (5, 1) => mix(SKIN, BROW, 0.35),
        (6, 1) => EYE_WHITE,
        (6, 2) => IRIS,
        (6, 3) => mix(SKIN, SKIN_SHADE, 0.7),
        // Bags under the eyes, hollow cheeks, a thin sour mouth.
        (7, 1..=2) => mix(SKIN, SKIN_SHADE, 0.75),
        (8, 1) => SKIN_SHADE,
        (9, 2) => [112, 74, 66],
        (9, _) => mix(SKIN, SKIN_SHADE, 0.6),
        _ => SKIN,
    }
}

fn witch_texel(at: &At) -> Option<Rgba> {
    let (row, col, depth) = (at.row(), at.col(), at.depth());
    let rows = at.size.y.round() as i32;
    let across = if at.side() { depth } else { col };
    let c = match (at.bone, at.cube) {
        (HEAD, _) => {
            if at.front() {
                witch_face(row, col)
            } else if at.bottom() {
                SKIN_SHADE
            } else if at.side() && depth == 3 && (5..=7).contains(&row) {
                // A crease for the ear.
                mix(SKIN, SKIN_SHADE, 0.8)
            } else if row >= rows - 2 && !at.top() {
                mix(SKIN, SKIN_SHADE, 0.5)
            } else {
                SKIN
            }
        }
        (NOSE, _) => {
            if at.front() {
                mix(SKIN_NOSE, SKIN, if row == 1 { 0.3 } else { 0.0 })
            } else {
                mix(SKIN_NOSE, SKIN_SHADE, if at.bottom() { 0.0 } else { 0.12 }).map(|v| (f32::from(v) * 0.86) as u8)
            }
        }
        (MOLE, _) => WART,
        (BRIM, _) => {
            if at.top() {
                // A stitched edge round the brim.
                if at.inset() == 0 || depth == 0 || depth == 9 { FELT_LIT } else { FELT }
            } else if at.bottom() {
                FELT_DARK
            } else {
                mix(FELT, FELT_LIT, if row == 0 { 0.7 } else { 0.1 })
            }
        }
        (HAT_LOW, _) => {
            if at.bottom() {
                FELT_DARK
            } else if at.top() {
                mix(FELT, FELT_LIT, 0.4)
            } else if at.front() && (2..=4).contains(&col) && row >= 1 {
                // The buckle: a green stone set in gold.
                if (row, col) == (2, 3) { GEM } else { GOLD }
            } else if row == 2 || row == 3 {
                mix(BAND, FELT_DARK, if row == 3 { 0.45 } else { 0.0 })
            } else {
                mix(FELT, FELT_LIT, hash(across, 1, 0x3B5) * 0.6)
            }
        }
        (HAT_HIGH | HAT_TIP, _) => {
            if at.bottom() {
                FELT_DARK
            } else if at.top() {
                FELT_LIT
            } else {
                // Creases where the point has slumped.
                let crease = at.bone == HAT_HIGH && (row + across) % 3 == 0;
                mix(FELT, if crease { FELT_DARK } else { FELT_LIT }, 0.45)
            }
        }
        (BODY, 0) => {
            // The dress under the robe, seen where the robe is open.
            if at.top() {
                SKIN_SHADE
            } else if at.bottom() {
                DRESS_DARK
            } else if at.front() && row == 0 && (2..=5).contains(&col) {
                SKIN_SHADE
            } else if at.front() && row == 2 && (3..=4).contains(&col) {
                GOLD
            } else {
                mix(DRESS, DRESS_DARK, if (across + row) % 3 == 0 { 0.6 } else { at.noise(0x3B3) * 0.3 })
            }
        }
        (BODY, _) => {
            if at.bottom() {
                return None;
            }
            if at.top() {
                // Only over the shoulders.
                if at.inset() > 0 {
                    return None;
                }
                ROBE_LIT
            } else {
                // Open at the throat, the nape and the foot.
                let open = at.back() && row == 0 && (2..=5).contains(&col)
                    || at.front()
                        && match row {
                            0 | 1 => (2..=5).contains(&col),
                            2..=4 | 17..=19 => (3..=4).contains(&col),
                            _ => false,
                        };
                if open {
                    return None;
                }
                let seam = at.front()
                    && match row {
                        0 | 1 => matches!(col, 1 | 6),
                        2..=4 | 17..=18 => matches!(col, 2 | 5),
                        _ => false,
                    };
                if seam || row == rows - 1 {
                    ROBE_LIT
                } else if at.front() && col == 3 && (5..17).contains(&row) {
                    ROBE_DARK
                } else if row == 11 || row == 12 {
                    // A cord round the waist, knotted in front.
                    if at.front() && matches!((row, col), (11 | 12, 4)) {
                        GOLD
                    } else if row == 11 {
                        BAND
                    } else {
                        ROBE_DARK
                    }
                } else {
                    robe(at, across + if at.side() { 9 } else { 0 })
                }
            }
        }
        (ARMS, _) => {
            // Which way a face of the turned arms looks is told by its net.
            let (face, x, y) = net_face(&W_ARMS[at.cube], at.texel);
            let end = at.cube < 2 && y >= 6 && !matches!(face, skins::Face::Down | skins::Face::Up);
            let meet = at.cube == 2 && (x == 3 || x == 4) && !matches!(face, skins::Face::West | skins::Face::East);
            if end || meet && x == 3 {
                ROBE_LIT
            } else if meet {
                ROBE_DARK
            } else {
                mix(ROBE, if hash(x, y / 3, 0x3B4) > 0.6 { ROBE_LIT } else { ROBE_DARK }, 0.35)
            }
        }
        _ => {
            if at.bottom() || row >= rows - 3 {
                // Pointed shoes with a buckle.
                if at.front() && row == rows - 3 && (1..=2).contains(&col) { GOLD } else { SHOE }
            } else if row % 3 == 1 {
                // Striped stockings.
                mix(DRESS, ROBE, 0.55)
            } else {
                mix(DRESS, DRESS_DARK, 0.2)
            }
        }
    };
    Some(speckle(c, at, 0.05))
}

/// Paints the witch's texture.
pub(super) fn paint(img: &mut Image) {
    paint_bones(img, WITCH_BONES, witch_texel);
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_model, assert_painted, assert_turn, held_at, mesh, opaque};
    use super::*;
    use crate::entity::equipment::Slot;
    use crate::entity::model::skins::Face;
    use crate::item::Item;
    use crate::potion::Potion;
    use glam::DVec3;

    fn witch() -> Mob {
        Mob::new(MobKind::Witch, DVec3::ZERO, 0.0)
    }

    /// `WitchModel.createBodyLayer` over `VillagerModel.createBodyModel`.
    #[test]
    fn the_witch_is_java_s_textured_model() {
        let sleeve = |x, mirror| ([x, -2.0, -2.0], [4.0, 8.0, 4.0], [44, 22], 0.0, mirror);
        let leg = |mirror| ([-2.0, 0.0, -2.0], [4.0, 12.0, 4.0], [0, 22], 0.0, mirror);
        assert_model(
            WITCH_BONES,
            &[
                (ROOT, ZERO, ZERO, &[([-4.0, -10.0, -4.0], [8.0, 10.0, 8.0], [0, 0], 0.0, false)]),
                (0, [0.0, -2.0, 0.0], ZERO, &[([-1.0, -1.0, -6.0], [2.0, 4.0, 2.0], [24, 0], 0.0, false)]),
                (1, [0.0, -2.0, 0.0], ZERO, &[([0.0, 3.0, -6.75], [1.0; 3], [0, 0], -0.25, false)]),
                (0, [-5.0, -10.03125, -5.0], ZERO, &[(ZERO, [10.0, 2.0, 10.0], [0, 64], 0.0, false)]),
                (
                    3,
                    [1.75, -4.0, 2.0],
                    [-0.052_359_88, 0.0, 0.026_179_94],
                    &[(ZERO, [7.0, 4.0, 7.0], [0, 76], 0.0, false)],
                ),
                (4, [1.75, -4.0, 2.0], [-0.104_719_76, 0.0, 0.052_359_88], &[(ZERO, [4.0; 3], [0, 87], 0.0, false)]),
                (
                    5,
                    [1.75, -2.0, 2.0],
                    [-0.209_439_51, 0.0, 0.104_719_76],
                    &[(ZERO, [1.0, 2.0, 1.0], [0, 95], 0.25, false)],
                ),
                (
                    ROOT,
                    ZERO,
                    ZERO,
                    &[
                        ([-4.0, 0.0, -3.0], [8.0, 12.0, 6.0], [16, 20], 0.0, false),
                        ([-4.0, 0.0, -3.0], [8.0, 20.0, 6.0], [0, 38], 0.5, false),
                    ],
                ),
                (
                    ROOT,
                    [0.0, 3.0, -1.0],
                    [-0.75, 0.0, 0.0],
                    &[
                        sleeve(-8.0, false),
                        sleeve(4.0, true),
                        ([-4.0, 2.0, -2.0], [8.0, 4.0, 4.0], [40, 38], 0.0, false),
                    ],
                ),
                (ROOT, [-2.0, 12.0, 0.0], ZERO, &[leg(false)]),
                (ROOT, [2.0, 12.0, 0.0], ZERO, &[leg(true)]),
            ],
        );
    }

    /// The witch's texture is whole but for the robe over it, which is open
    /// where Java's is: below, over all but the shoulders above, and at the
    /// throat, the nape and the foot.
    #[test]
    fn the_witch_s_robe_is_open_where_java_s_is() {
        assert_painted(skins::WITCH, WITCH_BONES, &[(BODY, 1, Face::Up)]);
        for (face, want) in [
            (Face::Down, 0.25),
            (Face::West, 1.0),
            (Face::North, 140.0 / 160.0),
            (Face::East, 1.0),
            (Face::South, 156.0 / 160.0),
        ] {
            let got = opaque(skins::WITCH, &W_BODY[1], face);
            assert!((got - want).abs() < 0.01, "{face:?}: {got}");
        }
    }

    /// `WitchModel.setupAnim`: the nose twitches by the witch's own pace,
    /// and lifts forward while she holds something; the legs take half a
    /// humanoid's stride.
    #[test]
    fn a_witch_s_nose_twitches_and_lifts_for_the_bottle() {
        let mut m = witch();
        m.uid = 14;
        // 100 ticks at 0.04 a tick.
        let p = pose(&m, 5.0);
        assert!(p.iter().all(|p| p.skin == skins::Skin::one(skins::WITCH)));
        assert_turn(&p[NOSE], [4f32.sin() * 4.5f32.to_radians(), 0.0, 4f32.cos() * 2.5f32.to_radians()]);
        assert!(p[NOSE].pivot.distance(Vec3::new(0.0, 26.0, 0.0)) < 1e-4);
        assert_ne!(pose(&m, 5.5)[NOSE].rot, p[NOSE].rot);
        m.show_witch_potion(Potion::from_id("healing"));
        let p = pose(&m, 5.0);
        assert_turn(&p[NOSE], [-0.9, 0.0, 4f32.cos() * 2.5f32.to_radians()]);
        assert!(p[NOSE].pivot.distance(Vec3::new(0.0, 23.0, 1.5)) < 1e-4);
        (m.limb_phase, m.limb_amp) = (0.0, 1.0);
        let p = pose(&m, 5.0);
        assert_turn(&p[RIGHT_LEG], [0.7, 0.0, 0.0]);
        assert_turn(&p[LEFT_LEG], [-0.7, 0.0, 0.0]);
    }

    /// `WitchItemLayer`: the potion she drinks hangs before her face from
    /// her nose; anything else lies in her folded arms.
    #[test]
    fn a_witch_drinks_from_her_nose_and_folds_her_arms_round_the_rest() {
        let mut m = witch();
        assert!(mesh(&m).held_items().is_empty());
        m.show_witch_potion(Potion::from_id("healing"));
        let out = mesh(&m);
        let [bottle] = out.held_items() else { panic!("one bottle") };
        assert_eq!(bottle.stack.item.as_potion(), Potion::from_id("healing"));
        assert_eq!(bottle.view.entity, Some("witch"));
        let mid = held_at(bottle, Vec3::splat(0.5));
        assert!(mid.x > 3.5 && mid.z.abs() < 2.0 && (16.0..28.0).contains(&mid.y), "{mid}");
        m.show_witch_potion(None);
        assert!(mesh(&m).held_items().is_empty());
        m.equipment.set(Slot::MainHand, Some(Stack::new(Item::STICK, 1)));
        let out = mesh(&m);
        let [stick] = out.held_items() else { panic!("one stick") };
        let mid = held_at(stick, Vec3::splat(0.5));
        assert!(mid.x > 3.0 && mid.z.abs() < 3.0 && (12.0..21.0).contains(&mid.y), "{mid}");
    }
}
