//! v1.8 Track 4 (DEF-05): Java 26.3's Language screen
//! (`LanguageSelectScreen`), opened with Options' Language....
//!
//! Java's layout: the title and the search box (200 x 15, "Search...") in
//! a 36-pixel header, the list of languages in 18-pixel rows 270 wide
//! between the header and a 53-pixel footer, and in the footer the grey
//! accuracy warning over the buttons. A row shows "name (region)" centred;
//! a click selects it, a double click or Enter also confirms, and the
//! search keeps the languages whose name or region holds the text,
//! ignoring case. Done makes the selected language the `lang` option and
//! reloads the resource packs when it changed (`onDone`); Escape leaves
//! without changing it.
//!
//! The list is what the selected resource packs supply
//! ([`voxelcraft::resource_pack::lang`]): the game ships only English.
//!
//! Differences: Java's Font Settings... button (Force Unicode Font and
//! Japanese Glyph Variants) is left out under fidelity exception FE-03,
//! so Done stands alone in the footer's middle.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::keyboard::KeyCode;

use super::{OptionsHost, close};
use crate::app::gui::{BUTTON_H, Key, Look, Notice, Raw, Rect, Screen, Size, Step, TextField, Widget, fit, style};
use crate::render::ui::{self, Color, Ui, WHITE};
use voxelcraft::resource_pack::lang::{self, LanguageInfo};
use voxelcraft::resource_pack::strings;

/// `HeaderAndFooterLayout`: the header (`12 + 9 + 15`) and the footer.
const HEADER: f32 = 36.0;
const FOOTER: f32 = 53.0;
/// The list's row height and `getRowWidth` (220 + 50).
const ROW_H: f32 = 18.0;
const ROW_W: f32 = 270.0;
const SEARCH_MAX: usize = 32;
/// `WARNING_LABEL`'s colour (-4539718).
const WARNING: Color = [0xBA as f32 / 255.0, 0xBA as f32 / 255.0, 0xBA as f32 / 255.0, 1.0];
/// An unfocused selection's outline (-8355712).
const OUTLINE: Color = [0.5, 0.5, 0.5, 1.0];
/// Java's `MouseHandler` calls a second click within 250 ms a double click.
const DOUBLE_CLICK: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Id {
    Search,
    /// A row among those the search lets through.
    Row(usize),
    Done,
}

pub(in crate::app) struct Language {
    languages: Arc<BTreeMap<String, LanguageInfo>>,
    /// The selected row's code.
    selected: Option<String>,
    search: TextField,
    scroll: f32,
    /// Whether the list has been scrolled to the selection yet
    /// (`centerScrollOn`, once the screen's size is known).
    centred: bool,
    pointer: (f32, f32),
    size: Size,
    /// The scroll bar is held, and the pointer's last height.
    dragging: Option<f32>,
    last_click: Option<(usize, Instant)>,
}

impl Default for Language {
    fn default() -> Self {
        let languages = lang::available();
        let current = lang::selected();
        Self {
            selected: languages.contains_key(&current).then_some(current),
            languages,
            search: TextField::new(SEARCH_MAX).hint(strings::get("gui.language.search")),
            scroll: 0.0,
            centred: false,
            pointer: (-1.0, -1.0),
            size: (0.0, 0.0),
            dragging: None,
            last_click: None,
        }
    }
}

/// The list's region, `[x, y, w, h]`: the screen's width between the
/// header and the footer.
fn list_rect((sw, sh): Size) -> Rect {
    [0.0, HEADER, sw, (sh - HEADER - FOOTER).max(0.0)]
}

/// Row `k`'s rect (`getFirstEntryY`: 2 pixels into the list).
fn row_rect(k: usize, size: Size, scroll: f32) -> Rect {
    let x = (size.0 / 2.0).floor() - ROW_W / 2.0;
    [x, HEADER + 2.0 + k as f32 * ROW_H - scroll.floor(), ROW_W, ROW_H]
}

/// `maxScrollAmount`: the rows and 4 pixels (`contentHeight`), less the list.
fn max_scroll(rows: usize, size: Size) -> f32 {
    (rows as f32 * ROW_H + 4.0 - list_rect(size)[3]).max(0.0)
}

