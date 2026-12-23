//! The pause menu and Open to LAN screen, on the shared menu toolkit
//! ([`gui`](super::gui)), and the game's side of the Options screens.
//! Escape opens the pause menu (the game stops simulating while it's up).

use winit::event::{KeyEvent, MouseButton};

use super::advancements::Advancements;
use super::gui::{self, Key, Nav, Screen, Size, Stack, Step, Widget};
use super::options::{self, OptionsHost};
use super::settings::Settings;
use super::statistics::{Statistics, Tab};
use super::{Game, GameMode};
use crate::render::ui::Ui;
use crate::simulation::difficulty::Difficulty;

/// What the menus ask the app to do beyond the game itself.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum MenuAction {
    Quit,
    /// v1.0 R17: close the game (Quit Anyway after options failed to save).
    QuitGame,
}

impl gui::Host for Game {
    type Out = MenuAction;

    fn click(&mut self) {
        self.audio.ui_click();
    }
}

impl OptionsHost for Game {
    fn effects_supported(&self) -> bool {
        self.renderer.effects_supported
    }
    fn sun_supported(&self) -> bool {
        self.renderer.sun_supported
    }

    fn settings(&self) -> &Settings {
        &self.settings
    }

    /// v1.8 Track 4: Java's `SystemToast.onPackCopyFailure` over a world.
    fn system_toast(&mut self, title: &str, message: &str) {
        self.system_toast = Some(gui::SystemToast::new(title, message, std::time::Instant::now()));
    }

    fn settings_mut(&mut self) -> &mut Settings {
        &mut self.settings
    }

    fn apply_settings(&mut self) {
        Game::apply_settings(self);
    }

    fn save_settings(&self) -> Result<(), String> {
        Game::save_settings(self)
    }

    fn apply_fullscreen(&mut self) {
        self.settings.fullscreen.apply(&self.renderer.window);
    }

    fn window_size(&self) -> Option<(u32, u32)> {
        Some(self.renderer.size())
    }

    fn sound_devices(&self) -> Vec<String> {
        self.audio.devices()
    }

    fn skins_dir(&self) -> Option<std::path::PathBuf> {
        self.settings_path.as_deref().and_then(super::skins::folder)
    }

    fn session_skin(&self) -> Option<String> {
        self.skins.local.session_name()
    }

    fn resource_packs(&self) -> Option<voxelcraft::resource_pack::Repository> {
        Some(self.packs.repo.clone())
    }

    fn commit_resource_packs(
        &mut self,
        repo: voxelcraft::resource_pack::Repository,
        model: &voxelcraft::resource_pack::SelectionModel,
    ) {
        if self.packs.commit(repo, model, &mut self.settings) {
            if self.packs.apply(&mut self.renderer, &mut self.audio) {
                // v1.7 Track 3: the chunks drawn with the old models.
                self.world.remesh_all();
            }
            // v1.10 Track 2: `reloadResourcePacks`' overlay, fading out
            // over the new textures.
            self.loading = Some(super::loading::Overlay::new(std::time::Instant::now()));
        }
    }

    fn set_language(&mut self, code: &str) -> Option<String> {
        self.settings.lang = voxelcraft::resource_pack::lang::Code::new(code);
        voxelcraft::resource_pack::lang::set_selected(code);
        // `Minecraft.reloadResourcePacks`, with its overlay (v1.10 Track 2).
        if self.packs.apply(&mut self.renderer, &mut self.audio) {
            self.world.remesh_all();
        }
        self.loading = Some(super::loading::Overlay::new(std::time::Instant::now()));
        self.packs.empty_language.clone()
    }

    fn upload_ui_image(&mut self, rect: crate::render::ui::ImageRect, rgba: &[u8]) {
        self.renderer.upload_ui_image(rect, rgba);
    }

    fn open_folder(&mut self, path: &std::path::Path) {
        crate::update::install::open_url(&path.to_string_lossy());
    }

    fn installed_mods(&self) -> std::sync::Arc<voxelcraft::mods::Installed> {
        self.mods.installed.clone()
    }

    fn skin_chosen(&mut self, seat: Option<usize>) {
        self.skins.reread(seat);
    }

    fn mod_keys(&self) -> std::sync::Arc<[super::mods::keys::ModKey]> {
        self.mods.keys.list().clone()
    }

