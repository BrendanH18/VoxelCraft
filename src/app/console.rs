//! In-game slash command entry, scrollback and shared host command dispatch.
use super::Game;
use super::settings::{ChatOptions, ChatVisibility};
use super::suggestions::{Pending, Picker};
use crate::render::ui::Ui;
use crate::world::custom_dimension::Clock as WorldClock;
use crate::world::terrain::Dimension;
use std::collections::VecDeque;
use voxelcraft::agent::{Command, TimeQuery, WeatherKind, command::TimeSet};
use voxelcraft::rules::GameRules;
use voxelcraft::text::Text;
use winit::event::KeyEvent;
use winit::keyboard::{KeyCode, PhysicalKey};

#[derive(Default)]
pub(super) struct Console {
    pub open: bool,
    /// v1.14 Track 7: the open chat is a sleeper's, with Leave Bed
    /// ([`super::in_bed`]).
    pub in_bed: bool,
    pub input: String,
    pub history: Vec<String>,
    pub history_index: Option<usize>,
    pub draft: String,
    /// v1.8 Track 5: styled, as Java's `GuiMessage` keeps its component.
    pub lines: VecDeque<Text>,
    /// v1.0 gap track 6d: when each of `lines` came (the same length), so
    /// each fades out as Java's chat does (`ChatComponent.AlphaCalculator
    /// .timeBased`, 200 ticks).
    pub added: VecDeque<std::time::Instant>,
    /// v1.0 final F6: `ChatComponent.chatScrollbarPos`, in wrapped rows up
    /// from the newest, and `newMessageSinceScroll`.
    pub scroll: usize,
    pub new_since_scroll: bool,
    /// Players' chat lines Chat Delay holds back (`ChatListener`'s queue),
    /// and when the last one was let through.
    pub queue: VecDeque<Text>,
    pub released: Option<std::time::Instant>,
    /// v1.8 Track 5: a confirm screen a chat click opened (a link, or a
    /// command that asks first), over the chat until a button or Escape.
    pub confirm: Option<super::chat_click::ChatConfirm>,
    /// v1.11 Track 0: a dedicated server's console: every line also goes to
    /// standard output, as Java's server logs its chat and command feedback.
    pub echo: bool,
    /// Only the latest request for the current line may open the picker.
    pub pending_suggestion: Option<Pending>,
    pub suggestion_id: u32,
    pub suggestions: Option<Picker>,
    /// v1.14 Track 9: `ChatComponent.latestDraft`, what was typed when the
    /// chat last closed without sending it.
    pub unsent: Option<String>,
    /// The draft this chat opened with. While the input is still that, it
    /// shows grey and Backspace clears it (`ChatScreen.isDraft`).
    pub restored: Option<String>,
}

/// v1.0 final F6: the chat lines `ChatComponent` keeps (`MAX_CHAT_HISTORY`).
pub(super) const CHAT_HISTORY: usize = 100;

impl Console {
    /// v1.14 Track 9: `ChatScreen.removed`: what was typed becomes the
    /// draft when the chat was interrupted, or on Escape with Save Unsent
    /// Chats on. A blank line, or the lone `/` the chat opens with, isn't one.
    pub fn leave(&mut self, interrupted: bool, save_drafts: bool) {
        let blank = matches!(self.input.trim(), "" | "/");
        self.unsent = ((interrupted || save_drafts) && !blank).then(|| self.input.clone());
        self.restored = None;
    }

    /// `ChatComponent.createScreen`: the draft goes back into the input.
    /// Open Command takes only a draft that is a command.
    fn restore_draft(&mut self, chat: bool) {
        self.restored = self.unsent.clone().filter(|d| chat || d.starts_with('/'));
        if let Some(draft) = &self.restored {
            self.input = draft.clone();
        }
    }

    /// Whether the input is still the draft it opened with.
    pub fn is_draft(&self) -> bool {
        self.restored.as_deref() == Some(self.input.as_str())
    }

    /// v1.14 Track 9: `ChatComponent.clearMessages(false)`, F3+D: the
    /// lines go, those Chat Delay holds back too; what was typed stays.
    pub fn clear_lines(&mut self) {
        self.lines.clear();
        self.added.clear();
        self.queue.clear();
        self.scroll = 0;
        self.new_since_scroll = false;
    }

    /// Adds a line to the scrollback and the chat, keeping the last 100.
    /// A player scrolled back keeps their place (`ChatComponent.addMessage`
    /// scrolls one more and marks the scroll bar).
    pub fn push(&mut self, line: impl Into<Text>) {
        let line = line.into();
        if self.echo {
            super::server::print_line(&line);
        }
        self.lines.push_back(line);
        self.added.push_back(std::time::Instant::now());
        while self.lines.len() > CHAT_HISTORY {
            self.lines.pop_front();
            self.added.pop_front();
        }
        if self.open && self.scroll > 0 {
            self.new_since_scroll = true;
            self.scroll += 1;
        }
    }

    /// A player's chat line: held back while Chat Delay is set and others
    /// wait or the last came too recently (`ChatListener.handleMessage`).
    pub fn push_player_chat(&mut self, line: impl Into<Text>, delay: f32) {
        if delay <= 0.0 {
            self.push(line);
        } else {
            self.queue.push_back(line.into());
            self.release(delay);
        }
    }

    /// `ChatListener.tick`: lets the next held line through once `delay`
    /// seconds have passed since the last; everything at once at zero.
    pub fn release(&mut self, delay: f32) {
        let now = std::time::Instant::now();
        if delay <= 0.0 {
            while let Some(line) = self.queue.pop_front() {
                self.push(line);
            }
            return;
        }
        if self.released.is_none_or(|t| now.duration_since(t).as_secs_f32() >= delay)
            && let Some(line) = self.queue.pop_front()
        {
            self.push(line);
            self.released = Some(now);
        }
    }

    /// `ChatScreen`'s Page Up and Page Down, and its wheel: `scrollChat`,
    /// clamped to the rows above the page.
    pub fn scroll_chat(&mut self, by: i32, rows: usize, per_page: usize) {
        let max = rows.saturating_sub(per_page) as i64;
        let to = (self.scroll as i64 + i64::from(by)).min(max);
        if to <= 0 {
            self.scroll = 0;
            self.new_since_scroll = false;
        } else {
            self.scroll = to as usize;
        }
    }
}

