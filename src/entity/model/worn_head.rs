//! v1.1 Track 5 (PRO-06): a head or skull worn in the head slot, drawn as
//! Java 26.3's `CustomHeadLayer` draws one (`state.wornHeadType`): from
//! the head part (`translateToHead`), `translate(0, skullYOffset, 0)`,
//! `scale(1.1875)`, then the kind's skull model at rest
//! (`SkullBlockRenderer.submitSkull` with no direction), whose base sits at
//! the head part's pivot and whose face is the wearer's. The whole layer is
//! first scaled by the renderer's `horizontalScale` (the piglin's
//! 1.0019531) about the entity's origin.
//!
//! The skull is the head item's own model ([`crate::world::skulls::item_quads`],
//! the skull on a unit cell's floor centre facing +z), drawn by the item
//! model pass with the transform that puts it there. A player head shows
//! the default player head (no skins are fetched offline).
//!
//! v1.14 Track 5: a carved pumpkin or jack o'lantern is drawn as the block
//! it is, over the head (`CustomHeadLayer.translateToHead`):
//! `translate(0, -0.25 + yOffset, 0)`, half a turn and `scale(0.625)`, so a
//! 10-pixel cube about the head's middle with the face to the front.
use glam::{Mat4, Quat, Vec3};

use super::{EntityMesh, HeldItemModel};

/// `CustomHeadLayer.SKULL_SCALE`.
pub const SKULL_SCALE: f32 = 1.1875;

/// The skull `stack` is, if it is one.
pub fn worn_skull(stack: Option<crate::inventory::Stack>) -> Option<crate::inventory::Stack> {
    stack.filter(|s| crate::world::skulls::kind_of_item(s.item).is_some())
}

/// v1.14 Track 5: what `stack` shows on a head: a skull or a pumpkin.
pub fn worn_on_head(stack: Option<crate::inventory::Stack>) -> Option<crate::inventory::Stack> {
    stack.filter(|s| worn_skull(Some(*s)).is_some() || crate::world::pumpkin_blocks::worn(s.item))
}

/// `CustomHeadLayer.Transforms`' `skullYOffset` (blocks, Java's y down),
/// `horizontalScale`, `verticalScale`, plus any extra scale applied by
/// `HeadedModel.translateToHead` (such as `CopperGolemModel`'s 1.0625).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transforms {
    pub skull_y_offset: f32,
    /// v1.14 Track 5: `yOffset`, a block's; the copper golem's is its
    /// `translateToHead`'s.
    pub block_y_offset: f32,
    pub horizontal_scale: f32,
    pub vertical_scale: f32,
    pub head_scale: f32,
}

impl Transforms {
    pub const DEFAULT: Self =
        Self { skull_y_offset: 0.0, block_y_offset: 0.0, horizontal_scale: 1.0, vertical_scale: 1.0, head_scale: 1.0 };
    /// `PiglinRenderer.PIGLIN_CUSTOM_HEAD_TRANSFORMS`.
    pub const PIGLIN: Self = Self { horizontal_scale: 1.001_953_1, ..Self::DEFAULT };
    /// v1.2 Track 6: `VillagerRenderer.CUSTOM_HEAD_TRANSFORMS`.
    pub const VILLAGER: Self = Self { skull_y_offset: -0.074_218_75, block_y_offset: -0.117_187_5, ..Self::DEFAULT };
    /// v1.3 Track 1: `CopperGolemModel.translateToHead` (`translate(0, 0.125, 0)`
    /// and `scale(1.0625)` after the body and head).
    pub const COPPER_GOLEM: Self =
        Self { skull_y_offset: 0.125, block_y_offset: 0.125, head_scale: 1.0625, ..Self::DEFAULT };
    /// v1.3 Track 1: `SulfurCubeRenderer.CUSTOM_HEAD_TRANSFORMS`
    /// (`skullYOffset = 0.625`, `COUNTER_SKULL_SCALE = 0.84210527` both ways).
    pub const SULFUR_CUBE: Self =
        Self { skull_y_offset: 0.625, horizontal_scale: 0.842_105_27, vertical_scale: 0.842_105_27, ..Self::DEFAULT };
}

