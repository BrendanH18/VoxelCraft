//! Compare the public block queries with every represented Java 26.4.1 state.
//! See tools/JavaBlockProperties.java for the independent server-side queries.
use std::collections::{BTreeMap, BTreeSet};
use voxelcraft::commands::blocks::{properties, state_java_id, unkept_defaults};
use voxelcraft::world::{
    block::{Block, STATE_CAPACITY},
    gadgets, maps, redstone_blocks, skulls,
};

#[test]
fn block_properties_match_java_for_every_mapped_state() {
    let oracle: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/java/26.4.1/block_properties.json")).unwrap();
    assert_eq!(oracle["state_count"], 37_840);
    let above = oracle["works_above_note_block"].as_array().unwrap();
    assert_eq!(oracle["fields"], serde_json::json!(["map_color", "redstone_conductor", "light_emission"]));
    let mut by_name = BTreeMap::new();
    for group in oracle["groups"].as_array().unwrap() {
        for name in group["blocks"].as_array().unwrap() {
            assert!(by_name.insert(name.as_str().unwrap(), group).is_none());
        }
    }
    assert_eq!(by_name.len(), 1311);
    let mut seen = 0;
    let mut ids = BTreeSet::new();
    for id in 0..STATE_CAPACITY as u16 {
        let b = Block(id);
        let Some(name) = state_java_id(b).filter(|n| !n.contains(':')) else { continue };
        ids.insert(name);
        seen += 1;
        let group = by_name[name];
        let states = group["states"].as_object().unwrap();
        // Only the properties that can affect these answers enter the key.
        let expected = states
            .get("")
            .or_else(|| {
                let mut props = properties(b);
                props.extend(unkept_defaults(b));
                states.iter().find_map(|(key, values)| {
                    key.split(',').all(|s| props.contains(&s.split_once('=').unwrap())).then_some(values)
                })
            })
            .unwrap_or_else(|| panic!("no Java state for {name} #{id} {:?}", properties(b)));
        let ours = serde_json::json!([maps::block_color(b), redstone_blocks::conductor(b), b.emission()]);
        assert_eq!(&ours, expected, "{name} #{id} {:?}", properties(b));

        // Only floor-mounted heads are top instruments. As substrates
        // they give the same harp as air (NoteBlock.setInstrument).
        let top = skulls::note_instrument(b);
        assert_eq!(top.is_some(), above.contains(&group["instrument"]), "{name} #{id}");
        let instrument = match top {
            Some(head) => {
                assert_eq!(gadgets::instrument(b), gadgets::Instrument::Harp, "{name} #{id}");
                head.map_or("custom_head", gadgets::Instrument::java_name)
            }
            None => gadgets::instrument(b).java_name(),
        };
        assert_eq!(instrument, group["instrument"], "{name} #{id}");
    }
    // A lost alias must fail here even if new registrations increased the count.
    let gaps: serde_json::Value = serde_json::from_str(include_str!("fixtures/java/26.3/registry_gaps.json")).unwrap();
    let missing: BTreeSet<_> = by_name.keys().copied().filter(|id| !ids.contains(id)).collect();
    assert_eq!(missing, gaps["blocks"].as_object().unwrap().keys().map(String::as_str).collect());
    assert!(seen >= 18_155, "checked {seen} states of {} blocks", ids.len());
}