/// Whether a chat line is a player's message (`<name> text`) rather than
/// a system or command line: Commands Only hides them, Chat Delay holds them.
pub(super) fn is_player_chat(line: &str) -> bool {
    line.starts_with('<') && line.contains("> ")
}

/// v1.0 final F6: the chat's lines wrapped to its width (`ChatComponent
/// .refreshTrimmedMessages`, `floor(width / scale)` pixels), newest last,
/// each with when its line came. Chat: Hidden shows none; Commands Only
/// leaves out players' messages.
///
/// v1.8 Track 5: rows keep their styles and wrap as Java's
/// `ComponentRenderUtils.wrapComponents` does (`StringSplitter.splitLines`,
/// a space before each row that continues a line), key binds show `keys`'
/// names for them, and Chat Colors off drops what `§` codes styled.
pub(super) fn chat_rows(
    console: &Console,
    chat: &ChatOptions,
    keys: &dyn Fn(&str) -> String,
) -> Vec<(Text, std::time::Instant)> {
    if chat.visibility == ChatVisibility::Hidden || chat.scale <= 0.0 {
        return Vec::new();
    }
    let width = (ChatOptions::width_px(chat.width) as f32 / chat.scale).floor().max(1.0) as i32;
    let mut rows = Vec::new();
    for (line, &added) in console.lines.iter().zip(&console.added) {
        if line.is_empty() || (chat.visibility == ChatVisibility::System && is_player_chat(line)) {
            continue;
        }
        let keyed = line.with_keys(keys);
        let shown = if chat.colors { keyed } else { std::borrow::Cow::Owned(keyed.strip_legacy().into_owned()) };
        if !shown.is_styled() && voxelcraft::font::width(&shown) <= width && !shown.contains('\n') {
            // The usual short line: one row, no wrapping to work out.
            rows.push((shown.into_owned(), added));
            continue;
        }
        for (row, wrapped) in voxelcraft::text::wrap_marked(&shown, width) {
            let row = if wrapped {
                let mut indented = Text::from(" ");
                indented.append(&row);
                indented
            } else {
                row
            };
            rows.push((row, added));
        }
    }
    rows
}

/// v1.8 Track 5: where the chat's rows sit, shared by its drawing and its
/// clicks: the scale, the bottom of the newest row, a row's height, from a
/// row's bottom up to its text, and the rows a page shows (all in the
/// chat's scaled pixels; `ChatComponent.extractRenderState`).
pub(super) struct ChatLayout {
    pub k: f32,
    pub chat_bottom: f32,
    pub entry_h: f32,
    pub to_text: f32,
    pub per_page: usize,
}

pub(super) fn chat_layout(chat: &ChatOptions, screen_h: f32, focused: bool) -> ChatLayout {
    let k = chat.scale;
    let spacing = f64::from(chat.line_spacing);
    ChatLayout {
        k,
        chat_bottom: ((screen_h - 40.0) / k).floor(),
        entry_h: (9.0 * (spacing + 1.0)) as i32 as f32,
        to_text: (8.0 * (spacing + 1.0) - 4.0 * spacing).round() as f32,
        per_page: chat.lines_per_page(focused),
    }
}

/// v1.8 Track 5: the style under the mouse (UI pixels) in the open chat's
/// rows that passes `want` (`ChatComponent.captureClickableText` with
/// Java's finders: the last such glyph under the point).
pub(super) fn style_under(
    rows: &[(Text, std::time::Instant)],
    settings: &crate::app::settings::Settings,
    scroll: usize,
    screen_h: f32,
    (mx, my): (f32, f32),
    want: impl Fn(&voxelcraft::text::Style) -> bool,
) -> Option<voxelcraft::text::Style> {
    let chat = &settings.chat;
    if rows.is_empty() || chat.scale <= 0.0 {
        return None;
    }
    let l = chat_layout(chat, screen_h, true);
    // Java tests the mouse's whole GUI pixel, in the chat's pose.
    let (x, y) = (mx.floor() / l.k - 4.0, my.floor() / l.k);
    let total = rows.len();
    let scroll = scroll.min(total);
    for i in 0..(total - scroll).min(l.per_page) {
        let (text, _) = &rows[total - scroll - 1 - i];
        let top = l.chat_bottom - i as f32 * l.entry_h - l.to_text;
        if let Some(style) = voxelcraft::text::style_at_point(text, x, y - top, &want) {
            return Some(style.clone());
        }
    }
    None
}

/// What the chat draws besides its rows.
pub(super) struct ChatView {
    /// The chat screen is open: every row fully shown, the focused height,
    /// the scroll bar.
    pub focused: bool,
    pub scroll: usize,
    pub new_since_scroll: bool,
    /// Lines Chat Delay holds back (`chat.queue`).
    pub queued: usize,
}

