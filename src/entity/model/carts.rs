//! v1.14 Track 19: minecarts as Java 26.4.1's `AbstractMinecartRenderer`
//! draws them: the textured model ([`mob_skins::carts`]) laid along its
//! rails, rocking when hit, with its block standing in it
//! (`TntMinecartRenderer`'s swelling and flashing one too).

use std::sync::LazyLock;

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

/// A posed model that never moves within itself: each box, all but its
/// place, light and shade, and its map to the model's space, worked out
/// once for all that draw it.
pub(in crate::entity) struct Still(Vec<(Mat4, skins::SkinnedBox)>);

impl Still {
    /// `r`'s boxes with texture `t`, `space` following each part's own
    /// place.
    pub(super) fn new(r: &Rig, t: skins::Tex, space: Mat4) -> Self {
        let skin = (skins::Skin::one(t), None);
        let nowhere = BoxFrame { rows: [[0.0; 4]; 3], shade: [0; 6] };
        let mut all = Vec::new();
        for p in r.parts().iter() {
            let place = Mat4::from_translation(p.pivot) * Mat4::from_quat(p.rot) * Mat4::from_mat3(p.stretch);
            for c in p.boxes {
                if let Some(tex) = &c.tex {
                    let b = skins::instance(c, tex, skin, &nowhere, ([0; 4], 0), (FIRE, 0.0));
                    all.push((space * place, b));
                }
            }
        }
        Self(all)
    }

    /// `bones` at rest in Java's model space.
    pub(super) fn at_rest(bones: &'static [Bone], t: skins::Tex) -> Self {
        Self::new(&Rig::new(bones), t, java_model())
    }

    /// Draws it where `at` puts its space (blocks, relative to the camera):
    /// Java's pose stack when it is submitted. `at` turns and scales,
    /// evenly.
    pub(super) fn push(&self, out: &mut EntityMesh, at: Mat4, (light, torch): ([u8; 4], u8)) {
        for (place, still) in &self.0 {
            let (m, mut b) = (at * *place, *still);
            b.rows = [m.row(0), m.row(1), m.row(2)].map(|r| r.to_array());
            b.light = [light[0], torch, light[2], light[3]];
            for (axis, way) in [m.x_axis, m.y_axis, m.z_axis].into_iter().enumerate() {
                let normal = way.truncate().normalize_or_zero();
                b.shade[axis * 2] = face_shade(-normal);
                b.shade[axis * 2 + 1] = face_shade(normal);
            }
            skins::emit(out, b);
        }
    }
}

/// `MinecartModel`.
static CART: LazyLock<Still> = LazyLock::new(|| Still::at_rest(carts::BONES, skins::MINECART));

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
        let mark = out.glow_start().in_color(out.outline_of(cart.uuid));
        if !boats::build(cart, rel, rot, camera, alpha as f32, out) {
            let at = frame(cart, pos, rel, alpha as f32);
            let flip = Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0));
            CART.push(out, at * flip, boats::world_light(cart));
            cargo(cart, at, alpha as f32, out);
        }
        out.glow_end(mark, cart.map_data.has(crate::entity::flags::Flag::Glowing));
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
