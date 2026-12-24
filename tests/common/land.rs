//! The land a guest works out from its welcome against the chunks the host
//! sends it, for the tests of world types and world options.

use std::collections::BTreeMap;
use std::sync::Arc;

use glam::IVec3;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::terrain::Generator;

/// A host's chunks aren't what `Generator::generate` gives to the block. A
/// chunk gets its cave mushrooms and loses the upper half of its tall dry
/// grass as it is installed, up to 17 cells of the chunks these tests have,
/// and the host's world ticks until it is sent. Other land differs in
/// thousands.
const TOUCHED: usize = 64;

pub fn is_land_of(g: &Generator, p: [i32; 3], sent: &ChunkData) -> bool {
    ChunkData::diff(&g.generate(IVec3::from_array(p)), sent, TOUCHED).is_some()
}

/// How many of the chunks `sent` are `guest`'s land, which has to be `own`'s
/// to the block: the land of a generator made from the options themselves.
pub fn alike(own: &Generator, guest: &Generator, sent: &BTreeMap<[i32; 3], Arc<ChunkData>>) -> usize {
    for p in sent.keys().map(|p| IVec3::from_array(*p)) {
        assert!(ChunkData::diff(&own.generate(p), &guest.generate(p), 0).is_some(), "{p}");
    }
    sent.iter().filter(|(p, c)| is_land_of(guest, **p, c)).count()
}
