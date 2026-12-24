//! View-dependent ordering for alpha-blended surfaces. The ordinary opaque
//! path still needs just one instance per visible chunk. Only blended faces
//! get a centre and only those selected for this camera enter the stream.

use super::{ChunkInstance, ChunkMesh, RenderStats, Renderer, TRANSLUCENT, face_runs};
use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Mat4, Vec3};
use rustc_hash::FxHashMap;
use std::ops::Range;

// At most 4 MiB of sorted chunk instances per view. Draw complete farther
// chunks in coarse order if the budget fills. Never truncate geometry.
const MAX_FACES: usize = 1 << SLOT_BITS;
const SLOT_BITS: u32 = 17;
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

/// The zone of every height from `low` to `high`, if they share one.
fn flat_zone(deck: Option<[f32; 2]>, low: f32, high: f32) -> Option<Zone> {
    // From inside the clouds there is a zone on either side of them.
    if deck.is_some_and(|[bottom, top]| bottom <= 0.0 && top >= 0.0) {
        return None;
    }
    let zone = |y| zone(deck, y);
    (zone(low) == zone(high)).then(|| zone(low))
}

/// What a run of the draw order draws, in the order that breaks ties.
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
    Beyond = 0,
    Layer = 1,
    Near = 2,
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

/// The place of a depth in the draw order as a 34-bit number: the zones in
/// turn, then the farthest first, by `f32::total_cmp`.
fn rank(zone: Zone, depth: f32) -> u64 {
    let bits = depth.to_bits();
    // Larger bits are nearer already if the depth is negative.
    let flip = !((bits as i32 >> 31) as u32) >> 1;
    (zone as u64) << 32 | u64::from(bits ^ flip)
}

/// The rank of a sorted terrain key.
fn key_rank(key: u64) -> u64 {
    key >> SLOT_BITS
}

/// Sorts terrain keys (see [`Order::keys`]) by a radix of 11, 11 and 12
/// bits of their rank. A comparison sort here took half of the time
/// the CPU needed for a frame with the sea in view.
fn sort_keys(keys: &mut Vec<u64>, spare: &mut Vec<u64>) {
    // Every key is different, so both sorts give the same order.
    if keys.len() < 1024 {
        keys.sort_unstable();
        return;
    }
    const DIGITS: [(u32, u64); 3] = [(SLOT_BITS, 0x7ff), (SLOT_BITS + 11, 0x7ff), (SLOT_BITS + 22, 0xfff)];
    let digit = |key: u64, i: usize| (key >> DIGITS[i].0 & DIGITS[i].1) as usize;
    let mut counts = [[0u32; 4096]; 3];
    for &key in &*keys {
        for (i, counts) in counts.iter_mut().enumerate() {
            counts[digit(key, i)] += 1;
        }
    }
    spare.clear();
    spare.resize(keys.len(), 0);
    for (i, counts) in counts.iter_mut().enumerate() {
        if counts[digit(keys[0], i)] as usize == keys.len() {
            continue;
        }
        let mut next = 0;
        for n in counts.iter_mut() {
            next += std::mem::replace(n, next);
        }
        for &key in &*keys {
            let at = &mut counts[digit(key, i)];
            spare[*at as usize] = key;
            *at += 1;
        }
        std::mem::swap(keys, spare);
    }
}

/// A selected terrain face: its region and its quad record.
#[derive(Clone, Copy)]
struct Face {
    region: u32,
    quad: u32,
}

/// A moving surface to place between the terrain faces.
#[derive(Clone, Copy)]
struct Entry {
    depth: f32,
    zone: Zone,
    source: Source,
    index: u32,
}

