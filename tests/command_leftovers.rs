//! v1.8 Track 6: the command leftovers (DEF-03) and the review follow-ups
//! of pull request #145, run in a headless game. See
//! `docs/verification/2026-12-07-v1.8-track-6-command-leftovers.md`.
//!
//! The packs a world installs are the process's data, so every test that
//! installs one holds one lock and puts the built-in data back when done.
mod common;

use common::{install, lock, pack, world_dir};
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::advancement;
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::function::{FunctionLibrary, Functions};
use voxelcraft::commands::stopwatch::Stopwatches;
use voxelcraft::commands::{LevelRef, Output, PlayerRef, Reply, Server};
use voxelcraft::crafting::book::{RecipeBook, RecipeId, java_item};
use voxelcraft::datapack::PackManager;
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
    let world = world_dir("command-leftovers", "tallies");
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
    pack(&world, "p", &files);
    install(&world);

    let mut f = Furnace::default();
    cook(&mut f, "dirt", 10);
    cook(&mut f, "gravel", 10);
    cook(&mut f, "gravel", 10);
    assert_eq!(f.output.map(|s| (s.item, s.count)), Some((item("glass"), 3)));
    let tally: Vec<(Option<&str>, f32, u32)> =
        f.recipes_used.iter().map(|r| (r.pack.as_deref(), r.xp, r.count)).collect();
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
    assert_eq!(loaded.recipes_used.iter().map(|r| (r.pack.as_deref(), r.count)).collect::<Vec<_>>(), [(None, 3)]);
    assert!((loaded.stored_xp() - 2.1).abs() < 1e-6);

    // `getRecipesToAwardAndPopExperience` looks each id up: with `dear`
    // gone from the packs its two items pay nothing, and `cheap` pays what
    // the recipe gives now.
    let one = [glass("cheap", "dirt", "2.0")];
    let files: Vec<(&str, &str)> = one.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
    pack(&world, "p", &files);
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
    let world = world_dir("command-leftovers", "announce");
    let adv = |title: &str| {
        format!(
            r#"{{"display":{{"icon":{{"id":"minecraft:stone"}},"title":"{title}","description":"d"}},"criteria":{{"t":{{"trigger":"minecraft:impossible"}}}},"rewards":{{"function":"demo:swap"}}}}"#
        )
    };
    let (first, second) = (adv("Zebra"), adv("Aardvark"));
    pack(
        &world,
        "p",
        &[
            ("data/demo/advancement/zebra.json", first.as_str()),
            ("data/demo/function/swap.mcfunction", "say swapped\n"),
        ],
    );
    let manager = install(&world);
    let zebra = advancement::by_key("demo:zebra").expect("the pack's advancement");
    let completed = vec![("Ada".to_string(), zebra)];
    let plain = |name: &str| voxelcraft::text::Text::plain(name);
    let lines = advancement::announcement_lines(&completed, true, plain);
    let lines: Vec<String> = lines.iter().map(ToString::to_string).collect();
    assert_eq!(lines, ["Ada has made the advancement [Zebra]"]);
    assert!(advancement::announcement_lines(&completed, false, plain).is_empty(), "show_advancement_messages");

    // The rewards run (the function) and the packs change under it: the id
    // now names whatever sorts there, but the line was already written.
    let mut g = Game::new().with_packs(manager);
    let rewards = advancement::get(zebra).rewards.clone();
    g.with_server(|s| s.advancement_rewards(0, &rewards));
    pack(
        &world,
        "p",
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

/// Lands `s` after a fall of `height` blocks; the damage.
fn land(s: &mut PlayerSession, height: f64) -> f32 {
    use voxelcraft::simulation::survival::Env;
    let y = s.player.pos.y;
    s.vitals.tick(0.05, &Env { y: y + height, ..Default::default() }, false);
    s.vitals.tick(0.05, &Env { y, on_ground: true, ..Default::default() }, false).fall
}

/// DEF-03: the player's stored attributes act with Java 26.3's formulas
/// (`LivingEntity.calculateFallDamage`, `decreaseAirSupply`,
/// `igniteForTicks`, `getArmorValue`, `knockback`, `getLuck`,
/// `getCurrentItemAttackStrengthDelay`, `Player.getDestroySpeed`), and a
/// save keeps them.
#[test]
fn player_attributes_act_like_javas() {
    let mut g = Game::new();
    // Falls: 10 blocks is 7 damage; a safe distance of 5 makes it 5, and a
    // multiplier of 2 doubles that before the floor.
    assert_eq!(land(&mut g.players[0].1, 10.0), 7.0);
    g.ok("attribute Ada minecraft:safe_fall_distance base set 5");
    assert_eq!(land(&mut g.players[0].1, 10.0), 5.0);
    g.ok("attribute Ada minecraft:fall_damage_multiplier base set 2.5");
    assert_eq!(land(&mut g.players[0].1, 10.0), 12.0);
    // Jump Boost II adds 2 to the safe distance as a modifier.
    g.ok("effect give Ada minecraft:jump_boost 10 1");
    assert_eq!(
        g.ok("attribute Ada minecraft:safe_fall_distance get"),
        "The value of attribute Safe Fall Distance for entity Ada is 7.0"
    );
    assert_eq!(land(&mut g.players[0].1, 10.0), 7.0);

    // Burning: 15 s of lava times `burning_time`, with Fire Protection's
    // -0.15 a level on the base.
    g.ok("attribute Ada minecraft:burning_time base set 0.5");
    let v = &g.ada().vitals;
    assert_eq!(v.burn_seconds(15.0, 0), 7.5);
    assert_eq!(v.burn_seconds(15.0, 4), 3.0, "ceil(300 * (0.5 - 0.5 * 0.6)) ticks");

    // Air: `oxygen_bonus` 3 makes air last four times as long.
    g.ok("attribute Ada minecraft:oxygen_bonus base set 3");
    let s = &mut g.players[0].1;
    let air = s.vitals.air;
    use voxelcraft::simulation::survival::Env;
    s.vitals.tick(1.0, &Env { y: s.player.pos.y, on_ground: true, head_in_water: true, ..Default::default() }, false);
    assert!((air - s.vitals.air - 0.25).abs() < 1e-6, "lost {}", air - s.vitals.air);

    // Armour, knockback resistance, luck and attack speed.
    g.ok("attribute Ada minecraft:armor base set 7.9");
    g.ok("attribute Ada minecraft:armor_toughness modifier add demo:tough 4 add_value");
    g.ok("attribute Ada minecraft:knockback_resistance base set 0.5");
    g.ok("attribute Ada minecraft:explosion_knockback_resistance base set 2");
    g.ok("attribute Ada minecraft:luck base set 2.5");
    g.ok("attribute Ada minecraft:attack_speed base set 2");
    g.ok("attribute Ada minecraft:attack_knockback base set 1");
    let s = g.ada();
    assert_eq!(s.armor(), (7, 4.0), "`getArmorValue` floors");
    assert_eq!(s.knockback_resistance(), 0.5);
    assert_eq!(s.explosion_knockback_resistance(), 1.0, "within the range");
    assert_eq!(s.luck(), 2.5);
    assert_eq!(s.attack_strength_delay(0), 10.0, "an empty hand at 2 attacks a second");
    assert_eq!(s.attack_knockback(), 1.0);

    // Mining: `block_break_speed` scales the progress; under water
    // `submerged_mining_speed` replaces the fifth.
    assert_eq!(s.dig_attributes(None), None, "unchanged: the game's own arithmetic");
    g.ok("attribute Ada minecraft:block_break_speed base set 3");
    g.ok("attribute Ada minecraft:submerged_mining_speed base set 1");
    let dig = g.ada().dig_attributes(None).unwrap();
    assert_eq!((dig.block_break_speed, dig.submerged_mining_speed, dig.mining_efficiency), (3.0, 1.0, 0.0));
    let digger = |attrs, eyes_in_water| voxelcraft::mining::Digger {
        held: None,
        helmet: Default::default(),
        eyes_in_water,
        on_ground: true,
        attrs,
    };
    let plain = voxelcraft::mining::dig_progress(Block::DIRT, digger(None, false), 1.0);
    let changed = voxelcraft::mining::dig_progress(Block::DIRT, digger(Some(dig), true), 1.0);
    assert!((changed / plain - 3.0).abs() < 1e-5, "{changed} vs {plain}");

    // A save keeps them (the session's attributes JSON), and the body
    // reads them back.
    g.ok("attribute Ada minecraft:scale base set 2");
    let text = g.ada().vitals.attributes.serialize();
    let mut back = PlayerSession::new(PlayerId::HOST, FEET);
    back.vitals.attributes = voxelcraft::entity::attributes::Attributes::deserialize(&text);
    back.sync_attributes();
    assert_eq!(back.armor(), (7, 4.0));
    assert_eq!(back.player.scale(), 2.0);
    assert_eq!(back.third_person_distance(), 8.0, "`camera_distance` 4 times the scale");
    assert_eq!(back.vitals.burn_seconds(15.0, 0), 7.5);
}

/// DEF-03: a mob's attributes have its type's Java defaults
/// (`DefaultAttributes`), `attack_damage` included, and its changed
/// `attack_damage`, `knockback_resistance` and `step_height` act.
#[test]
fn mobs_have_javas_default_attributes() {
    let mut g = Game::new();
    g.entities.spawn(voxelcraft::entity::MobKind::Zombie, FEET + DVec3::Z * 3.0);
    g.entities.spawn(voxelcraft::entity::MobKind::Pig, FEET + DVec3::Z * 6.0);
    let zombie = "@e[type=minecraft:zombie,limit=1]";
    let pig = "@e[type=minecraft:pig,limit=1]";
    assert!(g.ok(&format!("attribute {zombie} minecraft:attack_damage base get")).ends_with(" is 3.0"));
    assert!(g.ok(&format!("attribute {zombie} minecraft:follow_range base get")).ends_with(" is 35.0"));
    assert!(g.ok(&format!("attribute {zombie} minecraft:armor base get")).ends_with(" is 2.0"));
    assert!(g.err(&format!("attribute {pig} minecraft:attack_damage get")).contains("has no attribute Attack Damage"));
    assert!(g.ok(&format!("attribute {pig} minecraft:tempt_range base get")).ends_with(" is 10.0"));
    g.ok(&format!("attribute {zombie} minecraft:attack_damage base set 9"));
    g.ok(&format!("attribute {zombie} minecraft:knockback_resistance base set 0.75"));
    assert!(g.ok(&format!("attribute {zombie} minecraft:attack_damage get")).ends_with(" is 9.0"));
    // Zombie.handleAttributes adds a permanent random_spawn_bonus. Setting
    // the base leaves it in the effective value that combat uses.
    assert!(g.ok(&format!("attribute {zombie} minecraft:knockback_resistance base get")).ends_with(" is 0.75"));
    let bonus = g.entities.mobs[0].attributes().knockback_bonus;
    assert!(bonus > 0.0);
    let value = g.ok(&format!("attribute {zombie} minecraft:knockback_resistance get"));
    assert!(value.ends_with(&format!(" is {}", 0.75 + bonus)), "{value}");
}

#[test]
fn changing_a_mobs_resistance_base_keeps_its_equipment_before_clamping() {
    let mut g = Game::new();
    g.entities.spawn(voxelcraft::entity::MobKind::IronGolem, FEET + DVec3::X);
    let golem = "@e[type=iron_golem,limit=1]";
    g.ok(&format!("item replace entity {golem} armor.body with netherite_horse_armor"));
    let attr = format!("attribute {golem} knockback_resistance");
    assert!(g.ok(&format!("{attr} get")).ends_with(" is 1.0"));
    // The golem's default 1.0 plus the armor exceeds the cap. Lowering
    // the base reveals the armor's full modifier again.
    g.ok(&format!("{attr} base set 0.5"));
    let resistance = 0.5 + f64::from(0.1_f32);
    assert!(g.ok(&format!("{attr} get")).ends_with(&format!(" is {resistance}")));
    g.entities.smash_knockback_at(FEET, None, PlayerId::HOST, false);
    let expected = 2.5 * f64::from(0.7_f32) * (1.0 - resistance) * voxelcraft::knockback::TICK_RATE;
    assert!((g.entities.mobs[0].vel.x - expected).abs() < 1e-9);

    // A separate command modifies the blast impulse without scaling the
    // golem's existing motion.
    let attr = format!("attribute {golem} explosion_knockback_resistance");
    g.ok(&format!("{attr} base set 0.25"));
    g.ok(&format!("{attr} modifier add test:blast 1 add_multiplied_total"));
    assert!(g.ok(&format!("{attr} get")).ends_with(" is 0.5"));
    let before = g.entities.mobs[0].vel;
    g.entities.explode(&g.world, FEET, 1.0);
    let change = (g.entities.mobs[0].vel - before).length();
    assert!((change - 0.25 * voxelcraft::knockback::TICK_RATE).abs() < 1e-9);
}

/// Java 26.4.1: a step modifier and both fall attributes still apply on
/// the first move after saving beside a ledge or in midair.
#[test]
fn mob_movement_attributes_act_after_reloading() {
    use voxelcraft::entity::{Ctx, MobKind};
    use voxelcraft::simulation::lighting::SpawnLight;
    let mut g = Game::new();
    for (kind, z) in [(MobKind::Ravager, 4), (MobKind::CopperGolem, 8)] {
        let ledge = IVec3::new(13, 150, z);
        for dx in -3..=0 {
            g.world.set_block(ledge + IVec3::new(dx, -1, 0), Block::STONE);
        }
        g.world.set_block(ledge, Block::STONE);
        g.world.set_block(ledge + IVec3::Y, Block::STONE);
        let feet = ledge.as_dvec3() + DVec3::new(-kind.shape().half_width - 0.1, 0.0, 0.5);
        g.entities.spawn(kind, feet);
        let m = g.entities.mobs.last_mut().unwrap();
        m.persistent = true;
        m.on_ground = true;
        m.vel = DVec3::new(6.0, -1.568, 0.0);
        let target = format!("@e[type={},limit=1]", kind.name());
        g.ok(&format!("attribute {target} step_height modifier add test:step 1 add_value"));
    }
    for (kind, z) in [(MobKind::Frog, 12), (MobKind::Wolf, 16)] {
        let cell = IVec3::new(13, 150, z);
        g.world.set_block(cell - IVec3::Y, Block::STONE);
        g.entities.spawn(kind, cell.as_dvec3() + DVec3::new(0.5, 0.25, 0.5));
        let m = g.entities.mobs.last_mut().unwrap();
        m.persistent = true;
        m.on_ground = false;
        m.vel.y = -10.0;
        m.restore_fall_distance(10.0);
        let target = format!("@e[type={},limit=1]", kind.name());
        g.ok(&format!("attribute {target} safe_fall_distance base set 7"));
        g.ok(&format!("attribute {target} fall_damage_multiplier base set 2"));
    }
    let mut back = Entities::new(3);
    back.load_nether_mobs(&g.entities.nether_mobs_to_string());
    let ctx = Ctx {
        players: vec![],
        daylight: 0.0,
        spawn_light: SpawnLight::NIGHT,
        spawning: false,
        raining: false,
        dimension: g.dimension,
    };
    back.update(0.05, &g.world, &ctx);
    assert_eq!(back.mobs.len(), 4);
    for m in &back.mobs {
        match m.kind {
            MobKind::Ravager | MobKind::CopperGolem => assert_eq!(m.pos.y, 152.0, "{:?}", m.kind),
            // floor((10.25 - 7) * 2) = 6. A frog then takes five less.
            MobKind::Frog => assert_eq!(m.health, m.max_health() - 1.0),
            MobKind::Wolf => assert_eq!(m.health, m.max_health() - 6.0),
            _ => unreachable!(),
        }
    }
}

/// DEF-03: `/compute` as the 26.3 jar's `ComputeCommand` defines it:
/// `default`, `block` and `entity` contexts, `float <provider> [scale]`
/// floored, `integer <provider>`, a data pack's provider by id, and
/// Java's messages, the "rounded" one comparing the unscaled value.
#[test]
fn compute_evaluates_number_providers() {
    let _held = lock();
    let world = world_dir("command-leftovers", "compute");
    pack(
        &world,
        "p",
        &[
            ("data/demo/context_float_provider/half.json", r#"{"type":"minecraft:constant","value":0.5}"#),
            ("data/minecraft/context_int_provider/cooking/normal_burn_time_reduction_factor.json", "4"),
            (
                "data/demo/context_int_provider/by_target.json",
                r#"{"type":"score","target":"target_entity","score":"points"}"#,
            ),
            (
                "data/demo/tags/context_int_provider/terms.json",
                r#"{"values":["brewing/uses_default","demo:by_target"]}"#,
            ),
            ("data/demo/context_int_provider/total.json", r##"{"type":"add","inputs":"#demo:terms"}"##),
            ("data/demo/tags/context_float_provider/terms.json", r#"{"values":["brewing/speed_default","demo:half"]}"#),
        ],
    );
    let mut g = Game::new().with_packs(install(&world));
    assert_eq!(g.ok("compute default float 3"), "Number provider returned value 3");
    assert_eq!(g.run("compute default float 3").feedback.len(), 1);
    assert_eq!(g.ok("compute default float 2.5 2"), "Number provider returned value 2.5 (rounded to 5)");
    assert_eq!(g.ok("compute default float 3 2"), "Number provider returned value 3.0 (rounded to 6)");
    assert_eq!(
        g.ok(r#"compute default integer {type:"minecraft:add",inputs:[2,{type:"minecraft:mul",inputs:[3,4]}]}"#),
        "Number provider returned value 14"
    );
    assert_eq!(g.ok("compute default float demo:half"), "demo:half returned value 0.5 (rounded to 0)");
    assert_eq!(
        g.ok("compute default integer brewing/uses_default"),
        "minecraft:brewing/uses_default returned value 20"
    );
    assert_eq!(g.ok("compute default integer cooking/time_coal"), "minecraft:cooking/time_coal returned value 400");
    assert_eq!(g.ok("compute default float cooking/speed_default"), "minecraft:cooking/speed_default returned value 1");
    assert_eq!(
        g.ok(r##"compute default float {type:"add",inputs:"#demo:terms"} 2"##),
        "Number provider returned value 1.5 (rounded to 3)"
    );
    assert_eq!(
        g.err(r#"compute default float {type:"minecraft:div",left:1,right:0}"#),
        "Number provider returned invalid value (Infinity)"
    );
    assert_eq!(
        g.err(r#"compute default integer {type:"minecraft:mul",inputs:[2147483647,2]}"#),
        "Number provider returned invalid value (integer overflow)"
    );
    for provider in [r#"{type:"uniform",min:-2147483648,max:2147483647}"#, r#"{type:"binomial",n:2147483647,p:0.5}"#] {
        assert_eq!(
            g.err(&format!("compute default integer {provider}")),
            "Number provider returned invalid value (integer overflow)"
        );
    }
    assert_eq!(
        g.err("compute default float demo:missing"),
        "Can't find element 'demo:missing' of type 'minecraft:context_float_provider'"
    );
    // The block context (`LootContextSources`): the origin stays the
    // source's position, which a location check reads.
    g.world.set_block(IVec3::new(8, 149, 8), Block::STONE);
    let stone = r#"{type:"minecraft:conditional",condition:{type:"minecraft:location_check",predicate:{block:{blocks:"minecraft:stone"}}},on_true:7,on_false:1}"#;
    let at = |y: i32| format!("execute positioned 8 {y} 8 run compute block 8 149 8 integer {stone}");
    assert_eq!(g.ok(&at(149)), "Number provider returned value 7");
    assert_eq!(g.ok(&at(148)), "Number provider returned value 1");
    assert!(g.err("compute block 8 149 9000 integer 1").contains("not loaded"));
    // The entity context reads the target's score.
    g.ok("scoreboard objectives add points dummy");
    g.ok("scoreboard players set Bo points 9");
    let score = r#"{type:"minecraft:score",target:"target_entity",score:"points"}"#;
    assert_eq!(g.ok(&format!("compute entity Bo integer {score}")), "Number provider returned value 9");
    assert_eq!(g.ok("compute entity Bo integer demo:total"), "demo:total returned value 29");
    let invalid = "Argument validation failed, see log file for details";
    assert_eq!(g.err("compute default integer demo:total"), invalid);
    assert_eq!(g.err(&format!("compute block 8 149 8 integer {score}")), invalid);
    assert_eq!(g.err(r#"compute default float {type:"enchantment_level",amount:4}"#), invalid);
    // The block test can never succeed with no block state. The unused
    // branch is not required to provide the target parameter.
    let choice =
        format!(r#"{{type:"conditional",condition:{{type:"match_block",blocks:"stone"}},on_true:{score},on_false:6}}"#);
    assert_eq!(g.ok(&format!("compute default integer {choice}")), "Number provider returned value 6");
    assert_eq!(g.err(&format!("compute block 8 149 8 integer {choice}")), invalid);
    g.level = PermissionLevel::Moderators;
    assert!(g.err("compute default float 3").contains("Unknown or incomplete command"));
    let _ = std::fs::remove_dir_all(&world);
}

/// DEF-03: `/swing` as the 26.3 jar's `SwingCommand` defines it.
#[test]
fn swing_swings_living_targets() {
    use voxelcraft::commands::swing::Animation;
    let mut g = Game::new();
    assert_eq!(g.ok("swing"), "Made Ada swing an arm");
    assert_eq!(g.outputs, [Output::Swing(PlayerId::HOST, false, Animation::Whack, 6)]);
    assert_eq!(g.ok("swing @a"), "Made 2 entities swing their arms");
    assert_eq!(g.run("swing @a").errors.len(), 0);
    g.ok("swing Bo offhand stab 2s");
    assert_eq!(g.outputs, [Output::Swing(PlayerId(1), true, Animation::Stab, 40)]);
    assert_eq!(g.err("swing @s mainhand flail"), "Unknown swing animation type: flail");
    assert!(g.err("swing @s mainhand whack 0").contains("must not be less than 1"));
    g.entities.spawn(voxelcraft::entity::MobKind::Zombie, FEET + DVec3::Z * 3.0);
    assert!(!g.entities.mobs[0].swing.swinging());
    assert_eq!(g.ok("swing @e[type=minecraft:zombie]"), "Made Zombie swing an arm");
    assert!(g.entities.mobs[0].swing.swinging());
    g.entities.drop_reward(Stack::new(item("dirt"), 1), FEET + DVec3::new(0.0, 0.3, 5.0), DVec3::ZERO, PlayerId::HOST);
    assert_eq!(g.err("swing @e[type=minecraft:item]"), "No living entities were found to swing");
}

/// DEF-03: `/spectate` watches an item (and any other entity) and the view
/// is from its eyes; a mob's eye height is its own, not a player's.
#[test]
fn spectate_watches_items_from_their_eyes() {
    let mut g = Game::new();
    g.players[0].1.mode = voxelcraft::rules::GameMode::Spectator;
    g.entities.drop_reward(Stack::new(item("dirt"), 1), FEET + DVec3::new(0.0, 0.3, 5.0), DVec3::ZERO, PlayerId::HOST);
    assert!(g.ok("spectate @e[type=minecraft:item,limit=1]").starts_with("Now spectating "));
    let item_at = g.entities.items[0].pos;
    let (ada, world, entities) = (&mut g.players[0].1, &g.world, &g.entities);
    ada.follow_camera(world, entities, |_| None, false);
    assert_eq!(ada.player.pos, item_at);
    assert!(ada.player.eye_height() < 0.5, "an item's eyes are near the ground");
    // A zombie's eyes (1.74) are its own.
    g.entities.spawn(voxelcraft::entity::MobKind::Zombie, FEET + DVec3::X * 3.0);
    g.ok("spectate @e[type=minecraft:zombie,limit=1]");
    let (ada, world, entities) = (&mut g.players[0].1, &g.world, &g.entities);
    ada.follow_camera(world, entities, |_| None, false);
    assert!((ada.player.eye_height() - 1.74).abs() < 1e-6, "{}", ada.player.eye_height());
    // Ending it gives the player their own eyes back.
    g.ok("spectate");
    let (ada, world, entities) = (&mut g.players[0].1, &g.world, &g.entities);
    ada.follow_camera(world, entities, |_| None, false);
    assert!((ada.player.eye_height() - 1.62).abs() < 1e-6);
}

/// v1.8 integration: a watched arrow keeps no UUID, and its place in the
/// list moves when an earlier arrow goes; the camera stays on the arrow it
/// was given, and lets go when that arrow is gone.
#[test]
fn spectate_stays_on_its_arrow_when_an_earlier_one_goes() {
    let mut g = Game::new();
    g.players[0].1.mode = voxelcraft::rules::GameMode::Spectator;
    g.entities.shoot_arrow(FEET + DVec3::new(2.0, 1.0, 0.0), DVec3::X, 1.0, true);
    g.entities.shoot_arrow(FEET + DVec3::new(0.0, 1.0, 9.0), DVec3::Z, 1.0, true);
    assert!(g.ok("spectate @e[type=minecraft:arrow,sort=furthest,limit=1]").starts_with("Now spectating "));
    let far = g.entities.arrows[1].pos;
    g.entities.arrows.remove(0);
    let (ada, world, entities) = (&mut g.players[0].1, &g.world, &g.entities);
    ada.follow_camera(world, entities, |_| None, false);
    assert_eq!(ada.player.pos, far);
    assert!(ada.camera.is_some());
    g.entities.arrows.clear();
    g.entities.shoot_arrow(FEET + DVec3::new(2.0, 1.0, 0.0), DVec3::X, 1.0, true);
    let (ada, world, entities) = (&mut g.players[0].1, &g.world, &g.entities);
    ada.follow_camera(world, entities, |_| None, false);
    assert!(ada.camera.is_none(), "another arrow in its place is not it");
}

/// DEF-03: item predicates with component tests (`ComponentPredicateParser`)
/// in `execute if items` and `/clear`.
#[test]
fn item_predicates_test_components() {
    let mut g = Game::new();
    g.ok("give Ada dirt 20");
    g.ok("give Ada diamond_sword");
    g.ok("give Ada iron_pickaxe");
    let inventory = &mut g.players[0].1.inventory;
    let sword = (0..36).find(|&i| inventory.get(i).is_some_and(|s| s.item == item("diamond_sword"))).unwrap();
    let stack = inventory.slot_mut(sword).as_mut().unwrap();
    stack.damage = 10;
    stack.enchants.set(voxelcraft::enchant::Enchantment::Sharpness, 3);
    let count = |g: &mut Game, test: &str| {
        let reply = g.run(&format!("execute if items entity Ada container.* {test}"));
        assert!(reply.errors.iter().all(|e| e.starts_with("Test failed")), "{test}: {reply:?}");
        reply.feedback.first().and_then(|l| l.strip_prefix("Test passed. Count: ")).map_or(0, |n| n.parse().unwrap())
    };
    // `count`: a pseudo-component (`=`) and pseudo-predicate (`~`).
    assert_eq!(count(&mut g, "dirt[count=20]"), 20);
    assert_eq!(count(&mut g, "dirt[count=19]"), 0);
    assert_eq!(count(&mut g, "dirt[count~{min:10}]"), 20);
    assert_eq!(count(&mut g, "*[count~{max:1}]"), 2);
    // Presence, exact values and the durability defaults of a damageable item.
    assert_eq!(count(&mut g, "*[damage]"), 2);
    assert_eq!(count(&mut g, "*[!damage]"), 20);
    assert_eq!(count(&mut g, "*[max_stack_size=64]"), 20);
    assert_eq!(count(&mut g, "*[max_damage=1561]"), 1);
    assert_eq!(count(&mut g, "*[damage=10]"), 1);
    assert_eq!(count(&mut g, "*[damage~{}]"), 2, "a component's `~` tests the damage predicate");
    assert_eq!(count(&mut g, "*[damage~{damage:{min:5}}]"), 1);
    assert_eq!(count(&mut g, "*[damage~{durability:{min:300,max:1551}}]"), 1);
    assert_eq!(count(&mut g, "*[item_name]"), 22, "every item has an item_name");
    assert_eq!(count(&mut g, "*[food]"), 0);
    assert_eq!(count(&mut g, "*[food~{}]"), 0, "`~` on a plain component tests for it");
    // Enchantments, with `!` and `|` and `,`.
    let sharp = r#"enchantments~[{enchantments:"minecraft:sharpness",levels:{min:3}}]"#;
    assert_eq!(count(&mut g, &format!("*[{sharp}]")), 1);
    assert_eq!(count(&mut g, &format!("*[!{sharp}]")), 21);
    assert_eq!(count(&mut g, &format!("*[{sharp}|count=20]")), 21);
    assert_eq!(count(&mut g, &format!("*[{sharp}|count=20,damage]")), 1);
    assert_eq!(count(&mut g, &format!("#minecraft:swords[{sharp}]")), 1);
    assert_eq!(count(&mut g, "*[enchantments={}]"), 21, "an item's default enchantments are empty");
    assert_eq!(count(&mut g, "*[custom_data~{a:1b}]"), 0);
    assert_eq!(count(&mut g, "dirt[]"), 20);
    // Java's errors.
    assert!(
        g.err("execute if items entity Ada container.* dirt[foo=1]").contains("Unknown item component 'minecraft:foo'")
    );
    assert!(
        g.err("execute if items entity Ada container.* dirt[foo~1]").contains("Unknown item predicate 'minecraft:foo'")
    );
    assert!(
        g.err("execute if items entity Ada container.* dirt[foo]").contains("Unknown item component 'minecraft:foo'")
    );
    assert!(
        g.err("execute if items entity Ada container.* dirt[damage~{damage:\"x\"}]")
            .contains("Malformed 'minecraft:damage' predicate")
    );
    assert!(
        g.err("execute if items entity Ada container.* dirt[count=1.5]")
            .contains("Malformed 'minecraft:count' component")
    );
    assert!(g.err("execute if items entity Ada container.* dirt[count=1").contains("Expected ']'"));
    // `/clear` takes the same predicates.
    g.ok("clear Ada dirt[count~{min:20}] 5");
    assert_eq!(count(&mut g, "dirt"), 15);
    g.ok(&format!("clear Ada *[{sharp}]"));
    assert_eq!(count(&mut g, "diamond_sword"), 0);
    assert_eq!(count(&mut g, "iron_pickaxe[damage=0]"), 1);
}

/// DEF-03: `/forceload query` with nothing forced reports its failure
/// (`sendFailure`) but doesn't throw, so it succeeds with 0.
#[test]
fn forceload_query_succeeds_with_nothing_forced() {
    let mut g = Game::new();
    let reply = g.run("forceload query");
    assert_eq!(reply.errors, ["No force loaded chunks were found in minecraft:overworld"]);
    g.ok("scoreboard objectives add t dummy");
    g.run("execute store success score Ada t run forceload query");
    assert_eq!(g.ok("scoreboard players get Ada t"), "Ada has 1 [t]");
    g.run("execute store result score Ada t run forceload query");
    assert_eq!(g.ok("scoreboard players get Ada t"), "Ada has 0 [t]");
    // A chunk that isn't forced still throws.
    g.run("execute store success score Ada t run forceload query 0 0");
    assert_eq!(g.ok("scoreboard players get Ada t"), "Ada has 0 [t]");
}

/// An original test template's file: `palettes` of `(id, properties)`,
/// `blocks` of `(x, y, z, state, nbt)` and `entities` of `(pos, nbt)`.
#[allow(clippy::type_complexity)]
fn template(
    size: [i32; 3],
    palettes: &[&[(&str, &[(&str, &str)])]],
    blocks: &[([i32; 3], i32, Option<&str>)],
    entities: &[([f64; 3], &str)],
) -> Vec<u8> {
    use voxelcraft::nbt::{Compound, Tag};
    let ints = |v: [i32; 3]| Tag::List(v.iter().map(|&n| Tag::Int(n)).collect());
    let snbt = |s: &str| match voxelcraft::nbt::parse(s).unwrap() {
        Tag::Compound(c) => c,
        _ => panic!("{s}"),
    };
    let palette = |p: &[(&str, &[(&str, &str)])]| {
        Tag::List(
            p.iter()
                .map(|(name, props)| {
                    let mut c = Compound::new();
                    c.put("Name", Tag::string(*name));
                    if !props.is_empty() {
                        let mut ps = Compound::new();
                        for (k, v) in props.iter() {
                            ps.put(*k, Tag::string(*v));
                        }
                        c.put("Properties", Tag::Compound(ps));
                    }
                    Tag::Compound(c)
                })
                .collect(),
        )
    };
    let mut root = Compound::new();
    root.put("DataVersion", Tag::Int(4600));
    root.put("size", ints(size));
    if let [one] = palettes {
        root.put("palette", palette(one));
    } else {
        root.put("palettes", Tag::List(palettes.iter().map(|p| palette(p)).collect()));
    }
    let blocks = blocks.iter().map(|(pos, state, nbt)| {
        let mut b = Compound::new();
        b.put("pos", ints(*pos));
        b.put("state", Tag::Int(*state));
        if let Some(nbt) = nbt {
            b.put("nbt", Tag::Compound(snbt(nbt)));
        }
        Tag::Compound(b)
    });
    root.put("blocks", Tag::List(blocks.collect()));
    let entities = entities.iter().map(|(pos, nbt)| {
        let mut e = Compound::new();
        e.put("pos", Tag::List(pos.iter().map(|&n| Tag::Double(n)).collect()));
        e.put("blockPos", ints(pos.map(|n| n.floor() as i32)));
        e.put("nbt", Tag::Compound(snbt(nbt)));
        Tag::Compound(e)
    });
    root.put("entities", Tag::List(entities.collect()));
    voxelcraft::nbt::binary::write_compressed(&root)
}

#[test]
fn template_lecterns_resolve_before_the_next_command() {
    let _held = lock();
    let world = world_dir("command-leftovers", "template-lectern");
    pack(&world, "p", &[]);
    let structure = world.join("datapacks/p/data/demo/structure");
    std::fs::create_dir_all(&structure).unwrap();
    let nbt = r#"{id:"minecraft:lectern",Book:{id:"minecraft:written_book",count:1,components:{
        "minecraft:written_book_content":{title:"Book",author:"Ada",pages:[{selector:"@a"}]}}}}"#;
    let t =
        template([1, 1, 1], &[&[("minecraft:lectern", &[("has_book", "true")])]], &[([0, 0, 0], 0, Some(nbt))], &[]);
    std::fs::write(structure.join("lectern.nbt"), t).unwrap();
    let mut game = Game::new().with_packs(install(&world));
    game.ok("place template demo:lectern 4 150 4");
    let l = game.world.lectern_at(IVec3::new(4, 150, 4)).unwrap();
    let book = voxelcraft::content::books::written(&l.book).unwrap();
    assert!(book.resolved);
    assert_eq!(voxelcraft::text::read_styled_line(&book.pages[0]).unwrap().as_str(), "Ada, Bo");
    assert!(game.world.take_loaded_books().is_empty());
    let _ = std::fs::remove_dir_all(world);
}

/// DEF-03: `/place template` places a data pack's template as
/// `StructureTemplate.placeInWorld` does: turned and mirrored, with
/// `BlockRotProcessor`'s integrity, block entity data and its mobs. The
/// integrity and palette draws were checked against `java.util.Random`
/// (Java's `LegacyRandomSource`) and `Mth.getSeed` run on Java 25.
#[test]
fn place_template_places_a_packs_template() {
    let _held = lock();
    let world = world_dir("command-leftovers", "template");
    pack(&world, "p", &[]);
    let structure = world.join("datapacks/p/data/demo/structure");
    std::fs::create_dir_all(&structure).unwrap();
    let hut = template(
        [3, 2, 2],
        &[&[
            ("minecraft:stone", &[]),
            (
                "minecraft:oak_stairs",
                &[("facing", "north"), ("half", "bottom"), ("shape", "straight"), ("waterlogged", "false")],
            ),
            ("minecraft:oak_log", &[("axis", "x")]),
            ("minecraft:chest", &[("facing", "north"), ("type", "single"), ("waterlogged", "false")]),
        ]],
        &[
            ([0, 0, 0], 0, None),
            ([1, 0, 0], 1, None),
            ([2, 0, 0], 2, None),
            ([0, 1, 0], 0, None),
            ([0, 0, 1], 3, Some(r#"{id:"minecraft:chest",Items:[{Slot:0b,id:"minecraft:diamond",count:3}]}"#)),
        ],
        &[([1.5, 0.0, 1.5], r#"{id:"minecraft:pig",Rotation:[90f,0f]}"#)],
    );
    std::fs::write(structure.join("hut.nbt"), hut).unwrap();
    let pick =
        template([1, 1, 1], &[&[("minecraft:stone", &[])], &[("minecraft:dirt", &[])]], &[([0, 0, 0], 0, None)], &[]);
    std::fs::write(structure.join("pick.nbt"), pick).unwrap();
    std::fs::write(structure.join("empty.nbt"), template([0, 0, 0], &[&[]], &[], &[])).unwrap();
    std::fs::write(structure.join("broken.nbt"), b"not a template").unwrap();
    let mut g = Game::new().with_packs(install(&world));
    let is = |g: &mut Game, p: [i32; 3], state: &str| {
        let reply = g.run(&format!("execute if block {} {} {} {state}", p[0], p[1], p[2]));
        reply.errors.is_empty()
    };
    // As saved.
    assert_eq!(g.ok("place template demo:hut 4 150 4"), "Loaded template \"demo:hut\" at 4, 150, 4");
    assert!(is(&mut g, [4, 150, 4], "stone"));
    assert!(is(&mut g, [5, 150, 4], "oak_stairs[facing=north,half=bottom]"));
    assert!(is(&mut g, [6, 150, 4], "oak_log[axis=x]"));
    assert!(is(&mut g, [4, 151, 4], "stone"));
    assert!(is(&mut g, [4, 150, 5], "chest[facing=north]"));
    assert_eq!(g.ok("execute if items block 4 150 5 container.0 diamond"), "Test passed. Count: 3");
    let pigs = |g: &Game| {
        g.entities.mobs.iter().filter(|m| m.kind == voxelcraft::entity::MobKind::Pig).map(|m| m.pos).collect::<Vec<_>>()
    };
    assert_eq!(pigs(&g), [DVec3::new(5.5, 150.0, 5.5)]);
    // A quarter turn clockwise: (x, z) to (-z, x), and every facing turns.
    g.ok("place template demo:hut 12 150 12 clockwise_90");
    assert!(is(&mut g, [12, 150, 12], "stone"));
    assert!(is(&mut g, [12, 150, 13], "oak_stairs[facing=east]"));
    assert!(is(&mut g, [12, 150, 14], "oak_log[axis=z]"));
    assert!(is(&mut g, [11, 150, 12], "chest[facing=east]"));
    assert_eq!(pigs(&g)[1], DVec3::new(11.5, 150.0, 13.5));
    // Mirrored left to right: z to -z, and a facing across the mirror turns round.
    g.ok("place template demo:hut 20 150 4 none left_right");
    assert!(is(&mut g, [21, 150, 4], "oak_stairs[facing=south]"));
    assert!(is(&mut g, [20, 150, 3], "chest[facing=south]"));
    assert!(is(&mut g, [22, 150, 4], "oak_log[axis=x]"));
    // Integrity 0.5, seed 7: Java's draws keep the third block on, not
    // the first two (both stone and the log are full blocks, placed first).
    g.ok("place template demo:hut 4 150 20 none none 0.5 7 strict");
    assert!(is(&mut g, [4, 150, 20], "air"));
    assert!(is(&mut g, [6, 150, 20], "air"));
    assert!(is(&mut g, [4, 151, 20], "stone"));
    assert!(is(&mut g, [5, 150, 20], "oak_stairs"));
    assert!(is(&mut g, [4, 150, 21], "chest"));
    // Two palettes: `Mth.getSeed` of the position picks one.
    g.ok("place template demo:pick 8 150 20");
    assert!(is(&mut g, [8, 150, 20], "dirt"));
    g.ok("place template demo:pick 20 150 8");
    assert!(is(&mut g, [20, 150, 8], "stone"));
    // Java's failures.
    assert_eq!(g.err("place template demo:missing 4 150 4"), "There is no template with ID \"demo:missing\"");
    assert_eq!(g.err("place template demo:broken 4 150 4"), "There is no template with ID \"demo:broken\"");
    assert_eq!(g.err("place template demo:empty 4 150 4"), "Failed to place template");
    assert_eq!(g.err("place template demo:hut 1000 150 1000"), "That position is not loaded");
    assert!(g.err("place template demo:hut 4 150 4 none none 1.0 0 false").contains("Incorrect argument"));
    let _ = std::fs::remove_dir_all(&world);
}

/// DEF-03: a changed `sweeping_damage_ratio` is what a sweep reads
/// (`1 + ratio * damage`), with the weapon's Sweeping Edge as a modifier.
#[test]
fn sweeping_damage_ratio_reaches_the_sweep() {
    let mut g = Game::new();
    g.ok("give Ada diamond_sword");
    let slot = g.players[0].1.inventory.slot_mut(0).as_mut().unwrap();
    slot.enchants.set(voxelcraft::enchant::Enchantment::SweepingEdge, 1);
    let sword = g.ada().inventory.get(0);
    assert!(sword.is_some_and(|s| s.item == item("diamond_sword")));
    assert_eq!(g.ada().sweep_ratio(sword), None, "unchanged: the enchantment's own rule");
    g.ok("attribute Ada minecraft:sweeping_damage_ratio base set 0.25");
    assert_eq!(g.ada().sweep_ratio(sword), Some(0.75));
    assert_eq!(g.ada().sweep_ratio(None), Some(0.25));
    assert_eq!(voxelcraft::knockback::sweep_damage_at(8.0, 0.75, 0.0, 1.0), 7.0);
}

/// v1.14: a data pack's template, block tag and predicate name the states the
/// release's tracks gave blocks, each as Java's names them: what hangs, lies,
/// stands open or grows, and a leaf with its distance.
#[test]
fn a_packs_template_tag_and_predicate_name_the_new_states() {
    let _held = lock();
    let world = world_dir("command-leftovers", "new-states");
    let open =
        r#"{"type":"location_check","predicate":{"block":{"blocks":"minecraft:barrel","state":{"open":"true"}}}}"#;
    let tag = r#"{"values":["minecraft:barrel","minecraft:wall_torch","minecraft:deepslate"]}"#;
    pack(&world, "p", &[("data/demo/predicate/open.json", open), ("data/demo/tags/block/new.json", tag)]);
    let structure = world.join("datapacks/p/data/demo/structure");
    std::fs::create_dir_all(&structure).unwrap();
    // A state, and what it is after a quarter turn clockwise and mirrored left
    // to right (north is south).
    let states: [(&str, &str, &str, &str); 12] = [
        ("barrel", "facing=north,open=true", "facing=east,open=true", "facing=south,open=true"),
        ("barrel", "facing=down,open=false", "facing=down,open=false", "facing=down,open=false"),
        ("deepslate", "axis=x", "axis=z", "axis=x"),
        ("muddy_mangrove_roots", "axis=z", "axis=x", "axis=z"),
        ("wall_torch", "facing=north", "facing=east", "facing=south"),
        ("redstone_wall_torch", "facing=west,lit=false", "facing=north,lit=false", "facing=west,lit=false"),
        ("pink_petals", "facing=north,flower_amount=3", "facing=east,flower_amount=3", "facing=south,flower_amount=3"),
        ("wildflowers", "facing=east,flower_amount=2", "facing=south,flower_amount=2", "facing=east,flower_amount=2"),
        (
            "leaf_litter",
            "facing=south,segment_amount=1",
            "facing=west,segment_amount=1",
            "facing=north,segment_amount=1",
        ),
        ("oak_leaves", "distance=7,persistent=false", "distance=7,persistent=false", "distance=7,persistent=false"),
        ("oak_leaves", "distance=3,persistent=false", "distance=6,persistent=false", "distance=6,persistent=false"),
        ("oak_leaves", "distance=2,persistent=true", "persistent=true", "persistent=true"),
    ];
    let props = states.map(|s| s.1.split(',').map(|p| p.split_once('=').unwrap()).collect::<Vec<_>>());
    let ids = states.map(|s| format!("minecraft:{}", s.0));
    let palette: Vec<(&str, &[(&str, &str)])> = ids.iter().zip(&props).map(|(id, p)| (id.as_str(), &p[..])).collect();
    let blocks: Vec<_> = (0..states.len() as i32).map(|i| ([i, 0, 0], i, None)).collect();
    let row = template([states.len() as i32, 1, 1], &[&palette], &blocks, &[]);
    std::fs::write(structure.join("row.nbt"), row).unwrap();
    let mut g = Game::new().with_packs(install(&world));
    let is = |g: &mut Game, p: [i32; 3], state: &str| {
        let reply = g.run(&format!("execute if block {} {} {} {state}", p[0], p[1], p[2]));
        reply.errors.is_empty()
    };
    g.ok("place template demo:row 0 150 0 none none 1.0 0 strict");
    g.ok("place template demo:row 15 150 0 clockwise_90 none 1.0 0 strict");
    g.ok("place template demo:row 0 150 14 none left_right 1.0 0 strict");
    for (i, (id, saved, turned, mirrored)) in states.into_iter().enumerate() {
        let i = i as i32;
        let placed = if id == "oak_leaves" { mirrored } else { saved };
        for (p, state) in [([i, 150, 0], placed), ([15, 150, i], turned), ([i, 150, 14], mirrored)] {
            let got = g.world.get_block(IVec3::from(p)).map(voxelcraft::commands::blocks::properties);
            assert!(is(&mut g, p, &format!("{id}[{state}]")), "{id}[{state}] at {p:?}: {got:?}");
            let tagged = matches!(id, "barrel" | "wall_torch" | "deepslate");
            assert_eq!(is(&mut g, p, "#demo:new"), tagged, "{id}");
            let [x, y, z] = p;
            let reply = g.run(&format!("execute positioned {x} {y} {z} if predicate demo:open"));
            assert_eq!(reply.errors.is_empty(), state.contains("open=true"), "{id}[{state}]");
        }
    }
    let _ = std::fs::remove_dir_all(&world);
}

/// v1.14 leftovers, second review: `ServerPlayer.setCamera(null)`, by
/// `/spectate` without a target and by `/tp` (`teleportTo`'s `resetCamera`):
/// the eyes and the look are the player's own at once.
#[test]
fn a_view_ended_by_command_leaves_nothing_of_it() {
    let mut g = Game::new();
    g.players[0].1.mode = voxelcraft::rules::GameMode::Spectator;
    g.entities.spawn(voxelcraft::entity::MobKind::Zombie, FEET + DVec3::X * 3.0);
    for command in ["spectate", "tp @s ~ ~5 ~"] {
        g.ok("spectate @e[type=minecraft:zombie,limit=1]");
        let (ada, world, entities) = (&mut g.players[0].1, &g.world, &g.entities);
        ada.follow_camera(world, entities, |_| None, false);
        assert!(ada.player.spectated_eye.is_some() && ada.player.spectated_from.is_some());
        g.ok(command);
        let ada = &g.players[0].1;
        assert!(ada.camera.is_none(), "{command}");
        assert_eq!((ada.player.spectated_eye, ada.player.spectated_from), (None, None), "{command}");
        assert_eq!(ada.player.view_forward(0.0), ada.player.forward());
    }
}
