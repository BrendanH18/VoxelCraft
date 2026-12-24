//! The title screen and everything reached from it before a world opens:
//! Java's title menu, Select World with Edit World, Re-Create and the
//! newer-version backup prompt, Create New World, Multiplayer and the
//! update screen. Every screen runs on the shared menu toolkit, so each
//! works by mouse, keyboard and controller. A world is loaded by handing the
//! [`Shell`] to `Game::start`; quitting to the title hands it back.
//!
//! The world screens are generic over [`TitleHost`], so tests drive them
//! without a window; the update screen needs the real [`Title`] (its
//! updater).

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::time::Instant;

use glam::{DVec3, Vec3};
use voxelcraft::lan::mods::{Mismatch, ModList};
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::keyboard::{ModifiersState, PhysicalKey};
use winit::window::CursorGrabMode;

use crate::render::FrameParams;
use crate::render::panorama;
use crate::render::ui::{ICON_SLOTS, ImageRect, Ui};
use crate::simulation::difficulty::Difficulty;
use crate::update::State;
use crate::world::world_type::{WorldKind, WorldOptions};

use super::gui::{self, Clipboard, Key, Nav, Notice, Step, SystemClipboard};
use super::keys::{Action as KeyAction, Input};
use super::options::OptionsHost;
use super::settings::Settings;
use super::{GameMode, Shell};

pub(super) mod art;
mod create;
pub(in crate::app) mod data_packs;
mod edit;
mod home;
mod mods_differ;
mod multiplayer;
pub(in crate::app) use multiplayer::draw_ping;
mod optimize;
pub(in crate::app) mod prompts;
pub(in crate::app) mod recover;
pub(in crate::app) mod rules;
mod select;
mod update;
pub(in crate::app) mod worlds;

/// `--open-menu` names that start on the title screens.
pub(super) const TITLE_MENUS: [&str; 16] = [
    "title",
    "select",
    "create",
    "create-world",
    "create-more",
    "create-flat",
    "create-flat-presets",
    "create-biome",
    "edit",
    "recreate",
    "backup",
    "missing-mods",
    "pack-error",
    "multiplayer",
    "direct",
    "mods-differ",
];

/// v1.6 Track 4 (DEF-05): `SplashManager.getSplash` as the title screen
/// opens. Scripted runs (captures) take the first line and no date's.
fn pick_splash(scripted: bool) -> Option<String> {
    use voxelcraft::resource_pack::splash;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let (month, day) = if scripted { (0, 0) } else { splash::utc_date(now.as_secs()) };
    let mut seed = now.as_nanos() as u64 | 1;
    splash::pick(month, day, None, |n| {
        if scripted {
            return 0;
        }
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n.max(1) as u64) as usize
    })
}

/// Whether the world in `dir` has a question to answer before it opens: it
/// was last saved by a newer VoxelCraft, uses experimental dimensions,
/// or depends on mods that aren't there.
pub(super) fn asks_first(saves_dir: &Path, dir: &str, mods: &voxelcraft::mods::Installed) -> bool {
    use voxelcraft::mods::world::{absent, asks};
    worlds::summary(saves_dir, dir)
        .is_some_and(|w| w.newer().is_some() || asks(&absent(mods, &w.mods)) || w.has_dimensions(saves_dir, mods))
}

/// A world made on the create screen.
pub(crate) struct NewWorld {
    pub name: String,
    pub seed: Option<u64>,
    pub mode: GameMode,
    pub difficulty: Difficulty,
    pub hardcore: bool,
    /// v1.0 R17d: the Game tab's Allow Cheats (Java's `allowCommands`).
    pub allow_commands: bool,
    /// v1.0 final F6: the More tab's game rules (boxed: they are large).
    pub rules: Box<voxelcraft::rules::GameRules>,
    /// v1.6 Track 1: the packs chosen on Select Data Packs, and the
    /// temporary folder holding them.
    pub data_packs: Option<data_packs::PackChoice>,
    /// v1.14 Track 0: its type and Generate Structures.
    pub options: WorldOptions,
    /// The World tab's Bonus Chest.
    pub bonus_chest: bool,
}

/// What the title screen asks the app to do.
pub(super) enum Action {
    /// Load the save folder, creating it as described if `Some`.
    Play(String, Option<NewWorld>),
    /// A failed ordinary load can be retried with vanilla data only.
    SafeMode(String),
    Join(voxelcraft::lan::Connection, String),
    Quit,
}

/// A loader diagnostic can quote an entire invalid data file. Keep the
/// complete explanation in the log and leave space for the warning and
/// both answers even on a 320 by 180 UI. A capture has no save to open.
fn pack_error_prompt<H: TitleHost>(dir: Option<String>, reason: &str) -> gui::Confirm<H> {
    use voxelcraft::resource_pack::{lang, strings};
    let mut lines = gui::wrap(&reason.trim().chars().take(320).collect::<String>(), 270.);
    if lines.len() > 4 {
        lines.truncate(3);
        lines.push("...".into());
    }
    lines.push(lang::text("datapackFailure.title", "Safe Mode loads only the vanilla data pack.").into_owned());
    lines.push(
        lang::text("voxelcraft.datapackFailure.progress", "Saving can remove progress that depends on missing packs.")
            .into_owned(),
    );
    gui::Confirm::new(
        strings::get("dataPack.validation.failed"),
        lines,
        lang::text("datapackFailure.safeMode", "Safe Mode"),
        move |_| dir.map_or(Step::Stay, |d| Step::Out(Action::SafeMode(d))),
    )
    .no(lang::text("gui.back", "Back"))
}