impl Entry {
    fn order(&self, other: &Self) -> std::cmp::Ordering {
        self.zone
            .cmp(&other.zone)
            .then_with(|| other.depth.total_cmp(&self.depth))
            .then_with(|| self.source.cmp(&other.source))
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
    /// The records are not at `dest` yet.
    fresh: bool,
    view: u32,
}

impl Region {
    fn records(&self) -> u32 {
        (self.faces.len() + self.palette.len()) as u32
    }
}

struct Gather {
    buffer: wgpu::Buffer,
    binding: wgpu::BindGroup,
    places: Places,
    idle: u32,
}

/// Where the gathered spans are in the scratch buffer. A span keeps its
/// place while the camera turns, so only new ones are copied.
#[derive(Default)]
struct Places {
    /// A mesh revision identifies immutable source records, even when an
    /// upload reuses a freed range of the arena.
    of: FxHashMap<u64, u32>,
    used: u32,
    capacity: u32,
}

impl Places {
    /// Gives every region its place, starting over when the new ones don't
    /// fit. Returns the capacity a new buffer needs, if any.
    fn assign(&mut self, regions: &mut [Region]) -> Option<u32> {
        let new = |places: &Self, regions: &[Region]| {
            regions.iter().filter(|r| !places.of.contains_key(&r.revision)).map(Region::records).sum::<u32>()
        };
        let mut grown = None;
        if self.used + new(self, regions) > self.capacity {
            self.of.clear();
            self.used = 0;
            // Room for as much again keeps the next start far away.
            let wanted = (2 * new(self, regions)).next_power_of_two();
            if wanted > self.capacity {
                self.capacity = wanted;
                grown = Some(wanted);
            }
        }
        for r in regions {
            r.fresh = false;
            r.dest = *self.of.entry(r.revision).or_insert_with(|| {
                r.fresh = true;
                let at = self.used;
                self.used += (r.faces.len() + r.palette.len()) as u32;
                at
            });
        }
        grown
    }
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
        // Bound a mixed view to 8 MiB (its scratch to twice that) and the
        // number of GPU copies to two per region. Never split a mesh at either budget.
        let mixed = self.mixed || self.regions.first().is_some_and(|first| first.page != a.page);
        if mixed && (end > 524_288 || self.regions.len() >= 4096) {
            return None;
        }
        let index = self.regions.len() as u32;
        self.mixed = mixed;
        self.records = end;
        self.regions.push(Region { revision: mesh.revision, page: a.page, faces, palette, dest, fresh: true, view });
        Some(index)
    }

    /// What each region's faces have in common. `quad` is the (wrapping)
    /// distance from a face's arena record to the one the shader reads.
    fn templates(&self, instances: &[ChunkInstance]) -> impl Iterator<Item = FaceInstance> {
        self.regions.iter().map(|r| {
            let mut chunk = instances[r.view as usize];
            let mut quad = 0;
            if self.mixed {
                quad = r.dest.wrapping_sub(r.faces.start);
                chunk.tints = (r.dest + r.faces.len() as u32) * 4;
            }
            FaceInstance { chunk, quad }
        })
    }

