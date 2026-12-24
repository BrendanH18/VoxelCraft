//! v1.14 Track 10: the vex on Java 26.4.1's textured `VexModel` (32 × 32):
//! a sprite with a ragged tail of a body and two thin wings that never stop
//! beating. `VexRenderer` lights it at block light 15 and gives it a red,
//! glaring texture while it charges. Its iron sword is held at just over
//! half size (`VexModel.translateToHand`). Java draws it with
//! `entityTranslucent`, its tail partly see-through: that box is blended
//! ([`sheer`](super::sheer), v1.14 Track 19).

use std::f32::consts::PI;

use glam::Mat4;

use super::super::rig::{Bone, ROOT, Rig, bone, jtex, jtexg};
use super::*;

const BODY: usize = 0;
const HEAD: usize = 1;
const RIGHT_ARM: usize = 2;
const LEFT_ARM: usize = 3;
const LEFT_WING: usize = 4;
const RIGHT_WING: usize = 5;
const ZERO: [f32; 3] = [0.0; 3];

static V_HEAD: &[Cuboid] = &[jtex([-2.5, -5.0, -2.5], [5.0, 5.0, 5.0], [0, 0])];
pub(super) static V_BODY: &[Cuboid] =
    &[jtex([-1.5, 0.0, -1.0], [3.0, 4.0, 2.0], [0, 10]), jtexg([-1.5, 1.0, -1.0], [3.0, 5.0, 2.0], -0.2, [0, 16])];
static V_RIGHT_ARM: &[Cuboid] = &[jtexg([-1.25, -0.5, -1.0], [2.0, 4.0, 2.0], -0.1, [23, 0])];
static V_LEFT_ARM: &[Cuboid] = &[jtexg([-0.75, -0.5, -1.0], [2.0, 4.0, 2.0], -0.1, [23, 6])];
static V_LEFT_WING: &[Cuboid] = &[jtex(ZERO, [0.0, 5.0, 8.0], [16, 14]).mirrored()];
static V_RIGHT_WING: &[Cuboid] = &[jtex(ZERO, [0.0, 5.0, 8.0], [16, 14])];

/// `VexModel.createBodyLayer` (its root part raised 2.5 pixels).
pub(in crate::entity::model) static VEX_BONES: &[Bone] = &[
    bone(V_BODY, ROOT, [0.0, 17.5, 0.0], ZERO),
    bone(V_HEAD, ROOT, [0.0, 17.5, 0.0], ZERO),
    bone(V_RIGHT_ARM, BODY as u8, [-1.75, 0.25, 0.0], ZERO),
    bone(V_LEFT_ARM, BODY as u8, [1.75, 0.25, 0.0], ZERO),
    bone(V_LEFT_WING, BODY as u8, [0.5, 1.0, 1.0], ZERO),
    bone(V_RIGHT_WING, BODY as u8, [-0.5, 1.0, 1.0], ZERO),
];

/// `VexModel.setupAnim`.
pub(in crate::entity::model) fn pose(m: &Mob, time: f32) -> Parts {
    let age = age_ticks(time);
    let charging = m.illager.as_deref().is_some_and(|s| s.charging);
    let mut r = Rig::new(VEX_BONES);
    r.look(HEAD, m);
    let bob = (age * 5.5f32.to_radians()).cos() * 0.1;
    r.z_rot(RIGHT_ARM, PI / 5.0 + bob);
    r.z_rot(LEFT_ARM, -(PI / 5.0 + bob));
    if charging {
        let reach = 0.471_238_88 + bob;
        if m.main_hand().is_some() {
            // The sword arm thrust up and over.
            r.rot[RIGHT_ARM] = [PI * 7.0 / 6.0, PI / 12.0, -reach];
        } else {
            r.rot[RIGHT_ARM] = [-1.221_730_5, PI / 12.0, -reach];
            r.rot[LEFT_ARM] = [-1.221_730_5, -PI / 12.0, reach];
        }
    } else {
        r.x_rot(BODY, PI / 20.0);
    }
    let beat = 1.099_557_4 + (age * 45.836_624f32.to_radians()).cos() * 16.2f32.to_radians();
    r.rot[LEFT_WING] = [0.471_238_88, beat, -0.471_238_88];
    r.rot[RIGHT_WING] = [0.471_238_88, -beat, 0.471_238_88];
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(if charging { skins::VEX_CHARGING } else { skins::VEX }));
    p
}

