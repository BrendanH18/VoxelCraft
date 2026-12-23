//! v1.14 Track 9: the keys used with F3 held (Java 26.4.1's
//! `KeyboardHandler.keyPress` and `handleDebugKeys`), the F3 text with the
//! entries a player picks ([`entries`], [`overlay`], [`screen`]), the game
//! mode switcher ([`switcher`]) and the shapes drawn in the world
//! ([`shapes`]). Keys come here before any screen sees them, so F3 works
//! over menus too, except while Key Binds waits for a key.

pub(super) mod entries;
mod facts;
pub(super) mod overlay;
mod recreate;
mod screen;
mod shapes;
mod switcher;
#[cfg(test)]
mod tests;

use std::path::Path;

use winit::event::ElementState;
use winit::keyboard::KeyCode;

use super::Game;
use super::gui::{Clipboard, Screen, Size, Step, SystemClipboard, Widget};
use super::keys::{Action, Input};
use super::lan::debug_line;
use crate::render::ui::{Ui, WHITE};
use entries::{Entries, Entry};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::rules::GameMode;
use voxelcraft::text::{ClickEvent, EMPTY, Style, Text};

pub(super) use screen::DebugOptions;
pub(super) use shapes::looking;

/// The keyboard player's debug keys and screen.
#[derive(Default)]
pub(super) struct Debug {
    pub entries: Entries,
    /// The debug modifier's key is down, whatever screen is open.
    modifier: bool,
    /// `usedDebugKeyAsModifier`: a debug key was used while it was down, so
    /// letting it go doesn't toggle the text.
    used: bool,
    /// `MultiPlayerGameMode`: the mode now and the one before it.
    mode: Option<GameMode>,
    previous_mode: Option<GameMode>,
    switcher: Option<switcher::Switcher>,
    /// Which column each group of the text was in last frame.
    pub columns: std::cell::RefCell<overlay::Columns>,
    /// The shapes drawn in the world, kept for their room.
    lines: crate::render::debug_lines::Lines,
    /// What the text reads twice a second.
    kept: std::cell::RefCell<facts::Kept>,
}

impl Debug {
    /// `previous` is the mode the player was in before, from the save.
    pub fn new(options: Option<&Path>, previous: Option<GameMode>) -> Self {
        let path = options.and_then(|o| o.parent()?.parent()).map(|data| data.join("debug-profile.json"));
        Self { entries: Entries::load(path), previous_mode: previous, ..Self::default() }
    }

    /// `ServerPlayerGameMode.getPreviousGameModeForPlayer`, for the save.
    pub fn previous_mode(&self) -> Option<GameMode> {
        self.previous_mode
    }

    /// The window lost the keyboard: nothing is held any more.
    pub fn let_go(&mut self) {
        self.modifier = false;
        self.used = false;
    }

    pub fn switching(&self) -> bool {
        self.switcher.is_some()
    }

    /// Keeps the previous game mode, whichever way the mode changed.
    fn note_mode(&mut self, mode: GameMode) {
        if self.mode != Some(mode) {
            self.previous_mode = self.mode.or(self.previous_mode);
            self.mode = Some(mode);
        }
    }
}

/// The game paused by F3+Esc: `PauseScreen` without its menu.
struct Paused;

impl Screen<Game> for Paused {
    type Id = ();

    fn title(&self, _: &Game) -> String {
        "Game Paused".into()
    }

    fn widgets(&self, _: &Game, _: Size) -> Vec<Widget<()>> {
        Vec::new()
    }

    fn activate(&mut self, _: &mut Game, (): ()) -> Step<Game> {
        Step::Stay
    }

    fn title_y(&self, _: Size, _: f32) -> f32 {
        10.0
    }

    /// The world shows as it was: no shade and no blur.
    fn background(&self, _: &Game, _: &mut Ui, _: Size) {}

    fn blurs(&self) -> bool {
        false
    }
}

