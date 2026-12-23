//! v1.14 Track 9: Debug Options (F3+F6), Java 26.4.1's
//! `DebugOptionsScreen`: every entry with its three states, a search box,
//! the two profiles and the text's GUI scale.

use super::entries::{Entry, Profile, Status};
use crate::app::Game;
use crate::app::gui::{self, BUTTON_H, FOOTER, Look, Rect, Screen, Size, Step, TextField, Widget, style};
use crate::app::options::{OptionsHost, change};
use crate::render::ui::{Color, Ui, WHITE};

/// `HeaderAndFooterLayout(this, 61, 33)`.
const HEADER: f32 = 61.0;
/// `OptionList.getRowWidth` and its rows.
const ROW_W: f32 = 350.0;
const ROW_H: f32 = 20.0;
const STATE_W: f32 = 60.0;
const STATE_H: f32 = 16.0;
const APART: f32 = 8.0;
/// The header's rows: 46 tall, in the middle of its 61.
const TOP: f32 = 7.0;
const WARNING_Y: f32 = TOP + 20.0 + APART;
const WARNING: [&str; 2] = [
    "These options are for testing purposes only. They may slow",
    "down your computer, crash the game, or eat your pet rock.",
];
const TITLE: &str = "Debug Options";
/// `Component.withColor`'s -2142128, -171 and -4539718.
const RED: Color = [0.875, 0.314, 0.314, 1.0];
const YELLOW: Color = [1.0, 1.0, 0.333, 1.0];
const OFF_STATE: Color = [0.729, 0.729, 0.729, 1.0];
const NOT_ALLOWED: Color = [0.502, 0.502, 0.502, 1.0];
/// The footer's buttons, 4 apart.
const FOOTER_W: [f32; 4] = [120.0, 120.0, 110.0, 60.0];
const FOOTER_GAP: f32 = 4.0;

/// The states' buttons, left to right.
const STATES: [(Status, &str, Color); 3] =
    [(Status::Never, "OFF", WHITE), (Status::InOverlay, "In Overlay", YELLOW), (Status::AlwaysOn, "Always", RED)];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Id {
    Search,
    Heading(bool),
    Name(Entry),
    State(Entry, Status),
    Profile(Profile),
    Scale,
    Done,
}

pub(in crate::app) struct DebugOptions {
    search: TextField,
}

impl Default for DebugOptions {
    fn default() -> Self {
        Self { search: TextField::new(32).hint("Search...") }
    }
}

/// The rows' left edge and width, narrower in a small window.
fn row_span(sw: f32) -> (f32, f32) {
    let w = ROW_W.min(sw - 20.0);
    (((sw - w) / 2.0).floor(), w)
}

/// `Options.debugGuiScale`'s button: Unchanged, Auto, then every scale the
/// window has room for, and round again.
fn next_scale(scale: i32, largest: i32) -> i32 {
    if scale >= largest { -1 } else { scale.max(-1) + 1 }
}

fn scale_label(scale: i32) -> String {
    match scale {
        i32::MIN..=-1 => "GUI Scale: Unchanged".into(),
        0 => "GUI Scale: Auto".into(),
        n => format!("GUI Scale: {n}"),
    }
}

impl DebugOptions {
    /// The rows: the text entries, then those drawn in the world, those
    /// whose name holds the search.
    fn rows(&self) -> impl Iterator<Item = Entry> + '_ {
        [false, true]
            .into_iter()
            .flat_map(|renderer| Entry::all().filter(move |e| e.renderer() == renderer))
            .filter(|e| e.name().contains(self.search.text()))
    }

    #[cfg(test)]
    pub fn listed(&self) -> Vec<&'static str> {
        self.rows().map(Entry::name).collect()
    }
}

impl Screen<Game> for DebugOptions {
    type Id = Id;

    fn title(&self, _: &Game) -> String {
        TITLE.into()
    }

    fn title_y(&self, _: Size, _: f32) -> f32 {
        TOP + 6.0
    }

    fn is_debug_options(&self) -> bool {
        true
    }

    fn list(&self, _: &Game, (sw, sh): Size) -> Option<Rect> {
        let (left, w) = row_span(sw);
        Some([left - 4.0, HEADER, w + 18.0, (sh - HEADER - FOOTER).max(ROW_H)])
    }

    fn scroll_step(&self) -> f32 {
        ROW_H
    }

