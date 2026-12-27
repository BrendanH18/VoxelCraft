//! v0.15 Track B book screens on the menu toolkit: the book and quill's
//! editor and sign screen (`BookEditScreen`, `BookSignScreen`), and the
//! reader for a written book in hand or a book on a lectern
//! (`BookViewScreen`, `LecternScreen`). Like every menu here they pause an
//! unshared world. Saving and the lectern's buttons go through the shared
//! session rules (`session::books`); a LAN client sends them to the host.

use glam::IVec3;

use super::Game;
use super::gui::{BUTTON_H, Key, Look, Rect, Screen, Size, Step, TextField, Widget, style};
use crate::render::ui::Ui;
use voxelcraft::content::books;
use voxelcraft::inventory::components::{WRITABLE_MAX_PAGES, WRITABLE_PAGE_LENGTH};
use voxelcraft::session::interact::Used;
use winit::keyboard::KeyCode;

/// `BookViewScreen.IMAGE_WIDTH`/`IMAGE_HEIGHT`, the page text's offsets
/// from the book's top left, which `backgroundTop` puts 2 pixels down.
const IMAGE: f32 = 192.0;
const TOP: f32 = 2.0;
const TEXT_X: f32 = 36.0;
const TEXT_Y: f32 = TOP + 30.0;
const LINE: f32 = 9.0;
/// The page text's colour.
const INK: [f32; 4] = crate::render::ui::rgb(0x000000);

fn book_left(sw: f32) -> f32 {
    ((sw - IMAGE) / 2.0).floor()
}

/// v1.0 R17b: the open book as `book.png` lays it out at the book's top
/// left: the cover from x 20 to 165 and y 1 to 180 (a dark edge, then the
/// leather), the page inside it. v1.0 R17c: painted (`render::book_art`:
/// grained leather, aged paper, the stitched binding and the curled
/// corner), original art in the texture's layout and colours.
fn draw_book(ui: &mut Ui, left: f32) {
    use crate::render::book_art::{BOOK_ORIGIN, BOOK_RECT};
    let (x, y) = (left + BOOK_ORIGIN.0, TOP + BOOK_ORIGIN.1 - 2.0);
    let r = BOOK_RECT;
    let part = [r.x as f32, r.y as f32, r.w as f32, r.h as f32];
    ui.image(x, y, r.w as f32, r.h as f32, part, crate::render::ui::WHITE);
}

/// The book's page and its indicator, as `BookViewScreen.visitText` lays
/// them out: the indicator right-aligned at x 148, y 16, and at most 14
/// lines (`128 / 9`) from (36, 30), all in black.
pub(super) fn draw_page(game: &Game, ui: &mut Ui, sw: f32, page: &str, index: usize, count: usize, caret: bool) {
    let left = book_left(sw);
    draw_book(ui, left);
    let indicator = format!("Page {} of {}", index + 1, count.max(1));
    ui.text_flat(left + 148.0 - Ui::text_width(&indicator), TOP + 16.0, &indicator, INK);
    // v1.12 Track 6: a written book's page with styles (`BookViewScreen`:
    // `font.split(page, 114)`, drawn black without a shadow where the
    // page sets no colour).
    if let Some(text) = voxelcraft::text::read_styled_line(page) {
        let text = text.with_keys(|key| game.settings.keys.key_name(key));
        let lines = voxelcraft::text::wrap(&text, books::PAGE_WIDTH as i32);
        for (i, line) in lines.iter().take(books::PAGE_LINES).enumerate() {
            ui.styled_with(left + TEXT_X, TEXT_Y + i as f32 * LINE, line, INK, false, 1.0);
        }
        return;
    }
    let lines = books::wrap(page, books::PAGE_WIDTH, Ui::text_width);
    for (i, line) in lines.iter().take(books::PAGE_LINES).enumerate() {
        ui.text_flat(left + TEXT_X, TEXT_Y + i as f32 * LINE, line, INK);
    }
    // A saved or command-written page can exceed the editor's line limit.
    if caret && lines.len() <= books::PAGE_LINES {
        let last = lines.last().map_or("", String::as_str);
        let row = lines.len().saturating_sub(1) as f32;
        ui.text_flat(left + TEXT_X + Ui::text_width(last), TEXT_Y + row * LINE, "_", INK);
    }
}

