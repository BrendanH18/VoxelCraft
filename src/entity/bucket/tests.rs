use super::*;
use crate::content::fish_variant::SalmonSize;
use crate::inventory::{stack_from_str, stack_to_string};
use crate::loot_data::function::set_components;
use crate::world::block::Block;
use glam::DVec3;
use serde_json::json;

fn reload(stack: Stack) -> Stack {
    stack_from_str(&stack_to_string(Some(stack))).unwrap().unwrap()
}

fn release(stack: Stack) -> Mob {
    let mut entities = Entities::new(8);
    assert!(entities.release_water_creature(stack, DVec3::ZERO) || entities.release_sulfur_cube(stack, DVec3::ZERO));
    entities.mobs.pop().unwrap()
}

#[test]
fn packed_only_buckets_keep_their_payload_even_with_unrelated_components() {
    let mut axolotl = crate::agent::item_argument::parse("axolotl_bucket[custom_data={plot:7}]").unwrap();
    axolotl.entity_data = 1 | 4 << 1 | 375 << 9 | 9 << 24 | 1 << 31;
    let mut tadpole = Stack::new(Item::TADPOLE_BUCKET, 1);
    tadpole.entity_data = 1 | 2345 << 1 | 150 << 16 | 1 << 26;
    let mut cube = Stack::new(sulfur_cube::BUCKET, 1);
    let stone = Stack::new(Block::STONE, 1);
    cube.entity_data = 3 | 625 << 2 | (u32::from(stone.item.0) + 1) << 13;
    for old in [axolotl, tadpole, cube] {
        assert_eq!(stack_from_tag(&stack_tag(&reload(old))), Some(old));
    }
    let m = release(reload(axolotl));
    assert_eq!((m.health, m.age, m.age_locked), (3.75, -1800, true));
    assert_eq!(m.aquatic.unwrap().variant, 4);
    assert_eq!(m.custom_data.unwrap().int("plot"), Some(7));
    let m = release(reload(tadpole));
    let t = m.frog.unwrap();
    assert_eq!((m.health, t.age, t.age_locked), (1.5, 2345, true));
    let m = release(reload(cube));
    assert_eq!((m.health, m.age_locked, m.sulfur_body()), (6.25, true, Some(&stone)));
}

#[test]
fn mixed_buckets_drop_obsolete_values_before_a_command_or_item_modifier_can_expose_them() {
    let mut mixed = crate::agent::item_argument::parse(
        "axolotl_bucket[custom_data={plot:8},bucket_entity_data={Health:2.125f,Age:-23,AgeLocked:true}]",
    )
    .unwrap();
    mixed.entity_data = 1 | 3 << 1 | 275 << 9 | 120 << 24 | 1 << 31;
    let tag = stack_tag(&mixed);
    let components = tag.compound("components").unwrap();
    assert_eq!(components.string("minecraft:axolotl/variant"), Some("cyan"));
    let custom = components.compound("minecraft:custom_data").unwrap();
    assert_eq!(custom.int("plot"), Some(8));
    assert!(!custom.contains("voxelcraft"));
    let upgraded = reload(mixed);
    assert_eq!(stack_from_tag(&tag), Some(upgraded));
    assert_eq!(upgraded.entity_data, 0);
    let m = release(upgraded);
    assert_eq!((m.health, m.age, m.age_locked), (2.125, -23, true));
    let patch = json!({"!minecraft:axolotl/variant": {}});
    let plain = set_components(&mixed, patch.as_object().unwrap()).unwrap();
    let m = release(reload(plain));
    assert_eq!(m.aquatic.unwrap().variant, 0);
    assert_eq!((m.health, m.age, m.age_locked), (2.125, -23, true));
    let patch = json!({"!minecraft:bucket_entity_data": {}});
    for stack in [mixed, upgraded] {
        let edited = set_components(&stack, patch.as_object().unwrap()).unwrap();
        assert_eq!(with_extra(stack, |e| e.bucket_entity_data = None), edited);
        let m = release(reload(edited));
        assert_eq!((m.health, m.age, m.age_locked), (m.max_health(), 0, false));
        assert_eq!(m.aquatic.unwrap().variant, 3);
        assert_eq!(m.custom_data.unwrap().int("plot"), Some(8));
    }
}

