//! v1.6 Track 1: data packs in a world (DEF-05, the data half): a pack's
//! recipes, loot tables, tags and advancements over the built-in ones,
//! `/datapack` and `/reload` with Java 26.3's messages, and the saved
//! lists. See `docs/verification/2026-12-06-v1.6-track-1-data-packs.md`.
//!
//! The packs a world installs are the process's data, so every test here
//! holds one lock and puts the built-in data back when done.
mod common;

use common::{lock, pack, world_dir};
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::advancement;
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::{LevelRef, PlayerRef, Reply, Server};
use voxelcraft::crafting::Grid;
use voxelcraft::crafting::book::{RecipeId, java_item};
use voxelcraft::datapack::{self, DataPackConfig, PackManager};
use voxelcraft::entity::{Entities, PlayerId};
use voxelcraft::inventory::Stack;
use voxelcraft::item::Item;
use voxelcraft::rules::GameRules;
use voxelcraft::session::PlayerSession;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::furnace::FurnaceKind;
use voxelcraft::world::loot::{LootRandom, roll_items};
use voxelcraft::world::terrain::{Dimension, Generator};

fn item(id: &str) -> Item {
    java_item(id).unwrap_or_else(|| panic!("{id}"))
}

fn grid(cells: &[(usize, &str)]) -> Grid {
    let mut g = Grid::new(3);
    for &(i, id) in cells {
        g.cells[i] = Some(Stack::new(item(id), 1));
    }
    g
}

#[test]
fn pack_recipes_replace_and_add_and_go_away_with_the_pack() {
    let _held = lock();
    let world = world_dir("datapacks", "recipes");
    pack(
        &world,
        "p",
        &[
            // Same id as the built-in stick recipe: two planks make a diamond.
            (
                "data/minecraft/recipe/stick.json",
                r##"{"type":"minecraft:crafting_shaped","pattern":["#","#"],"key":{"#":"#minecraft:planks"},"result":{"id":"minecraft:diamond"}}"##,
            ),
            // A built-in id whose file is broken: that recipe is gone.
            ("data/minecraft/recipe/torch.json", "{ not json"),
            (
                "data/demo/recipe/emerald.json",
                r#"{"type":"crafting_shapeless","ingredients":["minecraft:dirt","minecraft:dirt"],"result":{"id":"minecraft:emerald","count":2}}"#,
            ),
            (
                "data/demo/recipe/dirt_to_diamond.json",
                r#"{"type":"smelting","ingredient":"minecraft:dirt","cookingtime":200,"result":{"id":"minecraft:diamond"}}"#,
            ),
            (
                "data/demo/recipe/dirt_cutting.json",
                r#"{"type":"stonecutting","ingredient":"minecraft:dirt","result":{"id":"minecraft:stick","count":4}}"#,
            ),
            // Not a recipe: skipped with an error, the rest load.
            ("data/demo/recipe/bad.json", r#"{"type":"minecraft:crafting_shapeless","ingredients":[]}"#),
        ],
    );
    let sticks = grid(&[(1, "oak_planks"), (4, "oak_planks")]);
    let torch = grid(&[(1, "coal"), (4, "stick")]);
    let built_in_torch = torch.result();
    assert_eq!(sticks.result(), Some(Stack::new(Item::STICK, 4)));
    assert!(built_in_torch.is_some());
    let manager = PackManager::open(Some(&world), &DataPackConfig::default());
    assert_eq!(manager.repository.selected_ids(), ["vanilla", "file/p"]);
    manager.install();
    assert_eq!(sticks.result(), Some(Stack::new(Item::DIAMOND, 1)));
    assert_eq!(torch.result(), None);
    assert_eq!(grid(&[(0, "dirt"), (8, "dirt")]).result(), Some(Stack::new(Item::EMERALD, 2)));
    // The book shows a replacing recipe under the built-in id (v1.7 Track
    // 1) and hides a broken one.
    assert_eq!(RecipeId::from_name("stick").unwrap().recipe().map(|r| r.result.item), Some(Item::DIAMOND));
    assert!(RecipeId::from_name("torch").unwrap().recipe().is_none());
    assert!(RecipeId::from_name("oak_planks").unwrap().recipe().is_some());
    // Cooking and the stonecutter.
    assert_eq!(FurnaceKind::Normal.smelt(item("dirt")), Some(Item::DIAMOND));
    assert_eq!(FurnaceKind::Smoker.smelt(item("dirt")), None);
    assert_eq!(FurnaceKind::Normal.smelt(item("raw_iron")), Some(Item::IRON_INGOT));
    assert_eq!(&*voxelcraft::crafting::stonecutting::menu(item("dirt")), [(Item::STICK, 4)]);
    assert!(!voxelcraft::crafting::stonecutting::menu(item("stone")).is_empty());
    // Disabled again: the built-in recipes are back.
    datapack::active::reset();
    assert_eq!(sticks.result(), Some(Stack::new(Item::STICK, 4)));
    assert_eq!(torch.result(), built_in_torch);
    assert!(voxelcraft::crafting::stonecutting::menu(item("dirt")).is_empty());
    let _ = std::fs::remove_dir_all(&world);
}

fn roll(name: &str) -> Vec<Stack> {
    roll_items(name, &mut LootRandom::new(5), Some)
}

#[test]
fn signed_loot_weights_load_and_only_positive_entries_roll_without_luck() {
    let _held = lock();
    let world = world_dir("datapacks", "weights");
    let mut manager = common::install(&world);
    pack(
        &world,
        "weights",
        &[(
            "data/demo/loot_table/weights.json",
            r#"{"pools":[
        {"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:diamond","weight":0,"quality":1}]},
        {"rolls":1,"entries":[{"type":"minecraft:empty","weight":-1},{"type":"minecraft:empty","weight":0}]},
        {"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:diamond","weight":-2},
          {"type":"minecraft:item","name":"minecraft:stick"},{"type":"minecraft:empty","weight":0}]}
    ]}"#,
        )],
    );
    manager.reload_with(&["vanilla", "file/weights"]).unwrap();
    assert_eq!(roll("demo:weights"), [Stack::new(Item::STICK, 1)]);
    let _ = std::fs::remove_dir_all(world);
}

