//! Findings of the v1.13 integration review, 2026-12-22. Each test says what
//! should happen.

use super::*;

/// `docs/mods.md`: a block is its id and its `properties`, and those left out
/// have their defaults. A mod can tell a block's states apart and ask for
/// each. `commands::blocks::states_tests` has the whole table against Java's.
#[test]
fn a_blocks_properties_tell_its_states_apart() {
    let mut s = Scene::new("review-properties");
    let pos = json!([8, 70, 8]);
    for (block, shows) in [
        ("sticky_piston[facing=east]", json!({"extended": "false", "facing": "east"})),
        ("dispenser[facing=up]", json!({"facing": "up"})),
        ("hopper[facing=down]", json!({"enabled": "true", "facing": "down"})),
        ("chest[facing=east]", json!({"facing": "east", "type": "single", "waterlogged": "false"})),
        ("observer[facing=up]", json!({"facing": "up", "powered": "false"})),
        ("repeater[delay=3]", json!({"delay": "3", "facing": "north", "locked": "false", "powered": "false"})),
        ("lever[powered=true]", json!({"face": "wall", "facing": "north", "powered": "true"})),
        (
            "redstone_wire[power=15]",
            json!({"power": "15", "north": "none", "south": "none", "east": "none", "west": "none"}),
        ),
        (
            "oak_trapdoor[open=true]",
            json!({"facing": "north", "half": "bottom", "open": "true", "waterlogged": "false"}),
        ),
        ("red_bed[part=head]", json!({"facing": "north", "part": "head"})),
        ("oak_button[powered=true]", json!({"face": "wall", "facing": "north", "powered": "true"})),
        ("ladder[facing=east]", json!({"facing": "east", "waterlogged": "false"})),
        ("wall_torch[facing=east]", json!({"facing": "east"})),
        // The game keeps no arms for a fence.
        ("oak_fence[north=true]", json!({"waterlogged": "false"})),
    ] {
        let air = json!({"op": "world.set_block", "level": HERE, "pos": pos, "block": "air", "mode": "strict"});
        s.ok(air);
        let set = json!({"op": "world.set_block", "level": HERE, "pos": pos, "block": block, "mode": "strict"});
        assert_eq!(s.ok(set), json!(true), "{block}");
        let is = s.ok(json!({"op": "world.block", "level": HERE, "pos": pos}));
        assert_eq!(is["properties"], shows, "{block}");
        // What a mod is told sets the same state again, and finds it.
        let again = json!({"op": "world.state_id", "block": is});
        assert_eq!(s.ok(again), s.ok(json!({"op": "world.state_id", "block": block})), "{block}");
        let find = json!({"op": "world.find_blocks", "level": HERE, "from": [7, 69, 7], "to": [9, 71, 9], "block": is});
        assert_eq!(s.ok(find), json!([pos]), "{block}");
    }
}

/// Fence connections and note instruments are resolved at the block's
/// position, including neighbours outside the search box.
#[test]
fn block_tests_ask_for_what_the_blocks_beside_decide() {
    let mut s = Scene::new("review-beside");
    let set = |x: i32, block: &str| json!({"op": "world.set_block", "level": HERE, "pos": [x, 70, 8], "block": block});
    for (x, block) in [(4, "oak_fence"), (5, "oak_fence"), (8, "oak_fence"), (10, "note_block[instrument=harp]")] {
        s.ok(set(x, block));
    }
    let find = |test: Value| json!({"op": "world.find_blocks", "level": HERE, "from": [0, 70, 0], "to": [15, 70, 15], "block": test});
    assert_eq!(s.ok(find(json!("oak_fence"))), json!([[4, 70, 8], [5, 70, 8], [8, 70, 8]]));
    assert_eq!(s.ok(find(json!("oak_fence[east=true]"))), json!([[4, 70, 8]]));
    assert_eq!(s.ok(find(json!("oak_fence[east=false,west=false]"))), json!([[8, 70, 8]]));
    assert_eq!(s.ok(find(json!(["#minecraft:fences[west=true]", "note_block"]))), json!([[5, 70, 8], [10, 70, 8]]));
    let notes = |instrument: &str| find(json!(format!("note_block[instrument={instrument}]")));
    assert_eq!(s.ok(notes("harp")), json!([[10, 70, 8]]));
    assert_eq!(s.ok(notes("bass")), json!([]));
    let beside =
        |y: i32, block: &str| json!({"op": "world.set_block", "level": HERE, "pos": [10, y, 8], "block": block});
    s.ok(beside(69, "oak_planks"));
    assert_eq!(s.ok(notes("harp")), json!([]));
    assert_eq!(s.ok(notes("bass")), json!([[10, 70, 8]]));
    s.ok(beside(69, "exposed_copper"));
    assert_eq!(s.ok(notes("trumpet_exposed")), json!([[10, 70, 8]]));
    s.ok(beside(71, "creeper_head"));
    assert_eq!(s.ok(notes("trumpet_exposed")), json!([]));
    assert_eq!(s.ok(notes("creeper")), json!([[10, 70, 8]]));
    // A fill asks block by block, and a strict one before it changes any.
    for (mode, filled) in [("replace", 1), ("strict", 2)] {
        for x in 0..3 {
            s.ok(set(x, "oak_fence"));
        }
        let fill = json!({"op": "world.fill", "level": HERE, "from": [0, 70, 8], "to": [2, 70, 8], "block": "air",
            "filter": "oak_fence[west=true]", "mode": mode});
        assert_eq!(s.ok(fill), json!(filled), "{mode}");
        s.ok(json!({"op": "world.fill", "level": HERE, "from": [0, 70, 8], "to": [2, 70, 8], "block": "air"}));
    }
    let fill = json!({"op": "world.fill", "level": HERE, "from": [0, 70, 8], "to": [15, 70, 8], "block": "stone",
        "filter": "oak_fence[east=true]"});
    assert_eq!(s.ok(fill), json!(1));
    assert_eq!((s.block([4, 70, 8]), s.block([5, 70, 8])), ("minecraft:stone".into(), "minecraft:oak_fence".into()));
    s.no(set(4, "oak_fence[east=maybe]"), "does not accept 'maybe' for east property");
    s.no(set(4, "oak_fence[facing=east]"), "does not have property 'facing'");
    s.no(set(4, "water[level=12]"), "does not accept '12' for level property");
}
