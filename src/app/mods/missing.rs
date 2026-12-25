//! v1.13 Track 9: the question before a world opens without a mod it was
//! last saved with, or with another major version of it. It lists what is
//! different and what that means for the world, and offers a backup, as the
//! question for a world from a newer version does. What counts as missing,
//! and what the world keeps of it, is in [`voxelcraft::mods::world`].

use voxelcraft::mods::manifest::{WORLD_KEY, WorldMod};
use voxelcraft::mods::world::{self, Absent, Why};
use voxelcraft::mods::{Installed, limits, listing};

use super::screen::lines;
use crate::app::gui::{BUTTON_H, Look, Notice, Rect, Screen, Size, Step, Widget, fit, style};
use crate::app::title::{Action, TitleHost, prompts};
use crate::render::ui::{Color, Ui, WHITE, rgb};
use crate::world::storage::Storage;

const DIM: Color = rgb(style::token::MENU_DIM);
const YELLOW: Color = rgb(style::token::YELLOW_TEXT);
/// `ChatFormatting.RED`.
const RED: Color = [1.0, 0.33, 0.33, 1.0];
const LINE: f32 = 10.0;
const ROW_H: f32 = 12.0;
const ROW_W: f32 = 310.0;
/// Two rows of buttons, placed as Select World's.
const FOOTER: f32 = 60.0;

