//! v1.7 Track 5 (DEF-03): the biomes `/fillbiome` set.
//!
//! Java keeps a chunk's biomes in 4 × 4 × 4 cells (`QuartPos`), filled from
//! the biome source when the chunk generates; `FillBiomeCommand` replaces
//! cells in a box (`ChunkAccess.fillBiomesFromNoise`). VoxelCraft works its
//! biomes out from the generator whenever they are asked for, so the cells
//! a command set are kept here, by quart position, and read before the
//! generator's answer ([`super::World::biome_name_at`]). They are saved with
//! the level.

use glam::IVec3;
use rustc_hash::FxHashMap;
use serde_json::{Map, Value};

/// The most cells a level keeps (about 268 million blocks of biome).
pub const MAX_CELLS: usize = 1 << 22;

/// The level file key.
pub const KEY: &str = "biome_edits";

/// `QuartPos.fromBlock`.
pub fn quart(p: IVec3) -> IVec3 {
    p >> 2
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BiomeEdits {
    cells: FxHashMap<IVec3, &'static str>,
    revision: u32,
}

/// Every biome a cell can hold, by Java name (without `minecraft:`).
pub fn intern(name: &str) -> Option<&'static str> {
    crate::commands::run::biomes().find(|b| *b == name)
}

impl BiomeEdits {
    /// The biome set for block `p`'s cell.
    pub fn get(&self, p: IVec3) -> Option<&'static str> {
        if self.cells.is_empty() {
            return None;
        }
        self.cells.get(&quart(p)).copied()
    }

    /// The biome set for the cell at quart position `q`.
    pub fn get_quart(&self, q: IVec3) -> Option<&'static str> {
        self.cells.get(&q).copied()
    }

    /// Sets a cell; false when the level already keeps [`MAX_CELLS`].
    pub fn set(&mut self, q: IVec3, biome: &'static str) -> bool {
        if self.cells.len() >= MAX_CELLS && !self.cells.contains_key(&q) {
            return false;
        }
        self.cells.insert(q, biome);
        self.revision = self.revision.wrapping_add(1);
        true
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    pub fn len(&self) -> usize {
        self.cells.len()
    }

    /// Changes with every set, for LAN guests.
    pub fn revision(&self) -> u32 {
        self.revision
    }

    /// `{biome: [qx, qy, qz, …]}`, or `None` with nothing set.
    pub fn save(&self) -> Option<String> {
        if self.cells.is_empty() {
            return None;
        }
        let mut by: std::collections::BTreeMap<&str, Vec<[i32; 3]>> = Default::default();
        for (q, b) in &self.cells {
            by.entry(b).or_default().push(q.to_array());
        }
        let mut out = Map::new();
        for (b, mut list) in by {
            list.sort_unstable();
            out.insert(b.to_string(), list.into_iter().flatten().collect::<Vec<i32>>().into());
        }
        Some(Value::Object(out).to_string())
    }

    /// Reads [`BiomeEdits::save`]; unknown biomes and broken entries are
    /// skipped.
    pub fn load(text: &str) -> Self {
        let mut out = Self::default();
        let Ok(Value::Object(map)) = serde_json::from_str::<Value>(text) else { return out };
        for (name, list) in map {
            let Some(biome) = intern(&name) else { continue };
            let Some(list) = list.as_array() else { continue };
            let nums: Vec<i32> = list.iter().filter_map(|v| v.as_i64().and_then(|n| i32::try_from(n).ok())).collect();
            for &[x, y, z] in nums.as_chunks::<3>().0 {
                if !out.set(IVec3::new(x, y, z), biome) {
                    return out;
                }
            }
        }
        out.revision = 0;
        out
    }
}

