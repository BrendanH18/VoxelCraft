use std::fs;

use glam::IVec2;
use serde_json::{Value, json};

use super::*;
use crate::agent::PermissionLevel;
use crate::commands::{LevelRef, Reply};
use crate::datapack::{DataPackConfig, PackManager};
use crate::entity::Entities;
use crate::nbt;
use crate::rules::GameRules;
use crate::world::World;
use crate::world::block::Block;
use crate::world::terrain::{Dimension, Generator};

const POS: IVec3 = IVec3::new(7, 90, 7);

fn test_server(manager: Option<&mut PackManager>, f: impl FnOnce(&mut Server<'_>)) {
    let mut world = World::new_headless(Arc::new(Generator::new(2718)), Default::default(), 2);
    world.load_test_column(IVec2::ZERO, 62);
    let mut entities = Entities::new(2718);
    let rules = GameRules::default();
    let level = LevelRef { dimension: Dimension::Overworld, world: &mut world, entities: &mut entities };
    let mut server = Server::new(Vec::new(), Dimension::Overworld, vec![level], &rules, 7);
    server.packs = manager;
    f(&mut server);
}

fn run(s: &mut Server<'_>, command: &str) -> Reply {
    s.run_as_server(PermissionLevel::Owners, POS, command)
}

fn single(name: &str) -> Value {
    json!({"element_type":"minecraft:single_pool_element","location":format!("demo:{name}"),
           "projection":"rigid","processors":"minecraft:empty"})
}

fn pool(element: Value, fallback: &str) -> Value {
    json!({"fallback":fallback,"elements":[{"weight":1,"element":element}]})
}

/// Load real pack bytes through the server's own manager. No process
/// global active pack is changed, even when the tests run concurrently.
fn with_pack(test: &str, pools: &[(&str, Value)], templates: &[(&str, &str)], f: impl FnOnce(&mut Server<'_>)) {
    let dir = std::env::temp_dir().join(format!("vc-jigsaw-{test}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let root = dir.join("datapacks/test");
    let data = root.join("data/demo");
    fs::create_dir_all(data.join("worldgen/template_pool")).unwrap();
    fs::create_dir_all(data.join("structure")).unwrap();
    fs::write(root.join("pack.mcmeta"), r#"{"pack":{"description":"Jigsaws","min_format":129,"max_format":129}}"#)
        .unwrap();
    for (id, json) in pools {
        fs::write(data.join(format!("worldgen/template_pool/{id}.json")), json.to_string()).unwrap();
    }
    for (id, snbt) in templates {
        let (tag, _) = nbt::parse_compound_prefix(snbt).unwrap();
        let (ns, path) = id.split_once(':').unwrap_or(("demo", id));
        let file = root.join(format!("data/{ns}/structure/{path}.nbt"));
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, nbt::binary::write_compressed(&tag)).unwrap();
    }
    let mut manager = PackManager::open(Some(&dir), &DataPackConfig::default());
    assert_eq!(manager.packs().ids(pool::FOLDER).len(), pools.len());
    test_server(Some(&mut manager), f);
    fs::remove_dir_all(dir).unwrap();
}

const ROOT: &str = r#"{
 size:[1,3,1],palette:[
  {Name:"minecraft:jigsaw",Properties:{orientation:"down_north"}},
  {Name:"minecraft:jigsaw",Properties:{orientation:"up_north"}},
  {Name:"minecraft:structure_block"}],
 blocks:[
  {pos:[0,0,0],state:0,nbt:{name:"demo:start",final_state:"minecraft:stone"}},
  {pos:[0,1,0],state:2,nbt:{mode:"DATA"}},
  {pos:[0,2,0],state:1,nbt:{name:"demo:top",target:"demo:in",pool:"demo:shaft",
    joint:"aligned",final_state:"minecraft:cobblestone",selection_priority:9,placement_priority:-2}}]
}"#;

const SHAFT: &str = r#"{
 size:[1,2,1],palette:[
  {Name:"minecraft:jigsaw",Properties:{orientation:"down_east"}},
  {Name:"minecraft:jigsaw",Properties:{orientation:"up_north"}}],
 blocks:[
  {pos:[0,0,0],state:0,nbt:{name:"demo:in",final_state:"minecraft:dirt"}},
  {pos:[0,1,0],state:1,nbt:{name:"demo:up",target:"demo:in",pool:"demo:shaft",final_state:"minecraft:stone"}}]
}"#;

const CAP: &str = r#"{
 size:[1,1,1],palette:[{Name:"minecraft:jigsaw",Properties:{orientation:"down_south"}}],
 blocks:[{pos:[0,0,0],state:0,nbt:{name:"demo:in",final_state:"minecraft:glass"}}]
}"#;

fn tower(test: &str, f: impl FnOnce(&mut Server<'_>)) {
    with_pack(
        test,
        &[
            ("root", pool(single("root"), "minecraft:empty")),
            ("shaft", pool(single("shaft"), "demo:cap")),
            ("cap", pool(single("cap"), "minecraft:empty")),
        ],
        &[("root", ROOT), ("shaft", SHAFT), ("cap", CAP)],
        f,
    );
}

#[test]
fn jigsaw_named_start_rotates_joins_ignores_markers_and_falls_back_at_depth() {
    tower("tower", |s| {
        s.levels[0].world.place_by_command(POS, Block::DIRT, true);
        let denied = s.run_as_server(PermissionLevel::All, POS, "place jigsaw demo:root demo:start 1");
        assert!(!denied.errors.is_empty());
        assert_eq!(run(s, "place jigsaw demo:root demo:missing 1").errors, [FAILED]);
        assert_eq!(s.levels[0].world.get_block(POS - IVec3::Y), Some(Block::AIR));
        let result = run(s, "place jigsaw demo:root demo:start 1");
        assert!(result.errors.is_empty(), "{result:?}");
        assert_eq!(result.feedback, ["Generated jigsaw at 7, 90, 7"]);
        let w = &*s.levels[0].world;
        for (dy, expected) in [
            (-1, Block::STONE),
            (0, Block::DIRT),
            (1, Block::COBBLESTONE),
            (2, Block::DIRT),
            (3, Block::STONE),
            (4, Block::GLASS),
            (5, Block::AIR),
        ] {
            assert_eq!(w.get_block(POS + IVec3::Y * dy), Some(expected), "height {dy}");
            assert!(w.jigsaw_block(POS + IVec3::Y * dy).is_none());
        }
    });
}

#[test]
fn jigsaw_water_checks_its_base_but_a_known_shape_base_skips_existing_water() {
    use crate::world::bubble;
    let spring = r#"{
      size:[1,3,1],palette:[
        {Name:"minecraft:jigsaw",Properties:{orientation:"down_north"}},
        {Name:"minecraft:soul_sand"},
        {Name:"minecraft:water",Properties:{level:"0"}}],
      blocks:[
        {pos:[0,0,0],state:0,nbt:{name:"demo:start",final_state:"minecraft:stone"}},
        {pos:[0,1,0],state:1},
        {pos:[0,2,0],state:2}
      ]}"#;
    let pool = pool(single("spring"), "empty");
    with_pack("spring", &[("root", pool)], &[("spring", spring)], |s| {
        for (command, existing, after) in [
            ("place template demo:spring 7 89 7 none none 1.0 0 strict", false, Block::WATER),
            ("place jigsaw demo:root demo:start 1", true, Block::WATER),
            ("place jigsaw demo:root demo:start 1", false, bubble::UP),
        ] {
            let w = &mut *s.levels[0].world;
            let top = POS + IVec3::Y;
            w.place_by_command(POS, Block::STONE, true);
            w.place_by_command(top, if existing { Block::WATER } else { Block::AIR }, true);
            let reply = run(s, command);
            assert!(reply.errors.is_empty(), "{command}: {reply:?}");
            let w = &mut *s.levels[0].world;
            assert_eq!(w.get_block(POS), Some(Block::SOUL_SAND));
            for _ in 0..19 {
                w.tick_redstone();
            }
            assert_eq!(w.get_block(top), Some(Block::WATER), "{command}");
            w.tick_redstone();
            assert_eq!(w.get_block(top), Some(after), "{command}");
        }
    });
}

#[test]
fn a_jigsaw_piece_starts_the_composter_without_disturbing_the_fire_above_its_furnace() {
    use crate::world::composter;
    let workshop = r#"{
      size:[1,3,1],palette:[
        {Name:"minecraft:jigsaw",Properties:{orientation:"down_north"}},
        {Name:"minecraft:composter",Properties:{level:"7"}},
        {Name:"minecraft:furnace"}],
      blocks:[
        {pos:[0,0,0],state:0,nbt:{name:"demo:start",final_state:"minecraft:stone"}},
        {pos:[0,1,0],state:1},
        {pos:[0,2,0],state:2,nbt:{Items:[{Slot:0b,id:"minecraft:raw_iron"}]}}
      ]}"#;
    let pool = pool(single("machine"), "empty");
    with_pack("known-shapes", &[("root", pool)], &[("machine", workshop)], |s| {
        let furnace = POS + IVec3::Y;
        let fire = furnace + IVec3::Y;
        for (command, after) in [
            ("place template demo:machine 7 89 7 none none 1.0 0 strict", 7),
            ("place jigsaw demo:root demo:start 1", 8),
        ] {
            let w = &mut *s.levels[0].world;
            w.place_by_command(POS, Block::AIR, true);
            w.set_block(furnace, Block::STONE);
            w.set_block(fire, Block::FIRE);
            let reply = run(s, command);
            assert!(reply.errors.is_empty(), "{command}: {reply:?}");
            let w = &mut *s.levels[0].world;
            assert_eq!(w.get_block(fire), Some(Block::FIRE));
            assert_eq!(w.container_stack(furnace, 0).unwrap().item, crate::item::Item::RAW_IRON);
            assert_eq!(w.get_block(POS), Some(composter::state(7)));
            for _ in 0..20 {
                w.tick_redstone();
            }
            assert_eq!(w.get_block(POS), Some(composter::state(after)), "{command}");
        }
    });
}

