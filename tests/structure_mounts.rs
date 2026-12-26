//! Mounts use the same data in commands, saved structures and jigsaw pieces.

mod common;

use std::fs;
use std::path::Path;
use std::sync::Arc;

use glam::{DVec3, IVec2, IVec3};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::{LevelRef, PlayerRef, Server};
use voxelcraft::datapack::{DataPackConfig, PackManager};
use voxelcraft::entity::holder::Uuid;
use voxelcraft::entity::{Ctx, Entities, MobKind, PlayerId, mounts};
use voxelcraft::inventory::Stack;
use voxelcraft::item::Item;
use voxelcraft::nbt::{Tag, binary};
use voxelcraft::rules::{GameMode, GameRules};
use voxelcraft::session::PlayerSession;
use voxelcraft::simulation::lighting::SpawnLight;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::structure_block::{Action, Entity, Mode};
use voxelcraft::world::terrain::{Dimension, Generator};

const EDITOR: IVec3 = IVec3::new(8, 80, 8);
const LEVEL: Dimension = Dimension::Overworld;
const OP: PermissionLevel = PermissionLevel::Gamemasters;

fn game(name: &str, test: impl FnOnce(&mut Server<'_>, &Path)) {
    let root = common::world_dir("structure-mounts", name);
    let mut world = World::new_headless(Arc::new(Generator::new(1)), Default::default(), 2);
    world.load_test_column(IVec2::ZERO, 64);
    assert!(world.set_block(EDITOR, Block::STRUCTURE_BLOCK));
    let mut session = PlayerSession::new(PlayerId::HOST, EDITOR.as_dvec3() + DVec3::new(0.5, -1.0, 3.5));
    session.mode = GameMode::Creative;
    session.operator = true;
    let mut entities = Entities::new(1);
    let rules = GameRules::default();
    let mut manager = PackManager::open(Some(&root), &DataPackConfig::default());
    let player = PlayerRef { name: "Ada".into(), selected: 0, session: &mut session };
    let level = LevelRef { dimension: LEVEL, world: &mut world, entities: &mut entities };
    let mut server = Server::new(vec![player], LEVEL, vec![level], &rules, 1);
    server.packs = Some(&mut manager);
    test(&mut server, &root);
    fs::remove_dir_all(root).unwrap();
}

#[track_caller]
fn run(server: &mut Server<'_>, command: &str) -> String {
    let reply = server.run(0, OP, command);
    assert!(reply.errors.is_empty(), "command failed with {} errors", reply.errors.len());
    reply.feedback.join("\n")
}

fn edit(server: &mut Server<'_>, action: Action) {
    let (mode, offset, message) = match action {
        Action::Save => (Mode::Save, IVec3::X, "Structure saved"),
        Action::Load => (Mode::Load, IVec3::Z * 5, "Structure loaded"),
        _ => unreachable!(),
    };
    let edit = Entity {
        name: "test:stable".into(),
        mode,
        offset,
        size: IVec3::ONE,
        ignore_entities: false,
        ..Entity::default()
    };
    let reply = server.edit_structure(0, OP, LEVEL, EDITOR, action, edit);
    assert!(reply.as_ref().is_some_and(|s| s.starts_with(message)), "{reply:?}");
}

fn reload(server: &mut Server<'_>) {
    let mut props = Default::default();
    let entities = &mut *server.levels[0].entities;
    entities.save_props(&mut props);
    *entities = Entities::new(1);
    entities.load_props(&props);
}

fn tick(server: &mut Server<'_>, ticks: usize) {
    let ctx = Ctx {
        spawn_light: SpawnLight::DAY,
        players: vec![],
        daylight: 1.,
        spawning: false,
        raining: false,
        dimension: LEVEL,
    };
    let level = &mut server.levels[0];
    for _ in 0..ticks {
        level.entities.update(0.05, level.world, &ctx);
    }
}

fn mount<'a>(server: &'a Server<'_>, i: usize) -> &'a mounts::State {
    server.levels[0].entities.mobs[i].mount.as_deref().unwrap()
}

#[test]
fn saved_donkey_keeps_its_owner_and_pack_in_load_template_and_jigsaw() {
    game("donkey", |s, root| {
        // Use an ordinary rolled donkey, independently of the summon reader.
        run(s, "setblock 9 80 8 jigsaw[orientation=down_north]{name:'test:door',final_state:'minecraft:stone'}");
        let e = &mut *s.levels[0].entities;
        e.spawn(MobKind::Donkey, DVec3::new(9.5, 80.5, 8.5));
        e.ensure_mob_ids();
        let donkey = &mut e.mobs[0];
        let original = Uuid(42);
        donkey.uuid = original;
        let id = mounts::MOB_VEHICLE | donkey.uid;
        let eye = donkey.pos + DVec3::new(0., 0.8, 2.);
        let health = donkey.health;
        let state = donkey.mount.as_mut().unwrap();
        state.tame = true;
        state.owner = Some(PlayerId::HOST);
        state.temper = 45;
        let rolled = state.max_health;
        let diamonds = Stack::new(Item::DIAMOND, 7).with_name("Freight").unwrap();
        let saddle = Stack::new(Item::SADDLE, 1);
        let inv = &mut s.players[0].session.inventory;
        for stack in [Stack::new(Block::CHEST, 1), saddle] {
            inv.slots[0] = Some(stack);
            assert!(e.use_mount(eye, -DVec3::Z, 4., PlayerId::HOST, inv, 0, false));
            assert!(inv.slots[0].is_none());
        }
        assert_eq!(e.insert_vehicle(id, diamonds), None);
        e.vehicle_slots_mut(id).unwrap()[16] = Some(Stack::new(Item::EMERALD, 2));
        edit(s, Action::Save);
        let data = binary::read(&fs::read(root.join("generated/test/structure/stable.nbt")).unwrap()).unwrap();
        let nbt = data.list("entities").unwrap()[0].as_compound().unwrap().compound("nbt").unwrap();
        assert_eq!(nbt.boolean("ChestedHorse"), Some(true));
        assert_eq!(nbt.get("UUID"), Some(&Tag::IntArray(original.ints().to_vec())));
        assert_eq!(nbt.get("Owner"), Some(&Tag::IntArray(s.players[0].session.profile_uuid.ints().to_vec())));
        let slots: Vec<_> = nbt.list("Items").unwrap().iter().map(|t| t.as_compound().unwrap().int("Slot")).collect();
        assert_eq!(slots, [Some(0), Some(14)]);

        // Reopen the file with a pool that points at the same saved piece.
        common::pack(
            root,
            "stables",
            &[(
                "data/test/worldgen/template_pool/stables.json",
                r#"{
            "fallback":"minecraft:empty","elements":[{"weight":1,"element":{
                "element_type":"minecraft:single_pool_element","location":"test:stable",
                "projection":"rigid","processors":"minecraft:empty"}}]}"#,
            )],
        );
        *s.packs.as_deref_mut().unwrap() = PackManager::open(Some(root), &DataPackConfig::default());
        edit(s, Action::Load);
        run(s, "place template test:stable 5 80 8");
        run(s, "place jigsaw test:stables test:door 1 8 81 4");
        s.levels[0].entities.ensure_mob_ids();
        reload(s);
        let e = &*s.levels[0].entities;
        assert_eq!(e.mobs.len(), 4);
        assert_eq!(e.mobs.iter().filter(|m| m.uuid == original).count(), 1);
        for m in &e.mobs {
            let state = m.mount.as_ref().unwrap();
            assert!(state.chest && state.tame && m.equipment.is_empty());
            assert_eq!(m.health, health);
            assert_eq!((state.temper, state.owner, state.max_health), (45, Some(PlayerId::HOST), rolled));
            let slots = e.vehicle_slots(mounts::MOB_VEHICLE | m.uid).unwrap();
            assert_eq!(slots, &state.slots);
            assert_eq!(
                (slots[0], slots[1], slots[2], slots[16]),
                (Some(saddle), None, Some(diamonds), Some(Stack::new(Item::EMERALD, 2)))
            );
        }

        // Only the manual Load copy dies. Count the drops after its death animation.
        run(s, "kill @e[type=donkey,x=8.5,y=80.5,z=13.5,distance=..1]");
        tick(s, 40);
        let e = &*s.levels[0].entities;
        assert_eq!(e.mobs.len(), 3);
        let drops =
            |item| e.items.iter().filter(|i| i.stack.item == item).map(|i| u32::from(i.stack.count)).sum::<u32>();
        assert_eq!([Block::CHEST.into(), Item::SADDLE, Item::DIAMOND, Item::EMERALD].map(drops), [1, 1, 7, 2]);
    });
}

