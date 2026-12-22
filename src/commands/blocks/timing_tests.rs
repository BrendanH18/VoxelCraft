//! v1.13 Track 14: what naming block states costs. Run with
//! `cargo test --profile ci --lib commands::blocks::timing -- --ignored --nocapture`.

use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;

use super::*;
use crate::commands::LevelRef;
use crate::entity::Entities;
use crate::rules::GameRules;
use crate::world::World;
use crate::world::chunk::ChunkData;
use crate::world::terrain::Generator;

/// The best of seven goes at `work`, which does `n` things, for each of them.
fn show(what: &str, n: usize, work: &mut dyn FnMut()) {
    let best = (0..7).map(|_| {
        let start = Instant::now();
        work();
        start.elapsed()
    });
    let best = best.min().unwrap();
    println!("{what}: {:.1} ns each, {:.2} ms in all", best.as_nanos() as f64 / n as f64, best.as_secs_f64() * 1e3);
}

#[test]
#[ignore = "a measurement"]
fn how_long_the_names_take() {
    let start = Instant::now();
    state_java_id(Block::STONE);
    println!("the ids, once: {:.1} ms", start.elapsed().as_secs_f64() * 1e3);
    let start = Instant::now();
    black_box(properties(Block::STONE));
    println!("the first look at properties: {:.1} ms", start.elapsed().as_secs_f64() * 1e3);
    let all: Vec<Block> = (0..STATE_CAPACITY as u16).map(Block).filter(|b| state_java_id(*b).is_some()).collect();
    show("a state's properties", all.len(), &mut || all.iter().for_each(|b| drop(black_box(properties(*b)))));
    show("a block for a mod's event", all.len(), &mut || {
        all.iter().for_each(|b| drop(black_box(crate::mods::events::block_json(*b))));
    });
    for text in ["stone", "oak_stairs[facing=east,half=top]", "water[level=3]", "oak_log[axis=x]"] {
        show(&format!("reading {text}"), 1000, &mut || {
            for _ in 0..1000 {
                black_box(BlockArg::parse(&mut Reader::new(text, &[])).is_ok());
            }
        });
        show(&format!("reading {text} as a test"), 1000, &mut || {
            for _ in 0..1000 {
                black_box(BlockTest::parse(&mut Reader::new(text, &[])).is_ok());
            }
        });
    }

    let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
    world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    let (mut entities, rules) = (Entities::new(7), GameRules::default());
    let mut run = |line: &str| {
        let level = LevelRef { dimension: Dimension::Overworld, world: &mut world, entities: &mut entities };
        let mut server = Server::new(Vec::new(), Dimension::Overworld, vec![level], &rules, 7);
        let reply = server.run_as_server(crate::agent::PermissionLevel::Owners, IVec3::ZERO, line);
        reply.errors.first().cloned()
    };
    const ALL: &str = "0 128 0 31 159 31";
    for (there, test) in [
        ("oak_stairs[facing=east]", "oak_stairs[facing=west]"),
        ("oak_stairs[facing=east]", "#minecraft:logs[axis=y]"),
        ("oak_stairs[facing=east]", "stone"),
        ("oak_fence", "oak_fence[waterlogged=true]"),
        ("oak_fence", "oak_fence[north=false,south=false]"),
    ] {
        println!("{:?}", run(&format!("fill {ALL} {there} strict")));
        let line = format!("fill {ALL} stone replace {test}");
        show(&format!("/fill over {there} replacing {test}"), 32_768, &mut || drop(black_box(run(&line))));
    }
}
