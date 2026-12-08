//! v1.6 Track 1: Java 26.3's Select Data Packs screen
//! (`PackSelectionScreen` over `PackSelectionModel`), opened from Create
//! New World's More tab. Available packs on the left, selected on the
//! right with the highest priority at the top; activating a row (a click,
//! Enter or the controller's A) moves it across, Shift+Up and Shift+Down
//! move a selected pack, and Done keeps the choice for the new world.
//!
//! As in Java, packs are added by putting them in the folder Open Pack
//! Folder shows (a temporary `mcworld-` folder copied into the world's
//! `datapacks` when it is created), and the screen notices the folder
//! change. v1.7 Track 4 adds Java's search box (`filterEntries`: the id,
//! title or description holding the text), each pack's `pack.png` icon,
//! files dropped on the window (`onFilesDrop`, copied into the folder
//! after a question) and Done's check of the new selection
//! (`CreateWorldScreen.tryApplyNewDataPacks`): a changed selection is
//! loaded first, and when that fails Java's "Data pack validation
//! failed!" offers Go Back (the screen again with the earlier choice) or
//! Reset to Default. Not here yet: the hover arrows (rows move with a
//! click, Enter or A, and Shift+Up/Down) and the "Validating selected
//! data packs..." screen (the check takes no noticeable time).

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use voxelcraft::datapack::{DataPackConfig, Location, Pack, Repository};
use winit::keyboard::KeyCode;

use super::TitleHost;
use crate::app::gui::{BUTTON_H, Confirm, Key, Look, Rect, Screen, Size, Step, TextField, Widget, fit};
use crate::app::options::pack_drop;
use crate::app::options::resource_packs::{layer_icon, pack_icon, unknown_icon, unknown_icon_pixels, vanilla_icon};
use crate::render::ui::{self, Color, Ui, WHITE};
use voxelcraft::resource_pack::strings;

const LIST_W: f32 = 200.0;
const ROW_H: f32 = 36.0;
/// v1.7 Track 4: Java's header (`4 + 9 + 4 + 9 + 4 + 15 + 4`): the title,
/// the drop line and the search box.
const HEADER: f32 = 49.0;
const SEARCH_MAX: usize = 64;
const FOOTER: f32 = 33.0;
/// The list's own header ("Available", "Selected").
const LIST_HEADER: f32 = 16.0;
const GREY: Color = [0xAA as f32 / 255.0, 0xAA as f32 / 255.0, 0xAA as f32 / 255.0, 1.0];
const LINE_GREY: Color = [0x80 as f32 / 255.0, 0x80 as f32 / 255.0, 0x80 as f32 / 255.0, 1.0];
/// `TransferableSelectionList`'s incompatible row backdrop (0xFF770000).
const INCOMPATIBLE: Color = [0x77 as f32 / 255.0, 0.0, 0.0, 1.0];
const RED: Color = [1.0, 0x55 as f32 / 255.0, 0x55 as f32 / 255.0, 1.0];

/// What Create New World keeps between visits: the temporary pack folder
/// and the chosen configuration.
#[derive(Clone, Debug)]
pub(in crate::app) struct PackChoice {
    pub dir: PathBuf,
    pub config: DataPackConfig,
}

