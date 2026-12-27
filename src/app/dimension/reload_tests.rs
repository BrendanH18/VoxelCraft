//! What a dimension holds as the world closes is there when it opens
//! again. The Overworld's state shares the root level file with the player's
//! and passes [`DIMENSION_KEYS`] on its way back; the other dimensions'
//! level files are read whole.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use voxelcraft::mods::Installed;

use super::*;
use crate::app::mods::tests::Folder;
use crate::app::server::tests::test_config;
use crate::app::startup::WorldData;
use crate::entity::saved_projectiles;
use crate::inventory::{Stack, stack_to_string};

/// The keys of what flies or burns, each written only when there is one.
fn keys() -> impl Iterator<Item = &'static str> {
    saved_projectiles::KEYS.into_iter().chain(["shulker_bullets", "dragon_fireballs"])
}

/// One of each round `at`, a potion and an arrow with contents of their own
/// (v1.14) among them.
fn in_flight(game: &mut Game, at: DVec3) -> BTreeMap<String, String> {
    let stack = |item: &str, own: &str| {
        stack_to_string(Some(voxelcraft::agent::item_argument::parse(&format!("{item}[{own}]")).unwrap()))
    };
    let contents = r#"potion_contents={potion:"minecraft:swiftness",custom_color:255}"#;
    let rocket = stack_to_string(Some(Stack::new(voxelcraft::content::fireworks::FIREWORK_ROCKET, 1)));
    let p = |x: f64| json!([at.x + x, at.y, at.z]);
    let texts = [
        json!([
            {"pos": p(0.0), "motion": [0.1, 0.2, 0.0], "age": 1.0},
            {"pos": p(0.5), "potion": "swiftness", "item": stack("tipped_arrow", contents)},
        ]),
        json!([{"pos": p(1.0), "kind": 0, "motion": [0.0, 0.5, 0.0]}]),
        json!([{"pos": p(1.5), "potion": "swiftness", "item": stack("splash_potion", contents)}]),
        json!([{"pos": p(2.0), "item": rocket, "lifetime": 90}]),
        json!([{"pos": p(2.5), "dir": [1.0, 0.0, 0.0], "large": true}]),
        json!([{"pos": p(3.0), "fuse": 3.0}]),
        json!([{"pos": p(3.5), "motion": [0.0, 0.1, 0.0]}]),
        json!([{"pos": p(3.75), "owner": null, "identity": {"tags": "unowned"}}]),
        json!([{"pos": p(3.875), "warmup": 240, "yaw": 1.25}]),
        json!([{"pos": p(4.0), "steps": 9}]),
        json!([[at.x, at.y + 4.0, at.z, 0.1, 0.0, 0.0, 1.0, 0.0, 0.0, 3]]),
    ];
    let props = keys().map(str::to_string).zip(texts.map(|t| t.to_string())).collect();
    game.mobs.entities.load_props(&props);
    let saved = flying(game);
    assert_eq!(saved.len(), keys().count(), "{saved:?}");
    for key in ["arrows", "thrown_potions"] {
        assert_eq!(saved[key].matches("\"item\":").count(), 1, "{}", saved[key]);
    }
    saved
}

fn flying(game: &mut Game) -> BTreeMap<String, String> {
    let mut props = game.dimension_props();
    props.retain(|k, _| keys().any(|key| key == k));
    props
}

