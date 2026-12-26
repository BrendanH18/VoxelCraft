//! An isolated host snapshot, a guest with no local packs, and a returning
//! player in the headless protocol harness. Only this test installs names.
use std::collections::BTreeMap;
use std::net::TcpStream;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use glam::DVec3;
use serde_json::json;
use voxelcraft::item::Item;
use voxelcraft::lan::headless::{HeadlessHost, generated_host_with};
use voxelcraft::lan::{Connection, GAME_VERSION, PROTOCOL, Packet, maps, mods::ModList};
use voxelcraft::world::custom_dimension::{self, Registry};
use voxelcraft::world::maps::MapData;
use voxelcraft::world::terrain::{Dimension, Generation, Generator};
use voxelcraft::world::world_type::{WorldKind, WorldOptions};

#[path = "common/land.rs"]
mod land;

const CAVE: &str = "demo:rooms/other_nether";
const SEED: u64 = 12345;

fn definitions() -> Registry {
    let cave = include_str!("../docs/custom-dimensions.md")
        .split("```json")
        .skip(1)
        .filter_map(|f| f.split("```").next())
        .find(|s| s.contains("minecraft:checkerboard"))
        .expect("documented checkerboard level");
    let cave: serde_json::Value = serde_json::from_str(cave).unwrap();
    Registry::from_text(&json!({CAVE:cave}).to_string()).unwrap()
}

#[track_caller]
fn until(host: &mut HeadlessHost, client: &mut Connection, mut done: impl FnMut(Packet) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        assert!(Instant::now() < deadline, "waiting for the host");
        client.flush().unwrap();
        host.step().unwrap();
        for packet in client.poll().unwrap() {
            if done(packet) {
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Inspect the raw frames, before Connection's guest-side checks consume
/// either list. A previous protocol cannot learn anything about this world.
fn check_order(host: &mut HeadlessHost, expected: &str) {
    for protocol in [PROTOCOL - 1, PROTOCOL] {
        let mut guest = Connection::new(TcpStream::connect(host.address()).unwrap()).unwrap();
        guest.send(Packet::Hello { protocol, version: GAME_VERSION.into(), profile: "Probe".into() }).unwrap();
        until(host, &mut guest, |packet| {
            if protocol == PROTOCOL {
                assert!(matches!(packet, Packet::HostMods(_)));
            } else {
                assert!(matches!(packet, Packet::Disconnect(reason) if reason.starts_with("Version mismatch")));
            }
            true
        });
        if protocol != PROTOCOL {
            continue;
        }
        guest.send(Packet::GuestMods(ModList::default())).unwrap();
        let mut definitions = false;
        until(host, &mut guest, |p| match p {
            Packet::Dimensions(text) if !definitions => {
                assert_eq!(text, expected);
                definitions = true;
                false
            }
            Packet::Welcome { .. } if definitions => true,
            _ => panic!("login out of order"),
        });
        // A joined guest still cannot supply or replace the host's levels.
        guest.send(Packet::Dimensions(String::new())).unwrap();
        until(host, &mut guest, |p| matches!(p, Packet::Disconnect(_)));
    }
}

/// Keep the player at the specified coordinates until the command reaches
/// the host. Inspect its target before any exit portal can move the player.
fn travel(host: &mut HeadlessHost, client: &mut Connection, pos: DVec3, to: Dimension) -> DVec3 {
    client.send(Packet::Command(format!("dimension {}", to.name()))).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while host.dimension_of("Alex") != to {
        assert!(Instant::now() < deadline, "waiting to leave for {to:?}");
        host.players.get_mut("Alex").unwrap().player.pos = pos;
        client.flush().unwrap();
        host.step().unwrap();
    }
    host.players["Alex"].player.pos
}

/// Unlike the in-process pair, this guest cannot share the host's registry.
fn visit_in_another_process(host: &mut HeadlessHost) {
    let mut guest = Command::new(env!("CARGO_BIN_EXE_voxelcraft-lan"))
        .args(["--join", &host.address().to_string(), "--profile", "Sam", "--ticks", "40"])
        .args(["--command", &format!("dimension {CAVE}")])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while guest.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "guest did not finish");
        host.step().unwrap();
        std::thread::sleep(Duration::from_millis(20));
    }
    let output = guest.wait_with_output().unwrap();
    let log = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success() && log.contains("entered overworld") && log.contains(&format!("entered {CAVE}")),
        "{log}"
    );
    assert_eq!(log.matches("handshake in").count(), 1, "{log}");
}

