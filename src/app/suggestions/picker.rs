//! The chat's end-of-line suggestion list. Drawing and hit testing share
//! the same rectangle, including when a long command scrolls horizontally.

use super::{Console, Game};
use crate::render::ui::{Ui, WHITE, rgb, shade};
use voxelcraft::font;
use winit::keyboard::KeyCode;

const ROWS: usize = 10;
const ROW: f32 = 12.0;

pub(in crate::app) struct Picker {
    start: usize,
    words: Vec<String>,
    width: f32,
    selected: usize,
    first: usize,
    applied: bool,
}

struct Layout {
    x: f32,
    y: f32,
    width: f32,
    first: usize,
    rows: usize,
}

/// First byte visible in the input, reserving space for the caret.
fn input_start(input: &str, width: f32) -> usize {
    let mut left = width as i32 - 8 - font::ink_width("_");
    for (at, c) in input.char_indices().rev() {
        left -= font::advance(c);
        if left < 0 {
            return at + c.len_utf8();
        }
    }
    0
}

impl Picker {
    pub(super) fn new(start: usize, words: Vec<String>) -> Self {
        let width = words.iter().map(|s| font::width(s)).max().unwrap_or_default() as f32 + 7.0;
        Self { start, words, width, selected: 0, first: 0, applied: false }
    }

    pub(super) fn len(&self) -> usize {
        self.words.len()
    }

    fn cycle(&mut self, backwards: bool) {
        let step = if backwards { self.len() - 1 } else { 1 };
        self.selected = (self.selected + step) % self.len();
        self.first = self.first.clamp((self.selected + 1).saturating_sub(ROWS), self.selected);
        self.applied = false;
    }

    pub(super) fn apply(&mut self, input: &mut String) {
        // Cycling always replaces the same original argument, including
        // when the previous choice was shorter or longer.
        input.truncate(self.start);
        input.push_str(&self.words[self.selected]);
        self.applied = true;
    }

    fn layout(&self, input: &str, (w, h): (f32, f32)) -> Layout {
        let rows = self.len().min(ROWS).min(((h - 18.0) / ROW).max(1.0) as usize);
        let first = self.first.clamp((self.selected + 1).saturating_sub(rows), self.selected.min(self.len() - rows));
        let visible = input_start(input, w).min(self.start);
        let width = self.width.min((w - 4.0).max(1.0));
        let x = (2.0 + font::width(&input[visible..self.start]) as f32).min(w - width - 2.0).max(0.0);
        Layout { x, y: h - 16.0 - rows as f32 * ROW, width, first, rows }
    }

    fn draw(&self, ui: &mut Ui, input: &str) {
        let Layout { x, y, width, first, rows } = self.layout(input, ui.size());
        let height = rows as f32 * ROW;
        ui.rect(x, y, width, height, shade(0.86));
        for i in first..first + rows {
            let top = y + (i - first) as f32 * ROW;
            let color = if i == self.selected {
                ui.rect(x, top, width, ROW, rgb(0x343746));
                rgb(0xFFFF55)
            } else {
                rgb(0xCCCCCC)
            };
            ui.text_clipped(x + 2.0, top + 2.0, &self.words[i], color, (x, x + width - 3.0));
        }
        if self.len() > rows {
            let thumb = (height * rows as f32 / self.len() as f32).max(3.0);
            let top = (height - thumb) * first as f32 / (self.len() - rows) as f32;
            ui.rect(x + width - 2.0, y + top, 2.0, thumb, rgb(0xAAAAAA));
        }
    }
}

impl Layout {
    fn hit(&self, (x, y): (f32, f32)) -> Option<usize> {
        if x < self.x || x >= self.x + self.width || y < self.y || y >= self.y + self.rows as f32 * ROW {
            return None;
        }
        Some(self.first + ((y - self.y) / ROW) as usize)
    }
}

impl Console {
    pub(in crate::app) fn draw_input(&self, ui: &mut Ui) {
        let (w, h) = ui.size();
        let shown = &self.input[input_start(&self.input, w)..];
        if self.is_draft() {
            // v1.14 Track 9: `ChatScreen.formatChat`: grey and italic.
            let style = voxelcraft::text::Style::color(voxelcraft::text::GRAY).with_italic(true);
            ui.styled(4.0, h - 12.0, &voxelcraft::text::Text::styled(shown, &style), WHITE);
        } else {
            ui.text(4.0, h - 12.0, shown, WHITE);
        }
        let x = 4.0 + font::width(shown) as f32;
        if let Some(picker) = &self.suggestions {
            picker.draw(ui, &self.input);
            // Show only the part that can be appended to what was typed.
            if let Some(rest) = picker.words[picker.selected].strip_prefix(&self.input[picker.start..])
                && !rest.is_empty()
            {
                ui.rect(x, h - 13.0, 1.0, 10.0, WHITE);
                ui.text_clipped(x + 1.0, h - 12.0, rest, rgb(0xAAAAAA), (x, w - 4.0));
                return;
            }
        }
        ui.text(x, h - 12.0, "_", WHITE);
    }