/// What the title's world screens need from the app.
pub(in crate::app) trait TitleHost: OptionsHost<Out = Action> + Sized {
    fn saves_dir(&self) -> &Path;
    /// Where Make Backup and the updater put backups (Java's `backups`
    /// folder beside `saves`).
    fn backups_dir(&self) -> PathBuf {
        let saves = self.saves_dir();
        saves.parent().unwrap_or(saves).join("backups")
    }
    /// Shows a folder in the system's file browser.
    fn open_path(&mut self, path: &Path);
    /// v1.6 Track 4 (DEF-05): the title screen's splash and how long the
    /// screen has been open in milliseconds (its pulse).
    fn splash(&self) -> Option<(String, u64)> {
        None
    }
    fn copy_text(&mut self, text: &str);
    /// v1.14 Track 17: the modifier keys held (Java's `Screen.hasShiftDown`
    /// and `hasAltDown`), for a button that does something else with them.
    fn modifiers(&self) -> ModifiersState {
        ModifiersState::empty()
    }
    /// "Update to 0.12" while a newer release is on offer.
    fn update_offer(&self) -> Option<String>;
    /// The updater's one-line status for the title screen.
    fn update_notice(&self) -> Option<String>;
    fn multiplayer(&mut self) -> Step<Self>;
    fn updates(&mut self) -> Step<Self>;
    /// The Local Profile name other players see.
    fn profile(&self) -> &str;
    fn set_profile(&mut self, name: &str);
    /// v1.13 Track 11: this game's mods, as a server is told them.
    fn mods(&self) -> ModList {
        ModList::default()
    }
    /// The last address typed on Direct Connection.
    fn address(&self) -> &str;
    fn set_address(&mut self, address: &str);
    /// v1.11 Track 3: where a saved server's favicon (its PNG bytes, under
    /// a key naming its address and bytes) sits in the UI image atlas, or
    /// `None` to draw the default icon.
    fn server_icon(&self, _key: &str, _png: &[u8]) -> Option<[f32; 4]> {
        None
    }
    /// v0.18 Track 7: where a world's icon sits in the UI image atlas (x, y,
    /// w, h), or `None` to draw the default icon (no icon, an unusable
    /// file, or not loaded yet).
    fn world_icon(&self, _dir: &str) -> Option<[f32; 4]> {
        None
    }
    /// Forgets loaded icons, so files changed since are read again.
    fn forget_icons(&self) {}
    /// v1.0 R17b: shows Java's `SystemToast` (a backup made or failed).
    fn toast(&mut self, title: &str, message: &str);
}

/// World icons read from disk per frame at most, so a long list never
/// stalls a frame (each is a small PNG; the rest show the default icon
/// until a later frame).
const ICON_LOADS_PER_FRAME: u32 = 4;

/// v0.18 Track 7: world icons loaded into the UI image atlas.
#[derive(Default)]
struct Icons {
    /// Each world folder's atlas slot, or `None` for the default icon.
    slots: std::collections::HashMap<String, Option<usize>>,
    /// The folder holding each slot.
    owners: Vec<Option<String>>,
    next: usize,
    /// Slots already referenced by UI vertices this frame.
    used: u64,
    /// Loads left this frame.
    budget: u32,
    /// Pixels to copy into the atlas before the frame is drawn.
    uploads: Vec<(ImageRect, Vec<u8>)>,
}

impl Icons {
    fn begin_frame(&mut self) {
        self.used = 0;
        self.budget = ICON_LOADS_PER_FRAME;
    }

    fn rect(slot: usize) -> [f32; 4] {
        let r = crate::render::ui::icon_slot(slot);
        [r.x as f32, r.y as f32, r.w as f32, r.h as f32]
    }

    fn get(&mut self, saves_dir: &Path, dir: &str) -> Option<[f32; 4]> {
        let path = saves_dir.join(dir).join(voxelcraft::title::icon::FILE);
        self.load(dir, "world", || voxelcraft::title::icon::read(&path))
    }

    /// v1.11 Track 3: a saved server's favicon, from its PNG bytes.
    fn get_png(&mut self, key: &str, png: &[u8]) -> Option<[f32; 4]> {
        self.load(key, "server", || voxelcraft::title::icon::decode(png))
    }

