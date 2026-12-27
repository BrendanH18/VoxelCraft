//! Output digests for performance work (2026-11-30 and 2026-12-16, see
//! `docs/verification/2026-11-30-performance-generation-meshing.md` and
//! `docs/verification/2026-12-16-loading-ticks-and-drawing.md`).
//!
//! A speed-up must leave the game's output bit for bit as it was. These
//! `#[ignore]`d tests digest it and compare it with the last verified
//! values in [`PINNED`]:
//!
//! - generated chunks (block IDs and structure features) of generations 1
//!   to 13 in all three dimensions on seeds 0 and 12345, around spawn and
//!   in a second area per dimension (the Overworld's is the v1.0 soak's
//!   slow stretch of seed 12345), and generation 7 on the golden sets of
//!   `golden_v5` (villages, cities, monuments and the rest);
//! - gameplay light and the meshes of a lit Overworld and Nether area;
//! - 400 ticks of the headless benchmark's `entities` and `village` scenes,
//!   loaded with one generation worker so chunks and their mobs install in
//!   the same order every run: every mob's state, the saved entity
//!   properties and the blocks and light round the scene.
//!
//! Run them on Boat (each prints a `PROBE name value` line per digest):
//!
//! ```sh
//! scripts/boat-check.sh -- 'cargo test --profile ci --locked --lib perf_probe::probe_ -- --ignored --nocapture --test-threads 8'
//! ```

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use glam::IVec3;

use crate::world::World;
use crate::world::terrain::{Dimension, Generation, Generator};

