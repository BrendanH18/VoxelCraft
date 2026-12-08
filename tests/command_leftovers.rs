//! v1.8 Track 6: the command leftovers (DEF-03) and the review follow-ups
//! of pull request #145, run in a headless game. See
//! `docs/verification/2026-12-07-v1.8-track-6-command-leftovers.md`.
//!
//! The packs a world installs are the process's data, so every test that
//! installs one holds one lock and puts the built-in data back when done.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use glam::{DVec3, IVec3};
use voxelcraft::advancement;
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::function::{FunctionLibrary, Functions};
use voxelcraft::commands::stopwatch::Stopwatches;
use voxelcraft::commands::{LevelRef, Output, PlayerRef, Reply, Server};
use voxelcraft::crafting::book::{RecipeBook, RecipeId, java_item};
use voxelcraft::datapack::{self, DataPackConfig, PackManager};
use voxelcraft::entity::{Entities, PlayerId};
use voxelcraft::inventory::Stack;
use voxelcraft::item::Item;
use voxelcraft::loot_data::Registries;
use voxelcraft::rules::GameRules;
use voxelcraft::scoreboard::Scoreboard;
use voxelcraft::session::PlayerSession;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::furnace::{Furnace, FurnaceKind};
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

const MCMETA: &str = r#"{"pack":{"description":"Test pack","min_format":121,"max_format":121}}"#;

fn world_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vc-command-leftovers-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("datapacks")).unwrap();
    dir
}

