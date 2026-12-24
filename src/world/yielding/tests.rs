//! What gives way to fluids and falling blocks, against Java 26.4.1.
use super::{free, gives_way};
use crate::commands::blocks::{properties, state_java_id};
use crate::physics::{CollisionContext, test_util::Grid};
use crate::world::block::{Block, STATE_CAPACITY};
use glam::{DVec3, IVec3};
use std::collections::HashMap;

/// One group of the fixture: which properties decide, and Java's answers.
type States = Vec<(Vec<(String, String)>, Vec<String>)>;

/// `tools/JavaFluidsAndFalls.java`'s answers, by block.
fn java() -> HashMap<String, States> {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/java/26.4.1/fluids_and_falls.json")).unwrap();
    let mut out = HashMap::new();
    for group in fixture["groups"].as_array().unwrap() {
        let states: States = group["states"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(key, facts)| {
                let pairs = key.split(',').filter_map(|p| p.split_once('='));
                (
                    pairs.map(|(k, v)| (k.to_owned(), v.to_owned())).collect(),
                    facts.as_str().unwrap().split(", ").filter(|f| !f.is_empty()).map(str::to_owned).collect(),
                )
            })
            .collect();
        for block in group["blocks"].as_array().unwrap() {
            out.insert(block.as_str().unwrap().to_owned(), states.clone());
        }
    }
    out
}

/// Java's answers for `b`. A property the game works out from the blocks
/// beside it is as it is with none there: its default.
fn facts(java: &HashMap<String, States>, b: Block) -> Option<&[String]> {
    let states = &java[state_java_id(b)?];
    let ours = properties(b);
    let defaults = crate::commands::blocks::unkept_defaults(b);
    let value = |key: &str| {
        ours.iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| *v)
            .or_else(|| defaults.iter().find(|(k, _)| *k == key).map(|(_, v)| *v))
    };
    let hit = states.iter().find(|(pairs, _)| pairs.iter().all(|(k, v)| value(k) == Some(v.as_str())));
    Some(&hit.unwrap_or_else(|| panic!("{} {ours:?}", state_java_id(b).unwrap())).1)
}

#[test]
fn every_state_gives_way_as_javas_does() {
    let java = java();
    let mut wrong: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    let mut seen = 0;
    for id in 0..STATE_CAPACITY {
        let b = Block(id as u16);
        if crate::mods::content::owns_state(b.0) {
            continue;
        }
        let Some(java) = facts(&java, b) else { continue };
        let name = state_java_id(b).unwrap();
        if name == "moving_piston" {
            continue;
        }
        seen += 1;
        let has = |fact: &str| java.iter().any(|f| f == fact);
        let mut check = |what: String, ours: String, theirs: String| {
            if ours != theirs {
                wrong
                    .entry(format!("{what}: {name} {ours}, not {theirs}"))
                    .or_default()
                    .push(format!("{id}{:?}", properties(b)));
            }
        };
        let mut world = Grid::flat(-20);
        world.set(IVec3::ZERO, b);
        let get = |p: IVec3| crate::physics::BlockSource::block(&world, p);
        let washed = b != Block::AIR && !b.is_fluid() && crate::world::fluid::holds_flow(b);
        check("washed".into(), washed.to_string(), has("washed").to_string());
        if has("washed") {
            for (side, d) in [
                ("down", IVec3::NEG_Y),
                ("north", IVec3::NEG_Z),
                ("south", IVec3::Z),
                ("west", IVec3::NEG_X),
                ("east", IVec3::X),
            ] {
                let (into, out) = (
                    crate::world::waterlog::flow_passes(get, -d, d),
                    crate::world::waterlog::flow_passes(get, IVec3::ZERO, d),
                );
                check(format!("in {side}"), into.to_string(), (!has(&format!("closed in {side}"))).to_string());
                check(format!("out {side}"), out.to_string(), (!has(&format!("closed out {side}"))).to_string());
            }
        }
        // A double slab is a container that refuses water in every state; the
        // game leaves it out.
        if !properties(b).contains(&("type", "double")) {
            let ours = crate::world::waterlog::liquid_container(b);
            check("container".into(), ours.to_string(), has("container").to_string());
        }
        check("bucket".into(), b.fluid_replaceable().to_string(), has("bucket").to_string());
        check("free".into(), free(b).to_string(), has("free").to_string());
        check("gives way".into(), gives_way(b).to_string(), has("gives_way").to_string());
        // Whether a block falling on `b` rests in its cell, where only what
        // gives way lets it stay, or in the one above. One without a shape
        // is fallen through to the floor of the cell. Nothing can fall on
        // what hangs from a ceiling.
        if properties(b).contains(&("facing", "down")) && (name.contains("amethyst") || name == "ice_crystal") {
            continue;
        }
        let context = CollisionContext { falling_block: true, ..CollisionContext::entity(8.0, 0.0, false) };
        let mut top = 0.0f64;
        crate::world::falling::boxes(&world, IVec3::ZERO, b, context, |lo: DVec3, hi: DVec3| {
            if lo.x < 0.99 && hi.x > 0.01 && lo.z < 0.99 && hi.z > 0.01 {
                top = top.max(hi.y);
            }
        });
        let rest = |top: f64| if top < 1.0 { "in it" } else { "on it" }.to_owned();
        let javas = java.iter().find_map(|f| f.strip_prefix("rest ")).map_or(0.0, |t| t.parse::<f64>().unwrap() / 16.0);
        check("rests".into(), rest(top), rest(javas));
    }
    let lines: Vec<String> = wrong.iter().map(|(k, v)| format!("{k} ({}) {}", v.len(), v[0])).collect();
    assert!(wrong.is_empty(), "of {seen}:\n{}", lines.join("\n"));
}