    /// The icon under `dir` (a world folder, or a server's key), read with
    /// `read` the first time it is asked for.
    fn load(
        &mut self,
        dir: &str,
        kind: &str,
        read: impl FnOnce() -> Result<Vec<u8>, voxelcraft::title::icon::Problem>,
    ) -> Option<[f32; 4]> {
        if let Some(&slot) = self.slots.get(dir) {
            return slot.map(|slot| {
                self.used |= 1 << slot;
                Self::rect(slot)
            });
        }
        if self.budget == 0 {
            return None;
        }
        let slot =
            (self.next..self.next + ICON_SLOTS).map(|i| i % ICON_SLOTS).find(|&slot| self.used & (1 << slot) == 0)?;
        self.budget -= 1;
        let loaded = match read() {
            Ok(pixels) => {
                self.owners.resize(ICON_SLOTS, None);
                self.next = (slot + 1) % ICON_SLOTS;
                if let Some(old) = self.owners[slot].replace(dir.to_string()) {
                    self.slots.remove(&old);
                }
                self.uploads.push((crate::render::ui::icon_slot(slot), pixels));
                self.used |= 1 << slot;
                Some(slot)
            }
            Err(voxelcraft::title::icon::Problem::Missing) => None,
            // Java logs "Invalid icon for world" and shows the default.
            Err(voxelcraft::title::icon::Problem::Invalid(e)) => {
                log::warn!("invalid icon for {kind} {}: {e}", dir.replace('\0', " "));
                None
            }
        };
        self.slots.insert(dir.to_string(), loaded);
        loaded.map(Self::rect)
    }
}

/// The panorama's spin, kept while the game runs as Java's `Panorama` is,
/// so going back to the title carries on from where it was.
static SPIN: AtomicU32 = AtomicU32::new(0);

pub(super) struct Title {
    shell: Shell,
    /// v1.6 Track 4 (DEF-05): the splash picked as the title opened.
    splash: Option<String>,
    /// v1.7 Track 4 (DEF-05): files dropped on the window this frame
    /// (winit reports them one at a time; Java's screen gets them together).
    dropped: Vec<PathBuf>,
    saves_dir: PathBuf,
    cursor_px: (f32, f32),
    started: Instant,
    /// `--open-menu title --screenshot`: capture after a few frames, then quit.
    pub screenshot: Option<String>,
    /// `--benchmark-scene title`: cycle the screens and sample frame times.
    pub benchmark: Option<super::benchmark::TitleRun>,
    frames: u32,
    /// The last address typed on Direct Connection.
    address: String,
    /// The LAN profile name other players see.
    profile: String,
    /// Every title screen, the title menu at the bottom.
    menus: gui::Stack<Title>,
    modifiers: ModifiersState,
    clipboard: SystemClipboard,
    /// v0.18 Track 7: the panorama's faces being decoded, until uploaded.
    panorama: Option<mpsc::Receiver<Result<panorama::Faces, String>>>,
    last_frame: Instant,
    icons: RefCell<Icons>,
    /// v1.0 R17b: the toast over the title screens.
    toast: Option<gui::SystemToast>,
    /// v1.14 Track 9: screenshots of these screens.
    shots: super::screenshots::Shots,
}

impl gui::Host for Title {
    type Out = Action;

    fn click(&mut self) {
        self.shell.audio.ui_click();
    }
}

impl OptionsHost for Title {
    fn effects_supported(&self) -> bool {
        self.shell.renderer.effects_supported
    }
    fn sun_supported(&self) -> bool {
        self.shell.renderer.sun_supported
    }

    fn settings(&self) -> &Settings {
        &self.shell.settings
    }

    fn system_toast(&mut self, title: &str, message: &str) {
        TitleHost::toast(self, title, message);
    }

    fn settings_mut(&mut self) -> &mut Settings {
        &mut self.shell.settings
    }

    fn apply_settings(&mut self) {
        self.shell.apply_settings();
    }

    fn save_settings(&self) -> Result<(), String> {
        Title::save_settings(self)
    }

    fn window_size(&self) -> Option<(u32, u32)> {
        Some(self.shell.renderer.size())
    }

    fn apply_fullscreen(&mut self) {
        self.shell.settings.fullscreen.apply(&self.shell.renderer.window);
    }

    fn sound_devices(&self) -> Vec<String> {
        self.shell.audio.devices()
    }

    fn skins_dir(&self) -> Option<std::path::PathBuf> {
        self.shell.settings_path.as_deref().and_then(super::skins::folder)
    }

    fn resource_packs(&self) -> Option<voxelcraft::resource_pack::Repository> {
        Some(self.shell.packs.repo.clone())
    }

    fn commit_resource_packs(
        &mut self,
        repo: voxelcraft::resource_pack::Repository,
        model: &voxelcraft::resource_pack::SelectionModel,
    ) {
        let shell = &mut self.shell;
        if shell.packs.commit(repo, model, &mut shell.settings) {
            // No world is open: nothing to mesh again.
            shell.packs.apply(&mut shell.renderer, &mut shell.audio);
            // v1.10 Track 2: `reloadResourcePacks`' overlay, fading out
            // over the new textures.
            shell.loading = Some(super::loading::Overlay::new(Instant::now()));
        }
    }

