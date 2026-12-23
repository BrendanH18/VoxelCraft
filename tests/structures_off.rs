//! v1.14 Track 16: a world without structures, seen by everything that asks
//! about them. `tests/world_options.rs` has the land, `/locate`, the maps and
//! the eyes of ender; here are the mobs' and advancements' questions, and
//! what Java keeps because it is a feature of a biome and no structure:
//! dungeons, fossils, desert wells and geodes. See
//! `docs/verification/2026-12-22-v1.14-track-16-structures-bonus-chest-debug-locate.md`.

use std::sync::Arc;

use glam::{IVec2, IVec3};
use voxelcraft::commands::locate::{Locate, search};
use voxelcraft::entity::MobWorld;
use voxelcraft::world::World;
use voxelcraft::world::archaeology::Table;
use voxelcraft::world::biome::Biome;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::{ChunkData, chunk_of};
use voxelcraft::world::fortress::Feature;
use voxelcraft::world::relics::Kind;
use voxelcraft::world::terrain::{Dimension, Generation, Generator};
use voxelcraft::world::world_type::WorldOptions;
use voxelcraft::world::{gadgets::BONE_BLOCK, overworld_blocks::BUDDING_AMETHYST};

const SEED: u64 = 12345;

/// The ordinary world's generator and that of the one without structures.
fn both(dimension: Dimension) -> [Generator; 2] {
    [true, false].map(|structures| {
        let options = WorldOptions { structures, ..Default::default() };
        Generator::with_options(SEED, dimension, Generation::LATEST, Arc::new(options))
    })
}

fn worlds(dimension: Dimension) -> [World; 2] {
    both(dimension).map(|g| World::new_headless(Arc::new(g), Default::default(), 1))
}

/// `StructureManager.getStructureWithPieceAt` and its like, which spawn
/// lists, cats, guardians, the dolphins' trips and location predicates ask.
#[test]
fn mobs_and_advancements_find_none() {
    // A cell of the structure `name`, near the place `/locate` gives.
    let inside = |w: &World, name: &str, ys: std::ops::Range<i32>, holds: &dyn Fn(&World, IVec3) -> bool| {
        let at = search(&w.generator, IVec3::new(0, 64, 0), &Locate::Structure(name.into())).expect(name);
        let cells = (-4..12).flat_map(|x| (-4..12).map(move |z| (x * 4, z * 4)));
        cells
            .flat_map(|(x, z)| ys.clone().map(move |y| IVec3::new(at.x + x, y, at.z + z)))
            .find(|&p| holds(w, p))
            .unwrap_or_else(|| panic!("inside {name} at {at}"))
    };
    type Asks<'a> = (&'a str, std::ops::Range<i32>, &'a dyn Fn(&World, IVec3) -> bool);
    let check = |dimension, asks: &[Asks]| {
        let [on, off] = worlds(dimension);
        for (name, ys, holds) in asks {
            let at = inside(&on, name, ys.clone(), holds);
            assert!(!holds(&off, at), "{name} at {at}");
        }
    };
    let column = |p: IVec3| IVec2::new(p.x, p.z);
    check(
        Dimension::Overworld,
        &[
            ("swamp_hut", 60..90, &|w, p| !w.structures_near(p, 0).is_empty()),
            ("monument", 40..60, &|w, p| !w.structures_near(p, 0).is_empty()),
            ("pillager_outpost", 60..160, &|w, p| !w.structures_near(p, 0).is_empty()),
            ("ancient_city", -51..-20, &|w, p| w.in_ancient_city(p)),
            ("trial_chambers", -60..0, &|w, p| w.in_trial_chamber(p)),
            ("stronghold", 0..1, &|w, p| !w.generator.strongholds.near(&*w.generator, column(p), column(p)).is_empty()),
        ],
    );
    check(
        Dimension::Nether,
        &[
            ("fortress", 48..80, &|w, p| w.in_fortress(p) && w.in_fortress_bounds(p)),
            ("bastion_remnant", 33..60, &|w, p| !w.bastions_near(p, 0).is_empty()),
        ],
    );
    check(
        Dimension::End,
        &[("end_city", 0..1, &|w, p| {
            w.generator.end().is_some_and(|e| !e.cities_near(column(p), column(p)).is_empty())
        })],
    );
    let sea = [IVec3::new(0, 60, 0), IVec3::new(3000, 60, -2000), IVec3::new(-5000, 60, 1000)];
    let [on, off] = worlds(Dimension::Overworld);
    assert!(sea.iter().any(|&p| on.dolphin_treasure(p).is_some()));
    assert!(sea.iter().all(|&p| off.dolphin_treasure(p).is_none()));
}

