//! v1.13 Track 11: why a server's mods and this game's don't go together,
//! and what to do about it: every mod by name and version, in a list that
//! scrolls. Java has no such screen. Also what the server list says about a
//! server's mods.

use voxelcraft::lan::mods::{Entry, Listed, Mismatch, ModList};

use super::TitleHost;
use crate::app::gui::{BUTTON_H, BUTTON_W, GREY, Look, Rect, Screen, Size, Step, Widget, focus_frame, wrap};
use crate::render::ui::{Ui, WHITE};

const LINE: f32 = 10.0;
/// The title, a line under it and some air.
const TOP: f32 = 42.0;
const BOTTOM: f32 = 34.0;
const INTRO: &str = "Both games need the same mods with blocks or items.";

/// The mods a tooltip names, as the player sample is cut.
const NAMED: usize = 12;
const TOOLTIP_W: f32 = 220.0;

/// "3 mods", for a server's row.
pub(super) fn count(mods: &Listed) -> String {
    if mods.count == 1 { "1 mod".into() } else { format!("{} mods", mods.count) }
}

/// Whether a player with `ours` could join a server that says this about
/// its mods; `None` is a server without any.
pub(super) fn fits(mods: Option<&Listed>, ours: &ModList) -> bool {
    mods.map_or(ours.content_key().is_none(), |m| m.joinable(ours))
}

/// A row's tooltip lines: the server's mods, and why its player can't join.
pub(super) fn tooltip(mods: Option<&Listed>, ours: &ModList) -> Vec<String> {
    let mut lines = Vec::new();
    let list = mods.and_then(|m| m.list.as_ref());
    if let Some(m) = mods {
        let named = list.map_or(&[][..], ModList::mods);
        lines.push(if named.is_empty() { count(m) } else { format!("{}:", count(m)) });
        lines.extend(named.iter().take(NAMED).map(|e| format!("  {} {}", e.name, e.version)));
        if named.len() > NAMED {
            lines.push(format!("  ... and {} more ...", named.len() - NAMED));
        }
    }
    if !fits(mods, ours) {
        let none = ModList::default();
        let known = if mods.is_none() { Some(&none) } else { list };
        let why = known.and_then(|l| Mismatch::between(l, ours)).map(|found| found.line());
        let why = why.unwrap_or_else(|| "your mods don't match the server's".into());
        lines.extend(wrap(&format!("You can't join: {why}"), TOOLTIP_W));
    }
    lines
}

/// Every kind of mismatch, for `--open-menu mods-differ`.
pub(super) fn sample() -> Mismatch {
    let entry = |name: &str, version: &str| Entry {
        id: name.to_lowercase().replace(' ', "_"),
        name: name.into(),
        version: version.into(),
        content: Some(0),
        code: true,
    };
    Mismatch {
        missing: vec![entry("Gems", "1.2.0"), entry("Copper Age", "0.9.1")],
        versions: vec![(entry("Alloys", "2.0.0"), entry("Alloys", "1.8.3"))],
        different: vec![entry("Lamps", "1.0.0")],
        extra: vec![entry("My Blocks", "0.1.0")],
        numbering: false,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Id {
    Line(usize),
    Back,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Heading,
    Mod,
    Advice,
    Gap,
}

pub(in crate::app) struct ModsDiffer {
    lines: Vec<(Kind, String)>,
}

impl ModsDiffer {
    pub fn new(found: &Mismatch) -> Self {
        let mut lines = Vec::new();
        for section in found.sections() {
            if !lines.is_empty() {
                lines.push((Kind::Gap, String::new()));
            }
            lines.push((Kind::Heading, section.heading.to_owned()));
            lines.extend(section.mods.into_iter().map(|m| (Kind::Mod, format!("  {m}"))));
            lines.push((Kind::Advice, section.advice.to_owned()));
        }
        Self { lines }
    }

    fn rect((sw, sh): Size) -> Rect {
        let w = (sw - 40.0).min(360.0);
        [((sw - w) / 2.0).floor(), TOP, w, (sh - TOP - BOTTOM).max(LINE)]
    }

    /// The lines as wide as the window lets them be.
    fn rows(&self, size: Size) -> Vec<(Kind, String)> {
        let w = Self::rect(size)[2] - 12.0;
        self.lines.iter().flat_map(|(look, text)| wrap(text, w).into_iter().map(|l| (*look, l))).collect()
    }
}

impl<H: TitleHost> Screen<H> for ModsDiffer {
    type Id = Id;

    fn title(&self, _: &H) -> String {
        "Your mods don't match the server's".into()
    }

    fn widgets(&self, _: &H, size: Size) -> Vec<Widget<Id>> {
        let [x, top, w, _] = Self::rect(size);
        // Rows take the focus, so arrow keys and a controller scroll too.
        let rows = self.rows(size).into_iter().enumerate().map(|(i, (look, _))| {
            let rect = [x, top + 2.0 + i as f32 * LINE, w - 8.0, LINE];
            Widget::custom(Id::Line(i), rect).enabled(look != Kind::Gap).scrolling()
        });
        let back = [((size.0 - BUTTON_W) / 2.0).floor(), (size.1 - 27.0).floor(), BUTTON_W, BUTTON_H];
        rows.chain([Widget::button(Id::Back, back, super::multiplayer::TO_SERVER_LIST)]).collect()
    }

    fn activate(&mut self, _: &mut H, id: Id) -> Step<H> {
        if id == Id::Back { Step::Pop } else { Step::Stay }
    }

    fn initial_focus(&self) -> Option<Id> {
        Some(Id::Back)
    }

    fn list(&self, _: &H, size: Size) -> Option<Rect> {
        Some(Self::rect(size))
    }

    fn scroll_step(&self) -> f32 {
        3.0 * LINE
    }

    fn title_y(&self, _: Size, _: f32) -> f32 {
        12.0
    }

    fn draw(&self, _: &H, ui: &mut Ui, size: Size, _: f32) {
        ui.text(((size.0 - Ui::text_width(INTRO)) / 2.0).floor(), 26.0, INTRO, GREY);
    }

    fn draw_custom(&self, _: &H, ui: &mut Ui, id: Id, rect: Rect, look: Look) {
        let Id::Line(i) = id else { return };
        let rows = self.rows(ui.size());
        let Some((kind, text)) = rows.get(i) else { return };
        let color = if *kind == Kind::Mod { WHITE } else { GREY };
        ui.text(rect[0] + 2.0, rect[1] + 1.0, text, color);
        if look.focused {
            focus_frame(ui, rect);
        }
    }
}
