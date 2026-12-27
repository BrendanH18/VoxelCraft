//! v1.13 Track 14: the table of block states against Java 26.4.1's own
//! (`tests/fixtures/java/26.4.1/block_states.json`).

use std::collections::BTreeMap;

use serde_json::Value;

use super::states::{self, Asked};
use super::*;
use crate::world::block::STATE_CAPACITY;

/// Every state of the game's that is a state of one of Java's blocks, with
/// that block's id.
fn all() -> impl Iterator<Item = (Block, &'static str)> {
    let own = |b: &Block| crate::mods::content::owns_state(b.0);
    let blocks = (0..STATE_CAPACITY as u16).map(Block).filter(move |b| !own(b));
    blocks.filter_map(|b| Some((b, state_java_id(b)?)))
}

fn text(properties: &[(&str, &str)]) -> String {
    properties.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(",")
}

fn parse(text: &str) -> Result<Block, String> {
    BlockArg::parse(&mut Reader::new(text, &[])).map(|b| b.0).map_err(|e| e.message)
}

#[test]
fn note_predicates_use_the_instrument_at_the_block() {
    use crate::world::{gadgets, skulls};
    let b = gadgets::note(17, false);
    let predicate = BlockTest::parse(&mut Reader::new("note_block[instrument=basedrum,note=17]", &[])).unwrap();
    assert_eq!(predicate.answer(b), Answer::AskNeighbours);
    for (above, expected) in [
        (Block::AIR, "basedrum"),
        (skulls::item_block(skulls::Kind::Skeleton), "skeleton"),
        (skulls::item_block(skulls::Kind::Player), "custom_head"),
        (skulls::wall(skulls::Kind::Player, world::block::Facing::East), "basedrum"),
    ] {
        let beside = |d| if d == IVec3::Y { above } else { Block::OBSIDIAN };
        assert_eq!(predicate.matches_at(b, &beside), expected == "basedrum");
        assert!(properties_at(b, &beside).contains(&("instrument", expected.into())));
    }
}

/// Each property a state is said to keep is one Java's block has, with a
/// value it can have.
#[test]
fn every_property_and_value_is_one_of_javas() {
    let wrong = states::build().1;
    assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
    let unknown: Vec<_> = all().filter(|(_, id)| Asked::new(id).is_none()).collect();
    assert!(unknown.is_empty(), "{unknown:?}");
}

/// The blocks with states that Java has no property for, each with how many
/// of them look alike and why there are more than one.
const ALIKE: [(&str, usize, &str); 3] = [
    ("cartography_table", 4, "the game turns it to face the player; Java's has no `facing`"),
    ("fletching_table", 4, "the game turns it to face the player; Java's has no `facing`"),
    ("tall_dry_grass", 2, "generation still puts the upper half it had above it, a cell that shows nothing"),
];

/// No two states of a block are named the same, but for [`ALIKE`]'s.
#[test]
fn a_blocks_states_have_different_properties() {
    let mut seen: BTreeMap<(&str, String), Vec<Block>> = BTreeMap::new();
    for (b, id) in all() {
        seen.entry((id, text(&properties(b)))).or_default().push(b);
    }
    let alike: Vec<String> = seen
        .iter()
        .filter(|(_, states)| states.len() > 1)
        .filter(|((id, _), states)| !ALIKE.iter().any(|(known, n, _)| known == id && *n == states.len()))
        .map(|((id, p), states)| {
            let states: Vec<_> = states.iter().map(|b| format!("{} {}", b.0, b.name())).collect();
            format!("{id}[{p}]: {}", states.join(", "))
        })
        .collect();
    assert!(alike.is_empty(), "{}:\n{}", alike.len(), alike.join("\n"));
    for (id, n, why) in ALIKE {
        // Nothing of the block's is hidden by the exception.
        assert!(states::java_properties(id).is_empty() && seen[&(id, String::new())].len() == n, "{id}: {why}");
    }
    let blocks: std::collections::BTreeSet<_> = all().map(|(_, id)| id).collect();
    println!("{} states of {} blocks", all().count(), blocks.len());
}

/// Blocks of Java's whose default state the game hasn't got, and what stands
/// for it.
const NOT_DEFAULT: [(&str, &str); 6] = [
    // The game has these only as another block.
    ("cave_air", "air"),
    ("void_air", "air"),
    // Java's default is on no side at all, which is never in a world.
    ("glow_lichen", "glow_lichen[down=true]"),
    ("resin_clump", "resin_clump[down=true]"),
    ("sculk_vein", "sculk_vein[down=true]"),
    ("vine", "vine[south=true]"),
];

