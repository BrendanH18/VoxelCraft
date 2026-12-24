//! v1.14 Track 0: a world's options where the game generates it: with
//! structures off nothing builds one, and nothing that looks for one finds
//! it; a flat world's own list decides for its Overworld alone; a guest gets
//! the options with its welcome, in every dimension, and refuses ones it
//! can't read. See
//! `docs/verification/2026-12-22-v1.14-track-0-world-options.md`.

use std::collections::BTreeMap;
use std::io::Write;
use std::net::TcpListener;
use std::sync::Arc;
use std::time::{Duration, Instant};

use glam::{DVec3, IVec3};
use voxelcraft::agent::{Agent, Command};
use voxelcraft::commands::locate::{Locate, STRUCTURES, search};
use voxelcraft::entity::Entities;
use voxelcraft::inventory::Stack;
use voxelcraft::item::Item;
use voxelcraft::lan::headless::{HeadlessHost, generated_host_with};
use voxelcraft::lan::{Connection, Packet};
use voxelcraft::world::World;
use voxelcraft::world::biome::Biome;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::{CHUNK_SIZE_I, ChunkData, chunk_of};
use voxelcraft::world::maps::{explorer_map, explorer_map_stack};
use voxelcraft::world::terrain::{Dimension, Generation, Generator};
use voxelcraft::world::world_type::{FlatSettings, StructureSet, StructureSets, WorldKind, WorldOptions};
use voxelcraft::world::{camp_maps, end_blocks::PURPUR_BLOCK, explorer_maps, overworld_blocks::PRISMARINE, trial};

#[path = "common/land.rs"]
mod land;

const SEED: u64 = 12345;
const DIMENSIONS: [Dimension; 3] = [Dimension::Overworld, Dimension::Nether, Dimension::End];

fn generator(dimension: Dimension, options: WorldOptions) -> Generator {
    Generator::with_options(SEED, dimension, Generation::LATEST, Arc::new(options))
}

fn without_structures() -> WorldOptions {
    WorldOptions { structures: false, ..Default::default() }
}

fn flat(structures: Option<StructureSets>) -> WorldOptions {
    WorldOptions::new(WorldKind::Flat(FlatSettings { structures, ..Default::default() }))
}

fn find(g: &Generator, name: &str) -> Option<IVec3> {
    search(g, IVec3::new(0, 64, 0), &Locate::Structure(name.into()))
}

/// Every map item that leads to a structure.
fn explorer_items() -> impl Iterator<Item = Item> {
    explorer_maps::items().chain([
        Item::OCEAN_MONUMENT_MAP,
        Item::JUNGLE_PYRAMID_MAP,
        Item::SWAMP_HUT_MAP,
        Item::BURIED_TREASURE_MAP,
        trial::TRIAL_CHAMBERS_MAP,
        Item::DESERT_VILLAGE_MAP,
        Item::PLAINS_VILLAGE_MAP,
        Item::SAVANNA_VILLAGE_MAP,
        Item::SNOWY_VILLAGE_MAP,
        Item::TAIGA_VILLAGE_MAP,
    ])
}

fn blocks_of(g: &Generator, x: i32, z: i32) -> Vec<(IVec3, ChunkData)> {
    let d = g.dimension;
    (chunk_of(IVec3::new(0, d.min_y(), 0)).y..chunk_of(IVec3::new(0, d.max_y(), 0)).y)
        .map(|y| IVec3::new(x, y, z))
        .map(|c| (c, g.generate(c)))
        .collect()
}

/// Blocks only structures place in new chunks.
const BUILT: [Block; 9] = [
    PRISMARINE,
    Block::NETHER_BRICKS,
    PURPUR_BLOCK,
    Block::STONE_BRICKS,
    Block::END_PORTAL_FRAME,
    Block::PLANKS,
    Block::DARK_OAK_PLANKS,
    Block::RAIL,
    Block::CRYING_OBSIDIAN,
];

