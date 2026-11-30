//! Output digests for performance work (2026-11-30, see
//! `docs/verification/2026-11-30-performance-generation-meshing.md`).
//!
//! A speed-up must leave the game's output bit for bit as it was. These
//! `#[ignore]`d tests digest it and compare with the digests pinned at
//! `225392f` (the branch's base), before any of the changes:
//!
//! - generated chunks (block IDs and structure features) of generations 1
//!   to 7 in all three dimensions on seeds 0 and 12345, around spawn and
//!   in a second area per dimension (the Overworld's is the v1.0 soak's
//!   slow stretch of seed 12345), and generation 7 on the golden sets of
//!   `golden_v5` (villages, cities, monuments and the rest);
//! - gameplay light and the meshes of a lit Overworld and Nether area;
//! - 400 ticks of the headless benchmark's `entities` and `village` scenes:
//!   every mob's state, the saved entity properties and the blocks round
//!   the scene.
//!
//! Run them on Boat (each prints a `PROBE name value` line per digest):
//!
//! ```sh
//! scripts/boat-check.sh -- 'cargo test --profile ci --locked --lib perf_probe -- --ignored --nocapture --test-threads 8'
//! ```

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use glam::IVec3;

use crate::world::World;
use crate::world::terrain::{Dimension, Generation, Generator};

/// Digests pinned at the base commit; an empty table only prints.
const PINNED: &[(&str, u64)] = &[];

const SEEDS: [u64; 2] = [0, 12345];
struct Fnv(u64);

impl Fnv {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
    fn bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
        }
    }
    fn u64(&mut self, v: u64) {
        self.bytes(&v.to_le_bytes());
    }
}

/// Prints each digest and checks it against [`PINNED`].
fn report(digests: &[(String, u64)]) {
    let mut failures = Vec::new();
    for (name, value) in digests {
        println!("PROBE {name} {value:#018x}");
        if let Some(&(_, pinned)) = PINNED.iter().find(|(n, _)| n == name)
            && pinned != *value
        {
            failures.push(format!("{name}: {value:#018x}, pinned {pinned:#018x}"));
        }
    }
    assert!(failures.is_empty(), "output changed:\n{}", failures.join("\n"));
}

/// Chunk columns `r` out from block column (`x`, `z`), in every row of `dimension`.
fn area(dimension: Dimension, x: i32, z: i32, r: i32) -> Vec<IVec3> {
    let (cx, cz) = (x.div_euclid(32), z.div_euclid(32));
    let rows = dimension.chunk_rows();
    let mut out = Vec::new();
    for dx in -r..=r {
        for dz in -r..=r {
            for y in rows.clone() {
                out.push(IVec3::new(cx + dx, y, cz + dz));
            }
        }
    }
    out
}

/// The chunks a dimension's digest covers: around spawn and a second area.
fn generation_chunks(dimension: Dimension) -> Vec<IVec3> {
    match dimension {
        Dimension::Overworld => {
            let mut v = area(dimension, 0, 0, 2);
            v.extend(area(dimension, 10_400, -2_575, 1));
            v
        }
        Dimension::Nether => {
            let mut v = area(dimension, 0, 0, 3);
            v.extend(area(dimension, 1_500, -900, 2));
            v
        }
        Dimension::End => {
            let mut v = area(dimension, 0, 0, 2);
            v.extend(area(dimension, 1_200, 300, 1));
            v
        }
    }
}

