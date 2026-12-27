//! Java 26.4.1's ItemParser reads each component with TagParser over NbtOps.
//! Check the resulting tags through the player's inventory and /data.
use super::{FEET, Game};
use voxelcraft::agent::{Agent, Command, item_argument};
use voxelcraft::inventory::extra::BlockPredicate;
use voxelcraft::inventory::{Inventory, Stack};
use voxelcraft::nbt::{Compound, Tag};
use voxelcraft::world::block::Block;

fn given_components(item: &str) -> Compound {
    let mut g = Game::new();
    g.ok(&format!("give Bo {item}"));
    let inventory = &mut g.players[1].1.inventory;
    *inventory = Inventory::deserialize(&inventory.serialize()).unwrap();
    let command = Command::parse(&format!("/give @s {item} 2")).unwrap();
    let Command::Give(stack, 2) = command else { panic!() };
    assert_eq!(inventory.get(0), Some(stack));
    let mut agent = Agent::new(FEET);
    agent.execute(command, &mut g.world, &mut g.entities, &[]).unwrap();
    assert_eq!(agent.inventory.get(0), Some(Stack { count: 2.min(stack.max()), ..stack }));
    g.ok(&format!("item replace entity @s hotbar.0 with {item}"));
    assert_eq!(g.players[0].1.inventory.get(0), Some(stack));
    g.ok("data modify storage test:give components set from entity Bo SelectedItem.components");
    g.storage.get("test:give").compound("components").unwrap().clone()
}

#[test]
fn numbers_keep_their_types_and_limits() {
    let components = given_components(
        "stick[minecraft:custom_data={numbers:[-128b,127B,-32768s,32767S,-2147483648,2147483647,\
         -9223372036854775808L,9223372036854775807l,1L,0.1f,2D,-0f,-0.0d,true,false,'1b'],\
         limits:[3.4028235e38f,1.4e-45f,1.7976931348623157e308d,4.9e-324d],\
         unsigned:[0xFFub,65535us,4294967295ui,18446744073709551615ul]}]",
    );
    let data = components.compound("minecraft:custom_data").unwrap();
    assert_eq!(
        data.list("numbers").unwrap(),
        &[
            Tag::Byte(i8::MIN),
            Tag::Byte(i8::MAX),
            Tag::Short(i16::MIN),
            Tag::Short(i16::MAX),
            Tag::Int(i32::MIN),
            Tag::Int(i32::MAX),
            Tag::Long(i64::MIN),
            Tag::Long(i64::MAX),
            Tag::Long(1),
            Tag::Float(0.1),
            Tag::Double(2.0),
            Tag::Float(0.0),
            Tag::Double(0.0),
            Tag::Byte(1),
            Tag::Byte(0),
            Tag::string("1b"),
        ],
    );
    assert_eq!(
        data.list("limits").unwrap(),
        &[Tag::Float(f32::MAX), Tag::Float(f32::from_bits(1)), Tag::Double(f64::MAX), Tag::Double(f64::from_bits(1))]
    );
    assert_eq!(data.list("unsigned").unwrap(), &[Tag::Byte(-1), Tag::Short(-1), Tag::Int(-1), Tag::Long(-1)]);
}

#[test]
fn arrays_keep_their_element_types_and_limits() {
    let components = given_components(
        "stick[custom_data={a:[B; -128,127B,255ub],b:[I;-2147483648,2147483647,1b,-2s],\
         c:[L;-9223372036854775808,9223372036854775807L,3i],empty:[[B;],[I;],[L;]]},custom_name='A stick']",
    );
    let data = components.compound("minecraft:custom_data").unwrap();
    assert_eq!(data.get("a"), Some(&Tag::ByteArray(vec![i8::MIN, i8::MAX, -1])));
    assert_eq!(data.get("b"), Some(&Tag::IntArray(vec![i32::MIN, i32::MAX, 1, -2])));
    assert_eq!(data.get("c"), Some(&Tag::LongArray(vec![i64::MIN, i64::MAX, 3])));
    assert_eq!(data.list("empty").unwrap(), &[Tag::ByteArray(vec![]), Tag::IntArray(vec![]), Tag::LongArray(vec![])]);
    assert_eq!(components.string("minecraft:custom_name"), Some("A stick"));
}

#[test]
fn fixed_type_components_use_their_codec_alongside_arbitrary_nbt() {
    let parts = given_components(
        "diamond_sword[damage=3s,repair_cost=0b,enchantments={},enchantment_glint_override=true,\
         custom_data={damage:3s,repair_cost:0b}]",
    );
    assert_eq!(parts.get("minecraft:damage"), Some(&Tag::Int(3)));
    assert!(!parts.contains("minecraft:repair_cost"));
    assert!(!parts.contains("minecraft:enchantments"));
    assert_eq!(parts.get("minecraft:enchantment_glint_override"), Some(&Tag::Byte(1)));
    let data = parts.compound("minecraft:custom_data").unwrap();
    assert_eq!(data.get("damage"), Some(&Tag::Short(3)));
    assert_eq!(data.get("repair_cost"), Some(&Tag::Byte(0)));
}