/// `centerScrollOn`: row `k`'s middle at the list's middle.
fn centred_scroll(k: usize, rows: usize, size: Size) -> f32 {
    let y = k as f32 * ROW_H + (ROW_H / 2.0).floor();
    (y - list_rect(size)[3] / 2.0).clamp(0.0, max_scroll(rows, size))
}

/// `scrollBarX`: 8 pixels right of the rows, 6 wide.
fn bar_x(size: Size) -> f32 {
    (size.0 / 2.0).floor() + ROW_W / 2.0 + 8.0
}

impl Language {
    /// `filterEntries`: the languages whose name or region holds the
    /// search text, ignoring case, in code order.
    fn rows(&self) -> Vec<(&str, &LanguageInfo)> {
        let query = self.search.text().to_lowercase();
        self.languages
            .iter()
            .filter(|(_, info)| {
                query.is_empty()
                    || info.name.to_lowercase().contains(&query)
                    || info.region.to_lowercase().contains(&query)
            })
            .map(|(code, info)| (code.as_str(), info))
            .collect()
    }

    fn row_code(&self, k: usize) -> Option<String> {
        self.rows().get(k).map(|(code, _)| code.to_string())
    }

    /// `onDone`: a changed selection becomes the `lang` option and the
    /// packs are read again; then back to Options.
    fn done<H: OptionsHost>(&mut self, host: &mut H) -> Step<H> {
        let Some(code) = self.selected.clone().filter(|c| *c != lang::selected()) else { return close(host) };
        match host.set_language(&code) {
            // `EmptyTranslationsException`'s `ErrorScreen`.
            Some(empty) => close(host).then(Step::push(Notice::new(
                strings::get("options.language.load_translations_failed"),
                vec![strings::get("options.language.empty_or_missing_translation").replace("%s", &empty)],
            ))),
            None => close(host),
        }
    }

    fn clamp(&mut self, size: Size) {
        self.scroll = self.scroll.clamp(0.0, max_scroll(self.rows().len(), size));
    }
}

impl<H: OptionsHost> Screen<H> for Language {
    type Id = Id;

    fn title(&self, _: &H) -> String {
        strings::get("options.language.title")
    }

    fn widgets(&self, _: &H, size: Size) -> Vec<Widget<Id>> {
        let (sw, sh) = size;
        let cx = (sw / 2.0).floor();
        let mut out = vec![Widget::field(Id::Search, [cx - 100.0, 17.0, 200.0, 15.0])];
        let [_, ly, _, lh] = list_rect(size);
        for k in 0..self.rows().len() {
            let [x, y, w, h] = row_rect(k, size, self.scroll);
            // Only the part inside the list takes the mouse.
            let (top, bottom) = (y.max(ly), (y + h).min(ly + lh));
            if bottom > top {
                out.push(Widget::custom(Id::Row(k), [x, top, w, bottom - top]));
            }
        }
        // The footer's column: the warning, 8 pixels, the button.
        out.push(Widget::button(Id::Done, [cx - 75.0, sh - FOOTER + 25.0, 150.0, BUTTON_H], strings::get("gui.done")));
        out
    }

    /// Enter on a row (`Entry.keyPressed`) selects it and confirms.
    fn activate(&mut self, host: &mut H, id: Id) -> Step<H> {
        match id {
            Id::Search => Step::Stay,
            Id::Row(k) => {
                self.selected = self.row_code(k).or(self.selected.take());
                self.done(host)
            }
            Id::Done => self.done(host),
        }
    }

    /// `Entry.mouseClicked`: a click selects, a double click confirms.
    fn click(&mut self, host: &mut H, id: Id) -> Step<H> {
        let Id::Row(k) = id else { return self.activate(host, id) };
        let Some(code) = self.row_code(k) else { return Step::Stay };
        self.selected = Some(code);
        let now = Instant::now();
        let double = self.last_click.is_some_and(|(row, at)| row == k && now.duration_since(at) < DOUBLE_CLICK);
        self.last_click = Some((k, now));
        if double { self.done(host) } else { Step::Stay }
    }

