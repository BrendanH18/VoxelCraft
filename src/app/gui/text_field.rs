//! An editable one-line text field, like Java's edit box: a caret, a
//! selection, word jumps and the clipboard. Text is any character the font
//! draws (`voxelcraft::font::allowed`): ASCII, Latin-1 and Latin
//! Extended-A. The caret and selection are byte indices that always sit on
//! character boundaries, and the length limit counts characters.

use std::cell::Cell;

use winit::keyboard::KeyCode;

use super::style::{self, token};
use super::{Clipboard, Key, Rect};
use crate::render::ui::{Color, Ui, WHITE};

const TEXT: Color = [0.88, 0.88, 0.88, 1.0];
const DISABLED_TEXT: Color = [0.44, 0.44, 0.44, 1.0];
const SELECTION: Color = [0.0, 0.0, 1.0, 0.55];

/// Characters a field can hold.
pub(super) fn allowed(c: char) -> bool {
    voxelcraft::font::allowed(c)
}

#[derive(Clone, Debug)]
pub(in crate::app) struct TextField {
    text: String,
    /// Caret, as a byte index on a character boundary.
    cursor: usize,
    /// The other end of the selection; equal to `cursor` when nothing is selected.
    anchor: usize,
    /// Longest text in characters (Java's `maxLength`, in UTF-16 units,
    /// which is the same for every character the font draws).
    max: usize,
    /// Widest text in font pixels ([`voxelcraft::font::width`]), if limited:
    /// an edit that would pass it is refused whole, as Java's sign editor's
    /// `TextFieldHelper` refuses it. Text set from outside may be wider.
    max_width: Option<i32>,
    /// First character shown, moved to keep the caret in view.
    start: Cell<usize>,
    /// Grey text shown while the field is empty.
    hint: String,
    /// v1.0 R17b: drawn as a sign's line in this colour
    /// (`AbstractSignEditScreen`): centred, no box, no shadow.
    sign: Option<Color>,
    /// v1.0 R17c: the sign text's scale (`getSignTextScale`).
    sign_scale: f32,
}

impl TextField {
    pub fn new(max: usize) -> Self {
        Self {
            text: String::new(),
            cursor: 0,
            anchor: 0,
            max,
            max_width: None,
            start: Cell::new(0),
            hint: String::new(),
            sign: None,
            sign_scale: 1.0,
        }
    }

    pub fn with_text(text: &str, max: usize) -> Self {
        let mut field = Self::new(max);
        field.set(text);
        field
    }

    /// v1.0 R17b: draws the field as a line of sign text in `colour`.
    pub fn on_sign(mut self, colour: Color) -> Self {
        self.sign = Some(colour);
        self
    }

    /// v1.0 R17c: sign text drawn `k` times its size about the line's
    /// centre (0.9765628 on a standing or wall sign, as `SignEditScreen`).
    pub fn sign_scale(mut self, k: f32) -> Self {
        self.sign_scale = k;
        self
    }

    /// Limits typing to `width` font pixels (see `max_width`).
    pub fn max_width(mut self, width: i32) -> Self {
        self.max_width = Some(width);
        self
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Replaces the text and puts the caret at its end. Only the character
    /// set and length limit apply: a sign line wider than its width keeps
    /// every character.
    pub fn set(&mut self, text: &str) {
        self.text = text.chars().filter(|&c| allowed(c)).take(self.max).collect();
        self.cursor = self.text.len();
        self.anchor = self.cursor;
        self.start.set(0);
    }

    /// `EditBox.moveCursorToStart`: shows the beginning of a long text.
    pub fn move_to_start(&mut self) {
        self.cursor = 0;
        self.anchor = 0;
    }

    /// v1.6 Track 5: `EditBox.setValue`, which only cuts the text to the
    /// longest it takes; typing and pasting still filter
    /// (`insertText`'s `StringUtil.filterText`). The command block editor
    /// opens with this, so a `§` a command set with `/data` stays.
    pub fn set_unfiltered(&mut self, text: &str) {
        self.text = text.chars().take(self.max).collect();
        self.cursor = self.text.len();
        self.anchor = self.cursor;
        self.start.set(0);
    }

    /// The selected range, start first.
    pub fn selection(&self) -> (usize, usize) {
        (self.cursor.min(self.anchor), self.cursor.max(self.anchor))
    }

    pub fn selected(&self) -> &str {
        let (a, b) = self.selection();
        &self.text[a..b]
    }

    #[cfg(test)]
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.text.len();
    }

    /// Types `s` over the selection, dropping characters the field doesn't
    /// take and anything past its length limit.
    pub fn insert(&mut self, s: &str) {
        let (a, b) = self.selection();
        let kept = self.text.len() - (b - a);
        let room = self.max.saturating_sub(self.text[..a].chars().count() + self.text[b..].chars().count());
        let s: String = s.chars().filter(|&c| allowed(c)).take(room).collect();
        if let Some(max) = self.max_width {
            let mut next = String::with_capacity(kept + s.len());
            next.push_str(&self.text[..a]);
            next.push_str(&s);
            next.push_str(&self.text[b..]);
            if voxelcraft::font::width(&next) > max {
                return;
            }
        }
        self.delete_selection();
        self.text.insert_str(self.cursor, &s);
        self.cursor += s.len();
        self.anchor = self.cursor;
    }

