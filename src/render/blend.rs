//! View-dependent ordering for alpha-blended surfaces. The ordinary opaque
//! path still needs just one instance per visible chunk. Only blended faces
//! get a centre and only those selected for this camera enter the stream.

use super::{ChunkInstance, ChunkMesh, RenderStats, Renderer, TRANSLUCENT, face_runs};
use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Mat4, Vec3};
use std::ops::Range;

// At most 4 MiB of sorted chunk instances per view. Draw complete farther
// chunks in coarse order if the budget fills. Never truncate geometry.
const MAX_FACES: usize = 131_072;
const MAX_TRIANGLES: usize = 16_384;
const MAX_RUNS: usize = 4096;

// Store positions relative to the chunk, in 1/512 block units (including
// pack model overhangs). Only the translucent subrange pays these six bytes.
pub(super) type Centre = [i16; 3];
const SCALE: f32 = 512.0;

fn pack(p: Vec3) -> Centre {
    (p * SCALE).round().to_array().map(|n| n as i16)
}

fn position(c: Centre) -> Vec3 {
    Vec3::from_array(c.map(f32::from)) / SCALE
}

/// CPU information from the same face table as `java_face_vertex`. Built
/// only on pack change and shared by blend sorting and shadow dependencies.
#[derive(Default)]
pub(super) struct PackFaces {
    first: u32,
    faces: Vec<PackFace>,
}

struct PackFace {
    centre: Centre,
    flame: bool,
}

impl PackFaces {
    pub(super) fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    pub(super) fn set(&mut self, first: u32, words: &[u32]) {
        use voxelcraft::resource_pack::models::{GPU_FLAME, UNIT};
        self.first = first;
        self.faces = words
            .as_chunks::<12>()
            .0
            .iter()
            .map(|face| {
                let mut sum = Vec3::ZERO;
                for v in face.as_chunks::<3>().0 {
                    sum += Vec3::new((v[0] as i16) as f32, ((v[0] >> 16) as i16) as f32, (v[1] as i16) as f32);
                }
                PackFace { centre: pack(sum / (4.0 * UNIT)), flame: face[2] & GPU_FLAME != 0 }
            })
            .collect();
    }

    fn face(&self, a: u32, b: u32) -> Option<&PackFace> {
        let id = ((a >> 21) & 511) | (((b >> 16) & 511) << 9);
        self.faces.get(id.checked_sub(self.first)? as usize)
    }

    pub(super) fn is_flame(&self, [a, b, _, _]: [u32; 4]) -> bool {
        // Only detail plane 30 on a non-cross quad names a baked face.
        !self.is_empty()
            && b >> 31 != 0
            && a >> 18 & 7 < 6
            && b >> 26 & 31 == 30
            && self.face(a, b).is_some_and(|f| f.flame)
    }