    /// The focused row is the selected one (`setFocused`).
    fn focus(&mut self, _: &mut H, id: Id) {
        if let Id::Row(k) = id
            && let Some(code) = self.row_code(k)
        {
            self.selected = Some(code);
            // `scrollToEntry`: the whole row in view.
            let [_, ly, _, lh] = list_rect(self.size);
            if lh > 0.0 {
                let [_, y, _, h] = row_rect(k, self.size, self.scroll);
                if y < ly + 2.0 {
                    self.scroll -= ly + 2.0 - y;
                } else if y + h > ly + lh - 2.0 {
                    self.scroll += y + h - (ly + lh - 2.0);
                }
                self.clamp(self.size);
            }
        }
    }

    fn field(&mut self, id: Id) -> Option<&mut TextField> {
        (id == Id::Search).then_some(&mut self.search)
    }

    fn field_ref(&self, id: Id) -> Option<&TextField> {
        (id == Id::Search).then_some(&self.search)
    }

    /// Typing in the search box changes the rows: the scroll is kept in
    /// range (`refreshScrollAmount`).
    fn typed(&mut self, _: &mut H, key: &Key) -> bool {
        if key.text.is_some() || matches!(key.code, KeyCode::Backspace | KeyCode::Delete) {
            self.last_click = None;
        }
        false
    }

    fn pointer(&mut self, _: &mut H, at: (f32, f32), held: bool, size: Size) {
        if !self.centred && size.1 > 0.0 {
            self.centred = true;
            let rows = self.rows();
            if let Some(k) = self.selected.as_ref().and_then(|s| rows.iter().position(|(c, _)| c == s)) {
                self.scroll = centred_scroll(k, rows.len(), size);
            }
        }
        if let Some(last) = self.dragging {
            if held {
                let [_, y, _, h] = list_rect(size);
                let max = max_scroll(self.rows().len(), size);
                self.scroll = super::resource_packs::dragged_scroll(self.scroll, max, y, h, at.1, at.1 - last);
                self.dragging = Some(at.1);
            } else {
                self.dragging = None;
            }
        }
        self.pointer = at;
        self.size = size;
        self.clamp(size);
    }

    /// A press on the scroll bar holds it (`AbstractScrollArea.updateScrolling`).
    fn raw(&mut self, _: &mut H, input: Raw) -> Option<Step<H>> {
        let Raw::Mouse(winit::event::MouseButton::Left) = input else { return None };
        let (px, py) = self.pointer;
        let [_, y, _, h] = list_rect(self.size);
        let x = bar_x(self.size);
        if max_scroll(self.rows().len(), self.size) > 0.0 && px >= x && px <= x + 6.0 && py >= y && py < y + h {
            self.dragging = Some(py);
            return Some(Step::Stay);
        }
        None
    }

    /// `AbstractScrollArea.mouseScrolled`: half a row a notch.
    fn wheel(&mut self, _: &mut H, (_, lines): (f32, f32)) -> bool {
        self.scroll -= lines * (ROW_H / 2.0).floor();
        self.clamp(self.size);
        true
    }

    fn initial_focus(&self) -> Option<Id> {
        Some(Id::Search)
    }

    fn title_y(&self, _: Size, _: f32) -> f32 {
        4.0
    }

    fn draw(&self, _: &H, ui: &mut Ui, size: Size, _: f32) {
        let (sw, sh) = size;
        let [x, y, w, h] = list_rect(size);
        // `menu_list_background` and the header and footer separators.
        ui.rect(x, y, w, h, ui::shade(112.0 / 255.0));
        ui.rect(x, y - 2.0, w, 1.0, ui::shade(0.75));
        ui.rect(x, y - 1.0, w, 1.0, [1.0, 1.0, 1.0, 0.25]);
        ui.rect(x, y + h, w, 1.0, [1.0, 1.0, 1.0, 0.25]);
        ui.rect(x, y + h + 1.0, w, 1.0, ui::shade(0.75));
        let max = max_scroll(self.rows().len(), size);
        if max > 0.0 {
            let bx = bar_x(size);
            ui.rect(bx, y, 6.0, h, style::srgb(style::token::OUTLINE));
            let thumb = super::resource_packs::scroller_height(h, max);
            let t = (y + (self.scroll.clamp(0.0, max).floor() * (h - thumb) / max).floor()).max(y);
            ui.rect(bx, t, 6.0, thumb, style::srgb(style::token::SLOT));
            ui.rect(bx, t, 5.0, thumb - 1.0, style::srgb(0xC0C0C0));
        }
        let warning = strings::get("options.languageAccuracyWarning").replace("%%", "%");
        ui.text(((sw - Ui::text_width(&warning)) / 2.0).floor(), sh - FOOTER + 8.0, &warning, WARNING);
    }