/// Every structure this game has: found in an ordinary world and standing in
/// the land there, and in the same world without structures neither. All
/// three dimensions are searched, and a place found has to have its blocks:
/// a mineshaft isn't found in the Nether.
#[test]
fn no_structure_is_built_when_they_are_off() {
    let on: Vec<_> = DIMENSIONS.map(|d| generator(d, WorldOptions::default())).into();
    let off: Vec<_> = on.iter().map(|g| generator(g.dimension, without_structures())).collect();
    let mut built = 0;
    for name in STRUCTURES {
        let mut found = 0;
        for (on, off) in on.iter().zip(&off) {
            assert_eq!(find(off, name), None, "{name} in {}", off.dimension.name());
            let Some(at) = find(on, name) else { continue };
            found += 1;
            let c = chunk_of(at);
            // The place it is found at can lie beside its pieces.
            let around = [(0, 0), (1, 0), (0, 1), (1, 1), (-1, 0), (0, -1), (-1, -1), (1, -1), (-1, 1)];
            let gone = around.iter().any(|(dx, dz)| {
                let with = blocks_of(on, c.x + dx, c.z + dz);
                let without = blocks_of(off, c.x + dx, c.z + dz);
                built += with.iter().filter(|(_, c)| BUILT.iter().any(|&b| c.contains(b))).count();
                for (p, chunk) in &without {
                    for b in BUILT {
                        assert!(!chunk.contains(b), "{name}: {} in {p}", b.name());
                    }
                }
                with.iter().zip(&without).any(|(a, b)| ChunkData::diff(&a.1, &b.1, 0).is_none())
            });
            assert!(gone, "{name} at {at} stands in the land");
        }
        // The badlands lie farther from here than the search for a mineshaft
        // in them goes.
        assert!(found > 0 || name == "mineshaft_mesa", "{name} is found in the ordinary world");
    }
    assert!(built > 10, "{built} chunks with built blocks");
}

/// Maps to structures, from their chests and trades.
#[test]
fn no_map_leads_to_a_structure_that_is_off() {
    let from = IVec3::new(0, 64, 0);
    let (on, off) = (
        generator(Dimension::Overworld, WorldOptions::default()),
        generator(Dimension::Overworld, without_structures()),
    );
    let mut found = 0;
    for item in explorer_items() {
        found += usize::from(explorer_map(&on, from, item, 50).is_some());
        assert!(explorer_map(&off, from, item, 50).is_none(), "{}", item.name());
    }
    assert!(found >= 5, "{found} maps have a target in the ordinary world");
    for i in 0..camp_maps::DESTINATIONS.len() {
        let mut map = Stack::new(camp_maps::CAMP_MAP, 1);
        map.entity_data = i as u32 + 1;
        assert!(explorer_map_stack(&off, from, map, 100).is_none(), "camp {i}");
    }
}

/// An eye of ender is thrown in the ordinary world, and stays in the hand
/// in one without strongholds (`EnderEyeItem.use` finds nothing).
#[test]
fn eyes_of_ender_find_nothing_when_structures_are_off() {
    for (options, flies) in
        [(WorldOptions::default(), true), (without_structures(), false), (flat(Some(StructureSets::NONE)), false)]
    {
        let mut world = World::new_headless(Arc::new(generator(Dimension::Overworld, options)), Default::default(), 1);
        let mut entities = Entities::new(SEED);
        let mut agent = Agent::new(DVec3::new(0.5, 200.0, 0.5));
        agent.session.inventory.add(Item::EYE_OF_ENDER, 3);
        let thrown = agent.execute(Command::Place, &mut world, &mut entities, &[]).is_ok();
        assert_eq!(thrown, flies);
        let left = agent.session.inventory.get(0).map(|s| s.count);
        assert_eq!(left, Some(if flies { 2 } else { 3 }));
    }
}

/// `FlatLevelSource.createState`: a flat world's list chooses its Overworld's
/// structures; its Nether and End have theirs. The switch is over both.
#[test]
fn a_flat_worlds_list_is_for_its_overworld() {
    let only = |sets: &[StructureSet]| flat(Some(StructureSets::of(sets)));
    let villages = generator(Dimension::Overworld, only(&[StructureSet::Villages]));
    assert!(find(&villages, "village").is_some());
    for name in ["stronghold", "mineshaft", "pillager_outpost", "ruined_portal"] {
        assert_eq!(find(&villages, name), None, "{name}");
    }
    let nether = villages.sibling(Dimension::Nether);
    assert!(find(&nether, "fortress").is_some() && find(&nether, "ruined_portal").is_some());
    assert!(find(&villages.sibling(Dimension::End), "end_city").is_some());
    // No list: all of them.
    assert!(find(&generator(Dimension::Overworld, flat(None)), "stronghold").is_some());
    let mut off = only(&[StructureSet::Villages]);
    off.structures = false;
    for d in DIMENSIONS {
        let g = generator(d, off.clone());
        assert!(StructureSet::ALL.iter().all(|&s| !g.allows(s)));
    }
}

