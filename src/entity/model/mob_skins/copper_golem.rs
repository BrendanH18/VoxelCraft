//! v1.14 Track 10: the copper golem on Java 26.4.1's textured
//! `CopperGolemModel` (64 × 64): a wide head with its nose and lightning
//! rod on a small barrel of a body, in a texture for each of its four
//! weathering stages. Its eyes are drawn once more, bright, by
//! `CopperGolemRenderer`'s `LivingEntityEmissiveLayer` (hidden, unlike a
//! spider's, while it is invisible).
//!
//! It moves by `CopperGolemAnimation`'s keyframes (numbers only,
//! `keyframe_defs/copper_golem.rs`): the walk with and without an item,
//! the head's spin while it idles, and the four ways it reaches into a
//! chest. Its item sits in its right hand (`translateToHand`), and
//! `BlockDecorationLayer` stands the block it was given on its rod.

use std::f32::consts::{FRAC_PI_2, PI};

use glam::Mat4;

use super::super::keyframes::{Anim, Pos, Rot, Scale, c, ch, l};
use super::super::rig::{Bone, ROOT, Rig, bone, jtex, jtexg};
use super::*;

const ZERO: [f32; 3] = [0.0; 3];
const BODY: usize = 0;
pub(in crate::entity::model) const HEAD: usize = 1;
const RIGHT_LEG: usize = 2;
const LEFT_LEG: usize = 3;
const RIGHT_ARM: usize = 4;
const LEFT_ARM: usize = 5;
#[cfg(test)]
const EYES: usize = 6;

static G_BODY: &[Cuboid] = &[jtex([-4.0, -6.0, -3.0], [8.0, 6.0, 6.0], [0, 15])];
/// The head, the nose, the rod and its bulb.
static G_HEAD: &[Cuboid] = &[
    jtexg([-4.0, -5.0, -5.0], [8.0, 5.0, 10.0], 0.015, [0, 0]),
    jtex([-1.0, -2.0, -6.0], [2.0, 3.0, 2.0], [56, 0]),
    jtexg([-1.0, -9.0, -1.0], [2.0, 4.0, 2.0], -0.015, [37, 8]),
    jtexg([-2.0, -13.0, -2.0], [4.0, 4.0, 4.0], -0.015, [37, 0]),
];
static G_RIGHT_ARM: &[Cuboid] = &[jtex([-3.0, -1.0, -2.0], [3.0, 10.0, 4.0], [36, 16])];
static G_LEFT_ARM: &[Cuboid] = &[jtex([0.0, -1.0, -2.0], [3.0, 10.0, 4.0], [50, 16])];
static G_RIGHT_LEG: &[Cuboid] = &[jtex([-4.0, 0.0, -2.0], [4.0, 5.0, 4.0], [0, 27])];
static G_LEFT_LEG: &[Cuboid] = &[jtex([0.0, 0.0, -2.0], [4.0, 5.0, 4.0], [16, 27])];
/// The head again for the eyes layer, a hair larger so it wins the depth
/// test.
pub(in crate::entity::model) static EYE_BOXES: &[Cuboid] = &[jtexg([-4.0, -5.0, -5.0], [8.0, 5.0, 10.0], 0.03, [0, 0])];

/// `CopperGolemModel.createBodyLayer` (the mesh moved 24 pixels down): the
/// body with the head and arms hanging from it, and the legs.
pub(in crate::entity::model) static BONES: &[Bone] = &[
    bone(G_BODY, ROOT, [0.0, 19.0, 0.0], ZERO),
    bone(G_HEAD, BODY as u8, [0.0, -6.0, 0.0], ZERO),
    bone(G_RIGHT_LEG, ROOT, [0.0, 19.0, 0.0], ZERO),
    bone(G_LEFT_LEG, ROOT, [0.0, 19.0, 0.0], ZERO),
    bone(G_RIGHT_ARM, BODY as u8, [-4.0, -6.0, 0.0], ZERO),
    bone(G_LEFT_ARM, BODY as u8, [4.0, -6.0, 0.0], ZERO),
    bone(EYE_BOXES, HEAD as u8, ZERO, ZERO),
];

