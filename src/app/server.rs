//! v1.11 Track 0: the dedicated server, `voxelcraft --server [DIR]`
//! ([verification record](../../docs/verification/2026-12-11-v1.11-track-0-foundation.md)).
//!
//! Java's `DedicatedServer` runs the same game as the integrated server, with
//! no local player. So does this: the whole desktop simulation ([`Game`]),
//! with no window, renderer ([`super::Gpu`]) or audio device
//! ([`crate::audio::Audio::silent`]), and no host: [`Game::has_host`] is
//! false, so the host's session is an inert placeholder that is never ticked,
//! saved, shown, counted or targeted. Every level ticks as background levels
//! do for their LAN guests, the main one (always the Overworld) with the
//! world's own rules (weather, time, sleep, scheduled functions, raids).
//! Guests join over the LAN protocol as they join a desktop world opened to
//! LAN, and each is saved in its LAN profile.
//!
//! The server stops cleanly, saving everything, on a `stop` line on standard
//! input, at the end of standard input, or on SIGINT or SIGTERM; other lines
//! run as commands from the server itself (Java's console source).
//!
//! Seams for the later v1.11 tracks: [`Config`] (Track 1 fills it from
//! `server.properties`), [`Game::run_console_command`] (Track 1's console and
//! Track 2's admin commands), [`Game::admit_guest`] (Track 2's operators,
//! whitelist, bans and player limit) and [`Game::save_all`] (Track 1's
//! autosave).
//!
//! v1.11 Track 1 ([record](../../docs/verification/2026-12-11-v1.11-track-1-config-lifecycle.md)):
//! [`Config`] comes from `server.properties` ([`super::server_properties`]),
//! the log also goes to `logs/latest.log` ([`super::server_log`]), the
//! server autosaves every 6000 ticks and warns when it can't keep up, as
//! `MinecraftServer.runServer` and `tickServer` do.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::{Game, Gpu, Shell, settings, title};
use crate::Args;
use crate::simulation::difficulty::Difficulty;
use crate::world::storage::Storage;
use crate::world::world_type::{WorldKind, WorldOptions};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::rules::{GameMode, GameRules};
use voxelcraft::text::Text;

/// Java's `server-port` default.
pub const DEFAULT_PORT: u16 = 25565;

/// What a dedicated server runs with: Java 26.4's `server.properties`
/// (`DedicatedServerProperties`), read by [`Config::load`]; [`Config::new`]
/// is every default.
#[derive(Clone, Debug)]
pub struct Config {
    /// The server's folder: `--server DIR`, the current one by default.
    pub dir: PathBuf,
    /// `level-name`: the world's folder in [`Config::dir`] (`world`).
    pub level_name: String,
    /// `server-ip` and `server-port`: every interface, port 25565.
    pub address: SocketAddr,
    /// `level-seed` for a new world (`None`, empty: a random one).
    pub seed: Option<u64>,
    /// v1.14 Track 0: `level-type` as written (`minecraft:normal`),
    /// `generator-settings` (`{}`) and `generate-structures` (true) for a
    /// new world, and `--bonusChest`.
    pub level_type: String,
    pub generator_settings: serde_json::Value,
    pub generate_structures: bool,
    pub bonus_chest: bool,
    /// `gamemode`, `difficulty` and `hardcore` for a new world (survival,
    /// easy, false).
    pub game_mode: GameMode,
    pub difficulty: Difficulty,
    pub hardcore: bool,
    /// `view-distance` and `simulation-distance`, in chunks (10 each).
    pub view_distance: i32,
    pub simulation_distance: i32,
    /// `pause-when-empty-seconds` (60): with nobody online for this long,
    /// the server stops ticking until someone joins; 0 never pauses.
    pub pause_when_empty_seconds: u32,
    /// `motd` ("A Minecraft Server"), for the status.
    pub motd: String,
    /// `enable-status` (true): answer server-list pings.
    pub enable_status: bool,
    /// `hide-online-players` (false): send counts without a sample of names.
    pub hide_online_players: bool,
    /// v1.11 Track 2 (players and permissions; Track 1 reads them from
    /// `server.properties`): `max-players` (20), replacing the LAN's 8.
    pub max_players: u32,
    /// `white-list` (true, Java 26.4's default in a new file): only
    /// operators and `whitelist.json`'s players may join.
    pub white_list: bool,
    /// `enforce-whitelist` (false): turning the whitelist on or reloading
    /// it disconnects the players who aren't on it.
    pub enforce_whitelist: bool,
    /// `op-permission-level` (4): the level `/op` gives.
    pub op_permission_level: u8,
    /// `function-permission-level` (2): the level functions run at.
    pub function_permission_level: u8,
    /// `player-idle-timeout` in minutes (0, off): a player idle that long
    /// is disconnected.
    pub player_idle_timeout: u32,
    /// `spawn-protection` (16): the radius round the world spawn that only
    /// operators may build in; 0 is off.
    pub spawn_protection: u32,
    /// `allow-flight` (false). Guests' movement is simulated here from
    /// their input, so none can float: the kick it turns off can't happen.
    #[allow(dead_code)]
    pub allow_flight: bool,
    /// `force-gamemode` (false): every join puts the player in the default
    /// game mode.
    pub force_gamemode: bool,
    /// `log-ips` (true): the login line shows the player's address.
    pub log_ips: bool,
    /// `server-icon.png` in the server's folder (else the world's
    /// `icon.png`), when it is a 64 x 64 PNG (`MinecraftServer
    /// .loadStatusIcon`), for the status.
    pub server_icon: Option<Vec<u8>>,
}

impl Config {
    /// Java's defaults, for the server in `dir`.
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            level_name: "world".into(),
            address: SocketAddr::from((Ipv4Addr::UNSPECIFIED, DEFAULT_PORT)),
            seed: None,
            level_type: "minecraft:normal".into(),
            generator_settings: serde_json::json!({}),
            generate_structures: true,
            bonus_chest: false,
            game_mode: GameMode::Survival,
            difficulty: Difficulty::Easy,
            hardcore: false,
            view_distance: 10,
            simulation_distance: 10,
            pause_when_empty_seconds: 60,
            motd: "A Minecraft Server".into(),
            enable_status: true,
            hide_online_players: false,
            max_players: 20,
            white_list: true,
            enforce_whitelist: false,
            op_permission_level: 4,
            function_permission_level: 2,
            player_idle_timeout: 0,
            spawn_protection: 16,
            allow_flight: false,
            force_gamemode: false,
            log_ips: true,
            server_icon: None,
        }
    }

    /// The world a server creates when its folder has none
    /// (`DedicatedServerProperties.createDimensions` and `worldOptions`).
    /// A dedicated server has no Allow Cheats: operators decide who runs
    /// commands, so the world allows them. The error is for a world the
    /// game can't generate. Call it once the mods are loaded: a flat world's
    /// layers can name their blocks.
    fn new_world(&self) -> Result<title::NewWorld, String> {
        let kind = super::world_options::from_server(&self.level_type, &self.generator_settings)?;
        Ok(title::NewWorld {
            name: self.level_name.clone(),
            seed: self.seed,
            mode: self.game_mode,
            difficulty: if self.hardcore { Difficulty::Hard } else { self.difficulty },
            hardcore: self.hardcore,
            allow_commands: true,
            rules: Box::new(GameRules::default()),
            data_packs: None,
            options: WorldOptions { kind, structures: self.generate_structures },
            bonus_chest: self.bonus_chest,
        })
    }
}

/// The server's own state while it runs ([`Game::server`]).
pub(super) struct Server {
    pub config: Config,
    /// `MinecraftServer.emptyTicks`: ticks in a row with nobody online.
    empty_ticks: u32,
    /// v1.11 Track 1: `MinecraftServer.ticksUntilAutosave`.
    ticks_until_autosave: i32,
    /// v1.11 Track 2: operators, whitelist and bans
    /// ([`super::server_lists`]), read from the server's folder by [`open`].
    pub lists: super::server_lists::Lists,
    /// v1.11 Track 2: `/stop` ran (`MinecraftServer.halt`): the server
    /// stops after this tick.
    pub stopping: bool,
}

/// `MinecraftServer.AUTOSAVE_INTERVAL`: the first autosave's ticks.
const AUTOSAVE_INTERVAL: i32 = 6000;

/// `computeNextAutosaveInterval`: 300 seconds of ticks at the tick rate,
/// at least 100 (`MIMINUM_AUTOSAVE_TICKS`).
fn autosave_interval(tick_rate: f32) -> i32 {
    ((tick_rate * 300.0) as i32).max(100)
}

/// What one server tick does ([`Server::step`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// The game ticks.
    Tick,
    /// Nobody has been online for `pause-when-empty-seconds`: only
    /// connections and the console are handled. `first` on the tick it
    /// pauses, which saves the game.
    Paused { first: bool },
}

impl Server {
    pub(super) fn new(config: Config) -> Self {
        Self {
            config,
            empty_ticks: 0,
            ticks_until_autosave: AUTOSAVE_INTERVAL,
            lists: Default::default(),
            stopping: false,
        }
    }

    /// v1.11 Track 1: `tickServer`'s autosave count, once a tick: whether
    /// this tick autosaves. The count starts again when it runs out, saved
    /// or not; with saving off (`/save-off`, Java's `ServerLevel.noSave`)
    /// nothing is saved.
    pub(super) fn autosave_due(&mut self, tick_rate: f32, saving_off: bool) -> bool {
        self.ticks_until_autosave -= 1;
        if self.ticks_until_autosave > 0 {
            return false;
        }
        self.ticks_until_autosave = autosave_interval(tick_rate);
        !saving_off
    }

    /// `MinecraftServer.tickServer`'s pause: with nobody online (and no
    /// `/tick sprint`) for `pause-when-empty-seconds`, the server pauses,
    /// saving once and logging "Server empty for N seconds, pausing", and
    /// still handles connections and the console (`tickConnection`). A
    /// player joining resumes it.
    pub(super) fn step(&mut self, players: usize, sprinting: bool) -> Step {
        let threshold = self.config.pause_when_empty_seconds.saturating_mul(20);
        if threshold == 0 {
            return Step::Tick;
        }
        if players == 0 && !sprinting {
            self.empty_ticks = self.empty_ticks.saturating_add(1);
        } else {
            self.empty_ticks = 0;
        }
        if self.empty_ticks >= threshold {
            return Step::Paused { first: self.empty_ticks == threshold };
        }
        Step::Tick
    }
}

/// Prints a console line ([`super::console::Console::echo`]) as Java 26.4
/// logs what reaches the server: a player's chat with its unsigned tag
/// (`logChatMessage`; VoxelCraft's chat is never signed), anything else
/// as "System chat" (`MinecraftServer.sendSystemMessage`).
pub(super) fn print_line(line: &Text) {
    if super::console::is_player_chat(line) {
        log::info!("[Not Secure] {line}");
    } else {
        log::info!("System chat: {line}");
    }
}

/// v1.11 Track 1: `MinecraftServer.runServer`'s schedule, in nanoseconds
/// since the server started: when the next tick is due and when the last
/// "Can't keep up!" warning was.
pub(super) struct Pacing {
    pub next: u64,
    last_warning: Option<u64>,
}

/// `OVERLOADED_THRESHOLD_NANOS` (one second) and
/// `OVERLOADED_WARNING_INTERVAL_NANOS` (ten seconds).
const OVERLOADED_NANOS: u64 = 1_000_000_000;
const OVERLOADED_WARNING_NANOS: u64 = 10_000_000_000;

impl Pacing {
    pub(super) fn new(now: u64) -> Self {
        Self { next: now, last_warning: None }
    }

    /// Before a tick of `tick` nanoseconds at `now`: more than a second
    /// and 20 ticks behind (two seconds at 20 a second), and 10 seconds
    /// and 100 ticks since the last warning (15 seconds), it is time to
    /// warn: the milliseconds and ticks behind, which the schedule skips.
    /// A sprint (`/tick sprint`) runs at once and resets both. Then the
    /// next tick is due a tick later.
    pub(super) fn before_tick(&mut self, now: u64, tick: u64, sprinting: bool) -> Option<(u64, u64)> {
        if sprinting {
            self.next = now;
            self.last_warning = Some(now);
            return None;
        }
        let mut warning = None;
        let behind = now.saturating_sub(self.next);
        let quiet = self
            .last_warning
            .is_none_or(|last| self.next.saturating_sub(last) >= OVERLOADED_WARNING_NANOS + 100 * tick);
        if behind > OVERLOADED_NANOS + 20 * tick && quiet {
            let ticks = behind / tick.max(1);
            warning = Some((behind / 1_000_000, ticks));
            self.next += ticks * tick;
            self.last_warning = Some(self.next);
        }
        self.next += tick;
        warning
    }
}

/// Set by SIGINT or SIGTERM, or (v1.12 Track 2) by a Windows console's
/// Ctrl+C, Ctrl+Break or close.
pub(super) static SIGNALLED: AtomicBool = AtomicBool::new(false);

/// v1.12 Track 2: set once the server has stopped and saved, which a
/// Windows console's close waits for ([`console_control::console_event`]).
static STOPPED: AtomicBool = AtomicBool::new(false);

/// SIGINT (Ctrl+C) and SIGTERM stop the server cleanly, as Java's shutdown
/// hook does (`Main`: `dedicatedServer.halt(true)`). The C library's
/// `signal` is in every target's standard library, so no crate is needed.
#[cfg(unix)]
fn install_signals() {
    extern "C" fn on_signal(_: i32) {
        SIGNALLED.store(true, Ordering::SeqCst);
    }
    unsafe extern "C" {
        fn signal(signum: i32, handler: extern "C" fn(i32)) -> usize;
    }
    const SIGINT: i32 = 2;
    const SIGTERM: i32 = 15;
    // SAFETY: the handler only stores to an atomic, which is
    // async-signal-safe; `signal` is called before any other thread
    // could install one.
    unsafe {
        signal(SIGINT, on_signal);
        signal(SIGTERM, on_signal);
    }
}

/// v1.12 Track 2: a Windows console's control events, which Windows
/// hands the handler [`install_signals`] adds. Compiled for tests
/// everywhere; only Windows has the events.
#[cfg(any(windows, test))]
mod console_control {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    /// `wincon.h`'s events.
    pub(super) const CTRL_C_EVENT: u32 = 0;
    pub(super) const CTRL_BREAK_EVENT: u32 = 1;
    pub(super) const CTRL_CLOSE_EVENT: u32 = 2;
    pub(super) const CTRL_LOGOFF_EVENT: u32 = 5;
    pub(super) const CTRL_SHUTDOWN_EVENT: u32 = 6;

    /// The longest a close waits for the save. Windows ends the process
    /// when the handler returns, or about five seconds after a close (its
    /// timeout for `CTRL_CLOSE_EVENT`) if it hasn't, so in practice that
    /// timeout is the limit; this one only keeps a handler from waiting
    /// forever.
    pub(super) const CLOSE_WAIT: Duration = Duration::from_secs(30);