/// Terrain from `ae12ed6d` and `1e5c355f`, with generations 8–12 from
/// `effbbf52`. Generation 13 retains generation 12's digests for these
/// areas, which don't include a mansion. For the 1.15 light, mesh and
/// simulation comparisons see docs/verification/2026-12-27-v1.15-audit.md.
const PINNED: &[(&str, u64)] = &[
    ("gen1.end.0.blocks", 0x42d0_5ce1_8ae4_c9cc),
    ("gen1.end.0.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen1.end.12345.blocks", 0xa61b_c090_094a_2a11),
    ("gen1.end.12345.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen1.nether.0.blocks", 0x8388_9ab2_a0b8_6c54),
    ("gen1.nether.0.features", 0x353e_eba1_1a47_5a7d),
    ("gen1.nether.12345.blocks", 0x8b22_ada7_195c_2d4d),
    ("gen1.nether.12345.features", 0x5b59_5e00_3e00_9906),
    ("gen1.overworld.0.blocks", 0x8854_5e53_abe8_1a08),
    ("gen1.overworld.0.features", 0xabfe_69f8_c2fc_e150),
    ("gen1.overworld.12345.blocks", 0xe757_648d_0e67_fb40),
    ("gen1.overworld.12345.features", 0xf6b6_f505_43be_6d85),
    ("gen10.end.0.blocks", 0x116d_5de3_2a69_540b),
    ("gen10.end.0.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen10.end.12345.blocks", 0x28c4_28a0_4e22_a5c1),
    ("gen10.end.12345.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen10.nether.0.blocks", 0x4de6_1011_96b7_69e1),
    ("gen10.nether.0.features", 0x353e_eba1_1a47_5a7d),
    ("gen10.nether.12345.blocks", 0x0edf_a610_2322_2f7c),
    ("gen10.nether.12345.features", 0xcbcd_0561_a0bc_d4bf),
    ("gen10.overworld.0.blocks", 0x53f5_cf5f_a21c_3875),
    ("gen10.overworld.0.features", 0xfecf_57ef_2ec6_ece8),
    ("gen10.overworld.12345.blocks", 0x85b2_b5a6_a3b1_4759),
    ("gen10.overworld.12345.features", 0xaaae_1551_b950_3376),
    ("gen11.end.0.blocks", 0x116d_5de3_2a69_540b),
    ("gen11.end.0.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen11.end.12345.blocks", 0x28c4_28a0_4e22_a5c1),
    ("gen11.end.12345.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen11.nether.0.blocks", 0x4de6_1011_96b7_69e1),
    ("gen11.nether.0.features", 0x353e_eba1_1a47_5a7d),
    ("gen11.nether.12345.blocks", 0x0edf_a610_2322_2f7c),
    ("gen11.nether.12345.features", 0xcbcd_0561_a0bc_d4bf),
    ("gen11.overworld.0.blocks", 0x9542_90a1_2460_8ced),
    ("gen11.overworld.0.features", 0xfecf_57ef_2ec6_ece8),
    ("gen11.overworld.12345.blocks", 0x7789_7eb4_67b3_5d73),
    ("gen11.overworld.12345.features", 0xaaae_1551_b950_3376),
    ("gen12.end.0.blocks", 0x116d_5de3_2a69_540b),
    ("gen12.end.0.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen12.end.12345.blocks", 0x28c4_28a0_4e22_a5c1),
    ("gen12.end.12345.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen12.nether.0.blocks", 0x4de6_1011_96b7_69e1),
    ("gen12.nether.0.features", 0x353e_eba1_1a47_5a7d),
    ("gen12.nether.12345.blocks", 0x0edf_a610_2322_2f7c),
    ("gen12.nether.12345.features", 0xcbcd_0561_a0bc_d4bf),
    ("gen12.overworld.0.blocks", 0xf7ed_c403_c2b1_6f76),
    ("gen12.overworld.0.features", 0x25d5_e4b5_87b8_e817),
    ("gen12.overworld.12345.blocks", 0x30e5_1e27_dcd8_a19d),
    ("gen12.overworld.12345.features", 0xaaae_1551_b950_3376),
    ("gen13.end.0.blocks", 0x116d_5de3_2a69_540b),
    ("gen13.end.0.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen13.end.12345.blocks", 0x28c4_28a0_4e22_a5c1),
    ("gen13.end.12345.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen13.nether.0.blocks", 0x4de6_1011_96b7_69e1),
    ("gen13.nether.0.features", 0x353e_eba1_1a47_5a7d),
    ("gen13.nether.12345.blocks", 0x0edf_a610_2322_2f7c),
    ("gen13.nether.12345.features", 0xcbcd_0561_a0bc_d4bf),
    ("gen13.overworld.0.blocks", 0xf7ed_c403_c2b1_6f76),
    ("gen13.overworld.0.features", 0x25d5_e4b5_87b8_e817),
    ("gen13.overworld.12345.blocks", 0x30e5_1e27_dcd8_a19d),
    ("gen13.overworld.12345.features", 0xaaae_1551_b950_3376),
    ("gen2.end.0.blocks", 0x42d0_5ce1_8ae4_c9cc),
    ("gen2.end.0.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen2.end.12345.blocks", 0xa61b_c090_094a_2a11),
    ("gen2.end.12345.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen2.nether.0.blocks", 0x8388_9ab2_a0b8_6c54),
    ("gen2.nether.0.features", 0x353e_eba1_1a47_5a7d),
    ("gen2.nether.12345.blocks", 0x8b22_ada7_195c_2d4d),
    ("gen2.nether.12345.features", 0x5b59_5e00_3e00_9906),
    ("gen2.overworld.0.blocks", 0x7114_2268_f4e8_5392),
    ("gen2.overworld.0.features", 0xabfe_69f8_c2fc_e150),
    ("gen2.overworld.12345.blocks", 0x60b6_d165_a8a7_1a3f),
    ("gen2.overworld.12345.features", 0xf6b6_f505_43be_6d85),
    ("gen3.end.0.blocks", 0x42d0_5ce1_8ae4_c9cc),
    ("gen3.end.0.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen3.end.12345.blocks", 0xa61b_c090_094a_2a11),
    ("gen3.end.12345.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen3.nether.0.blocks", 0x8388_9ab2_a0b8_6c54),
    ("gen3.nether.0.features", 0x353e_eba1_1a47_5a7d),
    ("gen3.nether.12345.blocks", 0x514b_9f56_2f99_a2bc),
    ("gen3.nether.12345.features", 0x5b59_5e00_3e00_9906),
    ("gen3.overworld.0.blocks", 0x312c_f04a_b888_ad0e),
    ("gen3.overworld.0.features", 0xabfe_69f8_c2fc_e150),
    ("gen3.overworld.12345.blocks", 0xf736_49df_aa81_0e82),
    ("gen3.overworld.12345.features", 0xb72c_acae_72ee_1e4b),
    ("gen4.end.0.blocks", 0x42d0_5ce1_8ae4_c9cc),
    ("gen4.end.0.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen4.end.12345.blocks", 0xa61b_c090_094a_2a11),
    ("gen4.end.12345.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen4.nether.0.blocks", 0x8388_9ab2_a0b8_6c54),
    ("gen4.nether.0.features", 0x353e_eba1_1a47_5a7d),
    ("gen4.nether.12345.blocks", 0x514b_9f56_2f99_a2bc),
    ("gen4.nether.12345.features", 0x5b59_5e00_3e00_9906),
    ("gen4.overworld.0.blocks", 0x312c_f04a_b888_ad0e),
    ("gen4.overworld.0.features", 0xabfe_69f8_c2fc_e150),
    ("gen4.overworld.12345.blocks", 0xf736_49df_aa81_0e82),
    ("gen4.overworld.12345.features", 0xb72c_acae_72ee_1e4b),
    ("gen5.end.0.blocks", 0x3ac6_b9c3_956c_a15b),
    ("gen5.end.0.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen5.end.12345.blocks", 0x28f9_62e3_58b1_81f4),
    ("gen5.end.12345.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen5.nether.0.blocks", 0xc7b4_8d7a_3c24_7497),
    ("gen5.nether.0.features", 0x353e_eba1_1a47_5a7d),
    ("gen5.nether.12345.blocks", 0x0392_6aeb_54d0_5dbb),
    ("gen5.nether.12345.features", 0xcbcd_0561_a0bc_d4bf),
    ("gen5.overworld.0.blocks", 0x1ed3_968b_7571_e1dc),
    ("gen5.overworld.0.features", 0x636e_1d69_9625_efe1),
    ("gen5.overworld.12345.blocks", 0xf5d0_75e0_ab07_3a2e),
    ("gen5.overworld.12345.features", 0x8fa1_f3d8_b967_1554),
    ("gen6.end.0.blocks", 0x3ac6_b9c3_956c_a15b),
    ("gen6.end.0.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen6.end.12345.blocks", 0x28f9_62e3_58b1_81f4),
    ("gen6.end.12345.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen6.nether.0.blocks", 0xb7df_7043_af1a_9f52),
    ("gen6.nether.0.features", 0x353e_eba1_1a47_5a7d),
    ("gen6.nether.12345.blocks", 0x437e_f17e_62d8_e3a0),
    ("gen6.nether.12345.features", 0xcbcd_0561_a0bc_d4bf),
    ("gen6.overworld.0.blocks", 0x1ed3_968b_7571_e1dc),
    ("gen6.overworld.0.features", 0x636e_1d69_9625_efe1),
    ("gen6.overworld.12345.blocks", 0xf5d0_75e0_ab07_3a2e),
    ("gen6.overworld.12345.features", 0x8fa1_f3d8_b967_1554),
    ("gen7.end.0.blocks", 0x116d_5de3_2a69_540b),
    ("gen7.end.0.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen7.end.12345.blocks", 0x28c4_28a0_4e22_a5c1),
    ("gen7.end.12345.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen7.golden.end.12345.blocks", 0x5d6f_8847_1517_27d2),
    ("gen7.golden.end.12345.features", 0x22a4_b41c_4f48_7407),
    ("gen7.golden.end.42.blocks", 0x3b07_ee1e_4e28_aea5),
    ("gen7.golden.end.42.features", 0xcd61_374f_9d8e_ba09),
    ("gen7.golden.nether.12345.blocks", 0xf009_3116_573e_f475),
    ("gen7.golden.nether.12345.features", 0x64bd_9c43_5afa_d8ba),
    ("gen7.golden.nether.42.blocks", 0x3f03_03ef_05d9_de29),
    ("gen7.golden.nether.42.features", 0x77b2_fbea_3edb_0a6f),
    ("gen7.golden.overworld.12345.blocks", 0xf361_4820_dcfb_cdb8),
    ("gen7.golden.overworld.12345.features", 0xb8a0_bf37_1df2_d2a2),
    ("gen7.golden.overworld.42.blocks", 0x1b7f_2c57_d589_b0ef),
    ("gen7.golden.overworld.42.features", 0x2125_0295_af32_efe0),
    ("gen7.nether.0.blocks", 0x4de6_1011_96b7_69e1),
    ("gen7.nether.0.features", 0x353e_eba1_1a47_5a7d),
    ("gen7.nether.12345.blocks", 0x0edf_a610_2322_2f7c),
    ("gen7.nether.12345.features", 0xcbcd_0561_a0bc_d4bf),
    ("gen7.overworld.0.blocks", 0x6f5d_637a_f163_fecc),
    ("gen7.overworld.0.features", 0xfecf_57ef_2ec6_ece8),
    ("gen7.overworld.12345.blocks", 0xbcde_18b2_d46c_86a0),
    ("gen7.overworld.12345.features", 0xaaae_1551_b950_3376),
    ("gen8.end.0.blocks", 0x116d_5de3_2a69_540b),
    ("gen8.end.0.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen8.end.12345.blocks", 0x28c4_28a0_4e22_a5c1),
    ("gen8.end.12345.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen8.nether.0.blocks", 0x4de6_1011_96b7_69e1),
    ("gen8.nether.0.features", 0x353e_eba1_1a47_5a7d),
    ("gen8.nether.12345.blocks", 0x0edf_a610_2322_2f7c),
    ("gen8.nether.12345.features", 0xcbcd_0561_a0bc_d4bf),
    ("gen8.overworld.0.blocks", 0xabd6_f123_4d65_d2a3),
    ("gen8.overworld.0.features", 0xfecf_57ef_2ec6_ece8),
    ("gen8.overworld.12345.blocks", 0x85b2_b5a6_a3b1_4759),
    ("gen8.overworld.12345.features", 0xaaae_1551_b950_3376),
    ("gen9.end.0.blocks", 0x116d_5de3_2a69_540b),
    ("gen9.end.0.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen9.end.12345.blocks", 0x28c4_28a0_4e22_a5c1),
    ("gen9.end.12345.features", 0xdfd5_0d1c_f7e8_d9ed),
    ("gen9.nether.0.blocks", 0x4de6_1011_96b7_69e1),
    ("gen9.nether.0.features", 0x353e_eba1_1a47_5a7d),
    ("gen9.nether.12345.blocks", 0x0edf_a610_2322_2f7c),
    ("gen9.nether.12345.features", 0xcbcd_0561_a0bc_d4bf),
    ("gen9.overworld.0.blocks", 0x53f5_cf5f_a21c_3875),
    ("gen9.overworld.0.features", 0xfecf_57ef_2ec6_ece8),
    ("gen9.overworld.12345.blocks", 0x85b2_b5a6_a3b1_4759),
    ("gen9.overworld.12345.features", 0xaaae_1551_b950_3376),
    // Brown mushrooms emit level 1. The extra light splits some merged
    // Nether faces. Both meshes also include changes already in 1.14.
    ("light.nether.12345", 0xd787_ea8d_3ea5_a502),
    ("light.overworld.12345", 0xb98b_207f_5aff_0243),
    ("mesh.nether.12345", 0x7096_0ccb_de4f_590d),
    ("mesh.overworld.12345", 0x9a31_d343_bf8d_5e20),
    ("quads.nether.12345", 0x0000_0000_0000_c47c),
    ("quads.overworld.12345", 0x0000_0000_0007_4d9f),
    // Generation 13's herd heights change the first tick in both scenes.
    // The entities scene also exercises visible threats and burning undead.
    // The blocks digest includes the mushrooms' light in both scenes.
    ("ticks.entities.blocks", 0x312b_f2b0_b746_ebd2),
    ("ticks.entities.entity_props", 0x138d_5116_a06c_1296),
    ("ticks.entities.mob_count", 0x0000_0000_0000_00ae),
    ("ticks.entities.mobs", 0xae7e_4b1b_7111_9cc8),
    ("ticks.village.blocks", 0x96b5_2039_7d98_b4a4),
    ("ticks.village.entity_props", 0x6748_eca9_f5d6_a1b4),
    ("ticks.village.mob_count", 0x0000_0000_0000_00b7),
    ("ticks.village.mobs", 0x4a0b_8ca0_d4fc_7502),
];