#[rustfmt::skip]
mod keys {
    use super::*;
    include!("../keyframe_defs/copper_golem.rs");
}

/// `CopperGolemModel.setupAnim`.
pub(in crate::entity::model) fn pose(m: &Mob, alpha: f32) -> Parts {
    let Some(s) = &m.copper_golem else { return Parts::new() };
    let mut r = Rig::new(BONES);
    r.look(HEAD, m);
    if s.cargo.is_none() {
        keys::WALK.apply_walk(&mut r, m.limb_phase, m.limb_amp, 2.0, 2.5);
    } else {
        keys::WALK_ITEM.apply_walk(&mut r, m.limb_phase, m.limb_amp, 2.0, 2.5);
        // `poseHeldItemArmsIfStill`.
        let [x, y, z] = r.rot[RIGHT_ARM];
        r.rot[RIGHT_ARM] = [x.min(-0.872_664_63), y.min(-0.113_446_4), z.min(-0.064_577_185)];
        let [x, y, z] = r.rot[LEFT_ARM];
        r.rot[LEFT_ARM] = [x.min(-0.872_664_63), y.max(0.113_446_4), z.max(0.064_577_185)];
    }
    // Both counters are 1 on the tick their `AnimationState` starts.
    let since = |ticks: u8| f32::from(ticks) - 1.0 + alpha;
    match s.pose {
        0 if s.spin_ticks > 0 => keys::IDLE.apply(&mut r, since(s.spin_ticks)),
        0 => {}
        // `GETTING_ITEM`, `GETTING_NO_ITEM`, `DROPPING_ITEM` and
        // `DROPPING_NO_ITEM`.
        pose => {
            let reach = [&keys::NOITEM_GET, &keys::NOITEM_NOGET, &keys::ITEM_DROP, &keys::ITEM_NODROP];
            reach[usize::from(pose - 1).min(3)].apply(&mut r, since(s.interaction_ticks.max(1)));
        }
    }
    let stage = s.stage as Tex;
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(skins::COPPER_GOLEM + stage));
    let eyes = p.len() - 1;
    p.data[eyes].skin = skins::Skin::one(skins::COPPER_GOLEM_EYES + stage);
    p
}

/// `ItemInHandLayer` on `CopperGolemModel.translateToHand`: idle, the item
/// turned a quarter about y and an eighth of a block forward; reaching
/// into a chest, held smaller in the fist. A statue shows its own pose.
/// `BlockDecorationLayer` puts the block on the rod upside down in
/// Java's frame, so right way up.
pub(super) fn held(
    m: &Mob,
    posed: &Parts,
    origin: Vec3,
    body: Quat,
    scale: f32,
    light: ([u8; 4], u8),
    out: &mut EntityMesh,
) {
    let Some(s) = &m.copper_golem else { return };
    if let (Some(stack), Some(arm)) = (s.cargo, posed.get(RIGHT_ARM)) {
        let frame = java_frame(arm, origin, body, scale);
        let hand = if s.pose == 0 {
            frame * Mat4::from_rotation_y(-FRAC_PI_2) * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.125))
        } else {
            frame * Mat4::from_scale(Vec3::splat(0.55)) * Mat4::from_translation(Vec3::new(-0.125, 0.3125, -0.1875))
        };
        let view = crate::resource_pack::models::View::new(
            crate::resource_pack::models::DisplayContext::ThirdPersonRightHand,
            crate::resource_pack::models::Holder::Living,
        )
        .of("copper_golem");
        let _view = crate::resource_pack::models::enter(view);
        let statue = crate::world::copper_golem_statue::item_model(stack);
        let tint = crate::inventory::components::icon_tint(&stack);
        let light = (f32::from(light.0[0]) / 255.0, f32::from(light.1) / 255.0);
        out.push_held(crate::entity::player_model::held_item(stack, in_hand(hand), light, statue, None, tint, view));
    }
    if let (Some(block), Some(head)) = (s.antenna.and_then(|a| a.item.block()), posed.get(HEAD)) {
        push_block(block, java_frame(head, origin, body, scale) * antenna_layer(), light, out);
    }
}

