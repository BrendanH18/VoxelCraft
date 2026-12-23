//! v1.14 Track 15: the mobs of a Single Biome world, in a real headless
//! world through the entity update the game runs: a biome's own list
//! wherever the biome is, and the residents its structures come with. The
//! structures are a Superflat world's too (Track 14).

use std::collections::BTreeSet;
use std::sync::Arc;

use super::m3_restart_tests::{Folder, load, restart_on};
use super::*;
use crate::simulation::lighting::SpawnLight;
use crate::world::biome::Biome;
use crate::world::terrain::{Generation, Generator};
use crate::world::world_type::{BiomeName, FlatSettings, WorldKind, WorldOptions};

const SEED: u64 = 12345;

fn generator(biome: Biome) -> Arc<Generator> {
    let options = WorldOptions::new(WorldKind::SingleBiome(BiomeName::from(biome)));
    Arc::new(Generator::with_options(SEED, Dimension::Overworld, Generation::LATEST, Arc::new(options)))
}

fn ctx(at: IVec3, light: SpawnLight) -> Ctx {
    Ctx {
        // Nothing chases them, so what is there has come by itself.
        players: vec![Target::new(PlayerId::HOST, at.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), false)],
        daylight: if light == SpawnLight::DAY { 1.0 } else { 0.0 },
        spawning: true,
        raining: false,
        dimension: Dimension::Overworld,
        spawn_light: light,
    }
}

/// A Superflat world of `layers;biome`, with its features and structures.
fn flat(layers: &str) -> Arc<Generator> {
    let settings = FlatSettings { features: true, structures: None, ..FlatSettings::default().with_text(layers) };
    let options = WorldOptions::new(WorldKind::Flat(settings));
    Arc::new(Generator::with_options(SEED, Dimension::Overworld, Generation::LATEST, Arc::new(options)))
}

/// The world loaded round `at`, with its light.
fn world(biome: Biome, at: IVec3, distance: i32) -> World {
    world_of(generator(biome), at, distance)
}

fn world_of(g: Arc<Generator>, at: IVec3, distance: i32) -> World {
    let mut world = World::new_headless(g, Default::default(), distance);
    load(&mut world, at, &[at]);
    while !world.light_settled() {
        world.update(at.as_dvec3());
    }
    world
}

/// Every kind that appears in `seconds` with a player at `at`. They are taken
/// away each second, so that no kind fills the cap.
fn come(world: &mut World, at: IVec3, light: SpawnLight, seconds: u32) -> BTreeSet<&'static str> {
    let ctx = ctx(at, light);
    let mut e = Entities::new(5);
    let mut seen = BTreeSet::new();
    for _ in 0..seconds {
        for _ in 0..20 {
            world.update(at.as_dvec3());
            e.update(0.05, world, &ctx);
        }
        seen.extend(e.mobs.iter().map(|m| m.kind.name()));
        e.mobs.clear();
    }
    seen
}

/// The biomes' `gameplay/natural_mob_spawns` in Java 26.4.1, which a biome
/// keeps in whatever dimension it is: the Nether's mobs by day on open
/// ground, since theirs ask for no darkness, endermen where it is dark, and
/// The Void's nobody.
#[test]
fn a_foreign_biomes_own_mobs_live_in_its_overworld() {
    // Each biome with the mobs that are sure to come and the rest of its list.
    let cases: [(Biome, SpawnLight, &[&str], &[&str]); 7] = [
        (
            Biome::NetherWastes,
            SpawnLight::DAY,
            &["zombified piglin", "ghast"],
            // A young zombified piglin may come on a chicken.
            &["magma cube", "enderman", "piglin", "strider", "chicken"],
        ),
        (Biome::CrimsonForest, SpawnLight::DAY, &["hoglin", "piglin"], &["zombified piglin", "strider", "chicken"]),
        (Biome::BasaltDeltas, SpawnLight::DAY, &["magma cube"], &["ghast", "strider"]),
        (Biome::WarpedForest, SpawnLight::NIGHT, &["enderman"], &["strider"]),
        (Biome::TheEnd, SpawnLight::NIGHT, &["enderman"], &[]),
        (Biome::TheVoid, SpawnLight::NIGHT, &[], &[]),
        (Biome::MushroomFields, SpawnLight::NIGHT, &["mooshroom"], &["bat", "glow squid"]),
    ];
    std::thread::scope(|s| {
        for (biome, light, some, others) in cases {
            s.spawn(move || {
                let ground = generator(biome).column(0, 0).height;
                let at = IVec3::new(0, ground + 1, 0);
                let seen = come(&mut world(biome, at, 2), at, light, 40);
                println!("{biome:?}: {seen:?}");
                for kind in some {
                    assert!(seen.contains(kind), "no {kind} in {biome:?}: {seen:?}");
                }
                assert!(seen.iter().all(|k| some.contains(k) || others.contains(k)), "{biome:?}: {seen:?}");
            });
        }
    });
}

/// `mob_spawn_settings.spawn_costs`, a biome's too.
#[test]
fn spawn_costs_come_with_the_biome() {
    let crowd = |biome: Biome| {
        let world = World::new_headless(generator(biome), Default::default(), 1);
        let mut e = Entities::new(3);
        for x in 0..4 {
            e.spawn(MobKind::Enderman, DVec3::new(f64::from(x) + 0.5, 100.0, 0.5));
        }
        e.nether_cost_allows(&world, MobKind::Enderman, IVec3::new(2, 100, 2))
    };
    assert!(!crowd(Biome::WarpedForest) && !crowd(Biome::SoulSandValley));
    assert!(crowd(Biome::CrimsonForest) && crowd(Biome::TheEnd) && crowd(Biome::Plains));
}