#[test]
fn malformed_numbers_and_arrays_give_nothing() {
    let mut g = Game::new();
    for value in [
        "128b",
        "-129b",
        "32768s",
        "-32769s",
        "2147483648",
        "-2147483649",
        "9223372036854775808L",
        "-9223372036854775809L",
        "256ub",
        "-1ub",
        "1e40f",
        "1e400d",
        "1bb",
        "12.5s",
        "[B;1s]",
        "[B;128]",
        "[I;1L]",
        "[I;2147483648]",
        "[L;1.5]",
        "[L;9223372036854775808]",
        "[B;1,,2]",
        "[I;1 2]",
        "[L;1]junk",
        "[X;1]",
        "[B;true]",
        "[b;1]",
    ] {
        let item = format!("stick[custom_data={{n:{value}}}]");
        g.err(&format!("give @s {item}"));
        assert!(Command::parse(&format!("/give {item}")).is_err(), "{value}");
    }
    assert!(g.players[0].1.inventory.slots.iter().all(Option::is_none));
}

#[test]
fn bucket_data_and_swallowed_items_keep_their_own_tags() {
    let components = given_components(
        r#"sulfur_cube_bucket[custom_data='{seen:3s}',bucket_entity_data={Health:2.375f,Silent:1b},
        sulfur_cube_content={id:"minecraft:stone",components:{"minecraft:custom_data":{a:[I;1,2,3]}}}]"#,
    );
    assert_eq!(components.compound("minecraft:custom_data").unwrap().get("seen"), Some(&Tag::Short(3)));
    let bucket = components.compound("minecraft:bucket_entity_data").unwrap();
    assert_eq!(bucket.get("Health"), Some(&Tag::Float(2.375)));
    assert_eq!(bucket.get("Silent"), Some(&Tag::Byte(1)));
    let body = components.compound("minecraft:sulfur_cube_content").unwrap().compound("components").unwrap();
    assert_eq!(body.compound("minecraft:custom_data").unwrap().get("a"), Some(&Tag::IntArray(vec![1, 2, 3])));
}

#[test]
fn swallowed_rockets_keep_unsigned_flight_in_mod_json() {
    use voxelcraft::mods::values::{item_json, read_item};
    let bucket = item_argument::parse(
        r#"sulfur_cube_bucket[sulfur_cube_content={id:"minecraft:firework_rocket",components:{
        "minecraft:fireworks":{flight_duration:-56b},"minecraft:custom_data":{flight_duration:-56b}}}]"#,
    )
    .unwrap();
    let json = item_json(Some(&bucket));
    let reloaded = read_item(&json).unwrap().unwrap();
    for value in [json, item_json(Some(&reloaded))] {
        let parts = &value["components"]["minecraft:sulfur_cube_content"]["components"];
        assert_eq!(parts["minecraft:fireworks"]["flight_duration"], 200);
        assert_eq!(parts["minecraft:custom_data"]["flight_duration"], -56);
    }
}

#[test]
fn typed_arrays_reach_component_codecs_and_nested_stacks() {
    let components = given_components(
        r#"bundle[bundle_contents=[{id:"minecraft:compass",components:{
         "minecraft:custom_data":{markers:[L;7],shown:1b},
         "minecraft:lodestone_tracker":{target:{dimension:"minecraft:overworld",pos:[I;5,65,-7]}}}}]]"#,
    );
    let item = components.list("minecraft:bundle_contents").unwrap()[0].as_compound().unwrap();
    let parts = item.compound("components").unwrap();
    let data = parts.compound("minecraft:custom_data").unwrap();
    assert_eq!(data.get("markers"), Some(&Tag::LongArray(vec![7])));
    assert_eq!(data.get("shown"), Some(&Tag::Byte(1)));
    let target = parts.compound("minecraft:lodestone_tracker").unwrap().compound("target").unwrap();
    assert_eq!(target.get("pos"), Some(&Tag::IntArray(vec![5, 65, -7])));
}

#[test]
fn templates_in_json_backed_components_keep_custom_data() {
    let components = given_components(
        r#"crossbow[charged_projectiles=[{id:arrow,components:{custom_data:{n:1L}}}],
            use_remainder={id:shulker_box,components:{custom_data:{a:[B;1,2]},
            container:[{slot:0,item:{id:compass,components:{custom_data:{n:2s},
            lodestone_tracker:{target:{dimension:"minecraft:overworld",pos:[I;1,64,8]}}}}}]}}]"#,
    );
    let projectile = &components.list("minecraft:charged_projectiles").unwrap()[0];
    let remainder = components.get("minecraft:use_remainder").unwrap();
    fn data(stack: &Tag) -> &Compound {
        stack.as_compound().unwrap().compound("components").unwrap().compound("minecraft:custom_data").unwrap()
    }
    assert_eq!(data(projectile).get("n"), Some(&Tag::Long(1)));
    assert_eq!(data(remainder).get("a"), Some(&Tag::ByteArray(vec![1, 2])));
    let parts = remainder.as_compound().unwrap().compound("components").unwrap();
    let compass = parts.list("minecraft:container").unwrap()[0].as_compound().unwrap().get("item").unwrap();
    assert_eq!(data(compass).get("n"), Some(&Tag::Short(2)));
    let parts = compass.as_compound().unwrap().compound("components").unwrap();
    let target = parts.compound("minecraft:lodestone_tracker").unwrap().compound("target").unwrap();
    assert_eq!(target.get("pos"), Some(&Tag::IntArray(vec![1, 64, 8])));
}

