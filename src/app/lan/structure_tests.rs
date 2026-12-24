//! A windowless client opens and edits a block over a dedicated server's
//! real connection. Authority and the selected world stay on the host.
use super::appearance_tests::{pair, send, settle};
use super::*;
use crate::app::keys::Action as A;
use crate::app::structure_block_edit::{Request, packet};
use voxelcraft::world::structure_block::{Action, Entity, Mode};

#[test]
fn structure_block_guest_save_survives_a_server_restart_and_powers_a_load() {
    use voxelcraft::world::redstone_blocks::REDSTONE_BLOCK;
    let (dir, mut host, mut guest) = pair("structure-restart");
    let cell = IVec3::new(11, 201, 8);
    let column = glam::IVec2::ZERO;
    host.run_console_command("op Alex");
    let alex = &mut host.agents.players.get_mut("Alex").unwrap().agent.session;
    alex.set_mode(GameMode::Creative);
    alex.player.pos = DVec3::new(8.5, 200.0, 8.5);
    host.sync_operators();
    host.world.load_test_column(column, 64);
    host.world.set_block(cell, Block::STRUCTURE_BLOCK);
    host.world.structure_author(cell, "Alex");
    host.world.set_block(cell + IVec3::X, Block::STONE);
    host.lan.peers[0].structure_edit = Request::new(&host, cell, 1);
    send(&mut host, &mut guest);
    let settings = Entity {
        mode: Mode::Save,
        name: "demo:restart".into(),
        offset: IVec3::X,
        size: IVec3::ONE,
        author: "Alex".into(),
        seed: i64::MAX,
        show_air: true,
        ..Entity::default()
    };
    let suggestions = |host: &Game| {
        let Packet::CommandSuggestions { words, .. } = host.answer_completion("Alex", 1, "/place template demo:res")
        else {
            unreachable!()
        };
        words
    };
    assert!(suggestions(&host).is_empty());
    guest.lan_send(Packet::StructureBlock(packet(1, Action::Save, &settings)));
    settle(&mut host, &mut guest);
    assert_eq!(host.world.structure_block(cell), Some(&settings));
    assert_eq!(suggestions(&host), ["demo:restart"]);
    let packs = host.data_packs.dir().unwrap();
    assert!(packs.parent().unwrap().join("generated/demo/structure/restart.nbt").is_file());
    assert!(host.stop_server());
    drop((host, guest));

    let mut host = super::appearance_tests::open(&dir);
    host.world.load_test_column(column, 64);
    assert_eq!(host.world.structure_block(cell), Some(&settings));
    let target = cell + IVec3::Z;
    host.run_console_command(r#"data merge block 11 201 8 {mode:"LOAD",posX:0,posZ:1,sizeX:0}"#);
    assert_eq!(host.world.get_block(cell), Some(Mode::Load.block()));
    assert_eq!(host.world.get_block(target), Some(Block::AIR));
    host.world.set_block(cell - IVec3::X, REDSTONE_BLOCK);
    host.run_command_blocks();
    assert_eq!(host.world.get_block(target), Some(Block::STONE));
    let loaded = host.world.structure_block(cell).unwrap();
    assert_eq!(loaded.size, IVec3::ONE);
    assert!(loaded.powered);
    assert_eq!(loaded.author, "?");
    drop(host);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn structure_block_guest_use_commit_replay_replacement_and_revocation() {
    let (dir, mut host, mut guest) = pair("structure-editor");
    let at = DVec3::new(8.5, 200.0, 8.5);
    let cell = IVec3::new(11, 201, 8);
    host.run_console_command("op Alex");
    let alex = &mut host.agents.players.get_mut("Alex").unwrap().agent.session;
    alex.set_mode(GameMode::Creative);
    alex.player.pos = at;
    host.sync_operators();
    host.world.load_test_column(glam::IVec2::ZERO, 64);
    assert!(host.world.set_block(cell, Block::STRUCTURE_BLOCK));
    host.world.structure_author(cell, "Ada");
    send(&mut host, &mut guest);
    guest.mouse_grabbed = true;
    (guest.session.player.yaw, guest.session.player.pitch) = (0., 0.);
    guest.press(A::Use);
    settle(&mut host, &mut guest);
    host.drive_lan(0.05);
    send(&mut host, &mut guest);
    assert!(guest.menu.is_open());
    let request = host.lan.peers[0].structure_edit.as_ref().unwrap();
    assert!(request.pending.is_none());
    let serial = request.serial;

    let edit = |serial, name: &str| {
        Packet::StructureBlock(packet(
            serial,
            Action::Update,
            &Entity {
                name: name.into(),
                mode: Mode::Save,
                author: "forged".into(),
                powered: true,
                show_air: true,
                size: IVec3::new(4, 3, 2),
                ..Entity::default()
            },
        ))
    };
    guest.lan_send(edit(serial.wrapping_add(1), "stale"));
    settle(&mut host, &mut guest);
    assert!(host.world.structure_block(cell).unwrap().name.is_empty());
    guest.lan_send(edit(serial, "shed"));
    settle(&mut host, &mut guest);
    let saved = host.world.structure_block(cell).unwrap().clone();
    assert_eq!(saved.name, "minecraft:shed");
    assert_eq!(saved.author, "Ada");
    assert!(!saved.powered);
    assert_eq!(host.world.get_block(cell), Some(Mode::Save.block()));
    assert_eq!(host.world.structure_previews(at), guest.world.structure_previews(at));
    assert_eq!(guest.world.structure_previews(at).len(), 1);
    guest.lan_send(edit(serial, "replay"));
    settle(&mut host, &mut guest);
    assert_eq!(host.world.structure_block(cell), Some(&saved));

    let open = |host: &mut Game, guest: &mut Game, n| {
        host.lan.peers[0].structure_edit = Request::new(host, cell, n);
        send(host, guest);
        assert!(host.lan.peers[0].structure_edit.as_ref().unwrap().pending.is_none());
    };
    open(&mut host, &mut guest, 4);
    guest.lan_send(Packet::StructureBlock(json!({"serial":4,"action":"cancel"}).to_string()));
    guest.lan_send(edit(4, "canceled"));
    settle(&mut host, &mut guest);
    assert_eq!(host.world.structure_block(cell), Some(&saved));
    open(&mut host, &mut guest, 5);
    host.world.set_block(cell, Block::AIR);
    host.world.set_block(cell, Block::STRUCTURE_BLOCK);
    guest.lan_send(edit(5, "replaced"));
    settle(&mut host, &mut guest);
    assert!(host.world.structure_block(cell).unwrap().name.is_empty());

    open(&mut host, &mut guest, 6);
    host.run_console_command("deop Alex");
    guest.lan_send(edit(6, "lost_access"));
    settle(&mut host, &mut guest);
    assert!(host.world.structure_block(cell).unwrap().name.is_empty());
    host.world.set_structure_block(cell, saved);
    host.sync_operators();
    send(&mut host, &mut guest);
    assert!(guest.world.structure_previews(at).is_empty());
    host.agents.players.get_mut("Alex").unwrap().agent.session.set_mode(GameMode::Spectator);
    send(&mut host, &mut guest);
    assert_eq!(guest.world.structure_previews(at).len(), 1);
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}
