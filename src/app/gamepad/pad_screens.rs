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

use std::time::Instant;

use super::super::Game;
use super::super::advancements::Advancements;
use super::super::command_block_edit::{CommandBlockEdit, Edited, Editor};
use super::super::gui;
use super::super::options::ChooseSkin;
use super::super::pad_menu::{COMMAND_KEYS, Menu, Nav, PadScreen, pad_keyboard_ui_on};
use super::super::statistics::Statistics;
use crate::render::ui::Ui;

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

impl Game {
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
        let Some(i) = self.pads.seats.iter().position(|s| s.name == name) else { return };
        let Some(opened) = self.command_edit_data(target) else { return };
        if self.pads.seats[i].menu.is_some() {
            return;
        }
        let mut stack = std::mem::take(&mut self.pads.seats[i].screens);
        stack.close();
        stack.show_focus();
        stack.open(CommandBlockEdit::for_editor(opened, Editor::Seat(name.to_string())));
        let seat = &mut self.pads.seats[i];
        seat.screens = stack;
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
            stack.key(game, &key, size);
        });
    }

    /// v1.6 Track 6: a line for controller player `name` (Java's
    /// `sendSystemMessage` to them), in their own view.
    pub(in crate::app) fn pad_message(&mut self, name: &str, line: String) {
        if let Some(seat) = self.pads.seats.iter_mut().find(|s| s.name == name) {
            seat.message = Some((line, Instant::now()));
        }
    }

    /// One menu press on controller player `name`'s screens.
    pub(in crate::app) fn pad_screen_nav(&mut self, name: &str, nav: Nav) {
        let (Some(nav), Some(size)) = (screen_nav(nav), self.view_ui_size(name)) else { return };
        self.with_pad_screens(name, |stack, game| {
            stack.nav(game, nav, size);
        });
    }

    /// Once a frame: each controller player's open screens follow their
    /// progress (and the advancement screen's fade runs).
    pub(in crate::app) fn pad_screens_frame(&mut self) {
        let names: Vec<String> = self
            .pads
            .seats
            .iter()
            .filter(|s| matches!(s.menu, Some(Menu::Screens | Menu::Keys { .. })))
            .map(|s| s.name.clone())
            .collect();
        for name in names {
            let Some(size) = self.view_ui_size(&name) else { continue };
            self.with_pad_screens(&name, |stack, game| {
                stack.tick(game, size);
            });
        }
    }

    /// Runs `f` on seat `name`'s screens with the game as their host. Once
    /// the last closes, the seat goes back to the menu they were opened
    /// from (none for the Advancements button).
    fn with_pad_screens(&mut self, name: &str, f: impl FnOnce(&mut gui::Stack<Game>, &mut Game)) {
        let Some(i) = self.pads.seats.iter().position(|s| s.name == name) else { return };
        let mut stack = std::mem::take(&mut self.pads.seats[i].screens);
        f(&mut stack, self);
        let Some(seat) = self.pads.seats.iter_mut().find(|s| s.name == name) else { return };
        let open = stack.is_open();
        seat.screens = stack;
        if !open && matches!(seat.menu, Some(Menu::Screens | Menu::Keys { .. })) {
            match seat.screens_back.take() {
                Some(menu) => seat.open(menu),
                None => seat.menu = None,
            }
        }
    }

    /// Draws controller player `name`'s screens over their view.
    pub(in crate::app) fn pad_screens_ui(&self, ui: &mut Ui, name: &str) {
        let Some(seat) = self.pads.seats.iter().find(|s| s.name == name) else { return };
        let (sw, sh) = ui.size();
        ui.rect(0.0, 0.0, sw, sh, [0.0, 0.0, 0.0, 0.45]);
        seat.screens.draw(self, ui);
        // v1.6 Track 6: the keyboard, under the command box.
        if let Some(Menu::Keys { key, shift }) = seat.menu {
            let y = KEYS_Y.min((sh - 16.0 * 6.0).max(0.0)).floor();
            ui.rect(0.0, y - 4.0, sw, 16.0 * 6.0 + 6.0, [0.0, 0.0, 0.0, 0.75]);
            pad_keyboard_ui_on(&COMMAND_KEYS, ui, y, key, shift);
        }
    }
}

/// v1.6 Track 6: where the keyboard starts: under the command block
/// editor's command box (y 50, 20 high).
const KEYS_Y: f32 = 76.0;

/// The key press the keyboard's `typed` character (or erasing) stands for.
fn typed_key(typed: Option<char>) -> gui::Key {
    use winit::keyboard::KeyCode;
    let (code, text) = match typed {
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
