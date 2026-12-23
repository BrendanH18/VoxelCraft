//! v1.14 Track 14: Superflat worlds as they are played: a Nether portal
//! comes out on the grass, or on Java's ledge over The Void; a guest makes
//! the host's land itself; and structures can be off. See
//! `docs/verification/2026-12-22-v1.14-track-14-superflat.md`.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use glam::{DVec3, IVec3};
use voxelcraft::commands::locate::{Locate, STRUCTURES, search};
use voxelcraft::lan::headless::generated_host_with;
use voxelcraft::lan::{Connection, Packet};
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::CHUNK_SIZE_I;
use voxelcraft::world::terrain::{Dimension, Generation, Generator};
use voxelcraft::world::world_type::{FlatSettings, WorldKind, WorldOptions, flat};

#[path = "common/land.rs"]
mod land;

const SEED: u64 = 12345;

fn options(preset: &str) -> WorldOptions {
    WorldOptions::new(WorldKind::Flat(flat::preset(preset).unwrap().settings.clone()))
}

/// `layers;biome` with the biome's features and all its structures.
fn foreign_land(text: &str) -> WorldOptions {
    let settings = FlatSettings { features: true, structures: None, ..FlatSettings::default().with_text(text) };
    WorldOptions::new(WorldKind::Flat(settings))
}

fn generator(options: WorldOptions) -> Generator {
    Generator::with_options(SEED, Dimension::Overworld, Generation::LATEST, Arc::new(options))
}

/// The world with the land round (`x`, `z`) made.
fn loaded(options: WorldOptions, x: i32, z: i32) -> World {
    let mut world = World::new_headless(Arc::new(generator(options)), Default::default(), 2);
    let until = Instant::now() + Duration::from_secs(120);
    let near = [-CHUNK_SIZE_I, 0, CHUNK_SIZE_I];
    while !near.iter().all(|dx| near.iter().all(|dz| world.column_loaded(x + dx, z + dz))) {
        assert!(Instant::now() < until, "the land is made");
        world.update(DVec3::new(f64::from(x), 80.0, f64::from(z)));
        std::thread::sleep(Duration::from_millis(2));
    }
    world
}

/// `PortalForcer.createPortal` from a Nether portal at y 64: its sill lies in
/// the grass, where there is room for it.
#[test]
fn a_portal_from_the_nether_stands_on_flat_land() {
    let mut world = loaded(options("classic_flat"), 100, -40);
    let arrival = IVec3::new(100, 64, -40);
    let portal = world.create_portal(arrival, true).expect("a portal");
    assert_eq!((portal.min.y, portal.width, portal.height), (-60, 2, 3));
    assert!((portal.min - arrival).with_y(0).abs().max_element() <= 1, "{:?}: where they came out", portal.min);
    for x in -1..3 {
        for y in -1..4 {
            let frame = x == -1 || x == 2 || y == -1 || y == 3;
            let b = world.get_block(portal.min + IVec3::new(x, y, 0)).unwrap();
            assert_eq!((b == Block::OBSIDIAN, b.is_nether_portal()), (frame, !frame), "{x} {y}");
        }
    }
    // They step out onto the grass.
    for z in [-1, 1] {
        assert_eq!(world.get_block(portal.min + IVec3::new(0, -1, z)), Some(Block::GRASS));
        assert_eq!(world.get_block(portal.min + IVec3::new(0, 0, z)), Some(Block::AIR));
    }
    // The next trip finds it (`findClosestPortalPosition`).
    let found = world.find_portal(arrival + IVec3::new(9, 0, 9), 128).expect("found again");
    assert!((found - portal.min).abs().max_element() <= 2);
}

