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
//! Reset to Default.
//!
//! v1.8 Track 4: the lists are the Resource Packs screen's (Java's one
//! `PackSelectionScreen` draws both): a hovered or focused row shows its
//! arrows over the icon, which select, unselect and move the pack; a
//! click elsewhere on a row only selects it (Enter or A moves it across);
//! the lists scroll by the wheel or by dragging their bars; and the check
//! runs off the main thread under Java's "Validating selected data
//! packs..." screen ([`Validating`]).

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use voxelcraft::datapack::{DataPackConfig, Location, Pack, Repository};
use winit::keyboard::KeyCode;

use super::TitleHost;
use crate::app::gui::{BUTTON_H, Confirm, Key, Look, Raw, Rect, Screen, Size, Step, TextField, Widget, fit, style};
use crate::app::options::pack_drop;
use crate::app::options::resource_packs::{
    Dir, PackWatcher, Side, arrow, dragged_scroll, index, layer_icon, list_rect, max_scroll, pack_icon, row_rect,
    scroll_bar, unknown_icon, unknown_icon_pixels, vanilla_icon,
};
use crate::render::ui::{self, Color, Ui, WHITE};
use voxelcraft::resource_pack::strings;

const ROW_H: f32 = 36.0;
const SEARCH_MAX: usize = 64;
/// The buttons' band under the lists.
const FOOTER: f32 = 33.0;
const GREY: Color = [0xAA as f32 / 255.0, 0xAA as f32 / 255.0, 0xAA as f32 / 255.0, 1.0];
const LINE_GREY: Color = ui::rgb(style::token::MENU_DIM);
/// `TransferableSelectionList`'s incompatible row backdrop (0xFF770000).
const INCOMPATIBLE: Color = [0x77 as f32 / 255.0, 0.0, 0.0, 1.0];
const RED: Color = [1.0, 0x55 as f32 / 255.0, 0x55 as f32 / 255.0, 1.0];
/// `TransferableSelectionList.PackEntry`'s veil over a hovered icon.
const HOVER_FILL: u32 = 0xA090_9090;

/// What Create New World keeps between visits: the temporary pack folder
/// and the chosen configuration.
#[derive(Clone, Debug)]
pub(in crate::app) struct PackChoice {
    pub dir: PathBuf,
    pub config: DataPackConfig,
    /// v1.13 Track 8: the installed mods, whose data is always on.
    pub mods: Vec<Arc<voxelcraft::mods::Mod>>,
}

/// Apply the same defaults and automatic discoveries as world startup.
/// Only check the selection when the player opens or creates a world.
pub(super) fn has_dimensions(
    dir: Option<PathBuf>,
    config: &DataPackConfig,
    mods: &[Arc<voxelcraft::mods::Mod>],
) -> bool {
    if mods.is_empty() && !dir.as_ref().is_some_and(|dir| dir.is_dir()) {
        return false;
    }
    let mut repo = Repository::new(dir);
    repo.set_mods(mods);
    repo.configure(config, |_| {});
    repo.has_dimensions()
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
        let Some((i, j)) = self.shift_of(id, up) else { return false };
        self.selected.swap(i, j);
        true
    }

    /// Where [`Model::shift`] would move `id` from and to, if it can
    /// (`canMoveUp` / `canMoveDown`).
    fn shift_of(&self, id: &str, up: bool) -> Option<(usize, usize)> {
        let i = self.selected.iter().position(|s| s == id)?;
        let j = if up { i + 1 } else { i.wrapping_sub(1) };
        let fixed = |id: &String| self.repo.pack(id).is_some_and(|p| p.fixed);
        (j < self.selected.len() && !fixed(&self.selected[i]) && !fixed(&self.selected[j])).then_some((i, j))
    }

    /// `canUnselect`: selected and not required.
    fn can_unselect(&self, id: &str) -> bool {
        self.selected.iter().any(|s| s == id) && self.repo.pack(id).is_some_and(|p| !p.required)
    }

    /// `showHoverOverlay`: every pack but one both fixed and required.
    fn shows_overlay(&self, id: &str) -> bool {
        self.repo.pack(id).is_none_or(|p| !p.fixed || !p.required)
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
        let enabled = self.selected.iter().filter(|id| self.repo.is_saved(id)).cloned().collect();
        DataPackConfig { enabled, disabled }
    }
}

