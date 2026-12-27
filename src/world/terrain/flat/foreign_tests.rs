//! Superflat worlds of the Nether's and the End's biomes, and every biome
//! on layers that suit it. What Java's own code grows and starts there is in
//! `tests/fixtures/java/26.4.1/flat_foreign.json`, printed by
//! `tools/JavaFlatDecoration.java`.

use std::collections::{BTreeMap, BTreeSet};

use rustc_hash::FxHashSet;
use serde_json::Value;

use super::tests::{SEED, bare, bounds, changes, ends_right, generator, held, preset, seed_of, vec2};
use super::*;
use crate::commands::locate::{Locate, STRUCTURES, search};
use crate::physics::BlockSource;
use crate::world::end_blocks as eb;
use crate::world::fortress::Feature as Holds;
use crate::world::java_feature as jf;
use crate::world::structure::Bounds;
use crate::world::terrain::flat::features::{Pass, stays};
use crate::world::world_type::{BiomeName, StructureSet, StructureSets};

fn fixture() -> BTreeMap<String, Value> {
    serde_json::from_str(include_str!("../../../../tests/fixtures/java/26.4.1/flat_foreign.json")).unwrap()
}

fn settings_of(world: &Value) -> FlatSettings {
    FlatSettings::from_json(&world["settings"]).unwrap()
}

/// The layers of `text` with what its biome grows and no structures.
fn grown_on(text: &str) -> FlatSettings {
    FlatSettings { features: true, ..bare(preset("overworld").with_text(text)) }
}

/// `adjustGenerationSettings` keeps the features of every step but the
/// structures' two, which is where the deltas and basalt columns of a basalt
/// delta, the pillars of `the_end` and the gateways of `end_highlands` are:
/// no flat world has those. The layers `MOTION_BLOCKING` doesn't see are
/// Java's `fill_layer`s, which the game lays itself.
#[test]
fn a_flat_world_runs_the_features_java_runs() {
    for (name, world) in fixture() {
        let (own, freezes) = features::of(&settings_of(&world));
        assert!(!freezes, "{name}");
        let mut own = own.iter();
        for (step, names) in world["steps"].as_array().unwrap().iter().enumerate() {
            for feature in names.as_array().unwrap().iter().filter_map(Value::as_str).filter(|n| *n != "fill_layer") {
                let next = own.next().unwrap_or_else(|| panic!("{name}: no {feature}"));
                let (placement, configured) = jf::flat_placed(feature).expect(feature);
                let same = std::ptr::eq(next.placement, placement) && std::ptr::eq(next.configured, configured);
                assert!(same && usize::from(next.step) == step, "{name}: {feature} of step {step}");
            }
        }
        assert!(own.next().is_none(), "{name}: more than Java's");
    }
}

/// The name Java counts `b` under. The game has no `cave_air`.
fn java_name(b: Block) -> String {
    let id = crate::commands::blocks::state_java_id(b).unwrap_or(b.name());
    id.trim_start_matches("minecraft:").replace(' ', "_")
}