/// `CreateWorldScreen.getOrCreateTempDataPackDir`: a fresh `mcworld-` folder.
pub(in crate::app) fn temp_dir() -> std::io::Result<PathBuf> {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("mcworld-{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Id {
    /// v1.7 Track 4: the search box.
    Search,
    /// A row among those the search lets through.
    Available(usize),
    /// Display order: the top (highest priority) first.
    Selected(usize),
    OpenFolder,
    Done,
}

/// `PackSelectionModel`.
struct Model {
    repo: Repository,
    /// Bottom (lowest priority) first, as saved.
    selected: Vec<String>,
}

impl Model {
    fn unselected(&self) -> Vec<&Pack> {
        self.repo.available().filter(|p| !self.selected.contains(&p.id)).collect()
    }

    /// The selected list as shown: the top first.
    fn shown_selected(&self) -> Vec<&Pack> {
        self.selected.iter().rev().filter_map(|id| self.repo.pack(id)).collect()
    }

    /// `Entry.select`: in at the pack's default position.
    fn select(&mut self, id: &str) {
        let Some(pack) = self.repo.pack(id).cloned() else { return };
        if self.selected.contains(&pack.id) {
            return;
        }
        let repo = &self.repo;
        Pack::insert(&mut self.selected, &pack, false, |id| repo.pack(id).map(|p| (p.fixed, p.top)));
    }

    /// `Entry.unselect`, unless the pack is required.
    fn unselect(&mut self, id: &str) {
        if self.repo.pack(id).is_some_and(|p| !p.required) {
            self.selected.retain(|s| s != id);
        }
    }

    /// `moveUp` / `moveDown` on the shown list: `up` raises the priority.
    /// A fixed pack doesn't move, and none moves past one.
    fn shift(&mut self, id: &str, up: bool) -> bool {
        let Some(i) = self.selected.iter().position(|s| s == id) else { return false };
        let j = if up { i + 1 } else { i.wrapping_sub(1) };
        let fixed = |id: &String| self.repo.pack(id).is_some_and(|p| p.fixed);
        if j >= self.selected.len() || fixed(&self.selected[i]) || fixed(&self.selected[j]) {
            return false;
        }
        self.selected.swap(i, j);
        true
    }

    /// Reads the folder again (`PackSelectionModel.findNewPacks`), keeping
    /// the selection that still exists.
    fn rescan(&mut self) {
        self.repo.reload();
        let repo = &self.repo;
        self.selected.retain(|id| repo.is_available(id));
    }

    fn config(&self) -> DataPackConfig {
        let disabled = self.repo.available().filter(|p| !self.selected.contains(&p.id)).map(|p| p.id.clone()).collect();
        DataPackConfig { enabled: self.selected.clone(), disabled }
    }
}

/// The folder's entries and when each last changed, to notice packs
/// added or removed (`PackSelectionScreen.Watcher`).
fn signature(dir: &std::path::Path) -> Vec<(std::ffi::OsString, Option<std::time::SystemTime>)> {
    let mut out: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| (e.file_name(), e.metadata().and_then(|m| m.modified()).ok()))
        .collect();
    out.sort();
    out
}

pub(in crate::app) struct DataPacksScreen {
    model: Rc<RefCell<Model>>,
    out: Rc<RefCell<Option<PackChoice>>>,
    dir: PathBuf,
    focused: Option<Id>,
    /// Rows scrolled off the top of each list.
    scroll: [usize; 2],
    /// Where the pointer is, for the wheel.
    pointer_x: f32,
    width: f32,
    checked: Instant,
    seen: Vec<(std::ffi::OsString, Option<std::time::SystemTime>)>,
    /// v1.7 Track 4: the choice the screen opened with (Done's check runs
    /// only when the selection changed, and Go Back returns to it).
    initial: DataPackConfig,
    search: TextField,
    /// Each pack's icon in the UI atlas (`None`: the unknown-pack icon),
    /// read again on the next tick when `None`.
    icons: Option<HashMap<String, Option<[f32; 4]>>>,
    /// Dropped files the player agreed to add.
    dropped: pack_drop::Pending,
}

impl DataPacksScreen {
    /// Opens on `choice`'s folder and selection; Done writes them back.
    pub fn new(out: Rc<RefCell<Option<PackChoice>>>, choice: PackChoice) -> Self {
        let mut repo = Repository::new(Some(choice.dir.clone()));
        repo.reload();
        let mut model = Model { repo, selected: Vec::new() };
        for id in &choice.config.enabled {
            if model.repo.is_available(id) {
                model.selected.push(id.clone());
            }
        }
        // New packs not named as disabled start selected, as a world's do.
        let fresh: Vec<String> = model
            .repo
            .available()
            .filter(|p| !choice.config.disabled.contains(&p.id) && !model.selected.contains(&p.id))
            .filter(|p| p.source == voxelcraft::datapack::Source::World)
            .map(|p| p.id.clone())
            .collect();
        for id in fresh {
            model.select(&id);
        }
        // Required packs (vanilla) are always there.
        let required: Vec<String> = model.repo.available().filter(|p| p.required).map(|p| p.id.clone()).collect();
        for id in required {
            model.select(&id);
        }
        Self {
            model: Rc::new(RefCell::new(model)),
            out,
            seen: signature(&choice.dir),
            initial: choice.config,
            search: TextField::new(SEARCH_MAX).hint(strings::get("gui.packSelection.search")),
            icons: None,
            dropped: Rc::default(),
            dir: choice.dir,
            focused: None,
            scroll: [0, 0],
            pointer_x: 0.0,
            width: 0.0,
            checked: Instant::now(),
        }
    }