#[test]
fn jigsaw_editor_starts_in_front_keeps_turned_connectors_and_saves_their_data() {
    tower("edit", |s| {
        let cell = POS + IVec3::Z;
        let world = &mut *s.levels[0].world;
        world.place_by_command(cell, Block::JIGSAW, true);
        let data = Entity { pool: "demo:root".into(), target: "demo:start".into(), ..Default::default() };
        assert!(world.set_jigsaw(cell, data.clone()));
        s.generate_from_jigsaw(cell, 0, true).unwrap();
        assert_eq!(s.levels[0].world.get_block(POS - IVec3::Y), Some(Block::AIR));
        s.generate_from_jigsaw(cell, 1, true).unwrap();
        let world = &mut *s.levels[0].world;
        assert_eq!(world.jigsaw_block(cell), Some(&data));
        assert_eq!(world.jigsaw_block(POS - IVec3::Y).unwrap().name, "demo:start");
        let (a, b) = (POS + IVec3::Y, POS + 2 * IVec3::Y);
        let outgoing = world.jigsaw_block(a).unwrap();
        assert_eq!((outgoing.selection_priority, outgoing.placement_priority, outgoing.joint), (9, -2, Joint::Aligned));
        let (fa, ta) = jigsaw_block::axes(world.get_block(a).unwrap()).unwrap();
        let (fb, tb) = jigsaw_block::axes(world.get_block(b).unwrap()).unwrap();
        assert_eq!((fa, fb, ta), (IVec3::Y, IVec3::NEG_Y, tb));
        let saved = world.jigsaws_to_string();
        let before = world.jigsaw_block(a).unwrap().clone();
        world.set_jigsaw(a, Entity::default());
        world.load_jigsaws(&saved);
        assert_eq!(world.jigsaw_block(a), Some(&before));
        s.generate_from_jigsaw(cell, 1, false).unwrap();
        assert_eq!(s.levels[0].world.get_block(a), Some(Block::COBBLESTONE));
        assert!(s.levels[0].world.jigsaw_block(a).is_none());
        assert!(s.generate_from_jigsaw(cell, MAX_LEVELS + 1, false).is_err());
    });
}

