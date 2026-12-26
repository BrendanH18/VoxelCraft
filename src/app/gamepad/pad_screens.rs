//! v1.5 Track 5: the desktop's advancement and statistics screens in a
//! controller player's own view.
//!
//! Java gives every player at a computer one screen; here each split-screen
//! seat is its own player, so it gets its own stack of the desktop screens
//! ([`super::super::gui::Stack`]), sized to its view and driven by its
//! controller as the desktop's are by a controller that hasn't joined: the
//! D-pad or left stick moves the focus, A presses, B or Start goes back.
//! The screens show that player's own progress and statistics. Done (or B)
//! returns to the pause menu they were opened from, as Java's screens
//! return to their `lastScreen`; opened with Back/Select (the Advancements
//! key), they return to the game.

use super::super::Game;
use super::super::advancements::Advancements;
use super::super::command_block_edit::{CommandBlockEdit, Edited, Editor};
use super::super::dialogs::{DialogScreen, Incoming, Place};
use super::super::gui;
use super::super::menu::MenuAction;
use super::super::options::ChooseSkin;
use super::super::pad_menu::{COMMAND_KEYS, Menu, Nav, PadScreen, pad_keyboard_ui_on};
use super::super::server_admin::Caller;
use super::super::statistics::Statistics;
use super::Pads;
use crate::render::ui::{Ui, WHITE};

/// The desktop screens' meaning of a controller player's menu press.
pub(in crate::app) fn screen_nav(nav: Nav) -> Option<gui::Nav> {
    Some(match nav {
        Nav::Up => gui::Nav::Up,
        Nav::Down => gui::Nav::Down,
        Nav::Left => gui::Nav::Left,
        Nav::Right => gui::Nav::Right,
        Nav::A => gui::Nav::Activate,
        Nav::B | Nav::Start => gui::Nav::Back,
        Nav::X | Nav::Y | Nav::Lb | Nav::Rb => return None,
    })
}

impl Pads {
    /// v1.13 Track 4: a dialog for controller player `name`, or theirs to
    /// close, on the next frame. Whether they are at a controller here.
    pub(in crate::app) fn give_dialog(&mut self, name: &str, incoming: Incoming) -> bool {
        let seat = self.seats.iter_mut().find(|s| s.name == name);
        seat.map(|s| s.dialog = Some(incoming)).is_some()
    }

    /// What waits for the dialog on top of `name`'s screens.
    pub(in crate::app) fn take_dialog(&mut self, name: &str) -> Option<Incoming> {
        self.seats.iter_mut().find(|s| s.name == name)?.dialog.take()
    }
}

impl Game {
    /// v1.13 Track 4: opens the dialogs waiting for controller players, as
    /// [`Game::show_dialog`] does for the host: over play in place of a
    /// container, else over the menu open. A dialog on top takes its
    /// successor itself. The dead see theirs once they have respawned.
    fn open_pad_dialog(&mut self, i: usize) {
        let seat = &self.pads.seats[i];
        let screens = matches!(seat.menu, Some(Menu::Screens | Menu::Keys { .. }));
        if seat.dialog.is_none()
            || (screens && seat.screens.top_is_dialog())
            || matches!(seat.menu, Some(Menu::Death { .. }))
        {
            return;
        }
        let name = seat.name.clone();
        if self.agents.players.get(&name).is_none_or(|b| b.agent.session.vitals.is_dead()) {
            return;
        }
        // With no dialog to close, nothing does.
        let Some(Incoming::Show(dialog)) = self.pads.seats[i].dialog.take() else { return };
        if matches!(self.pads.seats[i].menu, Some(Menu::Items { .. } | Menu::Rename { .. })) {
            self.close_pad_menu(&name);
            self.pads.forget_menu(&name);
        }
        let seat = &mut self.pads.seats[i];
        let place = Place { over_game: seat.menu.is_none(), seat: Some(name.into()) };
        if !screens {
            let back = seat.menu;
            seat.screens.close();
            seat.screens.show_focus();
            seat.open(Menu::Screens);
            seat.screens_back = back;
        } else {
            seat.menu = Some(Menu::Screens);
        }
        seat.screens.open(DialogScreen::new(dialog, place));
    }

