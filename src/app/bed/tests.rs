//! v1.14 Track 4: beds and the night through the running game: the host, a
//! split-screen seat, LAN guests, a CLI agent and a dedicated server, with
//! Java 26.4.1's rules (`AbstractBedBlock.useWithoutItem`,
//! `ServerPlayer.startSleepInBed`, `ServerLevel.tick`, `SleepStatus`).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use glam::IVec2;
use voxelcraft::lan::{Connection, Input, Packet};
use voxelcraft::session::stats::Custom;

use super::*;
use crate::app::server::tests::{join_player, open_test_server, start_test_server};
use crate::entity::MobKind;
use crate::world::World;

/// The bed's foot, on flat stone; its head lies one block east.
const FOOT: IVec3 = IVec3::new(4, 64, 4);
const HEAD: IVec3 = IVec3::new(5, 64, 4);
/// Beside the bed.
const HERE: DVec3 = DVec3::new(4.5, 64.0, 6.5);
const MIDNIGHT: f64 = 0.75;
const NOON: f64 = 0.25;

/// A server's game over flat stone with a bed, and whoever joined it.
struct Night {
    game: Option<Game>,
    dir: PathBuf,
    guests: Vec<Connection>,
}

impl Drop for Night {
    fn drop(&mut self) {
        self.guests.clear();
        self.game = None;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl std::ops::Deref for Night {
    type Target = Game;
    fn deref(&self) -> &Game {
        self.game.as_ref().unwrap()
    }
}

impl std::ops::DerefMut for Night {
    fn deref_mut(&mut self) -> &mut Game {
        self.game.as_mut().unwrap()
    }
}

impl Night {
    /// A dedicated server at midnight, day 3, with `names` beside the bed.
    fn server(test: &str, names: &[&str]) -> Self {
        let (game, dir) = open_test_server(&format!("night-{test}"));
        let mut night = Self { game: Some(game), dir, guests: Vec::new() };
        let game = night.game.as_mut().unwrap();
        flatten(&mut game.world);
        // Nothing wanders in while a test waits for the morning.
        game.run_console_command("gamerule spawn_mobs false");
        game.run_console_command("gamerule advance_weather false");
        game.day_time = MIDNIGHT;
        game.day_count = 3;
        for name in names {
            let guest = join_player(night.game.as_mut().unwrap(), name);
            night.guests.push(guest);
            let s = night.player(name);
            s.player.pos = HERE;
            s.mode = GameMode::Survival;
        }
        night
    }

    /// The same with a host at the keyboard, beside the bed too.
    fn hosted(test: &str, names: &[&str]) -> Self {
        let mut night = Self::server(test, names);
        night.server = None;
        night.lan.profile = "Host".into();
        night.session.player.pos = HERE;
        night.session.mode = GameMode::Survival;
        night
    }

    fn player(&mut self, name: &str) -> &mut PlayerSession {
        &mut self.bot_named(name).agent.session
    }

    fn bot_named(&mut self, name: &str) -> &mut crate::app::agents::Bot {
        let game = self.game.as_mut().unwrap();
        if game.agents.players.contains_key(name) {
            return game.agents.players.get_mut(name).unwrap();
        }
        game.levels.iter_mut().find_map(|l| l.players.get_mut(name)).expect("in the game")
    }

    fn ticks(&mut self, n: u32) {
        for _ in 0..n {
            self.tick();
        }
    }

    /// The host's overlay message, forgetting it.
    fn popup(&mut self) -> String {
        self.view.bar.take()
    }

    /// The overlay message on its way to a guest, forgetting it.
    fn overlay(&mut self, name: &str) -> Option<String> {
        self.lan.take_overlay(name)
    }

    /// The first guest, Alex, looks at the middle of the block at [`FOOT`]
    /// and presses use, until `done`.
    #[track_caller]
    fn click(&mut self, sequence: u32, done: &dyn Fn(&mut Night) -> bool) {
        let (yaw, pitch) = look_at_foot(self.player("Alex").player.eye());
        for (sequence, buttons) in [(sequence, 0), (sequence + 1, 16)] {
            let input = Input { sequence, yaw, pitch, forward: 0.0, right: 0.0, buttons, selected: 0 };
            self.guests[0].send(Packet::Input(input)).unwrap();
        }
        self.guests[0].flush().unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done(self) {
            self.poll_lan();
            self.tick();
            assert!(Instant::now() < deadline, "the click arrives");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Whether the first guest gets this line in chat.
    fn heard(&mut self, line: &str) -> bool {
        self.send_lan_state();
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            self.poll_lan();
            if self.guests[0].poll().unwrap().iter().any(|p| matches!(p, Packet::Chat(said) if said.contains(line))) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        false
    }

    fn chats(&self, line: &str) -> usize {
        self.console.lines.iter().filter(|l| **l == *line).count()
    }

    /// The day clock in whole ticks since the world began.
    fn clock(&self) -> i64 {
        self.day_count * 24_000 + (self.day_time * 24_000.0).round() as i64
    }

    /// Fades all the way to this weather.
    fn sky(&mut self, raining: bool, thundering: bool) {
        (self.weather.raining, self.weather.thundering) = (raining, thundering);
        for _ in 0..200 {
            self.weather.update_rules(0.05, false);
        }
    }

    fn bed(&mut self) {
        assert!(self.world.place_colored_bed(FOOT, IVec3::X, crate::color::DyeColor::Red));
    }

    /// Makes the level of `d` the main one, as a trip of the host's does,
    /// and the main one a background level with its players.
    fn main_level(&mut self, d: Dimension) {
        let i = self.open_level(d);
        let mut level = self.levels.remove(i);
        self.swap_level(&mut level);
        self.levels.push(level);
    }
}

/// The yaw and pitch from `eye` to the middle of the mattress.
fn look_at_foot(eye: DVec3) -> (f32, f32) {
    let to = (FOOT.as_dvec3() + DVec3::new(0.5, 0.4, 0.5) - eye).normalize();
    (to.z.atan2(to.x) as f32, to.y.asin() as f32)
}

fn flatten(world: &mut World) {
    *world = World::new_headless(world.generator.clone(), Default::default(), 4);
    for (x, z) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
        world.load_test_column(IVec2::new(x, z), 63);
    }
    world.update_block_light();
    assert!(world.place_colored_bed(FOOT, IVec3::X, crate::color::DyeColor::Red));
}

#[test]
fn a_bed_answers_in_javas_order_and_words() {
    let mut n = Night::hosted("order", &[]);
    // Too far (over three blocks from both halves) and obstructed say so
    // and leave the respawn point alone.
    n.session.player.pos = DVec3::new(4.5, 64.0, 8.0);
    n.use_bed(FOOT);
    assert_eq!(n.popup(), "You may not rest now; the bed is too far away");
    n.session.player.pos = HERE;
    n.world.set_block(HEAD + IVec3::Y, Block::STONE);
    n.use_bed(FOOT);
    assert_eq!(n.popup(), "This bed is obstructed");
    assert_eq!(n.session.spawn_bed, None);
    n.world.set_block(HEAD + IVec3::Y, Block::GLASS);
    // The respawn point comes before the dark and the monsters: at noon,
    // even in the rain, and at sunset it is set, in chat, and that is all.
    n.day_time = NOON;
    n.sky(true, false);
    n.use_bed(FOOT);
    assert_eq!(n.popup(), "You can sleep only at night or during thunderstorms");
    assert_eq!(n.session.spawn_bed, Some(FOOT));
    assert_eq!(n.chats("Respawn point set"), 1);
    assert_eq!(n.session.vitals.time_since_rest, n.session.stats.get(Custom::TimeSinceRest));
    n.sky(false, false);
    n.day_time = 12_000.0 / 24_000.0;
    n.use_bed(HEAD);
    assert_eq!(n.popup(), "You can sleep only at night or during thunderstorms");
    assert_eq!(n.chats("Respawn point set"), 1, "only another bed is news");
    // Monsters: a calm zombified piglin and a slime don't count, a zombie
    // does, but not for a Creative player.
    n.day_time = MIDNIGHT;
    let near = HEAD.as_dvec3() + DVec3::new(4.0, 0.0, 2.0);
    n.mobs.entities.spawn(MobKind::ZombifiedPiglin, near);
    n.mobs.entities.spawn(MobKind::Slime, near);
    n.mobs.entities.spawn(MobKind::Zombie, near);
    n.use_bed(FOOT);
    assert_eq!(n.popup(), "You may not rest now; there are monsters nearby");
    assert!(n.session.sleeping.is_none());
    n.session.mode = GameMode::Creative;
    n.use_bed(FOOT);
    assert_eq!(n.session.sleeping_bed(), Some(HEAD));
    let game = n.game.as_mut().unwrap();
    game.session.wake(&game.world);
    n.session.mode = GameMode::Survival;
    n.mobs.entities.mobs.pop();
    n.use_bed(FOOT);
    assert_eq!((n.session.sleeping_bed(), n.popup().as_str()), (Some(HEAD), ""));
    assert_eq!(n.session.stats.get(Custom::SleepInBed), 2);
}

#[test]
fn a_hundred_ticks_in_bed_pass_the_night_into_the_next_day() {
    let mut n = Night::hosted("hundred", &[]);
    n.session.vitals.time_since_rest = 90_000;
    n.use_bed(FOOT);
    assert_eq!(n.session.vitals.time_since_rest, 0, "insomnia starts again");
    n.ticks(100);
    assert_eq!(n.session.sleep_ticks(), 100);
    assert_eq!(n.clock(), 3 * 24_000 + 18_100, "not before a hundred ticks");
    n.tick();
    // `WAKE_UP_FROM_SLEEP` is tick 0 of day 4; the clock ran on this tick.
    assert_eq!((n.session.sleeping, n.clock()), (None, 4 * 24_000 + 1));
    let pos = n.session.player.pos;
    assert!((pos.y - 64.0).abs() < 1e-6 && pos.floor().as_ivec3() != HEAD, "beside the bed: {pos}");
    assert_eq!(n.popup(), "Sleeping through this night", "a game open to the LAN says so even with nobody in it");
    assert_eq!(n.session.waking, voxelcraft::simulation::sleep::WAKE_UP_TICKS as u8 - 1, "the view clears");
    // `announceSleepStatus`: a single-player world that isn't published
    // tells nobody.
    n.lan.host = None;
    n.day_time = MIDNIGHT;
    n.session.player.pos = HERE;
    n.use_bed(FOOT);
    n.ticks(101);
    assert_eq!((n.session.sleeping, n.day_count, n.popup().as_str()), (None, 5, ""));
}

#[test]
fn the_time_and_weather_rules_decide_what_a_night_in_bed_changes() {
    let mut n = Night::hosted("rules", &[]);
    n.run_console_command("gamerule advance_time false");
    n.sky(true, true);
    // `advance_weather` is off: the storm goes on, and so does midnight.
    n.use_bed(FOOT);
    n.ticks(101);
    assert_eq!((n.session.sleeping, n.clock()), (None, 3 * 24_000 + 18_000));
    assert!(n.weather.is_raining());
    n.run_console_command("gamerule advance_weather true");
    n.session.player.pos = HERE;
    n.use_bed(FOOT);
    n.ticks(101);
    assert_eq!(n.session.sleeping, None);
    assert!(!n.weather.raining && !n.weather.thundering, "`resetWeatherCycle`");
    // Above 100 % nobody can pass the night, which the bed says; dawn
    // still gets the sleeper up.
    n.run_console_command("gamerule advance_time true");
    n.run_console_command("gamerule players_sleeping_percentage 101");
    n.sky(false, false);
    n.session.player.pos = HERE;
    n.use_bed(FOOT);
    assert_eq!(n.popup(), "No amount of rest can pass this night");
    n.ticks(300);
    assert_eq!(n.session.sleep_ticks(), 100);
    n.day_time = 23_470.0 / 24_000.0;
    n.ticks(20);
    assert_eq!((n.session.sleeping, n.day_count), (None, 3), "up at first light, the clock left alone");
}

#[test]
fn a_hit_a_broken_bed_and_a_frozen_game() {
    let mut n = Night::hosted("wake", &[]);
    n.use_bed(FOOT);
    n.ticks(3);
    n.damage_player(1.0, voxelcraft::simulation::damage::Cause::IN_FIRE);
    n.tick();
    assert_eq!(n.session.sleeping, None);
    assert_ne!(n.session.player.pos.floor().as_ivec3(), HEAD);
    n.session.player.pos = HERE;
    n.use_bed(FOOT);
    n.tick();
    let half = n.world.get_block(HEAD).unwrap();
    n.world.set_block(HEAD, Block::AIR);
    n.break_bed_partner(HEAD, half);
    n.tick();
    assert_eq!(n.session.sleeping, None, "`checkBedExists`");
    // `ServerLevel.tick` checks its sleepers whatever `/tick freeze` holds.
    n.bed();
    n.session.player.pos = HERE;
    n.run_console_command("tick freeze");
    n.use_bed(FOOT);
    n.ticks(101);
    assert_eq!((n.session.sleeping, n.day_count, n.day_time), (None, 4, 0.0));
}

#[test]
fn an_occupied_bed_and_a_villager_turned_out() {
    let mut n = Night::hosted("occupied", &["Alex"]);
    let (slept, said) = n.agent_use_bed("Alex", FOOT);
    assert!(slept && said.is_none(), "{said:?}");
    n.use_bed(FOOT);
    assert_eq!(n.popup(), "This bed is occupied");
    assert_eq!(n.session.spawn_bed, None, "asked before anything else");
    // `BedBlock.OCCUPIED` by a guest keeps villagers off it.
    n.tick();
    assert_eq!(n.mobs.entities.player_beds, [HEAD]);
    n.player("Alex").sleeping = None;
    n.tick();
    n.popup();
    // A villager asleep there gets up, says nothing and leaves the bed to
    // the next click.
    n.mobs.entities.spawn(MobKind::Villager, HEAD.as_dvec3() + DVec3::new(0.5, 0.5625, 0.5));
    n.mobs.entities.mobs[0].villager.as_mut().unwrap().sleeping = true;
    n.use_bed(FOOT);
    assert!(!n.mobs.entities.mobs[0].villager.as_ref().unwrap().sleeping);
    assert_ne!(n.mobs.entities.mobs[0].pos.floor().as_ivec3(), HEAD);
    assert_eq!((n.session.sleeping, n.popup().as_str(), n.session.spawn_bed), (None, "", None));
    n.use_bed(FOOT);
    assert_eq!(n.session.sleeping_bed(), Some(HEAD));
}

#[test]
fn a_level_says_who_is_still_awake_and_counts_only_its_own_players() {
    let mut n = Night::server("counts", &["Alex", "Bo", "Cy"]);
    n.bot_named("Cy").agent.session.mode = GameMode::Spectator;
    assert!(n.agent_use_bed("Alex", FOOT).0);
    n.tick();
    for name in ["Alex", "Bo", "Cy"] {
        assert_eq!(n.overlay(name).as_deref(), Some("1/2 players sleeping"), "{name}, a spectator uncounted");
    }
    n.ticks(120);
    assert_eq!((n.day_count, n.player("Alex").sleep_ticks()), (3, 100), "Bo is up");
    assert_eq!(n.overlay("Bo"), None, "said once");
    // Bo goes to the Nether: this level's only player sleeps.
    n.run_console_command("execute in the_nether run tp Bo 0 100 0");
    n.ticks(2);
    assert_eq!(n.overlay("Alex").as_deref(), Some("Sleeping through this night"));
    assert_eq!((n.day_count, n.player("Alex").sleeping), (4, None));
    assert_eq!(n.overlay("Alex"), None, "waking together is not announced");
}

#[test]
fn half_the_players_are_enough_at_fifty_percent_and_the_rest_get_up_with_them() {
    let mut n = Night::server("half", &["Alex", "Bo", "Cy"]);
    let second = FOOT + 3 * IVec3::Z;
    assert!(n.world.place_colored_bed(second, IVec3::X, crate::color::DyeColor::Blue));
    n.run_console_command("gamerule players_sleeping_percentage 50");
    assert!(n.agent_use_bed("Alex", FOOT).0);
    n.ticks(50);
    assert_eq!(n.overlay("Cy").as_deref(), Some("1/2 players sleeping"));
    assert!(n.agent_use_bed("Bo", second).0);
    n.tick();
    assert_eq!(n.overlay("Cy").as_deref(), Some("Sleeping through this night"));
    n.ticks(99);
    assert_eq!(n.day_count, 3, "Bo has slept 100 ticks only now");
    n.tick();
    assert_eq!(n.day_count, 4);
    assert!(n.player("Alex").sleeping.is_none() && n.player("Bo").sleeping.is_none());
    // A dead player isn't waited for (`Entity.canInteractWithLevel`).
    n.day_time = MIDNIGHT;
    n.run_console_command("gamerule players_sleeping_percentage 100");
    for name in ["Alex", "Bo", "Cy"] {
        n.player(name).player.pos = HERE;
    }
    n.run_console_command("kill Cy");
    assert!(n.agent_use_bed("Alex", FOOT).0 && n.agent_use_bed("Bo", second).0);
    n.ticks(101);
    assert_eq!(n.day_count, 5);
}

/// v1.14's brief: guests in a dimension the host isn't in pass their night,
/// and the clock that moves is the Overworld's.
#[test]
fn guests_sleep_in_the_overworld_while_the_host_is_in_the_nether() {
    let mut n = Night::hosted("away", &["Alex"]);
    n.main_level(Dimension::Nether);
    assert_eq!((n.dimension, n.host_here()), (Dimension::Nether, true));
    // The host's own bed there would only blow up; nobody asks them.
    let i = n.level_index(Dimension::Overworld).unwrap();
    // Insomnia: a bed that turns a player away gives them no rest, and
    // lying down does, asleep or not (`ServerPlayer.startSleeping`).
    n.player("Alex").vitals.time_since_rest = 90_000;
    n.day_time = NOON;
    assert!(!n.with_level(i, |g| g.agent_use_bed("Alex", FOOT)).0);
    assert_eq!(n.player("Alex").vitals.time_since_rest, 90_000);
    n.day_time = MIDNIGHT;
    let slept = n.with_level(i, |g| g.agent_use_bed("Alex", FOOT));
    assert_eq!(slept, (true, None));
    assert_eq!(n.player("Alex").vitals.time_since_rest, 0);
    n.tick();
    assert_eq!(n.overlay("Alex").as_deref(), Some("Sleeping through this night"));
    assert_eq!(n.popup(), "", "the host is in another level");
    n.ticks(99);
    assert_eq!(n.clock(), 3 * 24_000 + 18_100);
    n.tick();
    assert_eq!((n.clock(), n.player("Alex").sleeping), (4 * 24_000 + 1, None));
    assert_eq!(n.levels[i].entities.player_beds, []);
    n.ticks(40);
    let alex = n.player("Alex");
    let awake = alex.vitals.time_since_rest;
    assert!((39..=41).contains(&awake), "counting again since the morning: {awake}");
    let statistic = alex.stats.get(Custom::TimeSinceRest);
    assert!(awake - statistic <= 1, "copied to the statistic each tick: {statistic}");
    // A sleeper who leaves the game isn't counted, or left in the bed.
    n.day_time = MIDNIGHT;
    n.player("Alex").player.pos = HERE;
    assert!(n.with_level(i, |g| g.agent_use_bed("Alex", FOOT)).0);
    n.tick();
    n.run_console_command("kick Alex");
    n.ticks(101);
    assert_eq!(n.day_count, 4);
}

#[test]
fn a_guests_own_click_lays_them_down_and_the_respawn_point_survives_a_restart() {
    let mut n = Night::server("click", &["Alex"]);
    n.day_time = NOON;
    n.click(1, &|n| n.overlay("Alex").as_deref() == Some("You can sleep only at night or during thunderstorms"));
    assert_eq!(n.player("Alex").spawn_bed, Some(FOOT), "set by day too");
    n.day_time = MIDNIGHT;
    n.click(3, &|n| n.player("Alex").sleeping_bed() == Some(HEAD));
    assert_eq!(n.player("Alex").stats.get(Custom::SleepInBed), 1);
    // The guest hears where they'll come back in chat, not the server.
    n.send_lan_state();
    assert!(n.heard("Respawn point set"), "the respawn point is told");
    n.save_all();
    n.guests.clear();
    n.game = None;
    let mut game = start_test_server(&n.dir);
    n.guests.push(join_player(&mut game, "Alex"));
    n.game = Some(game);
    assert_eq!((n.player("Alex").spawn_bed, n.day_count), (Some(FOOT), 3));
    assert_eq!(n.player("Alex").sleeping, None);
}

#[test]
fn a_controller_player_and_an_agent_use_the_same_bed_rules() {
    let mut n = Night::hosted("couch", &[]);
    n.virtual_pad("none");
    let seat = n.pads.names().next().unwrap().to_owned();
    n.player(&seat).player.pos = HERE;
    n.player(&seat).mode = GameMode::Survival;
    let mut agent = voxelcraft::agent::Agent::new(HERE);
    agent.session.mode = GameMode::Survival;
    n.agents.insert("Robo".into(), agent);
    n.bot_named("Robo").active = true;
    // The agent looks at the bed as `look` turns it.
    let to = (FOOT.as_dvec3() + DVec3::new(0.5, 0.4, 0.5) - n.player("Robo").player.eye()).normalize();
    n.player("Robo").player.yaw = to.z.atan2(to.x) as f32;
    n.player("Robo").player.pitch = to.y.asin() as f32;
    n.day_time = NOON;
    let dark = "You can sleep only at night or during thunderstorms";
    assert_eq!(n.agent_sleep("Robo"), Err(dark.into()));
    assert_eq!(n.agent_use_bed(&seat, FOOT), (false, Some(dark.into())));
    assert_eq!((n.player("Robo").spawn_bed, n.player(&seat).spawn_bed), (Some(FOOT), Some(FOOT)));
    n.day_time = MIDNIGHT;
    assert_eq!(n.agent_sleep("Robo"), Ok(()));
    assert_eq!(n.agent_use_bed(&seat, FOOT), (false, Some("This bed is occupied".into())));
    // The host and the agent count; the seat's controller is unplugged, so
    // it doesn't hold up the night, but it hears of it.
    n.tick();
    assert_eq!(n.popup(), "1/2 players sleeping");
    assert_eq!(n.agents.players.get_mut(&seat).unwrap().view.bar.take(), "1/2 players sleeping");
    n.session.mode = GameMode::Spectator;
    n.ticks(101);
    assert_eq!((n.day_count, n.player("Robo").sleeping), (4, None));
}

#[test]
fn straw_beds_set_no_spawn_and_break_when_left_even_by_a_guest_who_quits() {
    let mut n = Night::hosted("straw", &["Alex"]);
    let (foot, head) = (FOOT + 3 * IVec3::Z, HEAD + 3 * IVec3::Z);
    let place = |n: &mut Night, foot: IVec3, head: IVec3| {
        n.world.set_block(foot, straw_bed::half(Facing::East, false));
        n.world.set_block(head, straw_bed::half(Facing::East, true));
    };
    place(&mut n, foot, head);
    n.day_time = NOON;
    n.use_bed(foot);
    assert_eq!(n.popup(), "You can sleep only at night or during thunderstorms");
    assert_eq!((n.session.spawn_bed, n.chats("Respawn point set")), (None, 0));
    n.day_time = MIDNIGHT;
    n.use_bed(foot);
    n.ticks(2);
    assert_eq!(n.session.sleeping_bed(), Some(head));
    n.session.sleeping = None;
    n.tick();
    assert_eq!(n.world.get_block(head), Some(Block::AIR));
    // The same in a level left empty by its sleeper.
    place(&mut n, foot, head);
    n.main_level(Dimension::Nether);
    let i = n.level_index(Dimension::Overworld).unwrap();
    n.player("Alex").player.pos = HERE;
    assert!(n.with_level(i, |g| g.agent_use_bed("Alex", foot)).0);
    n.tick();
    n.run_console_command("kick Alex");
    n.tick();
    assert_eq!(n.levels[i].world.get_block(head), Some(Block::AIR));
}

#[test]
fn half_a_bed_does_nothing_and_a_whole_one_blows_up_in_the_nether() {
    let mut n = Night::hosted("half-bed", &[]);
    let lone = FOOT + 4 * IVec3::Z;
    let half = n.world.get_block(FOOT).unwrap();
    n.world.set_block(lone, half);
    n.use_bed(lone);
    assert_eq!((n.session.sleeping, n.popup().as_str(), n.session.spawn_bed), (None, "", None));
    // The same blocks in the Nether's level: `destroyOnUse`.
    n.dimension = Dimension::Nether;
    n.use_bed(lone);
    assert_eq!(n.world.get_block(lone), Some(half), "half a bed is left alone");
    n.session.player.pos = HERE + DVec3::new(0.0, 0.0, 6.0);
    n.use_bed(FOOT);
    assert_eq!(n.world.get_block(FOOT), Some(Block::AIR));
    assert_eq!((n.session.sleeping, n.session.spawn_bed), (None, None));
    n.dimension = Dimension::Overworld;
}

/// The siege's clock and rules, as the game hands them over; the siege
/// itself is tested in `entity::siege`.
#[test]
fn sieges_are_rolled_at_midnight_with_nobody_home_and_not_without_monsters() {
    let mut n = Night::hosted("siege", &[]);
    n.run_console_command("gamerule spawn_mobs true");
    n.main_level(Dimension::Nether);
    let i = n.level_index(Dimension::Overworld).unwrap();
    let mut nights = 0;
    // One night in ten: 200 without one is a chance of 7e-10.
    while !n.levels[i].entities.siege.tonight() {
        nights += 1;
        assert!(nights < 200, "a siege some night");
        n.day_time = 17_998.0 / 24_000.0;
        n.day_count += 1;
        n.with_level(i, |g| {
            for _ in 0..3 {
                let ctx = g.entity_ctx();
                g.tick_siege(&ctx);
                g.day_time += 1.0 / 24_000.0;
            }
        });
    }
    n.run_console_command("gamerule spawn_mobs false");
    n.day_time = NOON;
    n.with_level(i, |g| {
        let ctx = g.entity_ctx();
        g.tick_siege(&ctx);
    });
    assert!(n.levels[i].entities.siege.tonight(), "no custom spawner runs without `spawn_mobs`");
    n.run_console_command("gamerule spawn_mobs true");
    n.run_console_command("gamerule spawn_monsters false");
    n.day_time = 18_500.0 / 24_000.0;
    n.with_level(i, |g| {
        let ctx = g.entity_ctx();
        g.tick_siege(&ctx);
    });
    assert!(!n.levels[i].entities.siege.tonight());
}

/// A siege in the running game's own world: it comes for a player at the
/// village's edge and spawns on village ground.
#[test]
fn a_siege_sends_zombies_at_the_village_a_player_is_in() {
    let mut n = Night::hosted("siege-village", &[]);
    n.mobs.entities.spawn(MobKind::Villager, HEAD.as_dvec3() + DVec3::new(0.5, 0.5625, 0.5));
    n.mobs.entities.mobs[0].villager.as_mut().unwrap().home = Some(HEAD);
    n.run_console_command("gamerule spawn_mobs true");
    // The bed's section and those touching it are the village.
    n.session.player.pos = DVec3::new(24.5, 64.0, 4.5);
    let zombies = |g: &Game| {
        let all = g.mobs.entities.mobs.iter().filter(|m| m.kind == MobKind::Zombie);
        all.map(|m| m.pos).collect::<Vec<_>>()
    };
    let night = |g: &mut Game| {
        g.day_count += 1;
        for tick in [6000].into_iter().chain(17_999..18_070) {
            g.day_time = f64::from(tick) / 24_000.0;
            let ctx = g.entity_ctx();
            g.tick_siege(&ctx);
        }
    };
    let mut nights = 0;
    while zombies(&n).is_empty() {
        nights += 1;
        assert!(nights < 300, "a siege some night");
        night(&mut n);
    }
    for at in zombies(&n) {
        assert_eq!(at.y, 64.0);
        assert!((-16.0..32.0).contains(&at.x) && (-16.0..32.0).contains(&at.z), "outside the village: {at}");
        assert!((at - n.session.player.pos).length() < 32.0 + 12.0 + 1.0, "round a spot 32 blocks away: {at}");
    }
    // Nobody in the village, nobody at the gates.
    n.mobs.entities.mobs.retain(|m| m.kind != MobKind::Zombie);
    n.session.player.pos.x = 45.5;
    for _ in 0..100 {
        night(&mut n);
    }
    assert_eq!(zombies(&n), []);
}

/// `BedBlock.destroyOnUse` blows up at the head's centre, whichever half
/// was clicked (`AbstractBedBlock.useWithoutItem` moves to the head first).
#[test]
fn a_bed_blows_up_at_its_head_when_the_foot_is_clicked() {
    let mut n = Night::hosted("blast", &[]);
    n.dimension = Dimension::Nether;
    // Straight south of the head, so the push has no east or west in it.
    n.session.player.pos = HEAD.as_dvec3() + DVec3::new(0.5, 0.0, 2.5);
    n.session.player.vel = DVec3::ZERO;
    n.use_bed(FOOT);
    let push = n.session.player.vel;
    n.dimension = Dimension::Overworld;
    assert_eq!(n.world.get_block(HEAD), Some(Block::AIR));
    assert!(push.z > 0.1 && push.x.abs() < 1e-6, "pushed straight away from the head: {push}");
}

/// `ServerClockManager.moveToTimeMarker` leaves a clock that is already at
/// `WAKE_UP_FROM_SLEEP` alone, which a sleeper in a thunderstorm can meet.
#[test]
fn a_night_that_ends_exactly_at_dawn_skips_no_day() {
    let mut n = Night::hosted("dawn", &[]);
    n.sky(true, true);
    n.day_time = 23_900.0 / 24_000.0;
    n.use_bed(FOOT);
    n.ticks(100);
    assert_eq!((n.session.sleep_ticks(), n.clock()), (100, 4 * 24_000));
    n.tick();
    assert_eq!((n.session.sleeping, n.clock()), (None, 4 * 24_000 + 1));
}

/// Where a player who lay in the bed must be: on the floor beside it.
fn beside(at: DVec3, what: &str) {
    assert!((at.y - 64.0).abs() < 1e-6 && at.floor().as_ivec3() != HEAD, "{what} is beside the bed: {at}");
}

/// `ServerPlayer.disconnect` ends the sleep first, so a player comes back
/// beside the bed, not in it.
#[test]
fn players_who_leave_the_game_in_bed_get_up_first() {
    let mut n = Night::hosted("leave", &["Alex"]);
    let position = |n: &Night, name: &str| {
        let at = &n.agents.offline[name]["position"];
        DVec3::from_array(std::array::from_fn(|i| at[i].as_f64().unwrap()))
    };
    assert!(n.agent_use_bed("Alex", FOOT).0);
    n.tick();
    n.run_console_command("kick Alex");
    beside(position(&n, "Alex"), "a guest");
    n.virtual_pad("none");
    let seat = n.pads.names().next().unwrap().to_owned();
    n.player(&seat).player.pos = HERE;
    n.player(&seat).mode = GameMode::Survival;
    assert!(n.agent_use_bed(&seat, FOOT).0);
    n.leave_pad(&seat);
    beside(n.player(&seat).player.pos, "a controller player");
    // From a level the host isn't in.
    let guest = join_player(n.game.as_mut().unwrap(), "Bo");
    n.guests.push(guest);
    n.player("Bo").player.pos = HERE;
    n.player("Bo").mode = GameMode::Survival;
    n.main_level(Dimension::Nether);
    let i = n.level_index(Dimension::Overworld).unwrap();
    assert!(n.with_level(i, |g| g.agent_use_bed("Bo", FOOT)).0);
    n.run_console_command("kick Bo");
    beside(position(&n, "Bo"), "a guest of another level");
}

/// The same for everyone still in bed when the world closes, with the straw
/// bed broken by whoever got out of it (`StrawBedBlock.onStopSleeping`).
#[test]
fn closing_the_world_gets_everyone_out_of_bed_before_it_is_saved() {
    let mut n = Night::hosted("closing", &["Alex"]);
    let (foot, head) = (FOOT + 3 * IVec3::Z, HEAD + 3 * IVec3::Z);
    n.world.set_block(foot, straw_bed::half(Facing::East, false));
    n.world.set_block(head, straw_bed::half(Facing::East, true));
    n.use_bed(FOOT);
    assert!(n.agent_use_bed("Alex", foot).0);
    n.tick();
    assert!(n.session.sleeping.is_some() && n.player("Alex").sleeping.is_some());
    assert!(n.stop_server());
    let saved = n.storage.load_level().unwrap().player.unwrap().0;
    beside(saved, "the host");
    assert_eq!(n.world.get_block(head), Some(Block::AIR));
    n.guests.clear();
    n.game = None;
    let mut game = start_test_server(&n.dir);
    n.guests.push(join_player(&mut game, "Alex"));
    n.game = Some(game);
    let at = n.player("Alex").player.pos;
    assert!((at.y - 64.0).abs() < 1e-6 && at.floor().as_ivec3() != head, "beside the straw bed: {at}");
}

/// `ServerPlayer.bedBlocked` asks the block over either half whether it
/// `isSuffocating`: what is smaller than its cell in Java leaves the bed
/// free, and farmland, which `Blocks` registers as always suffocating, never
/// does, wet or dry.
#[test]
fn only_what_suffocates_in_java_obstructs_a_bed_from_above() {
    use crate::world::{end_blocks, farmland, overworld_blocks, utilities};
    let mut n = Night::hosted("over-the-bed", &[]);
    let copper_chest = Block::from_name("copper_chest").unwrap();
    for (over, obstructs) in [
        (Block::CHEST, false),
        (utilities::ENDER_CHEST, false),
        (copper_chest, false),
        (Block::CACTUS, false),
        (overworld_blocks::AZALEA, false),
        (overworld_blocks::FLOWERING_AZALEA, false),
        (end_blocks::CHORUS_FLOWER, false),
        (Block::STONE, true),
        (Block::SOUL_SAND, true),
        (farmland::farmland(0), true),
        (farmland::farmland(farmland::MAX_MOISTURE), true),
    ] {
        for half in [FOOT, HEAD] {
            n.world.set_block(half + IVec3::Y, over);
            n.session.player.pos = HERE;
            n.use_bed(FOOT);
            let answer = (n.popup(), n.session.sleeping.is_some());
            let want = if obstructs { "This bed is obstructed" } else { "" };
            assert_eq!(answer, (want.to_owned(), !obstructs), "{} over {half}", over.name());
            let game = n.game.as_mut().unwrap();
            game.session.wake(&game.world);
            n.world.set_block(half + IVec3::Y, Block::AIR);
        }
    }
}

/// `RespawnAnchorBlock.useWithoutItem` ends in `setRespawnPosition(…, true)`,
/// as a bed's does: the player who used it reads so in chat, and nobody else.
#[test]
fn a_respawn_anchor_tells_whoever_set_it_in_their_chat() {
    use crate::world::utilities::respawn_anchor;
    let mut n = Night::hosted("anchor", &["Alex"]);
    let nether = std::sync::Arc::new(crate::world::terrain::Generator::for_dimension(1, Dimension::Nether));
    n.world = World::new_headless(nether, Default::default(), 4);
    n.dimension = Dimension::Nether;
    for (x, z) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
        n.world.load_test_column(IVec2::new(x, z), 63);
    }
    n.world.set_block(FOOT, respawn_anchor(1));
    n.session.inventory = Default::default();
    n.popup();
    let (yaw, pitch) = look_at_foot(n.session.player.eye());
    (n.session.player.yaw, n.session.player.pitch) = (yaw, pitch);
    for _ in 0..2 {
        n.use_button(true);
        n.use_button(false);
        assert_eq!(n.session.spawn_anchor, Some(FOOT));
        assert_eq!((n.chats("Respawn point set"), n.popup().as_str()), (1, ""), "once, and in chat");
    }
    n.player("Alex").inventory = Default::default();
    n.click(1, &|n| n.player("Alex").spawn_anchor == Some(FOOT));
    assert!(n.heard("Respawn point set"));
    assert_eq!(n.chats("Respawn point set"), 1, "the host has only their own");
}

fn custom_level(attributes: serde_json::Value, clock: Option<&str>) -> Dimension {
    use crate::world::{custom_dimension::Registry, world_type::WorldKind};
    use serde_json::json;

    let mut rules = json!({
        "min_y":-64, "height":384, "logical_height":384, "coordinate_scale":1,
        "has_ceiling":false, "has_skylight":true, "has_ender_dragon_fight":false,
        "infiniburn":"#minecraft:infiniburn_overworld", "ambient_light":0,
        "monster_spawn_block_light_limit":0, "monster_spawn_light_level":7,
        "attributes":attributes, "timelines":["day"]
    });
    if let Some(clock) = clock {
        rules["default_clock"] = json!(clock);
    }
    let stem = json!({"test:sleep":{"type":rules, "generator":WorldKind::Default.to_json()}});
    Registry::from_text(&stem.to_string()).unwrap().custom()[0]
}

#[test]
fn custom_beds_check_spawn_separately_and_keep_their_own_leave_rule() {
    use serde_json::json;

    let mut n = Night::hosted("type-beds", &[]);
    n.dimension = custom_level(
        json!({
            "gameplay/bed_rule":{"can_sleep":"never", "can_set_spawn":"always", "error_message":{"text":"Try the straw bed"}},
            "gameplay/straw_bed_rule":{"can_sleep":"always","can_set_spawn":"never","destroy_on_leave":false}
        }),
        Some("overworld"),
    );
    n.day_time = NOON;
    n.use_bed(FOOT);
    assert_eq!(n.popup(), "Try the straw bed");
    assert_eq!((n.session.sleeping_bed(), n.session.spawn_bed), (None, Some(FOOT)));

    let (foot, head) = (FOOT + 3 * IVec3::Z, HEAD + 3 * IVec3::Z);
    n.world.set_block(foot, straw_bed::half(Facing::East, false));
    n.world.set_block(head, straw_bed::half(Facing::East, true));
    n.use_bed(foot);
    n.update_sleep();
    assert_eq!((n.session.sleeping_bed(), n.session.spawn_bed), (Some(head), Some(FOOT)));
    n.session.sleeping = None;
    n.update_sleep();
    assert!(n.straw_bed_halves(head).is_some());

    n.dimension = custom_level(
        json!({
            "gameplay/bed_rule":{"can_sleep":"always","can_set_spawn":"never","destroy_on_leave":true},
            "gameplay/straw_bed_rule":{"can_sleep":"when_dark","can_set_spawn":"when_dark","destroy_on_leave":true}
        }),
        Some("overworld"),
    );
    n.session.player.pos = HERE;
    n.session.spawn_bed = None;
    n.use_bed(FOOT);
    n.update_sleep();
    assert_eq!((n.session.sleeping_bed(), n.session.spawn_bed), (Some(HEAD), None));
    n.session.sleeping = None;
    n.update_sleep();
    assert!(n.bed_at(FOOT).is_some(), "ordinary BedBlock has no destroy-on-leave effect");

    n.session.player.pos = HERE;
    n.use_bed(foot);
    assert_eq!((n.session.sleeping_bed(), n.session.spawn_bed), (None, None));
    n.day_time = MIDNIGHT;
    n.use_bed(foot);
    assert_eq!((n.session.sleeping_bed(), n.session.spawn_bed), (Some(head), Some(foot)));
    n.day_time = NOON;
    n.update_sleep();
    assert!(n.session.sleeping.is_none());
    assert_eq!(n.world.get_block(head), Some(Block::AIR));
    n.dimension = Dimension::Overworld;
}

#[test]
fn custom_beds_can_break_or_explode_under_an_open_sky() {
    use serde_json::json;

    let mut n = Night::hosted("type-blast", &[]);
    let rule = json!({"can_sleep":"always","can_set_spawn":"always","destroy_on_use":true,"error_message":"Gone"});
    n.dimension = custom_level(json!({"gameplay/bed_rule":rule,"gameplay/straw_bed_rule":rule}), None);
    let foot = FOOT + 3 * IVec3::Z;
    n.world.set_block(foot, straw_bed::half(Facing::East, false));
    n.world.set_block(foot + IVec3::X, straw_bed::half(Facing::East, true));
    n.use_bed(foot);
    assert_eq!(n.world.get_block(foot), Some(Block::AIR));
    assert_eq!(n.popup(), "Gone");
    assert!(n.bed_at(FOOT).is_some(), "the straw broke without an explosion");
    n.use_bed(FOOT);
    assert_eq!(n.world.get_block(HEAD), Some(Block::AIR));
    assert_eq!(n.world.get_block(FOOT), Some(Block::AIR));
    assert_eq!((n.session.sleeping_bed(), n.session.spawn_bed), (None, None));
    n.dimension = Dimension::Overworld;
}

#[test]
fn custom_clock_commands_and_wake_up_select_the_level_clock() {
    use serde_json::json;
    use voxelcraft::agent::{Command, TimeQuery};

    let mut n = Night::hosted("type-clock", &[]);
    let initial = n.clock();
    n.dimension = custom_level(json!({}), Some("minecraft:the_end"));
    let run = |n: &mut Night, command| n.host_command(Command::parse(command).unwrap());
    assert!(run(&mut n, "/time set noon").unwrap_err().contains("marker"));
    assert_eq!(run(&mut n, "/time set 30002").unwrap(), "Set time to 30002");
    assert!(run(&mut n, "/time set 30002").is_err());
    run(&mut n, "/time add 2").unwrap();
    assert_eq!(run(&mut n, "/time query time").unwrap(), "30004");
    assert_eq!(n.host_command(Command::TimeQuery(TimeQuery::Daytime)).unwrap(), "6004");
    assert_eq!(n.host_command(Command::TimeQuery(TimeQuery::Day)).unwrap(), "1");
    n.pass_the_night();
    assert_eq!((n.clock(), n.end_clock), (initial, 30004), "no wake-up marker in the End clock");
    n.dimension = custom_level(json!({}), None);
    assert!(run(&mut n, "/time set noon").unwrap_err().contains("No default clock"));
    assert!(run(&mut n, "/time query time").is_err());
    assert!(n.host_command(Command::TimeAdd(1)).is_err());
    assert!(n.host_command(Command::TimeQuery(TimeQuery::Gametime)).is_ok());
    assert_eq!((n.clock(), n.end_clock), (initial, 30004));
    n.dimension = custom_level(json!({}), Some("overworld"));
    n.pass_the_night();
    assert_eq!((n.clock(), n.end_clock), (96000, 30004));
    run(&mut n, "/time set 2.5d").unwrap();
    assert_eq!(n.clock(), 60000);
    run(&mut n, "/time set minecraft:noon").unwrap();
    assert_eq!(n.clock(), 78000, "advance across midnight to the marker");
    assert!(run(&mut n, "/time set noon").is_err());
    run(&mut n, "/time add -5d").unwrap();
    assert_eq!((n.clock(), n.end_clock), (0, 30004));
    for tick in 0..24_000u32 {
        n.day_time = f64::from(tick) / 24_000.0;
        assert_eq!(n.environment_day_tick(), tick);
    }
    n.dimension = Dimension::Overworld;
}