    fn widgets(&self, host: &Game, (sw, sh): Size) -> Vec<Widget<Id>> {
        let reduced = host.reduced_debug_info();
        let entries = &host.debug.entries;
        let (left, w) = row_span(sw);
        // The title stands in the middle, with the search box on its right.
        let search_x = ((sw + Ui::text_width(TITLE)) / 2.0 + APART).floor();
        let search_w = (ROW_W / 3.0).floor().min(sw - search_x - 4.0);
        let mut out = vec![Widget::field(Id::Search, [search_x, TOP, search_w, BUTTON_H])];
        let mut y = HEADER + 4.0;
        let mut category = None;
        for entry in self.rows() {
            if category != Some(entry.renderer()) {
                category = Some(entry.renderer());
                let label = if entry.renderer() { "Debug Renderers" } else { "Debug Screen Text" };
                out.push(Widget::heading(Id::Heading(entry.renderer()), [left, y, w, ROW_H], label).scrolling());
                y += ROW_H;
            }
            let states = left + w - 3.0 * STATE_W;
            let mut name = Widget::custom(Id::Name(entry), [left, y, states - left, ROW_H]).enabled(false).scrolling();
            if !entry.allowed(reduced) {
                name = name.tooltip("Not visible when debug info is reduced.");
            }
            out.push(name);
            let now = entries.get(entry);
            for (i, (status, ..)) in STATES.into_iter().enumerate() {
                let rect = [states + i as f32 * STATE_W, y, STATE_W, STATE_H];
                out.push(Widget::custom(Id::State(entry, status), rect).enabled(status != now).scrolling());
            }
            y += ROW_H;
        }
        let all: f32 = FOOTER_W.iter().sum::<f32>() + 3.0 * FOOTER_GAP;
        let fit = ((sw - 8.0) / all).min(1.0);
        let fy = (sh - FOOTER + (FOOTER - BUTTON_H) / 2.0).floor();
        let mut x = ((sw - all * fit) / 2.0).floor();
        let mut rects = FOOTER_W.map(|w| {
            let rect = [x, fy, (w * fit).floor(), BUTTON_H];
            x += rect[2] + FOOTER_GAP * fit;
            rect
        });
        for (profile, rect) in Profile::ALL.into_iter().zip(&mut rects) {
            out.push(Widget::button(Id::Profile(profile), *rect, profile.label()).enabled(!entries.using(profile)));
        }
        out.push(
            Widget::button(Id::Scale, rects[2], scale_label(host.settings().debug_gui_scale))
                .tooltip("Overrides the debug overlay with a different GUI scale than the rest of the game."),
        );
        out.push(Widget::button(Id::Done, rects[3], "Done"));
        out
    }

    fn activate(&mut self, host: &mut Game, id: Id) -> Step<Game> {
        match id {
            Id::State(entry, status) => host.debug.entries.set(entry, status),
            Id::Profile(profile) => host.debug.entries.choose(profile),
            Id::Scale => {
                let (w, h) = host.window_size().unwrap_or((854, 480));
                let largest = Ui::max_gui_scale(w as f32, h as f32) as i32;
                change(host, |s| s.debug_gui_scale = next_scale(s.debug_gui_scale, largest));
            }
            Id::Done => return Step::Pop,
            Id::Search | Id::Heading(_) | Id::Name(_) => {}
        }
        Step::Stay
    }

    fn field(&mut self, id: Id) -> Option<&mut TextField> {
        (id == Id::Search).then_some(&mut self.search)
    }

    fn field_ref(&self, id: Id) -> Option<&TextField> {
        (id == Id::Search).then_some(&self.search)
    }

    fn initial_focus(&self) -> Option<Id> {
        Some(Id::Search)
    }

    fn background(&self, _: &Game, ui: &mut Ui, (sw, sh): Size) {
        ui.rect(0.0, 0.0, sw, sh, style::argb(style::MENU_VEIL));
        for (i, line) in WARNING.iter().enumerate() {
            let x = ((sw - Ui::text_width(line)) / 2.0).floor();
            ui.text(x, WARNING_Y + i as f32 * 9.0, line, RED);
        }
    }

    fn draw_custom(&self, host: &Game, ui: &mut Ui, id: Id, rect: Rect, look: Look) {
        let [x, y, w, _] = rect;
        match id {
            Id::Name(entry) => {
                let allowed = entry.allowed(host.reduced_debug_info());
                let style = voxelcraft::text::Style::default().with_italic(!allowed);
                let name = voxelcraft::text::Text::styled(entry.name(), style);
                let from = ui.verts.len();
                ui.styled(x, y + 5.0, &name, if allowed { WHITE } else { NOT_ALLOWED });
                ui.clip(from, [x, y, w, ROW_H]);
            }
            Id::State(entry, status) => {
                gui::draw_button(ui, rect, "", look);
                let chosen = host.debug.entries.get(entry) == status;
                if let Some((_, label, color)) = STATES.into_iter().find(|(s, ..)| *s == status) {
                    gui::label_text(ui, rect, label, 2.0, if chosen { color } else { OFF_STATE });
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scale_button_goes_round_as_javas_does() {
        let mut scale = 0;
        let mut seen = Vec::new();
        for _ in 0..5 {
            seen.push(scale_label(scale));
            scale = next_scale(scale, 3);
        }
        assert_eq!(seen, ["GUI Scale: Auto", "GUI Scale: 1", "GUI Scale: 2", "GUI Scale: 3", "GUI Scale: Unchanged"]);
        assert_eq!(scale, 0);
    }

    /// `OptionList.updateSearch`: text entries, then the drawn ones, whose
    /// names hold the text.
    #[test]
    fn searching_keeps_the_entries_whose_name_holds_it() {
        let mut screen = DebugOptions::default();
        let all = screen.listed();
        assert_eq!(all.len(), Entry::all().count());
        assert_eq!(all[all.len() - 3..], ["3d_crosshair", "chunk_borders", "entity_hitboxes"]);
        screen.search.set("chunk");
        assert_eq!(screen.listed(), ["chunk_render_stats", "chunk_source_stats", "chunk_borders"]);
    }
}
