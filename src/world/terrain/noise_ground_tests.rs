//! v1.14 Track 15, second review: what the new world types put on the
//! ground stands whole over chunk borders, on the sea and under it.

use glam::{IVec2, IVec3};

use super::java_placed::Stage;
use super::noise_types_tests::{blocks_round, built, chunks_at, of, one, options};
use super::*;
use crate::world::chunk::chunk_of;
use crate::world::jigsaw::Projection;
use crate::world::world_type::WorldKind;

/// `EndCityPieces` builds up from the ground of the start alone: over a
/// valley, a tower and its ship are as whole as over the start's own hill.
#[test]
fn an_end_city_is_whole_in_every_chunk() {
    let g = built(Biome::EndHighlands);
    let tall = |c: &std::sync::Arc<crate::world::end_city::City>| c.bounds.max.y - c.bounds.min.y > 80;
    let cities: Vec<_> =
        g.end_cities_near(IVec2::splat(-1500), IVec2::splat(1500)).into_iter().filter(tall).take(2).collect();
    assert_eq!(cities.len(), 2);
    for city in cities {
        let (lo, hi) = (chunk_of(city.bounds.min), chunk_of(city.bounds.max));
        let (mut whole, mut lost) = (0, 0);
        for (x, z) in (lo.x..=hi.x).flat_map(|x| (lo.z..=hi.z).map(move |z| (x, z))) {
            for c in chunks_at(x, z) {
                let mut own = ChunkData::new_dense(Block::AIR);
                city.paint(&mut own[..], c * CHUNK_SIZE_I);
                let made = g.generate(c);
                for i in (0..CHUNK_VOLUME).filter(|&i| own[i] != Block::AIR) {
                    let (x, y, z) = (i % CHUNK_SIZE, i / CHUNK_SIZE / CHUNK_SIZE, i / CHUNK_SIZE % CHUNK_SIZE);
                    if made.get(x, y, z) == own[i] { whole += 1 } else { lost += 1 }
                }
            }
        }
        assert!(whole > 1000 && lost == 0, "{:?}: {lost} blocks lost of {}", city.bounds, whole + lost);
    }
}

/// A tree on the edge of an Amplified cliff has its whole crown, however far
/// down the next chunk's land lies.
#[test]
fn trees_on_amplified_cliffs_keep_their_crowns() {
    let g = of(WorldKind::Amplified);
    let mut leaves = 0;
    for (x, z) in (-10..10).flat_map(|x| (-10..10).map(move |z| (x, z))) {
        for c in chunks_at(x, z).filter(|c| c.y > 2) {
            let base = c * CHUNK_SIZE_I;
            let made = g.generate(c);
            for (_, trees) in &g.decorations_round(base).surface {
                for (i, change) in trees.changes_in(Stage::Trees, base).filter(|(_, t)| t.now.is_leaves()) {
                    let (x, y, z) = (i % CHUNK_SIZE, i / CHUNK_SIZE / CHUNK_SIZE, i / CHUNK_SIZE % CHUNK_SIZE);
                    assert_ne!(made.get(x, y, z), Block::AIR, "{} at {} is cut off", change.now.name(), change.p);
                    leaves += 1;
                }
            }
        }
    }
    assert!(leaves > 10_000, "{leaves}");
}

/// The ground is brought up to a village's houses (`beard_thin`) as high as
/// Amplified land goes, not only to the 300 of a Default world.
#[test]
fn villages_on_the_highest_land_have_ground_under_them() {
    let g = options(WorldKind::Amplified, true);
    let (mut held, mut open) = (0, 0);
    for at in [IVec2::new(-4304, 9360), IVec2::new(-10144, 11792), IVec2::new(1472, -14672)] {
        let village = g.villages.get(&g, at.div_euclid(IVec2::splat(544))).expect("a village");
        let library = village.library();
        let mut chunks = std::collections::HashMap::new();
        for piece in village.placed.iter().filter(|p| p.ground_y > 303) {
            if library.templates[piece.template as usize].projection != Projection::Rigid {
                continue;
            }
            for (x, z) in (piece.bounds.min.x..=piece.bounds.max.x)
                .flat_map(|x| (piece.bounds.min.z..=piece.bounds.max.z).map(move |z| (x, z)))
            {
                let p = IVec3::new(x, piece.ground_y - 2, z);
                let c = chunk_of(p);
                let l = p - c * CHUNK_SIZE_I;
                let made = chunks.entry(c).or_insert_with(|| g.generate(c));
                match made.get(l.x as usize, l.y as usize, l.z as usize) {
                    Block::AIR => open += 1,
                    _ => held += 1,
                }
            }
        }
    }
    // Track 14 keeps a village's pieces inside the world, so the houses on
    // the very top of this land are fewer than they were.
    assert!(held > 900 && open * 50 < held, "{open} of {} columns hang over air", held + open);
}

