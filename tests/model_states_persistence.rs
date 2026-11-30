//! v1.0 second gap round R6b: the model states it added (anvils facing
//! north and west, brewing stands showing their bottles) survive a real
//! save and a process restart, and a stand saved before those states
//! existed shows its bottles once it ticks.
use glam::IVec3;
use std::{process::Command, sync::Arc};
use voxelcraft::{
    inventory::Stack,
    item::Item,
    potion::Potion,
    world::{
        World,
        block::{Block, Facing},
        chunk::ChunkData,
        model_states,
        storage::{LevelInfo, Storage},
        terrain::Generator,
    },
};

const Y: i32 = 146;
/// The stand whose contents changed without a tick before the save, as a
/// stand from a save older than the bottle states.
const OLD_STAND: IVec3 = IVec3::new(4, Y, 10);

fn anvils() -> Vec<(IVec3, Block)> {
    let mut out = Vec::new();
    for wear in 0..3u8 {
        for (i, facing) in Facing::ALL.into_iter().enumerate() {
            out.push((
                IVec3::new(1 + i as i32 * 2, Y, 1 + i32::from(wear) * 2),
                model_states::anvil_block(wear, facing),
            ));
        }
    }
    out
}

fn stands() -> Vec<(IVec3, Block)> {
    (0..8u8).map(|bits| (IVec3::new(1 + i32::from(bits), Y, 8), model_states::brewing_stand(bits))).collect()
}

#[test]
fn anvil_facings_and_stand_bottles_survive_a_process_restart() {
    let path = std::env::temp_dir().join(format!(
        "voxelcraft-model-states-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    for phase in ["write", "read"] {
        let result = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "model_states_worker", "--nocapture"])
            .env("VOXELCRAFT_MODEL_STATES_DIR", &path)
            .env("VOXELCRAFT_MODEL_STATES_PHASE", phase)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{phase}: {}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn model_states_worker() {
    let Ok(path) = std::env::var("VOXELCRAFT_MODEL_STATES_DIR") else { return };
    let storage = Storage::new(path);
    let _lock = storage.lock().unwrap();
    let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
    let water = || Some(Stack::new(Item::potion(Potion::WATER), 1));
    if std::env::var("VOXELCRAFT_MODEL_STATES_PHASE").unwrap() == "write" {
        world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        for x in 0..12 {
            for z in 0..12 {
                world.set_block(IVec3::new(x, Y - 1, z), Block::STONE);
            }
        }
        for (p, b) in anvils().into_iter().chain(stands()) {
            world.set_block(p, b);
            assert_eq!(world.get_block(p), Some(b));
        }
        // Contents put in after the last tick: the block still shows none.
        world.set_block(OLD_STAND, Block::BREWING_STAND);
        let stand = world.brewing_stand_mut(OLD_STAND).unwrap();
        stand.bottles[0] = water();
        stand.bottles[2] = water();
        storage
            .save(
                &LevelInfo {
                    seed: 7,
                    player: None,
                    props: [("brewing".into(), world.brewing_stands_to_string())].into_iter().collect(),
                },
                &world.modified_chunks(),
            )
            .unwrap();
    } else {
        let level = storage.load_level().unwrap();
        for (pos, data) in storage.load_chunks().unwrap() {
            world.receive_chunk(pos, data);
        }
        world.load_brewing_stands(&level.props["brewing"]);
        for (p, b) in anvils().into_iter().chain(stands()) {
            assert_eq!(world.get_block(p), Some(b), "at {p}");
        }
        for (p, b) in anvils() {
            let (wear, facing) = model_states::anvil(b).unwrap();
            assert_eq!(model_states::anvil(world.get_block(p).unwrap()), Some((wear, facing)));
        }
        assert_eq!(world.get_block(OLD_STAND), Some(Block::BREWING_STAND));
        // The first tick shows each stand's bottles: the old stand's two,
        // none on the empty stands.
        world.tick_brewing(0.05);
        assert_eq!(world.get_block(OLD_STAND), Some(model_states::brewing_stand(0b101)));
        for (p, _) in stands() {
            assert_eq!(world.get_block(p), Some(Block::BREWING_STAND), "at {p}");
            assert!(world.brewing_stand(p).is_some());
        }
        // Changing the shown bottles keeps the stand and its contents.
        assert_eq!(world.brewing_stand(OLD_STAND).unwrap().bottles, [water(), None, water()]);
        assert!(world.drops.is_empty());
        world.brewing_stand_mut(OLD_STAND).unwrap().bottles[1] = water();
        world.tick_brewing(0.05);
        assert_eq!(world.get_block(OLD_STAND), Some(model_states::brewing_stand(0b111)));
        world.brewing_stand_mut(OLD_STAND).unwrap().bottles = [None, None, None];
        world.tick_brewing(0.05);
        assert_eq!(world.get_block(OLD_STAND), Some(Block::BREWING_STAND));
        assert!(world.brewing_stand(OLD_STAND).is_some() && world.drops.is_empty());
    }
}