    fn difficulty(&self) -> Option<options::WorldDifficulty> {
        // A LAN client's difficulty is the host's: nothing here would change it.
        if self.lan.client.is_some() {
            return None;
        }
        Some(options::WorldDifficulty {
            level: self.difficulty,
            hardcore: self.hardcore,
            locked: self.difficulty_locked,
        })
    }

    fn lock_difficulty(&mut self) {
        self.difficulty_locked = true;
    }

    fn personal_game_mode(&self) -> Option<GameMode> {
        self.lan.client.is_none().then_some(self.session.mode)
    }

    fn set_personal_game_mode(&mut self, mode: GameMode) {
        if !self.hardcore && self.lan.client.is_none() && mode != self.session.mode {
            self.set_mode(mode);
        }
    }

    fn game_rules(&self) -> Option<voxelcraft::rules::GameRules> {
        self.lan.client.is_none().then(|| self.gamerules.clone())
    }

    fn set_game_rules(&mut self, rules: voxelcraft::rules::GameRules) {
        if self.hardcore || self.lan.client.is_some() {
            return;
        }
        self.gamerules = rules;
        // As `/gamerule` does for the rule the world keeps a copy of.
        self.world.set_tile_drops(self.gamerules.bool("block_drops"));
    }

    fn allow_commands(&self) -> Option<bool> {
        self.lan.client.is_none().then_some(self.allow_commands)
    }

    fn set_allow_commands(&mut self, allow: bool) {
        // In Hardcore only an operator may change it, so it can only go off.
        if self.lan.client.is_none() && (!self.hardcore || !allow) {
            Game::set_allow_commands(self, allow);
        }
    }

    fn default_game_mode(&self) -> Option<GameMode> {
        self.lan.client.is_none().then_some(self.default_mode)
    }

    fn set_default_game_mode(&mut self, mode: GameMode) {
        if !self.hardcore && self.lan.client.is_none() {
            self.set_default_mode(mode, false);
        }
    }

