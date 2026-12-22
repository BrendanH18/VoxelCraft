//! v1.13 Track 8: a mod's `data/` as a data pack, and its blocks, items and
//! mobs named in recipes, loot tables, tags, predicates, advancements and
//! commands. The mod is `tests/fixtures/mods/gallery`. A process registers
//! its mods once, before it reads a block, so every test starts with
//! [`gallery`]; the packs are the process's data, so each holds one lock.

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use common::{lock, pack, world_dir};
use glam::{DVec3, IVec3};
use voxelcraft::advancement;
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::{self, LevelRef, PlayerRef, Reply, Server};
use voxelcraft::content::advanced_tooltip;
use voxelcraft::crafting::Grid;
use voxelcraft::crafting::book::{self, RecipeId};
use voxelcraft::datapack::{self, DataPackConfig, PackManager, Source};
use voxelcraft::entity::{Entities, PlayerId};
use voxelcraft::inventory::Stack;
use voxelcraft::item::{Item, Tier, ToolKind};
use voxelcraft::mining;
use voxelcraft::mods::{Installed, Mod, content, launch, mobs};
use voxelcraft::player::EYE_HEIGHT;
use voxelcraft::rules::GameRules;
use voxelcraft::session::PlayerSession;
use voxelcraft::session::interact::{UseContext, Used};
use voxelcraft::session::placement::Outcome;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::furnace::FurnaceKind;
use voxelcraft::world::terrain::{Dimension, Generator};

/// The installed gallery, its content registered.
fn gallery() -> &'static [Arc<Mod>] {
    static MODS: OnceLock<Installed> = OnceLock::new();
    MODS.get_or_init(|| {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mods");
        let mut installed = Installed::load(&dir);
        launch::register(&mut installed).expect("nothing read the tables before");
        assert_eq!(installed.mods().len(), 1, "{:?}", installed.refused());
        installed
    })
    .mods()
}

fn item(id: &str) -> Item {
    Item::from_name(id).unwrap_or_else(|| panic!("no item {id}"))
}

fn grid(cells: &[(usize, &str)]) -> Grid {
    let mut g = Grid::new(3);
    for &(i, id) in cells {
        g.cells[i] = Some(Stack::new(item(id), 1));
    }
    g
}

fn open(world: &Path, saved: &DataPackConfig, mods: &[Arc<Mod>]) -> PackManager {
    PackManager::open_world(world, saved, mods).map(|(manager, ..)| manager).unwrap_or_else(|p| panic!("{p:?}"))
}

const FEET: DVec3 = DVec3::new(8.5, 150.0, 8.5);

/// A player in an empty sky with the gallery's data, and the server's
/// commands.
struct Game {
    world: World,
    entities: Entities,
    rules: GameRules,
    host: PlayerSession,
    packs: PackManager,
}

impl Game {
    fn new(packs: PackManager) -> Self {
        packs.install();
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
        Self {
            world,
            entities: Entities::new(1),
            rules: GameRules::default(),
            host: PlayerSession::new(PlayerId::HOST, FEET),
            packs,
        }
    }

    fn reply(&mut self, line: &str) -> Reply {
        let players = vec![PlayerRef { name: "Ada".into(), selected: 0, session: &mut self.host }];
        let levels =
            vec![LevelRef { dimension: Dimension::Overworld, world: &mut self.world, entities: &mut self.entities }];
        let loot = datapack::game_loot::registries();
        let mut server = Server::new(players, Dimension::Overworld, levels, &self.rules, 7);
        server.loot.registries = loot.as_deref();
        server.packs = Some(&mut self.packs);
        let reply = server.run(0, PermissionLevel::Owners, line);
        self.packs.commit_reload();
        reply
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
        reply.errors.first().unwrap_or_else(|| panic!("{line} worked: {reply:?}")).clone()
    }