const SEEDS: [u64; 2] = [0, 12345];
struct Fnv(u64);

impl Fnv {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
    fn bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
        }
    }
    fn u64(&mut self, v: u64) {
        self.bytes(&v.to_le_bytes());
    }
}

/// Prints each digest and checks it against [`PINNED`]: every digest must be
/// pinned and equal, and every pinned digest in `families` (name prefixes
/// this probe covers) must be produced, so a renamed or dropped digest fails
/// rather than going unchecked.
fn report(families: &[String], digests: &[(String, u64)]) {
    let mut failures = Vec::new();
    for (name, value) in digests {
        println!("PROBE {name} {value:#018x}");
        match PINNED.iter().find(|(n, _)| n == name) {
            Some(&(_, pinned)) if pinned != *value => {
                failures.push(format!("{name}: {value:#018x}, pinned {pinned:#018x}"));
            }
            Some(_) => {}
            None => failures.push(format!("{name}: not pinned")),
        }
    }
    for (name, _) in PINNED.iter().filter(|(n, _)| families.iter().any(|f| n.starts_with(f.as_str()))) {
        if !digests.iter().any(|(n, _)| n == name) {
            failures.push(format!("{name}: pinned but not produced"));
        }
    }
    assert!(failures.is_empty(), "output changed:\n{}", failures.join("\n"));
}

