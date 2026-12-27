//! The title's world screens driven the way players drive them: keyboard,
//! mouse and the controller adapter (`Nav`), through the toolkit's stack,
//! against real save folders in a temporary directory.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use winit::event::MouseButton;
use winit::keyboard::KeyCode;

mod create;
mod mods;
mod mods_differ;

use super::create::{self as create_world, CreateWorld};
use super::edit::EditWorld;
use super::home::Home;
use super::prompts::BackupConfirm;
use super::select::SelectWorld;
use super::*;
use crate::app::gui::tests::Memory;
use crate::app::gui::{Key, Nav, Screen, Size, Stack, inside};
use crate::world::storage::{Storage, VERSION_KEY};

#[test]
fn title_splashes_follow_the_players_day_except_in_captures() {
    use voxelcraft::{resource_pack::splash, special_dates};

    let scripted = pick_splash(true);
    for date in [(12, 24), (1, 1), (10, 31)] {
        special_dates::set_today(Some(date));
        let (normal, capture) = (pick_splash(false), pick_splash(true));
        special_dates::set_today(None);
        assert_eq!(normal, splash::pick(date.0, date.1, None, |_| unreachable!()));
        assert_eq!(capture, scripted);
    }
}

#[test]
fn visible_world_icon_survives_an_atlas_wrap_in_the_same_frame() {
    let host = Host::new("icon-atlas-wrap");
    let mut icons = Icons::default();
    let dirs: Vec<_> = (0..=ICON_SLOTS).map(|i| format!("world-{i}")).collect();
    for (i, dir) in dirs.iter().enumerate() {
        let folder = host.saves.join(dir);
        std::fs::create_dir(&folder).unwrap();
        let pixels = [i as u8, 0, 0, 255].repeat(64 * 64);
        voxelcraft::title::icon::write(&folder.join(voxelcraft::title::icon::FILE), &pixels).unwrap();
    }
    for batch in dirs[..ICON_SLOTS].chunks(ICON_LOADS_PER_FRAME as usize) {
        icons.begin_frame();
        for dir in batch {
            assert!(icons.get(&host.saves, dir).is_some());
        }
        icons.uploads.clear();
    }
    icons.begin_frame();
    let first = icons.get(&host.saves, &dirs[0]).unwrap();
    let new = icons.get(&host.saves, &dirs[ICON_SLOTS]).unwrap();
    assert_ne!(first, new, "the late upload would replace the first row's pixels");
    assert_eq!(icons.get(&host.saves, &dirs[0]), Some(first));
    assert_eq!(icons.budget, ICON_LOADS_PER_FRAME - 1);
    let [(rect, pixels)] = icons.uploads.as_slice() else { panic!("expected one new upload") };
    assert_eq!([rect.x as f32, rect.y as f32], new[..2]);
    assert_eq!(pixels[0], ICON_SLOTS as u8);
}

/// A title host without a window: real saves on disk, everything else recorded.
pub(in crate::app) struct Host {
    pub root: PathBuf,
    saves: PathBuf,
    pub settings: Settings,
    pub opened: Vec<PathBuf>,
    copied: Option<String>,
    offer: Option<String>,
    multiplayer: Cell<u32>,
    /// v1.0 R17: what writing `options.txt` fails with, if it does.
    options_error: Option<String>,
    /// v1.0 R17b: the toasts shown, title and message.
    toasts: Vec<(String, String)>,
    /// v1.11 Track 3: the Local Profile and Direct Connection address.
    profile: String,
    address: String,
    /// v1.13 Track 11.
    mod_list: ModList,
    /// v1.13 Track 9: this launch's mods, and the links opened.
    pub mods: std::sync::Arc<voxelcraft::mods::Installed>,
    pub links: Vec<String>,
    /// v1.14 Track 17: the modifier keys held.
    modifiers: ModifiersState,
}

impl Host {
    pub fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("voxelcraft-title-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let saves = root.join("saves");
        std::fs::create_dir_all(&saves).unwrap();
        Self {
            root,
            saves,
            settings: Settings::default(),
            opened: Vec::new(),
            copied: None,
            offer: None,
            multiplayer: Cell::new(0),
            options_error: None,
            toasts: Vec::new(),
            profile: "Tester".into(),
            address: String::new(),
            mod_list: ModList::default(),
            mods: Default::default(),
            links: Vec::new(),
            modifiers: ModifiersState::empty(),
        }
    }

    /// A world folder with `level.txt` lines, last played `age` seconds ago.
    fn world(&self, dir: &str, lines: &str, age: u64) -> PathBuf {
        let path = self.saves.join(dir);
        std::fs::create_dir_all(&path).unwrap();
        let file = path.join("level.txt");
        std::fs::write(&file, format!("seed=42\n{lines}")).unwrap();
        let when = SystemTime::now() - Duration::from_secs(age);
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(when).unwrap();
        path
    }

