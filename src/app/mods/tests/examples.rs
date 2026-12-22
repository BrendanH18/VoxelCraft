//! v1.13 Track 12: the example mods of `sdk/examples`, compiled by
//! `scripts/build-mods.sh`, in real games. Without the script's folder
//! these tests are skipped.

use super::*;
use crate::entity::MobKind;
use crate::inventory::Stack;
use crate::item::Item;
use crate::world::block::Block;
use glam::{DVec3, IVec3};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use voxelcraft::rules::GameMode;

impl Folder {
    /// Installs an example. None, with a message, where none are built.
    pub(super) fn example(self, name: &str) -> Option<Folder> {
        self.built("", name)
    }

    /// Installs a mod of `sdk/checks`, which the script puts beside the
    /// examples.
    pub(super) fn check(self, name: &str) -> Option<Folder> {
        self.built("../checks", name)
    }

    fn built(self, beside: &str, name: &str) -> Option<Folder> {
        let named = std::env::var_os("VC_MOD_EXAMPLES").map(PathBuf::from);
        let default = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("sdk/target/mods");
        let from = named.clone().unwrap_or(default).join(beside).join(name);
        if !from.is_dir() {
            // CI names the folder, and then has to have them.
            assert!(named.is_none(), "{} isn't there", from.display());
            eprintln!("skipped: {} isn't there; scripts/build-mods.sh builds it", from.display());
            return None;
        }
        for entry in fs::read_dir(&from).unwrap() {
            let entry = entry.unwrap();
            let file = entry.file_name().into_string().unwrap();
            self.put(&format!("mods/{name}/{file}"), &fs::read(entry.path()).unwrap());
        }
        Some(self)
    }
}

/// What the mods of this process wrote to the log, with the thread that
/// ran them, since tests run beside each other.
pub(super) fn logged(id: &str) -> Vec<String> {
    type Lines = Mutex<Vec<(std::thread::ThreadId, String)>>;
    static LINES: Lines = Mutex::new(Vec::new());
    static SET: OnceLock<()> = OnceLock::new();
    struct Keep;
    impl log::Log for Keep {
        fn enabled(&self, about: &log::Metadata) -> bool {
            about.target() == "voxelcraft::mods" && about.level() <= log::Level::Info
        }
        fn log(&self, r: &log::Record) {
            if self.enabled(r.metadata()) {
                LINES.lock().unwrap().push((std::thread::current().id(), r.args().to_string()));
            }
        }
        fn flush(&self) {}
    }
    SET.get_or_init(|| {
        log::set_logger(&Keep).expect("no other test sets a logger");
        log::set_max_level(log::LevelFilter::Info);
    });
    let (me, start) = (std::thread::current().id(), format!("[{id}] "));
    let lines = LINES.lock().unwrap();
    lines.iter().filter(|(t, _)| *t == me).filter_map(|(_, l)| l.strip_prefix(&start)).map(Into::into).collect()
}