/// The digest families of one generation's chunks in every dimension.
fn generation_families(generation: Generation) -> Vec<String> {
    let n = generation.number();
    ["end", "nether", "overworld"].iter().map(|d| format!("gen{n}.{d}.")).collect()
}

/// Chunk columns `r` out from block column (`x`, `z`), in every row of `dimension`.
fn area(dimension: Dimension, x: i32, z: i32, r: i32) -> Vec<IVec3> {
    let (cx, cz) = (x.div_euclid(32), z.div_euclid(32));
    let rows = dimension.chunk_rows();
    let mut out = Vec::new();
    for dx in -r..=r {
        for dz in -r..=r {
            for y in rows.clone() {
                out.push(IVec3::new(cx + dx, y, cz + dz));
            }
        }
    }
    out
}

/// The chunks a dimension's digest covers: around spawn and a second area.
fn generation_chunks(dimension: Dimension) -> Vec<IVec3> {
    match dimension.shape() {
        Dimension::Overworld | Dimension::Custom(_) => {
            let mut v = area(dimension, 0, 0, 2);
            v.extend(area(dimension, 10_400, -2_575, 1));
            v
        }
        Dimension::Nether => {
            let mut v = area(dimension, 0, 0, 3);
            v.extend(area(dimension, 1_500, -900, 2));
            v
        }
        Dimension::End => {
            let mut v = area(dimension, 0, 0, 2);
            v.extend(area(dimension, 1_200, 300, 1));
            v
        }
    }
}

