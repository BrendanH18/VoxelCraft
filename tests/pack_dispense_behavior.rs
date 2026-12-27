//! v1.9 Track 7 (DEF-05): Java 26.4's `dispense_behavior` registry and the
//! `minecraft:dispense_behavior` item component, against
//! `fixtures/java/26.4/packs_commands.json` (extracted by
//! `tools/extract_java_pack_command_fixtures.py`), and data packs that
//! change an entry, through real dispensers and droppers.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use glam::IVec3;
use serde_json::Value;
use voxelcraft::datapack::{self, DataPackConfig, PackManager};
use voxelcraft::entity::Entities;
use voxelcraft::event_cues::Cue;
use voxelcraft::inventory::Stack;
use voxelcraft::item::Item;
use voxelcraft::java_registry;
use voxelcraft::world::dispense_behavior::{self, Step};
use voxelcraft::world::{World, block::Block, chunk::ChunkData, redstone_blocks as r, terrain::Generator};

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

struct Installed(#[allow(dead_code)] MutexGuard<'static, ()>);

impl Drop for Installed {
    fn drop(&mut self) {
        datapack::active::reset();
    }
}

fn lock() -> Installed {
    Installed(ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner()))
}

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/java/26.4/packs_commands.json")).unwrap()
}

const MCMETA: &str = r#"{"pack":{"description":"Test pack","min_format":129,"max_format":129}}"#;

fn world_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vc-pack-dispense-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("datapacks")).unwrap();
    dir
}