#[test]
fn jigsaw_nbt_and_clone_preserve_all_settings_and_reset_on_replacement() {
    test_server(None, |s| {
        let cmd = r#"setblock 7 90 7 jigsaw[orientation=up_east]{name:"demo:start",pool:"demo:town",target:"demo:in",joint:"aligned",final_state:"minecraft:glass",selection_priority:-17,placement_priority:24}"#;
        let result = run(s, cmd);
        assert!(result.errors.is_empty(), "{result:?}");
        let expected = Entity {
            name: "demo:start".into(),
            pool: "demo:town".into(),
            target: "demo:in".into(),
            joint: Joint::Aligned,
            final_state: "minecraft:glass".into(),
            selection_priority: -17,
            placement_priority: 24,
        };
        assert_eq!(s.levels[0].world.jigsaw_block(POS), Some(&expected));
        assert!(run(s, "clone 7 90 7 7 90 7 8 90 7").errors.is_empty());
        let copy = POS + IVec3::X;
        assert_eq!(s.levels[0].world.jigsaw_block(copy), Some(&expected));
        assert!(s.levels[0].world.same_contents(POS, copy));
        assert!(run(s, "data merge block 8 90 7 {placement_priority:99}").errors.is_empty());
        assert_eq!(s.levels[0].world.jigsaw_block(copy).unwrap().placement_priority, 99);
        assert!(!s.levels[0].world.same_contents(POS, copy));
        let world = &mut *s.levels[0].world;
        world.place_by_command(copy, Block::AIR, true);
        world.place_by_command(copy, Block::JIGSAW, true);
        assert_eq!(world.jigsaw_block(copy), Some(&Entity::default()));
    });
}

#[test]
fn jigsaw_use_needs_creative_operator_and_respects_sneaking_with_an_item() {
    use crate::entity::PlayerId;
    use crate::inventory::Stack;
    use crate::item::Item;
    use crate::player::EYE_HEIGHT;
    use crate::rules::GameMode;
    use crate::session::PlayerSession;
    use crate::session::interact::{UseContext, Used};
    use glam::DVec3;
    test_server(None, |s| {
        let l = &mut s.levels[0];
        l.world.place_by_command(POS, Block::JIGSAW, true);
        let eye = POS.as_dvec3() + DVec3::new(0.5, 0.5, 3.5);
        let mut player = PlayerSession::new(PlayerId::HOST, eye - EYE_HEIGHT * DVec3::Y);
        player.player.yaw = -std::f32::consts::FRAC_PI_2;
        player.player.pitch = 0.0;
        for (mode, op, allowed) in
            [(GameMode::Survival, true, false), (GameMode::Creative, false, false), (GameMode::Creative, true, true)]
        {
            player.mode = mode;
            player.operator = op;
            assert_eq!(player.block_takes_use(0, l.world, false), allowed);
            let ctx = UseContext { sneaking: false, others: &[], spare_block: false };
            let used = player.use_held(0, l.world, l.entities, &ctx).ok().flatten().map(|u| u.used);
            assert_eq!(used, allowed.then_some(Used::EditJigsaw { cell: POS }));
        }
        player.inventory.offhand = Some(Stack::new(Item::from_block(Block::STONE), 1));
        assert!(!player.block_takes_use(0, l.world, true));
    });
}

#[test]
fn jigsaw_list_keeps_legacy_air_and_skips_bad_final_states() {
    let mut legacy = single("overlay");
    legacy["element_type"] = json!("legacy_single_pool_element");
    let group = json!({"element_type":"list_pool_element","projection":"rigid","elements":[single("base"),legacy]});
    let base = r#"{
      size:[1,3,1],palette:[{Name:"minecraft:jigsaw"},{Name:"minecraft:stone"}],
      blocks:[
        {pos:[0,0,0],state:0,nbt:{name:"demo:start",final_state:"minecraft:stone"}},
        {pos:[0,1,0],state:0,nbt:{final_state:"minecraft:structure_void"}},
        {pos:[0,2,0],state:0,nbt:{final_state:"no_such_block"}}
      ]}"#;
    let overlay = r#"{
      size:[1,4,1],palette:[{Name:"minecraft:air"},{Name:"minecraft:glass"}],
      blocks:[{pos:[0,0,0],state:0},{pos:[0,3,0],state:1}]}"#;
    with_pack("list", &[("root", pool(group, "empty"))], &[("base", base), ("overlay", overlay)], |s| {
        s.levels[0].world.place_by_command(POS, Block::DIRT, true);
        s.levels[0].world.place_by_command(POS + IVec3::Y, Block::COBBLESTONE, true);
        let result = run(s, "place jigsaw demo:root demo:start 1");
        assert!(result.errors.is_empty(), "{result:?}");
        let w = &*s.levels[0].world;
        assert_eq!(w.get_block(POS - IVec3::Y), Some(Block::STONE));
        assert_eq!(w.get_block(POS), Some(Block::DIRT));
        assert_eq!(w.get_block(POS + IVec3::Y), Some(Block::COBBLESTONE));
        assert_eq!(w.get_block(POS + IVec3::Y * 2), Some(Block::GLASS));
    });
}