/// Under the floor of the sea lies the biome's soil where the water is
/// shallow (`under_floor`, `not_under_deep_water`) and bare rock where it is
/// deep: Java's last rule is one block of gravel, no more.
#[test]
fn the_deep_sea_floor_is_one_block_of_gravel() {
    let g = one(Biome::Plains);
    let mut land = Carved::new(&g);
    let (mut deep, mut shallow) = ([0; 3], [0; 3]);
    for (x, z) in (-12..12).flat_map(|x| (-12..12).map(move |z| (x * 4, z * 4))) {
        let columns = g.terrain_columns(IVec2::new(x, z));
        for (lx, lz) in [(4, 4), (20, 9), (11, 27)] {
            let floor = columns.at(lx, lz).height;
            let seen = match floor {
                ..=44 => &mut deep,
                56..=61 => &mut shallow,
                _ => continue,
            };
            let mut at = |y: i32| {
                let column = IVec3::new(x * CHUNK_SIZE_I + lx as i32, y, z * CHUNK_SIZE_I + lz as i32);
                land.block(column)
            };
            let (top, under) = (at(floor), at(floor - 1));
            seen[0] += 1;
            seen[1] += i32::from(top == Block::GRAVEL);
            seen[2] += i32::from(under == Block::DIRT);
        }
    }
    assert!(deep[0] > 100 && shallow[0] > 100);
    assert_eq!((deep[1], deep[2]), (deep[0], 0), "gravel on rock");
    // Soil one block deep is rare; the rest have dirt on dirt.
    assert!(shallow[1] == 0 && shallow[2] > shallow[0] * 9 / 10, "dirt on dirt: {shallow:?}");
}

/// `village_plains` and `pillager_outpost` start on `WORLD_SURFACE_WG`, the
/// top of the sea over water, and ask for no dry ground: in a world of many
/// biomes none starts in an ocean, but a sea of plains has them.
#[test]
fn villages_and_outposts_stand_on_a_sea_of_their_biome() {
    let regions = || (-4..4).flat_map(|x| (-4..4).map(move |z| IVec2::new(x, z)));
    let g = built(Biome::Plains);
    let villages: Vec<_> = regions().filter_map(|r| g.villages.get(&g, r)).collect();
    assert_eq!(villages.len(), 64, "every region has its village");
    let depth = |at: IVec3| SEA_LEVEL - g.column(at.x, at.z).height;
    let at_sea: Vec<_> = villages.iter().filter(|v| depth(v.center) > 8).collect();
    assert!(at_sea.len() > 5, "{} at sea", at_sea.len());
    // Its town centre is on the sea and its streets are planks there
    // (`street_plains`: a path over water).
    let c = chunk_of(at_sea[0].center);
    let mut seen = std::collections::BTreeMap::new();
    for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (c.x + x, c.z + z))) {
        for c in chunks_at(x, z) {
            g.generate(c).for_each_block(|b| *seen.entry(b.name()).or_insert(0) += 1);
        }
    }
    assert!(seen.get("oak planks").is_some_and(|&n| n > 50), "{:?}: {seen:?}", at_sea[0].center);
    assert_eq!(g.villages.nearest(&g, at_sea[0].center), Some(at_sea[0].center.with_y(SEA_LEVEL)));

    // One start in five has an outpost, whatever is under it. No village
    // stands in the peaks to keep them away.
    let peaks = built(Biome::FrozenPeaks);
    let kind = crate::world::temples::Kind::Outpost;
    let outposts: std::collections::BTreeSet<_> = (-4..4)
        .flat_map(|x| (-4..4).map(move |z| IVec2::new(x, z) * 800))
        .filter_map(|from| peaks.temples.nearest(&peaks, kind, from, 1600))
        .map(|at| at.to_array())
        .collect();
    let wet = outposts.iter().filter(|&&at| peaks.column(at[0], at[2]).height < SEA_LEVEL - 8).count();
    assert!(wet > 0, "none of {} at sea", outposts.len());
}

/// Java's `ice_caves` is the one biome of the Overworld without
/// `glow_lichen` and `underwater_magma` in its list.
#[test]
fn ice_caves_alone_have_neither_lichen_nor_magma() {
    for (biome, has) in [(Biome::IceCaves, false), (Biome::DripstoneCaves, true)] {
        let seen = blocks_round(&one(biome), 7);
        for name in ["glow lichen", "magma block"] {
            assert_eq!(seen.contains(name), has, "{name} in {biome:?}");
        }
    }
}
