//! The uploaded terrain meshes. A view looks at every one of them to
//! cull, and then several times at each one it draws, so they sit in plain
//! lists. The map only serves uploads and removals.

use super::{ChunkMesh, MeshKey};
use rustc_hash::FxHashMap;
use std::ops::Index;

#[derive(Default)]
pub(super) struct Meshes {
    places: FxHashMap<MeshKey, u32>,
    keys: Vec<MeshKey>,
    list: Vec<ChunkMesh>,
}

impl Meshes {
    /// Adds a mesh whose key isn't in the list.
    pub fn insert(&mut self, key: MeshKey, mesh: ChunkMesh) {
        let old = self.places.insert(key, self.keys.len() as u32);
        debug_assert!(old.is_none(), "{key:?} was not released");
        self.keys.push(key);
        self.list.push(mesh);
    }

    /// Takes a mesh out. The last mesh takes its place.
    pub fn remove(&mut self, key: &MeshKey) -> Option<ChunkMesh> {
        let place = self.places.remove(key)?;
        self.keys.swap_remove(place as usize);
        if let Some(moved) = self.keys.get(place as usize) {
            self.places.insert(*moved, place);
        }
        Some(self.list.swap_remove(place as usize))
    }

    pub fn clear(&mut self) {
        self.places.clear();
        self.keys.clear();
        self.list.clear();
    }

    /// Where a mesh is now, if it is still there.
    pub fn find(&self, key: &MeshKey) -> Option<u32> {
        self.places.get(key).copied()
    }

    /// Every mesh's key. Its index here is the mesh's place until the next
    /// upload or removal.
    pub fn keys(&self) -> &[MeshKey] {
        &self.keys
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
}

impl Index<u32> for Meshes {
    type Output = ChunkMesh;
    fn index(&self, place: u32) -> &ChunkMesh {
        &self.list[place as usize]
    }
}

/// A mesh part that a view draws.
#[derive(Clone, Copy)]
pub(super) struct Visible {
    /// The squared distance from the camera to the section's centre.
    pub dist2: f32,
    /// The mesh's place in [`Meshes`].
    pub mesh: u32,
    pub key: MeshKey,
    /// Relative to the camera.
    pub origin: [f32; 3],
    /// The faces that can face the camera.
    pub faces: u8,
}

const PLACE_BITS: u32 = 24;

/// One number that sorts a part by distance, then by section (`x`, `y`,
/// `z`) and part, with the mesh's place in the low bits. Comparing one
/// number instead of five fields makes the sort about four times faster.
pub(super) fn near_first(dist2: f32, key: MeshKey, place: u32) -> u128 {
    debug_assert!(dist2 >= 0.0 && place < 1 << PLACE_BITS && key.part < 1 << 12);
    debug_assert!(key.chunk.x.abs().max(key.chunk.z.abs()) < 1 << 21 && key.chunk.y.abs() < 1 << 11);
    let biased = |v: i32, bits: u32| u128::from((v + (1 << (bits - 1))) as u32 & ((1 << bits) - 1));
    // The bits of two floats that aren't negative compare like the floats.
    let mut n = u128::from(dist2.to_bits());
    n = n << 22 | biased(key.chunk.x, 22);
    n = n << 12 | biased(key.chunk.y, 12);
    n = n << 22 | biased(key.chunk.z, 22);
    n = n << 12 | u128::from(key.part & 0xfff);
    n << PLACE_BITS | u128::from(place)
}

/// The distance in a [`near_first`] number.
pub(super) fn dist2(number: u128) -> f32 {
    f32::from_bits((number >> 92) as u32)
}

/// The mesh's place in a [`near_first`] number.
pub(super) fn place(number: u128) -> u32 {
    number as u32 & ((1 << PLACE_BITS) - 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::IVec3;

    fn mesh(revision: u64) -> ChunkMesh {
        ChunkMesh {
            alloc: super::super::arena::Allocation { page: 0, offset: 0, len: 0 },
            quads: 0,
            tints: 0,
            offsets: [0; crate::mesh::PASSES * 6 + 1],
            turned_passes: 0,
            centres: Box::default(),
            cutout_layers: Box::default(),
            water: Default::default(),
            revision,
        }
    }

    #[test]
    fn removals_keep_every_other_mesh_under_its_key() {
        let key = |i: i32| MeshKey { chunk: IVec3::new(i % 5, i / 5, -i), part: 0 };
        let mut meshes = Meshes::default();
        for i in 0..40 {
            meshes.insert(key(i), mesh(i as u64));
        }
        let mut gone = Vec::new();
        for i in [39, 0, 17, 18, 3] {
            assert_eq!(meshes.remove(&key(i)).unwrap().revision, i as u64);
            assert!(meshes.remove(&key(i)).is_none());
            gone.push(i);
            assert_eq!(meshes.len(), 40 - gone.len());
            for (place, k) in meshes.keys().iter().enumerate() {
                let i = -k.chunk.z;
                assert!(!gone.contains(&i));
                assert_eq!((meshes[place as u32].revision, meshes.places[k]), (i as u64, place as u32));
            }
        }
        meshes.insert(key(17), mesh(99));
        assert_eq!(meshes.remove(&key(17)).unwrap().revision, 99);
        meshes.clear();
        assert!(meshes.is_empty() && meshes.remove(&key(1)).is_none());
    }

    #[test]
    fn near_first_numbers_sort_by_distance_then_section_then_part() {
        let mut parts = Vec::new();
        for dist2 in [0.0, 0.5, 768.0, 768.0001, 9.0e7] {
            for x in [-937_501, -1, 0, 1, 937_501] {
                for y in [-4, 0, 19] {
                    for z in [-937_501, 0, 3] {
                        for part in [0, 1, 4095] {
                            parts.push((dist2, MeshKey { chunk: IVec3::new(x, y, z), part }, parts.len() as u32));
                        }
                    }
                }
            }
        }
        let mut numbers: Vec<u128> = parts.iter().rev().map(|&(d, key, i)| near_first(d, key, i)).collect();
        numbers.sort_unstable();
        // They were made in order.
        assert!(numbers.iter().map(|&n| place(n)).eq(0..parts.len() as u32));
        assert!(numbers.iter().zip(&parts).all(|(&n, part)| dist2(n) == part.0));
    }
}