#[test]
fn commands_change_the_pack_independently_of_the_saddle_and_owner() {
    game("mule", |s, _| {
        run(
            s,
            "summon mule 9.5 80.5 8.5 {Tame:1b,Temper:110,ChestedHorse:1b,equipment:{saddle:{id:saddle}},\
             Items:[{id:diamond,count:90},{Slot:14b,id:bread,count:3},{Slot:15b,id:emerald},{Slot:-1b,id:emerald},\
             {Slot:4294967296L,id:emerald},{Slot:1b,id:iron_sword,count:5},{Slot:2b,id:diamond,count:100},\
             {Slot:3b,id:diamond,count:5,components:{'minecraft:max_stack_size':3}},{Slot:14b,id:diamond,count:0},\
             {Slot:14b,id:air},{Slot:14b,id:emerald,count:4294967297L}]}",
        );
        let of = "entity @e[type=mule,limit=1]";
        run(s, &format!("data modify {of} Owner set from entity @s UUID"));
        assert!(run(s, "execute as @e[type=mule] on owner if entity @s[name=Ada]").contains("Test passed"));
        let state = mount(s, 0);
        assert_eq!((state.temper, state.owner), (100, Some(PlayerId::HOST)));
        assert_eq!(state.slots[2], Some(Stack::new(Item::DIAMOND, 64)));
        assert_eq!(state.slots[3].unwrap().count, 1);
        assert_eq!(state.slots[5].unwrap().count, 3);
        assert_eq!(state.slots[16], Some(Stack::new(Item::BREAD, 3)));
        assert_eq!(state.slots.iter().flatten().count(), 5);
        run(s, &format!("data modify {of} Items[{{Slot:14b}}].count set value 6"));
        assert!(run(s, &format!("data get {of} Items[{{Slot:14b}}].count")).ends_with(": 6"));
        run(s, &format!("data remove {of} Tame"));
        reload(s);
        let state = mount(s, 0);
        assert!(!state.tame && state.chest && state.saddled());
        assert_eq!(state.owner, Some(PlayerId::HOST));
        assert_eq!(state.slots[16], Some(Stack::new(Item::BREAD, 6)));
        assert!(!state.accepts(MobKind::Mule, 2, Item::DIAMOND));
        run(s, &format!("data remove {of} Owner"));
        run(s, &format!("data remove {of} ChestedHorse"));
        run(s, &format!("data merge {of} {{Items:[{{Slot:0b,id:diamond}}]}}"));
        let state = mount(s, 0);
        assert!(!state.chest && state.owner.is_none() && state.saddled());
        assert!(state.slots[2..].iter().all(Option::is_none));
        assert!(s.levels[0].entities.items.is_empty());
    });
}