/// `ItemInHandLayer` on `VexModel.translateToHand`.
pub(super) fn held(
    m: &Mob,
    posed: &Parts,
    origin: Vec3,
    body: Quat,
    scale: f32,
    light: ([u8; 4], u8),
    out: &mut EntityMesh,
) {
    let Some(stack) = m.main_hand().filter(|_| m.kind == MobKind::Vex) else { return };
    let hand = java_frame(&posed[RIGHT_ARM], origin, body, scale)
        * Mat4::from_scale(Vec3::splat(0.55))
        * Mat4::from_translation(Vec3::new(0.046_875, -0.156_25, 0.078_125));
    let light = (f32::from(light.0[0]) / 255.0, f32::from(light.1) / 255.0);
    let view = crate::resource_pack::models::View::new(
        crate::resource_pack::models::DisplayContext::ThirdPersonRightHand,
        crate::resource_pack::models::Holder::Living,
    );
    out.push_held(crate::entity::player_model::held_item(stack, in_hand(hand), light, None, None, None, view));
}

// ------------------------------------------------------------------- art

const HIDE: Rgb = [152, 176, 200];
const HIDE_LIT: Rgb = [186, 206, 224];
const HIDE_DARK: Rgb = [108, 130, 156];
const HOLLOW: Rgb = [46, 60, 88];
const GLARE: Rgb = [238, 246, 252];
const WING: Rgb = [232, 240, 247];
const VEIN: Rgb = [172, 194, 216];
/// The charge's fury, spreading from the face.
const FURY: Rgb = [214, 74, 84];
const FURY_DARK: Rgb = [112, 26, 40];
const EMBER: Rgb = [255, 226, 168];

/// The face, five texels square: slanted brows, narrow eyes in their
/// hollows and a grinning mouth.
fn face(row: i32, col: i32, charging: bool) -> Rgb {
    let side = col.min(4 - col);
    let (hollow, glare) = if charging { (FURY_DARK, EMBER) } else { (HOLLOW, GLARE) };
    match (row, side) {
        (0, _) => HIDE_LIT,
        (1, 0) => hollow,
        (1, 1) => mix(HIDE, hollow, 0.45),
        (2, 0) => mix(HIDE, hollow, 0.55),
        (2, 1) => glare,
        (2, 2) => HIDE_DARK,
        (3, 1) => HIDE_DARK,
        (4, 1) => hollow,
        (4, 2) => {
            if charging {
                EMBER
            } else {
                mix(hollow, GLARE, 0.55)
            }
        }
        _ => HIDE,
    }
}