fn pack(world: &Path, files: &[(&str, &str)]) {
    let root = world.join("datapacks").join("p");
    let _ = std::fs::remove_dir_all(&root);
    let mut all = vec![("pack.mcmeta", MCMETA)];
    all.extend_from_slice(files);
    for (path, text) in all {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

fn install(world: &Path) -> PackManager {
    let manager = PackManager::open(Some(world), &DataPackConfig::default());
    manager.install();
    manager
}

fn item(id: &str) -> Item {
    java_item(id).unwrap_or_else(|| panic!("{id}"))
}

const FEET: DVec3 = DVec3::new(8.5, 150.0, 8.5);

/// A host "Ada" and a guest "Bo" in an empty sky of one dimension, with
/// what a world keeps for its commands.
struct Game {
    dimension: Dimension,
    world: World,
    entities: Entities,
    rules: GameRules,
    players: Vec<(&'static str, PlayerSession)>,
    board: Scoreboard,
    stopwatches: Stopwatches,
    packs: Option<PackManager>,
    functions: Functions,
    registries: Registries,
    level: PermissionLevel,
    outputs: Vec<Output>,
}

impl Game {
    fn new() -> Self {
        Self::in_dimension(Dimension::Overworld)
    }

    fn in_dimension(dimension: Dimension) -> Self {
        let mut saved = rustc_hash::FxHashMap::default();
        saved.insert(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        let mut world = World::new_headless(Arc::new(Generator::for_dimension(1, dimension)), saved, 2);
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
            dimension,
            world,
            entities: Entities::new(1),
            rules: GameRules::default(),
            players: vec![
                ("Ada", PlayerSession::new(PlayerId::HOST, FEET)),
                ("Bo", PlayerSession::new(PlayerId(1), FEET + DVec3::X * 4.0)),
            ],
            board: Scoreboard::default(),
            stopwatches: Stopwatches::default(),
            packs: None,
            functions: Functions::default(),
            registries: Registries::default(),
            level: PermissionLevel::Owners,
            outputs: Vec::new(),
        }
    }

    /// Takes the packs of a world, as the game does on a reload.
    fn with_packs(mut self, manager: PackManager) -> Self {
        let packs = manager.packs().clone();
        self.functions = Functions::new(FunctionLibrary::from_packs(&packs), Default::default());
        self.registries = Registries::from_packs(&packs);
        self.packs = Some(manager);
        self
    }

    fn with_server<T>(&mut self, f: impl FnOnce(&mut Server) -> T) -> T {
        let players =
            self.players.iter_mut().map(|(name, session)| PlayerRef { name: name.to_string(), selected: 0, session });
        let levels = vec![LevelRef { dimension: self.dimension, world: &mut self.world, entities: &mut self.entities }];
        let mut server = Server::new(players.collect(), self.dimension, levels, &self.rules, 7);
        server.scoreboard = Some(&mut self.board);
        server.stopwatches = Some(&mut self.stopwatches);
        server.stopwatch_clock = Some(1_000);
        server.packs = self.packs.as_mut();
        server.functions = Some(&mut self.functions);
        server.loot.registries = Some(&self.registries);
        let out = f(&mut server);
        self.outputs = std::mem::take(&mut server.outputs);
        out
    }

    fn run(&mut self, line: &str) -> Reply {
        let level = self.level;
        self.with_server(|s| s.run(0, level, line))
    }

    #[track_caller]
    fn ok(&mut self, line: &str) -> String {
        let reply = self.run(line);
        assert_eq!(reply.errors, Vec::<String>::new(), "{line}");
        reply.feedback.join("\n")
    }

    #[track_caller]
    fn err(&mut self, line: &str) -> String {
        let reply = self.run(line);
        assert!(reply.feedback.is_empty(), "{line}: {reply:?}");
        reply.errors.first().unwrap_or_else(|| panic!("{line} worked")).clone()
    }

    #[allow(dead_code)]
    fn ada(&self) -> &PlayerSession {
        &self.players[0].1
    }
}

fn cook(f: &mut Furnace, input: &str, ticks: u32) {
    f.set_input(Some(Stack::new(item(input), 1)));
    f.fuel = Some(Stack::new(item("coal"), 1));
    for _ in 0..ticks {
        f.step();
    }
}

/// Review follow-up (a) of #145: `AbstractFurnaceBlockEntity.recipesUsed`
/// is keyed by recipe id, so two data pack recipes that make one result
/// keep a tally each, with their own experience, through a save; a recipe
/// no pack has any more pays nothing; saves from before the change load.
#[test]
fn furnace_tallies_are_kept_per_pack_recipe() {
    let _held = lock();
    let world = world_dir("tallies");
    let glass = |name: &str, input: &str, xp: &str| {
        (
            format!("data/demo/recipe/{name}.json"),
            format!(
                r#"{{"type":"smelting","ingredient":"minecraft:{input}","cookingtime":10,"experience":{xp},"result":"minecraft:glass"}}"#
            ),
        )
    };
    // Glass is one of the results the game's own tally shares between
    // inputs (`recipe_key`): both recipes had one entry, at the first's
    // experience.
    let both = [glass("cheap", "dirt", "1.0"), glass("dear", "gravel", "5.0")];
    let files: Vec<(&str, &str)> = both.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
    pack(&world, &files);
    install(&world);

    let mut f = Furnace::default();
    cook(&mut f, "dirt", 10);
    cook(&mut f, "gravel", 10);
    cook(&mut f, "gravel", 10);
    assert_eq!(f.output.map(|s| (s.item, s.count)), Some((item("glass"), 3)));
    let tally: Vec<(Option<&str>, f32, u32)> = f.recipes_used.iter().map(|r| (r.pack, r.xp, r.count)).collect();
    assert_eq!(tally, [(Some("demo:cheap"), 1.0, 1), (Some("demo:dear"), 5.0, 2)]);
    assert_eq!(f.stored_xp(), 11.0);

    // Saved and read back, entry for entry.
    let saved = f.serialize();
    assert!(saved.contains("@demo@cheap:1:1,") && saved.ends_with("@demo@dear:5:2"), "{saved}");
    let back = Furnace::deserialize(&saved).expect("the furnace loads");
    assert_eq!(back.recipes_used, f.recipes_used);
    assert_eq!(back.clone().take_xp_awards(|| 0.0), [1, 10], "one award per recipe");

    // Taking the output teaches both recipes by id.
    let mut book = RecipeBook::default();
    book.cooked_tally(FurnaceKind::Normal, &back.recipes_used);
    for name in ["demo:cheap", "demo:dear"] {
        assert!(book.knows(RecipeId::from_name(name).unwrap()), "{name}");
    }

    // A built-in recipe keeps its item key, and a save from before v1.8
    // (`item:xp:count`) loads as one.
    let mut iron = Furnace::default();
    cook(&mut iron, "raw_iron", 200);
    assert_eq!(iron.recipes_used.len(), 1);
    assert_eq!(iron.recipes_used[0].pack, None);
    let old = format!("-;-;-;0;0;0;200;1;0;{}:0.7:3", item("raw_iron").0);
    let loaded = Furnace::deserialize(&old).expect("an old save");
    assert_eq!(loaded.recipes_used.iter().map(|r| (r.pack, r.count)).collect::<Vec<_>>(), [(None, 3)]);
    assert!((loaded.stored_xp() - 2.1).abs() < 1e-6);

    // `getRecipesToAwardAndPopExperience` looks each id up: with `dear`
    // gone from the packs its two items pay nothing, and `cheap` pays what
    // the recipe gives now.
    let one = [glass("cheap", "dirt", "2.0")];
    let files: Vec<(&str, &str)> = one.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
    pack(&world, &files);
    install(&world);
    assert_eq!(back.stored_xp(), 2.0);
    assert_eq!(back.clone().take_xp_awards(|| 0.0), [2]);
    let _ = std::fs::remove_dir_all(&world);
}

/// Review follow-up (c) of #145: a loot predicate's `biomes` reads the
/// cells `/fillbiome` set in the Nether and the End, as in the Overworld.
#[test]
fn nether_and_end_predicates_read_fillbiome() {
    for (dimension, own, other) in [
        (Dimension::Nether, "minecraft:crimson_forest", "minecraft:warped_forest"),
        (Dimension::End, "minecraft:end_barrens", "minecraft:end_midlands"),
        (Dimension::Overworld, "minecraft:mushroom_fields", "minecraft:desert"),
    ] {
        let mut g = Game::in_dimension(dimension);
        let test = |biome: &str| {
            format!(
                "execute positioned 1 141 1 if predicate {{type:\"minecraft:location_check\",predicate:{{biomes:\"{biome}\"}}}}"
            )
        };
        let generated = format!("minecraft:{}", g.world.biome_name_at(IVec3::new(1, 141, 1)));
        // Whichever the generator gave, set the other one.
        let (set, unset) = if generated == own { (other, own) } else { (own, other) };
        assert_eq!(g.err(&test(set)), "Test failed", "{dimension:?}");
        g.ok(&format!("fillbiome 0 140 0 3 143 3 {set}"));
        assert_eq!(g.ok(&test(set)), "Test passed", "{dimension:?}");
        assert_eq!(g.err(&test(unset)), "Test failed", "{dimension:?}");
    }
}

/// Review follow-up (d) of #145: the announcement of a completed
/// advancement is read when it completes (`PlayerAdvancements.award`
/// announces from its holder), so a reward function that changes the packs
/// can't change it. After such a reload the ids name other advancements.
#[test]
fn an_announcement_outlives_a_reward_function_that_reloads() {
    let _held = lock();
    let world = world_dir("announce");
    let adv = |title: &str| {
        format!(
            r#"{{"display":{{"icon":{{"id":"minecraft:stone"}},"title":"{title}","description":"d"}},"criteria":{{"t":{{"trigger":"minecraft:impossible"}}}},"rewards":{{"function":"demo:swap"}}}}"#
        )
    };
    let (first, second) = (adv("Zebra"), adv("Aardvark"));
    pack(
        &world,
        &[
            ("data/demo/advancement/zebra.json", first.as_str()),
            ("data/demo/function/swap.mcfunction", "say swapped\n"),
        ],
    );
    let manager = install(&world);
    let zebra = advancement::by_key("demo:zebra").expect("the pack's advancement");
    let completed = vec![("Ada".to_string(), zebra)];
    let lines = advancement::announcement_lines(&completed, true);
    assert_eq!(lines, ["Ada has made the advancement [Zebra]"]);
    assert!(advancement::announcement_lines(&completed, false).is_empty(), "show_advancement_messages");

    // The rewards run (the function) and the packs change under it: the id
    // now names whatever sorts there, but the line was already written.
    let mut g = Game::new().with_packs(manager);
    let rewards = advancement::get(zebra).rewards.clone();
    g.with_server(|s| s.advancement_rewards(0, &rewards));
    pack(
        &world,
        &[
            ("data/demo/advancement/aardvark.json", second.as_str()),
            ("data/demo/advancement/zebra.json", first.as_str()),
            ("data/demo/function/swap.mcfunction", "say swapped\n"),
        ],
    );
    install(&world);
    assert_ne!(advancement::by_key("demo:zebra"), Some(zebra), "the reload renumbered the registry");
    assert_eq!(lines, ["Ada has made the advancement [Zebra]"]);
    let _ = std::fs::remove_dir_all(&world);
}