    fn set_difficulty(&mut self, level: Difficulty) {
        if self.hardcore || self.difficulty_locked {
            return;
        }
        self.difficulty = level;
        if self.difficulty == Difficulty::Peaceful {
            self.mobs.entities.despawn_hostiles();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum PauseId {
    Resume,
    Advancements,
    Statistics,
    Options,
    WorldOptions,
    Lan,
    Quit,
    /// v1.8 Track 7: the data packs' dialog (`addCustomDialogButtons`).
    Custom,
}

/// Java's Game Menu, without the feedback buttons VoxelCraft has no
/// screens for. Options and World Options share a
/// row as in Java 26.3 (v1.0 final F6); Open to LAN keeps its own row, since
/// World Options has no Multiplayer section.
pub(super) struct Pause;

impl Screen<Game> for Pause {
    type Id = PauseId;

    fn title(&self, _: &Game) -> String {
        "Game Menu".into()
    }

    fn widgets(&self, game: &Game, size: Size) -> Vec<Widget<PauseId>> {
        let z = [0.0; 4];
        let lan = match (&game.lan.host, &game.lan.client) {
            (Some(host), _) => format!("LAN Port: {}", host.address.port()),
            (_, Some(_)) => "Connected to LAN".into(),
            _ => "Open to LAN".into(),
        };
        let mut rows = vec![
            vec![Widget::button(PauseId::Resume, z, "Back to Game").primary()],
            vec![
                Widget::button(PauseId::Advancements, z, "Advancements"),
                Widget::button(PauseId::Statistics, z, "Statistics"),
            ],
        ];
        // v1.8 Track 7: `PauseScreen.getCustomAdditions`' button, above
        // Options (this game has no server links).
        if let Some(d) = game.dialogs.registry.pause_addition(false) {
            let label = super::dialogs::styled::text(d.external_title());
            let tip = voxelcraft::dialog::text::tr("menu.custom_options.tooltip");
            rows.push(vec![Widget::button(PauseId::Custom, z, label).tooltip(tip)]);
        }
        rows.extend([
            vec![
                Widget::button(PauseId::Options, z, "Options..."),
                Widget::button(PauseId::WorldOptions, z, "World Options..."),
            ],
            vec![Widget::button(PauseId::Lan, z, lan)],
            vec![Widget::button(PauseId::Quit, z, "Save and Quit to Title")],
        ]);
        gui::centred_rows(rows, 204.0, size)
    }

    fn activate(&mut self, game: &mut Game, id: PauseId) -> Step<Game> {
        match id {
            PauseId::Resume => Step::Close,
            PauseId::Advancements => Step::push(Advancements::new(&game.session.advancements, None)),
            PauseId::Statistics => Step::push(Statistics::new(game)),
            PauseId::Options => Step::push(options::Options),
            PauseId::WorldOptions => Step::push(options::WorldOptions::new(game)),
            PauseId::Lan if game.lan.host.is_none() && game.lan.client.is_none() => Step::push(OpenLan),
            PauseId::Lan => {
                game.show_popup("World is already connected to LAN");
                Step::Stay
            }
            PauseId::Quit => Step::Out(MenuAction::Quit),
            PauseId::Custom => match game.dialogs.registry.pause_addition(false) {
                Some(d) => Step::push(super::dialogs::DialogScreen::new(d, false)),
                None => Step::Stay,
            },
        }
    }

    fn title_y(&self, _: Size, first: f32) -> f32 {
        first - 20.0
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum LanId {
    Mode,
    Cheats,
    Pvp,
    Start,
    Cancel,
}

pub(super) struct OpenLan;

impl Screen<Game> for OpenLan {
    type Id = LanId;

    fn title(&self, _: &Game) -> String {
        "Open to LAN".into()
    }

    fn widgets(&self, game: &Game, size: Size) -> Vec<Widget<LanId>> {
        let z = [0.0; 4];
        let lan = &game.lan;
        // v1.0 R17d: Java 26.3's Command Access (`updateGuestCommandAccessButton`):
        // the guests' commands, greyed off while the world disallows commands.
        let access = Widget::button(
            LanId::Cheats,
            z,
            format!("Command Access: {}", gui::on_off(lan.cheats && game.allow_commands)),
        );
        let access = if game.allow_commands {
            access.tooltip("Controls whether players that join your world can use commands or not.")
        } else {
            access.enabled(false).tooltip(
                "Cannot change the command access of players joining your world when commands are not allowed.",
            )
        };
        gui::centred_rows(
            vec![
                vec![
                    Widget::button(LanId::Mode, z, format!("Game Mode: {}", super::capitalize(lan.mode.name())))
                        .option(),
                    access.option(),
                ],
                vec![Widget::button(LanId::Pvp, z, format!("PvP: {}", gui::on_off(lan.pvp))).option()],
                vec![
                    Widget::button(LanId::Start, z, "Start LAN World").primary(),
                    Widget::button(LanId::Cancel, z, "Cancel"),
                ],
            ],
            310.0,
            size,
        )
    }

    fn activate(&mut self, game: &mut Game, id: LanId) -> Step<Game> {
        match id {
            LanId::Mode => {
                game.lan.mode = match game.lan.mode {
                    GameMode::Survival => GameMode::Creative,
                    _ => GameMode::Survival,
                }
            }
            LanId::Cheats if game.allow_commands => game.lan.cheats = !game.lan.cheats,
            LanId::Cheats => {}
            LanId::Pvp => game.lan.pvp = !game.lan.pvp,
            LanId::Start => match game.open_lan("0.0.0.0:0".parse().unwrap()) {
                Ok(()) => return Step::Close,
                Err(e) => game.show_popup(&e),
            },
            LanId::Cancel => return Step::Pop,
        }
        Step::Stay
    }

    fn title_y(&self, _: Size, first: f32) -> f32 {
        first - 20.0
    }
}

/// The in-world menus `--open-menu` can start with.
pub(super) const STARTUP_MENUS: [&str; 19] = [
    "pause",
    "lan",
    "options",
    "skin",
    "video",
    "sound",
    "controls",
    "mouse",
    "keybinds",
    "accessibility",
    "chat",
    "language",
    "resourcepacks",
    "mods",
    "mod",
    "world",
    "statistics",
    "statistics_items",
    "statistics_mobs",
];

/// The stack `--open-menu` starts a world with: the pause menu, then
/// Options and the screens above it, as a player reaches them.
pub(super) fn startup_menu(name: Option<&str>) -> Stack<Game> {
    let mut stack = Stack::default();
    if name.is_none_or(|m| !STARTUP_MENUS.contains(&m)) {
        return stack;
    }
    stack.open(Pause);
    match name {
        Some("pause") | None => {}
        Some("lan") => stack.open(OpenLan),
        Some("world") => stack.open(options::WorldOptions::default()),
        Some("statistics") => stack.open(Statistics::default()),
        Some("statistics_items") => stack.open(Statistics::default().at(Tab::Items)),
        Some("statistics_mobs") => stack.open(Statistics::default().at(Tab::Mobs)),
        Some(screen) => options::open_screens(&mut stack, screen),
    }
    stack
}

impl Game {
    /// Mouse position in UI pixels, and the screen size in UI pixels.
    fn menu_view(&self) -> ((f32, f32), Size) {
        let scale = self.ui_scale();
        let (w, h) = self.ui_size();
        ((self.cursor_px.0 / scale, self.cursor_px.1 / scale), (w as f32 / scale, h as f32 / scale))
    }

    /// Runs `f` on the menu stack with the game as its host; resumes play
    /// when it closes the last screen.
    pub(super) fn with_menu<T>(&mut self, f: impl FnOnce(&mut Stack<Game>, &mut Game, Size) -> T) -> T {
        let mut stack = std::mem::take(&mut self.menu);
        let (_, size) = self.menu_view();
        let was_open = stack.is_open();
        let was_out = std::mem::replace(&mut self.dialogs.menu_out, true);
        let out = f(&mut stack, self, size);
        self.menu = stack;
        self.dialogs.menu_out = was_out;
        if !was_out {
            self.settle_dialogs();
        }
        if was_open && !self.menu.is_open() {
            self.resume_from_menu();
        }
        out
    }

    /// Opens the pause menu: frees the mouse and stops every action.
    pub(super) fn open_menu(&mut self) {
        self.open_menu_screen(Pause);
    }

    /// [`Game::open_menu`] with another screen in the pause menu's place.
    pub(super) fn open_menu_screen(&mut self, screen: impl Screen<Game>) {
        if self.inventory_open {
            self.toggle_inventory();
        }
        self.menu.close();
        self.menu.open(screen);
        self.interrupt_console();
        self.clock.advance(std::time::Duration::ZERO, true);
        self.previous_eye = self.session.player.eye();
        self.mobs.entities.snapshot_positions();
        self.world.snapshot_falling_positions();
        self.set_grab(false);
        self.keys.clear();
        self.body.left_held = false;
        self.body.right_held = false;
        self.jump_pressed = false;
        self.body.mine_pressed = false;
        self.body.actions.reset();
        self.session.cancel_mining();
        self.session.cancel_consumption();
        self.release_attack();
    }

    fn resume_from_menu(&mut self) {
        // A hidden/minimized window may not have redrawn while paused. Do
        // not charge that elapsed wall time on resume.
        self.last_frame = std::time::Instant::now();
        self.mouse_after_screen();
    }

    /// A key press while a menu is open.
    pub(super) fn menu_key(&mut self, event: &KeyEvent) -> Option<MenuAction> {
        let key = Key::from_event(event, self.modifiers)?;
        self.with_menu(|stack, game, size| stack.key(game, &key, size))
    }

    /// A mouse button press or release while a menu is open.
    pub(super) fn menu_click(&mut self, button: MouseButton, pressed: bool) -> Option<MenuAction> {
        self.with_menu(|stack, game, size| stack.mouse_button(game, button, pressed, size))
    }

    /// Mouse moved: hover, and a held slider follows it.
    pub(super) fn menu_cursor_moved(&mut self) {
        if !self.menu.is_open() {
            return;
        }
        let (pos, _) = self.menu_view();
        self.with_menu(|stack, game, size| stack.mouse_moved(game, pos, size));
    }

    pub(super) fn menu_wheel(&mut self, lines: (f32, f32)) {
        self.with_menu(|stack, game, size| stack.wheel(game, lines, size));
    }

    /// Once a frame while a menu is open: screens that run on their own
    /// (the Credits roll) advance and can close themselves.
    pub(super) fn menu_tick(&mut self) {
        // v1.7 Track 4 (DEF-05): files dropped on the window go to the
        // screen on top (none without one, as in Java).
        let dropped = std::mem::take(&mut self.dropped);
        if !self.menu.is_open() {
            return;
        }
        if !dropped.is_empty()
            && let Some(action) = self.with_menu(|stack, game, size| stack.dropped(game, dropped, size))
        {
            self.menu_action = Some(action);
            return;
        }
        if let Some(action) = self.with_menu(|stack, game, size| stack.tick(game, size)) {
            self.menu_action = Some(action);
        }
    }

    /// Controller navigation from a controller that hasn't joined as a player.
    pub(super) fn menu_nav(&mut self, nav: Nav) -> Option<MenuAction> {
        if !self.menu.is_open() && self.death.is_open() {
            return self.death_nav(nav);
        }
        self.with_menu(|stack, game, size| stack.nav(game, nav, size))
    }

    /// Pushes the settings to the world, renderer and audio.
    pub(super) fn apply_settings(&mut self) {
        if self.lan.client.is_some() {
            // Keep the negotiated LAN distance within the range the host serves;
            // the player's own setting is restored on leaving (`offline_render_distance`).
            self.settings.render_distance = self.settings.render_distance.clamp(2, super::lan::LAN_VIEW_MAX);
        }
        self.session_options.edited(&self.offline_settings());
        let s = self.settings;
        if self.world.render_distance() != s.render_distance {
            self.world.set_render_distance(s.render_distance);
        }
        self.world.set_simulation_distance(s.simulation_distance);
        if self.renderer.vsync() != s.vsync {
            self.renderer.set_vsync(s.vsync);
        }
        self.renderer.set_brightness(s.brightness);
        self.renderer.set_mipmap_levels(s.mipmap_levels);
        self.audio.set_volumes(|source| s.sound_volume(source));
        self.audio.set_subtitles(s.show_subtitles);
        self.audio.set_notification_time(s.notification_time);
        self.audio.set_directional(s.directional_audio);
        // v1.0 R17b: the sound Device option.
        self.audio.set_device(s.sound_device.name());
    }

    /// v1.0 R17: writes `options.txt` outside the Options screens (F11,
    /// F3+H); a failure shows on screen, as a failed world save does.
    pub(super) fn save_settings_or_show(&mut self) {
        if let Err(reason) = self.save_settings() {
            self.show_popup(&options::save_failed_line(&reason));
        }
    }

    /// v1.0 R17: closing the window when `options.txt` can't be written
    /// opens the pause menu and asks, with the reason.
    pub(super) fn confirm_quit_unsaved(&mut self, reason: String) {
        if !self.menu.is_open() {
            self.open_menu();
        }
        self.menu.open(options::quit_unsaved(reason, |_| Step::Out(MenuAction::QuitGame)));
    }

    /// A negotiated LAN distance is neither a menu edit nor a saved value.
    fn offline_settings(&self) -> Settings {
        let mut settings = self.settings;
        if let Some(distance) = self.lan.offline_render_distance {
            settings.render_distance = distance;
        }
        settings
    }

    /// Writes `options.txt`, logging and returning what went wrong.
    pub(super) fn save_settings(&self) -> Result<(), String> {
        let Some(path) = &self.settings_path else { return Ok(()) };
        let settings = self.session_options.persistent(self.offline_settings());
        super::settings::save_or_report(&settings, path)
    }

    pub(super) fn menu_ui(&self, ui: &mut Ui) {
        self.menu.draw(self, ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_and_lan_rows_are_centred_and_hit_testable() {
        for size in [(640.0, 360.0), (533.0, 300.0), (320.0, 180.0)] {
            let pause = gui::centred_rows(
                vec![
                    vec![Widget::button(0, [0.0; 4], "Back to Game")],
                    vec![Widget::button(1, [0.0; 4], "Options..."), Widget::button(2, [0.0; 4], "Open to LAN")],
                    vec![Widget::button(3, [0.0; 4], "Save and Quit to Title")],
                ],
                204.0,
                size,
            );
            let centre = |r: [f32; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
            assert_eq!(centre(pause[0].rect).0, (size.0 / 2.0).floor());
            assert!(pause[0].rect[1] >= 20.0, "room for the title at {size:?}");
            for (i, w) in pause.iter().enumerate() {
                assert!(w.rect[1] + w.rect[3] <= size.1, "{i} on screen at {size:?}");
                assert_eq!(pause.iter().position(|o| gui::inside(o.rect, centre(w.rect))), Some(i), "{i} overlaps");
                if let gui::Kind::Button(label) = &w.kind {
                    assert!(Ui::text_width(label) <= w.rect[2] - 8.0, "{label} fits");
                }
            }
        }
    }
}