#[test]
fn the_harness_streams_a_scaled_custom_level_and_restores_it_without_local_packs() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("custom-lan-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let registry = definitions();
    let cave = registry.custom()[0];
    let options = Arc::new(WorldOptions { kind: WorldKind::Debug, structures: false });
    let start = |snapshot: &Registry| {
        snapshot.install();
        let host = generated_host_with("127.0.0.1:0".parse().unwrap(), SEED, options.clone())
            .unwrap()
            .with_saves(dir.clone())
            .unwrap();
        Registry::default().install();
        host
    };
    let mut host = start(&registry);
    check_order(&mut host, registry.text());
    let mut client = Connection::connect(host.address(), "Alex").unwrap();
    until(&mut host, &mut client, |p| matches!(p, Packet::Welcome { dimension, .. } if dimension == "overworld"));
    assert!(custom_dimension::active_text().is_empty(), "reading a socket doesn't install a world");
    assert_eq!(client.host_dimension(CAVE), Some(cave));
    client.host_dimensions().unwrap().install();

    let mut map = MapData::fresh(0, 0, 0, cave, true, false);
    map.locked = true;
    map.colors[41] = 33;
    let stack = host.world.maps.create(map, Item::FILLED_MAP);
    let id = stack.map_id.unwrap();
    host.players.get_mut("Alex").unwrap().session.inventory.slots[0] = Some(stack);
    let target = travel(&mut host, &mut client, DVec3::new(800.25, 80.0, -400.25), cave);
    assert_eq!(target, DVec3::new(100.5, 80.0, -50.5));

    let mut guest = None;
    let mut chunks = BTreeMap::new();
    let mut images = BTreeMap::new();
    until(&mut host, &mut client, |p| {
        match p {
            Packet::Welcome { seed, generation, dimension, options: received, .. } => {
                assert_eq!(dimension, CAVE);
                assert_eq!((seed, generation, &received), (SEED, Generation::LATEST.number(), &options));
                let d = Dimension::from_name(&dimension).unwrap();
                guest = Some(Generator::with_options(seed, d, Generation::LATEST, received));
                chunks.clear();
            }
            Packet::Map(p) => maps::apply(&mut images, &p),
            Packet::Chunk { pos, data } if guest.is_some() => {
                chunks.entry(pos.to_array()).or_insert(data);
            }
            Packet::Disconnect(reason) => panic!("{reason}"),
            _ => {}
        }
        chunks.len() >= 24 && images.contains_key(&id)
    });
    let guest = guest.unwrap();
    assert_eq!(guest.shape, Dimension::Nether);
    assert!(!guest.is_debug());
    let own = host.world.generator.sibling(cave);
    // Use the transmitted definition even when the guest has no copy on disk.
    for (x, z, biome) in [
        (0, 0, "crimson_forest"),
        (63, 63, "crimson_forest"),
        (64, 63, "warped_forest"),
        (-1, 0, "warped_forest"),
        (64, -1, "crimson_forest"),
    ] {
        assert_eq!(guest.nether_biome(x, z).unwrap().name(), biome);
        assert_eq!(own.nether_biome(x, z), guest.nether_biome(x, z));
    }
    assert!(land::alike(&own, &guest, &chunks) * 2 > chunks.len());
    assert_eq!(images[&id], host.world.maps.maps[&id]);
    host.world.maps.maps.get_mut(&id).unwrap().colors[77] = 54;
    until(&mut host, &mut client, |p| {
        if let Packet::Map(p) = p {
            assert_eq!(p.patch.as_ref().map(|p| (p.2, p.3)), Some((1, 1)));
            maps::apply(&mut images, &p);
            return true;
        }
        false
    });
    assert_eq!(images[&id], host.world.maps.maps[&id]);
    host.close();
    drop((host, client));

    let mut host = start(&registry);
    let mut client = Connection::connect(host.address(), "Alex").unwrap();
    until(&mut host, &mut client, |p| {
        if let Packet::Welcome { dimension, .. } = p {
            assert_eq!(dimension, CAVE);
            return true;
        }
        false
    });
    assert_eq!(client.host_dimension(CAVE), Some(cave));
    assert_eq!(host.dimension_of("Alex"), cave);
    assert!(custom_dimension::active_text().is_empty());
    client.host_dimensions().unwrap().install();
    // Scale first, then clamp to the destination border. Only X crosses it.
    host.world.border.set_size(3000.0);
    let target = travel(&mut host, &mut client, DVec3::new(201.25, 80.0, -131.75), Dimension::Overworld);
    assert_eq!(target, DVec3::new(1499.5, 80.0, -1053.5));
    until(&mut host, &mut client, |p| matches!(p, Packet::Welcome { dimension, .. } if dimension == "overworld"));
    assert_eq!(host.dimension_of("Alex"), Dimension::Overworld);
    client.close("Player left");
    visit_in_another_process(&mut host);
    host.close();
    drop(host);

    // Sam was saved in the cave. Even if the previous guest's definitions
    // are still active, this server has no such level.
    let mut host = start(&Registry::default());
    registry.install();
    let mut client = Connection::connect(host.address(), "Sam").unwrap();
    until(&mut host, &mut client, |p| matches!(p, Packet::Welcome { dimension, .. } if dimension == "overworld"));
    assert!(client.host_dimension(CAVE).is_none());
    client.send(Packet::Command(format!("dimension {CAVE}"))).unwrap();
    until(&mut host, &mut client, |p| matches!(p, Packet::Chat(s) if s.contains("no dimension")));
    assert_eq!(host.dimension_of("Sam"), Dimension::Overworld);
    client.host_dimensions().unwrap().install();
    assert!(custom_dimension::active_text().is_empty());
    host.close();
    drop(host);
    let _ = std::fs::remove_dir_all(dir);
}