/// How many blocks of each kind a Java chunk's features leave, against what
/// Java's own code left in 1,024 of them.
#[test]
fn features_leave_as_much_as_javas() {
    let compare = |name: &str, world: &Value| {
        let settings = FlatSettings { structures: Some(StructureSets::NONE), ..settings_of(world) };
        let g = generator(SEED, settings.clone());
        let across = if name.starts_with("basalt") { 6 } else { 12 };
        // The End's platform is in the column at (96, 0) and the one before.
        let lo = if name == "the_end" { IVec2::new(-8, -6) } else { IVec2::ZERO };
        let mut own: BTreeMap<String, f64> = BTreeMap::new();
        for (_, b) in changes(&g, &settings, lo, lo + across - 1) {
            *own.entry(java_name(b)).or_default() += 1.0;
        }
        let mut java: BTreeMap<String, f64> =
            world["changed"].as_object().unwrap().iter().map(|(k, n)| (k.clone(), n.as_f64().unwrap())).collect();
        if let Some(n) = java.remove("cave_air") {
            *java.entry("air".into()).or_default() += n;
        }
        if name == "the_end" {
            assert_eq!(own, java, "{name}: one platform");
            return;
        }
        let (own_of, java_of) = (f64::from(across * across * 4), world["chunks"].as_f64().unwrap());
        for k in own.keys().chain(java.keys()).collect::<BTreeSet<_>>() {
            let mean = |of: &BTreeMap<String, f64>, n: f64| of.get(k).map_or(0.0, |c| c / n);
            let (ours, theirs) = (mean(&own, own_of), mean(&java, java_of));
            println!("{name:24} {k:24} {ours:10.3} {theirs:10.3} {:5.2}", ours / theirs);
            // What comes in clumps, a chunk in many, is nowhere near its
            // mean in so few.
            let clumps =
                matches!(&**k, "basalt" | "end_stone" | "glowstone" | "twisting_vines" | "twisting_vines_plant");
            let wide = match theirs {
                t if t > 1000.0 => 0.06,
                t if t > 30.0 && !clumps => 0.12,
                t if t >= 4.0 && !clumps => 0.4,
                t if t >= 1.0 => 0.7,
                _ => {
                    assert!(ours < 2.5, "{name}: {ours} {k}, Java has {theirs}");
                    continue;
                }
            };
            assert!((ours / theirs - 1.0).abs() < wide, "{name}: {ours} {k}, Java has {theirs}");
        }
    };
    let worlds = fixture();
    std::thread::scope(|s| {
        for (name, world) in &worlds {
            s.spawn(move || compare(name, world));
        }
    });
}

/// Layers `biome` would have: its own ground, open to the sky or in a cave.
fn land_for(biome: BiomeName) -> Vec<&'static str> {
    const CAVE: &str = "minecraft:bedrock,40*minecraft:stone,2*minecraft:moss_block,30*minecraft:air,\
                        20*minecraft:stone,2*minecraft:dirt,minecraft:grass_block";
    match biome.name() {
        "nether_wastes" => vec![
            "minecraft:bedrock,110*minecraft:netherrack",
            "minecraft:bedrock,90*minecraft:netherrack,24*minecraft:air,30*minecraft:netherrack",
            "minecraft:bedrock,30*minecraft:netherrack,12*minecraft:lava",
        ],
        "crimson_forest" => vec![
            "minecraft:bedrock,100*minecraft:netherrack,minecraft:crimson_nylium",
            "minecraft:bedrock,60*minecraft:netherrack,minecraft:crimson_nylium,18*minecraft:air,\
             9*minecraft:netherrack,minecraft:crimson_nylium,18*minecraft:air,30*minecraft:netherrack",
        ],
        "warped_forest" => vec![
            "minecraft:bedrock,100*minecraft:netherrack,minecraft:warped_nylium",
            "minecraft:bedrock,60*minecraft:netherrack,minecraft:warped_nylium,18*minecraft:air,\
             9*minecraft:netherrack,minecraft:warped_nylium,18*minecraft:air,30*minecraft:netherrack",
        ],
        "soul_sand_valley" => vec![
            "minecraft:bedrock,100*minecraft:netherrack,6*minecraft:soul_soil,minecraft:soul_sand",
            "minecraft:bedrock,90*minecraft:netherrack,3*minecraft:soul_soil,24*minecraft:air,30*minecraft:netherrack",
        ],
        "basalt_deltas" => vec![
            "minecraft:bedrock,60*minecraft:netherrack,4*minecraft:blackstone,2*minecraft:basalt",
            "minecraft:bedrock,40*minecraft:netherrack,3*minecraft:basalt,24*minecraft:air,20*minecraft:netherrack",
        ],
        "the_end" | "end_highlands" | "end_midlands" | "end_barrens" | "small_end_islands" => {
            vec!["minecraft:bedrock,130*minecraft:end_stone", "minecraft:end_stone"]
        }
        "the_void" => vec!["minecraft:air", "minecraft:bedrock,3*minecraft:end_stone"],
        "lush_caves" | "dripstone_caves" | "sulfur_caves" | "ice_caves" | "deep_dark" => vec![CAVE],
        "desert" => vec!["minecraft:bedrock,40*minecraft:stone,20*minecraft:sandstone,8*minecraft:sand"],
        "badlands" | "wooded_badlands" | "eroded_badlands" => {
            vec!["minecraft:bedrock,40*minecraft:stone,20*minecraft:terracotta,3*minecraft:red_sand"]
        }
        "beach" | "snowy_beach" => vec!["minecraft:bedrock,40*minecraft:stone,6*minecraft:sand"],
        "stony_shore" | "stony_peaks" => vec!["minecraft:bedrock,60*minecraft:stone"],
        "mushroom_fields" => vec!["minecraft:bedrock,60*minecraft:stone,3*minecraft:dirt,minecraft:mycelium"],
        name if name.ends_with("ocean") || name.ends_with("river") => {
            vec!["minecraft:bedrock,20*minecraft:stone,3*minecraft:sand,30*minecraft:water"]
        }
        _ => vec!["minecraft:bedrock,60*minecraft:stone,3*minecraft:dirt,minecraft:grass_block"],
    }
}

