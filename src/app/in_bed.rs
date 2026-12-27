//! v1.14 Track 7: the chat a player in bed has open, with its Leave Bed
//! button (`InBedChatScreen`, Java 26.4.1).

use super::Game;
use super::gui::style::{self, State};
use crate::render::ui::{Ui, WHITE};

/// `multiplayer.stopSleeping`.
const LEAVE_BED: &str = "Leave Bed";

/// `bounds(width / 2 - 100, height - 40, 200, 20)`.
fn button((w, h): (f32, f32)) -> [f32; 4] {
    [(w / 2.0).floor() - 100.0, h - 40.0, 200.0, 20.0]
}

pub(super) fn draw_button(ui: &mut Ui, label: &str, hot: bool) {
    let rect = button(ui.size());
    style::button(ui, rect, if hot { State::Hot } else { State::Normal });
    let x = rect[0] + ((rect[2] - Ui::text_width(label)) / 2.0).floor();
    ui.text(x, rect[1] + 6.0, label, WHITE);
}

impl Game {
    /// Opens the chat of a player who has fallen asleep, with the draft of an
    /// earlier one, and closes it once they are awake unless they were typing
    /// (`Gui.tick`, `InBedChatScreen.onPlayerWokeUp`).
    pub(super) fn update_bed_screen(&mut self) {
        let asleep = self.session.sleeping.is_some() && !self.session.vitals.is_dead();
        if asleep {
            let busy = self.menu.is_open()
                || self.inventory_open
                || self.console.open
                || self.credits.is_some()
                || self.agents.host.is_some();
            if !busy {
                self.open_console(true);
                if self.console.restored.is_none() {
                    self.console.input.clear();
                }
                self.console.in_bed = true;
            }
        } else if std::mem::take(&mut self.console.in_bed)
            && (self.console.is_draft() || matches!(self.console.input.trim(), "" | "/"))
        {
            self.interrupt_console();
            self.pause_if_away();
        }
    }

    /// Gets up (`ServerboundPlayerCommandPacket.STOP_SLEEPING`). A guest's
    /// screen stays until its host says it is awake.
    pub(super) fn leave_bed(&mut self) {
        if self.lan.client.is_some() {
            self.lan_command("leave_bed");
        } else {
            self.session.sleeping = None;
        }
    }

    pub(super) fn leave_bed_ui(&self, ui: &mut Ui) {
        if self.console.in_bed {
            let hot = self.over_leave_bed(ui.size(), ui.scale);
            draw_button(ui, LEAVE_BED, hot);
        }
    }

    fn over_leave_bed(&self, size: (f32, f32), scale: f32) -> bool {
        let [x, y, w, h] = button(size);
        let (mx, my) = (self.cursor_px.0 / scale, self.cursor_px.1 / scale);
        (x..x + w).contains(&mx) && (y..y + h).contains(&my)
    }

