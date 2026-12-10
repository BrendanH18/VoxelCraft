use super::super::chunk::chunk_of;
use super::*;

const SEED: u64 = 12345;

#[test]
fn placement_matches_independent_java_random_starts() {
    // Independently calculated with a Python 48-bit java.util.Random
    // (the same oracle reproduces the trail ruins' vectors): seed 12345,
    // spacing 24, separation 8, salt 20083232.
    let cities = AncientCities::new(SEED);
    for (r, c) in [((0, 0), (11, 15)), ((-1, -1), (-18, -18)), ((2, -3), (59, -60)), ((-17, 23), (-402, 553))] {
        assert_eq!(cities.start_chunk(IVec2::new(r.0, r.1)), IVec2::new(c.0, c.1));
    }
}

fn city(g: &Generator) -> Arc<City> {
    let at = g.ancient_cities.nearest(g, IVec2::ZERO, 8000).expect("an ancient city within 8000 blocks");
    eprintln!("ancient_city: {at}");
    let region = IVec2::new(at.x, at.z).div_euclid(IVec2::splat(16 * SPACING));
    let city = g.ancient_cities.get(g, region).expect("the located city");
    assert_eq!(city.at, at);
    city
}

#[test]
fn cities_stand_in_the_deep_dark_round_their_portal() {
    let g = Generator::with_generation(SEED, Dimension::Overworld, Generation::V3);
    let city = city(&g);
    let lib = jigsaw::ancient_cities();
    assert!(allowed(g.biome_at(city.at)));
    assert_eq!(city.at.y, START_Y);
    let start = city.pieces[0];
    assert!(lib.templates[start.template as usize].name.starts_with("ancient_city/city_center/city_center_"));
    assert_eq!(start.origin.y, FLOOR_Y);
    assert_eq!(((start.bounds.min + start.bounds.max) / 2).with_y(START_Y), city.at);
    assert!(city.pieces.len() >= 12, "{} pieces", city.pieces.len());
    for (i, a) in city.pieces.iter().enumerate() {
        assert!(a.depth <= MAX_DEPTH + 1);
        let d = (a.bounds.max - city.at).abs().max((a.bounds.min - city.at).abs());
        assert!(d.x <= MAX_DISTANCE + 1 && d.z <= MAX_DISTANCE + 1, "{a:?}");
        for b in &city.pieces[i + 1..] {
            assert!(!a.bounds.intersects(&b.bounds), "{a:?} overlaps {b:?}");
        }
    }
    let has = |pred: &dyn Fn(Block) -> bool| city.cells.values().flatten().any(|&(_, b)| pred(b));
    assert!(has(&|b| b == super::super::jukebox::REINFORCED_DEEPSLATE));
    assert!(has(&|b| {
        b == super::super::nether_biome_blocks::SOUL_FIRE
            || super::super::mount_states::lantern_of(b).is_some_and(|l| l.soul)
    }));
    assert!(has(&|b| cb::sensor_of(b).is_some()));
    let summoning = cb::sculk_shrieker(false, true, false);
    let placed = city.ops.values().flatten().any(|&(_, op)| op == PatchOp::Place(summoning));
    assert!(has(&|b| b == summoning) || placed, "summoning shriekers");
    assert!(!has(&|b| cb::shrieker_of(b).is_some_and(|(_, summon, _)| !summon)), "every city shrieker can summon");
    assert!(city.ops.values().flatten().any(|&(_, op)| op == PatchOp::Sculk), "sculk patches");
    assert!(!city.chests.is_empty());
    assert!(g.in_ancient_city(city.at.with_y(FLOOR_Y + 2)));
    assert!(!g.in_ancient_city(city.at + IVec3::new(2000, 0, 0)));
    // Only generation 3 has cities.
    let old = Generator::with_generation(SEED, Dimension::Overworld, Generation::V2);
    assert!(old.ancient_cities.nearest(&old, IVec2::ZERO, 8000).is_none());
    assert!(!old.in_ancient_city(city.at));
}