/// What is wrong with `b` at `p`: nothing holds it up, over it or beside it,
/// it has lost its other half, or its tip isn't at its end.
fn fault(land: &Land, p: IVec3, b: Block) -> Option<&'static str> {
    let at = |q: IVec3| land.block(q).unwrap();
    let below = at(p - IVec3::Y);
    if b == eb::CHORUS_PLANT {
        // A plant may start beside another's stem, in Java too: it stands
        // until something beside it changes.
        return (!eb::plant_survives(&at, p) && !eb::supports_chorus(below)).then_some("chorus");
    }
    if eb::flower_age(b).is_some() {
        return (!eb::flower_survives(&at, p)).then_some("chorus flower");
    }
    if (!b.is_opaque() || b == Block::CACTUS) && !stays(land.g.generation, b, below) {
        return Some("stands on nothing");
    }
    if !held(land, p, b) {
        return Some("hangs from nothing");
    }
    if !ends_right(land, p, b) {
        return Some("broken off");
    }
    if b == Block::GLOWSTONE && jf::DIRECTIONS.iter().all(|&d| at(p + d) == Block::AIR) {
        return Some("touches nothing");
    }
    let (kind, upper) = ob::double_of(b)?;
    let other = at(if upper { p - IVec3::Y } else { p + IVec3::Y });
    (ob::double_of(other) != Some((kind, !upper))).then_some("cut in half")
}