#[test]
fn a_bad_lock_on_the_next_piece_cancels_the_assembly_before_the_first_write() {
    let locked = r#"{
        size:[1,2,1],palette:[{Name:"minecraft:jigsaw",Properties:{orientation:"down_east"}},
            {Name:"minecraft:chest"}],
        blocks:[{pos:[0,0,0],state:0,nbt:{name:"demo:in",final_state:"minecraft:dirt"}},
            {pos:[0,1,0],state:1,nbt:{lock:{invalid:1}}}]
    }"#;
    with_pack(
        "locked",
        &[("root", pool(single("root"), "minecraft:empty")), ("shaft", pool(single("locked"), "minecraft:empty"))],
        &[("root", ROOT), ("locked", locked)],
        |s| {
            let result = run(s, "place jigsaw demo:root demo:start 2");
            assert!(result.errors.iter().any(|e| e.contains("Invalid container lock")), "{result:?}");
            assert_eq!(s.levels[0].world.get_block(POS - IVec3::Y), Some(Block::AIR));
        },
    );
}

#[test]
fn jigsaw_bad_or_excessive_pools_fail_before_any_world_edit() {
    let bad = json!({"element_type":"feature_pool_element","feature":"demo:unknown"});
    let huge = json!({"fallback":"empty","elements": vec![json!({"weight":150,"element":single("root")});28]});
    with_pack(
        "invalid",
        &[
            ("root", pool(single("root"), "empty")),
            ("shaft", pool(single("missing"), "empty")),
            ("empty", pool(json!({"element_type":"empty_pool_element"}), "empty")),
            ("invalid", pool(bad, "empty")),
            ("huge", huge),
        ],
        &[("root", ROOT)],
        |s| {
            for (pool, err) in [
                ("root", "There is no template"),
                ("empty", FAILED),
                ("invalid", "unsupported pool feature"),
                ("huge", "too much weight"),
            ] {
                let result = run(s, &format!("place jigsaw demo:{pool} demo:start 2"));
                assert!(result.errors.iter().any(|e| e.contains(err)), "{result:?}");
                assert_eq!(s.levels[0].world.get_block(POS - IVec3::Y), Some(Block::AIR));
            }
            let mut budget = Budget { left: 25 };
            let packs = Arc::clone(s.packs.as_deref().unwrap().packs());
            let library = pool::Library::new(s, packs);
            assert_eq!(
                assemble::plan(library, 0, "demo:root", "demo:start", 1, POS, &mut budget).err().as_deref(),
                Some(run::TOO_MUCH)
            );
            assert_eq!(budget.left, 0);
        },
    );
}

fn tower_leaves(world: &World, floor: IVec3) -> usize {
    let mut leaves = 0;
    for x in -5i32..=5 {
        for z in -5i32..=5 {
            if x.abs().max(z.abs()) == 5 {
                for y in 1..=20 {
                    let block = world.get_block(floor + IVec3::new(x, y, z));
                    leaves += usize::from(block == Some(crate::world::overworld_blocks::DARK_OAK_LEAVES));
                }
            }
        }
    }
    leaves
}

#[test]
fn jigsaw_builtin_original_pools_can_be_named_and_placed() {
    let ids = pool_ids();
    for id in [
        "minecraft:village/plains/town_centers",
        "minecraft:pillager_outpost/towers",
        "minecraft:trial_chambers/spawner/small_melee",
    ] {
        assert!(ids.iter().any(|s| s == id), "{id}");
        assert!(!builtin::pool(id).unwrap().choices.is_empty());
    }
    test_server(None, |s| {
        let result = run(s, "place jigsaw pillager_outpost/towers tower 1");
        assert!(result.errors.is_empty(), "{result:?}");
        assert!(s.levels[0].world.get_block(POS - IVec3::Y).is_some_and(|b| b != Block::AIR && !b.is_jigsaw()));
        // Of the 800 cells in the original tower's leaf overlay, 27 at
        // these coordinates pass the position-seeded integrity draw.
        assert_eq!(tower_leaves(s.levels[0].world, POS - IVec3::Y), 27);
    });
}

#[test]
fn jigsaw_priority_queue_resolves_competing_joins_in_placement_then_selection_order() {
    // Both arms of the arch try to fill its keystone. The west arm's
    // connector is selected first, but the east arm may expand first.
    let start = r#"{
        size:[3,1,1],palette:[{Name:"jigsaw",Properties:{orientation:"up_north"}}],
        blocks:[
            {pos:[0,0,0],state:0,nbt:{name:"demo:start",target:"demo:in",pool:"demo:west",
                joint:"aligned",selection_priority:10,placement_priority:-3}},
            {pos:[2,0,0],state:0,nbt:{target:"demo:in",pool:"demo:east",
                joint:"aligned",selection_priority:0,placement_priority:EAST_PRIORITY}}
        ]}"#;
    let west = r#"{
        size:[1,2,1],palette:[
            {Name:"jigsaw",Properties:{orientation:"down_north"}},
            {Name:"jigsaw",Properties:{orientation:"east_up"}}],
        blocks:[
            {pos:[0,0,0],state:0,nbt:{name:"demo:in"}},
            {pos:[0,1,0],state:1,nbt:{target:"demo:key",pool:"demo:stone"}}
        ]}"#;
    let east = west.replace("east_up", "west_up").replace("demo:stone", "demo:glass");
    let stone = r#"{size:[1,1,1],palette:[{Name:"jigsaw",Properties:{orientation:"west_up"}}],
        blocks:[{pos:[0,0,0],state:0,nbt:{name:"demo:key",final_state:"stone"}}]}"#;
    let glass = stone.replace("stone", "glass");
    let pools: Vec<_> = ["root", "west", "east", "stone", "glass"]
        .into_iter()
        .map(|name| (name, pool(single(name), "empty")))
        .collect();
    for (priority, expected) in [(10, Block::GLASS), (-3, Block::STONE)] {
        let root = start.replace("EAST_PRIORITY", &priority.to_string());
        with_pack(
            &format!("arch{priority}"),
            &pools,
            &[("root", &root), ("west", west), ("east", &east), ("stone", stone), ("glass", &glass)],
            |s| {
                let result = run(s, "place jigsaw demo:root demo:start 2");
                assert!(result.errors.is_empty(), "{result:?}");
                let world = &*s.levels[0].world;
                let keys: Vec<_> = [IVec3::X, IVec3::Z, IVec3::NEG_X, IVec3::NEG_Z]
                    .into_iter()
                    .filter_map(|d| world.get_block(POS + IVec3::Y + d).filter(|b| *b != Block::AIR))
                    .collect();
                assert_eq!(keys, [expected]);
            },
        );
    }
}

