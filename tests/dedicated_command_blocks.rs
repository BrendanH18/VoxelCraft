//! v1.11: a dedicated server's command blocks run with nobody online
//! (`BaseCommandBlock.performCommand` has no player check); a bare level
//! with no host and no server still runs nothing.
use std::sync::Arc;

use glam::IVec3;
use voxelcraft::commands::{LevelRef, Server};
use voxelcraft::entity::Entities;
use voxelcraft::rules::GameRules;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::command_block::{self as cb, Kind, State};
use voxelcraft::world::redstone_blocks as r;
use voxelcraft::world::terrain::{Dimension, Generator};

const P: IVec3 = IVec3::new(8, 150, 8);
/// `Direction.EAST`'s place in `DIRECTIONS`.
const EAST: u8 = 5;

/// The broadcasts and last output of an impulse block at `P` with
/// nobody in its level.
fn run_block(no_host: bool, command: &str, elsewhere: &[&str]) -> (Vec<String>, Option<String>) {
    let mut saved = rustc_hash::FxHashMap::default();
    saved.insert(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    let mut world = World::new_headless(Arc::new(Generator::new(1)), saved, 2);
    for _ in 0..10_000 {
        world.update(P.as_dvec3());
        if world.is_loaded(P) && world.is_block_ticking(P) {
            break;
        }
        std::thread::yield_now();
    }
    assert!(world.is_loaded(P));
    world.set_block(P, cb::encode(State { kind: Kind::Impulse, facing: EAST, conditional: false }));
    world.command_block_mut(P).unwrap().base.set_command(command);
    world.set_block(P - IVec3::X, r::REDSTONE_BLOCK);
    world.tick_redstone();
    let mut entities = Entities::new(1);
    let rules = GameRules::default();
    let levels = vec![LevelRef { dimension: Dimension::Overworld, world: &mut world, entities: &mut entities }];
    let mut server = Server::new(Vec::new(), Dimension::Overworld, levels, &rules, 7);
    server.no_host = no_host;
    server.max_players = no_host.then_some(20);
    server.list_elsewhere = elsewhere.to_vec();
    server.run_command_blocks(0);
    let said = server.outputs.iter().filter_map(|o| o.broadcast().map(std::borrow::Cow::into_owned)).collect();
    (said, world.command_block(P).unwrap().base.last_output.clone())
}

#[test]
fn an_empty_dedicated_server_still_runs_its_command_blocks() {
    assert_eq!(run_block(true, "/say hi", &[]).0, ["[@] hi"]);
    assert!(run_block(false, "/say hi", &[]).0.is_empty(), "a bare level with no host runs nothing");
}

#[test]
fn a_command_block_lists_players_even_when_they_are_all_elsewhere() {
    let (said, last) = run_block(true, "/list", &["Zed", "Alex"]);
    assert!(said.is_empty());
    assert_eq!(last.as_deref(), Some("[00:00:00] There are 2 of a max of 20 players online: Alex, Zed"));
}