    fn draw_custom(&self, _: &H, ui: &mut Ui, id: Id, _: Rect, look: Look) {
        let Id::Row(k) = id else { return };
        let rows = self.rows();
        let Some(&(code, info)) = rows.get(k) else { return };
        let size = ui.size();
        let start = ui.verts.len();
        let [x, y, w, h] = row_rect(k, size, self.scroll);
        if self.selected.as_deref() == Some(code) {
            // `extractSelection`: white while the row has the focus.
            ui.rect(x, y, w, h, if look.focused { WHITE } else { OUTLINE });
            ui.rect(x + 1.0, y + 1.0, w - 2.0, h - 2.0, [0.0, 0.0, 0.0, 1.0]);
        }
        // `centeredText` at the content's middle less `9 / 2`.
        let title = fit(&info.title(), w - 4.0);
        let tx = (size.0 / 2.0).floor() - (Ui::text_width(&title) / 2.0).floor();
        ui.text(tx, y + 2.0 + ((h - 4.0) / 2.0).floor() - 4.0, &title, WHITE);
        ui.clip(start, list_rect(size));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(codes: &[(&str, &str, &str)], selected: Option<&str>) -> Language {
        let languages = codes
            .iter()
            .map(|&(code, name, region)| {
                (code.to_string(), LanguageInfo { region: region.into(), name: name.into(), bidirectional: false })
            })
            .collect();
        Language { languages: Arc::new(languages), selected: selected.map(str::to_string), ..Language::default() }
    }

    /// Java's rows: in code order, filtered by name or region ignoring
    /// case, with the list's measures.
    #[test]
    fn rows_filter_and_measure_as_javas() {
        let mut s = screen(
            &[("xx_yy", "Testish", "Testland"), ("en_us", "English", "US"), ("aa_bb", "Other", "Elsewhere")],
            Some("en_us"),
        );
        let codes = |s: &Language| s.rows().iter().map(|(c, _)| c.to_string()).collect::<Vec<_>>();
        assert_eq!(codes(&s), ["aa_bb", "en_us", "xx_yy"], "a TreeMap's order");
        s.search.set("TEST");
        assert_eq!(codes(&s), ["xx_yy"]);
        s.search.set("else");
        assert_eq!(codes(&s), ["aa_bb"], "regions match too");
        s.search.set("xx_yy");
        assert!(codes(&s).is_empty(), "codes aren't searched");
        s.search.set("");
        // 480 x 270: the list is 270 - 36 - 53 = 181 high; rows of 18 from
        // 2 pixels in, 270 wide about the middle.
        let size = (480.0, 270.0);
        assert_eq!(list_rect(size), [0.0, 36.0, 480.0, 181.0]);
        assert_eq!(row_rect(0, size, 0.0), [105.0, 38.0, 270.0, 18.0]);
        assert_eq!(row_rect(2, size, 10.0), [105.0, 64.0, 270.0, 18.0]);
        assert_eq!(max_scroll(3, size), 0.0);
        assert_eq!(max_scroll(20, size), 20.0 * 18.0 + 4.0 - 181.0);
        assert_eq!(bar_x(size), 240.0 + 135.0 + 8.0);
        // `centerScrollOn`: row 10's middle (189) at the list's middle.
        assert_eq!(centred_scroll(10, 20, size), 189.0 - 90.5);
        assert_eq!(centred_scroll(0, 20, size), 0.0);
        assert_eq!(centred_scroll(19, 20, size), max_scroll(20, size));
    }
}
