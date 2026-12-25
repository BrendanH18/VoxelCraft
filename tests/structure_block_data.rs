//! Block entities with sparse records must replace even an identical state.

mod common;

use std::fs;
use std::path::Path;
use std::sync::Arc;

use glam::{DVec3, IVec2, IVec3};
use voxelcraft::agent::{PermissionLevel, item_argument};
use voxelcraft::commands::block_nbt::block_data;
use voxelcraft::commands::{LevelRef, PlayerRef, Server};
use voxelcraft::content::banner_patterns;
use voxelcraft::datapack::{DataPackConfig, PackManager};
use voxelcraft::entity::{
    Ctx, Entities, Mob, MobKind, PlayerId, bee::Occupant, equipment::Slot, flags::Flag, holder::Uuid,
};
use voxelcraft::inventory::{Stack, StackName};
use voxelcraft::item::Item;
use voxelcraft::nbt::{Compound, Tag, binary};
use voxelcraft::rules::{GameMode, GameRules};
use voxelcraft::session::PlayerSession;
use voxelcraft::simulation::{effects::Effect, lighting::SpawnLight};
use voxelcraft::world::block::{Block, Facing};
use voxelcraft::world::colour_blocks::banner;
use voxelcraft::world::region::RegionStore;
use voxelcraft::world::storage::{LevelInfo, Storage};
use voxelcraft::world::structure_block::{Action, Entity, Mode};
use voxelcraft::world::terrain::{Dimension, Generator};
use voxelcraft::world::{GENERATION_KEY, REGION_KEY, World, bees, skulls};

const EDITOR: IVec3 = IVec3::new(4, 80, 4);
const SRC: IVec3 = IVec3::new(5, 80, 4);
const DST: IVec3 = IVec3::new(5, 80, 8);
const OP: PermissionLevel = PermissionLevel::Gamemasters;
const LEVEL: Dimension = Dimension::Overworld;
const SIZE: IVec3 = IVec3::new(3, 1, 1);