fn generation_digests(generation: Generation) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    for seed in SEEDS {
        for dimension in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
            let g = Generator::with_generation(seed, dimension, generation);
            let (mut blocks, mut features) = (Fnv::new(), Fnv::new());
            for p in generation_chunks(dimension) {
                g.generate(p).for_each_block(|b| blocks.bytes(&b.0.to_le_bytes()));
                features.bytes(format!("{p:?} {:?}", g.structure_features(p)).as_bytes());
            }
            let name = format!("gen{}.{}.{seed}", generation.number(), dimension.name());
            out.push((format!("{name}.blocks"), blocks.0));
            out.push((format!("{name}.features"), features.0));
        }
    }
    out
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_generation_1() {
    report(&generation_digests(Generation::V1));
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_generation_2() {
    report(&generation_digests(Generation::V2));
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_generation_3() {
    report(&generation_digests(Generation::V3));
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_generation_4() {
    report(&generation_digests(Generation::V4));
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_generation_5() {
    report(&generation_digests(Generation::V5));
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_generation_6() {
    report(&generation_digests(Generation::V6));
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_generation_7() {
    report(&generation_digests(Generation::V7));
}

/// Generation 7 on `golden_v5`'s sets (seeds 12345 and 42): the nearest
/// villages, cities, monuments, fortresses, bastions and the rest, whole.
#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_generation_7_golden_sets() {
    let (got, _) = crate::world::terrain::golden_v5::hashes(Generation::V7);
    let digests: Vec<(String, u64)> = got
        .iter()
        .flat_map(|&(seed, dim, blocks, features)| {
            [
                (format!("gen7.golden.{dim}.{seed}.blocks"), blocks),
                (format!("gen7.golden.{dim}.{seed}.features"), features),
            ]
        })
        .collect();
    report(&digests);
}

/// Gameplay light and the meshes of `r` chunk columns round spawn, lit
/// and meshed as `--bench` does.
fn light_mesh_digests(dimension: Dimension, seed: u64, r: i32) -> Vec<(String, u64)> {
    let g = Generator::for_dimension(seed, dimension);
    let positions = area(dimension, 0, 0, r);
    let mut world = World::new_remote(Arc::new(Generator::for_dimension(seed, dimension)), r + 2);
    for &p in &positions {
        world.receive_chunk(p, Arc::new(g.generate(p)));
    }
    world.update_block_light();
    let (mut light, mut mesh, mut quads) = (Fnv::new(), Fnv::new(), 0u64);
    let mut region = crate::mesh::Region::default();
    for &p in &positions {
        if p.x.abs() == r || p.z.abs() == r {
            continue;
        }
        let base = p * 32;
        for y in 0..32 {
            for z in 0..32 {
                for x in 0..32 {
                    let c = base + IVec3::new(x, y, z);
                    light.bytes(&[world.block_light(c), world.sky_light(c).unwrap_or(255)]);
                }
            }
        }
        let input = world.mesh_input(p);
        let m = crate::mesh::build(&input, &mut region);
        quads += m.quads.len() as u64;
        for q in &m.quads {
            for w in q {
                mesh.bytes(&w.to_le_bytes());
            }
        }
        for pass in m.face_quads {
            for n in pass {
                mesh.bytes(&n.to_le_bytes());
            }
        }
    }
    let name = format!("{}.{seed}", dimension.name());
    vec![(format!("light.{name}"), light.0), (format!("mesh.{name}"), mesh.0), (format!("quads.{name}"), quads)]
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_light_and_meshes() {
    let mut digests = light_mesh_digests(Dimension::Overworld, 12345, 3);
    digests.extend(light_mesh_digests(Dimension::Nether, 12345, 2));
    report(&digests);
}

/// `ticks` ticks of a headless benchmark scene on seed 12345: every mob,
/// the saved entity properties and the blocks round the scene.
fn tick_digests(scene: &str, ticks: u32) -> Vec<(String, u64)> {
    use crate::tick_bench::{Harness, Options};
    let options = Options { scene: scene.into(), seed: 12345, render_distance: 4, ..Options::default() };
    // With several workers, chunks (and the villagers and other mobs they
    // load) install in whatever order the workers finish, which changes
    // the mob list's order and so the random draws; one worker keeps the
    // order fixed.
    crate::workers::ONE_WORKER.with(|one| one.set(true));
    let mut h = Harness::new(&options);
    assert!(h.load(Duration::from_secs(900)), "{scene} did not load");
    // Loading lights within a per-frame budget; start from settled light.
    h.world.update_block_light();
    for _ in 0..ticks {
        h.world.settle_light_for_ticks();
        h.tick();
    }
    let mut mobs = Fnv::new();
    for m in &h.entities.mobs {
        mobs.bytes(format!("{:?} {}", m.kind, m.uid).as_bytes());
        for v in [m.pos.x, m.pos.y, m.pos.z, m.vel.x, m.vel.y, m.vel.z] {
            mobs.u64(v.to_bits());
        }
        for v in [m.yaw, m.body_yaw, m.head_yaw, m.health] {
            mobs.bytes(&v.to_bits().to_le_bytes());
        }
    }
    let mut props = BTreeMap::new();
    h.entities.save_props(&mut props);
    let mut saved = Fnv::new();
    for (k, v) in &props {
        saved.bytes(k.as_bytes());
        saved.bytes(v.as_bytes());
    }
    let mut blocks = Fnv::new();
    let at = h.camera.floor().as_ivec3();
    for y in at.y - 48..at.y + 24 {
        for z in at.z - 48..at.z + 48 {
            for x in at.x - 48..at.x + 48 {
                let p = IVec3::new(x, y, z);
                blocks.bytes(&h.world.get_block(p).map_or(u16::MAX, |b| b.0).to_le_bytes());
                blocks.bytes(&[h.world.block_light(p), h.world.sky_light(p).unwrap_or(255)]);
            }
        }
    }
    vec![
        (format!("ticks.{scene}.mob_count"), h.entities.mobs.len() as u64),
        (format!("ticks.{scene}.mobs"), mobs.0),
        (format!("ticks.{scene}.entity_props"), saved.0),
        (format!("ticks.{scene}.blocks"), blocks.0),
    ]
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_ticks_entities() {
    report(&tick_digests("entities", 400));
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_ticks_village() {
    report(&tick_digests("village", 400));
}

/// Timings for the A/B runs of the same work (one `TIME name value unit`
/// line each); run one at a time on an otherwise idle machine:
///
/// ```sh
/// libtest --ignored --exact --test-threads 1 --nocapture perf_probe::time_nether_generation
/// ```
fn time(name: &str, value: f64, unit: &str) {
    println!("TIME {name} {value:.3} {unit}");
}

/// Generation 7 Nether chunks round spawn, one thread (`--bench`'s set).
#[test]
#[ignore = "timing for A/B runs"]
fn time_nether_generation() {
    let g = Generator::for_dimension(12345, Dimension::Nether);
    let chunks = area(Dimension::Nether, 0, 0, 3);
    let t = std::time::Instant::now();
    for &p in &chunks {
        std::hint::black_box(g.generate(p));
    }
    time("nether_generation", t.elapsed().as_secs_f64() * 1e3 / chunks.len() as f64, "ms/chunk");
}

/// Generation 7 Overworld chunks round spawn and in the soak's slow
/// stretch of seed 12345, one thread.
#[test]
#[ignore = "timing for A/B runs"]
fn time_overworld_generation() {
    for (name, x, z, r) in [("spawn", 0, 0, 2), ("hotspot", 10_400, -2_575, 1)] {
        let g = Generator::new(12345);
        let chunks = area(Dimension::Overworld, x, z, r);
        let t = std::time::Instant::now();
        for &p in &chunks {
            std::hint::black_box(g.generate(p));
        }
        time(
            &format!("overworld_generation_{name}"),
            t.elapsed().as_secs_f64() * 1e3 / chunks.len() as f64,
            "ms/chunk",
        );
    }
}

/// `--bench`'s gameplay light initialization and single-thread meshing of
/// seed 12345's 7 × 7 columns round spawn.
#[test]
#[ignore = "timing for A/B runs"]
fn time_light_and_meshing() {
    let r = 3;
    let g = Generator::new(12345);
    let positions = area(Dimension::Overworld, 0, 0, r);
    let chunks: Vec<_> = positions.iter().map(|&p| (p, Arc::new(g.generate(p)))).collect();
    let mut world = World::new_remote(Arc::new(Generator::new(12345)), 8);
    let t = std::time::Instant::now();
    for (p, c) in &chunks {
        world.receive_chunk(*p, Arc::clone(c));
    }
    world.update_block_light();
    time("light_initialization", t.elapsed().as_secs_f64() * 1e3, "ms");
    let mut region = crate::mesh::Region::default();
    let (mut meshed, mut quads) = (0, 0);
    let t = std::time::Instant::now();
    for (p, c) in &chunks {
        if p.x.abs() == r || p.z.abs() == r || c.uniform().is_some() {
            continue;
        }
        let input = world.mesh_input(*p);
        quads += crate::mesh::build(&input, &mut region).quads.len();
        meshed += 1;
    }
    time("meshing", t.elapsed().as_secs_f64() * 1e3 / f64::from(meshed), "ms/chunk");
    time("mesh_quads", quads as f64, "quads");
}

/// `--bench`'s streaming pipeline on the worker pool: everything within
/// `rd` of a point generated, lit and meshed.
fn time_stream(dimension: Dimension, x: f64, z: f64, rd: i32) {
    let generator = Arc::new(Generator::for_dimension(12345, dimension));
    let y = if dimension == Dimension::Nether { 64.0 } else { f64::from(generator.column(x as i32, z as i32).height) };
    let at = glam::DVec3::new(x, y + 2.0, z);
    let mut world = World::new(generator, Default::default(), rd);
    let t = std::time::Instant::now();
    let mut uploads = 0usize;
    loop {
        world.update(at);
        uploads += world.mesh_uploads.drain(..).count();
        if world.pending_jobs() == 0 && uploads > 0 {
            world.update(at);
            uploads += world.mesh_uploads.drain(..).count();
            if world.pending_jobs() == 0 {
                break;
            }
        }
        std::thread::sleep(Duration::from_micros(200));
    }
    let name = format!("stream_{}_{x}_{z}_rd{rd}", dimension.name());
    time(&name, t.elapsed().as_secs_f64(), &format!("s ({} chunks, {uploads} meshed)", world.loaded_chunks()));
}

#[test]
#[ignore = "timing for A/B runs"]
fn time_stream_overworld_rd8() {
    time_stream(Dimension::Overworld, 0.0, 0.0, 8);
}

#[test]
#[ignore = "timing for A/B runs"]
fn time_stream_overworld_rd12() {
    time_stream(Dimension::Overworld, 0.0, 0.0, 12);
}

#[test]
#[ignore = "timing for A/B runs"]
fn time_stream_hotspot_rd8() {
    time_stream(Dimension::Overworld, 10_400.0, -2_575.0, 8);
}

#[test]
#[ignore = "timing for A/B runs"]
fn time_stream_nether_rd8() {
    time_stream(Dimension::Nether, 0.0, 0.0, 8);
}

/// Natural spawning's structure lookup (`MobWorld::structures_near`, 160
/// blocks round the player, once a tick) along the `streaming` scene's
/// route of seed 12345, 12 blocks a second for 60 seconds, while the
/// shared structure cache is churned the way generation churns it: each
/// tick, the structures round four chunk columns of the area streaming
/// would be generating (up to 256 blocks out). Only the lookups are timed.
#[test]
#[ignore = "timing for A/B runs"]
fn time_structure_lookups() {
    use crate::entity::MobWorld;
    let g = Arc::new(Generator::new(12345));
    let world = World::new_headless(Arc::clone(&g), Default::default(), 2);
    let mut rng = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };
    let (mut total, mut worst, mut over_5ms) = (0.0f64, 0.0f64, 0);
    let ticks = 1200;
    for tick in 0..ticks {
        let t = f64::from(tick) * 0.05;
        let p = IVec3::new((t * 12.0) as i32, 80, ((t * 0.08).sin() * 32.0) as i32);
        for _ in 0..4 {
            let dx = (next() % 513) as i32 - 256;
            let dz = (next() % 513) as i32 - 256;
            std::hint::black_box(g.temples.near(&g, p + IVec3::new(dx, 0, dz), 32));
        }
        let start = std::time::Instant::now();
        std::hint::black_box(world.structures_near(p, 160));
        let ms = start.elapsed().as_secs_f64() * 1e3;
        total += ms;
        worst = worst.max(ms);
        over_5ms += u32::from(ms > 5.0);
    }
    time("structure_lookup_mean", total / f64::from(ticks), "ms/tick");
    time("structure_lookup_max", worst, "ms");
    time("structure_lookup_ticks_over_5ms", f64::from(over_5ms), "ticks");
}
