//! v1.0 R17d: the world's Allow Cheats flag and default game mode, as Java
//! 26.3 keeps them in `level.dat` (`PrimaryLevelData`'s `allowCommands`
//! and `GameType`), and who may run which commands
//! (`IntegratedServer.getProfilePermissions`).
use super::*;
use std::collections::BTreeMap;
use voxelcraft::agent::PermissionLevel;

/// The level-file key for Java's `allowCommands`.
pub(super) const ALLOW_COMMANDS_KEY: &str = "allow_commands";
/// The level-file key for Java's world `GameType` (the default game mode).
pub(super) const DEFAULT_MODE_KEY: &str = "default_game_mode";

/// Writes Java's `allowCommands` and world `GameType` into the level
/// file's properties (keys added in R17d; older versions ignore them).
pub(super) fn record(props: &mut BTreeMap<String, String>, allow_commands: bool, default_mode: GameMode) {
    props.insert(ALLOW_COMMANDS_KEY.to_string(), allow_commands.to_string());
    props.insert(DEFAULT_MODE_KEY.to_string(), default_mode.name().to_string());
}

/// Whether a saved world allows commands: its saved flag, or for a world
/// saved before R17d, which has none, Java 26.4's default for a level file
/// without `allowCommands` (`LevelSettings.parse`: `GameType ==
/// CREATIVE`), read against the world's game type, which for those worlds
/// is [`saved_default_mode`]: on for a Creative world, off for Survival,
/// Adventure, Spectator and every Hardcore world. v1.12 Track 8 (owner
/// decision 13); from R17d to 1.11 they opened with commands on, as every
/// command had run in them before. Select World's `, Commands` reads the
/// same (`LevelSummary` parses the same `LevelSettings`).
pub(in crate::app) fn saved_allow_commands(props: &BTreeMap<String, String>) -> bool {
    match props.get(ALLOW_COMMANDS_KEY) {
        Some(v) => v != "false" && v != "0",
        None => saved_default_mode(props) == GameMode::Creative,
    }
}

/// A saved world's default game mode. Worlds saved before R17d take the
/// host's saved game mode, except Hardcore worlds, whose game type is
/// always Survival in Java (`SelectedGameMode.HARDCORE`).
pub(in crate::app) fn saved_default_mode(props: &BTreeMap<String, String>) -> GameMode {
    if let Some(mode) = props.get(DEFAULT_MODE_KEY).and_then(|m| GameMode::from_name(m)) {
        return mode;
    }
    if props.get("hardcore").is_some_and(|v| v == "true" || v == "1") {
        return GameMode::Survival;
    }
    props.get("mode").and_then(|m| GameMode::from_name(m)).unwrap_or_default()
}

/// Java's Create New World default (`WorldCreationUiState.isAllowCommands`
/// with the toggle untouched): on for Creative, off for Survival, and
/// always off for Hardcore.
pub(in crate::app) fn creation_default(mode: GameMode, hardcore: bool) -> bool {
    !hardcore && mode == GameMode::Creative
}

/// The flag a starting world has: Create New World's toggle, the saved
/// flag, or, for a world the command line creates, Java's default turned
/// on by `--allow-commands` or by asking agents or LAN players to have
/// commands (`--agent-cheats`, `--lan-cheats`), which need it. On an
/// existing world `--allow-commands` turns it on, as World Options would.
pub(super) fn starting_allow_commands(
    new: Option<&title::NewWorld>,
    existing: Option<&BTreeMap<String, String>>,
    args: &Args,
    mode: GameMode,
    hardcore: bool,
) -> bool {
    if let Some(new) = new {
        return new.allow_commands;
    }
    if let Some(props) = existing {
        return args.allow_commands || saved_allow_commands(props);
    }
    args.allow_commands || creation_default(mode, hardcore) || (!hardcore && (args.agent_cheats || args.lan_cheats))
}

/// The default game mode a starting world has: the game mode chosen on
/// Create New World (Hardcore is Survival), the saved one, or the starting
/// player's for a world the command line creates.
pub(super) fn starting_default_mode(
    new: Option<&title::NewWorld>,
    existing: Option<&BTreeMap<String, String>>,
    mode: GameMode,
    hardcore: bool,
) -> GameMode {
    if let Some(new) = new {
        return new.mode;
    }
    if let Some(props) = existing {
        return saved_default_mode(props);
    }
    if hardcore { GameMode::Survival } else { mode }
}

/// `GameType.getLongDisplayName` (`gameMode.*`).
pub(in crate::app) fn long_mode_name(mode: GameMode) -> &'static str {
    match mode {
        GameMode::Survival => "Survival Mode",
        GameMode::Creative => "Creative Mode",
        GameMode::Adventure => "Adventure Mode",
        GameMode::Spectator => "Spectator Mode",
    }
}