#[test]
fn both_llamas_size_the_chest_before_reading_cargo_and_clear_hidden_slots() {
    game("llamas", |s, root| {
        for id in ["llama", "trader_llama"] {
            s.levels[0].entities.mobs.clear();
            run(
                s,
                &format!(
                    "summon {id} 9.5 80.5 8.5 {{Tame:1b,Temper:100,ChestedHorse:1b,Variant:8,Strength:2,\
                DespawnDelay:431,equipment:{{body:{{id:blue_carpet}}}},Items:[{{Slot:0b,id:diamond}},\
                {{Slot:5b,id:bread,count:5}},{{Slot:6b,id:emerald}},{{Slot:14b,id:emerald}}]}}"
                ),
            );
            edit(s, Action::Save);
            *s.packs.as_deref_mut().unwrap() = PackManager::open(Some(root), &DataPackConfig::default());
            s.levels[0].entities.mobs.clear();
            edit(s, Action::Load);
            reload(s);
            let state = mount(s, 0);
            assert_eq!((state.strength, state.temper, state.variant), (2, 30, 3));
            assert_eq!(state.slots[1].unwrap().item, Item::from_name("blue_carpet").unwrap());
            assert_eq!(state.slots[2], Some(Stack::new(Item::DIAMOND, 1)));
            assert_eq!(state.slots[7], Some(Stack::new(Item::BREAD, 5)));
            assert_eq!(state.slots.iter().flatten().count(), 3);
            let of = format!("entity @e[type={id},limit=1]");
            if id == "trader_llama" {
                assert!(run(s, &format!("data get {of} DespawnDelay")).ends_with(": 431"));
            }
            run(s, &format!("data merge {of} {{Strength:0}}"));
            assert_eq!(mount(s, 0).strength, 1);
            run(s, &format!("data merge {of} {{Strength:10}}"));
            let state = mount(s, 0);
            assert_eq!(state.strength, 5);
            assert!(state.slots[5..].iter().all(Option::is_none));
            run(s, &format!("data modify {of} Items append value {{Slot:14b,id:emerald,count:2}}"));
            assert_eq!(mount(s, 0).slots[16], Some(Stack::new(Item::EMERALD, 2)));
            run(s, &format!("data remove {of} Items"));
            assert!(mount(s, 0).slots[2..].iter().all(Option::is_none));
            assert!(mount(s, 0).chest && mount(s, 0).slots[1].is_some());
        }
    });
}

