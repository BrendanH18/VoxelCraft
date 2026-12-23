//! v1.14 Track 19: minecarts as Java 26.4.1's `AbstractMinecartRenderer`
//! draws them: the textured model ([`mob_skins::carts`]) laid along its
//! rails, rocking when hit, with its block standing in it
//! (`TntMinecartRenderer`'s swelling and flashing one too).

use glam::Mat4;

use super::mob_skins::carts;
use super::rig::{Bone, Rig};
use super::*;
use crate::entity::minecart::{CartKind, Minecart};

/// Java's model space (pixels, y down) from a [`Rig`]'s (this game's axes,
/// 24 pixels up): what follows a renderer's own transforms.
pub(in crate::entity) fn java_model() -> Mat4 {
    Mat4::from_rotation_x(PI) * Mat4::from_scale(Vec3::splat(1.0 / 16.0)) * Mat4::from_translation(Vec3::Y * -24.0)
}

/// Draws the model `r` with texture `t` where Java's pose stack `at` stands
/// when it is submitted (blocks, relative to the camera).
pub(in crate::entity) fn push_model(out: &mut EntityMesh, r: &Rig, t: skins::Tex, at: Mat4, light: ([u8; 4], u8)) {
    let m = at * java_model();
    let turn = m.to_scale_rotation_translation().1;
    let skin = skins::Skin::one(t);
    for p in r.parts().iter() {
        let xf = |v: Vec3| m.transform_point3(p.pivot + p.rot * (p.stretch * v));
        let frame = BoxFrame::new(&xf, turn * p.rot);
        for c in p.boxes {
            if let Some(tex) = &c.tex {
                skins::push(out, c, tex, (skin, None), &frame, light, (FIRE, 0.0));
            }
        }
    }
}

/// `bones` at rest.
pub(in crate::entity) fn at_rest(bones: &'static [Bone]) -> Rig {
    Rig::new(bones)
}

/// A hair to one side by its number, so that carts in one place don't
/// flicker through each other (`state.offsetSeed`).
fn jitter(id: u32) -> Vec3 {
    let seed = i64::from(id).wrapping_mul(493_286_711);
    let seed = seed.wrapping_mul(seed).wrapping_mul(4_392_167_121).wrapping_add(seed.wrapping_mul(98_761));
    let at = |shift: i64| (((seed >> shift & 7) as f32 + 0.5) / 8.0 - 0.5) * 0.004;
    Vec3::new(at(16), at(20), at(24))
}

/// The pose stack a cart's model and block are drawn in: `rel` its place
/// from the camera, `pos` in the world.
fn frame(cart: &Minecart, pos: DVec3, rel: Vec3, alpha: f32) -> Mat4 {
    let mut m = Mat4::from_translation(rel + jitter(cart.id));
    // `Entity.getYRot(partial)`; the rails, where it has them, say better.
    let mut yaw = rot_lerp(alpha, cart.previous_yaw, cart.yaw);
    let mut pitch = 0.0f32;
    if let Some(rail) = cart.rail {
        let up = (rail.front.y + rail.back.y) / 2.0;
        m *= Mat4::from_translation(DVec3::new(rail.at.x - pos.x, up - pos.y, rail.at.z - pos.z).as_vec3());
        let along = rail.back - rail.front;
        if along.length() != 0.0 {
            let along = along.normalize();
            yaw = along.z.atan2(along.x) as f32;
            pitch = (along.y.atan() * 73.0) as f32;
        }
    }
    m = m
        * Mat4::from_translation(Vec3::Y * 0.375)
        * Mat4::from_rotation_y(PI - yaw)
        * Mat4::from_rotation_z(-pitch.to_radians());
    let hurt = f32::from(cart.hurt_time) - alpha;
    if hurt > 0.0 {
        let way = if cart.hurt_back { -1.0 } else { 1.0 };
        let angle = hurt.sin() * hurt * (cart.damage - alpha).max(0.0) / 10.0 * way;
        m *= Mat4::from_rotation_x(angle.to_radians());
    }
    m
}

/// `TntRenderer.getSwellAmount`: how much bigger a lit TNT is with `fuse`
/// ticks left, over the last ten.
pub fn swell(fuse: f32) -> f32 {
    (1.0 - fuse / 10.0).clamp(0.0, 1.0).powi(4) * 0.3
}

/// Whether a lit TNT shows white with `fuse` ticks left.
pub fn flashes(fuse: f32) -> bool {
    fuse >= 0.0 && (fuse / 5.0) as i32 % 2 == 0
}

pub(in crate::entity) fn build_minecarts(
    carts: &[Minecart],
    camera: DVec3,
    view: &crate::entity::draw_distance::DrawDistance,
    alpha: f64,
    out: &mut EntityMesh,
) {
    for cart in carts {
        let pos = cart.previous_pos.lerp(cart.pos, alpha);
        let (size, tracking) = boats::bounds(cart);
        if !view.entity(pos, pos - camera, size, tracking, 1.0) {
            continue;
        }
        let rel = (pos - camera).as_vec3();
        let rot = Quat::from_rotation_y(FRAC_PI_2 - cart.yaw);
        // v1.14 Track 13: boats, rafts and cushions.
        if boats::build(cart, rel, rot, camera, alpha as f32, out) {
            continue;
        }
        let at = frame(cart, pos, rel, alpha as f32);
        let flip = Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0));
        push_model(out, &at_rest(carts::BONES), skins::MINECART, at * flip, boats::world_light(cart));
        cargo(cart, at, alpha as f32, out);
    }
}

/// The block it shows: three quarters size, its bottom `offset - 8`
/// sixteenths over the cart's middle, turned a quarter as the cart is.
fn cargo(cart: &Minecart, at: Mat4, alpha: f32, out: &mut EntityMesh) {
    let (Some(block), offset) = cart.shown_block() else { return };
    let mut transform = at
        * Mat4::from_scale(Vec3::splat(0.75))
        * Mat4::from_translation(Vec3::new(-0.5, (offset - 8) as f32 / 16.0, 0.5))
        * Mat4::from_rotation_y(FRAC_PI_2);
    let mut overlay = Overlay::None;
    // `TntMinecartRenderer.submitMinecartContents`.
    if let (CartKind::Tnt, Some(fuse)) = (cart.kind, cart.fuse) {
        let fuse = f32::from(fuse) - alpha + 1.0;
        let g = swell(fuse);
        transform *=
            Mat4::from_translation(Vec3::new(-g / 2.0, 0.0, -g / 2.0)) * Mat4::from_scale(Vec3::splat(1.0 + g));
        if flashes(fuse) {
            overlay = Overlay::White(1.0);
        }
    }
    out.push_block(PlacedBlock { block, transform, sky_light: cart.sky_light, block_light: cart.block_light, overlay });
}