/// `FlatLevelSource` and `NoiseBasedChunkGenerator`'s sea level and lowest
/// height, which spawning, structures and mobs go by.
#[test]
fn the_sea_is_where_java_says() {
    let sea = |d, options: &WorldOptions| {
        let g = generator(d, options.clone());
        (g.sea_level(), g.lowest_y())
    };
    let ordinary = WorldOptions::default();
    assert_eq!(DIMENSIONS.map(|d| sea(d, &ordinary)), [(63, -64), (32, 0), (0, 0)]);
    assert_eq!(DIMENSIONS.map(|d| sea(d, &flat(None))), [(-63, 0), (32, 0), (0, 0)]);
    assert_eq!(sea(Dimension::Overworld, &WorldOptions::new(WorldKind::Debug)), (63, 0));
    assert_eq!(sea(Dimension::Overworld, &WorldOptions::new(WorldKind::Amplified)), (63, -64));
}

/// `Biome.getHeightAdjustedTemperature`: it gets colder from 17 blocks over
/// the sea up, and a flat world's sea is at the bottom of the world.
#[test]
fn snow_starts_by_the_height_of_the_sea() {
    let line = |options: WorldOptions, biome: Biome| {
        let g = generator(Dimension::Overworld, options);
        let (x, z) = (-64..64)
            .flat_map(|x| (-64..64).map(move |z| (x * 16, z * 16)))
            .find(|&(x, z)| g.surface_biome(x, z) == biome)?;
        let c = chunk_of(IVec3::new(x, 0, z));
        let i = x.rem_euclid(CHUNK_SIZE_I) + z.rem_euclid(CHUNK_SIZE_I) * CHUNK_SIZE_I;
        Some(g.snow_lines(c.x, c.z)[i as usize])
    };
    // The temperatures 0.8 and 0.25 fall below 0.15 520 and 80 blocks over it.
    assert_eq!(line(WorldOptions::default(), Biome::Plains), Some(80 + 520));
    assert_eq!(line(WorldOptions::default(), Biome::Taiga), Some(80 + 80));
    assert_eq!(line(flat(None), Biome::Plains), Some(-46 + 520));
    assert_eq!(line(WorldOptions::new(WorldKind::Debug), Biome::Plains), Some(80 + 520));
}

/// Without structures the land is the same: to the block where the ordinary
/// world has none, and from y 64 up over its mineshafts.
#[test]
fn land_without_structures_is_the_same_land() {
    let (on, off) = (
        generator(Dimension::Overworld, WorldOptions::default()),
        generator(Dimension::Overworld, without_structures()),
    );
    let mut same = 0;
    for (x, z) in (-2..2).flat_map(|x| (-2..2).map(move |z| (x, z))) {
        let changed: Vec<IVec3> = blocks_of(&on, x, z)
            .into_iter()
            .zip(blocks_of(&off, x, z))
            .filter(|(a, b)| ChunkData::diff(&a.1, &b.1, 0).is_none())
            .map(|(a, _)| a.0)
            .collect();
        assert!(changed.iter().all(|c| c.y < 2), "{changed:?}");
        same += usize::from(changed.is_empty());
    }
    assert!((1..16).contains(&same), "{same} of 16 columns");
    assert_eq!(on.find_spawn(), off.find_spawn());
}

