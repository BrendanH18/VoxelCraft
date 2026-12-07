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
//! change. Not here yet (listed in the v1.6 Track 1 record): dropping
//! files on the window, the search box, pack icons (`pack.png`; every
//! row shows the default icon) and the hover arrows.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use voxelcraft::datapack::{DataPackConfig, Pack, Repository};
use winit::keyboard::KeyCode;

use super::TitleHost;
use crate::app::gui::{BUTTON_H, Confirm, Key, Look, Rect, Screen, Size, Step, Widget, fit};
use crate::render::ui::{Color, Ui, WHITE};

const LIST_W: f32 = 200.0;
const ROW_H: f32 = 36.0;
const HEADER: f32 = 33.0;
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
            dir: choice.dir,
            focused: None,
            scroll: [0, 0],
            pointer_x: 0.0,
            width: 0.0,
            checked: Instant::now(),
        }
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
        let mut model = self.model.borrow_mut();
        match id {
            Id::Available(i) => {
                let Some(pack) = model.unselected().get(i).map(|p| (*p).clone()) else { return Step::Stay };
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
                                Step::Pop
                            },
                        )
                        .no("No"),
                    );
                }
                model.select(&pack.id);
            }
            Id::Selected(i) => {
                let Some(id) = model.shown_selected().get(i).map(|p| p.id.clone()) else { return Step::Stay };
                model.unselect(&id);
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
        let model = self.model.borrow();
        let rows = Self::rows(size);
        let top = HEADER + LIST_HEADER + 4.0;
        let mut out = Vec::new();
        let lists = [model.unselected().len(), model.shown_selected().len()];
        for (side, &count) in lists.iter().enumerate() {
            let x = Self::list_x(sw, side == 1);
            let first = self.scroll[side].min(count.saturating_sub(rows));
            for (row, i) in (first..count.min(first + rows)).enumerate() {
                let id = if side == 0 { Id::Available(i) } else { Id::Selected(i) };
                out.push(Widget::custom(id, [x, top + row as f32 * ROW_H, LIST_W, ROW_H]));
            }
        }
        let cx = (sw / 2.0).floor();
        let y = (sh - FOOTER + (FOOTER - BUTTON_H) / 2.0).floor();
        out.push(
            Widget::button(Id::OpenFolder, [cx - 154.0, y, 150.0, BUTTON_H], "Open Pack Folder")
                .tooltip("(Place pack files here)"),
        );
        out.push(Widget::button(Id::Done, [cx + 4.0, y, 150.0, BUTTON_H], "Done").enabled(!model.selected.is_empty()));
        out
    }

    fn activate(&mut self, host: &mut H, id: Id) -> Step<H> {
        match id {
            Id::OpenFolder => {
                host.open_path(&self.dir);
                Step::Stay
            }
            Id::Done => {
                let config = self.model.borrow().config();
                *self.out.borrow_mut() = Some(PackChoice { dir: self.dir.clone(), config });
                Step::Pop
            }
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
        let id = self.model.borrow().shown_selected().get(i).map(|p| p.id.clone());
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
        let count = {
            let model = self.model.borrow();
            if side == 0 { model.unselected().len() } else { model.shown_selected().len() }
        };
        self.scroll[side] = self.scroll[side].min(count);
        true
    }

    fn tick(&mut self, _: &mut H) -> Step<H> {
        // `PackSelectionScreen.tick`: look at the folder every second.
        if self.checked.elapsed() >= Duration::from_secs(1) {
            self.checked = Instant::now();
            let now = signature(&self.dir);
            if now != self.seen {
                self.seen = now;
                self.model.borrow_mut().rescan();
            }
        }
        Step::Stay
    }

    fn draw(&self, _: &H, ui: &mut Ui, (sw, sh): Size, _: f32) {
        let cx = (sw / 2.0).floor();
        let info = "Drag and drop files into this window to add packs";
        ui.text(cx - (Ui::text_width(info) / 2.0).floor(), 20.0, info, GREY);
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
        let model = self.model.borrow();
        let pack = match id {
            Id::Available(i) => model.unselected().get(i).map(|p| (*p).clone()),
            Id::Selected(i) => model.shown_selected().get(i).map(|p| (*p).clone()),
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
        let d = crate::render::ui::DEFAULT_ICON_RECT;
        ui.image(x + 2.0, y + 2.0, 32.0, 32.0, [d.x as f32, d.y as f32, d.w as f32, d.h as f32], WHITE);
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

    #[test]
    fn long_descriptions_take_two_lines() {
        let lines = wrap(&"word ".repeat(80), 150.0);
        assert_eq!(lines.len(), 2);
        assert!(lines[1].ends_with("..."));
    }
}