    /// v1.13 Track 4: a command run as controller player `name`, from a
    /// dialog, with its feedback in the chat they share.
    pub(in crate::app) fn run_pad_command(&mut self, name: &str, line: &str) {
        let Some(id) = self.agents.players.get(name).map(|b| b.id) else { return };
        // v1.13 Track 7: unless a mod refuses it.
        if !self.command_typed(Some(name), line) {
            return;
        }
        let level = self.player_level(name);
        let lines = if !level.allows(line) {
            voxelcraft::agent::unknown_command(line).map(Into::into).into()
        } else if let Some(lines) = self.help_command(level, Caller::Guest(name), line) {
            lines
        } else if let Some(lines) = self.admin_command(Caller::Guest(name), line) {
            lines
        } else {
            let reply = self.run_server_command(Some(name), level, line);
            let told = self.gamerules.bool("send_command_feedback");
            let errors = reply.error_texts();
            reply.feedback_texts().into_iter().filter(|_| told).chain(errors).collect()
        };
        for line in lines {
            self.send_chat_to(id, line);
        }
        // pad_nav drains administrative effects after restoring any
        // level held aside while this player was using their screen.
        self.apply_command_outputs();
    }

    /// Opens `screen` in controller player `name`'s view, over their pause
    /// menu if it's open. Closed with the death screen, or while dead.
    pub(in crate::app) fn open_pad_screen(&mut self, name: &str, screen: PadScreen) {
        let Some(i) = self.pads.seats.iter().position(|s| s.name == name) else { return };
        let dead = self.agents.players.get(name).is_none_or(|b| b.agent.session.vitals.is_dead());
        if dead || self.pads.seats[i].menu.is_some_and(|m| !matches!(m, Menu::Pause { .. })) {
            return;
        }
        let back = self.pads.seats[i].menu;
        let mut stack = std::mem::take(&mut self.pads.seats[i].screens);
        stack.close();
        stack.show_focus();
        match screen {
            PadScreen::Advancements => stack.open(Advancements::of_player(self, name)),
            PadScreen::Statistics => stack.open(Statistics::of_player(self, name)),
            // v1.6 Track 6: their own profile's skin.
            PadScreen::Skin => match super::super::settings::seat_skin_index(name) {
                Some(seat) => stack.open(ChooseSkin::for_seat(self, seat)),
                None => {
                    self.pads.seats[i].screens = stack;
                    return;
                }
            },
        }
        let seat = &mut self.pads.seats[i];
        seat.screens = stack;
        seat.open(Menu::Screens);
        seat.screens_back = back;
    }

    /// v1.6 Track 6: Java's command block edit screen for `target`, in
    /// controller player `name`'s view (`openCommandBlock`), after their
    /// use of it passed the operator check. Done applies it as theirs.
    pub(in crate::app) fn open_pad_command_edit(&mut self, name: &str, target: Edited) {
        let Some(opened) = self.command_edit_data(target) else { return };
        self.open_pad_editor(name, CommandBlockEdit::for_editor(opened, Editor::Seat(name.to_string())));
    }

    pub(in crate::app) fn open_pad_editor(&mut self, name: &str, screen: impl gui::Screen<Game>) {
        let Some(i) = self.pads.seats.iter().position(|s| s.name == name) else { return };
        if self.pads.seats[i].menu.is_some() {
            return;
        }
        let mut stack = std::mem::take(&mut self.pads.seats[i].screens);
        stack.close();
        stack.show_focus();
        stack.open(screen);
        let seat = &mut self.pads.seats[i];
        seat.screens = stack;
        seat.open(Menu::Screens);
        seat.screens_back = None;
    }