    /// Decode the same plane, extent and fluid drop as chunk.wgsl, once
    /// per upload. Using the cell instead of the plane fails on thin panes
    /// and sends a long greedy quad to the wrong end of the sort.
    pub(super) fn centre(&self, q: &[u32; 4]) -> Centre {
        let [a, b, _, _] = *q;
        let detail = b >> 31 != 0;
        let mask = if detail { 31 } else { 63 };
        let mut p = Vec3::new((a & mask) as f32, ((a >> 6) & mask) as f32, ((a >> 12) & mask) as f32);
        let face = (a >> 18) & 7;
        let d = (face / 2) as usize;
        let (u, v) = ((d + 1) % 3, (d + 2) % 3);
        if !detail {
            p[u] += (((a >> 21) & 31) + 1) as f32 * 0.5;
            p[v] += (((a >> 26) & 31) + 1) as f32 * 0.5;
            let drop = ((b >> 16) & 31) as f32 / 16.0;
            p.y -= match face {
                2 => drop,
                3 => 0.0,
                _ => drop * 0.5,
            };
        } else if face < 6 {
            let code = (b >> 26) & 31;
            if code == 30 {
                return pack(p + self.face(a, b).map_or(Vec3::splat(0.5), |f| position(f.centre)));
            }
            let mid = |lo: u32, hi: u32| {
                let h = hi & 15;
                ((lo & 15) + if h == 0 { 16 } else { h }) as f32 / 32.0
            };
            p[u] += mid(a >> 21, b >> 16);
            p[v] += mid(a >> 26, b >> 21);
            p[d] += match code {
                17..=24 => f32::from(face & 1 == 0),
                25..=28 => 0.5625,
                29 => match (b >> 8) & 31 {
                    17 => 0.0,
                    18 => 1.0,
                    x => x as f32 / 16.0,
                },
                31 => 1.5 / 16.0,
                x => x as f32 / 16.0,
            };
        }
        pack(p)
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Source {
    Terrain,
    Entity,
    Model,
    Weather,
    Particle,
    Clouds,
}

/// The nearest depth-writing cloud surface separates two independently
/// sorted sets. This also works above the cloud deck looking down.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Zone {
    Beyond,
    Layer,
    Near,
}

fn zone(deck: Option<[f32; 2]>, y: f32) -> Zone {
    let Some([low, high]) = deck else { return Zone::Near };
    if (low > 0.0 && y >= low) || (high < 0.0 && y <= high) || (low <= 0.0 && high >= 0.0 && !(low..=high).contains(&y))
    {
        Zone::Beyond
    } else {
        Zone::Near
    }
}

#[derive(Clone, Copy)]
struct Entry {
    depth: f32,
    zone: Zone,
    source: Source,
    chunk: u32,
    index: u32,
}

impl Entry {
    fn order(&self, other: &Self) -> std::cmp::Ordering {
        self.zone
            .cmp(&other.zone)
            .then_with(|| other.depth.total_cmp(&self.depth))
            .then_with(|| self.source.cmp(&other.source))
            .then_with(|| self.chunk.cmp(&other.chunk))
            .then_with(|| self.index.cmp(&other.index))
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct FaceInstance {
    chunk: ChunkInstance,
    quad: u32,
}

/// The camera-relative triangles in an existing model buffer. Keep the
/// original order as the tie-breaker for coplanar pattern layers.
#[derive(Default)]
pub(super) struct Triangles {
    centres: Vec<Vec3>,
    revision: u64,
    range: Range<u32>,
}

impl Triangles {
    pub(super) fn set<T>(&mut self, start: u32, vertices: &[T], pos: impl Fn(&T) -> [f32; 3]) {
        let range = start..start + vertices.len() as u32;
        let len = (vertices.len() / 3).min(MAX_TRIANGLES);
        let mut changed = self.range != range || self.centres.len() != len;
        self.centres.resize(len, Vec3::ZERO);
        for (centre, t) in self.centres.iter_mut().zip(vertices.as_chunks::<3>().0) {
            let p = (Vec3::from_array(pos(&t[0])) + Vec3::from_array(pos(&t[1])) + Vec3::from_array(pos(&t[2]))) / 3.0;
            changed |= *centre != p;
            *centre = p;
        }
        self.range = range;
        self.revision += u64::from(changed);
    }

    fn append(&self, entries: &mut Vec<Entry>, forward: Vec3, source: Source, deck: Option<[f32; 2]>) {
        entries.extend(self.centres.iter().enumerate().map(|(i, p)| Entry {
            depth: p.dot(forward),
            zone: zone(deck, p.y),
            source,
            chunk: 0,
            index: self.range.start + 3 * i as u32,
        }));
    }

    fn tail(&self, coarse: bool) -> Range<u32> {
        let skip = if coarse { 0 } else { self.centres.len() as u32 * 3 };
        self.range.start + skip..self.range.end
    }
}

struct Run {
    source: Source,
    range: Range<u32>,
}

struct Stream<T> {
    data: Vec<T>,
    buffer: Option<wgpu::Buffer>,
}

impl<T> Default for Stream<T> {
    fn default() -> Self {
        Self { data: Vec::new(), buffer: None }
    }
}

impl<T: Pod> Stream<T> {
    fn upload(&mut self, device: &wgpu::Device, queue: &super::submission::Uploads, usage: wgpu::BufferUsages) {
        if self.data.is_empty() {
            return;
        }
        let bytes = bytemuck::cast_slice(&self.data);
        let size = bytes.len() as u64;
        if self.buffer.as_ref().is_none_or(|b| b.size() < size) {
            self.buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("transparent view order"),
                size: size.next_power_of_two(),
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        queue.write_buffer(self.buffer.as_ref().unwrap(), 0, bytes);
    }
}

/// A span of translucent quads and the palette that belongs to them.
/// Single-page views refer directly to the arena. Mixed-page views gather
/// just these spans into one GPU buffer, keeping the depth order intact.
struct Region {
    revision: u64,
    page: u32,
    faces: Range<u32>,
    palette: Range<u32>,
    dest: u32,
    view: u32,
}

struct Gather {
    buffer: wgpu::Buffer,
    binding: wgpu::BindGroup,
    /// A mesh revision identifies immutable source records. Compare its
    /// destination as well in case an earlier region changed length.
    revisions: Vec<(u64, u32)>,
    idle: u32,
}

#[derive(Default)]
struct Pages {
    regions: Vec<Region>,
    mixed: bool,
    records: u32,
    scratch: Option<Gather>,
}

impl Pages {
    fn clear(&mut self) {
        self.regions.clear();
        self.mixed = false;
        self.records = 0;
    }

    fn push(&mut self, mesh: &ChunkMesh, view: u32) -> Option<u32> {
        let a = mesh.alloc;
        let faces = a.offset + mesh.offsets[TRANSLUCENT * 6]..a.offset + mesh.offsets[(TRANSLUCENT + 1) * 6];
        let palette = mesh.tints / 4..a.offset + mesh.quads;
        let dest = self.records;
        let end = dest + faces.len() as u32 + palette.len() as u32;
        // Bound the mixed-page scratch to 8 MiB and the number of GPU
        // copies to two per region. Never split a mesh at either budget.
        let mixed = self.mixed || self.regions.first().is_some_and(|first| first.page != a.page);
        if mixed && (end > 524_288 || self.regions.len() >= 4096) {
            return None;
        }
        let index = self.regions.len() as u32;
        self.mixed = mixed;
        self.records = end;
        self.regions.push(Region { revision: mesh.revision, page: a.page, faces, palette, dest, view });
        Some(index)
    }

    fn instance(&self, entry: Entry, instances: &[ChunkInstance]) -> FaceInstance {
        let r = &self.regions[entry.chunk as usize];
        let mut chunk = instances[r.view as usize];
        let mut quad = entry.index;
        if self.mixed {
            quad = r.dest + (quad - r.faces.start);
            chunk.tints = (r.dest + r.faces.len() as u32) * 4;
        }
        FaceInstance { chunk, quad }
    }

    fn gather(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        arena: &super::arena::QuadArena,
    ) -> u64 {
        if !self.mixed {
            return 0;
        }
        let bytes = u64::from(self.records) * super::arena::QUAD_BYTES;
        if self.scratch.as_ref().is_none_or(|s| s.buffer.size() < bytes) {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("visible blended quads"),
                size: bytes.next_power_of_two(),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let binding = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("visible blended quads"),
                layout: arena.layout(),
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
            });
            self.scratch = Some(Gather { buffer, binding, revisions: Vec::new(), idle: 0 });
        }
        let scratch = self.scratch.as_mut().unwrap();
        // Re-sorting for a moving eye need not move a single quad. An
        // upload gets a new revision even when it reuses a freed range.
        // A replacement can leave other regions at their old offsets.
        // Reuse those even if the replacement was the first in the list.
        let mut copied = 0;
        scratch.revisions.truncate(self.regions.len());
        let buffer = &scratch.buffer;
        for (i, r) in self.regions.iter().enumerate() {
            let key = (r.revision, r.dest);
            if let Some(previous) = scratch.revisions.get_mut(i) {
                if *previous == key {
                    continue;
                }
                *previous = key;
            } else {
                scratch.revisions.push(key);
            }
            arena.copy_records(encoder, r.page, r.faces.clone(), buffer, r.dest);
            arena.copy_records(encoder, r.page, r.palette.clone(), buffer, r.dest + r.faces.len() as u32);
            copied += (r.faces.len() + r.palette.len()) as u64 * super::arena::QUAD_BYTES;
        }
        copied
    }

    fn retire_unused(&mut self) {
        if let Some(scratch) = &mut self.scratch {
            if self.mixed {
                scratch.idle = 0;
            } else {
                scratch.idle += 1;
                if scratch.idle >= 120 {
                    self.scratch = None;
                }
            }
        }
    }

    fn binding<'a>(&'a self, arena: &'a super::arena::QuadArena) -> &'a wgpu::BindGroup {
        if self.mixed { &self.scratch.as_ref().unwrap().binding } else { arena.bind_group(self.regions[0].page) }
    }
}

#[derive(Default)]
pub(super) struct Order {
    view: Option<(DVec3, Mat4)>,
    revisions: Vec<(u64, u8)>,
    actors: Option<[u64; 4]>,
    deck: Option<[f32; 2]>,
    pub(super) particles: Vec<u32>,
    entries: Vec<Entry>,
    moving: Vec<Entry>,
    pages: Pages,
    terrain: Stream<FaceInstance>,
    indices: Stream<u32>,
    runs: Vec<Run>,
    pub(super) coarse_from: usize,
    coarse_section: Option<glam::IVec3>,
    coarse_triangles: bool,
}

impl Order {
    fn add_chunk(&mut self, mesh: &ChunkMesh, view: u32, faces: u8, origin: Vec3, forward: Vec3) -> bool {
        if mesh.centres.is_empty() {
            return true;
        }
        let offsets = &mesh.offsets[TRANSLUCENT * 6..TRANSLUCENT * 6 + 7];
        let mask = mesh.mask(faces, TRANSLUCENT);
        let mut count = 0;
        face_runs(offsets, mask, |_, len| count += len as usize);
        if count == 0 {
            return true;
        }
        if self.entries.len() + count > MAX_FACES {
            return false;
        }
        let Some(region) = self.pages.push(mesh, view) else { return false };
        face_runs(offsets, mask, |first, len| {
            let start = (first - offsets[0]) as usize;
            let centres = &mesh.centres[start..start + len as usize];
            self.entries.extend(centres.iter().enumerate().map(|(i, centre)| Entry {
                depth: (origin + position(*centre)).dot(forward),
                zone: zone(self.deck, origin.y + f32::from(centre[1]) / SCALE),
                source: Source::Terrain,
                chunk: region,
                index: mesh.alloc.offset + first + i as u32,
            }));
        });
        true
    }