    fn delete_selection(&mut self) -> bool {
        let (a, b) = self.selection();
        if a == b {
            return false;
        }
        self.text.replace_range(a..b, "");
        self.cursor = a;
        self.anchor = a;
        true
    }

    /// The character boundary before `i`.
    fn prev(&self, i: usize) -> usize {
        self.text[..i].char_indices().next_back().map_or(0, |(j, _)| j)
    }

    /// The character boundary after `i`.
    fn next(&self, i: usize) -> usize {
        self.text[i..].chars().next().map_or(i, |c| i + c.len_utf8())
    }

    fn move_to(&mut self, pos: usize, extend: bool) {
        self.cursor = pos.min(self.text.len());
        if !extend {
            self.anchor = self.cursor;
        }
    }

    /// Start of the word before `from`.
    fn word_left(&self, from: usize) -> usize {
        let b = self.text.as_bytes();
        let mut i = from;
        while i > 0 && b[i - 1] == b' ' {
            i -= 1;
        }
        while i > 0 && b[i - 1] != b' ' {
            i -= 1;
        }
        i
    }

    /// End of the word after `from` (and the spaces after it), as Java jumps.
    fn word_right(&self, from: usize) -> usize {
        let b = self.text.as_bytes();
        let mut i = from;
        while i < b.len() && b[i] != b' ' {
            i += 1;
        }
        while i < b.len() && b[i] == b' ' {
            i += 1;
        }
        i
    }

    /// Edits for a key press; returns whether the field used it.
    pub fn key(&mut self, key: &Key, clipboard: &mut dyn Clipboard) -> bool {
        let word = key.command || key.alt;
        match key.code {
            KeyCode::KeyA if key.command => self.select_all(),
            KeyCode::KeyC if key.command => {
                if !self.selected().is_empty() {
                    clipboard.set(self.selected());
                }
            }
            KeyCode::KeyX if key.command => {
                if !self.selected().is_empty() {
                    clipboard.set(self.selected());
                    self.delete_selection();
                }
            }
            KeyCode::KeyV if key.command => {
                if let Some(text) = clipboard.get() {
                    self.insert(&text);
                }
            }
            KeyCode::Backspace => {
                if !self.delete_selection() && self.cursor > 0 {
                    let to = if word { self.word_left(self.cursor) } else { self.prev(self.cursor) };
                    self.text.replace_range(to..self.cursor, "");
                    self.move_to(to, false);
                }
            }
            KeyCode::Delete => {
                if !self.delete_selection() && self.cursor < self.text.len() {
                    let to = if word { self.word_right(self.cursor) } else { self.next(self.cursor) };
                    self.text.replace_range(self.cursor..to, "");
                }
            }
            KeyCode::ArrowLeft => {
                let (a, b) = self.selection();
                let to = if word {
                    self.word_left(self.cursor)
                } else if !key.shift && a != b {
                    a
                } else {
                    self.prev(self.cursor)
                };
                self.move_to(to, key.shift);
            }
            KeyCode::ArrowRight => {
                let (a, b) = self.selection();
                let to = if word {
                    self.word_right(self.cursor)
                } else if !key.shift && a != b {
                    b
                } else {
                    self.next(self.cursor)
                };
                self.move_to(to, key.shift);
            }
            KeyCode::Home => self.move_to(0, key.shift),
            KeyCode::End => self.move_to(self.text.len(), key.shift),
            _ => match &key.text {
                Some(text) if !key.command => self.insert(text),
                _ => return false,
            },
        }
        true
    }

    /// Width the text gets inside a field `w` wide.
    fn inner(w: f32) -> f32 {
        w - 8.0
    }

    /// The first character to show so the caret stays inside `width`.
    fn visible_start(&self, width: f32) -> usize {
        let mut start = self.start.get().min(self.cursor).min(self.text.len());
        while !self.text.is_char_boundary(start) {
            start -= 1;
        }
        while start < self.cursor && Ui::text_width(&self.text[start..self.cursor]) > width {
            start = self.next(start);
        }
        // Show more on the left once text is deleted from the right.
        while start > 0 && Ui::text_width(&self.text[self.prev(start)..]) <= width {
            start = self.prev(start);
        }
        self.start.set(start);
        start
    }

