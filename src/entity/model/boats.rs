//! v1.14 Track 13: boats, rafts and cushions drawn on their textured
//! models ([`mob_skins::boats`], [`mob_skins::cushion`]) where Java
//! 26.4.1's `AbstractBoatRenderer` and `CushionRenderer` place them: the
//! hull's yaw, its rocking when hit, the bubble column's wobble, and both
//! paddles on their own strokes.

use super::mob_skins::{boats, cushion};
use super::rig::Rig;
use super::*;
use crate::entity::minecart::Minecart;

/// `AbstractBoatRenderer`'s centre of every turn, in pixels.
const CENTRE: Vec3 = Vec3::new(0.0, 6.0, 0.0);

/// The vehicle's world light, as every textured box takes it.
pub(super) fn world_light(cart: &Minecart) -> ([u8; 4], u8) {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u8;
    ([byte(cart.sky_light), 255, 0, 0], byte(cart.block_light))
}

/// `EntityTypes`: a vehicle's size and the chunks it is tracked in.
/// Minecarts are 0.98 x 0.7 within 8, boats 1.375 x 0.5625 and cushions
/// 1 x 0.25 within 10.
pub(super) fn bounds(cart: &Minecart) -> (f64, u8) {
    let (width, height, tracking) = match (cart.kind.boat(), cart.kind.cushion()) {
        (Some(_), _) => (1.375, 0.5625, 10),
        (_, Some(_)) => (1.0, 0.25, 10),
        _ => (0.98, 0.7, 8),
    };
    (crate::entity::draw_distance::box_size(width, height, width), tracking)
}

/// Draws `r`'s parts with texture `t`; `xf` takes the model's pixels to
/// camera-relative blocks and `rot` is its turn.
pub(super) fn push_rig(
    out: &mut EntityMesh,
    r: &Rig,
    t: skins::Tex,
    xf: &impl Fn(Vec3) -> Vec3,
    rot: Quat,
    light: ([u8; 4], u8),
) {
    let skin = skins::Skin::one(t);
    for p in r.parts().iter() {
        let part = |v: Vec3| xf(p.pivot + p.rot * (p.stretch * v));
        let frame = BoxFrame::new(&part, rot * p.rot);
        for c in p.boxes {
            if let Some(tex) = &c.tex {
                skins::push(out, c, tex, (skin, None), &frame, light, (FIRE, 0.0));
            }
        }
    }
}

/// `AbstractBoat.getRowingTime`: the stroke `alpha` of the way through the
/// tick; a paddle at rest stays at 0.
fn rowing_time(cart: &Minecart, side: usize, alpha: f32) -> f32 {
    let stroke = std::f32::consts::PI / 8.0;
    if cart.boat.rowing[side] { cart.boat.paddles[side] - stroke * (1.0 - alpha.clamp(0.0, 1.0)) } else { 0.0 }
}

/// `AbstractBoatModel.animatePaddle`.
pub(super) fn set_paddle(r: &mut Rig, side: usize, time: f32) {
    let wave = |t: f32| (t.sin() + 1.0) * 0.5;
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let bone = [boats::LEFT_PADDLE, boats::RIGHT_PADDLE][side];
    r.rot[bone][0] = lerp(-PI / 3.0, -PI / 12.0, wave(-time));
    let swing = lerp(-PI / 4.0, PI / 4.0, wave(1.0 - time));
    r.rot[bone][1] = if side == 1 { PI - swing } else { swing };
}

/// How the hull turns about [`CENTRE`] in its own frame, and its size: it
/// rocks end to end when hit, and a bubble column shakes it. JOML's
/// `setAngleAxis` doesn't normalise Java's (1, 0, 1) axis, so the wobble
/// also scales the boat by the quaternion's squared length (v1.0 second gap
/// round R15, ENV-01a). Java turns the yaw half round first, so its x and z
/// axes point the other way here.
fn sway(cart: &Minecart, alpha: f32) -> (Quat, f32) {
    let (mut q, mut scale) = (Quat::IDENTITY, 1.0);
    let hurt = f32::from(cart.hurt_time) - alpha;
    if hurt > 0.0 {
        let way = if cart.hurt_back { -1.0 } else { 1.0 };
        let angle = hurt.sin() * hurt * (cart.damage - alpha).max(0.0) / 10.0 * way;
        q = Quat::from_rotation_x(-angle.to_radians());
    }
    let angle = cart.bubble_angle(alpha);
    if angle != 0.0 && !cart.boat.eye_under {
        let (s, c) = (angle.to_radians() * 0.5).sin_cos();
        let raw = glam::Vec4::new(-s, 0.0, -s, c);
        scale = raw.length_squared();
        q *= Quat::from_vec4(raw / scale.sqrt());
    }
    (q, scale)
}

/// Draws `cart` when it is a boat, a raft or a cushion, at `rel` from the
/// camera and turned by `rot`; whether it was one.
pub(super) fn build(cart: &Minecart, rel: Vec3, rot: Quat, camera: DVec3, alpha: f32, out: &mut EntityMesh) -> bool {
    let light = world_light(cart);
    if let Some(colour) = cart.kind.cushion() {
        // `CushionRenderer.submit`: turned to one of the four sides, the
        // model over about its other axis (so a half turn from here).
        let quarter = FRAC_PI_2;
        let yaw = (cart.yaw / quarter).round() * quarter;
        let rot = Quat::from_rotation_y(-FRAC_PI_2 - yaw);
        let xf = |p: Vec3| rel + rot * (p / 16.0);
        let t = skins::CUSHION + skins::Tex::from(colour % 16);
        push_rig(out, &Rig::new(cushion::CUSHION_BONES), t, &xf, rot, light);
        return true;
    }
    let Some((wood, chest)) = cart.kind.boat() else { return false };
    let wood = wood.min(skins::water::WOODS.len() as u8 - 1);
    let (turn, scale) = sway(cart, alpha);
    let xf = |p: Vec3| rel + rot * (CENTRE + turn * (p - CENTRE) * scale) / 16.0;
    let mut r = Rig::new(boats::bones(wood, chest));
    for side in 0..2 {
        set_paddle(&mut r, side, rowing_time(cart, side, alpha));
    }
    let t = if chest { skins::CHEST_BOAT } else { skins::BOAT } + skins::Tex::from(wood);
    push_rig(out, &r, t, &xf, rot * turn, light);
    // `BoatRenderer.submitTypeAdditions`: a raft has no hold to keep dry.
    if wood != boats::BAMBOO && !cart.boat.eye_under {
        for p in Rig::new(boats::WATER_PATCH_BONES).parts().iter() {
            let part = |v: Vec3| xf(p.pivot + p.rot * v);
            let frame = BoxFrame::new(&part, rot * turn * p.rot);
            for c in p.boxes {
                out.push_water_patch(c, &frame);
            }
        }
    }
    // R11b: a led boat's rope, from `AbstractBoat.getLeashOffset` (0.88 of
    // its height up, 0.64 of its width ahead) to its holder.
    let lights = [(cart.sky_light, cart.block_light), cart.rope.light];
    if let Some(four) = &cart.rope.quad {
        labels::quad(out, four, camera, lights);
    } else if let Some(anchor) = cart.leash_pos {
        let a = rel + rot * Vec3::new(0.0, 0.88 * 0.5625, 0.64 * 1.375);
        let knot = matches!(cart.leash, Some(crate::entity::leash::Leash::Fence(_)));
        let end = (cart.rope.at(anchor, f64::from(alpha)) - camera).as_vec3();
        labels::rope(out, a, end, knot, lights);
    }
    true
}