fn scene(name: &str, check: impl FnOnce(&mut Server<'_>, &Path)) {
    let root = common::world_dir("structure-block-data", name);
    let mut world = World::new_headless(Arc::new(Generator::new(1)), Default::default(), 2);
    world.load_test_column(IVec2::ZERO, 64);
    world.set_tile_drops(true);
    world.set_block(EDITOR, Block::STRUCTURE_BLOCK);
    for p in [SRC, DST] {
        world.set_block(p - IVec3::Y, Block::STONE);
        world.set_block(p, banner::standing(0, 3));
        world.set_block(p + IVec3::X, bees::block(false, Facing::South, 4));
        world.set_block(p + 2 * IVec3::X, skulls::item_block(skulls::Kind::Player));
    }
    let mut session = PlayerSession::new(PlayerId::HOST, EDITOR.as_dvec3() + DVec3::new(0.5, -1., 3.5));
    session.mode = GameMode::Creative;
    session.operator = true;
    let mut packs = PackManager::open(Some(&root), &DataPackConfig::default());
    let mut entities = Entities::new(1);
    let rules = GameRules::default();
    let player = PlayerRef { name: "Ada".into(), selected: 0, session: &mut session };
    let level = LevelRef { dimension: LEVEL, world: &mut world, entities: &mut entities };
    let mut server = Server::new(vec![player], LEVEL, vec![level], &rules, 1);
    server.packs = Some(&mut packs);
    check(&mut server, &root);
    let _ = fs::remove_dir_all(root);
}

#[track_caller]
fn ok(server: &mut Server<'_>, line: &str) {
    let reply = server.run(0, OP, line);
    assert!(reply.errors.is_empty(), "{line} returned {reply:?}");
}

fn edit(server: &mut Server<'_>, action: Action) {
    let (mode, origin, message) = match action {
        Action::Save => (Mode::Save, SRC, "Structure saved"),
        Action::Load => (Mode::Load, DST, "Structure loaded"),
        _ => unreachable!(),
    };
    let settings = Entity { name: "test:row".into(), mode, offset: origin - EDITOR, size: SIZE, ..Entity::default() };
    let reply = server.edit_structure(0, OP, LEVEL, EDITOR, action, settings);
    assert!(reply.as_ref().is_some_and(|s| s.starts_with(message)), "{reply:?}");
}

fn save(server: &mut Server<'_>, root: &Path) -> Compound {
    edit(server, Action::Save);
    *server.packs.as_deref_mut().unwrap() = PackManager::open(Some(root), &DataPackConfig::default());
    binary::read(&fs::read(root.join("generated/test/structure/row.nbt")).unwrap()).unwrap()
}

/// Start with the items and a bee that entered normally, independent of the NBT reader.
fn populate(world: &mut World, p: IVec3) -> (Stack, Stack) {
    let flag = banner_patterns::ominous_banner().with_name("Watch").unwrap();
    world.restore_banner_item(p, &flag);
    let mut bee = Mob::new(MobKind::Bee, p.as_dvec3(), 0.);
    bee.name = StackName::new("Clover").unwrap();
    bee.health = 8.;
    bee.age = -1800;
    bee.baby = true;
    bee.uuid = Uuid(123);
    bee.set_worn(Slot::MainHand, Some(Stack::new(Item::DIAMOND, 1)));
    bee.can_pick_up_loot = true;
    bee.flags.set(Flag::Silent, true);
    bee.tags.add("keeper");
    bee.effects.add(Effect::Speed, 1, 150);
    bee.bee.as_mut().unwrap().nectar = true;
    bee.bee.as_mut().unwrap().flower = Some([-7, 81, 22]);
    let hive = p + IVec3::X;
    assert!(world.bee_enter(hive, Occupant { ticks: 714, ..Occupant::from_mob(&bee) }));
    assert!(world.bee_enter(hive, Occupant::natural(31)));
    let head = item_argument::parse(
        r#"player_head[custom_name="Prize",profile={name:"Ada"},note_block_sound="block.chest.locked"]"#,
    )
    .unwrap();
    world.apply_item_components(p + 2 * IVec3::X, &head);
    (flag, head)
}

#[test]
fn changing_a_mount_without_nbt_starts_a_fresh_banner_and_head() {
    scene("mounts", |s, root| {
        let (flag, head) = populate(s.levels[0].world, SRC);
        populate(s.levels[0].world, DST);
        for p in [SRC, DST] {
            for q in [p, p + 2 * IVec3::X] {
                s.levels[0].world.set_block(q + IVec3::Z, Block::STONE);
                s.levels[0].world.set_block(q - IVec3::Z, Block::STONE);
            }
        }
        // A rotation or a power change within one block keeps its data.
        ok(s, "setblock 5 80 4 white_banner[rotation=8]");
        ok(s, "setblock 7 80 4 player_head[rotation=8,powered=true]");
        let w = &*s.levels[0].world;
        let skull = SRC + 2 * IVec3::X;
        assert_eq!(w.banner_item_at(SRC), Some(flag));
        assert_eq!((w.kept(skull).name, w.kept(skull).extra), (head.name, head.extra));

        ok(s, "setblock 5 80 4 white_wall_banner[facing=north]");
        ok(s, "setblock 7 80 4 player_wall_head[facing=north]");
        // Pack templates may omit both block entities' nbt compounds.
        common::pack(root, "plain", &[]);
        let folder = root.join("datapacks/plain/data/test/structure");
        fs::create_dir_all(&folder).unwrap();
        let (template, _) = voxelcraft::nbt::parse_compound_prefix(
            r#"{
            size:[3,1,1],palette:[
                {Name:"minecraft:white_wall_banner",Properties:{facing:"north"}},
                {Name:"minecraft:player_wall_head",Properties:{facing:"north"}}],
            blocks:[{state:0,pos:[0,0,0]},{state:1,pos:[2,0,0]}]
        }"#,
        )
        .unwrap();
        fs::write(folder.join("wall.nbt"), binary::write_compressed(&template)).unwrap();
        *s.packs.as_deref_mut().unwrap() = PackManager::open(Some(root), &DataPackConfig::default());
        ok(s, "place template test:wall 5 80 8");
        let w = &mut *s.levels[0].world;
        for p in [SRC, DST] {
            let skull = p + 2 * IVec3::X;
            let wall_banner = banner::wall(0, Facing::North);
            let wall_head = skulls::wall(skulls::Kind::Player, Facing::North);
            assert_eq!(w.get_block(p), Some(wall_banner));
            assert_eq!(w.get_block(skull), Some(wall_head));
            let plain = Stack::new(flag.item, 1);
            assert_eq!(w.banner_item_at(p), Some(plain));
            assert_eq!(w.block_entity_item(p, wall_banner), Some(plain));
            assert_eq!(w.kept(skull), Default::default());
            let donor = w.block_entity_item(skull, wall_head).unwrap();
            assert_eq!((donor.name, donor.extra), (StackName::default(), None));
        }
        assert!(w.drops.is_empty());
        w.restore_banner_item(SRC, &flag);
        w.apply_item_components(skull, &head);
        ok(s, "setblock 5 80 4 white_wall_banner[facing=south]");
        ok(s, "setblock 7 80 4 player_wall_head[facing=south,powered=true]");
        let w = &*s.levels[0].world;
        assert_eq!(w.banner_item_at(SRC), Some(flag));
        assert_eq!((w.kept(skull).name, w.kept(skull).extra), (head.name, head.extra));
        ok(s, "setblock 5 80 4 white_banner");
        ok(s, "setblock 7 80 4 player_head");
        let w = &mut *s.levels[0].world;
        assert!(w.destroy_block(SRC, true));
        assert!(w.destroy_block(skull, true));
        assert_eq!(w.drops, [(SRC, Stack::new(flag.item, 1)), (skull, Stack::new(head.item, 1))]);
    });
}