/// `Feature.MONSTER_ROOM`, `FOSSIL`, `DESERT_WELL` and `GEODE`: each stands
/// where the ordinary world has it.
#[test]
fn features_stay() {
    let [on, off] = both(Dimension::Overworld);
    let desert = on.nearest_biome(IVec2::ZERO, Biome::Desert, 16_000).expect("a desert");
    let centre = chunk_of(desert);
    let columns = |r: i32| (-r..=r).flat_map(move |x| (-r..=r).map(move |z| (centre.x + x, centre.z + z)));
    let rows = || chunk_of(IVec3::new(0, -64, 0)).y..4;

    let of = |g: &Generator, r: i32, wanted: &dyn Fn(&Feature) -> bool| {
        let mut at: Vec<IVec3> = columns(r)
            .flat_map(|(x, z)| rows().map(move |y| IVec3::new(x, y, z)))
            .flat_map(|c| g.structure_features(c))
            .filter(|(_, f)| wanted(f))
            .map(|(p, _)| p)
            .collect();
        at.sort_by_key(|p| p.to_array());
        at
    };
    let dungeon = |f: &Feature| matches!(f, Feature::DungeonChest(_));
    let dungeons = of(&off, 6, &dungeon);
    assert!(dungeons.len() > 10, "{} chests in dungeons", dungeons.len());
    assert_eq!(dungeons, of(&on, 6, &dungeon));
    let well = |f: &Feature| matches!(f, Feature::Archaeology(_, Table::DesertWell));
    // Those are rare enough to be looked for.
    let around = |kind: Kind| {
        let at = on.relics.find(&on, kind, IVec2::new(desert.x, desert.z), 160).unwrap_or_else(|| panic!("{kind:?}"));
        let c = chunk_of(at);
        (0..27).map(move |i| c + IVec3::new(i % 3 - 1, i / 3 % 3 - 1, i / 9 - 1))
    };
    let sand = |g: &Generator| {
        let mut at: Vec<_> =
            around(Kind::Well).flat_map(|c| g.structure_features(c)).filter(|(_, f)| well(f)).collect();
        at.sort_by_key(|(p, _)| p.to_array());
        at.into_iter().map(|(p, _)| p).collect::<Vec<_>>()
    };
    assert!(!sand(&off).is_empty(), "sand of a desert well");
    assert_eq!(sand(&off), sand(&on));
    // Nothing else puts a chest, a spawner or anyone in the land.
    let others = of(&off, 6, &|f| !dungeon(f) && !well(f) && !matches!(f, Feature::Spawner(_)));
    assert_eq!(others, Vec::<IVec3>::new());

    let geodes = columns(5).flat_map(|(x, z)| rows().map(move |y| IVec3::new(x, y, z)));
    let fossils = around(Kind::FossilUpper).chain(around(Kind::FossilLower));
    let count = |c: &ChunkData, block| {
        if !c.contains(block) {
            return 0;
        }
        (0..32 * 32 * 32).filter(|&i| c.get(i % 32, i / 1024, i / 32 % 32) == block).count()
    };
    let kept = |chunks: &mut dyn Iterator<Item = IVec3>, block: Block| {
        let mut kept = 0;
        for c in chunks {
            let [with, without] = [&on, &off].map(|g| count(&g.generate(c), block));
            // A structure may have taken some of its blocks.
            assert!(without >= with, "{} in {c}: {with} and {without}", block.name());
            kept += without;
        }
        kept
    };
    assert!(kept(&mut { fossils }, BONE_BLOCK) > 20, "blocks of fossils");
    assert!(kept(&mut { geodes }, BUDDING_AMETHYST) > 5, "blocks of geodes");
}
