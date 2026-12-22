//! The terrain draws of a view, collected before anything is recorded.
//! Every chunk reads its quads from a page of the arena and its position
//! from the instance buffer, so a pass over thousands of chunks needs no
//! state changes between them: a device that can read draws from a buffer
//! gets each page's draws in one call.

use super::{
    ChunkMesh,
    arena::QuadArena,
    face_runs,
    submission::{Pass, Uploads},
};
use crate::mesh::{CROSS, CUTOUT, OPAQUE};
use bytemuck::{Pod, Zeroable};
use std::ops::Range;

/// The layout wgpu requires of an indexed draw in a buffer.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
struct Args {
    indices: u32,
    instances: u32,
    first_index: u32,
    base: i32,
    first_instance: u32,
}

/// Consecutive draws from one arena page.
struct Span {
    page: u32,
    draws: Range<u32>,
}

/// What draws the terrain: each has a list per [`KINDS`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Eye {
    View,
    Mirror,
    Sun,
    /// The farther sun maps.
    SunMiddle,
    SunFar,
}

/// The mesh passes drawn without sorting.
pub(super) const KINDS: [usize; 3] = [OPAQUE, CUTOUT, CROSS];

#[derive(Default)]
struct List {
    args: Vec<Args>,
    spans: Vec<Span>,
    quads: u64,
    /// Where `args` starts in the buffer, in draws.
    start: u32,
}

#[derive(Default)]
pub(super) struct Draws {
    lists: [[List; 3]; 5],
    /// The device can read draws from a buffer.
    indirect: bool,
    all: Vec<Args>,
    buffer: Option<wgpu::Buffer>,
}

impl Draws {
    pub fn new(indirect: bool) -> Self {
        Self { indirect, ..Default::default() }
    }

    /// Whether the draws go to the device in a buffer.
    pub fn in_a_buffer(&self) -> bool {
        self.indirect
    }

    pub fn clear(&mut self) {
        for list in self.lists.as_flattened_mut() {
            list.args.clear();
            list.spans.clear();
            list.quads = 0;
        }
    }

    /// Adds the draws of one mesh. `mask` gives the face groups to draw of
    /// a kind ([`KINDS`]), `instance` is the mesh's chunk instance.
    pub fn push(&mut self, eye: Eye, mesh: &ChunkMesh, instance: u32, mask: impl Fn(usize) -> u8) {
        for (list, kind) in self.lists[eye as usize].iter_mut().zip(KINDS) {
            let offsets = &mesh.offsets[kind * 6..kind * 6 + 7];
            if offsets[0] == offsets[6] {
                continue;
            }
            let first = list.args.len() as u32;
            face_runs(offsets, mask(kind), |first_quad, quads| {
                list.args.push(Args {
                    indices: quads * 6,
                    instances: 1,
                    first_index: 0,
                    // vertex_index = base_vertex + index selects the quad record.
                    base: ((mesh.alloc.offset + first_quad) * 4) as i32,
                    first_instance: instance,
                });
                list.quads += u64::from(quads);
            });
            let end = list.args.len() as u32;
            if first == end {
                continue;
            }
            match list.spans.last_mut() {
                Some(span) if span.page == mesh.alloc.page => span.draws.end = end,
                _ => list.spans.push(Span { page: mesh.alloc.page, draws: first..end }),
            }
        }
    }

