//! Headless benchmark: generates and meshes a full render-distance area,
//! single-threaded and then across all cores.

use std::sync::Arc;
use std::time::Instant;

use glam::{DVec3, IVec3};

use crate::mesh::{self, Region};
use crate::world::World;
use crate::world::chunk::{CHUNK_VOLUME, ChunkData};
use crate::world::terrain::Generator;

pub fn run(seed: u64, rd: i32) {
    let generator = Generator::new(seed);

    // Single-threaded throughput on a fixed column set.
    let r = 3;
    let (lo, hi) = (generator.dimension.min_y() >> 5, generator.dimension.max_y() >> 5);
    let positions: Vec<IVec3> =
        (-r..=r).flat_map(|x| (-r..=r).flat_map(move |z| (lo..hi).map(move |y| IVec3::new(x, y, z)))).collect();
    let t = Instant::now();
    let chunks: rustc_hash::FxHashMap<IVec3, Arc<ChunkData>> =
        positions.iter().map(|&p| (p, Arc::new(generator.generate(p)))).collect();
    let gen_time = t.elapsed();
    let dense = chunks.values().filter(|c| c.uniform().is_none()).count();
    println!(
        "generate (1 thread): {} chunks in {:.1} ms -> {:.3} ms/chunk ({} dense, {} uniform)",
        chunks.len(),
        gen_time.as_secs_f64() * 1e3,
        gen_time.as_secs_f64() * 1e3 / chunks.len() as f64,
        dense,
        chunks.len() - dense
    );

    generations(seed, r);
    ice_caves(seed, r);
    structure_generations(seed, r);
    flat_worlds(seed, r);

    // The Nether: caverns, biome surfaces and features, fortresses and bastions.
    let nether = Generator::for_dimension(seed, crate::world::terrain::Dimension::Nether);
    let t = Instant::now();
    let mut nether_chunks = 0;
    for &p in positions.iter().filter(|p| (0..4).contains(&p.y)) {
        std::hint::black_box(nether.generate(p));
        nether_chunks += 1;
    }
    println!(
        "generate nether (1 thread): {nether_chunks} chunks -> {:.3} ms/chunk",
        t.elapsed().as_secs_f64() * 1e3 / nether_chunks as f64
    );

    println!(
        "block storage: {:.2} MiB ({:.0} bytes/dense chunk)",
        chunks.values().map(|c| c.heap_bytes()).sum::<usize>() as f64 / (1024.0 * 1024.0),
        chunks.values().map(|c| c.heap_bytes()).sum::<usize>() as f64 / dense.max(1) as f64
    );
    // Repeated edits to existing states, including the copy-on-write snapshot.
    let t = Instant::now();
    let mut edited = 0;
    for c in chunks.values().filter(|c| c.uniform().is_none()) {
        let mut c = Arc::clone(c);
        for i in 0..1024 {
            let data = Arc::make_mut(&mut c);
            data.set(i & 31, (i >> 5) & 31, 0, crate::world::block::Block::STONE);
            edited += 1;
        }
        std::hint::black_box(c);
    }
    println!(
        "edit (with COW): {edited} writes in {:.2} ms ({:.1} ns/write)",
        t.elapsed().as_secs_f64() * 1e3,
        t.elapsed().as_secs_f64() * 1e9 / edited as f64
    );

    // Use the gameplay authority for benchmark mesh input as production does.
    let mut lit_world = World::new_remote(Arc::new(Generator::new(seed)), rd);
    let t = Instant::now();
    for (&p, c) in &chunks {
        lit_world.receive_chunk(p, c.clone());
    }
    lit_world.update_block_light();
    // v1.2 Track 9: the columns' biome colours, as streaming installs them.
    lit_world.fill_tints();
    println!("gameplay light initialization: {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let mut region = Region::default();
    let (mut meshed, mut quads, mut records) = (0, 0u64, 0u64);
    let t = Instant::now();
    for (&p, c) in &chunks {
        if p.x.abs() == r || p.z.abs() == r || c.uniform().is_some() {
            continue;
        }
        let input = lit_world.mesh_input(p);
        let m = mesh::build(&input, &mut region);
        quads += m.quads.len() as u64;
        // Quads, then the biome colour palette, four entries a record.
        records += (m.quads.len() + m.tints.len().div_ceil(4)) as u64;
        meshed += 1;
    }
    let mesh_time = t.elapsed();
    println!(
        "snapshot+mesh (1 thread): {} dense chunks in {:.1} ms -> {:.3} ms/chunk, {} quads ({:.0} bytes/chunk GPU)",
        meshed,
        mesh_time.as_secs_f64() * 1e3,
        mesh_time.as_secs_f64() * 1e3 / meshed.max(1) as f64,
        quads,
        (records as usize * std::mem::size_of::<[u32; 4]>()) as f64 / meshed.max(1) as f64
    );

    // Full streaming pipeline on the worker pool.
    let mut world = World::new(Arc::new(generator), Default::default(), rd);
    let t = Instant::now();
    let mut uploads = 0usize;
    loop {
        world.update(DVec3::new(0.0, 80.0, 0.0));
        uploads += world.drain_mesh_updates().filter(|(_, m)| m.is_some()).count();
        if world.pending_jobs() == 0 && uploads > 0 {
            // One more tick to make sure nothing new was scheduled.
            world.update(DVec3::new(0.0, 80.0, 0.0));
            uploads += world.drain_mesh_updates().filter(|(_, m)| m.is_some()).count();
            if world.pending_jobs() == 0 {
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_micros(200));
    }
    println!(
        "stream rd={rd} on {} workers: {} chunks loaded, {} meshed in {:.2} s",
        world.worker_threads(),
        world.loaded_chunks(),
        uploads,
        t.elapsed().as_secs_f64()
    );
    storage_profiles(chunks.values().map(Arc::as_ref).filter(|c| c.uniform().is_none()));
}

/// Overworld generation speed of each world generation (generation 1:
/// worlds from before v0.13; 2: density terrain; 3: v0.14 template
/// structures), on fresh generators,
/// around the origin, in the nearest jagged peaks and around the nearest
/// village (generation 3 builds it from templates).
fn generations(seed: u64, r: i32) {
    use crate::world::terrain::{Biome, Dimension, Generation};
    let latest = Generator::new(seed);
    let peaks = latest.nearest_biome(glam::IVec2::ZERO, Biome::JaggedPeaks, 20_000);
    let peaks = peaks.map(|p| glam::IVec2::new(p.x >> 5, p.z >> 5));
    let village = latest.villages.nearest(&latest, IVec3::ZERO).map(|p| glam::IVec2::new(p.x >> 5, p.z >> 5));
    let desert = latest.nearest_biome(glam::IVec2::ZERO, Biome::Desert, 20_000);
    let swamp = latest.nearest_biome(glam::IVec2::ZERO, Biome::Swamp, 20_000);
    let ruins = latest.trail_ruins.nearest(&latest, glam::IVec2::ZERO, 6400);
    let portal = latest.ruined_portals.nearest(&latest, IVec3::ZERO, 2);
    let chunk = |p: IVec3| glam::IVec2::new(p.x.div_euclid(32), p.z.div_euclid(32));
    for (place, centre) in [
        ("origin", Some(glam::IVec2::ZERO)),
        ("mountains", peaks),
        ("village", village),
        ("desert", desert.map(chunk)),
        ("swamp", swamp.map(chunk)),
        ("trail ruins", ruins.map(chunk)),
        ("ruined portal", portal.map(chunk)),
    ] {
        let Some(centre) = centre else { continue };
        for generation in [Generation::V1, Generation::V2, Generation::V3] {
            let generator = Generator::with_generation(seed, Dimension::Overworld, generation);
            let rows = generator.dimension.chunk_rows();
            let t = Instant::now();
            let mut n = 0;
            for x in -r..=r {
                for z in -r..=r {
                    for y in rows.clone() {
                        std::hint::black_box(generator.generate(IVec3::new(centre.x + x, y, centre.y + z)));
                        n += 1;
                    }
                }
            }
            let secs = t.elapsed().as_secs_f64();
            println!(
                "generate {place} generation {} (1 thread): {n} chunks -> {:.3} ms/chunk, {:.0} chunks/s",
                generation.number(),
                secs * 1e3 / n as f64,
                n as f64 / secs
            );
        }
    }
}

/// v1.9 Track 5: generation 10 and generation 11 over the same chunks round
/// the nearest ice cave (bands, ice-cave ores and features in 11), the
/// whole column of each, on fresh generators.
fn ice_caves(seed: u64, r: i32) {
    use crate::world::terrain::{Biome, Dimension, Generation};
    let latest = Generator::with_generation(seed, Dimension::Overworld, Generation::V11);
    let Some(at) = latest.nearest_biome(glam::IVec2::ZERO, Biome::IceCaves, 20_000) else {
        println!("generate ice caves: none within 20,000 blocks");
        return;
    };
    let centre = glam::IVec2::new(at.x.div_euclid(32), at.z.div_euclid(32));
    for generation in [Generation::V10, Generation::V11] {
        let generator = Generator::with_generation(seed, Dimension::Overworld, generation);
        let rows = generator.dimension.chunk_rows();
        let t = Instant::now();
        let mut n = 0;
        for x in -r..=r {
            for z in -r..=r {
                for y in rows.clone() {
                    std::hint::black_box(generator.generate(IVec3::new(centre.x + x, y, centre.y + z)));
                    n += 1;
                }
            }
        }
        let secs = t.elapsed().as_secs_f64();
        println!(
            "generate ice caves generation {} (1 thread): {n} chunks -> {:.3} ms/chunk, {:.0} chunks/s",
            generation.number(),
            secs * 1e3 / n as f64,
            n as f64 / secs
        );
    }
}

/// v1.14 Track 14: whole columns round the origin in a Default world and in
/// each Superflat preset, on fresh generators.
fn flat_worlds(seed: u64, r: i32) {
    use crate::world::terrain::{Dimension, Generation};
    use crate::world::world_type::{WorldKind, WorldOptions, flat};
    let presets = flat::presets().iter().map(|p| (p.id, WorldKind::Flat(p.settings.clone())));
    for (name, kind) in std::iter::once(("default", WorldKind::Default)).chain(presets) {
        let options = Arc::new(WorldOptions::new(kind));
        let generator = Generator::with_options(seed, Dimension::Overworld, Generation::LATEST, options);
        let t = Instant::now();
        let mut n = 0;
        for x in -r..=r {
            for z in -r..=r {
                for y in generator.dimension.chunk_rows() {
                    std::hint::black_box(generator.generate(IVec3::new(x, y, z)));
                    n += 1;
                }
            }
        }
        let ms = t.elapsed().as_secs_f64() * 1e3;
        println!("generate world type {name} (1 thread): {n} chunks -> {:.4} ms/chunk", ms / n as f64);
    }
}

/// Compare representation costs using identical generated block contents. These
/// probes are outside the generation/meshing/streaming throughput measurements.
fn storage_profiles<'a>(chunks: impl Iterator<Item = &'a ChunkData>) {
    use crate::world::block::{Block, STATE_CAPACITY};
    let dense: Vec<_> = chunks
        .map(|chunk| {
            let mut blocks = ChunkData::new_dense(Block::AIR);
            let mut i = 0;
            chunk.for_each_block(|block| {
                blocks[i] = block;
                i += 1;
            });
            blocks
        })
        .collect();
    if dense.is_empty() {
        return;
    }
    for representation in ["bytes", "palette", "direct u16"] {
        let t = Instant::now();
        let stored: Vec<_> = dense
            .iter()
            .map(|blocks| {
                let data = match representation {
                    "bytes" => ChunkData::from_dense(blocks.clone()),
                    "palette" => {
                        let mut lookup = [u16::MAX; STATE_CAPACITY];
                        let mut palette = Box::new([Block::AIR; 256]);
                        let mut indices: Box<[u8; CHUNK_VOLUME]> =
                            vec![0; CHUNK_VOLUME].into_boxed_slice().try_into().unwrap();
                        let mut len = 0;
                        for (&block, idx) in blocks.iter().zip(indices.iter_mut()) {
                            let entry = &mut lookup[block.0 as usize];
                            if *entry == u16::MAX {
                                if len == 256 {
                                    return Arc::new(ChunkData::Dense(blocks.clone()));
                                }
                                *entry = len;
                                palette[len as usize] = block;
                                len += 1;
                            }
                            *idx = *entry as u8;
                        }
                        ChunkData::Paletted { indices, palette, len }
                    }
                    _ => ChunkData::Dense(blocks.clone()),
                };
                Arc::new(data)
            })
            .collect();
        let pack = t.elapsed();
        let t = Instant::now();
        let mut scratch = ChunkData::new_dense(Block::AIR);
        for _ in 0..4 {
            for chunk in &stored {
                for row in 0..1024 {
                    chunk.copy_row(row * 32, &mut scratch[row * 32..row * 32 + 32]);
                }
                std::hint::black_box(&scratch);
            }
        }
        let copy = t.elapsed();
        let t = Instant::now();
        for chunk in &stored {
            let mut edited = chunk.clone();
            for i in 0..1024 {
                Arc::make_mut(&mut edited).set(i & 31, i >> 5, 0, Block::STONE);
            }
            std::hint::black_box(edited);
        }
        let edit = t.elapsed();
        println!(
            "storage {representation}: {:.0} B/chunk, pack {:.1} us/chunk, copy {:.1} us/chunk, COW+1024 edits {:.1} us/chunk",
            stored.iter().map(|c| c.heap_bytes()).sum::<usize>() as f64 / stored.len() as f64,
            pack.as_secs_f64() * 1e6 / stored.len() as f64,
            copy.as_secs_f64() * 1e6 / (stored.len() * 4) as f64,
            edit.as_secs_f64() * 1e6 / stored.len() as f64
        );
    }
}

/// Like-for-like generation timing at the template structures changed by
/// v0.14 (outposts and bastions, generation 2 against 3) and v0.15 Track G
/// (villages, trial chambers and ancient cities, generation 3 against 4).
/// Each run uses a fresh generator, so structure layout is included.
fn structure_generations(seed: u64, r: i32) {
    use crate::world::{
        temples::Kind,
        terrain::{Dimension, Generation},
    };
    let g = Generator::new(seed);
    let outpost = g.temples.nearest(&g, Kind::Outpost, glam::IVec2::ZERO, 20_000);
    let bastion = crate::world::bastion::Bastions::new(seed).nearest(glam::IVec2::ZERO);
    // v0.15 Track G: generation 4's template catalogues against generation 3.
    let village = g.villages.nearest(&g, IVec3::ZERO);
    let chamber = g.trial_chambers.nearest(&g, glam::IVec2::ZERO, 20_000);
    let city = g.ancient_cities.nearest(&g, glam::IVec2::ZERO, 20_000);
    let catalogue = [Generation::V3, Generation::V4];
    for (name, dimension, at, generations) in [
        ("outpost", Dimension::Overworld, outpost, &[Generation::V2, Generation::V3][..]),
        ("bastion", Dimension::Nether, bastion, &[Generation::V2, Generation::V3][..]),
        ("village", Dimension::Overworld, village, &catalogue[..]),
        ("trial chamber", Dimension::Overworld, chamber, &catalogue[..]),
        ("ancient city", Dimension::Overworld, city, &catalogue[..]),
    ] {
        let Some(at) = at else { continue };
        println!("structure benchmark {name} seed {seed} at {at}");
        let centre = crate::world::chunk::chunk_of(at);
        for &generation in generations {
            let g = Generator::with_generation(seed, dimension, generation);
            let t = Instant::now();
            let mut n = 0;
            for x in -r..=r {
                for z in -r..=r {
                    for y in dimension.chunk_rows() {
                        std::hint::black_box(g.generate(IVec3::new(centre.x + x, y, centre.z + z)));
                        n += 1;
                    }
                }
            }
            println!(
                "generate {name} generation {} (1 thread): {n} chunks -> {:.3} ms/chunk",
                generation.number(),
                t.elapsed().as_secs_f64() * 1e3 / n as f64
            );
        }
    }
}

#[cfg(test)]
mod tests {
    /// The structure part of `--bench` alone (seed 12345, the benchmark's
    /// default, and radius 3): `cargo test --release --bin voxelcraft
    /// structure_benchmark -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn structure_benchmark() {
        super::structure_generations(12345, 3);
    }
}