#[test]
fn rainy_day_rains_once_a_week_also_after_a_restart() {
    let Some(f) = Folder::new("rainy-day").example("rainy_day") else { return };
    assert_eq!(logged("rainy_day"), [""; 0]);
    let mut game = start_test_server(&f.0);
    let days = |game: &mut Game, day, ticks| {
        game.run_console_command("weather clear 1000000");
        (game.day_count, game.day_time) = (day, 0.25);
        for _ in 0..ticks {
            game.tick();
        }
        assert!(game.mods.server.is_running("rainy_day"));
        game.weather.raining
    };
    assert!(!days(&mut game, 5, 100));
    assert!(days(&mut game, 6, 100));
    assert!(!days(&mut game, 6, 100), "a player cleared the sky");
    assert!(game.stop_server());
    assert_eq!(f.text("world/mods/rainy_day.json"), r#"{"rain":{"count":1,"last":6}}"#);
    drop(game);

    let mut game = start_test_server(&f.0);
    assert!(!days(&mut game, 6, 100), "it knows that it rained");
    assert!(days(&mut game, 13, 100));
    assert!(game.stop_server());
    assert_eq!(logged("rainy_day"), ["day 7: rainy day number 1", "day 14: rainy day number 2"]);
}

#[test]
fn day_clock_tells_a_server_s_guests_and_the_host() {
    let Some(f) = Folder::new("day-clock").example("day_clock") else { return };
    assert_eq!(logged("day_clock"), [""; 0]);
    /// Plays on until the log has this many lines, then a little longer.
    #[track_caller]
    fn play(host: &mut Game, guest: &mut Option<Game>, lines: usize) -> Vec<String> {
        let until = Instant::now() + Duration::from_secs(20);
        let mut more = 30;
        while more > 0 {
            assert!(Instant::now() < until, "{:?}", logged("day_clock"));
            host.tick();
            host.poll_lan();
            host.poll_mods();
            host.tick_client_mods();
            if let Some(guest) = guest {
                guest.poll_lan();
                guest.tick_client_mods();
                assert!(guest.lan.lost.is_none(), "{:?}", guest.lan.lost);
            }
            more -= usize::from(logged("day_clock").len() >= lines);
            std::thread::sleep(Duration::from_millis(1));
        }
        logged("day_clock")
    }
    let rain = "weather rain 1000000";

    // A dedicated server has no client half of its own: the lines are the
    // guest's, who asked, and then was told of the rain.
    let mut host = start_test_server(&f.0);
    host.run_console_command("weather clear 1000000");
    (host.day_count, host.day_time) = (2, 0.25);
    let mut guest = Some(f.guest(&mut host, "Alex", f.installed()));
    assert_eq!(play(&mut host, &mut guest, 1), ["day 3, Clear"]);
    host.run_console_command(rain);
    assert_eq!(play(&mut host, &mut guest, 2)[1..], ["day 3, Rain"]);
    assert!(host.mods.server.is_running("day_clock") && guest.unwrap().mods.client.is_running("day_clock"));
    assert!(host.stop_server());
    drop(host);

    // On the desktop both halves are in one game.
    let mut game = f.desktop(f.installed(), true);
    assert_eq!(play(&mut game, &mut None, 3)[2..], ["day 3, Rain"]);
    assert!(game.mods.server.is_running("day_clock") && game.mods.client.is_running("day_clock"));
    game.close_mods();
}

/// A desktop game with the host on a stone floor in the air, 17 blocks each
/// way, over land that is loaded.
fn stage(f: &Folder) -> Game {
    let mut game = f.desktop(f.installed(), true);
    game.allow_commands = true;
    game.mouse_grabbed = true;
    game.session.set_mode(GameMode::Survival);
    stand(&mut game, STAGE.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
    settle(&mut game);
    for (x, z) in (-8..9).flat_map(|x| (-8..9).map(move |z| (x, z))) {
        game.world.set_block(STAGE + IVec3::new(x, -1, z), Block::STONE);
    }
    game.run_console_command("gamerule spawn_mobs false");
    game.tick();
    game.mobs.entities.mobs.clear();
    game
}

const STAGE: IVec3 = IVec3::new(8, 200, 8);

/// Waits until the land around the stage is loaded, from top to bottom.
fn settle(game: &mut Game) {
    let steps = [-33, -16, 0, 16, 33];
    let until = Instant::now() + Duration::from_secs(60);
    while !steps.iter().all(|x| steps.iter().all(|z| game.world.column_loaded(STAGE.x + x, STAGE.z + z))) {
        assert!(Instant::now() < until, "the land loads");
        stream(game);
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn stream(game: &mut Game) {
    game.world.set_player_centers(&[game.session.player.pos]);
    game.world.update_background();
    game.world.update_block_light();
}

fn stand(game: &mut Game, feet: DVec3) {
    let p = &mut game.session.player;
    (p.pos, p.vel, p.on_ground) = (feet, DVec3::ZERO, true);
}

/// Types a command as the host, and returns what it said last.
#[track_caller]
fn types(game: &mut Game, line: &str) -> String {
    let before = game.console.lines.len();
    game.execute_line(line);
    game.poll_mods();
    assert!(game.console.lines.len() > before, "{line} said nothing");
    game.console.lines.back().unwrap().to_string()
}

#[test]
fn treasure_hunt_buries_rings_and_counts() {
    let Some(f) = Folder::new("treasure-hunt").example("treasure_hunt") else { return };
    assert_eq!(logged("treasure_hunt"), [""; 0]);
    let mut game = stage(&f);
    let key = voxelcraft::commands::offline_uuid("Host");
    let waiting = |g: &Game| -> Option<IVec3> {
        let at = g.mods.server.with_me("treasure_hunt", |me| me.storage.get(&key).cloned()).unwrap()?;
        let n = |i: usize| at[i].as_i64().unwrap() as i32;
        Some(IVec3::new(n(0), n(1), n(2)))
    };
    let start = |g: &mut Game| {
        stand(g, STAGE.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
        settle(g);
    };
    let compass = |g: &mut Game| {
        g.session.inventory.slots[0] = Some(Stack::new(Item::COMPASS, 1));
        g.session.player.pitch = 1.2;
        g.use_button(true);
        g.use_button(false);
        g.poll_mods();
    };
    for count in 1..=3 {
        start(&mut game);
        assert_eq!(waiting(&game), None);
        compass(&mut game);
        let chest = waiting(&game).unwrap_or_else(|| panic!("no treasure: {:?}", logged("treasure_hunt")));
        let away = (chest - STAGE).with_y(0).as_dvec3().length();
        assert!((10.0..34.0).contains(&away), "{chest}");
        assert_eq!(game.world.get_block(chest).map(|b| b.base()), Some(Block::CHEST));
        assert_ne!(game.world.get_block(chest + IVec3::Y), Some(Block::AIR), "it is buried");
        let place = format!("{} {} {}", chest.x, chest.y, chest.z);
        let inside = format!("{:?}", game.run_console_command(&format!("data get block {place} Items")));
        assert!(
            ["emerald", "diamond", "golden_apple", "experience_bottle"].iter().any(|l| inside.contains(l)),
            "{inside}"
        );
        compass(&mut game);
        assert_eq!(waiting(&game), Some(chest), "the same one");

        // Digs down to it, and opens it.
        for y in 1..5 {
            game.world.set_block(chest + IVec3::Y * y, Block::AIR);
        }
        stand(&mut game, chest.as_dvec3() + DVec3::new(0.5, 1.0, 0.5));
        game.session.inventory.slots[0] = None;
        game.session.player.pitch = -1.5;
        game.use_button(true);
        game.use_button(false);
        game.poll_mods();
        assert_eq!(waiting(&game), None, "it is found");
        assert!(game.inventory_open, "its lid is up");
        game.toggle_inventory();
        let score = format!("{:?}", game.run_console_command("scoreboard players get Host treasures"));
        assert!(score.contains(&format!("has {count} [Treasures found]")), "{score}");
    }
    let log = logged("treasure_hunt");
    assert_eq!(log.len(), 6, "{log:?}");
    assert!(log[5].starts_with("treasure number 3 for "), "{log:?}");

    // A hunt goes on in the world that is opened again.
    start(&mut game);
    compass(&mut game);
    let chest = waiting(&game);
    assert!(chest.is_some());
    game.close_mods();
    game.save();
    drop(game);
    let mut game = f.desktop(f.installed(), true);
    assert_eq!(waiting(&game), chest);
    game.tick();
    game.close_mods();
    assert_eq!(logged("treasure_hunt").len(), 7, "{:?}", logged("treasure_hunt"));
}

#[test]
fn bodyguard_follows_fights_and_is_remembered() {
    let Some(f) = Folder::new("bodyguard").example("bodyguard") else { return };
    assert_eq!(logged("bodyguard"), [""; 0]);
    let mut game = stage(&f);
    let guard = |g: &Game| {
        let found: Vec<_> = g.mobs.entities.mobs.iter().filter(|m| m.kind == MobKind::IronGolem && m.alive()).collect();
        assert!(found.len() < 2, "one guard at most");
        found.first().map(|m| (m.pos, m.health))
    };
    assert!(types(&mut game, "/bodyguard dismiss").contains("You have no bodyguard"));
    assert!(types(&mut game, "/bodyguard").contains("At your service"));
    assert!(types(&mut game, "/bodyguard").contains("At your service"), "in place of the first");
    game.tick();
    assert!(guard(&game).is_some());
    // The first word fits only one form, and the rest of the line is the name.
    assert!(types(&mut game, "/bodyguard name Rocky the Third").contains("Rocky the Third, at your service"));

    // It comes when its player goes.
    let play = |g: &mut Game, ticks: usize, done: &dyn Fn(&Game) -> bool| -> bool {
        (0..ticks).any(|_| {
            stream(g);
            g.session.vitals.health = 20.0;
            g.tick();
            g.poll_mods();
            done(g)
        })
    };
    let corner = STAGE.as_dvec3() + DVec3::new(7.5, 0.0, 7.5);
    stand(&mut game, corner);
    let far = guard(&game).unwrap().0.distance(corner);
    assert!(far > 8.0, "{far}");
    assert!(play(&mut game, 400, &|g| guard(g).unwrap().0.distance(corner) < 5.0), "it follows");

    // Its player can't hurt it, and others can.
    let health = guard(&game).unwrap().1;
    let golem = "@e[type=iron_golem,limit=1]";
    game.run_console_command(&format!("damage {golem} 5 minecraft:player_attack by Host"));
    assert_eq!(guard(&game).unwrap().1, health);
    let cow = STAGE.as_dvec3() + DVec3::new(-5.5, 0.0, -5.5);
    // The land below has cows of its own.
    game.run_console_command(&format!("summon cow {} {} {} {{Tags:[\"foe\"]}}", cow.x, cow.y, cow.z));
    game.tick();
    let foes = |g: &Game| g.mobs.entities.mobs.iter().filter(|m| m.tags.has("foe") && m.alive()).count();
    assert_eq!(foes(&game), 1);
    game.run_console_command(&format!("damage {golem} 5 minecraft:mob_attack by @e[tag=foe,limit=1]"));
    assert_eq!(guard(&game).unwrap().1, health - 5.0);

    // A golem lets a cow be, until the cow hurts whom it guards.
    assert!(!play(&mut game, 100, &|g| foes(g) == 0));
    game.run_console_command("damage Host 2 minecraft:mob_attack by @e[tag=foe,limit=1]");
    assert!(play(&mut game, 600, &|g| foes(g) == 0), "it fights");
    assert!(play(&mut game, 400, &|g| guard(g).unwrap().0.distance(corner) < 5.0), "and comes back");

    // The world opens again: it has the same guard.
    game.close_mods();
    game.save();
    drop(game);
    let mut game = f.desktop(f.installed(), true);
    game.allow_commands = true;
    assert!(play(&mut game, 2_000, &|g| guard(g).is_some()), "it was saved");
    assert!(types(&mut game, "/bodyguard dismiss").contains("Farewell"));
    game.tick();
    assert!(guard(&game).is_none());
    let kept = game.mods.server.with_me("bodyguard", |me| me.storage.get("guards").cloned());
    assert_eq!(kept.unwrap(), Some(json!({})));
    game.close_mods();
    assert_eq!(logged("bodyguard"), [""; 0]);
}

/// Runs every function the crate has for worlds, entities, mobs, commands,
/// scores and effects (`sdk/checks/worlds`).
#[test]
fn every_function_for_worlds_and_entities_works_in_the_game() {
    let Some(f) = Folder::new("worlds").check("worlds") else { return };
    assert_eq!(logged("worlds"), [""; 0]);
    let mut game = stage(&f);
    // The weather and the time stay as they are, and nobody is hurt.
    game.session.set_mode(GameMode::Creative);
    let say = |game: &mut Game, line: &str| -> String {
        for _ in 0..5 {
            stream(game);
            game.tick();
            game.poll_mods();
            stand(game, STAGE.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
        }
        types(game, line)
    };
    let mut said = Vec::new();
    for part in ["world", "entity", "mob", "score", "effect", "command", "blast", "crater"] {
        let answer = say(&mut game, &format!("/worlds do {part}"));
        if answer != "fine" {
            said.push(format!("{part}: {answer}"));
        }
    }
    assert_eq!(said, [""; 0], "{:?}", logged("worlds"));
    let find = "/worlds find @s @a @e[tag=kept,limit=1] @e[tag=kept] ~ ~1 ~ ~ ~-1 ~ oak_log[axis=x] diamond";
    assert_eq!(say(&mut game, find), "fine");
    let read = r#"/worlds read one-word "two words" -3 0.5 true b so and the rest"#;
    let values = r#"("one-word", "two words", -3, 0.5, true, "b", true, "and the rest")"#;
    assert_eq!(say(&mut game, read), values);
    assert_eq!(say(&mut game, "/worlds maybe"), "(None, None)");
    assert_eq!(say(&mut game, "/worlds maybe 7"), "(Some(7), None)");
    assert_eq!(say(&mut game, "/worlds maybe 7 up"), r#"(Some(7), Some("up"))"#);
    let events =
        ["block.changed", "command", "entity.died", "entity.hurt", "entity.removed", "entity.spawned", "explosion"];
    assert_eq!(say(&mut game, "/worlds heard"), format!("{{{}}}", events.map(|e| format!("{e:?}")).join(", ")));
    // The mod refuses this one, and nobody is told.
    let lines = game.console.lines.len();
    game.execute_line("/worlds never");
    game.poll_mods();
    assert_eq!(game.console.lines.len(), lines);
    assert!(game.mods.server.is_running("worlds"));
    assert_eq!(logged("worlds"), [""; 0]);
    game.close_mods();
}
