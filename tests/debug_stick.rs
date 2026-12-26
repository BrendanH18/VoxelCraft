//! v1.15. Java 26.4.1 DebugStickItem through the normal mining and use
//! transactions, the CLI adapter, and player and chunk storage.
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::{
    agent::{Agent, Command, item_argument},
    commands::blocks::{properties, with_property},
    entity::{Entities, PlayerId},
    inventory::{Inventory, Stack, own, stack_from_str, stack_to_string},
    item::Item,
    rules::GameMode,
    session::{
        PlayerSession,
        debug_stick::Feedback,
        interact::{UseContext, Used},
        mining::Outcome,
        stats,
    },
    world::{
        World,
        block::{Block, Facing},
        chunk::ChunkData,
        storage::{LevelInfo, Storage},
        terrain::Generator,
    },
};

const AT: IVec3 = IVec3::new(7, 146, 4);

fn stick() -> Stack {
    Stack::new(Item::DEBUG_STICK, 1)
}

fn scene(block: Block) -> (World, PlayerSession, Entities) {
    let mut w = World::new_remote(Arc::new(Generator::new(7)), 2);
    w.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    w.set_block(IVec3::new(4, 144, 4), Block::STONE);
    w.set_block(AT, block);
    let mut s = PlayerSession::new(PlayerId::HOST, DVec3::new(4.5, 145., 4.5));
    s.player.on_ground = true;
    s.set_mode(GameMode::Creative);
    s.operator = true;
    s.inventory.slots[0] = Some(stick());
    (w, s, Entities::new(7))
}

fn select(s: &mut PlayerSession, w: &mut World, e: &mut Entities, reverse: bool) -> Feedback {
    s.cancel_mining();
    s.player.sneaking = reverse;
    match s.tick_mining(0, w, e, &Default::default()).unwrap() {
        Outcome::DebugStick { player, feedback } if player == s.id => feedback,
        other => panic!("{other:?}"),
    }
}

fn click(s: &mut PlayerSession, w: &mut World, e: &mut Entities, sneaking: bool) -> Used {
    let ctx = UseContext { sneaking, others: &[], spare_block: false };
    s.use_held(0, w, e, &ctx).unwrap().unwrap().used
}

fn update(s: &mut PlayerSession, w: &mut World, e: &mut Entities, reverse: bool) -> Feedback {
    match click(s, w, e, reverse) {
        Used::DebugStick { cell: AT, feedback } => feedback,
        other => panic!("{other:?}"),
    }
}

fn uses(s: &PlayerSession) -> u32 {
    s.stats.counted(stats::Type::Used, stats::registry().item(Item::DEBUG_STICK).unwrap())
}

#[test]
fn registry_glint_and_namespaced_component_codec() {
    let plain = item_argument::parse("minecraft:debug_stick").unwrap();
    assert_eq!(plain, stick());
    assert_eq!(plain.item, Item(2296));
    assert_eq!(plain.max(), 1);
    assert!(plain.item.is_epic() && plain.has_foil());
    assert_eq!(plain.item.icon_layer(), Item::STICK.icon_layer());
    assert!(!voxelcraft::mining::stack_destroys_in_creative(&plain));
    let tool = item_argument::parse("debug_stick[tool={rules:[],can_destroy_blocks_in_creative:true}]").unwrap();
    assert!(!voxelcraft::mining::stack_destroys_in_creative(&tool));
    assert_eq!(voxelcraft::content::advanced_tooltip::component_count(&plain), Some(16));
    assert_eq!(own::default_json(&plain, "debug_stick_state").as_deref(), Some("{}"));
    assert_eq!(own::default_json(&plain, "enchantment_glint_override").as_deref(), Some("true"));
    assert_eq!(item_argument::parse("debug_stick[debug_stick_state={}]").unwrap(), plain);
    let configured = item_argument::parse(
        r#"debug_stick[minecraft:debug_stick_state={oak_log:axis,"minecraft:furnace":lit},enchantment_glint_override=false]"#,
    ).unwrap();
    assert!(!configured.has_foil());
    assert_eq!(voxelcraft::content::advanced_tooltip::component_count(&configured), Some(16));
    let map = configured.own().unwrap().debug_stick_state.as_ref().unwrap();
    assert_eq!(map.len(), 2);
    assert_eq!(map["minecraft:oak_log"], "axis");
    assert_eq!(map["minecraft:furnace"], "lit");
    let removed = item_argument::parse("debug_stick[!debug_stick_state,!enchantment_glint_override]").unwrap();
    assert!(removed.removes("debug_stick_state") && !removed.has_foil());
    assert_eq!(voxelcraft::content::advanced_tooltip::component_count(&removed), Some(14));
    for stack in [plain, configured, removed] {
        assert_eq!(stack_from_str(&stack_to_string(Some(stack))), Some(Some(stack)));
    }
    for bad in [
        "{stone:axis}",
        "{no_such_block:lit}",
        "{oak_log:lit}",
        "{oak_log:1}",
        "[]",
        r#"{oak_log:axis,"minecraft:oak_log":axis}"#,
    ] {
        assert!(item_argument::parse(&format!("debug_stick[debug_stick_state={bad}]")).is_err(), "{bad}");
    }
}

