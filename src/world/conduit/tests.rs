use super::*;
use crate::world::World;
use crate::world::overworld_blocks as ob;
use crate::world::terrain::Generator;
use glam::IVec3;
use std::sync::Arc;

/// A flat test column with air well above the ground.
fn world() -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
    w.load_test_column(glam::IVec2::ZERO, 0);
    w
}

/// A conduit at `p` in a 5 × 5 × 5 pool, with `frame` of its 42 frame
/// cells filled with prismarine family blocks.
fn pool(w: &mut World, p: IVec3, frame: usize) {
    for x in -2..=2 {
        for y in -2..=2 {
            for z in -2..=2 {
                w.set_block(p + IVec3::new(x, y, z), Block::WATER);
            }
        }
    }
    let kinds = [ob::PRISMARINE, ob::PRISMARINE_BRICKS, ob::SEA_LANTERN, ob::DARK_PRISMARINE];
    for (i, o) in frame_offsets().take(frame).enumerate() {
        w.set_block(p + o, kinds[i % 4]);
    }
    w.set_block(p, WATERLOGGED);
}

fn run(w: &mut World, from: u64, to: u64) -> Vec<Event> {
    let mut out = Vec::new();
    for t in from..=to {
        w.tick_conduits(t, || 0);
        out.extend(w.take_conduit_events());
    }
    out
}

#[test]
fn the_frame_is_javas_42_cells() {
    let cells: Vec<IVec3> = frame_offsets().collect();
    assert_eq!(cells.len(), 42);
    for c in &cells {
        assert!(c.abs().max_element() == 2, "{c}");
        assert!(c.x == 0 || c.y == 0 || c.z == 0, "{c}");
    }
    let mut sorted = cells.clone();
    sorted.sort_by_key(|c| c.to_array());
    sorted.dedup();
    assert_eq!(sorted.len(), 42);
    // `activeSize / 7 * 16`.
    assert_eq!([16, 20, 21, 28, 35, 41, 42].map(range), [32, 32, 48, 64, 80, 80, 96]);
}

#[test]
fn the_block_matches_java() {
    assert_eq!(CONDUIT.name(), "conduit");
    assert_eq!(WATERLOGGED.base(), CONDUIT);
    assert!(WATERLOGGED.is_waterlogged() && !CONDUIT.is_waterlogged());
    assert_eq!((CONDUIT.emission(), WATERLOGGED.emission()), (15, 15));
    assert_eq!(CONDUIT.hardness(), 3.0);
    assert_eq!(WATERLOGGED.drop(), Some(crate::item::Item::from_block(CONDUIT)));
    assert_eq!(boxes().as_slice(), &[Box16 { min: [5, 5, 5], max: [11, 11, 11] }]);
    // Placed into a water source it holds the water.
    assert_eq!(crate::world::waterlog::carried(Block::WATER, CONDUIT), WATERLOGGED);
    assert_eq!(crate::world::waterlog::carried(Block::AIR, CONDUIT), CONDUIT);
}

#[test]
fn a_full_frame_activates_hunts_and_powers_every_40_ticks() {
    let mut w = world();
    let p = IVec3::new(8, 100, 8);
    pool(&mut w, p, 42);
    let events = run(&mut w, 1, 40);
    assert!(events.contains(&Event::Sound(Cue::Activate, p)));
    assert!(events.contains(&Event::Power { pos: p, range: 96 }));
    assert!(events.contains(&Event::Hunt { pos: p, hunting: true }));
    let c = w.conduit(p).unwrap();
    assert!(c.active && c.hunting && c.frame.len() == 42);
    // Nothing more until the next pulse, but the short ambient.
    let between = run(&mut w, 41, 79);
    assert!(!between.iter().any(|e| matches!(e, Event::Power { .. } | Event::Hunt { .. })));
    let pulse = run(&mut w, 80, 80);
    assert!(pulse.contains(&Event::Sound(Cue::Ambient, p)));
    assert!(pulse.contains(&Event::Power { pos: p, range: 96 }));
    // The cage turned every tick from the pulse that woke it (40 to 80).
    assert_eq!(w.conduit(p).unwrap().rotation, 41.0);
}

