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
use super::super::gui;
use super::super::pad_menu::{Menu, Nav, PadScreen};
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
        }
        let seat = &mut self.pads.seats[i];
        seat.screens = stack;
        seat.open(Menu::Screens);
        seat.screens_back = back;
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
        let names: Vec<String> =
            self.pads.seats.iter().filter(|s| s.menu == Some(Menu::Screens)).map(|s| s.name.clone()).collect();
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
        if !open && seat.menu == Some(Menu::Screens) {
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
