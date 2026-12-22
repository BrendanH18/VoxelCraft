//! v1.13 Track 5: `block.random_tick` and `block.neighbour`, which only the
//! mod whose block it is hears, and only when it subscribed.

#[path = "mod_content/gems.rs"]
#[allow(dead_code)]
mod gems;
#[path = "fixtures/mods/support.rs"]
#[allow(dead_code)]
mod support;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use glam::{DVec3, IVec3};
use serde_json::{Value, json};
use voxelcraft::mods::{Installed, Mods, Side, WorldInfo};
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::terrain::Generator;

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn heard(mods: &Mods, id: &str) -> Vec<Value> {
    mods.deliver(None);
    let taken = mods.with_me(id, |me| {
        let keys: Vec<String> = me.storage.keys("").map(String::from).collect();
        let all: Vec<_> = keys.iter().map(|k| me.storage.get(k).unwrap().clone()).collect();
        keys.iter().for_each(|k| {
            me.storage.delete(k);
        });
        all
    });
    taken.unwrap()
}

#[test]
fn a_mod_hears_of_its_own_blocks_only() {
    gems::load(&[gems::gems(), gems::alloys()]);
    let f = Folder(std::env::temp_dir().join(format!("vc-own-blocks-{}", std::process::id())));
    let _ = fs::remove_dir_all(&f.0);
    let events = json!({"events": ["block.random_tick", "block.neighbour"]});
    // "alloys" has blocks too, but asked for neither event.
    let quiet = json!({"events": ["tick"]});
    for (id, subscribe) in [("gems", &events), ("alloys", &quiet), ("other", &events)] {
        let dir = f.0.join("mods").join(id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("mod.json"), support::manifest(id, json!({"server": "s.wasm"}))).unwrap();
        fs::write(dir.join("s.wasm"), support::recorder(subscribe.clone(), "")).unwrap();
    }
    let info = WorldInfo { name: "Test".into(), dir: Some(f.0.join("world")), seed: 7, ..Default::default() };
    let mods = Mods::start(&Installed::load(&f.0.join("mods")), Side::Server, info);

    let mut w = World::new_remote(Arc::new(Generator::new(7)), 2);
    for x in -1..=1 {
        for z in -1..=1 {
            w.receive_chunk(IVec3::new(x, 4, z), Arc::new(ChunkData::Uniform(Block::AIR)));
        }
    }
    w.mods = mods.clone();
    let at = IVec3::new(8, 140, 8);
    let crystal = Block::from_name("gems:crystal").unwrap();
    w.set_block(at, crystal);
    assert!(heard(&mods, "gems").is_empty(), "its own arrival isn't a neighbour's change");

    w.set_block(at + IVec3::X, Block::STONE);
    let events = heard(&mods, "gems");
    let own = json!({
        "event": "block.neighbour", "tick": 0, "level": "minecraft:overworld", "pos": [8, 140, 8],
        "block": {"id": "gems:crystal", "properties": {}},
    });
    assert_eq!(events, [own.clone()]);
    // Next to nothing of a mod's.
    w.set_block(at + IVec3::X * 4, Block::STONE);
    assert!(heard(&mods, "gems").is_empty());

    for _ in 0..100 {
        w.tick_random_speed(0.05, DVec3::new(8.0, 140.0, 8.0), 512);
    }
    let events = heard(&mods, "gems");
    assert!(!events.is_empty());
    for e in &events {
        let mut wanted = own.clone();
        wanted["event"] = "block.random_tick".into();
        assert_eq!(*e, wanted);
    }
    // Without a subscription, and in a mod whose block it isn't.
    let theirs = Block::from_name("alloys:bronze").unwrap();
    w.set_block(at + IVec3::Y * 3, theirs);
    w.set_block(at + IVec3::Y * 4, Block::STONE);
    assert!(heard(&mods, "alloys").is_empty());
    assert!(heard(&mods, "other").is_empty());
    assert!(heard(&mods, "gems").is_empty());
}
