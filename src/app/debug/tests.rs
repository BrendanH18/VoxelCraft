//! The debug keys as the keyboard sends them, in a world that is open. The
//! messages and rules are those of Java 26.4.1's `KeyboardHandler`.

use std::path::PathBuf;

use winit::event::ElementState::{Pressed, Released};
use winit::keyboard::KeyCode as K;

use super::entries::Status;
use super::facts::Kind;
use super::*;
use crate::app::server::tests::open_test_server;
use crate::world::block::Block;

pub(super) struct World {
    pub game: Game,
    dir: PathBuf,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl World {
    /// The player at the keyboard of a world of their own.
    pub fn new(name: &str) -> Self {
        let (mut game, dir) = open_test_server(&format!("debug-{name}"));
        game.server = None;
        game.lan.profile = "Host".into();
        game.console.echo = false;
        game.console.clear_lines();
        Self { game, dir }
    }

    /// Puts the player high over land that is loaded.
    #[track_caller]
    pub fn load(&mut self) {
        let g = &mut self.game;
        g.session.player.pos = glam::DVec3::new(8.5, 200.0, 8.5);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !g.world.column_loaded(8, 8) {
            assert!(std::time::Instant::now() < until, "the land loads");
            g.world.set_player_centers(&[g.session.player.pos]);
            g.world.update_background();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// A key down and up again, as winit reports it.
    fn press(&mut self, key: K) -> bool {
        let taken = self.game.debug_key_event(key, Pressed, false);
        self.game.debug_key_event(key, Released, false);
        taken
    }

    /// F3 held while `key` is pressed.
    fn f3(&mut self, key: K) -> bool {
        self.game.debug_key_event(K::F3, Pressed, false);
        let taken = self.press(key);
        self.game.debug_key_event(K::F3, Released, false);
        taken
    }

    fn said(&self) -> String {
        self.game.console.lines.back().map(|l| l.as_str().to_owned()).unwrap_or_default()
    }

    fn rule(&mut self, name: &str, value: &str) {
        self.game.gamerules.set(name, value).unwrap();
    }
}

#[test]
fn a_lone_f3_shows_the_text_and_a_debug_key_does_not() {
    let mut w = World::new("lone");
    w.press(K::F3);
    assert!(w.game.show_debug);
    w.press(K::F3);
    assert!(!w.game.show_debug);
    for (key, line) in [
        (K::KeyB, "[Debug]: Hitboxes: shown"),
        (K::KeyB, "[Debug]: Hitboxes: hidden"),
        (K::KeyG, "[Debug]: Chunk borders: shown"),
        (K::KeyG, "[Debug]: Chunk borders: hidden"),
        (K::KeyH, "[Debug]: Advanced tooltips: shown"),
        (K::KeyA, "[Debug]: Reloading all chunks"),
        (K::KeyT, "[Debug]: Reloaded resource packs"),
        (K::KeyP, "[Debug]: Pause on lost focus: disabled"),
        (K::KeyP, "[Debug]: Pause on lost focus: enabled"),
    ] {
        assert!(w.f3(key), "{key:?} is the debug key's");
        assert_eq!(w.said(), line);
        assert!(!w.game.show_debug, "{key:?} was used with F3");
    }
    assert!(w.game.settings.advanced_tooltips);
    // A key that is no debug key plays on, and F3 then shows the text.
    assert!(!w.f3(K::KeyW));
    assert!(w.game.show_debug);
    // Without F3 the letters are the game's.
    assert!(!w.press(K::KeyB));
}

/// `DebugScreenEntryList.toggleStatus`: the Default profile says nothing of
/// hitboxes and borders, so the first press turns them on for good, with
/// the text showing or not. Only one that was turned off comes back as part
/// of the text while that shows.
#[test]
fn hitboxes_and_borders_are_entries_of_the_text() {
    let mut w = World::new("entries");
    w.f3(K::KeyB);
    assert_eq!(w.game.debug.entries.get(Entry::HITBOXES), Status::AlwaysOn);
    assert!(w.game.debug_shows(Entry::HITBOXES));
    w.press(K::F3);
    w.f3(K::KeyG);
    assert_eq!(w.game.debug.entries.get(Entry::CHUNK_BORDERS), Status::AlwaysOn);
    w.f3(K::KeyG);
    assert_eq!(w.game.debug.entries.get(Entry::CHUNK_BORDERS), Status::Never);
    w.f3(K::KeyG);
    assert_eq!(w.game.debug.entries.get(Entry::CHUNK_BORDERS), Status::InOverlay);
    w.press(K::F3);
    assert!(w.game.debug_shows(Entry::HITBOXES) && !w.game.debug_shows(Entry::CHUNK_BORDERS));
}

#[test]
fn reduced_debug_info_takes_what_java_takes() {
    let mut w = World::new("reduced");
    w.rule("reduced_debug_info", "true");
    for key in [K::KeyB, K::KeyG, K::KeyC] {
        assert!(!w.f3(key), "{key:?}");
        assert_eq!(w.said(), "", "{key:?}");
        // Nothing was done, so F3 shows and hides the text.
    }
    // F3+I does nothing either, but counts as used.
    let shown = w.game.show_debug;
    assert!(w.f3(K::KeyI));
    assert_eq!((w.said().as_str(), w.game.show_debug), ("", shown));
    w.rule("reduced_debug_info", "false");
    w.game.settings.reduced_debug_info = true;
    assert!(!w.f3(K::KeyB), "the player's own option counts too");
    let facts = {
        w.game.show_debug = true;
        w.game.debug_facts()
    };
    assert!(facts.groups.iter().all(|(kind, _)| *kind != Kind::LookingAtBlock));
    let position = facts.groups.iter().find(|(kind, _)| *kind == Kind::Position);
    let names: Vec<&str> = position.iter().flat_map(|(_, g)| g.facts.iter().map(|(n, _)| n.as_str())).collect();
    assert_eq!(names, ["Section-Relative"], "no place in the world");
}

/// The default profile of `DebugScreenEntries`, as an open screen shows it.
#[test]
fn the_text_starts_with_javas_default_entries() {
    let mut w = World::new("facts");
    w.press(K::F3);
    let facts = w.game.debug_facts();
    assert_eq!(facts.priority.len(), 2);
    // In id order: the frame rate at the left, the version at the right.
    assert!(facts.priority[0].contains(" fps T: "), "{}", facts.priority[0]);
    assert_eq!(facts.priority[1], format!("VoxelCraft {}", env!("CARGO_PKG_VERSION")));
    let kinds: Vec<Kind> = facts.groups.iter().map(|(k, _)| *k).collect();
    assert!(kinds.contains(&Kind::Position) && kinds.contains(&Kind::Performance), "{kinds:?}");
    assert_eq!(*kinds.last().unwrap(), Kind::Help);
    let position = &facts.groups.iter().find(|(k, _)| *k == Kind::Position).unwrap().1.facts;
    let names: Vec<&str> = position.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["XYZ", "Block", "Chunk", "Facing", "Dimension", "Section-Relative"]);
    // The rest are off until the Debug Options screen turns them on.
    assert!(!kinds.contains(&Kind::LookingAtBlock));
    for e in Entry::all() {
        w.game.debug.entries.set(e, Status::InOverlay);
    }
    let all = w.game.debug_facts();
    let misc = &all.groups.iter().find(|(k, _)| *k == Kind::Misc).unwrap().1.facts;
    for name in ["Light", "Local Difficulty", "Day", "Server"] {
        assert!(misc.iter().any(|(n, _)| n == name), "{name}");
    }
}

/// What the crosshair is on: the block's state and tags by Java's names,
/// and the command F3+I puts on the clipboard.
#[test]
fn the_text_and_f3_i_name_the_block_looked_at() {
    let mut w = World::new("looking");
    w.load();
    let g = &mut w.game;
    let feet = g.session.player.pos.floor().as_ivec3();
    let at = feet - glam::IVec3::Y;
    g.world.set_block(at, Block::DARK_OAK_LOG);
    g.session.player.pitch = -1.5;
    for id in ["looking_at_block_state", "looking_at_block_tags"] {
        let e = Entry::all().find(|e| e.name() == id).unwrap();
        g.debug.entries.set(e, Status::AlwaysOn);
    }
    let facts = g.debug_facts();
    let (_, block) = facts.groups.iter().find(|(k, _)| *k == Kind::LookingAtBlock).expect("the log is in sight");
    let value = |name: &str| {
        let runs = &block.facts.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no {name}")).1;
        runs.iter().map(|(text, _)| text.as_str()).collect::<String>()
    };
    assert_eq!(value("Type"), "minecraft:dark_oak_log");
    assert_eq!(value("axis"), "y");
    assert_eq!(value("Coordinates"), format!("{}, {}, {}", at.x, at.y, at.z));
    assert!(block.lines.iter().any(|l| l == "#minecraft:logs"), "{:?}", block.lines);
    let (command, what) = g.recreate_for_test().unwrap();
    assert_eq!(command, format!("/setblock {} {} {} minecraft:dark_oak_log[axis=y]", at.x, at.y, at.z));
    assert_eq!(what, "server-side block");
}

#[test]
fn f3_n_goes_to_spectator_and_back() {
    let mut w = World::new("spectator");
    w.game.set_mode(GameMode::Adventure);
    w.game.debug_frame();
    w.f3(K::KeyN);
    assert_eq!(w.game.session.mode, GameMode::Spectator);
    w.f3(K::KeyN);
    assert_eq!(w.game.session.mode, GameMode::Adventure);
    // `GameModeCommand.PERMISSION_CHECK`.
    w.game.allow_commands = false;
    w.f3(K::KeyN);
    assert_eq!(w.game.session.mode, GameMode::Adventure);
    assert_eq!(w.said(), "[Debug]: Unable to switch game mode; no permission");
    assert!(w.f3(K::F4));
    assert_eq!(w.said(), "[Debug]: Unable to open game mode switcher; no permission");
    assert!(!w.game.debug.switching());
}

/// `GameModeSwitcherScreen`: F3 held, F4 for the next mode, F3 let go.
#[test]
fn the_switcher_changes_to_the_mode_it_stops_at() {
    let mut w = World::new("switcher");
    w.game.set_mode(GameMode::Creative);
    w.game.debug_frame();
    let g = &mut w.game;
    g.debug_key_event(K::F3, Pressed, false);
    assert!(g.debug_key_event(K::F4, Pressed, false));
    assert!(g.debug.switching() && !g.mouse_grabbed);
    // Survival first; F4 again goes on to Adventure.
    assert!(g.debug_key_event(K::F4, Pressed, false));
    assert_eq!(g.session.mode, GameMode::Creative, "nothing changes while F3 is down");
    g.debug_key_event(K::F3, Released, false);
    assert!(!g.debug.switching());
    assert_eq!(g.session.mode, GameMode::Adventure);
    assert!(!g.show_debug);
    // Next time the mode before comes first, and Escape changes nothing.
    g.debug_key_event(K::F3, Pressed, false);
    g.debug_key_event(K::F4, Pressed, false);
    g.debug_key_event(K::Escape, Pressed, false);
    g.debug_key_event(K::F3, Released, false);
    assert_eq!(g.session.mode, GameMode::Adventure);
    w.game.debug_key_event(K::F3, Pressed, false);
    w.game.debug_key_event(K::F4, Pressed, false);
    w.game.debug_key_event(K::F3, Released, false);
    assert_eq!(w.game.session.mode, GameMode::Creative);
}

/// `Minecraft.setScreen` lets every key and button go
/// (`KeyMapping.releaseAll`): a button held when the switcher opens and let
/// go over it isn't still down after it. The wheel is the switcher's too.
#[test]
fn the_switcher_lets_the_mouse_go() {
    let mut w = World::new("switcher-mouse");
    w.load();
    let g = &mut w.game;
    g.mouse_grabbed = true;
    let left = Input::Mouse(winit::event::MouseButton::Left);
    g.on_press(left);
    assert!(g.body.left_held);
    g.debug_key_event(K::F3, Pressed, false);
    assert!(g.debug_key_event(K::F4, Pressed, false) && g.debug.switching());
    assert!(g.debug_button_event(left, false), "the click is the switcher's");
    g.debug_key_event(K::Escape, Pressed, false);
    g.debug_key_event(K::F3, Released, false);
    assert!(!g.body.left_held);
}

/// `MouseHandler.onScroll` gives the wheel to the open screen, which has no
/// use for it: neither the hotbar nor a spectator's speed changes.
#[test]
fn the_wheel_does_nothing_over_the_switcher() {
    let mut w = World::new("switcher-wheel");
    let slot = w.game.body.actions.selected;
    for mode in [GameMode::Creative, GameMode::Spectator] {
        w.game.set_mode(mode);
        w.game.debug_key_event(K::F3, Pressed, false);
        w.game.debug_key_event(K::F4, Pressed, false);
        w.game.wheel(0.0, -1.0);
        assert_eq!((w.game.body.actions.selected, w.game.session.player.fly_speed), (slot, 0.05), "{mode:?}");
        w.game.debug_key_event(K::Escape, Pressed, false);
        w.game.debug_key_event(K::F3, Released, false);
    }
}

/// `GameModeSwitcherScreen.keyPressed` takes only its own key and Escape:
/// the other debug keys still work.
#[test]
fn the_other_debug_keys_work_over_the_switcher() {
    let mut w = World::new("switcher-keys");
    w.game.debug_key_event(K::F3, Pressed, false);
    w.game.debug_key_event(K::F4, Pressed, false);
    assert!(w.game.debug_key_event(K::KeyB, Pressed, false));
    assert_eq!(w.said(), "[Debug]: Hitboxes: shown");
    assert!(w.game.debug_key_event(K::KeyW, Pressed, false), "nothing goes to the game");
    assert!(w.game.debug.switching());
    // Debug Options takes its place.
    w.game.debug_key_event(K::F6, Pressed, false);
    assert!(w.game.menu.top_is_debug_options() && !w.game.debug.switching());
    let mode = w.game.session.mode;
    w.game.debug_key_event(K::F3, Released, false);
    assert_eq!(w.game.session.mode, mode);
}

/// The debug modifier can be a mouse button (`KeyMapping.set` in
/// `MouseHandler.onButton`, `GameModeSwitcherScreen.mouseReleased`).
#[test]
fn a_mouse_button_can_be_the_debug_modifier() {
    let mut w = World::new("mouse-modifier");
    let side = Input::Mouse(winit::event::MouseButton::Back);
    w.game.settings.keys.set(Action::DebugModifier, side);
    w.game.set_mode(GameMode::Creative);
    w.game.debug_frame();
    w.game.debug_button_event(side, true);
    assert!(w.press(K::KeyB));
    assert_eq!(w.said(), "[Debug]: Hitboxes: shown");
    assert!(w.press(K::F4) && w.game.debug.switching());
    assert!(w.game.debug_button_event(side, false));
    assert!(!w.game.debug.switching());
    assert_eq!(w.game.session.mode, GameMode::Survival);
    assert!(!w.press(K::KeyB), "the button is up");
}

/// `previousPlayerGameType` in the player's data: the mode F3+N goes back
/// to outlives the game.
#[test]
fn f3_n_goes_back_after_the_world_was_closed() {
    let mut w = World::new("previous");
    let saved = |w: &World| std::fs::read_to_string(w.dir.join("world/level.txt")).unwrap();
    w.game.debug_frame();
    w.game.save();
    assert!(!saved(&w).contains("previous_mode"), "a mode that never changed saves nothing new");
    w.game.set_mode(GameMode::Creative);
    w.game.debug_frame();
    w.game.set_mode(GameMode::Adventure);
    w.game.debug_frame();
    w.f3(K::KeyN);
    w.game.save();
    assert!(saved(&w).lines().any(|l| l == "mode=spectator"));
    // The world is only let go once its game is gone.
    let other = open_test_server("debug-previous-other");
    drop(std::mem::replace(&mut w.game, other.0));
    let again = crate::app::server::tests::start_test_server(&w.dir);
    drop(std::mem::replace(&mut w.game, again));
    let _ = std::fs::remove_dir_all(other.1);
    w.game.server = None;
    assert_eq!(w.game.session.mode, GameMode::Spectator);
    w.game.debug_frame();
    w.f3(K::KeyN);
    assert_eq!(w.game.session.mode, GameMode::Adventure);
}

#[test]
fn f3_works_over_screens_but_not_while_key_binds_waits() {
    let mut w = World::new("screens");
    w.game.open_menu();
    assert!(w.f3(K::KeyB));
    assert_eq!(w.said(), "[Debug]: Hitboxes: shown");
    // F3+F6 puts Debug Options in the menu's place, and closes it to the
    // world (`DebugOptionsScreen` keeps no screen to go back to).
    assert!(w.f3(K::F6));
    assert!(w.game.menu.top_is_debug_options());
    assert!(w.f3(K::F6));
    assert!(!w.game.menu.is_open());

    // A binding that waits takes any key or button, F2, F11 and F3 too.
    use crate::app::options::{KeyBinds, KeyBindsId};
    let left = winit::event::MouseButton::Left;
    w.game.open_menu_screen(KeyBinds::default());
    w.game.with_menu(|stack, game, size| {
        let widgets = KeyBinds::default().widgets(game, size);
        let [x, y, wide, high] = widgets.iter().find(|w| matches!(w.id, KeyBindsId::Change(_))).unwrap().rect;
        stack.mouse_moved(game, (x + wide / 2.0, y + high / 2.0), size);
        stack.mouse_button(game, left, true, size);
        stack.mouse_button(game, left, false, size);
    });
    assert!(w.game.menu.captures_key());
    w.game.settings.keys.set(Action::Screenshot, Input::Key(K::F2));
    for key in [K::F2, K::F11, K::F3, K::KeyB] {
        assert!(!w.press(key), "{key:?} is for the binding");
    }
    assert!(!w.game.show_debug);
    assert!(!w.game.debug_button_event(Input::Mouse(left), true));
}

/// F3+Esc pauses with nothing drawn over the world.
#[test]
fn f3_escape_pauses_without_the_menu() {
    let mut w = World::new("pause");
    // Nobody else can join a solo world.
    w.game.lan.host = None;
    assert!(w.f3(K::Escape));
    assert!(w.game.menu.is_open() && w.game.menu.pauses() && !w.game.menu.blurs());
}

#[test]
fn f3_d_clears_the_chat() {
    let mut w = World::new("clear");
    w.f3(K::KeyB);
    assert_ne!(w.said(), "");
    assert!(w.f3(K::KeyD));
    assert_eq!(w.said(), "");
}

/// F3+C's command (`KeyboardHandler.handleDebugKeys`).
#[test]
fn f3_c_writes_a_teleport_command() {
    let mut w = World::new("location");
    let player = &mut w.game.session.player;
    player.pos = glam::DVec3::new(-12.5, 70.0, 3.256);
    (player.yaw, player.pitch) = voxelcraft::agent::command::from_java_rotation(90.0, 12.5);
    assert_eq!(w.game.location_command(), "/execute in minecraft:overworld run tp @s -12.50 70.00 3.26 90.00 12.50");
    // On two layers of snow, looking level.
    let player = &mut w.game.session.player;
    player.pos.y = 70.125;
    (player.yaw, player.pitch) = (0.0, 0.0);
    assert_eq!(w.game.location_command(), "/execute in minecraft:overworld run tp @s -12.50 70.13 3.26 -90.00 0.00");
}

/// `LiquidBlock`'s state cache: `getFlowing(8 - level, false)`, for the
/// Nether's odd levels of lava too.
#[test]
fn flowing_fluids_tell_their_amount() {
    let level = |b: Block| facts::fluid_state(b).1.iter().find(|p| p.0 == "level").map(|p| p.1.clone());
    for l in 1..=7u8 {
        let amount = Some((8 - l).to_string());
        assert_eq!(level(voxelcraft::world::lava::flowing(l)), amount, "lava of level {l}");
        assert_eq!(level(Block(u16::from(l) + 23)), amount, "water of level {l}");
    }
    assert_eq!((level(Block::LAVA), level(Block::FALLING_LAVA)), (None, Some("8".into())));
}

/// The process's and the GPU's memory are the operating system's and the
/// driver's to say, so nothing asks them for a text that doesn't show it.
#[test]
fn the_memory_is_read_only_while_the_text_shows_it() {
    let mut w = World::new("memory");
    let read = |w: &mut World| {
        w.game.debug.kept = std::cell::RefCell::default();
        w.game.build_ui(std::time::Instant::now());
        w.game.debug.kept.borrow().read_memory()
    };
    assert!(!read(&mut w), "F3 was never pressed");
    w.press(K::F3);
    assert!(read(&mut w), "the Default profile shows it");
    let facts = w.game.debug_facts();
    let (_, memory) = facts.groups.iter().find(|(kind, _)| *kind == Kind::Memory).unwrap();
    assert_eq!(memory.facts[0].0, if cfg!(target_os = "linux") { "Used" } else { "Chunk Meshes" });
    // Off in Debug Options, with the rest of the text showing.
    let entry = Entry::all().find(|e| e.name() == "memory").unwrap();
    w.game.debug.entries.set(entry, Status::Never);
    assert!(!read(&mut w));
    // Always on, with the text away.
    w.press(K::F3);
    w.game.debug.entries.set(entry, Status::AlwaysOn);
    assert!(read(&mut w));
}