    /// What the server does with a Windows console event, on the thread
    /// Windows starts for it: true when it is handled. Ctrl+C and
    /// Ctrl+Break ask for the same clean stop as SIGINT and return at
    /// once, so the server carries on until it has saved and exits by
    /// itself. Closing the console (or logging off and shutting down,
    /// which reach a server run as a service) ends the process as soon as
    /// the handler returns, so the handler asks for the stop and then
    /// waits until the server has saved (`stopped`), or `wait` at most.
    /// Other events are left to the next handler.
    pub(super) fn console_event(event: u32, signalled: &AtomicBool, stopped: &AtomicBool, wait: Duration) -> bool {
        match event {
            CTRL_C_EVENT | CTRL_BREAK_EVENT => {
                signalled.store(true, Ordering::SeqCst);
                true
            }
            CTRL_CLOSE_EVENT | CTRL_LOGOFF_EVENT | CTRL_SHUTDOWN_EVENT => {
                signalled.store(true, Ordering::SeqCst);
                let until = Instant::now() + wait;
                while !stopped.load(Ordering::SeqCst) && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(10));
                }
                true
            }
            _ => false,
        }
    }
}

/// v1.12 Track 2: on Windows the console's Ctrl+C, Ctrl+Break and close
/// stop the server cleanly, as SIGINT and SIGTERM do elsewhere
/// ([`console_control::console_event`]). Without a handler Windows ends
/// the process at once and nothing is saved. `SetConsoleCtrlHandler` is
/// kernel32's, which every Windows program links, so no crate is needed.
#[cfg(windows)]
fn install_signals() {
    type Handler = unsafe extern "system" fn(u32) -> i32;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(handler: Option<Handler>, add: i32) -> i32;
    }
    unsafe extern "system" fn on_console_event(event: u32) -> i32 {
        use console_control::{CLOSE_WAIT, console_event};
        i32::from(console_event(event, &SIGNALLED, &STOPPED, CLOSE_WAIT))
    }
    // SAFETY: the handler only reads and stores atomics and sleeps; it is
    // added once, before the server's other threads start.
    if unsafe { SetConsoleCtrlHandler(Some(on_console_event), 1) } == 0 {
        log::warn!("Couldn't handle the console's Ctrl+C and close: {}", std::io::Error::last_os_error());
    }
}

#[cfg(not(any(unix, windows)))]
fn install_signals() {}

/// Only EOF requests a stop. Decode whole lines so malformed input can't
/// run part of a command, and propagate read errors to the console thread.
fn read_console_lines(input: impl std::io::BufRead, tx: mpsc::Sender<Option<String>>) -> std::io::Result<()> {
    for bytes in input.split(b'\n') {
        let Ok(mut line) = String::from_utf8(bytes?) else {
            log::warn!("Ignoring console line with invalid UTF-8");
            continue;
        };
        line.truncate(line.trim_end_matches('\r').len());
        if tx.send(Some(line)).is_err() {
            return Ok(());
        }
    }
    let _ = tx.send(None);
    Ok(())
}

/// The console: standard input's lines, then `None` at its end
/// (`DedicatedServer`'s console thread).
fn read_console() -> mpsc::Receiver<Option<String>> {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new().name("Server console handler".into()).spawn(move || {
        if let Err(e) = read_console_lines(std::io::stdin().lock(), tx) {
            log::error!("Failed to read console input: {e}");
        }
    });
    if let Err(e) = spawned {
        log::error!("Exception handling console input: {e}");
    }
    rx
}

/// Logs to standard output as Java's server console does:
/// `[HH:MM:SS] [Server thread/INFO]: message`, local time. v1.11 Track 1:
/// and to `logs/latest.log` in the server's folder, the last run's moved to
/// a dated archive first ([`super::server_log`]).
fn init_logging(dir: &std::path::Path) {
    use std::io::Write;
    let mut logger =
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,voxelcraft=info"));
    let tee = super::server_log::Tee::open(dir.join("logs"));
    logger.target(env_logger::Target::Pipe(Box::new(tee)));
    logger.format(|buf, record| {
        let t = super::title::worlds::local_clock().rem_euclid(86_400);
        let thread = std::thread::current();
        let name = thread.name().filter(|n| *n != "main").unwrap_or("Server thread");
        writeln!(
            buf,
            "[{:02}:{:02}:{:02}] [{name}/{}]: {}",
            t / 3600,
            t / 60 % 60,
            t % 60,
            record.level(),
            record.args()
        )
    });
    let _ = logger.try_init();
}

/// Runs the server in `dir` until it is stopped. Returns the process's
/// exit code: 0 after a clean stop, 1 when the world couldn't be saved. `--port` and `--seed` stand in for
/// `server-port` and `level-seed` (Java's `--port`), and `--bonusChest` asks a new world for one.
pub fn run(args: &Args, dir: PathBuf) -> i32 {
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("Can't use the server folder {}: {e}", dir.display());
        return 1;
    }
    init_logging(&dir);
    install_signals();
    let console = read_console();
    log::info!("Starting VoxelCraft server version {}", env!("CARGO_PKG_VERSION"));
    log::info!("Loading properties");
    let mut config = match Config::load(dir) {
        Ok(config) => config,
        Err(e) => {
            log::error!("Failed to start the server: {e}");
            return 1;
        }
    };
    if let Some(port) = args.server_port {
        config.address.set_port(port);
    }
    if args.seed.is_some() {
        config.seed = args.seed;
    }
    config.bonus_chest = args.bonus_chest;
    let Some(mut game) = open(args, config) else { return 1 };
    game.load_server_icon();
    let clock = Instant::now();
    let nanos = || clock.elapsed().as_nanos() as u64;
    let mut pacing = Pacing::new(nanos());
    loop {
        // `tickConnection`: the console, then the guests' packets, even
        // while paused.
        let mut stop = SIGNALLED.load(Ordering::SeqCst);
        while let Ok(line) = console.try_recv() {
            match line {
                Some(line) if !stop => stop = !game.server_console_line(&line),
                Some(_) => {}
                // End of input: stop, as the v1.11 plan asks.
                None => stop = true,
            }
        }
        if stop || game.server_stopping() {
            break;
        }
        // 20 ticks a second (or `/tick rate`'s), catching up after slow
        // ticks, and two seconds behind skipping what's left with Java's
        // warning, at most once in 15 seconds.
        let tick = game.tick_rate.nanos_per_tick();
        if let Some((ms, ticks)) = pacing.before_tick(nanos(), tick, game.tick_rate.sprinting()) {
            log::warn!("Can't keep up! Is the server overloaded? Running {ms}ms or {ticks} ticks behind");
        }
        game.poll_lan();
        game.poll_mods();
        // v1.11 Track 2: a guest's `/stop`.
        if game.server_stopping() {
            break;
        }
        game.server_step();
        game.poll_region_storage();
        let now = nanos();
        if pacing.next > now {
            std::thread::sleep(Duration::from_nanos(pacing.next - now));
        }
    }
    let code = if game.stop_server() { 0 } else { 1 };
    // v1.12 Track 2: a closing Windows console may end the process now.
    STOPPED.store(true, Ordering::SeqCst);
    code
}

/// Opens (or creates) the server's world and starts listening: the game
/// ready to tick, or `None` once what went wrong is logged. The log follows
/// `DedicatedServer.initServer`: the default game type, the address, the
/// offline-mode warning, the level, "Done", and a first save.
pub(super) fn open(args: &Args, config: Config) -> Option<Game> {
    if let Err(e) = std::fs::create_dir_all(&config.dir) {
        log::error!("Can't use the server folder {}: {e}", config.dir.display());
        return None;
    }
    let level = config.level_name.clone();
    // v1.13 Track 0: before anything reads the block tables.
    let mods_dir = config.dir.join("mods");
    if super::mods::world_in_mods(args, &mods_dir, &config.dir.join(&level)) {
        log::error!(
            "level-name can't be \"{level}\": that is the server's mods folder. Rename the world's folder and change level-name in server.properties, or start with --no-mods."
        );
        return None;
    }
    let mods = super::mods::load(args, Some(&mods_dir));
    let storage = Storage::for_world(config.dir.join(&level));
    if let Some(e) = super::linked_world(storage.dir(), &level) {
        log::error!("{e}");
        return None;
    }
    // One process per world, as for the desktop game (Java's `session.lock`).
    let lock = match storage.lock() {
        Ok(lock) => lock,
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
            log::error!("The world \"{level}\" is open in another VoxelCraft; close it there first");
            return None;
        }
        Err(e) => {
            log::error!("Can't open the world \"{level}\": {e}");
            return None;
        }
    };
    let existing = match super::read_level(&storage, false) {
        Ok(level) => level,
        Err(e) => {
            log::error!("Can't open the world \"{level}\": {}. Nothing was changed.", e.message());
            return None;
        }
    };
    // v1.13 Track 9: before the port is taken or anything is written.
    if !super::mods::server_may_open(args, &mods, &level, existing.as_ref()) {
        return None;
    }
    // v1.14 Track 0: a world of a kind this version can't read or make.
    let made_now = existing.is_none();
    if made_now {
        log::info!("No existing world data, creating new world");
    }
    let new = match made_now.then(|| config.new_world()).transpose() {
        Ok(new) => new,
        Err(e) => {
            log::error!("Can't create the world \"{level}\": {e}");
            return None;
        }
    };
    if let Err(e) = super::world_options::starting(existing.as_ref(), new.as_ref(), args) {
        log::error!("Can't open the world \"{level}\": {e}");
        return None;
    }
    // Java logs the enum's own name (`GameType.toString`).
    log::info!("Default game type: {}", config.game_mode.name().to_uppercase());
    // Java names the address before it binds; this names the port bound,
    // which port 0 chooses.
    let ip = if config.address.ip().is_unspecified() { "*".to_string() } else { config.address.ip().to_string() };
    let listener = match voxelcraft::lan::Listener::bind(config.address) {
        Ok(listener) => {
            log::info!("Starting VoxelCraft server on {ip}:{}", listener.address.port());
            listener
        }
        Err(e) => {
            log::info!("Starting VoxelCraft server on {ip}:{}", config.address.port());
            log::warn!("**** FAILED TO BIND TO PORT!");
            log::warn!("The exception was: {e}");
            log::warn!("Perhaps a server is already running on that port?");
            return None;
        }
    };
    // VoxelCraft has no accounts: `online-mode` is always false.
    log::warn!("**** SERVER IS RUNNING IN OFFLINE/INSECURE MODE!");
    log::warn!("The server will make no attempt to authenticate usernames. Beware.");
    log::warn!(
        "While this makes the game possible to play without internet access, it also opens up the ability for hackers to connect with any username they choose."
    );
    log::info!("Preparing level \"{level}\"");
    // `setInitialSpawn` searches for one unless the world is a debug one.
    if new.as_ref().is_some_and(|n| n.options.kind != WorldKind::Debug) {
        log::info!("Selecting global world spawn...");
    }
    let started = Instant::now();
    let mut data = if args.safe_mode {
        super::startup::WorldData::safe_mode(&storage, existing)
    } else {
        match super::startup::WorldData::open(&storage, existing, new.as_ref(), &mods) {
            Ok(data) => data,
            Err(e) => {
                log::error!("Can't open the world \"{level}\": {e} You can use --safeMode to load only vanilla.");
                return None;
            }
        }
    };
    if let Err(e) = data.initialize(&storage, new.as_ref(), args, &mods) {
        log::error!("{e}");
        return None;
    }
    // `view-distance` and `simulation-distance`, clamped as `ChunkMap`
    // does (2–32); LAN guests also stop at `LAN_VIEW_MAX`.
    let mut settings = settings::Settings {
        render_distance: config.view_distance.clamp(2, 32),
        simulation_distance: config.simulation_distance.clamp(2, 32),
        ..Default::default()
    };
    let packs = super::resource_packs::Packs::load(None, &[], &mut settings, &[]);
    let shell = Shell {
        renderer: Gpu::none(),
        audio: crate::audio::Audio::silent(),
        settings,
        settings_path: None,
        session_options: Default::default(),
        updates: crate::update::Updater::new(&config.dir, crate::update::Source::GitHub, false),
        packs,
        gilrs: None,
        loading: None,
        mods,
    };
    let mut game = Game::start(shell, args, &config.dir, &level, new, data);
    game.session_lock = Some(lock);
    game.console.echo = true;
    // `initServer`: `gamemode` is the world's default game mode at every
    // start, and `loadLevel`'s `forceDifficulty` sets `difficulty` past the
    // lock (Hard in Hardcore, which is the world's own).
    // A new debug world has set its own since (`setupDebugLevel`).
    if !(made_now && game.is_debug_world()) {
        game.default_mode = config.game_mode;
        game.lan.mode = config.game_mode;
    }
    game.difficulty = if game.hardcore { Difficulty::Hard } else { config.difficulty };
    // Nothing despawns in a frozen game, as a debug world is.
    if game.difficulty == Difficulty::Peaceful && !game.tick_rate.frozen() {
        game.mobs.entities.despawn_hostiles();
    }
    // Java 26.4 moved `pvp` from the properties to the `pvp` game rule
    // (on by default). VoxelCraft doesn't store that rule yet, so players
    // can hurt each other on a server, as Java's default.
    game.lan.pvp = true;
    // v1.11 Track 2: `DedicatedPlayerList` reads (and creates) the lists.
    let mut server = Server::new(config);
    server.lists = super::server_lists::Lists::load(&server.config.dir);
    game.server = Some(server);
    // Every chunk the main level holds is a server's: none is meshed.
    game.world.set_background(true);
    game.prepare_levels(made_now.then_some(started));
    game.lan.host = Some(listener);
    game.lan.status.mods = game.hosted_mods();
    game.open_mods();
    log::info!("Done ({:.3}s)! For help, type \"help\"", started.elapsed().as_secs_f64());
    // `initServer` ends with a full save (`saveEverything(false, true, true)`).
    game.save_everything(false);
    Some(game)
}

/// Whether `bytes` are a PNG `width` x `height` (`PngInfo.fromBytes`: the
/// signature and the `IHDR` chunk's size).
fn png_size(bytes: &[u8]) -> Result<(u32, u32), String> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    if bytes.len() < 24 || bytes[..8] != SIGNATURE {
        return Err("Bad PNG Signature".into());
    }
    if &bytes[12..16] != b"IHDR" {
        return Err("Bad PNG IHDR chunk".into());
    }
    let int = |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    Ok((int(16), int(20)))
}

/// `MinecraftServer.loadStatusIcon`: `server-icon.png` in `dir`, else the
/// world's `icon.png`, when it is 64 x 64; any other is logged and ignored.
fn status_icon(dir: &std::path::Path, world: &std::path::Path) -> Option<Vec<u8>> {
    let path =
        [dir.join("server-icon.png"), world.join(voxelcraft::title::icon::FILE)].into_iter().find(|p| p.is_file())?;
    let checked = std::fs::read(&path).map_err(|e| e.to_string()).and_then(|bytes| match png_size(&bytes)? {
        (64, 64) => Ok(bytes),
        (w, h) => Err(format!("Invalid world icon size [{w}, {h}], but expected [64, 64]")),
    });
    checked.map_err(|e| log::error!("Couldn't load server icon: {e}")).ok()
}

impl Game {
    /// v1.11 Track 0: whether the game has a host player: a dedicated
    /// server ([`super::server`]) has none.
    pub(super) fn has_host(&self) -> bool {
        self.server.is_none()
    }

    /// v1.11 Track 0: whether the host is in the level swapped in: there is
    /// one, and no background level is ticking.
    pub(super) fn host_here(&self) -> bool {
        self.has_host() && !self.unattended
    }

    /// Host body visible to the level. During the End credits the host's
    /// own tick continues, but the player has already left the world.
    pub(super) fn host_present(&self) -> bool {
        self.host_here() && self.credits.is_none()
    }

    /// v1.11 Track 2: whether `/stop` has run.
    pub(super) fn server_stopping(&self) -> bool {
        self.server.as_ref().is_some_and(|s| s.stopping)
    }

