//! A windowless server and guest share a process, but exchange the real
//! login, travel, map and effect packets over TCP.

use super::appearance_tests::{open, pump, send, settle};
use super::*;
use crate::app::mods::tests::Folder;
use crate::app::startup::WorldData;
use crate::item::Item;
use crate::particles::{Burst, Kind, Request};
use crate::world::custom_dimension::{self, Registry};
use crate::world::maps::MapData;
use crate::world::world_type::{FlatSettings, WorldKind};
use std::fs;
use voxelcraft::datapack::repository::new_pack_mcmeta;

const ROOM: &str = "lan:rooms/the_blue_room";

fn make_pack(folder: &Folder, kind: WorldKind) {
    let pack = folder.0.join("world/datapacks/rooms");
    let dir = pack.join("data/lan/dimension/rooms");
    fs::create_dir_all(&dir).unwrap();
    fs::write(pack.join("pack.mcmeta"), new_pack_mcmeta("Rooms")).unwrap();
    let data = json!({"type":"minecraft:overworld","generator":kind.to_json()});
    fs::write(dir.join("the_blue_room.json"), data.to_string()).unwrap();
}

fn joining(folder: &Folder, host: &Game) -> Game {
    let address = host.lan.host.as_ref().unwrap().address;
    let args = ["--join", &address.to_string(), "--profile", "Alex", "--screenshot", "unused.png"].map(String::from);
    let args = crate::parse_args_from(args).unwrap();
    let shell = folder.shell(Default::default(), false);
    let mut guest = Game::start(shell, &args, &folder.0, "lan-client", None, WorldData::guest());
    guest.lan.client = Some(Connection::connect(address, "Alex").unwrap());
    guest.lan.offline_render_distance = Some(2);
    guest.arrival = None;
    guest.placed = true;
    guest
}

fn hearts(pos: DVec3) -> (DVec3, Value) {
    let mut burst = Burst::new(Kind::Heart, pos, 3);
    burst.forced = true;
    (pos, Request::Burst(burst).to_json().unwrap())
}

#[test]
fn end_credits_suspend_prediction_even_when_the_return_level_is_the_end() {
    let f = Folder::new("lan-end-home");
    let mut host = open(&f.0);
    let mut guest = super::appearance_tests::join(&f.0, &mut host, "Alex");
    let i = host.open_level(Dimension::End);
    host.levels[i].world.load_test_column(glam::IVec2::ZERO, 63);
    host.run_console_command("execute in the_end run tp Alex 8.5 64 8.5");
    host.resolve_player_trips();
    send(&mut host, &mut guest);
    assert_eq!(guest.dimension, Dimension::End);
    guest.tick_lan_client();
    assert!(!guest.lan.predictions.is_empty());
    host.with_level(i, |g| {
        let b = g.agents.players.get_mut("Alex").unwrap();
        b.agent.session.set_spawn_point(Dimension::End, IVec3::new(8, 64, 8), [0.0; 2]);
        b.credits_pending = true;
        g.guest_portals();
    });
    assert_eq!(host.player_trips[0].to, Dimension::End);
    assert!(host.player_trips[0].credits.is_some());
    host.send_lan_state();
    pump(&mut host, &mut guest, |g| !g.lan.ready);
    assert!(!host.player_trips[0].needs_welcome);
    for _ in 0..132 {
        guest.tick_lan_client();
        host.poll_lan();
        guest.poll_lan();
    }
    assert!(guest.lan.predictions.is_empty());
    assert_eq!(guest.lan.lost, None);
    host.credits_done("Alex");
    host.resolve_player_trips();
    assert!(host.player_trips.is_empty());
    send(&mut host, &mut guest);
    assert!(guest.lan.ready);
    assert_eq!(guest.dimension, Dimension::End);
}