fn texel(charging: bool, at: &At) -> Option<Rgba> {
    let (row, col, depth) = (at.row(), at.col(), at.depth());
    let rows = at.size.y.round() as i32;
    let mut tail = 255;
    let c = match (at.bone, at.cube) {
        (HEAD, _) => {
            if at.front() {
                face(row, col, charging)
            } else if at.top() {
                mix(HIDE, HIDE_LIT, if col == 2 { 0.9 } else { 0.3 })
            } else if at.bottom() {
                HIDE_DARK
            } else if at.side() && row == 2 && depth == 2 {
                // A slit of an ear.
                HOLLOW
            } else {
                mix(HIDE, HIDE_DARK, if row >= 3 { 0.6 } else { 0.25 })
            }
        }
        (BODY, 0) => {
            if at.bottom() || row == rows - 1 && (at.side() && depth == 0 || !at.side() && col == 1) {
                return None;
            }
            if at.top() { HIDE_DARK } else { mix(HIDE_LIT, HIDE_DARK, 0.25 + row as f32 * 0.2) }
        }
        (BODY, _) => {
            // The tail's hem is torn.
            if at.top() || at.bottom() || row == rows - 1 && (at.side() && depth == 1 || !at.side() && col == 0) {
                return None;
            }
            tail = 160;
            mix(HIDE_DARK, HOLLOW, 0.1 + row as f32 * 0.09)
        }
        (LEFT_WING | RIGHT_WING, _) => {
            // One side of each wing is drawn on, the other clear, so the
            // same picture shows from both.
            let (face, x, y) = net_face(&V_RIGHT_WING[0], at.texel);
            if face != skins::Face::West {
                return None;
            }
            // From the shoulder (x 7) out to a rounded tip, an upper and a
            // lower lobe with a notch between them.
            let out = 7 - x;
            let wing = match y {
                0 => (2..=6).contains(&out),
                1 => (0..=7).contains(&out),
                2 => (0..=5).contains(&out),
                3 => (1..=4).contains(&out),
                _ => (2..=3).contains(&out),
            };
            if !wing {
                return None;
            }
            if y == 1 || y + out == 6 && out > 2 { VEIN } else { WING }
        }
        // The arms, pale at the shoulder and dark at the claws.
        _ => {
            let inner = at.side() && (at.n.x > 0.0) == (at.bone == RIGHT_ARM);
            if at.top() {
                HIDE_LIT
            } else if at.bottom() || row == rows - 1 {
                mix(HIDE_DARK, HOLLOW, 0.35)
            } else {
                mix(HIDE, HIDE_DARK, if inner { 0.8 } else { row as f32 * 0.2 })
            }
        }
    };
    // Charging, red spreads in streaks from the face over the head and
    // down the body; the arms and wings stay pale.
    let c = if charging && matches!(at.bone, HEAD | BODY) && c != EMBER {
        let near = if at.bone == HEAD {
            if at.front() { 0.72 } else { 0.62 - depth as f32 * 0.12 }
        } else {
            0.42 - row as f32 * 0.05
        };
        let streak = at.noise(0x7E) < 0.75;
        mix(c, FURY, if streak { near.max(0.0) } else { near.max(0.0) * 0.3 })
    } else {
        c
    };
    Some(sheer_texel(speckle(c, at, 0.03), tail))
}