/// Waits for the chunk at `at`, with the game standing still.
pub(super) fn load(game: &mut Game, at: DVec3) {
    let until = Instant::now() + Duration::from_secs(60);
    while game.world.get_block(at.floor().as_ivec3()).is_none() {
        assert!(Instant::now() < until, "the chunk loads");
        game.world.set_player_centers(&[at]);
        game.world.update_background();
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn the_end_boss_keeps_its_position_heading_and_phase_across_a_world_restart() {
    use crate::entity::dragon::{Blow, Hit, Part, Phase};

    let f = Folder::new("end-boss");
    let open = || {
        let args = ["--screenshot", "unused.png", "--seed", "42", "--dimension", "end"];
        let args = crate::parse_args_from(args.map(String::from)).unwrap();
        let installed = Arc::new(Installed::none());
        let storage = Storage::new(f.0.join("world"));
        let level = crate::app::read_level(&storage, false).unwrap();
        let data = WorldData::open(&storage, level, None, &installed).unwrap();
        Game::start(f.shell(installed, true), &args, &f.0, "world", None, data)
    };
    let mut game = open();
    let fight = game.mobs.entities.fight.as_mut().unwrap();
    let dragon = fight.dragon.as_mut().unwrap();
    let pos = DVec3::new(0.375, 67.8125, -0.125);
    let yaw = -90.0;
    dragon.pos = pos;
    dragon.yaw = yaw;
    dragon.phase = Phase::SittingScanning;
    let head = Hit::Dragon(Part::Head);
    assert!(fight.strike(head, Blow::melee(35.0)));
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);

    let mut game = open();
    let fight = game.mobs.entities.fight.as_mut().unwrap();
    let dragon = fight.dragon.as_ref().unwrap();
    assert_eq!((dragon.pos, dragon.yaw, dragon.phase), (pos, yaw, Phase::SittingScanning));
    assert_eq!((dragon.previous_pos, dragon.previous_yaw), (pos, yaw));
    assert_eq!(dragon.latency(63), (yaw, pos.y));
    assert_eq!(dragon.health, 165.0);
    // Its lowered head is hittable before the first tick. The next blow
    // crosses the 50 damage threshold for taking off.
    let hit = fight.hit_at(pos + DVec3::new(-6.5, -0.5, 0.0)).unwrap();
    assert_eq!(hit, head);
    assert!(fight.strike(hit, Blow::melee(16.0)));
    assert_eq!(fight.dragon.as_ref().unwrap().phase, Phase::Takeoff);
}

#[test]
fn display_entities_survive_a_world_restart_and_saving_in_another_dimension() {
    let f = Folder::new("map-entities");
    let open = || {
        let args = ["--screenshot", "unused.png", "--seed", "42", "--world-type", "flat", "--allow-commands"];
        let args = crate::parse_args_from(args.map(String::from)).unwrap();
        let installed = Arc::new(Installed::none());
        let storage = Storage::new(f.0.join("world"));
        let level = crate::app::read_level(&storage, false).unwrap();
        let data = WorldData::open(&storage, level, None, &installed).unwrap();
        Game::start(f.shell(installed, true), &args, &f.0, "world", None, data)
    };
    let mut game = open();
    let at = game.session.player.pos;
    load(&mut game, at);
    for line in [
        "summon marker ~ ~ ~ {data:{stage:2},Tags:[start]}",
        "summon block_display ~ ~ ~ {block_state:'minecraft:stone'}",
        "summon item_display ~ ~ ~ {item:{id:'minecraft:diamond'}}",
        "summon text_display ~ ~ ~ {text:{text:'Enter',color:'gold'}}",
        "summon interaction ~ ~ ~ {height:2f,interaction:{player:[I;1,2,3,4],timestamp:93L}}",
    ] {
        game.run_console_command(line);
    }
    assert_eq!(game.mobs.entities.displays.len(), 5);
    let before = game.dimension_props()["displays"].clone();
    game.save();
    drop(game);
    let mut game = open();
    load(&mut game, at);
    assert_eq!(game.dimension_props()["displays"], before);
    assert!(game.switch_dimension(Dimension::Nether, Arrival::EndSpawn { vel: DVec3::ZERO }));
    assert!(game.mobs.entities.displays.is_empty());
    game.save();
    drop(game);
    let mut game = open();
    assert_eq!(game.dimension, Dimension::Nether);
    assert_eq!(game.overworld_props["displays"], before);
    assert!(game.switch_dimension(Dimension::Overworld, Arrival::EndSpawn { vel: DVec3::ZERO }));
    load(&mut game, at);
    game.mobs.entities.sync_chunk_entities(&mut game.world);
    assert_eq!(game.mobs.entities.displays.len(), 5);
    assert_eq!(game.dimension_props()["displays"], before);
}

#[test]
fn what_flies_or_burns_in_the_overworld_is_there_when_the_world_opens_again() {
    let f = Folder::new("in-flight");
    let open = || {
        let args = ["--screenshot", "unused.png", "--seed", "42", "--world-type", "flat"];
        let args = crate::parse_args_from(args.map(String::from)).unwrap();
        let installed = Arc::new(Installed::none());
        let storage = Storage::new(f.0.join("world"));
        let level = crate::app::read_level(&storage, false).unwrap();
        let data = WorldData::open(&storage, level, None, &installed).unwrap();
        Game::start(f.shell(installed, true), &args, &f.0, "world", None, data)
    };
    let mut game = open();
    let at = game.session.player.pos + DVec3::new(2.5, 6.0, 2.5);
    load(&mut game, at);
    let before = in_flight(&mut game, at);
    game.save();
    drop(game);
    let mut game = open();
    assert_eq!(flying(&mut game), before);

    // Closed and opened in the Nether, twice, with nobody in the Overworld.
    load(&mut game, at);
    assert!(game.switch_dimension(Dimension::Nether, Arrival::EndSpawn { vel: DVec3::ZERO }));
    for _ in 0..2 {
        game.save();
        drop(game);
        game = open();
        assert_eq!(game.dimension, Dimension::Nether);
        let mut there = game.overworld_props.clone();
        there.retain(|k, _| keys().any(|key| key == k));
        assert_eq!(there, before);
    }
}

#[test]
fn a_dedicated_server_keeps_what_flies_in_its_overworld_too() {
    let f = Folder::new("in-flight-server");
    let args = crate::parse_args_from(["--server".to_string()]).unwrap();
    let open = || {
        let mut config = test_config(&f.0);
        config.level_type = "flat".into();
        crate::app::server::open(&args, config).unwrap()
    };
    let mut game = open();
    let at = game.world_spawn.as_dvec3() + DVec3::new(2.5, 6.0, 2.5);
    game.run_console_command(&format!("forceload add {} {}", at.x as i32, at.z as i32));
    load(&mut game, at);
    let before = in_flight(&mut game, at);
    game.save();
    drop(game.lan.host.take());
    drop(game);
    // They wait for their chunk as the server starts.
    let mut game = open();
    load(&mut game, at);
    game.mobs.entities.sync_chunk_entities(&mut game.world);
    assert_eq!(flying(&mut game), before);
}

/// Each key the game writes for a dimension comes back with the Overworld.
/// `looted_chests` only ever names chests of the Nether, whose level file is
/// read whole.
#[test]
fn every_key_of_a_running_level_stays_with_its_dimension() {
    let f = Folder::new("dimension-keys");
    let args = crate::parse_args_from(["--screenshot", "unused.png", "--world-type", "flat"].map(String::from));
    let installed = Arc::new(Installed::none());
    let data = WorldData::open(&Storage::new(f.0.join("world")), None, None, &installed).unwrap();
    let mut game = Game::start(f.shell(installed, true), &args.unwrap(), &f.0, "world", None, data);
    let at = game.session.player.pos + DVec3::new(2.5, 6.0, 2.5);
    load(&mut game, at);
    in_flight(&mut game, at);
    let c = at.floor().as_ivec3();
    game.run_console_command("worldborder set 1000");
    game.run_console_command(&format!("forceload add {} {}", c.x, c.z));
    game.run_console_command(&format!("setblock {} {} {} command_block", c.x, c.y, c.z));
    game.run_console_command(&format!("fillbiome {0} {1} {2} {0} {1} {2} desert", c.x, c.y, c.z));
    let mut props = game.dimension_props();
    assert_eq!(props.remove("looted_chests").as_deref(), Some("[]"));
    for key in ["world_border", "forced_chunks", "command_blocks", "biome_edits", "region_chunks"] {
        assert!(props.contains_key(key), "{key}");
    }
    assert_eq!(dimension_props(&props), props);
}