#[test]
fn related_mounts_keep_their_own_fields_and_cannot_grow_a_pack() {
    game("kinds", |s, _| {
        s.levels[0].world.maps.game_ticks = 1000;
        let owner = voxelcraft::commands::offline_uuid("Ada");
        let boost = "item_based_steering:{boosting:1b,boost_time:41,boost_time_total:900}";
        let cases = [
            (
                "horse",
                "Tame:1b,Variant:1030,EatingHaystack:1b,Health:18f,\
                attributes:[{id:'minecraft:max_health',base:22d},{id:movement_speed,base:0.24d},{id:jump_strength,base:0.82d}],\
                equipment:{saddle:{id:saddle},body:{id:diamond_horse_armor}}",
            ),
            ("zombie_horse", "Tame:1b,Temper:9,Age:-20,equipment:{body:{id:iron_horse_armor}}"),
            ("skeleton_horse", "SkeletonTrap:1b,SkeletonTrapTime:123,Age:-20"),
            ("camel", "Tame:0b,LastPoseTick:-960L"),
            ("camel_husk", "Tame:0b,LastPoseTick:-960L"),
            ("nautilus", "equipment:{saddle:{id:saddle},body:{id:iron_nautilus_armor}}"),
            ("zombie_nautilus", "variant:'minecraft:warm'"),
            ("pig", boost),
            ("strider", boost),
            ("happy_ghast", "Age:-20,equipment:{body:{id:red_harness}}"),
        ];
        for (id, fields) in cases {
            run(
                s,
                &format!(
                    "summon {id} 9.5 80.5 8.5 {{Owner:'{owner}',ChestedHorse:1b,Strength:5,Items:[{{id:diamond}}],{fields}}}"
                ),
            );
        }
        let horse = mount(s, 0);
        assert_eq!((horse.variant, horse.marking, horse.eating), (6, 4, true));
        assert_eq!((horse.max_health, horse.speed, horse.jump), (22., 0.24, 0.82));
        assert_eq!(s.levels[0].entities.mobs[0].health, 18.);
        assert!(horse.saddled() && horse.slots[1].unwrap().item == Item::DIAMOND_HORSE_ARMOR);
        assert_eq!(mount(s, 1).slots[1].unwrap().item, Item::IRON_HORSE_ARMOR);
        assert_eq!(s.levels[0].entities.mobs[2].undead_mount.trap_age, 123);
        for i in [3, 4] {
            let camel = mount(s, i);
            assert!(camel.tame && camel.camel_sitting && camel.pose_time == 40);
        }
        for i in [5, 6] {
            assert!(mount(s, i).tame && mount(s, i).owner == Some(PlayerId::HOST));
        }
        assert_eq!(mount(s, 6).variant, 1);
        for i in [7, 8] {
            assert_eq!((mount(s, i).boost_ticks, mount(s, i).boost_total), (41, 900));
            assert_eq!(mount(s, i).owner, None);
        }
        assert!(mount(s, 9).slots[1].is_some());
        edit(s, Action::Save);
        edit(s, Action::Load);
        let mobs = &s.levels[0].entities.mobs;
        assert_eq!(mobs.len(), 2 * cases.len());
        for (i, (id, _)) in cases.iter().enumerate() {
            let copy = mount(s, i + cases.len());
            assert_eq!(copy.save(), mount(s, i).save(), "{id}");
            assert!(!copy.chest && copy.slots[2..].iter().all(Option::is_none), "{id}");
            assert!(mobs[i + cases.len()].equipment.is_empty(), "{id}");
        }
        assert_eq!(mobs[2 + cases.len()].undead_mount.trap_age, 123);
        for i in [1, 2, 9] {
            let young = &mobs[i + cases.len()];
            assert!(young.baby && young.age == -20);
        }
        run(s, "data remove entity @e[type=nautilus,limit=1,sort=nearest] Owner");
        assert_eq!(
            s.levels[0]
                .entities
                .mobs
                .iter()
                .filter(|m| m.kind == MobKind::Nautilus && !m.mount.as_ref().unwrap().tame)
                .count(),
            1
        );
    });
}