    /// Settles where a mixed view's spans go. Call it before
    /// [`Pages::templates`] and then [`Pages::gather`].
    fn place(&mut self, device: &wgpu::Device, arena: &super::arena::QuadArena) {
        if !self.mixed {
            return;
        }
        let mut places = self.scratch.as_mut().map(|s| std::mem::take(&mut s.places)).unwrap_or_default();
        if let Some(records) = places.assign(&mut self.regions) {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("visible blended quads"),
                size: u64::from(records) * super::arena::QUAD_BYTES,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let binding = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("visible blended quads"),
                layout: arena.layout(),
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
            });
            self.scratch = Some(Gather { buffer, binding, places, idle: 0 });
        } else if let Some(scratch) = &mut self.scratch {
            scratch.places = places;
        }
    }

    /// Copies the spans that are new to the scratch buffer.
    fn gather(&self, encoder: &mut wgpu::CommandEncoder, arena: &super::arena::QuadArena) -> u64 {
        let Some(scratch) = self.scratch.as_ref().filter(|_| self.mixed) else { return 0 };
        let mut copied = 0;
        for r in self.regions.iter().filter(|r| r.fresh) {
            arena.copy_records(encoder, r.page, r.faces.clone(), &scratch.buffer, r.dest);
            arena.copy_records(encoder, r.page, r.palette.clone(), &scratch.buffer, r.dest + r.faces.len() as u32);
            copied += u64::from(r.records()) * super::arena::QUAD_BYTES;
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
    /// The selected terrain faces, region by region and in record order.
    faces: Vec<Face>,
    /// `rank << SLOT_BITS | index into faces`, in draw order once sorted.
    /// The index breaks ties by region and record.
    keys: Vec<u64>,
    spare: Vec<u64>,
    moving: Vec<Entry>,
    pages: Pages,
    templates: Vec<FaceInstance>,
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
        if self.faces.len() + count > MAX_FACES {
            return false;
        }
        let Some(region) = self.pages.push(mesh, view) else { return false };
        // Most sections are entirely on one side of the clouds.
        let reach = 32_768.0 / SCALE;
        let flat = flat_zone(self.deck, origin.y - reach, origin.y + reach);
        face_runs(offsets, mask, |first, len| {
            let start = (first - offsets[0]) as usize;
            let centres = &mesh.centres[start..start + len as usize];
            let slot = self.faces.len();
            let quad = mesh.alloc.offset + first;
            self.faces.extend((quad..quad + len).map(|quad| Face { region, quad }));
            self.keys.extend(centres.iter().enumerate().map(|(i, centre)| {
                let depth = (origin + position(*centre)).dot(forward);
                let zone = flat.unwrap_or_else(|| zone(self.deck, origin.y + f32::from(centre[1]) / SCALE));
                rank(zone, depth) << SLOT_BITS | (slot + i) as u64
            }));
        });
        true
    }

    fn sort_terrain(&mut self, instances: &[ChunkInstance]) {
        sort_keys(&mut self.keys, &mut self.spare);
        self.templates.clear();
        self.templates.extend(self.pages.templates(instances));
        self.terrain.data.clear();
        self.terrain.data.extend(self.keys.iter().map(|key| {
            let face = self.faces[*key as usize & (MAX_FACES - 1)];
            let common = &self.templates[face.region as usize];
            FaceInstance { chunk: common.chunk, quad: face.quad.wrapping_add(common.quad) }
        }));
    }

    fn merge(&mut self) {
        if self.deck.is_some() {
            self.moving.push(Entry { zone: Zone::Layer, depth: 0.0, source: Source::Clouds, index: 0 });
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
            // Terrain comes before an actor at the same depth.
            let first = next;
            let place = rank(e.zone, e.depth);
            next += self.keys[next..].partition_point(|&key| key_rank(key) <= place);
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
                next = self.keys.partition_point(|&key| key_rank(key) >> 32 == Zone::Beyond as u64);
                if next > 0 {
                    self.runs.push(Run { source: Source::Terrain, range: 0..next as u32 });
                }
                if self.deck.is_some() {
                    self.runs.push(Run { source: Source::Clouds, range: 0..1 });
                }
                break;
            }
        }
        if next < self.keys.len() {
            self.runs.push(Run { source: Source::Terrain, range: next as u32..self.keys.len() as u32 });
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
                let mesh = &self.terrain.meshes[v.mesh];
                (!mesh.centres.is_empty()).then_some((mesh.revision, v.faces))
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
                .and_then(|key| self.visible.iter().position(|v| v.key.chunk == key))
                .unwrap_or(self.visible.len());
        } else {
            order.view = Some(view);
            order.deck = deck;
            order.revisions.clear();
            order.revisions.extend(revisions());
            order.actors = None;
            order.pages.clear();
            order.faces.clear();
            order.keys.clear();
            order.coarse_from = 0;
            order.coarse_section = None;
            // The last section must be entirely fine or entirely coarse,
            // even if a device binding boundary falls inside its glass.
            for parts in self.visible.chunk_by(|a, b| a.key.chunk == b.key.chunk) {
                let n = order.faces.len();
                let pages = &order.pages;
                let checkpoint = (pages.regions.len(), pages.mixed, pages.records);
                let fits = parts.iter().enumerate().all(|(i, v)| {
                    let view = (order.coarse_from + i) as u32;
                    order.add_chunk(&self.terrain.meshes[v.mesh], view, v.faces, v.origin.into(), forward)
                });
                if !fits {
                    order.coarse_section = Some(parts[0].key.chunk);
                    order.faces.truncate(n);
                    order.keys.truncate(n);
                    order.pages.regions.truncate(checkpoint.0);
                    order.pages.mixed = checkpoint.1;
                    order.pages.records = checkpoint.2;
                    break;
                }
                order.coarse_from += parts.len();
            }
            order.pages.place(&self.device, &self.terrain.arena);
            order.sort_terrain(&self.instance_scratch);
            stats.blend_copy_bytes += order.pages.gather(encoder, &self.terrain.arena);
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
                    pass.set_pipeline(&self.world.ordered);
                    pass.page(order.pages.binding(&self.terrain.arena));
                    pass.set_vertex_buffer(0, order.terrain.buffer.as_ref().unwrap().slice(..));
                    pass.draw(0..6, run.range.clone());
                }
                Source::Clouds => self.clouds.draw(pass, &self.blocks_bg),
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
        assert!(order.faces.is_empty() && order.keys.is_empty());
        mesh.turned_passes = 1 << TRANSLUCENT;
        assert!(order.add_chunk(&mesh, 0, 0, Vec3::ZERO, Vec3::Z));
        assert_eq!((order.faces.len(), order.keys.len()), (3, 3));
        order.faces.resize(MAX_FACES - 1, order.faces[0]);
        assert!(!order.add_chunk(&mesh, 0, 1, Vec3::ZERO, Vec3::Z));
        assert_eq!((order.faces.len(), order.keys.len()), (MAX_FACES - 1, 3));
        order.faces.truncate(3);
        order.sort_terrain(&[ChunkInstance::zeroed()]);
        order.moving.resize(MAX_RUNS + 1, Entry { depth: 0.0, zone: Zone::Near, source: Source::Entity, index: 0 });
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
        for (i, key) in order.keys.iter_mut().enumerate() {
            *key = rank(Zone::Near, (2 * (i % n) + i / n) as f32) << SLOT_BITS | i as u64;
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
                order.moving.push(Entry { zone: Zone::Near, depth, source, index });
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
    fn gathered_spans_keep_their_places_until_the_buffer_is_full() {
        let region = |revision: u64, faces: u32, palette: u32| Region {
            revision,
            page: 0,
            faces: 10..10 + faces,
            palette: 50..50 + palette,
            dest: 0,
            fresh: false,
            view: 0,
        };
        let seen = |r: &[Region]| r.iter().map(|r| (r.dest, r.fresh)).collect::<Vec<_>>();
        let mut places = Places::default();
        let mut view = [region(1, 5, 1), region(2, 3, 1)];
        assert_eq!(places.assign(&mut view), Some(32));
        assert_eq!(seen(&view), [(0, true), (6, true)]);
        // The camera turns: another order, one gone and one new.
        let mut view = [region(3, 12, 2), region(2, 3, 1)];
        assert_eq!(places.assign(&mut view), None);
        assert_eq!(seen(&view), [(10, true), (6, false)]);
        // Back again, with nothing to copy.
        let mut view = [region(1, 5, 1), region(2, 3, 1)];
        assert_eq!(places.assign(&mut view), None);
        assert_eq!(seen(&view), [(0, false), (6, false)]);
        // Eight free records don't hold nine: start over in the same buffer.
        let mut view = [region(2, 3, 1), region(4, 8, 1)];
        assert_eq!(places.assign(&mut view), None);
        assert_eq!(seen(&view), [(0, true), (4, true)]);
        let mut view = [region(5, 30, 3), region(4, 8, 1)];
        assert_eq!(places.assign(&mut view), Some(128));
        assert_eq!(seen(&view), [(0, true), (33, true)]);
    }

    #[test]
    fn a_section_on_one_side_of_the_clouds_has_one_zone() {
        for deck in [None, Some([24.0, 28.0]), Some([-28.0, -24.0]), Some([-2.0, 2.0])] {
            for y in -60..60 {
                let (low, high) = (y as f32 - 8.0, y as f32 + 8.0);
                let Some(flat) = flat_zone(deck, low, high) else { continue };
                assert!((-32..=32).all(|i| zone(deck, y as f32 + i as f32 / 4.0) == flat), "{deck:?} at {y}");
            }
        }
        assert_eq!(flat_zone(Some([24.0, 28.0]), -8.0, 8.0), Some(Zone::Near));
        assert_eq!(flat_zone(Some([24.0, 28.0]), 20.0, 30.0), None);
        assert_eq!(flat_zone(None, -1000.0, 1000.0), Some(Zone::Near));
    }

    #[test]
    fn terrain_keys_sort_like_zone_then_farthest_then_record() {
        let mut seed = 9u64;
        for n in [0, 1, 700, 1024, 5000, MAX_FACES] {
            let faces: Vec<(Zone, f32)> = (0..n)
                .map(|i| {
                    seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                    let r = (seed >> 33) as u32;
                    let zone = if r & 3 == 0 { Zone::Beyond } else { Zone::Near };
                    // Plenty of equal depths, both zeros and both signs.
                    let depth = match i % 5 {
                        0 => 0.0,
                        1 => -0.0,
                        2 => (r % 97) as f32 - 48.0,
                        _ => (r % 1_000_003) as f32 / 977.0 - 300.0,
                    };
                    (zone, depth)
                })
                .collect();
            let mut keys: Vec<u64> =
                faces.iter().enumerate().map(|(i, &(zone, depth))| rank(zone, depth) << SLOT_BITS | i as u64).collect();
            sort_keys(&mut keys, &mut Vec::new());
            let mut expected: Vec<usize> = (0..n).collect();
            expected.sort_by(|&a, &b| faces[a].0.cmp(&faces[b].0).then_with(|| faces[b].1.total_cmp(&faces[a].1)));
            assert!(keys.iter().map(|&key| key as usize & (MAX_FACES - 1)).eq(expected), "{n} faces");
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