/// A fortress in an Overworld of the Nether's biomes has its own list, and
/// a bastion its residents, once: in a world of one biome, and over thin
/// flat land and inside thick.
#[test]
fn the_nethers_structures_bring_their_mobs() {
    for g in [
        generator(Biome::NetherWastes),
        flat("minecraft:bedrock,3*minecraft:netherrack;nether_wastes"),
        flat("minecraft:bedrock,100*minecraft:netherrack,minecraft:crimson_nylium;crimson_forest"),
    ] {
        let fortress = g.nearest_fortress(glam::IVec2::ZERO).expect("a fortress");
        let mut there = world_of(g.clone(), fortress, 2);
        let seen = come(&mut there, fortress, SpawnLight::DAY, 40);
        assert!(seen.contains("wither skeleton") || seen.contains("blaze"), "{seen:?}");

        let at = g.nearest_bastion(glam::IVec2::ZERO).expect("a bastion");
        let bastion = g.bastions_near(at, 32).remove(0);
        let middle = (bastion.bounds.min + bastion.bounds.max) / 2;
        let there = world_of(g.clone(), middle, 3);
        let ctx = ctx(middle, SpawnLight::DAY);
        let mut e = Entities::new(8);
        e.populate_bastions(1.0, &there, &ctx);
        let residents = e.mobs.len();
        let piglins = e.mobs.iter().filter(|m| matches!(m.kind, MobKind::Piglin | MobKind::PiglinBrute)).count();
        assert!(piglins > 3, "{piglins} of {residents}");
        let folder = Folder::new("overworld-bastion");
        e.mobs.clear();
        let (mut there, mut e) = restart_on(&folder, &there, &e, g.clone());
        load(&mut there, middle, &[bastion.bounds.min, middle, bastion.bounds.max]);
        e.populate_bastions(2.0, &there, &ctx);
        assert!(e.mobs.is_empty(), "no second batch");
    }
}

/// An End city in an Overworld of `end_highlands`, flat too: a shulker to a
/// marker and an elytra in its ship, as in the End, and once.
#[test]
fn an_end_city_in_the_overworld_has_its_shulkers() {
    for g in [generator(Biome::EndHighlands), flat("minecraft:bedrock,130*minecraft:end_stone;end_highlands")] {
        let cities = g.end_cities_near(glam::IVec2::splat(-3000), glam::IVec2::splat(3000));
        let city = cities.iter().find(|c| c.elytra_frame.is_some()).expect("a city with a ship");
        let frame = city.elytra_frame.unwrap().cell;
        let near: Vec<IVec3> =
            city.sentries.iter().copied().filter(|s| (*s - frame).abs().max_element() <= 48).collect();
        assert!(!near.is_empty());
        let mut there = world_of(g.clone(), frame, 2);
        load(&mut there, frame, &near);
        let mut e = Entities::new(SEED);
        e.populate_end_cities(&there);
        assert!(e.count(MobKind::Shulker) >= near.len(), "{} shulkers", e.count(MobKind::Shulker));
        assert_eq!(e.decor.len(), 1, "the elytra's frame");
        let folder = Folder::new("overworld-city");
        e.mobs.clear();
        e.decor.clear();
        let (mut there, mut e) = restart_on(&folder, &there, &e, g.clone());
        load(&mut there, frame, &near);
        e.populate_end_cities(&there);
        assert!(e.mobs.is_empty() && e.decor.is_empty(), "they came once");
    }
}

/// `EndSpikeFeature.placeSpike` puts a crystal on each pillar as the chunk
/// is made: one a player broke stays broken.
#[test]
fn the_pillars_crystals_come_once() {
    let g = generator(Biome::TheEnd);
    let at = IVec3::new(0, g.column(0, 0).height + 1, 0);
    let mut there = world(Biome::TheEnd, at, 2);
    let tops: Vec<IVec3> = g.spike_crystals().iter().map(|c| c.floor().as_ivec3()).collect();
    load(&mut there, at, &tops);
    let ctx = Ctx { spawning: false, ..ctx(at, SpawnLight::DAY) };
    let mut e = Entities::new(1);
    e.update(0.05, &there, &ctx);
    assert_eq!((e.crystals.len(), tops.len()), (10, 10));
    for crystal in &e.crystals.list {
        assert!(tops.contains(&crystal.pos.floor().as_ivec3()));
        assert!(crystal.show_bottom && crystal.beam.is_none(), "as placeSpike sets it up");
    }
    // No dragon to fight for them.
    assert!(e.fight.is_none());

    // A player breaks one, and closes the game.
    let blow = crystal::Blow::Player { id: PlayerId::HOST, creative: false };
    assert!(e.crystals.hit(e.crystals.list[0].id, blow));
    e.update(0.05, &there, &ctx);
    assert_eq!(e.crystals.len(), 9);
    let folder = Folder::new("overworld-crystals");
    let (mut there, mut e) = restart_on(&folder, &there, &e, g.clone());
    load(&mut there, at, &tops);
    for _ in 0..20 {
        e.update(0.05, &there, &ctx);
    }
    assert_eq!(e.crystals.len(), 9);
}