    /// The host uses `item` on the front of a stone, as a player's right
    /// click does.
    fn place_ahead(&mut self, item: Item) {
        let stone = IVec3::new(8, 151, 5);
        self.world.set_block(stone, Block::STONE);
        self.world.set_block(stone + IVec3::Z, Block::AIR);
        self.host.inventory.slots[0] = Some(Stack::new(item, 1));
        let at = stone.as_dvec3() + DVec3::new(0.5, 0.5, 1.0) - (FEET + DVec3::Y * EYE_HEIGHT);
        self.host.player.pos = FEET;
        self.host.player.yaw = at.z.atan2(at.x) as f32;
        self.host.player.pitch = at.normalize().y.asin() as f32;
        let ctx = UseContext { sneaking: false, others: &[], spare_block: false };
        let used = self.host.use_held(0, &mut self.world, &mut self.entities, &ctx);
        let used = used.map(|u| u.map(|u| u.used));
        assert!(matches!(used, Ok(Some(Used::Placed(Outcome::Placed { .. })))), "{used:?}");
        assert_eq!(self.world.get_block(stone + IVec3::Z).map(|b| b.base()), item.block().map(|b| b.base()));
    }

    fn held(&self) -> Vec<(&'static str, u8)> {
        let slots = self.host.inventory.slots.iter().flatten();
        slots.map(|s| (s.item.name(), s.count)).collect()
    }
}

#[test]
fn a_mods_data_lies_under_the_worlds_packs_and_is_never_the_worlds() {
    let mods = gallery();
    let _held = lock();
    let world = world_dir("mod-packs", "order");
    let cut = r#"{"type":"stonecutting","ingredient":"gallery:signpost","result":{"id":"minecraft:stick","count":7}}"#;
    pack(&world, "house", &[("data/gallery/recipe/slate_cut.json", cut)]);
    let fresh = DataPackConfig::default();
    let without = open(&world, &fresh, &[]);
    assert_eq!(without.repository.selected_ids(), ["vanilla", "file/house"]);

    let mut g = Game::new(open(&world, &fresh, mods));
    assert_eq!(g.packs.repository.selected_ids(), ["vanilla", "mod/gallery", "file/house"]);
    assert_eq!(
        g.ok("datapack list"),
        "There are 3 data pack(s) enabled: [vanilla (built-in)], [mod/gallery (mod)], [file/house (world)]\nThere \
         are no more data packs available"
    );
    // The world's own pack is over the mod's, and the mod's over the game's.
    assert_eq!(&*voxelcraft::crafting::stonecutting::menu(item("gallery:signpost")), [(Item::STICK, 7)]);
    // It can't be turned off, or moved from under the others.
    assert_eq!(g.err("datapack disable \"mod/gallery\""), "Pack 'mod/gallery' belongs to a mod and can't be disabled!");
    g.ok("datapack disable \"file/house\"");
    let slate = item("gallery:slate_tile");
    assert_eq!(&*voxelcraft::crafting::stonecutting::menu(item("gallery:signpost")), [(slate, 2)]);
    g.ok("datapack enable \"file/house\" first");
    assert_eq!(g.packs.repository.selected_ids(), ["vanilla", "mod/gallery", "file/house"]);
    g.ok("reload");
    assert_eq!(g.packs.repository.selected_ids(), ["vanilla", "mod/gallery", "file/house"]);
    assert_eq!(g.packs.repository.pack("mod/gallery").unwrap().source, Source::Mod);

    // The world saves what it would without the mod.
    without.install();
    assert_eq!(g.packs.config().serialize(), without.config().serialize());
    let again = open(&world, g.packs.config(), &[]);
    assert_eq!(again.repository.selected_ids(), ["vanilla", "file/house"]);
    again.install();
    assert!(RecipeId::from_name("gallery:tide_pick").is_none());

    // Safe Mode has neither, and a `/reload`, which finds the world's packs
    // again, doesn't bring the mod's.
    let mut g = Game::new(PackManager::safe_mode(&world));
    assert_eq!(g.packs.repository.selected_ids(), ["vanilla"]);
    g.ok("reload");
    assert_eq!(g.packs.repository.selected_ids(), ["vanilla", "file/house"]);
    assert!(g.packs.repository.pack("mod/gallery").is_none());
    assert!(RecipeId::from_name("gallery:tide_pick").is_none());
    std::fs::remove_dir_all(world).unwrap();
}