#[test]
fn pack_loot_tables_and_tags() {
    let _held = lock();
    let world = world_dir("datapacks", "loot");
    pack(
        &world,
        "p",
        &[
            (
                "data/minecraft/loot_table/chests/simple_dungeon.json",
                r#"{"pools":[{"rolls":2,"entries":[{"type":"minecraft:item","name":"minecraft:diamond"}]}]}"#,
            ),
            (
                "data/demo/loot_table/prize.json",
                r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:loot_table","value":"minecraft:chests/simple_dungeon"}]}]}"#,
            ),
            ("data/minecraft/loot_table/chests/igloo_chest.json", r#"{"pools":[{"entries":[]}]}"#),
            // Tags add to the built-in ones unless they replace them.
            ("data/minecraft/tags/item/planks.json", r#"{"values":["minecraft:diamond"]}"#),
            ("data/minecraft/tags/entity_type/undead.json", r#"{"replace":true,"values":["minecraft:cow"]}"#),
            ("data/demo/tags/item/gems.json", r##"{"values":["minecraft:emerald","#minecraft:planks"]}"##),
        ],
    );
    assert!(roll("simple_dungeon").iter().any(|s| s.item != Item::DIAMOND));
    let unknown = |r: Reply| r.errors.iter().any(|e| e.starts_with("Unknown item tag"));
    assert!(unknown(Game::new(None).reply("clear @s #demo:gems 0")));
    let manager = PackManager::open(Some(&world), &DataPackConfig::default());
    manager.install();
    let dungeon = roll("simple_dungeon");
    assert_eq!(dungeon, [Stack::new(Item::DIAMOND, 1), Stack::new(Item::DIAMOND, 1)]);
    assert_eq!(roll("demo:prize").len(), 2);
    // A broken file for a built-in table leaves no table.
    assert!(roll("igloo_chest").is_empty());
    let a = datapack::active::active().expect("installed");
    assert!(a.tag("item", "planks").unwrap().iter().any(|i| i == "oak_planks"));
    assert!(a.tag("item", "planks").unwrap().iter().any(|i| i == "diamond"));
    assert_eq!(a.tag("entity_type", "#minecraft:undead").unwrap(), ["cow"]);
    let gems = a.tag("item", "demo:gems").unwrap();
    assert_eq!(gems[0], "emerald");
    assert!(gems.iter().any(|i| i == "oak_planks") && gems.iter().any(|i| i == "diamond"));
    assert!(
        advancement::tagged("entity_type", "undead", "cow") && !advancement::tagged("entity_type", "undead", "husk")
    );
    // The same tags drive commands (`#minecraft:planks` in an item test).
    let mut g = Game::new(None);
    assert!(!unknown(g.reply("clear @s #demo:gems 0")));
    datapack::active::reset();
    assert!(unknown(g.reply("clear @s #demo:gems 0")));
    assert!(!advancement::tagged("entity_type", "undead", "cow"));
    assert!(roll("simple_dungeon").iter().any(|s| s.item != Item::DIAMOND));
    let _ = std::fs::remove_dir_all(&world);
}

#[test]
fn pack_advancements_replace_add_and_keep_progress() {
    let _held = lock();
    let world = world_dir("datapacks", "advancements");
    pack(
        &world,
        "p",
        &[
            (
                "data/minecraft/advancement/story/mine_stone.json",
                r#"{"parent":"minecraft:story/root","criteria":{"got":{"trigger":"minecraft:inventory_changed","conditions":{"items":[{"items":"minecraft:diamond"}]}}},
               "display":{"icon":{"id":"minecraft:diamond"},"title":"Shiny","description":{"translate":"advancements.story.mine_diamond.description"}}}"#,
            ),
            (
                "data/demo/advancement/root.json",
                r#"{"criteria":{"tick":{"trigger":"minecraft:tick"}},"display":{"icon":{"id":"minecraft:emerald"},"title":"Demo","description":"A tab","background":"minecraft:block/stone","show_toast":false,"announce_to_chat":false}}"#,
            ),
            (
                "data/demo/advancement/child.json",
                r#"{"parent":"demo:root","criteria":{"never":{"trigger":"minecraft:impossible"}},"display":{"icon":{"id":"minecraft:stick"},"title":"Child","description":"d"}}"#,
            ),
            (
                "data/demo/advancement/orphan.json",
                r#"{"parent":"demo:missing","criteria":{"x":{"trigger":"minecraft:tick"}}}"#,
            ),
            ("data/demo/advancement/unread.json", r#"{"criteria":{"x":{"trigger":"minecraft:no_such_trigger"}}}"#),
        ],
    );
    let built_in = advancement::all().len();
    let stone = advancement::by_key("story/mine_stone").unwrap();
    assert_eq!(advancement::get(stone).title, "Stone Age");
    let mut progress = advancement::Progress::default();
    progress.grant(advancement::by_key("story/root").unwrap(), "crafting_table", 1);
    let saved = progress.serialize();
    let manager = PackManager::open(Some(&world), &DataPackConfig::default());
    manager.install();
    // Replaced, added (with a new tab), the orphan left out.
    let stone = advancement::by_key("minecraft:story/mine_stone").unwrap();
    assert_eq!(advancement::get(stone).title, "Shiny");
    assert_eq!(advancement::get(stone).description, "Acquire diamonds");
    assert_eq!(advancement::get(stone).criteria[0].trigger, "inventory_changed");
    let root = advancement::by_key("demo:root").expect("added");
    assert!(advancement::get(root).parent.is_none() && !advancement::get(root).toast);
    assert_eq!(advancement::get(advancement::by_key("demo:child").unwrap()).parent, Some(root));
    assert!(advancement::by_key("demo:orphan").is_none());
    assert!(advancement::by_key("demo:unread").is_some(), "kept, its criterion never granted");
    assert_eq!(advancement::all().len(), built_in + 3);
    // Progress saved by key reads back over the new tree.
    let back = advancement::Progress::deserialize(&saved);
    assert!(back.is_done(advancement::by_key("story/root").unwrap()));
    let mut p = advancement::Progress::deserialize("{}");
    assert!(p.grant(root, "tick", 3) && p.is_done(root));
    let text = p.serialize();
    assert!(text.contains("demo:root"));
    datapack::active::reset();
    assert_eq!(advancement::all().len(), built_in);
    // Without the pack its progress is dropped, as Java's is.
    assert_eq!(advancement::Progress::deserialize(&text).serialize(), "{}");
    let _ = std::fs::remove_dir_all(&world);
}

const FEET: DVec3 = DVec3::new(8.5, 150.0, 8.5);

/// A host in an empty sky, with the world's packs.
struct Game {
    world: World,
    entities: Entities,
    rules: GameRules,
    host: PlayerSession,
    packs: Option<PackManager>,
}

impl Game {
    fn new(packs: Option<PackManager>) -> Self {
        let mut saved = rustc_hash::FxHashMap::default();
        saved.insert(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        let world = World::new_headless(Arc::new(Generator::new(1)), saved, 2);
        Self {
            world,
            entities: Entities::new(1),
            rules: GameRules::default(),
            host: PlayerSession::new(PlayerId::HOST, FEET),
            packs,
        }
    }

    fn run(&mut self, level: PermissionLevel, line: &str) -> Reply {
        let players = vec![PlayerRef { name: "Ada".into(), selected: 0, session: &mut self.host }];
        let levels =
            vec![LevelRef { dimension: Dimension::Overworld, world: &mut self.world, entities: &mut self.entities }];
        // As in the game, hold the current registry snapshot for this
        // entire dispatch. A reload only takes effect after it returns.
        let loot = self.packs.as_ref().and_then(|_| datapack::game_loot::registries());
        let mut server = Server::new(players, Dimension::Overworld, levels, &self.rules, 7);
        server.loot.registries = loot.as_deref();
        server.packs = self.packs.as_mut();
        server.run(0, level, line)
    }

    fn reply_at(&mut self, level: PermissionLevel, line: &str) -> Reply {
        let reply = self.run(level, line);
        // What the game does once a command is done.
        if let Some(m) = self.packs.as_mut() {
            m.commit_reload();
        }
        reply
    }

    fn reply(&mut self, line: &str) -> Reply {
        self.reply_at(PermissionLevel::Owners, line)
    }

    #[track_caller]
    fn ok(&mut self, line: &str) -> String {
        let reply = self.reply(line);
        assert_eq!(reply.errors, Vec::<String>::new(), "{line}");
        reply.feedback.join("\n")
    }

    #[track_caller]
    fn err(&mut self, line: &str) -> String {
        let reply = self.reply(line);
        assert!(reply.feedback.is_empty(), "{line}: {reply:?}");
        reply.errors.first().unwrap_or_else(|| panic!("{line} worked")).clone()
    }

    fn selected(&self) -> Vec<String> {
        self.packs.as_ref().unwrap().repository.selected_ids().to_vec()
    }
}

const RELOAD_FAILED: &str = "Reload failed; keeping old data";
const DIAMOND: &str = r#"{"type":"crafting_shapeless","ingredients":["dirt"],"result":{"id":"diamond"}}"#;
const STICK: &str = r#"{"type":"crafting_shapeless","ingredients":["dirt"],"result":{"id":"stick"}}"#;
const PRIZE: &str = r#"{"pools":[{"rolls":1,"entries":[{"type":"item","name":"diamond"}]}]}"#;
const RECURSIVE: &str = r#"{"pools":[{"rolls":1,"entries":[{"type":"loot_table","value":"demo:loop"}]}]}"#;

#[test]
fn a_failed_reload_keeps_the_whole_install_and_a_repaired_pack_publishes_once() {
    let _held = lock();
    let world = world_dir("datapacks", "transaction");
    pack(
        &world,
        "original",
        &[
            ("data/demo/recipe/gem.json", DIAMOND),
            ("data/demo/loot_table/prize.json", PRIZE),
            ("data/demo/advancement/root.json", r#"{"criteria":{"done":{"trigger":"impossible"}}}"#),
            ("data/demo/tags/item/base.json", r#"{"values":["dirt"]}"#),
        ],
    );
    let mut game = Game::new(Some(common::install(&world)));
    let before = game.packs.as_ref().unwrap();
    let config = before.config().clone();
    let files = Arc::clone(before.packs());
    let generation = datapack::generation();
    let payload = datapack::active::lan_payload();
    let root = advancement::by_key("demo:root").unwrap();
    assert!(game.host.advancements.grant(root, "done", 10));
    let saved = game.host.advancements.serialize();
    let dirt = grid(&[(0, "dirt")]);
    assert_eq!(dirt.result(), Some(Stack::new(Item::DIAMOND, 1)));
    // Two discoveries happen together. Even the *valid* changes must wait.
    pack(&world, "original", &[("data/demo/recipe/gem.json", STICK)]);
    pack(&world, "new", &[("data/demo/loot_table/loop.json", RECURSIVE)]);
    assert_eq!(game.err("reload"), RELOAD_FAILED);
    let still = game.packs.as_ref().unwrap();
    assert!(!still.reload_pending());
    assert_eq!(still.config(), &config);
    assert_eq!(still.repository.selected_ids(), config.enabled);
    assert!(Arc::ptr_eq(still.packs(), &files));
    assert_eq!(datapack::generation(), generation);
    assert_eq!(datapack::active::lan_payload(), payload);
    assert_eq!(game.host.advancements.serialize(), saved);
    assert!(game.host.advancements.is_done(root));
    assert_eq!(dirt.result(), Some(Stack::new(Item::DIAMOND, 1)));
    assert_eq!(roll("demo:prize"), [Stack::new(Item::DIAMOND, 1)]);
    assert_eq!(datapack::active::active().unwrap().tag("item", "demo:base").unwrap(), ["dirt"]);

    // The validated snapshot must survive a further edit during a
    // background level command, before the game gets its players back.
    pack(
        &world,
        "new",
        &[
            ("data/demo/tags/item/new.json", r#"{"values":["dirt"]}"#),
            ("data/demo/recipe/new.json", DIAMOND),
            ("data/demo/advancement/new.json", r#"{"criteria":{"new":{"trigger":"impossible"}}}"#),
            (
                "data/demo/function/hello.mcfunction",
                "advancement grant @s only demo:new\nrecipe give @s demo:new\nclear @s #demo:new 0",
            ),
            ("data/demo/function/bad.mcfunction", "/say slash"),
            ("data/demo/tags/item/bad.json", "broken"),
            (
                "data/demo/loot_table/warning.json",
                r#"{"type":"chest","pools":[{"condition":{"type":"killed_by_player"},"rolls":1,"entries":[]}]}"#,
            ),
        ],
    );
    let reply = game.run(PermissionLevel::Gamemasters, "reload");
    assert!(reply.errors.is_empty(), "{reply:?}");
    let m = game.packs.as_mut().unwrap();
    assert!(m.reload_pending());
    assert_eq!(datapack::generation(), generation);
    assert_eq!(dirt.result(), Some(Stack::new(Item::DIAMOND, 1)));
    std::fs::write(world.join("datapacks/original/data/demo/recipe/gem.json"), "bad edit").unwrap();
    let resources = m.commit_reload().unwrap();
    assert!(resources.functions.function("demo:hello").is_some());
    assert!(resources.functions.function("demo:bad").is_none());
    assert!(resources.loot.loot_tables.contains_key("demo:warning"));
    assert!(std::sync::Arc::ptr_eq(&resources.loot, &datapack::game_loot::registries().unwrap()));
    assert!(m.commit_reload().is_none());
    assert_eq!(m.config().enabled, ["vanilla", "file/original", "file/new"]);
    assert_eq!(datapack::generation(), generation + 1);
    assert_eq!(dirt.result(), Some(Stack::new(Item::STICK, 1)));
    assert_eq!(game.err("execute run reload"), RELOAD_FAILED);
    assert_eq!(datapack::generation(), generation + 1);
    let _ = std::fs::remove_dir_all(world);
}

#[test]
fn commands_in_one_function_compose_selections_and_preserve_new_discoveries() {
    let _held = lock();
    let world = world_dir("datapacks", "batch");
    pack(&world, "a", &[]);
    pack(&world, "b", &[]);
    let mut g = Game::new(Some(common::install(&world)));
    let generation = datapack::generation();
    g.ok(r#"datapack create fresh "new""#);
    for line in [r#"datapack disable "file/a""#, r#"datapack disable "file/b""#, "reload"] {
        let reply = g.run(PermissionLevel::Owners, line);
        assert!(reply.errors.is_empty(), "{line}: {reply:?}");
    }
    let repeat = g.run(PermissionLevel::Owners, r#"datapack disable "file/a""#);
    assert_eq!(repeat.errors, ["Pack 'file/a' is not enabled!"]);
    assert_eq!(g.selected(), ["vanilla", "file/a", "file/b"]);
    assert_eq!(datapack::generation(), generation);
    // A failed selection does not undo an earlier successful command.
    pack(&world, "a", &[("data/demo/recipe/fault.json", "{")]);
    let bad = g.run(PermissionLevel::Owners, r#"datapack enable "file/a""#);
    assert_eq!(bad.errors, [RELOAD_FAILED]);
    let manager = g.packs.as_mut().unwrap();
    assert!(manager.commit_reload().is_some());
    assert_eq!(manager.config().disabled, ["file/a", "file/b"]);
    assert_eq!(g.selected(), ["vanilla", "file/fresh"]);
    assert_eq!(datapack::generation(), generation + 1);
    std::fs::remove_dir_all(world.join("datapacks/b")).unwrap();
    assert_eq!(g.err(r#"datapack enable "file/b""#), RELOAD_FAILED);
    assert_eq!(datapack::generation(), generation + 1);
    let _ = std::fs::remove_dir_all(world);
}

#[test]
fn unavailable_features_skip_new_packs_but_protect_the_current_install() {
    let _held = lock();
    let world = world_dir("datapacks", "features");
    pack(&world, "a", &[]);
    let mut g = Game::new(Some(common::install(&world)));
    let meta = r#"{"pack":{"description":"flags","min_format":129,"max_format":129},"features":{"enabled":["trade_rebalance"]}}"#;
    pack(&world, "b", &[("pack.mcmeta", meta)]);
    pack(&world, "c", &[]);
    g.ok("reload");
    assert_eq!(g.selected(), ["vanilla", "file/a", "file/c"]);
    assert!(g.packs.as_ref().unwrap().repository.is_available("file/b"));
    pack(&world, "a", &[("pack.mcmeta", meta)]);
    assert_eq!(g.err("reload"), RELOAD_FAILED);
    assert_eq!(g.selected(), ["vanilla", "file/a", "file/c"]);
    let _ = std::fs::remove_dir_all(world);
}

#[test]
fn enabling_disabling_and_listing_packs_do_not_lose_the_running_selection() {
    let _held = lock();
    let world = world_dir("datapacks", "selection");
    pack(&world, "a", &[("data/demo/recipe/gem.json", "broken underneath")]);
    pack(&world, "b", &[("data/demo/recipe/gem.json", DIAMOND)]);
    pack(&world, "c", &[("data/minecraft/loot_table/chests/simple_dungeon.json", "invalid")]);
    let config = DataPackConfig {
        enabled: vec!["vanilla".into(), "file/a".into(), "file/b".into()],
        disabled: vec!["file/c".into()],
    };
    let m = PackManager::open(Some(&world), &config);
    m.install();
    let mut g = Game::new(Some(m));
    // Only the winning file is checked. Disabling it exposes an invalid file.
    assert_eq!(g.ok("reload"), "Reloading!");
    let before = datapack::generation();
    assert_eq!(g.err(r#"datapack disable "file/b""#), RELOAD_FAILED);
    assert_eq!(g.err(r#"datapack enable "file/c""#), RELOAD_FAILED);
    assert_eq!(g.packs.as_ref().unwrap().config(), &config);
    assert_eq!(g.selected(), config.enabled);
    assert_eq!(datapack::generation(), before);
    std::fs::write(world.join("datapacks/b/pack.mcmeta"), "bad").unwrap();
    assert!(g.ok("datapack list enabled").contains("file/b"));
    assert_eq!(g.err("reload"), RELOAD_FAILED);
    assert_eq!(g.packs.as_ref().unwrap().config(), &config);
    assert_eq!(datapack::generation(), before);
    pack(&world, "a", &[("data/demo/recipe/gem.json", STICK)]);
    g.ok(r#"datapack disable "file/b""#);
    assert_eq!(g.selected(), ["vanilla", "file/a"]);
    assert_eq!(grid(&[(0, "dirt")]).result(), Some(Stack::new(Item::STICK, 1)));
    let _ = std::fs::remove_dir_all(world);
}

#[test]
fn reloading_rebinds_unclaimed_rewards_and_recipe_events_by_name() {
    let _held = lock();
    let world = world_dir("datapacks", "remap");
    let root = r#"{"criteria":{"x":{"trigger":"impossible"}},"rewards":{"experience":7,"recipes":["demo:z"]}}"#;
    pack(&world, "one", &[("data/demo/advancement/z.json", root), ("data/demo/recipe/z.json", STICK)]);
    let mut manager = common::install(&world);
    let mut session = Game::new(None).host;
    let first = advancement::by_key("demo:z").unwrap();
    let recipe = RecipeId::from_name("demo:z").unwrap();
    assert!(session.advancements.grant(first, "x", 456));
    session.advancements.defer(first);
    assert!(session.recipe_book.unlock(recipe));
    let old = datapack::PreviousIds::capture();
    pack(&world, "two", &[("data/demo/advancement/a.json", root), ("data/demo/recipe/a.json", DIAMOND)]);
    manager.reload_with(&["vanilla", "file/one", "file/two"]).unwrap();
    old.rebind(&mut session);
    let current = advancement::by_key("demo:z").unwrap();
    let now = RecipeId::from_name("demo:z").unwrap();
    assert_ne!(first, current);
    assert_ne!(recipe, now);
    assert_eq!(session.advancements.take_experience(), 7);
    assert_eq!(session.advancements.take_completed(), [current]);
    assert_eq!(session.advancements.take_rewards(), [current]);
    assert_eq!(session.advancements.take_deferred(), [current]);
    assert_eq!(session.recipe_book.take_unlocked(), [now]);
    assert!(session.recipe_book.knows(now));
    assert!(!session.recipe_book.knows(recipe));
    assert!(session.advancements.is_done(current));
    assert!(!session.advancements.is_done(first));
    let old = datapack::PreviousIds::capture();
    manager.reload_with(&["vanilla"]).unwrap();
    old.rebind(&mut session);
    assert_eq!(session.advancements.serialize(), "{}");
    assert!(session.recipe_book.take_toasts().is_empty());
    let _ = std::fs::remove_dir_all(world);
}

#[test]
fn loot_uses_the_candidates_own_predicate_and_potion_tags() {
    use voxelcraft::loot_data::{Ctx, NoEnv};
    use voxelcraft::potion::Potion;

    let _held = lock();
    let world = world_dir("datapacks", "loot-tag-reload");
    let mut game = Game::new(Some(common::install(&world)));
    pack(
        &world,
        "one",
        &[
            ("data/demo/predicate/yes.json", r#"{"type":"random_chance","chance":1}"#),
            ("data/demo/predicate/no.json", r#"{"type":"random_chance","chance":0}"#),
            ("data/demo/tags/predicate/inner.json", r#"{"values":["demo:no","demo:yes"]}"#),
            ("data/demo/tags/predicate/test.json", r##"{"values":["#demo:inner","demo:yes"]}"##),
            ("data/demo/predicate/some.json", r##"{"type":"any_of","terms":"#demo:test"}"##),
            ("data/demo/predicate/all.json", r##"{"type":"all_of","terms":"#demo:test"}"##),
            ("data/minecraft/tags/potion/tradeable.json", r#"{"replace":true,"values":["healing"]}"#),
            ("data/demo/tags/potion/mix.json", r##"{"values":["#tradeable"]}"##),
            ("data/demo/item_modifier/brew.json", r##"{"type":"set_random_potion","options":"#demo:mix"}"##),
        ],
    );
    let reply = game.run(PermissionLevel::Owners, "reload");
    assert!(reply.errors.is_empty(), "{reply:?}");
    let resources = game.packs.as_mut().unwrap().commit_reload().unwrap();
    let mut rng = LootRandom::new(4);
    let mut ctx = Ctx::new(&NoEnv, &mut rng);
    ctx.registries = Some(&resources.loot);
    assert!(resources.loot.predicates["demo:some"].test(&mut ctx));
    assert!(!resources.loot.predicates["demo:all"].test(&mut ctx));
    let water = Stack::new(Item::potion(Potion::WATER), 1);
    let result = resources.loot.item_modifiers["demo:brew"].apply(Some(water), &mut ctx).unwrap();
    assert_eq!(result.item, Item::potion(Potion::from_id("healing").unwrap()));
    // Required tag references and indirect cycles are fatal even if a
    // same-named tag still exists in the currently installed snapshot.
    pack(&world, "two", &[("data/demo/tags/predicate/test.json", r#"{"replace":true,"values":["demo:some"]}"#)]);
    assert_eq!(game.err("reload"), RELOAD_FAILED);
    pack(&world, "two", &[("data/demo/tags/potion/mix.json", r#"{"replace":true,"values":["demo:missing"]}"#)]);
    assert_eq!(game.err("reload"), RELOAD_FAILED);
    assert_eq!(game.selected(), ["vanilla", "file/one"]);
    let _ = std::fs::remove_dir_all(world);
}

#[test]
fn enchantment_tags_follow_the_rolling_snapshot_across_reload_and_reopen() {
    use Enchantment::{Mending, SilkTouch};
    use voxelcraft::enchant::{Enchantment, enchant_with_levels};
    use voxelcraft::loot_data::{Ctx, NoEnv, Registries};

    let _held = lock();
    let dir = world_dir("datapacks", "loot-enchantment-tags");
    let mut game = Game::new(Some(common::install(&dir)));
    let tag = "data/demo/tags/enchantment/choice.json";
    let modifier = "data/demo/item_modifier/pick.json";
    let write = |id: &str| {
        let choices = format!(r#"{{"values":["{id}",{{"id":"demo:absent","required":false}}]}}"#);
        pack(
            &dir,
            "one",
            &[
                (tag, &choices),
                ("data/demo/tags/enchantment/nested.json", r##"{"values":["#demo:choice","#demo:choice"]}"##),
                (
                    "data/minecraft/tags/enchantment/on_random_loot.json",
                    r##"{"replace":true,"values":["#demo:nested"]}"##,
                ),
                ("data/demo/tags/enchantment/empty.json", r#"{"values":[]}"#),
                (modifier, r##"{"type":"enchant_randomly","options":"#demo:nested"}"##),
                (
                    "data/demo/item_modifier/cost.json",
                    r##"{"type":"enchant_with_levels","levels":30,"options":"#on_random_loot"}"##,
                ),
                ("data/demo/item_modifier/no_pick.json", r##"{"type":"enchant_randomly","options":"#demo:empty"}"##),
                (
                    "data/demo/item_modifier/no_cost.json",
                    r##"{"type":"enchant_with_levels","levels":30,"options":"#demo:empty"}"##,
                ),
                (
                    "data/minecraft/loot_table/chests/simple_dungeon.json",
                    r##"{"type":"chest","pools":[
              {"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:book","modifier":
                {"type":"minecraft:enchant_randomly","options":"#demo:nested"}}]},
              {"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:book","modifier":
                {"type":"minecraft:enchant_with_levels","levels":30,"options":"#minecraft:on_random_loot"}}]},
              {"rolls":{"type":"conditional","condition":{"type":"environment_attribute_check",
                 "attribute":"gameplay/fast_lava","value":false},"on_true":1},
               "entries":[{"type":"item","name":"book","modifier":"demo:pick"}]}
             ]}"##,
                ),
            ],
        );
    };
    let check_modifiers = |r: &Registries, e| {
        let mut rng = LootRandom::new(4);
        let mut ctx = Ctx::new(&NoEnv, &mut rng);
        ctx.registries = Some(r);
        let book = Stack::new(Item::BOOK, 1);
        let mut apply = |key: &str| r.item_modifiers[key].apply(Some(book), &mut ctx).unwrap();
        let mut expected = Stack::new(Item::ENCHANTED_BOOK, 1);
        expected.enchants.set(e, 1);
        assert_eq!(apply("demo:pick"), expected);
        assert_eq!(apply("demo:cost"), expected);
        assert_eq!(apply("demo:no_pick"), book);
        assert_eq!(apply("demo:no_cost"), Stack::new(Item::ENCHANTED_BOOK, 1));
    };
    let check_installed = |world: &mut World, e| {
        let a = datapack::active::active().unwrap();
        check_modifiers(&a.game_loot.registries, e);
        let chest = world.structure_loot("simple_dungeon", Some(57), IVec3::ZERO);
        let books = chest.slots.into_iter().flatten().collect::<Vec<_>>();
        assert_eq!(books.len(), 3);
        assert!(books.iter().all(|s| s.item == Item::ENCHANTED_BOOK && s.enchants.level(e) == 1));
        // The optimized built-in fishing function uses the same tag.
        let (_, enchantments) = enchant_with_levels(&mut LootRandom::new(67), Item::BOOK, 30);
        assert_eq!(enchantments.level(e), 1);
    };
    write("mending");
    game.ok("reload");
    let old = datapack::game_loot::registries().unwrap();
    check_installed(&mut game.world, Mending);
    write("minecraft:silk_touch");
    let reply = game.run(PermissionLevel::Owners, "reload");
    assert!(reply.errors.is_empty(), "{reply:?}");
    check_installed(&mut game.world, Mending);
    game.packs.as_mut().unwrap().commit_reload().unwrap();
    check_installed(&mut game.world, SilkTouch);
    check_modifiers(&old, Mending);

    for (path, bad) in [
        (tag, r#"{"replace":true,"values":["demo:missing"]}"#),
        (tag, r##"{"replace":true,"values":["#demo:nested"]}"##),
        (modifier, r##"{"type":"enchant_randomly","options":"#demo:missing"}"##),
        (modifier, r#"{"type":"enchant_with_levels","levels":5,"options":["demo:missing"]}"#),
        (
            "data/demo/predicate/invalid.json",
            r#"{"type":"environment_attribute_check","attribute":"gameplay/fast_lava","value":"yes"}"#,
        ),
    ] {
        pack(&dir, "two", &[(path, bad)]);
        assert_eq!(game.err("reload"), RELOAD_FAILED, "{bad}");
        assert_eq!(game.selected(), ["vanilla", "file/one"]);
        check_installed(&mut game.world, SilkTouch);
    }
    std::fs::remove_dir_all(dir.join("datapacks/two")).unwrap();
    let saved = DataPackConfig::deserialize(&game.packs.as_ref().unwrap().config().serialize());
    datapack::active::reset();
    PackManager::open(Some(&dir), &saved).install();
    check_installed(&mut game.world, SilkTouch);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn loot_enchantment_tag_only_packs_change_nested_choices_and_exclusions() {
    use serde_json::json;
    use voxelcraft::enchant::{
        Enchantment::{Mending, SilkTouch},
        enchant_with_levels,
    };
    use voxelcraft::loot_data::{Ctx, Function, NoEnv, Random, Registries};

    // Keep the first weighted choice and always try for a second one.
    struct First;
    impl Random for First {
        fn bounded(&mut self, n: u32) -> u32 {
            assert!(n > 0);
            0
        }
        fn boolean(&mut self) -> bool {
            false
        }
        fn float(&mut self) -> f32 {
            0.5
        }
    }
    let _held = lock();
    let dir = world_dir("datapacks", "enchantment-tag-only");
    pack(
        &dir,
        "choices",
        &[
            (
                "data/minecraft/tags/enchantment/non_treasure.json",
                r#"{"replace":true,"values":["mending","silk_touch"]}"#,
            ),
            ("data/minecraft/tags/enchantment/on_random_loot.json", r##"{"replace":true,"values":["#non_treasure"]}"##),
        ],
    );
    common::install(&dir);
    let first = datapack::game_loot::registries().unwrap();
    let roll = |r: &Registries| {
        let f = Function::parse(&json!({"type":"enchant_with_levels","levels":30,"options":"#in_enchanting_table"}))
            .unwrap();
        let mut rng = First;
        let mut ctx = Ctx::new(&NoEnv, &mut rng);
        ctx.registries = Some(r);
        f.apply(Some(Stack::new(Item::BOOK, 1)), &mut ctx).unwrap().enchants
    };
    let both = roll(&first);
    assert_eq!((both.level(Mending), both.level(SilkTouch)), (1, 1));
    assert_eq!(enchant_with_levels(&mut First, Item::BOOK, 30).1, both);
    // Mending declares no exclusion. Silk Touch's list alone prevents
    // the second choice, even when it was Mending that was picked first.
    pack(
        &dir,
        "exclusions",
        &[("data/minecraft/tags/enchantment/exclusive_set/mining.json", r#"{"replace":true,"values":["mending"]}"#)],
    );
    common::install(&dir);
    let second = datapack::game_loot::registries().unwrap();
    let only = roll(&second);
    assert_eq!((only.level(Mending), only.level(SilkTouch)), (1, 0));
    assert_eq!(enchant_with_levels(&mut First, Item::BOOK, 30).1, only);
    assert_eq!(roll(&first), both);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn loot_enchantment_options_distinguish_registry_defaults_and_repeated_holders() {
    use voxelcraft::enchant::{Enchantment::*, Enchants};
    use voxelcraft::loot_data::{Ctx, NoEnv};

    let _held = lock();
    let dir = world_dir("datapacks", "enchantment-options");
    pack(
        &dir,
        "choices",
        &[
            ("data/minecraft/tags/enchantment/on_random_loot.json", r#"{"replace":true,"values":["silk_touch"]}"#),
            ("data/demo/item_modifier/all.json", r#"{"type":"enchant_with_levels","levels":30}"#),
            (
                "data/demo/item_modifier/weighted.json",
                r#"{"type":"enchant_with_levels","levels":30,"options":["minecraft:mending","mending","silk_touch"]}"#,
            ),
            (
                "data/demo/item_modifier/uniform.json",
                r#"{"type":"enchant_randomly","options":["minecraft:mending","mending","silk_touch"]}"#,
            ),
        ],
    );
    let (_, registries, _) = PackManager::open_world(&dir, &DataPackConfig::default(), &[]).unwrap();
    let check = |id: &str, seed, enchants, next| {
        let mut rng = LootRandom::new(seed);
        let mut ctx = Ctx::new(&NoEnv, &mut rng);
        ctx.registries = Some(&registries);
        let result = registries.item_modifiers[id].apply(Some(Stack::new(Item::BOOK, 1)), &mut ctx).unwrap();
        assert_eq!(result, Stack { enchants, ..Stack::new(Item::ENCHANTED_BOOK, 1) }, "{id} seed {seed}");
        assert_eq!(rng.below(100_000), next, "{id} seed {seed}");
    };
    // Java 26.4.1 EnchantmentHelper.enchantItem with RandomSource.create(seed).
    // Omission visits all 43 registry entries, including these treasure choices.
    let none = Enchants::NONE;
    check("demo:all", 27, none.with(WindBurst, 2), 37_710);
    check("demo:all", 1, none.with(Flame, 1).with(Protection, 3).with(SwiftSneak, 1), 36_569);
    // HolderSet.Direct keeps both Mending entries. The first two draws
    // below land at positions 2 and 4 in the 2 + 2 + 1 weight range.
    check("demo:weighted", 18, none.with(Mending, 1), 20_928);
    check("demo:weighted", 19, none.with(SilkTouch, 1), 70_870);
    // Further picks remove both copies of an already selected enchantment.
    check("demo:weighted", 0, none.with(Mending, 1).with(SilkTouch, 1), 18_719);
    check("demo:uniform", 2, none.with(Mending, 1), 21_372);
    std::fs::remove_dir_all(dir).unwrap();
}

fn built_in_loot_books() -> [Stack; 2] {
    use voxelcraft::entity::{CatchContext, roll_catch};

    let fishing = roll_catch(&mut LootRandom::new(401), 3, CatchContext { open_water: true, jungle: false });
    let library = roll_items("stronghold_library", &mut LootRandom::new(0), Some);
    [fishing.unwrap(), library[0]]
}

#[test]
fn pack_enchantments_bind_loot_tags_without_entering_the_draw() {
    use voxelcraft::enchant::{Enchantment::Mending, Enchants};

    let _held = lock();
    let dir = world_dir("datapacks", "pack-enchantment-holders");
    let mut manager = common::install(&dir);
    let selected = ["vanilla", "file/choices"];
    let definition = "data/demo/enchantment/zap.json";
    let zap = r#"{
        "description":"Zap", "supported_items":"minecraft:stick", "weight":1, "max_level":1,
        "min_cost":{"base":1,"per_level_above_first":0}, "max_cost":{"base":50,"per_level_above_first":0},
        "anvil_cost":1, "slots":["mainhand"], "effects":{}
    }"#;
    let random = "data/minecraft/tags/enchantment/on_random_loot.json";
    let smelts = "data/minecraft/tags/enchantment/smelts_loot.json";
    let add = r#"{"values":["demo:zap"]}"#;
    // An existing world can open even with a pack that only adds to
    // vanilla tags, without supplying any replacement loot tables.
    pack(&dir, "choices", &[(definition, zap), (random, add), (smelts, add)]);
    manager.reload_with(&selected).unwrap();
    let (mut manager, _, _) = PackManager::open_world(&dir, manager.config(), &[]).unwrap();
    manager.install();
    let active = datapack::active::active().unwrap();
    for tag in ["on_random_loot", "smelts_loot"] {
        assert_eq!(active.tag("enchantment", tag).unwrap().last().unwrap(), "demo:zap");
    }
    // The custom id remains in the nested tag, but neither built-in
    // enchanting function can choose it, even when enchanting a book.
    let nested = "data/minecraft/tags/enchantment/non_treasure.json";
    let choices = r#"{"replace":true,"values":["demo:zap","minecraft:mending"]}"#;
    let parent = r##"{"replace":true,"values":["#non_treasure"]}"##;
    pack(&dir, "choices", &[(definition, zap), (random, parent), (nested, choices)]);
    manager.reload_with(&selected).unwrap();
    PackManager::open_world(&dir, manager.config(), &[]).unwrap();
    let expected = Stack { enchants: Enchants::NONE.with(Mending, 1), ..Stack::new(Item::ENCHANTED_BOOK, 1) };
    assert_eq!(built_in_loot_books(), [expected; 2]);
    pack(&dir, "choices", &[(random, parent), (nested, choices)]);
    assert_eq!(manager.reload_with(&selected).unwrap_err(), RELOAD_FAILED);
    assert!(PackManager::open_world(&dir, manager.config(), &[]).is_err());
    assert_eq!(built_in_loot_books(), [expected; 2]);

    // The same binding rules apply when an item modifier names a
    // definition directly and the pack supplies no tags.
    let modifier =
        ("data/demo/item_modifier/pick.json", r#"{"type":"enchant_randomly","options":["demo:zap","mending"]}"#);
    pack(&dir, "choices", &[(definition, zap), modifier]);
    manager.reload_with(&selected).unwrap();
    let (_, registries, _) = PackManager::open_world(&dir, manager.config(), &[]).unwrap();
    let mut rng = LootRandom::new(2);
    let mut ctx = voxelcraft::loot_data::Ctx::new(&voxelcraft::loot_data::NoEnv, &mut rng);
    ctx.registries = Some(&registries);
    let result = registries.item_modifiers["demo:pick"].apply(Some(Stack::new(Item::BOOK, 1)), &mut ctx);
    assert_eq!(result, Some(expected));
    pack(&dir, "choices", &[modifier]);
    assert_eq!(manager.reload_with(&selected).unwrap_err(), RELOAD_FAILED);
    assert!(PackManager::open_world(&dir, manager.config(), &[]).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn built_in_loot_rejects_unresolved_enchantment_tags_without_pack_tables() {
    use voxelcraft::enchant::{Enchantment::Mending, Enchants};

    let _held = lock();
    let dir = world_dir("datapacks", "builtin-enchantment-tags");
    let random = "data/minecraft/tags/enchantment/on_random_loot.json";
    let mut manager = common::install(&dir);
    let selected = ["vanilla", "file/choices"];
    pack(&dir, "choices", &[(random, r#"{"replace":true,"values":["mending"]}"#)]);
    manager.reload_with(&selected).unwrap();
    let expected = Stack { enchants: Enchants::NONE.with(Mending, 1), ..Stack::new(Item::ENCHANTED_BOOK, 1) };
    assert_eq!(built_in_loot_books(), [expected; 2]);
    // A required entry can break the named tag directly or through a
    // built-in parent. Neither the pack nor its replacement names a table.
    for (path, contents) in [
        (random, r#"{"replace":true,"values":["demo:missing"]}"#),
        (random, r##"{"values":["#demo:missing"]}"##),
        ("data/minecraft/tags/enchantment/non_treasure.json", r#"{"values":["demo:missing"]}"#),
        ("data/minecraft/tags/enchantment/smelts_loot.json", r##"{"values":["#demo:missing"]}"##),
    ] {
        pack(&dir, "choices", &[(path, contents)]);
        assert_eq!(manager.reload_with(&selected).unwrap_err(), RELOAD_FAILED, "{path}");
        assert_eq!(built_in_loot_books(), [expected; 2]);
        assert!(PackManager::open_world(&dir, manager.config(), &[]).is_err(), "{path}");
    }
    // A present, empty tag still binds, including when all entries were optional.
    pack(&dir, "choices", &[(random, r#"{"replace":true,"values":[{"id":"demo:missing","required":false}]}"#)]);
    manager.reload_with(&selected).unwrap();
    PackManager::open_world(&dir, manager.config(), &[]).unwrap();
    assert_eq!(built_in_loot_books(), [Stack::new(Item::ENCHANTED_BOOK, 1); 2]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn enchantment_tag_bindings_after_replacing_builtin_loot_tables() {
    let _held = lock();
    let dir = world_dir("datapacks", "shadowed-enchantment-tags");
    let mut manager = common::install(&dir);
    let broken =
        ("data/minecraft/tags/enchantment/on_random_loot.json", r##"{"replace":true,"values":["#demo:missing"]}"##);
    let fishing = ("data/minecraft/loot_table/gameplay/fishing/treasure.json", "{}");
    let failure = |folder: &str| {
        let errors = PackManager::open_world(&dir, &DataPackConfig::default(), &[]).map(|_| ()).unwrap_err();
        assert!(errors.iter().any(|e| e.contains(folder) && e.contains("#minecraft:on_random_loot")), "{errors:?}");
    };
    pack(&dir, "choices", &[broken, fishing]);
    failure("minecraft:chests/");

    // In Java 26.4.1 only chest tables and fishing treasure use this tag.
    let corpus: serde_json::Value = serde_json::from_str(include_str!("fixtures/java/26.3/m3_corpus.json")).unwrap();
    let chests: Vec<_> = corpus["chest_loot_tables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| format!("data/minecraft/loot_table/chests/{}.json", id.as_str().unwrap()))
        .collect();
    let mut files = vec![broken];
    files.extend(chests.iter().map(|path| (path.as_str(), "{}")));
    pack(&dir, "choices", &files);
    failure("minecraft:gameplay/fishing/treasure");
    files.push(fishing);
    pack(&dir, "choices", &files);
    manager.reload_with(&["vanilla", "file/choices"]).unwrap();
    PackManager::open_world(&dir, manager.config(), &[]).unwrap();

    // Java can reload this too, but at world start the required element
    // leaves an unbound enchantment holder even without a surviving table.
    files[0].1 = r#"{"replace":true,"values":["demo:missing"]}"#;
    pack(&dir, "choices", &files);
    manager.reload_with(&["vanilla", "file/choices"]).unwrap();
    let errors = PackManager::open_world(&dir, manager.config(), &[]).map(|_| ()).unwrap_err();
    assert!(errors.iter().any(|e| e.contains("demo:missing") && e.contains("#minecraft:on_random_loot")), "{errors:?}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reload_checks_nested_providers_and_slot_sources_before_replacing_working_data() {
    let _held = lock();
    let world = world_dir("datapacks", "provider-validation");
    let mut game = Game::new(Some(common::install(&world)));
    let by_target = r#"{"type":"score","target":"target_entity","score":"points"}"#;
    let needs_block = r#"{"type":"slot_range","source":"block_entity","slots":"container.0"}"#;
    pack(
        &world,
        "p",
        &[("data/demo/context_int_provider/n.json", by_target), ("data/demo/slot_source/tool.json", needs_block)],
    );
    assert_eq!(game.ok("reload"), "Reloading!");
    let generation = datapack::generation();
    const T: &str = "data/demo/loot_table/t.json";
    const ATTRIBUTES: &str = r#"{"type":"set_attributes","modifiers":[
        {"id":"demo:first","attribute":"max_health","operation":"add_value","amount":2,"slot":"mainhand"},
        {"id":"demo:second","attribute":"attack_damage","operation":"add_value","amount":"demo:bonus","slot":"offhand"}
    ]}"#;
    let bad: &[&[(&str, &str)]] = &[
        &[("data/demo/item_modifier/gear.json", ATTRIBUTES)],
        &[(T, r#"{"type":"chest","pools":[{"rolls":"demo:n","entries":[]}]}"#)],
        &[(T, r#"{"type":"chest","pools":[{"rolls":1,"entries":[{"type":"slots","slot_source":"demo:tool"}]}]}"#)],
        &[(
            T,
            r#"{"pools":[{"rolls":1,"bonus_rolls":{"type":"storage","storage":"demo:s","path":"n","fallback":"demo:missing"},"entries":[]}]}"#,
        )],
        &[(
            T,
            r#"{"type":"chest","pools":[{"rolls":1,"condition":{"type":"match_tool"},"modifier":{"type":"set_count","count":"demo:missing"},"entries":[]}]}"#,
        )],
        &[(T, r#"{"pools":[{"rolls":1,"entries":[{"type":"loot_table","value":"demo:missing"}]}]}"#)],
        &[
            ("data/demo/context_int_provider/cycle.json", r#"{"type":"from_float","input":"demo:other"}"#),
            ("data/demo/context_float_provider/other.json", r#"{"type":"from_int","input":"demo:cycle"}"#),
        ],
        &[
            ("data/demo/context_float_provider/cycle.json", r##"{"type":"max","inputs":"#demo:loop"}"##),
            ("data/demo/tags/context_float_provider/loop.json", r#"{"values":["demo:cycle"]}"#),
        ],
        &[
            ("data/demo/slot_source/cycle.json", r##"{"type":"group","terms":"#demo:loop"}"##),
            ("data/demo/tags/slot_source/loop.json", r#"{"values":["demo:cycle"]}"#),
        ],
        &[("data/demo/item_modifier/bad.json", r#"{"type":"limit_count","limit":{"max":"demo:missing"}}"#)],
        &[("data/demo/predicate/check.json", r#"{"type":"int_value_check","value":2,"range":{"min":"demo:missing"}}"#)],
    ];
    for &files in bad {
        pack(&world, "broken", files);
        assert_eq!(game.err("reload"), RELOAD_FAILED, "{files:?}");
        assert_eq!(datapack::generation(), generation);
        assert_eq!(game.selected(), ["vanilla", "file/p"]);
    }
    // A matching block context supplies BLOCK_ENTITY. A condition that
    // can never pass in a chest context guards an otherwise invalid score.
    pack(
        &world,
        "broken",
        &[
            (T, r#"{"type":"block","pools":[{"rolls":1,"entries":[{"type":"slots","slot_source":"demo:tool"}]}]}"#),
            ("data/demo/item_modifier/gear.json", ATTRIBUTES),
            ("data/demo/context_float_provider/bonus.json", r#"{"type":"constant","value":1.5}"#),
            (
                "data/demo/loot_table/guard.json",
                r#"{"type":"chest","pools":[{"rolls":"demo:n","condition":{"type":"match_tool"},"entries":[]}]}"#,
            ),
        ],
    );
    assert_eq!(game.ok("reload"), "Reloading!");
    assert_ne!(datapack::generation(), generation);
    let _ = std::fs::remove_dir_all(world);
}

#[test]
fn table_tags_expand_as_weighted_choices_and_slot_groups_copy_without_draining() {
    use voxelcraft::loot_data::{Ctx, NoEnv};
    let _held = lock();
    let world = world_dir("datapacks", "sets");
    let mut game = Game::new(Some(common::install(&world)));
    pack(
        &world,
        "p",
        &[
            ("data/demo/loot_table/a.json", r#"{"pools":[{"rolls":1,"entries":[{"type":"item","name":"diamond"}]}]}"#),
            ("data/demo/loot_table/b.json", r#"{"pools":[{"rolls":1,"entries":[{"type":"item","name":"apple"}]}]}"#),
            ("data/demo/tags/loot_table/either.json", r#"{"values":["demo:a","demo:b"]}"#),
            (
                "data/demo/loot_table/both.json",
                r##"{"pools":[{"rolls":1,"entries":[{"type":"loot_table","value":"#demo:either"}]}]}"##,
            ),
            (
                "data/demo/loot_table/one.json",
                r##"{"pools":[{"rolls":1,"entries":[{"type":"loot_table","value":"#demo:either","expand":true}]}]}"##,
            ),
            ("data/demo/slot_source/first.json", r#"{"type":"slot_range","slots":"container.0"}"#),
            ("data/demo/slot_source/second.json", r#"{"type":"slot_range","slots":"container.1"}"#),
            ("data/demo/tags/slot_source/two.json", r#"{"values":["demo:first","demo:second"]}"#),
            ("data/demo/slot_source/group.json", r##"{"type":"group","terms":"#demo:two"}"##),
            ("data/demo/item_modifier/set.json", r#"{"type":"set_count","count":3}"#),
            ("data/demo/item_modifier/add.json", r#"{"type":"set_count","add":true,"count":2}"#),
            ("data/demo/tags/item_modifier/ordered.json", r#"{"values":["demo:set","demo:add"]}"#),
            (
                "data/demo/loot_table/copies.json",
                r##"{"pools":[{"rolls":1,"entries":[{"type":"slots","slot_source":"demo:group","modifier":{"type":"sequence","functions":"#demo:ordered"}}]}]}"##,
            ),
            (
                "data/demo/loot_table/limit.json",
                r#"{"pools":[{"rolls":1,"entries":[{"type":"slots","slot_source":{"type":"limit_slots","limit":1,"slot_source":"demo:group"}}]}]}"#,
            ),
        ],
    );
    let reply = game.run(PermissionLevel::Owners, "reload");
    assert!(reply.errors.is_empty(), "{reply:?}");
    let r = game.packs.as_mut().unwrap().commit_reload().unwrap().loot;
    let mut rng = LootRandom::new(4);
    let slots = [None, Some(Stack::new(item("apple"), 2))];
    let mut ctx = Ctx::new(&NoEnv, &mut rng);
    ctx.registries = Some(&r);
    ctx.container = Some(&slots);
    let both = r.loot_tables["demo:both"].roll(&mut ctx);
    assert_eq!(both, [Stack::new(item("diamond"), 1), Stack::new(item("apple"), 1)]);
    let mut seen = [false; 2];
    for _ in 0..32 {
        let one = r.loot_tables["demo:one"].roll(&mut ctx);
        assert_eq!(one.len(), 1);
        seen[both.iter().position(|s| s == &one[0]).unwrap()] = true;
    }
    assert_eq!(seen, [true; 2]);
    assert_eq!(r.loot_tables["demo:copies"].roll(&mut ctx), [Stack::new(item("apple"), 5)]);
    assert!(r.loot_tables["demo:limit"].roll(&mut ctx).is_empty());
    assert_eq!(slots[1], Some(Stack::new(item("apple"), 2)));
    let _ = std::fs::remove_dir_all(world);
}

#[test]
fn an_unsupported_trim_recipe_does_not_block_unrelated_valid_data() {
    let _held = lock();
    let world = world_dir("datapacks", "trim-reload");
    let mut g = Game::new(Some(common::install(&world)));
    let pattern = r#"{"asset_id":"demo:stars","description":"Stars"}"#;
    let trim = r#"{"type":"smithing_trim","template":"dirt","base":"iron_chestplate","addition":"emerald","pattern":"demo:stars"}"#;
    pack(
        &world,
        "custom",
        &[
            ("data/demo/trim_pattern/stars.json", pattern),
            ("data/demo/recipe/stars.json", trim),
            ("data/demo/recipe/gem.json", DIAMOND),
        ],
    );
    g.ok("reload");
    assert!(RecipeId::from_name("demo:stars").is_none());
    assert!(RecipeId::from_name("demo:gem").is_some());
    assert!(PackManager::open_world(&world, g.packs.as_ref().unwrap().config(), &[]).is_ok());
    let file = world.join("datapacks/custom/data/demo/trim_pattern/stars.json");
    std::fs::write(&file, "{}").unwrap();
    assert_eq!(g.err("reload"), RELOAD_FAILED);
    std::fs::remove_file(file).unwrap();
    assert_eq!(g.err("reload"), RELOAD_FAILED);
    assert!(RecipeId::from_name("demo:gem").is_some());
    let _ = std::fs::remove_dir_all(world);
}

#[test]
fn corrupted_zip_entries_keep_the_previous_selection_even_if_the_json_is_valid() {
    let _held = lock();
    let world = world_dir("datapacks", "archive-reload");
    let zip = world.join("datapacks/recipes.zip");
    let mut bytes = datapack::zip_stored(&[
        ("pack.mcmeta", common::MCMETA.as_bytes()),
        ("data/demo/recipe/one.json", DIAMOND.as_bytes()),
    ]);
    std::fs::write(&zip, &bytes).unwrap();
    let mut g = Game::new(Some(common::install(&world)));
    let before = datapack::generation();
    let index = bytes.windows(7).position(|s| s == b"diamond").unwrap();
    bytes[index..index + 7].copy_from_slice(b"emerald");
    std::fs::write(&zip, &bytes).unwrap();
    assert_eq!(g.err("reload"), RELOAD_FAILED);
    assert_eq!(datapack::generation(), before);
    assert_eq!(grid(&[(0, "dirt")]).result(), Some(Stack::new(Item::DIAMOND, 1)));
    std::fs::remove_file(zip).unwrap();
    g.ok("reload");
    assert_eq!(g.selected(), ["vanilla"]);
    let _ = std::fs::remove_dir_all(world);
}

#[cfg(unix)]
#[test]
fn a_link_inside_a_pack_refuses_the_whole_pack_without_following_it() {
    let _held = lock();
    let world = world_dir("datapacks", "linked-reload");
    pack(&world, "valid", &[("data/demo/recipe/gem.json", DIAMOND)]);
    let mut game = Game::new(Some(common::install(&world)));
    let before = datapack::generation();
    let link = world.join("datapacks/valid/data/loop");
    std::os::unix::fs::symlink(&world, &link).unwrap();
    assert_eq!(game.err("reload"), RELOAD_FAILED);
    assert_eq!(datapack::generation(), before);
    assert_eq!(grid(&[(0, "dirt")]).result(), Some(Stack::new(Item::DIAMOND, 1)));
    assert!(PackManager::open_world(&world, game.packs.as_ref().unwrap().config(), &[]).is_err());
    std::fs::remove_file(link).unwrap();
    game.ok("reload");
    assert_eq!(datapack::generation(), before + 1);
    let _ = std::fs::remove_dir_all(world);
}

#[test]
fn reusing_a_provider_is_valid_until_the_expanded_tree_would_exceed_the_bound() {
    let _held = lock();
    let world = world_dir("datapacks", "expansion");
    pack(&world, "math", &[("data/demo/context_int_provider/0.json", "1")]);
    let dir = world.join("datapacks/math/data/demo/context_int_provider");
    let add = |i: u32| {
        let prev = i - 1;
        let body = format!(r#"{{"type":"add","inputs":["demo:{prev}","demo:{prev}"]}}"#);
        std::fs::write(dir.join(format!("{i}.json")), body).unwrap();
    };
    for i in 1..=4 {
        add(i);
    }
    let mut game = Game::new(Some(common::install(&world)));
    let before = datapack::generation();
    assert_eq!(game.ok("compute default integer demo:4"), "demo:4 returned value 16");
    for i in 5..=24 {
        add(i);
    }
    assert_eq!(game.err("reload"), RELOAD_FAILED);
    assert_eq!(datapack::generation(), before);
    assert_eq!(game.ok("compute default integer demo:4"), "demo:4 returned value 16");
    for i in 5..=24 {
        std::fs::remove_file(dir.join(format!("{i}.json"))).unwrap();
    }
    game.ok("reload");
    assert_eq!(datapack::generation(), before + 1);
    let _ = std::fs::remove_dir_all(world);
}

#[test]
fn malformed_reloadable_registries_fail_without_any_install() {
    let _held = lock();
    let world = world_dir("datapacks", "registries");
    let mut manager = common::install(&world);
    let before = datapack::generation();
    for (folder, content) in [
        ("loot_table", "[]"),
        ("loot_table", r#"{"pools":[{"rolls":1,"entries":[{"type":"nonsense"}]}]}"#),
        ("predicate", r#"{"type":"no_such_condition"}"#),
        ("item_modifier", r#"{"type":"unknown"}"#),
        ("slot_source", r#"{"type":"slot_range","slots":"garbage"}"#),
        ("slot_source", r#"{"type":"slot_range","source":false,"slots":"hotbar.0"}"#),
        ("slot_source", r#"{"type":"contents","slot_source":{"type":"empty"}}"#),
        ("slot_source", r#"{"type":"contents","component":"lore","slot_source":{"type":"empty"}}"#),
        ("slot_source", r#"{"type":"limit_slots","limit":4294967297,"slot_source":{"type":"empty"}}"#),
        ("context_int_provider", r#"{"type":"unknown"}"#),
        ("context_int_provider", r#"{"type":"weighted_list","distribution":[]}"#),
        ("context_float_provider", r#"{"type":"weighted_list","distribution":[{"weight":0,"data":1}]}"#),
        (
            "context_int_provider",
            r#"{"type":"weighted_list","distribution":[{"weight":2147483647,"data":1},{"weight":1,"data":2}]}"#,
        ),
        ("context_float_provider", "{"),
        ("recipe", r#"{"type":"crafting_shapeless","ingredients":[],"result":"gold_ingot"}"#),
        ("recipe", r#"{"type":"crafting_special_unknown"}"#),
        ("advancement", r#"{"criteria":{}}"#),
        ("advancement", r#"{"criteria":{"x":{"trigger":"unknown"}}}"#),
        ("advancement", r#"{"criteria":{"a":{"trigger":"tick"}},"requirements":[["b"]]}"#),
        ("dialog", r#"{"type":"unknown"}"#),
        ("dispense_behavior", "{}"),
        ("block_sound_set", r#"{"volume":20}"#),
    ] {
        pack(&world, "test", &[(&format!("data/demo/{folder}/x.json"), content)]);
        assert_eq!(manager.reload_with(&["vanilla", "file/test"]).unwrap_err(), RELOAD_FAILED, "{folder}");
        assert_eq!(datapack::generation(), before);
        assert_eq!(manager.config(), &DataPackConfig::default());
        assert!(!manager.reload_pending());
    }
    pack(
        &world,
        "test",
        &[(
            "data/demo/context_int_provider/x.json",
            r#"{"type":"weighted_list","distribution":[{"weight":2147483647,"data":1},{"weight":0,"data":2}]}"#,
        )],
    );
    manager.reload_with(&["vanilla", "file/test"]).unwrap();
    let _ = std::fs::remove_dir_all(world);
}

#[test]
fn datapack_and_reload_commands() {
    let _held = lock();
    let world = world_dir("datapacks", "commands");
    let recipe = |out: &str| {
        format!(
            r#"{{"type":"crafting_shapeless","ingredients":["minecraft:dirt"],"result":{{"id":"minecraft:{out}"}}}}"#
        )
    };
    let (a, b) = (recipe("diamond"), recipe("emerald"));
    pack(&world, "a", &[("data/demo/recipe/x.json", a.as_str())]);
    pack(&world, "b", &[("data/demo/recipe/x.json", b.as_str())]);
    let manager = PackManager::open(Some(&world), &DataPackConfig::default());
    manager.install();
    let mut g = Game::new(Some(manager));
    let dirt = grid(&[(4, "dirt")]);
    // `file/b` is on top: its recipe wins.
    assert_eq!(dirt.result(), Some(Stack::new(Item::EMERALD, 1)));
    assert_eq!(
        g.ok("datapack list"),
        "There are 3 data pack(s) enabled: [vanilla (built-in)], [file/a (world)], [file/b (world)]\nThere are no \
         more data packs available"
    );
    assert_eq!(g.ok("datapack disable \"file/b\""), "Disabling data pack [file/b (world)]");
    assert_eq!(dirt.result(), Some(Stack::new(Item::DIAMOND, 1)));
    assert_eq!(g.ok("datapack list available"), "There are 1 data pack(s) available: [file/b (world)]");
    assert_eq!(
        g.ok("datapack list enabled"),
        "There are 2 data pack(s) enabled: [vanilla (built-in)], [file/a (world)]"
    );
    assert_eq!(g.err("datapack disable \"file/b\""), "Pack 'file/b' is not enabled!");
    assert_eq!(g.err("datapack enable \"file/a\""), "Pack 'file/a' is already enabled!");
    assert_eq!(g.err("datapack enable \"file/zzz\""), "Unknown data pack 'file/zzz'");
    // Unquoted, `file/b` stops at the slash, as Brigadier's string does.
    assert!(!g.reply("datapack enable file/b").errors.is_empty());
    assert_eq!(g.ok("datapack enable \"file/b\" before \"file/a\""), "Enabling data pack [file/b (world)]");
    assert_eq!(g.selected(), ["vanilla", "file/b", "file/a"]);
    assert_eq!(dirt.result(), Some(Stack::new(Item::DIAMOND, 1)));
    g.ok("datapack disable \"file/a\"");
    g.ok("datapack enable \"file/a\" first");
    assert_eq!(g.selected(), ["vanilla", "file/a", "file/b"], "vanilla stays fixed at the bottom");
    g.ok("datapack disable \"file/a\"");
    g.ok("datapack enable \"file/a\" after \"vanilla\"");
    assert_eq!(g.selected(), ["vanilla", "file/a", "file/b"]);
    g.ok("datapack disable \"file/b\"");
    g.ok("datapack enable \"file/b\" last");
    assert_eq!(g.selected(), ["vanilla", "file/a", "file/b"]);
    assert_eq!(g.err("datapack enable \"file/x\" after \"file/b\""), "Unknown data pack 'file/x'");
    // The saved lists follow.
    let config = g.packs.as_ref().unwrap().config().clone();
    assert_eq!(config.enabled, ["vanilla", "file/a", "file/b"]);
    // `/reload` reads the folder again: an edited file and a new pack.
    g.ok("datapack disable \"file/b\"");
    std::fs::write(world.join("datapacks/a/data/demo/recipe/x.json"), recipe("stick")).unwrap();
    pack(&world, "c", &[]);
    assert_eq!(g.ok("reload"), "Reloading!");
    assert_eq!(dirt.result(), Some(Stack::new(Item::STICK, 1)));
    // `file/b` was disabled, so only the new pack joins.
    assert_eq!(g.selected(), ["vanilla", "file/a", "file/c"]);
    assert_eq!(g.packs.as_ref().unwrap().config().disabled, ["file/b"]);
    // `/datapack create`: level 4 only.
    assert_eq!(g.ok("datapack create made \"Made here\""), "Created new empty pack with name 'made'");
    assert_eq!(g.err("datapack create made \"Again\""), "Pack with name 'made' already exists");
    assert_eq!(g.err("datapack create \"Bad Name\" \"x\""), "Invalid characters in new pack name 'Bad Name'");
    assert!(world.join("datapacks/made/pack.mcmeta").is_file());
    let refused = g.reply_at(PermissionLevel::Gamemasters, "datapack create other \"x\"");
    assert!(refused.feedback.is_empty() && !refused.errors.is_empty());
    assert!(!world.join("datapacks/other").exists());
    assert!(g.ok("datapack list available").contains("[file/made (world)]"));
    // The permission levels Java gives them.
    assert_eq!(PermissionLevel::required("datapack list"), PermissionLevel::Gamemasters);
    assert_eq!(PermissionLevel::required("reload"), PermissionLevel::Gamemasters);
    assert_eq!(PermissionLevel::required("datapack create x y"), PermissionLevel::Owners);
    // Saved and opened again: the same packs in the same order.
    let saved = DataPackConfig::deserialize(&g.packs.as_ref().unwrap().config().serialize());
    let reopened = PackManager::open(Some(&world), &saved);
    assert_eq!(reopened.repository.selected_ids(), ["vanilla", "file/a", "file/c", "file/made"]);
    let _ = std::fs::remove_dir_all(&world);
}

/// v1.6 integration: a pack's functions and function tags reach the
/// function library the world runs, through `DataPacks::files`.
#[test]
fn pack_functions_and_load_tags_build_the_function_library() {
    use voxelcraft::commands::function::FunctionLibrary;
    let _held = lock();
    let world = world_dir("datapacks", "functions");
    pack(
        &world,
        "fns",
        &[
            ("data/demo/function/hello.mcfunction", "# greets\nsay hello\n"),
            ("data/demo/function/nested/two.mcfunction", "function demo:hello\nfunction demo:hello\n"),
            ("data/minecraft/tags/function/load.json", r#"{"values":["demo:hello"]}"#),
            ("data/demo/function/broken.mcfunction", "/say slash\n"),
        ],
    );
    let manager = PackManager::open(Some(&world), &DataPackConfig::default());
    let library = FunctionLibrary::from_packs(manager.packs());
    assert!(library.function("demo:hello").is_some());
    assert!(library.function("demo:nested/two").is_some());
    assert_eq!(library.tag("minecraft:load").len(), 1);
    assert!(library.function("demo:broken").is_none(), "a function that fails to load is left out");
    assert!(!library.errors.is_empty());
    // Without the pack, the built-in data has no functions.
    let plain = PackManager::open(None, &DataPackConfig::default());
    let empty = FunctionLibrary::from_packs(plain.packs());
    assert!(empty.function("demo:hello").is_none());
    assert!(empty.tag("minecraft:load").is_empty());
    let _ = std::fs::remove_dir_all(&world);
}

/// v1.6 integration: a pack's predicates, item modifiers and loot tables
/// reach the registries `predicate=`, `/item modify` and `/loot` read.
#[test]
fn pack_predicates_modifiers_and_tables_build_the_loot_registries() {
    use voxelcraft::loot_data::Registries;
    let _held = lock();
    let world = world_dir("datapacks", "loot-registries");
    pack(
        &world,
        "loot",
        &[
            ("data/demo/predicate/raining.json", r#"{"type":"minecraft:weather_check","raining":true}"#),
            ("data/demo/item_modifier/five.json", r#"{"type":"minecraft:set_count","count":5}"#),
            (
                "data/demo/loot_table/one_stick.json",
                r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:stick"}]}]}"#,
            ),
            ("data/demo/predicate/broken.json", r#"{"type":"minecraft:no_such_condition"}"#),
        ],
    );
    let manager = PackManager::open(Some(&world), &DataPackConfig::default());
    let registries = Registries::from_packs(manager.packs());
    assert!(registries.predicates.contains_key("demo:raining"), "{:?}", registries.errors);
    assert!(registries.item_modifiers.contains_key("demo:five"));
    assert!(registries.loot_tables.contains_key("demo:one_stick"));
    assert!(!registries.predicates.contains_key("demo:broken"));
    assert!(!registries.errors.is_empty());
    let plain = Registries::from_packs(PackManager::open(None, &DataPackConfig::default()).packs());
    assert!(plain.predicates.is_empty() && plain.item_modifiers.is_empty() && plain.loot_tables.is_empty());
    let _ = std::fs::remove_dir_all(&world);
}