    /// A left click in the chat; `true` when it was on the button.
    pub(super) fn click_leave_bed(&mut self) -> bool {
        let scale = self.ui_scale();
        let (w, h) = self.ui_size();
        let on = self.console.in_bed && self.over_leave_bed((w as f32 / scale, h as f32 / scale), scale);
        if on {
            self.audio.ui_click();
            self.leave_bed();
        }
        on
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asleep(name: &str) -> (Game, std::path::PathBuf) {
        let (mut game, dir) = crate::app::server::tests::open_test_server(name);
        game.session.sleeping = Some(0.0);
        game.update_bed_screen();
        assert!(game.console.open && game.console.in_bed && game.console.input.is_empty());
        (game, dir)
    }

    fn click(game: &mut Game, at: (f32, f32)) {
        let scale = game.ui_scale();
        game.cursor_px = (at.0 * scale, at.1 * scale);
        game.chat_click();
        game.update_bed_screen();
    }

    /// The button gets up, a click beside it doesn't, and the chat closes
    /// with it.
    #[test]
    fn the_button_leaves_the_bed() {
        let (mut game, dir) = asleep("leave-bed");
        let (w, h) = game.ui_size();
        let size = (w as f32 / game.ui_scale(), h as f32 / game.ui_scale());
        let [x, y, ..] = button(size);
        click(&mut game, (x - 2.0, y + 5.0));
        assert!(game.session.sleeping.is_some() && game.console.open);
        click(&mut game, (x + 5.0, y + 5.0));
        assert!(game.session.sleeping.is_none() && !game.console.open);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Waking keeps what was being typed (`onPlayerWokeUp`).
    #[test]
    fn waking_keeps_the_line_being_typed() {
        let (mut game, dir) = asleep("wake-typing");
        game.console.input = "good mor".into();
        game.session.sleeping = None;
        game.update_bed_screen();
        assert!(game.console.open && !game.console.in_bed);
        assert_eq!(game.console.input, "good mor");
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// `openScreen(ChatMethod.MESSAGE, InBedChatScreen::new)` brings the draft
    /// of an earlier chat, which `onPlayerWokeUp` leaves for the next one
    /// unless it was gone on with.
    #[test]
    fn an_unsent_line_comes_to_bed_and_waits_for_the_next_chat() {
        let (mut game, dir) = asleep("bed-draft");
        let wake = |game: &mut Game| {
            game.session.sleeping = None;
            game.update_bed_screen();
        };
        wake(&mut game);
        assert!(!game.console.open);
        for more in ["", "!"] {
            game.open_console(true);
            game.console.input = "unsent line".into();
            game.console.leave(false, true);
            game.close_console();
            game.session.sleeping = Some(0.0);
            game.update_bed_screen();
            assert!(game.console.in_bed);
            assert_eq!((game.console.input.as_str(), game.console.is_draft()), ("unsent line", true));
            game.console.input.push_str(more);
            wake(&mut game);
            assert_eq!(game.console.open, !more.is_empty(), "{more:?}");
            if game.console.open {
                assert_eq!(game.console.input, "unsent line!");
            } else {
                game.open_console(true);
                assert_eq!((game.console.input.as_str(), game.console.is_draft()), ("unsent line", true));
            }
            game.close_console();
        }
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Killed in bed, the player needs the mouse for the death screen.
    #[test]
    fn dying_in_bed_leaves_the_mouse_to_the_death_screen() {
        let (mut game, dir) = asleep("die-in-bed");
        assert!(!game.mouse_grabbed);
        game.session.vitals.damage(100.0, "was slain by a zombie", false);
        game.enter_death();
        game.sync_death_screen();
        game.update_bed_screen();
        assert!(game.death.is_open() && !game.console.open);
        assert!(!game.mouse_grabbed, "free for the Respawn button");
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    fn close_menu(game: &mut Game) {
        game.with_menu(|stack, _, _| stack.close());
    }

    /// `Gui.setPauseScreen` opens the pause menu over the game alone, and
    /// the bed's chat is a screen. `Minecraft.pauseIfInactive` asks again
    /// once the morning has closed it.
    #[test]
    fn another_window_in_front_leaves_the_beds_chat_until_morning() {
        let (mut game, dir) = asleep("bed-focus");
        game.settings_path = Some(dir.join("options.txt"));
        game.focus_changed(true);
        game.focus_changed(false);
        game.update_bed_screen();
        assert!(!game.menu.is_open() && game.console.in_bed);
        game.session.sleeping = None;
        game.update_bed_screen();
        assert_eq!((game.console.open, game.menu.is_open(), game.mouse_grabbed), (false, true, false));
        game.focus_changed(true);
        assert_eq!((game.menu.is_open(), game.mouse_grabbed), (true, false), "the mouse is the menu's");
        close_menu(&mut game);
        assert!(game.mouse_grabbed);
        // Without Pause on Lost Focus the mouse stays with the other window
        // (`MouseHandler.grabMouse` wants the window active).
        game.settings.pause_on_lost_focus = false;
        game.session.sleeping = Some(0.0);
        game.update_bed_screen();
        game.focus_changed(false);
        game.session.sleeping = None;
        game.update_bed_screen();
        assert_eq!((game.console.open, game.menu.is_open(), game.mouse_grabbed), (false, false, false));
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A screen that takes the chat's place (`Gui.setScreen`) keeps the mouse
    /// when its player wakes, and gives way to the bed's chat again when it
    /// closes before that.
    #[test]
    fn a_screen_over_the_bed_keeps_the_mouse_through_the_morning() {
        use winit::event::ElementState::{Pressed, Released};
        use winit::keyboard::KeyCode as K;
        let (mut game, dir) = asleep("bed-screens");
        let notice = r#"{"type":"minecraft:notice","title":"News"}"#;
        let by_command = |game: &mut Game| {
            let value = serde_json::from_str(notice).unwrap();
            let dialog = voxelcraft::dialog::parse_ref(&value, 0).unwrap();
            let dialog = game.dialogs.registry.resolve(&dialog).unwrap();
            game.show_dialog(dialog);
        };
        let by_click = |game: &mut Game| game.chat_act(crate::app::chat_click::ChatClick::Dialog(notice.to_string()));
        let debug_options = |game: &mut Game| {
            for (key, state) in [(K::F3, Pressed), (K::F6, Pressed), (K::F6, Released), (K::F3, Released)] {
                game.debug_key_event(key, state, false);
            }
        };
        type Open<'a> = &'a dyn Fn(&mut Game);
        let opens: [(&str, Open); 3] =
            [("/dialog", &by_command), ("a clicked line", &by_click), ("F3+F6", &debug_options)];
        for (what, open) in opens {
            game.console.input = "is it mor".into();
            open(&mut game);
            game.update_bed_screen();
            assert_eq!((game.menu.is_open(), game.console.open), (true, false), "{what} takes the chat's place");
            close_menu(&mut game);
            game.update_bed_screen();
            assert!(game.console.open && game.console.in_bed && !game.mouse_grabbed, "{what}: still in bed");
            assert_eq!(game.console.input, "is it mor", "{what}: an interrupted line is a draft");
            open(&mut game);
            game.session.sleeping = None;
            game.update_bed_screen();
            assert_eq!((game.menu.is_open(), game.mouse_grabbed), (true, false), "{what}: the mouse is its own");
            close_menu(&mut game);
            assert!(game.mouse_grabbed, "{what}");
            game.session.sleeping = Some(0.0);
            game.update_bed_screen();
            assert!(game.console.in_bed);
        }
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// So does a container a mod or the host opens for a sleeper.
    #[test]
    fn a_container_that_opens_by_itself_takes_the_chats_place() {
        let (mut game, dir) = asleep("bed-container");
        game.console.input = "is it mor".into();
        for open in [true, false] {
            game.toggle_inventory();
            game.yield_console();
            game.update_bed_screen();
            assert_eq!((game.inventory_open, game.console.open, game.mouse_grabbed), (open, !open, false));
        }
        assert!(game.console.in_bed);
        assert_eq!(game.console.input, "is it mor");
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// `Gui.tick` opens the bed's chat with `ChatComponent.openScreen`, draft
    /// and all. `onPlayerWokeUp` closes it on a draft nobody touched, which
    /// stays the draft.
    #[test]
    fn the_beds_chat_has_what_was_left_unsent() {
        let (mut game, dir) = crate::app::server::tests::open_test_server("bed-chat-unsent");
        game.settings.chat.drafts = true;
        game.open_console(true);
        game.console.input = "hello".into();
        game.console.leave(false, true);
        game.close_console();
        let nap = |game: &mut Game, typed: &str| {
            game.session.sleeping = Some(0.0);
            game.update_bed_screen();
            assert!(game.console.in_bed);
            assert_eq!(game.console.input, "hello");
            game.console.input.push_str(typed);
            game.session.sleeping = None;
            game.update_bed_screen();
            (game.console.open, game.console.input.clone())
        };
        assert!(!nap(&mut game, "").0, "nothing was typed in bed");
        assert_eq!(nap(&mut game, " you"), (true, "hello you".into()));
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// `InBedChatScreen` stays open after a line, with nothing in it.
    #[test]
    fn a_line_sent_from_bed_leaves_an_empty_input() {
        let (mut game, dir) = asleep("bed-chat");
        game.console.input = "/seed".into();
        game.send_console_line();
        assert_eq!((game.console.open, game.console.input.as_str()), (true, ""));
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }
}
