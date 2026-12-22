//! v1.13 Track 12: the example mods of `sdk/examples`, compiled by
//! `scripts/build-mods.sh`, in real games. Without the script's folder
//! these tests are skipped.

use super::*;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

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