/// The item-space-to-camera transform of a skull worn on a head part at
/// `pivot` turned by `rot` (model pixels, y up, the face toward +z).
pub fn transform(pivot: Vec3, rot: Quat, origin: Vec3, body: Quat, scale: f32, t: Transforms) -> Mat4 {
    head_part(pivot, rot, origin, body, scale, t)
        // Java's `translate(0, skullYOffset, 0)` in blocks with y down.
        * Mat4::from_translation(Vec3::new(0.0, -t.skull_y_offset * 16.0, 0.0))
        * Mat4::from_scale(Vec3::splat(t.head_scale * SKULL_SCALE * 16.0))
        * Mat4::from_translation(Vec3::new(-0.5, 0.0, -0.5))
}

/// v1.14 Track 5: the same for a block, whose item model has its front to
/// the north (-z).
pub fn block_transform(pivot: Vec3, rot: Quat, origin: Vec3, body: Quat, scale: f32, t: Transforms) -> Mat4 {
    head_part(pivot, rot, origin, body, scale, t)
        * Mat4::from_translation(Vec3::new(0.0, -t.block_y_offset * 16.0, 0.0))
        * Mat4::from_scale(Vec3::splat(t.head_scale))
        * Mat4::from_translation(Vec3::new(0.0, 0.25 * 16.0, 0.0))
        * Mat4::from_rotation_y(std::f32::consts::PI)
        * Mat4::from_scale(Vec3::splat(0.625 * 16.0))
        * Mat4::from_translation(Vec3::splat(-0.5))
}

fn head_part(pivot: Vec3, rot: Quat, origin: Vec3, body: Quat, scale: f32, t: Transforms) -> Mat4 {
    let (h, v) = (t.horizontal_scale, t.vertical_scale);
    Mat4::from_translation(origin)
        * Mat4::from_quat(body)
        * Mat4::from_scale(Vec3::splat(scale / 16.0))
        * Mat4::from_scale(Vec3::new(h, v, h))
        * Mat4::from_translation(pivot)
        * Mat4::from_quat(rot)
}