    fn sort_terrain(&mut self, instances: &[ChunkInstance]) {
        self.entries.sort_unstable_by(Entry::order);
        self.terrain.data.clear();
        self.terrain.data.extend(self.entries.iter().map(|&e| self.pages.instance(e, instances)));
    }

    fn merge(&mut self) {
        if self.deck.is_some() {
            self.moving.push(Entry { zone: Zone::Layer, depth: 0.0, source: Source::Clouds, chunk: 0, index: 0 });
        }
        self.moving.sort_unstable_by(Entry::order);
        self.particles.clear();
        self.runs.clear();
        self.indices.data.clear();
        self.coarse_triangles = false;
        let mut next = 0;
        for e in &self.moving {
            // Skip to the next actor in logarithmic time. A single moving
            // drop in an ocean must not rescan or re-upload the water.
            let first = next;
            next += self.entries[next..].partition_point(|t| !t.order(e).is_gt());
            if first < next {
                self.runs.push(Run { source: Source::Terrain, range: first as u32..next as u32 });
            }
            let (start, len) = match e.source {
                Source::Particle => {
                    let start = self.particles.len() as u32;
                    self.particles.push(e.index);
                    (start, 1)
                }
                Source::Clouds => (0, 1),
                _ => {
                    let start = self.indices.data.len() as u32;
                    self.indices.data.extend(e.index..e.index + 3);
                    (start, 3)
                }
            };
            if let Some(run) = self.runs.last_mut()
                && run.source == e.source
            {
                run.range.end += len;
            } else {
                self.runs.push(Run { source: e.source, range: start..start + len });
            }
            if self.runs.len() >= MAX_RUNS {
                // Only the actors lose fine ordering under pathological
                // alternation. Terrain remains fully ordered across pages.
                self.coarse_triangles = true;
                self.runs.clear();
                self.indices.data.clear();
                self.particles.clear();
                next = self.entries.partition_point(|t| t.zone == Zone::Beyond);
                if next > 0 {
                    self.runs.push(Run { source: Source::Terrain, range: 0..next as u32 });
                }
                if self.deck.is_some() {
                    self.runs.push(Run { source: Source::Clouds, range: 0..1 });
                }
                break;
            }
        }
        if next < self.entries.len() {
            self.runs.push(Run { source: Source::Terrain, range: next as u32..self.entries.len() as u32 });
        }
    }
}

impl Renderer {
    /// Each view retains its own sorted terrain. The actor buffer can
    /// be merged again independently when only a pose changes.
    pub(super) fn prepare_blends(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        stats: &mut RenderStats,
        camera: &super::view::Camera,
        deck: Option<[f32; 2]>,
        slot: usize,
    ) {
        if self.blends.len() <= slot {
            self.blends.resize_with(slot + 1, Default::default);
        }
        let order = &mut self.blends[slot];
        let view = (camera.eye, camera.matrix);
        let revisions = || {
            self.visible.iter().filter_map(|v| {
                let mesh = &self.meshes[&v.1];
                (!mesh.centres.is_empty()).then_some((mesh.revision, v.3))
            })
        };
        let forward = camera.forward;
        if order.view == Some(view) && order.deck == deck && order.revisions.iter().copied().eq(revisions()) {
            stats.blend_cache_hits += 1;
            // Opaque sections can enter or leave the visible list
            // without changing the sorted instances. Relocate only the
            // coarse tail, whose draws index that list directly.
            order.coarse_from = order
                .coarse_section
                .and_then(|key| self.visible.iter().position(|v| v.1.chunk == key))
                .unwrap_or(self.visible.len());
        } else {
            order.view = Some(view);
            order.deck = deck;
            order.revisions.clear();
            order.revisions.extend(revisions());
            order.actors = None;
            order.pages.clear();
            order.entries.clear();
            order.coarse_from = 0;
            order.coarse_section = None;
            // The last section must be entirely fine or entirely coarse,
            // even if a device binding boundary falls inside its glass.
            for parts in self.visible.chunk_by(|a, b| a.1.chunk == b.1.chunk) {
                let n = order.entries.len();
                let pages = &order.pages;
                let checkpoint = (pages.regions.len(), pages.mixed, pages.records);
                let fits = parts.iter().enumerate().all(|(i, &(_, key, origin, faces))| {
                    let view = (order.coarse_from + i) as u32;
                    order.add_chunk(&self.meshes[&key], view, faces, origin.into(), forward)
                });
                if !fits {
                    order.coarse_section = Some(parts[0].1.chunk);
                    order.entries.truncate(n);
                    order.pages.regions.truncate(checkpoint.0);
                    order.pages.mixed = checkpoint.1;
                    order.pages.records = checkpoint.2;
                    break;
                }
                order.coarse_from += parts.len();
            }
            order.sort_terrain(&self.instance_scratch);
            stats.blend_copy_bytes += order.pages.gather(&self.device, encoder, &self.arena);
            order.terrain.upload(&self.device, &self.queue, wgpu::BufferUsages::VERTEX);
            stats.blend_bytes += std::mem::size_of_val(&order.terrain.data[..]) as u64;
        }
        order.pages.retire_unused();
        let actors = [
            self.entities.blended.revision,
            self.block_models.blended.revision,
            self.weather.blended.revision,
            self.particles.revision,
        ];
        if order.actors != Some(actors) {
            order.actors = Some(actors);
            order.moving.clear();
            self.entities.blended.append(&mut order.moving, forward, Source::Entity, deck);
            self.block_models.blended.append(&mut order.moving, forward, Source::Model, deck);
            self.weather.blended.append(&mut order.moving, forward, Source::Weather, deck);
            order.moving.extend(self.particles.centres().enumerate().map(|(index, p)| Entry {
                source: Source::Particle,
                index: index as u32,
                chunk: 0,
                depth: p.dot(forward),
                zone: zone(deck, p.y),
            }));
            order.merge();
            order.indices.upload(&self.device, &self.queue, wgpu::BufferUsages::INDEX);
            stats.blend_bytes += std::mem::size_of_val(&order.indices.data[..]) as u64;
        }
    }