/// Far from The Void's platform there is no ground: `createPortal` builds
/// its ledge of obsidian at y 70.
#[test]
fn a_portal_from_the_nether_brings_its_own_floor_over_the_void() {
    let mut world = loaded(options("the_void"), 480, 480);
    let portal = world.create_portal(IVec3::new(480, 64, 480), true).expect("a portal");
    assert_eq!(portal.min.y, 70);
    for z in -1..=1 {
        for x in 0..2 {
            assert_eq!(world.get_block(portal.min + IVec3::new(x, -1, z)), Some(Block::OBSIDIAN), "{x} {z}");
        }
    }
    assert_eq!(world.get_block(portal.min - IVec3::Y * 2), Some(Block::AIR));
}

/// A guest gets the options with its welcome, and its own generator then
/// answers as the host's does: the chunks it is sent, and the colours, snow
/// lines and biomes it works out itself.
#[test]
fn a_guest_makes_the_hosts_flat_land() {
    // The layers of another dimension's biome too, with what grows and
    // stands on them.
    let foreign = [
        "minecraft:bedrock,60*minecraft:netherrack,minecraft:crimson_nylium;crimson_forest",
        "minecraft:bedrock,60*minecraft:netherrack,2*minecraft:basalt;basalt_deltas",
        "minecraft:bedrock,60*minecraft:netherrack,3*minecraft:soul_soil;soul_sand_valley",
        "minecraft:bedrock,130*minecraft:end_stone;end_highlands",
        "minecraft:end_stone;the_end",
    ];
    let presets = ["classic_flat", "tunnelers_dream", "snowy_kingdom", "the_void"].map(|p| (p, options(p)));
    for (preset, options) in presets.into_iter().chain(foreign.map(|text| (text, foreign_land(text)))) {
        let mut host = generated_host_with("127.0.0.1:0".parse().unwrap(), SEED, Arc::new(options.clone())).unwrap();
        let mut client = Connection::connect(host.address(), "Alex").unwrap();
        let until = Instant::now() + Duration::from_secs(60);
        let mut welcome = None;
        let mut chunks = BTreeMap::new();
        while welcome.is_none() || chunks.len() < 60 {
            assert!(Instant::now() < until, "{preset}: no welcome with its chunks");
            host.step().unwrap();
            for packet in client.poll().unwrap() {
                match packet {
                    Packet::Welcome { seed, options, .. } => {
                        welcome =
                            Some(Generator::with_options(seed, Dimension::Overworld, Generation::LATEST, options));
                    }
                    Packet::Chunk { pos, data } => {
                        // As it was first sent: the host sends what changes again.
                        chunks.entry(pos.to_array()).or_insert(data);
                    }
                    _ => {}
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let guest = welcome.unwrap();
        assert_eq!(**guest.options(), options);
        let own = generator(options);
        assert_eq!(land::alike(&own, &guest, &chunks), chunks.len(), "{preset}");
        for p in chunks.keys().map(|p| IVec3::from_array(*p)) {
            assert_eq!(guest.tint_biomes(p.x, p.z), own.tint_biomes(p.x, p.z));
            assert_eq!(guest.snow_lines(p.x, p.z), own.snow_lines(p.x, p.z));
        }
        client.close("Player left");
        host.close();
    }
}

/// "Generate Structures: Off" leaves the layers and what grows on them.
#[test]
fn flat_land_without_structures_is_the_same_land() {
    let on = generator(options("overworld"));
    let off = generator(WorldOptions { structures: false, ..options("overworld") });
    let from = IVec3::new(0, 0, 0);
    let mut found = Vec::new();
    for name in STRUCTURES {
        let what = Locate::Structure(name.into());
        found.extend(search(&on, from, &what));
        assert_eq!(search(&off, from, &what), None, "{name}");
    }
    assert!(found.len() >= 5, "{found:?}");
    let village = search(&on, from, &Locate::Structure("village".into())).unwrap();
    // The chunk its square lies in, whose ground is the grass at y -1.
    let c = (village - IVec3::Y).div_euclid(IVec3::splat(CHUNK_SIZE_I));
    let paths = |g: &Generator| g.generate(c).contains(Block::DIRT_PATH);
    assert_eq!((paths(&on), paths(&off)), (true, false), "the village at {village}");
}