fn on_or_off(what: &str, on: bool, words: [&str; 2]) -> String {
    format!("{what}: {}", words[usize::from(!on)])
}

const SHOWN: [&str; 2] = ["shown", "hidden"];

impl Game {
    /// `Minecraft.showOnlyReducedInfo`: the world's rule or the player's
    /// own option.
    pub(super) fn reduced_debug_info(&self) -> bool {
        self.gamerules.bool("reduced_debug_info") || self.settings.reduced_debug_info
    }

    /// Whether a debug entry shows now.
    pub(super) fn debug_shows(&self, entry: Entry) -> bool {
        self.debug.entries.shows(entry, self.show_debug, self.reduced_debug_info())
    }

    /// A key before any screen gets it: the screenshot and fullscreen
    /// keys, then the debug keys. True when it was one of them.
    pub(super) fn debug_key_event(&mut self, code: KeyCode, state: ElementState, repeat: bool) -> bool {
        let input = Input::Key(code);
        match state {
            ElementState::Pressed => self.debug_key_down(input, repeat),
            ElementState::Released => self.debug_key_up(input),
        }
    }

    /// The same for a mouse button, which any of them can be bound to. The
    /// switcher has no use for the others.
    pub(super) fn debug_button_event(&mut self, input: Input, pressed: bool) -> bool {
        if pressed { self.debug_key_down(input, false) } else { self.debug_key_up(input) || self.debug.switching() }
    }

    fn debug_key_down(&mut self, input: Input, repeat: bool) -> bool {
        if self.menu.captures_key() {
            return false;
        }
        if !repeat && self.global_key(input) {
            return true;
        }
        let keys = self.settings.keys;
        let shared = self.debug_keys_shared();
        if !shared && !repeat && keys.is(Action::DebugOverlay, input) {
            self.show_debug = !self.show_debug;
        }
        if self.debug.switching() {
            if !self.switcher_key(input) && self.debug.modifier {
                self.debug_keys(input);
            }
            return true;
        }
        let playing = !self.menu.is_open() && !self.console.open && !self.inventory_open && !self.death.is_open();
        let done = if self.debug.modifier && input == Input::Key(KeyCode::Escape) && playing {
            self.pause_without_menu();
            true
        } else {
            self.debug.modifier && self.debug_keys(input)
        };
        self.debug.used |= done && shared;
        if keys.is(Action::DebugModifier, input) {
            self.debug.modifier = !done;
        }
        done
    }

    fn debug_key_up(&mut self, input: Input) -> bool {
        if !self.settings.keys.is(Action::DebugModifier, input) {
            return false;
        }
        let held = std::mem::take(&mut self.debug.modifier);
        if self.switcher_let_go() {
            self.debug.used = false;
            return true;
        }
        if self.debug_keys_shared() && held && !std::mem::take(&mut self.debug.used) {
            self.show_debug = !self.show_debug;
        }
        false
    }

    /// `Minecraft.handleGlobalKeyPress`: keys that work on every screen,
    /// though not with the debug modifier held. Also mouse buttons.
    pub(super) fn global_key(&mut self, input: Input) -> bool {
        if self.debug.modifier {
            return false;
        }
        let keys = self.settings.keys;
        if keys.is(Action::Fullscreen, input) {
            self.press(Action::Fullscreen);
            true
        } else if keys.is(Action::Screenshot, input) {
            self.shots.take(&mut self.renderer);
            true
        } else {
            false
        }
    }

    /// `Minecraft.pauseGame(true)`: a solo game stops without the menu
    /// over it. A shared one can't pause, and gets the menu.
    fn pause_without_menu(&mut self) {
        if self.agents.host.is_some() || self.lan.host.is_some() || self.lan.client.is_some() {
            self.open_menu();
        } else {
            self.open_menu_screen(Paused);
        }
    }