/// Joins `host` and gives the generator of each welcome, as a guest's game
/// builds it (`Game::reset_lan_world`).
fn welcomed(host: &mut HeadlessHost, client: &mut Connection) -> (Generator, BTreeMap<[i32; 3], Arc<ChunkData>>) {
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut welcome = None;
    let mut chunks = BTreeMap::new();
    while welcome.is_none() || chunks.len() < 24 {
        assert!(Instant::now() < deadline, "no welcome with its chunks");
        host.step().unwrap();
        for packet in client.poll().unwrap() {
            match packet {
                Packet::Welcome { seed, generation, dimension, options, .. } => {
                    let generation = Generation::from_prop(Some(&generation.to_string()));
                    let dimension = Dimension::from_name(&dimension).unwrap();
                    welcome = Some(Generator::with_options(seed, dimension, generation, options));
                    chunks.clear();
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
    (welcome.unwrap(), chunks)
}

#[test]
fn a_guest_generates_the_hosts_world_in_every_dimension() {
    let villages = flat(Some(StructureSets::of(&[StructureSet::Villages])));
    for options in [without_structures(), villages] {
        let options = Arc::new(options);
        let mut host = generated_host_with("127.0.0.1:0".parse().unwrap(), SEED, options.clone()).unwrap();
        let mut client = Connection::connect(host.address(), "Alex").unwrap();
        for (d, command) in [(Dimension::Overworld, None), (Dimension::Nether, Some("dimension nether"))] {
            if let Some(command) = command {
                client.send(Packet::Command(command.into())).unwrap();
            }
            let (mut generator, mut chunks) = welcomed(&mut host, &mut client);
            // The answers still on their way when the trip was asked for.
            while generator.dimension != d {
                (generator, chunks) = welcomed(&mut host, &mut client);
            }
            assert_eq!(generator.options(), &options);
            let same = land::alike(&self::generator(d, (*options).clone()), &generator, &chunks);
            // The rest have changed since: water flowed, or a portal was built.
            assert!(same * 2 > chunks.len(), "{same} of {} in {}", chunks.len(), d.name());
        }
        client.close("Player left");
        host.close();
    }
}

/// A `Welcome` whose options aren't what this game writes ends the
/// connection: the guest would build its own, wrong land.
#[test]
fn a_welcome_with_bad_options_is_refused() {
    let welcome = |options: &WorldOptions| {
        Packet::welcome(&generator(Dimension::Overworld, options.clone()), Dimension::Overworld, 7).encode().unwrap()
    };
    // An ordinary world's are an empty text.
    let plain = welcome(&WorldOptions::default());
    assert_eq!(plain[plain.len() - 2..], [0, 0]);
    let sent = welcome(&flat(None));
    let Ok(Packet::Welcome { options, id: 7, .. }) = Packet::decode(&sent[4..]) else { panic!("read back") };
    assert_eq!(*options, flat(None));

    let with = |text: &[u8]| {
        let mut out = plain[4..plain.len() - 2].to_vec();
        out.extend_from_slice(&(text.len() as u16).to_le_bytes());
        out.extend_from_slice(text);
        out
    };
    let long = vec![b' '; 60_001];
    let biome = br#"{"generate_structures":true,"generator":{"biome_source":{"biome":"minecraft:nowhere","type":"minecraft:fixed"},"settings":"minecraft:overworld","type":"minecraft:noise"}}"#;
    let bad: [&[u8]; 6] = [b"{}", b"flat", b"\xff\xfe", b"[1,2]", &long, biome];
    for text in bad {
        assert!(Packet::decode(&with(text)).is_err(), "{:?}", String::from_utf8_lossy(&text[..text.len().min(40)]));
    }
    // Cut off, and with something after it.
    assert!(Packet::decode(&plain[4..plain.len() - 1]).is_err());
    assert!(Packet::decode(&[&plain[4..], &[0]].concat()).is_err());

    // Over a real connection, the guest's ends.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut guest = Connection::connect(listener.local_addr().unwrap(), "Alex").unwrap();
    let (mut host, _) = listener.accept().unwrap();
    let packet = with(b"{}");
    host.write_all(&(packet.len() as u32).to_le_bytes()).unwrap();
    host.write_all(&packet).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let e = loop {
        assert!(Instant::now() < deadline, "the welcome is refused");
        match guest.poll() {
            Ok(packets) => assert!(!packets.iter().any(|p| matches!(p, Packet::Welcome { .. }))),
            Err(e) => break e,
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    assert!(e.to_string().contains("invalid world options"), "{e}");
}