    fn set_language(&mut self, code: &str) -> Option<String> {
        let shell = &mut self.shell;
        shell.settings.lang = voxelcraft::resource_pack::lang::Code::new(code);
        voxelcraft::resource_pack::lang::set_selected(code);
        // `Minecraft.reloadResourcePacks` with its overlay (v1.10 Track 2);
        // no world is open to mesh again.
        shell.packs.apply(&mut shell.renderer, &mut shell.audio);
        shell.loading = Some(super::loading::Overlay::new(Instant::now()));
        shell.packs.empty_language.clone()
    }

    fn upload_ui_image(&mut self, rect: crate::render::ui::ImageRect, rgba: &[u8]) {
        self.shell.renderer.upload_ui_image(rect, rgba);
    }

    fn mod_keys(&self) -> std::sync::Arc<[super::mods::keys::ModKey]> {
        super::mods::keys::list(&self.shell.mods)
    }

    fn open_folder(&mut self, path: &std::path::Path) {
        self.open_path(path);
    }

    fn installed_mods(&self) -> std::sync::Arc<voxelcraft::mods::Installed> {
        self.shell.mods.clone()
    }
}

impl TitleHost for Title {
    fn saves_dir(&self) -> &Path {
        &self.saves_dir
    }

    fn open_path(&mut self, path: &Path) {
        crate::update::install::open_url(&path.to_string_lossy());
    }

    fn copy_text(&mut self, text: &str) {
        self.clipboard.set(text);
    }

    fn modifiers(&self) -> ModifiersState {
        self.modifiers
    }

    fn splash(&self) -> Option<(String, u64)> {
        // Captures hold the pulse still, so two builds compare.
        let millis = if self.screenshot.is_some() { 0 } else { self.started.elapsed().as_millis() as u64 };
        self.splash.clone().map(|s| (s, millis))
    }

    fn update_offer(&self) -> Option<String> {
        self.shell.updates.offer().map(|r| format!("Update to {}", r.version.short()))
    }

    fn update_notice(&self) -> Option<String> {
        self.shell.updates.notice.clone()
    }

    fn multiplayer(&mut self) -> Step<Self> {
        Step::push(multiplayer::Multiplayer::new(self))
    }

    fn updates(&mut self) -> Step<Self> {
        Step::push(update::UpdateScreen)
    }

    fn toast(&mut self, title: &str, message: &str) {
        self.toast = Some(gui::SystemToast::new(title, message, Instant::now()));
    }

    fn profile(&self) -> &str {
        &self.profile
    }

    fn set_profile(&mut self, name: &str) {
        self.profile = name.to_string();
    }

    fn mods(&self) -> ModList {
        ModList::of(&self.shell.mods, voxelcraft::mods::Side::Client, true)
    }

    fn address(&self) -> &str {
        &self.address
    }

    fn set_address(&mut self, address: &str) {
        self.address = address.to_string();
    }

    fn server_icon(&self, key: &str, png: &[u8]) -> Option<[f32; 4]> {
        self.icons.borrow_mut().get_png(key, png)
    }

    fn world_icon(&self, dir: &str) -> Option<[f32; 4]> {
        self.icons.borrow_mut().get(&self.saves_dir, dir)
    }

    fn forget_icons(&self) {
        let mut icons = self.icons.borrow_mut();
        icons.slots.clear();
        icons.owners.clear();
    }
}

/// The faces being decoded since launch, for the first title screen.
static PRELOADED: std::sync::Mutex<Option<mpsc::Receiver<Result<panorama::Faces, String>>>> =
    std::sync::Mutex::new(None);

/// Starts on the panorama's faces while the window and renderer open, so
/// the first title frame already has them.
pub(super) fn preload_panorama() {
    *PRELOADED.lock().unwrap() = Some(decode_panorama());
}

/// Decodes the panorama's faces off the main thread.
fn decode_panorama() -> mpsc::Receiver<Result<panorama::Faces, String>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let started = Instant::now();
        let faces = panorama::decode();
        if let Ok(f) = &faces {
            log::info!("decoded the title panorama ({} x {}) in {:?}", f.size, f.size, started.elapsed());
        }
        let _ = tx.send(faces);
    });
    rx
}

impl Title {
    pub fn new(shell: Shell, saves_dir: &Path) -> Self {
        let window = &shell.renderer.window;
        let _ = window.set_cursor_grab(CursorGrabMode::None);
        window.set_cursor_visible(true);
        let mut menus = gui::Stack::default();
        menus.open(home::Home);
        let mut shell = shell;
        let splash = pick_splash(shell.settings_path.is_none());
        shell.renderer.upload_ui_image(crate::render::ui::WORDMARK_RECT, &art::wordmark());
        shell.renderer.upload_ui_image(crate::render::ui::DEFAULT_ICON_RECT, &art::default_icon());
        // Decoded since before the window opened, or (when the game started
        // in a world) from now, with a plain sky behind the menus until the
        // faces are ready.
        let decoding = PRELOADED.lock().unwrap().take();
        let panorama = (!shell.renderer.panorama_loaded()).then(|| decoding.unwrap_or_else(decode_panorama));
        Self {
            shell,
            splash,
            dropped: Vec::new(),
            saves_dir: saves_dir.to_path_buf(),
            cursor_px: (0.0, 0.0),
            started: Instant::now(),
            screenshot: None,
            benchmark: None,
            frames: 0,
            address: "127.0.0.1:25565".into(),
            profile: super::lan::local_profile(saves_dir),
            menus,
            modifiers: ModifiersState::empty(),
            clipboard: SystemClipboard,
            panorama,
            last_frame: Instant::now(),
            toast: None,
            shots: Default::default(),
            icons: RefCell::default(),
        }
    }