    /// The first Tab accepts the highlighted row. Further Tabs cycle
    /// through alternatives until the line is edited or the list dismissed.
    pub(in crate::app) fn suggestion_key(&mut self, code: KeyCode, shift: bool) -> bool {
        let Some(picker) = &mut self.suggestions else { return false };
        match code {
            KeyCode::Escape => self.clear_suggestions(),
            KeyCode::ArrowUp | KeyCode::ArrowDown => picker.cycle(code == KeyCode::ArrowUp),
            KeyCode::Tab => {
                if picker.applied {
                    picker.cycle(shift);
                }
                picker.apply(&mut self.input);
                if picker.len() == 1 {
                    self.suggestions = None;
                }
            }
            _ => return false,
        }
        true
    }

    pub(in crate::app) fn pick_suggestion(&mut self, row: usize) {
        if let Some(picker) = &mut self.suggestions {
            picker.selected = row;
            picker.applied = false;
            self.suggestion_key(KeyCode::Tab, false);
        }
    }
}

impl Game {
    fn suggestion_hit(&self) -> Option<(Layout, usize)> {
        let picker = self.console.suggestions.as_ref()?;
        let scale = self.ui_scale();
        let (w, h) = self.ui_size();
        let bounds = picker.layout(&self.console.input, (w as f32 / scale, h as f32 / scale));
        let row = bounds.hit((self.cursor_px.0 / scale, self.cursor_px.1 / scale))?;
        Some((bounds, row))
    }

    pub(in crate::app) fn suggestion_under_mouse(&self) -> Option<usize> {
        self.suggestion_hit().map(|(_, row)| row)
    }

    pub(in crate::app) fn suggestion_hover(&mut self) {
        if let Some(row) = self.suggestion_under_mouse()
            && let Some(picker) = &mut self.console.suggestions
        {
            picker.selected = row;
            picker.applied = false;
        }
    }

    pub(in crate::app) fn suggestion_wheel(&mut self, delta: f64) -> bool {
        let Some((bounds, row)) = self.suggestion_hit() else { return false };
        let Some(picker) = &mut self.console.suggestions else { return false };
        if delta != 0.0 {
            picker.first = bounds.first.saturating_add_signed(-delta.signum() as isize).min(picker.len() - bounds.rows);
            picker.selected = picker.first + (row - bounds.first);
            picker.applied = false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_preview_then_replace_only_the_argument_and_escape_restores_history_keys() {
        let mut chat = Console { open: true, input: "/whitelist re".into(), ..Default::default() };
        chat.show_suggestions(11, vec!["reload".into(), "remove".into()], false);
        assert!(chat.suggestion_key(KeyCode::ArrowDown, false));
        assert_eq!(chat.input, "/whitelist re");
        assert!(chat.suggestion_key(KeyCode::Tab, false));
        assert_eq!(chat.input, "/whitelist remove");
        chat.suggestion_key(KeyCode::Tab, false);
        assert_eq!(chat.input, "/whitelist reload");
        chat.suggestion_key(KeyCode::Tab, true);
        assert_eq!(chat.input, "/whitelist remove");
        assert!(chat.suggestion_key(KeyCode::Escape, false));
        assert!(chat.open);
        assert!(!chat.suggestion_key(KeyCode::ArrowUp, false));
        assert!(!chat.suggestion_key(KeyCode::Escape, false));
    }

    #[test]
    fn click_uses_the_scrolled_row_even_after_horizontal_input_scrolling() {
        let prefix = format!("/execute as {} run ", "é".repeat(64));
        let mut chat = Console { open: true, input: format!("{prefix}t"), ..Default::default() };
        let words = (0..14).map(|n| format!("test{n}")).collect();
        chat.show_suggestions(prefix.len(), words, false);
        chat.suggestion_key(KeyCode::ArrowUp, false);
        let bounds = chat.suggestions.as_ref().unwrap().layout(&chat.input, (320.0, 180.0));
        assert!(bounds.x + bounds.width <= 320.0);
        assert_eq!(bounds.hit((bounds.x, bounds.y - 1.0)), None);
        let row = bounds.hit((bounds.x + 1.0, bounds.y + 2.0 * ROW)).unwrap();
        chat.pick_suggestion(row);
        assert_eq!(chat.input, format!("{prefix}test6"));
        assert!(chat.history.is_empty());
    }
}