/// `applyBlockOnAntennaTransform`, then `BlockDecorationLayer`'s centring
/// and half turn.
fn antenna_layer() -> Mat4 {
    Mat4::from_translation(Vec3::new(0.0, -1.75, 0.0))
        * Mat4::from_translation(Vec3::new(-0.5, 0.0, -0.5))
        * Mat4::from_translation(Vec3::splat(0.5))
        * Mat4::from_rotation_z(PI)
        * Mat4::from_translation(Vec3::splat(-0.5))
}

// ------------------------------------------------------------------- art

/// A weathering stage's metal: its plates, their lit and shadowed tones,
/// the patches of the next stage (or what is left of the last), how much
/// of the surface they cover and the eyes.
struct Metal {
    plate: Rgb,
    lit: Rgb,
    dark: Rgb,
    deep: Rgb,
    patch: Rgb,
    cover: f32,
    eye: [Rgb; 2],
}

const METALS: [Metal; 4] = [
    Metal {
        plate: [194, 108, 80],
        lit: [226, 140, 110],
        dark: [150, 78, 54],
        deep: [98, 44, 28],
        patch: [208, 122, 92],
        cover: 0.25,
        eye: [[255, 246, 214], [255, 206, 126]],
    },
    Metal {
        plate: [168, 124, 104],
        lit: [198, 150, 126],
        dark: [124, 94, 78],
        deep: [82, 66, 52],
        patch: [124, 136, 106],
        cover: 0.3,
        eye: [[255, 226, 166], [238, 168, 92]],
    },
    Metal {
        plate: [106, 150, 114],
        lit: [130, 182, 140],
        dark: [76, 112, 88],
        deep: [56, 70, 60],
        patch: [142, 124, 88],
        cover: 0.2,
        eye: [[250, 206, 134], [224, 158, 78]],
    },
    Metal {
        plate: [84, 164, 134],
        lit: [112, 196, 160],
        dark: [58, 122, 102],
        deep: [40, 82, 70],
        patch: [66, 142, 124],
        cover: 0.3,
        eye: [[238, 184, 104], [204, 142, 62]],
    },
];

/// Whether the head's front shows an eye at this texel, and whether it is
/// the lit corner of one.
fn eye(at: &At) -> Option<bool> {
    let (row, col) = (at.row(), at.col());
    let eye = at.front() && matches!(row, 1 | 2) && matches!(col, 1 | 2 | 5 | 6);
    eye.then_some(row == 1 && matches!(col, 1 | 6))
}