#[test]
fn jigsaw_cycle_stops_at_the_radius_and_never_reuses_space() {
    let bridge = r#"{
        size:[8,1,1],palette:[
          {Name:"jigsaw",Properties:{orientation:"west_up"}},
          {Name:"jigsaw",Properties:{orientation:"east_up"}}],
        blocks:[
          {pos:[0,0,0],state:0,nbt:{name:"demo:end"}},
          {pos:[7,0,0],state:1,nbt:{target:"demo:end",pool:"demo:line"}}
        ]}"#;
    with_pack("line", &[("line", pool(single("bridge"), "empty"))], &[("bridge", bridge)], |s| {
        let packs = Arc::clone(s.packs.as_deref().unwrap().packs());
        let mut budget = Budget { left: run::BUDGET };
        let library = pool::Library::new(s, packs);
        let line = assemble::plan(library, 0, "demo:line", "demo:end", 20, POS, &mut budget).unwrap();
        assert_eq!(line.len(), 16);
        let first = &line[0].bounds;
        let center = (first.min + first.max) / 2;
        for (i, piece) in line.iter().enumerate() {
            assert!(!line[..i].iter().any(|p| p.bounds.intersects(&piece.bounds)));
            for corner in [piece.bounds.min, piece.bounds.max] {
                assert!((center - corner).abs().max_element() <= 128);
            }
        }
    });
}

#[test]
fn jigsaw_terrain_matching_uses_the_live_surface_once_per_layer() {
    let element = json!({"element_type":"minecraft:list_pool_element", "projection":"terrain_matching",
                         "elements":[single("ramp"), single("cap")]});
    let ramp = r#"{
        size:[1,3,1],palette:[{Name:"jigsaw"},{Name:"minecraft:stone"},{Name:"minecraft:glass"}],
        blocks:[
          {pos:[0,0,0],state:0,nbt:{name:"demo:start",final_state:"dirt"}},
          {pos:[0,1,0],state:1},{pos:[0,2,0],state:2}
        ]}"#;
    let cap = r#"{
        size:[1,2,1],palette:[{Name:"minecraft:bricks"}],
        blocks:[{pos:[0,1,0],state:0}]}"#;
    with_pack("terrain", &[("root", pool(element, "empty"))], &[("ramp", ramp), ("cap", cap)], |s| {
        let hill = POS + IVec3::Y * 6;
        s.levels[0].world.place_by_command(hill, Block::COBBLESTONE, true);
        let result = run(s, "place jigsaw demo:root demo:start 1");
        assert!(result.errors.is_empty(), "{result:?}");
        let w = &*s.levels[0].world;
        assert_eq!(w.get_block(hill), Some(Block::DIRT));
        assert_eq!(w.get_block(hill + IVec3::Y), Some(Block::STONE));
        assert_eq!(w.get_block(hill + IVec3::Y * 2), Some(Block::GLASS));
        // The list projects both layers. The cap sees the ramp's new top.
        assert_eq!(w.get_block(hill + IVec3::Y * 3), Some(Block::BRICKS));
        assert_eq!(w.get_block(POS - IVec3::Y), Some(Block::AIR));
    });
}

#[test]
fn jigsaw_protects_before_gravity_and_keeps_entities_at_piece_height() {
    let probe = r#"{
        size:[1,6,3],palette:[{Name:"jigsaw"},{Name:"glass"}],
        blocks:[{pos:[0,0,0],state:0,nbt:{name:"demo:start",final_state:"glass"}},
                {pos:[0,0,1],state:1},{pos:[0,0,2],state:1},{pos:[0,5,2],state:1}],
        entities:[{pos:[0.5d,1.0d,0.5d],blockPos:[0,1,0],nbt:{id:"minecraft:pig"}}]
    }"#;
    let mut file = single("probe");
    file["projection"] = json!("terrain_matching");
    file["processors"] = json!("minecraft:ancient_city_start_degradation");
    let mut legacy = file.clone();
    legacy["element_type"] = json!("minecraft:legacy_single_pool_element");
    let mut cage = file.clone();
    cage["location"] = json!("minecraft:pillager_outpost/feature_cage1");
    for (test, element, target, floor) in [
        ("protect", file, "demo:start", Block::GLASS),
        ("protect-legacy", legacy, "demo:start", Block::GLASS),
        ("protect-cage", cage, "minecraft:feature", crate::world::overworld_blocks::COARSE_DIRT),
    ] {
        with_pack(test, &[("root", pool(element, "empty"))], &[("probe", probe)], |s| {
            // In the 26.4.1 probe both checks read y=89. Only the second
            // block passed, even though the surface there was protected.
            let low = POS - IVec3::Y;
            let high = POS + 6 * IVec3::Y;
            let world = &mut *s.levels[0].world;
            world.place_by_command(low, Block::BEDROCK, true);
            world.place_by_command(high, Block::COBBLESTONE, true);
            world.place_by_command(high + IVec3::X, Block::BEDROCK, true);
            let roof_check = low + IVec3::new(2, 5, 0);
            world.place_by_command(roof_check, Block::BEDROCK, true);
            let result = run(s, &format!("place jigsaw demo:root {target} 1"));
            assert!(result.errors.is_empty(), "{test}: {result:?}");
            let level = &s.levels[0];
            assert_eq!(level.world.get_block(low), Some(Block::BEDROCK), "{test}");
            assert_eq!(level.world.get_block(high), Some(Block::COBBLESTONE), "{test}");
            assert_eq!(level.world.get_block(high + IVec3::X), Some(floor), "{test}");
            // The floor replaces this bedrock. The roof five cells
            // above it must still see the bedrock during processing.
            assert_eq!(level.world.get_block(roof_check), Some(floor), "{test}");
            assert_eq!(level.world.get_block(roof_check + 5 * IVec3::Y), Some(Block::AIR), "{test}");
            assert_eq!(level.entities.mobs.len(), 1, "{test}");
            assert_eq!(level.entities.mobs[0].pos.to_array(), [7.5, 90.0, 7.5], "{test}");
        });
    }
}