fn pack(world: &Path, name: &str, files: &[(&str, &str)]) {
    let root = world.join("datapacks").join(name);
    let mut all = vec![("pack.mcmeta", MCMETA)];
    all.extend_from_slice(files);
    for (path, text) in all {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

/// Installs the packs of `dir`'s `datapacks/` folder.
fn install(dir: &Path) -> PackManager {
    let manager = PackManager::open(Some(dir), &DataPackConfig::default());
    manager.install();
    manager
}

const P: IVec3 = IVec3::new(4, 145, 8);
const FRONT: IVec3 = IVec3::new(5, 145, 8);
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

/// A dispenser (or dropper) at `P` facing east holding `stack`, powered
/// until it fired and the entity pass ran; the sounds it played.
fn fire(w: &mut World, e: &mut Entities, dropper: bool, stack: Stack) -> Vec<Cue> {
    w.set_block(P, r::dispenser(EAST, dropper));
    w.chest_mut(P).unwrap().slots[0] = Some(stack);
    w.set_block(P - IVec3::Z, r::REDSTONE_BLOCK);
    for _ in 0..5 {
        w.tick_redstone();
        w.tick_automation_entities(e);
    }
    w.set_block(P - IVec3::Z, Block::AIR);
    w.tick_redstone();
    w.take_cue_sounds().into_iter().map(|(_, c)| c).collect()
}

fn held(w: &World) -> Option<Stack> {
    w.chest(P).unwrap().slots[0]
}

/// Every item's default `minecraft:dispense_behavior` names the entry the
/// 26.4 data generator gives it: every Java 26.4 item the game has; the
/// ones it lacks that dispense specially are registry gaps or carts.
#[test]
fn every_item_uses_its_java_26_4_entry() {
    let f = fixture();
    let java = f["item_dispense_behavior"].as_object().unwrap();
    assert_eq!(java.len(), 1686, "every 26.4 item has the component");
    let names: Value = serde_json::from_str(include_str!("fixtures/java/26.4/registry_names.json")).unwrap();
    let gaps: Value = serde_json::from_str(include_str!("fixtures/java/26.4/registry_gaps.json")).unwrap();
    let mut wrong = Vec::new();
    let mut matched = 0;
    for (id, english) in names["items"].as_object().unwrap() {
        let expected = java[id].as_str().unwrap();
        let Some(item) = java_registry::item(id, english.as_str().unwrap()) else {
            if expected != "default" {
                let owned = gaps["items"].get(id).is_some()
                    || id.ends_with("_spawn_egg")
                    || matches!(id.as_str(), "command_block_minecart" | "furnace_minecart");
                assert!(owned, "{id}: missing item with entry {expected} has no owner");
            }
            continue;
        };
        let got = dispense_behavior::item_entry(item);
        if got != expected {
            wrong.push(format!("{id}: java {expected}, game {got}"));
        }
        matched += 1;
    }
    assert!(wrong.is_empty(), "{} mismatches:\n{}", wrong.len(), wrong.join("\n"));
    assert!(matched > 1500, "{matched} items checked");
    // Every entry an item names is built in, and the built-in entries are
    // the fixture's 27.
    for n in java.values().filter_map(Value::as_str) {
        assert!(dispense_behavior::builtin().contains_key(n), "{n}");
    }
    assert_eq!(dispense_behavior::builtin().len(), f["dispense_behavior"].as_object().unwrap().len());
    assert!(dispense_behavior::builtin().contains_key("dropper"));
}

/// With the built-in data no entry counts as changed, so every dispenser
/// keeps the game's own behaviour.
#[test]
fn the_built_in_entries_change_nothing() {
    let _g = lock();
    let dir = world_dir("builtin");
    // A pack that repeats the built-in `boat` entry changes nothing either.
    pack(
        &dir,
        "same",
        &[(
            "data/minecraft/dispense_behavior/boat.json",
            r#"[{"type":"minecraft:place_boat"},{"type":"minecraft:drop_item"}]"#,
        )],
    );
    let _m = install(&dir);
    for i in 0..=u16::MAX {
        assert!(dispense_behavior::changed(Item(i)).is_none());
    }
    assert!(dispense_behavior::changed_named("dropper").is_none());
}

/// A pack's `minecraft:default` places blocks instead of dropping them;
/// back on the built-in data, stone pops out again.
#[test]
fn a_pack_entry_changes_what_a_dispenser_does_until_reload() {
    let _g = lock();
    let dir = world_dir("default");
    pack(&dir, "placer", &[("data/minecraft/dispense_behavior/default.json", r#"[{"type":"minecraft:place_block"}]"#)]);
    let _m = install(&dir);
    assert_eq!(dispense_behavior::changed(Item::from_block(Block::STONE)).as_deref(), Some(&[Step::PlaceBlock][..]));
    let mut w = world();
    let mut e = Entities::new(1);
    let cues = fire(&mut w, &mut e, false, Stack::new(Item::from_block(Block::STONE), 2));
    assert_eq!(w.get_block(FRONT), Some(Block::STONE), "placed in front");
    assert_eq!(held(&w).map(|s| s.count), Some(1));
    assert!(e.items.is_empty());
    assert!(cues.contains(&Cue::DispenserDispense), "{cues:?}");
    // The cell is taken now: `place_block` fails, nothing else is listed,
    // the stone stays and the dispenser plays 1001.
    let cues = fire(&mut w, &mut e, false, Stack::new(Item::from_block(Block::STONE), 1));
    assert_eq!(held(&w).map(|s| s.count), Some(1));
    assert!(e.items.is_empty());
    assert_eq!(cues, [Cue::DispenserFail]);
    // Items with their own entry aren't affected.
    assert!(dispense_behavior::changed(Item::ARROW).is_none());

    datapack::active::reset();
    let mut w = world();
    let mut e = Entities::new(1);
    fire(&mut w, &mut e, false, Stack::new(Item::from_block(Block::STONE), 1));
    assert_eq!(w.get_block(FRONT), Some(Block::AIR));
    assert_eq!(e.items.len(), 1, "back to the plain drop");
}

/// v1.13 Track 14: `place_block` places by `DirectionalPlaceContext`: on the
/// floor in front, or with none on the side the dispenser shoots from, and
/// along its way.
#[test]
fn place_block_turns_pillars_trapdoors_and_rails_with_the_dispenser() {
    let _g = lock();
    let dir = world_dir("turned");
    pack(&dir, "placer", &[("data/minecraft/dispense_behavior/default.json", r#"[{"type":"minecraft:place_block"}]"#)]);
    let _m = install(&dir);
    for (name, floor, wanted) in [
        ("bone block", true, &[("axis", "y")][..]),
        ("bone block", false, &[("axis", "x")]),
        ("oak log", false, &[("axis", "x")]),
        ("purpur pillar", false, &[("axis", "x")]),
        ("copper chain", false, &[("axis", "x")]),
        ("oak trapdoor", true, &[("facing", "west"), ("half", "bottom"), ("open", "false")]),
        ("oak trapdoor", false, &[("facing", "west"), ("half", "top"), ("open", "false")]),
        ("rail", true, &[("shape", "east_west")]),
        ("powered rail", true, &[("shape", "east_west")]),
    ] {
        for water in [false, true] {
            let mut w = world();
            if !floor {
                w.set_block(FRONT - IVec3::Y, Block::AIR);
            }
            if water {
                w.set_block(FRONT, Block::WATER);
            }
            let mut e = Entities::new(1);
            fire(&mut w, &mut e, false, Stack::new(Item::from_name(name).unwrap(), 1));
            let has = datapack::game_loot::block_view(w.get_block(FRONT).unwrap());
            for (key, value) in wanted {
                assert_eq!(has.property(key), Some(*value), "{name}, floor {floor}, water {water}: {has:?}");
            }
            let wet = has.property("waterlogged");
            assert!(wet.is_none_or(|v| v == water.to_string()), "{name}, water {water}: {has:?}");
        }
    }
}

/// Behaviours run in order: a failing one passes the item on, a stopping
/// failure (a full respawn anchor) ends the dispense with the item kept.
#[test]
fn steps_run_in_order_and_a_full_anchor_stops_them() {
    use voxelcraft::world::utilities::{anchor_charges, respawn_anchor};
    let _g = lock();
    let dir = world_dir("order");
    pack(
        &dir,
        "anchors",
        &[
            (
                "data/minecraft/dispense_behavior/default.json",
                r#"[{"type":"minecraft:charge_respawn_anchor"},{"type":"minecraft:drop_item"}]"#,
            ),
            ("data/minecraft/dispense_behavior/default_projectile.json", r#"[{"type":"minecraft:drop_item"}]"#),
        ],
    );
    let _m = install(&dir);
    // Any plain item now charges an anchor in front.
    let mut w = world();
    let mut e = Entities::new(1);
    w.set_block(FRONT, respawn_anchor(3));
    fire(&mut w, &mut e, false, Stack::new(Item::STICK, 2));
    assert_eq!(w.get_block(FRONT).and_then(anchor_charges), Some(4));
    assert_eq!(held(&w).map(|s| s.count), Some(1));
    // A full one stops the list: the stick stays and isn't dropped.
    let cues = fire(&mut w, &mut e, false, Stack::new(Item::STICK, 1));
    assert_eq!(held(&w).map(|s| s.count), Some(1));
    assert!(e.items.is_empty());
    assert_eq!(cues, [Cue::DispenserFail]);
    // No anchor: the charge fails, the next behaviour drops the stick.
    w.set_block(FRONT, Block::AIR);
    fire(&mut w, &mut e, false, Stack::new(Item::STICK, 1));
    assert_eq!(e.items.len(), 1);
    // Arrows now pop out instead of flying.
    let mut w = world();
    let mut e = Entities::new(1);
    fire(&mut w, &mut e, false, Stack::new(Item::ARROW, 1));
    assert_eq!(e.items.len(), 1);
    assert_eq!(e.items[0].stack.item, Item::ARROW);
}

/// `minecraft:dropper` is the dropper's list whatever it holds: a pack can
/// make droppers drop in front of a chest instead of filling it.
#[test]
fn a_pack_changes_the_dropper() {
    let _g = lock();
    let dir = world_dir("dropper");
    pack(&dir, "drops", &[("data/minecraft/dispense_behavior/dropper.json", r#"[{"type":"minecraft:drop_item"}]"#)]);
    let _m = install(&dir);
    let mut w = world();
    let mut e = Entities::new(1);
    w.set_block(FRONT, Block::CHEST);
    fire(&mut w, &mut e, true, Stack::new(Item::STICK, 1));
    assert_eq!(e.items.len(), 1, "dropped, not inserted");
    assert!(w.chest(FRONT).is_none_or(|c| c.slots.iter().all(Option::is_none)));

    datapack::active::reset();
    let mut w = world();
    let mut e = Entities::new(1);
    w.set_block(FRONT, Block::CHEST);
    let cues = fire(&mut w, &mut e, true, Stack::new(Item::STICK, 1));
    assert!(e.items.is_empty());
    assert_eq!(w.chest(FRONT).unwrap().slots.iter().flatten().map(|s| s.count).sum::<u8>(), 1);
    assert!(cues.is_empty(), "inserting plays nothing: {cues:?}");
}

/// A pack can give ordinary dispensers the dropper's insertion step.
/// Finding a pot stops the list even if the item doesn't fit.
#[test]
fn a_pack_can_insert_into_a_decorated_pot() {
    let _g = lock();
    let dir = world_dir("pot");
    pack(
        &dir,
        "pots",
        &[(
            "data/minecraft/dispense_behavior/default.json",
            r#"[{"type":"minecraft:insert_into_container"},{"type":"minecraft:drop_item"}]"#,
        )],
    );
    let _m = install(&dir);
    let mut w = world();
    let mut e = Entities::new(1);
    w.set_block(FRONT, voxelcraft::world::utilities::DECORATED_POT);
    let stick = Stack::new(Item::STICK, 1);
    let gem = Stack::new(Item::DIAMOND, 1);
    for (input, left) in [(stick, None), (gem, Some(gem))] {
        assert!(fire(&mut w, &mut e, false, input).is_empty());
        assert_eq!(held(&w), left);
        assert_eq!(w.decorated_pot_item(FRONT), Some(stick));
        assert!(e.items.is_empty());
    }
}

/// A dispense waiting for the entity pass with a pack's list is saved with
/// the world and finishes after a reload.
#[test]
fn a_pack_dispense_survives_save_and_reload() {
    let _g = lock();
    let dir = world_dir("save");
    pack(&dir, "drops", &[("data/minecraft/dispense_behavior/equipment.json", r#"[{"type":"minecraft:drop_item"}]"#)]);
    let _m = install(&dir);
    let helmet =
        Stack::new(Item::armor(voxelcraft::item::ArmorPiece::Helmet, voxelcraft::item::ArmorMaterial::Iron), 1);
    let mut w = world();
    w.set_block(P, r::dispenser(EAST, false));
    w.chest_mut(P).unwrap().slots[3] = Some(helmet);
    w.set_block(P - IVec3::Z, r::REDSTONE_BLOCK);
    for _ in 0..5 {
        w.tick_redstone();
    }
    assert!(w.has_deferred_dispenses());
    let saved = w.automation_to_string();
    let mut loaded = world();
    loaded.set_block(P, r::dispenser(EAST, false));
    loaded.chest_mut(P).unwrap().slots[3] = Some(helmet);
    loaded.load_automation(&saved);
    let mut e = Entities::new(1);
    loaded.tick_automation_entities(&mut e);
    assert_eq!(e.items.len(), 1);
    assert_eq!(loaded.chest(P).unwrap().slots[3], None);
}

/// A list that doesn't decode is a validation problem (Java refuses the
/// reload); the game logs it and keeps the built-in entry.
#[test]
fn a_broken_entry_is_a_validation_problem() {
    let _g = lock();
    let dir = world_dir("broken");
    pack(
        &dir,
        "broken",
        &[
            ("data/minecraft/dispense_behavior/boat.json", r#"[{"type":"minecraft:launch"}]"#),
            (
                "data/demo/dispense_behavior/strong.json",
                r#"[{"type":"shoot_projectile","offset":[0,0,0],"scale":1,"uncertainty":1,"power":200}]"#,
            ),
        ],
    );
    let m = install(&dir);
    let problems = m.packs().validation_problems();
    assert!(problems.iter().any(|p| p.contains("dispense_behavior minecraft:boat")), "{problems:?}");
    assert!(problems.iter().any(|p| p.contains("dispense_behavior demo:strong")), "{problems:?}");
    assert!(dispense_behavior::changed_named("boat").is_none());
    assert!(dispense_behavior::changed_named("demo:strong").is_none());
}