    /// The players online: the active LAN guests, in every level and on
    /// their way between levels.
    fn online_players(&self) -> usize {
        self.lan.peers.iter().filter(|p| p.profile_name().is_some()).count()
    }

    /// One server tick: `tickServer`, paused while nobody is online.
    fn server_step(&mut self) {
        let players = self.online_players();
        let sprinting = self.tick_rate.sprinting();
        let Some(server) = self.server.as_mut() else { return };
        match server.step(players, sprinting) {
            Step::Paused { first } => {
                let seconds = server.config.pause_when_empty_seconds;
                // v1.16 Track 0: no level streams, which would do this.
                self.world.renew_at_once();
                self.levels.iter_mut().for_each(|l| l.world.renew_at_once());
                self.idle_mods();
                if first {
                    log::info!("Server empty for {seconds} seconds, pausing");
                    self.server_autosave();
                }
            }
            Step::Tick => {
                // What the guests and the tickets reach loads (the main level
                // is a background one: nothing is meshed), lit before the
                // tick reads it.
                let centers = self.agents.chunk_loading_positions(&self.gamerules);
                self.world.set_player_centers(&centers);
                self.world.update_background();
                if sprinting {
                    self.sprint_ticks();
                } else {
                    self.world.update_block_light();
                    let started = Instant::now();
                    self.tick();
                    let took = started.elapsed();
                    self.lan.stats_tick_secs += took.as_secs_f64();
                    self.lan.stats_tick_max = self.lan.stats_tick_max.max(took.as_secs_f64());
                    self.tick_rate.record(took.as_nanos() as u64, false);
                    self.send_lan_state();
                    self.count_autosave();
                }
            }
        }
        self.sprint_reports();
    }

    /// `tickServer`'s autosave count, for each tick a dedicated server runs,
    /// `/tick sprint`'s included ([`Game::sprint_ticks`]).
    pub(super) fn count_autosave(&mut self) {
        let (rate, off) = (self.tick_rate.rate(), self.server_saving_off);
        if self.server.as_mut().is_some_and(|s| s.autosave_due(rate, off)) {
            self.server_autosave();
        }
    }

    /// v1.11 Track 1: `MinecraftServer.autoSave`, which logs nothing at
    /// Java's info level. Nothing is saved while saving is off.
    fn server_autosave(&mut self) {
        if self.server_saving_off {
            return;
        }
        log::debug!("Autosave started");
        self.autosave();
        log::debug!("Autosave finished");
    }

    /// v1.11 Track 1: `saveEverything`: everything saved, waiting until it
    /// is on disk; unless `silent`, with `saveAllChunks`'s line for each
    /// level.
    pub(super) fn save_everything(&mut self, silent: bool) {
        if !silent {
            self.log_level_saves();
        }
        self.save_all();
    }

    /// `saveAllChunks`'s "Saving chunks for level" lines, one for each of
    /// the world's levels.
    fn log_level_saves(&self) {
        let builtins = crate::world::terrain::Dimension::BUILTINS;
        for level in builtins.iter().chain(self.data_packs.dimensions.custom()) {
            log::info!("Saving chunks for level 'ServerLevel[{}]'/{}", self.world_name, level.id());
        }
    }

    /// v1.11 Track 1: the status icon, read once the server is up
    /// (`runServer`, after `initServer`).
    fn load_server_icon(&mut self) {
        let Some(server) = &mut self.server else { return };
        let world = server.config.dir.join(&server.config.level_name);
        server.config.server_icon = status_icon(&server.config.dir, &world);
        // v1.11 integration: the status a ping gets (Track 3) is the
        // server's `motd`, `max-players` and icon
        // (`DedicatedServer.buildServerStatus`).
        self.lan.status = voxelcraft::lan::status::Info {
            motd: server.config.motd.clone(),
            max_players: server.config.max_players as usize,
            favicon: server.config.server_icon.clone(),
            mods: std::mem::take(&mut self.lan.status.mods),
        };
    }

    /// v1.11 Track 1: the game mode a joining player is put in: on a
    /// dedicated server, the default one when `force-gamemode` is on
    /// (`DedicatedServer.getForcedGameType`, whatever the player's level);
    /// in a world opened to LAN, the default one for a player without
    /// commands outside Hardcore (v1.0 R17d).
    pub(super) fn forced_game_mode(&self, level: PermissionLevel) -> Option<voxelcraft::rules::GameMode> {
        match &self.server {
            Some(server) => server.config.force_gamemode.then_some(self.lan.mode),
            None => (!self.hardcore && level < PermissionLevel::Gamemasters).then_some(self.lan.mode),
        }
    }

    /// v1.11 Track 1: whether `/defaultgamemode` puts the players in the
    /// new mode at once (`enforceGameTypeForPlayers(getForcedGameType())`):
    /// on a server with `force-gamemode` on, in a LAN world outside
    /// Hardcore.
    pub(super) fn enforces_default_mode(&self) -> bool {
        match &self.server {
            Some(server) => server.config.force_gamemode,
            None => !self.hardcore,
        }
    }

    /// A line typed on the server's console, run as a command from the
    /// server. False once it stops the server (`/stop`).
    pub(super) fn server_console_line(&mut self, line: &str) -> bool {
        let command = line.trim().trim_start_matches('/');
        if command.is_empty() {
            return true;
        }
        for text in self.run_console_command(command) {
            self.console.push(text);
        }
        !self.server_stopping()
    }

    /// v1.11 Track 0: runs a command line as the server itself
    /// (`DedicatedServer.handleConsoleInputs`, `createCommandSourceStack`):
    /// no entity, at the world spawn in its own level, named `Server`, with
    /// the owner's permission level (4). Returns its feedback and errors.
    /// Java's server source always hears its own feedback
    /// (`MinecraftServer.acceptsSuccess`), whatever `send_command_feedback`
    /// says. Track 1's console and Track 2's admin commands start here.
    pub(super) fn run_console_command(&mut self, input: &str) -> Vec<Text> {
        let input = input.trim().trim_start_matches('/');
        // v1.13 Track 7: unless a mod refuses it.
        if !self.command_typed(None, input) {
            return Vec::new();
        }
        let level = PermissionLevel::Owners;
        if let Some(lines) = self.help_command(level, super::server_admin::Caller::Server, input) {
            return lines;
        }
        // v1.11 Track 2: the operator commands.
        if let Some(lines) = self.admin_command(super::server_admin::Caller::Server, input) {
            self.apply_admin_outputs();
            return lines;
        }
        let spawn = self.world_spawn;
        let reply = self.with_command_server(None, |server, _| server.run_as_server(level, spawn, input));
        let Some(reply) = reply else { return vec![Text::from("The server isn't running a world")] };
        let errors = reply.error_texts();
        // v1.12 Track 6: with Java's styles.
        let lines: Vec<Text> = reply.feedback_texts().into_iter().chain(errors).collect();
        self.apply_command_outputs();
        lines
    }

    /// v1.11 Track 0: saves everything: every level, the guests' player
    /// data and the level file, waiting until it is on disk (`saveAll`'s
    /// players then `saveAllChunks`). Track 1's autosave and `/save-all`
    /// call this.
    pub(super) fn save_all(&mut self) {
        self.save();
    }