/// v1.0 final F6: `ChatComponent.extractRenderState` under Java's chat
/// options: Chat Text Size scales it about the top left, Width and the two
/// Heights size it, Line Spacing spaces its rows, Chat Text Opacity and Text
/// Background Opacity shade it, and the focused chat shows a scroll bar
/// when there are more rows than fit. v1.8 Track 5: rows are drawn with
/// their styles ([`Ui::styled_with`]).
pub(super) fn draw_chat(
    ui: &mut Ui,
    settings: &crate::app::settings::Settings,
    rows: &[(Text, std::time::Instant)],
    view: &ChatView,
) {
    let chat = &settings.chat;
    let total = rows.len();
    if (total == 0 && view.queued == 0) || chat.scale <= 0.0 {
        return;
    }
    let (_, sh) = ui.size();
    let ChatLayout { k, chat_bottom, entry_h, to_text, per_page } = chat_layout(chat, sh, view.focused);
    let max_width = (ChatOptions::width_px(chat.width) as f32 / k).ceil();
    let text_opacity = chat.opacity * 0.9 + 0.1;
    let background = settings.text_background_opacity;
    let scroll = view.scroll.min(total);
    // Scaled chat coordinates to the screen: `pose.scale(k)`, then 4 right.
    let px = |x: f32| (x + 4.0) * k;
    let shown = (total - scroll).min(per_page);
    let mut count = 0;
    for i in 0..shown {
        let (text, added) = &rows[total - scroll - 1 - i];
        let alpha = if view.focused { 1.0 } else { chat_alpha(added.elapsed().as_secs_f32()) };
        if alpha <= 1e-5 {
            continue;
        }
        count += 1;
        let entry_bottom = chat_bottom - i as f32 * entry_h;
        let top = entry_bottom - entry_h;
        ui.rect(px(-4.0), top * k, (max_width + 12.0) * k, entry_h * k, crate::render::ui::shade(alpha * background));
        let a = alpha * text_opacity;
        // Java skips text whose alpha byte is 3 or less (`ARGB.alpha`).
        if a * 255.0 <= 3.0 {
            continue;
        }
        let y = (entry_bottom - to_text) * k;
        ui.styled_with(px(0.0), y, text, [1.0, 1.0, 1.0, a], true, k);
    }
    if view.queued > 0 {
        ui.rect(px(-2.0), chat_bottom * k, (max_width + 6.0) * k, 9.0 * k, crate::render::ui::shade(background));
        let line = format!("[+{} pending line(s)]", view.queued);
        ui.text_scaled(px(0.0), (chat_bottom + 1.0) * k, &line, [1.0, 1.0, 1.0, 0.5 * text_opacity], k);
    }
    // The scroll bar, in Java's integer pixels.
    if total > 0 && view.focused {
        let (count, total, entry_h, bottom) = (count as i64, total as i64, entry_h as i64, chat_bottom as i64);
        let chat_height = count * entry_h;
        let virtual_height = total * entry_h;
        if virtual_height != chat_height && virtual_height > 0 {
            let y = scroll as i64 * chat_height / total - bottom;
            let height = chat_height * chat_height / virtual_height;
            let alpha = if y > 0 { 170.0 } else { 96.0 } / 255.0;
            let colour = if view.new_since_scroll { 0xCC3333 } else { 0x3333AA };
            let rgb =
                |c: u32| [((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0];
            let [r, g, b] = rgb(colour);
            let x = max_width + 4.0;
            let (y0, y1) = ((-y - height) as f32, -y as f32);
            ui.rect(px(x), y0 * k, 2.0 * k, (y1 - y0) * k, [r, g, b, alpha]);
            ui.rect(px(x + 1.0), y0 * k, k, (y1 - y0) * k, [0.8, 0.8, 0.8, alpha]);
        }
    }
}

/// v1.0 gap track 6d: a chat line's opacity `seconds` after it came, as
/// `ChatComponent.AlphaCalculator.timeBased` computes it from its 200-tick
/// life: fully shown for 9 seconds, then fading over the last second as
/// the square of what is left.
pub(super) fn chat_alpha(seconds: f32) -> f32 {
    let t = ((1.0 - seconds * 20.0 / 200.0) * 10.0).clamp(0.0, 1.0);
    t * t
}

/// What a finished console command prints: failures always, successes only
/// with `send_command_feedback` (Java's `CommandSourceStack.sendSuccess`).
/// v1.8 Track 5: failures in red (`sendFailure`).
pub(super) fn console_line(result: Result<String, String>, feedback: bool) -> Option<Text> {
    match result {
        Ok(text) => feedback.then(|| Text::from(text)),
        Err(e) => Some(Text::colored(&format!("Error: {e}"), voxelcraft::text::RED)),
    }
}

impl Game {
    /// Open Chat (`chat`) or Open Command: the console, starting with a
    /// slash unless chatting with LAN players.
    pub(super) fn open_console(&mut self, chat: bool) {
        self.console.clear_suggestions();
        self.console.open = true;
        self.console.input =
            if chat && (self.lan.host.is_some() || self.lan.client.is_some()) { String::new() } else { "/".into() };
        self.console.restore_draft(chat);
        self.keys.clear();
        self.body.left_held = false;
        self.body.right_held = false;
        self.body.actions.reset();
        self.session.cancel_mining();
        self.session.cancel_consumption();
        self.set_grab(false);
    }

    pub(super) fn close_console(&mut self) {
        self.console.clear_suggestions();
        self.console.open = false;
        // `ChatComponent.resetChatScroll` when the chat closes.
        self.console.scroll = 0;
        self.console.new_since_scroll = false;
        // The death screen under it needs the mouse.
        self.mouse_after_screen();
    }

    /// Another screen takes the chat's place (`Gui.setScreen`): what was
    /// typed becomes the draft.
    pub(super) fn interrupt_console(&mut self) {
        if self.console.open {
            self.console.leave(true, self.settings.chat.drafts);
            self.console.in_bed = false;
            self.console.confirm = None;
            self.close_console();
        }
    }

    /// Once a frame: a menu or container that opened by itself, a mod's or
    /// a LAN host's, has taken the chat's place.
    pub(super) fn yield_console(&mut self) {
        if self.menu.is_open() || self.inventory_open {
            self.interrupt_console();
        }
    }

    /// Enter: the line goes out, and the chat stays open for the next.
    pub(super) fn send_console_line(&mut self) {
        self.console.clear_suggestions();
        // `InBedChatScreen` empties its input (`ChatScreen.keyPressed`).
        let next = if self.console.in_bed { "" } else { "/" };
        let input = std::mem::replace(&mut self.console.input, next.into());
        self.console.history_index = None;
        self.console.unsent = None;
        self.console.restored = None;
        self.submit_line(input);
    }

    /// Enter in the console: chat, or a command as the host.
    pub(super) fn submit_line(&mut self, input: String) {
        // Java's server refuses chat and commands from a player whose
        // chat is Hidden (`chat.disabled.options`, red), and they
        // see it only on the action bar.
        if self.settings.chat.visibility == ChatVisibility::Hidden && !input.trim().is_empty() && input.trim() != "/" {
            self.show_popup("Chat disabled in client options.");
        } else if !input.trim().is_empty() && input.trim() != "/" {
            self.console.scroll = 0;
            self.console.new_since_scroll = false;
            if self.console.history.len() == 64 {
                self.console.history.remove(0);
            }
            self.console.history.push(input.clone());
            // v1.13 Track 5: a mod can refuse what the host says to others.
            let chat = !input.starts_with('/') && self.lan.host.is_some() && self.lan.client.is_none();
            if chat && self.mods_refuse_chat(&self.lan.profile, &input) {
                return;
            }
            self.console.push(input.clone());
            self.execute_line(&input);
        }
    }

    /// Runs a chat line or command as the host, or sends it as a LAN
    /// guest, and prints what it prints. v1.8 Tracks 5 and 7: a clicked
    /// `run_command` and a dialog's command come here without the line
    /// itself going to the chat (`sendUnattendedCommand`).
    pub(super) fn execute_line(&mut self, input: &str) {
        {
            let words: Vec<&str> = input.trim_start_matches('/').split_whitespace().collect();
            // v1.0 R17d: a command above the host's permission level
            // doesn't exist for them (Java's dispatcher skips nodes
            // whose `requires` fails). A LAN guest's host decides.
            let local_command = self.lan.client.is_none() && (input.starts_with('/') || self.lan.host.is_none());
            // v1.13 Track 7: unless a mod refuses it.
            if local_command && !self.command_typed(Some(&self.lan.profile), input) {
                return;
            }
            if local_command && !self.host_level().allows(input) {
                for line in voxelcraft::agent::unknown_command(input) {
                    self.console.push(line);
                }
                return;
            }
            if local_command
                && let Some(lines) = self.help_command(self.host_level(), super::server_admin::Caller::Host, input)
            {
                for line in lines {
                    self.console.push(line);
                }
                return;
            }
            // v1.11 Track 2: `/kick` (and a dedicated server's operator
            // commands, which never reach a desktop host).
            if local_command && let Some(lines) = self.admin_command(super::server_admin::Caller::Host, input) {
                for line in lines {
                    self.console.push(line);
                }
                self.apply_admin_outputs();
                return;
            }
            // Run the desktop's older shortcuts (e.g. /locate village)
            // through the same search and clickable feedback as the long form.
            let expanded;
            let input = if local_command
                && matches!(words[..], ["locate", _])
                && let Ok(Command::LocateStructure(name)) = Command::parse(input)
            {
                expanded = format!("/locate structure {name}");
                expanded.as_str()
            } else {
                input
            };
            // v1.4 Track 5: selectors, `/execute` and the commands
            // built on them.
            if local_command && voxelcraft::commands::handles(input, &self.command_players()) {
                let reply = self.run_server_command(None, self.host_level(), input);
                let told = self.gamerules.bool("send_command_feedback");
                // v1.8 Track 5: errors in red (`sendFailure`).
                let errors = reply.error_texts();
                // v1.12 Track 6: with Java's styles.
                let feedback = reply.feedback_texts().into_iter().filter(|_| told);
                for line in feedback.chain(errors) {
                    self.console.push(line);
                }
                self.apply_command_outputs();
                return;
            }
            let result = if let Some(result) = self.lan_console(input) {
                result
            } else {
                match words[..] {
                    ["splitscreen"] => self.split_command(""),
                    ["splitscreen", arg] => self.split_command(arg),
                    ["splitscreen", ..] => Err("usage: /splitscreen [player|off|side|stacked]".into()),
                    ["save-all"] => {
                        self.save();
                        Ok("Saved the game".into())
                    }
                    _ => Command::parse(input).and_then(|c| self.host_command(c)),
                }
            };
            // Java's `CommandSourceStack.sendSuccess` is silent without
            // `send_command_feedback`; failures are always shown.
            if let Some(line) = console_line(result, self.gamerules.bool("send_command_feedback")) {
                self.console.push(line);
            }
        }
    }

    /// Consume text entry before gameplay bindings so commands cannot move or drop items.
    pub(super) fn console_key(&mut self, event: &KeyEvent) -> bool {
        let PhysicalKey::Code(code) = event.physical_key else {
            return self.console.open;
        };
        if !self.console.open {
            // Opened by the Open Chat and Open Command bindings (`Game::press`).
            return false;
        }
        // v1.8 Track 5: a confirm screen takes the keys; Escape is its
        // No (`ConfirmScreen.keyPressed`), back to the chat.
        if self.console.confirm.is_some() {
            if code == KeyCode::Escape {
                self.console.confirm = None;
            }
            return true;
        }
        if self.console.suggestion_key(code, self.modifiers.shift_key()) {
            return true;
        }
        match code {
            // `InBedChatScreen.onClose`.
            KeyCode::Escape if self.console.in_bed => self.leave_bed(),
            KeyCode::Escape => {
                self.console.leave(false, self.settings.chat.drafts);
                self.close_console();
            }
            KeyCode::Enter | KeyCode::NumpadEnter => self.send_console_line(),
            // `ChatScreen.keyPressed`: Backspace drops a whole draft.
            KeyCode::Backspace if self.console.is_draft() => {
                self.console.input.clear();
                self.console.restored = None;
            }
            KeyCode::Backspace => {
                if self.console.input.pop().is_some() {
                    self.request_suggestions(false);
                }
            }
            KeyCode::ArrowUp => {
                self.console.clear_suggestions();
                if !self.console.history.is_empty() {
                    if self.console.history_index.is_none() {
                        self.console.draft = self.console.input.clone();
                    }
                    let i = self.console.history_index.unwrap_or(self.console.history.len()).saturating_sub(1);
                    self.console.history_index = Some(i);
                    self.console.input = self.console.history[i].clone();
                }
            }
            KeyCode::ArrowDown => {
                self.console.clear_suggestions();
                if let Some(i) = self.console.history_index {
                    if i + 1 < self.console.history.len() {
                        self.console.history_index = Some(i + 1);
                        self.console.input = self.console.history[i + 1].clone();
                    } else {
                        self.console.history_index = None;
                        self.console.input = self.console.draft.clone();
                    }
                }
            }
            // `ChatScreen.keyPressed`: a page less one.
            KeyCode::PageUp => {
                let page = self.settings.chat.lines_per_page(true) as i32;
                self.scroll_chat(page - 1);
            }
            KeyCode::PageDown => {
                let page = self.settings.chat.lines_per_page(true) as i32;
                self.scroll_chat(-page + 1);
            }
            KeyCode::Tab => self.request_suggestions(true),
            _ => {
                if let Some(text) = &event.text {
                    let before = self.console.input.len();
                    for c in text.chars().filter(|c| !c.is_control()) {
                        if self.console.input.len() + c.len_utf8() <= voxelcraft::lan::MAX_COMMAND_BYTES {
                            self.console.input.push(c);
                        }
                    }
                    if self.console.input.len() != before {
                        self.request_suggestions(false);
                    }
                }
            }
        }
        true
    }

    /// Applies a parsed console command to the host and returns its feedback.
    pub(super) fn host_command(&mut self, command: Command) -> Result<String, String> {
        match command {
            Command::Catalog(query) => {
                return Ok(crate::item::Item::creative_palette()
                    .filter(|i| i.matches_query(&query))
                    .map(|i| i.name())
                    .collect::<Vec<_>>()
                    .join(", "));
            }
            Command::Give(stack, count) => {
                let left = self.session.inventory.add_stack(voxelcraft::inventory::Stack { count, ..stack });
                return Ok(format!("Gave {} {}", count - left, stack.display_name()));
            }
            Command::Clear => {
                let count: u32 = self.session.inventory.take_all().into_iter().map(|stack| stack.count as u32).sum();
                self.session.work.fill(None);
                self.craft.cells.fill(None);
                return Ok(format!("Removed {count} items"));
            }
            Command::Kill => {
                let was_dead = self.session.vitals.is_dead();
                self.session.vitals.damage(f32::MAX, voxelcraft::simulation::damage::Cause::GENERIC_KILL, false);
                if !was_dead && self.session.vitals.is_dead() {
                    self.on_death();
                }
            }
            Command::SummonLightning(pos) => {
                self.mobs.entities.summon_lightning(pos.resolve(self.session.player.pos)?, false);
                return Ok("Summoned lightning bolt".into());
            }
            Command::SummonCustom(mob, pos) => {
                let at = pos.resolve(self.session.player.pos)?;
                let i = self.mobs.entities.spawn_custom(mob, at);
                self.mobs.entities.finalize_biome_variant(&self.world, i, at.floor().as_ivec3());
                return Ok(format!("Summoned {} at {:.1} {:.1} {:.1}", mob.name, at.x, at.y, at.z));
            }
            Command::Summon(kind, pos, rabbit) => {
                let at = pos.resolve(self.session.player.pos)?;
                self.mobs.entities.spawn(kind, at);
                if let Some(v) = rabbit {
                    self.mobs.entities.summoned_rabbit_variant(v);
                } else {
                    // `SummonCommand.createEntity`: `finalizeSpawn`'s biome
                    // roll when no NBT is given.
                    let idx = self.mobs.entities.mobs.len() - 1;
                    self.mobs.entities.finalize_biome_variant(&self.world, idx, at.floor().as_ivec3());
                }
                return Ok(format!("Summoned {} at {:.1} {:.1} {:.1}", kind.name(), at.x, at.y, at.z));
            }
            Command::Mode(mode) => self.set_mode(mode),
            Command::DefaultGameMode(mode) => return Ok(self.default_game_mode_command(mode)),
            Command::Teleport(pos, turn) => {
                voxelcraft::agent::command::teleport(&mut self.session.player, pos, turn)?;
                self.session.stop_riding(&mut self.mobs.entities);
                self.session.player.vel = glam::DVec3::ZERO;
                self.session.vitals.arrive_at(self.session.player.pos.y);
                self.previous_eye = self.session.player.eye();
            }
            // The camera reads the player's yaw and pitch each frame without
            // interpolation, so the new facing shows at once; mouse motion
            // turns from it.
            Command::Rotate(turn) => voxelcraft::agent::command::rotate(&mut self.session.player, turn)?,
            Command::SpawnPoint(pos, rotation) => {
                let p = pos.resolve(self.session.player.pos)?.floor().as_ivec3();
                if !voxelcraft::session::spawnable(p) {
                    return Err("That position is out of this world!".into());
                }
                let angle = voxelcraft::agent::command::spawn_angle(rotation, &self.session.player);
                self.session.set_spawn_point(self.dimension, p, angle);
                return Ok(format!("Set spawn point to {} {} {}", p.x, p.y, p.z));
            }
            Command::Time(time) => {
                let clock = self.command_clock()?;
                let ticks = self.set_command_time(clock, time)?;
                return Ok(format!("Set time to {ticks}"));
            }
            Command::TimeAdd(ticks) => {
                let clock = self.command_clock()?;
                if clock == WorldClock::Overworld && self.dimension.builtin_code().is_some() {
                    self.add_time_ticks(ticks);
                } else {
                    self.apply_clock_ticks(clock, self.command_clock_ticks(clock).saturating_add(ticks).max(0));
                }
                return Ok(format!("Added {ticks} ticks"));
            }
            // Game time counts server ticks independently of the level's clock.
            Command::TimeQuery(query) => {
                let ticks = || self.command_clock().map(|clock| self.command_clock_ticks(clock));
                return Ok(match query {
                    TimeQuery::Absolute => ticks()?.to_string(),
                    TimeQuery::Day => ticks()?.div_euclid(24_000).to_string(),
                    TimeQuery::Daytime => ticks()?.rem_euclid(24_000).to_string(),
                    TimeQuery::Gametime => self.world.maps.game_ticks.to_string(),
                });
            }
            Command::Weather(kind, duration) => {
                self.apply_weather(kind, duration);
            }
            Command::Difficulty(difficulty) => {
                // Java's DifficultyCommand forces the change past the
                // difficulty lock (`setDifficulty(difficulty, true)`); only
                // the Options button respects it. v1.6 Track 5: the same
                // difficulty fails, and Hardcore stays on Hard.
                let (now, message) =
                    voxelcraft::simulation::difficulty::set_by_command(self.difficulty, difficulty, self.hardcore)?;
                self.difficulty = now;
                return Ok(message);
            }
            Command::GameRule { name, value: None } => {
                let value = self.gamerules.get(&name).ok_or_else(|| GameRules::unknown(&name))?;
                return Ok(format!("{name} = {value}"));
            }
            Command::GameRule { name, value: Some(text) } => {
                let value = self.gamerules.set(&name, &text)?;
                self.world.set_tile_drops(self.gamerules.bool("block_drops"));
                return Ok(format!("Set {name} to {value}"));
            }
            Command::Seed => return Ok(format!("Seed: [{}]", self.world.generator.seed)),
            Command::SetWorldSpawn(pos) => {
                let p = pos.resolve(self.session.player.pos)?.floor().as_ivec3();
                if !voxelcraft::session::spawnable(p) {
                    return Err("That position is out of this world!".into());
                }
                self.world_spawn = p;
                self.world_spawn_dimension = self.dimension;
                self.missing_world_spawn_dimension = None;
                self.world_spawn_angle = [0.0; 2];
                return Ok(format!("Set the world spawn point to {} {} {}", p.x, p.y, p.z));
            }
            Command::SetBlock(pos, block) => {
                if !self.world.set_block_by_command(pos, block) {
                    return Err("block unchanged or unloaded".into());
                }
            }
            // R15c (AUT-01b): `SetBlockCommand`'s `destroy` and `keep` modes.
            Command::SetBlockDestroy(pos, block) => {
                let broke = self.world.destroy_block(pos, true);
                if !self.world.set_block_by_command(pos, block) && !broke {
                    return Err("block unchanged or unloaded".into());
                }
            }
            Command::SetBlockKeep(pos, block) => {
                if self.world.get_block(pos) != Some(crate::world::block::Block::AIR)
                    || !self.world.set_block_by_command(pos, block)
                {
                    return Err("Could not set the block".into());
                }
            }
            Command::Dimension(to) => {
                if to != self.dimension {
                    let arrival = match to {
                        crate::world::terrain::Dimension::End => {
                            super::dimension::Arrival::EndSpawn { vel: glam::DVec3::ZERO }
                        }
                        crate::world::terrain::Dimension::Nether => super::dimension::Arrival::Portal(
                            crate::world::portal::PortalTrip::without_portal(glam::IVec3::new(0, 64, 0)),
                        ),
                        crate::world::terrain::Dimension::Overworld => {
                            let (home, arrival) = self.home_trip();
                            if home == to {
                                arrival
                            } else if self.world_spawn_dimension == to {
                                super::dimension::Arrival::Respawn
                            } else {
                                let cell = self.world.generator.sibling(to).find_spawn();
                                super::dimension::Arrival::Command {
                                    pos: cell.as_dvec3() + glam::DVec3::new(0.5, 0.0, 0.5),
                                }
                            }
                        }
                        crate::world::terrain::Dimension::Custom(_) => {
                            super::dimension::Arrival::Command { pos: self.session.player.pos }
                        }
                    };
                    if !self.switch_dimension(to, arrival) {
                        return Err("the world couldn't be saved, so it stayed".into());
                    }
                }
            }
            Command::Players => {
                let mut names: Vec<_> = self.online_bots().map(|(name, _)| name.as_str()).collect();
                names.sort_unstable();
                return Ok(format!("Host + {} agents: {}", names.len(), names.join(", ")));
            }
            Command::Xp(change) => {
                if let Some(chime) = change.apply(&mut self.session.vitals.xp) {
                    self.audio.play(crate::audio::sounds::Sound::LevelUp, None, chime, (1.0, 1.0));
                }
                return Ok(self.xp_summary());
            }
            Command::XpQuery => return Ok(self.xp_summary()),
            Command::Enchant(e, level) => {
                let slot = &mut self.session.inventory.slots[self.body.actions.selected];
                let stack = crate::enchant::command(*slot, e, level)?;
                *slot = Some(stack);
                return Ok(format!("Applied {} to {}", e.describe(level), stack.item.name()));
            }
            Command::Effect(change) => {
                let (damage, text) = change.apply(&mut self.session.vitals, "Host")?;
                self.damage_player(damage, voxelcraft::simulation::damage::Cause::MAGIC);
                return Ok(text);
            }
            Command::Trade(index) => {
                let id = self.session.trade_target(&mut self.world, &mut self.mobs.entities, index)?;
                if index.is_none() {
                    self.open_merchant(id);
                }
            }
            Command::Observe(_) => {
                return Ok(format!(
                    "{} at {:.1}, {:.1}, {:.1}",
                    self.dimension.name(),
                    self.session.player.pos.x,
                    self.session.player.pos.y,
                    self.session.player.pos.z
                ));
            }
            Command::Say(message) => {
                log::info!("[Host] {message}");
                return Ok(format!("[Host] {message}"));
            }
            _ => return Err("use the agent CLI for movement and interaction commands".into()),
        }
        Ok("Done".into())
    }

    /// `TimeCommand.ClockGetter.FOR_LEVEL_DEFAULT`. Keep the legacy Nether
    /// command route used by LAN operators, but never infer a clock for a
    /// custom level from its skybox, generator or current host level.
    fn command_clock(&self) -> Result<WorldClock, String> {
        if self.dimension == Dimension::Nether {
            return Ok(WorldClock::Overworld);
        }
        self.dimension.default_clock().ok_or_else(|| format!("No default clock for {}", self.dimension.id()))
    }

    fn command_clock_ticks(&self, clock: WorldClock) -> i64 {
        match clock {
            WorldClock::End => self.end_clock,
            WorldClock::Overworld => {
                self.day_count.saturating_mul(24_000).saturating_add((self.day_time * 24_000.0).round() as i64)
            }
        }
    }

    fn apply_clock_ticks(&mut self, clock: WorldClock, ticks: i64) {
        match clock {
            WorldClock::End => self.end_clock = ticks,
            WorldClock::Overworld => {
                self.day_count = ticks.div_euclid(24_000);
                self.day_time = ticks.rem_euclid(24_000) as f64 / 24_000.0;
            }
        }
    }

    fn set_command_time(&mut self, clock: WorldClock, time: TimeSet) -> Result<i64, String> {
        if self.dimension.builtin_code().is_some() {
            // Existing worlds set a time of day and retain the day count.
            let tick = match time {
                TimeSet::Absolute(tick) | TimeSet::Marker { tick, .. } => tick % 24_000,
            };
            match clock {
                WorldClock::End => self.end_clock = i64::from(tick),
                WorldClock::Overworld => self.day_time = f64::from(tick) / 24_000.0,
            }
            return Ok(i64::from(tick));
        }

        let now = self.command_clock_ticks(clock);
        let ticks = match time {
            TimeSet::Absolute(ticks) => i64::from(ticks),
            TimeSet::Marker { name, tick } => {
                if clock != WorldClock::Overworld {
                    return Err(format!("No time marker minecraft:{name} for minecraft:the_end"));
                }
                let advance = (i64::from(tick) - now.rem_euclid(24_000)).rem_euclid(24_000);
                now.saturating_add(advance)
            }
        };
        if ticks == now {
            return Err(format!("Clock already at {ticks}"));
        }
        self.apply_clock_ticks(clock, ticks);
        Ok(ticks)
    }

    pub(super) fn add_time_ticks(&mut self, ticks: i64) {
        if ticks == 0 {
            return;
        }
        // Whole days and the remainder in constant time: huge `/time add`
        // values must not loop once per day.
        let now = (self.day_time * 24_000.0).round() as i64;
        let total = now.saturating_add(ticks);
        let days = total.div_euclid(24_000);
        self.day_time = total.rem_euclid(24_000) as f64 / 24_000.0;
        self.day_count = self.day_count.saturating_add(days);
    }

    /// `WeatherCommand`: v1.0 second gap round R15: with Java's optional
    /// duration, and the sky fading in or out at 0.01 a tick as Java's does
    /// (the command no longer snaps it).
    pub(super) fn apply_weather(&mut self, kind: WeatherKind, duration: Option<i32>) {
        match kind {
            WeatherKind::Clear => self.weather.command(false, false, duration),
            WeatherKind::Rain => self.weather.command(true, false, duration),
            WeatherKind::Thunder => self.weather.command(true, true, duration),
        }
    }

    /// Formats the host's level and progress toward the next level.
    fn xp_summary(&self) -> String {
        let xp = &self.session.vitals.xp;
        let next = crate::simulation::experience::points_to_next(xp.level);
        format!("Level {} ({}/{} points to the next)", xp.level, xp.points, next)
    }

    /// The open chat, as Java's `ChatScreen` draws it: the focused chat
    /// (every row, the focused height, the scroll bar) above the input box,
    /// a strip of black at the text background's opacity two pixels in from
    /// the screen's edges with the input at (4, height - 12).
    pub(super) fn console_ui(&self, ui: &mut Ui) {
        if self.console.confirm.is_some() {
            self.chat_behind_confirm(ui);
            self.chat_overlay_ui(ui);
            return;
        }
        let (w, h) = ui.size();
        let rows = chat_rows(&self.console, &self.settings.chat, &|k| self.settings.keys.key_name(k));
        let view = ChatView {
            focused: true,
            scroll: self.console.scroll,
            new_since_scroll: self.console.new_since_scroll,
            queued: self.console.queue.len(),
        };
        draw_chat(ui, &self.settings, &rows, &view);
        ui.rect(2.0, h - 14.0, w - 4.0, 12.0, crate::render::ui::shade(self.settings.background_opacity(0.5)));
        self.console.draw_input(ui);
        self.leave_bed_ui(ui);
        // Don't let text behind the popup show a tooltip over the choices.
        if self.suggestion_under_mouse().is_none() {
            self.chat_overlay_ui(ui);
        }
    }

    /// `ChatScreen.mouseScrolled`: the (sensitivity-scaled) wheel clamped
    /// to one notch, seven rows a notch unless Shift is held.
    pub(super) fn chat_wheel(&mut self, lines: f64) {
        let s = &self.settings;
        let lines = if s.discrete_scroll && lines != 0.0 { lines.signum() } else { lines } * s.scroll_sensitivity;
        let mut by = lines.clamp(-1.0, 1.0);
        if self.suggestion_wheel(by) {
            return;
        }
        if !self.modifiers.shift_key() {
            by *= 7.0;
        }
        self.scroll_chat(by as i32);
    }

    fn scroll_chat(&mut self, by: i32) {
        let rows = chat_rows(&self.console, &self.settings.chat, &|k| self.settings.keys.key_name(k)).len();
        let per_page = self.settings.chat.lines_per_page(true);
        self.console.scroll_chat(by, rows, per_page);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// v1.0 gap track 6d: `ChatComponent.AlphaCalculator.timeBased`.
    #[test]
    fn chat_lines_fade_as_javas_do() {
        assert_eq!(chat_alpha(0.0), 1.0);
        assert_eq!(chat_alpha(9.0), 1.0);
        assert!((chat_alpha(9.5) - 0.25).abs() < 1e-4);
        // 195 ticks: (1 - 195/200) * 10 = 0.25, squared.
        assert!((chat_alpha(9.75) - 0.0625).abs() < 1e-4);
        assert_eq!(chat_alpha(10.0), 0.0);
        assert_eq!(chat_alpha(60.0), 0.0);
        // v1.0 final F6: Java's 100 lines (`MAX_CHAT_HISTORY`).
        let mut c = Console::default();
        for i in 0..110 {
            c.push(format!("line {i}"));
        }
        assert_eq!((c.lines.len(), c.added.len()), (100, 100));
        assert_eq!(c.lines.front().map(Text::as_str), Some("line 10"));
    }

    /// v1.0 final F6: `ChatComponent.scrollChat` clamps to the rows above
    /// the page, and a line arriving while scrolled back keeps the view.
    #[test]
    fn chat_scrolls_back_within_its_rows_like_javas() {
        let mut c = Console { open: true, ..Console::default() };
        c.scroll_chat(7, 30, 20);
        assert_eq!(c.scroll, 7);
        c.scroll_chat(7, 30, 20);
        assert_eq!(c.scroll, 10, "never past the oldest row");
        c.push("new");
        assert_eq!((c.scroll, c.new_since_scroll), (11, true), "the view keeps its place");
        c.scroll_chat(-100, 31, 20);
        assert_eq!((c.scroll, c.new_since_scroll), (0, false));
        c.scroll_chat(5, 10, 20);
        assert_eq!(c.scroll, 0, "nothing to scroll when every row fits");
        for i in 0..120 {
            c.push(format!("line {i}"));
        }
        assert_eq!(c.lines.len(), CHAT_HISTORY);
    }

    /// v1.0 final F6: Chat Delay holds players' lines and lets one through
    /// per delay (`ChatListener`); system lines and a zero delay don't wait.
    #[test]
    fn chat_delay_queues_players_lines() {
        let mut c = Console::default();
        c.push_player_chat("<Alex> hi", 0.0);
        assert_eq!(c.lines.len(), 1);
        c.push_player_chat("<Alex> one", 5.0);
        c.push_player_chat("<Alex> two", 5.0);
        assert_eq!((c.lines.len(), c.queue.len()), (2, 1), "the first goes at once, the next waits");
        c.release(5.0);
        assert_eq!(c.queue.len(), 1, "not yet");
        c.release(0.0);
        assert_eq!((c.lines.len(), c.queue.len()), (3, 0), "a zero delay flushes the queue");
        assert!(is_player_chat("<Alex> hi") && !is_player_chat("Set the time to 1000"));
    }

    /// v1.14 Track 9: `ChatScreen.shouldDiscardDraft` and
    /// `ChatMethod.isDraftRestorable`.
    #[test]
    fn unsent_chats_come_back_as_javas_drafts() {
        let typed = |input: &str| Console { open: true, input: input.into(), ..Console::default() };
        let mut c = typed("hello there");
        c.leave(false, false);
        assert_eq!(c.unsent, None, "Escape drops it with the option off");
        let mut c = typed("hello there");
        c.leave(true, false);
        assert_eq!(c.unsent.as_deref(), Some("hello there"), "an interrupted chat always keeps it");
        for blank in ["", "  ", "/"] {
            let mut c = typed(blank);
            c.leave(false, true);
            assert_eq!(c.unsent, None, "{blank:?}");
        }
        let mut c = typed("hello there");
        c.leave(false, true);
        c.input = "/".into();
        c.restore_draft(false);
        assert_eq!((c.input.as_str(), c.is_draft()), ("/", false), "Open Command leaves a message alone");
        c.restore_draft(true);
        assert_eq!((c.input.as_str(), c.is_draft()), ("hello there", true));
        c.input.push('!');
        assert!(!c.is_draft(), "an edit makes it the player's line again");
        let mut c = typed("/time set day");
        c.leave(false, true);
        for chat in [false, true] {
            c.restore_draft(chat);
            assert_eq!(c.input, "/time set day");
        }
    }

    /// v1.0 final F6: rows wrap to Width over Chat Text Size, and Chat's
    /// visibility filters them.
    #[test]
    fn chat_rows_wrap_to_the_width_and_follow_visibility() {
        let mut c = Console::default();
        c.push("<Alex> ".to_string() + &"word ".repeat(40));
        c.push("Set the time to 1000");
        let keys = |k: &str| k.to_string();
        let mut chat = ChatOptions::default();
        let rows = chat_rows(&c, &chat, &keys);
        assert!(rows.len() >= 3, "{rows:?}");
        let width = ChatOptions::width_px(chat.width);
        // A row that continues a line starts with Java's one-space indent.
        assert!(rows[1..rows.len() - 1].iter().all(|(r, _)| r.starts_with(" word")), "{rows:?}");
        assert!(rows.iter().all(|(r, _)| voxelcraft::font::width(r.trim_start()) <= width));
        chat.width = 0.0;
        assert!(chat_rows(&c, &chat, &keys).len() > rows.len(), "a narrower chat wraps more");
        chat.width = 1.0;
        chat.visibility = ChatVisibility::System;
        let rows = chat_rows(&c, &chat, &keys);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, "Set the time to 1000");
        chat.visibility = ChatVisibility::Hidden;
        assert!(chat_rows(&c, &chat, &keys).is_empty());
        // Java's page: 180 / 9 focused, 90 / 9 unfocused; Line Spacing 1 doubles rows.
        let mut chat = ChatOptions::default();
        assert_eq!((chat.lines_per_page(true), chat.lines_per_page(false)), (20, 10));
        chat.line_spacing = 1.0;
        assert_eq!(chat.lines_per_page(false), 5);
    }

    /// v1.8 Track 5: wrapped rows keep their styles; key binds show the
    /// reader's keys; Chat Colors off drops only what `§` codes styled.
    #[test]
    fn chat_rows_keep_styles_keys_and_colour_codes() {
        use voxelcraft::text::{GOLD, RED, Style};
        let mut line = Text::from("Press ");
        line.append(&Text::keybind("key.jump", &Style::color(GOLD)));
        line.push(" to jump ", &Style::default());
        line.push(&"§cred ".repeat(20), &Style::default().with_bold(true));
        let mut c = Console::default();
        c.push(line);
        let mut chat = ChatOptions::default();
        let rows = chat_rows(&c, &chat, &|k| if k == "key.jump" { "J".into() } else { k.into() });
        assert!(rows[0].0.starts_with("Press J to jump"), "{:?}", rows[0].0);
        assert_eq!(rows[0].0.style_at(6).color, Some(GOLD));
        assert!(rows.len() >= 2);
        let last = &rows[rows.len() - 1].0;
        assert_eq!((last.style_at(1).color, last.style_at(1).bold), (Some(RED), Some(false)), "the code's style");
        chat.colors = false;
        let rows = chat_rows(&c, &chat, &|k| k.into());
        let last = &rows[rows.len() - 1].0;
        assert_eq!((last.style_at(1).color, last.style_at(1).bold), (None, Some(true)), "Colors off: the line's own");
        assert_eq!(rows[0].0.style_at(6).color, Some(GOLD), "component colours stay");
    }

    #[test]
    fn send_command_feedback_silences_successes_but_never_failures() {
        let ok = || Ok("Set the time to 1000".to_string());
        assert_eq!(console_line(ok(), true).as_deref(), Some("Set the time to 1000"));
        assert_eq!(console_line(ok(), false), None);
        for feedback in [true, false] {
            let line = console_line(Err("unknown gamerule: x".into()), feedback).unwrap();
            assert_eq!(line, "Error: unknown gamerule: x");
            assert_eq!(line.style_at(0).color, Some(voxelcraft::text::RED), "failures are red");
        }
        assert!(voxelcraft::rules::GameRules::default().bool("send_command_feedback"), "Java default is true");
    }
}
