//! Pooled GPU storage for chunk quads.
//!
//! Chunk meshes live in a few large storage buffers ("pages")
//! that the chunk vertex shader reads quad records from (vertex pulling),
//! so drawing a chunk needs no buffer rebinding: a draw's `base_vertex`
//! selects its quads. The best-fit allocator takes one contiguous range
//! per mesh unless it exceeds an entire device binding. Each part of such
//! a mesh carries the same small tint palette and local face offsets.
//! A full page grows by doubling (a GPU-side copy; the
//! ranges keep their offsets) up to the device's binding size limit, after
//! which a new page is started.

use crate::mesh::{MeshData, PASSES};

/// Bytes per quad record (see `mesh.rs`; 16 since v1.2 Track 9). A
/// chunk's biome colour palette follows its quads, four entries a record.
pub const QUAD_BYTES: u64 = std::mem::size_of::<[u32; 4]>() as u64;
/// Allocation granularity in quads; avoids slivers too small to reuse.
const GRANULE: u32 = 16;
/// Initial page size in quads (16 MiB).
const INITIAL_PAGE_QUADS: u32 = 1 << 20;
/// Page size cap even when the device allows larger bindings.
const MAX_PAGE_BYTES: u64 = 1 << 30;

/// One independently drawable range, borrowed straight from the mesher.
pub(super) struct Part<'a> {
    pub quads: &'a [[u32; 4]],
    pub tints: &'a [u32],
    pub offsets: [u32; PASSES * 6 + 1],
}

impl Part<'_> {
    pub fn records(&self) -> u32 {
        (self.quads.len() + self.tints.len().div_ceil(4)) as u32
    }
}

fn parts(mesh: &MeshData, capacity: u32) -> impl Iterator<Item = Part<'_>> {
    // A device page holds at least 16 MiB. Twelve palette bits address
    // at most 4095 words (16 KiB), so every part has room for its tints.
    let limit = (capacity / GRANULE * GRANULE)
        .checked_sub(mesh.tints.len().div_ceil(4) as u32)
        .filter(|n| *n > 0)
        .expect("the device's 16 MiB minimum must fit the palette and one quad");
    let mut ends = [0u32; PASSES * 6 + 1];
    for (i, n) in mesh.face_quads.as_flattened().iter().enumerate() {
        ends[i + 1] = ends[i] + n;
    }
    debug_assert_eq!(ends[PASSES * 6] as usize, mesh.quads.len());
    mesh.quads.chunks(limit as usize).enumerate().map(move |(i, quads)| {
        let offsets = if quads.len() == mesh.quads.len() {
            ends
        } else {
            let start = i as u32 * limit;
            ends.map(|end| end.saturating_sub(start).min(quads.len() as u32))
        };
        Part { quads, tints: &mesh.tints, offsets }
    })
}

/// Where a chunk's quads live.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Allocation {
    pub page: u32,
    /// First quad within the page.
    pub offset: u32,
    /// Reserved quads (rounded up to the granule).
    pub len: u32,
}

/// Free ranges `(start, len)` of a page, sorted by start and never adjacent.
#[derive(Debug)]
struct FreeList {
    ranges: Vec<(u32, u32)>,
}

impl FreeList {
    fn new(capacity: u32) -> Self {
        Self { ranges: vec![(0, capacity)] }
    }

    /// Best fit: the smallest free range that holds `len` quads.
    fn alloc(&mut self, len: u32) -> Option<u32> {
        let (i, &(start, free)) =
            self.ranges.iter().enumerate().filter(|(_, r)| r.1 >= len).min_by_key(|(_, r)| r.1)?;
        if free == len {
            self.ranges.remove(i);
        } else {
            self.ranges[i] = (start + len, free - len);
        }
        Some(start)
    }

    fn free(&mut self, start: u32, len: u32) {
        let i = self.ranges.partition_point(|r| r.0 < start);
        let joins_prev = i > 0 && {
            let p = self.ranges[i - 1];
            debug_assert!(p.0 + p.1 <= start, "double free");
            p.0 + p.1 == start
        };
        let joins_next = i < self.ranges.len() && {
            debug_assert!(start + len <= self.ranges[i].0, "double free");
            start + len == self.ranges[i].0
        };
        match (joins_prev, joins_next) {
            (true, true) => {
                self.ranges[i - 1].1 += len + self.ranges[i].1;
                self.ranges.remove(i);
            }
            (true, false) => self.ranges[i - 1].1 += len,
            (false, true) => self.ranges[i] = (start, len + self.ranges[i].1),
            (false, false) => self.ranges.insert(i, (start, len)),
        }
    }
}

struct Page {
    buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    /// Capacity in quads.
    capacity: u32,
    free: FreeList,
}

