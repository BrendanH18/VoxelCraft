//! v1.6 Track 1: data packs in a world (DEF-05, the data half): a pack's
//! recipes, loot tables, tags and advancements over the built-in ones,
//! `/datapack` and `/reload` with Java 26.3's messages, and the saved
//! lists. See `docs/verification/2026-12-06-v1.6-track-1-data-packs.md`.
//!
//! The packs a world installs are the process's data, so every test here
//! holds one lock and puts the built-in data back when done.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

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

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// Holds the lock; puts the built-in data back when dropped.
struct Installed(#[allow(dead_code)] MutexGuard<'static, ()>);

impl Drop for Installed {
    fn drop(&mut self) {
        datapack::active::reset();
    }
}

fn lock() -> Installed {
    Installed(ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner()))
}

const MCMETA: &str = r#"{"pack":{"description":"Test pack","min_format":129,"max_format":129}}"#;

fn world_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vc-datapacks-{name}-{}", std::process::id()));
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
    let world = world_dir("recipes");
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
    assert_eq!(voxelcraft::crafting::stonecutting::menu(item("dirt")), [(Item::STICK, 4)]);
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
fn pack_loot_tables_and_tags() {
    let _held = lock();
    let world = world_dir("loot");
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
    let world = world_dir("advancements");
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

    fn reply_at(&mut self, level: PermissionLevel, line: &str) -> Reply {
        let players = vec![PlayerRef { name: "Ada".into(), selected: 0, session: &mut self.host }];
        let levels =
            vec![LevelRef { dimension: Dimension::Overworld, world: &mut self.world, entities: &mut self.entities }];
        let mut server = Server::new(players, Dimension::Overworld, levels, &self.rules, 7);
        server.packs = self.packs.as_mut();
        let reply = server.run(0, level, line);
        // What the game does once a command is done.
        if let Some(m) = self.packs.as_mut()
            && let Some(ids) = m.take_request()
        {
            m.reload_with(&ids);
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

#[test]
fn datapack_and_reload_commands() {
    let _held = lock();
    let world = world_dir("commands");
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

#[test]
fn reload_hooks_hear_every_install() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    static RECIPES: AtomicUsize = AtomicUsize::new(0);
    fn hook(packs: &datapack::DataPacks) {
        CALLS.fetch_add(1, Ordering::SeqCst);
        RECIPES.store(packs.files("recipe").len(), Ordering::SeqCst);
    }
    let _held = lock();
    let world = world_dir("hooks");
    pack(&world, "p", &[("data/demo/recipe/x.json", "{}"), ("data/demo/function/hello.mcfunction", "say hi")]);
    datapack::on_reload(hook);
    datapack::on_reload(hook);
    let before = CALLS.load(Ordering::SeqCst);
    let manager = PackManager::open(Some(&world), &DataPackConfig::default());
    manager.install();
    assert_eq!(CALLS.load(Ordering::SeqCst), before + 1, "registered once");
    assert_eq!(RECIPES.load(Ordering::SeqCst), 1);
    assert_eq!(manager.packs().files("function"), [("demo:hello".to_string(), b"say hi".to_vec())]);
    let _ = std::fs::remove_dir_all(&world);
}

/// v1.6 integration: a pack's functions and function tags reach the
/// function library the world runs, through `DataPacks::files`.
#[test]
fn pack_functions_and_load_tags_build_the_function_library() {
    use voxelcraft::commands::function::FunctionLibrary;
    let _held = lock();
    let world = world_dir("functions");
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
    let world = world_dir("loot-registries");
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
