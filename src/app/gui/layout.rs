//! Java's screen layouts: a centred column of rows (the pause menu), and the
//! two-column options list between a 33-pixel header and footer.

use super::{BUTTON_H, BUTTON_W, GAP, Rect, Size, Widget};

/// Height of an options list row.
pub(super) const ROW: f32 = 25.0;
pub(in crate::app) const HEADER: f32 = 33.0;
pub(in crate::app) const FOOTER: f32 = 33.0;
/// A header title, centred in the header.
pub(super) const TITLE_Y: f32 = 12.0;
/// Java's gap between the two options columns, and the width of a footer
/// button that shares its row.
const COLUMN_GAP: f32 = 10.0;
const FOOTER_W: f32 = 150.0;

/// The two options columns together. Java's are 150 pixels each at every
/// window size, too narrow for a fifth of the options' labels; these use the
/// room a wider window has, up to 190 each.
pub(in crate::app) fn list_width(sw: f32) -> f32 {
    ((sw - 40.0) / 2.0).floor().clamp(155.0, 195.0) * 2.0
}

/// Rows of widgets, each row `width` wide and split evenly, centred on screen
/// as one block with the title 20 pixels above it. Gaps shrink in short
/// windows (down to 1 pixel) so everything stays on screen.
pub(in crate::app) fn centred_rows<Id>(rows: Vec<Vec<Widget<Id>>>, width: f32, (sw, sh): Size) -> Vec<Widget<Id>> {
    let n = rows.len() as f32;
    let gap = GAP.min(((sh - n * BUTTON_H - 24.0) / (n + 1.0)).max(1.0));
    let total = n * BUTTON_H + (n - 1.0).max(0.0) * gap;
    let mut y = ((sh - total) / 2.0).floor() + 10.0;
    let left = ((sw - width) / 2.0).floor();
    let mut out = Vec::new();
    for row in rows {
        let k = row.len().max(1) as f32;
        let w = ((width - (k - 1.0) * GAP) / k).floor();
        for (i, mut widget) in row.into_iter().enumerate() {
            widget.rect = [left + i as f32 * (w + GAP), y, w, BUTTON_H];
            out.push(widget);
        }
        y += BUTTON_H + gap;
    }
    out
}

/// Java's options list: widgets in two columns on 25-pixel rows, scrolling
/// between the header and the footer when they don't all fit. Widgets are
/// given with any rect; the list places them, and draws a button or slider
/// labelled `name: value` as a name and a value.
pub(in crate::app) struct OptionList<Id> {
    widgets: Vec<Widget<Id>>,
    left: f32,
    width: f32,
    y: f32,
}

impl<Id> OptionList<Id> {
    pub fn new((sw, _): Size) -> Self {
        let width = list_width(sw);
        Self { widgets: Vec::new(), left: ((sw - width) / 2.0).floor(), width, y: HEADER + 4.0 }
    }

    /// Where the list shows: the scroll bar goes at its right edge.
    pub fn rect((sw, sh): Size) -> Rect {
        let width = list_width(sw);
        let left = ((sw - width) / 2.0).floor();
        [left - 4.0, HEADER, width + 18.0, (sh - HEADER - FOOTER).max(ROW)]
    }

    fn place(&mut self, mut widget: Widget<Id>, rect: Rect) {
        widget.rect = rect;
        self.widgets.push(widget.option().scrolling());
    }

    fn column(&self) -> f32 {
        (self.width - COLUMN_GAP) / 2.0
    }

    /// Two widgets side by side.
    pub fn pair(&mut self, left: Widget<Id>, right: Widget<Id>) {
        let w = self.column();
        self.place(left, [self.left, self.y, w, BUTTON_H]);
        self.place(right, [self.left + w + COLUMN_GAP, self.y, w, BUTTON_H]);
        self.y += ROW;
    }

    /// Widgets two to a row, in order; one left over takes its whole row.
    pub fn pairs(&mut self, widgets: Vec<Widget<Id>>) {
        let mut it = widgets.into_iter();
        while let Some(left) = it.next() {
            match it.next() {
                Some(right) => self.pair(left, right),
                None => self.wide(left),
            }
        }
    }

    /// One widget across both columns.
    pub fn wide(&mut self, widget: Widget<Id>) {
        self.place(widget, [self.left, self.y, self.width, BUTTON_H]);
        self.y += ROW;
    }

    /// A section's heading over the rows that follow.
    pub fn heading(&mut self, id: Id, text: impl Into<String>) {
        if !self.widgets.is_empty() {
            self.y += 6.0;
        }
        let rect = [self.left, self.y, self.width, 12.0];
        self.place(Widget::heading(id, rect, text), rect);
        self.y += 16.0;
    }

    /// The widgets, then two buttons side by side in the footer (Java's
    /// 150-pixel buttons, 8 apart), as World Options' Apply Changes and Cancel.
    pub fn footer_pair(mut self, mut a: Widget<Id>, mut b: Widget<Id>, (sw, sh): Size) -> Vec<Widget<Id>> {
        let y = (sh - FOOTER + (FOOTER - BUTTON_H) / 2.0).floor();
        let left = ((sw - 2.0 * FOOTER_W - 8.0) / 2.0).floor();
        a.rect = [left, y, FOOTER_W, BUTTON_H];
        b.rect = [left + FOOTER_W + 8.0, y, FOOTER_W, BUTTON_H];
        self.widgets.extend([a, b]);
        self.widgets
    }

    /// The widgets, then Done in the footer.
    pub fn done(mut self, done: Widget<Id>, (sw, sh): Size) -> Vec<Widget<Id>> {
        let mut done = done;
        done.rect =
            [((sw - BUTTON_W) / 2.0).floor(), (sh - FOOTER + (FOOTER - BUTTON_H) / 2.0).floor(), BUTTON_W, BUTTON_H];
        self.widgets.push(done);
        self.widgets
    }
}
