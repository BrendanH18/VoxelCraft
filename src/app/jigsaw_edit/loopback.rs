//! Open a dedicated guest's screen through use, then submit through the
//! connection. The host's player list is taken during packet dispatch.
use std::fs;
use std::time::{Duration, Instant};

use glam::DVec3;
use voxelcraft::lan::{Connection, Input};
use voxelcraft::nbt;

use super::*;
use crate::app::mods::tests::Folder;
use crate::app::server::tests::{join_player, start_test_server_with, test_config};

const CELL: IVec3 = IVec3::new(7, 146, 4);

fn wait_for<T>(game: &mut Game, guest: &mut Connection, check: impl Fn(&Game, Packet) -> Option<T>) -> T {
    guest.flush().unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        game.poll_lan();
        game.drive_lan(0.05);
        game.send_lan_state();
        for packet in guest.poll().unwrap() {
            if let Some(found) = check(game, packet) {
                return found;
            }
        }
        assert!(Instant::now() < deadline, "no guest response");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn open_edit(game: &mut Game, guest: &mut Connection, sequence: u32) -> Edit {
    game.agents.players.get_mut("Alex").unwrap().agent.session.player.pos = DVec3::new(4.5, 145.0, 4.5);
    guest.send(Packet::Input(Input { sequence, ..Default::default() })).unwrap();
    guest.send(Packet::Command("use_down".into())).unwrap();
    guest.send(Packet::Command("use_up".into())).unwrap();
    let edit = wait_for(game, guest, |_, packet| {
        let Packet::State(v) = packet else { return None };
        Edit::from_json(&v["command_edit"]["data"]["jigsaw"])
    });
    assert_eq!(edit.target.cell, CELL);
    edit
}

#[test]
fn jigsaw_guest_edit_and_generation_require_a_live_operator_and_survive_restart() {
    let dir = Folder::new("jigsaw-guest");
    let pack = dir.0.join("world/datapacks/guest");
    let data = pack.join("data/example");
    fs::create_dir_all(data.join("worldgen/template_pool")).unwrap();
    fs::create_dir_all(data.join("structure")).unwrap();
    fs::write(pack.join("pack.mcmeta"), r#"{"pack":{"description":"Guest test","min_format":129,"max_format":129}}"#)
        .unwrap();
    fs::write(
        data.join("worldgen/template_pool/start.json"),
        json!({
            "fallback":"minecraft:empty",
            "elements":[{"weight":1,"element":{"element_type":"minecraft:single_pool_element",
                "location":"example:piece","projection":"rigid","processors":"minecraft:empty"}}]
        })
        .to_string(),
    )
    .unwrap();
    let (root, _) = nbt::parse_compound_prefix(
        r#"{
      size:[1,1,1],palette:[{Name:"minecraft:jigsaw",Properties:{orientation:"up_north"}}],
      blocks:[{pos:[0,0,0],state:0,nbt:{name:"example:gate",final_state:"minecraft:glass"}}]
    }"#,
    )
    .unwrap();
    fs::write(data.join("structure/piece.nbt"), nbt::binary::write_compressed(&root)).unwrap();

    let open = || {
        let mut config = test_config(&dir.0);
        config.level_type = "flat".into();
        config.spawn_protection = 0;
        let mut game = start_test_server_with(config);
        game.world.load_ground_now(CELL, 0);
        game
    };
    let mut game = open();
    let mut alex = join_player(&mut game, "Alex");
    game.run_console_command("op Alex");
    game.run_console_command("gamemode creative Alex");
    game.sync_operators();
    game.world.place_by_command(CELL, Block::JIGSAW, true);
    let mut edit = open_edit(&mut game, &mut alex, 1);
    assert_eq!(edit.data, Entity::default());
    edit.data.name = "example:edited".into();
    edit.data.selection_priority = -4;
    alex.send(Packet::Jigsaw(edit.to_json().to_string())).unwrap();
    wait_for(&mut game, &mut alex, |g, _| (g.world.jigsaw_block(CELL) == Some(&edit.data)).then_some(()));

    let mut generate = open_edit(&mut game, &mut alex, 2);
    assert_eq!(generate.data, edit.data);
    generate.data.pool = "example:start".into();
    generate.data.target = "example:gate".into();
    generate.generate = Some((1, false));
    let target = CELL - IVec3::Z - IVec3::Y;
    for (command, expected) in [("deop Alex", "opped player"), ("op Alex", "isn't open")] {
        game.run_console_command(command);
        alex.send(Packet::Jigsaw(generate.to_json().to_string())).unwrap();
        wait_for(&mut game, &mut alex, |_, p| matches!(p,Packet::Chat(line) if line.contains(expected)).then_some(()));
        assert_eq!(game.world.get_block(target), Some(Block::AIR));
        assert_eq!(game.world.jigsaw_block(CELL), Some(&edit.data));
    }
    game.sync_operators();
    // Even a live operator cannot use an old editor on a replacement
    // in the same cell, or after leaving the block's interaction range.
    for sequence in [3, 4] {
        generate.target = open_edit(&mut game, &mut alex, sequence).target;
        if sequence == 3 {
            game.world.place_by_command(CELL, Block::AIR, true);
            game.world.place_by_command(CELL, Block::JIGSAW, true);
        } else {
            game.agents.players.get_mut("Alex").unwrap().agent.session.player.pos.x += 24.;
        }
        alex.send(Packet::Jigsaw(generate.to_json().to_string())).unwrap();
        wait_for(&mut game, &mut alex, |_, p| {
            matches!(p,Packet::Chat(line) if line.contains("no longer here")).then_some(())
        });
        assert_eq!(game.world.get_block(target), Some(Block::AIR));
        assert_eq!(game.world.jigsaw_block(CELL), Some(&Entity::default()));
    }
    generate.target = open_edit(&mut game, &mut alex, 5).target;
    let mut local = game.jigsaw_editor(game.jigsaw_data(CELL, 0).unwrap(), Editor::Local).unwrap();
    assert!(matches!(local.tick(&mut game), Step::Stay));
    // A template replaces the default north_up with up_north directly.
    // The new block entity has its own name even though both are jigsaws.
    game.run_console_command("place template example:piece 7 146 4");
    assert_ne!(game.world.get_block(CELL), Some(Block::JIGSAW));
    assert!(matches!(local.tick(&mut game), Step::Close));
    alex.send(Packet::Jigsaw(generate.to_json().to_string())).unwrap();
    wait_for(&mut game, &mut alex, |_, p| {
        matches!(p,Packet::Chat(line) if line.contains("no longer here")).then_some(())
    });
    assert_eq!(game.world.jigsaw_block(CELL).unwrap().name, "example:gate");
    game.world.place_by_command(CELL, Block::AIR, true);
    game.world.place_by_command(CELL, Block::JIGSAW, true);
    generate.target = open_edit(&mut game, &mut alex, 6).target;
    alex.send(Packet::Jigsaw(generate.to_json().to_string())).unwrap();
    wait_for(&mut game, &mut alex, |g, p| {
        if let Packet::Chat(line) = p {
            assert!(!line.starts_with("Error:"), "{line}");
        }
        (g.world.get_block(target) == Some(Block::GLASS)).then_some(())
    });
    game.save();
    drop(alex);
    drop(game.lan.host.take());
    drop(game);
    let game = open();
    assert_eq!(game.world.jigsaw_block(CELL), Some(&generate.data));
    assert_eq!(game.world.get_block(target), Some(Block::GLASS));
}
