//! v1.14 Track 15: Large Biomes, Amplified and Single Biome worlds as a
//! guest meets them: the same land from the options in the welcome, and
//! what the commands and the locator find in it. The generator's own tests
//! are `src/world/terrain/noise_types_tests.rs`. See
//! `docs/verification/2026-12-22-v1.14-track-15-noise-world-types.md`.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use glam::IVec3;
use voxelcraft::commands::locate::{Locate, locate, search};
use voxelcraft::item::Item;
use voxelcraft::lan::headless::{HeadlessHost, generated_host_with};
use voxelcraft::lan::{Connection, Packet};
use voxelcraft::world::biome::Biome;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::maps::explorer_map;
use voxelcraft::world::terrain::{Dimension, Generation, Generator};
use voxelcraft::world::world_type::{BiomeName, WorldKind, WorldOptions};

const SEED: u64 = 12345;

fn single(biome: Biome) -> WorldKind {
    WorldKind::SingleBiome(BiomeName::from(biome))
}

fn generator(dimension: Dimension, kind: WorldKind) -> Generator {
    Generator::with_options(SEED, dimension, Generation::LATEST, Arc::new(WorldOptions::new(kind)))
}

/// The generator a guest's game builds from its welcome
/// (`Game::reset_lan_world`), and the chunks the host sent with it.
fn join(host: &mut HeadlessHost, client: &mut Connection) -> (Generator, BTreeMap<[i32; 3], Arc<ChunkData>>) {
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut welcome = None;
    let mut chunks = BTreeMap::new();
    while welcome.is_none() || chunks.len() < 12 {
        assert!(Instant::now() < deadline, "a welcome and its chunks");
        host.step().unwrap();
        for packet in client.poll().unwrap() {
            match packet {
                Packet::Welcome { seed, generation, dimension, options, .. } => {
                    let generation = Generation::from_prop(Some(&generation.to_string()));
                    let dimension = Dimension::from_name(&dimension).unwrap();
                    welcome = Some(Generator::with_options(seed, dimension, generation, options));
                }
                Packet::Chunk { pos, data } => {
                    chunks.insert(pos.to_array(), data);
                }
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    (welcome.unwrap(), chunks)
}

#[test]
fn a_guest_generates_the_hosts_land() {
    for kind in [
        WorldKind::LargeBiomes,
        WorldKind::Amplified,
        single(Biome::Desert),
        single(Biome::BasaltDeltas),
        single(Biome::EndHighlands),
        single(Biome::TheVoid),
    ] {
        let options = Arc::new(WorldOptions::new(kind.clone()));
        let mut host = generated_host_with("127.0.0.1:0".parse().unwrap(), SEED, options.clone()).unwrap();
        let mut client = Connection::connect(host.address(), "Alex").unwrap();
        let (guest, chunks) = join(&mut host, &mut client);
        assert_eq!(guest.options(), &options);
        let same = chunks
            .iter()
            .filter(|(p, c)| ChunkData::diff(&guest.generate(IVec3::from_array(**p)), c, 0).is_some())
            .count();
        // The rest have changed since: water flowed, or grass spread.
        assert!(same * 2 > chunks.len(), "{kind:?}: {same} of {}", chunks.len());
        // Nothing like the land of an ordinary world: a guest without the
        // options would have holes and walls round every chunk.
        let ordinary = Generator::new(SEED);
        let wrong = chunks
            .iter()
            .filter(|(p, c)| ChunkData::diff(&ordinary.generate(IVec3::from_array(**p)), c, 0).is_none())
            .count();
        assert!(wrong > 0, "{kind:?}");
        client.close("Player left");
        host.close();
    }
}

/// `FixedBiomeSource.findClosestBiome3d` is the asker's own place, in the
/// levels a biome can be sampled in (`LocateCommand.locateBiome` and
/// `BiomeSource`); the other dimensions of the world keep their biomes.
#[test]
fn locate_answers_for_the_one_biome() {
    let g = generator(Dimension::Overworld, single(Biome::WarpedForest));
    let from = IVec3::new(-731, 70, 402);
    let told = locate(&g, Dimension::Overworld, from, &Locate::Biome(Biome::WarpedForest)).unwrap();
    assert_eq!(told, ("The nearest minecraft:warped_forest is at [-731, 70, 402] (0 blocks away)".into(), 0));
    for other in [Biome::Forest, Biome::CrimsonForest, Biome::TheEnd] {
        let e = locate(&g, Dimension::Overworld, from, &Locate::Biome(other)).unwrap_err();
        assert!(e.starts_with("Could not find a biome of type"), "{e}");
    }
    let nether = g.sibling(Dimension::Nether);
    for biome in [Biome::NetherWastes, Biome::CrimsonForest, Biome::SoulSandValley] {
        let at = search(&nether, Dimension::Nether, from, &Locate::Biome(biome)).expect("the Nether has it");
        assert_eq!(nether.nether_biome(at.x, at.z).map(|b| b.name()), Some(biome.name()));
    }
    assert_eq!(search(&nether, Dimension::Nether, from, &Locate::Biome(Biome::Plains)), None);
    // An ordinary Overworld has none of the Nether's or the End's.
    let ordinary = Generator::new(SEED);
    for biome in Biome::ALL.into_iter().filter(|b| !b.is_overworld()) {
        assert_eq!(search(&ordinary, Dimension::Overworld, from, &Locate::Biome(biome)), None, "{biome:?}");
    }
}

/// `/locate biome` in the End finds the End's own five
/// (`TheEndBiomeSource`): `the_end` within 1,024 blocks of the middle, the
/// others beyond.
#[test]
fn locate_finds_the_ends_biomes() {
    let end = Generator::with_generation(SEED, Dimension::End, Generation::LATEST);
    let from = IVec3::new(0, 64, 0);
    let find = |biome| search(&end, Dimension::End, from, &Locate::Biome(biome));
    assert_eq!(find(Biome::TheEnd), Some(from));
    for biome in [Biome::EndHighlands, Biome::EndMidlands, Biome::EndBarrens, Biome::SmallEndIslands] {
        let at = find(biome).unwrap_or_else(|| panic!("{biome:?}"));
        let away = f64::from(at.x).hypot(f64::from(at.z));
        assert!((900.0..6400.0).contains(&away), "{biome:?} at {at}");
        assert_eq!(end.end().unwrap().biome_at(at).name(), biome.name());
    }
    assert_eq!(find(Biome::Plains), None);
}

/// Villages stand on the land these types make, and a cartographer's map
/// leads there; a jungle's world has none (`#has_structure/village_*`).
#[test]
fn villages_stand_in_every_type_that_has_their_biomes() {
    for kind in [WorldKind::LargeBiomes, WorldKind::Amplified, single(Biome::Plains), single(Biome::Desert)] {
        let g = generator(Dimension::Overworld, kind.clone());
        let at = search(&g, Dimension::Overworld, IVec3::ZERO, &Locate::Structure("village".into()));
        println!("{}: a village at {at:?}", kind.preset_name());
        assert!(at.is_some(), "{kind:?}");
        let map = if kind == single(Biome::Desert) { Item::DESERT_VILLAGE_MAP } else { Item::PLAINS_VILLAGE_MAP };
        assert!(explorer_map(&g, IVec3::ZERO, map, 100).is_some(), "{kind:?}");
    }
    let g = generator(Dimension::Overworld, single(Biome::Jungle));
    assert_eq!(search(&g, Dimension::Overworld, IVec3::ZERO, &Locate::Structure("village".into())), None);
}