/// The page buttons (`PageButton` at x 43 and 116, y 157 from the book's
/// top), drawn by [`draw_page_arrow`].
fn page_buttons<Id>(sw: f32, back: Id, forward: Id, show_back: bool, show_forward: bool) -> Vec<Widget<Id>> {
    let left = book_left(sw);
    let mut out = Vec::new();
    if show_back {
        out.push(Widget::custom(back, [left + 43.0, TOP + 157.0, 23.0, 13.0]));
    }
    if show_forward {
        out.push(Widget::custom(forward, [left + 116.0, TOP + 157.0, 23.0, 13.0]));
    }
    out
}

/// v1.0 R17b: `PageButton`'s arrow (`widget/page_forward`, 23 x 13, and
/// `page_backward` mirrored), paper-coloured, red while hovered or
/// focused: a curled shaft into a head. Original drawing in the sprites'
/// colours.
fn draw_page_arrow(ui: &mut Ui, [x, y, w, _]: Rect, forward: bool, look: Look) {
    let (edge, fill) = if look.hot() {
        (style::srgb(0xCE1F00), style::srgb(0xE58A62))
    } else {
        (style::srgb(0xC5B091), style::srgb(0xFDF6E5))
    };
    // Rows of (start, length) from the left, for the forward arrow.
    const HEAD: [(f32, f32); 8] =
        [(14.0, 7.0), (13.0, 8.0), (14.0, 7.0), (15.0, 6.0), (14.0, 7.0), (13.0, 8.0), (13.0, 4.0), (16.0, 3.0)];
    const SHAFT: [(f32, f32); 5] = [(6.0, 1.0), (5.0, 3.0), (4.0, 5.0), (3.0, 11.0), (4.0, 10.0)];
    let at = |sx: f32, len: f32| if forward { x + sx } else { x + w - sx - len };
    for (row, &(sx, len)) in HEAD.iter().enumerate() {
        ui.rect(at(sx, len), y + 2.0 + row as f32, len, 1.0, edge);
        if len > 2.0 {
            ui.rect(at(sx + 1.0, len - 2.0), y + 2.0 + row as f32, len - 2.0, 1.0, fill);
        }
    }
    for (row, &(sx, len)) in SHAFT.iter().enumerate() {
        ui.rect(at(sx, len), y + 4.0 + row as f32, len, 1.0, edge);
        if len > 2.0 {
            ui.rect(at(sx + 1.0, len - 2.0), y + 4.0 + row as f32, len - 2.0, 1.0, fill);
        }
    }
    ui.rect(at(5.0, 9.0), y + 9.0, 9.0, 1.0, edge);
    ui.rect(at(6.0, 8.0), y + 10.0, 8.0, 1.0, edge);
}

// ---- Book and quill ---------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum EditId {
    Back,
    Forward,
    Sign,
    Done,
    Title,
    Finalize,
    Cancel,
}

pub(super) struct BookEdit {
    /// Hotbar slot or `session::books::OFFHAND_SLOT`.
    slot: usize,
    pages: Vec<String>,
    page: usize,
    /// The sign screen's title box, while signing.
    signing: Option<TextField>,
    /// R15c (AUT-04c): `MultiLineEditBox`'s cursor and the selection's other
    /// end, byte offsets into the current page (on a character boundary).
    caret: usize,
    anchor: usize,
}

/// R15c (AUT-04c): the byte span of each wrapped line of `page`, in order
/// ([`books::wrap`]'s lines found in the page).
fn line_spans(page: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut pos = 0;
    for line in books::wrap(page, books::PAGE_WIDTH, Ui::text_width) {
        // A wrapped line starts after the spaces its break dropped.
        let start = pos + page[pos..].find(line.as_str()).unwrap_or(0);
        pos = start + line.len();
        spans.push((start, pos));
        // A paragraph's newline ends its last line.
        if page[pos..].starts_with('\n') {
            pos += 1;
        }
    }
    spans
}

/// The wrapped line holding byte `at`, and its span.
fn line_of(spans: &[(usize, usize)], at: usize) -> (usize, (usize, usize)) {
    let i = spans.iter().rposition(|&(start, _)| start <= at).unwrap_or(0);
    (i, spans.get(i).copied().unwrap_or((0, 0)))
}

fn prev_char(s: &str, at: usize) -> usize {
    s[..at].char_indices().next_back().map_or(0, |(i, _)| i)
}

fn next_char(s: &str, at: usize) -> usize {
    s[at..].chars().next().map_or(at, |c| at + c.len_utf8())
}

impl BookEdit {
    fn current(&mut self) -> &mut String {
        &mut self.pages[self.page]
    }

    /// `MultiLineEditBox.setValue` on a page change: the cursor at the end.
    fn caret_to_end(&mut self) {
        self.caret = self.pages[self.page].len();
        self.anchor = self.caret;
    }