#[test]
fn adding_bucket_data_to_a_packed_bucket_upgrades_it_at_the_edit() {
    let mut old = Stack::new(Item::AXOLOTL_BUCKET, 1);
    old.entity_data = 1 | 4 << 1 | 375 << 9 | 9 << 24 | 1 << 31;
    let patch = json!({"minecraft:bucket_entity_data": {"Health": 6.5}});
    let edited = set_components(&old, patch.as_object().unwrap()).unwrap();
    assert_eq!(edited.entity_data, 0);
    assert_eq!(reload(edited), edited);
    let m = release(edited);
    assert_eq!((m.health, m.age, m.age_locked), (6.5, 0, false));
    assert_eq!(m.aquatic.unwrap().variant, 4);
}

#[test]
fn a_mixed_cube_with_only_swallowed_content_left_has_no_packed_health_lock_or_spare_block() {
    let mut cube = crate::agent::item_argument::parse("sulfur_cube_bucket[sulfur_cube_content=stone]").unwrap();
    cube.entity_data = 3 | 150 << 2 | (u32::from(Item::from_block(Block::TNT).0) + 1) << 13;
    for stack in [cube, reload(cube)] {
        let m = release(stack);
        assert_eq!((m.health, m.age_locked), (m.max_health(), false));
        assert_eq!(m.sulfur_body(), Some(&Stack::new(Block::STONE, 1)));
        let patch = json!({"!sulfur_cube_content": {}});
        let edited = set_components(&stack, patch.as_object().unwrap()).unwrap();
        assert_eq!(reload(edited), Stack::new(sulfur_cube::BUCKET, 1));
    }
}

#[test]
fn sizes_and_tropical_fish_colours_are_independent_of_bucket_and_custom_data() {
    for (kind, look) in [(MobKind::Salmon, "large"), (MobKind::TropicalFish, "betty:light_blue:black")] {
        let mut entities = Entities::new(31);
        entities.spawn(kind, DVec3::ZERO);
        let m = &mut entities.mobs[0];
        assert!(aquatic::variant::dress(m, look));
        m.health = 1.5;
        let bucket = entities.take_bucketed(0, aquatic::bucket_item(kind).unwrap());
        assert_eq!(bucket.entity_data, 0);
        let tag = stack_tag(&bucket);
        assert!(!tag.compound("components").unwrap().contains("minecraft:custom_data"));
        assert_eq!(stack_from_tag(&tag), Some(bucket));
        let patch = json!({"!bucket_entity_data": {}, "!custom_data": {}});
        let edited = reload(set_components(&bucket, patch.as_object().unwrap()).unwrap());
        assert_eq!(with_extra(bucket, crate::inventory::extra::Extra::keep_looks), edited);
        let m = release(edited);
        assert_eq!(m.health, m.max_health());
        let a = m.aquatic.unwrap();
        if kind == MobKind::Salmon {
            assert_eq!(a.salmon_size(), SalmonSize::Large);
        } else {
            assert_eq!(a.tropical_fish().describe(), ["Betty", "Light Blue, Black"]);
            assert_eq!(aquatic::variant::bucket_lines(&edited), ["Betty", "Light Blue, Black"]);
        }
    }
}

#[test]
fn command_import_recovers_only_the_missing_parts_of_a_packed_tropical_fish() {
    // v1.14 packed betty (10), light blue (3) and black (15) around
    // the health field. A typed base colour wins over that old value.
    let mut old = Stack::new(Item::TROPICAL_FISH_BUCKET, 1);
    old.entity_data = 1 | 0x3f << 1 | 125 << 9 | 10 << 24 | 1 << 28;
    let mut tag = stack_tag(&old);
    let Some(Tag::Compound(components)) = tag.get_mut("components") else { panic!() };
    components.put("minecraft:bucket_entity_data", Tag::Compound(Compound::new()));
    components.put("minecraft:tropical_fish/base_color", Tag::string("pink"));
    let upgraded = stack_from_tag(&tag).unwrap();
    assert_eq!(upgraded.entity_data, 0);
    let expected = crate::agent::item_argument::parse(
        "tropical_fish_bucket[tropical_fish/pattern=betty,tropical_fish/base_color=pink,tropical_fish/pattern_color=black]",
    )
    .unwrap();
    let edited = with_extra(upgraded, |e| e.bucket_entity_data = None);
    assert_eq!(reload(edited), expected);
    assert_eq!(aquatic::variant::bucket_lines(&edited), ["Betty", "Pink, Black"]);
    let m = release(edited);
    assert_eq!(m.health, m.max_health());
    assert_eq!(m.aquatic.unwrap().tropical_fish().describe(), ["Betty", "Pink, Black"]);
}
