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
//! v1.14 Track 6: anything else in the head slot that `HumanoidArmorLayer`
//! doesn't draw as armor (`shouldRender`), a carved pumpkin above all, is
//! drawn as its item model (`state.headItem`): `translateToHead`, then the
//! model's `head` display transform.
use std::f32::consts::PI;

use glam::{Mat4, Quat, Vec3};

use super::{EntityMesh, HeldItemModel};
use crate::content::item_display::Transform;
use crate::entity::MobKind;
use crate::item::ArmorPiece;

/// `CustomHeadLayer.SKULL_SCALE`.
pub const SKULL_SCALE: f32 = 1.1875;

/// The skull `stack` is, if it is one.
pub fn worn_skull(stack: Option<crate::inventory::Stack>) -> Option<crate::inventory::Stack> {
    stack.filter(|s| crate::world::skulls::kind_of_item(s.item).is_some())
}

/// What the layer draws of the head slot: a skull, or any other stack the
/// armor layer leaves alone.
pub fn worn_item(stack: Option<crate::inventory::Stack>) -> Option<crate::inventory::Stack> {
    let armor = |s: &crate::inventory::Stack| match s.equippable() {
        Some(own) => own.asset_id.is_some() && own.slot.piece() == Some(ArmorPiece::Helmet),
        None => !s.removes("equippable") && s.item.as_armor().is_some_and(|(p, _)| p == ArmorPiece::Helmet),
    };
    stack.filter(|s| worn_skull(Some(*s)).is_some() || !armor(s))
}

/// The `head` display transform of the models the game draws itself:
/// `item/generated`'s for a flat icon, `item/template_banner`'s for a
/// banner, none for a block (`block/block`).
const FLAT: Transform = Transform::new([0.0, 180.0, 0.0], [0.0, 13.0, 7.0], 1.0);
const BANNER: Transform = Transform::new([0.0, 180.0, 0.0], [0.0, 16.0, 7.0], 1.5);
const BLOCK: Transform = Transform::new([0.0; 3], [0.0; 3], 1.0);

/// The model's own head transform, shared with an item display that
/// requests this context without a wearer. The caller sets the pack view.
pub(super) fn display(stack: &crate::inventory::Stack) -> Transform {
    match crate::resource_pack::models::item_display_for(stack) {
        Some(packs) => packs.third_person,
        None if crate::content::banner_patterns::banner_color(stack.item).is_some() => BANNER,
        None if crate::item::drawn_3d(stack) => BLOCK,
        None => FLAT,
    }
}

/// `CustomHeadLayer.Transforms`' `yOffset` and `skullYOffset` (blocks,
/// Java's y down), `horizontalScale`, `verticalScale`, plus any extra scale
/// applied by `HeadedModel.translateToHead` (such as `CopperGolemModel`'s
/// 1.0625).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transforms {
    /// Moves what isn't a skull.
    pub y_offset: f32,
    pub skull_y_offset: f32,
    pub horizontal_scale: f32,
    pub vertical_scale: f32,
    pub head_scale: f32,
}

impl Transforms {
    pub const DEFAULT: Self =
        Self { y_offset: 0.0, skull_y_offset: 0.0, horizontal_scale: 1.0, vertical_scale: 1.0, head_scale: 1.0 };
    /// `PiglinRenderer.PIGLIN_CUSTOM_HEAD_TRANSFORMS`.
    pub const PIGLIN: Self = Self { horizontal_scale: 1.001_953_1, ..Self::DEFAULT };
    /// v1.2 Track 6: `VillagerRenderer.CUSTOM_HEAD_TRANSFORMS`.
    pub const VILLAGER: Self = Self { y_offset: -0.117_187_5, skull_y_offset: -0.074_218_75, ..Self::DEFAULT };
    /// v1.3 Track 1: `CopperGolemModel.translateToHead` (`translate(0, 0.125, 0)`
    /// and `scale(1.0625)` after the body and head).
    pub const COPPER_GOLEM: Self = Self { y_offset: 0.125, skull_y_offset: 0.125, head_scale: 1.0625, ..Self::DEFAULT };
    /// v1.3 Track 1: `SulfurCubeRenderer.CUSTOM_HEAD_TRANSFORMS`
    /// (`skullYOffset = 0.625`, `COUNTER_SKULL_SCALE = 0.84210527` both ways).
    pub const SULFUR_CUBE: Self =
        Self { skull_y_offset: 0.625, horizontal_scale: 0.842_105_27, vertical_scale: 0.842_105_27, ..Self::DEFAULT };