    fn selection(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }

    /// Removes the selection; whether there was one.
    fn delete_selection(&mut self) -> bool {
        let (a, b) = self.selection();
        if a == b {
            return false;
        }
        self.current().replace_range(a..b, "");
        self.caret = a;
        self.anchor = a;
        true
    }

    /// Moves the cursor, extending the selection with Shift
    /// (`Textfield.seekCursor`).
    fn seek(&mut self, to: usize, shift: bool) {
        self.caret = to;
        if !shift {
            self.anchor = to;
        }
    }

    /// `MultiLineEditBox.renderContents`: the selection highlighted behind
    /// the text, and the cursor blinking every 300 ms in the text's colour:
    /// a bar inside a line, `_` at its end.
    fn draw_cursor(&self, ui: &mut Ui, sw: f32) {
        let page = &self.pages[self.page];
        let left = book_left(sw);
        let spans = line_spans(page);
        let (a, b) = self.selection();
        for (i, &(s, e)) in spans.iter().enumerate().take(books::PAGE_LINES) {
            let (from, to) = (a.max(s), b.min(e));
            if from < to {
                let (x0, x1) = (Ui::text_width(&page[s..from]), Ui::text_width(&page[s..to]));
                let y = TEXT_Y + i as f32 * LINE - 1.0;
                ui.rect(left + TEXT_X + x0, y, x1 - x0, LINE, [0.0, 0.0, 1.0, 0.45]);
            }
        }
        let millis = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        if !(millis / 300).is_multiple_of(2) {
            return;
        }
        let (row, (s, e)) = line_of(&spans, self.caret);
        if row >= books::PAGE_LINES {
            return;
        }
        let x = left + TEXT_X + Ui::text_width(&page[s..self.caret.clamp(s, page.len())]);
        let y = TEXT_Y + row as f32 * LINE;
        if self.caret >= e {
            ui.text_flat(x, y, "_", INK);
        } else {
            ui.rect(x, y - 1.0, 1.0, LINE + 1.0, INK);
        }
    }

    /// `MultiLineEditBox.seekCursorLine`: the same x on the line above or
    /// below.
    fn line_step(&self, down: bool) -> usize {
        let page = &self.pages[self.page];
        let spans = line_spans(page);
        let (i, (start, _)) = line_of(&spans, self.caret);
        let x = Ui::text_width(&page[start..self.caret]);
        let target = if down { i + 1 } else { i.wrapping_sub(1) };
        let Some(&(s, e)) = spans.get(target) else {
            return if down { page.len() } else { 0 };
        };
        let mut at = s;
        while at < e && Ui::text_width(&page[s..next_char(page, at)]) <= x {
            at = next_char(page, at);
        }
        at
    }

    /// `MultiLineEditBox`'s limits: 1024 characters and 14 lines a page.
    fn fits(page: &str) -> bool {
        page.encode_utf16().count() <= WRITABLE_PAGE_LENGTH
            && books::wrap(page, books::PAGE_WIDTH, Ui::text_width).len() <= books::PAGE_LINES
    }

    /// Types `text` at the cursor over the selection, a character at a time
    /// while the page still fits (`MultiLineEditBox.insertText`).
    fn insert(&mut self, text: &str) {
        self.delete_selection();
        for c in text.chars().filter(|&c| c == '\n' || voxelcraft::font::allowed(c)) {
            let mut next = self.current().clone();
            next.insert(self.caret, c);
            if Self::fits(&next) {
                *self.current() = next;
                self.caret += c.len_utf8();
                self.anchor = self.caret;
            }
        }
    }

    /// `pageForward`: past the last page a new one is added (up to 100).
    fn forward(&mut self) {
        if self.page + 1 >= self.pages.len() && self.pages.len() < WRITABLE_MAX_PAGES {
            self.pages.push(String::new());
        }
        self.page = (self.page + 1).min(self.pages.len() - 1);
        self.caret_to_end();
    }

    fn back_page(&mut self) {
        self.page = self.page.saturating_sub(1);
        self.caret_to_end();
    }

    /// `eraseEmptyTrailingPages`.
    fn trimmed(&self) -> Vec<String> {
        let mut pages = self.pages.clone();
        while pages.last().is_some_and(String::is_empty) {
            pages.pop();
        }
        pages
    }
}

impl Screen<Game> for BookEdit {
    type Id = EditId;

    fn draw_custom(&self, _: &Game, ui: &mut Ui, id: EditId, rect: Rect, look: Look) {
        draw_page_arrow(ui, rect, id != EditId::Back, look);
    }

