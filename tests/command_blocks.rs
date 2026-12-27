//! v1.5 Track 4: command blocks and command block minecarts against Java
//! 26.3 (`CommandBlock`, `CommandBlockEntity`, `BaseCommandBlock`,
//! `MinecartCommandBlock`, `ServerPlayerGameMode.destroyBlock`'s and
//! `GameMasterBlockItem`'s permission checks). See
//! `docs/verification/2026-12-04-v1.5-track-4-command-blocks.md`.
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::commands::{LevelRef, Output, PlayerRef, Server};
use voxelcraft::entity::minecart::CartKind;
use voxelcraft::entity::{Entities, PlayerId};
use voxelcraft::rules::{GameMode, GameRules};
use voxelcraft::session::PlayerSession;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::command_block::{self as cb, Edit, Kind, State};
use voxelcraft::world::terrain::{Dimension, Generator};
use voxelcraft::world::{rails, redstone_blocks as r};

const P: IVec3 = IVec3::new(8, 150, 8);
/// `Direction.EAST`'s place in `DIRECTIONS`.
const EAST: u8 = 5;

struct Game {
    world: World,
    entities: Entities,
    rules: GameRules,
    players: Vec<(&'static str, PlayerSession)>,
    /// Every output of the command passes so far.
    outputs: Vec<Output>,
}

impl Game {
    fn new() -> Self {
        let mut saved = rustc_hash::FxHashMap::default();
        saved.insert(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        let mut world = World::new_headless(Arc::new(Generator::new(1)), saved, 2);
        for _ in 0..10_000 {
            world.update(P.as_dvec3());
            if world.is_loaded(P) && world.is_block_ticking(P) {
                break;
            }
            std::thread::yield_now();
        }
        assert!(world.is_loaded(P));
        let mut host = PlayerSession::new(PlayerId::HOST, P.as_dvec3() + DVec3::new(0.5, 0.0, 6.5));
        host.operator = true;
        host.mode = GameMode::Creative;
        Self {
            world,
            entities: Entities::new(1),
            rules: GameRules::default(),
            players: vec![("Ada", host)],
            outputs: vec![],
        }
    }

    /// A command block at `p` facing `facing`, with `command`.
    fn block(&mut self, p: IVec3, kind: Kind, facing: u8, conditional: bool, command: &str) {
        self.world.set_block(p, cb::encode(State { kind, facing, conditional }));
        self.world.command_block_mut(p).unwrap().base.set_command(command);
    }

    /// One game tick: the scheduled ticks, the carts, then the command pass.
    fn tick(&mut self) {
        self.world.tick_redstone();
        self.entities.tick_minecarts(&mut self.world, &[]);
        let players = self
            .players
            .iter_mut()
            .map(|(name, session)| PlayerRef { name: name.to_string(), selected: 0, session })
            .collect();
        let levels =
            vec![LevelRef { dimension: Dimension::Overworld, world: &mut self.world, entities: &mut self.entities }];
        let mut server = Server::new(players, Dimension::Overworld, levels, &self.rules, 7);
        // 13:05:09 local time.
        server.run_command_blocks(13 * 3600 + 5 * 60 + 9);
        self.outputs.append(&mut server.outputs);
    }

    fn ticks(&mut self, n: usize) {
        (0..n).for_each(|_| self.tick());
    }

    /// The broadcast chat lines since the last call (`say`).
    fn said(&mut self) -> Vec<String> {
        let lines = self.outputs.iter().filter_map(|o| o.broadcast().map(std::borrow::Cow::into_owned)).collect();
        self.outputs.clear();
        lines
    }

    fn success(&self, p: IVec3) -> i32 {
        self.world.command_block(p).unwrap().base.success_count
    }
}

#[test]
fn an_impulse_block_runs_once_a_tick_after_each_rising_edge() {
    let mut g = Game::new();
    g.block(P, Kind::Impulse, EAST, false, "/say hi");
    g.world.set_block(P - IVec3::X, r::REDSTONE_BLOCK);
    assert!(g.world.command_block(P).unwrap().powered, "`neighborChanged` sees the power at once");
    assert!(g.said().is_empty());
    g.tick();
    assert_eq!(g.said(), ["[@] hi"], "`scheduleTick(pos, this, 1)`");
    assert_eq!(g.success(P), 1);
    g.ticks(5);
    assert!(g.said().is_empty(), "holding the power runs nothing more");
    g.world.set_block(P - IVec3::X, Block::AIR);
    g.tick();
    g.world.set_block(P - IVec3::X, r::REDSTONE_BLOCK);
    g.tick();
    assert_eq!(g.said(), ["[@] hi"]);
    // A custom name speaks for it.
    g.world.command_block_mut(P).unwrap().base.custom_name = Some("Herald".into());
    g.world.set_block(P - IVec3::X, Block::AIR);
    g.world.set_block(P - IVec3::X, r::REDSTONE_BLOCK);
    g.tick();
    assert_eq!(g.said(), ["[Herald] hi"]);
}

#[test]
fn a_repeating_block_runs_every_tick_while_powered_or_always_active() {
    let mut g = Game::new();
    g.block(P, Kind::Repeating, EAST, false, "say tick");
    g.ticks(3);
    assert!(g.said().is_empty(), "Needs Redstone without power");
    g.world.set_command_block_auto(P, true);
    g.ticks(4);
    assert_eq!(g.said().len(), 4, "Always Active: once a tick");
    g.world.set_command_block_auto(P, false);
    g.ticks(3);
    assert!(g.said().len() <= 1, "it stops once neither powered nor active");
    assert!(g.said().is_empty());
    g.world.set_block(P + IVec3::Y, r::REDSTONE_BLOCK);
    g.ticks(3);
    assert_eq!(g.said().len(), 3);
    // `command_blocks_work` false runs nothing and zeroes the count.
    g.rules.set("command_blocks_work", "false").unwrap();
    g.ticks(2);
    assert!(g.said().is_empty());
    assert_eq!(g.success(P), 0);
}

#[test]
fn a_chain_can_replace_an_entity_and_address_the_new_object_by_the_same_uuid() {
    let mut g = Game::new();
    let commands = [
        "summon falling_block ~ ~2 ~ {UUID:[I;1,2,3,4]}",
        "kill 00000001-0000-0002-0000-000300000004",
        "summon text_display ~ ~2 ~ {UUID:[I;1,2,3,4]}",
        "tag 00000001-0000-0002-0000-000300000004 add sign",
    ];
    for (i, cmd) in commands.into_iter().enumerate() {
        let kind = if i == 0 { Kind::Impulse } else { Kind::Chain };
        g.block(P + IVec3::X * i as i32, kind, EAST, i > 0, cmd);
    }
    g.world.set_block(P - IVec3::Z, r::REDSTONE_BLOCK);
    g.tick();
    for i in 0..4 {
        assert_eq!(g.success(P + IVec3::X * i), 1, "block {i}");
    }
    assert!(g.world.falling_blocks().is_empty());
    assert_eq!(g.entities.displays.len(), 1);
    assert!(g.entities.displays[0].tags.has("sign"));
}

#[test]
fn chains_run_in_order_in_the_same_tick_up_to_the_sequence_limit() {
    let mut g = Game::new();
    g.block(P, Kind::Impulse, EAST, false, "say a");
    g.block(P + IVec3::X, Kind::Chain, EAST, false, "say b");
    // The chain turns: the next block is above, facing back west.
    g.block(P + IVec3::X * 2, Kind::Chain, 1, false, "say c");
    g.block(P + IVec3::X * 2 + IVec3::Y, Kind::Chain, 4, false, "say d");
    assert!(g.world.command_block(P + IVec3::X).unwrap().auto, "a new chain block is Always Active");
    g.world.set_block(P - IVec3::Z, r::REDSTONE_BLOCK);
    g.tick();
    assert_eq!(g.said(), ["[@] a", "[@] b", "[@] c", "[@] d"]);
    // `max_command_sequence_length` counts the chain blocks after the first.
    g.rules.set("max_command_sequence_length", "2").unwrap();
    g.world.set_block(P - IVec3::Z, Block::AIR);
    g.world.set_block(P - IVec3::Z, r::REDSTONE_BLOCK);
    g.tick();
    assert_eq!(g.said(), ["[@] a", "[@] b", "[@] c"]);
    // A chain block that Needs Redstone and isn't powered is skipped, and
    // the chain goes on past it.
    g.rules.set("max_command_sequence_length", "65536").unwrap();
    g.world.set_command_block_auto(P + IVec3::X, false);
    g.world.set_block(P - IVec3::Z, Block::AIR);
    g.world.set_block(P - IVec3::Z, r::REDSTONE_BLOCK);
    g.tick();
    assert_eq!(g.said(), ["[@] a", "[@] c", "[@] d"]);
}

#[test]
fn a_conditional_block_runs_only_after_a_success_behind_it() {
    let mut g = Game::new();
    // No cow: `kill` fails, so the conditional chain block doesn't run.
    g.block(P, Kind::Impulse, EAST, false, "kill @e[type=cow]");
    g.block(P + IVec3::X, Kind::Chain, EAST, true, "say after");
    g.world.set_block(P - IVec3::Z, r::REDSTONE_BLOCK);
    g.tick();
    assert_eq!(g.success(P), 0);
    assert!(g.said().is_empty());
    assert!(!g.world.command_block(P + IVec3::X).unwrap().condition_met);
    assert_eq!(g.success(P + IVec3::X), 0, "a conditional block whose condition failed has no success");
    // With a success behind it, it runs.
    g.world.command_block_mut(P).unwrap().base.set_command("say before");
    g.world.set_block(P - IVec3::Z, Block::AIR);
    g.world.set_block(P - IVec3::Z, r::REDSTONE_BLOCK);
    g.tick();
    assert_eq!(g.said(), ["[@] before", "[@] after"]);
    assert!(g.world.command_block(P + IVec3::X).unwrap().condition_met);
    // The previous output of the failed run, with its stamp.
    g.world.command_block_mut(P).unwrap().base.set_command("kill @e[type=cow]");
    g.world.set_block(P - IVec3::Z, Block::AIR);
    g.world.set_block(P - IVec3::Z, r::REDSTONE_BLOCK);
    g.tick();
    assert_eq!(g.world.command_block(P).unwrap().base.last_output.as_deref(), Some("[13:05:09] No entity was found"));
}

#[test]
fn comparators_read_the_success_count() {
    let mut g = Game::new();
    // Two players: `execute as @a` succeeds twice.
    let guest = PlayerSession::new(PlayerId(1), P.as_dvec3() + DVec3::new(0.5, 0.0, -6.5));
    g.players.push(("Bo", guest));
    g.block(P, Kind::Impulse, EAST, false, "execute as @a run say x");
    g.world.set_block(P + IVec3::X - IVec3::Y, Block::STONE);
    g.world.set_block(P + IVec3::X, r::comparator(voxelcraft::world::block::Facing::East, false, false));
    g.world.set_block(P - IVec3::Z, r::REDSTONE_BLOCK);
    g.ticks(4);
    assert_eq!(g.success(P), 2);
    assert_eq!(g.world.container_signal(P), Some(2));
    assert_eq!(g.world.redstone_power(P + IVec3::X * 2), 2);
    assert_eq!(g.said(), ["[Ada] x", "[Bo] x"]);
    // "Searge" answers with its egg and counts one.
    g.world.command_block_mut(P).unwrap().base.set_command("searge");
    g.world.set_block(P - IVec3::Z, Block::AIR);
    g.world.set_block(P - IVec3::Z, r::REDSTONE_BLOCK);
    g.ticks(4);
    assert_eq!(g.success(P), 1);
    assert_eq!(g.world.command_block(P).unwrap().base.last_output.as_deref(), Some("#itzlipofutzli"));
    assert_eq!(g.world.redstone_power(P + IVec3::X * 2), 1);
}

#[test]
fn only_operators_in_creative_place_break_and_open_them() {
    let mut game = Game::new();
    let mut s = PlayerSession::new(PlayerId::HOST, P.as_dvec3());
    let block = cb::IMPULSE;
    game.world.set_block(P, block);
    for (operator, mode, allowed) in [
        (false, GameMode::Creative, false),
        (true, GameMode::Survival, false),
        (true, GameMode::Adventure, false),
        (true, GameMode::Creative, true),
    ] {
        (s.operator, s.mode) = (operator, mode);
        assert_eq!(s.can_use_game_master_blocks(), allowed, "{operator} {mode:?}");
        if mode != GameMode::Adventure {
            assert_eq!(s.may_break_block_at(&game.world, P, None), allowed, "{operator} {mode:?}");
        }
    }
    // Unbreakable by digging, and nothing drops (`noLootTable`).
    assert_eq!(block.hardness(), f32::INFINITY);
    assert_eq!(block.drop(), None);
}

#[test]
fn the_edit_packet_sets_mode_conditional_and_always_active() {
    let mut g = Game::new();
    g.block(P, Kind::Impulse, EAST, false, "");
    let edit = Edit {
        command: "say edited".into(),
        mode: Kind::Repeating,
        track_output: false,
        conditional: true,
        auto: true,
    };
    assert!(g.world.apply_command_block_edit(P, &edit));
    let s = cb::decode(g.world.get_block(P).unwrap()).unwrap();
    assert_eq!((s.kind, s.conditional, s.facing), (Kind::Repeating, true, EAST));
    let e = g.world.command_block(P).unwrap();
    assert_eq!((e.base.command.as_str(), e.base.track_output, e.auto), ("say edited", false, true));
    // Switched to Always Active Repeat, it starts; conditional with nothing
    // behind it, it never runs.
    g.ticks(3);
    assert!(g.said().is_empty());
    let edit = Edit { conditional: false, ..edit };
    assert!(g.world.apply_command_block_edit(P, &edit));
    // `CommandBlock.tick` reads `wasConditionMet` before `markConditionMet`
    // updates it, so the first tick after the edit still sees the unmet
    // condition: two runs in three ticks.
    g.ticks(3);
    assert_eq!(g.said().len(), 2);
    g.ticks(1);
    assert_eq!(g.said().len(), 1);
    // Track Output off keeps no previous output.
    assert_eq!(g.world.command_block(P).unwrap().base.last_output, None);
}

#[test]
fn the_block_entity_survives_save_and_reload_with_javas_tags() {
    let mut g = Game::new();
    g.block(P, Kind::Chain, 3, true, "say saved");
    {
        let e = g.world.command_block_mut(P).unwrap();
        e.base.success_count = 7;
        e.base.custom_name = Some("Keeper".into());
        e.base.last_output = Some("[01:02:03] hello".into());
        e.base.last_execution = 1234;
        e.powered = true;
        e.condition_met = true;
    }
    let text = g.world.command_blocks_to_string();
    for tag in [
        "\"Command\":\"say saved\"",
        "\"SuccessCount\":7",
        "\"CustomName\":\"Keeper\"",
        "\"TrackOutput\":true",
        "\"LastOutput\":\"[01:02:03] hello\"",
        "\"UpdateLastExecution\":true",
        "\"LastExecution\":1234",
        "\"powered\":true",
        "\"auto\":true",
        "\"conditionMet\":true",
    ] {
        assert!(text.contains(tag), "{tag} in {text}");
    }
    let saved = g.world.command_block(P).unwrap().clone();
    let block = g.world.get_block(P).unwrap();
    let mut h = Game::new();
    h.world.set_block(P, block);
    h.world.load_command_blocks(&text);
    assert_eq!(h.world.command_block(P), Some(&saved));
    assert_eq!(h.world.container_signal(P), Some(7));
}

#[test]
fn a_command_block_minecart_runs_on_a_powered_activator_rail_every_four_ticks() {
    let mut g = Game::new();
    let rail = P + IVec3::Z * 3;
    g.world.set_block(rail - IVec3::Y, r::REDSTONE_BLOCK);
    g.world.set_block(rail, rails::with_power(rails::ACTIVATOR_RAIL, true));
    assert!(rails::is_powered(g.world.get_block(rail).unwrap()));
    let id = g.entities.spawn_cart(CartKind::CommandBlock, rail.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
    g.entities.cart_mut(id).unwrap().command_block.set_command("say rolling");
    g.ticks(12);
    let said = g.said();
    assert!((2..=3).contains(&said.len()), "{said:?}");
    assert!(said.iter().all(|l| l.ends_with("] rolling")), "{said:?}");
    assert_eq!(g.entities.cart(id).unwrap().command_block.success_count, 1);
    // An unpowered rail sets nothing off.
    g.world.set_block(rail - IVec3::Y, Block::STONE);
    g.ticks(2);
    g.said();
    g.ticks(12);
    assert!(g.said().is_empty());
    // The cart's command data survives its save record.
    let record = g.entities.cart(id).unwrap().serialize();
    let back = voxelcraft::entity::minecart::Minecart::deserialize(&record).unwrap();
    assert_eq!(back.command_block, g.entities.cart(id).unwrap().command_block);
    assert_eq!(back.kind, CartKind::CommandBlock);
    // `/give` and `--cart` name it, and the other minecarts, by Java id.
    for (id, kind) in [
        ("command_block_minecart", CartKind::CommandBlock),
        ("chest_minecart", CartKind::Chest),
        ("hopper_minecart", CartKind::Hopper),
        ("tnt_minecart", CartKind::Tnt),
        ("furnace_minecart", CartKind::Furnace),
    ] {
        let item = voxelcraft::java_registry::item(id, "").unwrap_or_else(|| panic!("{id}"));
        assert_eq!(CartKind::from_item(item), Some(kind), "{id}");
    }
}

#[test]
fn pick_block_and_the_operator_tab_follow_javas_gates() {
    use voxelcraft::item::Item;
    // `handlePickItemFromBlock` has no game-master check: every state picks
    // its kind's item, which `GameMasterBlockItem` then refuses to place
    // for anyone but an operator in Creative.
    for id in cb::FIRST..=cb::LAST {
        let b = Block(id);
        let kind = cb::decode(b).unwrap().kind;
        assert_eq!(voxelcraft::session::interact::picked_item(b), Item::from_block(cb::item_state(kind)));
    }
    // Operator Utilities lists the three blocks and the minecart only for an
    // operator with the Operator Items Tab option (`hasPermissions`).
    let names = |operator: bool| -> Vec<Item> {
        let c = voxelcraft::creative::catalogue_for(operator);
        let tab = c.index("op_blocks").unwrap();
        c.items(tab).iter().map(|s| s.item).collect()
    };
    assert!(names(false).is_empty());
    assert!(
        !voxelcraft::creative::catalogue().tabs[voxelcraft::creative::catalogue().index("op_blocks").unwrap()].shown()
    );
    let op = names(true);
    for item in [
        Item::from_block(cb::IMPULSE),
        Item::from_block(cb::CHAIN),
        Item::from_block(cb::REPEATING),
        Item::COMMAND_BLOCK_MINECART,
    ] {
        assert!(op.contains(&item), "{item:?} in Operator Utilities");
    }
    let search = &voxelcraft::creative::catalogue_for(true).search;
    assert!(search.iter().any(|s| s.item == Item::COMMAND_BLOCK_MINECART));
    assert!(!voxelcraft::creative::catalogue().search.iter().any(|s| s.item == Item::COMMAND_BLOCK_MINECART));
}

/// v1.5 integration: a block that rewrites its own command with `/data`
/// keeps the new one (Java's `BaseCommandBlock` is the block entity
/// itself), while the run's success count still lands.
#[test]
fn a_block_that_rewrites_its_own_command_keeps_the_new_one() {
    let mut g = Game::new();
    let line = format!("data merge block {} {} {} {{Command:\"say changed\"}}", P.x, P.y, P.z);
    g.block(P, Kind::Impulse, EAST, false, &line);
    g.world.set_block(P - IVec3::X, r::REDSTONE_BLOCK);
    g.tick();
    let e = g.world.command_block(P).unwrap();
    assert_eq!(e.base.command, "say changed");
    assert_eq!(e.base.success_count, 1);
}

// ---- v1.6 Track 5: block entity replacement, clones and comparators ----

impl Game {
    /// One command typed by the host, as an owner.
    fn command(&mut self, line: &str) -> voxelcraft::commands::Reply {
        let players = self
            .players
            .iter_mut()
            .map(|(name, session)| PlayerRef { name: name.to_string(), selected: 0, session })
            .collect();
        let levels =
            vec![LevelRef { dimension: Dimension::Overworld, world: &mut self.world, entities: &mut self.entities }];
        let mut server = Server::new(players, Dimension::Overworld, levels, &self.rules, 7);
        let reply = server.run(0, voxelcraft::agent::PermissionLevel::Owners, line);
        self.outputs.append(&mut server.outputs);
        reply
    }
}

fn at(p: IVec3) -> String {
    format!("{} {} {}", p.x, p.y, p.z)
}

/// A command block that clones another over itself: Java's clone puts a
/// barrier first, so the copy is a new block entity, and the run's success
/// count, `LastExecution` and an `execute store` bound to the old one stay
/// with the old object (`performCommand` and `BlockDataAccessor` hold it).
#[test]
fn a_block_cloned_over_the_one_running_keeps_the_copys_data() {
    let mut g = Game::new();
    let q = P + IVec3::new(0, 0, -4);
    g.block(q, Kind::Impulse, EAST, false, "say copied");
    g.world.command_block_mut(q).unwrap().base.success_count = 7;
    let line = format!("execute store result block {} auto byte 1 run clone {} {} {}", at(P), at(q), at(q), at(P));
    g.block(P, Kind::Impulse, EAST, false, &line);
    g.world.set_block(P - IVec3::X, r::REDSTONE_BLOCK);
    g.tick();
    let e = g.world.command_block(P).unwrap();
    assert_eq!(e.base.command, "say copied");
    assert_eq!(e.base.success_count, 7, "the run's count went to the old block entity");
    assert_eq!(e.base.last_execution, -1, "and so did its LastExecution");
    assert!(!e.auto, "the store's 1 went to the old block entity too");
}

/// `/clone` onto an identical command block still makes a new block entity
/// and calls `setChanged`, so a comparator reads the copied count.
#[test]
fn cloning_onto_an_identical_command_block_refreshes_comparators() {
    let mut g = Game::new();
    let q = P + IVec3::new(0, 0, -4);
    g.block(P, Kind::Impulse, EAST, false, "say here");
    g.block(q, Kind::Impulse, EAST, false, "say there");
    g.world.command_block_mut(q).unwrap().base.success_count = 5;
    g.world.set_block(P + IVec3::X - IVec3::Y, Block::STONE);
    g.world.set_block(P + IVec3::X, r::comparator(voxelcraft::world::block::Facing::East, false, false));
    g.ticks(4);
    assert_eq!(g.world.redstone_power(P + IVec3::X * 2), 0);
    let reply = g.command(&format!("clone {} {} {}", at(q), at(q), at(P)));
    assert!(reply.errors.is_empty(), "{:?}", reply.errors);
    g.ticks(4);
    assert_eq!(g.success(P), 5);
    assert_eq!(g.world.redstone_power(P + IVec3::X * 2), 5);
}

/// A cloned Always Active block starts: the new block entity's
/// `loadAdditional` turns `auto` on through `setAutomatic`, which schedules
/// it. `/data` turning `auto` on does the same.
#[test]
fn cloned_always_active_blocks_start() {
    let mut g = Game::new();
    let q = P + IVec3::new(0, 0, -4);
    g.block(q, Kind::Repeating, EAST, false, "say again");
    // Always Active without the schedule `setAutomatic` would make.
    g.world.command_block_mut(q).unwrap().auto = true;
    g.ticks(2);
    assert!(g.said().is_empty());
    let reply = g.command(&format!("clone {} {} {}", at(q), at(q), at(P)));
    assert!(reply.errors.is_empty(), "{:?}", reply.errors);
    g.ticks(3);
    assert_eq!(g.said(), ["[@] again"; 3]);
    // `/data merge` on the original: its `auto` was already on, so nothing
    // new is scheduled; turned off and on again, it starts.
    g.command(&format!("data merge block {} {{auto:0b}}", at(q)));
    g.command(&format!("data merge block {} {{auto:1b}}", at(q)));
    g.said();
    g.ticks(1);
    assert_eq!(g.said().len(), 2, "both repeat");
}

/// v1.6 Track 6 (DEF-03): `ServerPlayerGameMode.useItemOn` skips the
/// block's use when the player sneaks with something in either hand
/// (`haveSomethingInOurHands` covers the off-hand too), so sneaking with only
/// an off-hand block places it against the command block instead of opening
/// the editor; with both hands empty, sneaking still opens it.
#[test]
fn sneaking_with_only_an_off_hand_block_does_not_open_the_editor() {
    use voxelcraft::inventory::Stack;
    use voxelcraft::item::Item;
    use voxelcraft::player::EYE_HEIGHT;
    use voxelcraft::session::interact::{UseContext, Used};
    let mut g = Game::new();
    g.block(P, Kind::Impulse, 3, false, "say hi");
    let (_, mut s) = g.players.pop().unwrap();
    let eye = P.as_dvec3() + DVec3::new(0.5, 0.5, 3.5);
    let face = P.as_dvec3() + DVec3::new(0.5, 0.5, 1.0);
    let d = (face - eye).normalize();
    s.player.pos = eye - DVec3::Y * EYE_HEIGHT;
    s.player.yaw = d.z.atan2(d.x) as f32;
    s.player.pitch = d.y.asin() as f32;
    fn used(g: &mut Game, s: &mut PlayerSession, sneaking: bool) -> Option<(Used, bool)> {
        let ctx = UseContext { sneaking, others: &[], spare_block: false };
        // The main hand's use passing with nothing to do is an error.
        s.use_held(0, &mut g.world, &mut g.entities, &ctx).ok().flatten().map(|u| (u.used, u.off_hand))
    }
    // Both hands empty: sneaking opens it all the same.
    assert!(s.block_takes_use(0, &g.world, true));
    assert_eq!(used(&mut g, &mut s, true), Some((Used::EditCommandBlock { cell: P }, false)));
    // Only the off-hand holds a block: standing opens the editor ...
    s.inventory.offhand = Some(Stack::new(Item::from_block(Block::STONE), 64));
    assert_eq!(used(&mut g, &mut s, false), Some((Used::EditCommandBlock { cell: P }, false)));
    // ... and sneaking passes the block by, so the off-hand's stone is used.
    assert!(!s.block_takes_use(0, &g.world, true));
    let sneaked = used(&mut g, &mut s, true);
    assert!(
        !matches!(sneaked, Some((Used::EditCommandBlock { .. }, _))),
        "sneaking with an off-hand block opened the editor: {sneaked:?}"
    );
}

/// `/return run` hands the block's own callback to the command it runs, so
/// a `run execute` under it counts its one success once, not twice.
#[test]
fn return_run_execute_counts_one_success() {
    let mut g = Game::new();
    g.block(P, Kind::Impulse, EAST, false, "return run execute run say hello");
    g.world.set_block(P - IVec3::Z, r::REDSTONE_BLOCK);
    g.ticks(4);
    assert_eq!(g.success(P), 1);
}
