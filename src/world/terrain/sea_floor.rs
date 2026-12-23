//! v1.14 Track 15: the ground under the sea in a world of one biome.
//!
//! Where many biomes meet, the sea has the floor its own biomes give it. A
//! single biome lies under the sea as well, and there Java's rules for it
//! are all there is (`material_rule/overworld/surface.json`): down to six
//! blocks under water and the soil's own depth more
//! (`not_under_deep_water`) the biome's `under_biome_surface`, as deep as
//! the soil; further down one block of gravel, sand or stone.

use super::{Biome, Block, Generator, SEA_LEVEL};
use crate::world::nether_biome::NormalNoise;
use crate::world::noise::hash_f;

const NOISE_SALT: u64 = 0x5EAF_1008;

/// More than `getSurfaceDepth` comes to: three and 2.75 times a noise that
/// hardly passes one.
const MOST_SOIL: i32 = 7;

/// Java's `minecraft:surface` noise, by which the depth of the soil goes.
pub(super) struct SeaFloor(NormalNoise);

impl SeaFloor {
    pub fn new(seed: u64) -> Self {
        Self(NormalNoise::new(seed ^ NOISE_SALT, -6, &[1.0; 3]))
    }
}

/// Whether Java's `not_underwater` is false on top of the ground at height
/// `y`: the sea's top block is one under [`SEA_LEVEL`].
pub(super) fn under_sea(y: i32) -> bool {
    y < SEA_LEVEL - 1
}

impl Generator {
    /// The block `under` blocks below the top one of the sea floor at height
    /// `floor`, in a world of one biome. `None` where Java's surface rules
    /// give none: bare rock, or whatever the caves' own strata make of it.
    pub(super) fn sea_floor(&self, floor: i32, under: i32, (x, z): (i32, i32), steep: bool) -> Option<Block> {
        use Biome::*;
        let (biome, SeaFloor(surface)) = (self.fixed_biome?, self.sea_floor.as_ref()?);
        if under == 0 && self.swamp_pool(biome, floor, x, z) {
            return Some(Block::WATER);
        }
        // Nearly all of the ground needs no noise to be told apart.
        let sands = matches!(biome, WarmOcean | Beach | SnowyBeach | Desert);
        if under > 0 && (floor + 1 < SEA_LEVEL - 6 - MOST_SOIL || under > MOST_SOIL && !sands && !biome.is_badlands()) {
            return None;
        }
        let noise = surface.sample(f64::from(x), 0.0, f64::from(z));
        // `MaterialSystem.getSurfaceDepth`.
        let soil = (noise * 2.75 + 3.0 + f64::from(hash_f(x, 0, z, self.seed ^ NOISE_SALT)) * 0.25) as i32;
        let soil = soil.clamp(0, MOST_SOIL);
        // `WaterCondition` counts from the floor's top block, wherever in the
        // ground the block is: `y + stoneDepthAbove >= 63 - 6 - surfaceDepth`.
        let shallow = floor + 1 >= SEA_LEVEL - 6 - soil;
        if biome.is_badlands() {
            return match under {
                0 if soil > 0 => Some(Block::terracotta(1)),
                0 if !shallow => Some(Block::GRAVEL),
                1.. if floor + 1 >= SEA_LEVEL - soil => Some(self.stratum(floor - under)),
                _ => (shallow && under <= soil).then_some(Block::terracotta(5)),
            };
        }
        if !shallow {
            return (under == 0).then_some(match biome {
                WarmOcean | LukewarmOcean | DeepLukewarmOcean => Block::SAND,
                FrozenPeaks | JaggedPeaks => Block::STONE,
                _ => Block::GRAVEL,
            });
        }
        if under > soil {
            // `deep_under_floor` and `very_deep_under_floor`.
            let sandstone = match biome {
                Desert => 15,
                _ if sands => 3,
                _ => 0,
            };
            return (under <= soil + sandstone).then_some(Block::SANDSTONE);
        }
        Some(match biome {
            _ if sands => Block::SAND,
            MangroveSwamp => crate::world::overworld_blocks::MUD,
            JaggedPeaks | DripstoneCaves | SulfurCaves | IceCaves => Block::STONE,
            SnowySlopes if steep => Block::STONE,
            // Java has a noise of its own for each of the next three; one
            // noise does here, as no two of them are ever in one world.
            FrozenPeaks if steep || (-0.5..=0.2).contains(&noise) => crate::world::gadgets::PACKED_ICE,
            StonyPeaks if noise.abs() <= 0.0125 => Block::CALCITE,
            StonyShore if noise.abs() <= 0.05 => Block::GRAVEL,
            StonyPeaks | StonyShore => Block::STONE,
            WindsweptHills if noise >= 4.0 / 33.0 => Block::STONE,
            WindsweptSavanna if noise >= 7.0 / 33.0 => Block::STONE,
            WindsweptGravellyHills => match noise {
                n if n >= 8.0 / 33.0 => Block::GRAVEL,
                n if n >= 4.0 / 33.0 => Block::STONE,
                n if n >= -4.0 / 33.0 => Block::DIRT,
                _ => Block::GRAVEL,
            },
            _ => Block::DIRT,
        })
    }
}