/// Paints the vex, calm or charging.
pub(super) fn paint(t: Tex, img: &mut Image) {
    paint_bones(img, VEX_BONES, |at| texel(t == skins::VEX_CHARGING, at));
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_model, assert_painted, assert_turn, held_at, mesh, opaque};
    use super::*;
    use crate::entity::equipment::Slot;
    use crate::entity::model::skins::Face;
    use crate::inventory::Stack;
    use crate::item::{Item, Tier, ToolKind};
    use glam::DVec3;

    fn vex(charging: bool) -> Mob {
        let mut m = Mob::new(MobKind::Vex, DVec3::ZERO, 0.0);
        m.equipment.set(Slot::MainHand, None);
        m.illager.as_mut().unwrap().charging = charging;
        m
    }

    /// `VexModel.createBodyLayer` under its root's 2.5-pixel rise.
    #[test]
    fn the_vex_is_java_s_textured_model() {
        let wing = |mirror| (ZERO, [0.0, 5.0, 8.0], [16, 14], 0.0, mirror);
        assert_model(
            VEX_BONES,
            &[
                (
                    ROOT,
                    [0.0, 17.5, 0.0],
                    ZERO,
                    &[
                        ([-1.5, 0.0, -1.0], [3.0, 4.0, 2.0], [0, 10], 0.0, false),
                        ([-1.5, 1.0, -1.0], [3.0, 5.0, 2.0], [0, 16], -0.2, false),
                    ],
                ),
                (ROOT, [0.0, 17.5, 0.0], ZERO, &[([-2.5, -5.0, -2.5], [5.0; 3], [0, 0], 0.0, false)]),
                (0, [-1.75, 0.25, 0.0], ZERO, &[([-1.25, -0.5, -1.0], [2.0, 4.0, 2.0], [23, 0], -0.1, false)]),
                (0, [1.75, 0.25, 0.0], ZERO, &[([-0.75, -0.5, -1.0], [2.0, 4.0, 2.0], [23, 6], -0.1, false)]),
                (0, [0.5, 1.0, 1.0], ZERO, &[wing(true)]),
                (0, [-0.5, 1.0, 1.0], ZERO, &[wing(false)]),
            ],
        );
    }

    /// Both textures are clear where Java's are: under the body, at the
    /// tail's ends, and all but the 25 texels of a wing's one drawn side.
    #[test]
    fn vex_textures_are_clear_where_java_s_are() {
        for t in [skins::VEX, skins::VEX_CHARGING] {
            assert_painted(
                t,
                VEX_BONES,
                &[
                    (BODY, 0, Face::Up),
                    (BODY, 1, Face::Down),
                    (BODY, 1, Face::Up),
                    (LEFT_WING, 0, Face::East),
                    (RIGHT_WING, 0, Face::East),
                ],
            );
            assert_eq!(opaque(t, &V_RIGHT_WING[0], Face::West), 25.0 / 40.0);
            for face in [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South] {
                assert_eq!(opaque(t, &V_HEAD[0], face), 1.0);
                assert_eq!(opaque(t, &V_RIGHT_ARM[0], face), 1.0);
            }
        }
    }

    /// `VexModel.setupAnim`: calm it leans forward with its arms out;
    /// charging it straightens in its red skin, both hands forward, or the
    /// sword arm thrown up and over. The wings never stop.
    #[test]
    fn a_vex_reddens_and_raises_its_arms_to_charge() {
        let calm = pose(&vex(false), 0.0);
        assert!(calm.iter().all(|p| p.skin == skins::Skin::one(skins::VEX)));
        assert_turn(&calm[BODY], [PI / 20.0, 0.0, 0.0]);
        let on_body = |p: &Parts, i: usize| Part { rot: p[BODY].rot.inverse() * p[i].rot, ..p[i] };
        // `cos(0) * 0.1` of bob.
        assert_turn(&on_body(&calm, RIGHT_ARM), [0.0, 0.0, PI / 5.0 + 0.1]);
        assert_turn(&on_body(&calm, LEFT_ARM), [0.0, 0.0, -PI / 5.0 - 0.1]);
        let beat = 1.099_557_4 + 16.2f32.to_radians();
        assert_turn(&on_body(&calm, LEFT_WING), [0.471_238_88, beat, -0.471_238_88]);
        assert_turn(&on_body(&calm, RIGHT_WING), [0.471_238_88, -beat, 0.471_238_88]);
        assert_ne!(pose(&vex(false), 0.1)[LEFT_WING].rot, calm[LEFT_WING].rot);
        let mut m = vex(true);
        let bare = pose(&m, 0.0);
        assert!(bare.iter().all(|p| p.skin == skins::Skin::one(skins::VEX_CHARGING)));
        assert_turn(&bare[BODY], ZERO);
        assert_turn(&bare[RIGHT_ARM], [-1.221_730_5, PI / 12.0, -0.471_238_88 - 0.1]);
        assert_turn(&bare[LEFT_ARM], [-1.221_730_5, -PI / 12.0, 0.471_238_88 + 0.1]);
        m.equipment.set(Slot::MainHand, Some(Stack::new(Item::tool(ToolKind::Sword, Tier::Iron), 1)));
        let armed = pose(&m, 0.0);
        assert_turn(&armed[RIGHT_ARM], [PI * 7.0 / 6.0, PI / 12.0, -0.471_238_88 - 0.1]);
        assert_turn(&armed[LEFT_ARM], [0.0, 0.0, -PI / 5.0 - 0.1]);
    }

    /// `VexRenderer.getBlockLightLevel` is 15, `VexModel.translateToHand`
    /// holds the sword at 0.55.
    #[test]
    fn a_vex_is_lit_from_within_and_holds_a_small_sword() {
        let mut m = vex(false);
        (m.sky_light, m.block_light) = (0.0, 0.0);
        let out = mesh(&m);
        assert!(out.held_items().is_empty());
        assert!(out.skinned().iter().all(|b| b.light[1] == 255 && b.light[3] == 0));
        let sword = Stack::new(Item::tool(ToolKind::Sword, Tier::Iron), 1);
        m.equipment.set(Slot::MainHand, Some(sword));
        let out = mesh(&m);
        let [held] = out.held_items() else { panic!("one sword") };
        assert_eq!(held.block_light, 1.0);
        // A pillager's hand holds the same sword at the illagers' 0.9375.
        let mut p = Mob::new(MobKind::Pillager, DVec3::ZERO, 0.0);
        p.equipment.set(Slot::MainHand, Some(sword));
        let full = mesh(&p);
        let size = |i: &HeldItemModel| i.transform.x_axis.truncate().length();
        assert!((size(held) / size(&full.held_items()[0]) - 0.55 / 0.9375).abs() < 1e-3);
        let mid = held_at(held, Vec3::splat(0.5));
        assert!(mid.z < 0.0 && mid.length() < 16.0, "in the right hand: {mid}");
    }
}
