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

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::{Game, Gpu, Shell, settings, title};
use crate::Args;
use crate::simulation::difficulty::Difficulty;
use crate::world::storage::Storage;
use voxelcraft::agent::PermissionLevel;
use voxelcraft::rules::{GameMode, GameRules};
use voxelcraft::text::Text;

/// Java's `server-port` default.
pub const DEFAULT_PORT: u16 = 25565;

/// What a dedicated server runs with: Java 26.4's `server.properties`
/// defaults (`DedicatedServerProperties`) until Track 1 reads that file.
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
    /// v1.11 Track 2 (players and permissions; Track 1 reads them from
    /// `server.properties`): `max-players` (20), replacing the LAN's 8.
    pub max_players: u32,
    /// `white-list` (false): only operators and `whitelist.json`'s players
    /// may join.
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
}

impl Config {
    /// Java's defaults, for the server in `dir`.
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            level_name: "world".into(),
            address: SocketAddr::from((Ipv4Addr::UNSPECIFIED, DEFAULT_PORT)),
            seed: None,
            game_mode: GameMode::Survival,
            difficulty: Difficulty::Easy,
            hardcore: false,
            view_distance: 10,
            simulation_distance: 10,
            pause_when_empty_seconds: 60,
            max_players: 20,
            white_list: false,
            enforce_whitelist: false,
            op_permission_level: 4,
            function_permission_level: 2,
            player_idle_timeout: 0,
            spawn_protection: 16,
        }
    }

    /// The world a server creates when its folder has none
    /// (`DedicatedServerProperties.createDimensions` and `worldOptions`).
    /// A dedicated server has no Allow Cheats: operators decide who runs
    /// commands, so the world allows them.
    fn new_world(&self) -> title::NewWorld {
        title::NewWorld {
            name: self.level_name.clone(),
            seed: self.seed,
            mode: self.game_mode,
            difficulty: if self.hardcore { Difficulty::Hard } else { self.difficulty },
            hardcore: self.hardcore,
            allow_commands: true,
            rules: Box::new(GameRules::default()),
            data_packs: None,
        }
    }
}

/// The server's own state while it runs ([`Game::server`]).
pub(super) struct Server {
    pub config: Config,
    /// `MinecraftServer.emptyTicks`: ticks in a row with nobody online.
    empty_ticks: u32,
    /// v1.11 Track 2: operators, whitelist and bans
    /// ([`super::server_lists`]), read from the server's folder by [`open`].
    pub lists: super::server_lists::Lists,
    /// v1.11 Track 2: `/stop` ran (`MinecraftServer.halt`): the server
    /// stops after this tick.
    pub stopping: bool,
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
        Self { config, empty_ticks: 0, lists: Default::default(), stopping: false }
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

/// Prints a console line ([`super::console::Console::echo`]).
pub(super) fn print_line(line: &Text) {
    log::info!("{line}");
}

/// Set by SIGINT or SIGTERM.
static SIGNALLED: AtomicBool = AtomicBool::new(false);

/// SIGINT (Ctrl+C) and SIGTERM stop the server cleanly, as Java's shutdown
/// hook does (`Main`: `dedicatedServer.halt(true)`). The C library's
/// `signal` is in every target's standard library, so no crate is needed.
#[cfg(any(unix, windows))]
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

#[cfg(not(any(unix, windows)))]
fn install_signals() {}

/// The console: standard input's lines, then `None` at its end
/// (`DedicatedServer`'s console thread).
fn read_console() -> mpsc::Receiver<Option<String>> {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new().name("Server console handler".into()).spawn(move || {
        let stdin = std::io::stdin();
        let mut line = String::new();
        loop {
            line.clear();
            match stdin.read_line(&mut line) {
                Ok(0) | Err(_) => {
                    let _ = tx.send(None);
                    return;
                }
                Ok(_) => {
                    if tx.send(Some(line.trim_end_matches(['\r', '\n']).to_string())).is_err() {
                        return;
                    }
                }
            }
        }
    });
    if let Err(e) = spawned {
        log::error!("Exception handling console input: {e}");
    }
    rx
}

/// Logs to standard output as Java's server console does:
/// `[HH:MM:SS] [Server thread/INFO]: message`, local time.
fn init_logging() {
    use std::io::Write;
    let mut logger =
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,voxelcraft=info"));
    logger.target(env_logger::Target::Stdout);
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

/// Runs the server in `config.dir` until it is stopped. Returns the
/// process's exit code: 0 after a clean stop.
pub fn run(args: &Args, config: Config) -> i32 {
    init_logging();
    install_signals();
    let console = read_console();
    let started = Instant::now();
    log::info!("Starting VoxelCraft server version {}", env!("CARGO_PKG_VERSION"));
    let Some(mut game) = open(args, config) else { return 1 };
    log::info!("Done ({:.3}s)! For help, type \"help\"", started.elapsed().as_secs_f64());
    let mut next = Instant::now();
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
        game.poll_lan();
        // v1.11 Track 2: a guest's `/stop`.
        if game.server_stopping() {
            break;
        }
        game.server_step();
        game.poll_region_storage();
        // 20 ticks a second (or `/tick rate`'s), catching up after a slow
        // tick without running a burst of them. Track 1 adds Java's
        // "Can't keep up!" warning.
        next += game.tick_rate.tick_duration();
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        } else if now - next > Duration::from_secs(2) {
            next = now;
        }
    }
    game.stop_server();
    0
}

