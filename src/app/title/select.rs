//! Java's Select World screen (`SelectWorldScreen` and `WorldSelectionList`):
//! a search field, the scrolling list of worlds and the footer buttons.
//!
//! As in Java, the focused row is the selected one, so the arrow keys, Tab
//! and the controller's D-pad move the selection; a click selects, and a
//! double click, Enter or the controller's A plays. Java opens the list with
//! nothing selected and every button but Create and Back dead; here the
//! world played last is selected from the start, so Play Selected World, or
//! Enter in the search field, goes straight back to it (owner, 2026-12-16).
//!
//! v0.18 Track 7: each row shows its world's own icon (`icon.png`, taken on
//! the first visit), or the default icon for worlds without a usable one,
//! and an empty list says why it is empty and what to do.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use super::worlds::{self, Summary};
use super::{Action, TitleHost, create, edit, prompts};
use crate::app::gui::{BUTTON_H, Confirm, Look, Notice, Rect, Screen, Size, Step, TextField, Widget, fit, style};
use crate::app::mods::missing::{self, MissingMods};
use crate::render::ui::{Color, Ui, WHITE, rgb};
use voxelcraft::mods::world::{Absent, absent};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Id {
    Search,
    /// A row, by index into the worlds.
    Row(usize),
    Play,
    Create,
    Edit,
    Delete,
    Recreate,
    Back,
}

/// Java's `HeaderAndFooterLayout(this, 8 + 9 + 8 + 20 + 4, 60)`.
const HEADER: f32 = 49.0;
const FOOTER: f32 = 60.0;
/// The rows, as wide as the footer's buttons under them (Java's are 270
/// wide), and Java's height.
const ROW_W: f32 = 310.0;
const ROW_H: f32 = 36.0;
const SEARCH_MAX: usize = 32;
/// Java's double-click time.
const DOUBLE_CLICK_MS: u128 = 250;
/// The second and third lines.
const LINE_GREY: Color = rgb(style::token::MENU_DIM);
/// `ChatFormatting.RED`, which a hardcore world's mode has too (Java's
/// 0xFFFF0000 is hard to read over a dark backdrop).
const RED: Color = [1.0, 0.33, 0.33, 1.0];
const YELLOW: Color = rgb(style::token::YELLOW_TEXT);

pub(in crate::app) struct SelectWorld {
    search: TextField,
    worlds: Vec<Summary>,
    /// v1.13 Track 9: for each of them, the mods it is without.
    away: Vec<Vec<Absent>>,
    /// The selected world's folder.
    selected: Option<String>,
    last_click: Option<(usize, Instant)>,
    /// Set by Edit World and deletion when the list on disk changed.
    stale: Rc<Cell<bool>>,
}

impl SelectWorld {
    pub fn new<H: TitleHost>(host: &H) -> Self {
        Self::with_search(host, "")
    }

    /// The flag that makes the list reload on its next tick.
    pub fn stale(&self) -> Rc<Cell<bool>> {
        self.stale.clone()
    }

    fn with_search<H: TitleHost>(host: &H, search: &str) -> Self {
        host.forget_icons();
        let (worlds, away) = Self::read(host);
        Self {
            search: TextField::with_text(search, SEARCH_MAX).hint("Search..."),
            worlds,
            away,
            selected: None,
            last_click: None,
            stale: Rc::default(),
        }
    }

    fn read<H: TitleHost>(host: &H) -> (Vec<Summary>, Vec<Vec<Absent>>) {
        let worlds = worlds::list(host.saves_dir());
        let installed = host.installed_mods();
        let away = worlds.iter().map(|w| absent(&installed, &w.mods)).collect();
        (worlds, away)
    }

    /// Worlds the search lets through, as indices.
    fn shown(&self) -> Vec<usize> {
        (0..self.worlds.len()).filter(|&i| self.worlds[i].matches(self.search.text())).collect()
    }

