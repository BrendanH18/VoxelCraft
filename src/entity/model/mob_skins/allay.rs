//! v1.14 Track 12: the allay on Java 26.4.1's `AllayModel` (32 × 32),
//! textured, posed by `AllayModel.setupAnim`, and the item it holds
//! (`ItemInHandLayer`). Java draws it with `entityTranslucent`, its robe
//! and the tips of its wings partly see-through: those boxes are blended
//! ([`sheer`](super::sheer), v1.14 Track 19), the solid ones are cutouts like any mob's.
//! It is drawn at block light 15, as `AllayRenderer.getBlockLightLevel`.

use std::f32::consts::{FRAC_PI_4, PI};

use super::super::rig::{Bone, ROOT, Rig, bone, jtex, jtexg};
use super::brush::{ink, lock, round};
use super::*;
use crate::entity::mob_anim::lerp;
use skins::{Face, land_air as la};

const ZERO: [f32; 3] = [0.0; 3];
const THE_ROOT: usize = 0;
const HEAD: usize = 1;
const BODY: usize = 2;
const RIGHT_ARM: usize = 3;
const LEFT_ARM: usize = 4;
const RIGHT_WING: usize = 5;
const LEFT_WING: usize = 6;
/// The body in the posed model's parts (the root has no box).
const TORSO: usize = 1;

/// The body, then the robe under it.
pub(super) static TORSO_BOXES: &[Cuboid] =
    &[jtex([-1.5, 0.0, -1.0], [3.0, 4.0, 2.0], [0, 10]), jtexg([-1.5, 0.0, -1.0], [3.0, 5.0, 2.0], -0.2, [0, 16])];
pub(super) static WING: &[Cuboid] = &[jtex([0.0, 1.0, 0.0], [0.0, 5.0, 8.0], [16, 14])];

/// `AllayModel.createBodyLayer`.
pub(in crate::entity::model) static BONES: &[Bone] = &[
    bone(&[], ROOT, [0.0, 23.5, 0.0], ZERO),
    bone(&[jtex([-2.5, -5.0, -2.5], [5.0; 3], [0, 0])], 0, [0.0, -3.99, 0.0], ZERO),
    bone(TORSO_BOXES, 0, [0.0, -4.0, 0.0], ZERO),
    bone(&[jtexg([-0.75, -0.5, -1.0], [1.0, 4.0, 2.0], -0.01, [23, 0])], BODY as u8, [-1.75, 0.5, 0.0], ZERO),
    bone(&[jtexg([-0.25, -0.5, -1.0], [1.0, 4.0, 2.0], -0.01, [23, 6])], BODY as u8, [1.75, 0.5, 0.0], ZERO),
    bone(WING, BODY as u8, [-0.5, 0.0, 0.6], ZERO),
    bone(WING, BODY as u8, [0.5, 0.0, 0.6], ZERO),
];

/// How far it flies (0 idle, 1 at full speed) and holds its arms out.
fn reach(m: &Mob, alpha: f32) -> (f32, f32) {
    let flying = (m.limb_amp / 0.3).min(1.0);
    let holding = lerp(alpha, m.anim.o_hold, m.anim.hold) / 5.0;
    (flying, holding * lerp(flying, -PI / 3.0, -1.134_464))
}

