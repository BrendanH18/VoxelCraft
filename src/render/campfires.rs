//! The food on a campfire, as Java 26.4.1's `CampfireRenderer` lays it: four
//! places round the fire from the way it faces, each item flat on its back
//! 7.1875 pixels up at 0.375 of its size, in the `fixed` display context and
//! the light of the fire's own cell, lit or not.

use glam::{DVec3, Mat4, Vec3};
use voxelcraft::content::item_display::{Context, drawn};
use voxelcraft::entity::model::HeldItemModel;
use voxelcraft::resource_pack::models as pack;

use super::BlockModel;
use super::signs::{RANGE, light};
use crate::world::World;
use crate::world::block::Facing;

/// `Direction.get2DDataValue`.
fn quarter(facing: Facing) -> usize {
    match facing {
        Facing::South => 0,
        Facing::West => 1,
        Facing::North => 2,
        Facing::East => 3,
    }
}

/// The food on every campfire within Java's 64 blocks of `camera`.
pub fn cooking_items(world: &World, camera: DVec3, out: &mut Vec<BlockModel>) {
    for (cell, fire, slots) in world.cooking() {
        if (cell.as_dvec3() + DVec3::splat(0.5)).distance_squared(camera) > RANGE * RANGE {
            continue;
        }
        let (sky_light, block_light) = light(world, cell);
        for (slot, stack) in slots.items.iter().enumerate() {
            let Some(stack) = *stack else { continue };
            let view = pack::View::new(pack::DisplayContext::Fixed, pack::Holder::None);
            let _view = pack::enter(view);
            // `-Direction.from2DDataValue((slot + facing) % 4).toYRot()`.
            let turn = -90.0 * ((slot + quarter(fire.facing)) % 4) as f32;
            let transform = Mat4::from_translation((cell.as_dvec3() - camera).as_vec3())
                * Mat4::from_translation(Vec3::new(0.5, 0.44921875, 0.5))
                * Mat4::from_rotation_y(turn.to_radians())
                * Mat4::from_rotation_x(90f32.to_radians())
                * Mat4::from_translation(Vec3::new(-0.3125, -0.3125, 0.0))
                * Mat4::from_scale(Vec3::splat(0.375))
                * Context::Fixed.matrix(&drawn(&stack));
            out.push(super::block_model::held_model(&HeldItemModel {
                stack,
                transform,
                sky_light,
                block_light,
                block: None,
                icon: None,
                tint: None,
                view,
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::inventory::Stack;
    use crate::item::Item;
    use crate::world::block::Block;
    use crate::world::chunk::ChunkData;
    use crate::world::terrain::Generator;
    use crate::world::utilities::{Campfire, campfire};
    use glam::IVec3;

    const AT: IVec3 = IVec3::new(8, 145, 8);

    fn kitchen(facing: Facing) -> World {
        let mut w = World::new_remote(Arc::new(Generator::new(7)), 2);
        w.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        w.set_block(AT, campfire(Campfire { soul: false, facing, lit: true, signal: false, wet: false }));
        w
    }

    /// Food put on a fire lies there: each piece over the place its smoke
    /// comes from (`CampfireBlockEntity.particleTick`), flat, 0.375 across,
    /// and gone when it is taken off.
    #[test]
    fn food_on_a_campfire_lies_where_it_smokes() {
        for facing in Facing::ALL {
            let mut w = kitchen(facing);
            let mut models = Vec::new();
            cooking_items(&w, AT.as_dvec3(), &mut models);
            assert!(models.is_empty());
            for food in [Item::RAW_BEEF, Item::COD, Item::POTATO, Item::from_name("kelp").unwrap()] {
                assert!(w.campfire_place_food(AT, food));
            }
            cooking_items(&w, AT.as_dvec3(), &mut models);
            assert_eq!(models.len(), 4);
            for (m, spot) in models.iter().zip(w.cooking_spots(AT)) {
                let t = m.transform.expect("placed by its matrix");
                let middle = t.transform_point3(Vec3::splat(0.5));
                let spot = (spot.unwrap() - AT.as_dvec3()).as_vec3();
                assert!(
                    (middle - Vec3::new(spot.x, 0.44921875, spot.z)).length() < 1e-4,
                    "{facing:?}: {middle} {spot}"
                );
                assert!((t.transform_vector3(Vec3::X).length() - 0.375).abs() < 1e-4);
                assert!(t.transform_vector3(Vec3::Z).normalize().y.abs() > 0.999, "on its back");
                assert!(m.icon.is_some(), "a flat sprite");
            }
            models.clear();
            cooking_items(&w, AT.as_dvec3() + DVec3::X * 70.0, &mut models);
            assert!(models.is_empty(), "past 64 blocks");
            w.set_block(AT, Block::AIR);
            cooking_items(&w, AT.as_dvec3(), &mut models);
            assert!(models.is_empty());
        }
    }

    /// A LAN guest's world, told what its host's campfires hold, draws the
    /// same and smokes from the same places; when the food is done, it goes.
    #[test]
    fn a_guest_sees_the_host_s_food() {
        let (mut host, mut guest) = (kitchen(Facing::East), kitchen(Facing::East));
        let here = AT.as_dvec3();
        host.campfire_place_food(AT, Item::SALMON);
        host.campfire_place_food(AT, Item::RAW_CHICKEN);
        let told = host.campfires_near(here, 160.0);
        guest.apply_campfires(&told);
        let (mut a, mut b) = (Vec::new(), Vec::new());
        cooking_items(&host, here, &mut a);
        cooking_items(&guest, here, &mut b);
        assert_eq!(a.len(), 2);
        assert_eq!(b.len(), 2);
        for (a, b) in a.iter().zip(&b) {
            assert_eq!((a.icon, a.transform), (b.icon, b.transform));
        }
        assert_eq!(guest.cooking_spots(AT), host.cooking_spots(AT));
        assert_eq!(guest.campfire_slots(AT).unwrap().items[0], Some(Stack::new(Item::SALMON, 1)));
        // A host that says nothing leaves them; one with none clears them.
        guest.apply_campfires(&serde_json::Value::Null);
        assert_eq!(guest.cooking().count(), 1);
        host.set_block(AT, Block::AIR);
        guest.apply_campfires(&host.campfires_near(here, 160.0));
        assert_eq!(guest.cooking().count(), 0);
    }
}
