//! Bee nests and beehives share one block entity. The flower position
//! is absolute, including when a structure is rotated or mirrored.

use glam::IVec3;

use super::BlockEntityNbt;
use crate::commands::objects::block_pos;
use crate::entity::bee::Occupant;
use crate::nbt::{Compound, Tag};
use crate::world::{World, bees};

pub(super) struct Hives;

impl BlockEntityNbt for Hives {
    fn id(&self, world: &World, p: IVec3) -> Option<&'static str> {
        bees::hive(world.get_block(p)?)?;
        Some("minecraft:beehive")
    }

    fn save(&self, world: &World, p: IVec3) -> Compound {
        let mut out = Compound::new();
        let occupants = world.beehive(p).into_iter().flat_map(|h| h.bees.iter().flatten());
        out.put("bees", Tag::List(occupants.map(Occupant::hive_tag).collect()));
        if let Some(flower) = world.beehives.flowers.get(&p.to_array()) {
            out.put("flower_pos", Tag::IntArray(flower.to_vec()));
        }
        out
    }

    fn load(&self, world: &mut World, p: IVec3, data: &Compound) {
        let mut occupants = data.list("bees").unwrap_or_default().iter().filter_map(Occupant::from_hive_tag);
        let bees = std::array::from_fn(|_| occupants.next());
        let flower = data.get("flower_pos").and_then(block_pos).map(|v| v.to_array());
        world.load_hive(p, bees::HiveContents { bees, flower });
    }
}