    fn title(&self, _: &Game) -> String {
        // The painted page already uses the title row for its counter.
        String::new()
    }

    fn widgets(&self, _: &Game, (sw, _): Size) -> Vec<Widget<EditId>> {
        let cx = (sw / 2.0).floor();
        let top = IMAGE + 4.0;
        if let Some(title) = &self.signing {
            let blank = title.text().trim().is_empty();
            return vec![
                Widget::field(EditId::Title, [cx - 60.0, 60.0, 120.0, 14.0]),
                Widget::button(EditId::Finalize, [cx - 100.0, top, 98.0, BUTTON_H], "Sign and Close").enabled(!blank),
                Widget::button(EditId::Cancel, [cx + 2.0, top, 98.0, BUTTON_H], "Cancel"),
            ];
        }
        let mut out = page_buttons(sw, EditId::Back, EditId::Forward, self.page > 0, true);
        out.push(Widget::button(EditId::Sign, [cx - 100.0, top, 98.0, BUTTON_H], "Sign"));
        out.push(Widget::button(EditId::Done, [cx + 2.0, top, 98.0, BUTTON_H], "Done"));
        out
    }

    fn activate(&mut self, game: &mut Game, id: EditId) -> Step<Game> {
        match id {
            EditId::Back => self.back_page(),
            EditId::Forward => self.forward(),
            EditId::Sign => self.signing = Some(TextField::new(books::SIGN_TITLE_LENGTH)),
            EditId::Cancel => self.signing = None,
            EditId::Done => {
                game.finish_book_edit(self.slot, self.trimmed(), None);
                return Step::Close;
            }
            EditId::Title | EditId::Finalize => {
                let title = self.signing.as_ref().map(|t| t.text().trim().to_string()).unwrap_or_default();
                if !title.is_empty() {
                    game.finish_book_edit(self.slot, self.pages.clone(), Some(title));
                    return Step::Close;
                }
            }
        }
        Step::Stay
    }

    fn back(&mut self, _: &mut Game) -> Step<Game> {
        // Java's book screens close on Escape without sending the pages.
        if self.signing.take().is_some() { Step::Stay } else { Step::Close }
    }

    fn field(&mut self, id: EditId) -> Option<&mut TextField> {
        (id == EditId::Title).then_some(self.signing.as_mut()?)
    }

    fn field_ref(&self, id: EditId) -> Option<&TextField> {
        (id == EditId::Title).then_some(self.signing.as_ref()?)
    }

    fn initial_focus(&self) -> Option<EditId> {
        None
    }

    /// The page takes typing at the cursor, Backspace and Delete, the arrow
    /// keys, Home and End (Shift selecting), Ctrl+A, C, X and V, Enter (a
    /// new line) and Page Up / Page Down (`BookEditScreen.keyPressed` and
    /// `MultiLineEditBox`, R15c).
    fn typed(&mut self, _: &mut Game, key: &Key) -> bool {
        use super::gui::{Clipboard, SystemClipboard};
        if self.signing.is_some() {
            return false;
        }
        let shift = key.shift;
        let len = self.pages[self.page].len();
        match key.code {
            KeyCode::Backspace => {
                if !self.delete_selection() && self.caret > 0 {
                    let (at, caret) = (prev_char(&self.pages[self.page], self.caret), self.caret);
                    self.current().replace_range(at..caret, "");
                    self.seek(at, false);
                }
            }
            KeyCode::Delete => {
                if !self.delete_selection() && self.caret < len {
                    let (at, caret) = (next_char(&self.pages[self.page], self.caret), self.caret);
                    self.current().replace_range(caret..at, "");
                }
            }
            KeyCode::ArrowLeft => {
                let (a, _) = self.selection();
                let to = if !shift && a != self.caret.max(self.anchor) {
                    a
                } else {
                    prev_char(&self.pages[self.page], self.caret)
                };
                self.seek(to, shift);
            }
            KeyCode::ArrowRight => {
                let (_, b) = self.selection();
                let to = if !shift && b != self.caret.min(self.anchor) {
                    b
                } else {
                    next_char(&self.pages[self.page], self.caret)
                };
                self.seek(to, shift);
            }
            KeyCode::ArrowUp => self.seek(self.line_step(false), shift),
            KeyCode::ArrowDown => self.seek(self.line_step(true), shift),
            KeyCode::Home | KeyCode::End if key.command => {
                self.seek(if key.code == KeyCode::Home { 0 } else { len }, shift);
            }
            KeyCode::Home | KeyCode::End => {
                let (_, (start, end)) = line_of(&line_spans(&self.pages[self.page]), self.caret);
                self.seek(if key.code == KeyCode::Home { start } else { end }, shift);
            }
            KeyCode::KeyA if key.command => {
                self.anchor = 0;
                self.caret = len;
            }
            KeyCode::KeyC | KeyCode::KeyX if key.command => {
                let (a, b) = self.selection();
                if a != b {
                    SystemClipboard.set(&self.pages[self.page][a..b]);
                    if key.code == KeyCode::KeyX {
                        self.delete_selection();
                    }
                }
            }
            KeyCode::KeyV if key.command => {
                if let Some(text) = SystemClipboard.get() {
                    self.insert(&text);
                }
            }
            KeyCode::Enter | KeyCode::NumpadEnter => self.insert("\n"),
            KeyCode::PageUp => self.back_page(),
            KeyCode::PageDown => self.forward(),
            KeyCode::Escape | KeyCode::Tab => return false,
            _ => match &key.text {
                Some(text) if !key.command => self.insert(text),
                _ => return false,
            },
        }
        true
    }

