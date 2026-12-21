//! BLD-05a / DEF-05. The first inventory access owns a waiting table.
//! Each parent test uses the shared pack lock, including the ones that
//! rely on built-in data.
mod common;

use std::process::Command;
use std::sync::Arc;

use common::{install, lock, pack, world_dir};
use glam::{DVec3, IVec2, IVec3};
use voxelcraft::agent::item_argument;
use voxelcraft::content::shulker_box;
use voxelcraft::entity::{Entities, PlayerId};
use voxelcraft::inventory::{Stack, extra::ContainerLoot};
use voxelcraft::item::Item;
use voxelcraft::rules::{GameMode, GameRules};
use voxelcraft::session::PlayerSession;
use voxelcraft::session::interact::{UseContext, Used};
use voxelcraft::session::storage::{Storage as MenuStorage, StorageScreen, StorageSlot, toss_cursor};
use voxelcraft::simulation::effects::Effect;
use voxelcraft::world::block::Block;
use voxelcraft::world::loot::RandomSequences;
use voxelcraft::world::storage::{LevelInfo, Storage};
use voxelcraft::world::terrain::Generator;
use voxelcraft::world::{World, jukebox};

const AT: IVec3 = IVec3::new(8, 145, 8);
const CARTOGRAPHER: &str = "minecraft:chests/village/village_cartographer";

fn world() -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(42)), Default::default(), 2);
    w.load_test_column(IVec2::ZERO, 0);
    w.set_tile_drops(true);
    w
}

fn waiting(id: &str, seed: i64) -> Option<ContainerLoot> {
    Some(ContainerLoot { loot_table: id.into(), seed })
}

fn player() -> PlayerSession {
    let mut s = PlayerSession::new(PlayerId::HOST, DVec3::new(6.5, 144., 8.5));
    s.vitals.effects.add(Effect::Luck, 1, 600);
    assert_eq!(s.luck(), 2.0);
    s
}

fn count(w: &World, at: IVec3, item: Item) -> usize {
    w.chest(at).unwrap().slots.iter().flatten().filter(|s| s.item == item).map(|s| usize::from(s.count)).sum()
}

const CONTEXT: &str = r#"{
  "type":"minecraft:chest", "random_sequence":"test:chest",
  "pools":[
    {"rolls":1,
     "condition":{"type":"location_check","predicate":{"position":{"x":8.5,"y":145.5,"z":8.5}}},
     "entries":[{"type":"item","name":"minecraft:diamond"}]},
    {"rolls":1,
     "condition":{"type":"entity_properties","entity":"this","predicate":{"equipment":{"mainhand":{"items":"minecraft:stick"}}}},
     "entries":[{"type":"item","name":"minecraft:iron_ingot"}]},
    {"rolls":1, "bonus_rolls":1,
     "condition":{"type":"entity_properties","entity":"this","predicate":{"minecraft:entity_type":"minecraft:player"}},
     "entries":[{"type":"item","name":"minecraft:emerald"}]}
  ]
}"#;

