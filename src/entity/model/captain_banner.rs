//! v1.0 second gap round R13b: the banner an illager wears on its head (a
//! raid or patrol captain's ominous banner), drawn as Java 26.3's
//! `CustomHeadLayer` draws a head item that isn't a skull: from the head
//! part (`translateToHead`), `translate(0, -0.25, 0)`, half a turn about y
//! and `scale(0.625, -0.625, -0.625)`, then the item's `head` display
//! transform (`item/template_banner`: rotation (0, 180, 0), translation
//! (0, 16, 7), scale 1.5) and the item model's `translate(-0.5)`. The banner
//! item's special model (`items/*_banner.json`) is the standing banner's
//! block-entity model at rotation 0 in a unit cell, which the renderer's
//! item pass draws with the stack's patterns.
use std::f32::consts::PI;

use glam::{Mat4, Quat, Vec3};

use super::{EntityMesh, HeldItemModel, Part};
use crate::entity::Mob;

/// `item/template_banner`'s `head` display transform.
const HEAD_ROTATION: [f32; 3] = [0.0, 180.0, 0.0];
const HEAD_TRANSLATION: [f32; 3] = [0.0, 16.0, 7.0];
const HEAD_SCALE: f32 = 1.5;

/// The banner `m` wears on its head, if any.
pub(super) fn worn_banner(m: &Mob) -> Option<crate::inventory::Stack> {
    let stack = *m.equipment.get(crate::entity::equipment::Slot::Head)?;
    crate::content::banner_patterns::banner_color(stack.item).map(|_| stack)
}

/// `CustomHeadLayer.submit` for a banner on `head` (the posed head part,
/// whose frame is this model's: y up, the face toward +z).
pub(super) fn draw(
    out: &mut EntityMesh,
    head: &Part,
    stack: crate::inventory::Stack,
    origin: Vec3,
    body: Quat,
    scale: f32,
    light: ([u8; 4], u8),
) {
    // `translateToHead`, into Java's part frame (y down, the face toward
    // -z) in blocks.
    let head = Mat4::from_translation(origin)
        * Mat4::from_quat(body)
        * Mat4::from_scale(Vec3::splat(scale / 16.0))
        * Mat4::from_translation(head.pivot)
        * Mat4::from_quat(head.rot)
        * Mat4::from_rotation_x(PI)
        * Mat4::from_scale(Vec3::splat(16.0));
    // `CustomHeadLayer.translateToHead(poseStack, DEFAULT)`.
    let layer = Mat4::from_translation(Vec3::new(0.0, -0.25, 0.0))
        * Mat4::from_rotation_y(PI)
        * Mat4::from_scale(Vec3::new(0.625, -0.625, -0.625));
    let [rx, ry, rz] = HEAD_ROTATION.map(f32::to_radians);
    let display = Mat4::from_translation(Vec3::from_array(HEAD_TRANSLATION) / 16.0)
        * Mat4::from_quat(Quat::from_euler(glam::EulerRot::XYZ, rx, ry, rz))
        * Mat4::from_scale(Vec3::splat(HEAD_SCALE))
        * Mat4::from_translation(Vec3::splat(-0.5));
    let block = stack.item.block();
    out.push_held(HeldItemModel {
        stack,
        transform: head * layer * display,
        sky_light: f32::from(light.0[0]) / 255.0,
        block_light: f32::from(light.1) / 255.0,
        block,
        icon: None,
        tint: None,
        view: crate::resource_pack::models::View::new(
            crate::resource_pack::models::DisplayContext::Head,
            crate::resource_pack::models::Holder::Living,
        ),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Mob, MobKind};
    use glam::DVec3;

    /// A captain's banner stands on its head: the pole's foot inside the
    /// head behind the face, the banner rising well above it.
    #[test]
    fn a_captains_banner_stands_up_behind_its_head() {
        let mut m = Mob::new(MobKind::Pillager, DVec3::ZERO, 0.0);
        crate::entity::raid::make_captain(&mut m);
        let stack = worn_banner(&m).expect("the captain wears the ominous banner");
        assert!(crate::content::banner_patterns::is_ominous(&stack));
        let head = Part {
            boxes: &[],
            pivot: Vec3::new(0.0, 24.0, 0.0),
            rot: Quat::IDENTITY,
            stretch: glam::Mat3::IDENTITY,
            skin: crate::entity::model::skins::Skin::NONE,
        };
        let mut out = EntityMesh::default();
        draw(&mut out, &head, stack, Vec3::ZERO, Quat::IDENTITY, 0.9375, ([255; 4], 0));
        let held = out.held_items();
        assert_eq!(held.len(), 1);
        let t = held[0].transform;
        // The cell's foot centre (the pole's foot) and top centre.
        let foot = t.transform_point3(Vec3::new(0.5, 0.0, 0.5));
        let top = t.transform_point3(Vec3::new(0.5, 1.0, 0.5));
        let neck = 24.0 * 0.9375 / 16.0;
        assert!(foot.y > neck && foot.y < neck + 0.6, "foot {foot}");
        assert!(top.y > foot.y + 0.5, "the banner rises: {top} over {foot}");
        // Java's face is toward +z here: the pole stands behind it.
        assert!(foot.z < 0.0, "behind the face: {foot}");
        assert!(foot.x.abs() < 1e-4);
    }
}
