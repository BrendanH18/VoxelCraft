//! v1.14 Track 15: the structures of the Nether and the End in an Overworld
//! made of one of their biomes.
//!
//! Java's structure sets aren't tied to a dimension: `ChunkGenerator
//! .createStructures` starts whatever the biome is tagged for, so a world of
//! one Nether biome has fortresses, bastions, blackstone ruined portals and,
//! in a soul sand valley, fossils over its hills, and one of End highlands
//! or midlands has End cities. The Nether's and the End's own generators
//! place them there; here the same layouts stand on the Overworld's land.
//! `world::ruined_portal` places the portals.

use glam::{DVec3, IVec2, IVec3};

use super::{Biome, Generation, Generator};
use crate::world::block::Block;
use crate::world::chunk::{CHUNK_SIZE_I, CHUNK_VOLUME, WORLD_MAX_Y, index};
use crate::world::end::java_spikes;
use crate::world::end_city::{Cities, City, Terrain};
use crate::world::fortress::{Feature, Fortresses};
use crate::world::nether_biome::NetherBiome;
use crate::world::nether_fossil::{FossilLand, NetherFossils};
use crate::world::structure::{Bounds, Rng};
use crate::world::world_type::{StructureSet, StructureSets};
use std::sync::Arc;

/// The other dimensions' structures an Overworld has. All empty unless its
/// one biome is theirs.
#[derive(Default)]
pub(super) struct Structures {
    fortresses: Option<Fortresses>,
    fossils: Option<NetherFossils>,
    cities: Option<Cities>,
    /// Where the End crystals of `the_end`'s obsidian pillars stand.
    crystals: Vec<DVec3>,
}

impl Structures {
    pub fn new(seed: u64, generation: Generation, biome: Option<Biome>, sets: StructureSets) -> Self {
        let nether = biome.and_then(Biome::nether);
        Self {
            fortresses: nether
                .filter(|_| sets.contains(StructureSet::NetherComplexes))
                .map(|b| Fortresses::with_generation(seed, generation).everywhere(b)),
            fossils: nether
                .filter(|&b| b == NetherBiome::SoulSandValley && sets.contains(StructureSet::NetherFossils))
                .map(|_| NetherFossils::new(seed, generation)),
            cities: biome
                .filter(|b| matches!(b, Biome::EndHighlands | Biome::EndMidlands))
                .filter(|_| sets.contains(StructureSet::EndCities))
                .map(|_| Cities::new(seed)),
            crystals: match biome {
                Some(Biome::TheEnd) => java_spikes(seed).iter().map(|s| s.crystal()).collect(),
                _ => Vec::new(),
            },
        }
    }
}

impl FossilLand for Generator {
    fn has_fossils(&self) -> bool {
        self.foreign_structures.fossils.is_some()
    }

    fn fossil_ground(&self, at: IVec2, rng: &mut Rng) -> Option<i32> {
        // `below_top` 2 of the Overworld's 384 blocks.
        let top = rng.range(32, WORLD_MAX_Y as u32 - 3) as i32;
        let column = self.structure_column(at.x, at.y);
        (self.sea_level()..top)
            .rev()
            .find(|&y| column.get(y + 1) == Block::AIR && column.get(y).is_solid())
            .filter(|&y| y > self.sea_level())
    }
}

impl Terrain for Generator {
    fn city_biome(&self, _: i32, _: i32) -> bool {
        self.foreign_structures.cities.is_some()
    }

    fn first_free(&self, x: i32, z: i32) -> i32 {
        self.structure_column(x, z).top(false)
    }
}

impl Generator {
    /// This dimension's fortresses and bastions.
    pub(in crate::world) fn fortresses(&self) -> Option<&Fortresses> {
        self.nether.as_ref().map(|n| &n.fortresses).or(self.foreign_structures.fortresses.as_ref())
    }

    /// The End cities that reach the blocks `min..=max` (x and z).
    pub(crate) fn end_cities_near(&self, min: IVec2, max: IVec2) -> Vec<Arc<City>> {
        match (&self.end, &self.foreign_structures.cities) {
            (Some(end), _) => end.cities_near(min, max),
            (None, Some(cities)) => cities.around(self, min, max),
            (None, None) => Vec::new(),
        }
    }