    /// Sends the draws to the device. Call this once a view's lists are
    /// complete and before recording any of them.
    pub fn upload(&mut self, device: &wgpu::Device, queue: &Uploads) {
        if !self.indirect {
            return;
        }
        self.all.clear();
        for list in self.lists.as_flattened_mut() {
            list.start = self.all.len() as u32;
            self.all.extend_from_slice(&list.args);
        }
        if self.all.is_empty() {
            return;
        }
        let bytes: &[u8] = bytemuck::cast_slice(&self.all);
        if self.buffer.as_ref().is_none_or(|b| b.size() < bytes.len() as u64) {
            self.buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("terrain draws"),
                size: (bytes.len() as u64).next_power_of_two().max(16 << 10),
                usage: wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        queue.write_buffer(self.buffer.as_ref().unwrap(), 0, bytes);
    }

    /// Draws a list with the pipeline, index and instance buffers already
    /// set, and returns its quads.
    pub fn draw(&self, eye: Eye, kind: usize, pass: &mut Pass<'_>, arena: &QuadArena) -> u64 {
        let place = KINDS.iter().position(|&k| k == kind).expect("sorted passes have no list");
        let list = &self.lists[eye as usize][place];
        for span in &list.spans {
            pass.page(arena.bind_group(span.page));
            let draws = &list.args[span.draws.start as usize..span.draws.end as usize];
            match &self.buffer {
                Some(buffer) if self.indirect => {
                    let offset = u64::from(list.start + span.draws.start) * size_of::<Args>() as u64;
                    pass.multi_draw_indexed(buffer, offset, draws.iter().map(|a| a.indices));
                }
                _ => {
                    for a in draws {
                        pass.draw_indexed(0..a.indices, a.base, a.first_instance..a.first_instance + 1);
                    }
                }
            }
        }
        list.quads
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::PASSES;

    fn mesh(page: u32, offset: u32, groups: &[(usize, u32)]) -> ChunkMesh {
        let mut offsets = [0; PASSES * 6 + 1];
        for &(group, quads) in groups {
            for end in &mut offsets[group + 1..] {
                *end += quads;
            }
        }
        ChunkMesh {
            alloc: super::super::arena::Allocation { page, offset, len: 64 },
            quads: 0,
            tints: 0,
            offsets,
            turned_passes: 0,
            centres: Box::default(),
            cutout_layers: Box::default(),
            water: Default::default(),
            revision: 1,
        }
    }

    #[test]
    fn lists_keep_the_order_and_split_only_where_the_page_changes() {
        let mut draws = Draws::default();
        let (opaque, cutout) = (OPAQUE * 6, CUTOUT * 6);
        let near = mesh(0, 100, &[(opaque, 5), (opaque + 2, 7), (opaque + 4, 1), (cutout + 1, 3)]);
        let empty = mesh(1, 7, &[]);
        let next = mesh(0, 200, &[(opaque, 2)]);
        let far = mesh(1, 0, &[(opaque + 1, 4)]);
        for (i, mesh) in [&near, &empty, &next, &far].into_iter().enumerate() {
            draws.push(Eye::View, mesh, 10 + i as u32, |kind| if kind == OPAQUE { 0b010011 } else { 0b10 });
        }
        let args = |indices, base, first_instance| Args { indices, instances: 1, first_index: 0, base, first_instance };
        let list = &draws.lists[0][0];
        // Group 2 is hidden, so the first mesh takes two draws.
        assert_eq!(list.args, [args(30, 400, 10), args(6, 448, 10), args(12, 800, 12), args(24, 0, 13)]);
        let spans: Vec<_> = list.spans.iter().map(|s| (s.page, s.draws.clone())).collect();
        assert_eq!(spans, [(0, 0..3), (1, 3..4)]);
        assert_eq!(list.quads, 5 + 1 + 2 + 4);
        assert_eq!(draws.lists[0][1].args, [args(18, 452, 10)]);
        assert!(draws.lists[0][2].args.is_empty() && draws.lists[1][0].args.is_empty());
        draws.clear();
        assert!(draws.lists.as_flattened().iter().all(|l| l.args.is_empty() && l.spans.is_empty() && l.quads == 0));
    }

    #[test]
    fn args_have_the_layout_of_an_indirect_draw() {
        let args = Args { indices: 1, instances: 2, first_index: 3, base: -4, first_instance: 5 };
        let same = wgpu::util::DrawIndexedIndirectArgs {
            index_count: 1,
            instance_count: 2,
            first_index: 3,
            base_vertex: -4,
            first_instance: 5,
        };
        assert_eq!(bytemuck::bytes_of(&args), same.as_bytes());
    }
}