/// Pushes the worn skull or pumpkin for the item model pass. `light` is the sky and
/// block light (0..1).
#[allow(clippy::too_many_arguments)]
pub fn draw(
    out: &mut EntityMesh,
    pivot: Vec3,
    rot: Quat,
    stack: crate::inventory::Stack,
    origin: Vec3,
    body: Quat,
    scale: f32,
    light: (f32, f32),
    t: Transforms,
) {
    let place = if worn_skull(Some(stack)).is_some() { transform } else { block_transform };
    out.push_held(HeldItemModel {
        stack,
        transform: place(pivot, rot, origin, body, scale, t),
        sky_light: light.0,
        block_light: light.1,
        block: None,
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

    /// A skull on an unturned head at the neck (24 px up) covers the head:
    /// its base at the neck, its 8 px cube grown to 9.5 px, its face to the
    /// front (+z).
    #[test]
    fn a_worn_skull_sits_on_the_neck_and_covers_the_head() {
        let t =
            transform(Vec3::new(0.0, 24.0, 0.0), Quat::IDENTITY, Vec3::ZERO, Quat::IDENTITY, 16.0, Transforms::DEFAULT);
        let quads = crate::world::skulls::item_quads(crate::world::skulls::Kind::Zombie);
        let points: Vec<Vec3> = quads.iter().flat_map(|q| q.corners).map(|c| t.transform_point3(c)).collect();
        let min = points.iter().copied().fold(Vec3::splat(f32::MAX), Vec3::min);
        let max = points.iter().copied().fold(Vec3::splat(f32::MIN), Vec3::max);
        assert!((min.y - 24.0).abs() < 1e-3, "{min}");
        assert!((max.y - (24.0 + 8.0 * SKULL_SCALE)).abs() < 1e-3, "{max}");
        assert!((max.x - 4.0 * SKULL_SCALE).abs() < 1e-3 && (min.z + 4.0 * SKULL_SCALE).abs() < 1e-3);
        // The front face (the fifth quad, +z in the model) faces +z.
        let front = t.transform_vector3(quads[4].normal);
        assert!(front.z > 0.99, "{front}");
        // A villager's `skullYOffset` (-0.07421875) lifts it 1.1875 px.
        let v = transform(
            Vec3::new(0.0, 24.0, 0.0),
            Quat::IDENTITY,
            Vec3::ZERO,
            Quat::IDENTITY,
            16.0,
            Transforms::VILLAGER,
        );
        assert!((v.transform_point3(Vec3::new(0.5, 0.0, 0.5)).y - 25.1875).abs() < 1e-3);
        // Copper golem: 2 px down (`skull_y_offset = 0.125`) and 1.0625 scale.
        let cg = transform(
            Vec3::new(0.0, 10.0, 0.0),
            Quat::IDENTITY,
            Vec3::ZERO,
            Quat::IDENTITY,
            16.0,
            Transforms::COPPER_GOLEM,
        );
        assert!((cg.transform_point3(Vec3::new(0.5, 0.0, 0.5)).y - 8.0).abs() < 1e-3);
        assert!((cg.transform_point3(Vec3::new(0.5, 0.5, 0.5)).y - (8.0 + 8.0 * SKULL_SCALE * 1.0625)).abs() < 1e-3);
        // Sulfur cube: `COUNTER_SKULL_SCALE` cancels `SKULL_SCALE` (net 1.0 = 8 px).
        let sc = transform(
            Vec3::new(0.0, 10.0, 0.0),
            Quat::IDENTITY,
            Vec3::ZERO,
            Quat::IDENTITY,
            16.0,
            Transforms::SULFUR_CUBE,
        );
        let sc_h = sc.transform_point3(Vec3::new(0.5, 0.5, 0.5)).y - sc.transform_point3(Vec3::new(0.5, 0.0, 0.5)).y;
        assert!((sc_h - 8.0).abs() < 1e-3, "{sc_h}");
        assert!(
            worn_skull(Some(crate::inventory::Stack::new(
                crate::world::skulls::item(crate::world::skulls::Kind::Creeper),
                1
            )))
            .is_some()
        );
        assert!(worn_skull(Some(crate::inventory::Stack::new(crate::item::Item::DIAMOND, 1))).is_none());
    }

    /// v1.14 Track 5: a pumpkin is a 10-pixel cube about the middle of an
    /// 8-pixel head, its carved side to the front.
    #[test]
    fn a_worn_pumpkin_covers_the_head_with_its_face_to_the_front() {
        use crate::world::pumpkin_blocks::{CARVED, JACK_O_LANTERN};
        let neck = Vec3::new(0.0, 24.0, 0.0);
        let at = |t| block_transform(neck, Quat::IDENTITY, Vec3::ZERO, Quat::IDENTITY, 16.0, t);
        let t = at(Transforms::DEFAULT);
        let (a, b) = (t.transform_point3(Vec3::ZERO), t.transform_point3(Vec3::ONE));
        let (lo, hi) = (a.min(b), a.max(b));
        assert!((lo - Vec3::new(-5.0, 23.0, -5.0)).abs().max_element() < 1e-3, "{lo}");
        assert!((hi - Vec3::new(5.0, 33.0, 5.0)).abs().max_element() < 1e-3, "{hi}");
        for block in [CARVED, JACK_O_LANTERN] {
            let stack = crate::inventory::Stack::new(crate::item::Item::from_block(block), 1);
            assert!(worn_on_head(Some(stack)).is_some() && worn_skull(Some(stack)).is_none());
            let (_, facing) = block.item_facing().oriented().unwrap();
            let front = t.transform_vector3(facing.offset().as_vec3());
            assert!(front.z > 0.99, "{front}");
        }
        // `VillagerRenderer`'s `yOffset` lifts it 1.875 px.
        assert!((at(Transforms::VILLAGER).transform_point3(Vec3::ZERO).y - 24.875).abs() < 1e-3);
        assert!(worn_on_head(Some(crate::inventory::Stack::new(crate::item::Item::DIAMOND, 1))).is_none());
    }
}
