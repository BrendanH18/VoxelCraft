//! v0.17 Track C2: Java 26.3's dispense table against
//! `fixtures/java/26.3/dispensing.json` (extracted by
//! `tools/extract_java_dispense_fixtures.py` from the jar's own
//! `DispenserBlock.getDispenseMethod`), both ways, and the behaviours
//! through real dispensers: equipment, shears, glass bottles, glowstone,
//! honeycomb, water bottles, flint and steel, boats, minecarts, armour
//! stands and thrown projectiles.
use glam::{DVec3, IVec3};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use voxelcraft::{
    entity::{Entities, MobKind, dispensed::DispenseTarget, equipment::Slot, golem::finish_golems},
    inventory::Stack,
    item::{ArmorMaterial, ArmorPiece, Item},
    java_registry,
    world::{
        World,
        block::{Block, Facing},
        chunk::ChunkData,
        copper::{self, Family, Stage},
        dispensing::{self, Allowed, Behaviour},
        double_chest, redstone_blocks as r,
        terrain::Generator,
    },
};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/java/26.3/dispensing.json")).unwrap()
}

fn registry() -> Value {
    serde_json::from_str(include_str!("fixtures/java/26.3/registry_names.json")).unwrap()
}

fn gaps() -> Value {
    serde_json::from_str(include_str!("fixtures/java/26.3/registry_gaps.json")).unwrap()
}

/// Java items whose behaviour exists in the table but which VoxelCraft
/// lacks; each is a registry gap with an owner.
const ABSENT: &[(&str, &str)] = &[
    ("command_block_minecart", "command blocks are creative-only"),
    ("furnace_minecart", "Track D1 adds the furnace minecart"),
];

/// Every Java item's behaviour: the fixture's entry, else the plain drop.
fn java_behaviours() -> BTreeMap<String, Value> {
    fixture()["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| (e["item"].as_str().unwrap().to_string(), e.clone()))
        .collect()
}

fn allowed_json(a: Allowed) -> Value {
    match a {
        Allowed::Any => Value::Null,
        Allowed::Llamas => serde_json::json!(["llama", "trader_llama"]),
        Allowed::Harness => "#can_equip_harness".into(),
        Allowed::HorseArmor => "#can_wear_horse_armor".into(),
        Allowed::NautilusArmor => "#can_wear_nautilus_armor".into(),
        Allowed::Saddle => "#can_equip_saddle".into(),
        Allowed::Wolf => serde_json::json!(["wolf"]),
        Allowed::Own(_) => unreachable!("only a stack has these"),
    }
}

fn slot_name(slot: Slot) -> &'static str {
    slot.name()
}

/// Java to VoxelCraft: every Java item that resolves gets Java's
/// behaviour, equipment slot and allowed wearers; every one that doesn't
/// and has a behaviour of its own is an owned registry gap.
#[test]
fn every_java_item_dispenses_with_its_java_behaviour() {
    let java = java_behaviours();
    let names = registry();
    let gaps = gaps();
    let mut wrong = Vec::new();
    let mut absent = BTreeSet::new();
    let mut matched = 0;
    for (id, english) in names["items"].as_object().unwrap() {
        let entry = java.get(id);
        let expected = entry.map_or("default", |e| e["behaviour"].as_str().unwrap());
        let Some(item) = java_registry::item(id, english.as_str().unwrap()) else {
            if expected != "default" {
                assert!(gaps["items"].get(id).is_some(), "{id}: missing item with behaviour {expected} has no owner");
                absent.insert(id.clone());
            }
            continue;
        };
        let got = dispensing::behaviour(item).name();
        if got != expected {
            wrong.push(format!("{id}: java {expected}, game {got}"));
            continue;
        }
        matched += 1;
        let equip = entry.map(|e| &e["equippable"]).filter(|v| !v.is_null());
        match (dispensing::equippable(item), equip) {
            (None, None) => {}
            (Some(e), Some(j)) => {
                assert_eq!(slot_name(e.slot), j["slot"], "{id} slot");
                assert_eq!(allowed_json(e.allowed), j.get("allowed").cloned().unwrap_or(Value::Null), "{id} wearers");
                assert_eq!(j["dispensable"], true, "{id}");
            }
            (e, j) => wrong.push(format!("{id}: equippable game {e:?}, java {j:?}")),
        }
    }
    assert!(wrong.is_empty(), "{} mismatches:\n{}", wrong.len(), wrong.join("\n"));
    // The items Java dispenses specially that VoxelCraft lacks: the spawn
    // eggs (v0.18) and the listed carts.
    for id in &absent {
        assert!(
            id.ends_with("_spawn_egg") || ABSENT.iter().any(|(a, _)| a == id),
            "{id}: unexpected missing dispensable item"
        );
    }
    println!("{matched} Java items dispense like Java; {} with behaviours absent", absent.len());
}