fn generation_digests(generation: Generation) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    for seed in SEEDS {
        for dimension in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
            let g = Generator::with_generation(seed, dimension, generation);
            let (mut blocks, mut features) = (Fnv::new(), Fnv::new());
            for p in generation_chunks(dimension) {
                g.generate(p).for_each_block(|b| blocks.bytes(&b.0.to_le_bytes()));
                features.bytes(format!("{p:?} {:?}", g.structure_features(p)).as_bytes());
            }
            let name = format!("gen{}.{}.{seed}", generation.number(), dimension.name());
            out.push((format!("{name}.blocks"), blocks.0));
            out.push((format!("{name}.features"), features.0));
        }
    }
    out
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_generation_1() {
    report(&generation_families(Generation::V1), &generation_digests(Generation::V1));
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_generation_2() {
    report(&generation_families(Generation::V2), &generation_digests(Generation::V2));
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_generation_3() {
    report(&generation_families(Generation::V3), &generation_digests(Generation::V3));
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_generation_4() {
    report(&generation_families(Generation::V4), &generation_digests(Generation::V4));
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_generation_5() {
    report(&generation_families(Generation::V5), &generation_digests(Generation::V5));
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_generation_6() {
    report(&generation_families(Generation::V6), &generation_digests(Generation::V6));
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_generation_7() {
    report(&generation_families(Generation::V7), &generation_digests(Generation::V7));
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_generation_8() {
    report(&generation_families(Generation::V8), &generation_digests(Generation::V8));
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_generation_9() {
    report(&generation_families(Generation::V9), &generation_digests(Generation::V9));
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_generation_10() {
    report(&generation_families(Generation::V10), &generation_digests(Generation::V10));
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_generation_11() {
    report(&generation_families(Generation::V11), &generation_digests(Generation::V11));
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_generation_12() {
    report(&generation_families(Generation::V12), &generation_digests(Generation::V12));
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_generation_13() {
    report(&generation_families(Generation::V13), &generation_digests(Generation::V13));
}

/// Generation 7 on `golden_v5`'s sets (seeds 12345 and 42): the nearest
/// villages, cities, monuments, fortresses, bastions and the rest, whole.
#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_generation_7_golden_sets() {
    let (got, _) = crate::world::terrain::golden_v5::hashes(Generation::V7);
    let digests: Vec<(String, u64)> = got
        .iter()
        .flat_map(|&(seed, dim, blocks, features)| {
            [
                (format!("gen7.golden.{dim}.{seed}.blocks"), blocks),
                (format!("gen7.golden.{dim}.{seed}.features"), features),
            ]
        })
        .collect();
    report(&["gen7.golden.".to_owned()], &digests);
}

/// Gameplay light and the meshes of `r` chunk columns round spawn, lit
/// and meshed as `--bench` does.
fn light_mesh_digests(dimension: Dimension, seed: u64, r: i32) -> Vec<(String, u64)> {
    let g = Generator::for_dimension(seed, dimension);
    let positions = area(dimension, 0, 0, r);
    let mut world = World::new_remote(Arc::new(Generator::for_dimension(seed, dimension)), r + 2);
    for &p in &positions {
        world.receive_chunk(p, Arc::new(g.generate(p)));
    }
    world.update_block_light();
    world.fill_tints();
    let (mut light, mut mesh, mut quads) = (Fnv::new(), Fnv::new(), 0u64);
    let mut region = crate::mesh::Region::default();
    for &p in &positions {
        if p.x.abs() == r || p.z.abs() == r {
            continue;
        }
        let base = p * 32;
        for y in 0..32 {
            for z in 0..32 {
                for x in 0..32 {
                    let c = base + IVec3::new(x, y, z);
                    light.bytes(&[world.block_light(c), world.sky_light(c).unwrap_or(255)]);
                }
            }
        }
        let input = world.mesh_input(p);
        let m = crate::mesh::build(&input, &mut region);
        quads += m.quads.len() as u64;
        for q in &m.quads {
            for w in q {
                mesh.bytes(&w.to_le_bytes());
            }
        }
        for pass in m.face_quads {
            for n in pass {
                mesh.bytes(&n.to_le_bytes());
            }
        }
        // v1.2 Track 9: the biome colour palette.
        for t in &m.tints {
            mesh.bytes(&t.to_le_bytes());
        }
    }
    let name = format!("{}.{seed}", dimension.name());
    vec![(format!("light.{name}"), light.0), (format!("mesh.{name}"), mesh.0), (format!("quads.{name}"), quads)]
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_light_and_meshes() {
    let mut digests = light_mesh_digests(Dimension::Overworld, 12345, 3);
    digests.extend(light_mesh_digests(Dimension::Nether, 12345, 2));
    report(&["light.".to_owned(), "mesh.".to_owned(), "quads.".to_owned()], &digests);
}

/// `ticks` ticks of a headless benchmark scene on seed 12345: every mob,
/// the saved entity properties and the blocks round the scene.
fn tick_digests(scene: &str, ticks: u32) -> Vec<(String, u64)> {
    use crate::tick_bench::{Harness, Options};
    let options = Options { scene: scene.into(), seed: 12345, render_distance: 4, ..Options::default() };
    // With several workers, chunks (and the villagers and other mobs they
    // load) install in whatever order the workers finish, which changes
    // the mob list's order and so the random draws; one worker keeps the
    // order fixed.
    crate::workers::ONE_WORKER.with(|one| one.set(true));
    let mut h = Harness::new(&options);
    assert!(h.load(Duration::from_secs(900)), "{scene} did not load");
    // Loading lights within a per-frame budget; start from settled light.
    h.world.update_block_light();
    for _ in 0..ticks {
        h.world.settle_light_for_ticks();
        h.tick();
    }
    let mut mobs = Fnv::new();
    for m in &h.entities.mobs {
        mobs.bytes(format!("{:?} {}", m.kind, m.uid).as_bytes());
        for v in [m.pos.x, m.pos.y, m.pos.z, m.vel.x, m.vel.y, m.vel.z] {
            mobs.u64(v.to_bits());
        }
        for v in [m.yaw, m.body_yaw, m.head_yaw, m.health] {
            mobs.bytes(&v.to_bits().to_le_bytes());
        }
    }
    let mut props = BTreeMap::new();
    h.entities.save_props(&mut props);
    let mut saved = Fnv::new();
    for (k, v) in &props {
        saved.bytes(k.as_bytes());
        saved.bytes(v.as_bytes());
    }
    let mut blocks = Fnv::new();
    let at = h.camera.floor().as_ivec3();
    for y in at.y - 48..at.y + 24 {
        for z in at.z - 48..at.z + 48 {
            for x in at.x - 48..at.x + 48 {
                let p = IVec3::new(x, y, z);
                blocks.bytes(&h.world.get_block(p).map_or(u16::MAX, |b| b.0).to_le_bytes());
                blocks.bytes(&[h.world.block_light(p), h.world.sky_light(p).unwrap_or(255)]);
            }
        }
    }
    vec![
        (format!("ticks.{scene}.mob_count"), h.entities.mobs.len() as u64),
        (format!("ticks.{scene}.mobs"), mobs.0),
        (format!("ticks.{scene}.entity_props"), saved.0),
        (format!("ticks.{scene}.blocks"), blocks.0),
    ]
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_ticks_entities() {
    report(&["ticks.entities.".to_owned()], &tick_digests("entities", 400));
}

#[test]
#[ignore = "output digest probe; run on Boat with --ignored"]
fn probe_ticks_village() {
    report(&["ticks.village.".to_owned()], &tick_digests("village", 400));
}

/// Timings for the A/B runs of the same work (one `TIME name value unit`
/// line each); run one at a time on an otherwise idle machine:
///
/// ```sh
/// libtest --ignored --exact --test-threads 1 --nocapture perf_probe::time_nether_generation
/// ```
fn time(name: &str, value: f64, unit: &str) {
    println!("TIME {name} {value:.3} {unit}");
}

/// Generation 7 Nether chunks round spawn, one thread (`--bench`'s set).
#[test]
#[ignore = "timing for A/B runs"]
fn time_nether_generation() {
    let g = Generator::for_dimension(12345, Dimension::Nether);
    let chunks = area(Dimension::Nether, 0, 0, 3);
    let t = std::time::Instant::now();
    for &p in &chunks {
        std::hint::black_box(g.generate(p));
    }
    time("nether_generation", t.elapsed().as_secs_f64() * 1e3 / chunks.len() as f64, "ms/chunk");
}

/// Generation 7 Overworld chunks round spawn and in the soak's slow
/// stretch of seed 12345, one thread.
#[test]
#[ignore = "timing for A/B runs"]
fn time_overworld_generation() {
    for (name, x, z, r) in [("spawn", 0, 0, 2), ("hotspot", 10_400, -2_575, 1)] {
        let g = Generator::new(12345);
        let chunks = area(Dimension::Overworld, x, z, r);
        let t = std::time::Instant::now();
        for &p in &chunks {
            std::hint::black_box(g.generate(p));
        }
        time(
            &format!("overworld_generation_{name}"),
            t.elapsed().as_secs_f64() * 1e3 / chunks.len() as f64,
            "ms/chunk",
        );
    }
}

/// `--bench`'s gameplay light initialization and single-thread meshing of
/// seed 12345's 7 × 7 columns round spawn.
#[test]
#[ignore = "timing for A/B runs"]
fn time_light_and_meshing() {
    let r = 3;
    let g = Generator::new(12345);
    let positions = area(Dimension::Overworld, 0, 0, r);
    let chunks: Vec<_> = positions.iter().map(|&p| (p, Arc::new(g.generate(p)))).collect();
    let mut world = World::new_remote(Arc::new(Generator::new(12345)), 8);
    let t = std::time::Instant::now();
    for (p, c) in &chunks {
        world.receive_chunk(*p, Arc::clone(c));
    }
    world.update_block_light();
    time("light_initialization", t.elapsed().as_secs_f64() * 1e3, "ms");
    world.fill_tints();
    let mut region = crate::mesh::Region::default();
    let (mut meshed, mut quads) = (0, 0);
    let t = std::time::Instant::now();
    for (p, c) in &chunks {
        if p.x.abs() == r || p.z.abs() == r || c.uniform().is_some() {
            continue;
        }
        let input = world.mesh_input(*p);
        quads += crate::mesh::build(&input, &mut region).quads.len();
        meshed += 1;
    }
    time("meshing", t.elapsed().as_secs_f64() * 1e3 / f64::from(meshed), "ms/chunk");
    time("mesh_quads", quads as f64, "quads");
}

/// Game ticks of the headless benchmark's scenes (`--bench-tick`), run one
/// after another round a loaded, settled world: the mean tick and what each
/// part of it takes. One worker loads the world, so every run ticks the
/// same mobs.
#[test]
#[ignore = "timing for A/B runs"]
fn time_ticks() {
    use crate::tick_bench::{Harness, Options, TICK_PHASES};
    let ticks = std::env::var("TICKS_N").ok().and_then(|n| n.parse().ok()).unwrap_or(600u32);
    // The game draws several frames between two ticks, so a tick finds
    // little of its own memory left in the processor's caches.
    let mut other = vec![0u8; if std::env::var_os("COLD").is_some() { 64 << 20 } else { 0 }];
    crate::workers::ONE_WORKER.with(|one| one.set(true));
    for scene in ["survival", "entities", "automation", "hoppers", "village"] {
        if std::env::var("SCENE").is_ok_and(|only| only != scene) {
            continue;
        }
        let options = Options { scene: scene.into(), ..Options::default() };
        let mut h = Harness::new(&options);
        assert!(h.load(Duration::from_secs(900)), "{scene} did not load");
        h.world.update_block_light();
        let mut phases = [0.0f64; TICK_PHASES.len()];
        let mut steps = [0.0f64; crate::simulation::WORLD_RULE_STEPS.len()];
        let mut light = 0.0;
        for tick in 0..100 + ticks {
            let t = std::time::Instant::now();
            h.world.settle_light_for_ticks();
            let settled = t.elapsed().as_secs_f64() * 1e3;
            let times = h.tick();
            other.iter_mut().step_by(64).for_each(|b| *b = b.wrapping_add(1));
            if tick < 100 {
                continue;
            }
            light += settled;
            phases.iter_mut().zip(times).for_each(|(sum, t)| *sum += f64::from(t));
            steps.iter_mut().zip(h.steps).for_each(|(sum, t)| *sum += f64::from(t));
        }
        let mean = |sum: f64| sum / f64::from(ticks);
        time(&format!("tick_{scene}"), mean(phases.iter().sum::<f64>() + light), "ms");
        time(&format!("tick_{scene}_light"), mean(light), "ms");
        for (name, sum) in TICK_PHASES.iter().zip(phases) {
            time(&format!("tick_{scene}_{name}"), mean(sum), "ms");
        }
        for (name, sum) in crate::simulation::WORLD_RULE_STEPS.iter().zip(steps) {
            time(&format!("tick_{scene}_rules_{name}"), mean(sum), "ms");
        }
        println!("STAT tick_{scene} {} mobs", h.entities.mobs.len());
    }
}

/// `--bench`'s streaming pipeline on the worker pool: everything within
/// `rd` of a point generated, lit and meshed.
fn time_stream(dimension: Dimension, x: f64, z: f64, rd: i32) {
    time_loading(dimension, x, z, rd, None);
}

/// The same loading as the game does it: 60 frames a second (or one every
/// `FRAME_MS`) with the app's light budget for each, so what one frame may
/// do limits it too. Also how long the world's part of a frame takes.
fn time_play(x: f64, z: f64, rd: i32) {
    let frame = std::env::var("FRAME_MS").ok().and_then(|ms| ms.parse().ok()).unwrap_or(1000.0 / 60.0);
    time_loading(Dimension::Overworld, x, z, rd, Some(Duration::from_secs_f64(frame / 1e3)));
}

fn time_loading(dimension: Dimension, x: f64, z: f64, rd: i32, frame: Option<Duration>) {
    let generator = Arc::new(Generator::for_dimension(12345, dimension));
    let y = if dimension == Dimension::Nether { 64.0 } else { f64::from(generator.column(x as i32, z as i32).height) };
    let at = glam::DVec3::new(x, y + 2.0, z);
    let mut world = World::new(generator, Default::default(), rd);
    world.set_stream_light_budget(frame.map(|_| Duration::from_millis(2)));
    let t = std::time::Instant::now();
    let mut frames = Vec::new();
    let mut uploads = 0usize;
    let mut meshed = rustc_hash::FxHashSet::default();
    // When everything within 2 and 4 chunks of the player can be drawn.
    let rows = dimension.column_chunks();
    let centre = crate::world::chunk::chunk_of(at.floor().as_ivec3());
    let near = |meshed: &rustc_hash::FxHashSet<IVec3>, r: i32| {
        (-r..=r).all(|dx| {
            (-r..=r)
                .filter(|dz| dx * dx + dz * dz <= r * r)
                .all(|dz| dimension.chunk_rows().all(|y| meshed.contains(&IVec3::new(centre.x + dx, y, centre.z + dz))))
        })
    };
    let mut seen: [(i32, Option<f64>); 2] = [(2, None), (4, None)];
    // `pending_jobs` leaves out biome colour jobs, and a chunk can't mesh
    // until its column has them, so also wait for every chunk in range.
    let done = |world: &World| world.pending_jobs() == 0 && world.chunks_awaiting_mesh() == 0;
    loop {
        let began = std::time::Instant::now();
        world.update(at);
        frames.push(began.elapsed());
        for (pos, mesh) in world.drain_mesh_updates() {
            if mesh.is_none() {
                continue;
            }
            uploads += 1;
            meshed.insert(pos);
        }
        for (r, at) in &mut seen {
            if at.is_none() && meshed.len() >= rows as usize && near(&meshed, *r) {
                *at = Some(t.elapsed().as_secs_f64());
            }
        }
        if done(&world) && uploads > 0 {
            world.update(at);
            for (pos, mesh) in world.drain_mesh_updates() {
                if mesh.is_none() {
                    continue;
                }
                uploads += 1;
                meshed.insert(pos);
            }
            if done(&world) {
                break;
            }
        }
        assert!(
            t.elapsed() < Duration::from_secs(300),
            "{} pending jobs, {} chunks never meshed",
            world.pending_jobs(),
            world.chunks_awaiting_mesh()
        );
        match frame {
            Some(frame) => std::thread::sleep(frame.saturating_sub(began.elapsed())),
            None => std::thread::sleep(Duration::from_micros(200)),
        }
    }
    let kind = if frame.is_some() { "play" } else { "stream" };
    let name = format!("{kind}_{}_{x}_{z}_rd{rd}", dimension.name());
    let detail = format!("s ({} chunks, {} meshed, {uploads} uploads)", world.loaded_chunks(), meshed.len());
    time(&name, t.elapsed().as_secs_f64(), &detail);
    for (r, at) in seen {
        time(&format!("{name}_within_{r}"), at.unwrap_or(f64::NAN), "s");
    }
    if frame.is_some() {
        frames.sort_unstable();
        let ms = |part: f64| frames[((frames.len() - 1) as f64 * part) as usize].as_secs_f64() * 1e3;
        time(
            &format!("{name}_frame_mean"),
            frames.iter().sum::<Duration>().as_secs_f64() * 1e3 / frames.len() as f64,
            "ms",
        );
        time(&format!("{name}_frame_p99"), ms(0.99), &format!("ms (max {:.1})", ms(1.0)));
    }
}

#[test]
#[ignore = "timing for A/B runs"]
fn time_play_rd8() {
    time_play(0.0, 0.0, 8);
}

#[test]
#[ignore = "timing for A/B runs"]
fn time_play_rd12() {
    time_play(0.0, 0.0, 12);
}

#[test]
#[ignore = "timing for A/B runs"]
fn time_play_rd16() {
    time_play(0.0, 0.0, 16);
}

#[test]
#[ignore = "timing for A/B runs"]
fn time_play_hotspot_rd8() {
    time_play(10_400.0, -2_575.0, 8);
}

#[test]
#[ignore = "timing for A/B runs"]
fn time_stream_overworld_rd8() {
    time_stream(Dimension::Overworld, 0.0, 0.0, 8);
}

#[test]
#[ignore = "timing for A/B runs"]
fn time_stream_overworld_rd12() {
    time_stream(Dimension::Overworld, 0.0, 0.0, 12);
}

#[test]
#[ignore = "timing for A/B runs"]
fn time_stream_hotspot_rd8() {
    time_stream(Dimension::Overworld, 10_400.0, -2_575.0, 8);
}

#[test]
#[ignore = "timing for A/B runs"]
fn time_stream_nether_rd8() {
    time_stream(Dimension::Nether, 0.0, 0.0, 8);
}

#[test]
#[ignore = "timing for A/B runs"]
fn time_stream_end_rd8() {
    time_stream(Dimension::End, 0.0, 0.0, 8);
    time_stream(Dimension::End, 1_200.0, 300.0, 8);
}

/// The End's noise caches hold 32×32 Java tiles; view distance 16 maps
/// several live tiles to each slot.
#[test]
#[ignore = "timing for A/B runs"]
fn time_stream_end_rd16() {
    time_stream(Dimension::End, 1_200.0, 300.0, 16);
}