#[test]
fn jigsaw_catalogue_loot_follows_only_the_block_that_passed_processing() {
    use crate::inventory::extra::ContainerLoot;

    let mut tower = single("tower");
    tower["location"] = json!("minecraft:pillager_outpost/watchtower");
    tower["processors"] = json!("minecraft:ancient_city_start_degradation");
    // The chest at local (8,22,8) turns around the (5,0,5) connector.
    let chest = IVec3::new(10, 111, 4);
    with_pack("protected-loot", &[("root", pool(tower.clone(), "empty"))], &[], |s| {
        let original = ContainerLoot { loot_table: "demo:keep".into(), seed: 42 };
        let world = &mut *s.levels[0].world;
        world.place_by_command(chest, Block::CHEST, true);
        world.set_container_loot(chest, Some(original.clone()));
        world.place_by_command(POS - IVec3::Y, Block::BEDROCK, true);
        let cell = POS + IVec3::Z;
        world.place_by_command(cell, Block::JIGSAW, true);
        let data = Entity { pool: "demo:root".into(), target: "minecraft:tower".into(), ..Default::default() };
        assert!(world.set_jigsaw(cell, data));
        s.generate_from_jigsaw(cell, 1, true).unwrap();
        assert_eq!(s.levels[0].world.container_loot(chest), Some(original));
        assert_eq!(s.levels[0].world.get_block(POS - IVec3::Y), Some(Block::BEDROCK));
    });
    tower["projection"] = json!("terrain_matching");
    with_pack("projected-loot", &[("root", pool(tower, "empty"))], &[], |s| {
        let result = run(s, "place jigsaw demo:root minecraft:tower 1");
        assert!(result.errors.is_empty(), "{result:?}");
        let world = &*s.levels[0].world;
        let projected = chest.with_y(62 + 22);
        assert_eq!(world.get_block(projected).unwrap().base(), Block::CHEST);
        assert_eq!(world.container_loot(projected).unwrap().loot_table, "minecraft:chests/pillager_outpost");
        assert!(!world.has_container_loot(chest));
        // BlockRotProcessor seeds its draw at the original height too.
        assert_eq!(tower_leaves(world, POS.with_y(62)), 27);
    });
}

#[test]
fn jigsaw_pack_overrides_a_catalogue_template_without_changing_the_library() {
    let id = "minecraft:pillager_outpost/watchtower";
    let mut tower = single("tower");
    tower["location"] = json!(id);
    with_pack("replace", &[("custom", pool(tower, "empty"))], &[(id, CAP)], |s| {
        for root in ["minecraft:pillager_outpost/towers", "demo:custom"] {
            s.levels[0].world.place_by_command(POS - IVec3::Y, Block::AIR, true);
            let result = run(s, &format!("place jigsaw {root} demo:in 1"));
            assert!(result.errors.is_empty(), "{result:?}");
            assert_eq!(s.levels[0].world.get_block(POS - IVec3::Y), Some(Block::GLASS));
        }
    });
    test_server(None, |s| {
        assert_eq!(run(s, "place jigsaw pillager_outpost/towers demo:in 1").errors, [FAILED]);
    });
}

#[test]
fn jigsaw_pack_can_use_a_catalogue_piece_or_an_unnamed_feature() {
    let mut tower = single("tower");
    tower["location"] = json!("minecraft:pillager_outpost/watchtower");
    let tree = json!({"element_type":"minecraft:feature_pool_element","projection":"rigid",
        "feature":{"feature":"minecraft:oak","placement":[]}});
    let seed = ROOT.replace("aligned", "rollable");
    with_pack(
        "feature",
        &[("tower", pool(tower, "empty")), ("root", pool(single("seed"), "empty")), ("shaft", pool(tree, "empty"))],
        &[("seed", &seed)],
        |s| {
            let packs = Arc::clone(s.packs.as_deref().unwrap().packs());
            let plan = |s: &mut Server<'_>, pool: &str, anchor: &str| {
                let library = pool::Library::new(s, Arc::clone(&packs));
                assemble::plan(library, 0, pool, anchor, 1, POS, &mut Budget { left: run::BUDGET }).unwrap()
            };
            let built = plan(s, "demo:tower", "minecraft:tower");
            assert!(matches!(built[0].model.layers[0], Layer::Builtin(_)));
            let with_feature = plan(s, "demo:root", "demo:start");
            assert_eq!(with_feature.len(), 2);
            assert_eq!(with_feature[1].origin, POS + 2 * IVec3::Y);
            assert!(matches!(with_feature[1].model.layers[0], Layer::Feature(_)));
        },
    );
}