#[test]
fn a_guest_travels_to_a_packed_level_keeps_maps_and_rejoins_there() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("lan-custom-room");
    make_pack(&f, WorldKind::Flat(FlatSettings::default()));
    let mut host = open(&f.0);
    let room = Dimension::from_name(ROOM).unwrap();
    let definitions = host.data_packs.dimensions.text().to_string();
    let mut guest = joining(&f, &host);
    // The host must send its own snapshot even when the guest has no
    // local packs. This test's games share the active name lookup.
    Registry::default().install();
    pump(&mut host, &mut guest, |g| g.lan.welcomed);
    assert_eq!(custom_dimension::active_text(), definitions);
    assert_eq!(guest.dimension, Dimension::Overworld);
    assert!(!guest.world.generator.is_flat());
    let mut map = MapData::fresh(0, 0, 0, room, true, false);
    map.locked = true;
    map.colors[31] = 42;
    let stack = host.world.maps.create(map, Item::FILLED_MAP);
    let id = stack.map_id.unwrap();
    let agent = &mut host.agents.players.get_mut("Alex").unwrap().agent;
    agent.session.inventory.slots[1] = Some(stack);
    host.lan.effects.push(hearts(agent.session.player.pos));
    send(&mut host, &mut guest);
    assert_eq!(guest.world.maps.maps[&id], host.world.maps.maps[&id]);
    assert!(guest.particles.pool.iter().any(|p| p.style == Kind::Heart));
    guest.lan_command("inventory");
    settle(&mut host, &mut guest);
    assert!(guest.inventory_open);
    guest.tick_lan_client();
    assert!(!guest.lan.predictions.is_empty());
    guest.particles.portal_sounds.push(DVec3::ZERO);
    guest.body.container = Container::Chest(IVec3::ZERO);
    guest.lan.sign_serial = Some(19);

    // The Welcome leaves the old effects and prediction behind while the
    // host loads the new ground. Its carried map already has a full image.
    let reply = host.run_console_command(&format!("execute in {ROOM} run tp Alex 8.5 -60 8.5"));
    assert!(host.player_trips.iter().any(|t| t.to == room), "{reply:?}");
    host.send_lan_state();
    pump(&mut host, &mut guest, |g| g.dimension == room);
    assert!(!guest.lan.ready);
    assert!(!guest.inventory_open && guest.lan.predictions.is_empty());
    assert!(matches!(guest.body.container, Container::Inventory));
    assert!(guest.lan.sign_serial.is_none());
    assert!(guest.particles.pool.iter().next().is_none());
    assert!(guest.particles.portal_sounds.is_empty());
    assert_eq!(guest.mobs.entities.dimension, room);
    assert_eq!(guest.world.maps.maps[&id].colors[31], 42);
    let until = Instant::now() + Duration::from_secs(60);
    let grass = IVec3::new(8, -61, 8);
    while !guest.lan.ready || !guest.world.is_loaded(grass) {
        assert!(Instant::now() < until, "waiting for the room");
        guest.tick_lan_client();
        if !guest.lan.ready {
            assert!(guest.lan.predictions.is_empty());
        }
        host.poll_lan();
        host.tick();
        host.send_lan_state();
        guest.poll_lan();
        assert!(guest.lan.lost.is_none(), "{:?}", guest.lan.lost);
        std::thread::sleep(Duration::from_millis(3));
    }
    assert_eq!(host.dimension, Dimension::Overworld);
    assert_eq!(guest.world.get_block(grass), Some(Block::GRASS));
    let i = host.level_index(room).unwrap();
    let generator = &host.levels[i].world.generator;
    let remote = &guest.world.generator;
    assert!(remote.is_flat());
    assert_eq!(
        (remote.seed, remote.generation, remote.options()),
        (generator.seed, generator.generation, generator.options())
    );
    let c = chunk_of(grass);
    assert!(ChunkData::diff(&remote.generate(c), &generator.generate(c), 0).is_some());

    // Only the changed pixel is sent. Only this level's hearts are seen.
    let at = guest.session.player.pos;
    host.world.maps.maps.get_mut(&id).unwrap().colors[17] = 53;
    host.lan.effects.push(hearts(at));
    guest.particles.clear();
    send(&mut host, &mut guest);
    assert_eq!(guest.world.maps.maps[&id], host.world.maps.maps[&id]);
    assert!(!guest.particles.pool.iter().any(|p| p.style == Kind::Heart));
    host.levels[i].effects.push(hearts(at));
    send(&mut host, &mut guest);
    assert!(guest.particles.pool.iter().any(|p| p.style == Kind::Heart));
    assert!(host.stop_server());
    drop((host, guest));

    // The first Welcome after restarting names the custom level, and the
    // map must be whole again for this new connection.
    let mut host = open(&f.0);
    let mut guest = joining(&f, &host);
    host.data_packs.dimensions.install();
    pump(&mut host, &mut guest, |g| g.lan.welcomed);
    assert_eq!(guest.dimension, room);
    assert!(guest.world.generator.is_flat());
    send(&mut host, &mut guest);
    assert_eq!(guest.world.maps.maps[&id].colors[17], 53);
    assert_eq!(guest.world.maps.maps[&id].dimension, room);
    assert!(host.stop_server());
}

#[test]
fn reload_keeps_the_login_snapshot_and_the_next_host_can_clear_it() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("lan-custom-reload");
    make_pack(&f, WorldKind::Debug);
    let mut host = open(&f.0);
    let original = host.data_packs.dimensions.clone();
    make_pack(&f, WorldKind::Flat(FlatSettings::default()));
    let reply = host.run_console_command("reload");
    assert!(reply.iter().any(|line| line.contains("Reloading!")), "{reply:?}");
    host.tick();
    let mut guest = joining(&f, &host);
    pump(&mut host, &mut guest, |g| g.lan.welcomed);
    assert_eq!(custom_dimension::active_text(), original.text());
    assert_eq!(guest.lan.client.as_ref().unwrap().host_dimensions().unwrap().custom(), original.custom());
    assert!(host.stop_server());
    drop((host, guest));

    // Reopening reads the changed file. The same name can now mean
    // different terrain, even with the previous definition still active.
    let mut host = open(&f.0);
    let flat = host.data_packs.dimensions.clone();
    assert_ne!(flat.custom(), original.custom());
    let mut guest = joining(&f, &host);
    original.install();
    pump(&mut host, &mut guest, |g| g.lan.welcomed);
    assert_eq!(custom_dimension::active_text(), flat.text());
    assert_eq!(guest.lan.client.as_ref().unwrap().host_dimension(ROOM), Some(flat.custom()[0]));
    assert!(host.stop_server());
    drop((host, guest));

    let other = Folder::new("lan-no-custom-levels");
    let mut host = open(&other.0);
    let mut guest = joining(&other, &host);
    original.install();
    assert!(Dimension::from_name(ROOM).is_some());
    pump(&mut host, &mut guest, |g| g.lan.welcomed);
    assert!(Dimension::from_name(ROOM).is_none());
    assert!(custom_dimension::active_text().is_empty());
    assert!(host.stop_server());
}