impl Game {
    /// The host's command permission level: an operator while the world
    /// allows commands. A LAN guest's own game has none of the host's
    /// world; its commands go to the host.
    pub(super) fn host_level(&self) -> PermissionLevel {
        PermissionLevel::owner(self.allow_commands && self.lan.client.is_none())
    }

    /// Another player's level: a LAN guest has command access from Open to
    /// LAN, a CLI agent from `--agent-cheats`, and either only while the
    /// world allows commands. Dedicated servers also check the operator list.
    pub(super) fn player_level(&self, name: &str) -> PermissionLevel {
        // During poll_lan the peers are out of self.lan. The online
        // profile still identifies a guest, even while changing levels.
        if let Some((_, bot)) = self.online_bots().find(|(n, _)| *n == name) {
            return self.connected_level(name, bot.lan_guest);
        }
        // An offline profile has no listener. For example, the console
        // can change a server operator's level before they join.
        self.profile_level(name, false)
    }

    /// The same permission for actions, operator items, and mod queries.
    /// The caller already knows which connection owns this profile.
    pub(super) fn connected_level(&self, name: &str, guest: bool) -> PermissionLevel {
        if guest || self.pads.seated(name) { self.profile_level(name, guest) } else { self.cli_level(name) }
    }

    /// Also used while ticking a level with its players temporarily taken
    /// out of the map, when looking up a LAN profile by name would fail.
    pub(super) fn profile_level(&self, name: &str, guest: bool) -> PermissionLevel {
        if let Some(server) = &self.server {
            return server.lists.op_level(name).map_or(PermissionLevel::All, PermissionLevel::from_number);
        }
        let access = if guest { self.lan.cheats } else { self.agents.cheats };
        PermissionLevel::guest(self.allow_commands, access)
    }

    /// World Options' Allow Cheats (`IntegratedServer.setWorldAllowCommands`):
    /// with Java's Force Game Mode on, players who lose their commands
    /// return to the world's game mode.
    pub(super) fn set_allow_commands(&mut self, allow: bool) {
        if allow == self.allow_commands {
            return;
        }
        self.allow_commands = allow;
        self.enforce_default_mode();
        self.sync_host_operator();
    }

    /// Sets the world's default game mode. World Options
    /// (`setWorldGameType`) puts every player without commands into it at
    /// once; `/defaultgamemode` only does that while the world is open to
    /// LAN and isn't Hardcore (`getForcedGameType`). Players who join later
    /// (new LAN guests, controller seats and CLI agents) start in it.
    pub(super) fn set_default_mode(&mut self, mode: GameMode, command: bool) {
        self.default_mode = mode;
        self.lan.mode = mode;
        // v1.11: a dedicated server's `force-gamemode` decides.
        if !command || (self.lan.host.is_some() && self.enforces_default_mode()) {
            self.enforce_default_mode();
        }
    }

    /// `IntegratedServer.updateGameModeBasedOnPermission` with Force Game
    /// Mode on (Java's default; VoxelCraft has no switch for it): every
    /// player below `GAMEMASTER` is put into the world's game mode.
    pub(super) fn enforce_default_mode(&mut self) {
        let mode = self.default_mode;
        if self.has_host()
            && self.lan.client.is_none()
            && self.host_level() < PermissionLevel::Gamemasters
            && self.session.mode != mode
        {
            self.set_mode(mode);
        }
        // v1.11: on a dedicated server `force-gamemode` puts everyone in it,
        // whatever their level (`DedicatedServer.getForcedGameType`).
        let everyone = self.server.is_some();
        // v1.10 Track 1: in every level.
        let forced: Vec<String> = self
            .all_profiles()
            .into_iter()
            .filter(|(name, _)| everyone || self.player_level(name) < PermissionLevel::Gamemasters)
            .map(|(name, _)| name.clone())
            .collect();
        for (name, bot) in self.every_bot_mut() {
            if forced.contains(name) && bot.agent.session.mode != mode {
                bot.agent.set_mode(mode);
            }
        }
    }

