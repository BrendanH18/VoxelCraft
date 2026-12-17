//! Background thread pool for terrain generation and meshing.
//!
//! The main thread keeps the job queues short and submits the most urgent
//! (nearest) chunks first, so workers need no priority queue of their own.
//! Meshes and biome colours go ahead of generation: they finish chunks that
//! are nearly ready to draw.

use std::sync::Arc;
use std::thread;

use crossbeam_channel::{Receiver, Sender, select_biased, unbounded};
use glam::{IVec2, IVec3};

use crate::mesh::{self, MeshData, MeshInput, Region};
use crate::world::GeneratedChunk;
use crate::world::chunk::{CHUNK_SIZE, ChunkData};
use crate::world::column_light::{ColumnLight, Scratch};
use crate::world::region::{ChunkRecord, RegionReader};
use crate::world::terrain::Generator;

/// A generation distinct from the chunk's edit version. A coordinate can
/// unload and reload while a worker still holds the old snapshot.
#[derive(Clone, Copy)]
pub struct MeshJob {
    pub id: u64,
    pub submitted: std::time::Instant,
}

pub enum Job {
    /// Chunks of one column, sent back together. A column's chunks share its
    /// terrain, decorations and structures, and nothing is drawn before the
    /// whole column is there, so one worker makes them all and lights them.
    /// v1.0 Track 3b: with a reader, each chunk's region record is read
    /// first and what it doesn't hold is generated (Java's
    /// `ChunkMap.scheduleChunkLoad`).
    Generate(Vec<IVec3>, Option<RegionReader>),
    /// Biome colour ids of a chunk column (see `Generator::tint_biomes`).
    Foliage(IVec2),
    Mesh {
        pos: IVec3,
        version: u32,
        job: MeshJob,
        input: Box<MeshInput>,
    },
}

/// A chunk of a [`Job::Generate`].
pub struct LoadedChunk {
    pub pos: IVec3,
    /// What was generated; `None` when `record` holds the blocks.
    pub blocks: Option<Box<GeneratedChunk>>,
    /// Its region record, when it has one.
    pub record: Option<Box<ChunkRecord>>,
}

impl LoadedChunk {
    fn new(generator: &Generator, reader: Option<&RegionReader>, pos: IVec3) -> Self {
        let record = reader.and_then(|r| r.read(pos)).map(Box::new);
        let stored = record.as_ref().is_some_and(|r| r.blocks.is_some());
        let blocks = (!stored).then(|| Box::new(GeneratedChunk::new(generator, pos, generator.generate(pos))));
        Self { pos, blocks, record }
    }

    fn data(&self) -> Option<Arc<ChunkData>> {
        match &self.blocks {
            Some(chunk) => Some(Arc::clone(&chunk.data)),
            None => self.record.as_ref()?.blocks.clone(),
        }
    }
}

pub enum JobResult {
    /// A job's chunks and, when they are a whole column, their light.
    Column(Vec<LoadedChunk>, Option<Box<ColumnLight>>),
    /// Colours, snow lines and original terrain heights for biome queries.
    Foliage {
        pos: IVec2,
        tints: Box<[u8; CHUNK_SIZE * CHUNK_SIZE]>,
        snow: Box<[i16; CHUNK_SIZE * CHUNK_SIZE]>,
        biome_heights: Option<Box<[i16; CHUNK_SIZE * CHUNK_SIZE]>>,
    },
    Meshed {
        pos: IVec3,
        version: u32,
        job: MeshJob,
        waited: std::time::Duration,
        mesh: MeshData,
    },
}

pub struct Workers {
    /// Meshes and biome colours, taken before `jobs`.
    urgent: Sender<Job>,
    jobs: Sender<Job>,
    results: Receiver<JobResult>,
    pub threads: usize,
}

#[cfg(test)]
thread_local! {
    /// Set by a test that needs finished work in a reproducible order (the
    /// output digest probe's tick scenes, `perf_probe`): worlds it then
    /// starts on this thread get one worker, whose results arrive in the
    /// order their jobs were submitted, so chunks install, and the mobs
    /// they hold load, in the same order every run.
    pub(crate) static ONE_WORKER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The light of `chunks`, if they are a whole column.
fn column_light(generator: &Generator, chunks: &[LoadedChunk], scratch: &mut Scratch) -> Option<Box<ColumnLight>> {
    let dimension = generator.dimension;
    let mut data = Vec::with_capacity(chunks.len());
    for cy in dimension.chunk_rows() {
        data.push(chunks.iter().find(|c| c.pos.y == cy)?.data()?);
    }
    Some(Box::new(ColumnLight::new(data, dimension.min_y(), dimension.has_skylight(), scratch)))
}

impl Workers {
    /// Start terrain/mesh workers, leaving one available core for the main thread when possible.
    /// Each worker allocates meshing scratch space only when it receives a mesh job.
    pub fn new(generator: Arc<Generator>) -> Self {
        let (urgent_tx, urgent_rx) = unbounded::<Job>();
        let (job_tx, job_rx) = unbounded::<Job>();
        let (res_tx, res_rx) = unbounded::<JobResult>();
        // Leave one core for the render/main thread.
        let threads = thread::available_parallelism().map(|n| n.get()).unwrap_or(4).saturating_sub(1).max(1);
        #[cfg(test)]
        let threads = if ONE_WORKER.with(std::cell::Cell::get) { 1 } else { threads };
        for i in 0..threads {
            let urgent_rx = urgent_rx.clone();
            let job_rx = job_rx.clone();
            let res_tx = res_tx.clone();
            let generator = generator.clone();
            thread::Builder::new()
                .name(format!("worker-{i}"))
                .spawn(move || {
                    let mut region = None;
                    let mut light_scratch = Scratch::default();
                    loop {
                        let job = select_biased! {
                            recv(urgent_rx) -> job => job,
                            recv(job_rx) -> job => job,
                        };
                        let Ok(job) = job else { break };
                        let result = match job {
                            Job::Generate(chunks, reader) => {
                                let chunks: Vec<_> = chunks
                                    .into_iter()
                                    .map(|pos| LoadedChunk::new(&generator, reader.as_ref(), pos))
                                    .collect();
                                let light = column_light(&generator, &chunks, &mut light_scratch);
                                JobResult::Column(chunks, light)
                            }
                            Job::Foliage(col) => JobResult::Foliage {
                                pos: col,
                                tints: generator.tint_biomes(col.x, col.y),
                                snow: generator.snow_lines(col.x, col.y),
                                biome_heights: generator.biome_heights(col),
                            },
                            Job::Mesh { pos, version, job, mut input } => {
                                let waited = job.submitted.elapsed();
                                // The light snapshot is read here, off the main thread.
                                input.resolve_light();
                                JobResult::Meshed {
                                    pos,
                                    version,
                                    job,
                                    waited,
                                    mesh: mesh::build(&input, region.get_or_insert_with(Region::default)),
                                }
                            }
                        };
                        if res_tx.send(result).is_err() {
                            break;
                        }
                    }
                })
                .expect("spawn worker thread");
        }
        Self { urgent: urgent_tx, jobs: job_tx, results: res_rx, threads }
    }

    pub fn submit(&self, job: Job) {
        let queue = if matches!(job, Job::Generate(..)) { &self.jobs } else { &self.urgent };
        let _ = queue.send(job);
    }

    pub fn try_recv(&self) -> Option<JobResult> {
        self.results.try_recv().ok()
    }
}