/// The mark in the world list: a word or two, and a line for each mod.
pub(in crate::app) fn mark(away: &[Absent]) -> Option<(&'static str, String)> {
    const SHOWN: usize = 6;
    let word = if away.is_empty() {
        return None;
    } else if away.iter().all(Absent::is_loaded) {
        "Mods changed"
    } else {
        "Mods missing"
    };
    let mut lines: Vec<String> = away.iter().take(SHOWN).map(Absent::line).collect();
    if away.len() > SHOWN {
        lines.push(format!("and {} more", away.len() - SHOWN));
    }
    Some((word, lines.join("\n")))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Id {
    /// A mod, which takes the focus so that every input can scroll.
    Row(usize),
    Backup,
    Open,
    /// Open, and don't ask about these mods again.
    Settle,
    Cancel,
}

pub(in crate::app) struct MissingMods {
    dir: String,
    away: Vec<Absent>,
    explanation: String,
}

impl MissingMods {
    /// The question for the world in `dir`, if there is anything to ask.
    pub fn ask(dir: &str, installed: &Installed, saved: &[WorldMod]) -> Option<MissingMods> {
        let away = world::absent(installed, saved);
        world::asks(&away).then(|| MissingMods::new(dir, away))
    }

    pub fn new(dir: &str, away: Vec<Absent>) -> MissingMods {
        let changed = away.iter().any(Absent::is_loaded);
        let missing = away.iter().any(|a| !a.is_loaded());
        let mut explanation = String::new();
        if missing {
            explanation.push_str(
                "This world was last saved with mods that aren't running. Their blocks and items become \
                 placeholders and come back with the mod. Their code doesn't run.",
            );
        }
        if changed {
            explanation.push_str(if missing {
                " A mod with another major version may treat what it saved differently."
            } else {
                "This world was last saved with another major version of a mod, which may treat what it saved \
                 differently. Blocks and items it no longer has become placeholders."
            });
        }
        MissingMods { dir: dir.to_owned(), away, explanation }
    }

    fn text(&self, sw: f32) -> Vec<String> {
        lines(&self.explanation, (sw - 20.0).min(ROW_W + 40.0))
    }

    fn list_rect(&self, (sw, sh): Size) -> Rect {
        let top = 24.0 + self.text(sw).len() as f32 * LINE + 4.0;
        [((sw - ROW_W) / 2.0).floor(), top, ROW_W + 14.0, (sh - top - FOOTER).max(ROW_H + 8.0)]
    }

    /// Writes the player's answer to the world, which stays as it is
    /// otherwise.
    fn settle<H: TitleHost>(&self, host: &H) -> Result<(), String> {
        let storage = Storage::for_world(host.saves_dir().join(&self.dir));
        let _lock = storage.lock().map_err(|e| e.to_string())?;
        let level = storage.load_level().map_err(|e| e.to_string())?;
        let saved = level.props.get(WORLD_KEY).map(|t| voxelcraft::mods::manifest::read_world_record(t));
        let settled = world::settle(&host.installed_mods(), &saved.unwrap_or_default());
        storage.set_props(&[(WORLD_KEY, &settled)]).map_err(|e| e.to_string())
    }
}

impl<H: TitleHost> Screen<H> for MissingMods {
    type Id = Id;

    fn title(&self, _: &H) -> String {
        let changed = self.away.iter().all(Absent::is_loaded);
        if changed { "This world's mods have changed" } else { "This world is missing mods" }.into()
    }

    fn widgets(&self, _: &H, size: Size) -> Vec<Widget<Id>> {
        let [x, top, ..] = self.list_rect(size);
        let mut out = Vec::new();
        for (i, a) in self.away.iter().enumerate() {
            let rect = [x, top + 4.0 + i as f32 * ROW_H, ROW_W, ROW_H];
            let mut row = Widget::custom(Id::Row(i), rect).scrolling();
            if let Why::Refused(reason) = &a.why {
                row = row.tooltip(lines(&listing::plain(reason, limits::REASON_CHARS), 240.0).join("\n"));
            }
            out.push(row);
        }
        let cx = (size.0 / 2.0).floor();
        let (row1, row2) = ((size.1 - FOOTER + 8.0).floor(), (size.1 - FOOTER + 32.0).floor());
        out.extend([
            Widget::button(Id::Backup, [cx - 154.0, row1, 150.0, BUTTON_H], "Back Up and Open"),
            Widget::button(Id::Open, [cx + 4.0, row1, 150.0, BUTTON_H], "Open Anyway"),
        ]);
        // Once a world was played without them, so the player knows what
        // that is like.
        if world::asked_before(&self.away) {
            out.extend([
                Widget::button(Id::Settle, [cx - 154.0, row2, 150.0, BUTTON_H], "Open and Stop Asking"),
                Widget::button(Id::Cancel, [cx + 4.0, row2, 150.0, BUTTON_H], "Cancel"),
            ]);
        } else {
            out.push(Widget::button(Id::Cancel, [cx - 75.0, row2, 150.0, BUTTON_H], "Cancel"));
        }
        out
    }

    fn activate(&mut self, host: &mut H, id: Id) -> Step<H> {
        let dir = self.dir.clone();
        let play = |dir| Step::Pop.then(Step::Out(Action::Play(dir, None)));
        match id {
            Id::Row(_) => Step::Stay,
            Id::Backup => prompts::backup_first(host, &self.dir, move |_| play(dir)),
            Id::Open => play(dir),
            Id::Settle => match self.settle(host) {
                Ok(()) => play(dir),
                Err(e) => Step::push(Notice::new(
                    "Couldn't change the world",
                    vec![e, "The world was not opened. Open Anyway doesn't need to write to it first.".into()],
                )),
            },
            Id::Cancel => Step::Pop,
        }
    }

    fn list(&self, _: &H, size: Size) -> Option<Rect> {
        Some(self.list_rect(size))
    }

    fn scroll_step(&self) -> f32 {
        ROW_H
    }

    /// The answer that changes nothing, so opening a world with a double
    /// press doesn't answer the question.
    fn initial_focus(&self) -> Option<Id> {
        Some(Id::Cancel)
    }

    fn title_y(&self, _: Size, _: f32) -> f32 {
        8.0
    }

    fn draw(&self, _: &H, ui: &mut Ui, (sw, _): Size, _: f32) {
        for (i, line) in self.text(sw).iter().enumerate() {
            ui.text(((sw - Ui::text_width(line)) / 2.0).floor(), 22.0 + i as f32 * LINE, line, DIM);
        }
    }

    fn draw_custom(&self, _: &H, ui: &mut Ui, id: Id, rect: Rect, look: Look) {
        let Id::Row(i) = id else { return };
        let Some(a) = self.away.get(i) else { return };
        let [x, y, w, _] = rect;
        style::row(ui, rect, false, look.hovered, look.focused);
        // A long name is cut, never what is wrong with it.
        let line = a.line();
        let split = line.len() - a.what().len();
        let (name, what) = line.split_at(split);
        let name = fit(name.trim_end(), w - 14.0 - Ui::text_width(what));
        ui.text(x + 5.0, y + 2.0, &name, WHITE);
        let color = if a.is_loaded() { YELLOW } else { RED };
        ui.text(x + 5.0 + Ui::text_width(&name) + 4.0, y + 2.0, what, color);
    }
}