#[test]
fn small_frames_and_dry_cores_change_the_conduit() {
    let mut w = world();
    let p = IVec3::new(8, 100, 8);
    pool(&mut w, p, 15);
    assert!(!run(&mut w, 1, 40).iter().any(|e| matches!(e, Event::Power { .. })));
    assert!(!w.conduit(p).unwrap().active);
    pool(&mut w, p, 16);
    let events = run(&mut w, 41, 80);
    assert!(events.contains(&Event::Power { pos: p, range: 32 }));
    assert!(events.contains(&Event::Hunt { pos: p, hunting: false }));
    // A dry cell in the core switches it off.
    w.set_block(p + IVec3::new(1, 1, 1), Block::GLASS);
    let events = run(&mut w, 81, 120);
    assert!(events.contains(&Event::Sound(Cue::Deactivate, p)));
    assert!(!w.conduit(p).unwrap().active);
}

#[test]
fn conduits_save_and_reload() {
    let mut w = world();
    let p = IVec3::new(8, 100, 8);
    pool(&mut w, p, 42);
    let saved = w.conduits_to_string();
    let mut v = world();
    v.load_conduits(&saved);
    assert!(v.conduit(p).is_some());
    // Breaking it forgets the block entity.
    w.set_block(p, Block::WATER);
    assert!(w.conduit(p).is_none());
}

/// R8 (GEN-05e): the target a hunting conduit hurts is saved with it, as
/// Java's `Target`; saves from before it carry none and still load.
#[test]
fn a_conduits_target_survives_a_reload() {
    let mut w = world();
    let p = IVec3::new(8, 100, 8);
    pool(&mut w, p, 42);
    let untargeted = w.conduits_to_string();
    assert!(!untargeted.contains("targets"), "{untargeted}");
    w.set_conduit_target(p, Some(77));
    let saved = w.conduits_to_string();
    let mut v = world();
    v.load_conduits(&saved);
    assert_eq!(v.conduit(p).unwrap().target, Some(77));
    let old = r#"{"version":1,"conduits":[[8,100,8]]}"#;
    let mut u = world();
    u.load_conduits(old);
    assert_eq!(u.conduit(p).map(|c| c.target), Some(None));
    // A target for a conduit the save doesn't list is ignored.
    let mut t = world();
    t.load_conduits(r#"{"version":1,"conduits":[],"targets":[[8,100,8,77]]}"#);
    assert!(t.conduit(p).is_none());
}

/// v1.1 Track 7 (GEN-05e): the wind runs Java's 22 frames of 3 ticks
/// (`wind.png.mcmeta`), frame 0 on the R8c layers and the other 21 of each
/// wind on Track 7's 4480–4731, every frame drawn and each its own, the
/// loop closing.
#[test]
fn the_wind_runs_javas_22_frames() {
    assert_eq!((wind_frame(0), wind_frame(2), wind_frame(3), wind_frame(65), wind_frame(66)), (0, 0, 1, 21, 0));
    assert_eq!(WIND_FRAMES_END, 4732);
    let frame = |vertical: bool, f: u16| -> Vec<[u8; 4]> {
        WIND_USED_TILES
            .iter()
            .map(|&t| wind_layer(vertical, f, t))
            .flat_map(|l| (0..256).map(move |i| (l, i % 16, i / 16)))
            .map(|(l, x, y)| if l >= WIND_FRAMES_TEX { wind_frame_pixel(l, x, y) } else { pixel(l, x, y) })
            .collect()
    };
    let mut layers = std::collections::BTreeSet::new();
    for vertical in [false, true] {
        let frames: Vec<_> = (0..WIND_FRAMES).map(|f| frame(vertical, f)).collect();
        for (f, texels) in frames.iter().enumerate() {
            assert!(texels.iter().any(|p| p[3] >= 128), "frame {f} draws gusts");
            assert!(frames[..f].iter().all(|g| g != texels), "frame {f} repeats an earlier one");
        }
        for f in 0..WIND_FRAMES {
            for &t in &WIND_USED_TILES {
                layers.insert(wind_layer(vertical, f, t));
            }
            // The unused tiles stay frame 0's, which is clear.
            assert_eq!(wind_layer(vertical, f, 0), wind_layer(vertical, 0, 0));
        }
    }
    // Every frame layer of Track 7's range is used once.
    let new: Vec<_> = layers.iter().copied().filter(|&l| l >= WIND_FRAMES_TEX).collect();
    assert_eq!(new, (WIND_FRAMES_TEX..WIND_FRAMES_END).collect::<Vec<_>>());
}
