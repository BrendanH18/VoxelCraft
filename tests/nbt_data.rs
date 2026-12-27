//! v1.5 Track 3: NBT paths, `/data`, `/execute store`, `/execute if data`,
//! `/summon` with NBT, the `nbt=` selector option and `/bossbar`, run in a
//! headless game. Messages come from the 26.3 client's `en_us.json`; see
//! `docs/verification/2026-12-04-v1.5-track-3-nbt-data-bossbar.md`.
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::bossbar::{BossBars, Color, Style};
use voxelcraft::commands::data::CommandStorage;
use voxelcraft::commands::{LevelRef, PlayerRef, Reply, Server};
use voxelcraft::entity::{Entities, MobKind, PlayerId};
use voxelcraft::item::Item;
use voxelcraft::rules::GameRules;
use voxelcraft::session::PlayerSession;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::terrain::{Dimension, Generator};

#[path = "nbt_data/entity_flags.rs"]
mod entity_flags;
#[path = "nbt_data/give.rs"]
mod give;

const FEET: DVec3 = DVec3::new(8.5, 150.0, 8.5);

/// A host "Ada" and a guest "Bo", in an empty sky, with the world's
/// command storage and boss bars.
struct Game {
    world: World,
    entities: Entities,
    rules: GameRules,
    players: Vec<(&'static str, PlayerSession)>,
    storage: CommandStorage,
    bars: BossBars,
}

impl Game {
    fn new() -> Self {
        let mut saved = rustc_hash::FxHashMap::default();
        saved.insert(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        let mut world = World::new_headless(Arc::new(Generator::new(1)), saved, 2);
        let loaded = |world: &World| {
            [-1, 0, 1].iter().all(|x| [-1, 0, 1].iter().all(|z| world.is_loaded(IVec3::new(x * 16, 150, z * 16))))
        };
        for _ in 0..10_000 {
            world.update(FEET);
            if loaded(&world) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(loaded(&world));
        let host = PlayerSession::new(PlayerId::HOST, FEET);
        let guest = PlayerSession::new(PlayerId(1), FEET + DVec3::X * 4.0);
        Self {
            world,
            entities: Entities::new(1),
            rules: GameRules::default(),
            players: vec![("Ada", host), ("Bo", guest)],
            storage: CommandStorage::default(),
            bars: BossBars::default(),
        }
    }

    fn run(&mut self, line: &str) -> (Reply, i32) {
        let players =
            self.players.iter_mut().map(|(name, session)| PlayerRef { name: name.to_string(), selected: 0, session });
        let players = players.collect();
        let levels =
            vec![LevelRef { dimension: Dimension::Overworld, world: &mut self.world, entities: &mut self.entities }];
        let mut server = Server::new(players, Dimension::Overworld, levels, &self.rules, 7);
        server.storage = Some(&mut self.storage);
        server.bossbars = Some(&mut self.bars);
        let reply = server.run(0, PermissionLevel::Owners, line);
        (reply, 0)
    }

    /// The feedback of a command that works.
    #[track_caller]
    fn ok(&mut self, line: &str) -> String {
        let (reply, _) = self.run(line);
        assert_eq!(reply.errors, Vec::<String>::new(), "{line}");
        reply.feedback.join("\n")
    }

    /// The first error line of one that doesn't.
    #[track_caller]
    fn err(&mut self, line: &str) -> String {
        let (reply, _) = self.run(line);
        assert!(reply.feedback.is_empty(), "{line}: {reply:?}");
        reply.errors.first().unwrap_or_else(|| panic!("{line} worked")).clone()
    }

    fn mob(&self, kind: MobKind) -> &voxelcraft::entity::Mob {
        self.entities.mobs.iter().find(|m| m.kind == kind).expect("the mob")
    }
}

#[test]
fn data_on_storage_follows_paths() {
    let mut g = Game::new();
    assert_eq!(g.ok("data merge storage test {a:1,b:{c:[1,2,3]}}"), "Modified storage minecraft:test");
    assert_eq!(g.ok("data get storage test b.c[1]"), "Storage minecraft:test has the following contents: 2");
    g.ok("data modify storage test b.c append value 4");
    g.ok("data modify storage test b.c prepend value 0");
    assert_eq!(g.ok("data get storage test b.c"), "Storage minecraft:test has the following contents: [0, 1, 2, 3, 4]");
    assert_eq!(g.err("data modify storage test b.c insert 9 value 5"), "Invalid list index: 9");
    assert_eq!(g.err("data get storage test b.d"), "Found no elements matching b.d");
    assert_eq!(g.err("data get storage test b.c[]"), "This argument accepts a single NBT value");
    assert_eq!(
        g.err("data merge storage test {a:1}"),
        "Nothing changed. The specified properties already have these values"
    );
    assert_eq!(g.ok("data remove storage test b.c[0]"), "Modified storage minecraft:test");
    assert_eq!(g.err("data modify storage test s set string storage test b.c 1 -1"), "Expected a value: got [1,2,3,4]");
    g.ok("data modify storage test s set string storage test b.c[0]");
    assert_eq!(g.ok("data get storage test s"), "Storage minecraft:test has the following contents: \"1\"");
    g.ok("data modify storage test w set value \"abcdef\"");
    g.ok("data modify storage test s set string storage test w 1 -1");
    assert_eq!(g.ok("data get storage test s"), "Storage minecraft:test has the following contents: \"bcde\"");
    assert_eq!(g.ok("data get storage test a 2.5"), "a in storage minecraft:test after scale factor of 2.50 is 2");
    assert_eq!(g.err("data get storage test s 1"), "Can't get s; only numeric tags are allowed");
    assert_eq!(g.err("data modify storage test a merge value {x:1}"), "Expected an object: got 1");
    assert_eq!(g.err("data merge storage test {a:}"), "Expected a valid unquoted string");
    // A list element matched by a pattern.
    g.ok("data merge storage test {list:[{id:x,n:1},{id:y,n:2}]}");
    g.ok("data modify storage test list[{id:y}].n set value 7");
    assert_eq!(g.ok("data get storage test list[1].n"), "Storage minecraft:test has the following contents: 7");
    // Emptied storage isn't kept.
    g.ok("data remove storage test a");
    g.ok("data remove storage test b");
    g.ok("data remove storage test s");
    g.ok("data remove storage test w");
    g.ok("data remove storage test list");
    assert!(g.storage.is_empty());
}

#[test]
fn data_reads_and_writes_entities() {
    let mut g = Game::new();
    g.entities.spawn(MobKind::Cow, FEET + DVec3::X * 3.0);
    let cow = "@e[type=cow,limit=1]";
    assert_eq!(g.ok(&format!("data get entity {cow} Health")), "Cow has the following entity data: 10.0f");
    assert_eq!(
        g.ok(&format!("data merge entity {cow} {{Health:4f,CustomName:\"Daisy\",Tags:[\"milk\"]}}")),
        "Modified entity data of Daisy"
    );
    let m = g.mob(MobKind::Cow);
    assert_eq!((m.health, m.name.as_str(), m.tags.has("milk")), (4.0, Some("Daisy"), true));
    g.ok(&format!("data modify entity {cow} Pos[1] set value 160d"));
    assert_eq!(g.mob(MobKind::Cow).pos.y, 160.0);
    g.ok(&format!("data modify entity {cow} Motion set value [0d,0.5d,0d]"));
    assert_eq!(g.mob(MobKind::Cow).vel.y, 10.0);
    assert_eq!(g.err("data merge entity @s {Health:1f}"), "Unable to modify player data");
    assert_eq!(g.ok("data get entity @s SelectedItemSlot"), "Ada has the following entity data: 0");
    g.players[0].1.inventory.slots[0] = Some(voxelcraft::inventory::Stack::new(Item::DIAMOND, 3));
    assert_eq!(
        g.ok("data get entity @s SelectedItem"),
        "Ada has the following entity data: {count: 3, id: \"minecraft:diamond\"}"
    );
    // `nbt=`, with and without `!`.
    assert_eq!(g.ok("execute if entity @e[nbt={Tags:[\"milk\"]}]"), "Test passed. Count: 1");
    assert_eq!(g.ok("execute if entity @e[nbt=!{Tags:[\"milk\"]}]"), "Test passed. Count: 2");
    assert_eq!(g.ok("execute if entity @a[nbt={SelectedItem:{id:\"minecraft:diamond\"}}]"), "Test passed. Count: 1");
}

#[test]
fn execute_stores_and_tests_data() {
    let mut g = Game::new();
    g.entities.spawn(MobKind::Cow, FEET + DVec3::X * 3.0);
    let cow = "@e[type=cow,limit=1]";
    g.ok(&format!("data merge entity {cow} {{Health:4f}}"));
    g.ok(&format!("execute store result storage test n int 2 run data get entity {cow} Health"));
    assert_eq!(g.ok("data get storage test n"), "Storage minecraft:test has the following contents: 8");
    // A failed command stores 0.
    g.run("execute store success storage test ok byte 1 run kill @e[type=zombie]");
    assert_eq!(g.ok("data get storage test ok"), "Storage minecraft:test has the following contents: 0b");
    g.ok(&format!("execute store result entity {cow} Health float 1 run data get storage test n"));
    assert_eq!(g.mob(MobKind::Cow).health, 8.0);
    assert_eq!(g.ok("execute if data storage test n"), "Test passed. Count: 1");
    assert_eq!(g.ok("execute unless data storage test missing"), "Test passed");
    assert_eq!(g.err("execute if data storage test missing"), "Test failed");
    assert_eq!(g.ok(&format!("execute if data entity {cow} Health")), "Test passed. Count: 1");
    g.ok("bossbar add t \"Test\"");
    g.ok("execute store result bossbar t value run data get storage test n");
    assert_eq!(g.ok("bossbar get t value"), "Custom bossbar [Test] has a value of 8");
    assert_eq!(
        g.err("execute store result bossbar nope max run data get storage test n"),
        "No bossbar exists with the ID 'minecraft:nope'"
    );
    // Track 2's score target goes through the same store chain.
    assert_eq!(g.err("execute store result score @s x run say hi"), "Unknown scoreboard objective 'x'");
}

#[test]
fn summon_loads_nbt() {
    let mut g = Game::new();
    assert_eq!(
        g.ok("summon zombie ~2 ~ ~ {CustomName:\"Zed\",Health:5f,Tags:[\"boss\"],IsBaby:1b,Pos:[0d,0d,0d]}"),
        "Summoned new Zed"
    );
    let z = g.mob(MobKind::Zombie);
    assert_eq!((z.health, z.baby, z.tags.has("boss")), (5.0, true, true));
    assert_eq!(z.pos, FEET + DVec3::X * 2.0);
    assert!(g.err("summon cow ~ ~ ~ {a:").starts_with("Expected"));
    assert_eq!(g.err("summon cow ~ ~ ~ [1]"), "Expected compound tag");
}

#[test]
fn data_reads_and_writes_block_entities() {
    let mut g = Game::new();
    g.ok("setblock 10 150 10 chest");
    g.ok("data modify block 10 150 10 Items append value {Slot:3b,id:\"minecraft:diamond\",count:5}");
    let p = IVec3::new(10, 150, 10);
    let slot = g.world.chest(p).unwrap().slots[3].unwrap();
    assert_eq!((slot.item, slot.count), (Item::DIAMOND, 5));
    assert_eq!(g.ok("data get block 10 150 10 Items[0].count"), "10, 150, 10 has the following block data: 5");
    assert_eq!(g.ok("data get block 10 150 10 id"), "10, 150, 10 has the following block data: \"minecraft:chest\"");
    assert_eq!(g.err("data get block 11 150 10"), "The target block is not a block entity");
    g.ok("data modify block 10 150 10 Items set value []");
    assert!(g.world.chest(p).unwrap().slots.iter().all(Option::is_none));
}

#[test]
fn setblock_replaces_storage_in_place_and_an_identical_input_does_nothing() {
    let mut g = Game::new();
    let p = IVec3::new(10, 150, 10);
    let input = r#"setblock 10 150 10 chest{Items:[{Slot:3b,id:"minecraft:diamond",count:5}]}"#;
    g.ok(input);
    assert_eq!(g.world.chest(p).unwrap().slots[3].unwrap().count, 5);
    assert_eq!(g.err(input), "Could not set the block");
    assert_eq!(g.err("setblock 10 150 10 chest{} keep"), "Could not set the block");
    assert!(g.err("setblock 10 150 10 stone{}").contains("Block data"));
    assert_eq!(g.world.chest(p).unwrap().slots[3].unwrap().item, Item::DIAMOND);
    g.ok(r#"setblock 10 150 10 chest{Items:[{Slot:0b,id:"minecraft:stick",count:1}]} strict"#);
    let slots = g.world.chest(p).unwrap().slots;
    assert!(slots[3].is_none());
    assert!(slots[0].is_some());
    g.ok("setblock 10 150 10 chest{}");
    assert!(g.world.chest(p).unwrap().slots.iter().all(Option::is_none));
    assert_eq!(g.err("setblock 10 150 10 chest{}"), "Could not set the block");
}

#[test]
fn setblock_saves_a_pending_loot_table_without_drawing_or_retaining_old_items() {
    let mut g = Game::new();
    let p = IVec3::new(10, 150, 10);
    let input = r#"setblock 10 150 10 barrel{LootTable:"minecraft:chests/village/village_cartographer",LootTableSeed:42L,Items:[{Slot:0b,id:"minecraft:diamond",count:5}]}"#;
    g.ok(r#"setblock 10 150 10 barrel{Items:[{Slot:1b,id:"minecraft:stick",count:3}]}"#);
    g.ok(input);
    assert_eq!(g.err(input), "Could not set the block");
    assert!(g.world.chest(p).unwrap().slots.iter().all(Option::is_none));
    assert_eq!(g.world.container_loot(p).unwrap().seed, 42);
    assert!(g.ok("data get block 10 150 10 LootTable").contains("village_cartographer"));
    let same =
        r#"setblock 10 150 10 barrel{LootTable:"minecraft:chests/village/village_cartographer",LootTableSeed:42L}"#;
    assert_eq!(g.err(same), "Could not set the block");
    let mut back = Game::new();
    back.world.set_block(p, Block::BARREL);
    back.world.load_chests(&g.world.chests_to_string());
    back.world.load_kept(&g.world.kept_to_string());
    assert_eq!(back.world.container_loot(p), g.world.container_loot(p));
    back.world.read_chest(p);
    assert!(!back.world.has_container_loot(p));
    assert!(back.world.chest(p).unwrap().slots.iter().any(Option::is_some));
    g.ok("setblock 10 150 10 barrel{}");
    assert!(!g.world.has_container_loot(p));
    assert!(g.world.chest(p).unwrap().slots.iter().all(Option::is_none));
    assert!(g.world.loot_sequences.sequences.is_empty());
}

#[test]
fn cloning_copies_the_name_lock_and_pending_loot_without_unlocking_or_drawing() {
    use voxelcraft::inventory::Stack;

    let mut g = Game::new();
    let p = IVec3::new(10, 150, 10);
    let q = IVec3::new(12, 150, 10);
    let key = Stack::new(Item::STICK, 1);
    g.ok(r#"setblock 10 150 10 chest{CustomName:{text:"Vault",color:"red"},lock:{items:"minecraft:stick"},LootTable:"minecraft:chests/village/village_cartographer"}"#);
    g.ok("data merge block 10 150 10 {LootTableSeed:42L}");
    let original = g.world.kept(p);
    assert_eq!(original.name.as_str(), Some("Vault"));
    assert!(original.name.styled_json().is_some());
    assert_eq!(g.world.container_loot(p).unwrap().seed, 42);
    assert!(!g.world.may_unlock(p, None, false));
    assert!(g.world.may_unlock(p, Some(&key), false));
    g.ok("clone 10 150 10 10 150 10 12 150 10");
    assert_eq!(g.world.kept(q), original);
    assert!(!g.world.may_unlock(q, None, false));
    assert!(!g.world.may_unlock(q, None, true));
    let compare = "execute if blocks 10 150 10 10 150 10 12 150 10 all";
    g.ok(compare);
    g.ok("data remove block 12 150 10 lock");
    assert!(g.world.may_unlock(q, None, false));
    assert_eq!(g.err(compare), "Test failed");
    assert_eq!(g.world.container_loot(q), g.world.container_loot(p));
    let mut back = Game::new();
    back.world.set_block(p, Block::CHEST);
    back.world.load_kept(&g.world.kept_to_string());
    assert_eq!(back.world.kept(p), original);
    assert!(!back.world.may_unlock(p, None, false));
    assert!(back.world.may_unlock(p, Some(&key), false));

    for bad in [
        "setblock 10 150 10 barrel{lock:{unsupported:1b}} destroy",
        "data merge block 10 150 10 {lock:{unsupported:1b}}",
    ] {
        assert!(g.err(bad).contains("Invalid container lock"));
        assert_eq!(g.world.kept(p), original);
        assert_eq!(g.world.get_block(p).unwrap().base(), Block::CHEST);
    }
    g.ok("setblock 14 150 10 chest");
    g.ok("clone 14 150 10 14 150 10 10 150 10");
    assert_eq!(g.world.custom_name(p), None);
    assert!(g.world.may_unlock(p, None, false));
    assert!(!g.world.has_container_loot(p));
    assert!(g.world.loot_sequences.sequences.is_empty());
}

#[test]
fn editing_the_count_of_a_stored_item_retains_its_styled_name() {
    let mut g = Game::new();
    let p = IVec3::new(10, 150, 10);
    g.ok(r#"setblock 10 150 10 chest{Items:[{Slot:0b,id:"minecraft:stick",count:1,components:{"minecraft:custom_name":{text:"Key",color:"gold"}}}]}"#);
    let name = g.world.chest(p).unwrap().slots[0].unwrap().name;
    assert_eq!(name.as_str(), Some("Key"));
    assert!(name.styled_json().is_some());
    g.ok("data modify block 10 150 10 Items[0].count set value 2");
    let stack = g.world.chest(p).unwrap().slots[0].unwrap();
    assert_eq!(stack.count, 2);
    assert_eq!(stack.name, name);
}

#[test]
fn setblock_loads_the_command_of_an_existing_or_new_command_block() {
    let mut g = Game::new();
    let input = r#"setblock 10 150 10 command_block{Command:"say hi",TrackOutput:0b}"#;
    g.ok(input);
    assert_eq!(g.err(input), "Could not set the block");
    g.ok(r#"setblock 10 150 10 command_block{Command:"say changed",auto:1b}"#);
    let cb = g.world.command_block(IVec3::new(10, 150, 10)).unwrap();
    assert_eq!(cb.base.command, "say changed");
    assert!(cb.auto);
}

/// A `/data` edit reloads every slot through the stack tag, which (v1.6
/// Track 5) carries every component: the map's id stays on both stacks.
#[test]
fn data_edits_keep_components_the_tag_does_not_carry() {
    let mut g = Game::new();
    g.ok("setblock 10 150 10 chest");
    let p = IVec3::new(10, 150, 10);
    let mut map = voxelcraft::inventory::Stack::new(Item::FILLED_MAP, 1);
    map.map_id = Some(7);
    {
        let chest = g.world.chest_mut(p).unwrap();
        chest.slots[0] = Some(map);
        chest.slots[1] = Some(map);
    }
    g.ok("data modify block 10 150 10 Items[1].count set value 2");
    let slots = g.world.chest(p).unwrap().slots;
    assert_eq!(slots[0], Some(map));
    assert_eq!(slots[1].map(|s| (s.count, s.map_id)), Some((2, Some(7))));
}

/// v1.5 integration: `/summon wolf` without NBT runs `finalizeSpawn`, so
/// the wolf takes its biome's coat (Track 1); with NBT it doesn't.
#[test]
fn summon_without_nbt_takes_the_biome_coat() {
    use voxelcraft::content::wolf_variant::{self, WolfVariant};
    let mut g = Game::new();
    g.ok("summon wolf ~ ~ ~");
    let want = wolf_variant::for_biome(g.world.biome_at(FEET.floor().as_ivec3()).name());
    assert_eq!(g.mob(MobKind::Wolf).wolf_variant(), want);
    g.ok("summon wolf ~ ~ ~ {CustomName:\"Rex\"}");
    let rex = g.entities.mobs.iter().rev().find(|m| m.kind == MobKind::Wolf).unwrap();
    assert_eq!(rex.wolf_variant(), WolfVariant::Pale);
    g.ok("summon wolf ~ ~ ~ {variant:\"minecraft:snowy\",Tags:[\"s\"]}");
    let snowy = g.entities.mobs.iter().rev().find(|m| m.kind == MobKind::Wolf).unwrap();
    assert_eq!(snowy.wolf_variant(), WolfVariant::Snowy);
    assert!(g.ok("data get entity @e[tag=s,limit=1] variant").ends_with("\"minecraft:snowy\""));
}

/// v1.5 integration: command blocks answer `/data` with Java's tags
/// (Track 4's block entity through Track 3's `BlockEntityNbt`).
#[test]
fn data_reads_and_writes_command_blocks() {
    let mut g = Game::new();
    let p = IVec3::new(10, 150, 10);
    g.ok("setblock 10 150 10 command_block");
    assert_eq!(
        g.ok("data get block 10 150 10 id"),
        "10, 150, 10 has the following block data: \"minecraft:command_block\""
    );
    g.ok("data merge block 10 150 10 {Command:\"say hi\",auto:1b,TrackOutput:0b}");
    let cb = g.world.command_block(p).unwrap();
    assert_eq!((cb.base.command.as_str(), cb.auto, cb.base.track_output), ("say hi", true, false));
    assert_eq!(g.ok("data get block 10 150 10 Command"), "10, 150, 10 has the following block data: \"say hi\"");
    assert_eq!(g.ok("data get block 10 150 10 SuccessCount"), "10, 150, 10 has the following block data: 0");
    g.ok("data merge block 10 150 10 {SuccessCount:3}");
    // A failed run stores 0.
    g.run("execute store result block 10 150 10 SuccessCount int 1 run data get storage test x");
    assert_eq!(g.world.command_block(p).unwrap().base.success_count, 0);
    g.ok("data modify storage test x set value 7");
    g.ok("execute store result block 10 150 10 SuccessCount int 1 run data get storage test x");
    assert_eq!(g.world.command_block(p).unwrap().base.success_count, 7);
}

/// v1.5 integration: `/clone` copies a command block's command, and
/// `move` takes it along.
#[test]
fn clone_copies_command_blocks() {
    let mut g = Game::new();
    g.ok("setblock 10 150 10 command_block");
    g.ok("data merge block 10 150 10 {Command:\"say hi\",auto:1b}");
    g.ok("clone 10 150 10 10 150 10 12 150 10");
    let copy = g.world.command_block(IVec3::new(12, 150, 10)).unwrap();
    assert_eq!((copy.base.command.as_str(), copy.auto), ("say hi", true));
    assert_eq!(g.ok("execute if blocks 10 150 10 10 150 10 12 150 10 all"), "Test passed. Count: 1");
    g.ok("clone 12 150 10 12 150 10 14 150 10 replace move");
    assert!(g.world.command_block(IVec3::new(12, 150, 10)).is_none());
    assert_eq!(g.world.command_block(IVec3::new(14, 150, 10)).unwrap().base.command, "say hi");
}

#[test]
fn bossbar_commands_answer_as_java_does() {
    let mut g = Game::new();
    assert_eq!(g.ok("bossbar add vc:fight \"Big Fight\""), "Created custom bossbar [Big Fight]");
    assert_eq!(g.err("bossbar add vc:fight \"Again\""), "A bossbar already exists with the ID 'vc:fight'");
    assert_eq!(g.ok("bossbar set vc:fight color red"), "Custom bossbar [Big Fight] has changed color");
    assert_eq!(g.err("bossbar set vc:fight color red"), "Nothing changed. That's already the color of this bossbar");
    g.ok("bossbar set vc:fight style notched_10");
    assert_eq!(g.ok("bossbar set vc:fight max 40"), "Custom bossbar [Big Fight] has changed maximum to 40");
    assert_eq!(g.ok("bossbar set vc:fight value 10"), "Custom bossbar [Big Fight] has changed value to 10");
    assert!(g.err("bossbar set vc:fight max 0").starts_with("Integer must not be less than 1"));
    assert_eq!(g.ok("bossbar set vc:fight players @a"), "Custom bossbar [Big Fight] now has 2 player(s): Ada, Bo");
    assert_eq!(
        g.err("bossbar set vc:fight players @a"),
        "Nothing changed. Those players are already on the bossbar with nobody to add or remove"
    );
    assert_eq!(
        g.ok("bossbar get vc:fight players"),
        "Custom bossbar [Big Fight] has 2 player(s) currently online: Ada, Bo"
    );
    let shown = g.bars.shown_to("Ada");
    assert_eq!(shown.len(), 1);
    assert_eq!((shown[0].color, shown[0].style, shown[0].progress), (Color::Red, Style::Notched10, 0.25));
    assert_eq!(g.ok("bossbar set vc:fight visible false"), "Custom bossbar [Big Fight] is now hidden");
    assert!(g.bars.shown_to("Ada").is_empty());
    assert_eq!(g.ok("bossbar get vc:fight visible"), "Custom bossbar [Big Fight] is currently hidden");
    g.ok("bossbar set vc:fight name \"Bigger\"");
    assert_eq!(g.ok("bossbar list"), "There are 1 custom bossbar(s) active: [Bigger]");
    assert_eq!(g.ok("bossbar set vc:fight players"), "Custom bossbar [Bigger] no longer has any players");
    assert_eq!(g.err("bossbar get nope value"), "No bossbar exists with the ID 'minecraft:nope'");
    assert_eq!(g.ok("bossbar remove vc:fight"), "Removed custom bossbar [Bigger]");
    assert_eq!(g.ok("bossbar list"), "There are no custom bossbars active");
}

#[test]
fn storage_and_bossbars_save_and_reload() {
    let mut g = Game::new();
    g.ok("data merge storage vc:save {list:[1b,2s,3L],name:\"line\\nbreak\",f:1.5f}");
    g.ok("bossbar add vc:a \"A\"");
    g.ok("bossbar set vc:a players Ada");
    g.ok("bossbar set vc:a value 30");
    let (storage, bars) = (g.storage.serialize(), g.bars.serialize());
    assert!(!storage.contains('\n') && !bars.contains('\n'));
    let storage = CommandStorage::deserialize(&storage);
    let bars = BossBars::deserialize(&bars);
    assert_eq!(storage, g.storage);
    let bar = bars.get("vc:a").unwrap();
    assert_eq!((bar.value, bar.max, bar.has("Ada"), bar.visible), (30, 100, true, true));
    assert_eq!(bars.shown_to("Ada").len(), 1);
}

/// v1.14 Track 13: `SummonCommand.createEntity` runs `finalizeSpawn` only
/// without NBT, so a water mob summoned with some is the kind's plain one
/// (`DEFAULT_VARIANT`, `Salmon.Variant.DEFAULT`) unless the NBT names one.
#[test]
fn summon_with_nbt_gives_water_mobs_their_default_looks() {
    let mut g = Game::new();
    for (kind, key, plain) in [
        ("tropical_fish", "Variant", "0"),
        ("salmon", "type", "\"medium\""),
        ("axolotl", "Variant", "0"),
        ("frog", "variant", "\"minecraft:temperate\""),
    ] {
        for i in 0..8 {
            g.ok(&format!("summon {kind} ~ ~ ~ {{Tags:[\"{kind}{i}\"]}}"));
            let said = g.ok(&format!("data get entity @e[tag={kind}{i},limit=1] {key}"));
            assert!(said.ends_with(&format!(": {plain}")), "{kind}: {said}");
        }
    }
    g.ok("summon salmon ~ ~ ~ {type:\"large\",Tags:[\"big\"]}");
    assert!(g.ok("data get entity @e[tag=big,limit=1] type").ends_with("\"large\""));
}