pub(in crate::app) struct DataPacksScreen {
    model: Rc<RefCell<Model>>,
    out: Rc<RefCell<Option<PackChoice>>>,
    dir: PathBuf,
    focused: Option<Id>,
    /// v1.8 Track 4: each list's scroll, in UI pixels.
    scroll: [f32; 2],
    pointer: (f32, f32),
    /// The screen's size in UI pixels, as the pointer last saw it.
    size: Size,
    /// The list whose scroll bar is held, and the pointer's last height.
    dragging: Option<(Side, f32)>,
    watcher: PackWatcher,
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
        let watcher = PackWatcher::new(Some(&choice.dir));
        let mut repo = Repository::new(Some(choice.dir.clone()));
        repo.set_mods(&choice.mods);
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
        // v1.13 Track 8: the mods' data above vanilla, in load order.
        model.repo.set_selected(&model.selected);
        model.selected = model.repo.selected_ids().to_vec();
        Self {
            model: Rc::new(RefCell::new(model)),
            out,
            watcher,
            initial: choice.config,
            search: TextField::new(SEARCH_MAX).hint(strings::get("gui.packSelection.search")),
            icons: None,
            dropped: Rc::default(),
            dir: choice.dir,
            focused: None,
            scroll: [0.0; 2],
            pointer: (0.0, 0.0),
            size: (0.0, 0.0),
            dragging: None,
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
                Location::Mod(m) => {
                    pack_icon(host, &mut slot, &pack.id, voxelcraft::mods::listing::icon(m).ok().flatten())
                }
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
    /// is; a changed one is loaded first, under [`Validating`], and kept
    /// only if that works.
    fn done<H: TitleHost>(&mut self) -> Step<H> {
        let config = self.model.borrow().config();
        if config == self.initial {
            let mods = self.model.borrow().repo.mods().to_vec();
            *self.out.borrow_mut() = Some(PackChoice { dir: self.dir.clone(), config, mods });
            return Step::Pop;
        }
        let mut repo = self.model.borrow().repo.clone();
        repo.set_selected(&config.enabled);
        Step::replace(Validating {
            out: Rc::clone(&self.out),
            dir: self.dir.clone(),
            back: self.initial.clone(),
            config,
            mods: repo.mods().to_vec(),
            result: check_in_background(repo),
        })
    }

    /// The choice Done keeps, or why loading it failed.
    #[cfg(test)]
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

    /// A row's list and index.
    fn row(id: Id) -> Option<(Side, usize)> {
        match id {
            Id::Available(k) => Some((Side::Available, k)),
            Id::Selected(k) => Some((Side::Selected, k)),
            _ => None,
        }
    }

    fn row_count(&self, side: Side) -> usize {
        self.shown(side == Side::Selected).len()
    }

    fn clamp_scroll(&mut self, size: Size) {
        for side in [Side::Available, Side::Selected] {
            let max = max_scroll(self.row_count(side), size);
            let s = &mut self.scroll[index(side)];
            *s = s.clamp(0.0, max);
        }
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
        let cx = (sw / 2.0).floor();
        let mut out = vec![Widget::field(Id::Search, [cx - 100.0, 30.0, 200.0, 15.0])];
        for side in [Side::Available, Side::Selected] {
            let [_, ly, _, lh] = list_rect(side, size);
            let scroll = self.scroll[index(side)];
            for k in 0..self.row_count(side) {
                let [x, y, w, h] = row_rect(side, k, size, scroll);
                // Only the part inside the list takes the mouse.
                let (top, bottom) = (y.max(ly), (y + h).min(ly + lh));
                if bottom <= top {
                    continue;
                }
                let id = if side == Side::Available { Id::Available(k) } else { Id::Selected(k) };
                out.push(Widget::custom(id, [x, top, w, bottom - top]));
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

    /// v1.8 Track 4: `PackEntry.mouseClicked`: the icon's zones select,
    /// unselect and move the pack; a click elsewhere only selects the row.
    fn click(&mut self, host: &mut H, id: Id) -> Step<H> {
        let Some((side, k)) = Self::row(id) else { return self.activate(host, id) };
        let Some(pack) = self.shown(side == Side::Selected).get(k).map(|p| p.id.clone()) else { return Step::Stay };
        self.focused = Some(id);
        let [x, y, ..] = row_rect(side, k, self.size, self.scroll[index(side)]);
        // The content starts 2 pixels into the row.
        let (rx, ry) = (self.pointer.0 - (x + 2.0), self.pointer.1 - (y + 2.0));
        let on_icon = (0.0..32.0).contains(&rx) && (0.0..32.0).contains(&ry);
        if !on_icon || !self.model.borrow().shows_overlay(&pack) {
            return Step::Stay;
        }
        if side == Side::Available {
            return self.toggle(id);
        }
        let mut model = self.model.borrow_mut();
        if rx < 16.0 {
            model.unselect(&pack);
        } else {
            model.shift(&pack, ry < 16.0);
        }
        Step::Stay
    }

    fn pointer(&mut self, _: &mut H, at: (f32, f32), held: bool, size: Size) {
        // A held scroll bar follows the pointer.
        if let Some((side, last)) = self.dragging {
            if held {
                let [_, y, _, h] = list_rect(side, size);
                let max = max_scroll(self.row_count(side), size);
                let s = &mut self.scroll[index(side)];
                *s = dragged_scroll(*s, max, y, h, at.1, at.1 - last);
                self.dragging = Some((side, at.1));
            } else {
                self.dragging = None;
            }
        }
        self.pointer = at;
        self.size = size;
        self.clamp_scroll(size);
    }

    /// A press on a list's scroll bar holds it
    /// (`AbstractScrollArea.updateScrolling`) instead of reaching the rows.
    fn raw(&mut self, _: &mut H, input: Raw) -> Option<Step<H>> {
        let Raw::Mouse(winit::event::MouseButton::Left) = input else { return None };
        let (px, py) = self.pointer;
        for side in [Side::Available, Side::Selected] {
            let [x, y, w, h] = list_rect(side, self.size);
            let scrollable = max_scroll(self.row_count(side), self.size) > 0.0;
            if scrollable && px >= x + w - 6.0 && px <= x + w && py >= y && py < y + h {
                self.dragging = Some((side, py));
                return Some(Step::Stay);
            }
        }
        None
    }

    fn wheel(&mut self, _: &mut H, (_, lines): (f32, f32)) -> bool {
        let size = self.size;
        for side in [Side::Available, Side::Selected] {
            let [x, y, w, h] = list_rect(side, size);
            let (px, py) = self.pointer;
            if px >= x && px < x + w && py >= y && py < y + h {
                // Java scrolls a list by half a row a notch.
                let max = max_scroll(self.row_count(side), size);
                let s = &mut self.scroll[index(side)];
                *s = (*s - lines * ROW_H / 2.0).clamp(0.0, max);
                return true;
            }
        }
        false
    }

    fn tick(&mut self, host: &mut H) -> Step<H> {
        // v1.7 Track 4: the confirmed drop, copied into the folder.
        let mut next = Step::Stay;
        let dropped = self.dropped.borrow_mut().take();
        if let Some(files) = dropped {
            let (copied, then) = pack_drop::finish(&files, &self.dir, |title, folder| host.toast(&title, &folder));
            if copied {
                self.watcher = PackWatcher::new(Some(&self.dir));
                self.model.borrow_mut().rescan();
                self.icons = None;
            }
            next = then;
        }
        // `PackSelectionScreen.tick`: look at the folder every second.
        if self.watcher.changed(Some(&self.dir)) {
            self.model.borrow_mut().rescan();
            self.icons = None;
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

    fn draw(&self, _: &H, ui: &mut Ui, size: Size, _: f32) {
        let cx = (size.0 / 2.0).floor();
        let info = "Drag and drop files into this window to add packs";
        ui.text(cx - (Ui::text_width(info) / 2.0).floor(), 17.0, info, GREY);
        for (side, title) in [(Side::Available, "Available"), (Side::Selected, "Selected")] {
            let [x, y, w, h] = list_rect(side, size);
            style::list_box(ui, [x, y, w, h]);
            let start = ui.verts.len();
            // Scrolls with the rows, as in Java.
            style::list_title(ui, [x, y, w, h], y + 6.0 - self.scroll[index(side)], title);
            ui.clip(start, [x, y, w, h]);
            scroll_bar(ui, [x, y, w, h], self.scroll[index(side)], max_scroll(self.row_count(side), size));
        }
    }

    fn draw_custom(&self, _: &H, ui: &mut Ui, id: Id, _: Rect, look: Look) {
        let Some((side, k)) = Self::row(id) else { return };
        let Some(pack) = self.shown(side == Side::Selected).get(k).cloned() else { return };
        let size = ui.size();
        let start = ui.verts.len();
        let [x, y, w, h] = row_rect(side, k, size, self.scroll[index(side)]);
        let scrollable = max_scroll(self.row_count(side), size) > 0.0;
        let compatible = pack.compatibility.is_compatible();
        style::row(ui, [x, y, w, h], false, look.hovered, look.focused);
        let (cx, cy) = (x + 2.0, y + 2.0);
        if !compatible {
            ui.rect(cx - 1.0, cy - 1.0, w - 2.0, 34.0, INCOMPATIBLE);
        }
        // v1.7 Track 4: the pack's icon.
        let icon = self.icons.as_ref().and_then(|i| i.get(&pack.id).copied().flatten()).unwrap_or_else(unknown_icon);
        ui.image(cx, cy, 32.0, 32.0, icon, WHITE);
        let (mut title, mut description, mut colour) = (pack.title.clone(), pack.extended_description(), LINE_GREY);
        let model = self.model.borrow();
        if model.shows_overlay(&pack.id) && (look.hovered || look.focused) {
            // v1.8 Track 4: the veil and the arrows of `PackEntry`.
            ui.rect(cx, cy, 32.0, 32.0, style::argb(HOVER_FILL));
            let (rx, ry) = (self.pointer.0 - cx, self.pointer.1 - cy);
            let on_icon = (0.0..32.0).contains(&rx) && (0.0..32.0).contains(&ry) && look.hovered;
            if !compatible {
                title = "Incompatible".to_string();
                description = pack.compatibility.description().to_string();
                colour = RED;
            }
            if side == Side::Available {
                arrow(ui, cx + 16.0, cy + 16.0, Dir::Right, on_icon);
            } else {
                if model.can_unselect(&pack.id) {
                    arrow(ui, cx + 8.0, cy + 16.0, Dir::Left, on_icon && rx < 16.0);
                }
                if model.shift_of(&pack.id, true).is_some() {
                    arrow(ui, cx + 24.0, cy + 8.0, Dir::Up, on_icon && rx >= 16.0 && ry < 16.0);
                }
                if model.shift_of(&pack.id, false).is_some() {
                    arrow(ui, cx + 24.0, cy + 24.0, Dir::Down, on_icon && rx >= 16.0 && ry >= 16.0);
                }
            }
        }
        let room = 157.0 - if scrollable { 6.0 } else { 0.0 };
        ui.text(cx + 34.0, cy + 1.0, &fit(&title, room), WHITE);
        for (n, line) in wrap(&description, room).iter().take(2).enumerate() {
            ui.text(cx + 34.0, cy + 12.0 + n as f32 * 9.0, line, colour);
        }
        ui.clip(start, list_rect(side, size));
    }
}

/// Loads `repo`'s selection on a worker thread and sends what is wrong
/// with it (nothing when it loads), as Java's `WorldLoader.load` runs on
/// its background executor.
fn check_in_background(repo: Repository) -> std::sync::mpsc::Receiver<Vec<String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let check = move || voxelcraft::datapack::DataPacks::load(&repo).validation_problems();
    let worker = {
        let (tx, check) = (tx.clone(), check.clone());
        // As much stack as the main thread has, where a world opens with them.
        std::thread::Builder::new().name("data pack check".into()).stack_size(8 << 20).spawn(move || {
            let _ = tx.send(check());
        })
    };
    if let Err(e) = worker {
        log::warn!("couldn't start the data pack check's thread: {e}");
        let _ = tx.send(check());
    }
    rx
}

/// v1.8 Track 4: Java's `GenericMessageScreen` with
/// `dataPack.validation.working` ("Validating selected data packs..."),
/// shown by `CreateWorldScreen.tryApplyNewDataPacks` while the new
/// selection loads. A selection that loads goes back to Create New World
/// with it; one that doesn't opens [`ValidationFailed`]. Escape does
/// nothing (`shouldCloseOnEsc` is false).
pub(in crate::app) struct Validating {
    out: Rc<RefCell<Option<PackChoice>>>,
    dir: PathBuf,
    /// The choice the screen opened with, for Go Back.
    back: DataPackConfig,
    /// The choice being checked.
    config: DataPackConfig,
    mods: Vec<Arc<voxelcraft::mods::Mod>>,
    result: std::sync::mpsc::Receiver<Vec<String>>,
}

impl<H: TitleHost> Screen<H> for Validating {
    type Id = FailedId;

    fn title(&self, _: &H) -> String {
        strings::get("dataPack.validation.working")
    }

    fn widgets(&self, _: &H, _: Size) -> Vec<Widget<FailedId>> {
        Vec::new()
    }

    fn activate(&mut self, _: &mut H, _: FailedId) -> Step<H> {
        Step::Stay
    }

    fn back(&mut self, _: &mut H) -> Step<H> {
        Step::Stay
    }

    fn tick(&mut self, _: &mut H) -> Step<H> {
        use std::sync::mpsc::TryRecvError;
        let problems = match self.result.try_recv() {
            Ok(problems) => problems,
            Err(TryRecvError::Empty) => return Step::Stay,
            Err(TryRecvError::Disconnected) => vec!["the check stopped before it finished".to_string()],
        };
        if problems.is_empty() {
            let mods = self.mods.clone();
            *self.out.borrow_mut() = Some(PackChoice { dir: self.dir.clone(), config: self.config.clone(), mods });
            return Step::Pop;
        }
        for p in &problems {
            log::warn!("Failed to validate datapack: {p}");
        }
        Step::replace(ValidationFailed {
            out: Rc::clone(&self.out),
            dir: self.dir.clone(),
            back: self.back.clone(),
            mods: self.mods.clone(),
        })
    }

    /// The message sits in the middle of the screen.
    fn title_y(&self, (_, sh): Size, _: f32) -> f32 {
        (sh / 2.0).floor() - 4.0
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
    mods: Vec<Arc<voxelcraft::mods::Mod>>,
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
        let choice = PackChoice { dir: self.dir.clone(), config, mods: self.mods.clone() };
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
    use std::time::Duration;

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
    fn editing_folder_metadata_refreshes_both_lists_without_changing_the_selection() {
        use std::io::Write;
        use std::time::SystemTime;
        use voxelcraft::datapack::repository::new_pack_mcmeta;

        let mut host = crate::app::title::tests::Host::new("pack-edit");
        let dir = pack_dir("edit");
        // Rewrite the same file at the same length. Both modification
        // times predate the folder, so taking the newer timestamp loses it.
        let edit = |name: &str, text: &str, seconds| {
            let mut file = std::fs::File::create(dir.join(name).join("pack.mcmeta")).unwrap();
            file.write_all(new_pack_mcmeta(text).as_bytes()).unwrap();
            file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)).unwrap();
        };
        for name in ["a", "b"] {
            edit(name, "green", 1_600_000_000);
        }
        let config =
            DataPackConfig { enabled: vec!["vanilla".into(), "file/a".into()], disabled: vec!["file/b".into()] };
        let choice = PackChoice { dir: dir.clone(), config: config.clone(), mods: Vec::new() };
        let mut screen = DataPacksScreen::new(Rc::default(), choice);
        let mut poll = |screen: &mut DataPacksScreen| {
            screen.watcher.elapse_interval();
            screen.tick(&mut host);
        };
        screen.search.set("amber");
        assert!(screen.shown(true).is_empty() && screen.shown(false).is_empty());
        for (name, selected) in [("b", false), ("a", true)] {
            edit(name, "amber", 1_600_000_010);
            poll(&mut screen);
            assert!(screen.shown(selected).is_empty(), "wait for the write to finish");
            poll(&mut screen);
            let shown = screen.shown(selected);
            assert_eq!(shown.len(), 1);
            assert_eq!(shown[0].id, format!("file/{name}"));
            assert_eq!(shown[0].description, "amber");
            assert_eq!(screen.model.borrow().config(), config);
        }
        // A coarse filesystem can give two writes the same timestamp.
        edit("b", "Amber", 1_600_000_010);
        poll(&mut screen);
        poll(&mut screen);
        assert_eq!(screen.shown(false)[0].description, "Amber");
        assert_eq!(screen.model.borrow().config(), config);
        edit("b", "dark amber", 1_600_000_010);
        poll(&mut screen);
        poll(&mut screen);
        assert_eq!(screen.shown(false)[0].description, "dark amber");
        assert_eq!(screen.shown(true)[0].description, "amber");
        assert_eq!(screen.model.borrow().config(), config);

        // The writer truncates the selected pack just before a poll.
        std::fs::write(dir.join("a/pack.mcmeta"), []).unwrap();
        poll(&mut screen);
        assert_eq!(screen.model.borrow().config(), config);
        edit("a", "light amber", 1_600_000_011);
        poll(&mut screen);
        assert_eq!(screen.shown(true)[0].description, "amber");
        poll(&mut screen);
        assert_eq!(screen.shown(true)[0].description, "light amber");
        assert_eq!(screen.model.borrow().config(), config);
        let _ = std::fs::remove_dir_all(&dir);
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

    /// v1.13 Track 8: a mod's data stays right above vanilla, whatever is
    /// chosen, and isn't in what the world will save.
    #[test]
    fn a_mods_data_can_be_seen_and_not_moved() {
        let dir = pack_dir("mods");
        let mods = dir.with_extension("mods");
        std::fs::create_dir_all(mods.join("gems/data/gems/recipe")).unwrap();
        let manifest = br#"{"id": "gems", "name": "Gems", "version": "1.0.0", "api": 1}"#;
        std::fs::write(mods.join("gems/mod.json"), manifest).unwrap();
        std::fs::write(mods.join("gems/data/gems/recipe/x.json"), b"{}").unwrap();
        let installed = voxelcraft::mods::Installed::load(&mods);
        let config = DataPackConfig { enabled: vec!["vanilla".into(), "file/a".into()], disabled: vec![] };
        let choice = PackChoice { dir: dir.clone(), config, mods: installed.mods().to_vec() };
        let screen = DataPacksScreen::new(Rc::default(), choice);
        let mut m = screen.model.borrow_mut();
        assert_eq!(m.selected, ["vanilla", "mod/gems", "file/a", "file/b"]);
        m.unselect("mod/gems");
        assert!(!m.shift("mod/gems", true) && !m.shift("file/a", false) && !m.can_unselect("mod/gems"));
        m.unselect("file/b");
        m.rescan();
        assert_eq!(m.selected, ["vanilla", "mod/gems", "file/a"]);
        assert_eq!(
            (m.config().enabled, m.config().disabled),
            (vec!["vanilla".into(), "file/a".into()], vec!["file/b".into()])
        );
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&mods);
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
        let mut screen =
            DataPacksScreen::new(Rc::clone(&out), PackChoice { dir: dir.clone(), config, mods: Vec::new() });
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

    /// v1.8 Track 4: the arrows a row shows (`PackEntry`'s `canSelect`,
    /// `canUnselect`, `canMoveUp`, `canMoveDown` and `showHoverOverlay`).
    #[test]
    fn rows_show_the_arrows_that_work() {
        let dir = pack_dir("arrows");
        let mut repo = Repository::new(Some(dir.clone()));
        repo.reload();
        let mut m = Model { repo, selected: vec!["vanilla".into()] };
        // The built-in pack is fixed and required: no veil, no arrows.
        assert!(!m.shows_overlay("vanilla") && m.shows_overlay("file/a"));
        assert!(!m.can_unselect("vanilla") && !m.can_unselect("file/a"), "a isn't selected yet");
        m.select("file/a");
        m.select("file/b");
        assert!(m.can_unselect("file/a") && m.can_unselect("file/b"));
        // Shown top first: b, a, vanilla. b moves down only, a up only
        // (the built-in pack below it is fixed).
        assert_eq!((m.shift_of("file/b", true), m.shift_of("file/b", false)), (None, Some((2, 1))));
        assert_eq!((m.shift_of("file/a", true), m.shift_of("file/a", false)), (Some((1, 2)), None));
        assert_eq!((m.shift_of("vanilla", true), m.shift_of("vanilla", false)), (None, None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// v1.8 Track 4: the check behind "Validating selected data packs..."
    /// runs off the thread that asked and answers with what is wrong.
    #[test]
    fn the_check_runs_in_the_background() {
        let dir = pack_dir("background");
        std::fs::create_dir_all(dir.join("b/data/x/worldgen/biome")).unwrap();
        std::fs::write(dir.join("b/data/x/worldgen/biome/broken.json"), b"{ not json").unwrap();
        let mut repo = Repository::new(Some(dir.clone()));
        repo.reload();
        repo.set_selected(&["vanilla", "file/a"]);
        let wait = Duration::from_secs(60);
        assert_eq!(check_in_background(repo.clone()).recv_timeout(wait).unwrap(), Vec::<String>::new());
        repo.set_selected(&["vanilla", "file/a", "file/b"]);
        let problems = check_in_background(repo).recv_timeout(wait).unwrap();
        assert!(problems.iter().any(|p| p.contains("broken")), "{problems:?}");
        assert_eq!(strings::get("dataPack.validation.working"), "Validating selected data packs...");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn long_descriptions_take_two_lines() {
        let lines = wrap(&"word ".repeat(80), 150.0);
        assert_eq!(lines.len(), 2);
        assert!(lines[1].ends_with("..."));
    }
}