#[test]
fn jigsaw_turns_entity_centres_and_attachment_cells_independently() {
    let gallery = r#"{
        size:[3,3,3],palette:[{Name:"minecraft:jigsaw"}],
        blocks:[{pos:[0,0,0],state:0,nbt:{name:"demo:start"}}],
        entities:[
          {pos:[1.0d,1.5d,2.5d],blockPos:[1,1,2],nbt:{id:"minecraft:painting",block_pos:[I;8,9,10]}},
          {pos:[0.5d,1.0d,1.5d],blockPos:[0,1,1],nbt:{id:"minecraft:pig"}}
        ]}"#;
    let invalid = gallery.replace("blockPos:[1,1,2]", "blockPos:[2147483647,1,2]");
    with_pack(
        "gallery",
        &[("root", pool(single("gallery"), "empty")), ("bad", pool(single("bad"), "empty"))],
        &[("gallery", gallery), ("bad", &invalid)],
        |s| {
            assert_eq!(run(s, "place jigsaw demo:bad demo:start 1").errors, [FAILED]);
            assert!(s.levels[0].entities.mobs.is_empty());
            let packs = Arc::clone(s.packs.as_deref().unwrap().packs());
            let library = pool::Library::new(s, packs);
            let mut budget = Budget { left: run::BUDGET };
            let pieces = assemble::plan(library, 0, "demo:root", "demo:start", 1, POS, &mut budget).unwrap();
            let piece = &pieces[0];
            let Layer::Template(layer) = &piece.model.layers[0] else { panic!() };
            let art = &layer.template.template.entities[0];
            let (centre, data) = piece.entity(art);
            assert_eq!(centre.to_array(), [9.5, 90.5, 7.0]);
            assert_eq!(data.get("block_pos"), Some(&nbt::Tag::IntArray(vec![9, 90, 6])));
            assert_eq!(art.nbt.get("block_pos"), Some(&nbt::Tag::IntArray(vec![8, 9, 10])));
            let result = run(s, "place jigsaw demo:root demo:start 1");
            assert!(result.errors.is_empty(), "{result:?}");
            assert_eq!(s.levels[0].entities.mobs[0].pos.to_array(), [8.5, 90.0, 7.5]);
        },
    );
}

#[test]
fn jigsaw_preflights_an_entity_on_the_far_face_before_editing() {
    use crate::mods::limits::{COMMAND_PLACE_FUEL, COMMAND_WORK_FUEL};

    let edge = r#"{
        size:[1,2,25],palette:[{Name:"jigsaw"}],
        blocks:[{pos:[0,0,0],state:0,nbt:{name:"demo:start",final_state:"glass"}}],
        entities:[{pos:[0.5d,1.0d,25.0d],blockPos:[0,1,24],nbt:{id:"minecraft:pig"}}]
    }"#;
    let mut element = single("edge");
    element["projection"] = json!("terrain_matching");
    with_pack("edge", &[("root", pool(element, "empty"))], &[("edge", edge)], |s| {
        // The quarter turn puts the last block at x=31 but the pig at x=32.
        let at = glam::DVec3::new(32.0, 90.0, 7.5);
        let chunk = s.levels[0].world.entity_chunk(at);
        let start = POS - IVec3::Y;
        s.levels[0].world.place_by_command(start, Block::DIRT, true);
        assert!(!s.levels[0].world.chunk_loaded(chunk));
        // Enough for the piece, too little to load the pig's storage chunk.
        let source = s.mod_source(None, POS);
        let fuel = COMMAND_PLACE_FUEL + 8192 * COMMAND_WORK_FUEL;
        let result = s.run_for_mod(&source, "place jigsaw demo:root demo:start 1", fuel);
        assert_eq!(result.errors, [run::TOO_MUCH]);
        assert_eq!(s.levels[0].world.get_block(start), Some(Block::DIRT));
        assert!(!s.levels[0].world.chunk_loaded(chunk));
        assert!(s.levels[0].entities.mobs.is_empty());

        // Generate shares the preflight. Budget for exactly one extra
        // chunk, not a whole terrain column beyond the block box.
        let cell = POS + IVec3::Z;
        s.levels[0].world.place_by_command(cell, Block::JIGSAW, true);
        let data = Entity { pool: "demo:root".into(), target: "demo:start".into(), ..Default::default() };
        assert!(s.levels[0].world.set_jigsaw(cell, data));
        let work = 8192 + crate::world::chunk::CHUNK_VOLUME as u64;
        s.allowance = Some(work * COMMAND_WORK_FUEL);
        s.generate_from_jigsaw(cell, 1, false).unwrap();
        s.allowance = None;
        let level = &mut s.levels[0];
        assert_eq!(level.world.get_block(start), Some(Block::GLASS));
        assert!(level.world.chunk_loaded(chunk));
        assert!(!level.world.chunk_loaded(chunk - IVec3::Y));
        assert_eq!(level.entities.mobs.len(), 1);
        assert_eq!(level.entities.mobs[0].pos, at);
        let uuid = level.entities.mobs[0].uuid;
        level.world.unload_test_column(IVec2::X);
        level.entities.sync_chunk_entities(level.world);
        assert!(level.entities.mobs.is_empty());
        let mut saved = Default::default();
        level.entities.save_props(&mut saved);
        *level.entities = Entities::new(2718);
        level.entities.load_props(&saved);
        level.entities.sync_chunk_entities(level.world);
        assert!(level.entities.mobs.is_empty());
        level.world.load_test_column(IVec2::X, 62);
        level.entities.sync_chunk_entities(level.world);
        assert_eq!(level.entities.mobs.len(), 1);
        assert_eq!(level.entities.mobs[0].pos, at);
        assert_eq!(level.entities.mobs[0].uuid, uuid);

        // With the pig's chunk already loaded the original fuel suffices.
        level.world.place_by_command(start, Block::DIRT, true);
        let result = s.run_for_mod(&source, "place jigsaw demo:root demo:start 1", fuel);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert_eq!(result.result, 1);
        assert_eq!(s.levels[0].world.get_block(start), Some(Block::GLASS));
        assert_eq!(s.levels[0].entities.mobs.len(), 2);
    });
}