#[test]
fn the_opener_and_luck_reach_a_pack_and_children_of_a_builtin_table() {
    let _held = lock();
    let dir = world_dir("container-loot", "contexts");
    pack(
        &dir,
        "loot",
        &[
            ("data/test/loot_table/context.json", CONTEXT),
            ("data/minecraft/loot_table/chests/trial_chambers/reward_common.json", CONTEXT),
            ("data/minecraft/loot_table/chests/trial_chambers/reward_rare.json", CONTEXT),
            ("data/minecraft/loot_table/chests/trial_chambers/reward_unique.json", CONTEXT),
        ],
    );
    let manager = install(&dir);
    assert!(manager.packs().validation_problems().is_empty(), "{:?}", manager.packs().validation_problems());
    let mut entities = Entities::new(42);
    let ctx = UseContext { sneaking: false, others: &[], spare_block: false };
    let mut s = player();
    s.inventory.slots[2] = Some(Stack::new(Item::STICK, 1));
    for id in ["test:context", "minecraft:chests/trial_chambers/reward"] {
        let mut w = world();
        w.set_block(AT, Block::CHEST);
        w.set_container_loot(AT, waiting(id, -37));
        let done = s.use_held(2, &mut w, &mut entities, &ctx).unwrap().unwrap();
        assert!(matches!(done.used, Used::Screen { cell, .. } if cell == AT));
        let diamonds = count(&w, AT, Item::DIAMOND);
        assert!(diamonds > 0);
        assert_eq!(count(&w, AT, Item::IRON_INGOT), diamonds, "selected hand for {id}");
        assert_eq!(count(&w, AT, Item::EMERALD), diamonds * 3, "{id}");
        assert!(w.loot_sequences.sequences.is_empty(), "explicit seed skips named sequences");
        assert!(!w.has_container_loot(AT));
        let mut w = world();
        w.set_block(AT, Block::BARREL);
        w.set_container_loot(AT, waiting(id, -37));
        assert!(w.container_signal(AT).is_some_and(|n| n > 0));
        assert!(count(&w, AT, Item::DIAMOND) > 0);
        assert_eq!(count(&w, AT, Item::IRON_INGOT), 0);
        assert_eq!(count(&w, AT, Item::EMERALD), 0, "no opener for a comparator");
        let before = w.chests_to_string();
        s.use_held(0, &mut w, &mut entities, &ctx).unwrap().unwrap();
        assert_eq!(before, w.chests_to_string(), "a later player can't reroll");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn first_read_uses_the_latest_successful_pack_and_never_rerolls_an_open_chest() {
    let _held = lock();
    let dir = world_dir("container-loot", "reload");
    let change = |reward: &str| {
        pack(
            &dir,
            "loot",
            &[
                (
                    "data/test/loot_table/chest.json",
                    r#"{"type":"chest","pools":[{"rolls":1,"entries":[{"type":"loot_table","value":"test:reward"}]}]}"#,
                ),
                ("data/test/loot_table/reward.json", reward),
            ],
        );
    };
    let diamond = r#"{"pools":[{"rolls":1,"entries":[{"type":"item","name":"diamond"}]}]}"#;
    change(diamond);
    let mut manager = install(&dir);
    let mut w = world();
    let second = AT + 3 * IVec3::X;
    let third = AT + 6 * IVec3::X;
    for p in [AT, second, third] {
        w.set_block(p, Block::CHEST);
        w.set_container_loot(p, waiting("test:chest", 111));
    }
    let before = voxelcraft::datapack::generation();
    let selection = &["vanilla", "file/loot"];
    change(r#"{"pools":[{"rolls":"test:missing","entries":[]}]}"#);
    assert!(manager.reload_with(selection).is_err());
    assert_eq!(voxelcraft::datapack::generation(), before);
    assert!(w.container_signal(AT).is_some_and(|n| n > 0));
    assert_eq!(count(&w, AT, Item::DIAMOND), 1);
    assert!(w.has_container_loot(second));

    change(&diamond.replace("diamond", "emerald"));
    manager.reload_with(selection).unwrap();
    assert_eq!(voxelcraft::datapack::generation(), before + 1);
    assert!(w.container_signal(second).is_some_and(|n| n > 0));
    assert_eq!(count(&w, second, Item::EMERALD), 1);
    assert!(w.container_signal(AT).is_some_and(|n| n > 0));
    assert_eq!(count(&w, AT, Item::DIAMOND), 1);
    assert_eq!(count(&w, AT, Item::EMERALD), 0);

    manager.reload_with(&["vanilla"]).unwrap();
    assert!(w.has_container_loot(third));
    assert_eq!(w.container_signal(third), Some(0));
    assert!(!w.has_container_loot(third));
    manager.reload_with(selection).unwrap();
    assert_eq!(w.container_signal(third), Some(0));
    assert!(w.loot_sequences.sequences.is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_player_placing_a_comparator_reads_the_waiting_barrel_before_the_first_tick() {
    use voxelcraft::world::{block::Facing, redstone_blocks as r};
    let _held = lock();
    let mut w = world();
    let comparator = AT - IVec3::Z;
    w.set_block(comparator - IVec3::Y, Block::STONE);
    w.set_block(AT, Block::BARREL);
    w.set_container_loot(AT, waiting(CARTOGRAPHER, 42));
    for _ in 0..4 {
        w.tick_redstone();
    }
    assert!(w.has_container_loot(AT));
    w.set_block(comparator, r::comparator(Facing::North, false, false));
    w.redstone_placed_by(comparator);
    assert!(!w.has_container_loot(AT));
    assert_eq!(count(&w, AT, Item::PAPER), 4);
    w.tick_redstone();
    assert_eq!(w.redstone_power(comparator - IVec3::Z), 1);
}

#[test]
fn playlist_reads_wait_until_advance_then_move_exactly_one_disc() {
    let _held = lock();
    let dir = world_dir("container-loot", "playlist");
    let disc = r#"{"type":"minecraft:chest","pools":[{"rolls":1,"entries":[{"type":"item","name":"minecraft:music_disc_11"}]}]}"#;
    pack(
        &dir,
        "music",
        &[
            ("data/test/loot_table/record.json", disc),
            ("data/minecraft/tags/block/jukebox_containers.json", r#"{"values":["minecraft:barrel"]}"#),
        ],
    );
    let _manager = install(&dir);
    let above = AT + IVec3::Y;
    for block in [Block::CHEST, Block::BARREL] {
        let mut w = world();
        w.set_block(AT, jukebox::JUKEBOX);
        w.set_block(above, block);
        w.set_container_loot(above, waiting("test:record", 42));
        assert!(w.jukebox_playlist_container(AT));
        assert_eq!(w.jukebox_playing_next(AT), None);
        let first = Stack::new(jukebox::DISC_OTHERSIDE, 1);
        assert!(w.insert_disc(AT, first));
        for _ in 0..5 {
            w.tick_jukeboxes();
        }
        assert!(w.has_container_loot(above), "preview, mode and playing ticks are passive");
        assert_eq!(w.eject_disc(AT), Some(first));
        assert!(w.has_container_loot(above));
        w.tick_jukeboxes();
        let record = Stack::new(jukebox::disc_named("music_disc_11").unwrap(), 1);
        assert_eq!(w.jukebox(AT).unwrap().record, Some(record));
        assert!(w.jukebox_playing(AT));
        assert!(!w.has_container_loot(above));
        assert!(w.chest(above).unwrap().slots.iter().all(Option::is_none));
        assert_eq!(w.eject_disc(AT), Some(record));
        w.tick_jukeboxes();
        assert_eq!(w.jukebox(AT).unwrap().record, None, "no duplicate");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn mining_a_box_copies_the_roll_with_the_survival_players_context_only() {
    let _held = lock();
    let dir = world_dir("container-loot", "boxes");
    pack(&dir, "loot", &[("data/test/loot_table/context.json", CONTEXT)]);
    let _manager = install(&dir);
    let boxed = item_argument::parse(r#"shulker_box[container_loot={loot_table:"test:context",seed:13}]"#).unwrap();
    for mode in [GameMode::Survival, GameMode::Creative] {
        let mut w = world();
        w.set_block(AT, boxed.item.block().unwrap());
        w.apply_item_components(AT, &boxed);
        let mut s = player();
        s.set_mode(mode);
        s.player.on_ground = true;
        s.inventory.slots[0] = Some(Stack::new(Item::from_name("diamond_pickaxe").unwrap(), 1));
        let mut entities = Entities::new(42);
        for _ in 0..300 {
            s.tick_mining(0, &mut w, &mut entities, &GameRules::default()).unwrap();
            if w.get_block(AT) == Some(Block::AIR) {
                break;
            }
        }
        assert_eq!(w.get_block(AT), Some(Block::AIR));
        assert_eq!(w.drops.len(), 1, "only the box drops");
        let dropped = w.drops[0].1;
        assert_eq!(dropped.item, boxed.item);
        assert!(dropped.extra.is_none_or(|e| e.container_loot.is_none()));
        let slots = shulker_box::contents(&dropped);
        assert_eq!(slots.iter().flatten().filter(|s| s.item == Item::DIAMOND).count(), 1);
        assert_eq!(
            slots.iter().flatten().filter(|s| s.item == Item::EMERALD).count(),
            if mode.is_creative() { 0 } else { 3 }
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_spectator_cannot_click_or_mutate_storage_even_with_a_stale_screen() {
    let _held = lock();
    let mut w = world();
    w.set_block(AT, Block::CHEST);
    let mut s = player();
    s.set_mode(GameMode::Spectator);
    let mut entities = Entities::new(42);
    let stack = Stack::new(Item::STICK, 3);
    s.inventory.slots[0] = Some(stack);
    w.set_container_loot(AT, waiting(CARTOGRAPHER, 42));
    let mut screen =
        StorageScreen { session: &mut s, storage: MenuStorage::Block(AT), world: &mut w, entities: &mut entities };
    let slot = StorageSlot::Container(9);
    assert_eq!(screen.get(slot), None);
    screen.click(slot, false);
    screen.swap(slot, 0);
    screen.quick_move(StorageSlot::Inventory(0));
    assert!(screen.world.has_container_loot(AT));
    screen.world.container_signal(AT);
    let before = screen.world.chests_to_string();
    assert_eq!(screen.get(slot), Some(Stack::new(Item::PAPER, 2)));
    screen.click(slot, true);
    screen.swap(slot, 0);
    screen.quick_move(slot);
    assert_eq!(screen.throw(slot, true), None);
    screen.set(slot, None);
    assert_eq!(screen.quick_move_in(stack), Some(Some(stack)));
    assert_eq!(screen.session.inventory.slots[0], Some(stack));
    assert_eq!(screen.session.inventory.cursor, None);
    screen.session.inventory.cursor = Some(stack);
    assert!(!toss_cursor(screen.session, screen.entities, true));
    assert_eq!(screen.session.inventory.cursor, Some(stack));
    assert_eq!(before, screen.world.chests_to_string());
    assert!(screen.entities.items.is_empty());
}

#[test]
fn waiting_loot_is_a_separate_hideable_tooltip_component_on_any_item() {
    let _held = lock();
    let lines = |item: &str, display: &str| {
        let stack = item_argument::parse(&format!(
            r#"{item}[container_loot={{loot_table:"test:unknown"}},tooltip_display={display}]"#
        ))
        .unwrap();
        voxelcraft::creative::tooltip_text(&stack)
    };
    for item in ["shulker_box", "chest", "barrel", "stick"] {
        let shown = lines(item, "{}");
        assert_eq!(shown[1..], ["???????"]);
        assert_eq!(shown, lines(item, r#"{hidden_components:["container"]}"#));
        for hide in [
            r#"{hidden_components:["minecraft:container_loot"]}"#,
            r#"{hidden_components:["container_loot"]}"#,
            "{hide_tooltip:true}",
        ] {
            assert_eq!(lines(item, hide), shown[..1]);
        }
    }
    let known = shulker_box::with_contents(
        item_argument::parse(r#"shulker_box[container_loot={loot_table:"test:unknown"},tooltip_display={hidden_components:["container_loot"]}]"#).unwrap(),
        &[Some(Stack::new(Item::DIAMOND, 3))],
    );
    let details = voxelcraft::creative::tooltip_text(&known);
    assert_eq!(details.len(), 2);
    assert_eq!(details[1].to_lowercase(), "3 x diamond");
}

#[test]
fn pending_then_emptied_loot_survives_two_process_restarts() {
    let dir = world_dir("container-loot", "restart");
    for phase in ["place", "read", "reopen"] {
        let result = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "container_loot_worker", "--nocapture"])
            .env("VC_CONTAINER_LOOT_DIR", &dir)
            .env("VC_CONTAINER_LOOT_PHASE", phase)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{phase}\n{}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn container_loot_worker() {
    let Some(path) = std::env::var_os("VC_CONTAINER_LOOT_DIR") else { return };
    let storage = Storage::new(path);
    let _lock = storage.lock().unwrap();
    let phase = std::env::var("VC_CONTAINER_LOOT_PHASE").unwrap();
    let w = if phase == "place" {
        let mut w = world();
        w.set_block(AT, Block::BARREL);
        w.set_container_loot(AT, waiting(CARTOGRAPHER, 0));
        assert!(w.loot_sequences.sequences.is_empty());
        w
    } else {
        let level = storage.load_level().unwrap();
        let mut w = World::new_headless(Arc::new(Generator::new(level.seed)), storage.load_chunks().unwrap(), 2);
        w.load_chests(&level.props["chests"]);
        w.load_kept(&level.props["kept"]);
        w.loot_sequences = RandomSequences::load(&level.props["loot_sequences"]).unwrap();
        w.load_test_column(IVec2::ZERO, 0);
        assert_eq!(w.get_block(AT), Some(Block::BARREL));
        let mut control = world();
        control.set_block(AT, Block::BARREL);
        control.set_container_loot(AT, waiting(CARTOGRAPHER, 0));
        control.read_chest(AT);
        if phase == "read" {
            assert!(w.has_container_loot(AT));
            assert!(w.loot_sequences.sequences.is_empty());
            assert!(w.container_signal(AT).is_some_and(|s| s > 0));
            assert_eq!(w.chest(AT), control.chest(AT));
            w.with_chest_slots(AT, |slots| slots.fill(None));
        } else {
            assert!(!w.has_container_loot(AT));
            assert_eq!(w.container_signal(AT), Some(0));
            player().unpack_loot(&mut w, AT, 0);
            assert!(w.chest(AT).unwrap().slots.iter().all(Option::is_none));
        }
        assert_eq!(w.loot_sequences.serialize(), control.loot_sequences.serialize());
        w
    };
    if phase != "reopen" {
        let props = [
            ("chests".into(), w.chests_to_string()),
            ("kept".into(), w.kept_to_string()),
            ("loot_sequences".into(), w.loot_sequences.serialize()),
        ]
        .into_iter()
        .collect();
        storage.save(&LevelInfo { seed: 42, player: None, props }, &w.modified_chunks()).unwrap();
    }
}