#[test]
fn adventure_predicates_compare_typed_block_data() {
    let Command::Give(stack, 1) =
        Command::parse("/give stick[can_place_on={nbt:{n:1s}},can_break=[{nbt:{n:[B;1,2]}},{blocks:stone}]]").unwrap()
    else {
        panic!()
    };
    let extra = stack.extra.unwrap();
    let matches = |predicate: &BlockPredicate, value| {
        let mut data = Compound::new();
        data.put("n", value);
        predicate.matches_with(Block::CHEST, Some(data))
    };
    let place = &extra.can_place_on.as_ref().unwrap().0[0];
    assert!(matches(place, Tag::Short(1)));
    assert!(!matches(place, Tag::Int(1)));
    let break_on = &extra.can_break.as_ref().unwrap().0[0];
    assert!(matches(break_on, Tag::ByteArray(vec![1, 2])));
    assert!(!matches(break_on, Tag::List(vec![Tag::Int(1), Tag::Int(2)])));
}

#[test]
fn json_components_still_read_booleans_numbers_and_lists() {
    let Command::Give(stack, 3) = Command::parse(
        r#"/give @p stick[custom_name={"text":"A, ]","bold":true},enchantment_glint_override=false,
           custom_model_data={floats:[1.25f],flags:[B;0,1],colors:[I;0xFFEEDD]}] 3"#,
    )
    .unwrap() else {
        panic!()
    };
    let name = stack.name.text().unwrap();
    assert_eq!(name.as_str(), "A, ]");
    assert_eq!(name.style_at(0).bold, Some(true));
    assert_eq!(stack.own().unwrap().glint, Some(false));
    let extra = stack.extra.unwrap();
    let model = extra.custom_model_data.as_ref().unwrap();
    assert_eq!(model.floats, [1.25f32.to_bits()]);
    assert_eq!(model.flags, [false, true]);
    assert_eq!(model.colors, [0xFFEEDD]);

    // Text, score styles and dialogs use the JSON reader directly.
    let json = r#"{"flag":true,"array":[1,2],"long":2147483648}"#;
    let (value, end) = item_argument::snbt(&format!("{json} next")).unwrap();
    assert_eq!(end, json.len());
    assert_eq!(value, serde_json::from_str::<serde_json::Value>(json).unwrap());
    let dialog = voxelcraft::dialog::parse(&serde_json::json!({
        "type":"notice", "title":"Test", "body":[
            {"type":"item","item":{"id":"stick","components":{"custom_data":value}}}
        ]
    }))
    .unwrap();
    let voxelcraft::dialog::Body::Item { item, .. } = &dialog.common.body[0] else { panic!() };
    let data = item.extra.unwrap().custom_data().unwrap();
    assert_eq!(data.get("flag"), Some(&Tag::Byte(1)));
    assert_eq!(data.list("array").unwrap(), &[Tag::Int(1), Tag::Int(2)]);
    assert_eq!(data.get("long"), Some(&Tag::Long(2147483648)));
}

#[test]
fn item_tests_distinguish_stacks_that_differ_only_in_tag_type() {
    let mut g = Game::new();
    g.ok("give @s stick[custom_data={n:1b,a:[I;1,2]}]");
    g.ok("give @s stick[custom_data={n:1,a:[1,2]}] 2");
    for (test, count) in [
        ("={n:1b,a:[I;1,2]}", 1),
        ("='{n:1b,a:[I;1,2]}'", 1),
        ("~{n:1b}", 1),
        ("~{a:[I;1,2]}", 1),
        ("~'{a:[I;1,2]}'", 1),
        ("~{n:1}", 2),
        ("={n:1,a:[1,2]}", 2),
    ] {
        assert_eq!(
            g.ok(&format!("execute if items entity @s container.* stick[custom_data{test}]")),
            format!("Test passed. Count: {count}"),
            "{test}"
        );
    }
    g.ok("give @s cod_bucket[bucket_entity_data={Health:1f}]");
    g.ok("give @s cod_bucket[bucket_entity_data={Health:1d}]");
    assert_eq!(
        g.ok("execute if items entity @s container.* cod_bucket[bucket_entity_data={Health:1f}]"),
        "Test passed. Count: 1"
    );
    for test in ["custom_data=1b", "custom_data~'[B;1]'"] {
        assert!(g.err(&format!("clear @s *[{test}]")).contains("Expected compound tag"));
    }
    assert!(g.err("clear @s *[bucket_entity_data='{bad:128b}']").contains("out of range"));
    g.ok("clear @s stick[custom_data~{n:1b}]");
    assert_eq!(g.ok("execute if items entity @s container.* stick"), "Test passed. Count: 2");
}