    /// Whether no world is saved.
    pub fn is_empty(&self) -> bool {
        self.worlds.is_empty()
    }

    /// The selected world: the one chosen while the search shows it, else
    /// the first in the list, which was played last.
    fn current(&self) -> Option<&Summary> {
        let shown = || self.worlds.iter().filter(|w| w.matches(self.search.text()));
        shown().find(|w| Some(&w.dir) == self.selected.as_ref()).or_else(|| shown().next())
    }

    fn reload<H: TitleHost>(&mut self, host: &H) {
        host.forget_icons();
        (self.worlds, self.away) = Self::read(host);
        self.last_click = None;
    }

    fn list_rect((sw, sh): Size) -> Rect {
        // The scroll bar goes 8 pixels right of the rows, as in Java.
        [((sw - ROW_W) / 2.0).floor(), HEADER, ROW_W + 14.0, (sh - HEADER - FOOTER).max(ROW_H)]
    }

    /// Java's delete question; Delete removes the folder and refreshes the list.
    fn confirm_delete<H: TitleHost>(world: &Summary, stale: Rc<Cell<bool>>) -> Confirm<H> {
        let dir = world.dir.clone();
        Confirm::new(
            "Are you sure you want to delete this world?",
            vec![format!("'{}' will be lost forever! (A long time!)", world.name)],
            "Delete",
            move |host: &mut H| {
                stale.set(true);
                match delete(host, &dir) {
                    Ok(()) => Step::Stay,
                    Err(e) => Step::push(Notice::new("Failed to delete world", vec![e])),
                }
            },
        )
    }
}

/// Deletes a world's folder, refusing names that aren't plain world folders.
pub(super) fn delete<H: TitleHost>(host: &H, dir: &str) -> Result<(), String> {
    crate::data::validate_world_name(dir).map_err(|e| format!("\"{dir}\" isn't a world folder: {e}"))?;
    let path = host.saves_dir().join(dir);
    if crate::world::storage::Storage::for_world(&path).locked_elsewhere() {
        return Err(format!("\"{dir}\" is open in another VoxelCraft window. Close it, then try again."));
    }
    std::fs::remove_dir_all(&path).map_err(|e| {
        format!(
            "Could not delete \"{dir}\": {e}. Some of it may be left; delete the folder by hand from the saves folder."
        )
    })?;
    log::info!("deleted world {}", path.display());
    Ok(())
}

/// Opens a world the way Java's `WorldOpenFlows` does: a world last saved by
/// a newer version asks for a backup first. The summary is read again first,
/// so a save made by another window since the list was built still counts.
pub(super) fn open<H: TitleHost>(host: &H, world: &Summary, stale: Rc<Cell<bool>>) -> Step<H> {
    let Some(world) = worlds::summary(host.saves_dir(), &world.dir) else {
        return Step::push(Notice::new("Failed to access world", vec![format!("\"{}\" is gone.", world.dir)]));
    };
    if world.locked {
        return Step::push(Notice::new(
            "Failed to access world",
            vec![format!("\"{}\" is open in another VoxelCraft window. Close it there, then try again.", world.name)],
        ));
    }
    // Java's `WorldOpenFlows` opens `RecoverWorldDataScreen` for a level
    // file it can't read (v1.0 Track 1).
    if world.unreadable.is_some() {
        return Step::push(super::recover::RecoverWorld::new(host, &world.dir, stale));
    }
    match world.newer() {
        Some(version) => Step::push(prompts::BackupConfirm::downgrade(world.clone(), version)),
        None if world.has_dimensions(host.saves_dir(), &host.installed_mods()) => {
            Step::push(prompts::BackupConfirm::experimental(world))
        }
        None => play(host, &world),
    }
}