    /// The chunk the End city of placement region `region` starts in, if one
    /// generates there.
    pub(in crate::world) fn end_city_start(&self, region: IVec2) -> Option<IVec2> {
        match (&self.end, &self.foreign_structures.cities) {
            (Some(end), _) => end.city_start(region),
            (None, cities) => cities.as_ref()?.start_of(self, region).map(|s| s.chunk),
        }
    }

    /// The chunk the Nether fossil of placement region `region` starts in, if
    /// one generates there.
    pub(in crate::world) fn nether_fossil_start(&self, region: IVec2) -> Option<IVec2> {
        match (&self.nether, &self.foreign_structures.fossils) {
            (Some(n), _) => n.fossils.get(n, region).map(|_| n.fossils.start_chunk(region)),
            (None, fossils) => {
                let fossils = fossils.as_ref()?;
                fossils.get(self, region).map(|_| fossils.start_chunk(region))
            }
        }
    }

    /// The nearest End city.
    pub(crate) fn nearest_end_city(&self, origin: IVec2, max_blocks: i32) -> Option<IVec3> {
        match (&self.end, &self.foreign_structures.cities) {
            (Some(end), _) => end.nearest_city(origin, max_blocks),
            (None, cities) => cities.as_ref()?.nearest(self, origin, max_blocks),
        }
    }

    /// The End crystals the land comes with (`EndSpikeFeature.placeSpike`),
    /// outside the End, whose fight has its own. A flat world of `the_end`
    /// has neither pillars nor crystals yet.
    pub(crate) fn spike_crystals(&self) -> &[DVec3] {
        if self.flat.is_some() { &[] } else { &self.foreign_structures.crystals }
    }

    /// The nearest Nether fossil, in an Overworld that has them.
    pub(super) fn nearest_foreign_fossil(&self, origin: IVec2, max_blocks: i32) -> Option<IVec3> {
        self.foreign_structures.fossils.as_ref()?.nearest(self, origin, max_blocks)
    }

    /// The boxes of the fossils whose `beard_thin` raises the ground of the
    /// chunk column at `base`, with the block of ground round it.
    pub(super) fn foreign_beards(&self, base: IVec3) -> Vec<Bounds> {
        let min = IVec2::new(base.x, base.z) - 1;
        self.foreign_structures
            .fossils
            .as_ref()
            .map_or(Vec::new(), |f| f.beard_boxes(self, min, min + CHUNK_SIZE_I + 1))
    }

    pub(super) fn foreign_structure_chests(&self, cpos: IVec3) -> Vec<(IVec3, Feature)> {
        let min = IVec2::new(cpos.x, cpos.z) * CHUNK_SIZE_I;
        let mut out = self.foreign_structures.fortresses.as_ref().map_or(Vec::new(), |f| f.features(cpos));
        if self.foreign_structures.cities.is_some() {
            for city in self.end_cities_near(min, min + CHUNK_SIZE_I - 1) {
                out.extend(city.features_in(cpos));
            }
        }
        out
    }

    pub(super) fn paint_foreign_structures(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3) {
        let Structures { fortresses, fossils, cities, .. } = &self.foreign_structures;
        if let Some(fortresses) = fortresses {
            // `StructurePiece.fillColumnDown` looks at the land as it is; a
            // pillar from a chunk above asks for the carved land between.
            let open = |x: i32, z: i32, top: i32, bottom: i32| {
                (bottom..=top).rev().all(|y| {
                    if let Some(flat) = &self.flat {
                        let b = flat.layer(y);
                        return b == Block::AIR || b.is_fluid();
                    }
                    let p = IVec3::new(x, y, z);
                    let l = p.rem_euclid(IVec3::splat(CHUNK_SIZE_I)).as_usizevec3();
                    let b = self.carved_chunk(p.div_euclid(IVec3::splat(CHUNK_SIZE_I)))[index(l.x, l.y, l.z)];
                    b == Block::AIR || b.is_fluid()
                })
            };
            fortresses.paint(blocks, base, &open);
            fortresses.bastions.paint(blocks, base);
        }
        if let Some(fossils) = fossils {
            fossils.paint(self, blocks, base);
        }
        if cities.is_some() {
            let min = IVec2::new(base.x, base.z);
            for city in self.end_cities_near(min, min + CHUNK_SIZE_I - 1) {
                city.paint(blocks, base);
            }
        }
    }
}