    /// Closes if the book left the hand.
    fn tick(&mut self, game: &mut Game) -> Step<Game> {
        if game.book_in_slot(self.slot).is_none_or(|s| s.item != books::WRITABLE_BOOK) {
            return Step::Close;
        }
        Step::Stay
    }

    fn background(&self, game: &Game, ui: &mut Ui, (sw, sh): Size) {
        ui.rect(0.0, 0.0, sw, sh, [0.0, 0.0, 0.0, 0.45]);
        if self.signing.is_some() {
            draw_book(ui, book_left(sw));
            let cx = (sw / 2.0).floor();
            let label = "Enter Book Title:";
            ui.text_flat(cx - Ui::text_width(label) / 2.0, 46.0, label, INK);
            // BookSignScreen shows the plain profile name. Local profiles
            // can be longer than Java's, so fit the entire byline on the page.
            let by = format!("by {}", game.lan.profile);
            let width = Ui::text_width(&by);
            let scale = (books::PAGE_WIDTH / width).min(1.0);
            ui.text_flat_scaled(cx - width * scale / 2.0, 80.0, &by, [0.3, 0.3, 0.3, 1.0], scale);
            let note = "Note! When you sign the book, it";
            ui.text_flat(cx - Ui::text_width(note) / 2.0, 108.0, note, INK);
            let note = "will no longer be editable.";
            ui.text_flat(cx - Ui::text_width(note) / 2.0, 117.0, note, INK);
        } else {
            draw_page(game, ui, sw, &self.pages[self.page], self.page, self.pages.len(), false);
            self.draw_cursor(ui, sw);
        }
    }
}

// ---- Reading: a written book in hand, or a lectern --------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ViewId {
    Back,
    Forward,
    Take,
    Done,
}

pub(super) struct BookView {
    /// The lectern being read, or `None` for a book in hand.
    lectern: Option<IVec3>,
    /// A remote lectern holds only its current page on the client.
    pages: Option<&'static [String]>,
    count: usize,
    page: usize,
}

pub(super) struct RemotePage {
    pos: IVec3,
    page: usize,
    count: usize,
    text: String,
}

impl Screen<Game> for BookView {
    type Id = ViewId;

    fn draw_custom(&self, _: &Game, ui: &mut Ui, id: ViewId, rect: Rect, look: Look) {
        draw_page_arrow(ui, rect, id != ViewId::Back, look);
    }

    fn title(&self, _: &Game) -> String {
        String::new()
    }

    fn widgets(&self, game: &Game, (sw, _): Size) -> Vec<Widget<ViewId>> {
        let cx = (sw / 2.0).floor();
        let count = self.count.max(1);
        let mut out = page_buttons(sw, ViewId::Back, ViewId::Forward, self.page > 0, self.page + 1 < count);
        let top = IMAGE + 4.0;
        if self.lectern.is_some() && game.session.mode.can_build() {
            // `LecternScreen.createMenuControls`: Done and Take Book, or
            // only Done for who can't build.
            out.push(Widget::button(ViewId::Done, [cx - 100.0, top, 98.0, BUTTON_H], "Done"));
            out.push(Widget::button(ViewId::Take, [cx + 2.0, top, 98.0, BUTTON_H], "Take Book"));
        } else {
            out.push(Widget::button(ViewId::Done, [cx - 100.0, top, 200.0, BUTTON_H], "Done"));
        }
        out
    }