#[test]
fn generated_chunks_carry_the_city_and_its_chests() {
    let g = Arc::new(Generator::with_generation(SEED, Dimension::Overworld, Generation::V3));
    let city = city(&g);
    let start = city.pieces[0];
    // The portal frame's west pillar, and open air over the plaza's corner.
    let frame = start.world(IVec3::new(13, 10, 21));
    let open = start.world(IVec3::new(4, 12, 4));
    for p in [frame, open] {
        let data = g.generate(chunk_of(p));
        let l = p - chunk_of(p) * CHUNK_SIZE_I;
        let b = data.get(l.x as usize, l.y as usize, l.z as usize);
        if p == frame {
            assert_eq!(b, super::super::jukebox::REINFORCED_DEEPSLATE);
        } else {
            assert_eq!(b, Block::AIR, "carved over the plaza at {p}");
        }
    }
    // Painting is independent of the chunk grid's offset (GEN-07).
    let mut a = Box::new([Block::STONE; CHUNK_VOLUME]);
    let base = chunk_of(frame) * CHUNK_SIZE_I;
    g.ancient_cities.paint(&g, &mut a, base);
    g.ancient_cities.cache.lock().unwrap().clear();
    let mut b = Box::new([Block::STONE; CHUNK_VOLUME]);
    g.ancient_cities.paint(&g, &mut b, base);
    assert!(a.iter().zip(b.iter()).all(|(x, y)| x == y));
    // Chests register their tables when their chunk loads.
    let (chest, _, ice) = city.chests[0];
    let cpos = chunk_of(chest);
    let data = g.generate(cpos);
    assert!(g.structure_features(cpos).iter().any(|(p, f)| {
        *p == chest && matches!(f, super::super::fortress::Feature::AncientCityChest(_, i) if *i == ice)
    }));
    let mut world = super::super::World::new_headless(g.clone(), Default::default(), 1);
    world.register_structure_features(cpos, &data);
    let filled = world.chests.get(&chest).expect("a filled chest");
    assert!(filled.slots.iter().flatten().count() > 0);
}

#[test]
fn processors_follow_the_java_lists() {
    let lib = jigsaw::ancient_cities();
    let piece = |name: &str| jigsaw::single(lib, name, IVec3::ZERO, 0, 7);
    let generic = piece("ancient_city/structures/barracks");
    let start = piece("ancient_city/city_center/city_center_1");
    let walls = piece("ancient_city/walls/intact_horizontal_wall_1");
    let ice = piece("ancient_city/structures/ice_box_1");
    let slab = Block::from_name("deepslate tile slab").unwrap();
    let (mut cracked, mut gone, mut start_cracked, mut start_gone, mut slabs_gone) = (0, 0, 0, 0, 0);
    let n = 40_000;
    for i in 0..n {
        let at = IVec3::new(i % 200, -50, i / 200);
        match CityPalette.process(sb::DEEPSLATE_BRICKS, at, &generic) {
            None => gone += 1,
            Some(b) if b == sb::CRACKED_DEEPSLATE_BRICKS => cracked += 1,
            _ => {}
        }
        match CityPalette.process(sb::DEEPSLATE_BRICKS, at, &start) {
            None => start_gone += 1,
            Some(b) if b == sb::CRACKED_DEEPSLATE_BRICKS => start_cracked += 1,
            _ => {}
        }
        if CityPalette.process(slab, at, &walls) != Some(slab) {
            slabs_gone += 1;
        }
        assert_eq!(CityPalette.process(sb::DEEPSLATE_BRICKS, at, &ice), Some(sb::DEEPSLATE_BRICKS));
    }
    // One position-seeded float decides both: rot above 0.95, cracking below 0.3.
    let near = |count: i32, share: f64| (count as f64 / n as f64 - share).abs() < 0.01;
    assert!(near(gone, 0.05) && near(cracked, 0.3), "{gone} {cracked}");
    assert!(start_gone == 0 && near(start_cracked, 0.3), "{start_gone} {start_cracked}");
    // Walls: rot, then the slab rule.
    assert!(near(slabs_gone, 0.05 + 0.3), "{slabs_gone}");
    assert_eq!(CityPalette.role("shrieker"), Some(cb::sculk_shrieker(false, true, false)));
}