    /// v1.7 Track 4: the rows of one list the search lets through
    /// (`filterEntries`: the id, title or description holding the text,
    /// ignoring case).
    fn shown(&self, selected: bool) -> Vec<Pack> {
        let model = self.model.borrow();
        let list = if selected { model.shown_selected() } else { model.unselected() };
        let query = self.search.text().to_lowercase();
        list.into_iter()
            .filter(|p| {
                query.trim().is_empty()
                    || p.id.to_lowercase().contains(&query)
                    || p.title.to_lowercase().contains(&query)
                    || p.description.to_lowercase().contains(&query)
            })
            .cloned()
            .collect()
    }

    /// Reads each pack's icon into the UI atlas (Java's `loadPackIcon`).
    fn load_icons<H: TitleHost>(&mut self, host: &mut H) {
        host.upload_ui_image(ui::pack_icon_slot(0), &unknown_icon_pixels());
        host.upload_ui_image(ui::pack_icon_slot(1), &layer_icon(voxelcraft::world::block::tex::GRASS_SIDE));
        let mut icons = HashMap::new();
        let mut slot = 2;
        for pack in self.model.borrow().repo.available() {
            let icon = match &pack.location {
                Location::BuiltIn => Some(vanilla_icon()),
                Location::Folder(dir) => pack_icon(host, &mut slot, &pack.id, std::fs::read(dir.join("pack.png")).ok()),
                Location::Zip(file) => {
                    let png = voxelcraft::resource_pack::zip::Zip::open(file).ok().and_then(|z| z.read("pack.png"));
                    pack_icon(host, &mut slot, &pack.id, png)
                }
            };
            icons.insert(pack.id.clone(), icon);
        }
        self.icons = Some(icons);
    }

    /// Done (`tryApplyNewDataPacks`): an unchanged choice goes back as it
    /// is; a changed one is loaded first, and kept only if that works.
    fn done<H: TitleHost>(&mut self) -> Step<H> {
        match self.checked() {
            Ok(config) => {
                *self.out.borrow_mut() = Some(PackChoice { dir: self.dir.clone(), config });
                Step::Pop
            }
            Err(problems) => {
                for p in &problems {
                    log::warn!("Failed to validate datapack: {p}");
                }
                Step::replace(ValidationFailed {
                    out: Rc::clone(&self.out),
                    dir: self.dir.clone(),
                    back: self.initial.clone(),
                })
            }
        }
    }

    /// The choice Done keeps, or why loading it failed.
    fn checked(&self) -> Result<DataPackConfig, Vec<String>> {
        let config = self.model.borrow().config();
        if config == self.initial {
            return Ok(config);
        }
        let mut repo = self.model.borrow().repo.clone();
        repo.set_selected(&config.enabled);
        let problems = voxelcraft::datapack::DataPacks::load(&repo).validation_problems();
        if problems.is_empty() { Ok(config) } else { Err(problems) }
    }

    /// How many rows fit in a list.
    fn rows((_, sh): Size) -> usize {
        (((sh - HEADER - FOOTER - LIST_HEADER - 4.0) / ROW_H).floor().max(1.0)) as usize
    }

    fn list_x(sw: f32, right: bool) -> f32 {
        let cx = (sw / 2.0).floor();
        if right { cx + 15.0 } else { cx - 15.0 - LIST_W }
    }

    fn toggle<H: TitleHost>(&mut self, id: Id) -> Step<H> {
        match id {
            Id::Available(i) => {
                let Some(pack) = self.shown(false).get(i).cloned() else { return Step::Stay };
                if !pack.compatibility.is_compatible() {
                    // `PackSelectionModel.EntryBase.select`'s confirmation.
                    let model = Rc::clone(&self.model);
                    let id = pack.id.clone();
                    return Step::push(
                        Confirm::new(
                            "Are you sure you want to load this pack?",
                            vec![pack.compatibility.confirmation().to_string()],
                            "Yes",
                            move |_: &mut H| {
                                model.borrow_mut().select(&id);
                                // The question closes; the screen stays.
                                Step::Stay
                            },
                        )
                        .no("No"),
                    );
                }
                self.model.borrow_mut().select(&pack.id);
            }
            Id::Selected(i) => {
                let Some(id) = self.shown(true).get(i).map(|p| p.id.clone()) else { return Step::Stay };
                self.model.borrow_mut().unselect(&id);
            }
            _ => {}
        }
        Step::Stay
    }
}

