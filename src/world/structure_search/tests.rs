use std::time::Instant;

use super::*;
use crate::world::terrain::Generation;

type Column = (i32, i32);

fn overworld(seed: u64) -> Generator {
    Generator::new(seed)
}

/// `ChunkGenerator.getNearestGeneratedStructure`'s two loops, as Java has
/// them.
#[test]
fn a_ring_is_walked_in_javas_order() {
    for ring in 0..=4i32 {
        let mut expected = Vec::new();
        for x in -ring..=ring {
            let x_edge = x == -ring || x == ring;
            for z in -ring..=ring {
                let z_edge = z == -ring || z == ring;
                if x_edge || z_edge {
                    expected.push(IVec2::new(x, z));
                }
            }
        }
        assert_eq!(edge(ring).collect::<Vec<_>>(), expected, "ring {ring}");
    }
}

/// The checks that lay nothing out agree with the structures that are.
#[test]
fn a_start_is_known_without_its_pieces() {
    let regions = || (-3..=3).flat_map(|x| (-3..=3).map(move |z| IVec2::new(x, z)));
    let mut seen = [0; 3];
    for generation in [Generation::V3, Generation::V12] {
        let g = Generator::with_generation(12345, Dimension::Overworld, generation);
        for r in regions() {
            let ruin = Target::TrailRuins.start(&g, r);
            assert_eq!(ruin.is_some(), g.trail_ruins.get(&g, r).is_some(), "{generation:?} ruins of {r}");
            let chambers = Target::TrialChambers.start(&g, r);
            assert_eq!(chambers.is_some(), g.trial_chambers.get(&g, r).is_some(), "{generation:?} chambers of {r}");
            let city = Target::AncientCity.start(&g, r);
            assert_eq!(city.is_some(), g.ancient_cities.get(&g, r).is_some(), "{generation:?} city of {r}");
            seen[0] += usize::from(ruin.is_some());
            seen[1] += usize::from(chambers.is_some());
            seen[2] += usize::from(city.is_some());
        }
    }
    assert!(seen.iter().all(|&n| n > 0), "{seen:?}");
    let g = Generator::for_dimension(12345, Dimension::Nether);
    let fortresses = &g.nether_gen().unwrap().fortresses;
    for r in regions() {
        let start = |at: IVec3| IVec2::new(at.x, at.z).div_euclid(IVec2::splat(16));
        let fortress = fortresses.get(r).map(|f| start(f.pieces[0].bounds.min));
        assert_eq!(Target::Fortress.start(&g, r), fortress, "fortress of {r}");
        assert_eq!(Target::Bastion.start(&g, r).is_some(), fortresses.bastions.get(r).is_some(), "bastion of {r}");
    }
}