/// v1.0 final F5: Java's aquifers are dry in the deep-dark region (the
/// overworld `aquifers.exclusion`), so no cave water borders a generation 7
/// city. Counts the water in and round the city's start piece and the
/// pieces next to it, leaving out spring sources; generation 6, without
/// the exclusion, is printed for the record. v1.0 second gap round R8c:
/// generation 7's `beard_box` opens the rock beside the pieces, and where
/// that margin leaves the deep dark (the city's bounds reach past it) the
/// aquifer fills it as Java's does; those cells are counted apart. None
/// stands in a piece or in the deep dark.
#[test]
fn generation_7_cities_hold_no_aquifer_water() {
    let water = |generation: Generation| {
        let g = Generator::with_generation(SEED, Dimension::Overworld, generation);
        let city = city(&g);
        let near = Bounds { min: city.at - IVec3::new(48, 40, 48), max: city.at + IVec3::new(48, 20, 48) };
        let lo = near.min.div_euclid(IVec3::splat(CHUNK_SIZE_I));
        let hi = near.max.div_euclid(IVec3::splat(CHUNK_SIZE_I));
        let mut count = 0;
        let mut outside_deep_dark = 0;
        for cy in lo.y..=hi.y {
            for cz in lo.z..=hi.z {
                for cx in lo.x..=hi.x {
                    let cpos = IVec3::new(cx, cy, cz);
                    let base = cpos * CHUNK_SIZE_I;
                    let data = g.generate(cpos);
                    // Springs (`spring_water`, after the city as Java's
                    // fluid_springs step) are set into any wall, as in Java.
                    let springs = crate::world::underground::spring_ticks(&g, cpos, &data);
                    for y in 0..CHUNK_SIZE_I {
                        for z in 0..CHUNK_SIZE_I {
                            for x in 0..CHUNK_SIZE_I {
                                let p = base + IVec3::new(x, y, z);
                                let inside = city.bounds.contains(p) || near.contains(p) && p.y < START_Y;
                                let margin = generation >= Generation::V7
                                    && !city.pieces.iter().any(|q| q.bounds.contains(p))
                                    && g.biome_at(p) != Biome::DeepDark;
                                if inside
                                    && data.get(x as usize, y as usize, z as usize).is_water()
                                    && !springs.contains(&p)
                                    && margin
                                {
                                    outside_deep_dark += 1;
                                } else if inside
                                    && data.get(x as usize, y as usize, z as usize).is_water()
                                    && !springs.contains(&p)
                                {
                                    if count < 8 && generation >= Generation::V7 {
                                        let c = g.column(p.x, p.z);
                                        eprintln!(
                                            "water at {p} (city {:?}, height {}, erosion {}, biome {:?})",
                                            city.bounds.contains(p),
                                            c.height,
                                            c.climate.erosion,
                                            g.biome_at(p)
                                        );
                                    }
                                    count += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
        eprintln!("{generation:?}: {outside_deep_dark} water in the beard's margin outside the deep dark");
        count
    };
    let old = water(Generation::V6);
    let new = water(Generation::V7);
    eprintln!("water round the city: generation 6 {old}, generation 7 {new}");
    assert_eq!(new, 0, "generation 7 water round the city");
}

/// v1.10 Track 8 (GEN-05j): `SKULLS` are the skulls of Java 26.4's
/// ancient city templates (the fixture), and a generation 12 city stands
/// one in each barracks and first medium pillar; generation 11 has none.
#[test]
fn generation_12_cities_hold_javas_skeleton_skulls() {
    let java: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/java/26.4/worldgen_leftovers.json")).unwrap();
    let skulls = java["ancient_city_skulls"].as_object().unwrap();
    assert_eq!(skulls.len(), SKULLS.len());
    for (name, cell, rotation) in SKULLS {
        let j = &skulls[name]["skulls"];
        assert_eq!(j.as_array().unwrap().len(), 1, "{name}");
        assert_eq!(j[0]["block"], "skeleton_skull");
        let pos: Vec<i64> = j[0]["pos"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
        assert_eq!(pos, cell.to_array().map(i64::from), "{name}");
        assert_eq!(j[0]["rotation"], rotation, "{name}");
        // The game's template is Java's size, so the cell is inside it.
        let t = catalogue::library().templates.iter().find(|t| t.name == name).expect("in the catalogue");
        let size: Vec<i64> = skulls[name]["size"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
        assert_eq!(size, t.size.to_array().map(i64::from), "{name}");
    }
    let count = |generation| {
        let g = Generator::with_generation(SEED, Dimension::Overworld, generation);
        let c = city(&g);
        let lib = catalogue::library();
        let holders =
            c.pieces.iter().filter(|p| SKULLS.iter().any(|s| s.0 == lib.templates[p.template as usize].name)).count();
        let skulls = c
            .cells
            .values()
            .flatten()
            .filter(|(_, b)| {
                super::super::skulls::owns(b.0)
                    && super::super::skulls::decode(*b).is_some_and(|s| s.kind == super::super::skulls::Kind::Skeleton)
            })
            .count();
        (holders, skulls)
    };
    let (holders, skulls) = count(Generation::V12);
    eprintln!("generation 12: {holders} skull pieces, {skulls} skulls");
    assert!(holders > 0, "the city has a barracks or first medium pillar");
    assert!(skulls > 0 && skulls <= holders, "{skulls} skulls in {holders} pieces");
    assert_eq!(count(Generation::V11).1, 0, "no generation 11 skulls");
}