    fn level(&self, dir: &str) -> crate::world::storage::LevelInfo {
        Storage::new(self.saves.join(dir)).load_level().unwrap()
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl gui::Host for Host {
    type Out = Action;
    fn click(&mut self) {}
}

impl OptionsHost for Host {
    fn settings(&self) -> &Settings {
        &self.settings
    }
    fn settings_mut(&mut self) -> &mut Settings {
        &mut self.settings
    }
    fn apply_settings(&mut self) {}
    fn save_settings(&self) -> Result<(), String> {
        self.options_error.clone().map_or(Ok(()), Err)
    }
    fn apply_fullscreen(&mut self) {}
    fn open_folder(&mut self, path: &Path) {
        self.opened.push(path.to_path_buf());
    }
    fn open_link(&mut self, url: &str) {
        self.links.push(url.to_owned());
    }
    fn installed_mods(&self) -> std::sync::Arc<voxelcraft::mods::Installed> {
        self.mods.clone()
    }
}

impl TitleHost for Host {
    fn saves_dir(&self) -> &Path {
        &self.saves
    }
    fn open_path(&mut self, path: &Path) {
        self.opened.push(path.to_path_buf());
    }
    fn copy_text(&mut self, text: &str) {
        self.copied = Some(text.to_string());
    }
    fn modifiers(&self) -> ModifiersState {
        self.modifiers
    }
    fn update_offer(&self) -> Option<String> {
        self.offer.clone()
    }
    fn update_notice(&self) -> Option<String> {
        None
    }
    fn multiplayer(&mut self) -> Step<Self> {
        self.multiplayer.set(self.multiplayer.get() + 1);
        Step::Stay
    }
    fn updates(&mut self) -> Step<Self> {
        Step::Stay
    }
    fn toast(&mut self, title: &str, message: &str) {
        self.toasts.push((title.into(), message.into()));
    }
    fn profile(&self) -> &str {
        &self.profile
    }
    fn set_profile(&mut self, name: &str) {
        self.profile = name.into();
    }
    fn mods(&self) -> ModList {
        self.mod_list.clone()
    }
    fn address(&self) -> &str {
        &self.address
    }
    fn set_address(&mut self, address: &str) {
        self.address = address.into();
    }
}

pub(in crate::app) const SIZE: Size = (640.0, 360.0);
/// From the smallest UI `Ui::fitted_scale` allows to a large window.
const SIZES: [Size; 5] = [(320.0, 180.0), (320.0, 240.0), (480.0, 270.0), (640.0, 360.0), (960.0, 540.0)];

pub(in crate::app) fn over_title(screen: impl Screen<Host>) -> Stack<Host> {
    let mut stack = Stack::with_clipboard(Box::new(Memory::default()));
    stack.open(Home);
    stack.open(screen);
    stack
}

pub(in crate::app) fn key(stack: &mut Stack<Host>, host: &mut Host, code: KeyCode) -> Option<Action> {
    stack.key(host, &Key::new(code), SIZE)
}

fn typed(stack: &mut Stack<Host>, host: &mut Host, text: &str) {
    stack.key(host, &Key::typed(text), SIZE);
}

fn erase(stack: &mut Stack<Host>, host: &mut Host) {
    for _ in 0..40 {
        key(stack, host, KeyCode::Backspace);
    }
}

/// The world a play action opens, and what it creates.
fn played(out: Option<Action>) -> Option<(String, Option<NewWorld>)> {
    match out {
        Some(Action::Play(dir, new)) => Some((dir, new)),
        _ => None,
    }
}

/// The top screen's widget rects that are buttons, with their labels.
pub(in crate::app) fn buttons(stack: &Stack<Host>, host: &Host) -> Vec<(usize, bool)> {
    let (shape, _) = stack.peek(host, SIZE);
    shape.slots.iter().enumerate().filter(|(_, s)| !s.scrolls && !s.field).map(|(i, s)| (i, s.focusable)).collect()
}

pub(in crate::app) fn click(stack: &mut Stack<Host>, host: &mut Host, index: usize) -> Option<Action> {
    let (shape, _) = stack.peek(host, SIZE);
    let [x, y, w, h] = shape.slots[index].rect;
    stack.mouse_moved(host, (x + w / 2.0, y + h / 2.0), SIZE);
    let out = stack.mouse_button(host, MouseButton::Left, true, SIZE);
    stack.mouse_button(host, MouseButton::Left, false, SIZE);
    out
}

/// Ticks until `done` (backups run on a thread).
fn tick_until(stack: &mut Stack<Host>, host: &mut Host, done: impl Fn(&Stack<Host>, &Host) -> bool) -> Option<Action> {
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(out) = stack.tick(host, SIZE) {
            return Some(out);
        }
        if done(stack, host) {
            return None;
        }
        assert!(Instant::now() < until, "timed out");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Rows of the world list currently in the widget list.
pub(in crate::app) fn rows(stack: &Stack<Host>, host: &Host) -> usize {
    stack.peek(host, SIZE).0.slots.iter().filter(|s| s.scrolls).count()
}

/// Three worlds: newest first `base`, then `future` (saved by a newer
/// version), then `one_life` (hardcore, from before v0.11 recorded versions).
fn three_worlds(host: &Host) {
    host.world("base", "name=Survival Base\nmode=survival\ndifficulty=easy\nversion=0.10.0\n", 10);
    host.world("future", "name=From The Future\nmode=creative\nversion=99.0.0\n", 20);
    host.world("one_life", "name=One Life\nhardcore=true\ndimension=nether\n", 30);
}

#[test]
fn title_menu_opens_worlds_options_and_quits() {
    let mut host = Host::new("home");
    let mut stack = Stack::with_clipboard(Box::new(Memory::default()));
    stack.open(Home);
    // Escape does nothing on the title screen.
    assert!(key(&mut stack, &mut host, KeyCode::Escape).is_none());
    assert_eq!(stack.depth(), 1);
    // Singleplayer with no worlds goes straight to Create New World, as in Java.
    stack.nav(&mut host, Nav::Down, SIZE);
    assert!(stack.nav(&mut host, Nav::Activate, SIZE).is_none());
    assert_eq!(stack.depth(), 2);
    let (dir, new) = played(key(&mut stack, &mut host, KeyCode::Enter)).expect("Enter in the name field creates");
    let new = new.unwrap();
    assert_eq!(
        (dir.as_str(), new.name.as_str(), new.mode, new.hardcore),
        ("New_World", "New World", GameMode::Survival, false)
    );
    // Back out, and with a world Singleplayer opens Select World.
    key(&mut stack, &mut host, KeyCode::Escape);
    assert_eq!(stack.depth(), 1);
    host.world("w", "name=W\n", 1);
    stack.nav(&mut host, Nav::Activate, SIZE);
    assert_eq!(stack.depth(), 2);
    assert_eq!(rows(&stack, &host), 1);
    stack.nav(&mut host, Nav::Back, SIZE);
    // Multiplayer, Mods, Options... and Quit Game by keyboard.
    key(&mut stack, &mut host, KeyCode::ArrowDown);
    key(&mut stack, &mut host, KeyCode::Enter);
    assert_eq!(host.multiplayer.get(), 1);
    key(&mut stack, &mut host, KeyCode::ArrowDown);
    key(&mut stack, &mut host, KeyCode::Enter);
    assert_eq!(stack.depth(), 2, "Mods opens from the title screen");
    key(&mut stack, &mut host, KeyCode::Escape);
    key(&mut stack, &mut host, KeyCode::ArrowDown);
    key(&mut stack, &mut host, KeyCode::Enter);
    assert_eq!(stack.depth(), 2, "Options opens from the title screen");
    key(&mut stack, &mut host, KeyCode::Escape);
    key(&mut stack, &mut host, KeyCode::ArrowRight);
    assert!(matches!(key(&mut stack, &mut host, KeyCode::Enter), Some(Action::Quit)));
    // The update offer shows only while there is one.
    assert_eq!(Screen::<Host>::widgets(&Home, &host, SIZE).len(), 5);
    host.offer = Some("Update to 0.12".into());
    assert_eq!(Screen::<Host>::widgets(&Home, &host, SIZE).len(), 6);
}

#[test]
fn search_filters_by_name_and_folder_and_the_last_world_is_ready_to_play() {
    let mut host = Host::new("search");
    three_worlds(&host);
    let mut stack = over_title(SelectWorld::new(&host));
    assert_eq!(rows(&stack, &host), 3);
    // The world played last is selected from the start: every button works.
    let enabled = |stack: &Stack<Host>, host: &Host| -> Vec<bool> {
        buttons(stack, host).into_iter().map(|(_, on)| on).collect()
    };
    assert_eq!(enabled(&stack, &host), [true; 6]);
    // The search field has focus; it matches names and folders, any case.
    typed(&mut stack, &mut host, "FUTURE");
    assert_eq!(rows(&stack, &host), 1);
    erase(&mut stack, &mut host);
    typed(&mut stack, &mut host, "one_");
    assert_eq!(rows(&stack, &host), 1, "the folder name matches too");
    erase(&mut stack, &mut host);
    typed(&mut stack, &mut host, "zzz");
    assert_eq!(rows(&stack, &host), 0);
    // Play, Edit, Delete and Re-Create need a world.
    assert_eq!(enabled(&stack, &host), [false, true, false, false, false, true]);
    assert!(key(&mut stack, &mut host, KeyCode::Enter).is_none());
    erase(&mut stack, &mut host);
    assert_eq!(rows(&stack, &host), 3);
    // Enter in the search field plays the world the list shows as selected:
    // the last played, or the first of the search's.
    assert_eq!(played(key(&mut stack, &mut host, KeyCode::Enter)).unwrap().0, "base");
    typed(&mut stack, &mut host, "one");
    assert_eq!(played(key(&mut stack, &mut host, KeyCode::Enter)).unwrap().0, "one_life");
}

#[test]
fn keyboard_and_controller_select_rows_and_play() {
    let mut host = Host::new("keys");
    three_worlds(&host);
    let mut stack = over_title(SelectWorld::new(&host));
    // Down from the search field reaches the first row and selects it.
    key(&mut stack, &mut host, KeyCode::ArrowDown);
    let enabled: Vec<bool> = buttons(&stack, &host).into_iter().map(|(_, on)| on).collect();
    assert_eq!(enabled, [true, true, true, true, true, true]);
    let (dir, new) = played(key(&mut stack, &mut host, KeyCode::Enter)).expect("Enter plays the row");
    assert_eq!((dir.as_str(), new.is_none()), ("base", true));
    // The controller: down twice to the third world, A plays it.
    let mut stack = stack_at(&host);
    stack.nav(&mut host, Nav::Down, SIZE);
    stack.nav(&mut host, Nav::Down, SIZE);
    stack.nav(&mut host, Nav::Down, SIZE);
    let (dir, _) = played(stack.nav(&mut host, Nav::Activate, SIZE)).unwrap();
    assert_eq!(dir, "one_life");
    // Or the Play Selected World button, reached from the list.
    let mut stack = stack_at(&host);
    stack.nav(&mut host, Nav::Down, SIZE);
    let play = buttons(&stack, &host)[0].0;
    let (dir, _) = played(click(&mut stack, &mut host, play)).unwrap();
    assert_eq!(dir, "base");
}

fn stack_at(host: &Host) -> Stack<Host> {
    over_title(SelectWorld::new(host))
}

#[test]
fn a_click_selects_and_a_double_click_plays() {
    let mut host = Host::new("mouse");
    three_worlds(&host);
    let mut stack = over_title(SelectWorld::new(&host));
    // Rows follow the search field in the widget list.
    assert!(click(&mut stack, &mut host, 3).is_none(), "one click selects");
    assert!(buttons(&stack, &host)[0].1, "Play Selected World is enabled");
    let (dir, _) = played(click(&mut stack, &mut host, 3)).expect("a second click plays");
    assert_eq!(dir, "one_life");
    // A click on another row in between doesn't count as a double click.
    let mut stack = stack_at(&host);
    click(&mut stack, &mut host, 1);
    click(&mut stack, &mut host, 3);
    assert!(click(&mut stack, &mut host, 1).is_none());
}

#[test]
fn unreadable_worlds_offer_recovery_and_deletion_but_not_editing() {
    let mut host = Host::new("unreadable");
    let path = host.world("broken", "", 10);
    std::fs::write(path.join("level.txt"), "seed=junk\n").unwrap();
    let mut stack = stack_at(&host);
    assert!(click(&mut stack, &mut host, 1).is_none(), "one click selects");
    let enabled: Vec<bool> = buttons(&stack, &host).into_iter().map(|(_, on)| on).collect();
    // Attempt to Recover, Create, Edit, Delete, Re-Create, Back: Java's
    // `CorruptedLevelSummary` (not disabled, can't be edited or re-created).
    assert_eq!(enabled, [true, true, false, true, false, true]);
    // A double click opens "Failed to load world", which can't restore
    // without a kept copy of the level file.
    assert!(played(click(&mut stack, &mut host, 1)).is_none());
    assert_eq!(stack.depth(), 3, "the recovery screen, over Select World");
    let restore: Vec<bool> = buttons(&stack, &host).into_iter().map(|(_, on)| on).collect();
    assert_eq!(restore, [false, true], "Attempt to Restore needs a readable level.txt_old");
    stack.nav(&mut host, Nav::Back, SIZE);
    assert_eq!(stack.depth(), 2);
}

/// Cut off a save and restore its kept copy through Select World, stopping
/// at the Continue / Back question.
fn restore_to_continue(host: &mut Host, dir: &str) -> Stack<Host> {
    let path = host.saves.join(dir);
    let original = std::fs::read(path.join("level.txt")).unwrap();
    let storage = Storage::new(&path);
    let mut level = storage.load_level().unwrap();
    level.props.insert("mode".into(), "creative".into());
    storage.save_level(&level).unwrap();
    let text = std::fs::read_to_string(path.join("level.txt")).unwrap();
    let damaged = &text[..text.len() - 5];
    std::fs::write(path.join("level.txt"), damaged).unwrap();
    let world = worlds::summary(&host.saves, dir).unwrap();
    assert!(world.unreadable.as_deref().is_some_and(|e| e.contains("cut off")), "{world:?}");

    let mut stack = stack_at(host);
    key(&mut stack, host, KeyCode::ArrowDown);
    assert!(key(&mut stack, host, KeyCode::Enter).is_none(), "it doesn't open as it is");
    assert_eq!(stack.depth(), 3);
    let [(restore, true), (_, true)] = buttons(&stack, host)[..] else { panic!("{:?}", buttons(&stack, host)) };
    assert!(click(&mut stack, host, restore).is_none());
    // The backup runs first, then "Recovery done" asks to continue.
    assert!(tick_until(&mut stack, host, |s, h| s.depth() == 3 && buttons(s, h).len() == 2).is_none());
    assert_eq!(host_backups(host), 1);
    let backup = std::fs::read_dir(host.backups_dir()).unwrap().next().unwrap().unwrap().path();
    assert_eq!(std::fs::read_to_string(backup.join("level.txt")).unwrap(), damaged);
    assert_eq!(std::fs::read(backup.join("level.txt_old")).unwrap(), original);
    assert_eq!(std::fs::read(path.join("level.txt")).unwrap(), original);
    stack
}

fn restore_to_backup_prompt(host: &mut Host, dir: &str) -> Stack<Host> {
    let mut stack = restore_to_continue(host, dir);
    let continue_ = buttons(&stack, host)[0].0;
    assert!(click(&mut stack, host, continue_).is_none(), "Continue must warn before playing {dir}");
    assert_eq!(stack.depth(), 3, "the prompt replaces Recovery done");
    assert_eq!(buttons(&stack, host).len(), 3, "back up, skip or cancel");
    assert_eq!(rows(&stack, host), 0, "any missing mods are asked about later");
    stack
}

/// v1.0 Track 1: Java's `RecoverWorldDataScreen`. A level file cut off by a
/// crash is restored from the copy the last save kept, after a backup, and
/// the world then opens; the damaged file is kept beside it.
#[test]
fn a_damaged_level_file_is_restored_from_its_kept_copy_after_a_backup() {
    let mut host = Host::new("recover");
    let path = host.world("base", "name=Survival Base\n", 10);
    let mut stack = restore_to_continue(&mut host, "base");
    assert_eq!(host.level("base").props["name"], "Survival Base", "the kept copy is in place");
    let kept: Vec<_> = std::fs::read_dir(&path)
        .unwrap()
        .filter_map(|e| e.unwrap().file_name().into_string().ok())
        .filter(|n| n.starts_with("level.txt_corrupted_"))
        .collect();
    assert_eq!(kept.len(), 1, "the damaged file is kept");
    let continue_ = buttons(&stack, &host)[0].0;
    let (dir, _) = played(click(&mut stack, &mut host, continue_)).expect("Continue opens the world");
    assert_eq!(dir, "base");
}

#[test]
fn restored_newer_world_can_be_cancelled_before_play() {
    let mut host = Host::new("recover-newer");
    host.world("future", "version=99.0.0\n", 1);
    let mut stack = restore_to_backup_prompt(&mut host, "future");
    let cancel = buttons(&stack, &host)[2].0;
    assert!(click(&mut stack, &mut host, cancel).is_none());
    assert_eq!(stack.depth(), 2, "Cancel returns to Select World");
    assert!(stack.tick(&mut host, SIZE).is_none());
    assert!(buttons(&stack, &host)[2].1, "the list reloaded and Edit is enabled");
    assert_eq!(host.level("future").props[VERSION_KEY], "99.0.0");
    assert_eq!(host_backups(&host), 1, "only the pre-restore backup");
}

#[test]
fn restored_custom_dimensions_offer_a_backup_of_the_recovered_world() {
    let mut host = Host::new("recover-dimensions");
    let path = host.world("studio", "name=Studio\n", 1);
    install_workshop(&path);
    let mut stack = restore_to_backup_prompt(&mut host, "studio");
    let restored = std::fs::read(path.join("level.txt")).unwrap();
    let backup = buttons(&stack, &host)[0].0;
    assert!(click(&mut stack, &mut host, backup).is_none());
    let out = tick_until(&mut stack, &mut host, |s, _| s.depth() != 4);
    assert!(matches!(out, Some(Action::Play(dir, None)) if dir == "studio"));
    assert_eq!(host_backups(&host), 2);
    assert!(std::fs::read_dir(host.backups_dir()).unwrap().any(|entry| {
        let backup = entry.unwrap().path();
        std::fs::read(backup.join("level.txt")).unwrap() == restored
            && backup.join("datapacks/workshop").join(WORKSHOP_DIMENSION).is_file()
    }));
}

#[test]
fn restored_world_stays_closed_if_the_requested_backup_fails() {
    let mut host = Host::new("recover-backup-fails");
    let path = host.world("future", "version=99.0.0\n", 1);
    let mut stack = restore_to_backup_prompt(&mut host, "future");
    // Another window acquired the world while the player was deciding.
    let _lock = Storage::new(path).lock().unwrap();
    let backup = buttons(&stack, &host)[0].0;
    assert!(click(&mut stack, &mut host, backup).is_none());
    assert!(tick_until(&mut stack, &mut host, |s, _| s.depth() != 4).is_none());
    assert_eq!(buttons(&stack, &host).len(), 1, "a failure notice");
    assert!(stack.nav(&mut host, Nav::Back, SIZE).is_none());
    assert_eq!(stack.depth(), 2);
    assert_eq!(host_backups(&host), 1);
}

fn host_backups(host: &Host) -> usize {
    std::fs::read_dir(host.root.join("backups")).map_or(0, |d| d.count())
}

#[test]
fn delete_asks_first_then_removes_the_world() {
    let mut host = Host::new("delete");
    three_worlds(&host);
    let mut stack = over_title(SelectWorld::new(&host));
    key(&mut stack, &mut host, KeyCode::ArrowDown);
    let delete = buttons(&stack, &host)[3].0;
    // Cancel keeps it.
    click(&mut stack, &mut host, delete);
    assert_eq!(stack.depth(), 3, "the question is asked");
    stack.nav(&mut host, Nav::Back, SIZE);
    assert!(host.saves.join("base").exists());
    // Delete removes it, and the list reloads.
    click(&mut stack, &mut host, delete);
    stack.nav(&mut host, Nav::Down, SIZE);
    stack.nav(&mut host, Nav::Activate, SIZE);
    assert_eq!(stack.depth(), 2);
    assert!(!host.saves.join("base").exists());
    stack.tick(&mut host, SIZE);
    assert_eq!(rows(&stack, &host), 2);
    // A world open in another window isn't deleted: Delete is disabled.
    let held = Storage::new(host.saves.join("future")).lock().unwrap();
    let mut stack = stack_at(&host);
    key(&mut stack, &mut host, KeyCode::ArrowDown);
    assert!(!buttons(&stack, &host)[3].1, "locked worlds can't be deleted");
    assert!(select::delete(&host, "future").unwrap_err().contains("open in another VoxelCraft window"));
    drop(held);
    // Deleting the last world opens Create New World, as Java does.
    std::fs::remove_dir_all(host.saves.join("future")).unwrap();
    let mut stack = stack_at(&host);
    key(&mut stack, &mut host, KeyCode::ArrowDown);
    let delete = buttons(&stack, &host)[3].0;
    click(&mut stack, &mut host, delete);
    key(&mut stack, &mut host, KeyCode::Tab);
    key(&mut stack, &mut host, KeyCode::Enter);
    stack.tick(&mut host, SIZE);
    assert_eq!(stack.depth(), 2);
    assert!(played(key(&mut stack, &mut host, KeyCode::Enter)).unwrap().1.is_some(), "Create New World is open");
}

#[test]
fn rename_saves_to_level_txt_and_keeps_the_version() {
    let mut host = Host::new("rename");
    three_worlds(&host);
    let mut stack = over_title(SelectWorld::new(&host));
    typed(&mut stack, &mut host, "future");
    key(&mut stack, &mut host, KeyCode::ArrowDown);
    let edit = buttons(&stack, &host)[2].0;
    click(&mut stack, &mut host, edit);
    assert_eq!(stack.depth(), 3);
    // The name field has focus; a blank name can't be saved.
    erase(&mut stack, &mut host);
    let save = buttons(&stack, &host).iter().rev().nth(1).unwrap().1;
    assert!(!save, "Save is disabled for a blank name");
    typed(&mut stack, &mut host, "Renamed World");
    key(&mut stack, &mut host, KeyCode::Enter);
    assert_eq!(stack.depth(), 2, "Enter saves and closes");
    let level = host.level("future");
    assert_eq!(level.props["name"], "Renamed World");
    assert_eq!(level.props[VERSION_KEY], "99.0.0", "renaming doesn't make it this version's world");
    // The list shows the new name after reloading.
    stack.tick(&mut host, SIZE);
    erase(&mut stack, &mut host);
    typed(&mut stack, &mut host, "renamed");
    assert_eq!(rows(&stack, &host), 1);
    // Cancel leaves the name alone.
    let world = worlds::summary(&host.saves, "base").unwrap();
    let mut stack = over_title(EditWorld::new(&world, Default::default()));
    typed(&mut stack, &mut host, "X");
    stack.nav(&mut host, Nav::Back, SIZE);
    assert_eq!(host.level("base").props["name"], "Survival Base");
}

#[test]
fn edit_world_backs_up_opens_folders_and_copies_the_seed() {
    let mut host = Host::new("edit");
    three_worlds(&host);
    let world = worlds::summary(&host.saves, "base").unwrap();
    let mut stack = over_title(EditWorld::new(&world, Default::default()));
    let ids: Vec<usize> = buttons(&stack, &host).into_iter().map(|(i, _)| i).collect();
    let [_reset_icon, folder, backup, backups, _optimize, seed, ..] = ids[..] else { panic!("{ids:?}") };
    click(&mut stack, &mut host, folder);
    click(&mut stack, &mut host, backups);
    assert_eq!(host.opened, [host.saves.join("base"), host.root.join("backups")]);
    assert!(host.root.join("backups").is_dir(), "Open Backups Folder makes it first");
    click(&mut stack, &mut host, seed);
    assert_eq!(host.copied.as_deref(), Some("42"));
    // Make Backup: a waiting screen, then back to the list with Java's
    // toast (v1.0 R17b, `makeBackupAndShowToast`).
    click(&mut stack, &mut host, backup);
    assert_eq!(stack.depth(), 3);
    stack.nav(&mut host, Nav::Back, SIZE);
    assert_eq!(stack.depth(), 3, "the backup can't be backed out of");
    tick_until(&mut stack, &mut host, |s, _| s.depth() != 3);
    assert_eq!(stack.depth(), 1, "Edit World closed, back to the list");
    let made: Vec<_> = std::fs::read_dir(host.root.join("backups")).unwrap().flatten().collect();
    assert_eq!(made.len(), 1);
    assert!(made[0].path().join("level.txt").exists());
    assert_eq!(host.toasts, [("Backed up: base".to_string(), "Size: 1 MB".to_string())]);
    // A failed backup says why in the toast, back at the list.
    let held = Storage::new(host.saves.join("base")).lock().unwrap();
    let mut stack = over_title(EditWorld::new(&world, Default::default()));
    click(&mut stack, &mut host, backup);
    tick_until(&mut stack, &mut host, |s, _| s.depth() != 3);
    assert_eq!(stack.depth(), 1);
    assert_eq!(host.toasts.len(), 2);
    assert_eq!(host.toasts[1].0, "Backup failed");
    assert!(!host.toasts[1].1.is_empty(), "the reason");
    drop(held);
}

/// A 64 x 64 icon written the way the game writes one.
fn write_icon(host: &Host, dir: &str) -> PathBuf {
    let path = host.saves.join(dir).join(voxelcraft::title::icon::FILE);
    let pixels: Vec<u8> = (0..64 * 64).flat_map(|i| [(i % 64 * 4) as u8, (i / 64 * 4) as u8, 90, 255]).collect();
    voxelcraft::title::icon::write(&path, &pixels).unwrap();
    path
}

/// v0.18 Track 7: Edit World's Reset Icon, Java's second row: greyed out
/// without an icon file; with one, it deletes the file and greys out.
#[test]
fn reset_icon_deletes_the_icon_and_greys_out() {
    let mut host = Host::new("reset-icon");
    three_worlds(&host);
    let world = worlds::summary(&host.saves, "base").unwrap();
    let stack = over_title(EditWorld::new(&world, Default::default()));
    let [(reset, enabled), ..] = buttons(&stack, &host)[..] else { panic!() };
    assert!(!enabled, "no icon yet: nothing to reset");
    let label = |stack: &Stack<Host>, host: &Host| stack.peek(host, SIZE).0.slots[reset].rect;
    let first = label(&stack, &host);
    // It sits right under the name field, above Open World Folder.
    let (shape, _) = stack.peek(&host, SIZE);
    let field = shape.slots.iter().position(|s| s.field).unwrap();
    assert!(shape.slots[field].rect[1] < first[1] && first[1] < shape.slots[reset + 1].rect[1]);

    let icon = write_icon(&host, "base");
    let mut stack = over_title(EditWorld::new(&world, Default::default()));
    assert!(buttons(&stack, &host)[0].1, "an icon file: Reset Icon works");
    click(&mut stack, &mut host, reset);
    assert!(!icon.exists(), "the icon is deleted");
    assert!(!buttons(&stack, &host)[0].1, "and the button greys out");
    assert_eq!(stack.depth(), 2, "Edit World stays open");
    assert!(host.level("base").props["name"] == "Survival Base", "nothing else changes");
}

/// v0.18 Track 7: an empty world list says why, and what to do.
#[test]
fn empty_world_lists_say_why() {
    let lines = |n, s| select::empty_message(n, s).into_iter().map(|(t, _)| t).collect::<Vec<_>>();
    assert_eq!(lines(0, ""), ["No worlds yet", "Choose Create New World to make one."]);
    assert_eq!(lines(3, "zz"), ["No worlds match \"zz\"", "Clear the search to see all 3 worlds."]);
    assert_eq!(lines(1, "q")[1], "Clear the search to see all 1 world.");
    // The screen draws them when the search hides every world.
    let mut host = Host::new("empty-list");
    three_worlds(&host);
    let mut stack = over_title(SelectWorld::new(&host));
    typed(&mut stack, &mut host, "nothing like it");
    assert_eq!(rows(&stack, &host), 0);
    let mut ui = Ui::with_scale(SIZE.0, SIZE.1, 1.0);
    stack.draw(&host, &mut ui);
    assert!(!ui.verts.is_empty());
}

/// v0.18 Track 7: icons load from each world's `icon.png` into atlas slots,
/// a few per frame; missing, corrupt, wrong-sized, linked or huge files
/// fall back to the default icon, and nothing in the world changes.
#[test]
fn world_icons_load_bounded_and_fall_back_safely() {
    use voxelcraft::title::icon::{FILE, MAX_FILE_BYTES};
    let host = Host::new("icons");
    for dir in ["good", "missing", "corrupt", "small", "huge", "folder", "linked"] {
        host.world(dir, "name=W\n", 10);
    }
    write_icon(&host, "good");
    std::fs::write(host.saves.join("corrupt").join(FILE), b"\x89PNG\r\n\x1a\nnot really").unwrap();
    // A valid PNG of the wrong size (Java refuses anything but 64 x 64).
    let small = host.saves.join("small").join(FILE);
    let mut enc = png::Encoder::new(std::fs::File::create(&small).unwrap(), 32, 32);
    enc.set_color(png::ColorType::Rgb);
    enc.write_header().unwrap().write_image_data(&[7; 32 * 32 * 3]).unwrap();
    std::fs::write(host.saves.join("huge").join(FILE), vec![0u8; MAX_FILE_BYTES as usize + 1]).unwrap();
    std::fs::create_dir(host.saves.join("folder").join(FILE)).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(host.saves.join("good").join(FILE), host.saves.join("linked").join(FILE)).unwrap();
    let before: Vec<_> =
        ["good", "corrupt"].iter().map(|d| std::fs::read(host.saves.join(d).join("level.txt")).unwrap()).collect();

    let mut icons = Icons { budget: 100, ..Default::default() };
    assert!(icons.get(&host.saves, "good").is_some());
    assert_eq!(icons.uploads.len(), 1);
    assert_eq!(icons.uploads[0].1.len(), 64 * 64 * 4);
    for dir in ["missing", "corrupt", "small", "huge", "folder", "linked"] {
        assert_eq!(icons.get(&host.saves, dir), None, "{dir} shows the default icon");
    }
    assert_eq!(icons.uploads.len(), 1, "nothing else is uploaded");
    // Known worlds aren't read again; a new frame's budget bounds new reads.
    let mut icons = Icons { budget: 2, ..Default::default() };
    assert!(icons.get(&host.saves, "good").is_some());
    icons.get(&host.saves, "missing");
    assert_eq!(icons.get(&host.saves, "corrupt"), None);
    assert!(!icons.slots.contains_key("corrupt"), "over budget: left for a later frame");
    assert!(icons.get(&host.saves, "good").is_some(), "cached, no budget needed");
    let after: Vec<_> =
        ["good", "corrupt"].iter().map(|d| std::fs::read(host.saves.join(d).join("level.txt")).unwrap()).collect();
    assert_eq!(before, after, "reading icons never touches a world's save");
}

const WORKSHOP_DIMENSION: &str = "data/workshop/dimension/rooms/blue_floor.json";

fn install_workshop(path: &Path) {
    let packs = path.join("datapacks").join("workshop");
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/datapacks/workshop");
    for file in ["pack.mcmeta", WORKSHOP_DIMENSION] {
        let dest = packs.join(file);
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        std::fs::copy(example.join(file), dest).unwrap();
    }
}

#[test]
fn dimensions_offer_a_backup_and_ask_before_creating_a_world() {
    let mut host = Host::new("dimensions");
    let path = host.world("kept", "name=Studio\n", 1);
    install_workshop(&path);
    assert!(asks_first(&host.saves, "kept", &host.mods));
    let mut stack = stack_at(&host);
    assert!(key(&mut stack, &mut host, KeyCode::Enter).is_none());
    assert_eq!(buttons(&stack, &host).len(), 3);
    stack.nav(&mut host, Nav::Back, SIZE);
    assert_eq!(stack.depth(), 2);
    key(&mut stack, &mut host, KeyCode::Enter);
    let backup = buttons(&stack, &host)[0].0;
    assert!(click(&mut stack, &mut host, backup).is_none());
    let (dir, _) = played(tick_until(&mut stack, &mut host, |_, _| false)).unwrap();
    assert_eq!(dir, "kept");
    assert_eq!(host_backups(&host), 1);

    let world = worlds::summary(&host.saves, "kept").unwrap();
    let mut stack = over_title(CreateWorld::recreate(&mut host, &world));
    assert!(key(&mut stack, &mut host, KeyCode::Enter).is_none());
    assert_eq!(buttons(&stack, &host).len(), 2);
    let no = buttons(&stack, &host)[1].0;
    assert!(click(&mut stack, &mut host, no).is_none());
    assert_eq!(stack.depth(), 2);
    let create = stack.peek(&host, SIZE).0.slots.len() - 2;
    assert!(click(&mut stack, &mut host, create).is_none());
    let yes = buttons(&stack, &host)[0].0;
    let (_, new) = played(click(&mut stack, &mut host, yes)).unwrap();
    let choice = new.unwrap().data_packs.unwrap();
    drop(stack);
    assert!(choice.dir.join("workshop").join(WORKSHOP_DIMENSION).is_file(), "kept through cancellation");
    std::fs::remove_dir_all(choice.dir).unwrap();

    // Disabled packs contribute nothing. An installed mod can add a
    // dimension even if the player never visited Select Data Packs.
    let config = voxelcraft::datapack::DataPackConfig { disabled: vec!["file/workshop".into()], ..Default::default() };
    std::fs::write(path.join("level.txt"), format!("seed=42\ndatapacks={}\n", config.serialize())).unwrap();
    assert!(!asks_first(&host.saves, "kept", &host.mods));
    host.mods = std::sync::Arc::new(voxelcraft::mods::Installed::load(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/mods"),
    ));
    assert!(asks_first(&host.saves, "kept", &host.mods));
    let mut stack = over_title(CreateWorld::new());
    assert!(key(&mut stack, &mut host, KeyCode::Enter).is_none());
    assert_eq!(buttons(&stack, &host).len(), 2);
    stack.nav(&mut host, Nav::Back, SIZE);
    assert_eq!(stack.depth(), 2);
}

#[test]
fn newer_worlds_warn_before_opening() {
    let mut host = Host::new("newer");
    three_worlds(&host);
    let open = |host: &mut Host| {
        let mut stack = stack_at(host);
        typed(&mut stack, host, "future");
        key(&mut stack, host, KeyCode::ArrowDown);
        assert!(key(&mut stack, host, KeyCode::Enter).is_none(), "a newer world doesn't open straight away");
        assert_eq!(stack.depth(), 3);
        stack
    };
    // Cancel goes back to the list.
    let mut stack = open(&mut host);
    key(&mut stack, &mut host, KeyCode::Escape);
    assert_eq!(stack.depth(), 2);
    // "I Know What I'm Doing!" opens it without a backup.
    let mut stack = open(&mut host);
    let skip = buttons(&stack, &host)[1].0;
    let (dir, _) = played(click(&mut stack, &mut host, skip)).unwrap();
    assert_eq!(dir, "future");
    assert!(!host.root.join("backups").exists());
    // "Create Backup and Load" backs up, then opens it.
    let mut stack = open(&mut host);
    let backup = buttons(&stack, &host)[0].0;
    assert!(click(&mut stack, &mut host, backup).is_none());
    let (dir, _) = played(tick_until(&mut stack, &mut host, |_, _| false)).unwrap();
    assert_eq!(dir, "future");
    assert_eq!(std::fs::read_dir(host.root.join("backups")).unwrap().count(), 1);
    // If the backup fails (here the backups folder can't be made), the
    // world isn't opened.
    std::fs::remove_dir_all(host.root.join("backups")).unwrap();
    std::fs::write(host.root.join("backups"), "not a folder").unwrap();
    let mut stack = open(&mut host);
    click(&mut stack, &mut host, backup);
    assert!(tick_until(&mut stack, &mut host, |s, _| s.depth() == 3).is_none());
    assert_eq!(stack.peek(&host, SIZE).0.slots.len(), 1, "a notice says why");
    // Worlds from this version or older, or from before versions were saved, open directly.
    for dir in ["base", "one_life"] {
        assert!(played(Stack::<Host>::default().run(select::open(&host, dir, Default::default()))).is_some(), "{dir}");
    }
    let none = voxelcraft::mods::Installed::none();
    assert!(asks_first(&host.saves, "future", &none) && !asks_first(&host.saves, "base", &none));
}

#[test]
fn recreate_fills_create_new_world_from_the_world() {
    let mut host = Host::new("recreate");
    three_worlds(&host);
    let mut stack = stack_at(&host);
    typed(&mut stack, &mut host, "one");
    key(&mut stack, &mut host, KeyCode::ArrowDown);
    let recreate = buttons(&stack, &host)[4].0;
    click(&mut stack, &mut host, recreate);
    let (dir, new) = played(key(&mut stack, &mut host, KeyCode::Enter)).unwrap();
    let new = new.unwrap();
    // "One_Life", or "One_Life-2" where folder names ignore case.
    assert!(dir.starts_with("One_Life"), "{dir}");
    assert_eq!(
        (new.name.as_str(), new.seed, new.mode, new.hardcore, new.difficulty),
        ("One Life", Some(42), GameMode::Survival, true, Difficulty::Hard)
    );
    let world = worlds::summary(&host.saves, "base").unwrap();
    let mut stack = over_title(CreateWorld::recreate(&mut host, &world));
    let (_, new) = played(key(&mut stack, &mut host, KeyCode::Enter)).unwrap();
    let new = new.unwrap();
    assert_eq!((new.mode, new.hardcore, new.difficulty), (GameMode::Survival, false, Difficulty::Easy));
    // A world saved before Allow Cheats reads as Java reads a level file
    // without `allowCommands` (v1.12 Track 8): off for this Survival world,
    // and Re-Create copies that (Java's `createFromExisting`); the Creative
    // one has them on.
    assert!(!world.commands && !new.allow_commands);
    let future = worlds::summary(&host.saves, "future").unwrap();
    let mut stack = over_title(CreateWorld::recreate(&mut host, &future));
    let (_, new) = played(key(&mut stack, &mut host, KeyCode::Enter)).unwrap();
    assert!(future.commands && new.unwrap().allow_commands);
}

/// v1.14 Track 0: Re-Create keeps the old world's type, structures and
/// bonus chest (`WorldCreationUiState`'s settings of the world), and the new
/// world gets a chest of its own.
#[test]
fn recreate_keeps_the_worlds_type() {
    use crate::world::world_type::{WorldKind, WorldOptions};
    let mut host = Host::new("recreate-type");
    let single = WorldKind::preset("single_biome_surface").unwrap();
    let plains = single.to_json();
    host.world("hard", "name=Hard\nhardcore=true\nbonus_chest=placed\n", 3);
    host.world("debug", "name=Debug\nworld_type={\"type\":\"minecraft:debug\"}\nbonus_chest=placed\n", 2);
    host.world("sky", &format!("name=Sky\nworld_type={plains}\ngenerate_structures=false\nbonus_chest=placed\n"), 1);
    let mut again = |dir: &str| {
        let world = worlds::summary(&host.saves, dir).unwrap();
        let mut stack = over_title(CreateWorld::recreate(&mut host, &world));
        let (_, new) = played(key(&mut stack, &mut host, KeyCode::Enter)).unwrap();
        let new = new.unwrap();
        (new.options, new.bonus_chest)
    };
    assert_eq!(again("sky"), (WorldOptions { kind: single, structures: false }, true));
    // `isBonusChest` and `isGenerateStructures`: no chest in Hardcore, and
    // neither in a Debug world, whatever the old world had.
    assert_eq!(again("hard"), (WorldOptions::default(), false));
    assert_eq!(again("debug"), (WorldOptions { kind: WorldKind::Debug, structures: false }, false));
    // A world made on the screen as it opens is a default one.
    let mut stack = over_title(CreateWorld::new());
    let (_, new) = played(key(&mut stack, &mut host, KeyCode::Enter)).unwrap();
    let new = new.unwrap();
    assert_eq!((new.options, new.bonus_chest), (WorldOptions::default(), false));
}

/// `WorldListEntry.recreateWorld`: a world whose options can't be read has
/// no settings to copy, so an error is shown instead of the create screen,
/// which would make another kind of world of its name and seed.
#[test]
fn a_world_with_unknown_options_is_not_recreated() {
    let mut host = Host::new("recreate-unknown");
    host.world("caves", "name=Caves\nworld_type={\"type\":\"minecraft:caves\"}\n", 1);
    let mut stack = stack_at(&host);
    assert!(click(&mut stack, &mut host, 1).is_none(), "one click selects");
    let recreate = buttons(&stack, &host)[4];
    assert!(recreate.1);
    click(&mut stack, &mut host, recreate.0);
    assert_eq!((stack.depth(), buttons(&stack, &host).len()), (3, 1), "a message with one button");
    assert!(key(&mut stack, &mut host, KeyCode::Enter).is_none());
    assert_eq!(stack.depth(), 2, "back at the list");
}

#[test]
fn create_new_world_cycles_modes_and_switches_tabs() {
    let mut host = Host::new("create");
    let mut stack = over_title(CreateWorld::new());
    // Game tab: Tab bar (3, with v1.0 final F6's More), name, mode,
    // difficulty, Allow Cheats (v1.0 R17d), then the footer.
    assert_eq!(stack.peek(&host, SIZE).0.slots.len(), 9);
    let (mode, difficulty, allow, create) = (4, 5, 6, 7);
    // Survival, Hardcore (difficulty locked to Hard), Creative, Survival.
    click(&mut stack, &mut host, mode);
    assert!(!stack.peek(&host, SIZE).0.slots[difficulty].focusable, "Hardcore locks the difficulty");
    click(&mut stack, &mut host, mode);
    click(&mut stack, &mut host, difficulty);
    let (_, new) = played(click(&mut stack, &mut host, create)).unwrap();
    let new = new.unwrap();
    assert_eq!((new.mode, new.hardcore, new.difficulty), (GameMode::Creative, false, Difficulty::Hard));
    assert!(new.allow_commands, "Creative's Allow Cheats starts on, as Java's does");
    // v1.0 R17d: Allow Cheats starts off in Survival, is greyed and off in
    // Hardcore, and the player's choice holds across modes after that.
    let mut stack = over_title(CreateWorld::new());
    let allow_label = |host: &Host, screen: &CreateWorld| {
        let w = screen.widgets(host, SIZE).into_iter().find(|w| w.id == create_world::Id::AllowCommands).unwrap();
        let crate::app::gui::Kind::Button(label) = w.kind else { panic!() };
        (label, w.enabled)
    };
    let mut screen = CreateWorld::new();
    assert_eq!(allow_label(&host, &screen), ("Allow Cheats: OFF".to_string(), true));
    screen.activate(&mut host, create_world::Id::Mode);
    assert_eq!(allow_label(&host, &screen), ("Allow Cheats: OFF".to_string(), false), "Hardcore greys it");
    screen.activate(&mut host, create_world::Id::AllowCommands);
    assert_eq!(allow_label(&host, &screen).0, "Allow Cheats: OFF");
    screen.activate(&mut host, create_world::Id::Mode);
    assert_eq!(allow_label(&host, &screen).0, "Allow Cheats: ON", "Creative");
    screen.activate(&mut host, create_world::Id::AllowCommands);
    screen.activate(&mut host, create_world::Id::Mode);
    assert_eq!(allow_label(&host, &screen).0, "Allow Cheats: OFF", "turned off by hand, still off in Survival");
    // The same through the stack: a click on the toggle, then Create.
    assert!(stack.peek(&host, SIZE).0.slots[allow].focusable);
    click(&mut stack, &mut host, allow);
    let (_, new) = played(click(&mut stack, &mut host, create)).unwrap();
    let new = new.unwrap();
    assert!(new.allow_commands && !new.hardcore && new.mode == GameMode::Survival);
    // The controller: up to the tab bar, onto World (the middle of three,
    // above the name); focusing a tab shows it.
    let mut stack = over_title(CreateWorld::new());
    stack.nav(&mut host, Nav::Up, SIZE);
    let (shape, _) = stack.peek(&host, SIZE);
    assert_eq!(shape.slots.len(), 10, "World tab: the type, Customize, the seed, two switches and the footer");
    stack.nav(&mut host, Nav::Down, SIZE);
    stack.nav(&mut host, Nav::Down, SIZE);
    typed(&mut stack, &mut host, "-7");
    let (_, new) = played(click(&mut stack, &mut host, 8)).unwrap();
    assert_eq!(new.unwrap().seed, Some(-7i64 as u64));
    // v1.0 final F6: More has Game Rules and (v1.6 Track 1) Data Packs,
    // which opens Select Data Packs; the rules chosen there go with the new
    // world.
    let mut stack = over_title(CreateWorld::new());
    stack.nav(&mut host, Nav::Up, SIZE);
    stack.nav(&mut host, Nav::Right, SIZE);
    let (shape, _) = stack.peek(&host, SIZE);
    assert_eq!(shape.slots.len(), 7, "More tab: two buttons and the footer");
    assert!(shape.slots[3].focusable && shape.slots[4].focusable);
    click(&mut stack, &mut host, 3);
    assert_eq!(stack.depth(), 3, "Game Rules opens Edit Game Rules");
    stack.nav(&mut host, Nav::Back, SIZE);
    click(&mut stack, &mut host, 4);
    assert_eq!(stack.depth(), 3, "Data Packs opens Select Data Packs");
    stack.nav(&mut host, Nav::Back, SIZE);
    let (_, new) = played(click(&mut stack, &mut host, 5)).unwrap();
    let new = new.unwrap();
    assert_eq!(*new.rules, voxelcraft::rules::GameRules::default());
    // The new world takes the chosen packs' folder (vanilla alone here).
    let packs = new.data_packs.expect("Select Data Packs was opened");
    assert_eq!(packs.config.enabled, ["vanilla"]);
    let _ = std::fs::remove_dir_all(&packs.dir);
    // Cancel goes back.
    let mut stack = over_title(CreateWorld::new());
    stack.nav(&mut host, Nav::Back, SIZE);
    assert_eq!(stack.depth(), 1);
    // A taken folder name gets a number.
    host.world("New_World", "", 1);
    let mut stack = over_title(CreateWorld::new());
    assert_eq!(played(key(&mut stack, &mut host, KeyCode::Enter)).unwrap().0, "New_World-2");
}

/// Every title screen at every window size: on screen, no overlaps, and
/// Tab reaches every enabled widget.
#[test]
fn screens_fit_every_window() {
    let mut host = Host::new("fits");
    three_worlds(&host);
    for i in 0..8 {
        host.world(&format!("extra{i}"), "name=A world name long enough to need cutting short in the list\n", 100 + i);
    }
    host.offer = Some("Update to 0.12".into());
    let world = worlds::summary(&host.saves, "future").unwrap();
    type Make<'a> = &'a dyn Fn(&Host) -> Box<dyn gui::Dyn<Host>>;
    let make: [(&str, Make); 10] = [
        ("title", &|_| Box::new(Home)),
        ("select", &|h| Box::new(SelectWorld::new(h))),
        ("edit", &|_| Box::new(EditWorld::new(&world, Default::default()))),
        ("create", &|_| Box::new(CreateWorld::new())),
        ("recreate", &|_| Box::new(CreateWorld::recreate(&mut Host::new("fits-recreate"), &world))),
        ("backup", &|_| Box::new(BackupConfirm::downgrade(world.clone(), crate::update::Version(99, 0, 0)))),
        // v1.0 Track 1: with and without something to restore from.
        ("recover", &|h| Box::new(super::recover::RecoverWorld::new(h, "future", Default::default()))),
        ("recover-missing", &|h| Box::new(super::recover::RecoverWorld::new(h, "absent", Default::default()))),
        ("pack-error", &|_| Box::new(pack_error_prompt(Some("future".into()), &"bad file ".repeat(8192)))),
        ("mods-differ", &|_| Box::new(super::mods_differ::ModsDiffer::new(&mods_differ::found()))),
    ];
    for (name, make) in make {
        fits(&mut host, name, make);
    }
}

pub(in crate::app) type Make<'a> = &'a dyn Fn(&Host) -> Box<dyn gui::Dyn<Host>>;

/// Whether a screen fits every window size and Tab reaches all of it.
pub(in crate::app) fn fits(host: &mut Host, name: &str, make: Make) {
    fits_open(host, name, &|host, stack| {
        stack.run(Step::Push(make(host)));
    });
}

/// [`fits`] for the top screen of what `open` opens.
fn fits_open(host: &mut Host, name: &str, open: &dyn Fn(&Host, &mut Stack<Host>)) {
    for size in SIZES {
        let mut stack = Stack::with_clipboard(Box::new(Memory::default()));
        open(host, &mut stack);
        let (shape, _) = stack.peek(host, size);
        for (i, slot) in shape.slots.iter().enumerate().filter(|(_, s)| s.shown) {
            let [x, y, w, h] = slot.rect;
            assert!(x >= 0.0 && x + w <= size.0 && y >= 0.0 && y + h <= size.1, "{name} widget {i} at {size:?}");
            for (j, other) in shape.slots.iter().enumerate().filter(|(j, s)| *j != i && s.shown) {
                let [ox, oy, ow, oh] = other.rect;
                let overlap = x < ox + ow && ox < x + w && y < oy + oh && oy < y + h;
                assert!(!overlap, "{name} widgets {i} and {j} overlap at {size:?}");
            }
        }
        if let Some([_, top, _, h]) = shape.list {
            assert!(top >= 20.0 && top + h <= size.1, "{name} list at {size:?}");
        }
        stack.draw(host, &mut Ui::with_scale(size.0, size.1, 1.0));
        let focusable = shape.slots.iter().filter(|s| s.focusable).count();
        let mut seen = Vec::new();
        for _ in 0..focusable {
            stack.key(host, &Key::new(KeyCode::Tab), size);
            let (shape, focus) = stack.peek(host, size);
            let i = focus.expect("focused");
            let [x, y, w, h] = shape.slots[i].rect;
            assert!(shape.slots[i].shown, "{name} widget {i} scrolled into view at {size:?}");
            assert!(inside(shape.slots[i].rect, (x + w / 2.0, y + h / 2.0)));
            seen.push(i);
        }
        seen.sort_unstable();
        seen.dedup();
        // Create New World's tabs swap content as focus passes them, and the
        // lists of its Customize screens are one stop.
        if !name.contains("create") {
            assert_eq!(seen.len(), focusable, "{name}: Tab reaches every widget at {size:?}");
        }
    }
}

#[test]
fn pack_recovery_opens_only_the_chosen_world_and_only_on_confirmation() {
    let mut host = Host::new("pack-recovery");
    let mut stack = over_title(pack_error_prompt(Some("garden".into()), "Unknown ingredient"));
    assert!(click(&mut stack, &mut host, 1).is_none());
    assert_eq!(stack.depth(), 1);
    stack.open(pack_error_prompt(Some("garden".into()), "Unknown ingredient"));
    assert!(stack.nav(&mut host, Nav::Back, SIZE).is_none());
    assert_eq!(stack.depth(), 1);
    stack.open(pack_error_prompt(Some("garden".into()), "Unknown ingredient"));
    assert!(matches!(click(&mut stack, &mut host, 0), Some(Action::SafeMode(d)) if d == "garden"));
    stack.open(pack_error_prompt(None, "Sample"));
    assert!(click(&mut stack, &mut host, 0).is_none());
}

/// v1.0 R17 (UX-05a): Quit Game with an `options.txt` that can't be
/// written tells the player why and asks; Cancel stays on the title,
/// Quit Anyway quits. With the file writable it quits at once.
#[test]
fn quit_game_asks_when_options_cannot_be_saved() {
    let mut host = Host::new("quit-unsaved");
    host.options_error = Some("saves/options.txt: Read-only file system".into());
    let mut stack = Stack::with_clipboard(Box::new(Memory::default()));
    stack.open(Home);
    // Home's buttons: Singleplayer, Multiplayer, Mods, Options..., Quit Game.
    const QUIT: usize = 4;
    assert!(click(&mut stack, &mut host, QUIT).is_none(), "doesn't quit without asking");
    assert_eq!(stack.depth(), 2);
    // Quit Anyway and Cancel.
    assert_eq!(buttons(&stack, &host).len(), 2);
    assert!(click(&mut stack, &mut host, 1).is_none(), "Cancel stays");
    assert_eq!(stack.depth(), 1);
    assert!(click(&mut stack, &mut host, QUIT).is_none());
    assert!(matches!(click(&mut stack, &mut host, 0), Some(Action::Quit)), "Quit Anyway quits");
    // Writable again: Quit Game quits straight away.
    host.options_error = None;
    let mut stack = Stack::with_clipboard(Box::new(Memory::default()));
    stack.open(Home);
    assert!(matches!(click(&mut stack, &mut host, QUIT), Some(Action::Quit)));
}

/// v1.0 R17 (UX-03a): Edit World's Optimize World, Java's fifth button:
/// the backup prompt with Erase Cached Data, then the progress screen,
/// which moves a world saved by v0.18 (`chunks.bin`) into region records
/// and goes back to the world list when it finishes. Cancel on the prompt
/// changes nothing.
#[test]
fn optimize_world_upgrades_a_release_world_and_returns_to_the_list() {
    let mut host = Host::new("optimize");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v0.18/world");
    let world_dir = host.saves.join("old");
    std::fs::create_dir_all(&world_dir).unwrap();
    for f in ["level.txt", "chunks.bin"] {
        std::fs::copy(fixture.join(f), world_dir.join(f)).unwrap();
    }
    let world = worlds::summary(&host.saves, "old").unwrap();
    let stale: std::rc::Rc<Cell<bool>> = Default::default();
    let mut stack = over_title(EditWorld::new(&world, stale.clone()));
    let ids: Vec<usize> = buttons(&stack, &host).into_iter().map(|(i, _)| i).collect();
    let optimize = ids[4];
    // The prompt: Erase Cached Data, the three answers; Cancel goes back.
    click(&mut stack, &mut host, optimize);
    assert_eq!(stack.depth(), 3);
    assert_eq!(stack.peek(&host, SIZE).0.slots.len(), 4);
    click(&mut stack, &mut host, 3);
    assert_eq!(stack.depth(), 2);
    assert!(world_dir.join("chunks.bin").exists(), "Cancel changes nothing");
    // Erase Cached Data ticks; I Know What I'm Doing! optimizes without a backup.
    click(&mut stack, &mut host, optimize);
    click(&mut stack, &mut host, 0);
    click(&mut stack, &mut host, 2);
    assert_eq!(stack.depth(), 3, "the progress screen");
    assert!(key(&mut stack, &mut host, KeyCode::Escape).is_none());
    tick_until(&mut stack, &mut host, |s, _| s.depth() == 1);
    assert!(stale.get(), "the world list reloads");
    assert!(!world_dir.join("chunks.bin").exists() && world_dir.join("chunks.bin_old").exists());
    assert!(Storage::new(&world_dir).has_regions());
    assert!(host.level("old").props.contains_key(voxelcraft::world::REGION_KEY));
    assert!(!host.root.join("backups").exists(), "no backup was asked for");
    assert!(host.toasts.is_empty());
}

/// The 300-pixel bar must fill to the last pixel even when a dimension's
/// share is fractional. The two custom levels have no installed pack.
#[test]
fn optimize_world_draws_the_custom_share_after_the_built_in_levels() {
    use crate::app::gui::style;
    use crate::render::ui::SOLID;
    use voxelcraft::optimize::{self, Stage};
    use voxelcraft::world::region::{ChunkRecord, Patch, RegionStore};
    use voxelcraft::world::terrain::Dimension;

    let host = Host::new("optimize-custom-bar");
    let world = host.world("sky", "", 0);
    for (folder, count) in [("", 1), ("dimensions/away/sky", 2), ("dimensions/away/sky/reef", 4)] {
        let (store, _) = RegionStore::open(world.join(folder).join("region"), true).unwrap();
        store.queue((0..count).map(|i| {
            let record = ChunkRecord { state: vec![("owner".into(), folder.into())], ..Default::default() };
            (glam::IVec3::new(i, 0, 0), Patch::replace(record))
        }));
        store.flush().unwrap();
    }
    let job = optimize::start(world, false);
    job.wait();
    assert_eq!(job.stage(), Stage::Finished, "{job:?}");
    assert_eq!((job.total(), job.skipped()), (7, 7));
    let screen = super::optimize::OptimizeWorld::with_progress("sky", Default::default(), job);
    let mut ui = Ui::with_scale(320.0, 240.0, 1.0);
    screen.draw(&host, &mut ui, (320.0, 240.0), 0.0);
    let bar = |colour| {
        let q = ui
            .verts
            .as_chunks::<6>()
            .0
            .iter()
            .find(|q| q[0].layer == SOLID && q[0].color == style::argb(colour))
            .unwrap();
        [q[0].pos[0], q[1].pos[0]].map(|x| ((x + 1.0) * 160.0).round() as usize)
    };
    assert_eq!(bar(optimize::dimension_colour(Dimension::Overworld)), [10, 52]);
    assert_eq!(bar(0xffdddddd), [52, 310]);
}

/// v1.1 Track 1 (#129): Cancel on the progress screen while a pre-1.0
/// dimension's migration has its writes in flight. The screen stays with
/// Cancel greyed and "Canceling..." until the job has finished that
/// transaction and released the world, then goes back to the world list;
/// the next dimension never begins.
#[test]
fn optimize_world_cancel_waits_for_the_worker_before_the_list() {
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};
    use voxelcraft::optimize::{self, Checkpoint, Progress, Stage};
    use voxelcraft::world::terrain::Dimension;

    let mut host = Host::new("optimize-cancel");
    let world_dir = host.saves.join("old");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/dimensions-v0.18/world");
    for d in ["", "nether", "end"] {
        std::fs::create_dir_all(world_dir.join(d)).unwrap();
        for f in ["level.txt", "chunks.bin"] {
            if fixture.join(d).join(f).exists() {
                std::fs::copy(fixture.join(d).join(f), world_dir.join(d).join(f)).unwrap();
            }
        }
    }
    let (seen_tx, seen) = mpsc::channel();
    let (go, go_rx) = mpsc::channel::<()>();
    let go_rx = Mutex::new(go_rx);
    let progress = Arc::new(Progress::default());
    progress.set_hook(Box::new(move |at| {
        let _ = seen_tx.send(at);
        if at == Checkpoint::Committing(Dimension::Nether) {
            let _ = go_rx.lock().unwrap().recv_timeout(Duration::from_secs(60));
        }
    }));
    let job = optimize::start_with(world_dir.clone(), false, progress);
    let stale: std::rc::Rc<Cell<bool>> = Default::default();
    let screen = super::optimize::OptimizeWorld::with_progress("old", stale.clone(), job.clone());
    let mut stack = Stack::with_clipboard(Box::new(Memory::default()));
    stack.open(Home);
    stack.open(Home);
    stack.open(screen);
    while seen.recv_timeout(Duration::from_secs(60)).expect("the migration begins")
        != Checkpoint::Committing(Dimension::Nether)
    {}
    assert_eq!(buttons(&stack, &host), [(0, true)]);
    click(&mut stack, &mut host, 0);
    assert!(job.canceled());
    for _ in 0..10 {
        assert!(stack.tick(&mut host, SIZE).is_none());
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(stack.depth(), 3, "the screen waits for the worker");
    assert_eq!(buttons(&stack, &host), [(0, false)], "Cancel greys out");
    assert!(!stale.get());
    assert!(Storage::new(&world_dir).locked_elsewhere(), "the job still holds the world");
    assert!(!job.finished());
    go.send(()).unwrap();
    tick_until(&mut stack, &mut host, |s, _| s.depth() == 1);
    assert!(stale.get(), "the world list reloads");
    assert_eq!(job.stage(), Stage::Canceled);
    assert!(!Storage::new(&world_dir).locked_elsewhere(), "the world is released first");
    assert_eq!(seen.try_iter().collect::<Vec<_>>(), [], "the End never began");
    assert!(world_dir.join("nether/chunks.bin_old").exists(), "the Nether's transaction finished");
    assert!(world_dir.join("end/chunks.bin").exists());
}

/// v1.1 Track 1 (#129): the progress screen's status line while a canceled
/// job finishes.
#[test]
fn optimize_world_status_says_canceling_until_the_job_stops() {
    use std::sync::Arc;
    use voxelcraft::optimize::{Progress, Stage};

    let progress = Arc::new(Progress::default());
    let mut screen = super::optimize::OptimizeWorld::with_progress("w", Default::default(), progress.clone());
    let mut host = Host::new("optimize-status");
    assert_eq!(screen.status(), "Counting chunks...");
    assert!(matches!(Screen::<Host>::activate(&mut screen, &mut host, ()), Step::Stay));
    assert!(progress.canceled());
    assert_eq!(screen.status(), super::optimize::CANCELING);
    assert!(matches!(Screen::<Host>::tick(&mut screen, &mut host), Step::Stay), "nothing has stopped yet");
    // This job never started, so dropping the screen would wait forever.
    std::mem::forget(screen);
    // A real job on an empty world stops at once; once it has, the status is
    // the stage's again and the screen goes back to the list.
    let dir = host.world("empty", "", 0);
    let job = voxelcraft::optimize::start(dir, false);
    job.cancel();
    job.wait();
    assert!(matches!(job.stage(), Stage::Canceled | Stage::Finished), "{:?}", job.stage());
    let mut screen = super::optimize::OptimizeWorld::with_progress("w", Default::default(), job);
    assert!(matches!(Screen::<Host>::activate(&mut screen, &mut host, ()), Step::Stay));
    assert_eq!(screen.status(), "Finishing up...");
    assert!(!matches!(Screen::<Host>::tick(&mut screen, &mut host), Step::Stay), "back to the list");
}

/// v1.0 R17b (UX-03a): Create Backup and Optimize shows Java's toast for
/// the backup, made or failed, and optimizes either way
/// (`EditWorldScreen.conditionallyMakeBackupAndShowToast`).
#[test]
fn optimize_world_optimizes_after_a_failed_backup_with_a_toast() {
    let mut host = Host::new("optimize-backup");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/v0.18/world");
    let world_dir = host.saves.join("old");
    std::fs::create_dir_all(&world_dir).unwrap();
    for f in ["level.txt", "chunks.bin"] {
        std::fs::copy(fixture.join(f), world_dir.join(f)).unwrap();
    }
    // A file where the backups folder goes: the backup fails.
    std::fs::write(host.root.join("backups"), b"not a folder").unwrap();
    let world = worlds::summary(&host.saves, "old").unwrap();
    let mut stack = over_title(EditWorld::new(&world, Default::default()));
    let optimize = buttons(&stack, &host)[4].0;
    click(&mut stack, &mut host, optimize);
    click(&mut stack, &mut host, 1);
    tick_until(&mut stack, &mut host, |s, _| s.depth() == 1);
    assert_eq!(host.toasts.len(), 1);
    assert_eq!(host.toasts[0].0, "Backup failed");
    assert!(Storage::new(&world_dir).has_regions(), "optimized anyway");
    // With a backups folder, the toast says what was made.
    std::fs::remove_file(host.root.join("backups")).unwrap();
    let world = worlds::summary(&host.saves, "old").unwrap();
    let mut stack = over_title(EditWorld::new(&world, Default::default()));
    click(&mut stack, &mut host, optimize);
    click(&mut stack, &mut host, 1);
    tick_until(&mut stack, &mut host, |s, _| s.depth() == 1);
    assert_eq!(host.toasts.len(), 2);
    assert_eq!(host.toasts[1].0, "Backed up: old");
    assert!(host.toasts[1].1.starts_with("Size: ") && host.toasts[1].1.ends_with(" MB"));
}

mod servers {
    //! v1.11 Track 3: the Multiplayer screen's saved servers, driven by
    //! mouse, keyboard and controller through the stack.

    use std::cell::{Ref, RefCell};
    use std::rc::Rc;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use voxelcraft::lan::server_list::{FILE, ServerData, ServerList};

    use super::*;
    use crate::app::title::multiplayer::{Count, DEFAULT_NAME, EditServer, Multiplayer, Saved, Shared, State};

    fn open(host: &Host) -> (Stack<Host>, Shared) {
        let screen = Multiplayer::new(host);
        let saved = screen.saved();
        (over_title(screen), saved)
    }

    fn list(saved: &Shared) -> Ref<'_, Saved> {
        saved.borrow()
    }

    fn names(saved: &Shared) -> Vec<(String, String)> {
        list(saved).list.servers.iter().map(|s| (s.name.clone(), s.ip.clone())).collect()
    }

    fn on_disk(host: &Host) -> Vec<(String, String)> {
        ServerList::load(&host.saves).servers.into_iter().map(|s| (s.name, s.ip)).collect()
    }

    fn pair(name: &str, ip: &str) -> (String, String) {
        (name.into(), ip.into())
    }

    /// The footer's buttons on: Join, Direct, Add, Edit, Delete, Refresh,
    /// Back (the rows scroll and the profile is a field).
    fn enabled(stack: &Stack<Host>, host: &Host) -> Vec<bool> {
        buttons(stack, host).into_iter().map(|(_, on)| on).collect()
    }

    fn press(stack: &mut Stack<Host>, host: &mut Host, button: usize) -> Option<Action> {
        let i = buttons(stack, host)[button].0;
        click(stack, host, i)
    }

    /// Saved row `i`'s widget: after the profile field.
    fn row_slot(i: usize) -> usize {
        1 + i
    }

    fn add(stack: &mut Stack<Host>, host: &mut Host, name: &str, ip: &str) {
        press(stack, host, 2);
        assert_eq!(stack.depth(), 3, "Add Server opens");
        // The name field has focus; Enter moves to the address, then Done.
        typed(stack, host, name);
        key(stack, host, KeyCode::Enter);
        typed(stack, host, ip);
        key(stack, host, KeyCode::Enter);
        assert_eq!(stack.depth(), 2, "Done goes back to the list");
    }

    fn shifted(code: KeyCode) -> Key {
        Key { shift: true, ..Key::new(code) }
    }

    #[test]
    fn add_edit_reorder_and_delete_are_saved() {
        let mut host = Host::new("servers-edit");
        let (mut stack, saved) = open(&host);
        // Nothing selected: Join, Edit and Delete are off.
        assert_eq!(enabled(&stack, &host), [false, true, true, false, false, true, true]);
        add(&mut stack, &mut host, "Home", "127.0.0.1:1");
        add(&mut stack, &mut host, "", "127.0.0.2");
        let expected = vec![pair("Home", "127.0.0.1:1"), pair(DEFAULT_NAME, "127.0.0.2")];
        assert_eq!(names(&saved), expected, "an empty name takes the default");
        assert_eq!(on_disk(&host), expected);
        assert_eq!(list(&saved).selected, None, "Add selects nothing, as Java's");

        // A click selects; everything comes on.
        click(&mut stack, &mut host, row_slot(0));
        assert_eq!(list(&saved).selected, Some(0));
        assert_eq!(enabled(&stack, &host), [true; 7]);
        // Shift+Down moves it, the focus following.
        stack.key(&mut host, &shifted(KeyCode::ArrowDown), SIZE);
        let moved = vec![pair(DEFAULT_NAME, "127.0.0.2"), pair("Home", "127.0.0.1:1")];
        assert_eq!(names(&saved), moved);
        assert_eq!(on_disk(&host), moved);
        assert_eq!(list(&saved).selected, Some(1));
        assert_eq!(stack.peek(&host, SIZE).1, Some(row_slot(1)), "the focus moved with it");
        // Shift+Up moves it back.
        stack.key(&mut host, &shifted(KeyCode::ArrowUp), SIZE);
        assert_eq!(names(&saved), expected);
        assert_eq!(list(&saved).selected, Some(0));
        assert_eq!(stack.peek(&host, SIZE).1, Some(row_slot(0)));
        // At the top it only moves the focus.
        stack.key(&mut host, &shifted(KeyCode::ArrowUp), SIZE);
        assert_eq!(names(&saved), expected);

        // The second row, then Edit. The fields
        // hold the server; Done renames it and pings it again.
        click(&mut stack, &mut host, row_slot(1));
        assert_eq!(list(&saved).selected, Some(1));
        press(&mut stack, &mut host, 3);
        assert_eq!(stack.depth(), 3);
        erase(&mut stack, &mut host);
        typed(&mut stack, &mut host, "Third");
        key(&mut stack, &mut host, KeyCode::Tab);
        erase(&mut stack, &mut host);
        typed(&mut stack, &mut host, "127.0.0.3:25");
        key(&mut stack, &mut host, KeyCode::Enter);
        assert_eq!(stack.depth(), 2);
        let edited = vec![pair("Home", "127.0.0.1:1"), pair("Third", "127.0.0.3:25")];
        assert_eq!(names(&saved), edited);
        assert_eq!(on_disk(&host), edited);

        // Delete asks first; Escape keeps it.
        press(&mut stack, &mut host, 4);
        assert_eq!(stack.depth(), 3);
        key(&mut stack, &mut host, KeyCode::Escape);
        assert_eq!(stack.depth(), 2);
        assert_eq!(names(&saved), edited);
        // Delete (the left button) removes it.
        press(&mut stack, &mut host, 4);
        press(&mut stack, &mut host, 0);
        assert_eq!(stack.depth(), 2);
        assert_eq!(names(&saved), [pair("Home", "127.0.0.1:1")]);
        assert_eq!(on_disk(&host), [pair("Home", "127.0.0.1:1")]);
        assert_eq!(enabled(&stack, &host), [false, true, true, false, false, true, true]);
        // Java keeps the replaced file.
        assert!(host.saves.join("servers.dat_old").exists());

        // A fresh screen reads the list back.
        let (_, again) = open(&host);
        assert_eq!(names(&again), [pair("Home", "127.0.0.1:1")]);
    }

    #[test]
    fn done_needs_an_address_java_accepts() {
        let mut host = Host::new("servers-done");
        let saved: Shared = Rc::new(RefCell::new(Saved::load(&host.saves)));
        let mut stack = over_title(EditServer::add(saved.clone()));
        let done = |stack: &Stack<Host>, host: &Host| buttons(stack, host)[0].1;
        assert!(!done(&stack, &host), "an empty address");
        key(&mut stack, &mut host, KeyCode::Tab);
        for (text, valid) in [("a b", false), ("host:99999", false), (":25565", false), ("example.com", true)] {
            erase(&mut stack, &mut host);
            typed(&mut stack, &mut host, text);
            assert_eq!(done(&stack, &host), valid, "{text}");
        }
        // Enter in the address field with an invalid address does nothing.
        erase(&mut stack, &mut host);
        typed(&mut stack, &mut host, "a b");
        key(&mut stack, &mut host, KeyCode::Enter);
        assert_eq!(stack.depth(), 2);
        // Cancel saves nothing.
        stack.nav(&mut host, Nav::Back, SIZE);
        assert_eq!(stack.depth(), 1);
        assert!(list(&saved).list.servers.is_empty());
        assert!(!host.saves.join(FILE).exists());
    }

    #[test]
    fn direct_connection_keeps_its_address_hidden_until_added() {
        let mut host = Host::new("servers-direct");
        let (mut stack, saved) = open(&host);
        press(&mut stack, &mut host, 1);
        assert_eq!(stack.depth(), 3);
        // `.invalid` never resolves (RFC 6761), so the attempt fails
        // whatever listens on this machine.
        typed(&mut stack, &mut host, "host.invalid:1");
        key(&mut stack, &mut host, KeyCode::Enter);
        assert_eq!(host.address, "host.invalid:1");
        assert!(list(&saved).list.servers.is_empty(), "not listed");
        assert_eq!(list(&saved).list.hidden, [ServerData::new(DEFAULT_NAME, "host.invalid:1")]);
        assert_eq!(ServerList::load(&host.saves).hidden.len(), 1);
        // Connecting, then the failure notice, whose one button goes back
        // to the list.
        assert_eq!(stack.depth(), 3);
        let connecting = stack.peek(&host, SIZE).0.slots[0].rect;
        tick_until(&mut stack, &mut host, |stack, host| stack.peek(host, SIZE).0.slots[0].rect != connecting);
        assert_eq!(stack.depth(), 3);
        press(&mut stack, &mut host, 0);
        assert_eq!(stack.depth(), 2);
        // Add Server with that address lists it under the new name.
        add(&mut stack, &mut host, "Named", "host.invalid:1");
        assert_eq!(names(&saved), [pair("Named", "host.invalid:1")]);
        assert!(list(&saved).list.hidden.is_empty());
        assert_eq!(on_disk(&host), [pair("Named", "host.invalid:1")]);
    }

    /// A saved server that runs (a headless host) shows its message of the
    /// day, count and latency; one that doesn't shows Java's failure; the
    /// pings run off the UI thread while the screen ticks.
    #[test]
    fn saved_servers_are_pinged_off_the_ui_thread() {
        let mut host = Host::new("servers-ping");
        let (tx, rx) = std::sync::mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let running = stop.clone();
        let server = std::thread::spawn(move || {
            let mut h = voxelcraft::lan::headless::generated_host("127.0.0.1:0".parse().unwrap(), 3).unwrap();
            h.status.motd = "Hello there".into();
            tx.send(h.address()).unwrap();
            while !running.load(Ordering::SeqCst) {
                h.step().unwrap();
                std::thread::sleep(Duration::from_millis(2));
            }
        });
        let address = rx.recv().unwrap();
        // A port this test keeps bound, closing every connection unanswered,
        // so nothing else on the machine can answer for it.
        let mute = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let down = mute.local_addr().unwrap();
        mute.set_nonblocking(true).unwrap();
        let hanging_up = stop.clone();
        let refuser = std::thread::spawn(move || {
            while !hanging_up.load(Ordering::SeqCst) {
                if let Ok((stream, _)) = mute.accept() {
                    drop(stream);
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        });
        let mut servers = ServerList::default();
        servers.add(ServerData::new("Up", &address.to_string()), false);
        servers.add(ServerData::new("Down", &down.to_string()), false);
        servers.save(&host.saves).unwrap();
        let (mut stack, saved) = open(&host);
        let finished = |s: &Saved| s.shown.iter().all(|r| matches!(r.state, State::Successful | State::Unreachable));
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            tick_until(&mut stack, &mut host, |_, _| finished(&saved.borrow()));
        }));
        stop.store(true, Ordering::SeqCst);
        server.join().unwrap();
        refuser.join().unwrap();
        result.unwrap();
        let s = saved.borrow();
        let up = &s.shown[0];
        assert_eq!(up.state, State::Successful);
        assert_eq!(up.motd.as_ref().unwrap().as_str(), "Hello there");
        assert_eq!(up.count, Count::Players(0, voxelcraft::lan::headless::MAX_PLAYERS as i32));
        assert!(up.tooltip().ends_with(" ms"), "{}", up.tooltip());
        let down = &s.shown[1];
        assert_eq!(down.state, State::Unreachable);
        assert_eq!(down.motd.as_ref().unwrap().as_str(), "Can't connect to server");
        assert_eq!(down.tooltip(), "(no connection)");
    }
}