    pub(super) fn draw_blends(&self, pass: &mut super::submission::Pass<'_>, stats: &mut RenderStats, order: &Order) {
        use super::submission::Phase;
        let actors = self.entities.blended.tail(order.coarse_triangles);
        let models = self.block_models.blended.tail(order.coarse_triangles);
        if !actors.is_empty() {
            self.entities.bind_blended(pass);
            pass.draw(actors, 0..1);

            stats.coarse_blends += 1;
        }
        if !models.is_empty() {
            self.block_models.bind_blended(pass);
            pass.draw(models, 0..1);

            stats.coarse_blends += 1;
        }
        let weather = self.weather.blended.tail(order.coarse_triangles);
        if !weather.is_empty() {
            pass.phase = Phase::Weather;
            self.weather.bind_blended(pass);
            pass.draw(weather, 0..1);

            stats.coarse_blends += 1;
        }
        let count = self.particles.centres().len() as u32;
        if order.coarse_triangles && count != 0 {
            pass.phase = Phase::Particles;
            self.particles.draw_soft(pass, 0..count);

            stats.coarse_blends += 1;
        }
        if !order.indices.data.is_empty() {
            pass.set_index_buffer(order.indices.buffer.as_ref().unwrap().slice(..), wgpu::IndexFormat::Uint32);
        }
        for run in &order.runs {
            pass.phase = match run.source {
                Source::Clouds => Phase::Clouds,
                Source::Particle => Phase::Particles,
                Source::Weather => Phase::Weather,
                _ => Phase::Translucent,
            };
            match run.source {
                Source::Terrain => {
                    pass.set_pipeline(&self.ordered_pipeline);
                    pass.page(order.pages.binding(&self.arena));
                    pass.set_vertex_buffer(0, order.terrain.buffer.as_ref().unwrap().slice(..));
                    pass.draw(0..6, run.range.clone());
                }
                Source::Clouds => self.clouds.draw(pass),
                Source::Particle => self.particles.draw_soft(pass, run.range.clone()),
                Source::Weather => {
                    self.weather.bind_blended(pass);
                    pass.draw_indexed(run.range.clone(), 0, 0..1);
                }
                Source::Entity => {
                    self.entities.bind_blended(pass);
                    pass.draw_indexed(run.range.clone(), 0, 0..1);
                }
                Source::Model => {
                    self.block_models.bind_blended(pass);
                    pass.draw_indexed(run.range.clone(), 0, 0..1);
                }
            }
        }

        stats.quads += order.terrain.data.len() as u64;
        stats.sorted_faces += order.terrain.data.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::PASSES;

    fn glass(positions: &[f32], page: u32, offset: u32) -> ChunkMesh {
        let n = positions.len() as u32;
        let mut offsets = [0; PASSES * 6 + 1];
        offsets[TRANSLUCENT * 6 + 1..].fill(n);
        ChunkMesh {
            alloc: super::super::arena::Allocation { page, offset, len: n },
            quads: n,
            tints: (offset + n) * 4,
            revision: 1,
            water: Default::default(),
            cutout_layers: Default::default(),
            offsets,
            turned_passes: 0,
            centres: positions.iter().map(|&z| pack(Vec3::Z * z)).collect(),
        }
    }

    #[test]
    fn both_cameras_sort_across_the_seam_and_interleave_dropped_items() {
        for forward in [Vec3::Z, Vec3::NEG_Z] {
            let mut order = Order::default();
            assert!(order.add_chunk(&glass(&[31.25, 29.0], 1, 40), 0, 1, Vec3::ZERO, forward));
            assert!(order.add_chunk(&glass(&[1.0, 4.0], 1, 99), 1, 1, Vec3::Z * 32.0, forward));
            let mut item = Triangles::default();
            item.set(18, &[[0.0, 0.0, 32.0]; 3], |v| *v);
            item.append(&mut order.moving, forward, Source::Model, None);
            let mut actors = Triangles::default();
            actors.set(7, &[[0.0, 0.0, 32.5]; 3], |v| *v);
            actors.append(&mut order.moving, forward, Source::Entity, None);
            order.sort_terrain(&[ChunkInstance::zeroed(); 2]);
            order.merge();
            let mut expected = [100, 99, 7, 18, 40, 41];
            if forward.z < 0.0 {
                expected.reverse();
            }
            let actual: Vec<_> = order
                .runs
                .iter()
                .flat_map(|r| match r.source {
                    Source::Terrain => r.range.clone().map(|i| order.terrain.data[i as usize].quad).collect::<Vec<_>>(),
                    _ => r.range.clone().step_by(3).map(|i| order.indices.data[i as usize]).collect(),
                })
                .collect();
            assert_eq!(actual, expected);
            assert_eq!(order.runs.len(), 4);
            assert_eq!(order.terrain.data.len(), 4);
            assert_eq!(order.indices.data.len(), 6);
            assert_eq!(order.runs[0].range, 0..2);
            assert_eq!(order.runs[3].range, 2..4);
        }
    }

    #[test]
    fn centres_use_the_plane_greedy_span_fluid_height_and_baked_positions() {
        let mut models = PackFaces::default();
        // A 4 by 6 top face at y=9, lowered by two texels.
        let q = [9 << 6 | 2 << 18 | 3 << 21 | 5 << 26, 2 << 16, 0, 0];
        assert_eq!(position(models.centre(&q)), Vec3::new(3.0, 8.875, 2.0));
        // A pane 7/16 into the cell, with both upper bounds encoded as zero.
        let q = [1 | 4 << 18, 1 << 31 | 7 << 26, 0, 0];
        assert_eq!(position(models.centre(&q)), Vec3::new(1.5, 0.5, 7.0 / 16.0));
        let mut words = [0x0800_fc00, 1024, 0].repeat(4);
        words[2] |= voxelcraft::resource_pack::models::GPU_FLAME;
        models.set(42, &words);
        let q = [1 | 42 << 21, 1 << 31 | 30 << 26, 0, 0];
        assert_eq!(position(models.centre(&q)), Vec3::new(0.75, 0.5, 0.25));
        assert!(models.is_flame(q));
        // Fine geometry can have the same plane bits and has no face ID.
        assert!(!models.is_flame([q[0] | 6 << 18, q[1], 0, 0]));
        models.set(42, &[]);
        assert!(!models.is_flame(q));
        assert_eq!(position(models.centre(&q)), Vec3::new(1.5, 0.5, 0.5));
    }

    #[test]
    fn culling_and_budgets_never_submit_part_of_a_chunk_twice() {
        let mut mesh = glass(&[3.0, 2.0, 1.0], 1, 0);
        let mut order = Order::default();
        assert!(order.add_chunk(&mesh, 0, 0, Vec3::ZERO, Vec3::Z));
        assert!(order.entries.is_empty());
        mesh.turned_passes = 1 << TRANSLUCENT;
        assert!(order.add_chunk(&mesh, 0, 0, Vec3::ZERO, Vec3::Z));
        assert_eq!(order.entries.len(), 3);
        order.entries.resize(MAX_FACES - 1, order.entries[0]);
        assert!(!order.add_chunk(&mesh, 0, 1, Vec3::ZERO, Vec3::Z));
        assert_eq!(order.entries.len(), MAX_FACES - 1);
        order.entries.truncate(3);
        order.sort_terrain(&[ChunkInstance::zeroed()]);
        order.moving.resize(MAX_RUNS + 1, order.entries[0]);
        for (i, e) in order.moving.iter_mut().enumerate() {
            e.depth = i as f32;
            e.source = if i % 2 == 0 { Source::Entity } else { Source::Model };
        }
        order.coarse_from = 1;
        order.merge();
        assert_eq!(order.coarse_from, 1);
        assert!(order.coarse_triangles && order.indices.data.is_empty());
        assert_eq!(order.runs.len(), 1);
        assert_eq!(order.runs[0].range, 0..3);
    }

    #[test]
    fn packed_pages_keep_palette_offsets_and_one_draw_across_thousands_of_page_changes() {
        let mut order = Order::default();
        let n = MAX_RUNS;
        let mut a = glass(&vec![1.0; n], 3, 92);
        let mut b = glass(&vec![2.0; n], 4, 113);
        a.quads += 3;
        b.quads += 2;
        assert!(order.add_chunk(&a, 0, 1, Vec3::ZERO, Vec3::Z));
        assert!(order.add_chunk(&b, 1, 1, Vec3::ZERO, Vec3::Z));
        for (i, entry) in order.entries.iter_mut().enumerate() {
            entry.depth = (2 * (i % n) + i / n) as f32;
        }
        order.sort_terrain(&[ChunkInstance::zeroed(); 2]);
        order.merge();
        assert!(order.pages.mixed);
        assert_eq!(order.runs.len(), 1);
        assert_eq!(order.runs[0].range, 0..(2 * n) as u32);
        for (i, pair) in order.terrain.data.as_chunks::<2>().0.iter().enumerate() {
            let idx = (n - 1 - i) as u32;
            assert_eq!((pair[0].quad, pair[1].quad), (n as u32 + 3 + idx, idx));
            assert_eq!(pair[0].chunk.tints, (2 * n as u32 + 3) * 4);
            assert_eq!(pair[1].chunk.tints, n as u32 * 4);
        }
    }

    #[test]
    fn clouds_split_the_view_and_soft_particles_sort_with_precipitation_and_glass() {
        for sign in [-1.0, 1.0] {
            let deck = Some(if sign > 0.0 { [24.0, 28.0] } else { [-28.0, -24.0] });
            assert_eq!(zone(deck, sign * 50.0), Zone::Beyond);
            assert_eq!(zone(deck, sign * 12.0), Zone::Near);
            let mut order = Order { deck, ..Order::default() };
            let mut terrain = glass(&[9.0, 30.0], 0, 0);
            terrain.centres[1] = pack(Vec3::new(0.0, sign * 32.0, 30.0));
            assert!(order.add_chunk(&terrain, 0, 1, Vec3::ZERO, Vec3::Z));
            for (source, index, depth) in
                [(Source::Particle, 0, 4.0), (Source::Weather, 6, 8.0), (Source::Particle, 1, 16.0)]
            {
                order.moving.push(Entry { zone: Zone::Near, depth, source, chunk: 0, index });
            }
            order.sort_terrain(&[ChunkInstance::zeroed()]);
            order.merge();
            use Source::*;
            assert_eq!(
                order.runs.iter().map(|r| r.source).collect::<Vec<_>>(),
                [Terrain, Clouds, Particle, Terrain, Weather, Particle]
            );
            assert_eq!(order.indices.data, [6, 7, 8]);
            assert_eq!(order.particles, [1, 0]);
        }
    }

    #[test]
    fn ordered_vertex_layout_and_actor_revision() {
        assert_eq!(std::mem::size_of::<FaceInstance>(), 32);
        assert_eq!(std::mem::offset_of!(FaceInstance, quad), 28);
        assert_eq!(std::mem::offset_of!(ChunkInstance, offset), 0);
        assert_eq!(std::mem::offset_of!(ChunkInstance, origin), 12);
        assert_eq!(std::mem::offset_of!(ChunkInstance, tints), 24);
        let mut models = Triangles::default();
        models.set(3, &[[1.0; 3]; 3], |v| *v);
        let revision = models.revision;
        models.set(3, &[[1.0; 3]; 3], |v| *v);
        assert_eq!(models.revision, revision);
        models.set(3, &[[2.0; 3]; 3], |v| *v);
        assert_eq!(models.revision, revision + 1);
        models.set(6, &[[2.0; 3]; 3], |v| *v);
        assert_eq!(models.revision, revision + 2);
    }
}
