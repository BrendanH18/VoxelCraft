//! v1.14 Track 14: a Superflat world on a server, from its making to its
//! guests: the spawn point, a change that is saved, Optimize World, and the
//! world opened again.

use std::time::{Duration, Instant};

use glam::IVec3;
use voxelcraft::lan::Packet;
use voxelcraft::optimize;

use crate::app::Game;
use crate::app::mods::tests::Folder;
use crate::app::server::tests::{join_player, test_config};
use crate::world::block::Block;

/// Runs the server's loop until `done`.
fn run(host: &mut Game, client: &mut voxelcraft::lan::Connection, done: impl Fn(&Game) -> bool) {
    let until = Instant::now() + Duration::from_secs(60);
    while !done(host) {
        assert!(Instant::now() < until, "the server gets there");
        host.poll_lan();
        let centers = host.agents.chunk_loading_positions(&host.gamerules);
        host.world.set_player_centers(&centers);
        host.world.update_background();
        host.world.update_block_light();
        host.tick();
        host.send_lan_state();
        let _: Vec<Packet> = client.poll().unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn said(host: &mut Game, command: &str) -> String {
    host.run_console_command(command).iter().map(|t| t.to_string()).collect::<Vec<_>>().join("\n")
}

#[test]
fn a_superflat_server_is_made_changed_optimized_and_opened_again() {
    let f = Folder::new("superflat-server");
    let config = || {
        let mut config = test_config(&f.0);
        config.level_type = "minecraft:flat".into();
        config
    };
    let args = crate::parse_args_from(["--server".to_string()]).unwrap();
    let mut host = crate::app::server::open(&args, config()).unwrap();
    // Java's `flat` world preset: Classic Flat's layers.
    assert_eq!(host.world_spawn, IVec3::new(0, -60, 0));
    let mut alex = join_player(&mut host, "Alex");
    let near =
        |g: &Game| [(-20, -20), (20, -20), (-20, 20), (20, 20)].iter().all(|&(x, z)| g.world.column_loaded(x, z));
    run(&mut host, &mut alex, near);
    let layers =
        |g: &Game, x: i32, z: i32| [-64, -63, -62, -61, -60].map(|y| g.world.get_block(IVec3::new(x, y, z)).unwrap());
    let flat = [Block::BEDROCK, Block::DIRT, Block::DIRT, Block::GRASS, Block::AIR];
    assert_eq!((layers(&host, 5, 5), layers(&host, -7, 19)), (flat, flat));
    // The guest arrives on the grass, within the respawn radius.
    let line = said(&mut host, "execute as Alex at @s run setblock ~ -61 ~ minecraft:gold_block");
    assert!(line.contains("-61"), "{line}");
    let gold = |g: &Game| {
        (-12..=12)
            .flat_map(|x| (-12..=12).map(move |z| IVec3::new(x, -61, z)))
            .find(|p| g.world.get_block(*p) == Some(Block::GOLD_BLOCK))
    };
    let placed = gold(&host).expect("under Alex, where they came in");
    let village = said(&mut host, "execute positioned 0 0 0 run locate structure minecraft:village");
    assert!(village.starts_with("The nearest minecraft:village is at ["), "{village}");
    assert!(host.stop_server());
    drop((alex, host));

    let world = f.0.join("world");
    for optimized in [false, true] {
        if optimized {
            let progress = optimize::Progress::default();
            optimize::run(&world, true, &progress).unwrap();
            assert!(progress.total() > 0, "the changed chunk is there");
        }
        let mut host = crate::app::server::open(&args, config()).unwrap();
        assert_eq!(host.world_spawn, IVec3::new(0, -60, 0));
        assert!(host.world.generator.is_flat());
        let mut bo = join_player(&mut host, "Bo");
        run(&mut host, &mut bo, near);
        assert_eq!(gold(&host), Some(placed), "optimized: {optimized}");
        assert_eq!(layers(&host, placed.x + 3, placed.z - 3), flat);
        assert_eq!(said(&mut host, "execute positioned 0 0 0 run locate structure minecraft:village"), village);
        assert!(host.stop_server());
    }
}
