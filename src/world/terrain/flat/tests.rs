//! Tests of Superflat land.

use std::sync::Arc;

use super::*;
use crate::world::terrain::Generation;
use crate::world::world_type::{WorldKind, flat as presets};

fn generator(seed: u64, settings: FlatSettings) -> Generator {
    let options = Arc::new(WorldOptions::new(WorldKind::Flat(settings)));
    Generator::with_options(seed, Dimension::Overworld, Generation::LATEST, options)
}

#[test]
fn probe() {
    use crate::commands::locate::{Locate, search};
    for p in presets::presets() {
        let g = generator(12345, p.settings.clone());
        let t = std::time::Instant::now();
        println!("== {} spawn {:?} in {:?}", p.id, g.find_spawn(), t.elapsed());
        let flat = g.flat.as_ref().unwrap();
        println!(
            "   ground {} surface {} late {:?} early {} late features {} freezes {}",
            flat.ground,
            flat.surface,
            flat.late,
            flat.early_features.len(),
            flat.late_features.len(),
            flat.freezes
        );
        for s in [
            "village",
            "stronghold",
            "mineshaft",
            "pillager_outpost",
            "ruined_portal",
            "desert_pyramid",
            "igloo",
            "shipwreck",
            "monument",
            "ocean_ruin_warm",
            "ocean_ruin_cold",
            "buried_treasure",
            "trail_ruins",
            "ancient_city",
            "trial_chambers",
            "mansion",
            "jungle_temple",
            "swamp_hut",
            "abandoned_camp",
        ] {
            let t = std::time::Instant::now();
            if let Some(at) = search(&g, Dimension::Overworld, IVec3::ZERO, &Locate::Structure(s.into())) {
                println!("   {s} {at} in {:?}", t.elapsed());
            }
        }
        let t = std::time::Instant::now();
        let mut counts: std::collections::BTreeMap<String, usize> = Default::default();
        let mut ticks = 0;
        for cz in 10..14 {
            for cx in 10..14 {
                for cy in Dimension::Overworld.chunk_rows() {
                    let c = g.generate(IVec3::new(cx, cy, cz));
                    ticks += g.flat_ticks(IVec3::new(cx, cy, cz)).len();
                    for i in 0..CHUNK_VOLUME {
                        let b = c.get(i % 32, i / 1024, i / 32 % 32);
                        if b != Block::AIR {
                            *counts.entry(crate::content::mining::reference_name(b.base()).to_owned()).or_default() +=
                                1;
                        }
                    }
                }
            }
        }
        println!("   16 columns in {:?} ticks {ticks}: {counts:?}", t.elapsed());
    }
}