    fn activate(&mut self, game: &mut Game, id: ViewId) -> Step<Game> {
        let count = self.count.max(1);
        let page = match id {
            ViewId::Back => self.page.saturating_sub(1),
            ViewId::Forward => (self.page + 1).min(count - 1),
            ViewId::Take => {
                if let Some(pos) = self.lectern {
                    game.lectern_take(pos);
                }
                return self.back(game);
            }
            ViewId::Done => return self.back(game),
        };
        if page != self.page {
            // v1.0 second gap round R15: `PageButton.playDownSound`, the
            // page turn as a UI sound (a lectern also plays level event
            // 1043 at the block for everyone near).
            game.audio.env(voxelcraft::env_cues::Cue::BookPageTurn, None);
            // A spectator's press turns no lectern's page.
            if self.lectern.is_some() && !game.session.mode.can_interact() {
                return Step::Stay;
            }
            self.page = page;
            if let Some(pos) = self.lectern {
                game.lectern_page(pos, page);
            }
        }
        Step::Stay
    }

    /// v1.0 gap Track 8c: a lectern's book is `LecternScreen`, which
    /// isn't a pause screen, so a Nether portal closes it and (Track 8d)
    /// an unshared world goes on behind it; a book in hand
    /// (`BookViewScreen`) pauses and stays.
    fn pauses(&self) -> bool {
        self.lectern.is_none()
    }

    fn back(&mut self, game: &mut Game) -> Step<Game> {
        if self.pages.is_none() && game.lan.lectern.take().is_some() {
            game.lan_command("lectern_close");
        }
        Step::Close
    }

    fn typed(&mut self, game: &mut Game, key: &Key) -> bool {
        let id = match key.code {
            KeyCode::PageUp => ViewId::Back,
            KeyCode::PageDown => ViewId::Forward,
            _ => return false,
        };
        let _ = self.activate(game, id);
        true
    }

    /// A lectern's page follows the block entity (another reader may turn
    /// it); the screen closes when the book goes.
    fn tick(&mut self, game: &mut Game) -> Step<Game> {
        if let Some(pos) = self.lectern {
            if self.pages.is_none() {
                let Some(remote) = game.lan.lectern.as_ref().filter(|r| r.pos == pos) else { return Step::Close };
                self.page = remote.page;
                self.count = remote.count;
            } else {
                if game.session.vitals.is_dead() || game.session.usable_lectern(&game.world, pos).is_err() {
                    return Step::Close;
                }
                let Some(l) = game.world.lectern_at(pos) else { return Step::Close };
                self.pages = Some(books::page_slice(&l.book));
                self.count = l.pages();
                self.page = l.page;
            }
        }
        Step::Stay
    }

    fn background(&self, game: &Game, ui: &mut Ui, (sw, sh): Size) {
        ui.rect(0.0, 0.0, sw, sh, [0.0, 0.0, 0.0, 0.45]);
        if let Some(pages) = self.pages {
            let page = pages.get(self.page).map_or("", String::as_str);
            draw_page(game, ui, sw, page, self.page, self.count, false);
        } else if let Some(remote) = &game.lan.lectern {
            draw_page(game, ui, sw, &remote.text, remote.page, remote.count, false);
        }
    }
}

impl Game {
    /// Local and remote input both reach this point after the off-hand
    /// swap is undone, before sending an inventory or opening a screen.
    pub(super) fn resolve_book_use(&mut self, player: Option<&str>, used: Used) {
        if self.lan.client.is_some() {
            return;
        }
        match used {
            Used::OpenBook { slot }
                if slot < voxelcraft::inventory::HOTBAR_SLOTS || slot == voxelcraft::inventory::OFFHAND =>
            {
                let stack = match player {
                    Some(name) => self.agents.players.get(name).and_then(|b| b.agent.session.inventory.get(slot)),
                    None => self.book_in_slot(slot),
                };
                if stack.as_ref().and_then(books::written).is_none_or(|book| book.resolved) {
                    return;
                }
                let level = player.map_or_else(|| self.host_level(), |name| self.player_level(name));
                self.with_command_server(player, |server, i| server.resolve_held_book(i, level, slot));
            }
            Used::LecternBook { cell } | Used::Lectern { cell }
                if self.world.lectern_at(cell).and_then(|l| books::written(&l.book)).is_some_and(|b| !b.resolved) =>
            {
                self.with_command_server(None, |server, _| server.resolve_lectern_book(server.dimension, cell));
            }
            _ => {}
        }
    }

