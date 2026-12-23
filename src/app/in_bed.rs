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
                // `ChatMethod.MESSAGE.prefix()`, not the slash.
                if !self.console.is_draft() {
                    self.console.input.clear();
                }
                self.console.in_bed = true;
            }
        } else if std::mem::take(&mut self.console.in_bed) {
            let typing = !matches!(self.console.input.trim(), "" | "/") && !self.console.is_draft();
            if !typing {
                // `ExitReason.INTERRUPTED`: the draft is still the next chat's.
                self.console.leave(true, self.settings.chat.drafts);
                self.close_console();
            }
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
}