#[test]
fn a_mount_keeps_an_online_profile_uuid_after_the_player_number_changes() {
    game("returning-owner", |s, _| {
        let id = Uuid(0x00000001_00000002_00000003_00000004);
        s.players[0].session.profile_uuid = id;
        run(s, "summon donkey 9.5 80.5 8.5 {Tame:1b,Owner:'Ada'}");
        assert_eq!(mount(s, 0).owner, Some(PlayerId::HOST));
        edit(s, Action::Save);
        s.levels[0].entities.mobs.clear();
        edit(s, Action::Load);
        reload(s);
        s.levels[0].entities.refresh_player_references([(Uuid(5), PlayerId::HOST)]);
        assert!(mount(s, 0).owner.is_none());
        assert!(run(s, "execute if entity @e[type=donkey,nbt={Owner:[I;1,2,3,4]}]").contains("Test passed"));
        s.levels[0].entities.refresh_player_references([(id, PlayerId(7))]);
        assert_eq!(mount(s, 0).owner, Some(PlayerId(7)));
    });
}

#[test]
fn a_disconnected_owner_survives_a_template_and_a_save_without_claiming_a_seat() {
    game("owner", |s, _| {
        run(s, "summon donkey 9.5 80.5 8.5 {Tame:1b,Owner:[I;1,2,3,4]}");
        run(s, "summon mule 9.5 80.5 8.5 {Tame:1b}");
        let mule = s.levels[0].entities.mobs[1].mount.as_mut().unwrap();
        mule.owner = Some(PlayerId(73));
        mule.rider = Some(PlayerId(3));
        edit(s, Action::Save);
        s.levels[0].entities.mobs.clear();
        edit(s, Action::Load);
        assert!(!mount(s, 1).ridden());
        reload(s);
        assert_eq!(mount(s, 1).owner, Some(PlayerId(73)));
        assert!(!mount(s, 1).ridden());
        assert!(run(s, "execute if entity @e[type=donkey,nbt={Tame:1b,Owner:[I;1,2,3,4]}]").contains("Test passed"));
        let profile = s.players[0].session.profile_uuid;
        s.players[0].session.profile_uuid = Uuid(0x00000001_00000002_00000003_00000004);
        assert!(run(s, "execute as @e[type=donkey] on owner if entity @s[name=Ada]").contains("Test passed"));
        s.players[0].session.profile_uuid = profile;
        run(s, "data modify entity @e[type=donkey,limit=1] Owner set from entity @s UUID");
        assert_eq!(mount(s, 0).owner, Some(PlayerId::HOST));
        run(s, "data remove entity @e[type=donkey,limit=1] Owner");
        assert!(mount(s, 0).owner.is_none() && mount(s, 0).tame);
    });
}

#[test]
fn a_young_mount_keeps_its_gear_but_has_no_adult_menu() {
    game("young", |s, _| {
        run(
            s,
            "summon mule 9.5 80.5 8.5 {Owner:'Ada',Tame:1b,Age:-400,ForcedAge:100,AgeLocked:1b,\
            ChestedHorse:1b,equipment:{saddle:{id:saddle}}}",
        );
        run(
            s,
            "summon horse 9.5 80.5 8.5 {equipment:{body:{id:stick,count:3,components:{'minecraft:equippable':{slot:body}}}}}",
        );
        run(s, "summon happy_ghast 9.5 80.5 8.5 {Age:-3,AgeLocked:1b}");
        edit(s, Action::Save);
        s.levels[0].entities.mobs.clear();
        edit(s, Action::Load);
        reload(s);
        tick(s, 4);
        let mobs = &s.levels[0].entities.mobs;
        assert_eq!(mobs.len(), 3);
        let mule = &mobs[0];
        assert!(mule.baby && mule.age_locked && !mounts::has_mount_screen(mule));
        assert!(mount(s, 0).saddled());
        assert_eq!((mule.age, mule.forced_age, mount(s, 0).owner), (-400, 100, Some(PlayerId::HOST)));
        let gear = mount(s, 1).slots[1].unwrap();
        assert_eq!((gear.item, gear.count), (Item::STICK, 1));
        assert!(gear.equippable().is_some() && mobs[1].equipment.is_empty());
        assert_eq!(mobs[2].age, -3);
        run(s, "data merge entity @e[type=mule,limit=1] {Age:0,AgeLocked:0b}");
        assert!(mounts::has_mount_screen(&s.levels[0].entities.mobs[0]));
        run(s, "data remove entity @e[type=happy_ghast,limit=1] AgeLocked");
        tick(s, 4);
        assert!(!s.levels[0].entities.mobs[2].is_baby());
    });
}