#[test]
fn jigsaw_counts_the_rotated_entity_chunk_against_the_whole_placement_limit() {
    let span = r#"{
        size:[128,103,128],palette:[{Name:"jigsaw"}],
        blocks:[{pos:[24,0,0],state:0,nbt:{name:"demo:start",final_state:"glass"}}],
        entities:[{pos:[0.0d,1.0d,0.5d],blockPos:[0,1,0],nbt:{id:"minecraft:pig"}}]
    }"#;
    with_pack("span", &[("root", pool(single("span"), "empty"))], &[("span", span)], |s| {
        // The turned box spans x=7..134, y=89..191, z=-96..31. Four
        // loaded columns leave (5 * 4 - 4) * 4 = 64 missing chunks.
        for x in 1..=3 {
            s.levels[0].world.load_test_column(IVec2::new(x, 0), 62);
        }
        // Local x=0 turns into z=32 for a centre, z=31 for a block.
        // The pig needs a 65th chunk. Reject before loading any of them.
        assert_eq!(run(s, "place jigsaw demo:root demo:start 1").errors, [run::TOO_MUCH]);
        assert_eq!(s.levels[0].world.get_block(POS - IVec3::Y), Some(Block::AIR));
        assert_eq!(s.levels[0].world.get_block(IVec3::new(7, 90, 32)), None);
        assert_eq!(s.levels[0].world.get_block(IVec3::new(7, 90, -1)), None);
        assert!(s.levels[0].entities.mobs.is_empty());
    });
}

#[test]
fn jigsaw_invalid_entity_destination_in_a_child_cancels_the_start_piece() {
    let child = r#"{
        size:[1,1,1],palette:[{Name:"jigsaw",Properties:{orientation:"down_north"}}],
        blocks:[{pos:[0,0,0],state:0,nbt:{name:"demo:in",final_state:"glass"}}],
        entities:[{pos:[0.0d,0.5d,0.0d],nbt:{id:"minecraft:pig"}},
                  {pos:[1.0d,0.5d,1.0d],nbt:{id:"minecraft:pig"}}]
    }"#;
    with_pack(
        "border",
        &[("root", pool(single("root"), "empty")), ("shaft", pool(single("child"), "empty"))],
        &[("root", ROOT), ("child", child)],
        |s| {
            // Every turn leaves the block inside the border and puts
            // exactly one of the two opposite corners at x=30,000,000.
            let start = IVec3::new(29_999_999, 89, 7);
            let world = &mut *s.levels[0].world;
            world.load_test_column(IVec2::new(crate::world::chunk::chunk_of(start).x, 0), 62);
            world.place_by_command(start, Block::DIRT, true);
            let result = run(s, "place jigsaw demo:root demo:start 1 29999999 90 7");
            assert_eq!(result.errors, ["Invalid position for summon"]);
            assert_eq!(s.levels[0].world.get_block(start), Some(Block::DIRT));
            assert!(s.levels[0].entities.mobs.is_empty());
        },
    );
}

#[test]
fn jigsaw_rejects_unbounded_template_positions_before_transforming_them() {
    let malicious = CAP.replace("pos:[0,0,0]", "pos:[2147483647,0,0]");
    with_pack("position", &[("bad", pool(single("bad"), "empty"))], &[("bad", &malicious)], |s| {
        let result = run(s, "place jigsaw demo:bad demo:in 1");
        assert_eq!(result.errors, [FAILED]);
        assert_eq!(s.levels[0].world.get_block(POS - IVec3::Y), Some(Block::AIR));
    });
}

#[test]
fn jigsaw_preflight_rejects_large_loads_and_broken_children_before_writing() {
    let wide = CAP.replace("size:[1,1,1]", "size:[128,128,128]");
    let bad = CAP.replace("pos:[0,0,0]", "pos:[0,-1,0]");
    with_pack(
        "preflight",
        &[
            ("huge", pool(single("wide"), "empty")),
            ("root", pool(single("root"), "empty")),
            ("shaft", pool(single("bad"), "empty")),
        ],
        &[("wide", &wide), ("root", ROOT), ("bad", &bad)],
        |s| {
            s.levels[0].world.place_by_command(POS - IVec3::Y, Block::COBBLESTONE, true);
            assert_eq!(run(s, "place jigsaw demo:huge demo:in 1").errors, [run::TOO_MUCH]);
            assert_eq!(run(s, "place jigsaw demo:root demo:start 1").errors, [FAILED]);
            assert_eq!(s.levels[0].world.get_block(POS - IVec3::Y), Some(Block::COBBLESTONE));
        },
    );
}

#[test]
fn jigsaw_rotation_turns_a_replacement_state_without_importing_its_tag() {
    let cap = CAP.replace("minecraft:glass", "minecraft:oak_log[axis=x]{ignored:1}");
    with_pack("axis", &[("rotated", pool(single("piece"), "empty"))], &[("piece", &cap)], |s| {
        let result = run(s, "place jigsaw demo:rotated demo:in 1");
        assert!(result.errors.is_empty(), "{result:?}");
        let block = s.levels[0].world.get_block(POS - IVec3::Y).unwrap();
        assert_eq!(crate::commands::blocks::java_id(block), "oak_log");
        // A legacy random stream seeded with 2718 in chunk (0,0)
        // picks turn 3, counterclockwise 90.
        assert!(crate::commands::blocks::properties(block).contains(&("axis", "z")));
    });
}