    /// `MinecraftServer.stopServer`: everything is saved, the guests' player
    /// data with it, then the guests are told the server closed (the order
    /// the desktop game quits in). False when the world couldn't be saved.
    pub(super) fn stop_server(&mut self) -> bool {
        log::info!("Stopping server");
        self.get_everyone_up();
        self.close_mods();
        log::info!("Saving players");
        log::info!("Saving worlds");
        self.log_level_saves();
        self.save_all();
        self.close_lan("Server closed");
        voxelcraft::world::custom_dimension::Registry::default().install();
        voxelcraft::datapack::active::reset();
        match self.save_error.take() {
            Some(e) => {
                log::error!("The world couldn't be saved: {e}");
                false
            }
            None => {
                log::info!("Saved the world");
                true
            }
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    mod books_lore;
    mod kept_land;

    use super::*;
    use voxelcraft::lan::{Connection, Packet};

    /// The one logger these tests have, as a program can't have two. It
    /// prints warnings, which libtest shows with the failing test they come
    /// from: open() logs the cause of a startup failure before it returns
    /// None, bind errors included. It keeps what mods write, with the thread.
    pub(in crate::app) struct TestLog {
        print: env_logger::Logger,
        pub mods: std::sync::Mutex<Vec<(std::thread::ThreadId, String)>>,
    }

    impl TestLog {
        fn keeps(about: &log::Metadata) -> bool {
            about.target() == "voxelcraft::mods" && about.level() <= log::Level::Info
        }
    }

    impl log::Log for TestLog {
        fn enabled(&self, about: &log::Metadata) -> bool {
            Self::keeps(about) || self.print.enabled(about)
        }
        fn log(&self, r: &log::Record) {
            self.print.log(r);
            if Self::keeps(r.metadata()) {
                self.mods.lock().unwrap().push((std::thread::current().id(), r.args().to_string()));
            }
        }
        fn flush(&self) {}
    }

    /// The tests' logger, set up by the first test that asks.
    pub(in crate::app) fn test_log() -> &'static TestLog {
        static LOG: std::sync::OnceLock<TestLog> = std::sync::OnceLock::new();
        static SET: std::sync::Once = std::sync::Once::new();
        let log = LOG.get_or_init(|| TestLog {
            print: env_logger::Builder::new().filter_level(log::LevelFilter::Warn).is_test(true).build(),
            mods: Default::default(),
        });
        SET.call_once(|| {
            log::set_logger(log).expect("no other test sets a logger");
            log::set_max_level(log::LevelFilter::Info);
        });
        log
    }

    fn server(seconds: u32) -> Server {
        let mut config = Config::new(PathBuf::from("."));
        config.pause_when_empty_seconds = seconds;
        Server::new(config)
    }

    /// A server game on a new world in a folder under `target/`, listening
    /// on a free local port.
    #[track_caller]
    pub(in crate::app) fn open_test_server(name: &str) -> (Game, PathBuf) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        // Two tests may exercise the same scenario concurrently. A label
        // and the process id alone would make them clear each other's saves.
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let run = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-servers")
            .join(format!("{name}-{}-{run}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        (start_test_server(&dir), dir)
    }

    #[track_caller]
    pub(in crate::app) fn start_test_server(dir: &std::path::Path) -> Game {
        try_start_test_server(dir, &[]).expect("the server opens")
    }

    /// With a configuration that differs from [`test_config`]'s.
    #[track_caller]
    pub(in crate::app) fn start_test_server_with(config: Config) -> Game {
        try_start(&[], config).expect("the server opens")
    }

    /// With `extra` options after `--server`.
    pub(in crate::app) fn try_start_test_server(dir: &std::path::Path, extra: &[&str]) -> Option<Game> {
        try_start(extra, test_config(dir))
    }

    fn try_start(extra: &[&str], config: Config) -> Option<Game> {
        test_log();
        let options = ["--server".to_string(), config.dir.display().to_string()];
        let args = crate::parse_args_from(options.into_iter().chain(extra.iter().map(|a| a.to_string()))).unwrap();
        let mut game = open(&args, config)?;
        // Guests start where the tests' chests, beds and mobs are, not up to
        // ten blocks away.
        game.gamerules.set("respawn_radius", "0").unwrap();
        Some(game)
    }

    pub(in crate::app) fn test_config(dir: &std::path::Path) -> Config {
        let mut config = Config::new(dir.to_owned());
        config.address = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
        config.seed = Some(1);
        // Java 26.4's `white-list` is on by default; these guests aren't on it.
        config.white_list = false;
        config
    }

    fn join_alex(game: &mut Game) -> Connection {
        join_player(game, "Alex")
    }

    pub(in crate::app) fn join_player(game: &mut Game, name: &str) -> Connection {
        let online = game.online_guests().len();
        let mut client = Connection::connect(game.lan.host.as_ref().unwrap().address, name).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while game.online_guests().len() == online {
            game.poll_lan();
            let _ = client.poll();
            assert!(Instant::now() < deadline, "{name} joins");
            std::thread::sleep(Duration::from_millis(5));
        }
        client
    }

    pub(in crate::app) fn test_merchant(entities: &mut crate::entity::Entities, pos: glam::DVec3) -> u64 {
        use crate::entity::villager::{Profession, level_offers};
        entities.spawn(crate::entity::MobKind::Villager, pos);
        let merchant = entities.mobs.last_mut().unwrap();
        merchant.age = 0;
        let v = merchant.villager.as_mut().unwrap();
        v.profession = Profession::Farmer;
        v.offers[0] = Some(level_offers(Profession::Farmer, 1)[0]);
        v.id
    }

    #[test]
    fn frozen_levels_release_closed_merchants_and_tick_only_their_players() {
        use crate::entity::{Entities, PlayerId};
        use crate::world::terrain::Dimension;
        use glam::DVec3;
        use voxelcraft::session::{PlayerSession, stats::Custom};

        let (mut game, dir) = open_test_server("frozen-customers");
        let pos = game.session.player.pos;
        game.agents.insert("Alex".into(), voxelcraft::agent::Agent::new(pos));
        game.agents.players.get_mut("Alex").unwrap().dimension = Some(Dimension::Nether);
        let _client = join_alex(&mut game);
        let i = game.level_index(Dimension::Nether).unwrap();
        let next = PlayerSession::new(PlayerId(99), pos);
        // Entities leave with their chunks in a frozen game as well, so the
        // merchants need land that stays.
        let (x, z) = (pos.x as i32 + 1, pos.z as i32);
        game.run_console_command(&format!("forceload add {x} {z}"));
        game.run_console_command(&format!("execute in minecraft:the_nether run forceload add {x} {z}"));
        let deadline = Instant::now() + Duration::from_secs(20);
        while !(game.world.column_loaded(x, z) && game.levels[i].world.column_loaded(x, z)) {
            assert!(Instant::now() < deadline, "the forced chunks load");
            game.world.set_player_centers(&[]);
            game.world.update_background();
            game.tick();
            std::thread::sleep(Duration::from_millis(5));
        }
        game.run_console_command("tick freeze");
        let closed = |entities: &mut Entities| {
            let id = test_merchant(entities, pos + DVec3::X);
            let mut customer = PlayerSession::new(PlayerId(42), pos);
            assert!(customer.begin_trade(entities, id));
            assert!(!next.can_trade_with(entities, id));
            customer.close_menu(entities, &mut voxelcraft::crafting::Grid::new(2));
            assert!(next.can_trade_with(entities, id), "releases immediately, before the next tick");
            id
        };
        let here = closed(&mut game.mobs.entities);
        let there = closed(&mut game.levels[i].entities);
        let play_time = |g: &Game| g.levels[i].players["Alex"].agent.session.stats.get(Custom::PlayTime);
        let before = play_time(&game);
        let clocks = |g: &Game| (g.world.maps.game_ticks, g.levels[i].world.maps.game_ticks);
        let time = clocks(&game);
        game.tick();
        assert!(!game.tick_rate.runs_normally());
        assert_eq!(clocks(&game), time);
        assert_eq!(play_time(&game), before + 1);
        assert!(next.can_trade_with(&game.mobs.entities, here));
        assert!(next.can_trade_with(&game.levels[i].entities, there));
        // A guest teleported beyond the loaded area must get new terrain
        // while the rest of the level, including the clock, stays frozen.
        let far = DVec3::new(8192.5, 64.0, 8192.5);
        game.levels[i].players.get_mut("Alex").unwrap().agent.session.player.pos = far;
        assert!(!game.levels[i].world.column_loaded(8192, 8192));
        let deadline = Instant::now() + Duration::from_secs(20);
        while !game.levels[i].world.column_loaded(8192, 8192) {
            assert!(Instant::now() < deadline, "the frozen Nether streams around Alex");
            game.tick();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(clocks(&game), time);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_returning_guest_reclaims_their_seat_and_respawn_anchor_in_the_nether() {
        use crate::entity::minecart::CartKind;
        use crate::world::terrain::Dimension;

        let (mut game, dir) = open_test_server("rider");
        game.agents.insert("Alex".into(), voxelcraft::agent::Agent::new(game.session.player.pos));
        game.agents.players.get_mut("Alex").unwrap().dimension = Some(Dimension::Nether);
        let _first = join_alex(&mut game);
        let i = game.level_index(Dimension::Nether).unwrap();
        let level = &mut game.levels[i];
        let s = &mut level.players.get_mut("Alex").unwrap().agent.session;
        let anchor = glam::IVec3::new(3, 70, 4);
        s.spawn_anchor = Some(anchor);
        let cart = level.entities.spawn_cart(CartKind::Rideable, s.player.pos);
        level.entities.cart_mut(cart).unwrap().rider = Some(s.id);
        s.player.vehicle = Some(cart);
        game.run_console_command("kick Alex");
        assert!(game.online_guests().is_empty());
        assert!(game.levels[i].entities.cart(cart).is_none(), "a sole rider's vehicle no longer ticks");
        assert!(game.stop_server());
        drop(game);
        let mut game = start_test_server(&dir);
        let _client = join_alex(&mut game);
        let i = game.level_index(Dimension::Nether).unwrap();
        let level = &mut game.levels[i];
        let s = &level.players["Alex"].agent.session;
        assert_eq!(level.entities.claim_rider(s.id), Some(cart));
        assert_eq!((s.player.vehicle, s.spawn_anchor), (Some(cart), Some(anchor)));
        assert!(level.entities.dismount(&level.world, s.id).is_some());
        assert_eq!(level.entities.claim_rider(s.id), None);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_restart_frees_seats_of_a_dead_missing_or_wrong_level_player() {
        use crate::entity::{PlayerId, minecart::CartKind};
        use crate::world::terrain::Dimension;
        use voxelcraft::agent::Agent;
        let (mut game, dir) = open_test_server("departure-stale");
        let storage = Storage::new(dir.join("world"));
        assert!(storage.locked_elsewhere(), "the running server holds the world");
        let at = game.session.player.pos;
        let mut dead = Agent::new(at);
        dead.session.vitals = crate::simulation::survival::Vitals::restore(0.0, 15.0, None);
        game.agents.insert("Dead".into(), dead);
        game.agents.insert("Away".into(), Agent::new(at));
        game.agents.players.get_mut("Away").unwrap().dimension = Some(Dimension::End);
        // Emulate a previous level file with stale seats. There is no
        // host on a dedicated server, even if a desktop save had one.
        let riders = [game.agents.players["Dead"].id, game.agents.players["Away"].id, PlayerId(9000), PlayerId::HOST];
        for rider in riders {
            let cart = game.mobs.entities.spawn_cart(CartKind::Rideable, at);
            game.mobs.entities.cart_mut(cart).unwrap().rider = Some(rider);
        }
        game.agents.insert("Here".into(), Agent::new(at));
        let here = game.agents.players["Here"].id;
        let boat = game.mobs.entities.spawn_cart(CartKind::Boat { wood: 0, chest: false }, at);
        let c = game.mobs.entities.cart_mut(boat).unwrap();
        (c.rider, c.second_rider) = (Some(here), Some(PlayerId(8000)));
        assert!(game.stop_server());
        drop(game);
        assert!(!storage.locked_elsewhere(), "the stopped server releases the world");
        let mut game = start_test_server(&dir);
        // The server's startup save can already have moved the freed
        // carts into their unloaded chunk. Read that record back before
        // checking that the carts survived with no rider.
        game.world.set_player_centers(&[at]);
        let chunk = game.world.entity_chunk(at);
        let deadline = Instant::now() + Duration::from_secs(20);
        while !game.world.chunk_loaded(chunk) {
            game.world.update_background();
            game.mobs.entities.sync_chunk_entities(&mut game.world);
            assert!(Instant::now() < deadline, "cart chunk loads");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(game.mobs.entities.minecarts.len(), riders.len());
        assert!(game.mobs.entities.minecarts.iter().all(|c| !c.occupied()));
        let _here = join_player(&mut game, "Here");
        let c = game.mobs.entities.cart(boat).unwrap();
        assert_eq!((c.rider, c.second_rider), (Some(here), None));
        assert_eq!(game.agents.players["Here"].agent.session.player.vehicle, Some(boat));
        let _dead = join_player(&mut game, "Dead");
        assert_eq!(game.agents.players["Dead"].agent.session.player.vehicle, None);
        let _away = join_player(&mut game, "Away");
        let level = &game.levels[game.level_index(Dimension::End).unwrap()];
        assert_eq!(level.players["Away"].agent.session.player.vehicle, None);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn rejoining_with_a_large_shulker_keeps_the_whole_inventory() {
        use crate::inventory::{Stack, components};
        use crate::item::{Item, Tier, ToolKind};
        use components::Payload;

        let (mut game, dir) = open_test_server("large-inventory");
        let _first = join_alex(&mut game);
        let book =
            Stack::new(Item::WRITABLE_BOOK, 1).with_payload(Payload::WritableBook(vec!["書".repeat(1024); 100]));
        let filled = Stack::new(voxelcraft::content::shulker_box::item(None), 1)
            .with_payload(Payload::Container(vec![Some(book); 27]));
        assert!(filled.payload.unwrap().field().len() > components::MAX_FIELD);
        assert!(Payload::from_field(filled.payload.unwrap().field()).is_none());
        let pick = Stack::new(Item::tool(ToolKind::Pickaxe, Tier::Diamond), 1);
        let s = &mut game.agents.players.get_mut("Alex").unwrap().agent.session;
        s.inventory.slots[0] = Some(filled);
        s.inventory.slots[1] = Some(pick);
        s.ender.slots[0] = Some(filled);
        game.run_console_command("kick Alex");
        assert!(game.online_guests().is_empty());
        let _second = join_alex(&mut game);
        let s = &game.agents.players["Alex"].agent.session;
        assert_eq!(s.inventory.slots[1], Some(pick));
        assert!(s.inventory.slots[0] == Some(filled));
        assert!(s.ender.slots[0] == Some(filled));
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn console_eof_follows_the_last_command_even_without_a_newline() {
        let (tx, rx) = mpsc::channel();
        // Split even the UTF-8 characters across reads.
        let input = std::io::BufReader::with_capacity(1, b"list\r\nstop\xff\nsay Caf\xc3\xa9".as_slice());
        read_console_lines(input, tx).unwrap();
        assert_eq!(rx.into_iter().collect::<Vec<_>>(), [Some("list".into()), Some("say Café".into()), None]);
    }

    #[test]
    fn console_read_failure_sends_neither_a_partial_command_nor_eof() {
        use std::io::{self, BufReader, Read};

        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::ErrorKind::BrokenPipe.into())
            }
        }

        let (tx, rx) = mpsc::channel();
        let input = BufReader::new(b"list\nstop".as_slice().chain(Broken));
        assert_eq!(read_console_lines(input, tx).unwrap_err().kind(), io::ErrorKind::BrokenPipe);
        assert_eq!(rx.into_iter().collect::<Vec<_>>(), [Some("list".into())]);
    }

    /// v1.12 Track 2: a Windows console's Ctrl+C and Ctrl+Break ask for
    /// the clean stop and return; its close waits for the save, since
    /// Windows ends the process when the handler returns.
    #[test]
    fn windows_console_events_stop_cleanly_and_a_close_waits_for_the_save() {
        use super::console_control::*;
        use std::sync::Arc;
        for event in [CTRL_C_EVENT, CTRL_BREAK_EVENT] {
            let (signalled, stopped) = (AtomicBool::new(false), AtomicBool::new(false));
            let started = Instant::now();
            assert!(console_event(event, &signalled, &stopped, Duration::from_secs(60)));
            assert!(signalled.load(Ordering::SeqCst), "event {event} asks for the stop");
            assert!(started.elapsed() < Duration::from_secs(30), "and returns without the 60 s wait");
        }
        for event in [CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT] {
            let flags = Arc::new((AtomicBool::new(false), AtomicBool::new(false)));
            let handler = {
                let flags = flags.clone();
                std::thread::spawn(move || console_event(event, &flags.0, &flags.1, Duration::from_secs(60)))
            };
            let deadline = Instant::now() + Duration::from_secs(10);
            while !flags.0.load(Ordering::SeqCst) {
                assert!(Instant::now() < deadline, "event {event} asks for the stop");
                std::thread::sleep(Duration::from_millis(1));
            }
            std::thread::sleep(Duration::from_millis(100));
            assert!(!handler.is_finished(), "event {event} waits while the server saves");
            flags.1.store(true, Ordering::SeqCst);
            assert!(handler.join().unwrap(), "and returns once it has saved");
        }
        // A server that never finishes is let go after the wait.
        let (signalled, stopped) = (AtomicBool::new(false), AtomicBool::new(false));
        assert!(console_event(CTRL_CLOSE_EVENT, &signalled, &stopped, Duration::from_millis(50)));
        // Others are the next handler's (`CTRL_C_EVENT` is 0, up to 6).
        assert!(!console_event(3, &signalled, &stopped, Duration::ZERO));
        assert!(CLOSE_WAIT > Duration::from_secs(5), "longer than Windows waits for a close");
    }

    /// A guest's chat line through the socket: the first reply that starts
    /// with one of `starts`.
    #[track_caller]
    fn guest_reply(game: &mut Game, client: &mut Connection, command: &str, starts: &[&str]) -> Text {
        client.send(Packet::Command(command.into())).unwrap();
        client.flush().unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            game.poll_lan();
            for packet in client.poll().unwrap() {
                let line = match packet {
                    Packet::Chat(line) => Text::plain(line),
                    Packet::StyledChat(json) => voxelcraft::text::decode(&json),
                    _ => continue,
                };
                if starts.iter().any(|s| line.starts_with(s)) {
                    return line;
                }
            }
            assert!(Instant::now() < deadline, "no reply to {command}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Run this server in its own process. Other server tests open
    /// vanilla worlds and would reset the process-wide pack registries.
    #[test]
    fn reload_across_levels_is_atomic_for_the_console_and_operator() {
        use crate::world::terrain::Dimension;
        use std::fs;
        use std::sync::Arc;
        use voxelcraft::advancement::by_key;
        use voxelcraft::agent::Agent;
        use voxelcraft::datapack::{generation, repository::new_pack_mcmeta};

        if !crate::app::isolated_pack_test() {
            return;
        }
        let (mut game, dir) = open_test_server("pack-reload");
        let pack = game.data_packs.dir().unwrap().join("test");
        let tree = pack.join("data/demo/advancement");
        fs::create_dir_all(&tree).unwrap();
        fs::write(pack.join("pack.mcmeta"), new_pack_mcmeta("reload test")).unwrap();
        let entry = r#"{"criteria":{"found":{"trigger":"minecraft:impossible"}}}"#;
        fs::write(tree.join("progress.json"), entry).unwrap();
        let console =
            |game: &mut Game| game.run_console_command("reload").into_iter().map(|t| t.to_string()).collect::<Vec<_>>();
        assert_eq!(console(&mut game), ["Reloading!"]);
        let first = by_key("demo:progress").unwrap();
        game.agents.insert("Alex".into(), Agent::new(game.session.player.pos));
        game.agents.players.get_mut("Alex").unwrap().dimension = Some(Dimension::Nether);
        let mut client = join_alex(&mut game);
        let i = game.level_index(Dimension::Nether).unwrap();
        let session = &mut game.levels[i].players.get_mut("Alex").unwrap().agent.session;
        assert!(session.advancements.grant(first, "found", 123));
        let old = generation();
        let packs = game.data_packs.packs().clone();
        let library = game.functions.library.clone();
        let starts = ["Unknown or incomplete command", "Reload failed", "Reloading!"];
        assert!(guest_reply(&mut game, &mut client, "/reload", &starts).starts_with(starts[0]));
        game.run_console_command("op Alex");
        fs::write(tree.join("earlier.json"), "{").unwrap();
        let failed = "Reload failed; keeping old data";
        assert_eq!(console(&mut game), [failed]);
        assert_eq!(guest_reply(&mut game, &mut client, "/reload", &starts).to_string(), failed);
        assert!(Arc::ptr_eq(&packs, game.data_packs.packs()));
        assert!(Arc::ptr_eq(&library, &game.functions.library));
        assert_eq!(generation(), old);
        assert!(game.levels[i].players["Alex"].agent.session.advancements.is_done(first));

        // The operator runs in the Nether, while the server has the
        // Overworld held aside. Insert an id before Alex's earned one.
        fs::write(tree.join("earlier.json"), entry).unwrap();
        assert_eq!(guest_reply(&mut game, &mut client, "/reload", &starts).to_string(), "Reloading!");
        assert_eq!(generation(), old + 1);
        assert!(!Arc::ptr_eq(&library, &game.functions.library));
        assert!(game.functions.load_due());
        let check = |game: &Game| {
            let now = by_key("demo:progress").unwrap();
            assert_ne!(now, first);
            let i = game.level_index(Dimension::Nether).unwrap();
            let progress = &game.levels[i].players["Alex"].agent.session.advancements;
            assert!(progress.is_done(now));
            assert!(!progress.is_done(by_key("demo:earlier").unwrap()));
        };
        check(&game);
        assert!(game.stop_server());
        drop(client);
        drop(game);
        let level = pack.parent().unwrap().parent().unwrap().join("level.txt");
        let saved = fs::read(&level).unwrap();
        let before_restart = generation();
        fs::write(tree.join("earlier.json"), "{").unwrap();
        assert!(try_start_test_server(&dir, &[]).is_none(), "a broken pack must not start a partial world");
        assert_eq!(fs::read(&level).unwrap(), saved);
        assert_eq!(generation(), before_restart);
        fs::write(tree.join("earlier.json"), entry).unwrap();
        fs::write(pack.join("pack.mcmeta"), "broken").unwrap();
        assert!(try_start_test_server(&dir, &[]).is_none(), "a saved selection cannot silently disappear");
        assert_eq!(fs::read(&level).unwrap(), saved);
        assert_eq!(generation(), before_restart);
        fs::write(pack.join("pack.mcmeta"), new_pack_mcmeta("reload test")).unwrap();
        let mut game = start_test_server(&dir);
        let _client = join_alex(&mut game);
        check(&game);
        drop(game);
        // Explicit vanilla-only recovery still opens the same save and
        // keeps the files in place. A fixed pack is found on normal open.
        fs::write(tree.join("earlier.json"), "{").unwrap();
        let args =
            crate::parse_args_from(["--server".to_owned(), dir.display().to_string(), "--safeMode".into()]).unwrap();
        let mut config = Config::new(dir.clone());
        config.address = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
        let mut safe = open(&args, config).unwrap();
        assert!(by_key("demo:progress").is_none());
        assert_eq!(safe.data_packs.config(), &voxelcraft::datapack::DataPackConfig::default());
        assert_eq!(safe.data_packs.dir().as_deref(), pack.parent());
        {
            use voxelcraft::inventory::Stack;
            use voxelcraft::item::Item;
            use voxelcraft::loot_data::{Ctx, Function, NoEnv};
            use voxelcraft::potion::Potion;
            use voxelcraft::world::loot::LootRandom;
            let brew = Function::parse(&serde_json::json!({
                "type":"set_random_potion", "options":"#minecraft:tradeable"
            }))
            .unwrap();
            let mut rng = LootRandom::new(4);
            let mut ctx = Ctx::new(&NoEnv, &mut rng);
            ctx.registries = Some(&safe.loot_registries);
            let water = Item::potion(Potion::WATER);
            let brewed = brew.apply(Some(Stack::new(water, 1)), &mut ctx).unwrap();
            assert_ne!(brewed.item, water, "Safe Mode includes built-in potion tags before /reload");
        }
        assert!(safe.stop_server());
        drop(safe);
        assert_eq!(fs::read_to_string(tree.join("earlier.json")).unwrap(), "{");
        assert!(try_start_test_server(&dir, &[]).is_none(), "safe mode must be explicit at each failed open");
        fs::write(tree.join("earlier.json"), entry).unwrap();
        let game = start_test_server(&dir);
        assert!(by_key("demo:progress").is_some());
        drop(game);
        let _ = fs::remove_dir_all(dir);
    }

    /// Read all the replies, even when an operator's help spans more
    /// than one socket poll. A final /list marks the end of the batch.
    #[track_caller]
    fn help_replies(game: &mut Game, client: &mut Connection, commands: &[&str]) -> Vec<String> {
        for line in commands.iter().copied().chain(["/list"]) {
            client.send(Packet::Command(line.into())).unwrap();
        }
        client.flush().unwrap();
        let mut lines = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            game.poll_lan();
            for packet in client.poll().unwrap() {
                let line = match packet {
                    Packet::Chat(line) => line,
                    Packet::StyledChat(json) => voxelcraft::text::decode(&json).into_string(),
                    _ => continue,
                };
                if line.starts_with("There are ") {
                    return lines;
                }
                if !line.ends_with(" joined the game") {
                    lines.push(line);
                }
            }
            assert!(Instant::now() < deadline, "missing reply to {commands:?}: {lines:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Ordinary sign use over the socket. The /list reply is a barrier:
    /// the server has the new input before we drive this tick's hands.
    fn sign_input(game: &mut Game, client: &mut Connection, sequence: u32, buttons: u8, north: bool) {
        let yaw = if north { std::f32::consts::FRAC_PI_2 } else { -std::f32::consts::FRAC_PI_2 };
        let input = voxelcraft::lan::Input { sequence, buttons, yaw, ..Default::default() };
        client.send(Packet::Input(input)).unwrap();
        help_replies(game, client, &[]);
        game.drive_lan(0.05);
    }

    const SIGN: &str = r#"setblock 10 141 10 oak_sign{allow_op_features:true,front_text:{messages:[{text:"Use",click_event:{action:"run_command",command:"tag @s add used"}},{text:"",click_event:{action:"run_command",command:"tellraw @s 'Welcome'"}},{text:"",click_event:{action:"run_command",command:"time set noon"}},""]}}"#;
    const SIGN_CELL: glam::IVec3 = glam::IVec3::new(10, 141, 10);

    fn sign_terrain(game: &mut Game) {
        use std::sync::Arc;
        use voxelcraft::world::{World, block::Block, chunk::ChunkData};
        // A fixed sky chunk gives each player an unobstructed ray.
        game.world = World::new_remote(game.world.generator.clone(), 2);
        game.world.receive_chunk(glam::IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        game.world.set_block(SIGN_CELL - glam::IVec3::Y, Block::STONE);
        game.world_spawn = SIGN_CELL;
    }

    fn back_editor(game: &mut Game, client: &mut Connection) -> (u32, serde_json::Value) {
        game.send_lan_state();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            for packet in client.poll().unwrap() {
                if let Packet::State(state) = packet {
                    let edit = &state["sign_edit"];
                    assert_eq!(edit["pos"], serde_json::json!(SIGN_CELL.to_array()));
                    assert_eq!(edit["front"], false);
                    return (edit["serial"].as_u64().unwrap() as u32, state);
                }
            }
            assert!(Instant::now() < deadline, "no sign editor request");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn sign_click_and_edit_use_the_dedicated_guests_real_input_and_permissions() {
        let (mut game, dir) = open_test_server("sign-guest");
        let mut alex = join_alex(&mut game);
        sign_terrain(&mut game);
        let bot = game.agents.players.get_mut("Alex").unwrap();
        bot.agent.session.player.pos = glam::DVec3::new(10.5, 140., 8.);
        let id = bot.id;
        assert_eq!(game.player_level("Alex"), PermissionLevel::All);
        let denied = help_replies(&mut game, &mut alex, &[&format!("/{SIGN}")]);
        assert!(denied.iter().any(|l| l.starts_with("Unknown or incomplete command")), "{denied:?}");
        assert!(game.world.sign_at(SIGN_CELL).is_none());
        let reply = game.run_console_command(SIGN);
        assert!(reply[0].starts_with("Changed the block"), "{reply:?}");
        alex.send(Packet::SignUpdate { serial: 1, lines: Default::default() }).unwrap();
        let denied = help_replies(
            &mut game,
            &mut alex,
            &["/data merge block 10 141 10 {allow_op_features:false}", r#"sign 10 141 10 back ["fake"]"#],
        );
        assert!(denied.iter().any(|l| l.contains("isn't open for editing")), "{denied:?}");
        assert!(denied.iter().any(|l| l.contains("Unknown LAN action")), "{denied:?}");
        let sign = game.world.sign_at(SIGN_CELL).unwrap().1;
        assert!(sign.allow_op_features() && sign.back.lines[0].is_empty());

        // A non-op cannot use a sign under spawn protection. Disabling
        // that protection still gives Alex no permission to author one.
        game.run_console_command("op Ada");
        assert!(game.spawn_protection_for("Alex").is_some());
        sign_input(&mut game, &mut alex, 1, 16, true);
        assert!(!game.agents.players["Alex"].agent.session.tags.has("used"));
        sign_input(&mut game, &mut alex, 2, 0, true);
        game.server.as_mut().unwrap().config.spawn_protection = 0;
        let before = game.console.lines.clone();
        game.day_time = 0.75;
        sign_input(&mut game, &mut alex, 3, 16, true);
        assert!(game.agents.players["Alex"].agent.session.tags.has("used"));
        assert_eq!(game.player_level("Alex"), PermissionLevel::All);
        assert_eq!(game.day_time, 0.25);
        assert_eq!(game.console.lines, before, "no operator echo for silent commands");
        assert_eq!(help_replies(&mut game, &mut alex, &[]), ["Welcome"]);
        assert!(!game.world.editing_sign(id, SIGN_CELL, true));

        // The editable reverse grants exactly one submission for that
        // side. JSON inside the typed string is literal, even on an
        // enabled sign.
        sign_input(&mut game, &mut alex, 4, 0, false);
        game.agents.players.get_mut("Alex").unwrap().agent.session.player.pos.z = 13.;
        sign_input(&mut game, &mut alex, 5, 16, false);
        assert!(game.world.editing_sign(id, SIGN_CELL, false));
        // Even a correctly guessed serial cannot submit before the host
        // sends the editor.
        alex.send(Packet::SignUpdate { serial: 1, lines: Default::default() }).unwrap();
        let early = help_replies(&mut game, &mut alex, &[]);
        assert!(early.iter().any(|line| line.contains("isn't open for editing")));
        let (serial, _) = back_editor(&mut game, &mut alex);
        let typed = r#"{"text":"fake","click_event":{"action":"run_command","command":"/tag @s add forged"}}"#;
        let lines = [typed.into(), "x".repeat(384), "y".repeat(384), "z".repeat(384)];
        alex.send(Packet::SignUpdate { serial: serial.wrapping_sub(1), lines: Default::default() }).unwrap();
        alex.send(Packet::SignUpdate { serial, lines: lines.clone() }).unwrap();
        alex.send(Packet::SignUpdate { serial, lines: Default::default() }).unwrap();
        let errors = help_replies(&mut game, &mut alex, &[]);
        assert_eq!(errors.iter().filter(|l| l.contains("isn't open for editing")).count(), 2, "{errors:?}");
        let sign = game.world.sign_at(SIGN_CELL).unwrap().1;
        assert_eq!(sign.front.lines[0], "Use");
        assert_eq!(sign.back.lines, lines);
        sign_input(&mut game, &mut alex, 6, 0, false);
        sign_input(&mut game, &mut alex, 7, 16, false);
        assert!(!game.agents.players["Alex"].agent.session.tags.has("forged"));
        assert!(game.world.editing_sign(id, SIGN_CELL, false));
        alex.send(Packet::SignUpdate { serial, lines: Default::default() }).unwrap();
        let errors = help_replies(&mut game, &mut alex, &[]);
        assert!(errors.iter().any(|l| l.contains("isn't open for editing")));
        assert_eq!(game.world.sign_at(SIGN_CELL).unwrap().1.back.lines, lines);
        game.agents.players.get_mut("Alex").unwrap().agent.session.player.pos.x += 30.;
        sign_input(&mut game, &mut alex, 8, 0, false);
        assert!(!game.world.editing_sign(id, SIGN_CELL, false));
        game.agents.players.get_mut("Alex").unwrap().agent.session.player.pos.x -= 30.;
        sign_input(&mut game, &mut alex, 9, 16, false);
        let (serial, _) = back_editor(&mut game, &mut alex);
        game.server.as_mut().unwrap().config.spawn_protection = 16;
        alex.send(Packet::SignUpdate { serial, lines: Default::default() }).unwrap();
        help_replies(&mut game, &mut alex, &[]);
        assert!(!game.world.editing_sign(id, SIGN_CELL, false));
        assert_eq!(game.world.sign_at(SIGN_CELL).unwrap().1.back.lines, lines);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn sign_editor_typing_enter_and_escape_send_the_guests_four_lines() {
        use super::super::gui::{Key, Stack};
        use super::super::sign_edit::SignEdit;
        use winit::keyboard::KeyCode;
        let (mut game, dir) = open_test_server("sign-keys");
        let mut alex = join_alex(&mut game);
        sign_terrain(&mut game);
        game.run_console_command(SIGN);
        let pos = glam::DVec3::new(10.5, 140., 13.);
        game.agents.players.get_mut("Alex").unwrap().agent.session.player.pos = pos;
        sign_input(&mut game, &mut alex, 1, 16, false);
        let (serial, state) = back_editor(&mut game, &mut alex);

        // A second game drives the window-independent sign menu. The
        // optional nearby wood snapshot and chunk can both be absent.
        let (mut guest, other_dir) = open_test_server("sign-client");
        guest.server = None;
        sign_terrain(&mut guest);
        guest.session.player.pos = pos;
        guest.lan.client = Some(alex);
        guest.lan.sign_serial = Some(serial);
        assert!(guest.world.sign_at(SIGN_CELL).is_none());
        let mut menu = Stack::default();
        let size = (640., 360.);
        menu.open(SignEdit::from_lan(serial, &state["sign_edit"]).unwrap());
        menu.tick(&mut guest, size);
        for line in ["North", "South", "East", "West"] {
            let key = Key { text: Some(line.to_string()), ..Key::new(KeyCode::KeyN) };
            menu.key(&mut guest, &key, size);
            menu.key(&mut guest, &Key::new(KeyCode::Enter), size);
        }
        assert!(menu.is_open());
        menu.key(&mut guest, &Key::new(KeyCode::Escape), size);
        assert!(!menu.is_open());
        assert!(help_replies(&mut game, guest.lan.client.as_mut().unwrap(), &[]).is_empty());
        let entity = game.world.sign_at(SIGN_CELL).unwrap().1;
        assert_eq!(entity.back.lines, ["North", "South", "East", "West"]);
        assert_eq!(entity.front.lines[0], "Use");
        assert!(entity.allow_op_features());
        drop(guest);
        drop(game);
        let _ = std::fs::remove_dir_all(other_dir);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn sign_click_from_the_desktop_and_shared_hands_uses_the_clicking_player() {
        let (mut game, dir) = open_test_server("sign-desktop");
        game.server = None;
        game.lan.profile = "Host".into();
        game.console.echo = false;
        sign_terrain(&mut game);
        game.set_allow_commands(true);
        game.execute_line("/setblock 10 141 10 oak_sign");
        assert_eq!(
            game.world.sign_at(SIGN_CELL).unwrap().0.mount,
            voxelcraft::world::wood::signs::Mount::Standing { rotation: 8 }
        );
        game.execute_line(&format!("/{SIGN}"));
        assert!(game.world.sign_at(SIGN_CELL).unwrap().1.allow_op_features());
        game.set_allow_commands(false);
        game.session.player.pos = glam::DVec3::new(10.5, 140., 8.);
        game.session.player.yaw = std::f32::consts::FRAC_PI_2;
        game.session.player.pitch = 0.;
        game.with_hands(|hands| hands.use_button(true));
        assert!(game.session.tags.has("used"));
        assert_eq!(game.console.lines.back().unwrap(), "Welcome");
        game.with_hands(|hands| hands.use_button(false));
        let mut agent = voxelcraft::agent::Agent::new(game.session.player.pos);
        agent.session.player.yaw = game.session.player.yaw;
        agent.session.player.pitch = 0.;
        game.agents.insert("Bo".into(), agent);
        game.agents.players.get_mut("Bo").unwrap().active = true;
        let mut body = super::super::gamepad::Body::default();
        game.agent_hands("Bo", &mut body, |hands| hands.use_button(true)).unwrap();
        assert!(game.agents.players["Bo"].agent.session.tags.has("used"));
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn sign_click_via_the_cli_place_action_runs_as_that_agent_without_agent_cheats() {
        let (mut game, dir) = open_test_server("sign-cli");
        game.server = None;
        sign_terrain(&mut game);
        game.set_allow_commands(true);
        game.execute_line(&format!("/{SIGN}"));
        game.set_allow_commands(false);
        game.agents.cheats = false;
        let mut bot = voxelcraft::agent::Agent::new(glam::DVec3::new(10.5, 140., 8.));
        bot.session.player.yaw = std::f32::consts::FRAC_PI_2;
        bot.session.player.pitch = 0.;
        game.agents.insert("Agent".into(), bot);
        game.agents.players.get_mut("Agent").unwrap().active = true;
        let reply = cli_request(&mut game, "place");
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(game.player_level("Agent"), PermissionLevel::All);
        assert!(game.agents.players["Agent"].agent.session.tags.has("used"));
        assert!(!game.session.tags.has("used"));
        game.set_allow_commands(true);
        game.execute_line("/setblock 10 141 10 air");
        game.execute_line("/setblock 10 141 10 oak_sign");
        game.set_allow_commands(false);
        let reply = cli_request(&mut game, "place");
        assert_eq!(reply["ok"], false, "{reply}");
        let id = game.agents.players["Agent"].id;
        for front in [false, true] {
            assert!(!game.world.editing_sign(id, SIGN_CELL, front));
        }
        let reply = cli_request(&mut game, r#"sign 10 141 10 front ["home"]"#);
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(game.world.sign_at(SIGN_CELL).unwrap().1.front.lines[0], "home");
        assert!(!game.world.editing_sign(id, SIGN_CELL, true));
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn help_follows_operator_changes_and_only_the_caller_hears_it() {
        use super::super::server_admin::{Caller, DEDICATED};
        const UNKNOWN: &str = "Unknown command or insufficient permissions";
        let (mut game, dir) = open_test_server("help");
        // Alex is in another level, so the server holds Steve's level
        // aside while processing Alex's requests.
        game.agents.insert("Alex".into(), voxelcraft::agent::Agent::new(game.session.player.pos));
        game.agents.players.get_mut("Alex").unwrap().dimension = Some(crate::world::terrain::Dimension::Nether);
        let mut alex = join_alex(&mut game);
        assert!(matches!(game.place_of("Alex"), Some(super::super::guest_travel::Place::Level(_))));
        let mut steve = Connection::connect(game.lan.host.as_ref().unwrap().address, "Steve").unwrap();
        game.run_console_command("op Steve");
        help_replies(&mut game, &mut steve, &[]);

        // The server startup message offers bare help. The console has
        // every operator command, but no implicit player or desktop.
        let commands = game.run_console_command("help");
        assert!(commands.iter().any(|line| line == "/save-all [flush]"));
        assert!(commands.iter().any(|line| line == "/stop"));
        for hidden in ["tm", "teammsg", "trigger", "dimension", "splitscreen", "hotbar"] {
            assert_eq!(game.run_console_command(&format!("help {hidden}")), [UNKNOWN]);
        }
        assert_eq!(game.run_console_command("/help kill"), ["/kill <targets>"]);
        assert_eq!(game.run_console_command("help /kill"), ["/kill <targets>"]);
        let team = game.run_console_command("help team");
        assert!(team.iter().any(|line| line == "/team join <team> <members>"));
        assert!(!team.iter().any(|line| line == "/team join <team>"));
        assert_eq!(game.run_console_command("help kill extra"), [UNKNOWN]);
        assert!(game.server_console_line("help op"));
        assert_eq!(game.console.lines.back().unwrap(), "/op <targets>");

        let ordinary = help_replies(&mut game, &mut alex, &["/help"]);
        let names: Vec<_> = ordinary.iter().map(|s| s.split_whitespace().next().unwrap()).collect();
        assert_eq!(names, ["/help", "/list", "/me", "/msg", "/random", "/teammsg", "/tell", "/tm", "/trigger", "/w"]);
        assert!(ordinary.iter().any(|s| s == "/help [<command>]"));
        assert!(ordinary.iter().any(|s| s == "/list [uuids]"));
        assert!(!ordinary.iter().any(|s| s.contains("reset") || s.contains("sequence")));
        assert_eq!(
            help_replies(
                &mut game,
                &mut alex,
                &["/help op", "/help missing", "/help seed", "/help place", "/help recipe"]
            ),
            [UNKNOWN; 5]
        );
        assert_eq!(
            help_replies(&mut game, &mut alex, &["/help random"]),
            ["/random value <range>", "/random roll <range>"]
        );
        for level in 1..=4 {
            game.server.as_mut().unwrap().config.op_permission_level = level;
            game.run_console_command("op Alex");
            // Drain the operator announcements on both connections.
            help_replies(&mut game, &mut alex, &[]);
            help_replies(&mut game, &mut steve, &[]);
            let before = game.console.lines.clone();
            let lines = help_replies(&mut game, &mut alex, &["/help"]);
            let roots: Vec<_> = lines.iter().map(|s| s[1..].split_whitespace().next().unwrap()).collect();
            assert_eq!(roots, game.available_commands(game.player_level("Alex"), Caller::Guest("Alex")));
            for input in ["/", "/help "] {
                let Packet::CommandSuggestions { start, words, .. } = game.answer_completion("Alex", 1, input) else {
                    unreachable!()
                };
                assert_eq!(usize::from(start), input.len());
                assert_eq!(words, roots, "help and completion agree at level {level}");
            }
            assert!(!roots.contains(&"dimension") && !roots.contains(&"trade"));
            for command in DEDICATED.into_iter().chain(["kick", "tick"]) {
                assert_eq!(roots.contains(&command), PermissionLevel::from_number(level).allows(command), "{command}");
            }
            if level == 1 {
                assert_eq!(lines, ordinary);
            } else {
                assert!(roots.contains(&"seed") && roots.contains(&"recipe") && roots.contains(&"place"));
                let random = help_replies(&mut game, &mut alex, &["/help random"]);
                assert!(random.iter().any(|s| s.starts_with("/random reset ")));
                let packs = help_replies(&mut game, &mut alex, &["/help datapack"]);
                assert_eq!(packs.iter().any(|s| s.contains("create")), level == 4);
                assert_eq!(help_replies(&mut game, &mut alex, &["/help kill"]), ["/kill [<targets>]"]);
                let team = help_replies(&mut game, &mut alex, &["/help team"]);
                assert!(team.iter().any(|s| s == "/team join <team>"));
            }
            assert_eq!(game.console.lines, before, "no help in the server log");
            assert!(help_replies(&mut game, &mut steve, &[]).is_empty(), "no help sent to other operators");
            game.run_console_command("deop Alex");
            help_replies(&mut game, &mut alex, &[]);
            assert_eq!(help_replies(&mut game, &mut alex, &["/help"]), ordinary);
        }

        game.gamerules.set("send_command_feedback", "false").unwrap();
        alex.send(Packet::Command("/help".into())).unwrap();
        let error = guest_reply(&mut game, &mut alex, "/help op", &["/", UNKNOWN]);
        assert_eq!(error, UNKNOWN, "errors alone reach a player with feedback off");
        assert_eq!(game.run_console_command("help stop"), ["/stop"]);
        assert!(!game.server_stopping());
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn help_on_a_desktop_world_uses_lan_command_access_even_during_packet_dispatch() {
        const UNKNOWN: &str = "Unknown command or insufficient permissions";
        let (mut game, dir) = open_test_server("lan-help");
        game.server = None;
        game.lan.profile = "Host".into();
        game.console.echo = false;
        let mut alex = join_alex(&mut game);
        game.set_allow_commands(false);
        game.execute_line("/help");
        assert!(game.console.lines.iter().any(|line| line == "/seed"));
        assert!(game.console.lines.iter().any(|line| line.starts_with("/splitscreen ")));
        assert!(!game.console.lines.iter().any(|line| line.starts_with("/give") || line.contains("hotbar")));
        game.execute_line("/help give");
        assert_eq!(game.console.lines.back().unwrap(), UNKNOWN);
        game.set_allow_commands(true);
        game.execute_line("/help give");
        assert_eq!(game.console.lines.back().unwrap(), "/give <targets> <item> [<count>]");
        game.execute_line("/help save-all");
        assert_eq!(game.console.lines.back().unwrap(), "/save-all");
        game.execute_line("/help op");
        assert_eq!(game.console.lines.back().unwrap(), UNKNOWN);

        // poll_lan takes the peers out of the game. Command access must
        // still follow the LAN switch, even with the CLI switch opposite.
        game.agents.cheats = false;
        game.lan.cheats = true;
        let before = game.console.lines.clone();
        let replies = help_replies(&mut game, &mut alex, &["/help gamemode", "/gamemode creative"]);
        assert_eq!(replies, ["/gamemode (survival|creative|adventure|spectator) [<targets>]"]);
        assert_eq!(game.agents.players["Alex"].agent.session.mode, GameMode::Creative);
        assert_eq!(game.console.lines, before, "private to the guest");
        assert_eq!(
            help_replies(
                &mut game,
                &mut alex,
                &["/help seed", "/help dimension", "/help splitscreen", "/help gamerule"]
            ),
            [UNKNOWN; 4]
        );
        // These parse as cheats but the integrated guest's agent cannot
        // execute them. A dedicated guest instead has the world path.
        assert_eq!(
            help_replies(&mut game, &mut alex, &["/help time", "/help weather", "/time set noon", "/weather clear"]),
            [UNKNOWN, UNKNOWN, "Error: command requires host console", "Error: command requires host console"]
        );
        assert_eq!(
            help_replies(&mut game, &mut alex, &["/execute run difficulty easy"]),
            ["This command is host-only"]
        );
        for line in ["/execute run diff", "/return run gamer", "/execute as @s run return run seed"] {
            let Packet::CommandSuggestions { words, .. } = game.answer_completion("Alex", 1, line) else {
                unreachable!()
            };
            assert!(words.is_empty(), "{line} offered {words:?}");
        }
        game.lan.cheats = false;
        game.agents.cheats = true;
        let replies = help_replies(&mut game, &mut alex, &["/help gamemode", "/gamemode survival"]);
        assert_eq!(replies[0], UNKNOWN);
        assert!(replies[1].starts_with("Unknown or incomplete command"));
        assert_eq!(game.agents.players["Alex"].agent.session.mode, GameMode::Creative);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    pub(in crate::app) fn cli_request(game: &mut Game, command: &str) -> serde_json::Value {
        start_cli_request(game, command)()
    }

    /// Submit over the real CLI socket, leaving the caller free to tick a
    /// timed action or a cross-level respawn before reading the reply.
    pub(in crate::app) fn start_cli_request(
        game: &mut Game,
        command: &str,
    ) -> impl FnOnce() -> serde_json::Value + use<> {
        use std::io::{BufReader, Write};
        use voxelcraft::control::{Host, VERSION, read_response};
        let host = Host::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)), None).unwrap();
        let mut agent = std::net::TcpStream::connect(host.address).unwrap();
        agent.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let request = serde_json::json!({"version": VERSION, "player": "Agent", "command": command});
        writeln!(agent, "{request}").unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while host.requests.is_empty() {
            assert!(Instant::now() < deadline, "agent request arrives");
            std::thread::sleep(Duration::from_millis(5));
        }
        game.agents.host = Some(host);
        game.poll_agents();
        move || {
            let line = read_response(&mut BufReader::new(agent)).unwrap().unwrap();
            serde_json::from_str(&line).unwrap()
        }
    }

    #[test]
    fn help_for_a_cli_agent_still_returns_the_agent_protocol_reply() {
        use voxelcraft::control::VERSION;
        let (mut game, dir) = open_test_server("agent-help");
        game.server = None;
        game.agents.cheats = true;
        game.lan.cheats = false;
        let reply = cli_request(&mut game, "help");
        assert_eq!(reply, serde_json::json!({"version": VERSION, "ok": true, "help": voxelcraft::agent::HELP}));
        assert_eq!(game.player_level("Agent"), PermissionLevel::Gamemasters);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// v1.12 Track 2: `/locate` is a command like the others
    /// (`LocateCommand`, `LEVEL_GAMEMASTERS`): the console runs it from the
    /// world spawn, `/execute in` moves its search, its result is the
    /// distance, and a guest needs level 2.
    #[test]
    fn locate_runs_from_the_console_execute_and_an_operator_guest() {
        use crate::app::chat_click::{ChatClick, click_action};
        use crate::world::terrain::{Dimension, Generator};
        use voxelcraft::commands::locate::{self, Locate};
        use voxelcraft::text::{GREEN, HoverEvent};

        let (mut game, dir) = open_test_server("locate");
        let said = |lines: Vec<Text>| lines.iter().map(Text::to_string).collect::<Vec<_>>().join("\n");
        let spawn = game.world_spawn;
        let village = Locate::Structure("village".into());
        let found = locate::locate(&game.world.generator, spawn, &village);
        let (expected, distance) = found.expect("seed 1 has a village");
        assert!(expected.starts_with("The nearest minecraft:village is at ["), "{expected}");
        assert_eq!(said(game.run_console_command("locate structure village")), expected);
        assert_eq!(said(game.run_console_command("/locate structure minecraft:village")), expected);
        // `/execute store result`: the distance.
        game.run_console_command("execute store result storage t d int 1 run locate structure village");
        let stored = said(game.run_console_command("data get storage t d"));
        assert!(stored.ends_with(&format!(" {distance}")), "{stored}");
        // In the Nether, from the spawn scaled down (`execute in`).
        let (seed, generation) = (game.world.generator.seed, game.world.generator.generation);
        let nether = Generator::with_generation(seed, Dimension::Nether, generation);
        let from = (spawn.as_dvec3() * glam::DVec3::new(0.125, 1.0, 0.125)).floor().as_ivec3();
        let fortress = Locate::Structure("fortress".into());
        let expected = locate::locate(&nether, from, &fortress).map_or_else(|e| e, |(line, _)| line);
        let command = "execute in minecraft:the_nether run locate structure fortress";
        assert_eq!(said(game.run_console_command(command)), expected);
        // Biomes give their height; ids it doesn't know are Java's errors.
        let biome = said(game.run_console_command("locate biome minecraft:plains"));
        assert!(biome.starts_with("The nearest minecraft:plains is at [") && !biome.contains('~'), "{biome}");
        let unknown = said(game.run_console_command("locate structure castle"));
        assert!(
            unknown.starts_with("Can't find element 'minecraft:castle' of type 'minecraft:worldgen/structure'"),
            "{unknown}"
        );
        let poi = said(game.run_console_command("locate poi minecraft:home"));
        assert!(poi.starts_with("Can't find element 'minecraft:home' of type 'minecraft:point_of_interest_type'"));
        // A guest needs level 2.
        let mut client = join_alex(&mut game);
        let starts = ["Unknown or incomplete command", "The nearest"];
        let reply = guest_reply(&mut game, &mut client, "/locate structure village", &starts);
        assert!(reply.starts_with("Unknown or incomplete command"), "{reply}");
        assert!(reply.runs().iter().all(|r| r.style.click.is_none()));
        game.run_console_command("op Alex");
        // The guest receives the clickable span over the socket. A click
        // replaces the draft without running the command or asking to run it.
        for (command, name) in
            [("/locate structure village", "village"), ("/execute run locate biome plains", "plains")]
        {
            let reply = guest_reply(&mut game, &mut client, command, &starts);
            assert!(reply.starts_with(&format!("The nearest minecraft:{name} is at [")), "{reply}");
            let span = reply.spans().find(|s| s.text.starts_with('[')).expect("the coordinates");
            assert_eq!(span.style.color, Some(GREEN));
            assert_eq!(span.style.hover.as_deref(), Some(&HoverEvent::ShowText(Text::plain("Click to teleport"))));
            let coordinates = span.text.trim_matches(['[', ']']).replace(',', "");
            assert_eq!(coordinates.contains('~'), name == "village");
            let suggested = format!("/tp @s {coordinates}");
            let action = click_action(span.style, false).expect("clickable coordinates");
            assert_eq!(action, ChatClick::Suggest(suggested.clone()));
            game.console.open = true;
            game.console.input = "/old draft".into();
            game.chat_act(action);
            assert_eq!(game.console.input, suggested);
            assert!(game.console.open && game.console.confirm.is_none());
        }
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// v1.12 Track 2: a guest's Tab asks the host, which completes at the
    /// guest's level, with the operator commands' own suggestions
    /// (`OpCommand`, `DeOpCommands`, `WhitelistCommand`, `PardonCommand`,
    /// `PardonIpCommand`, `KickCommand`, `BanListCommands`, `SaveAllCommand`).
    #[test]
    fn a_guests_tab_completes_at_their_level_with_the_operator_commands_suggestions() {
        let (mut game, dir) = open_test_server("suggestions");
        let mut alex = join_alex(&mut game);
        let mut steve = Connection::connect(game.lan.host.as_ref().unwrap().address, "Steve").unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while game.online_guests().len() < 2 {
            game.poll_lan();
            let _ = (alex.poll(), steve.poll());
            assert!(Instant::now() < deadline, "Steve joins");
            std::thread::sleep(Duration::from_millis(5));
        }
        let choices = |game: &Game, line: &str| {
            let Packet::CommandSuggestions { start, words, .. } = game.answer_completion("Alex", 1, line) else {
                unreachable!()
            };
            words.into_iter().map(|word| format!("{}{word}", &line[..usize::from(start)])).collect::<Vec<_>>()
        };
        // Level 0: only commands the guest can run. Arguments of visible
        // commands (including help) also respect their level.
        assert_eq!(choices(&game, "/li"), ["/list"]);
        assert_eq!(choices(&game, "/msg st"), ["/msg Steve"]);
        for line in ["/op ", "/o", "/locate structure vil", "/help op", "/help see", "/random res"] {
            assert!(choices(&game, line).is_empty(), "{line}");
        }
        assert_eq!(choices(&game, "/random "), ["/random roll", "/random value"]);
        game.run_console_command("op Alex");
        for (line, expected) in [
            ("/o", "/op"),
            ("/op ", "/op Steve"),
            ("/deop ", "/deop Alex"),
            ("/help whi", "/help whitelist"),
            ("/whitelist rem", "/whitelist remove"),
            ("/whitelist add a", "/whitelist add Alex"),
            ("/banlist p", "/banlist players"),
            ("/save-all f", "/save-all flush"),
            ("/kick A", "/kick Alex"),
            ("/ban st", "/ban Steve"),
            ("/ban @a", "/ban @a"),
            ("/locate structure village_p", "/locate structure village_plains"),
            ("/locate b", "/locate biome"),
            ("/execute run diff", "/execute run difficulty"),
        ] {
            assert_eq!(choices(&game, line), [expected], "{line}");
        }
        for line in ["/ban-ip ", "/setidletimeout "] {
            assert!(choices(&game, line).is_empty());
        }
        // The lists' own names.
        game.run_console_command("whitelist add Bob");
        game.run_console_command("ban Zed");
        game.run_console_command("ban-ip 10.0.0.9");
        assert_eq!(choices(&game, "/whitelist remove "), ["/whitelist remove Bob"]);
        assert_eq!(choices(&game, "/pardon "), ["/pardon Zed"]);
        assert_eq!(choices(&game, "/pardon-ip "), ["/pardon-ip 10.0.0.9"]);
        // An ambiguous prefix used to produce nothing here. Both choices
        // must now reach the guest with the right replacement range.
        alex.send(Packet::CommandSuggestion { id: 9, command: "/whitelist re".into() }).unwrap();
        alex.flush().unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        let answer = 'answer: loop {
            game.poll_lan();
            for packet in alex.poll().unwrap() {
                if let Packet::CommandSuggestions { id: 9, start, words } = packet {
                    break 'answer (start, words);
                }
            }
            let _ = steve.poll();
            assert!(Instant::now() < deadline, "the host answers");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(answer.0, 11);
        assert_eq!(answer.1, ["reload", "remove"]);
        game.run_console_command("deop Alex");
        assert!(choices(&game, "/whitelist remove ").is_empty());
        assert!(choices(&game, "/help whi").is_empty());
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The host's session is a placeholder: it holds no chunk, plays no
    /// part in sleep, selectors or the player list, may be any guest's
    /// name, and isn't saved.
    #[test]
    fn a_dedicated_servers_absent_host_holds_no_chunk_and_is_saved_nowhere() {
        let (mut game, dir) = open_test_server("no-host");
        assert!(!game.has_host() && !game.host_here());
        let spawn = game.session.player.pos.floor().as_ivec3();
        for _ in 0..40 {
            game.server_step();
        }
        // Java's dedicated server has no spawn chunks, and nobody is on.
        assert!(!game.world.is_entity_ticking(spawn), "nothing ticks round the absent host");
        assert!(!game.world.is_block_ticking(spawn));
        assert!(game.command_players().is_empty());
        assert!(game.named_players().is_empty());
        assert_eq!(game.sleepers[&game.dimension].counts(), (0, 0));
        let host_name = game.lan.profile.clone();
        assert_eq!(game.admit_guest(&host_name, None), Ok(()));
        // The console's commands: world ones run, the host's are refused.
        let said = |lines: Vec<Text>| lines.iter().map(Text::to_string).collect::<Vec<_>>().join("\n");
        assert_eq!(said(game.run_console_command("list")), "There are 0 of a max of 20 players online: ");
        game.run_console_command("time set 6000");
        assert!((game.day_time - 0.25).abs() < 1e-9);
        game.run_console_command("kill");
        assert!(!game.session.vitals.is_dead(), "the server's `kill` finds nobody");
        game.run_console_command("give @p minecraft:dirt");
        let dirt = crate::world::block::Block::DIRT;
        assert_eq!(game.session.inventory.find(dirt), None, "no selector finds the host");
        game.save_all();
        let level = Storage::new(dir.join("world")).load_level().unwrap();
        assert!(level.player.is_none(), "no player in the level file");
        for key in crate::app::save::HOST_KEYS {
            assert!(!level.props.contains_key(*key), "no host {key} in the level file");
        }
        assert!(level.props.contains_key("agents") && level.props.contains_key("gamerules"));
        drop(game);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn difficulty_write_failure_fails_execute_and_hardcore_stays_hard() {
        let (mut game, dir) = open_test_server("difficulty");
        let file = dir.join("server.properties");
        std::fs::write(&file, "difficulty=easy\n").unwrap();
        let said = |lines: Vec<Text>| lines.iter().map(Text::to_string).collect::<Vec<_>>().join("\n");
        let tmp = dir.join("server.properties.tmp");
        std::fs::create_dir(&tmp).unwrap();
        let command = "execute store success storage t ok byte 1 run difficulty hard";
        assert_eq!(said(game.run_console_command(command)), "Unable to save difficulty to server.properties");
        assert!(said(game.run_console_command("data get storage t ok")).ends_with("0b"));
        assert_eq!(game.difficulty, Difficulty::Easy);
        assert_eq!(game.server.as_ref().unwrap().config.difficulty, Difficulty::Easy);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "difficulty=easy\n");
        std::fs::remove_dir(tmp).unwrap();
        assert_eq!(said(game.run_console_command(command)), "The difficulty has been set to Hard");
        assert!(said(game.run_console_command("data get storage t ok")).ends_with("1b"));
        assert_eq!(game.server.as_ref().unwrap().config.difficulty, Difficulty::Hard);
        let saved = std::fs::read_to_string(&file).unwrap();
        assert!(saved.lines().any(|l| l == "difficulty=hard"));
        game.hardcore = true;
        assert_eq!(said(game.run_console_command("difficulty easy")), "The difficulty has been set to Easy");
        assert_eq!(game.difficulty, Difficulty::Hard);
        assert_eq!(std::fs::read_to_string(file).unwrap(), saved);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Run a guest's command through the socket, including the swap
    /// into that guest's level. Ignore join announcements.
    #[track_caller]
    fn check_guest_list(game: &mut Game, client: &mut Connection, command: &str, expected: &str) {
        client.send(Packet::Command(command.into())).unwrap();
        client.flush().unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut answer = String::new();
        loop {
            game.poll_lan();
            for packet in client.poll().unwrap() {
                let line = match packet {
                    Packet::Chat(line) => line,
                    Packet::StyledChat(json) => voxelcraft::text::decode(&json).into_string(),
                    _ => continue,
                };
                if answer.is_empty() && !line.starts_with("There are ") {
                    continue;
                }
                answer.push_str(&line);
                if answer == expected {
                    return;
                }
                assert!(expected.starts_with(&answer), "unexpected reply to {command}: {answer}");
            }
            assert!(Instant::now() < deadline, "the guest gets a reply to {command}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// `ListPlayersCommand` reads the server's PlayerList, including
    /// guests in other levels and between departure and arrival.
    #[test]
    fn list_follows_online_players_across_levels_and_trips() {
        use crate::app::guest_travel::Place;
        use crate::world::terrain::Dimension;
        use voxelcraft::agent::Agent;

        let (mut game, dir) = open_test_server("list");
        game.server.as_mut().unwrap().config.max_players = 17;
        let address = game.lan.host.as_ref().unwrap().address;
        // Alex returns in the Nether. Zed stays in the Overworld. Poll
        // without ticking so Bo's trip below cannot finish mid-assertion.
        game.agents.insert("Alex".into(), Agent::new(game.session.player.pos));
        game.agents.players.get_mut("Alex").unwrap().dimension = Some(Dimension::Nether);
        let mut alex = Connection::connect(address, "Alex").unwrap();
        let mut bo = Connection::connect(address, "Bo").unwrap();
        let mut zed = Connection::connect(address, "Zed").unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while game.online_guests().len() != 3 {
            game.poll_lan();
            for guest in [&mut alex, &mut bo, &mut zed] {
                guest.poll().unwrap();
            }
            assert!(Instant::now() < deadline, "the guests join");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(matches!(game.place_of("Alex"), Some(Place::Level(_))));
        let line = "There are 3 of a max of 17 players online: Alex, Bo, Zed";
        let console =
            |g: &mut Game, cmd| g.run_console_command(cmd).into_iter().map(|t| t.to_string()).collect::<Vec<_>>();
        assert_eq!(console(&mut game, "list"), [line]);
        game.run_console_command("execute in the_end run tp Bo 0 80 0");
        assert!(matches!(game.place_of("Bo"), Some(Place::Trip(_))));
        assert_eq!(console(&mut game, "/list"), [line]);
        // v1.12 Track 1: selectors read the whole `PlayerList`, as `/list` does.
        assert_eq!(game.command_players(), ["Alex", "Bo", "Zed"], "selectors see every online player");

        // The guest's command swaps in the Nether, holding Zed's level
        // aside while Bo is outside both levels.
        check_guest_list(&mut game, &mut alex, "/list", line);
        game.run_console_command("team add red");
        game.run_console_command("team join red Zed");
        game.run_console_command(r#"team modify red prefix "!""#);
        check_guest_list(&mut game, &mut alex, "/list", &line.replace("Zed", "!Zed"));
        let uuids = ["Alex", "Bo", "Zed"].map(|name| format!("{name} ({})", voxelcraft::commands::offline_uuid(name)));
        let with_uuids = format!("There are 3 of a max of 17 players online: {}", uuids.join(", "));
        check_guest_list(&mut game, &mut alex, "/list uuids", &with_uuids);
        game.run_console_command("scoreboard objectives add count dummy");
        assert_eq!(console(&mut game, "execute store result score #online count run list uuids"), [with_uuids]);
        assert_eq!(game.scoreboard.score("#online", "count").unwrap().value, 3);
        game.run_console_command("team remove red");

        bo.close("Leaving in transit");
        let deadline = Instant::now() + Duration::from_secs(20);
        while game.online_guests().len() != 2 {
            game.poll_lan();
            assert!(Instant::now() < deadline, "Bo leaves");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(game.agents.offline["Bo"]["dimension"], Dimension::End.name());
        assert_eq!(console(&mut game, "list"), ["There are 2 of a max of 17 players online: Alex, Zed"]);

        // A desktop game also lists its host first and keeps its LAN limit.
        game.server = None;
        game.lan.profile = "Host".into();
        let reply = game.run_server_command(None, PermissionLevel::All, "/list");
        assert_eq!(reply.feedback, ["There are 3 of a max of 9 players online: Host, Alex, Zed"]);
        drop(game);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn full_lan_list_includes_the_host_and_matches_admission() {
        let (mut game, dir) = open_test_server("full-lan-list");
        game.server = None;
        game.lan.profile = "Host".into();
        let address = game.lan.host.as_ref().unwrap().address;
        let mut guests: Vec<_> = (0..8).map(|i| Connection::connect(address, &format!("Guest{i}")).unwrap()).collect();
        let deadline = Instant::now() + Duration::from_secs(20);
        while game.online_guests().len() < guests.len() {
            game.poll_lan();
            for guest in &mut guests {
                guest.poll().unwrap();
            }
            assert!(Instant::now() < deadline, "all eight guests join");
            std::thread::sleep(Duration::from_millis(5));
        }
        check_guest_list(
            &mut game,
            &mut guests[0],
            "/list",
            "There are 9 of a max of 9 players online: Host, Guest0, Guest1, Guest2, Guest3, Guest4, Guest5, Guest6, Guest7",
        );
        let mut extra = Connection::connect(address, "Overflow").unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            game.poll_lan();
            if let Some(reason) = extra.poll().unwrap().into_iter().find_map(|p| match p {
                Packet::Disconnect(reason) => Some(reason),
                _ => None,
            }) {
                assert_eq!(reason, "LAN server is full (8 clients)");
                break;
            }
            assert!(Instant::now() < deadline, "the ninth guest is refused");
            std::thread::sleep(Duration::from_millis(5));
        }
        let reply = game.run_server_command(None, PermissionLevel::All, "/list uuids");
        assert!(reply.feedback[0].starts_with("There are 9 of a max of 9 players online: Host ("), "{reply:?}");
        drop(game);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn long_player_lists_reach_the_guest_in_full() {
        let (mut game, dir) = open_test_server("list-uuids");
        let address = game.lan.host.as_ref().unwrap().address;
        let names: Vec<_> = (0..20).map(|i| format!("PlayerWithALongName_{i:02}")).collect();
        let mut guests = Vec::new();
        for name in &names {
            guests.push(Connection::connect(address, name).unwrap());
            game.poll_lan();
        }
        let deadline = Instant::now() + Duration::from_secs(20);
        while game.online_guests().len() != guests.len() {
            game.poll_lan();
            for guest in &mut guests {
                guest.poll().unwrap();
            }
            assert!(Instant::now() < deadline, "all 20 guests join");
            std::thread::sleep(Duration::from_millis(5));
        }
        let entries: Vec<_> =
            names.iter().map(|n| format!("{n} ({})", voxelcraft::commands::offline_uuid(n))).collect();
        let expected = format!("There are 20 of a max of 20 players online: {}", entries.join(", "));
        assert!(expected.len() > 1024);
        check_guest_list(&mut game, &mut guests[0], "/list uuids", &expected);

        // Exercise the multi-packet fallback, including a split within
        // multibyte text, without needing hundreds of connections.
        let prefix = "界".repeat(550);
        game.scoreboard.add_team("large").prefix = Text::plain(&prefix);
        for name in &names {
            game.scoreboard.join(name, "large");
        }
        let entries: Vec<_> = names.iter().map(|n| format!("{prefix}{n}")).collect();
        let expected = format!("There are 20 of a max of 20 players online: {}", entries.join(", "));
        assert!(expected.len() > voxelcraft::lan::MAX_STYLED_CHAT);
        check_guest_list(&mut game, &mut guests[0], "/list", &expected);
        drop(game);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_guests_hands_use_the_current_spawn_exemption_between_ticks() {
        let (mut game, dir) = open_test_server("guest-hands-op");
        let guest = join_player(&mut game, "Builder");
        game.run_console_command("op Admin");
        let spawn = game.world_spawn;
        let check = |game: &mut Game, allowed: bool| {
            game.agent_hands("Builder", &mut Default::default(), |h| {
                assert_eq!(h.session.operator, allowed);
                assert_eq!(h.session.spawn_protects(spawn), !allowed);
            })
            .unwrap();
        };
        check(&mut game, false);
        game.run_console_command("op Builder");
        check(&mut game, true);
        game.run_console_command("deop Builder");
        check(&mut game, false);

        drop(guest);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// v1.11 Track 2: a guest's level is its `ops.json` level (none for
    /// others), `op` gives `op-permission-level`, spawn protection needs an
    /// operator and spares them, and the dedicated-only commands exist only
    /// on a server.
    #[test]
    fn operators_get_their_level_and_spawn_protection_spares_them() {
        let (mut game, dir) = open_test_server("ops");
        let said = |lines: Vec<Text>| lines.iter().map(Text::to_string).collect::<Vec<_>>().join("\n");
        let (time, kick) = ("time set 1000", "kick Steve");
        assert_eq!(game.player_level("Alex"), PermissionLevel::All);
        assert!(!game.player_level("Alex").allows(time) && !game.player_level("Alex").allows(kick));
        // Nobody is an operator: no spawn protection.
        assert_eq!(game.spawn_protection_for("Steve"), None);
        assert_eq!(said(game.run_console_command("op Alex")), "Made Alex a server operator");
        assert_eq!(game.player_level("Alex"), PermissionLevel::Owners);
        assert!(game.player_level("Alex").allows(time) && game.player_level("Alex").allows(kick));
        assert_eq!(game.player_level("Steve"), PermissionLevel::All);
        // `op-permission-level` 2: a game master, not an admin.
        game.server.as_mut().unwrap().config.op_permission_level = 2;
        assert_eq!(said(game.run_console_command("op Steve")), "Made Steve a server operator");
        assert_eq!(game.player_level("Steve"), PermissionLevel::Gamemasters);
        assert!(game.player_level("Steve").allows(time) && !game.player_level("Steve").allows(kick));
        let ops = std::fs::read_to_string(dir.join("ops.json")).unwrap();
        assert!(ops.contains("\"name\": \"Steve\",\n    \"level\": 2,"), "{ops}");
        // Spawn protection: non-operators within 16 blocks of the spawn.
        let spawn = game.world_spawn;
        assert_eq!(game.spawn_protection_for("Zed"), Some((spawn, 16)));
        assert_eq!(game.spawn_protection_for("Alex"), None);
        game.server.as_mut().unwrap().config.spawn_protection = 0;
        assert_eq!(game.spawn_protection_for("Zed"), None);
        game.server.as_mut().unwrap().config.spawn_protection = 16;
        // Failures, in red.
        let lines = game.run_console_command("deop Zed");
        assert_eq!(said(lines.clone()), "Nothing changed. The player is not an operator");
        assert_eq!(lines[0].to_string(), "Nothing changed. The player is not an operator");
        assert_eq!(
            said(game.run_console_command("op")),
            "Unknown or incomplete command. See below for error\nop<--[HERE]"
        );
        assert_eq!(said(game.run_console_command("op Not-A-Name")), "That player does not exist");
        assert_eq!(said(game.run_console_command("deop Alex")), "Made Alex no longer a server operator");
        assert_eq!(said(game.run_console_command("deop Steve")), "Made Steve no longer a server operator");
        assert_eq!(game.spawn_protection_for("Zed"), None, "no operators left");
        // `/kick` from the console finds nobody online.
        assert_eq!(said(game.run_console_command("kick Steve")), "No player was found");
        // The other admin commands' texts.
        assert_eq!(said(game.run_console_command("banlist")), "There are no bans");
        assert_eq!(said(game.run_console_command("ban Steve Griefing")), "Banned Steve: Griefing");
        assert_eq!(said(game.run_console_command("ban Steve")), "Nothing changed. The player is already banned");
        assert_eq!(said(game.run_console_command("ban-ip 10.0.0.9")), "Banned IP 10.0.0.9: Banned by an operator.");
        assert_eq!(said(game.run_console_command("ban-ip Nobody")), "Invalid IP address or unknown player");
        assert_eq!(
            said(game.run_console_command("banlist")),
            "There are 2 ban(s):\nSteve was banned by Server: Griefing\n10.0.0.9 was banned by Server: Banned by an operator."
        );
        assert_eq!(
            said(game.run_console_command("banlist ips")),
            "There are 1 ban(s):\n10.0.0.9 was banned by Server: Banned by an operator."
        );
        assert_eq!(said(game.run_console_command("pardon-ip 10.0.0.9")), "Unbanned IP 10.0.0.9");
        assert_eq!(said(game.run_console_command("pardon-ip 10.0.0.9")), "Nothing changed. That IP isn't banned");
        assert_eq!(said(game.run_console_command("pardon-ip nope")), "Invalid IP address");
        assert_eq!(said(game.run_console_command("whitelist list")), "There are no whitelisted players");
        assert_eq!(said(game.run_console_command("whitelist off")), "Whitelist is already turned off");
        assert_eq!(said(game.run_console_command("setidletimeout 5")), "The player idle timeout is now 5 minute(s)");
        assert_eq!(game.server.as_ref().unwrap().config.player_idle_timeout, 5);
        assert_eq!(said(game.run_console_command("setidletimeout 0")), "The player idle timeout is now disabled");
        assert_eq!(said(game.run_console_command("setidletimeout -1")), "Integer must not be less than 0, found -1");
        assert_eq!(said(game.run_console_command("save-on")), "Saving is already turned on");
        assert_eq!(said(game.run_console_command("save-off")), "Automatic saving is now disabled");
        assert!(game.server_saving_off);
        assert_eq!(said(game.run_console_command("list")), "There are 0 of a max of 20 players online: ");
        // A player's command is logged as `[Name: message]`
        // (`log_admin_commands`); the server's own isn't.
        let guest = super::super::server_admin::Caller::Guest("Alex");
        let lines = game.admin_command(guest, "whitelist add Bob").unwrap();
        assert_eq!(said(lines), "Added Bob to the whitelist");
        let logged = game.console.lines.back().map(|l| l.to_string());
        assert_eq!(logged.as_deref(), Some("[Alex: Added Bob to the whitelist]"));
        assert!(!game.server_stopping());
        assert!(!game.server_console_line("stop"), "`stop` stops the server");
        // A desktop game has none of the dedicated server's commands.
        let server = game.server.take();
        assert!(game.admin_command(super::super::server_admin::Caller::Host, "op Alex").is_none());
        assert!(game.admin_command(super::super::server_admin::Caller::Host, "kick Alex").is_some());
        game.server = server;
        drop(game);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// v1.11 Track 2: `player-idle-timeout`: a guest idle for longer than
    /// the timeout is disconnected with Java's text; one who acted isn't.
    #[test]
    fn an_idle_guest_is_disconnected_after_the_timeout() {
        let (mut game, dir) = open_test_server("idle");
        game.server.as_mut().unwrap().config.player_idle_timeout = 1;
        let mut client = join_alex(&mut game);
        let deadline = Instant::now() + Duration::from_secs(20);
        game.set_idle_for_tests("Alex", Duration::from_secs(59));
        game.poll_lan();
        assert_eq!(game.online_guests(), vec!["Alex".to_string()], "not yet idle for a minute");
        game.set_idle_for_tests("Alex", Duration::from_secs(61));
        game.poll_lan();
        assert!(game.online_guests().is_empty(), "idle past the minute");
        let mut reason = None;
        while reason.is_none() && Instant::now() < deadline {
            match client.poll() {
                Ok(packets) => {
                    reason = packets.into_iter().find_map(|p| match p {
                        voxelcraft::lan::Packet::Disconnect(r) => Some(r),
                        _ => None,
                    })
                }
                Err(_) => break,
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(reason.as_deref(), Some("You have been idle for too long!"));
        drop(game);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn javas_defaults() {
        let c = Config::new(PathBuf::from("srv"));
        assert_eq!(c.level_name, "world");
        assert_eq!(c.address, "0.0.0.0:25565".parse().unwrap());
        assert_eq!((c.game_mode, c.difficulty, c.hardcore), (GameMode::Survival, Difficulty::Easy, false));
        assert_eq!((c.view_distance, c.simulation_distance, c.pause_when_empty_seconds), (10, 10, 60));
        // v1.11 Track 2 (26.4's white-list is on by default).
        assert_eq!((c.max_players, c.white_list, c.enforce_whitelist), (20, true, false));
        assert_eq!((c.op_permission_level, c.function_permission_level), (4, 2));
        assert_eq!((c.player_idle_timeout, c.spawn_protection), (0, 16));
        let world = c.new_world().unwrap();
        assert!(world.allow_commands && !world.hardcore);
        // v1.11 Track 1: the rest of `DedicatedServerProperties`' defaults.
        assert_eq!(c.motd, "A Minecraft Server");
        assert!(c.enable_status && !c.hide_online_players);
        assert!(!c.allow_flight && !c.force_gamemode && c.log_ips && c.server_icon.is_none());
    }

    /// v1.11 Track 1: `tickServer` autosaves on the 6000th tick, then every
    /// 300 seconds of ticks at the tick rate (at least 100); with saving
    /// off the count runs out and starts again, saving nothing.
    #[test]
    fn the_server_autosaves_every_6000_ticks_unless_saving_is_off() {
        let mut s = server(60);
        for _ in 1..6000 {
            assert!(!s.autosave_due(20.0, false));
        }
        assert!(s.autosave_due(20.0, false), "the 6000th tick");
        for _ in 1..6000 {
            assert!(!s.autosave_due(20.0, true));
        }
        assert!(!s.autosave_due(20.0, true), "saving off: due, but nothing saved");
        for _ in 1..6000 {
            assert!(!s.autosave_due(20.0, false));
        }
        // `/tick rate 1` as it runs out: the next is 300 ticks away; never
        // under 100.
        assert!(s.autosave_due(1.0, false), "the count started again");
        for _ in 1..300 {
            assert!(!s.autosave_due(1.0, false));
        }
        assert!(s.autosave_due(1.0, false));
        assert_eq!(autosave_interval(0.1), 100);
    }

    /// v1.11 Track 1: `runServer`'s "Can't keep up!": over two seconds
    /// behind at 20 ticks a second warns and skips the ticks behind, at
    /// most once in 15 seconds of the schedule; nearer, it catches up.
    #[test]
    fn cant_keep_up_warns_at_most_every_15_seconds() {
        const MS: u64 = 1_000_000;
        let tick = 50 * MS;
        let mut p = Pacing::new(0);
        assert_eq!(p.before_tick(0, tick, false), None);
        assert_eq!(p.next, 50 * MS);
        // 1.9 s behind: caught up tick by tick, no warning.
        assert_eq!(p.before_tick(1_950 * MS, tick, false), None);
        assert_eq!(p.next, 100 * MS);
        // 2.5 s behind: the first warning, and the schedule jumps.
        assert_eq!(p.before_tick(2_600 * MS, tick, false), Some((2_500, 50)));
        assert_eq!(p.next, 2_650 * MS);
        // Behind again 3 s later: within 15 s, so no warning or skip.
        assert_eq!(p.before_tick(5_700 * MS, tick, false), None);
        assert_eq!(p.next, 2_700 * MS);
        // Once the schedule is 15 s past the last warning, it warns again.
        p.next = 17_600 * MS;
        assert_eq!(p.before_tick(20_000 * MS, tick, false), Some((2_400, 48)));
        // A sprint runs at once and starts the 15 s again.
        assert_eq!(p.before_tick(90_000 * MS, tick, true), None);
        assert_eq!(p.next, 90_000 * MS);
        assert_eq!(p.before_tick(95_000 * MS, tick, false), None);
    }

    /// v1.11 Track 1: `loadStatusIcon` takes a 64 x 64 PNG and logs and
    /// ignores any other, the server's own before the world's.
    #[test]
    fn the_status_icon_must_be_64_by_64() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-servers")
            .join(format!("icon-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let world = dir.join("world");
        std::fs::create_dir_all(&world).unwrap();
        let png = |w: u32, h: u32| {
            let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
            bytes.extend(b"IHDR");
            bytes.extend(w.to_be_bytes());
            bytes.extend(h.to_be_bytes());
            bytes.extend([8, 6, 0, 0, 0]);
            bytes
        };
        assert_eq!(status_icon(&dir, &world), None);
        std::fs::write(world.join("icon.png"), png(64, 64)).unwrap();
        assert_eq!(status_icon(&dir, &world), Some(png(64, 64)), "the world's icon");
        std::fs::write(dir.join("server-icon.png"), png(128, 128)).unwrap();
        assert_eq!(status_icon(&dir, &world), None, "the server's own, refused");
        std::fs::write(dir.join("server-icon.png"), b"not a png").unwrap();
        assert_eq!(png_size(b"not a png"), Err("Bad PNG Signature".into()));
        assert_eq!(status_icon(&dir, &world), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `tickServer`: 1200 empty ticks run, the 1200th pauses (once), and a
    /// player joining resumes at once.
    #[test]
    fn an_empty_server_pauses_after_its_seconds_and_a_player_resumes_it() {
        let mut s = server(60);
        for _ in 1..1200 {
            assert_eq!(s.step(0, false), Step::Tick);
        }
        assert_eq!(s.step(0, false), Step::Paused { first: true });
        assert_eq!(s.step(0, false), Step::Paused { first: false });
        assert_eq!(s.step(1, false), Step::Tick);
        assert_eq!(s.step(0, false), Step::Tick, "the count starts again");
        // A sprint keeps it running; 0 never pauses.
        let mut s = server(1);
        for _ in 0..40 {
            assert_eq!(s.step(0, true), Step::Tick);
        }
        let mut s = server(0);
        for _ in 0..10_000 {
            assert_eq!(s.step(0, false), Step::Tick);
        }
    }

    /// v1.14 Track 19, second review: `TickRateManager.isEntityFrozen`: in a
    /// frozen game a cart and a cow stop in the air and are drawn there, not
    /// between their last two places.
    #[test]
    fn a_frozen_game_holds_what_was_moving() {
        use crate::entity::minecart::{CartKind, Minecart};
        use glam::DVec3;
        let (mut game, dir) = open_test_server("frozen-carts");
        let cell = game.session.player.pos.floor().as_ivec3().with_y(250);
        // Both in the forced chunk: what leaves the loaded land leaves play.
        let pos = DVec3::new(f64::from(cell.x & !15) + 4.5, 250.0, f64::from(cell.z & !15) + 8.5);
        game.run_console_command(&format!("forceload add {} {}", cell.x, cell.z));
        let deadline = Instant::now() + Duration::from_secs(20);
        while !game.world.is_entity_ticking(cell) {
            assert!(Instant::now() < deadline, "the forced chunk loads");
            game.world.set_player_centers(&[]);
            game.world.update_background();
            game.tick();
            std::thread::sleep(Duration::from_millis(5));
        }
        let e = &mut game.mobs.entities;
        e.minecarts.push(Minecart::new(9001, CartKind::Rideable, pos));
        e.spawn(crate::entity::MobKind::Cow, pos + DVec3::X * 3.0);
        let at = |g: &Game| {
            let (e, a) = (&g.mobs.entities, g.frozen_alpha(0.25));
            let c = e.minecarts.iter().find(|c| c.id == 9001).unwrap();
            let m = e.mobs.iter().find(|m| m.kind == crate::entity::MobKind::Cow && m.pos.y > 200.0).unwrap();
            [(c.pos.y, c.previous_pos.y, a), (m.pos.y, m.previous_pos.y, a)]
        };
        for _ in 0..3 {
            game.tick();
        }
        let falling = at(&game);
        assert!(falling.iter().all(|&(now, was, alpha)| now < was && alpha == 0.25), "{falling:?}");
        game.run_console_command("tick freeze");
        for _ in 0..2 {
            game.tick();
            assert_eq!(at(&game), falling.map(|(now, ..)| (now, now, 1.0)));
        }
        game.run_console_command("tick step 1");
        game.tick();
        assert!(at(&game).iter().zip(falling).all(|(a, b)| a.0 < b.0 && a.2 == 0.25), "a step");
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }
}
