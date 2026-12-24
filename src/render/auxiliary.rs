//! Extra terrain views use the same arena, chunk instances and bounded
//! index runs as the main view. They can include off-camera chunks.

use super::{
    CHUNK_SIZE_I, CROSS, CUTOUT, ChunkInstance, ChunkMesh, MeshKey, OPAQUE, Renderer,
    draws::{Draws, Eye, KINDS},
    meshes::Meshes,
};
use glam::{DVec3, Vec3};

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
    /// The chosen meshes and their revisions, by arena page and section.
    pub chunks: Vec<(MeshKey, u64)>,
    /// The place of each in [`Meshes`].
    pub places: Vec<u32>,
    chosen: Vec<(u32, MeshKey, u32)>,
}

impl Batch {
    pub fn select(&mut self, meshes: &Meshes, camera: DVec3, include: impl Fn(Vec3, u32) -> bool) {
        self.chosen.clear();
        self.chosen.extend(meshes.keys().iter().enumerate().filter_map(|(place, &key)| {
            let place = place as u32;
            let center = (key.origin().as_dvec3() - camera).as_vec3() + Vec3::splat(CHUNK_SIZE_I as f32 * 0.5);
            if !include(center, place) {
                return None;
            }
            let mesh = &meshes[place];
            (mesh.opaque_quads() > 0).then_some((mesh.alloc.page, key, place))
        }));
        self.chosen.sort_unstable_by_key(|&(page, key, _)| (page, key.sort_key()));
        self.chunks.clear();
        self.chunks.extend(self.chosen.iter().map(|&(_, key, place)| (key, meshes[place].revision)));
        self.places.clear();
        self.places.extend(self.chosen.iter().map(|&(_, _, place)| place));
    }

    /// Adds the chosen chunks to a view's instances and draws.
    pub fn append(
        &self,
        meshes: &Meshes,
        camera: DVec3,
        instances: &mut Vec<ChunkInstance>,
        draws: &mut Draws,
        eye: Eye,
        faces: Faces,
    ) {
        for (&(key, _), &place) in self.chunks.iter().zip(&self.places) {
            let mesh = &meshes[place];
            let origin = key.origin();
            let offset = (origin.as_dvec3() - camera).as_vec3();
            draws.push(eye, mesh, instances.len() as u32, |kind| mesh.mask(faces.mask(offset, kind), kind));
            instances.push(ChunkInstance { offset: offset.to_array(), origin: origin.to_array(), tints: mesh.tints });
        }
    }
}

/// Draws what [`Batch::append`] added for `eye`, and returns its quads.
pub(super) fn draw(
    renderer: &Renderer,
    pass: &mut super::submission::Pass<'_>,
    pipelines: &[wgpu::RenderPipeline; 3],
    eye: Eye,
) -> u64 {
    pass.set_index_buffer(renderer.quad_indices.slice(..), wgpu::IndexFormat::Uint32);
    pass.set_vertex_buffer(0, renderer.instances.slice(..));
    let mut total = 0;
    for (pipeline, kind) in pipelines.iter().zip(KINDS) {
        pass.set_pipeline(pipeline);
        total += renderer.draws.draw(eye, kind, pass, &renderer.terrain.arena);
    }
    total
}

impl ChunkMesh {
    fn opaque_quads(&self) -> u32 {
        [OPAQUE, CUTOUT, CROSS].into_iter().map(|k| self.offsets[k * 6 + 6] - self.offsets[k * 6]).sum()
    }
}