impl<H: TitleHost> Screen<H> for DataPacksScreen {
    type Id = Id;

    fn title(&self, _: &H) -> String {
        "Select Data Packs".into()
    }

    fn widgets(&self, _: &H, size: Size) -> Vec<Widget<Id>> {
        let (sw, sh) = size;
        let rows = Self::rows(size);
        let top = HEADER + LIST_HEADER + 4.0;
        let cx = (sw / 2.0).floor();
        let mut out = vec![Widget::field(Id::Search, [cx - 100.0, 30.0, 200.0, 15.0])];
        let lists = [self.shown(false).len(), self.shown(true).len()];
        for (side, &count) in lists.iter().enumerate() {
            let x = Self::list_x(sw, side == 1);
            let first = self.scroll[side].min(count.saturating_sub(rows));
            for (row, i) in (first..count.min(first + rows)).enumerate() {
                let id = if side == 0 { Id::Available(i) } else { Id::Selected(i) };
                out.push(Widget::custom(id, [x, top + row as f32 * ROW_H, LIST_W, ROW_H]));
            }
        }
        let y = (sh - FOOTER + (FOOTER - BUTTON_H) / 2.0).floor();
        out.push(
            Widget::button(Id::OpenFolder, [cx - 154.0, y, 150.0, BUTTON_H], "Open Pack Folder")
                .tooltip("(Place pack files here)"),
        );
        let any = !self.model.borrow().selected.is_empty();
        out.push(Widget::button(Id::Done, [cx + 4.0, y, 150.0, BUTTON_H], "Done").enabled(any));
        out
    }

    fn activate(&mut self, host: &mut H, id: Id) -> Step<H> {
        match id {
            Id::OpenFolder => {
                host.open_path(&self.dir);
                Step::Stay
            }
            Id::Done => self.done(),
            Id::Search => Step::Stay,
            row => self.toggle(row),
        }
    }

    fn focus(&mut self, _: &mut H, id: Id) {
        self.focused = Some(id);
    }

    /// Shift+Up and Shift+Down move the focused selected pack.
    fn typed(&mut self, _: &mut H, key: &Key) -> bool {
        let up = match key.code {
            KeyCode::ArrowUp => true,
            KeyCode::ArrowDown => false,
            _ => return false,
        };
        let Some(Id::Selected(i)) = self.focused.filter(|_| key.shift) else { return false };
        let id = self.shown(true).get(i).map(|p| p.id.clone());
        if let Some(id) = id
            && self.model.borrow_mut().shift(&id, up)
        {
            self.focused = Some(Id::Selected(if up { i.saturating_sub(1) } else { i + 1 }));
        }
        true
    }

    fn pointer(&mut self, _: &mut H, at: (f32, f32), _: bool, (sw, _): Size) {
        self.pointer_x = at.0;
        self.width = sw;
    }

    fn wheel(&mut self, _: &mut H, (_, up): (f32, f32)) -> bool {
        let side = usize::from(self.pointer_x >= (self.width / 2.0).floor());
        self.scroll[side] =
            if up > 0.0 { self.scroll[side].saturating_sub(1) } else { self.scroll[side].saturating_add(1) };
        let count = self.shown(side == 1).len();
        self.scroll[side] = self.scroll[side].min(count);
        true
    }