    /// The world save and chunk readers run without a command source.
    /// Finish legacy lecterns once all the levels are available.
    pub(super) fn resolve_loaded_books(&mut self) {
        if self.lan.client.is_some() {
            return;
        }
        let mut loaded = Vec::new();
        for (dimension, world) in std::iter::once((self.dimension, &mut self.world))
            .chain(self.levels.iter_mut().map(|l| (l.dimension, &mut l.world)))
        {
            loaded.extend(world.take_loaded_books().into_iter().map(|pos| (dimension, pos)));
        }
        if !loaded.is_empty() {
            self.with_command_server(None, |server, _| {
                for (dimension, pos) in loaded {
                    server.resolve_lectern_book(dimension, pos);
                }
            });
        }
    }

    /// The stack in a book slot (hotbar index or the off-hand).
    pub(super) fn book_in_slot(&self, slot: usize) -> Option<crate::inventory::Stack> {
        if slot == voxelcraft::session::books::OFFHAND_SLOT {
            self.session.inventory.offhand
        } else {
            self.session.inventory.slots.get(slot).copied().flatten()
        }
    }

    /// `Player.openItemGui`: the editor for a book and quill, the reader
    /// for a written book. `slot` is a hotbar index or the off-hand.
    pub(super) fn open_held_book(&mut self, slot: usize) -> bool {
        self.resolve_book_use(None, Used::OpenBook { slot });
        let Some(stack) = self.book_in_slot(slot) else { return false };
        if stack.item == books::WRITABLE_BOOK {
            let mut pages = books::writable_pages(&stack).to_vec();
            if pages.is_empty() {
                pages.push(String::new());
            }
            let end = pages.first().map_or(0, String::len);
            self.open_game_screen(BookEdit { slot, pages, page: 0, signing: None, caret: end, anchor: end });
            true
        } else if stack.item == books::WRITTEN_BOOK {
            let pages = books::page_slice(&stack);
            self.open_game_screen(BookView { lectern: None, pages: Some(pages), count: pages.len(), page: 0 });
            true
        } else {
            false
        }
    }

    /// `LecternBlock.openScreen`.
    pub(super) fn open_lectern(&mut self, pos: IVec3) {
        self.resolve_book_use(None, Used::Lectern { cell: pos });
        let Some(l) = self.world.lectern_at(pos) else { return };
        let pages = books::page_slice(&l.book);
        self.open_game_screen(BookView { lectern: Some(pos), pages: Some(pages), count: pages.len(), page: l.page });
    }

    pub(super) fn receive_lectern_page(&mut self, pos: IVec3, open: bool, page: usize, count: usize, text: String) {
        if !open && self.lan.lectern.as_ref().is_none_or(|r| r.pos != pos) {
            return;
        }
        self.lan.lectern = (count != 0).then_some(RemotePage { pos, page, count, text });
        if open {
            self.open_game_screen(BookView { lectern: Some(pos), pages: None, count, page });
        }
    }

    /// The editor closed with Done (`title` `None`) or Sign and Close.
    pub(super) fn finish_book_edit(&mut self, slot: usize, pages: Vec<String>, title: Option<String>) {
        if self.lan.client.is_some() {
            // The host edits the peer's selected slot, or its off-hand when
            // the book was opened from there (issue #92). A whole book is
            // too long for a command, so it has its own packet (issue #97).
            let offhand = slot == voxelcraft::session::books::OFFHAND_SLOT;
            self.lan_send(voxelcraft::lan::Packet::Book { pages, title, offhand });
            return;
        }
        let result = match title {
            Some(t) => self.session.sign_book(slot, &pages, &t, &self.lan.profile),
            None => self.session.edit_book(slot, &pages),
        };
        if let Err(e) = result {
            log::info!("book edit not applied: {e}");
        }
    }

    pub(super) fn lectern_page(&mut self, pos: IVec3, page: usize) {
        if self.lan.client.is_some() {
            self.lan_command(&format!("lectern {} {} {} page {page}", pos.x, pos.y, pos.z));
            return;
        }
        if let Err(e) = self.session.turn_lectern_page(&mut self.world, pos, page as i64) {
            log::info!("lectern page not turned: {e}");
        }
    }

    pub(super) fn lectern_take(&mut self, pos: IVec3) {
        if self.lan.client.is_some() {
            self.lan_command(&format!("lectern {} {} {} take", pos.x, pos.y, pos.z));
            return;
        }
        match self.session.take_lectern_book(&mut self.world, pos) {
            Ok(Some(rest)) => {
                self.mobs.entities.throw(rest, self.session.player.eye(), self.session.player.forward().as_dvec3())
            }
            Ok(None) => {}
            Err(e) => log::info!("lectern book not taken: {e}"),
        }
    }
}