/// What Java 26.4.1's own dedicated server answered (2026-12-22) in new
/// worlds of these seeds to `execute in <dimension> positioned <x> 70 <z> run
/// locate structure <name>`. The End's land and the Nether complexes' places
/// are Java's here; the Overworld's biomes aren't. Five of its twenty answers
/// in the Nether are left out: they are about regions whose bastion is turned
/// away by basalt deltas, where Java builds a fortress in its place and looks
/// at the biome under the middle of the bastion's first piece. No generation
/// of this game does either yet.
const JAVAS: &[(u64, &str, Column, Column)] = &[
    (42, "end_city", (1500, 0), (1056, -608)),
    (42, "end_city", (-1500, 300), (-1472, 96)),
    (42, "end_city", (0, 2000), (128, 2320)),
    (42, "end_city", (3000, -3000), (2608, -3456)),
    (42, "end_city", (-4000, -1200), (-4480, -944)),
    (42, "end_city", (12000, 8000), (11936, 8736)),
    (42, "end_city", (-9000, 15000), (-9216, 15408)),
    (42, "end_city", (1100, 1100), (1984, 704)),
    (42, "end_city", (20000, -20000), (19600, -20096)),
    (42, "end_city", (700, -2600), (400, -2528)),
    (42, "end_city", (-2500, 2500), (-2176, 1984)),
    (42, "end_city", (5000, 64), (4528, 64)),
    (42, "fortress", (0, 0), (0, 0)),
    (42, "bastion_remnant", (0, 0), (-336, 752)),
    (42, "bastion_remnant", (900, -400), (976, -96)),
    (42, "bastion_remnant", (-2500, 2500), (-2576, 2480)),
    (42, "fortress", (-60, -9000), (-224, -8896)),
    (42, "bastion_remnant", (-60, -9000), (-256, -9280)),
    (12345, "end_city", (1500, 0), (992, 384)),
    (12345, "end_city", (-1500, 300), (-1600, 128)),
    (12345, "end_city", (0, 2000), (400, 1968)),
    (12345, "end_city", (3000, -3000), (2288, -2480)),
    (12345, "end_city", (-4000, -1200), (-4784, -1552)),
    (12345, "end_city", (12000, 8000), (12208, 7776)),
    (12345, "end_city", (-9000, 15000), (-9920, 15456)),
    (12345, "end_city", (1100, 1100), (1072, 704)),
    (12345, "end_city", (20000, -20000), (20208, -19744)),
    (12345, "end_city", (700, -2600), (48, -3152)),
    (12345, "end_city", (-2500, 2500), (-2800, 2304)),
    (12345, "end_city", (5000, 64), (4880, 0)),
    (12345, "fortress", (0, 0), (112, 672)),
    (12345, "bastion_remnant", (0, 0), (192, 320)),
    (12345, "fortress", (900, -400), (704, -848)),
    (12345, "bastion_remnant", (900, -400), (864, -304)),
    (12345, "fortress", (-2500, 2500), (-2960, 1920)),
    (12345, "fortress", (7000, 100), (6528, -288)),
    (12345, "bastion_remnant", (7000, 100), (7008, 256)),
    (12345, "fortress", (-60, -9000), (-128, -9296)),
    (12345, "bastion_remnant", (-60, -9000), (-256, -8720)),
];