#[test]
fn loot_mine_reads_the_template_pot_even_after_a_break_in_the_same_tick() {
    scene("pot-loot", |s, root| {
        ok(s, r#"setblock 5 80 4 decorated_pot{sherds:{left:"minecraft:heart_pottery_sherd"}}"#);
        save(s, root);
        ok(s, r#"setblock 5 80 8 decorated_pot{sherds:{front:"minecraft:angler_pottery_sherd"}}"#);
        let w = &*s.levels[0].world;
        let old = w.pot_item_at(DST).unwrap();
        let new = w.pot_item_at(SRC).unwrap();
        assert_ne!(old, new);
        ok(s, "setblock 5 80 8 stone destroy");
        ok(s, "place template test:row 5 80 8");
        let w = &*s.levels[0].world;
        assert_eq!(w.block_entity_item(DST, w.get_block(DST).unwrap()), Some(new));
        ok(s, "setblock 10 80 8 barrel");
        ok(s, "loot insert 10 80 8 mine 5 80 8");
        let w = &mut *s.levels[0].world;
        assert_eq!(w.read_chest_slot(IVec3::new(10, 80, 8), 0), Some(new));
        assert_eq!(w.pot_item_at(DST), Some(new));
        assert!(w.destroy_block(DST, true));
        assert_eq!(w.drops, [(DST, old), (DST, new)]);
    });
}

#[test]
fn a_disk_template_replaces_patterns_occupants_and_profile_on_identical_blocks() {
    scene("disk", |s, root| {
        let (flag, head) = populate(s.levels[0].world, SRC);
        let file = save(s, root);
        let blocks = file.list("blocks").unwrap();
        let data = |i: usize| blocks[i].as_compound().unwrap().compound("nbt").expect("saved block entity");
        assert_eq!(data(0).string("id"), Some("minecraft:banner"));
        assert_eq!(data(0).text("CustomName").as_deref(), Some("Watch"));
        let layers = data(0).list("patterns").unwrap();
        assert_eq!(layers.len(), 8);
        assert_eq!(layers[0].as_compound().unwrap().string("pattern"), Some("minecraft:rhombus"));
        assert_eq!(layers[0].as_compound().unwrap().string("color"), Some("cyan"));
        assert_eq!(data(0).compound("components").unwrap().string("minecraft:rarity"), Some("uncommon"));
        assert_eq!(data(1).string("id"), Some("minecraft:beehive"));
        assert_eq!(data(1).get("flower_pos"), Some(&Tag::IntArray(vec![-7, 81, 22])));
        let bees = data(1).list("bees").unwrap();
        assert_eq!(bees.len(), 2);
        let first = bees[0].as_compound().unwrap();
        assert_eq!(first.int("ticks_in_hive"), Some(714));
        assert_eq!(first.int("min_ticks_in_hive"), Some(2400));
        let bee = first.compound("entity_data").unwrap();
        assert_eq!(bee.string("id"), Some("minecraft:bee"));
        assert_eq!(bee.text("CustomName").as_deref(), Some("Clover"));
        assert_eq!(bee.boolean("HasNectar"), Some(true));
        assert_eq!(bee.boolean("Silent"), Some(true));
        assert_eq!(bee.get("flower_pos"), Some(&Tag::IntArray(vec![-7, 81, 22])));
        for ignored in ["UUID", "Pos", "equipment", "CanPickUpLoot"] {
            assert!(!bee.contains(ignored), "{ignored} saved in a hive");
        }
        assert_eq!(bees[1].as_compound().unwrap().int("min_ticks_in_hive"), Some(600));
        assert_eq!(data(2).string("id"), Some("minecraft:skull"));
        assert_eq!(data(2).text("custom_name").as_deref(), Some("Prize"));
        assert_eq!(data(2).compound("profile").unwrap().string("name"), Some("Ada"));
        assert_eq!(data(2).string("note_block_sound"), Some("minecraft:block.chest.locked"));
        for i in 0..3 {
            assert!(!data(i).contains("x") && !data(i).contains("y") && !data(i).contains("z"));
        }
        ok(s, r#"data merge block 5 80 8 {CustomName:"Old",patterns:[{pattern:"stripe_top",color:"red"}]}"#);
        assert!(s.levels[0].world.bee_enter(DST + IVec3::X, Occupant::natural(410)));
        ok(s, r#"data merge block 7 80 8 {profile:"Ben",note_block_sound:"entity.pig.ambient"}"#);
        edit(s, Action::Load);
        ok(s, "execute if blocks 5 80 4 7 80 4 5 80 8 all");
        ok(s, "place template test:row 5 80 8");
        ok(s, "setblock 11 79 11 stone");
        ok(s, "place template test:row 11 80 11 clockwise_90 none 1.0 7 strict");
        let w = &mut *s.levels[0].world;
        let turned = IVec3::new(11, 80, 11);
        assert_eq!(w.get_block(turned), Some(banner::standing(0, 7)));
        assert_eq!(w.get_block(turned + IVec3::Z), Some(bees::block(false, Facing::West, 4)));
        assert_eq!(w.get_block(turned + 2 * IVec3::Z), Some(skulls::floor(skulls::Kind::Player, 4)));
        for i in 0..3 {
            assert!(w.same_contents(SRC + i * IVec3::X, turned + i * IVec3::Z));
        }
        assert_eq!(w.banner_item_at(DST), Some(flag));
        let hive = w.beehive(DST + IVec3::X).unwrap();
        assert_eq!(hive.honey, 4);
        assert_eq!(hive.bees[1], Some(Occupant::natural(31)));
        let skull = DST + 2 * IVec3::X;
        assert_eq!(w.block_entity_item(skull, w.get_block(skull).unwrap()), Some(head));
        assert!(w.drops.is_empty());
        let level = &mut s.levels[0];
        tick(level);
        assert!(level.entities.mobs.is_empty(), "replacement released old occupants");
        level.world.release_hive_bees(level.entities, DST + IVec3::X);
        assert_eq!(level.entities.mobs.len(), 2);
        let released = &level.entities.mobs[0];
        assert_eq!(released.name.as_str(), Some("Clover"));
        assert_eq!((released.health, released.age), (8., -1085));
        assert!(released.silent() && released.tags.has("keeper") && released.effects.has(Effect::Speed));
        assert_eq!(released.bee.unwrap().hive, Some((DST + IVec3::X).to_array()));
        assert!(released.bee.unwrap().nectar);
        assert_ne!(released.uuid, Uuid(123));
    });
}

#[test]
fn moving_a_row_clears_the_sources_and_does_not_duplicate_their_drops() {
    scene("move", |s, _| {
        let (flag, head) = populate(s.levels[0].world, SRC);
        let hive = s.levels[0].world.beehive(SRC + IVec3::X).unwrap().clone();
        ok(s, "clone 5 80 4 7 80 4 5 80 8 replace move");
        let level = &mut s.levels[0];
        let w = &mut *level.world;
        for i in 0..3 {
            assert_eq!(w.get_block(SRC + i * IVec3::X), Some(Block::AIR));
        }
        assert!(w.banner_entity(SRC).is_none() && w.beehive(SRC + IVec3::X).is_none());
        assert_eq!(w.banner_item_at(DST), Some(flag));
        assert_eq!(w.beehive(DST + IVec3::X), Some(&hive));
        assert_eq!(block_data(w, DST + IVec3::X).unwrap().get("flower_pos"), Some(&Tag::IntArray(vec![-7, 81, 22])));
        assert!(w.drops.is_empty() && level.entities.mobs.is_empty());
        // No intervening tick to clear the records of recently broken blocks.
        w.set_block(SRC, banner::standing(0, 3));
        assert!(w.destroy_block(SRC, true));
        assert!(w.destroy_block(DST, true));
        assert!(w.destroy_block(DST + 2 * IVec3::X, true));
        assert_eq!(w.drops, [(SRC, Stack::new(flag.item, 1)), (DST, flag), (DST + 2 * IVec3::X, head)]);
        w.release_hive_bees(level.entities, DST + IVec3::X);
        w.release_hive_bees(level.entities, DST + IVec3::X);
        assert_eq!(level.entities.mobs.len(), 2);
        assert_eq!(level.entities.mobs[0].name.as_str(), Some("Clover"));
        assert_ne!(level.entities.mobs[0].uuid, Uuid(123));
        assert!(level.entities.mobs[0].worn(Slot::MainHand).is_none());
        assert!(!level.entities.mobs[0].can_pick_up_loot);
        tick(level);
        assert_eq!(level.entities.mobs.len(), 2, "no queued release from the old hive");
    });
}

fn tick(level: &mut LevelRef<'_>) {
    let ctx = Ctx {
        players: vec![],
        spawn_light: SpawnLight::DAY,
        daylight: 1.,
        spawning: false,
        raining: false,
        dimension: LEVEL,
    };
    level.world.tick_beehives(level.entities, 0.05, &ctx);
}

#[test]
fn empty_template_and_clone_clear_every_field_even_when_the_state_is_unchanged() {
    scene("clear", |s, root| {
        let file = save(s, root);
        let blocks = file.list("blocks").unwrap();
        for (i, id) in ["minecraft:banner", "minecraft:beehive", "minecraft:skull"].iter().enumerate() {
            let nbt = blocks[i].as_compound().unwrap().compound("nbt").unwrap();
            assert_eq!(nbt.string("id"), Some(*id));
            assert_eq!(nbt.len(), if i == 1 { 2 } else { 1 });
            if i == 1 {
                assert_eq!(nbt.list("bees"), Some(&[][..]));
            }
        }
        for clone in [false, true] {
            populate(s.levels[0].world, DST);
            for x in 5..=7 {
                ok(s, &format!("execute unless blocks {x} 80 4 {x} 80 4 {x} 80 8 all"));
            }
            if clone {
                ok(s, "clone 5 80 4 7 80 4 5 80 8");
            } else {
                edit(s, Action::Load);
            }
            ok(s, "execute if blocks 5 80 4 7 80 4 5 80 8 all");
            let level = &mut s.levels[0];
            tick(level);
            let w = &mut *level.world;
            assert!(w.banner_entity(DST).is_none());
            let hive = DST + IVec3::X;
            assert_eq!(w.beehive(hive).unwrap(), &bees::HiveItem { honey: 4, ..Default::default() });
            assert!(!block_data(w, hive).unwrap().contains("flower_pos"));
            assert_eq!(w.kept(DST + 2 * IVec3::X), Default::default());
            assert!(w.drops.is_empty() && level.entities.mobs.is_empty());
        }
    });
}

#[test]
fn commands_compare_each_field_and_an_overlapping_move_reads_every_source_first() {
    scene("commands", |s, _| {
        populate(s.levels[0].world, SRC);
        let compare = "execute if blocks 5 80 4 7 80 4 5 80 8 all";
        for change in [
            "data modify block 5 80 8 patterns[0].color set value 'red'",
            "data remove block 5 80 8 components",
            "data remove block 5 80 8 CustomName",
            "data remove block 6 80 8 flower_pos",
            "data modify block 6 80 8 bees[1].ticks_in_hive set value 3",
            "data modify block 6 80 8 bees[0].entity_data.CustomName set value 'Rose'",
            "data remove block 7 80 8 profile",
            "data remove block 7 80 8 note_block_sound",
            "data remove block 7 80 8 custom_name",
        ] {
            ok(s, "clone 5 80 4 7 80 4 5 80 8");
            ok(s, compare);
            ok(s, change);
            assert_eq!(s.run(0, OP, compare).errors, ["Test failed"], "{change}");
        }
        ok(s, "setblock 6 79 4 stone");
        ok(s, "clone 5 80 4 7 80 4 6 80 4 replace move");
        ok(s, "execute if blocks 6 80 4 7 80 4 5 80 8 all");
        ok(s, r#"execute if data block 8 80 4 profile{name:"Ada"}"#);
        assert_eq!(s.levels[0].world.get_block(SRC), Some(Block::AIR));
        tick(&mut s.levels[0]);
        assert!(s.levels[0].world.drops.is_empty() && s.levels[0].entities.mobs.is_empty());
    });
}

#[test]
fn only_three_live_bees_can_be_loaded_and_they_cannot_bring_equipment_or_passengers() {
    scene("occupants", |s, _| {
        ok(
            s,
            concat!(
                "data merge block 6 80 4 {bees:[",
                "{entity_data:{id:'minecraft:pig'}},{entity_data:{id:'bee',Health:0f}},",
                "{entity_data:{id:'bee',CustomName:'Poppy',UUID:[I;0,0,0,123],Passengers:[{id:'pig'}],",
                "equipment:{mainhand:{id:'diamond'}},InLove:300,NoAI:1b,HasStung:1b},ticks_in_hive:100},",
                "{entity_data:{id:'bee',HasNectar:1b,Age:-50,AgeLocked:1b,ForcedAge:4},ticks_in_hive:100},",
                "{entity_data:{id:'bee'}},",
                "{entity_data:{id:'bee',CustomName:'Fourth'}}]}"
            ),
        );
        let level = &mut s.levels[0];
        let hive = SRC + IVec3::X;
        let data = block_data(level.world, hive).unwrap();
        let bees = data.list("bees").unwrap();
        assert_eq!(bees.len(), 3);
        let bee = bees[0].as_compound().unwrap().compound("entity_data").unwrap();
        assert_eq!(bee.string("CustomName"), Some("Poppy"));
        assert!(!bee.contains("UUID") && !bee.contains("Passengers") && !bee.contains("equipment"));
        assert_eq!(bees[1].as_compound().unwrap().int("min_ticks_in_hive"), Some(2400));
        assert!(level.entities.mobs.is_empty());
        level.world.release_hive_bees(level.entities, hive);
        assert_eq!(level.entities.mobs.len(), 3);
        let first = &level.entities.mobs[0];
        assert!(first.no_ai() && first.bee.unwrap().stung);
        assert!(first.worn(Slot::MainHand).is_none());
        assert_eq!(first.animal.as_ref().unwrap().love, 10.);
        assert_ne!(first.uuid, Uuid(123));
        let locked = &level.entities.mobs[1];
        assert!(locked.bee.unwrap().nectar && locked.baby && locked.age_locked);
        assert_eq!((locked.age, locked.forced_age), (-50, 4));
        assert!(level.world.drops.is_empty());
    });
}

#[test]
fn wall_blocks_and_nest_survive_a_restart_without_reverting_another_hives_flower() {
    scene("restart", |s, root| {
        let (store, damage) = RegionStore::open(root.join("regions"), true).unwrap();
        assert!(damage.is_empty());
        s.levels[0].world.attach_regions(store, Some(Default::default()), 0, true);
        s.levels[0].world.load_test_column(IVec2::X, 64);
        for x in [5, 7, 37, 39] {
            ok(s, &format!("setblock {x} 80 5 stone"));
        }
        ok(
            s,
            r#"setblock 5 80 4 blue_wall_banner[facing=north]{CustomName:{text:"Quay",color:"gold"},patterns:[{pattern:"cross",color:"light_blue"}]}"#,
        );
        ok(
            s,
            r#"setblock 6 80 4 bee_nest[facing=west,honey_level=3]{flower_pos:[I;1,73,-5],bees:[{entity_data:{id:"minecraft:bee"},ticks_in_hive:74,min_ticks_in_hive:600}]}"#,
        );
        ok(
            s,
            r#"setblock 7 80 4 player_wall_head[facing=north]{profile:"Ada",custom_name:{text:"Lookout",bold:true},note_block_sound:"entity.bee.loop"}"#,
        );
        save(s, root);
        ok(s, "place template test:row 37 80 4");
        ok(s, "execute if blocks 5 80 4 7 80 4 37 80 4 all");
        let far = IVec3::new(37, 80, 4);
        let expected = [far, far + IVec3::X, far + 2 * IVec3::X].map(|p| block_data(s.levels[0].world, p).unwrap());
        let flag = s.levels[0].world.banner_entity(far).unwrap().name.text().unwrap();
        let head = s.levels[0].world.kept(far + 2 * IVec3::X).name.text().unwrap();
        assert_eq!(flag.spans().next().unwrap().style.color, Some(0xffaa00));
        assert_eq!(head.spans().next().unwrap().style.bold, Some(true));
        s.levels[0].world.unload_test_column(IVec2::X);
        ok(s, "data modify block 6 80 4 flower_pos set value [I;9,77,1]");

        // The first column lives in the level file and the second in a region.
        let storage = Storage::new(root);
        let w = &mut *s.levels[0].world;
        w.save_records(Vec::new());
        w.flush_regions().unwrap();
        let mut level = LevelInfo { seed: 1, player: None, props: Default::default() };
        level.props.insert(REGION_KEY.into(), w.region_chunks_to_string());
        level.props.insert(GENERATION_KEY.into(), w.save_generation().to_string());
        level.props.insert("workstations".into(), w.workstations_to_string());
        level.props.insert("beehives".into(), w.beehives_to_string());
        let hives: serde_json::Value = serde_json::from_str(&level.props["beehives"]).unwrap();
        assert_eq!(hives["flowers"], serde_json::json!([[[6, 80, 4], [9, 77, 1]]]));
        level.props.insert("kept".into(), w.kept_to_string());
        storage.save_level(&level).unwrap();
        *w = World::new_headless(Arc::new(Generator::new(1)), Default::default(), 2);
        let saved = storage.load_level().unwrap().props;
        let (store, damage) = RegionStore::open(root.join("regions"), true).unwrap();
        assert!(damage.is_empty());
        w.attach_regions(
            store,
            Some(World::parse_region_chunks(&saved[REGION_KEY])),
            saved[GENERATION_KEY].parse().unwrap(),
            true,
        );
        w.load_workstations(&saved["workstations"]);
        w.load_beehives(&saved["beehives"]);
        w.load_kept(&saved["kept"]);
        w.load_test_column(IVec2::ZERO, 64);
        w.load_test_column(IVec2::X, 64);
        for (i, data) in expected.into_iter().enumerate() {
            assert_eq!(block_data(w, far + i as i32 * IVec3::X).unwrap(), data);
        }
        assert_eq!(w.get_block(far + IVec3::X), Some(bees::block(true, Facing::West, 3)));
        assert_eq!(w.beehive(far + IVec3::X).unwrap().bees[0], Some(Occupant::natural(74)));
        assert_eq!(block_data(w, SRC + IVec3::X).unwrap().get("flower_pos"), Some(&Tag::IntArray(vec![9, 77, 1])));
        ok(s, "execute unless blocks 6 80 4 6 80 4 38 80 4 all");
    });
}