/// `AllayModel.setupAnim`. The wings beat on `cos(ageInTicks * 20 degrees +
/// walk position) * 0.15 pi` plus the walk speed, tipped back while idle;
/// flying the body leans forward 45 degrees; idle, it bobs a quarter pixel
/// and its arms hang 25 degrees out, swaying; holding an item
/// (`holdingAnimationProgress`, over 5 ticks) the arms reach forward.
/// Dancing, it sways 16 degrees with its head tilting, and spins two turns
/// over the first 15 of every 55 ticks (`Allay.tick`'s state).
pub(in crate::entity::model) fn allay(m: &Mob, time: f32, alpha: f32) -> Parts {
    let mut r = Rig::new(BONES);
    let age = age_ticks(time);
    let (pos, speed) = (m.limb_phase, m.limb_amp);
    let flap = ((age * 20.0).to_radians() + pos).cos() * PI * 0.15 + speed;
    let bob = (age * 9.0).to_radians();
    let (flying, arm_x) = reach(m, alpha);
    let idle = 1.0 - flying;
    let holding = lerp(alpha, m.anim.o_hold, m.anim.hold) / 5.0;
    if m.allay.as_ref().is_some_and(|s| s.dancing) {
        let dance = (age * 8.0).to_radians() + speed;
        let spin = lerp(alpha, m.anim.o_spin, m.anim.spin) / 15.0;
        r.y_rot(THE_ROOT, if m.anim.spinning() { PI * 4.0 * spin } else { 0.0 });
        r.z_rot(THE_ROOT, dance.cos() * 16f32.to_radians() * (1.0 - spin));
        r.y_rot(HEAD, dance.cos() * 30f32.to_radians() * (1.0 - spin));
        r.z_rot(HEAD, dance.cos() * 14f32.to_radians() * (1.0 - spin));
    } else {
        r.look(HEAD, m);
    }
    let tilt = 0.436_332_32 * idle;
    r.x_rot(RIGHT_WING, tilt);
    r.y_rot(RIGHT_WING, -FRAC_PI_4 + flap);
    r.x_rot(LEFT_WING, tilt);
    r.y_rot(LEFT_WING, FRAC_PI_4 - flap);
    r.x_rot(BODY, flying * FRAC_PI_4);
    r.x_rot(RIGHT_ARM, arm_x);
    r.x_rot(LEFT_ARM, arm_x);
    r.at[THE_ROOT][1] += bob.cos() * 0.25 * idle;
    let out = 0.436_332_32 - (bob + PI * 1.5).cos() * PI * 0.075 * idle * (1.0 - holding);
    r.z_rot(LEFT_ARM, -out);
    r.z_rot(RIGHT_ARM, out);
    r.y_rot(RIGHT_ARM, 0.279_252_68 * holding);
    r.y_rot(LEFT_ARM, -0.279_252_68 * holding);
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(la::ALLAY));
    p
}

/// v1.0 gap track 6d: the liked item in the allay's hands, as Java's
/// `ItemInHandLayer` holds it: `AllayModel.translateToHand` (the root and
/// body, then 1/16 down and 3/16 back in Java's frame, the right arm's x
/// turn, 0.7 of the size and 1/16 to the side), then the item's own model
/// through its `thirdperson_righthand` transform, drawn by the item model
/// pass (glint and translucency included).
#[allow(clippy::too_many_arguments)]
pub(in crate::entity::model) fn held(
    m: &Mob,
    posed: &Parts,
    origin: Vec3,
    body: Quat,
    scale: Vec3,
    alpha: f32,
    light: (f32, f32),
    out: &mut EntityMesh,
) {
    use glam::Mat4;
    let Some(stack) = m.allay.as_ref().and_then(|s| s.liked) else { return };
    let torso = posed.data[TORSO];
    let (_, arm_x) = reach(m, alpha);
    // Java's frame is this one turned half about x: its (0, 1, 3) is (0, -1, -3).
    let hand = Mat4::from_translation(origin)
        * Mat4::from_quat(body)
        * Mat4::from_scale(scale / 16.0)
        * Mat4::from_translation(torso.pivot)
        * Mat4::from_quat(torso.rot)
        * Mat4::from_translation(Vec3::new(0.0, -1.0, -3.0))
        * Mat4::from_rotation_x(arm_x)
        * Mat4::from_scale(Vec3::splat(0.7))
        * Mat4::from_translation(Vec3::new(1.0, 0.0, 0.0));
    let hand = crate::entity::player_model::item_in_hand_layer(hand);
    let view = crate::resource_pack::models::View::new(
        crate::resource_pack::models::DisplayContext::ThirdPersonRightHand,
        crate::resource_pack::models::Holder::Living,
    )
    .of("allay");
    let _view = crate::resource_pack::models::enter(view);
    let statue = crate::world::copper_golem_statue::item_model(stack);
    let tint = crate::inventory::components::icon_tint(&stack);
    out.push_held(crate::entity::player_model::held_item(stack, hand, light, statue, None, tint, view));
}

