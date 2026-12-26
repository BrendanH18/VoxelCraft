//! v1.13 Track 6: monster spawners as NBT (`SpawnerBlockEntity`): the mob
//! one makes, as `SpawnData`'s `entity.id`. Java's delays, counts and ranges
//! are the same for every spawner here, so they aren't part of it.

use glam::IVec3;

use super::block_nbt::BlockEntityNbt;
use crate::entity::MobKind;
use crate::entity::custom::{Summoned, full_id};
use crate::entity::draw_distance::java_name;
use crate::nbt::{Compound, Tag};
use crate::world::World;
use crate::world::block::Block;

pub struct Spawners;

pub(super) fn put_spawn_data(out: &mut Compound, kind: MobKind) {
    let (mut data, mut entity) = (Compound::new(), Compound::new());
    entity.put("id", Tag::String(full_id(&java_name(kind))));
    data.put("entity", Tag::Compound(entity));
    out.put("SpawnData", Tag::Compound(data));
}

/// The mob `data` asks for; `None` when it doesn't say. A mob the game
/// lacks, or one of a mod's, which a spawner can't keep, is an error.
pub(super) fn wanted(data: &Compound) -> Result<Option<MobKind>, String> {
    let Some(entity) = data.compound("SpawnData").and_then(|d| d.compound("entity")) else { return Ok(None) };
    let Some(id) = entity.string("id") else { return Ok(None) };
    match Summoned::from_id(id) {
        Some(Summoned { kind, custom: None }) => Ok(Some(kind)),
        Some(_) => Err(format!("A spawner can't make a mod's mob ({})", full_id(id))),
        None => Err(format!("Can't find element '{}' of type 'minecraft:entity_type'", full_id(id))),
    }
}

impl BlockEntityNbt for Spawners {
    fn id(&self, world: &World, p: IVec3) -> Option<&'static str> {
        (world.get_block(p) == Some(Block::SPAWNER)).then_some("minecraft:mob_spawner")
    }

    fn save(&self, world: &World, p: IVec3) -> Compound {
        let mut out = Compound::new();
        if let Some(kind) = world.spawner(p) {
            put_spawn_data(&mut out, kind);
        }
        out
    }

    fn load(&self, world: &mut World, p: IVec3, data: &Compound) {
        if let Ok(Some(kind)) = wanted(data) {
            world.set_spawner(p, kind);
        }
    }
}