#[test]
fn the_answers_are_those_of_javas_server() {
    let mut wrong = Vec::new();
    for &(seed, name, (x, z), (found_x, found_z)) in JAVAS {
        let dimension = if name == "end_city" { Dimension::End } else { Dimension::Nether };
        let g = Generator::for_dimension(seed, dimension);
        let at = find(&g, &[Target::from_name(name).unwrap()], IVec3::new(x, 70, z), COMMAND_RADIUS, &|_| false);
        if at != Some(IVec3::new(found_x, 0, found_z)) {
            wrong.push(format!("{name} of {seed} from {x}, {z}: {at:?}, Java's {found_x}, {found_z}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The first start of the first ring that has one, for every name: not one
/// on an inner ring, nor one before it on its own.
#[test]
fn every_name_leads_to_the_first_start_of_the_first_ring() {
    let g = overworld(42);
    let nether = Generator::for_dimension(42, Dimension::Nether);
    let end = Generator::for_dimension(42, Dimension::End);
    for from in [IVec3::new(8, 64, 8), IVec3::new(-3000, 70, 2500)] {
        for name in crate::commands::locate::STRUCTURES {
            let target = Target::from_name(name).unwrap_or_else(|| panic!("{name}"));
            let mut found = 0;
            for g in [&g, &nether, &end] {
                let Some(at) = find(g, &[target], from, COMMAND_RADIUS, &|_| false) else { continue };
                found += 1;
                let offset = if target == Target::BuriedTreasure { 9 } else { 0 };
                assert_eq!((at.y, at.x.rem_euclid(16), at.z.rem_euclid(16)), (0, offset, offset), "{name}");
                let Some(spacing) = target.spacing() else { continue };
                let start = IVec2::new(at.x, at.z).div_euclid(IVec2::splat(16));
                let region = |chunk: IVec2| chunk.div_euclid(IVec2::splat(spacing));
                let home = region(IVec2::new(from.x, from.z).div_euclid(IVec2::splat(16)));
                let wanted = region(start) - home;
                let ring = wanted.abs().max_element();
                assert_eq!(target.start(g, home + wanted), Some(start), "{name}");
                for earlier in (0..=ring).flat_map(edge).take_while(|&r| r != wanted) {
                    assert_eq!(target.start(g, home + earlier), None, "{name}: one before, at {earlier}");
                }
            }
            assert!(found > 0 || name == "end_city", "no {name}");
        }
    }
}

/// Of a set of structures with placements of their own, as the dolphins'
/// treasure, each gives its first on the ring and the nearer one wins.
#[test]
fn the_nearer_of_two_placements_wins_on_a_ring() {
    let g = overworld(42);
    let (ruin, wreck) = (Target::Temple(Kind::OceanRuin), Target::Temple(Kind::Shipwreck));
    let mut both = 0;
    for x in -8..8 {
        let from = IVec3::new(x * 700, 62, 900);
        let ring = |t: Target, radius| find(&g, &[t], from, radius, &|_| false);
        let expected = (0..=DOLPHIN_RADIUS).find_map(|r| match (ring(ruin, r), ring(wreck, r)) {
            (Some(a), Some(b)) => {
                both += 1;
                let d = |p: IVec3| (p - from).as_i64vec3().length_squared();
                Some(if d(b) < d(a) { b } else { a })
            }
            (a, b) => a.or(b),
        });
        assert_eq!(find(&g, &[ruin, wreck], from, DOLPHIN_RADIUS, &|_| false), expected, "from {from}");
    }
    assert!(both > 0, "no ring held both");
}

/// A stronghold is chosen by the distance to the middle of its chunk, and
/// an eye flies to the corner of that chunk at y 0.
#[test]
fn strongholds_are_measured_to_the_middle_of_their_chunk() {
    let g = overworld(7);
    for from in [IVec3::new(0, 64, 0), IVec3::new(5000, 12, -3000), IVec3::new(-20_000, 200, 9000)] {
        let starts = (0..g.strongholds.starts().len()).map(|i| g.strongholds.start(&g, i).div_euclid(IVec2::splat(16)));
        let nearest = starts
            .min_by_key(|s| (*s * 16 + 8 - IVec2::new(from.x, from.z)).as_i64vec2().length_squared())
            .map(|s| IVec3::new(s.x * 16, 0, s.y * 16));
        assert_eq!(find(&g, &[Target::Stronghold], from, COMMAND_RADIUS, &|_| false), nearest);
        // No ring limits it.
        assert_eq!(find(&g, &[Target::Stronghold], from, 0, &|_| false), nearest);
    }
}

/// `ExplorationMapFunction.claimStructureAt`: the structure `p` is in. The
/// box of one the ground is fitted to (`terrain_adaptation` in its file) is
/// 12 blocks larger than its pieces on every side
/// (`Structure.adjustBoundingBox`).
#[test]
fn a_structure_is_known_from_inside() {
    let g = overworld(42);
    for (target, reach) in [
        (Target::Village(None), 12),
        (Target::Temple(Kind::AbandonedCamp), 12),
        (Target::Temple(Kind::Outpost), 12),
        (Target::TrialChambers, 12),
        (Target::AncientCity, 12),
        (Target::Temple(Kind::Monument), 0),
        (Target::Temple(Kind::Mansion), 0),
        (Target::Temple(Kind::DesertPyramid), 0),
        (Target::Mineshaft { mesa: false }, 0),
    ] {
        let at = find(&g, &[target], IVec3::ZERO, COMMAND_RADIUS, &|_| false).unwrap();
        let start = IVec2::new(at.x, at.z).div_euclid(IVec2::splat(16));
        let region = start.div_euclid(IVec2::splat(target.spacing().unwrap()));
        let pieces = target.pieces(&g, region).unwrap();
        for (inside, corner, out) in [(1, pieces.max, IVec3::Y), (1, pieces.max, IVec3::X), (-1, pieces.min, IVec3::Z)]
        {
            let edge = corner + IVec3::splat(inside * reach);
            assert_eq!(around(&g, target, edge), Some(start), "{target:?} at {edge}");
            assert_eq!(around(&g, target, edge + out * inside), None, "{target:?} past {edge}");
        }
    }
}

/// A dimension that can't have the structure isn't searched.
#[test]
fn impossible_searches_end_at_once() {
    let g = overworld(42);
    let nether = Generator::for_dimension(42, Dimension::Nether);
    let started = Instant::now();
    for name in ["fortress", "bastion", "nether_fossil", "end_city"] {
        assert_eq!(find(&g, &[Target::from_name(name).unwrap()], IVec3::ZERO, i32::MAX, &|_| false), None, "{name}");
    }
    for name in ["village", "stronghold", "mansion", "trail_ruins", "buried_treasure", "mineshaft"] {
        let target = Target::from_name(name).unwrap();
        assert_eq!(find(&nether, &[target], IVec3::ZERO, i32::MAX, &|_| false), None, "{name}");
    }
    assert!(started.elapsed().as_secs() < 5);
}

/// How long `/locate structure` took and takes, from the world's origin and
/// 20,000 blocks out: `cargo test --lib structure_search -- --ignored
/// --nocapture`.
#[test]
#[ignore = "a measurement"]
fn how_long_searches_take() {
    let column = |p: IVec3| IVec2::new(p.x, p.z);
    for name in ["ancient_city", "trail_ruins", "trial_chambers"] {
        let target = Target::from_name(name).unwrap();
        let (mut before, mut after, mut same) = (Vec::new(), Vec::new(), 0);
        for (seed, from) in [1, 42, 12345, 987_654_321]
            .into_iter()
            .flat_map(|s| [IVec3::new(0, 64, 0), IVec3::new(20_000, 64, -20_000)].map(|p| (s, p)))
        {
            // Generators of their own: neither search finds the other's caches.
            let g = overworld(seed);
            let started = Instant::now();
            let old = match target {
                Target::AncientCity => g.ancient_cities.nearest(&g, column(from), 6400),
                Target::TrailRuins => g.trail_ruins.nearest(&g, column(from), 6400),
                _ => g.trial_chambers.nearest(&g, column(from), 6400),
            };
            before.push(started.elapsed().as_secs_f64() * 1000.0);
            let g = overworld(seed);
            let started = Instant::now();
            let new = find(&g, &[target], from, COMMAND_RADIUS, &|_| false);
            after.push(started.elapsed().as_secs_f64() * 1000.0);
            let away = |p: Option<IVec3>| p.map(|p| (column(p) - column(from)).as_vec2().length() as i32);
            println!("{name} seed {seed} from {from}: {old:?} ({:?}) -> {new:?} ({:?})", away(old), away(new));
            same += usize::from(
                old.map(|p| column(p).div_euclid(IVec2::splat(16 * target.spacing().unwrap())))
                    == new.map(|p| column(p).div_euclid(IVec2::splat(16 * target.spacing().unwrap()))),
            );
        }
        let line = |ms: &[f64]| {
            let worst = ms.iter().copied().fold(0.0, f64::max);
            format!("mean {:.2} ms, worst {worst:.2} ms", ms.iter().sum::<f64>() / ms.len() as f64)
        };
        println!("{name}: before {}; after {}; the same region in {same} of 8", line(&before), line(&after));
    }
    for name in crate::commands::locate::STRUCTURES {
        let target = Target::from_name(name).unwrap();
        let dimension = match target.set() {
            StructureSet::NetherComplexes | StructureSet::NetherFossils => Dimension::Nether,
            StructureSet::EndCities => Dimension::End,
            _ => Dimension::Overworld,
        };
        let mut all = Vec::new();
        for seed in [1, 42, 12345, 987_654_321] {
            for from in [IVec3::new(0, 64, 0), IVec3::new(20_000, 64, -20_000)] {
                let g = Generator::for_dimension(seed, dimension);
                let started = Instant::now();
                let found = find(&g, &[target], from, COMMAND_RADIUS, &|_| false).is_some();
                all.push((started.elapsed().as_secs_f64() * 1000.0, found));
            }
        }
        let worst = all.iter().map(|a| a.0).fold(0.0, f64::max);
        println!("{name}: worst {worst:.2} ms, found {} of 8", all.iter().filter(|a| a.1).count());
    }
}