/// v1.13 Track 9: opens a world once its other questions are answered,
/// asking first if it would be without a mod it was saved with.
pub(super) fn play<H: TitleHost>(host: &H, world: &Summary) -> Step<H> {
    match MissingMods::ask(&world.dir, &host.installed_mods(), &world.mods) {
        Some(question) => Step::push(question),
        None => Step::Out(Action::Play(world.dir.clone(), None)),
    }
}

impl<H: TitleHost> Screen<H> for SelectWorld {
    type Id = Id;

    fn title(&self, _: &H) -> String {
        "Select World".into()
    }

    fn widgets(&self, _: &H, size: Size) -> Vec<Widget<Id>> {
        let (sw, sh) = size;
        let cx = (sw / 2.0).floor();
        let mut out = vec![Widget::field(Id::Search, [cx - 100.0, 21.0, 200.0, BUTTON_H])];
        let [x, top, ..] = Self::list_rect(size);
        for (k, i) in self.shown().into_iter().enumerate() {
            let mut row = Widget::custom(Id::Row(i), [x, top + 4.0 + k as f32 * ROW_H, ROW_W, ROW_H]).scrolling();
            let world = &self.worlds[i];
            if world.locked {
                row = row.tooltip("Locked by another running instance of VoxelCraft.");
            } else if let Some(e) = &world.unreadable {
                row = row.tooltip(format!("Its level.txt can't be read: {e}"));
            } else if world.newer().is_some() {
                row = row.tooltip("World was saved in a newer version,\nand loading it could cause problems!");
            } else if let Some((_, mods)) = missing::mark(&self.away[i]) {
                row = row.tooltip(mods);
            }
            out.push(row);
        }
        let current = self.current();
        // Java's `isDisabled`/`requiresFileFixing`: locked worlds can only be
        // deleted. An unreadable one (`CorruptedLevelSummary`) can't be edited
        // or re-created, and its primary button, "Attempt to Recover", opens
        // the recovery screen (v1.0 Track 1).
        let usable = current.is_some_and(|w| !w.locked && w.unreadable.is_none());
        let unreadable = current.is_some_and(|w| w.unreadable.is_some());
        let play = if unreadable { "Attempt to Recover" } else { "Play Selected World" };
        // Java's footer: a 4-column grid, 71-pixel columns 8 apart, rows 4 apart.
        let left = cx - 154.0;
        let (row1, row2) = ((sh - FOOTER + 8.0).floor(), (sh - FOOTER + 32.0).floor());
        let col = |c: f32, y: f32, w: f32| [left + c * 79.0, y, w, BUTTON_H];
        out.extend([
            Widget::button(Id::Play, col(0.0, row1, 150.0), play).primary().enabled(current.is_some_and(|w| !w.locked)),
            Widget::button(Id::Create, col(2.0, row1, 150.0), "Create New World"),
            Widget::button(Id::Edit, col(0.0, row2, 71.0), "Edit").enabled(usable),
            Widget::button(Id::Delete, col(1.0, row2, 71.0), "Delete").enabled(current.is_some_and(|w| !w.locked)),
            Widget::button(Id::Recreate, col(2.0, row2, 71.0), "Re-Create")
                // Java's `canRecreate`: not locked by another window, and readable.
                .enabled(current.is_some_and(|w| !w.locked && w.unreadable.is_none())),
            Widget::button(Id::Back, col(3.0, row2, 71.0), "Back"),
        ]);
        out
    }