    pub(in crate::app) fn open_pad_structure(&mut self, name: &str, p: glam::IVec3) {
        let Some(screen) = self.structure_screen(p, Editor::Seat(name.to_owned())) else { return };
        let Some(seat) = self.pads.seats.iter_mut().find(|s| s.name == name && s.menu.is_none()) else { return };
        seat.screens.close();
        seat.screens.show_focus();
        seat.screens.open(screen);
        seat.open(Menu::Screens);
        seat.screens_back = None;
    }

    /// v1.6 Track 6: the on-screen keyboard over controller player
    /// `name`'s screen, for its focused text box.
    pub(in crate::app) fn open_pad_keys(&mut self, name: &str) {
        if let Some(seat) = self.pads.seats.iter_mut().find(|s| s.name == name && s.menu == Some(Menu::Screens)) {
            seat.menu = Some(Menu::Keys { key: (0, 0), shift: false });
        }
    }

    /// v1.6 Track 6: the keyboard typed `typed` (or erased, `None`) into
    /// the focused text box of controller player `name`'s screen.
    pub(in crate::app) fn pad_screen_type(&mut self, name: &str, typed: Option<char>) {
        let Some(size) = self.view_ui_size(name) else { return };
        let key = typed_key(typed);
        self.with_pad_screens(name, |stack, game| {
            // v1.13 Track 4: only a dialog's boxes take a new line.
            if typed == Some('\n') && !stack.top_is_dialog() {
                return None;
            }
            stack.key(game, &key, size)
        });
    }

    /// v1.6 Track 6: a line for controller player `name` (Java's
    /// `sendSystemMessage` to them), in their own view.
    pub(in crate::app) fn pad_message(&mut self, name: &str, line: String) {
        if let Some(bot) = self.agents.players.get_mut(name) {
            bot.view.bar.show(voxelcraft::text::Text::plain(line));
        }
    }

    /// One menu press on controller player `name`'s screens. Returns
    /// whether the player left the game.
    pub(in crate::app) fn pad_screen_nav(&mut self, name: &str, nav: Nav) -> bool {
        let (Some(nav), Some(size)) = (screen_nav(nav), self.view_ui_size(name)) else { return false };
        self.with_pad_screens(name, |stack, game| stack.nav(game, nav, size))
    }

    /// Once a frame: each controller player's open screens follow their
    /// progress (and the advancement screen's fade runs).
    pub(in crate::app) fn pad_screens_frame(&mut self) {
        let names: Vec<String> = self
            .pads
            .seats
            .iter()
            .filter(|s| s.dialog.is_some() || matches!(s.menu, Some(Menu::Screens | Menu::Keys { .. })))
            .map(|s| s.name.clone())
            .collect();
        for name in names {
            self.with_player_level(&name, |g| {
                let Some(i) = g.pads.seats.iter().position(|s| s.name == name) else { return };
                g.open_pad_dialog(i);
                if matches!(g.pads.seats[i].menu, Some(Menu::Screens | Menu::Keys { .. }))
                    && let Some(size) = g.view_ui_size(&name)
                {
                    g.with_pad_screens(&name, |stack, game| stack.tick(game, size));
                }
            });
        }
    }

    /// Runs `f` on seat `name`'s screens with the game as their host. Once
    /// the last closes, the seat goes back to the menu they were opened
    /// from (none for the Advancements button). Returns whether the player
    /// left the game (a dialog's warning offers it).
    fn with_pad_screens(
        &mut self,
        name: &str,
        f: impl FnOnce(&mut gui::Stack<Game>, &mut Game) -> Option<MenuAction>,
    ) -> bool {
        let Some(i) = self.pads.seats.iter().position(|s| s.name == name) else { return false };
        let mut stack = std::mem::take(&mut self.pads.seats[i].screens);
        if f(&mut stack, self) == Some(MenuAction::Quit) {
            self.leave_pad(name);
            return true;
        }
        let Some(seat) = self.pads.seats.iter_mut().find(|s| s.name == name) else { return false };
        let open = stack.is_open();
        seat.screens = stack;
        if !open && matches!(seat.menu, Some(Menu::Screens | Menu::Keys { .. })) {
            match seat.screens_back.take() {
                Some(menu) => seat.open(menu),
                None => seat.menu = None,
            }
        }
        false
    }