    /// `/defaultgamemode`, from any player allowed to run it.
    pub(super) fn default_game_mode_command(&mut self, mode: GameMode) -> String {
        self.set_default_mode(mode, true);
        format!("The default game mode is now {}", long_mode_name(mode))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    /// v1.12 Track 8 (owner decision 13): a world saved before R17d opens
    /// with Java's default for a level file without `allowCommands`
    /// (`LevelSettings.parse`: `GameType == CREATIVE`), its game type being
    /// the player's saved mode, or Survival in Hardcore.
    #[test]
    fn old_worlds_take_javas_default_and_the_players_mode() {
        let creative = props(&[("mode", "creative")]);
        assert!(saved_allow_commands(&creative), "an old Creative world allows commands");
        assert_eq!(saved_default_mode(&creative), GameMode::Creative);
        let survival = props(&[("mode", "survival")]);
        assert!(!saved_allow_commands(&survival), "an old Survival world doesn't");
        assert_eq!(saved_default_mode(&survival), GameMode::Survival);
        for mode in ["adventure", "spectator"] {
            assert!(!saved_allow_commands(&props(&[("mode", mode)])), "{mode}");
        }
        // No mode at all is Java's `GameType` 0, Survival.
        assert!(!saved_allow_commands(&props(&[])));
        // A Hardcore player who died is a spectator; the world is Survival,
        // and so is one whose player had turned to Creative.
        let hardcore = props(&[("mode", "spectator"), ("hardcore", "true")]);
        assert_eq!(saved_default_mode(&hardcore), GameMode::Survival);
        assert!(!saved_allow_commands(&hardcore));
        assert!(!saved_allow_commands(&props(&[("mode", "creative"), ("hardcore", "true")])));
    }

    /// A world that saved the flag keeps it, whatever its game mode.
    #[test]
    fn saved_flags_read_back() {
        let saved = props(&[(ALLOW_COMMANDS_KEY, "false"), (DEFAULT_MODE_KEY, "adventure"), ("mode", "creative")]);
        assert!(!saved_allow_commands(&saved));
        assert_eq!(saved_default_mode(&saved), GameMode::Adventure);
        let off = props(&[(ALLOW_COMMANDS_KEY, "false"), (DEFAULT_MODE_KEY, "creative"), ("mode", "creative")]);
        assert!(!saved_allow_commands(&off), "a Creative world saved with commands off");
        let on = props(&[(ALLOW_COMMANDS_KEY, "true")]);
        assert!(saved_allow_commands(&on));
        let on = props(&[(ALLOW_COMMANDS_KEY, "true"), (DEFAULT_MODE_KEY, "survival"), ("mode", "survival")]);
        assert!(saved_allow_commands(&on), "a Survival world saved with commands on");
    }

    #[test]
    fn create_world_defaults_follow_javas() {
        assert!(!creation_default(GameMode::Survival, false));
        assert!(creation_default(GameMode::Creative, false));
        assert!(!creation_default(GameMode::Survival, true));
    }

    fn args(list: &[&str]) -> Args {
        crate::parse_args_from(list.iter().map(|s| s.to_string())).unwrap()
    }

    /// Both flags go through the real level file and come back, and a level
    /// file without them (every world before R17d) takes Java's default:
    /// commands on only in Creative.
    #[test]
    fn flags_save_and_reload_through_the_level_file() {
        use crate::world::storage::{LevelInfo, Storage};
        let dir = std::env::temp_dir().join(format!("voxelcraft-r17d-flags-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let storage = Storage::new(&dir);
        let none = args(&[]);
        for (allow, default, player) in [
            (false, GameMode::Survival, "creative"),
            (true, GameMode::Creative, "survival"),
            (false, GameMode::Adventure, "spectator"),
        ] {
            let mut props = BTreeMap::from([("mode".to_string(), player.to_string())]);
            record(&mut props, allow, default);
            storage.save(&LevelInfo { seed: 1, player: None, props }, &[]).unwrap();
            let text = std::fs::read_to_string(dir.join("level.txt")).unwrap();
            assert!(text.lines().any(|l| l == format!("allow_commands={allow}")), "{text}");
            assert!(text.lines().any(|l| l == format!("default_game_mode={}", default.name())), "{text}");
            let saved = storage.load_level().unwrap().props;
            assert_eq!(starting_allow_commands(None, Some(&saved), &none, GameMode::Survival, false), allow);
            assert_eq!(starting_default_mode(None, Some(&saved), GameMode::Survival, false), default);
            // The player's own mode stays apart from the world's.
            assert_eq!(saved.get("mode").map(String::as_str), Some(player));
            // `--allow-commands` turns a saved world's flag on, never off.
            let flag = args(&["--allow-commands"]);
            assert!(starting_allow_commands(None, Some(&saved), &flag, GameMode::Survival, false));
        }
        // Worlds saved before R17d: Java's default for their game mode, the
        // player's (v1.12 Track 8), until the player turns commands on.
        for (mode, allow) in [(GameMode::Creative, true), (GameMode::Survival, false)] {
            let old = BTreeMap::from([("mode".to_string(), mode.name().to_string())]);
            storage.save(&LevelInfo { seed: 1, player: None, props: old }, &[]).unwrap();
            let saved = storage.load_level().unwrap().props;
            assert_eq!(starting_allow_commands(None, Some(&saved), &none, mode, false), allow, "{mode:?}");
            assert_eq!(starting_default_mode(None, Some(&saved), mode, false), mode);
            // The command line's `--allow-commands`, as World Options' Allow
            // Cheats would, turns them on; the next save keeps it.
            let flag = args(&["--allow-commands"]);
            assert!(starting_allow_commands(None, Some(&saved), &flag, mode, false));
            let mut props = saved.clone();
            record(&mut props, true, mode);
            storage.save(&LevelInfo { seed: 1, player: None, props }, &[]).unwrap();
            let saved = storage.load_level().unwrap().props;
            assert!(starting_allow_commands(None, Some(&saved), &none, mode, false), "{mode:?} turned on");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The v0.x saves in `tests/fixtures/saves` predate the flags. Each
    /// opens with its player's game mode as the world's, and
    /// with Java's default for it (v1.12 Track 8): commands only in
    /// Creative, so in `dimensions-v0.18` alone.
    #[test]
    fn release_fixtures_open_with_javas_default_and_their_players_mode() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves");
        let mut checked = 0;
        for entry in std::fs::read_dir(&root).unwrap() {
            let entry = entry.unwrap();
            if !entry.file_name().to_string_lossy().contains("v0.") {
                continue;
            }
            let world = entry.path().join("world");
            let level = crate::world::storage::Storage::new(&world).load_level().unwrap();
            assert!(!level.props.contains_key(ALLOW_COMMANDS_KEY), "{}", world.display());
            let player = level.props.get("mode").and_then(|m| GameMode::from_name(m)).unwrap_or_default();
            assert_ne!(level.props.get("hardcore").map(String::as_str), Some("true"), "{}", world.display());
            assert_eq!(saved_default_mode(&level.props), player, "{}", world.display());
            assert_eq!(saved_allow_commands(&level.props), player == GameMode::Creative, "{}", world.display());
            checked += 1;
        }
        assert_eq!(checked, 12);
    }

    /// Worlds the command line creates take Java's Create New World default,
    /// turned on for scripted agents and LAN players with commands; Hardcore
    /// stays off unless asked for outright.
    #[test]
    fn command_line_worlds_take_javas_default() {
        let none = args(&[]);
        assert!(!starting_allow_commands(None, None, &none, GameMode::Survival, false));
        assert!(starting_allow_commands(None, None, &none, GameMode::Creative, false));
        assert!(!starting_allow_commands(None, None, &none, GameMode::Creative, true));
        assert!(starting_allow_commands(None, None, &args(&["--agent-cheats"]), GameMode::Survival, false));
        assert!(starting_allow_commands(None, None, &args(&["--lan-cheats"]), GameMode::Survival, false));
        assert!(!starting_allow_commands(None, None, &args(&["--agent-cheats"]), GameMode::Survival, true));
        assert!(starting_allow_commands(None, None, &args(&["--allow-commands"]), GameMode::Survival, true));
        assert_eq!(starting_default_mode(None, None, GameMode::Creative, false), GameMode::Creative);
        assert_eq!(starting_default_mode(None, None, GameMode::Spectator, true), GameMode::Survival);
        // A world made on Create New World keeps its screen's choices.
        let new = title::NewWorld {
            name: "w".into(),
            seed: None,
            mode: GameMode::Creative,
            difficulty: Difficulty::Normal,
            hardcore: false,
            allow_commands: false,
            rules: Box::default(),
            data_packs: None,
            options: Default::default(),
            bonus_chest: false,
        };
        assert!(!starting_allow_commands(Some(&new), None, &args(&["--agent-cheats"]), GameMode::Creative, false));
        assert_eq!(starting_default_mode(Some(&new), None, GameMode::Survival, false), GameMode::Creative);
    }

    #[test]
    fn permission_levels_follow_the_integrated_server() {
        assert_eq!(PermissionLevel::owner(true), PermissionLevel::Owners);
        assert_eq!(PermissionLevel::owner(false), PermissionLevel::All);
        assert_eq!(PermissionLevel::guest(true, true), PermissionLevel::Gamemasters);
        assert_eq!(PermissionLevel::guest(true, false), PermissionLevel::All);
        // Command Access does nothing while the world disallows commands.
        assert_eq!(PermissionLevel::guest(false, true), PermissionLevel::All);
    }
}