    fn activate(&mut self, host: &mut H, id: Id) -> Step<H> {
        if let Id::Row(i) = id {
            self.selected = self.worlds.get(i).map(|w| w.dir.clone());
            return match self.current() {
                Some(world) if !world.locked => open(host, world, self.stale.clone()),
                _ => Step::Stay,
            };
        }
        let current = self.current().cloned();
        match (id, current) {
            // Enter in the search field plays the selected world too.
            (Id::Play | Id::Search, Some(world)) if !world.locked => open(host, &world, self.stale.clone()),
            (Id::Create, _) => Step::push(create::CreateWorld::new()),
            (Id::Edit, Some(world)) => Step::push(edit::EditWorld::new(&world, self.stale.clone())),
            (Id::Delete, Some(world)) => Step::push(Self::confirm_delete(&world, self.stale.clone())),
            // `recreateWorld`: a world whose settings can't be read shows an error.
            (Id::Recreate, Some(world)) => match &world.options {
                Ok(_) => Step::push(create::CreateWorld::recreate(host, &world)),
                Err(e) => Step::push(Notice::new(
                    "An error occurred!",
                    vec!["Something went wrong while trying to recreate a world.".into(), e.clone()],
                )),
            },
            (Id::Back, _) => Step::Pop,
            _ => Step::Stay,
        }
    }

    fn click(&mut self, host: &mut H, id: Id) -> Step<H> {
        let Id::Row(i) = id else { return self.activate(host, id) };
        let double = self.last_click.is_some_and(|(j, t)| j == i && t.elapsed().as_millis() < DOUBLE_CLICK_MS);
        self.selected = self.worlds.get(i).map(|w| w.dir.clone());
        self.last_click = Some((i, Instant::now()));
        if double { self.activate(host, id) } else { Step::Stay }
    }

    fn focus(&mut self, _: &mut H, id: Id) {
        if let Id::Row(i) = id {
            self.selected = self.worlds.get(i).map(|w| w.dir.clone());
        }
    }

    fn field(&mut self, id: Id) -> Option<&mut TextField> {
        (id == Id::Search).then_some(&mut self.search)
    }

    fn field_ref(&self, id: Id) -> Option<&TextField> {
        (id == Id::Search).then_some(&self.search)
    }

    fn tick(&mut self, host: &mut H) -> Step<H> {
        if self.stale.take() {
            self.reload(host);
            // Java opens Create New World once the last world is gone.
            if self.worlds.is_empty() {
                return Step::replace(create::CreateWorld::new());
            }
        }
        Step::Stay
    }

    fn list(&self, _: &H, size: Size) -> Option<Rect> {
        Some(Self::list_rect(size))
    }

    fn scroll_step(&self) -> f32 {
        ROW_H / 2.0
    }

    fn initial_focus(&self) -> Option<Id> {
        Some(Id::Search)
    }

    fn title_y(&self, _: Size, _: f32) -> f32 {
        8.0
    }

    /// v0.18 Track 7: an empty list says why, and what to do (Java's list
    /// shows nothing).
    fn draw(&self, _: &H, ui: &mut Ui, size: Size, _: f32) {
        if !self.shown().is_empty() {
            return;
        }
        let [x, top, w, _] = Self::list_rect(size);
        let cx = x + ROW_W / 2.0;
        let lines = empty_message(self.worlds.len(), self.search.text());
        for (i, (line, color)) in lines.iter().enumerate() {
            let line = fit(line, w.min(ROW_W + 40.0));
            ui.text((cx - Ui::text_width(&line) / 2.0).floor(), top + 24.0 + i as f32 * 12.0, &line, *color);
        }
    }

    fn draw_custom(&self, host: &H, ui: &mut Ui, id: Id, rect: Rect, look: Look) {
        let Id::Row(i) = id else { return };
        let Some(world) = self.worlds.get(i) else { return };
        let [x, y, w, _] = rect;
        style::row(ui, rect, self.current().is_some_and(|c| c.dir == world.dir), look.hovered, look.focused);
        let (cx, cy) = (x + 2.0, y + 2.0);
        draw_icon(ui, [cx, cy, 32.0, 32.0], look.hovered, host.world_icon(&world.dir));
        let text_x = cx + 38.0;
        let room = x + w - 6.0 - text_x;
        ui.text(text_x, cy + 2.0, &fit(&world.name, room), WHITE);
        draw_segments(ui, text_x, cy + 13.0, room, &info(world, &self.away[i]));
        ui.text(text_x, cy + 23.0, &fit(&world.folder_and_date(), room), LINE_GREY);
    }
}