// ---------------------------------------------------------------- art

const SKIN: Rgb = [94, 214, 240];
const LIGHT: Rgb = [150, 236, 250];
const HAIR: Rgb = [48, 164, 214];
const EYE: Rgb = [246, 254, 255];
const PUPIL: Rgb = [30, 92, 156];
const MOUTH: Rgb = [40, 122, 182];
const TUNIC: Rgb = [36, 118, 190];
const TRIM: Rgb = [92, 180, 226];
const ROBE: Rgb = [28, 88, 158];
const VEIN: Rgb = [196, 248, 255];

/// `w` the eyes, `p` their pupils, `m` the mouth, `h` the fringe.
const FACE: [&str; 5] = ["hhhhh", "h   h", "wp pw", "wp pw", "  m  "];
/// A wing from its tip (the back) to where it joins, its veins `v`.
const WING_ART: [&str; 5] = ["   ####+", " ##vv##+", "##vv####", " #####  ", "   ##   "];

fn allay_texel(at: &At, c: &Cuboid) -> Option<Rgba> {
    let (face, col, row) = net_face(c, at.texel);
    let colour = match (at.bone, at.cube) {
        (HEAD, _) => {
            if face == Face::North {
                match ink(&FACE, col, row) {
                    b'w' => return Some(speckle(EYE, at, 0.0)),
                    b'p' => return Some(speckle(PUPIL, at, 0.0)),
                    b'm' => return Some(speckle(MOUTH, at, 0.0)),
                    b'h' => HAIR,
                    _ => SKIN,
                }
            } else if at.bottom() {
                mix(SKIN, HAIR, 0.5)
            } else if at.top() {
                // A swept fringe, lighter at its crown.
                if at.inset() == 2 && at.depth() > 0 { mix(HAIR, SKIN, 0.55) } else { HAIR }
            } else {
                let tuft = lock(col, round(face), 2, 0xA11A, 1, if at.back() { 4 } else { 3 });
                if row < tuft { HAIR } else { SKIN }
            }
        }
        (BODY, 0) => {
            if face == Face::Up || face != Face::Down && row >= lock(col, round(face), 2, 0xA11B, 3, 4) {
                return None;
            }
            if row == 0 || at.top() {
                TRIM
            } else if at.front() && col == 1 {
                mix(TUNIC, TRIM, 0.5)
            } else {
                TUNIC
            }
        }
        (BODY, _) => {
            if !at.side() && !at.front() && !at.back() || row >= lock(col, round(face), 1, 0xA11C, 4, 5) {
                return None;
            }
            let robe = if row >= 3 { mix(ROBE, SKIN, 0.35) } else { ROBE };
            return Some(sheer_texel(speckle(robe, at, 0.035), 160));
        }
        (RIGHT_ARM | LEFT_ARM, _) => {
            if at.top() || at.row() == 0 {
                TUNIC
            } else if at.row() >= 3 || at.bottom() {
                LIGHT
            } else {
                SKIN
            }
        }
        _ => match ink(&WING_ART, col, row) {
            b'#' => LIGHT,
            b'v' => VEIN,
            // The two tips catch less of the light.
            b'+' => return Some(sheer_texel(speckle(SKIN, at, 0.035), if row == 0 { 220 } else { 243 })),
            _ => return None,
        },
    };
    Some(speckle(colour, at, 0.035))
}

/// Paints the allay.
pub(super) fn paint(_: Tex, img: &mut Image) {
    paint_bones(img, BONES, |at| allay_texel(at, &BONES[at.bone].boxes[at.cube]));
}
