//! What another window coming to the front does to the game, and who has the
//! mouse when a screen closes.

use super::Game;

impl Game {
    /// The window got the keyboard, or lost it.
    pub(super) fn focus_changed(&mut self, focused: bool) {
        self.away = !focused;
        if focused {
            self.had_focus = true;
            return;
        }
        // Every key is let go, F3 with the game mode switcher too.
        self.switcher_let_go();
        self.debug.let_go();
        if !self.pause_if_away() {
            self.set_grab(false);
            self.keys.clear();
            self.body.left_held = false;
            self.body.right_held = false;
            self.jump_pressed = false;
            self.body.mine_pressed = false;
        }
    }

    /// Like Minecraft: switching away pauses (not in scripted runs), unless
    /// a screen is open (`Gui.setPauseScreen`). `true` if the menu opened.
    ///
    /// `Minecraft.pauseIfInactive` asks every frame. Here a controller can go
    /// on playing behind another window, so only what closes a screen without
    /// its player asks again.
    pub(super) fn pause_if_away(&mut self) -> bool {
        let pauses = self.away && self.had_focus && self.settings.pause_on_lost_focus && self.settings_path.is_some();
        if pauses && self.plays() {
            self.open_menu();
            return true;
        }
        false
    }

    /// Nothing is open over the game.
    fn plays(&self) -> bool {
        !self.menu.is_open()
            && !self.console.open
            && !self.inventory_open
            && self.credits.is_none()
            && !self.session.vitals.is_dead()
    }

    /// A screen closed: the mouse goes back to the game unless another one
    /// is still open.
    pub(super) fn mouse_after_screen(&mut self) {
        self.set_grab(self.plays());
    }
}

#[cfg(test)]
mod tests {
    use crate::app::server::tests::open_test_server;
    use winit::keyboard::KeyCode;

    /// `Gui.setPauseScreen` leaves an open screen alone, and the game mode
    /// switcher goes with F3, which the window lets go of.
    #[test]
    fn a_screen_stays_open_behind_another_window() {
        let (mut game, dir) = open_test_server("focus-screens");
        game.settings_path = Some(dir.join("options.txt"));
        game.focus_changed(true);
        game.toggle_inventory();
        game.focus_changed(false);
        assert_eq!((game.inventory_open, game.menu.is_open()), (true, false));
        game.focus_changed(true);
        game.toggle_inventory();
        assert!(game.mouse_grabbed);
        for key in [KeyCode::F3, KeyCode::F4] {
            game.debug_key_event(key, winit::event::ElementState::Pressed, false);
        }
        assert!(game.debug.switching());
        game.settings.pause_on_lost_focus = false;
        game.focus_changed(false);
        assert_eq!((game.debug.switching(), game.mouse_grabbed), (false, false));
        game.settings.pause_on_lost_focus = true;
        game.focus_changed(true);
        game.focus_changed(false);
        assert!(game.menu.is_open());
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }
}