pub struct QuadArena {
    layout: wgpu::BindGroupLayout,
    pages: Vec<Page>,
    max_page_quads: u32,
    used_quads: u64,
    peak_used: u64,
    growth_bytes: u64,
    upload_bytes: u64,
}

impl QuadArena {
    /// `limits` are the device's; pages stay within its storage binding size.
    pub fn new(device: &wgpu::Device, limits: &wgpu::Limits) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("chunk quads layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let max_bytes = limits.max_storage_buffer_binding_size.min(limits.max_buffer_size).min(MAX_PAGE_BYTES);
        Self::empty(layout, (max_bytes / QUAD_BYTES) as u32)
    }

    /// A separate allocation pool using the same pipeline layout.
    pub(super) fn sibling(&self) -> Self {
        Self::empty(self.layout.clone(), self.max_page_quads)
    }

    fn empty(layout: wgpu::BindGroupLayout, max_page_quads: u32) -> Self {
        Self {
            layout,
            pages: Vec::new(),
            max_page_quads,
            used_quads: 0,
            peak_used: 0,
            growth_bytes: 0,
            upload_bytes: 0,
        }
    }

    pub fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    pub(super) fn parts<'a>(&self, mesh: &'a MeshData) -> impl Iterator<Item = Part<'a>> + use<'a> {
        parts(mesh, self.max_page_quads)
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(super) fn limit_for_test(&mut self, records: u32) {
        assert!(self.pages.is_empty() && records >= GRANULE && records <= self.max_page_quads);
        self.max_page_quads = records;
    }

    pub(super) fn clear(&mut self) {
        self.pages.clear();
        self.used_quads = 0;
        self.peak_used = 0;
    }

    pub fn bind_group(&self, page: u32) -> &wgpu::BindGroup {
        &self.pages[page as usize].bind_group
    }

    /// Gather a visible translucent range or its tint palette when the
    /// camera sees glass on several pages. All offsets are in records.
    pub(super) fn copy_records(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        page: u32,
        records: std::ops::Range<u32>,
        dest: &wgpu::Buffer,
        at: u32,
    ) {
        if !records.is_empty() {
            encoder.copy_buffer_to_buffer(
                &self.pages[page as usize].buffer,
                u64::from(records.start) * QUAD_BYTES,
                dest,
                u64::from(at) * QUAD_BYTES,
                records.len() as u64 * QUAD_BYTES,
            );
        }
    }

    /// Bytes of live quad data.
    pub fn used_bytes(&self) -> u64 {
        self.used_quads * QUAD_BYTES
    }

    pub(super) fn take_traffic(&mut self) -> (u64, u64) {
        (std::mem::take(&mut self.upload_bytes), std::mem::take(&mut self.growth_bytes))
    }

    /// Scan the free lists only for an explicit diagnostics report.
    pub(super) fn describe(&self) -> String {
        let mut largest = 0;
        let mut total = 0;
        let mut holes = 0;
        for page in &self.pages {
            for &(_, len) in &page.free.ranges {
                largest = largest.max(len);
                total += u64::from(len);
                holes += 1;
            }
        }
        format!(
            "pages={} live={} peak={} reserved={} holes={} free={} largest_free={}",
            self.pages.len(),
            self.used_bytes(),
            self.peak_used,
            self.capacity_bytes(),
            holes,
            total * QUAD_BYTES,
            u64::from(largest) * QUAD_BYTES
        )
    }

    /// Bytes of GPU memory held by the pages.
    pub fn capacity_bytes(&self) -> u64 {
        self.pages.iter().map(|p| p.capacity as u64 * QUAD_BYTES).sum()
    }

    fn create_page(&self, device: &wgpu::Device, capacity: u32) -> (wgpu::Buffer, wgpu::BindGroup) {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("chunk quads"),
            size: capacity as u64 * QUAD_BYTES,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("chunk quads"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
        });
        (buffer, bind_group)
    }

    /// Reserves `len` quads, growing or adding a page if needed.
    fn reserve(&mut self, device: &wgpu::Device, queue: &super::submission::Uploads, len: u32) -> Allocation {
        for (i, page) in self.pages.iter_mut().enumerate() {
            if let Some(offset) = page.free.alloc(len) {
                return Allocation { page: i as u32, offset, len };
            }
        }
        // Grow the newest page if it can still fit this range, otherwise
        // start a new one.
        if let Some(last) = self.pages.last()
            && last.capacity < self.max_page_quads
        {
            let tail_free = last.free.ranges.last().filter(|r| r.0 + r.1 == last.capacity).map_or(0, |r| r.1);
            let needed = last.capacity - tail_free + len;
            if needed <= self.max_page_quads {
                let capacity = (last.capacity * 2).max(needed).min(self.max_page_quads);
                let (buffer, bind_group) = self.create_page(device, capacity);
                let index = self.pages.len() - 1;
                let last = &mut self.pages[index];
                let mut encoder = device.create_command_encoder(&Default::default());
                encoder.copy_buffer_to_buffer(&last.buffer, 0, &buffer, 0, last.buffer.size());
                self.growth_bytes += last.buffer.size();
                queue.submit([encoder.finish()]);
                last.free.free(last.capacity, capacity - last.capacity);
                last.capacity = capacity;
                last.buffer = buffer;
                last.bind_group = bind_group;
                log::debug!("chunk quad page {index} grown to {} MB", (capacity as u64 * QUAD_BYTES) >> 20);
                let offset = last.free.alloc(len).expect("grown page fits the range");
                return Allocation { page: index as u32, offset, len };
            }
        }
        let capacity = INITIAL_PAGE_QUADS.max(len).min(self.max_page_quads);
        debug_assert!(len <= capacity);
        let (buffer, bind_group) = self.create_page(device, capacity);
        let mut free = FreeList::new(capacity);
        let offset = free.alloc(len).unwrap();
        self.pages.push(Page { buffer, bind_group, capacity, free });
        Allocation { page: self.pages.len() as u32 - 1, offset, len }
    }

    /// Uploads a mesh's quads and, after them, its biome colour palette
    /// (v1.2 Track 9), whose first word is the allocation's word
    /// `(offset + quads) * 4`.
    pub(super) fn alloc(
        &mut self,
        device: &wgpu::Device,
        queue: &super::submission::Uploads,
        mesh: &Part<'_>,
    ) -> Allocation {
        let records = mesh.records();
        let a = self.reserve(device, queue, records.next_multiple_of(GRANULE));
        let buffer = &self.pages[a.page as usize].buffer;
        queue.write_buffer(buffer, a.offset as u64 * QUAD_BYTES, bytemuck::cast_slice(mesh.quads));
        // Palette entries are already u32s. Only the allocation is
        // rounded up to a quad boundary. No palette clone or padding.
        if !mesh.tints.is_empty() {
            queue.write_buffer(
                buffer,
                (a.offset as u64 + mesh.quads.len() as u64) * QUAD_BYTES,
                bytemuck::cast_slice(mesh.tints),
            );
        }
        self.upload_bytes += mesh.quads.len() as u64 * QUAD_BYTES + mesh.tints.len() as u64 * 4;
        self.used_quads += records as u64;
        self.peak_used = self.peak_used.max(self.used_bytes());
        a
    }

    /// Releases a range; `quads` is the mesh's actual record count.
    pub fn free(&mut self, a: Allocation, quads: u32) {
        self.pages[a.page as usize].free.free(a.offset, a.len);
        self.used_quads -= quads as u64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_slices_cover_every_face_group_and_keep_the_palette() {
        let mut mesh = MeshData::default();
        for (i, count) in mesh.face_quads.as_flattened_mut().iter_mut().enumerate() {
            *count = [0, 1, 15, 16, 17, 54][i % 6];
            mesh.quads.extend(std::iter::repeat_n([i as u32; 4], *count as usize));
        }
        for words in [0, 1, 4, 5, 13] {
            mesh.tints.resize(words, 0xaabbcc);
            for capacity in [16, 17, 31, 32, 79, 127, 4096] {
                let mut consumed = 0;
                for part in parts(&mesh, capacity) {
                    assert_eq!(part.tints, mesh.tints);
                    assert!(part.records().next_multiple_of(GRANULE) <= capacity);
                    assert_eq!(part.offsets[0], 0);
                    assert_eq!(part.offsets[PASSES * 6] as usize, part.quads.len());
                    for (i, edges) in part.offsets.windows(2).enumerate() {
                        let group = &part.quads[edges[0] as usize..edges[1] as usize];
                        assert!(group.iter().all(|q| q[0] == i as u32));
                    }
                    assert_eq!(part.quads, &mesh.quads[consumed..consumed + part.quads.len()]);
                    consumed += part.quads.len();
                }
                assert_eq!(consumed, mesh.quads.len());
            }
        }
        assert_eq!(parts(&MeshData::default(), 16).count(), 0);
    }

    #[test]
    fn free_list_best_fit_and_coalescing() {
        let mut f = FreeList::new(100);
        let a = f.alloc(10).unwrap();
        let b = f.alloc(20).unwrap();
        let c = f.alloc(30).unwrap();
        assert_eq!((a, b, c), (0, 10, 30));
        f.free(a, 10);
        // Best fit takes the 10-quad hole rather than the 40-quad tail.
        assert_eq!(f.alloc(8), Some(0));
        f.free(0, 8);
        f.free(c, 30);
        assert_eq!(f.ranges, [(0, 10), (30, 70)]);
        f.free(b, 20);
        assert_eq!(f.ranges, [(0, 100)]);
        assert_eq!(f.alloc(101), None);
        assert_eq!(f.alloc(100), Some(0));
        assert!(f.ranges.is_empty());
    }
}