    fn debug_say(&mut self, message: impl Into<Text>) {
        let message = message.into();
        let mut line = debug_line("");
        for span in message.spans() {
            line.push(span.text, span.style);
        }
        self.chat_line(line);
    }

    /// `KeyboardHandler.handleDebugKeys`: every debug key bound to
    /// `input`, with the modifier held. True if one of them did something.
    fn debug_keys(&mut self, input: Input) -> bool {
        let bindings = self.settings.keys;
        let mut done = false;
        for action in bindings.actions(input).filter(|a| a.with_modifier()) {
            done |= self.debug_key(action);
        }
        done
    }

    fn debug_key(&mut self, action: Action) -> bool {
        let reduced = self.reduced_debug_info();
        match action {
            Action::ReloadChunks => {
                self.world.remesh_all();
                self.debug_say("Reloading all chunks");
            }
            Action::ShowHitboxes | Action::ShowChunkBorders if reduced => return false,
            Action::ShowHitboxes => {
                let on = self.debug.entries.toggle(Entry::HITBOXES, self.show_debug);
                self.debug_say(on_or_off("Hitboxes", on, SHOWN));
            }
            Action::ShowChunkBorders => {
                let on = self.debug.entries.toggle(Entry::CHUNK_BORDERS, self.show_debug);
                self.debug_say(on_or_off("Chunk borders", on, SHOWN));
            }
            Action::ClearChat => self.console.clear_lines(),
            Action::AdvancedTooltips => {
                self.settings.advanced_tooltips = !self.settings.advanced_tooltips;
                self.debug_say(on_or_off("Advanced tooltips", self.settings.advanced_tooltips, SHOWN));
                self.save_settings_or_show();
            }
            Action::CopyData => {
                if !reduced {
                    self.copy_recreate_command();
                }
            }
            Action::CopyLocation if reduced => return false,
            Action::CopyLocation => {
                let command = self.location_command();
                SystemClipboard.set(&command);
                self.debug_say("Copied location to clipboard");
            }
            Action::CycleSpectator => self.cycle_spectator(),
            Action::SwitchGameMode => return self.open_switcher(),
            Action::DebugOptions => self.toggle_debug_options(),
            Action::FocusPause => {
                self.settings.pause_on_lost_focus = !self.settings.pause_on_lost_focus;
                let on = self.settings.pause_on_lost_focus;
                self.save_settings_or_show();
                self.debug_say(on_or_off("Pause on lost focus", on, ["enabled", "disabled"]));
            }
            Action::DumpTextures => self.dump_textures(),
            Action::ReloadPacks => {
                self.debug_say("Reloaded resource packs");
                self.reload_resource_packs();
            }
            Action::DumpVersion => self.tell_version(),
            _ => return false,
        }
        true
    }

    /// Whether this player may change game mode: Java's
    /// `GameModeCommand.PERMISSION_CHECK`.
    fn may_switch_mode(&self) -> bool {
        self.own_level() >= PermissionLevel::Gamemasters
    }

    /// `ServerboundChangeGameModePacket`: the host's own server or the
    /// guest's changes it, as `/gamemode` would, and says so.
    fn ask_for_mode(&mut self, mode: GameMode) {
        self.debug.note_mode(self.session.mode);
        self.execute_line(&format!("/gamemode {}", mode.name()));
        self.debug.note_mode(self.session.mode);
    }

    /// F3+N: into Spectator, and back to the mode before it.
    fn cycle_spectator(&mut self) {
        self.debug.note_mode(self.session.mode);
        if !self.may_switch_mode() {
            self.debug_say("Unable to switch game mode; no permission");
        } else if self.session.mode != GameMode::Spectator {
            self.ask_for_mode(GameMode::Spectator);
        } else {
            self.ask_for_mode(self.debug.previous_mode.unwrap_or(GameMode::Creative));
        }
    }