/// VoxelCraft to Java: every item with a behaviour of its own maps back to
/// a Java item with that behaviour (potions to `potion`/`splash_potion`).
#[test]
fn every_special_game_item_is_in_the_java_table() {
    let mut java = java_behaviours();
    // v1.9: the items Java 26.4 adds, which the 26.3 table predates, take
    // 26.4's `dispense_behavior` under the 26.3 table's names (the ice ball
    // shoots as `default_projectile`, the 26.3 table's `projectile`; the
    // frostbite's egg is a `spawn_egg`; a swallowable block's `default`
    // feeds a sulfur cube).
    let v26_4: Value = serde_json::from_str(include_str!("fixtures/java/26.4/packs_commands.json")).unwrap();
    let sulfur_cube: Value = serde_json::from_str(include_str!("fixtures/java/26.4/sulfur_cube.json")).unwrap();
    let swallowable: std::collections::HashSet<&str> =
        sulfur_cube["tags"]["swallowable"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    let names = registry();
    let names_26_4: Value = serde_json::from_str(include_str!("fixtures/java/26.4/registry_names.json")).unwrap();
    for (id, behaviour) in v26_4["item_dispense_behavior"].as_object().unwrap() {
        let behaviour = match behaviour.as_str().unwrap() {
            // 26.4's `default` tries `equip_sulfur_cube` before dropping
            // the item, which the 26.3 table calls `sulfur_cube_block` for
            // an item a sulfur cube swallows (Track 1's blocks).
            "default" if swallowable.contains(id.as_str()) => "sulfur_cube_block",
            "default" => continue,
            "default_projectile" => "projectile",
            other => other,
        };
        if names["items"].get(id).is_none() {
            java.insert(id.clone(), serde_json::json!({ "item": id, "behaviour": behaviour }));
        }
    }
    let mut back: HashMap<Item, Vec<String>> = HashMap::new();
    for (id, english) in names_26_4["items"].as_object().unwrap() {
        if let Some(item) = java_registry::item(id, english.as_str().unwrap()) {
            back.entry(item).or_default().push(id.clone());
        }
    }
    let mut wrong = Vec::new();
    for item in Item::creative_palette().chain(Item::all_items()) {
        let b = dispensing::behaviour(item);
        if b == Behaviour::Default {
            continue;
        }
        let ids = if item.as_potion().is_some() {
            vec!["potion".to_string()]
        } else if item.as_splash_potion().is_some() {
            vec!["splash_potion".to_string()]
        } else {
            back.get(&item).cloned().unwrap_or_default()
        };
        if ids.is_empty() {
            wrong.push(format!("{} ({}): no Java item", item.name(), b.name()));
        }
        for id in ids {
            let expected = java.get(&id).map_or("default", |e| e["behaviour"].as_str().unwrap());
            if expected != b.name() {
                wrong.push(format!("{} as {id}: java {expected}, game {}", item.name(), b.name()));
            }
        }
    }
    assert!(wrong.is_empty(), "{} mismatches:\n{}", wrong.len(), wrong.join("\n"));
}

/// `ProjectileItem.DispenseConfig` for every projectile: power,
/// uncertainty, level event and the spawn point for each facing.
#[test]
fn projectiles_use_java_dispense_configs() {
    let fx = fixture();
    let dirs = [
        ("down", IVec3::NEG_Y),
        ("up", IVec3::Y),
        ("north", IVec3::NEG_Z),
        ("south", IVec3::Z),
        ("west", IVec3::NEG_X),
        ("east", IVec3::X),
    ];
    let names = registry();
    for (id, config) in fx["projectiles"].as_object().unwrap() {
        let english = names["items"][id].as_str().unwrap();
        let item = java_registry::item(id, english).unwrap_or_else(|| panic!("{id} resolves"));
        let p = dispensing::projectile(item).unwrap_or_else(|| panic!("{id} shoots"));
        let close = |a: f64, b: &Value| (a - b.as_f64().unwrap()).abs() < 1e-6;
        assert!(close(p.power, &config["power"]), "{id} power");
        assert!(close(p.uncertainty, &config["uncertainty"]), "{id} uncertainty");
        assert_eq!(u64::from(p.event), config["event"].as_u64().unwrap(), "{id} event");
        for (name, step) in dirs {
            let got = dispensing::projectile_offset(item, step);
            let want = &config["offset"][name];
            for (axis, v) in [got.x, got.y, got.z].into_iter().enumerate() {
                assert!(close(v, &want[axis]), "{id} {name} offset {got}");
            }
        }
    }
}

/// `Equippable.allowedEntities` tags against the mob kinds the game admits.
#[test]
fn allowed_wearers_follow_the_java_entity_tags() {
    let fx = fixture();
    let kinds = [
        ("camel", MobKind::Camel),
        ("camel_husk", MobKind::CamelHusk),
        ("donkey", MobKind::Donkey),
        ("horse", MobKind::Horse),
        ("mule", MobKind::Mule),
        ("pig", MobKind::Pig),
        ("skeleton_horse", MobKind::SkeletonHorse),
        ("strider", MobKind::Strider),
        ("zombie_horse", MobKind::ZombieHorse),
        ("happy_ghast", MobKind::HappyGhast),
        ("llama", MobKind::Llama),
        ("wolf", MobKind::Wolf),
        ("cow", MobKind::Cow),
    ];
    for (tag, allowed) in [
        ("can_equip_saddle", Allowed::Saddle),
        ("can_equip_harness", Allowed::Harness),
        ("can_wear_horse_armor", Allowed::HorseArmor),
    ] {
        let members: BTreeSet<&str> =
            fx["entity_type_tags"][tag].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        for (name, kind) in kinds {
            assert_eq!(allowed.admits(kind), members.contains(name), "{tag}: {name}");
        }
    }
}

// ---- Behaviours through a dispenser ---------------------------------------

const P: IVec3 = IVec3::new(4, 145, 8);
/// Facing east (+X).
const EAST: u8 = 2;

fn world() -> World {
    let mut w = World::new_remote(Arc::new(Generator::new(7)), 2);
    for x in -1..=1 {
        for z in -1..=1 {
            w.receive_chunk(IVec3::new(x, 4, z), Arc::new(ChunkData::Uniform(Block::AIR)));
        }
    }
    for x in 0..12 {
        for z in 0..16 {
            w.set_block(IVec3::new(x, 144, z), Block::STONE);
        }
    }
    w
}

/// A dispenser at `P` facing east holding `stack`, powered, run until it
/// fires and the entity pass has run.
fn fire(w: &mut World, e: &mut Entities, stack: Stack, players: &mut [DispenseTarget<'_>]) {
    fire_facing(w, e, stack, players, EAST);
}

fn fire_facing(w: &mut World, e: &mut Entities, stack: Stack, players: &mut [DispenseTarget<'_>], facing: u8) {
    w.set_block(P, r::dispenser(facing, false));
    w.chest_mut(P).unwrap().slots[0] = Some(stack);
    w.set_block(P - IVec3::Z, r::REDSTONE_BLOCK);
    for _ in 0..5 {
        w.tick_redstone();
        w.tick_automation_entities_with(e, players);
    }
    w.set_block(P - IVec3::Z, Block::AIR);
    w.tick_redstone();
}

fn held(w: &World) -> Option<Stack> {
    w.chest(P).unwrap().slots[0]
}

const FRONT: IVec3 = IVec3::new(5, 145, 8);

fn centre(cell: IVec3) -> DVec3 {
    cell.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)
}

/// One pulse fires the two downward dispensers in order of increasing x.
fn fire_pumpkin_pair(w: &mut World, e: &mut Entities, first: IVec3) {
    for dispenser in [first + IVec3::Y, first + IVec3::Y + IVec3::X * 2] {
        w.set_block(dispenser, r::dispenser(5, false));
        w.chest_mut(dispenser).unwrap().slots[0] = Some(Stack::new(Block::CARVED_PUMPKIN, 1));
    }
    w.set_block(first + IVec3::Y + IVec3::X, r::REDSTONE_BLOCK);
    for _ in 0..5 {
        w.tick_redstone();
        w.tick_automation_entities(e);
    }
    finish_golems(w, e);
}

#[test]
fn same_tick_pumpkins_complete_iron_before_the_later_snow_head_exists() {
    let mut w = world();
    let mut e = Entities::new(1);
    let iron = IVec3::new(0, 147, 0);
    let snow = iron + IVec3::X * 2;
    let neck = iron - IVec3::Y;
    for at in [neck, neck - IVec3::Y, neck - IVec3::Z, neck + IVec3::Z] {
        w.set_block(at, Block::IRON_BLOCK);
    }
    w.set_block(snow - IVec3::Y, Block::SNOW);
    w.set_block(snow - IVec3::Y * 2, Block::SNOW);
    fire_pumpkin_pair(&mut w, &mut e, iron);
    assert_eq!(e.mobs.iter().map(|m| m.kind).collect::<Vec<_>>(), [MobKind::IronGolem, MobKind::SnowGolem]);
    for (mob, head) in e.mobs.iter().zip([iron, snow]) {
        assert!(mob.built);
        assert_eq!(mob.pos, centre(head - IVec3::Y * 2) + DVec3::Y * 0.05);
        assert_eq!(w.chest(head + IVec3::Y).unwrap().slots[0], None);
        for dy in 0..=2 {
            assert_eq!(w.get_block(head - IVec3::Y * dy), Some(Block::AIR));
        }
    }
    assert!(w.drops.is_empty() && e.items.is_empty());
}

#[test]
fn same_tick_pumpkins_cannot_spend_the_same_copper_block_twice() {
    let mut w = world();
    let mut e = Entities::new(1);
    let first = IVec3::new(0, 147, 0);
    let second = first + IVec3::X * 2;
    let at = first + IVec3::X;
    w.set_block(at, copper::block(Family::Block, Stage::Exposed, 0));
    fire_pumpkin_pair(&mut w, &mut e, first);
    assert_eq!(w.chest(first + IVec3::Y).unwrap().slots[0], None);
    assert_eq!(w.chest(second + IVec3::Y).unwrap().slots[0], Some(Stack::new(Block::CARVED_PUMPKIN, 1)));
    assert_eq!(w.get_block(first), Some(Block::AIR));
    assert_eq!(w.get_block(second), Some(Block::AIR));
    assert_eq!(double_chest::state(w.get_block(at).unwrap()).unwrap().kind.copper(), Some((Stage::Exposed, false)));
    assert_eq!(e.mobs.len(), 1);
    assert_eq!(e.mobs[0].kind, MobKind::CopperGolem);
    assert_eq!(e.mobs[0].pos, centre(first) + DVec3::Y * 0.05);
    assert!(w.drops.is_empty() && e.items.is_empty());
}

#[test]
fn a_dispensed_pumpkin_completes_sideways_and_inverted_golems() {
    for (kind, block, down) in
        [(MobKind::SnowGolem, Block::SNOW, IVec3::X), (MobKind::IronGolem, Block::IRON_BLOCK, IVec3::Y)]
    {
        let mut w = world();
        let mut e = Entities::new(1);
        let neck = FRONT + down;
        let base = neck + down;
        let mut body = vec![neck, base];
        if kind == MobKind::IronGolem {
            body.extend([neck - IVec3::Z, neck + IVec3::Z]);
        }
        for &at in &body {
            w.set_block(at, block);
        }
        fire(&mut w, &mut e, Stack::new(Block::CARVED_PUMPKIN, 1), &mut []);
        assert_eq!(w.get_block(FRONT), Some(Block::AIR), "{kind:?}");
        finish_golems(&mut w, &mut e);
        assert!(held(&w).is_none() && e.items.is_empty());
        assert_eq!(e.mobs.len(), 1);
        let m = &e.mobs[0];
        assert_eq!(m.kind, kind);
        assert!(m.built);
        assert_eq!(m.pos, centre(base) + DVec3::Y * 0.05);
        assert_eq!(m.yaw, std::f32::consts::FRAC_PI_2);
        assert_eq!(m.body_yaw, m.yaw);
        assert_eq!(m.previous_pose[0], m.yaw);
        for at in body.into_iter().chain([FRONT]) {
            assert_eq!(w.get_block(at), Some(Block::AIR));
        }
    }
}

#[test]
fn a_dispensed_pumpkin_builds_copper_golems_in_all_six_directions() {
    use voxelcraft::inventory::StackName;

    let source = copper::Copper { family: Family::Block, stage: Stage::Weathered, local: 0, waxed: true };
    let cargo = Stack { name: StackName::new("Keep in chest").unwrap(), ..Stack::new(Item::DIAMOND, 7) };
    for down in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
        // Turn the dispenser out of the way of a westward body.
        let facing = if down == IVec3::NEG_X { Facing::South } else { Facing::East };
        let head = P + facing.offset();
        let at = head + down;
        let mut w = world();
        let mut e = Entities::new(1);
        w.set_block(at, copper::encode(source));
        fire_facing(&mut w, &mut e, Stack::new(Block::CARVED_PUMPKIN, 1), &mut [], facing as u8);
        // A hopper can use the new chest before the entity pass.
        w.chest_mut(at).unwrap().slots[0] = Some(cargo);
        finish_golems(&mut w, &mut e);
        assert_eq!(w.chest(at).unwrap().slots[0], Some(cargo));
        assert_eq!(held(&w), None, "body at {down}");
        assert_eq!(e.mobs.len(), 1);
        let m = &e.mobs[0];
        assert_eq!(m.kind, MobKind::CopperGolem);
        assert_eq!(m.pos, centre(head) + DVec3::Y * 0.05);
        assert_eq!(m.yaw, std::f32::consts::FRAC_PI_2);
        assert_eq!(m.body_yaw, m.yaw);
        assert_eq!(m.previous_pose[0], m.yaw);
        assert_eq!(m.copper_golem.as_ref().unwrap().stage, source.stage);
        assert_eq!(w.get_block(head), Some(Block::AIR));
        let chest = double_chest::state(w.get_block(at).unwrap()).unwrap();
        assert_eq!(chest.kind.copper(), Some((source.stage, source.waxed)));
        assert!(e.items.is_empty() && w.drops.is_empty());
    }
}

#[test]
fn a_dispensed_pumpkin_selects_one_nearby_build_in_snow_iron_copper_order() {
    let mut w = world();
    let mut e = Entities::new(1);
    let snow = FRONT + IVec3::splat(2);
    let iron = FRONT + IVec3::new(3, 2, 0);
    let copper = FRONT + IVec3::ONE;
    // Strict placement leaves completed patterns without queuing a summon.
    let jack = Block::JACK_O_LANTERN.with_facing(Facing::West);
    for head in [snow, iron, copper] {
        assert!(w.place_by_command(head, jack, true));
    }
    for at in [snow + IVec3::Z, snow + IVec3::Z * 2] {
        w.set_block(at, Block::SNOW);
    }
    let neck = iron - IVec3::Y;
    for at in [neck, neck - IVec3::Y, neck - IVec3::X, neck + IVec3::X] {
        w.set_block(at, Block::IRON_BLOCK);
    }
    w.set_block(copper + IVec3::Z, copper::block(Family::Block, Stage::Exposed, 0));
    finish_golems(&mut w, &mut e);
    assert!(e.mobs.is_empty());
    let builds = [
        (MobKind::SnowGolem, snow, snow + IVec3::Z * 2),
        (MobKind::IronGolem, iron, neck - IVec3::Y),
        (MobKind::CopperGolem, copper, copper),
    ];
    for (i, (kind, head, feet)) in builds.into_iter().enumerate() {
        fire(&mut w, &mut e, Stack::new(Block::CARVED_PUMPKIN, 1), &mut []);
        assert_eq!(held(&w), None);
        assert_eq!(w.get_block(head), Some(Block::AIR));
        assert_eq!(w.get_block(FRONT), Some(Block::CARVED_PUMPKIN));
        // Removing the trigger cannot cancel the already completed build.
        w.set_block(FRONT, Block::AIR);
        finish_golems(&mut w, &mut e);
        assert_eq!(e.mobs.len(), i + 1);
        assert_eq!(e.mobs[i].kind, kind);
        assert_eq!(e.mobs[i].pos, centre(feet) + DVec3::Y * 0.05);
        assert_eq!(e.mobs[i].yaw, std::f32::consts::FRAC_PI_2);
        assert!(e.mobs[i].built);
        for &(_, other, _) in &builds[i + 1..] {
            assert_eq!(w.get_block(other), Some(jack));
        }
    }
    let chest = double_chest::state(w.get_block(copper + IVec3::Z).unwrap()).unwrap();
    assert_eq!(chest.facing, Facing::West, "the consumed head supplies the chest facing");
}

#[test]
fn a_late_body_or_a_turn_of_the_same_head_does_not_retry_a_missed_build() {
    let mut w = world();
    let mut e = Entities::new(1);
    let head = IVec3::new(63, 147, 0);
    assert_eq!(w.get_block(head + IVec3::X), None);
    assert!(w.set_block_by_command(head, Block::CARVED_PUMPKIN));
    w.receive_chunk(IVec3::new(2, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    let base = head + IVec3::X * 2;
    w.set_block(head + IVec3::X, Block::SNOW);
    w.set_block(base, Block::SNOW);
    finish_golems(&mut w, &mut e);
    assert!(e.mobs.is_empty());
    assert!(w.set_block(head, Block::CARVED_PUMPKIN));
    assert!(w.set_block_by_command(head, Block::CARVED_PUMPKIN.with_facing(Facing::West)));
    finish_golems(&mut w, &mut e);
    assert!(e.mobs.is_empty());

    // Switching to a different block does run onPlace. The entity pass
    // must not read or clear the new contents of the consumed cells.
    assert!(w.set_block_by_command(head, Block::JACK_O_LANTERN));
    assert_eq!(w.get_block(head), Some(Block::AIR));
    assert_eq!(w.get_block(base), Some(Block::AIR));
    w.set_block(base, Block::STONE);
    finish_golems(&mut w, &mut e);
    finish_golems(&mut w, &mut e);
    assert_eq!(e.mobs.len(), 1);
    assert_eq!(e.mobs[0].kind, MobKind::SnowGolem);
    assert_eq!(e.mobs[0].pos, centre(base) + DVec3::Y * 0.05);
    assert_eq!(w.get_block(base), Some(Block::STONE));
}

#[test]
fn a_nearby_base_allows_dispensing_but_needs_a_real_head_to_summon() {
    let copper = copper::block(Family::Block, Stage::Unaffected, 0);
    for block in [Block::SNOW, Block::IRON_BLOCK, copper] {
        let mut w = world();
        let mut e = Entities::new(1);
        // For iron, FRONT itself is a required air corner. The dispenser
        // must check that corner before it places the pumpkin.
        let head = FRONT + if block == Block::IRON_BLOCK { IVec3::X } else { IVec3::ONE };
        let neck = head + IVec3::Y;
        // The base pattern's head cell is a wildcard, even for a solid block.
        w.set_block(head, Block::STONE);
        let mut body = vec![neck];
        if block != copper {
            body.push(neck + IVec3::Y);
        }
        if block == Block::IRON_BLOCK {
            body.extend([neck - IVec3::X, neck + IVec3::X]);
        }
        for &at in &body {
            w.set_block(at, block);
        }
        fire(&mut w, &mut e, Stack::new(Block::CARVED_PUMPKIN, 2), &mut []);
        assert_eq!(held(&w).unwrap().count, 1, "{block:?}");
        finish_golems(&mut w, &mut e);
        assert!(e.mobs.is_empty() && e.items.is_empty());
        assert_eq!(w.get_block(FRONT), Some(Block::CARVED_PUMPKIN));
        assert_eq!(w.get_block(head), Some(Block::STONE));
        for at in body {
            assert_eq!(w.get_block(at), Some(block));
        }
    }
}

#[test]
fn a_dispenser_rejects_incomplete_bases_and_copper_beyond_the_two_cell_search() {
    let mut w = world();
    let mut e = Entities::new(1);
    w.set_block(FRONT + IVec3::Y, Block::SNOW);
    w.set_block(FRONT - IVec3::Y, Block::IRON_BLOCK);
    w.set_block(FRONT + IVec3::Z, copper::block(Family::Cut, Stage::Exposed, 0));
    let outside = FRONT + IVec3::X * 2;
    assert!(w.place_by_command(outside, Block::JACK_O_LANTERN, true));
    let source = copper::block(Family::Block, Stage::Exposed, 0);
    w.set_block(outside + IVec3::X, source);
    let pumpkin = Stack::new(Block::CARVED_PUMPKIN, 1);
    fire(&mut w, &mut e, pumpkin, &mut []);
    assert_eq!(held(&w), Some(pumpkin));
    assert_eq!(w.get_block(FRONT), Some(Block::AIR));
    // Placing a head by hand uses the same bound for completed builds.
    w.set_block(FRONT, Block::CARVED_PUMPKIN);
    finish_golems(&mut w, &mut e);
    assert!(e.mobs.is_empty());
    assert_eq!(w.get_block(FRONT), Some(Block::CARVED_PUMPKIN));
    assert_eq!(w.get_block(outside), Some(Block::JACK_O_LANTERN));
    assert_eq!(w.get_block(outside + IVec3::X), Some(source));
}

#[test]
fn equipment_goes_onto_stands_looting_mobs_and_players_or_pops_out() {
    // Nobody in front: the helmet pops out (`EquipmentDispenseItemBehavior`
    // falls back to the plain drop).
    let mut w = world();
    let mut e = Entities::new(1);
    fire(&mut w, &mut e, Stack::new(Item::armor(ArmorPiece::Helmet, ArmorMaterial::Iron), 2), &mut []);
    assert_eq!(held(&w).map(|s| s.count), Some(1));
    assert_eq!(e.items.len(), 1);

    // An armour stand in front takes it, and a carved pumpkin (v1.14 Track 6).
    for item in [Item::armor(ArmorPiece::Helmet, ArmorMaterial::Iron), Item::from_block(Block::CARVED_PUMPKIN)] {
        let mut w = world();
        let mut e = Entities::new(1);
        e.decor.push(voxelcraft::entity::decor::Decor::dispensed_stand(FRONT, 0.0));
        fire(&mut w, &mut e, Stack::new(item, 1), &mut []);
        assert_eq!(held(&w), None);
        assert_eq!(e.decor[0].armor[0].map(|s| s.item), Some(item));
        assert!(e.items.is_empty());
    }

    // A zombie that can't pick up loot is passed over; one that can wears it.
    for (loot, worn) in [(false, false), (true, true)] {
        let mut w = world();
        let mut e = Entities::new(1);
        e.spawn(MobKind::Zombie, centre(FRONT));
        e.mobs[0].can_pick_up_loot = loot;
        fire(&mut w, &mut e, Stack::new(Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Iron), 1), &mut []);
        assert_eq!(e.mobs[0].equipment.get(Slot::Chest).is_some(), worn);
        assert_eq!(e.items.len(), usize::from(!worn), "the plate pops out when nobody takes it");
        if worn {
            assert!(e.mobs[0].persistent);
            assert!(e.mobs[0].equipment.drop_chance(Slot::Chest) > 1.0, "a guaranteed drop");
        }
    }

    // A player in front gets boots, and a shield in the off hand.
    let mut w = world();
    let mut e = Entities::new(1);
    let mut armor = [None; 4];
    let mut offhand = None;
    for item in [Item::armor(ArmorPiece::Boots, ArmorMaterial::Iron), Item::SHIELD] {
        let mut players = [DispenseTarget {
            pos: centre(FRONT),
            half_width: 0.3,
            height: 1.8,
            can_equip: true,
            armor: &mut armor,
            offhand: &mut offhand,
        }];
        fire(&mut w, &mut e, Stack::new(item, 1), &mut players);
    }
    assert_eq!(armor[3].map(|s| s.item), Some(Item::armor(ArmorPiece::Boots, ArmorMaterial::Iron)));
    assert_eq!(offhand.map(|s| s.item), Some(Item::SHIELD));
}

#[test]
fn saddles_need_a_tamed_horse_but_not_a_tamed_pig() {
    for (kind, tame, saddled) in
        [(MobKind::Horse, false, false), (MobKind::Horse, true, true), (MobKind::Pig, false, true)]
    {
        let mut w = world();
        let mut e = Entities::new(1);
        e.spawn(kind, centre(FRONT));
        let m = &mut e.mobs[0];
        m.baby = false;
        m.age = 0;
        m.mount.as_mut().unwrap().tame = tame || kind == MobKind::Pig;
        fire(&mut w, &mut e, Stack::new(Item::SADDLE, 1), &mut []);
        assert_eq!(e.mobs[0].mount.as_ref().unwrap().saddled(), saddled, "{kind:?} tame {tame}");
    }
}

#[test]
fn shears_take_wool_and_wear_glass_bottles_fill_from_water() {
    let mut w = world();
    let mut e = Entities::new(1);
    e.spawn(MobKind::Sheep, centre(FRONT));
    e.mobs[0].baby = false;
    e.mobs[0].age = 0;
    fire(&mut w, &mut e, Stack::new(Item::SHEARS, 1), &mut []);
    assert!(e.mobs[0].sheared);
    assert_eq!(held(&w).map(|s| s.damage), Some(1), "shears wear by one");
    assert!(e.items.iter().any(|i| i.stack.item.block().is_some()), "wool dropped");

    // Nothing to shear: the shears stay and don't wear.
    let mut w = world();
    let mut e = Entities::new(1);
    fire(&mut w, &mut e, Stack::new(Item::SHEARS, 1), &mut []);
    assert_eq!(held(&w).map(|s| s.damage), Some(0));
    assert!(e.items.is_empty());

    // A glass bottle in front of water becomes a water bottle in the same slot.
    let mut w = world();
    let mut e = Entities::new(1);
    w.set_block(FRONT, Block::WATER);
    fire(&mut w, &mut e, Stack::new(Item::GLASS_BOTTLE, 1), &mut []);
    assert_eq!(held(&w).map(|s| s.item), Some(Item::potion(voxelcraft::potion::Potion::WATER)));
}

#[test]
fn glowstone_charges_anchors_honeycomb_waxes_and_water_makes_mud() {
    use voxelcraft::world::utilities::{anchor_charges, respawn_anchor};
    let mut w = world();
    let mut e = Entities::new(1);
    w.set_block(FRONT, respawn_anchor(3));
    fire(&mut w, &mut e, Stack::new(Item::from_block(Block::GLOWSTONE), 2), &mut []);
    assert_eq!(w.get_block(FRONT).and_then(anchor_charges), Some(4));
    assert_eq!(held(&w).map(|s| s.count), Some(1));
    // A full anchor keeps the glowstone (`setSuccess(false)`).
    fire(&mut w, &mut e, Stack::new(Item::from_block(Block::GLOWSTONE), 1), &mut []);
    assert_eq!(held(&w).map(|s| s.count), Some(1));
    assert!(e.items.is_empty());

    let mut w = world();
    let mut e = Entities::new(1);
    w.set_block(FRONT, Block::DIRT);
    fire(&mut w, &mut e, Stack::new(Item::potion(voxelcraft::potion::Potion::WATER), 1), &mut []);
    assert_eq!(w.get_block(FRONT), Some(voxelcraft::world::overworld_blocks::MUD));
    assert_eq!(held(&w).map(|s| s.item), Some(Item::GLASS_BOTTLE));

    let mut w = world();
    let mut e = Entities::new(1);
    let copper = voxelcraft::world::copper::encode(voxelcraft::world::copper::Copper {
        family: voxelcraft::world::copper::Family::Block,
        stage: voxelcraft::world::copper::Stage::Unaffected,
        local: 0,
        waxed: false,
    });
    w.set_block(FRONT, copper);
    fire(&mut w, &mut e, Stack::new(Item::HONEYCOMB, 1), &mut []);
    assert!(w.get_block(FRONT).and_then(voxelcraft::world::copper::state).is_some_and(|c| c.waxed));
    assert_eq!(held(&w), None);
}

#[test]
fn flint_and_steel_lights_fire_and_wears() {
    let mut w = world();
    let mut e = Entities::new(1);
    w.set_block(FRONT - IVec3::Y, Block::NETHERRACK);
    fire(&mut w, &mut e, Stack::new(Item::FLINT_AND_STEEL, 1), &mut []);
    assert!(w.get_block(FRONT).is_some_and(|b| b.is_fire()));
    assert_eq!(held(&w).map(|s| s.damage), Some(1));
}

#[test]
fn boats_float_on_water_and_carts_take_rails() {
    let mut w = world();
    let mut e = Entities::new(1);
    w.set_block(FRONT, Block::WATER);
    fire(&mut w, &mut e, Stack::new(Item::boat(0, false), 1), &mut []);
    assert_eq!(e.minecarts.len(), 1);
    assert_eq!(held(&w), None);
    // `0.5625 + 1.375 / 2` out, a block up for water in front.
    let pos = e.minecarts[0].pos;
    assert!((pos.x - (4.5 + 1.25)).abs() < 1e-9 && (pos.y - 146.5).abs() < 1e-9, "{pos}");

    // A boat with neither water nor air over water in front pops out.
    let mut w = world();
    let mut e = Entities::new(1);
    fire(&mut w, &mut e, Stack::new(Item::boat(0, false), 1), &mut []);
    assert!(e.minecarts.is_empty());
    assert_eq!(e.items.len(), 1);

    let mut w = world();
    let mut e = Entities::new(1);
    w.set_block(FRONT, Block::RAIL);
    fire(&mut w, &mut e, Stack::new(Item::MINECART, 1), &mut []);
    assert_eq!(e.minecarts.len(), 1);
    assert!((e.minecarts[0].pos.y - 145.1).abs() < 1e-9, "a flat rail: 0.1 up");
}

#[test]
fn armour_stands_and_thrown_items_leave_the_dispenser() {
    let mut w = world();
    let mut e = Entities::new(1);
    fire(&mut w, &mut e, Stack::new(Item::ARMOR_STAND, 1), &mut []);
    assert_eq!(e.decor.len(), 1);
    assert_eq!(e.decor[0].pos, centre(FRONT));
    assert_eq!(e.decor[0].yaw, 270.0, "east is Java's 270 degrees");

    for item in [Item::SNOWBALL, Item::EGG, voxelcraft::world::trial::WIND_CHARGE] {
        let mut w = world();
        let mut e = Entities::new(1);
        fire(&mut w, &mut e, Stack::new(item, 1), &mut []);
        assert_eq!(e.thrown.len(), 1, "{}", item.name());
        assert!(e.thrown[0].velocity().x > 0.0);
    }
    let mut w = world();
    let mut e = Entities::new(1);
    let splash = Item::splash_potion(voxelcraft::potion::Potion::from_id("healing").unwrap());
    fire(&mut w, &mut e, Stack::new(splash, 1), &mut []);
    assert_eq!(e.potions.len(), 1);
    // `power 1.375` blocks a tick east, give or take the noise.
    let v = e.potions[0].vel / 20.0;
    assert!((v.length() - 1.375).abs() < 0.3, "{v}");
}

#[test]
fn queued_dispenses_survive_save_and_reload() {
    let mut w = world();
    w.set_block(P, r::dispenser(EAST, false));
    w.chest_mut(P).unwrap().slots[3] = Some(Stack::new(Item::armor(ArmorPiece::Helmet, ArmorMaterial::Iron), 1));
    w.set_block(P - IVec3::Z, r::REDSTONE_BLOCK);
    for _ in 0..5 {
        w.tick_redstone();
    }
    assert!(w.has_deferred_dispenses());
    let saved = w.automation_to_string();
    assert!(saved.contains("|d,4,145,8,2,3,"), "{saved}");
    let mut loaded = world();
    loaded.set_block(P, r::dispenser(EAST, false));
    loaded.chest_mut(P).unwrap().slots[3] = Some(Stack::new(Item::armor(ArmorPiece::Helmet, ArmorMaterial::Iron), 1));
    loaded.load_automation(&saved);
    assert!(loaded.has_deferred_dispenses());
    let mut e = Entities::new(1);
    loaded.tick_automation_entities(&mut e);
    assert_eq!(e.items.len(), 1, "nobody in front: the helmet pops out once");
    assert_eq!(loaded.chest(P).unwrap().slots[3], None);
    loaded.tick_automation_entities(&mut e);
    assert_eq!(e.items.len(), 1);
}

/// v0.18 Track 4: `SpawnEggItemBehavior`: the egg's mob appears in front,
/// dropped onto the floor (the dispenser doesn't face up), the egg is used
/// and `entity_place` is posted; on Peaceful a monster's egg stays put.
#[test]
fn spawn_eggs_spawn_their_mob_in_front() {
    use voxelcraft::content::spawn_egg;
    let egg = spawn_egg::egg(MobKind::Cow).unwrap();
    assert_eq!(dispensing::behaviour(egg), Behaviour::SpawnEgg);
    let mut w = world();
    let mut e = Entities::new(1);
    fire(&mut w, &mut e, Stack::new(egg, 2), &mut []);
    assert_eq!(e.mobs.len(), 1);
    assert_eq!(e.mobs[0].kind, MobKind::Cow);
    // In front of the dispenser at P (y 145), on the floor at y 144's top.
    assert_eq!(e.mobs[0].pos, centre(FRONT));
    assert_eq!(held(&w).map(|s| s.count), Some(1));

    let creeper = spawn_egg::egg(MobKind::Creeper).unwrap();
    let mut w = world();
    w.rules.difficulty = 0;
    let mut e = Entities::new(1);
    fire(&mut w, &mut e, Stack::new(creeper, 1), &mut []);
    assert!(e.mobs.is_empty(), "Peaceful: no creeper");
    assert_eq!(held(&w).map(|s| s.count), Some(1), "and the egg stays");
}

#[test]
fn dispensed_boats_face_the_dispenser() {
    use std::f32::consts::{FRAC_PI_2, PI};
    // Facing codes: 0 = +Z (south), 1 = -Z (north), 2 = +X (east), 3 = -X (west).
    for (facing, step, want_yaw) in
        [(2u8, IVec3::X, 0.0f32), (0u8, IVec3::Z, FRAC_PI_2), (3u8, IVec3::NEG_X, PI), (1u8, IVec3::NEG_Z, -FRAC_PI_2)]
    {
        let mut w = world();
        let mut e = Entities::new(1);
        w.set_block(P, r::dispenser(facing, false));
        w.set_block(P + step, Block::WATER);
        w.chest_mut(P).unwrap().slots[0] = Some(Stack::new(Item::boat(0, false), 1));
        w.set_block(P - IVec3::Y, r::REDSTONE_BLOCK);
        for _ in 0..5 {
            w.tick_redstone();
            w.tick_automation_entities(&mut e);
        }
        assert_eq!(e.minecarts.len(), 1, "facing {facing}");
        assert!(
            (e.minecarts[0].yaw - want_yaw).abs() < 1e-5,
            "facing {facing}: got yaw {}, want {want_yaw}",
            e.minecarts[0].yaw
        );
    }
}

#[test]
fn dispensed_shears_shear_snow_golem_and_save() {
    let mut w = world();
    let mut e = Entities::new(1);
    e.spawn(MobKind::SnowGolem, centre(FRONT));
    assert!(!e.mobs[0].sheared);
    fire(&mut w, &mut e, Stack::new(Item::SHEARS, 1), &mut []);
    assert!(e.mobs[0].sheared, "snow golem sheared by dispenser");
    assert_eq!(held(&w).map(|s| s.damage), Some(1), "shears took 1 wear");
    assert!(
        e.items.iter().any(|it| it.stack.item == Item::from_block(Block::CARVED_PUMPKIN)),
        "dropped a carved pumpkin"
    );
    // Second dispense does nothing.
    e.items.clear();
    fire(&mut w, &mut e, Stack::new(Item::SHEARS, 1), &mut []);
    assert_eq!(held(&w).map(|s| s.damage), Some(0));
    assert!(e.items.is_empty());
    // Save / reload preserves the sheared snow golem state.
    let mut props = BTreeMap::new();
    e.save_props(&mut props);
    let mut loaded = Entities::new(1);
    loaded.load_props(&props);
    assert_eq!(loaded.mobs.len(), 1);
    assert_eq!(loaded.mobs[0].kind, MobKind::SnowGolem);
    assert!(loaded.mobs[0].sheared, "sheared snow golem persists across save/reload");
}

#[test]
fn dispenser_puffs_once_per_item_attempt_even_on_failure_but_not_when_empty() {
    use voxelcraft::{
        event_cues::Cue,
        particles::{Event, Request, side_data},
    };

    let center = P.as_dvec3() + DVec3::splat(0.5);
    let mut w = world();
    let mut e = Entities::new(1);
    w.set_block(P, r::dispenser(EAST, false));
    w.set_block(P - IVec3::Y, r::REDSTONE_BLOCK);
    for _ in 0..5 {
        w.tick_redstone();
        w.tick_automation_entities(&mut e);
    }
    assert_eq!(w.take_cue_sounds(), [(center, Cue::DispenserFail)]);
    assert!(w.particles.is_empty(), "empty dispenser emits no smoke");

    // An unsuccessful search for a target still plays level event 2000.
    for (item, cue) in [
        (Item::STICK, Cue::DispenserDispense),
        (Item::SADDLE, Cue::DispenserDispense),
        (Item::SHEARS, Cue::DispenserFail),
        (Item::BRUSH, Cue::DispenserFail),
    ] {
        let mut w = world();
        let mut e = Entities::new(1);
        let stack = Stack::new(item, 1);
        fire(&mut w, &mut e, stack, &mut []);
        assert_eq!(w.take_cue_sounds(), [(center, cue)]);
        assert_eq!(held(&w), (cue == Cue::DispenserFail).then_some(stack));
        // Removing the power block also produces break particles.
        let smoke: Vec<_> = w
            .particles
            .drain()
            .filter_map(|r| match r {
                Request::Event { pos, event: Event::Dispense, data } => Some((pos, data)),
                _ => None,
            })
            .collect();
        assert_eq!(smoke, [(center, side_data(IVec3::X))], "{item:?}");
    }
}