/// A block without properties is Java's default state.
#[test]
fn a_block_without_properties_is_javas_default_state() {
    let gaps: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/java/26.3/registry_gaps.json")).unwrap();
    let mut wrong = Vec::new();
    for id in states::java_blocks() {
        let Ok(b) = parse(id) else {
            if gaps["blocks"].get(id).is_none() {
                wrong.push(format!("{id}: the game doesn't have it"));
            }
            continue;
        };
        if let Some((_, stands)) = NOT_DEFAULT.iter().find(|(known, _)| *known == id) {
            assert_eq!(parse(stands), Ok(b), "{id}");
            continue;
        }
        let default = states::java_default(id);
        let differs: Vec<_> = properties(b).into_iter().filter(|p| !default.contains(p)).collect();
        if state_java_id(b) != Some(id) || !differs.is_empty() {
            wrong.push(format!("{id}: {} {} {differs:?}", b.0, java_id(b)));
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

/// States that keep fewer properties than their block's others: from older
/// saves, beds without `facing` and a portal and a bone block without `axis`,
/// and redstone dust whose sides the blocks beside it decide (only a dot keeps
/// them). What they keep may name one that keeps more.
fn keeps_less(b: Block) -> bool {
    matches!(b.0, 98 | 99 | 592..=623 | 104 | 1581 | 1100..=1115)
}

/// Every state is what its whole name says, whichever state of its block a
/// property is changed on.
#[test]
fn with_property_gives_the_state_that_has_it() {
    let mut by_name: BTreeMap<(&str, String), Block> = BTreeMap::new();
    for (b, id) in all() {
        by_name.entry((id, text(&properties(b)))).or_insert(b);
    }
    let mut wrong = Vec::new();
    let (mut found, mut kept, mut refused) = (0, 0, 0);
    for (b, id) in all() {
        let has = properties(b);
        let holds = |to: Block, asked: &[_]| {
            let to = properties(to);
            asked.iter().all(|p| to.contains(p))
        };
        let named = parse(&format!("{id}[{}]", text(&has)));
        let right = match &named {
            Ok(to) if keeps_less(b) => holds(*to, &has),
            _ => named == Ok(by_name[&(id, text(&has))]),
        };
        if !right {
            wrong.push(format!("{} {id}[{}]: {:?}", b.0, text(&has), named));
        }
        for (key, values) in states::java_properties(id) {
            for &value in values {
                let mut asked = has.clone();
                let keeps = match asked.iter_mut().find(|(k, _)| *k == key) {
                    Some(pair) => {
                        pair.1 = value;
                        true
                    }
                    None => false,
                };
                let to = with_property(b, key, value);
                let right = match by_name.get(&(id, text(&asked))) {
                    _ if keeps_less(b) => to.is_some_and(|to| holds(to, &asked)),
                    Some(&there) if keeps && keeps_less(there) => to.is_some_and(|to| holds(to, &asked)),
                    Some(&there) if keeps => {
                        found += 1;
                        to == Some(there)
                    }
                    // A natural leaf stands for every distance but 7.
                    None if keeps && key == "distance" => to.and_then(|to| property(to, key)) == Some("6"),
                    // A state that doesn't keep it stays, or becomes one that does.
                    _ if !keeps => {
                        kept += 1;
                        to.is_some_and(|to| to == b || property(to, key) == Some(value))
                    }
                    // Another state of the block that keeps other properties
                    // (a door's halves, dust that isn't a dot), or none.
                    _ => {
                        refused += usize::from(to.is_none());
                        to.is_none_or(|to| property(to, key) == Some(value) || keeps_less(to))
                    }
                };
                if !right {
                    wrong.push(format!("{} {id}[{}] with {key}={value}: {to:?}", b.0, text(&has)));
                }
            }
        }
        assert_eq!(with_property(b, "no_such_property", "true"), None);
    }
    println!("{found} changes to a state that has it, {kept} the game doesn't keep, {refused} refused");
    wrong.truncate(60);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn property(b: Block, key: &str) -> Option<&'static str> {
    properties(b).into_iter().find_map(|(k, v)| (k == key).then_some(v))
}

/// `/setblock` takes every property and value Java's block has, but for those
/// of a property the game keeps that none of its states has.
#[test]
fn every_property_of_javas_is_accepted() {
    let mut refused: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut unkept: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for id in states::java_blocks().into_iter().filter(|id| Asked::new(id).is_some()) {
        for (key, values) in states::java_properties(id) {
            let set = |value: &&str| parse(&format!("{id}[{key}={value}]")).is_ok_and(|b| property(b, key).is_some());
            if !values.iter().any(set) {
                unkept.entry(key).or_default().push(id);
            }
            for value in values {
                match parse(&format!("{id}[{key}={value}]")) {
                    Ok(b) => {
                        let near = key == "distance" && *value != "7" && property(b, key) == Some("6");
                        assert!(near || property(b, key).is_none_or(|v| v == *value), "{id}[{key}={value}]: {b:?}");
                    }
                    Err(e) => {
                        let says = format!("Block minecraft:{id} does not accept '{value}' for {key} property");
                        assert_eq!(e, says);
                        refused.entry(id).or_default().push(format!("{key}={value}"));
                    }
                }
                assert!(BlockTest::parse(&mut Reader::new(&format!("{id}[{key}={value}]"), &[])).is_ok());
            }
            let says = format!("Block minecraft:{id} does not accept 'nonsense' for {key} property");
            assert_eq!(parse(&format!("{id}[{key}=nonsense]")), Err(says));
        }
        let says = format!("Block minecraft:{id} does not have property 'nonsense'");
        assert_eq!(parse(&format!("{id}[nonsense=true]")), Err(says));
    }
    // What the record's list of these is made from.
    for (key, ids) in unkept {
        println!("the game keeps no {key} for {}: {}", ids.len(), ids.join(" "));
    }
    let refused: Vec<_> = refused.into_iter().map(|(id, all)| format!("{id}: {}", all.join(" "))).collect();
    assert_eq!(refused, REFUSED, "{}", refused.join("\n"));
    // On another side, what hangs there needn't be on its first.
    for (block, first) in [("vine", "south"), ("glow_lichen", "down"), ("sculk_vein", "down"), ("resin_clump", "down")]
    {
        let b = parse(&format!("{block}[{first}=false,north=true]")).unwrap();
        assert_eq!((property(b, first), property(b, "north")), (Some("false"), Some("true")), "{block}");
    }
}

/// The values the game has no state for, of properties it keeps. What hangs
/// on a side is on one at least, and a falling fluid is always whole (8).
const REFUSED: &[&str] = &[
    "glow_lichen: down=false",
    "lava: level=9 level=10 level=11 level=12 level=13 level=14 level=15",
    "resin_clump: down=false",
    "sculk_vein: down=false",
    "vine: south=false",
    "water: level=9 level=10 level=11 level=12 level=13 level=14 level=15",
];

/// v1.14: what a natural leaf shows puts the same leaf back, not one that is
/// about to decay, whether its distance was worked out or not.
#[test]
fn a_natural_leaf_reads_back_as_itself() {
    use crate::world::growth_states::{LEAVES, Leaf, leaf, with_leaf};
    let read = |b: Block, shown: &[(&'static str, String)]| {
        let shown: Vec<_> = shown.iter().map(|(k, v)| format!("{k}={v}")).collect();
        parse(&format!("{}[{}]", java_id(b), shown.join(",")))
    };
    for b in LEAVES.map(Block).into_iter().flat_map(|b| [b, b.with_water(true)]) {
        assert_eq!(leaf(b), Some(Leaf::Natural));
        assert_eq!(parse(&format!("{}[{}]", java_id(b), text(&properties(b)))), Ok(b), "{}", b.0);
        let cut_off = with_leaf(b, Leaf::CutOff);
        assert_eq!(property(cut_off, "distance"), Some("7"));
        assert_eq!(with_property(b, "distance", "7"), Some(cut_off));
        assert_eq!(with_property(cut_off, "distance", "3"), Some(b));
        // Three leaves to a log, one of them placed; none; right beside it.
        let row = |log: i32| {
            move |d: IVec3| match (d.x, d.y, d.z) {
                (x, 0, 0) if x == log => Block::LOG,
                (2, 0, 0) => with_leaf(b, Leaf::Persistent),
                (0..=9, 0, 0) => b,
                _ => Block::AIR,
            }
        };
        for (log, distance) in [(3, "3"), (6, "6"), (9, "6"), (1, "1")] {
            let shown = properties_at(b, &row(log));
            let at: Vec<_> = shown.iter().filter(|(k, _)| *k == "distance").map(|(_, v)| v.as_str()).collect();
            assert_eq!(at, [distance], "a log {log} away");
            assert_eq!(read(b, &shown), Ok(b));
        }
    }
}