    /// Uploads the panorama once its faces are decoded.
    fn poll_panorama(&mut self) {
        let Some(rx) = &self.panorama else { return };
        match rx.try_recv() {
            Ok(Ok(faces)) => {
                let started = Instant::now();
                self.shell.renderer.set_panorama(&faces);
                log::info!(
                    "uploaded the title panorama: {} GPU bytes in {:?}",
                    self.shell.renderer.panorama_bytes(),
                    started.elapsed()
                );
                self.panorama = None;
            }
            Ok(Err(e)) => {
                log::error!("the title panorama couldn't be loaded, showing the sky instead: {e}");
                self.panorama = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => self.panorama = None,
        }
    }

    /// Back to the title menu with nothing over it.
    fn reset(&mut self) {
        self.menus.close();
        self.menus.open(home::Home);
    }

    /// Select World over the title menu, as after leaving a world in Java.
    pub fn show_select(&mut self) {
        self.select_world();
    }

    /// [`Title::show_select`], returning the flag that makes the list reload.
    fn select_world(&mut self) -> std::rc::Rc<std::cell::Cell<bool>> {
        self.reset();
        let select = select::SelectWorld::new(self);
        let stale = select.stale();
        self.menus.open(select);
        stale
    }

    /// Java's "Failed to load world" screen for a world whose level file
    /// can't be read, over Select World (v1.0 Track 1).
    pub fn show_recover(&mut self, dir: &str) {
        let stale = self.select_world();
        let screen = recover::RecoverWorld::new(self, dir, stale);
        self.menus.open(screen);
    }

    /// Shows what went wrong with a world on a screen of its own, over
    /// whatever is open.
    pub fn world_error(&mut self, title: &str, reason: String) {
        self.menus.open(Notice::new(title, vec![reason]));
    }

    pub fn pack_error(&mut self, dir: &str, reason: String) {
        self.menus.open(pack_error_prompt(Some(dir.to_owned()), &reason));
    }

    /// Shows that `options.txt` couldn't be written, over whatever is open.
    pub fn options_error(&mut self, reason: String) {
        self.menus.open(super::options::save_failed(reason));
    }

    /// v1.0 R17: closing the window with an unwritable `options.txt` asks
    /// first, as Quit Game does.
    pub fn confirm_quit_unsaved(&mut self, reason: String) {
        self.menus.open(super::options::quit_unsaved(reason, |_| Step::Out(Action::Quit)));
    }

    /// Opens a world from outside the list (`--world`) the way the list
    /// does: a world saved by a newer version, or with mods that aren't
    /// there, asks first.
    pub fn confirm_open(&mut self, dir: &str) -> Option<Action> {
        let stale = self.select_world();
        let world = worlds::summary(&self.saves_dir, dir)?;
        let step = select::open(self, &world, stale);
        self.menus.run(step)
    }

    /// `--open-menu` names that start on the title screens; `world` picks
    /// the world for Edit World, Re-Create and the backup prompt (else the
    /// most recently played).
    pub fn open_menu(&mut self, name: &str, world: Option<&str>, kind: Option<WorldKind>) {
        let pick = || {
            let all = worlds::list(&self.saves_dir);
            all.iter().find(|w| Some(w.dir.as_str()) == world).or(all.first()).cloned()
        };
        match name {
            "select" => self.show_select(),
            "pack-error" => {
                self.show_select();
                self.menus.open(pack_error_prompt(None,
                    "file/garden: Unknown recipe ingredient garden:seed. Fix or remove the broken pack in datapacks and try again.",
                ));
            }
            _ if name.starts_with("create") => {
                self.show_select();
                create::open_for_capture(&mut self.menus, name, kind);
            }
            "multiplayer" => self.show_multiplayer(),
            "mods-differ" => self.mods_differ(&mods_differ::sample()),
            "direct" => {
                // As the Direct Connection button opens it: sharing the
                // Multiplayer screen's list, so the address it keeps isn't
                // lost when that screen next saves.
                self.reset();
                let screen = multiplayer::Multiplayer::new(self);
                let saved = screen.saved();
                self.menus.open(screen);
                self.menus.open(multiplayer::DirectConnect::new(&self.address).saved(saved));
            }
            "edit" | "recreate" | "backup" | "missing-mods" => {
                let picked = pick();
                self.show_select();
                let Some(world) = picked else { return };
                match name {
                    "edit" => self.menus.open(edit::EditWorld::new(&world, Default::default())),
                    "recreate" => {
                        let screen = create::CreateWorld::recreate(self, &world);
                        self.menus.open(screen);
                    }
                    // As the world's own mods have it.
                    "missing-mods" => {
                        let away = voxelcraft::mods::world::absent(&self.shell.mods, &world.mods);
                        self.menus.open(super::mods::missing::MissingMods::new(&world.dir, away));
                    }
                    // The newer-version prompt as it looks, whatever the world's version.
                    _ => self.menus.open(prompts::BackupConfirm::downgrade(world, crate::update::Version(9, 9, 9))),
                }
            }
            _ => {}
        }
    }

    /// Mouse position and screen size in UI pixels.
    fn ui_cursor(&self) -> ((f32, f32), gui::Size) {
        let (w, h) = self.shell.renderer.size();
        let scale = self.ui_scale();
        ((self.cursor_px.0 / scale, self.cursor_px.1 / scale), (w as f32 / scale, h as f32 / scale))
    }

    /// Runs `f` on the screens with the title as their host.
    fn with_menus<T>(&mut self, f: impl FnOnce(&mut gui::Stack<Title>, &mut Title, gui::Size) -> T) -> T {
        let mut stack = std::mem::take(&mut self.menus);
        let (_, size) = self.ui_cursor();
        let out = f(&mut stack, self, size);
        self.menus = stack;
        // The title menu stays at the bottom; nothing closes it.
        if !self.menus.is_open() {
            self.menus.open(home::Home);
        }
        out
    }

    /// Controller buttons: menu navigation.
    fn poll_pads(&mut self) -> Option<Action> {
        let mut navs = Vec::new();
        if let Some(gilrs) = self.shell.gilrs.as_mut() {
            while let Some(event) = gilrs.next_event() {
                if let gilrs::EventType::ButtonPressed(button, _) = event.event {
                    navs.extend(Nav::from_pad(button));
                }
            }
        }
        let mut out = None;
        for nav in navs {
            out = out.or(self.with_menus(|stack, title, size| stack.nav(title, nav, size)));
        }
        out
    }

    /// The LAN connection was lost: say so over the Multiplayer screen.
    /// v1.11 Track 2: Java's `DisconnectedScreen`: "Connection Lost" once
    /// in the game, "Failed to connect to the server" when refused while
    /// joining, and the reason line by line (a ban's reason is on its own
    /// line).
    pub fn connection_error(&mut self, reason: String, joined: bool) {
        self.show_multiplayer();
        // Java's `DisconnectedScreen` (`disconnect.lost`, `gui.toMenu`).
        let title = if joined { "Connection Lost" } else { "Failed to connect to the server" };
        self.menus.open(Notice::new(title, reason.lines().map(str::to_string).collect()).button("Back to Server List"));
    }

    /// v1.13 Track 11: the server's mods and this game's don't go together.
    pub fn mods_differ(&mut self, found: &Mismatch) {
        self.show_multiplayer();
        self.menus.open(mods_differ::ModsDiffer::new(found));
    }

    pub fn show_multiplayer(&mut self) {
        self.reset();
        let screen = multiplayer::Multiplayer::new(self);
        self.menus.open(screen);
    }

    /// `--join`: connect straight away, from the Multiplayer screen.
    pub fn connect_address(&mut self, address: String, profile: Option<String>) {
        self.show_multiplayer();
        if let Some(profile) = profile {
            self.profile = profile;
        }
        self.address = address.clone();
        let step = multiplayer::connect(self, address);
        self.menus.run(step);
    }

    pub fn into_shell(self) -> Shell {
        self.shell
    }

    pub fn graphics_error(&self) -> Option<&str> {
        self.shell.renderer.graphics_error()
    }

    /// For how soon the next frame is needed: scripted runs never wait.
    pub fn scene(&self) -> super::pacing::Scene {
        let scripted = self.shell.settings_path.is_none() || self.screenshot.is_some() || self.benchmark.is_some();
        if scripted { super::pacing::Scene::Live } else { super::pacing::Scene::Title }
    }

    /// The last frame had no window to go to (minimised or covered).
    pub fn hidden(&self) -> bool {
        self.shell.renderer.hidden()
    }

    pub fn request_redraw(&self) {
        self.shell.renderer.window.request_redraw();
    }

    /// Writes `options.txt`, logging and returning what went wrong.
    pub fn save_settings(&self) -> Result<(), String> {
        let Some(path) = &self.shell.settings_path else { return Ok(()) };
        super::settings::save_or_report(&self.shell.session_options.persistent(self.shell.settings), path)
    }

    pub fn event(&mut self, event: WindowEvent) -> Option<Action> {
        // A benchmark ignores input, as in a world.
        if self.benchmark.is_some()
            && matches!(
                event,
                WindowEvent::KeyboardInput { .. }
                    | WindowEvent::MouseInput { .. }
                    | WindowEvent::MouseWheel { .. }
                    | WindowEvent::CursorMoved { .. }
                    | WindowEvent::ModifiersChanged(_)
            )
        {
            return None;
        }
        match event {
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::DroppedFile(path) => self.dropped.push(path),
            WindowEvent::Resized(size) => self.shell.renderer.resize(size.width, size.height),
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_px = (position.x as f32, position.y as f32);
                let (pos, _) = self.ui_cursor();
                self.with_menus(|stack, title, size| stack.mouse_moved(title, pos, size));
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let pressed = state == ElementState::Pressed;
                if pressed && self.global_key(Input::Mouse(button)) {
                    return None;
                }
                return self.with_menus(|stack, title, size| stack.mouse_button(title, button, pressed, size));
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => (p.y / 30.0) as f32,
                };
                self.with_menus(|stack, title, size| stack.wheel(title, (0.0, lines), size));
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key
                    && event.state == ElementState::Pressed
                    && !event.repeat
                    && self.global_key(Input::Key(code))
                {
                    return None;
                }
                let key = Key::from_event(&event, self.modifiers)?;
                return self.with_menus(|stack, title, size| stack.key(title, &key, size));
            }
            WindowEvent::RedrawRequested => {
                if self.benchmark.is_some() {
                    return self.benchmark_frame().then_some(Action::Quit);
                }
                if let Some(action) = self.poll_pads() {
                    return Some(action);
                }
                if !self.dropped.is_empty() {
                    let files = std::mem::take(&mut self.dropped);
                    if let Some(action) = self.with_menus(|stack, title, size| stack.dropped(title, files, size)) {
                        return Some(action);
                    }
                }
                if let Some(action) = self.with_menus(|stack, title, size| stack.tick(title, size)) {
                    return Some(action);
                }
                self.shell.updates.poll(self.shell.settings.skip_update);
                if self.shell.updates.auto && matches!(self.shell.updates.state, State::Available(_)) {
                    self.shell.updates.start(&self.saves_dir);
                }
                if matches!(self.shell.updates.state, State::Ready(..)) && self.shell.updates.launch() {
                    return Some(Action::Quit);
                }
                self.frame();
                return self.screenshot_done().then_some(Action::Quit);
            }
            _ => {}
        }
        None
    }

    /// v1.14 Track 9: `Minecraft.handleGlobalKeyPress`: the fullscreen and
    /// screenshot keys, before any screen but one waiting for a key.
    fn global_key(&mut self, input: Input) -> bool {
        let keys = self.shell.settings.keys;
        if self.menus.captures_key() {
            false
        } else if keys.is(KeyAction::Fullscreen, input) {
            let settings = &mut self.shell.settings;
            settings.fullscreen = settings.fullscreen.toggled(&self.shell.renderer.window);
            OptionsHost::apply_fullscreen(self);
            if let Err(e) = self.save_settings() {
                TitleHost::toast(self, "Couldn't save options", &e);
            }
            true
        } else if keys.is(KeyAction::Screenshot, input) {
            self.shots.take(&mut self.shell.renderer);
            true
        } else {
            false
        }
    }

    /// The title has no chat, so a toast names the finished screenshot.
    fn poll_shots(&mut self) {
        let options = self.shell.settings_path.clone();
        for result in self.shots.frame(&mut self.shell.renderer, options.as_deref()) {
            match result {
                Ok(path) => {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    TitleHost::toast(self, "Saved screenshot", &name);
                }
                Err(reason) => TitleHost::toast(self, "Couldn't save screenshot", &reason),
            }
        }
    }

    /// Physical pixels per UI pixel: the GUI Scale option, as in a world.
    fn ui_scale(&self) -> f32 {
        let (w, h) = self.shell.renderer.size();
        Ui::gui_scale(w as f32, h as f32, self.shell.settings.gui_scale)
    }

    fn build_ui(&self) -> Vec<crate::render::ui::UiVertex> {
        let (w, h) = self.shell.renderer.size();
        let mut ui = Ui::with_scale(w as f32, h as f32, self.ui_scale());
        self.menus.draw(self, &mut ui);
        if let Some(toast) = &self.toast {
            toast.draw(&mut ui, Instant::now());
        }
        // v1.10 Track 2: the loading overlay over everything.
        if let Some(opacity) = self.shell.loading.and_then(|o| o.opacity(Instant::now())) {
            super::loading::draw(&mut ui, opacity, self.shell.settings.monochrome_logo);
        }
        ui.verts
    }

    /// A title benchmark frame; true once the report is written.
    fn benchmark_frame(&mut self) -> bool {
        let Some(mut run) = self.benchmark.take() else { return false };
        self.frame();
        if let Some(screen) = run.frame(&mut self.shell.renderer) {
            self.reset();
            match screen {
                "title" => {}
                "select" | "create" | "multiplayer" | "direct" => self.open_menu(screen, None, None),
                _ => super::options::open_screens(&mut self.menus, screen),
            }
        }
        let done = run.done();
        if done {
            run.finish(&mut self.shell.renderer, &self.shell.settings);
        }
        self.benchmark = Some(run);
        done
    }

    fn screenshot_done(&mut self) -> bool {
        let Some(path) = &self.screenshot else { return false };
        // A capture shows the panorama, so it waits for the faces.
        if self.panorama.is_some() {
            return false;
        }
        self.frames += 1;
        match self.frames {
            3 => self.shell.renderer.request_capture(path.clone()),
            4.. => return self.shell.renderer.capture_saved(),
            _ => {}
        }
        false
    }

    /// Java blurs the panorama by Menu Background Blur under every screen
    /// that blurs but the title menu itself (`TitleScreen` draws it sharp).
    fn blur(&self) -> u32 {
        if self.menus.depth() > 1 && self.menus.blurs() { self.shell.settings.menu_blur } else { 0 }
    }

    /// Draws the panorama (or, until it loads, a slowly turning sky) behind
    /// the menus.
    fn frame(&mut self) {
        let now = Instant::now();
        let seconds = (now - self.last_frame).as_secs_f32().min(1.0);
        self.last_frame = now;
        // v1.8 Track 4: with no level, textures tick 20 times a second.
        self.shell.renderer.set_texture_tick(Some(crate::render::TEXTURE_TICK));
        self.poll_panorama();
        self.poll_shots();
        self.icons.get_mut().begin_frame();
        let ui = self.build_ui();
        for (rect, pixels) in std::mem::take(&mut self.icons.get_mut().uploads) {
            self.shell.renderer.upload_ui_image(rect, &pixels);
        }
        if self.shell.renderer.panorama_loaded() {
            let mut spin = f32::from_bits(SPIN.load(Ordering::Relaxed));
            // Captures hold the panorama still, so two builds compare.
            if self.screenshot.is_none() {
                spin = voxelcraft::title::panorama::advance(spin, seconds, self.shell.settings.panorama_speed);
                SPIN.store(spin.to_bits(), Ordering::Relaxed);
            }
            let blur = self.blur();
            self.shell.renderer.render_title(panorama::View { spin, blur }, &ui);
            return;
        }
        let t = self.started.elapsed().as_secs_f32();
        let sky = super::sky_state(0.12);
        let yaw = t * 0.02;
        let forward = Vec3::new(yaw.cos(), 0.18, yaw.sin()).normalize();
        let params = FrameParams {
            viewer: crate::entity::PlayerId::HOST,
            mob_counts: [0; 2],
            flat: false,
            camera: DVec3::new(0.0, 90.0, 0.0),
            coverage: Default::default(),
            forward,
            view_effect: glam::Mat4::IDENTITY,
            fov_y: 70f32.to_radians(),
            sky_color: sky.horizon.map(|c| c as f64),
            fog_color: sky.horizon,
            fog_start: 200.0,
            fog_end: 400.0,
            fog_render: [400.0, 400.0],
            sky_end: 400.0,
            cloud_end: 400.0,
            // The title's Overworld view, from above min y in air.
            sky_occluder: Some([-1.0, -8.0]),
            improved_fog: self.shell.settings.improved_fog,
            sunrise: [0.0; 4],
            sky_light_color: [1.0; 3],
            // The title keeps a cloud layer over its sky (v0.18 Track 8's
            // clouds, white like Java's daytime clouds).
            clouds: Some(crate::render::clouds::CloudParams {
                mode: self.shell.settings.clouds,
                range: self.shell.settings.cloud_range,
                ticks: f64::from(t) * 20.0,
                height: voxelcraft::atmosphere::CLOUD_HEIGHT,
            }),
            cloud_color: [1.0, 1.0, 1.0, 0.8],
            daylight: sky.daylight,
            zenith_color: sky.zenith,
            dimension: crate::world::terrain::Dimension::Overworld,
            enhanced_graphics: self.shell.settings.enhanced_graphics,
            sun_shadows: self.shell.settings.sun_shadows,
            reflections: self.shell.settings.reflections,
            edge_smoothing: self.shell.settings.edge_smoothing,
            effects: self.shell.settings.effects,
            render_scale: f32::from(self.shell.settings.render_scale) / 100.0,
            // The title world needs none of round 2's inputs.
            look: Default::default(),
            entity_shadows: self.shell.settings.entity_shadows,
            sun_dir: sky.sun_dir,
            time: t * 8.0,
            highlight: None,
            hand: None,
            cracks: Vec::new(),
            block_models: Vec::new(),
            signs: Vec::new(),
            ui,
            portrait: None,
            rain: 0.0,
            night_vision: 0.0,
            medium: voxelcraft::atmosphere::Medium::Air,
            darkness: crate::render::Darkness::default(),
            lightmap: crate::render::LightmapInputs::default(),
            // v0.18 Track 2: Java blurs what is behind the title screens
            // (`Screen.extractBlurredBackground`) by Menu Background Blur.
            blur: self.blur(),
            ui_under_blur: 0,
            spectator_effect: None,
        };
        self.shell.renderer.render(&params);
    }
}

#[cfg(test)]
pub(in crate::app) mod tests;