    /// Draws controller player `name`'s screens over their view.
    pub(in crate::app) fn pad_screens_ui(&self, ui: &mut Ui, name: &str) {
        let Some(seat) = self.pads.seats.iter().find(|s| s.name == name) else { return };
        let (sw, sh) = ui.size();
        ui.rect(0.0, 0.0, sw, sh, [0.0, 0.0, 0.0, 0.45]);
        seat.screens.draw(self, ui);
        // v1.6 Track 6: the keyboard, under the command box.
        if let Some(Menu::Keys { key, shift }) = seat.menu {
            let typing = seat.screens.typing(self, (sw, sh));
            let y = keys_y(typing.as_ref().map(|t| t.0), sh);
            ui.rect(0.0, y - 4.0, sw, KEYS_H + 6.0, [0.0, 0.0, 0.0, 0.75]);
            pad_keyboard_ui_on(&COMMAND_KEYS, ui, y, key, shift);
            // v1.13 Track 4: a box the keyboard covers shows above it.
            if let Some(([_, top, _, h], text)) = typing
                && top < y + KEYS_H
                && top + h > y - 4.0
            {
                let text = gui::fit_end(text, sw - 8.0);
                ui.rect(0.0, y - 18.0, sw, 14.0, [0.0, 0.0, 0.0, 0.9]);
                ui.text(4.0, y - 15.0, text, WHITE);
            }
        }
    }
}

/// The keyboard's height: six rows of 16.
const KEYS_H: f32 = 16.0 * 6.0;

/// v1.6 Track 6: where the keyboard starts in a view `sh` high: under the
/// box it types in (the command block editor's is at y 50, 20 high).
/// v1.13 Track 4: else over it, else at the bottom.
fn keys_y(typing: Option<gui::Rect>, sh: f32) -> f32 {
    let bottom = (sh - KEYS_H).max(0.0);
    let Some([_, top, _, h]) = typing else { return bottom.floor() };
    let (under, over) = (top + h + 6.0, top - KEYS_H - 6.0);
    if under <= bottom || over < 0.0 { under.min(bottom).floor() } else { over.floor() }
}

/// The key press the keyboard's `typed` character (or erasing) stands for.
fn typed_key(typed: Option<char>) -> gui::Key {
    use winit::keyboard::KeyCode;
    let (code, text) = match typed {
        Some('\n') => (KeyCode::Enter, None),
        Some(c) => (KeyCode::KeyA, Some(c.to_string())),
        None => (KeyCode::Backspace, None),
    };
    gui::Key { code, text, repeat: false, shift: false, command: false, alt: false }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// v1.6 Track 6: the keyboard's characters type into a focused text
    /// box and X erases, as keys do on the desktop.
    #[test]
    fn the_keyboard_types_into_a_text_box() {
        struct NoClipboard;
        impl gui::Clipboard for NoClipboard {
            fn get(&mut self) -> Option<String> {
                None
            }
            fn set(&mut self, _: &str) {}
        }
        let mut field = gui::TextField::with_text("say", 100);
        let mut clipboard = NoClipboard;
        for c in " @e[type=cow]".chars() {
            field.key(&typed_key(Some(c)), &mut clipboard);
        }
        assert_eq!(field.text(), "say @e[type=cow]");
        field.key(&typed_key(None), &mut clipboard);
        assert_eq!(field.text(), "say @e[type=cow");
    }

    #[test]
    fn a_controller_moves_presses_and_backs_out_of_the_screens() {
        assert_eq!(screen_nav(Nav::Up), Some(gui::Nav::Up));
        assert_eq!(screen_nav(Nav::Right), Some(gui::Nav::Right));
        assert_eq!(screen_nav(Nav::A), Some(gui::Nav::Activate));
        assert_eq!(screen_nav(Nav::B), Some(gui::Nav::Back));
        assert_eq!(screen_nav(Nav::Start), Some(gui::Nav::Back));
        assert_eq!(screen_nav(Nav::Y), None);
    }
}