/// Opens (or creates) the server's world and starts listening: the game
/// ready to tick, or `None` once what went wrong is logged.
fn open(args: &Args, config: Config) -> Option<Game> {
    if let Err(e) = std::fs::create_dir_all(&config.dir) {
        log::error!("Can't use the server folder {}: {e}", config.dir.display());
        return None;
    }
    let level = config.level_name.clone();
    let storage = Storage::new(config.dir.join(&level));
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
    if let Some(e) = super::unreadable_level(&storage, false) {
        log::error!("Can't open the world \"{level}\": {e}; nothing was changed");
        return None;
    }
    let new = (!storage.exists()).then(|| config.new_world());
    log::info!("Default game type: {}", config.game_mode.name());
    log::info!("Preparing level \"{level}\"");
    let mut settings = settings::Settings {
        render_distance: config.view_distance,
        simulation_distance: config.simulation_distance,
        ..Default::default()
    };
    let packs = super::resource_packs::Packs::load(None, &[], &mut settings);
    let shell = Shell {
        renderer: Gpu::none(),
        audio: crate::audio::Audio::silent(),
        settings,
        settings_path: None,
        updates: crate::update::Updater::new(&config.dir, crate::update::Source::GitHub, false),
        packs,
        gilrs: None,
        loading: None,
    };
    let address = config.address;
    let mut game = Game::start(shell, args, &config.dir, &level, new);
    game.session_lock = Some(lock);
    game.console.echo = true;
    // v1.11 Track 2: `DedicatedPlayerList` reads (and creates) the lists.
    let mut server = Server::new(config);
    server.lists = super::server_lists::Lists::load(&server.config.dir);
    game.server = Some(server);
    // Every chunk the main level holds is a server's: none is meshed.
    game.world.set_background(true);
    match voxelcraft::lan::Listener::bind(address) {
        Ok(listener) => {
            let bound = listener.address;
            let ip = if bound.ip().is_unspecified() { "*".to_string() } else { bound.ip().to_string() };
            log::info!("Starting VoxelCraft server on {ip}:{}", bound.port());
            game.lan.host = Some(listener);
        }
        Err(e) => {
            log::warn!("**** FAILED TO BIND TO PORT!");
            log::warn!("The exception was: {e}");
            log::warn!("Perhaps a server is already running on that port?");
            game.stop_server();
            return None;
        }
    }
    Some(game)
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
                if first {
                    let seconds = server.config.pause_when_empty_seconds;
                    log::info!("Server empty for {seconds} seconds, pausing");
                    // v1.11 Track 2: not after `/save-off` (Java's `noSave`).
                    if !self.server_saving_off {
                        self.autosave();
                    }
                }
            }
            Step::Tick if sprinting => self.sprint_ticks(),
            Step::Tick => {
                // What the guests and the tickets reach loads (the main level
                // is a background one: nothing is meshed), lit before the
                // tick reads it.
                let centers = self.agents.chunk_loading_positions(&self.gamerules);
                self.world.set_player_centers(&centers);
                self.world.update_background();
                self.world.update_block_light();
                let started = Instant::now();
                self.tick();
                let took = started.elapsed();
                self.lan.stats_tick_secs += took.as_secs_f64();
                self.lan.stats_tick_max = self.lan.stats_tick_max.max(took.as_secs_f64());
                self.tick_rate.record(took.as_nanos() as u64, false);
                self.send_lan_state();
            }
        }
        self.sprint_reports();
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
    /// no entity, at the world spawn in the Overworld, named `Server`, with
    /// the owner's permission level (4). Returns its feedback and errors.
    /// Java's server source always hears its own feedback
    /// (`MinecraftServer.acceptsSuccess`), whatever `send_command_feedback`
    /// says. Track 1's console and Track 2's admin commands start here.
    pub(super) fn run_console_command(&mut self, input: &str) -> Vec<Text> {
        let input = input.trim().trim_start_matches('/');
        // v1.11 Track 2: the operator commands.
        if let Some(lines) = self.admin_command(super::server_admin::Caller::Server, input) {
            self.apply_admin_outputs();
            return lines;
        }
        let spawn = self.world_spawn;
        let level = PermissionLevel::Owners;
        let reply = self.with_command_server(None, |server, _| server.run_as_server(level, spawn, input));
        let Some(reply) = reply else { return vec![Text::from("The server isn't running a world")] };
        let errors = reply.error_texts();
        let lines: Vec<Text> = reply.feedback.into_iter().map(Text::from).chain(errors).collect();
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
    /// the desktop game quits in).
    pub(super) fn stop_server(&mut self) {
        log::info!("Stopping server");
        log::info!("Saving players");
        log::info!("Saving worlds");
        self.save_all();
        self.close_lan("Server closed");
        match self.save_error.take() {
            Some(e) => log::error!("The world couldn't be saved: {e}"),
            None => log::info!("Saved the world"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(seconds: u32) -> Server {
        let mut config = Config::new(PathBuf::from("."));
        config.pause_when_empty_seconds = seconds;
        Server::new(config)
    }

    /// A server game on a new world in a folder under `target/`, listening
    /// on a free local port.
    fn open_test_server(name: &str) -> (Game, PathBuf) {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-servers")
            .join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let args = crate::parse_args_from(["--server".to_string(), dir.display().to_string()]).unwrap();
        let mut config = Config::new(dir.clone());
        config.address = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
        config.seed = Some(1);
        (open(&args, config).expect("the server opens"), dir)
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
        assert_eq!(game.sleep_count(), (0, 0));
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
        let address = game.lan.host.as_ref().unwrap().address;
        let mut client = voxelcraft::lan::Connection::connect(address, "Alex").unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while game.online_guests().is_empty() {
            game.poll_lan();
            let _ = client.poll();
            assert!(Instant::now() < deadline, "the guest joins");
            std::thread::sleep(Duration::from_millis(5));
        }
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
        // v1.11 Track 2.
        assert_eq!((c.max_players, c.white_list, c.enforce_whitelist), (20, false, false));
        assert_eq!((c.op_permission_level, c.function_permission_level), (4, 2));
        assert_eq!((c.player_idle_timeout, c.spawn_protection), (0, 16));
        let world = c.new_world();
        assert!(world.allow_commands && !world.hardcore);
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
}
