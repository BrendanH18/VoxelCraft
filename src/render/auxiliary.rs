//! Extra terrain views use the same arena, chunk instances and bounded
//! index runs as the main view. They can include off-camera chunks.

use super::{CHUNK_SIZE_I, CROSS, CUTOUT, ChunkInstance, ChunkMesh, MeshKey, OPAQUE, Renderer, face_runs};
use glam::{DVec3, Vec3};
use rustc_hash::FxHashMap;

/// Cull closed terrain from the pass's own eye. Keep both sides of
/// cutouts in light space (a single sheet casts from either direction).
#[derive(Clone, Copy)]
pub(super) enum Faces {
    Sun(Vec3),
    Mirror(f32),
}

impl Faces {
    fn mask(self, origin: Vec3, kind: usize) -> u8 {
        match self {
            Self::Mirror(y) => super::facing_faces(origin - Vec3::Y * (2.0 * y)),
            Self::Sun(d) if kind == OPAQUE => {
                let mut mask = 0;
                for i in 0..3 {
                    mask |= 1 << (2 * i + usize::from(d[i] < 0.0));
                }
                mask
            }
            Self::Sun(_) => 0x3f,
        }
    }
}

#[derive(Default)]
pub(super) struct Batch {
    pub chunks: Vec<(MeshKey, u64)>,
    first: u32,
}

impl Batch {
    pub fn select(
        &mut self,
        meshes: &FxHashMap<MeshKey, ChunkMesh>,
        camera: DVec3,
        include: impl Fn(Vec3, &ChunkMesh) -> bool,
    ) {
        self.chunks.clear();
        self.chunks.extend(meshes.iter().filter_map(|(&key, mesh)| {
            let center = (key.origin().as_dvec3() - camera).as_vec3() + Vec3::splat(CHUNK_SIZE_I as f32 * 0.5);
            (include(center, mesh) && mesh.opaque_quads() > 0).then_some((key, mesh.revision))
        }));
        self.chunks.sort_unstable_by_key(|&(key, _)| (meshes[&key].alloc.page, key.sort_key()));
    }

    pub fn append(
        &mut self,
        meshes: &FxHashMap<MeshKey, ChunkMesh>,
        camera: DVec3,
        instances: &mut Vec<ChunkInstance>,
    ) {
        self.first = instances.len() as u32;
        instances.extend(self.chunks.iter().map(|&(key, _)| {
            let origin = key.origin();
            ChunkInstance {
                offset: (origin.as_dvec3() - camera).as_vec3().to_array(),
                origin: origin.to_array(),
                tints: meshes[&key].tints,
            }
        }));
    }

    pub fn draw(
        &self,
        renderer: &Renderer,
        pass: &mut super::submission::Pass<'_>,
        pipelines: &[wgpu::RenderPipeline; 3],
        faces: Faces,
    ) -> u64 {
        let mut total = 0;
        pass.set_index_buffer(renderer.quad_indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_vertex_buffer(0, renderer.instances.slice(..));
        let mut page = None;
        for (pipeline, kind) in pipelines.iter().zip([OPAQUE, CUTOUT, CROSS]) {
            pass.set_pipeline(pipeline);
            for (i, &(key, _)) in self.chunks.iter().enumerate() {
                let mesh = &renderer.meshes[&key];
                let instance = self.first + i as u32;
                let offsets = &mesh.offsets[kind * 6..kind * 6 + 7];
                if offsets[0] == offsets[6] {
                    continue;
                }
                if page != Some(mesh.alloc.page) {
                    pass.page(renderer.arena.bind_group(mesh.alloc.page));
                    page = Some(mesh.alloc.page);
                }
                let origin = renderer.instance_scratch[instance as usize].offset.into();
                let mask = mesh.mask(faces.mask(origin, kind), kind);
                face_runs(offsets, mask, |first, count| {
                    let base = (mesh.alloc.offset + first) * 4;
                    pass.draw_indexed(0..count * 6, base as i32, instance..instance + 1);
                    total += u64::from(count);
                });
            }
        }
        total
    }
}

impl ChunkMesh {
    fn opaque_quads(&self) -> u32 {
        [OPAQUE, CUTOUT, CROSS].into_iter().map(|k| self.offsets[k * 6 + 6] - self.offsets[k * 6]).sum()
    }
}