#[test]
fn unconfigured_use_changes_the_first_property_without_selecting() {
    let (mut w, mut s, mut e) = scene(Block::LOG);
    w.trace_redstone(true);
    for (reverse, value) in [(false, "z"), (false, "x"), (true, "z"), (true, "y")] {
        assert_eq!(update(&mut s, &mut w, &mut e, reverse), Feedback::Updated("axis", value));
        assert_eq!(properties(w.get_block(AT).unwrap()), [("axis", value)]);
        assert_eq!(s.inventory.get(0), Some(stick()));
    }
    assert!(w.take_redstone_trace().is_empty());
    assert_eq!(uses(&s), 4);
    assert_eq!(select(&mut s, &mut w, &mut e, false).message().unwrap(), r#"selected "axis" (y)"#);
    assert_eq!(update(&mut s, &mut w, &mut e, false).message().unwrap(), r#""axis" to z"#);
    assert_eq!(uses(&s), 5);
    s.inventory.swap_offhand(0);
    assert_eq!(update(&mut s, &mut w, &mut e, true), Feedback::Updated("axis", "y"));
    assert!(s.inventory.get(0).is_none());
    assert_eq!(s.inventory.offhand.unwrap().item, Item::DEBUG_STICK);
}

#[test]
fn selection_order_repeat_delay_interaction_priority_and_contents() {
    let furnace = Block::FURNACE.with_facing(Facing::North);
    let (mut w, mut s, mut e) = scene(furnace);
    let fuel = Some(Stack::new(Item::COAL, 9));
    w.furnace_mut(AT).unwrap().fuel = fuel;
    assert_eq!(select(&mut s, &mut w, &mut e, false), Feedback::Selected("facing", "north"));
    for ticks in (0..4).rev() {
        assert_eq!(
            s.tick_mining(0, &mut w, &mut e, &Default::default()).unwrap(),
            Outcome::Delayed { player: s.id, remaining: ticks }
        );
    }
    assert!(matches!(
        s.tick_mining(0, &mut w, &mut e, &Default::default()).unwrap(),
        Outcome::DebugStick { feedback: Feedback::Selected("lit", "false"), .. }
    ));
    assert_eq!(w.get_block(AT), Some(furnace));
    assert!(matches!(click(&mut s, &mut w, &mut e, false), Used::Screen { cell: AT, .. }));
    assert_eq!(uses(&s), 0);
    assert_eq!(update(&mut s, &mut w, &mut e, true), Feedback::Updated("lit", "true"));
    assert_eq!(select(&mut s, &mut w, &mut e, true), Feedback::Selected("facing", "north"));
    assert_eq!(update(&mut s, &mut w, &mut e, true), Feedback::Updated("facing", "east"));
    assert_eq!(properties(w.get_block(AT).unwrap()), [("facing", "east"), ("lit", "true")]);
    assert_eq!(w.furnace(AT).unwrap().fuel, fuel);
    assert!(w.drops.is_empty());
    assert_eq!(uses(&s), 2);
}

#[test]
fn editing_map_blocks_keeps_their_saved_settings_and_normal_use_still_opens_the_editor() {
    let (mut w, mut s, mut e) = scene(Block::STRUCTURE_BLOCK);
    w.structure_author(AT, "Ada");
    let original = w.structure_serial(AT).unwrap();
    assert!(matches!(click(&mut s, &mut w, &mut e, false), Used::EditStructureBlock { cell: AT }));
    assert_eq!(select(&mut s, &mut w, &mut e, false), Feedback::Selected("mode", "load"));
    for _ in 0..4 {
        let Feedback::Updated("mode", value) = update(&mut s, &mut w, &mut e, true) else {
            panic!("expected a structure block mode");
        };
        let record = w.structure_block(AT).unwrap();
        assert!(record.mode.name().eq_ignore_ascii_case(value));
        assert_eq!(w.get_block(AT), Some(record.mode.block()));
        assert_eq!(record.author, "Ada");
        assert!(w.structure_serial(AT).unwrap().is(original));
    }
    assert_eq!(w.get_block(AT), Some(Block::STRUCTURE_BLOCK));
    assert!(w.set_block(AT, Block::JIGSAW));
    let mut data = w.jigsaw_block(AT).unwrap().clone();
    data.pool = "workshop:lanterns".into();
    data.target = "workshop:cap".into();
    assert!(w.set_jigsaw(AT, data.clone()));
    let original = w.jigsaw_serial(AT).unwrap();
    assert!(matches!(click(&mut s, &mut w, &mut e, false), Used::EditJigsaw { cell: AT }));
    assert_eq!(select(&mut s, &mut w, &mut e, false), Feedback::Selected("orientation", "north_up"));
    let mut visited = std::collections::BTreeSet::new();
    for _ in 0..12 {
        let Feedback::Updated("orientation", value) = update(&mut s, &mut w, &mut e, true) else {
            panic!("expected a jigsaw orientation");
        };
        assert!(visited.insert(value));
        assert!(properties(w.get_block(AT).unwrap()).contains(&("orientation", value)));
        assert_eq!(w.jigsaw_block(AT), Some(&data));
        assert!(w.jigsaw_serial(AT).unwrap().is(original));
    }
    assert_eq!(w.get_block(AT), Some(Block::JIGSAW));
}

#[test]
fn editing_a_command_block_keeps_its_command_and_identity() {
    use voxelcraft::world::command_block::{Kind, State, encode};

    let block = encode(State { kind: Kind::Impulse, facing: 2, conditional: false });
    let (mut w, mut s, mut e) = scene(block);
    let original = w.command_block_mut(AT).unwrap();
    original.base.set_command("say hello");
    let serial = original.serial;
    assert!(matches!(click(&mut s, &mut w, &mut e, false), Used::EditCommandBlock { cell: AT }));
    assert!(matches!(update(&mut s, &mut w, &mut e, true), Feedback::Updated(..)));
    assert_ne!(w.get_block(AT), Some(block));
    let edited = w.command_block(AT).unwrap();
    assert!(edited.serial.is(serial));
    assert_eq!(edited.base.command, "say hello");
}

#[test]
fn a_debug_stick_picks_a_barrier_through_a_light_but_a_held_light_hides_it() {
    let (mut w, mut s, mut e) = scene(Block::BARRIER);
    let light = AT - IVec3::X;
    assert!(w.set_block(light, Block::LIGHT));
    assert_eq!(s.block_target_with(&w, 0).unwrap().0, AT);
    assert_eq!(select(&mut s, &mut w, &mut e, false), Feedback::Selected("waterlogged", "false"));
    assert_eq!(update(&mut s, &mut w, &mut e, false), Feedback::Updated("waterlogged", "true"));
    assert_eq!(w.get_block(AT), Some(Block::BARRIER.with_water(true)));
    assert_eq!(w.get_block(light), Some(Block::LIGHT));
    s.inventory.swap_offhand(0);
    s.inventory.slots[0] = Some(Stack::new(Block::LIGHT, 1));
    assert_eq!(s.block_target_with(&w, 0).unwrap().0, light);
}

#[test]
fn a_nearer_player_covers_the_block_even_without_display_entities() {
    let (mut w, mut s, mut e) = scene(Block::LOG);
    let mut other = PlayerSession::new(PlayerId(2), DVec3::new(6., 145., 4.5));
    let cover = e.interaction_cover(&s, [&s, &other].into_iter());
    assert!(cover.is_some());
    e.with_interaction_cover(cover, |e| {
        assert_eq!(s.tick_mining(0, &mut w, e, &Default::default()), Err("no block in reach"));
        let ctx = UseContext { sneaking: false, others: &[], spare_block: false };
        assert!(s.use_held(0, &mut w, e, &ctx).unwrap().is_none());
    });
    assert_eq!(s.inventory.get(0), Some(stick()));
    assert_eq!(w.get_block(AT), Some(Block::LOG));
    other.player.pos.x = 8.5;
    let cover = e.interaction_cover(&s, [&other].into_iter());
    assert!(cover.is_some());
    e.with_interaction_cover(cover, |e| {
        assert_eq!(select(&mut s, &mut w, e, false), Feedback::Selected("axis", "y"));
        assert!(matches!(update(&mut s, &mut w, e, false), Feedback::Updated("axis", _)));
    });
}

#[test]
fn a_pickable_entity_blocks_both_actions() {
    let (mut w, mut s, mut e) = scene(Block::LOG);
    e.spawn(voxelcraft::entity::MobKind::Zombie, DVec3::new(6.0, 145., 4.5));
    assert!(s.mob_target(&w, &e).is_some());
    assert_eq!(s.tick_mining(0, &mut w, &mut e, &Default::default()), Err("no block in reach"));
    let ctx = UseContext { sneaking: false, others: &[], spare_block: false };
    assert!(s.use_held(0, &mut w, &mut e, &ctx).unwrap().is_none());
    assert_eq!(s.inventory.get(0), Some(stick()));
    assert_eq!(w.get_block(AT), Some(Block::LOG));
    assert_eq!(uses(&s), 0);
}

#[test]
fn denied_empty_and_removed_components_never_break_or_use_the_other_hand() {
    let (mut w, mut s, mut e) = scene(Block::LOG);
    s.inventory.offhand = Some(Stack::new(Block::STONE, 2));
    s.operator = false;
    assert_eq!(select(&mut s, &mut w, &mut e, false), Feedback::Denied);
    assert_eq!(update(&mut s, &mut w, &mut e, false), Feedback::Denied);
    assert_eq!(Feedback::Denied.message(), None);
    assert_eq!(s.inventory.get(0), Some(stick()));
    s.operator = true;
    s.inventory.slots[0] = Some(item_argument::parse("debug_stick[!debug_stick_state]").unwrap());
    assert_eq!(select(&mut s, &mut w, &mut e, false), Feedback::Denied);
    assert_eq!(update(&mut s, &mut w, &mut e, false), Feedback::Denied);
    assert!(s.inventory.get(0).unwrap().removes("debug_stick_state"));
    assert_eq!(w.get_block(AT), Some(Block::LOG));
    w.set_block(AT, Block::STONE);
    s.inventory.slots[0] = Some(stick());
    for out in [select(&mut s, &mut w, &mut e, false), update(&mut s, &mut w, &mut e, false)] {
        assert_eq!(out.message().unwrap(), "minecraft:stone has no properties");
    }
    s.set_mode(GameMode::Survival);
    s.cancel_mining();
    assert_eq!(update(&mut s, &mut w, &mut e, false), Feedback::Denied);
    let mut refused = false;
    for _ in 0..200 {
        match s.tick_mining(0, &mut w, &mut e, &Default::default()).unwrap() {
            Outcome::Hit { .. } | Outcome::Delayed { .. } => {}
            Outcome::DebugStick { feedback: Feedback::Denied, .. } => {
                refused = true;
                break;
            }
            other => panic!("{other:?}"),
        }
    }
    assert!(refused);
    assert_eq!(w.get_block(AT), Some(Block::STONE));
    assert_eq!(w.get_block(AT - IVec3::X), Some(Block::AIR));
    assert_eq!(s.inventory.offhand, Some(Stack::new(Block::STONE, 2)));
    assert!(w.drops.is_empty());
    assert_eq!(uses(&s), 0);
}

#[test]
fn exact_stairs_edits_and_derived_properties() {
    let stairs = with_property(Block::STONE_STAIRS, "facing", "north").unwrap();
    let (mut w, mut s, mut e) = scene(stairs);
    // Aim at the bottom half, whatever the corner that was selected.
    s.player.pitch = -0.12;
    assert_eq!(select(&mut s, &mut w, &mut e, true), Feedback::Selected("waterlogged", "false"));
    assert_eq!(update(&mut s, &mut w, &mut e, false), Feedback::Updated("waterlogged", "true"));
    assert!(w.get_block(AT).unwrap().is_waterlogged());
    assert_eq!(update(&mut s, &mut w, &mut e, false), Feedback::Updated("waterlogged", "false"));
    assert_eq!(w.get_block(AT), Some(stairs));
    assert_eq!(select(&mut s, &mut w, &mut e, true), Feedback::Selected("shape", "straight"));
    assert_eq!(update(&mut s, &mut w, &mut e, true), Feedback::Updated("shape", "outer_right"));
    assert_eq!(w.get_block(AT), with_property(stairs, "shape", "outer_right"));
    // VoxelCraft derives fence connections. An explicit Java selection
    // of one cannot be allowed to switch waterlogging instead.
    let fence = Block::from_name("oak fence").unwrap();
    w.set_block(AT, fence);
    s.inventory.slots[0] = Some(item_argument::parse("debug_stick[debug_stick_state={oak_fence:east}]").unwrap());
    assert_eq!(update(&mut s, &mut w, &mut e, false), Feedback::Unavailable("east"));
    assert_eq!(w.get_block(AT), Some(fence));
    assert_eq!(uses(&s), 3);
}

#[test]
fn a_debug_edit_does_not_pulse_the_observer_watching_it() {
    use voxelcraft::world::redstone_blocks::observer;

    let (mut w, mut s, mut e) = scene(Block::LOG);
    let above = AT + IVec3::Y;
    w.set_block(above, observer(5, false)); // looks down at the log
    for _ in 0..5 {
        w.tick_redstone();
    }
    assert_eq!(update(&mut s, &mut w, &mut e, false), Feedback::Updated("axis", "z"));
    w.tick_redstone();
    w.tick_redstone();
    assert_eq!(w.get_block(above), Some(observer(5, false)));

    // Turning the log back with ordinary shape updates does pulse it.
    w.set_block(AT, Block::LOG);
    w.tick_redstone();
    w.tick_redstone();
    assert_eq!(w.get_block(above), Some(observer(5, true)));
}

#[test]
fn flags_eighteen_leave_the_stair_behind_the_target_alone() {
    let stairs = with_property(Block::STONE_STAIRS, "facing", "north").unwrap();
    let (mut w, mut s, mut e) = scene(stairs);
    let behind = AT + IVec3::Z;
    w.set_block(behind, stairs);
    s.player.pitch = -0.12;
    assert_eq!(update(&mut s, &mut w, &mut e, true), Feedback::Updated("facing", "east"));
    assert_eq!(w.get_block(behind), Some(stairs));
    // Ordinary placement of the same facing creates an outside corner.
    let turned = w.get_block(AT).unwrap();
    w.set_block(AT, stairs);
    w.set_block(AT, turned);
    assert_ne!(w.get_block(behind), Some(stairs));
}

#[test]
fn selected_keys_follow_one_stack_across_blocks_and_a_disk_reload() {
    let furnace = Block::FURNACE.with_facing(Facing::North);
    let (mut w, mut s, mut e) = scene(furnace);
    assert_eq!(select(&mut s, &mut w, &mut e, true), Feedback::Selected("lit", "false"));
    w.set_block(AT, Block::LOG);
    assert_eq!(select(&mut s, &mut w, &mut e, false), Feedback::Selected("axis", "y"));
    assert_eq!(update(&mut s, &mut w, &mut e, false), Feedback::Updated("axis", "z"));
    s.inventory.slots.swap(0, 1);
    s.inventory.slots[0] = Some(stick());

    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let path = std::env::temp_dir().join(format!("voxelcraft-debug-stick-{}-{now}", std::process::id()));
    let storage = Storage::new(&path);
    let lock = storage.lock().unwrap();
    let level = LevelInfo { seed: 7, player: None, props: [("inventory".into(), s.inventory.serialize())].into() };
    storage.save(&level, &w.modified_chunks()).unwrap();
    drop(lock);

    // Rebuild the interned stack data and block-state tables from scratch.
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "debug_stick_reload_worker", "--nocapture"])
        .env("VOXELCRAFT_DEBUG_STICK_DIR", &path)
        .output()
        .unwrap();
    std::fs::remove_dir_all(path).unwrap();
    assert!(
        result.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn debug_stick_reload_worker() {
    let Some(path) = std::env::var_os("VOXELCRAFT_DEBUG_STICK_DIR") else { return };
    let storage = Storage::new(path);
    let _lock = storage.lock().unwrap();
    let (mut w, mut s, mut e) = scene(Block::AIR);
    for (pos, data) in storage.load_chunks().unwrap() {
        w.receive_chunk(pos, data);
    }
    s.inventory = Inventory::from_profile(&storage.load_level().unwrap().props["inventory"]).unwrap();
    assert_eq!(w.get_block(AT), with_property(Block::LOG, "axis", "z"));
    assert_eq!(s.inventory.get(0), Some(stick()));
    s.inventory.slots.swap(0, 1);
    let map = s.inventory.get(0).unwrap().own().unwrap().debug_stick_state.as_ref().unwrap();
    assert_eq!(map["minecraft:oak_log"], "axis");
    assert_eq!(map["minecraft:furnace"], "lit");
    // A different furnace, one cell nearer than the saved log.
    let cell = AT - IVec3::X;
    w.set_block(cell, Block::FURNACE.with_facing(Facing::North));
    assert_eq!(
        click(&mut s, &mut w, &mut e, true),
        Used::DebugStick { cell, feedback: Feedback::Updated("lit", "true") }
    );
    assert_eq!(w.get_block(AT), with_property(Block::LOG, "axis", "z"));
}

#[test]
fn delayed_server_mining_with_a_changed_tool_reports_the_stick_result_to_the_agent() {
    use voxelcraft::{
        enchant::{Enchantment, Enchants},
        item::{Tier, ToolKind},
    };

    let (mut w, mut s, mut e) = scene(Block::DIRT);
    let rules = Default::default();
    s.set_mode(GameMode::Survival);
    let mut shovel = Stack::new(Item::tool(ToolKind::Shovel, Tier::Diamond), 1);
    shovel.enchants = Enchants::NONE.with(Enchantment::Efficiency, 2);
    s.inventory.slots[0] = Some(shovel);
    // The client thinks it finished. The server applied the in-air
    // penalty and will finish it later, even after releasing Attack.
    assert!(matches!(s.tick_mining(0, &mut w, &mut e, &rules), Ok(Outcome::Hit { .. })));
    assert!(s.tick_server_destroy(0, &mut w, &mut e, &rules).is_none());
    s.player.on_ground = false;
    s.tick_mining(0, &mut w, &mut e, &rules).unwrap();
    s.cancel_mining();
    assert_eq!(s.delayed_destroy(), Some(AT));
    let mut agent = Agent::new(s.player.pos);
    agent.session = s;
    agent.session.mode = GameMode::Creative;
    agent.session.player.on_ground = true;
    agent.session.inventory.slots[0] = Some(stick());
    for _ in 0..40 {
        agent.tick(&mut w, &mut e);
        if agent.session.delayed_destroy().is_none() {
            break;
        }
    }
    assert!(agent.session.delayed_destroy().is_none());
    assert_eq!(agent.debug_stick_message, Feedback::Empty("dirt").message());
    assert_eq!(w.get_block(AT), Some(Block::DIRT));
    assert!(w.drops.is_empty());
}

#[test]
fn cli_attack_mine_and_place_use_the_session_target_and_feedback() {
    let (mut w, s, mut e) = scene(Block::LOG);
    let mut cli = Agent::new(s.player.pos);
    cli.session = s;
    cli.set_mode(GameMode::Creative);
    cli.execute(Command::parse("attack").unwrap(), &mut w, &mut e, &[]).unwrap();
    assert_eq!(cli.debug_stick_message.as_deref(), Some(r#"selected "axis" (y)"#));
    cli.tick(&mut w, &mut e);
    cli.execute(Command::parse("place").unwrap(), &mut w, &mut e, &[]).unwrap();
    assert_eq!(cli.debug_stick_message.as_deref(), Some(r#""axis" to z"#));
    assert_eq!(w.get_block(AT), with_property(Block::LOG, "axis", "z"));
    w.set_block(AT, Block::FURNACE.with_facing(Facing::North));
    cli.execute(Command::parse("mine 1").unwrap(), &mut w, &mut e, &[]).unwrap();
    cli.tick(&mut w, &mut e);
    assert_eq!(cli.debug_stick_message.as_deref(), Some(r#"selected "facing" (north)"#));
    assert_eq!(cli.remaining, 0);
}
