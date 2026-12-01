//! The ported End terrain against Java 26.3's own End noise router
//! (`tests/fixtures/java/26.3/end_islands.json`, written by
//! `tools/extract_java_end_islands_fixtures.py` from the pinned jar).
use super::{EndNoise, NoiseGrid};
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../tests/fixtures/java/26.3/end_islands.json")).unwrap()
}

fn seeds(v: &Value) -> impl Iterator<Item = (u64, &Value)> {
    v["seeds"].as_object().unwrap().iter().map(|(s, v)| (s.parse::<i64>().unwrap() as u64, v))
}

fn samples(v: &Value) -> impl Iterator<Item = (i32, i32, &str)> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|e| (e[0].as_i64().unwrap() as i32, e[1].as_i64().unwrap() as i32, e[2].as_str().unwrap()))
}

#[test]
fn island_functions_match_javas_floats_bit_for_bit() {
    let f = fixture();
    let mut checked = 0;
    for (seed, v) in seeds(&f) {
        let noise = EndNoise::new(seed);
        for (key, value) in
            [("outer", EndNoise::outer_islands as fn(&EndNoise, i32, i32) -> f32), ("islands", EndNoise::islands)]
        {
            for (x, z, bits) in samples(&v[key]) {
                let want = u32::from_str_radix(bits, 16).unwrap();
                let got = value(&noise, x, z);
                assert_eq!(got.to_bits(), want, "seed {seed} {key} at {x}, {z}: {got} vs {}", f32::from_bits(want));
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 3 * 2 * 961);
}

/// Solid ranges written as the fixture writes them.
fn runs(mask: u128) -> String {
    let mut out = Vec::new();
    let mut y = 0;
    while y < 128 {
        if mask & (1 << y) != 0 {
            let start = y;
            while y < 128 && mask & (1 << y) != 0 {
                y += 1;
            }
            out.push(format!("{start}-{}", y - 1));
        } else {
            y += 1;
        }
    }
    if out.is_empty() { "-".to_string() } else { out.join(",") }
}

#[test]
fn chunk_columns_match_javas_noise_columns() {
    let f = fixture();
    let mut checked = 0;
    let mut solid = 0;
    for (seed, v) in seeds(&f) {
        let noise = EndNoise::new(seed);
        let mut chunks = std::collections::HashMap::new();
        for (x, z, want) in samples(&v["columns"]) {
            let mask = chunks.entry((x >> 4, z >> 4)).or_insert_with(|| noise.chunk(x >> 4, z >> 4));
            let got = runs(mask[((z & 15) * 16 + (x & 15)) as usize]);
            assert_eq!(got, want, "seed {seed} column {x}, {z}");
            checked += 1;
            solid += usize::from(want != "-");
        }
    }
    assert_eq!(checked, 3 * 5 * 256);
    // The chunks hold the central island and outer islands, not only void.
    assert!(solid > checked / 2, "{solid} of {checked}");
}

/// Slots are shared modulo 32, so a hit has to match the whole coordinate,
/// including negative ones, and concurrent callers of one key agree.
#[test]
fn noise_grid_checks_the_whole_coordinate_and_shares_one_value() {
    use glam::IVec2;
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let grid = NoiseGrid::<i32>::new();
    let starts = Barrier::new(4);
    let samples = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                starts.wait();
                let value = grid.get(IVec2::new(5, -7), || {
                    samples.fetch_add(1, Ordering::Relaxed);
                    57
                });
                assert_eq!(value, 57);
            });
        }
    });
    // The slot stays locked while sampling, so the others wait for it.
    assert_eq!(samples.into_inner(), 1);
    assert_eq!(grid.get(IVec2::new(5, -7), || panic!("lost a cached value")), 57);
    // A panicking sample leaves the slot usable.
    let panicked =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| grid.get(IVec2::new(6, 6), || panic!("sample"))));
    assert!(panicked.is_err());
    assert_eq!(grid.get(IVec2::new(6, 6), || 66), 66);
    for (pos, value) in [(IVec2::ZERO, 0), (IVec2::new(32, 0), 1), (IVec2::new(-32, -32), 2), (IVec2::new(0, 32), 3)] {
        assert_eq!(grid.get(pos, || value), value, "{pos} reused another coordinate's slot");
    }
    assert_eq!(grid.get(IVec2::new(-1, -1), || 4), 4);
    assert_eq!(grid.get(IVec2::new(31, 31), || 5), 5);
    assert_eq!(grid.get(IVec2::new(31, 31), || panic!("lost (31, 31)")), 5);
}