/// Every one of Java's biomes, on layers that suit it: the land is the same
/// whichever chunk is made first, everything in it stands or hangs from
/// something, and all but the biomes that grow nothing there grow something.
#[test]
fn every_biome_grows_on_layers_that_suit_it() {
    let biomes: Vec<BiomeName> = BiomeName::all().collect();
    assert_eq!(biomes.len(), 68);
    let check = |biome: BiomeName| {
        let mut wrong: BTreeMap<_, (u32, IVec3)> = BTreeMap::new();
        let mut kinds = 0;
        for text in land_for(biome) {
            let settings = grown_on(&format!("{text};{}", biome.name()));
            assert_eq!((settings.biome, settings.features), (biome, true));
            let foreign = biome.overworld().is_some_and(|b| !b.is_overworld());
            let (lo, hi) = (IVec2::splat(-1), IVec2::splat(if foreign { 2 } else { 0 }));
            let (g, again) = (generator(SEED, settings.clone()), generator(SEED, settings.clone()));
            let columns = || (lo.y..=hi.y).flat_map(|z| (lo.x..=hi.x).map(move |x| IVec2::new(x, z)));
            for c in columns() {
                g.generate(IVec3::new(c.x, 0, c.y));
            }
            for c in columns().collect::<Vec<_>>().into_iter().rev() {
                for y in Dimension::Overworld.chunk_rows() {
                    let c = IVec3::new(c.x, y, c.y);
                    let same = ChunkData::diff(&again.generate(c), &g.generate(c), 0).is_some_and(|d| d.is_empty());
                    assert!(same, "{} at {c}: another order, another land", biome.name());
                }
            }
            let land = Land { g: &g, chunks: Default::default() };
            let grown = changes(&g, &settings, lo, hi);
            kinds += grown.iter().map(|(_, b)| b.canonical()).collect::<FxHashSet<_>>().len();
            for (p, b) in grown {
                if let Some(what) = fault(&land, p, b) {
                    let round = [IVec3::Y, IVec3::NEG_Y].map(|d| land.block(p + d).unwrap().name());
                    wrong.entry((biome.name(), what, b.name(), round)).or_insert((0, p)).0 += 1;
                }
            }
        }
        // `end_midlands` and `end_barrens` have no features in Java either,
        // and `the_end` its platform alone, at (100, 0).
        let empty = matches!(biome.name(), "end_midlands" | "end_barrens" | "the_end");
        assert_eq!(kinds == 0, empty, "{}: {kinds} kinds of block", biome.name());
        wrong
    };
    let wrong: Vec<_> = std::thread::scope(|s| {
        let runs: Vec<_> = biomes
            .chunks(9)
            .map(|some| s.spawn(move || some.iter().flat_map(|&b| check(b)).collect::<Vec<_>>()))
            .collect();
        runs.into_iter().flat_map(|r| r.join().unwrap()).collect()
    });
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Java's four nearest starts of every structure set of every world, in two
/// seeds: fortresses, End cities and the corners of ruined portals to the
/// block and piece, bastions (whose designs are the game's own) by chunk and
/// height, and a fossil wherever the height each draws for itself lets it.
/// `/locate` finds the nearest of each and nothing Java hasn't got.
#[test]
fn structures_start_where_java_starts_them() {
    let mut checked = BTreeMap::new();
    for (name, world) in fixture() {
        let settings = settings_of(&world);
        for (seed, sets) in world["starts"].as_object().unwrap() {
            let g = generator(seed_of(seed), settings.clone());
            let mut chunks: BTreeMap<&str, Vec<IVec2>> = BTreeMap::new();
            for start in sets.as_object().unwrap().values().flat_map(|set| set["starts"].as_array().unwrap()) {
                let (chunk, java) = (vec2(&start["chunk"]), bounds(&start["box"]));
                let (kind, pieces) = (start["structure"].as_str().unwrap(), start["pieces"].as_u64().unwrap());
                let at = format!("{name} {seed} {kind} at {chunk}");
                let region = |spacing: i32| chunk.div_euclid(IVec2::splat(spacing));
                *checked.entry(kind.to_owned()).or_insert(0) += 1;
                match kind {
                    "fortress" => {
                        let fortresses = g.fortresses().expect(&at);
                        assert_eq!(fortresses.start_in(region(27)), Some(chunk), "{at}");
                        let own = fortresses.get(region(27)).expect(&at);
                        assert_eq!((own.bounds, own.pieces.len() as u64), (java, pieces), "{at}");
                    }
                    "bastion_remnant" => {
                        let bastions = &g.fortresses().expect(&at).bastions;
                        assert_eq!(bastions.start_in(region(27)), Some(chunk), "{at}");
                        let own = bastions.get(region(27)).expect(&at);
                        assert!((own.bounds.min.y - java.min.y).abs() <= 4, "{at}: {:?} {java:?}", own.bounds);
                    }
                    "end_city" => {
                        assert_eq!(g.end_city_start(region(20)), Some(chunk), "{at}");
                        let cities = g.foreign_structures.cities.as_ref().expect(&at);
                        let own = cities.get(&g, region(20)).expect(&at);
                        assert_eq!((own.bounds, own.pieces.len() as u64), (java, pieces), "{at}");
                    }
                    "ruined_portal_nether" => {
                        assert_eq!(g.ruined_portals.start(region(40)), chunk, "{at}");
                        let own = g.ruined_portals.get(&g, region(40)).expect(&at);
                        assert_eq!(own.origin.y, java.min.y, "{at}: {:?} {java:?}", own.bounds);
                    }
                    "nether_fossil" => {
                        let fossils = g.foreign_structures.fossils.as_ref().expect(&at);
                        assert_eq!(fossils.start_chunk(region(2)), chunk, "{at}");
                        // The game draws a fossil's height itself, so one
                        // may start under a cave's floor, or over none.
                        let ground = g.column(0, 0).height;
                        if let Some(own) = fossils.get(&g, region(2)) {
                            let flat = g.flat.as_ref().unwrap();
                            let y = own.bounds.min.y;
                            assert!(y == java.min.y || y < ground && flat.layer(y).is_solid(), "{at}: {y} {java:?}");
                            assert_eq!(flat.layer(y + 1), Block::AIR, "{at}: {y}");
                        } else {
                            assert!(ground > 100, "{at}: no fossil");
                        }
                    }
                    other => panic!("{other}"),
                }
                chunks.entry(kind).or_default().push(chunk);
            }
            for name in STRUCTURES {
                let found = search(&g, IVec3::ZERO, &Locate::Structure(name.into()));
                let id = if name == "nether_fortress" { "fortress" } else { name };
                let java = chunks.iter().find(|(kind, _)| kind.starts_with(id)).map(|(_, chunks)| chunks);
                match (java, found) {
                    (Some(chunks), Some(at)) if name != "nether_fossil" => {
                        let chunk = IVec2::new(at.x, at.z).div_euclid(IVec2::splat(16));
                        assert!(chunks.contains(&chunk), "{name} at {at}, Java's at {chunks:?}");
                    }
                    (Some(_), found) => assert!(found.is_some(), "no {name}"),
                    // Of the Nether's two only the nearest four are listed.
                    (None, Some(_)) => {
                        let nether = settings.biome.name() != "basalt_deltas" && chunks.contains_key("bastion_remnant");
                        assert!(id == "fortress" && nether, "{}: a {name}", settings.biome.name());
                    }
                    (None, None) => {}
                }
            }
        }
    }
    println!("{checked:?}");
    assert!(checked.len() == 5 && checked.values().all(|&n| n >= 8), "{checked:?}");
}

/// Half the regions of land 264 blocks thick have a fossil: the height is
/// drawn from the whole 384 blocks of `getGenDepth`, and one that comes out
/// under the ground finds none (`NetherFossilStructure`).
#[test]
fn fossils_reach_the_ground_of_high_land() {
    let world = &fixture()["soul_sand_valley_high"];
    let g = generator(SEED, settings_of(world));
    let regions = (0..400).map(|i| IVec2::new(i % 20, i / 20));
    let found = regions.filter(|&r| g.nether_fossil_start(r).is_some()).count();
    // Heights 32 to 381 are drawn, and those over 199 fall on the ground.
    assert!((160..=260).contains(&found), "{found} of 400");
}

/// The blocks of `kind` the structure in `bounds` stands on: chests and
/// spawners are where the game fills them, whichever chunk is made first,
/// over thin land as in high, with the biome's features round them.
#[test]
fn foreign_structures_hold_what_they_should() {
    let worlds = fixture();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut check = |world: &str, bounds: Bounds| {
        let settings = settings_of(&worlds[world]);
        let (g, again) = (generator(SEED, settings.clone()), generator(SEED, settings.clone()));
        let (lo, hi) = (chunk_of(bounds.min), chunk_of(bounds.max));
        let chunks: Vec<IVec3> = (lo.y..=hi.y)
            .flat_map(|y| (lo.z..=hi.z).flat_map(move |z| (lo.x..=hi.x).map(move |x| IVec3::new(x, y, z))))
            .collect();
        for &c in chunks.iter().rev() {
            again.generate(c);
        }
        for c in chunks {
            let made = g.generate(c);
            assert!(ChunkData::diff(&made, &again.generate(c), 0).is_some_and(|d| d.is_empty()), "{world}: {c}");
            let holds = g.structure_features(c);
            assert_eq!(holds, again.structure_features(c));
            for (p, holds) in holds {
                let l = local_of(p);
                let b = made.get(l.x as usize, l.y as usize, l.z as usize);
                let ok = match holds {
                    Holds::Spawner(_) => b == Block::SPAWNER,
                    _ => b.name().contains("chest"),
                };
                assert!(ok, "{world}: {holds:?} at {p} is {}", b.name());
                let kind = format!("{holds:?}");
                *seen.entry(format!("{world} {}", kind.split(['(', ' ']).next().unwrap())).or_default() += 1;
            }
        }
    };
    for world in ["nether_wastes_thin", "crimson_forest_caves", "soul_sand_valley_high", "basalt_deltas_caves"] {
        let g = generator(SEED, settings_of(&worlds[world]));
        let regions = || (-2..2).flat_map(|z| (-2..2).map(move |x| IVec2::new(x, z)));
        let fortresses = g.fortresses().unwrap();
        check(world, regions().find_map(|r| fortresses.get(r)).expect(world).bounds);
        if let Some(bastion) = regions().find_map(|r| fortresses.bastions.get(r)) {
            check(world, bastion.bounds);
        } else {
            assert_eq!(world, "basalt_deltas_caves", "a bastion");
        }
    }
    let g = generator(SEED, settings_of(&worlds["end_highlands"]));
    let cities = g.end_cities_near(IVec2::splat(-400), IVec2::splat(400));
    let city = cities.iter().find(|c| c.elytra_frame.is_some()).expect("a city with a ship");
    check("end_highlands", city.bounds);
    println!("{seen:#?}");
    assert_eq!(seen.keys().filter(|k| k.ends_with("Spawner")).count(), 4, "{seen:?}");
    assert_eq!(seen.keys().filter(|k| k.ends_with("Chest") || k.ends_with("Loot")).count(), 8, "{seen:?}");
}

/// `StructurePiece.fillColumnDown` goes on to the ground, or the block over
/// the lowest there is: a fortress 100 blocks over thin land stands on its
/// pillars, and one over nothing has them end at y -62.
#[test]
fn a_fortress_stands_on_its_pillars() {
    for (land, ground) in [("minecraft:bedrock,3*minecraft:netherrack", -61), ("minecraft:air", -63)] {
        // Alone, since a pillar ends on whatever stands under it.
        let sets = Some(StructureSets::of(&[StructureSet::NetherComplexes]));
        let settings =
            FlatSettings { features: false, structures: sets, ..grown_on(&format!("{land};soul_sand_valley")) };
        let g = generator(SEED, settings);
        let fortresses = g.fortresses().unwrap();
        let regions = (-3..3).flat_map(|z| (-3..3).map(move |x| IVec2::new(x, z)));
        let fortress = regions.into_iter().find_map(|r| fortresses.get(r)).expect("a fortress");
        let land = Land { g: &g, chunks: Default::default() };
        let mut pillars = 0;
        for z in fortress.bounds.min.z..=fortress.bounds.max.z {
            for x in fortress.bounds.min.x..=fortress.bounds.max.x {
                let bricks = |y: i32| land.block(IVec3::new(x, y, z)) == Some(Block::NETHER_BRICKS);
                if (ground + 1..40).any(bricks) {
                    assert!((ground + 1..40).all(bricks), "broken off at {x} {z}");
                    assert!(!bricks(ground), "into the ground at {x} {z}");
                    pillars += 1;
                }
            }
        }
        assert!(pillars > 40, "{pillars}");
    }
}

/// A flat world of `the_end` has the obsidian platform at its fixed place,
/// in its land or over it, and no pillars, so no crystals either; one of
/// `end_highlands` has no gateways.
#[test]
fn the_ends_platform_is_all_of_the_end_there_is() {
    for land in ["minecraft:bedrock,130*minecraft:end_stone", "minecraft:end_stone", "2*minecraft:end_stone_bricks"] {
        let settings = grown_on(&format!("{land};the_end"));
        let g = generator(SEED, settings.clone());
        assert!(g.spike_crystals().is_empty());
        let platform = changes(&g, &settings, IVec2::new(-3, -3), IVec2::new(3, 3));
        let obsidian = platform.iter().filter(|(_, b)| *b == Block::OBSIDIAN);
        assert_eq!(obsidian.clone().count(), 25);
        let on = |p: IVec3| p.y == 48 && (p - IVec3::new(100, 48, 0)).abs().max_element() <= 2;
        assert!(obsidian.clone().all(|(p, _)| on(*p)));
        let dug = platform.iter().filter(|(p, b)| *b == Block::AIR && (49..52).contains(&p.y)).count();
        assert_eq!((dug, platform.len()), if land.contains("130") { (75, 100) } else { (0, 25) }, "{land}");
    }
    let settings = grown_on("minecraft:bedrock,130*minecraft:end_stone;end_highlands");
    let g = generator(SEED, settings.clone());
    let grown = changes(&g, &settings, IVec2::splat(-8), IVec2::splat(8));
    assert!(grown.iter().all(|(_, b)| *b == eb::CHORUS_PLANT || eb::flower_age(*b).is_some()));
}

/// `NetherFossilPieces.placeDriedGhast` puts one in the lowest layer of a
/// fossil's box, if there is air. A fossil's lowest layer is the ground's
/// highest, so on level ground there never is.
#[test]
fn fossils_of_level_ground_have_no_dried_ghasts() {
    let settings = FlatSettings { features: false, ..settings_of(&fixture()["soul_sand_valley"]) };
    let g = generator(SEED, settings.clone());
    let kinds: FxHashSet<Block> = changes(&g, &settings, IVec2::ZERO, IVec2::splat(5))
        .into_iter()
        .map(|(_, b)| b.canonical())
        .filter(|b| b.name() == "bone block" || *b == crate::world::dried_ghast::DRIED_GHAST)
        .collect();
    assert_eq!(kinds.len(), 1, "bones alone: {kinds:?}");
}

/// The two passes round the structures' steps hold every feature.
#[test]
fn features_run_before_or_after_the_structures() {
    for (biome, early, late) in [("soul_sand_valley", 1, 16), ("small_end_islands", 1, 0), ("the_end", 0, 1)] {
        let (all, _) = features::of(&grown_on(&format!("minecraft:netherrack;{biome}")));
        let count = |pass| all.iter().filter(|f| f.pass() == pass).count();
        assert_eq!((count(Pass::Early), count(Pass::Late)), (early, late), "{biome}");
    }
}

/// What a chunk sees of the chunks round it is what the last of them left: it
/// is shown none before another that itself was grown over it.
#[test]
fn a_chunk_sees_what_was_grown_last() {
    for chunk in [IVec2::new(0, 0), IVec2::new(-1, 0), IVec2::new(4, 7), IVec2::new(-3, -5)] {
        let before = foreign::grown_before(chunk);
        assert_eq!(before.len(), [0, 2, 6, 8][(chunk.x & 1 | (chunk.y & 1) << 1) as usize], "{chunk}");
        for (i, &c) in before.iter().enumerate() {
            let later = foreign::grown_before(c).into_iter().find(|b| before[i..].contains(b));
            assert_eq!(later, None, "{chunk} is shown {c} first");
        }
    }
}

/// `StructurePiece.fillColumnDown` goes down a whole column of the world, and
/// the chunks a pillar passes through agree on where it ends: on the ground,
/// on a ruined portal under the fortress, or on a basalt pillar's side in a
/// cave. Each column is compared with one painted in a single piece.
#[test]
fn a_pillar_ends_in_one_place_across_chunks() {
    let mut met = 0;
    for land in [
        "minecraft:bedrock,92*minecraft:netherrack",
        "minecraft:bedrock,94*minecraft:netherrack",
        "minecraft:bedrock,60*minecraft:netherrack,80*minecraft:air,20*minecraft:netherrack",
    ] {
        let sets = Some(StructureSets::of(&[StructureSet::NetherComplexes, StructureSet::RuinedPortals]));
        let settings = FlatSettings { structures: sets, ..grown_on(&format!("{land};soul_sand_valley")) };
        let g = generator(SEED, settings);
        let (flat, fortresses) = (g.flat.as_ref().unwrap(), g.fortresses().unwrap());
        for fortress in (-4..4).flat_map(|z| (-4..4).map(move |x| IVec2::new(x, z))).filter_map(|r| fortresses.get(r)) {
            let (lo, hi) = (chunk_of(fortress.bounds.min), chunk_of(fortress.bounds.max));
            let columns = (lo.z..=hi.z).flat_map(|z| (lo.x..=hi.x).map(move |x| IVec2::new(x, z)));
            for column in columns {
                let base = IVec3::new(column.x * CHUNK_SIZE_I, WORLD_MIN_Y, column.y * CHUNK_SIZE_I);
                let portal = g.ruined_portals.start(column.div_euclid(IVec2::splat(20)));
                let portal = (portal * JAVA_CHUNK).div_euclid(IVec2::splat(CHUNK_SIZE_I));
                let caves = land.contains("air");
                if !caves && (portal - column).abs().max_element() > 1 {
                    continue;
                }
                let mut whole = vec![Block::AIR; CHUNK_VOLUME * ROWS];
                for (row, cells) in whole.as_chunks_mut::<CHUNK_VOLUME>().0.iter_mut().enumerate() {
                    let c = IVec3::new(column.x, row_y(row) / CHUNK_SIZE_I, column.y);
                    cells.copy_from_slice(&dense(&g.flat_ground(flat, c, false, false))[..]);
                    g.ruined_portals.paint(&g, cells, c * CHUNK_SIZE_I);
                }
                let before = whole.clone();
                let top = base + IVec3::new(CHUNK_SIZE_I - 1, WORLD_MAX_Y - WORLD_MIN_Y - 1, CHUNK_SIZE_I - 1);
                fortresses.paint_box(&mut whole, base, top, &|_, _, _, _| unreachable!("the column is whole"));
                met += u32::from(whole != before);
                let made = g.flat_ground_column(flat, column);
                for (i, &b) in whole.iter().enumerate().skip(AREA) {
                    let l =
                        IVec3::new((i % CHUNK_SIZE) as i32, (i / AREA) as i32, (i / CHUNK_SIZE % CHUNK_SIZE) as i32);
                    let own = made.get(l.x as usize, WORLD_MIN_Y + l.y, l.z as usize);
                    assert_eq!(own.name(), b.name(), "{land} at {}", base + l);
                }
            }
        }
    }
    println!("{met} columns");
    assert!(met > 20, "{met}");
}

/// `NetherFossilStructure` lies a fossil on the highest layer of the land that
/// is neither air nor a fluid's own block: on seagrass or a coral too, which
/// hold water, but not on what Java lays last. The heights are the jar's.
#[test]
fn fossils_lie_on_any_layer_but_a_fluid() {
    for (top, y) in [
        ("netherrack", Some(57)),
        ("seagrass", Some(57)),
        ("kelp", Some(57)),
        ("tube_coral", Some(57)),
        ("sea_pickle", Some(57)),
        ("oak_leaves", Some(57)),
        ("oak_slab", Some(57)),
        ("glass", Some(57)),
        ("cobweb", Some(56)),
        ("crimson_roots", Some(56)),
        ("water", None),
        ("lava", None),
    ] {
        let land = format!("minecraft:bedrock,120*minecraft:netherrack,minecraft:{top};soul_sand_valley");
        let sets = Some(StructureSets::of(&[StructureSet::NetherFossils]));
        let g = generator(SEED, FlatSettings { structures: sets, ..grown_on(&land) });
        let fossils = g.foreign_structures.fossils.as_ref().unwrap();
        let found: Vec<i32> = (-6..6)
            .flat_map(|z| (-6..6).map(move |x| IVec2::new(x, z)))
            .filter_map(|r| fossils.get(&g, r))
            .map(|f| f.origin.y)
            .collect();
        assert!(found.iter().all(|&f| Some(f) == y), "{top}: {found:?}");
        // One in fourteen starts looking under the land's top.
        assert!(if y.is_some() { found.len() > 100 } else { found.is_empty() }, "{top}: {}", found.len());
        assert_eq!(g.nearest_nether_fossil(IVec2::ZERO, 1600).map(|p| p.y), y, "{top}");
    }
}