#[test]
fn a_broken_file_stops_the_world_and_names_the_mod() {
    let mods = gallery();
    let _held = lock();
    let root = world_dir("mod-packs", "broken");
    let files = [
        ("mod.json", r#"{"id": "cracked", "name": "Cracked Pots", "version": "1.0.0", "api": 1}"#),
        ("data/cracked/recipe/pot.json", r#"{"type":"stonecutting","ingredient":"cracked:none","result":"stick"}"#),
    ];
    for (path, text) in files {
        let path = root.join("mods/cracked").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let bad = Installed::load(&root.join("mods"));
    let all: Vec<Arc<Mod>> = mods.iter().chain(bad.mods()).cloned().collect();
    let problems = PackManager::open_world(&root, &DataPackConfig::default(), &all).map(|_| ()).unwrap_err();
    let problem = problems.iter().find(|p| p.contains("cracked:pot")).unwrap_or_else(|| panic!("{problems:?}"));
    assert!(problem.contains("cracked:none"), "{problem}");
    assert_eq!(voxelcraft::mods::packs::blame(&all, problem), Some("Cracked Pots"));
    // As any pack's: a reload that finds it broken keeps what the world had.
    let mut g = Game::new(open(&root, &DataPackConfig::default(), mods));
    g.packs.repository.set_mods(&all);
    assert_eq!(g.err("reload"), "Reload failed; keeping old data");
    assert!(RecipeId::from_name("gallery:tide_pick").is_some());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn recipes_take_and_make_a_mods_items() {
    let mods = gallery();
    let _held = lock();
    let world = world_dir("mod-packs", "recipes");
    let mut g = Game::new(open(&world, &DataPackConfig::default(), mods));
    let shard = "gallery:tide_shard";
    let pick = grid(&[(0, shard), (1, shard), (2, shard), (4, "stick"), (7, "stick")]);
    assert_eq!(pick.result(), Some(Stack::new(item("gallery:tide_pick"), 1)));
    let id = RecipeId::from_name("gallery:tide_pick").expect("in the book");
    assert_eq!(book::grid_recipe(&pick), Some(id));
    assert_eq!(id.recipe().map(|r| r.result.item), Some(item("gallery:tide_pick")));
    // Its own tag of both kinds of items, and the game's tag with a mod's.
    let tiles = Some(Stack::new(item("gallery:slate_tile"), 4));
    assert_eq!(grid(&[(4, "gallery:signpost")]).result(), tiles);
    assert_eq!(grid(&[(4, "cobbled_deepslate")]).result(), tiles);
    let sticks = grid(&[(1, "gallery:slate_tile"), (4, "gallery:slate_tile")]);
    assert_eq!(sticks.result(), Some(Stack::new(Item::STICK, 4)), "it is in #minecraft:planks");
    let mixed = grid(&[(1, "gallery:slate_tile"), (4, "oak_planks")]);
    assert_eq!(mixed.result(), Some(Stack::new(Item::STICK, 4)));
    let stick = RecipeId::from_name("stick").unwrap();
    let takes = |item| stick.recipe().unwrap().ingredients.iter().all(|i| i.contains(&item));
    assert!(takes(item("gallery:slate_tile")) && takes(item("oak_planks")), "and the book shows both");
    assert_eq!(grid(&[(4, "oak_log")]).result(), Some(Stack::new(item("oak_planks"), 4)), "#oak_logs is as it was");
    assert_eq!(FurnaceKind::Normal.smelt(item(shard)), Some(item("gallery:tideglass")));
    let cut = voxelcraft::crafting::stonecutting::menu(item("gallery:signpost"));
    assert_eq!(&*cut, [(item("gallery:slate_tile"), 2)]);
    // The book learns and lists it.
    assert_eq!(g.ok("recipe give @s gallery:tide_pick"), "Unlocked 1 recipe(s) for Ada");
    assert!(book::collections(&g.host.recipe_book).iter().any(|c| c.recipes.contains(&id)));
    let said = g.err("recipe give @s gallery:none");
    assert!(said.starts_with("Can't find element 'gallery:none' of type 'minecraft:recipe'"), "{said}");
    std::fs::remove_dir_all(world).unwrap();
}

#[test]
fn commands_name_a_mods_blocks_and_items() {
    let mods = gallery();
    let _held = lock();
    let world = world_dir("mod-packs", "commands");
    let mut g = Game::new(open(&world, &DataPackConfig::default(), mods));
    assert_eq!(g.ok("give @s gallery:tide_shard 3"), "Gave 3 [Tide Shard] to Ada");
    assert_eq!(g.held(), [("gallery:tide_shard", 3)]);
    g.ok("give @s gallery:slate_tile 2");
    g.ok("execute if items entity @s container.* #minecraft:planks");
    g.ok("execute unless items entity @s container.* minecraft:oak_planks");
    g.ok("item modify entity @s hotbar.0 gallery:pair");
    assert_eq!(g.held(), [("gallery:tide_shard", 2), ("gallery:slate_tile", 2)]);
    g.ok("clear @s gallery:tide_shard");
    g.ok("clear @s #minecraft:planks 1");
    assert_eq!(g.held(), [("gallery:slate_tile", 1)]);

    g.ok("setblock 8 149 8 gallery:kiln[facing=east]");
    let kiln = g.world.get_block(IVec3::new(8, 149, 8)).unwrap();
    assert_eq!((kiln.name(), content::properties(kiln)), ("gallery:kiln", vec![("facing", "east")]));
    g.ok("execute if block 8 149 8 gallery:kiln[facing=east]");
    g.ok("execute if block 8 149 8 #gallery:glazed");
    g.ok("execute unless block 8 149 8 #minecraft:planks");
    g.ok("execute if predicate gallery:on_glazed");
    g.ok("fill 1 150 1 3 150 1 gallery:tideglass");
    assert_eq!(g.ok("fill 0 150 0 5 150 5 stone replace #gallery:glazed"), "Successfully filled 3 block(s)");
    assert_eq!(g.ok("fill 0 150 0 5 150 5 gallery:signpost replace stone"), "Successfully filled 3 block(s)");
    g.ok("execute if block 1 150 1 gallery:signpost");
    g.ok("execute positioned 8 150 8 if predicate gallery:on_glazed");
    g.ok("setblock 8 149 8 stone");
    assert!(!g.reply("execute if predicate gallery:on_glazed").errors.is_empty());

    for (line, says) in [
        ("give @s gallery:none", "Unknown item 'gallery:none'"),
        ("give @s none", "Unknown item 'minecraft:none'"),
        ("setblock 0 150 0 gallery:none", "Unknown block type 'gallery:none'"),
        ("setblock 0 150 0 gallery:kiln[lit=true]", "Block gallery:kiln does not have property 'lit'"),
        ("fill 0 150 0 1 150 0 stone replace #gallery:none", "Unknown block tag 'gallery:none'"),
        ("clear @s #gallery:none", "Unknown item tag 'gallery:none'"),
    ] {
        let said = g.err(line);
        assert!(said.starts_with(says), "{line}: {said}");
    }
    // The load and tick tags' functions are the server's to run.
    let library = commands::function::FunctionLibrary::from_packs(g.packs.packs());
    assert_eq!((library.tag("minecraft:load").len(), library.tag("minecraft:tick").len()), (1, 1));
    assert!(library.errors.is_empty(), "{:?}", library.errors);

    let typed = |line: &str| {
        let known = commands::Known::default();
        commands::suggestions_with(line, &[], &known, PermissionLevel::Owners, false)
            .map(|(_, w)| w)
            .unwrap_or_default()
    };
    assert_eq!(typed("/give @s gallery:tide_s"), ["gallery:tide_shard"]);
    assert_eq!(typed("/setblock 0 0 0 gallery:mo"), ["gallery:moonbell"]);
    std::fs::remove_dir_all(world).unwrap();
}

#[test]
fn a_block_and_a_mob_drop_by_the_mods_own_tables() {
    let mods = gallery();
    let _held = lock();
    let world = world_dir("mod-packs", "loot");
    let mut g = Game::new(open(&world, &DataPackConfig::default(), mods));
    let at = IVec3::new(4, 150, 4);
    let shards = Stack::new(item("gallery:tide_shard"), 3);
    g.world.set_block(at, Block::from_name("gallery:kiln").unwrap());
    // `/loot`, by the table's name and by the block's.
    g.ok("loot give @s loot gallery:blocks/kiln");
    g.ok("loot give @s mine 4 150 4 minecraft:iron_pickaxe");
    assert_eq!(g.held(), [("gallery:tide_shard", 6)]);
    // Broken, as `/setblock ... destroy` breaks it.
    g.world.drops.clear();
    g.ok("setblock 4 150 4 air destroy");
    assert_eq!(g.world.drops.iter().map(|(_, s)| *s).collect::<Vec<_>>(), [shards]);

    let tart = item("gallery:glow_tart");
    let pig = mobs::find("gallery:tide_pig").unwrap();
    g.entities.spawn_custom(pig, DVec3::new(2.5, 150.0, 2.5));
    g.ok("loot give @s kill @e[type=pig,limit=1]");
    assert_eq!(g.held(), [("gallery:tide_shard", 6), ("gallery:glow_tart", 1)]);
    // Its food is what the mod put in `#minecraft:pig_food`.
    use datapack::game_tags::{self, ItemTag};
    assert_eq!(game_tags::item(ItemTag::PigFood, tart), Some(true));
    assert_eq!(game_tags::item(ItemTag::PigFood, item("gallery:tide_shard")), None);
    std::fs::remove_dir_all(world).unwrap();
}

#[test]
fn tags_add_to_what_a_mods_block_says_of_its_tools() {
    let mods = gallery();
    let _held = lock();
    let world = world_dir("mod-packs", "tools");
    let needs = r#"{"values": ["gallery:signpost"]}"#;
    pack(
        &world,
        "tools",
        &[
            ("data/minecraft/tags/block/needs_iron_tool.json", needs),
            ("data/minecraft/tags/block/mineable/axe.json", needs),
        ],
    );
    let [slate, post] = ["gallery:slate_tile", "gallery:signpost"].map(|id| Block::from_name(id).unwrap());
    let tool = |kind, tier| Some(Item::tool(kind, tier));
    let time = |block, kind| mining::break_time(block, tool(kind, Tier::Iron));
    let bare = time(slate, ToolKind::Pickaxe);
    assert!(mining::can_harvest(post, tool(ToolKind::Pickaxe, Tier::Wood)));
    let manager = open(&world, &DataPackConfig::default(), mods);
    manager.install();
    assert!(time(slate, ToolKind::Pickaxe) < bare, "#mineable/pickaxe has it now");
    // The pickaxe its file names still digs it, and the tag's axe does too.
    assert!(time(post, ToolKind::Pickaxe) == time(post, ToolKind::Axe));
    assert!(!mining::can_harvest(post, tool(ToolKind::Pickaxe, Tier::Stone)), "#needs_iron_tool");
    assert!(mining::can_harvest(post, tool(ToolKind::Pickaxe, Tier::Iron)));
    assert!(mining::can_harvest(post, Some(item("gallery:tide_pick"))));
    std::fs::remove_dir_all(world).unwrap();
}

#[test]
fn advancements_hear_of_a_mods_items() {
    let mods = gallery();
    let _held = lock();
    let world = world_dir("mod-packs", "advancements");
    let mut g = Game::new(open(&world, &DataPackConfig::default(), mods));
    let shard = advancement::by_key("gallery:shard").expect("loaded");
    assert_eq!(advancement::get(shard).icon, Some(item("gallery:tide_shard")));
    g.host.tick_progress(&g.world, &g.entities);
    assert!(!g.host.advancements.is_done(shard));
    g.ok("give @s gallery:tide_shard");
    g.host.tick_recipe_book(&g.world);
    g.host.tick_progress(&g.world, &g.entities);
    assert!(g.host.advancements.is_done(shard));
    // The game's recipes are learned by its tags, the mod's items in them too.
    let stick = RecipeId::from_name("stick").unwrap();
    assert!(!g.host.recipe_book.knows(stick));
    g.ok("give @s gallery:slate_tile");
    g.host.tick_recipe_book(&g.world);
    assert!(g.host.recipe_book.knows(stick), "holding a plank teaches sticks");
    // Placing another block is not placing the kiln.
    let placed = advancement::by_key("gallery:place_kiln").expect("loaded");
    for (id, done) in [("gallery:slate_tile", false), ("gallery:kiln", true)] {
        g.place_ahead(item(id));
        g.host.tick_progress(&g.world, &g.entities);
        assert_eq!(g.host.advancements.is_done(placed), done, "{id}");
    }
    std::fs::remove_dir_all(world).unwrap();
}

/// A guest has the mod's blocks and items of its own, and the data its host
/// sends (LAN tags 15, 16 and 22), never its own mod's.
#[test]
fn a_guest_plays_by_the_hosts_mod_data() {
    let mods = gallery();
    let _held = lock();
    let world = world_dir("mod-packs", "guest");
    open(&world, &DataPackConfig::default(), mods).install();
    let sent = (datapack::active::lan_payload(), datapack::active::lan_tags_payload());
    let pieces = |v: &serde_json::Value| serde_json::from_slice(v.to_string().as_bytes()).unwrap();
    datapack::active::reset();
    let post = grid(&[(4, "gallery:signpost")]);
    let sticks = grid(&[(1, "gallery:slate_tile"), (4, "gallery:slate_tile")]);
    assert_eq!((post.result(), sticks.result()), (None, None));
    let mut guest = datapack::active::Remote::default();
    guest.set_recipes(&pieces(&sent.0.0));
    guest.set_advancements(&pieces(&sent.0.1));
    guest.set_tags(&pieces(&sent.1));
    guest.install();
    assert_eq!(post.result(), Some(Stack::new(item("gallery:slate_tile"), 4)));
    assert_eq!(sticks.result(), Some(Stack::new(Item::STICK, 4)), "by the host's #minecraft:planks");
    assert!(RecipeId::from_name("gallery:tide_pick").is_some());
    assert!(advancement::by_key("gallery:shard").is_some());
    use datapack::game_tags::{self, ItemTag};
    assert_eq!(game_tags::item(ItemTag::PigFood, item("gallery:glow_tart")), Some(true));
    let slate = Block::from_name("gallery:slate_tile").unwrap();
    let time = |kind| mining::break_time(slate, Some(Item::tool(kind, Tier::Iron)));
    assert!(time(ToolKind::Pickaxe) < time(ToolKind::Axe));
    std::fs::remove_dir_all(world).unwrap();
}

#[test]
fn an_advanced_tooltip_says_whose_item_it_is() {
    gallery();
    let lines =
        |id: &str| advanced_tooltip::lines(&Stack::new(item(id), 1)).into_iter().map(|l| l.0).collect::<Vec<_>>();
    assert_eq!(lines("gallery:tide_shard"), ["gallery:tide_shard", "The Gallery"]);
    assert_eq!(lines("stone")[0], "minecraft:stone");
    assert!(!lines("stone").iter().any(|l| l.contains("Gallery")));
}

#[test]
fn the_creative_tabs_and_their_search_have_a_mods_things() {
    gallery();
    let c = voxelcraft::creative::catalogue();
    let on = |tab: &str| {
        let tab = &c.tabs[c.index(tab).unwrap()];
        tab.items.iter().map(|s| s.item.name()).filter(|n| n.contains(':')).collect::<Vec<_>>()
    };
    assert_eq!(on("tools_and_utilities"), ["gallery:tide_pick"]);
    assert_eq!(on("functional_blocks"), ["gallery:kiln"]);
    assert_eq!(on("spawn_eggs"), ["gallery:tide_pig_spawn_egg"]);
    let building = &c.tabs[c.index("building_blocks").unwrap()].items;
    let first = building.iter().position(|s| s.item.name().contains(':')).unwrap();
    assert!(building[first..].iter().all(|s| s.item.name().starts_with("gallery:")), "after the game's own");
    let hits = |q: &str| c.search_hits(q).into_iter().map(|i| c.search[usize::from(i)].item.name()).collect::<Vec<_>>();
    assert_eq!(hits("glazing k"), ["gallery:kiln"]);
    assert_eq!(hits("gallery:tide_s"), ["gallery:tide_shard"]);
    assert_eq!(hits("gallery:").len(), c.search.iter().filter(|s| s.item.name().starts_with("gallery:")).count());
    assert!(hits("kiln").contains(&"gallery:kiln"));
}