    /// These on a baby of `kind`: `HeadedModel.getCustomHeadLayerScale`,
    /// which `CustomHeadLayer` applies on the head part before the offsets.
    pub fn on_baby(self, kind: MobKind) -> Self {
        let k = match kind {
            MobKind::Zombie | MobKind::Husk | MobKind::Drowned | MobKind::Frostbite => 0.75,
            MobKind::Villager | MobKind::ZombieVillager => 0.85,
            MobKind::Piglin | MobKind::ZombifiedPiglin => 0.9,
            _ => 1.0,
        };
        Self {
            y_offset: self.y_offset * k,
            skull_y_offset: self.skull_y_offset * k,
            head_scale: self.head_scale * k,
            ..self
        }
    }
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

fn head_part(pivot: Vec3, rot: Quat, origin: Vec3, body: Quat, scale: f32, t: Transforms) -> Mat4 {
    let (h, v) = (t.horizontal_scale, t.vertical_scale);
    Mat4::from_translation(origin)
        * Mat4::from_quat(body)
        * Mat4::from_scale(Vec3::splat(scale / 16.0))
        * Mat4::from_scale(Vec3::new(h, v, h))
        * Mat4::from_translation(pivot)
        * Mat4::from_quat(rot)
}

/// The transform of any other stack worn on the same head part:
/// `CustomHeadLayer.translateToHead`, then `display`.
fn item_transform(
    pivot: Vec3,
    rot: Quat,
    origin: Vec3,
    body: Quat,
    scale: f32,
    t: Transforms,
    display: &Transform,
) -> Mat4 {
    // The head part's frame in blocks, turned to Java's: y down, the face
    // toward -z.
    head_part(pivot, rot, origin, body, scale, t)
        * Mat4::from_rotation_x(PI)
        * Mat4::from_scale(Vec3::splat(16.0))
        * Mat4::from_translation(Vec3::new(0.0, t.y_offset, 0.0))
        * Mat4::from_scale(Vec3::splat(t.head_scale))
        * Mat4::from_translation(Vec3::new(0.0, -0.25, 0.0))
        * Mat4::from_rotation_y(PI)
        * Mat4::from_scale(Vec3::new(0.625, -0.625, -0.625))
        * display.matrix()
        * Mat4::from_translation(Vec3::splat(-0.5))
}

/// Pushes the worn skull or item for the item model pass. `scale` is the
/// wearer's (1 for a mob or stand of its natural size) and `light` the sky
/// and block light (0..1).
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
    let view = crate::resource_pack::models::View::new(
        crate::resource_pack::models::DisplayContext::Head,
        crate::resource_pack::models::Holder::Living,
    );
    let skull = worn_skull(Some(stack)).is_some();
    let banner = crate::content::banner_patterns::banner_color(stack.item).is_some();
    let transform = if skull {
        transform(pivot, rot, origin, body, scale, t)
    } else {
        let _view = crate::resource_pack::models::enter(view);
        item_transform(pivot, rot, origin, body, scale, t, &display(&stack))
    };
    out.push_held(HeldItemModel {
        stack,
        transform,
        sky_light: light.0,
        block_light: light.1,
        block: if banner { stack.item.block() } else { None },
        icon: None,
        tint: if skull { None } else { crate::inventory::components::icon_tint(&stack) },
        view,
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
    /// `HeadedModel.getCustomHeadLayerScale`: a baby's head items are drawn
    /// smaller. A block is 0.625 wide on a grown head (`translateToHead`),
    /// and a skull 1.1875 of its own size.
    #[test]
    fn babies_wear_their_heads_at_their_models_scale() {
        use crate::entity::{Mob, equipment::Slot, model::build};
        use crate::inventory::Stack;
        let pumpkin = Stack::new(crate::item::Item::from_block(crate::world::block::Block::CARVED_PUMPKIN), 1);
        let skull = Stack::new(crate::world::skulls::item(crate::world::skulls::Kind::Skeleton), 1);
        let height = |kind: MobKind, baby: bool, stack: Stack| {
            let mut m = Mob::new(kind, glam::DVec3::new(4.0, 64.0, 0.0), 0.0);
            (m.baby, m.age) = (baby, if baby { -24000 } else { 0 });
            m.equipment.set(Slot::Head, Some(stack));
            let mut out = EntityMesh::default();
            build(std::slice::from_ref(&m), glam::DVec3::new(0.0, 64.0, 0.0), Vec3::X, 100.0, 1.0, &mut out);
            let worn = out.held_items().iter().find(|i| i.stack == stack).expect("drawn");
            worn.transform.transform_vector3(Vec3::Y).length()
        };
        for (kind, scale) in [
            (MobKind::Zombie, 0.75),
            (MobKind::Husk, 0.75),
            (MobKind::Drowned, 0.75),
            (MobKind::Frostbite, 0.75),
            (MobKind::Villager, 0.85),
            (MobKind::ZombieVillager, 0.85),
            (MobKind::Piglin, 0.9),
            (MobKind::ZombifiedPiglin, 0.9),
        ] {
            let (worn, own) = (height(kind, true, pumpkin), 0.625 * scale);
            assert!((worn - own).abs() < 1e-3, "{kind:?}: {worn} for {own}");
            let (worn, own) = (height(kind, true, skull), SKULL_SCALE * scale);
            assert!((worn - own).abs() < 1e-3, "{kind:?}: {worn} for {own}");
        }
        assert!((height(MobKind::Zombie, false, pumpkin) - 0.625).abs() < 1e-3);
    }

    /// v1.14 Track 5: a pumpkin is a 10-pixel cube about the middle of an
    /// 8-pixel head, its carved side to the front.
    #[test]
    fn a_worn_pumpkin_covers_the_head_with_its_face_to_the_front() {
        use crate::world::pumpkin_blocks::{CARVED, JACK_O_LANTERN};
        let neck = Vec3::new(0.0, 24.0, 0.0);
        let at = |t| item_transform(neck, Quat::IDENTITY, Vec3::ZERO, Quat::IDENTITY, 16.0, t, &BLOCK);
        let t = at(Transforms::DEFAULT);
        let (a, b) = (t.transform_point3(Vec3::ZERO), t.transform_point3(Vec3::ONE));
        let (lo, hi) = (a.min(b), a.max(b));
        assert!((lo - Vec3::new(-5.0, 23.0, -5.0)).abs().max_element() < 1e-3, "{lo}");
        assert!((hi - Vec3::new(5.0, 33.0, 5.0)).abs().max_element() < 1e-3, "{hi}");
        for block in [CARVED, JACK_O_LANTERN] {
            let stack = crate::inventory::Stack::new(crate::item::Item::from_block(block), 1);
            assert!(worn_item(Some(stack)).is_some() && worn_skull(Some(stack)).is_none());
            let (_, facing) = block.item_facing().oriented().unwrap();
            let front = t.transform_vector3(facing.offset().as_vec3());
            assert!(front.z > 0.99 * 10.0, "{front}");
        }
        // `VillagerRenderer`'s `yOffset` lifts it 1.875 px.
        assert!((at(Transforms::VILLAGER).transform_point3(Vec3::ZERO).y - 24.875).abs() < 1e-3);
    }
}
