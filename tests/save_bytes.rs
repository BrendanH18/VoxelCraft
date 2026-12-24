//! v1.13 Track 1: what a world without mods writes, pinned byte by byte.
//! Mods gave the save formats forms of their own; a world that has no mod
//! content must still be written exactly as v1.12 wrote it, so that v1.12
//! can open it. The hashes were taken from this same file run on the commit
//! before the mods (`f20fbd59`). A change here is a change of the format:
//! only a deliberate one may touch them.

use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::entity::{Entities, Mob, MobKind};
use voxelcraft::inventory::components::Payload;
use voxelcraft::inventory::{Inventory, Stack, stack_from_str, stack_to_string};
use voxelcraft::item::Item;
use voxelcraft::world::World;
use voxelcraft::world::biome_plants::{TALL_DRY_GRASS, TALL_DRY_GRASS_TOP};
use voxelcraft::world::block::{Block, RenderKind, STATE_CAPACITY};
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::region::{self, ChunkRecord};
use voxelcraft::world::storage::{LevelInfo, Storage};
use voxelcraft::world::terrain::Generator;

fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3))
}

/// Block states since v1.14, which no earlier world holds.
const LATER: std::ops::Range<usize> = 32550..32765;

/// Drawn in v1.12 and not since: the upper half tall dry grass had. Saves
/// hold it, and it is written and read as it was.
const NOT_DRAWN_NOW: Block = TALL_DRY_GRASS_TOP;

/// The states with an id in `ids` that v1.12 had and drew.
fn states(ids: std::ops::Range<usize>) -> impl Iterator<Item = Block> {
    ids.filter(|id| !LATER.contains(id))
        .map(|id| Block(id as u16))
        .filter(|b| b.kind() != RenderKind::Invisible || *b == NOT_DRAWN_NOW)
}

/// A chunk of every state of [`states`], over and over.
fn chunk(ids: std::ops::Range<usize>) -> Arc<ChunkData> {
    let states: Vec<Block> = states(ids).collect();
    let cells: Vec<Block> = (0..32 * 32 * 32).map(|i| states[i / 3 % states.len()]).collect();
    Arc::new(ChunkData::from_dense(cells.into_boxed_slice().try_into().unwrap()))
}

/// The game's own items as they were in v1.12, with every block's.
fn items() -> Vec<Item> {
    Item::all_items()
        // The debug stick first appeared in v1.15.
        .filter(|&item| item != Item::DEBUG_STICK)
        .chain(states(0..STATE_CAPACITY).map(Item::from_block))
        .collect()
}

#[test]
fn a_world_without_mods_is_written_as_v1_12_wrote_it() {
    let pos = IVec3::new(-3, 4, 9);
    let mut got: Vec<(&str, u64)> = Vec::new();

    // Region records: all states, one state, and none.
    let mut records = Vec::new();
    for blocks in [Some(chunk(0..STATE_CAPACITY)), Some(Arc::new(ChunkData::Uniform(Block::STONE))), None] {
        let record = ChunkRecord {
            blocks,
            state: vec![("chests".into(), "1,2,3=xyz".into())],
            water: vec![pos],
            entities: vec![vec![("items".into(), "a;b".into())]],
            ..Default::default()
        };
        let bytes = region::encode(pos, &record);
        // Loading turns a few retired states into today's, so what is read
        // back is pinned too.
        let again = region::encode(pos, &region::decode(pos, &bytes).unwrap());
        assert!(region::encode(pos, &region::decode(pos, &again).unwrap()) == again);
        records.extend(bytes);
        records.extend(again);
    }
    got.push(("region records", hash(&records)));

    // `chunks.bin`, under each of its headers.
    let dir = std::env::temp_dir().join(format!("voxelcraft-save-bytes-{}", std::process::id()));
    let mut files = Vec::new();
    for top in [4096, 16384, STATE_CAPACITY] {
        let storage = Storage::new(&dir);
        storage.save(&LevelInfo { seed: 7, player: None, props: Default::default() }, &[(pos, chunk(0..top))]).unwrap();
        files.extend(std::fs::read(dir.join("chunks.bin")).unwrap());
        assert_eq!(storage.load_chunks().unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    got.push(("chunks.bin", hash(&files)));

    // Every item's stack, alone and inside a bundle, and an inventory.
    let mut text = String::new();
    for item in items() {
        for count in [1, 5] {
            let stack = Stack::new(item, count);
            let line = stack_to_string(Some(stack));
            let back = stack_from_str(&line).unwrap();
            assert!(back.is_some(), "{line}");
            let mut again = stack_to_string(back);
            if item == Item::from_block(NOT_DRAWN_NOW) {
                // Read as the whole plant now.
                assert_eq!(again, stack_to_string(Some(Stack::new(Item::from_block(TALL_DRY_GRASS), count))));
                again = line.clone();
            }
            text.push_str(&format!("{line} {again}\n"));
        }
    }
    got.push(("stacks", hash(text.as_bytes())));
    let named =
        Stack { name: voxelcraft::inventory::StackName::new("A").unwrap(), damage: 3, ..Stack::new(Item::BOW, 1) };
    let bundle = Stack::new(voxelcraft::content::bundle::BUNDLE, 1)
        .with_payload(Payload::Bundle(vec![named, Stack::new(Block::STONE, 5)]));
    let mut inventory = Inventory::default();
    inventory.slots[4] = Some(bundle);
    inventory.slots[7] = Some(named);
    got.push(("inventory", hash(inventory.serialize().as_bytes())));

    // Falling blocks, a piston's moving blocks and a carried block.
    let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
    world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    world.set_block(IVec3::new(9, 150, 9), Block::SAND);
    use voxelcraft::world::redstone_blocks as r;
    let at = IVec3::new(4, 146, 20);
    world.set_block(at, r::piston(2, true, false));
    world.set_block(at + IVec3::X, Block::GOLD_BLOCK);
    world.set_block(at - IVec3::X, r::REDSTONE_BLOCK);
    world.tick_redstone();
    assert_eq!(world.get_block(at + IVec3::X * 2), Some(r::MOVING));
    let loose = [world.falling_to_string(), world.redstone_to_string(), world.automation_to_string()].join("\n");
    assert!(loose.lines().next().unwrap().starts_with("v1|"), "{loose}");
    got.push(("falling and moving blocks", hash(loose.as_bytes())));
    let mut entities = Entities::new(7);
    let mut enderman = Mob::new(MobKind::Enderman, DVec3::new(4.5, 145.0, 4.5), 0.0);
    enderman.persistent = true;
    enderman.carried_block = Some(Block::DIRT);
    entities.mobs.push(enderman);
    let mobs = entities.nether_mobs_to_string();
    assert!(mobs.contains(&format!("\"carried_block\":{}", Block::DIRT.0)), "{mobs}");

    assert_eq!(got, PINNED);
}

const PINNED: [(&str, u64); 5] = [
    ("region records", 1837856208967094997),
    ("chunks.bin", 5921469303811491655),
    ("stacks", 16656906198901769809),
    ("inventory", 5909938945728914338),
    ("falling and moving blocks", 6090955577181202042),
];