#[cfg(test)]
mod cursor_tests {
    use super::*;

    fn editor(text: &str) -> BookEdit {
        BookEdit {
            slot: 0,
            pages: vec![text.to_string()],
            page: 0,
            signing: None,
            caret: text.len(),
            anchor: text.len(),
        }
    }

    #[test]
    fn the_keyboard_signs_with_the_local_profile() {
        use crate::app::server::tests::open_test_server;
        use crate::inventory::Stack;

        let (mut game, dir) = open_test_server("keyboard-book");
        game.server = None;
        let name = "Rae_7_Wide_Wide_Wide_123";
        game.lan.profile = name.into();
        let quill = Stack::new(books::WRITABLE_BOOK, 1);
        game.session.inventory.slots[0] = Some(quill);
        let mut e = editor("");
        assert!(e.title(&game).is_empty(), "leave the page counter clear");
        assert!(e.typed(&mut game, &Key { text: Some("Ça va".into()), ..Key::new(KeyCode::KeyC) }));
        e.activate(&mut game, EditId::Sign);
        // Find the byline by its glyphs, including the end of a long name.
        let mut screen = Ui::with_scale(960., 720., 3.);
        e.background(&game, &mut screen, (320., 240.));
        let mut label = Ui::with_scale(960., 720., 3.);
        label.text_flat(0., 0., &format!("by {name}"), INK);
        let byline = screen
            .verts
            .windows(label.verts.len())
            .find(|line| line.iter().zip(&label.verts).all(|(a, b)| a.uv == b.uv))
            .expect("the sign screen shows the author's full profile");
        assert!(byline.iter().all(|v| v.pos[0].abs() * 320. <= books::PAGE_WIDTH + 0.01));
        e.field(EditId::Title).unwrap().insert("  ");
        assert!(matches!(e.activate(&mut game, EditId::Finalize), Step::Stay));
        assert_eq!(game.book_in_slot(0), Some(quill));
        e.field(EditId::Title).unwrap().insert("Été ");
        assert!(matches!(e.activate(&mut game, EditId::Title), Step::Close));
        let book = books::written(&game.book_in_slot(0).unwrap()).unwrap();
        assert_eq!((book.title.as_str(), book.author.as_str()), ("Été", name));
        assert_eq!(book.pages, ["Ça va"]);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_editor_counts_every_wrapped_line_of_a_long_word() {
        // Nineteen six-pixel glyphs fill a line. The space after the
        // first word breaks before the long word's first character.
        let row = "é".repeat(19);
        let page = format!("A {}", row.repeat(books::PAGE_LINES - 1));
        let mut e = editor("");
        e.insert(&page);
        e.insert("é");
        assert_eq!(e.pages[0], page, "the next letter would need a fifteenth line");
        let spans = line_spans(&page);
        assert_eq!(spans.len(), books::PAGE_LINES);
        assert_eq!(spans[0], (0, 1));
        for &(start, end) in &spans[1..] {
            assert_eq!(&page[start..end], row);
        }
        e.seek(spans[1].0 + "é".len(), false);
        assert_eq!(e.line_step(true), spans[2].0 + "é".len());
    }

    /// R15c (AUT-04c): `MultiLineEditBox` types at its cursor, over a
    /// selection, and moves between wrapped lines at the same x.
    #[test]
    fn the_book_editor_types_at_its_cursor() {
        let mut e = editor("abc");
        e.seek(1, false);
        e.insert("XÉ");
        assert_eq!(e.pages[0], "aXÉbc", "Latin-1 the font draws, at the cursor");
        assert_eq!(e.caret, "aXÉ".len());
        e.seek(0, true);
        e.insert("z");
        assert_eq!(e.pages[0], "zbc", "typing replaces the selection");
        assert!(!e.delete_selection());
        let mut e = editor("first\nsecond line");
        e.seek(2, false);
        let down = e.line_step(true);
        // `plainSubstrByWidth`: "fi" is 7 pixels, so "s" (6) fits, "se" not.
        assert_eq!(&e.pages[0][..down], "first\ns", "the same x a line down");
        e.seek(down, false);
        assert_eq!(e.line_step(false), 1, "and back up: \"f\" fits in 6");
        assert_eq!(line_spans("ab\n\ncd"), vec![(0, 2), (3, 3), (4, 6)]);
    }
}