    /// Puts the caret at the character boundary nearest `x` UI pixels from
    /// the field's left edge, clearing the selection.
    pub fn click(&mut self, x: f32) {
        let mut start = self.start.get().min(self.text.len());
        while !self.text.is_char_boundary(start) {
            start -= 1;
        }
        let x = x - 4.0;
        let at = |k: usize| if k == start { 0.0 } else { Ui::text_width(&self.text[start..k]) + 1.0 };
        let boundaries = self.text[start..].char_indices().map(|(i, _)| start + i).chain([self.text.len()]);
        let pos = boundaries.min_by(|&a, &b| (at(a) - x).abs().total_cmp(&(at(b) - x).abs()));
        self.move_to(pos.unwrap_or(self.text.len()), false);
    }

    /// Java's look: a black box with a grey border, white when focused, and
    /// a blinking caret.
    /// v0.18 Track 2: the text alone, white, from `x` in `w` pixels, with
    /// the caret (the anvil's borderless, always-focused name box).
    pub fn draw_plain(&self, ui: &mut Ui, [x, y, w, _]: Rect, caret: bool) {
        let start = self.visible_start(w);
        let shown = &self.text[start..];
        let mut end = shown.len();
        while end > 0 && Ui::text_width(&shown[..end]) > w {
            end = shown[..end].char_indices().next_back().map_or(0, |(j, _)| j);
        }
        ui.text(x, y, &shown[..end], WHITE);
        if caret {
            let at = self.cursor.clamp(start, start + end);
            let cx = if at == start { x } else { x + Ui::text_width(&self.text[start..at]) + 1.0 };
            if self.cursor == self.text.len() {
                ui.text(cx, y, "_", WHITE);
            } else {
                ui.rect(cx - 1.0, y - 1.0, 1.0, 10.0, WHITE);
            }
        }
    }

    /// v1.0 R17b: `extractSignText` for one line: the whole line centred
    /// on the rect, the caret an underscore after the text or a bar of the
    /// line's height before a character, the selection behind it.
    fn draw_sign_line(&self, ui: &mut Ui, [x, y, w, _]: Rect, colour: Color, focused: bool, caret: bool) {
        let k = self.sign_scale;
        // v1.0 R17c: Java scales the text about the sign's centre line.
        let centre = (x + w / 2.0).floor();
        let left = centre - (Ui::text_width(&self.text) / 2.0).floor() * k;
        ui.text_flat_scaled(left, y, &self.text, colour, k);
        let at = |i: usize| if i == 0 { 0.0 } else { (Ui::text_width(&self.text[..i]) + 1.0) * k };
        let (a, b) = self.selection();
        if focused && a != b {
            ui.rect(left + at(a) - k, y - k, at(b) - at(a), 10.0 * k, SELECTION);
        }
        if caret {
            let cx = left + at(self.cursor);
            if self.cursor == self.text.len() {
                ui.text_flat_scaled(cx, y, "_", colour, k);
            } else {
                ui.rect(cx - k, y - k, k, 10.0 * k, [colour[0], colour[1], colour[2], 1.0]);
            }
        }
    }

    pub fn draw(&self, ui: &mut Ui, [x, y, w, h]: Rect, focused: bool, caret: bool, enabled: bool) {
        if let Some(colour) = self.sign {
            self.draw_sign_line(ui, [x, y, w, h], colour, focused, caret);
            return;
        }
        style::rounded(ui, [x, y, w, h], style::srgb(token::MENU_LINE));
        let edge = if focused { token::TEXT } else { token::MENU_LIGHT };
        style::rounded_outline(ui, [x, y, w, h], style::srgb(edge));
        let width = Self::inner(w);
        let (tx, ty) = (x + 4.0, y + ((h - 8.0) / 2.0).floor());
        // The hint stays until something is typed, so a field focused from
        // the start still says what it is for.
        let hinting = self.text.is_empty() && !self.hint.is_empty();
        if hinting {
            ui.text(tx, ty, &super::fit(&self.hint, width), style::srgb(token::MENU_DIM));
        }
        let start = self.visible_start(width);
        let shown = &self.text[start..];
        let mut end = shown.len();
        while end > 0 && Ui::text_width(&shown[..end]) > width {
            end = shown[..end].char_indices().next_back().map_or(0, |(j, _)| j);
        }
        let shown = &shown[..end];
        ui.text(tx, ty, shown, if enabled { TEXT } else { DISABLED_TEXT });
        let offset = |i: usize| {
            let i = i.clamp(start, start + end);
            if i == start { 0.0 } else { Ui::text_width(&self.text[start..i]) + 1.0 }
        };
        let (a, b) = self.selection();
        if focused && a != b {
            let (sx, ex) = (offset(a), offset(b));
            ui.rect(tx + sx - 1.0, ty - 1.0, ex - sx, 10.0, SELECTION);
        }
        if caret && enabled {
            let cx = tx + offset(self.cursor);
            if self.cursor == self.text.len() && !hinting {
                ui.text(cx, ty, "_", TEXT);
            } else {
                ui.rect(cx - 1.0, ty - 1.0, 1.0, 10.0, [0.82, 0.82, 0.82, 1.0]);
            }
        }
    }
}