impl super::World {
    /// The biome generation gives block `p`, by Java name, ignoring
    /// `/fillbiome` (what `execute if biome` read before v1.7).
    pub fn generated_biome_name(&self, p: IVec3) -> &'static str {
        use super::terrain::Dimension;
        match self.generator.dimension {
            Dimension::Overworld => self.generated_biome(p).name(),
            Dimension::Nether => self.generator.nether_biome_at(p).map_or("nether_wastes", |b| b.name()),
            Dimension::End => self.generator.end().map_or("the_end", |e| e.biome_at(p).name()),
        }
    }

    /// v1.7 Track 5: the biome at block `p` by Java name: a cell
    /// `/fillbiome` set, or else the generator's.
    pub fn biome_name_at(&self, p: IVec3) -> &'static str {
        self.biome_edits.get(p).unwrap_or_else(|| self.generated_biome_name(p))
    }

    /// The biome colour ids of a column worked out by a worker, with the
    /// cells `/fillbiome` set at each block column's surface.
    pub(super) fn patch_tints(&self, pos: glam::IVec2, tints: &mut [u8; super::CHUNK_SIZE * super::CHUNK_SIZE]) {
        if self.biome_edits.is_empty() {
            return;
        }
        let heights = self.columns.get(&pos).map(|c| c.heights.clone());
        for (i, tint) in tints.iter_mut().enumerate() {
            let (lx, lz) = ((i % super::CHUNK_SIZE) as i32, (i / super::CHUNK_SIZE) as i32);
            let (x, z) = (pos.x * super::CHUNK_SIZE_I + lx, pos.y * super::CHUNK_SIZE_I + lz);
            let y = heights.as_ref().map_or(64, |h| i32::from(h[i]));
            if let Some(b) = self.biome_edits.get(IVec3::new(x, y, z))
                && let Some(id) = super::biome_tint::id_of(b)
            {
                *tint = id;
            }
        }
    }

    /// `/fillbiome`'s fill (`FillBiomeCommand.fill`): every cell whose
    /// corner is in `min..=max` (already quantized to cells) and whose
    /// biome `filter` takes becomes `biome`. Returns how many changed; the
    /// columns' colours are worked out again and their chunks remeshed
    /// (`resendBiomesForChunks`).
    pub fn fill_biome(
        &mut self,
        min: IVec3,
        max: IVec3,
        biome: &'static str,
        filter: impl Fn(&'static str) -> bool,
    ) -> u32 {
        let (q0, q1) = (quart(min), quart(max));
        let mut changed = 0;
        for qy in q0.y..=q1.y {
            for qz in q0.z..=q1.z {
                for qx in q0.x..=q1.x {
                    let q = IVec3::new(qx, qy, qz);
                    let now = self.biome_edits.get_quart(q).unwrap_or_else(|| self.generated_biome_name(q * 4));
                    if !filter(now) {
                        continue;
                    }
                    if now != biome && self.biome_edits.set(q, biome) {
                        changed += 1;
                    }
                }
            }
        }
        if changed > 0 {
            self.refresh_biomes(min, max);
        }
        changed
    }

    /// Works the colours of the loaded columns over `min..=max` out again
    /// and remeshes their chunks (also for a LAN guest given new edits).
    pub fn refresh_biomes(&mut self, min: IVec3, max: IVec3) {
        let c0 = super::chunk_of(IVec3::new(min.x, 0, min.z)) - IVec3::ONE;
        let c1 = super::chunk_of(IVec3::new(max.x, 0, max.z)) + IVec3::ONE;
        for cz in c0.z..=c1.z {
            for cx in c0.x..=c1.x {
                let pos = glam::IVec2::new(cx, cz);
                if !self.columns.get(&pos).is_some_and(|c| c.tints.is_some()) {
                    continue;
                }
                let mut tints = *self.generator.tint_biomes(cx, cz);
                self.patch_tints(pos, &mut tints);
                if let Some(col) = self.columns.get_mut(&pos) {
                    col.tints = Some(std::sync::Arc::new(tints));
                }
            }
        }
        let dirty: Vec<IVec3> = self
            .chunks
            .keys()
            .copied()
            .filter(|p| (c0.x..=c1.x).contains(&p.x) && (c0.z..=c1.z).contains(&p.z))
            .collect();
        for pos in dirty {
            if let Some(slot) = self.chunks.get_mut(&pos) {
                slot.version = slot.version.wrapping_add(1);
            }
            if self.in_mesh_range(pos) {
                self.dirty.insert(pos);
            }
        }
    }

    /// A whole new set of edits (a LAN guest's copy of its host's).
    pub fn replace_biome_edits(&mut self, edits: BiomeEdits) {
        if edits == self.biome_edits {
            return;
        }
        self.biome_edits = edits;
        let all: Vec<glam::IVec2> = self.columns.keys().copied().collect();
        for pos in all {
            let base = IVec3::new(pos.x, 0, pos.y) * super::CHUNK_SIZE_I;
            self.refresh_biomes(base, base + IVec3::splat(super::CHUNK_SIZE_I - 1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_are_four_blocks_and_save_and_load() {
        let mut e = BiomeEdits::default();
        assert_eq!(e.save(), None);
        e.set(quart(IVec3::new(5, 64, -1)), "desert");
        assert_eq!(e.get(IVec3::new(4, 67, -4)), Some("desert"));
        assert_eq!(e.get(IVec3::new(8, 67, -4)), None);
        e.set(IVec3::new(-3, 0, 9), "crimson_forest");
        // v1.9 Track 5: Java 26.4's ice caves, a biome the enum appended.
        e.set(IVec3::new(7, -5, -20), "ice_caves");
        let back = BiomeEdits::load(&e.save().unwrap());
        assert_eq!(back.len(), 3);
        assert_eq!(back.get_quart(IVec3::new(7, -5, -20)), Some("ice_caves"));
        assert_eq!(back.get_quart(IVec3::new(1, 16, -1)), Some("desert"));
        assert_eq!(back.get_quart(IVec3::new(-3, 0, 9)), Some("crimson_forest"));
        assert!(BiomeEdits::load("{\"not_a_biome\": [0, 0, 0], \"plains\": [1, 2]}").is_empty());
    }
}