/// The second line (Java's third): game mode, then notes, then the version
/// that saved it where that isn't this one.
fn info(world: &Summary, away: &[Absent]) -> Vec<(String, Color)> {
    if world.locked {
        return vec![("Locked by another running instance of VoxelCraft.".into(), RED)];
    }
    if world.unreadable.is_some() {
        // Java's `recover_world.warning`.
        return vec![("Failed to load world summary".into(), RED)];
    }
    let mode = if world.hardcore { RED } else { LINE_GREY };
    let mut out = vec![(world.mode_name().to_string(), mode)];
    // Second, so a long line isn't cut before it.
    if let Some((mark, _)) = missing::mark(away) {
        out.push((", ".into(), LINE_GREY));
        out.push((mark.into(), YELLOW));
    }
    // v1.0 R17d: `LevelSummary.createInfo`'s `selectWorld.commands`.
    if world.commands {
        out.push((", Commands".into(), LINE_GREY));
    }
    if world.nether {
        out.push((", in the Nether".into(), LINE_GREY));
    }
    if world.legacy {
        out.push((", pre-0.6 terrain".into(), LINE_GREY));
    }
    if world.version_name() != crate::update::Version::current().short() {
        out.push((", Version: ".into(), LINE_GREY));
        let version = if world.newer().is_some() { RED } else { LINE_GREY };
        out.push((world.version_name(), version));
    }
    out
}

/// Coloured runs of text on one line, cut short with "..." to `room` as
/// Java's clamped text widgets are.
fn draw_segments(ui: &mut Ui, x: f32, y: f32, room: f32, parts: &[(String, Color)]) {
    let whole: String = parts.iter().map(|(t, _)| t.as_str()).collect();
    let fitted = fit(&whole, room);
    // `fit` keeps a prefix of the text, then adds "...".
    let cut = fitted != whole;
    let mut left = if cut { fitted.chars().count() - 3 } else { usize::MAX };
    let (mut at, mut color) = (x, LINE_GREY);
    for (text, c) in parts {
        if left == 0 {
            break;
        }
        let end = text.char_indices().nth(left).map_or(text.len(), |(i, _)| i);
        let shown = &text[..end];
        ui.text(at, y, shown, *c);
        at += Ui::text_width(shown);
        left = left.saturating_sub(shown.chars().count());
        color = *c;
    }
    if cut {
        ui.text(at, y, "...", color);
    }
}

/// The lines an empty list shows: none saved yet, or none matching.
pub(super) fn empty_message(worlds: usize, search: &str) -> Vec<(String, Color)> {
    if worlds == 0 {
        vec![("No worlds yet".into(), WHITE), ("Choose Create New World to make one.".into(), LINE_GREY)]
    } else {
        let n = if worlds == 1 { "1 world".to_string() } else { format!("{worlds} worlds") };
        vec![(format!("No worlds match \"{search}\""), WHITE), (format!("Clear the search to see all {n}."), LINE_GREY)]
    }
}

/// The world's icon (`part` of the UI image atlas), else the default icon,
/// with Java's hover wash and play arrow while the row is hovered.
fn draw_icon(ui: &mut Ui, [x, y, w, h]: Rect, hovered: bool, part: Option<[f32; 4]>) {
    let default = crate::render::ui::DEFAULT_ICON_RECT;
    let part = part.unwrap_or([default.x as f32, default.y as f32, default.w as f32, default.h as f32]);
    ui.image(x, y, w, h, part, WHITE);
    if hovered {
        // `0xA0909090`, blended as Java blends it.
        ui.rect(x, y, w, h, crate::app::gui::style::argb(voxelcraft::title::icon::HOVER_FILL));
        ui.text_scaled(x + 10.0, y + 8.0, ">", WHITE, 2.0);
    }
}