fn metal_texel(k: &Metal, at: &At) -> Rgba {
    let (row, col, depth) = (at.row(), at.col(), at.depth());
    let rows = at.size.y.round() as i32;
    let [x, y] = at.texel;
    // Tarnish in small blotches, thickest low down and in the corners.
    let blotch = hash(x.div_euclid(2), y.div_euclid(2), 0xC09) * 0.7 + at.noise(0xC0A) * 0.3;
    let low = if at.top() { 0.0 } else { row as f32 / rows as f32 * 0.12 };
    let base = if blotch < k.cover + low { mix(k.plate, k.patch, 0.85) } else { k.plate };
    let c = match (at.bone, at.cube) {
        (HEAD, 0) => {
            if at.top() {
                // The lid: a lit rim round a plate, dark about the rod.
                let rim = at.inset() == 0 || depth == 0 || depth == 9;
                let socket = (2..=5).contains(&col) && (3..=6).contains(&depth);
                if rim {
                    k.lit
                } else if socket {
                    k.dark
                } else {
                    mix(base, k.lit, 0.45)
                }
            } else if at.bottom() {
                k.deep
            } else if at.front() {
                // The visor: the eyes sit in a dark band under the brow.
                match (row, col) {
                    (0, _) => mix(base, k.dark, 0.35),
                    (1..=2, 0 | 7) => mix(k.dark, k.plate, 0.35),
                    (1..=2, _) => k.deep,
                    (3, _) => mix(k.dark, k.deep, 0.25),
                    _ => mix(base, k.dark, 0.2),
                }
            } else {
                let seam = at.side() && depth == 5 || at.back() && (col == 3 || col == 4) && row > 1;
                let rivet = at.side() && matches!((row, depth), (1, 1 | 8)) || at.back() && row == 1 && at.inset() == 1;
                if rivet {
                    k.lit
                } else if row == rows - 1 || seam {
                    k.dark
                } else if row == 0 {
                    k.lit
                } else {
                    base
                }
            }
        }
        (HEAD, 1) => {
            if at.top() {
                k.lit
            } else if at.bottom() {
                k.deep
            } else {
                mix(base, if row == 0 { k.lit } else { k.dark }, if row == 2 { 0.5 } else { 0.25 })
            }
        }
        (HEAD, 2) => mix(k.dark, k.plate, if row % 2 == 0 { 0.9 } else { 0.35 }),
        (HEAD, _) => {
            if at.top() || row == 0 {
                k.lit
            } else if at.bottom() || row == 3 {
                mix(k.dark, k.plate, 0.45)
            } else {
                mix(base, k.lit, if col.min(depth) == 1 { 0.5 } else { 0.15 })
            }
        }
        (BODY, _) => {
            if at.top() || at.bottom() {
                k.deep
            } else if at.front() && (2..=5).contains(&col) && (2..=4).contains(&row) {
                // A panel let into the belly, riveted at its corners.
                let corner = matches!(col, 2 | 5) && matches!(row, 2 | 4);
                if corner { k.lit } else { mix(base, k.dark, 0.45) }
            } else if row == 0 {
                k.lit
            } else if row == rows - 1 {
                k.dark
            } else if at.back() && (col == 3 || col == 4) {
                mix(base, k.dark, 0.6)
            } else {
                base
            }
        }
        (RIGHT_ARM | LEFT_ARM, _) => {
            // The side against the body is always in its shade.
            let inner = at.side() && (at.n.x > 0.0) == (at.bone == RIGHT_ARM);
            if at.top() {
                k.lit
            } else if inner {
                k.deep
            } else if at.bottom() {
                mix(k.dark, k.plate, 0.6)
            } else if row == 2 || row == 6 {
                // Shoulder and wrist bands.
                k.dark
            } else if row == 0 || row == 7 {
                mix(base, k.lit, 0.75)
            } else if row == rows - 1 {
                mix(base, k.dark, 0.5)
            } else {
                base
            }
        }
        _ => {
            if at.top() || at.bottom() {
                k.deep
            } else if row >= rows - 2 {
                // Heavy feet.
                mix(k.dark, k.deep, if row == rows - 1 { 0.4 } else { 0.0 })
            } else if row == 0 {
                mix(base, k.deep, 0.35)
            } else {
                base
            }
        }
    };
    speckle(c, at, 0.035)
}

/// Paints a stage's texture or its eyes.
pub(super) fn paint(t: Tex, img: &mut Image) {
    if t < skins::COPPER_GOLEM_EYES {
        let k = &METALS[usize::from(t - skins::COPPER_GOLEM)];
        paint_bones(img, BONES, |at| {
            // Under the bright layer the eyes are there too, unlit.
            Some(match eye(at).filter(|_| (at.bone, at.cube) == (HEAD, 0)) {
                Some(lit) => shade(k.eye[usize::from(!lit)], 0.82),
                None => metal_texel(k, at),
            })
        });
    } else {
        let k = &METALS[usize::from(t - skins::COPPER_GOLEM_EYES)];
        paint_bones(img, &BONES[..2], |at| {
            let lit = eye(at).filter(|_| (at.bone, at.cube) == (HEAD, 0))?;
            Some(shade(k.eye[usize::from(!lit)], 1.0))
        });
    }
}