    /// F3+C: the command that brings a player to this place and view.
    fn location_command(&self) -> String {
        let player = &self.session.player;
        let (yaw, pitch) = voxelcraft::agent::command::java_rotation(player.yaw, player.pitch);
        let p = player.pos;
        let numbers = [p.x, p.y, p.z, yaw, pitch].map(|v| facts::fixed(v, 2)).join(" ");
        format!("/execute in {} run tp @s {numbers}", voxelcraft::commands::parse::dimension_id(self.dimension))
    }

    /// F3+F6: opens the Debug Options screen, or closes it.
    fn toggle_debug_options(&mut self) {
        if self.menu.top_is_debug_options() {
            self.with_menu(|stack, _, _| stack.close());
            return;
        }
        self.debug.switcher = None;
        // Java's screens that Escape doesn't close stay (`canInterruptWithAnotherScreen`).
        if self.death.is_open() || self.credits.is_some() {
            return;
        }
        if self.console.open {
            self.console.clear_suggestions();
            self.console.leave(true, self.settings.chat.drafts);
            self.console.open = false;
            self.console.scroll = 0;
            self.console.new_since_scroll = false;
        }
        self.open_menu_screen(DebugOptions::default());
    }

    /// `Minecraft.reloadResourcePacks`, with its overlay.
    fn reload_resource_packs(&mut self) {
        self.packs.repo.reload();
        if self.renderer.get_mut().is_some() && self.packs.apply(&mut self.renderer, &mut self.audio) {
            self.world.remesh_all();
        }
        self.loading = Some(super::loading::Overlay::new(std::time::Instant::now()));
    }

    /// F3+S: the textures the game keeps changing or put together itself,
    /// as PNGs in `screenshots/debug`.
    fn dump_textures(&mut self) {
        let Some(folder) = super::screenshots::folder(self.settings_path.as_deref()).map(|f| f.join("debug")) else {
            return;
        };
        self.shots.dump_textures(&mut self.renderer, folder.clone());
        let style = Style::default().with_underlined(true).with_click(ClickEvent::OpenFile(folder));
        let path = Text::styled("screenshots/debug", style);
        self.debug_say(Text::translate("Saved dynamic textures to %s", &[path], &EMPTY));
    }

    /// F3+V: `KeyboardHandler`'s `VersionCommand.dumpVersion` lines.
    fn tell_version(&mut self) {
        self.debug_say("Client version info:");
        let protocol = voxelcraft::lan::PROTOCOL;
        let resource = voxelcraft::resource_pack::meta::FORMAT;
        let data = voxelcraft::datapack::format::DATA_PACK_FORMAT;
        for line in [
            format!("id = {}", env!("CARGO_PKG_VERSION")),
            format!("name = VoxelCraft {}", env!("CARGO_PKG_VERSION")),
            format!("protocol = {protocol} ({protocol:#x})"),
            format!("pack_resource = {resource}"),
            format!("pack_data = {data}"),
        ] {
            self.chat_line(line);
        }
    }

    /// Once a frame, for the mode F3+N and the switcher go back to.
    pub(super) fn debug_frame(&mut self) {
        self.debug.note_mode(self.session.mode);
        self.switcher_frame();
    }

    /// The debug text and the switcher, over the HUD.
    pub(super) fn debug_overlay_ui(&self, ui: &mut Ui) {
        if self.show_hud || self.menu.is_open() {
            self.debug_ui(ui);
        }
    }

    pub(super) fn switcher_ui(&self, ui: &mut Ui) {
        if let Some(switcher) = &self.debug.switcher {
            let key = self.settings.keys.get(Action::SwitchGameMode).display();
            switcher.draw(ui, &key, self.dial_of(&self.session.player));
        }
    }
}

/// `text` in the middle of the row at `y`.
fn centred(ui: &mut Ui, y: f32, text: &str) {
    let x = ((ui.size().0 - Ui::text_width(text)) / 2.0).floor();
    ui.text(x, y, text, WHITE);
}