    fn tick(&mut self, host: &mut H) -> Step<H> {
        // v1.7 Track 4: the confirmed drop, copied into the folder.
        let mut next = Step::Stay;
        let dropped = self.dropped.borrow_mut().take();
        if let Some(files) = dropped {
            let (copied, then) = pack_drop::finish(&files, &self.dir, |title, folder| host.toast(&title, &folder));
            if copied {
                self.seen = signature(&self.dir);
                self.model.borrow_mut().rescan();
                self.icons = None;
            }
            next = then;
        }
        // `PackSelectionScreen.tick`: look at the folder every second.
        if self.checked.elapsed() >= Duration::from_secs(1) {
            self.checked = Instant::now();
            let now = signature(&self.dir);
            if now != self.seen {
                self.seen = now;
                self.model.borrow_mut().rescan();
                self.icons = None;
            }
        }
        if self.icons.is_none() {
            self.load_icons(host);
        }
        next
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

    fn title_y(&self, _: Size, _: f32) -> f32 {
        4.0
    }

    /// v1.7 Track 4: `onFilesDrop`.
    fn dropped(&mut self, _: &mut H, files: Vec<PathBuf>) -> Step<H> {
        pack_drop::confirm(files, &self.dropped)
    }

    fn draw(&self, _: &H, ui: &mut Ui, (sw, sh): Size, _: f32) {
        let cx = (sw / 2.0).floor();
        let info = "Drag and drop files into this window to add packs";
        ui.text(cx - (Ui::text_width(info) / 2.0).floor(), 17.0, info, GREY);
        let bottom = sh - FOOTER;
        for (side, title) in ["Available", "Selected"].into_iter().enumerate() {
            let x = Self::list_x(sw, side == 1);
            ui.rect(x, HEADER, LIST_W, bottom - HEADER, [0.0, 0.0, 0.0, 0.5]);
            // Java's list headers: bold and underlined.
            let w = Ui::text_width(title);
            let tx = x + ((LIST_W - w) / 2.0).floor();
            ui.text(tx, HEADER + 4.0, title, WHITE);
            ui.text(tx + 1.0, HEADER + 4.0, title, WHITE);
            ui.rect(tx, HEADER + 13.0, w + 1.0, 1.0, WHITE);
        }
    }

    fn draw_custom(&self, _: &H, ui: &mut Ui, id: Id, rect: Rect, look: Look) {
        let pack = match id {
            Id::Available(i) => self.shown(false).get(i).cloned(),
            Id::Selected(i) => self.shown(true).get(i).cloned(),
            _ => None,
        };
        let Some(pack) = pack else { return };
        let [x, y, w, h] = rect;
        let compatible = pack.compatibility.is_compatible();
        if !compatible {
            ui.rect(x, y, w, h, INCOMPATIBLE);
        }
        if look.focused {
            ui.rect(x, y, w, h, if look.focused { WHITE } else { LINE_GREY });
            ui.rect(x + 1.0, y + 1.0, w - 2.0, h - 2.0, if compatible { [0.0, 0.0, 0.0, 1.0] } else { INCOMPATIBLE });
        }
        // v1.7 Track 4: the pack's icon.
        let icon = self.icons.as_ref().and_then(|i| i.get(&pack.id).copied().flatten()).unwrap_or_else(unknown_icon);
        ui.image(x + 2.0, y + 2.0, 32.0, 32.0, icon, WHITE);
        let text_x = x + 37.0;
        let room = x + w - 2.0 - text_x;
        let (title, description, colour) = if !compatible && look.hovered {
            ("Incompatible".to_string(), pack.compatibility.description().to_string(), RED)
        } else {
            (pack.title.clone(), pack.extended_description(), LINE_GREY)
        };
        ui.text(text_x, y + 3.0, &fit(&title, room), WHITE);
        let lines = wrap(&description, room);
        for (n, line) in lines.iter().take(2).enumerate() {
            ui.text(text_x, y + 14.0 + n as f32 * 9.0, line, colour);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum FailedId {
    Back,
    Reset,
}

/// v1.7 Track 4: Java's `ConfirmScreen` for a failed check
/// ("Data pack validation failed!", Go Back and Reset to Default), which
/// opens Select Data Packs again with the earlier choice or the default.
pub(in crate::app) struct ValidationFailed {
    out: Rc<RefCell<Option<PackChoice>>>,
    dir: PathBuf,
    back: DataPackConfig,
}

impl<H: TitleHost> Screen<H> for ValidationFailed {
    type Id = FailedId;

    fn title(&self, _: &H) -> String {
        strings::get("dataPack.validation.failed")
    }

    fn widgets(&self, _: &H, (sw, sh): Size) -> Vec<Widget<FailedId>> {
        let (x, y) = ((sw / 2.0).floor(), (sh / 2.0).floor());
        vec![
            Widget::button(FailedId::Back, [x - 154.0, y, 150.0, BUTTON_H], strings::get("dataPack.validation.back")),
            Widget::button(FailedId::Reset, [x + 4.0, y, 150.0, BUTTON_H], strings::get("dataPack.validation.reset")),
        ]
    }

    fn activate(&mut self, _: &mut H, id: FailedId) -> Step<H> {
        let config = match id {
            FailedId::Back => self.back.clone(),
            FailedId::Reset => DataPackConfig::default(),
        };
        let choice = PackChoice { dir: self.dir.clone(), config };
        Step::replace(DataPacksScreen::new(Rc::clone(&self.out), choice))
    }

    /// Escape goes back, as Java's `ConfirmScreen` answers no.
    fn back(&mut self, host: &mut H) -> Step<H> {
        self.activate(host, FailedId::Reset)
    }

    fn title_y(&self, (_, sh): Size, _: f32) -> f32 {
        (sh / 2.0).floor() - 30.0
    }
}

/// Splits text into lines no wider than `width`, the second cut with `...`
/// as Java's `MultiLineLabel` rows are.
fn wrap(text: &str, width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split(' ') {
            let next = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if Ui::text_width(&next) > width && !line.is_empty() {
                lines.push(std::mem::take(&mut line));
                line = word.to_string();
            } else {
                line = next;
            }
        }
        lines.push(line);
    }
    if lines.len() > 2 {
        lines.truncate(2);
        let last = format!("{}...", lines[1]);
        lines[1] = fit(&last, width);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vc-dp-screen-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for p in ["a", "b"] {
            std::fs::create_dir_all(dir.join(p)).unwrap();
            std::fs::write(dir.join(p).join("pack.mcmeta"), br#"{"pack":{"description":"x","pack_format":121}}"#)
                .unwrap();
        }
        dir
    }

    #[test]
    fn selecting_moving_and_keeping_packs() {
        let dir = pack_dir("model");
        let mut repo = Repository::new(Some(dir.clone()));
        repo.reload();
        let mut m = Model { repo, selected: vec!["vanilla".into()] };
        assert_eq!(m.unselected().iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["file/a", "file/b"]);
        m.select("file/a");
        m.select("file/b");
        // Shown top first: the last selected is on top.
        assert_eq!(
            m.shown_selected().iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            ["file/b", "file/a", "vanilla"]
        );
        // Vanilla is fixed and required.
        assert!(!m.shift("file/a", false) && !m.shift("vanilla", true));
        m.unselect("vanilla");
        assert!(m.selected.contains(&"vanilla".to_string()));
        assert!(m.shift("file/a", true));
        assert_eq!(m.selected, ["vanilla", "file/b", "file/a"]);
        m.unselect("file/b");
        let config = m.config();
        assert_eq!(config.enabled, ["vanilla", "file/a"]);
        assert_eq!(config.disabled, ["file/b"]);
        std::fs::remove_dir_all(dir.join("a")).unwrap();
        m.rescan();
        assert_eq!(m.selected, ["vanilla"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// v1.7 Track 4: the search box filters both lists, and Done loads a
    /// changed selection first, keeping it only when it loads.
    #[test]
    fn search_and_the_pre_apply_check() {
        let dir = pack_dir("check");
        std::fs::create_dir_all(dir.join("b/data/x/worldgen/biome")).unwrap();
        std::fs::write(dir.join("b/data/x/worldgen/biome/broken.json"), b"{ not json").unwrap();
        let out = Rc::new(RefCell::new(None));
        let config =
            DataPackConfig { enabled: vec!["vanilla".into(), "file/a".into()], disabled: vec!["file/b".into()] };
        let mut screen = DataPacksScreen::new(Rc::clone(&out), PackChoice { dir: dir.clone(), config });
        let ids = |v: Vec<Pack>| v.into_iter().map(|p| p.id).collect::<Vec<_>>();
        assert_eq!(ids(screen.shown(false)), ["file/b"]);
        assert_eq!(ids(screen.shown(true)), ["file/a", "vanilla"]);
        screen.search.set("FILE/");
        assert_eq!(ids(screen.shown(true)), ["file/a"], "ids match ignoring case");
        screen.search.set("nothing like it");
        assert!(screen.shown(false).is_empty() && screen.shown(true).is_empty());
        screen.search.set("");
        // Unchanged: no check.
        assert!(screen.checked().is_ok());
        screen.model.borrow_mut().select("file/b");
        let problems = screen.checked().expect_err("b's biome doesn't parse");
        assert!(problems.iter().any(|p| p.contains("broken")), "{problems:?}");
        screen.model.borrow_mut().unselect("file/b");
        screen.model.borrow_mut().unselect("file/a");
        assert_eq!(screen.checked().unwrap().enabled, ["vanilla"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn long_descriptions_take_two_lines() {
        let lines = wrap(&"word ".repeat(80), 150.0);
        assert_eq!(lines.len(), 2);
        assert!(lines[1].ends_with("..."));
    }
}
