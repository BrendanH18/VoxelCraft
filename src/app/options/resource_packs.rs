//! v1.6 Track 4 (DEF-05): Java 26.3's resource pack screen
//! (`PackSelectionScreen` with two `TransferableSelectionList`s over a
//! `PackSelectionModel`), opened with Options' Resource Packs....
//!
//! Java's layout: the title, the search field (200 x 15) and the two
//! 200-wide lists, Available at `width / 2 - 15 - 200` and Selected at
//! `width / 2 + 15`, between a 49-pixel header and a 33-pixel footer
//! holding Open Pack Folder and Done. Each row is 36 pixels: the pack's
//! icon (`pack.png`, or the unknown-pack icon), its name and two lines of
//! description in grey; an incompatible pack's row has a dark red
//! backing. Hovering a row's icon shows Java's arrows: select (the whole
//! icon) on Available, and on Selected unselect (left half), move up (top
//! right) and move down (bottom right); a click on one does it. Enter
//! selects or unselects the focused row and Shift+Up/Down moves it.
//! Selecting an incompatible pack asks first. The folder is read again
//! when its contents change while the screen is open. Done (and Escape)
//! commits the lists, saves them as `resourcePacks` and
//! `incompatibleResourcePacks`, and reloads the packs if the selection
//! changed.
//!
//! v1.7 Track 4: files dropped on the window are offered and copied in
//! as Java does (`onFilesDrop`, [`super::pack_drop`]), with Java's "Drag
//! and drop..." line under the title, and each list's scroll bar can be
//! dragged (`AbstractScrollArea.mouseDragged`).
//!
//! Differences: the arrows are drawn shapes rather than Java's sprites.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

use winit::keyboard::KeyCode;

use super::{OptionsHost, close, pack_drop};
use crate::app::gui::{BUTTON_H, Confirm, Key, Look, Raw, Rect, Screen, Size, Step, TextField, Widget, fit, style};
use crate::render::ui::{self, Color, Ui, WHITE};
use voxelcraft::resource_pack::meta::Compatibility;
use voxelcraft::resource_pack::{Repository, SelectionModel, VANILLA, strings};

/// `HeaderAndFooterLayout`: the header (`4 + 9 + 4 + 9 + 4 + 15 + 4`)
/// and the default footer.
const HEADER: f32 = 49.0;
const FOOTER: f32 = 33.0;
const LIST_W: f32 = 200.0;
const ROW_H: f32 = 36.0;
/// The list's title row (`(int) (9 * 1.5)`) under the list's 4-pixel top.
const LIST_TITLE: f32 = 13.0;
const SEARCH_MAX: usize = 64;
/// Java's description grey (-8355712) and incompatible backing (-8978432).
const GREY: Color = ui::rgb(style::token::MENU_DIM);
const INCOMPATIBLE_FILL: u32 = 0xFF77_0000;
/// `ChatFormatting.DARK_RED`.
const DARK_RED: Color = [0.667, 0.0, 0.0, 1.0];
/// The icon's hover fill (-1601138544).
const HOVER_FILL: u32 = 0xA090_9090;
/// Java reloads 20 ticks after the last change. We poll once a second
/// and reload on the first quiet interval after an edit.
const WATCH_EVERY: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Side {
    Available,
    Selected,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Id {
    Search,
    /// A row: its list and index among the rows the search lets through.
    Row(Side, usize),
    OpenFolder,
    Done,
}

/// The screen's copy of the packs and its lists.
struct State {
    repo: Repository,
    model: SelectionModel,
    /// Each pack's icon in the UI atlas (`None`: the unknown-pack icon).
    icons: HashMap<String, Option<[f32; 4]>>,
    watcher: PackWatcher,
}

pub(in crate::app) struct ResourcePacks {
    state: Option<State>,
    search: TextField,
    pointer: (f32, f32),
    /// The screen's size in UI pixels, as the pointer last saw it.
    size: Size,
    /// Each list's scroll, in UI pixels.
    scroll: [f32; 2],
    /// The focused row's pack.
    focused: Option<String>,
    /// An incompatible pack the player confirmed selecting.
    confirmed: Rc<RefCell<Option<String>>>,
    /// v1.7 Track 4: dropped files the player agreed to add.
    dropped: pack_drop::Pending,
    /// v1.7 Track 4: the list whose scroll bar is held, and the pointer's
    /// last height.
    dragging: Option<(Side, f32)>,
}

impl Default for ResourcePacks {
    fn default() -> Self {
        Self {
            state: None,
            search: TextField::new(SEARCH_MAX).hint(strings::get("gui.packSelection.search")),
            pointer: (-1.0, -1.0),
            size: (0.0, 0.0),
            scroll: [0.0; 2],
            focused: None,
            confirmed: Rc::default(),
            dropped: Rc::default(),
            dragging: None,
        }
    }
}

/// The unknown-pack icon's cell (the packs' icons use the cells after it).
pub(in crate::app) fn unknown_icon() -> [f32; 4] {
    rect_part(ui::pack_icon_slot(0))
}

/// The built-in pack's icon: the game's own grass block side.
pub(in crate::app) fn vanilla_icon() -> [f32; 4] {
    rect_part(ui::pack_icon_slot(1))
}

pub(in crate::app) fn rect_part(r: ui::ImageRect) -> [f32; 4] {
    [r.x as f32, r.y as f32, r.w as f32, r.h as f32]
}

/// Both pack screens watch the root and each immediate folder (Java 26.4.1
/// `PackSelectionScreen.Watcher`). Poll the files shown in the lists once a
/// second. An in-place edit leaves the folder's timestamp alone, and even
/// the newer of the file and folder timestamps can hide a change.
pub(in crate::app) struct PackWatcher {
    listing: Vec<PackFile>,
    checked: Instant,
    pending: bool,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct PackFile {
    path: PathBuf,
    modified: Option<SystemTime>,
    len: u64,
    description: Option<u64>,
}

impl PackFile {
    fn new(path: PathBuf, meta: &std::fs::Metadata) -> Self {
        // Short edits on coarse filesystems can preserve both timestamp
        // and length. Sample only regular metadata files, bounding the
        // work per folder even when a pack has an enormous filter list.
        let description = if meta.is_file() && path.ends_with("pack.mcmeta") {
            use std::hash::{DefaultHasher, Hasher};
            use std::io::Read;
            std::fs::File::open(&path).ok().and_then(|file| {
                let mut bytes = Vec::new();
                file.take(64 * 1024).read_to_end(&mut bytes).ok()?;
                let mut hash = DefaultHasher::new();
                hash.write(&bytes);
                Some(hash.finish())
            })
        } else {
            None
        };
        Self { path, modified: meta.modified().ok(), len: meta.len(), description }
    }
}

impl PackWatcher {
    pub(in crate::app) fn new(dir: Option<&Path>) -> Self {
        let mut watcher = Self { listing: Vec::new(), checked: Instant::now(), pending: false };
        let Some(entries) = dir.and_then(|dir| std::fs::read_dir(dir).ok()) else { return watcher };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            let path = entry.path();
            if meta.is_dir() {
                for file in ["pack.mcmeta", "pack.png"] {
                    let child = path.join(file);
                    if let Ok(info) = std::fs::symlink_metadata(&child) {
                        watcher.listing.push(PackFile::new(child, &info));
                    }
                }
            }
            watcher.listing.push(PackFile::new(path, &meta));
        }
        watcher.listing.sort_unstable();
        watcher
    }

    pub(in crate::app) fn changed(&mut self, dir: Option<&Path>) -> bool {
        if self.checked.elapsed() < WATCH_EVERY {
            return false;
        }
        // In-place saves can truncate pack.mcmeta before rewriting it.
        // Rescanning that intermediate file would drop the selection.
        let mut next = Self::new(dir);
        next.pending = self.listing != next.listing;
        let reload = self.pending && !next.pending;
        *self = next;
        reload
    }

    #[cfg(test)]
    pub(in crate::app) fn elapse_interval(&mut self) {
        self.checked -= WATCH_EVERY;
    }
}

/// A 64 x 64 icon from the 16 x 16 texture layer `layer`.
pub(in crate::app) fn layer_icon(layer: u16) -> Vec<u8> {
    let mut out = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64 {
        for x in 0..64 {
            out.extend_from_slice(&crate::render::textures::texel(layer, x / 4, y / 4));
        }
    }
    out
}

/// An original unknown-pack icon: a grey tile with a question mark.
pub(in crate::app) fn unknown_icon_pixels() -> Vec<u8> {
    const MARK: [&str; 7] = ["01110", "10001", "00001", "00110", "00100", "00000", "00100"];
    let mut out = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64usize {
        for x in 0..64usize {
            let edge = x < 2 || y < 2 || x >= 62 || y >= 62;
            let (mx, my) = (x.wrapping_sub(17) / 6, y.wrapping_sub(11) / 6);
            let mark = mx < 5 && my < 7 && MARK[my].as_bytes()[mx] == b'1';
            let c: [u8; 4] = if mark {
                [0xE0, 0xE0, 0xE0, 0xFF]
            } else if edge {
                [0x3A, 0x3A, 0x3A, 0xFF]
            } else {
                [0x6B, 0x6B, 0x6B, 0xFF]
            };
            out.extend_from_slice(&c);
        }
    }
    out
}

/// `PackSelectionScreen.loadPackIcon`: a pack's square `pack.png`, put in
/// the next free atlas cell (`slot`, counting up), or `None` for the
/// unknown-pack icon.
pub(in crate::app) fn pack_icon<H: OptionsHost>(
    host: &mut H,
    slot: &mut usize,
    id: &str,
    png: Option<Vec<u8>>,
) -> Option<[f32; 4]> {
    let image = png.and_then(|bytes| match voxelcraft::resource_pack::textures::decode_png(&bytes) {
        Ok(i) if i.w == i.h => Some(i),
        Ok(i) => {
            log::warn!("Failed to load icon from pack {id}: must be square, is {} x {}", i.w, i.h);
            None
        }
        Err(e) => {
            log::warn!("Failed to load icon from pack {id}: {e}");
            None
        }
    })?;
    if *slot >= ui::PACK_ICON_SLOTS {
        return None;
    }
    let rect = ui::pack_icon_slot(*slot);
    *slot += 1;
    host.upload_ui_image(rect, &image.resized(64, 64).px.concat());
    Some(rect_part(rect))
}

impl State {
    fn new<H: OptionsHost>(host: &mut H) -> State {
        let mut repo = host.resource_packs().unwrap_or_else(|| Repository::new(None));
        // `PackSelectionScreen.reload`: the folder is read as the screen opens.
        let watcher = PackWatcher::new(repo.dir.as_deref());
        repo.reload();
        let model = SelectionModel::new(&repo);
        host.upload_ui_image(ui::pack_icon_slot(0), &unknown_icon_pixels());
        host.upload_ui_image(ui::pack_icon_slot(1), &layer_icon(voxelcraft::world::block::tex::GRASS_SIDE));
        let mut state = State { watcher, repo, model, icons: HashMap::new() };
        state.load_icons(host);
        state
    }

    /// `PackSelectionScreen.loadPackIcon`: each pack's square `pack.png`,
    /// scaled to the atlas cell.
    fn load_icons<H: OptionsHost>(&mut self, host: &mut H) {
        self.icons.clear();
        let mut slot = 2;
        for pack in self.repo.available.values() {
            if pack.id == VANILLA {
                self.icons.insert(pack.id.clone(), Some(vanilla_icon()));
                continue;
            }
            let part = pack_icon(host, &mut slot, &pack.id, pack.icon());
            self.icons.insert(pack.id.clone(), part);
        }
    }
}

/// Where each list sits, `[x, y, w, h]`.
pub(in crate::app) fn list_rect(side: Side, (sw, sh): Size) -> Rect {
    let x = match side {
        Side::Available => (sw / 2.0).floor() - 15.0 - LIST_W,
        Side::Selected => (sw / 2.0).floor() + 15.0,
    };
    [x, HEADER, LIST_W, (sh - HEADER - FOOTER).max(0.0)]
}

pub(in crate::app) fn index(side: Side) -> usize {
    match side {
        Side::Available => 0,
        Side::Selected => 1,
    }
}

/// Row `k`'s whole rect (Java's row: the list's width less 4, centred).
pub(in crate::app) fn row_rect(side: Side, k: usize, size: Size, scroll: f32) -> Rect {
    let [x, y, w, _] = list_rect(side, size);
    [x + 2.0, y + 4.0 + LIST_TITLE + k as f32 * ROW_H - scroll, w - 4.0, ROW_H]
}

pub(in crate::app) fn max_scroll(rows: usize, size: Size) -> f32 {
    let [.., h] = list_rect(Side::Available, size);
    (4.0 + LIST_TITLE + rows as f32 * ROW_H + 4.0 - h).max(0.0)
}

/// `AbstractScrollArea.scrollerHeight`: the thumb's height for a list
/// `h` high scrolling `max` (content `h + max`).
pub(in crate::app) fn scroller_height(h: f32, max: f32) -> f32 {
    ((h * h / (h + max)).floor()).clamp(32.0, (h - 8.0).max(32.0))
}

/// `AbstractScrollArea.mouseDragged` while the bar is held: the pointer
/// moved by `dy` to `y` over a list at `top` `h` high; the new scroll.
pub(in crate::app) fn dragged_scroll(scroll: f32, max: f32, top: f32, h: f32, y: f32, dy: f32) -> f32 {
    if y < top {
        return 0.0;
    }
    if y > top + h {
        return max;
    }
    let scale = (max.max(1.0) / (h - scroller_height(h, max))).max(1.0);
    (scroll + dy * scale).clamp(0.0, max)
}

impl ResourcePacks {
    fn ensure<H: OptionsHost>(&mut self, host: &mut H) {
        if self.state.is_none() {
            self.state = Some(State::new(host));
        }
    }

    /// The rows the search lets through (`filterEntries`: the id, title or
    /// description holding the text, ignoring case), top first.
    fn rows(&self, side: Side) -> Vec<&str> {
        let Some(s) = &self.state else { return Vec::new() };
        let list = match side {
            Side::Available => &s.model.unselected,
            Side::Selected => &s.model.selected,
        };
        let query = self.search.text().to_lowercase();
        list.iter()
            .filter(|id| {
                query.trim().is_empty()
                    || id.to_lowercase().contains(&query)
                    || s.repo.pack(id).is_some_and(|p| {
                        p.title.to_lowercase().contains(&query) || p.description.to_lowercase().contains(&query)
                    })
            })
            .map(String::as_str)
            .collect()
    }

    fn row_id(&self, side: Side, k: usize) -> Option<String> {
        self.rows(side).get(k).map(|s| s.to_string())
    }

    fn clamp_scroll(&mut self, size: Size) {
        for side in [Side::Available, Side::Selected] {
            let max = max_scroll(self.rows(side).len(), size);
            let s = &mut self.scroll[index(side)];
            *s = s.clamp(0.0, max);
        }
    }

    /// `handlePackSelection`: an incompatible pack asks first.
    fn select<H: OptionsHost>(&mut self, id: &str) -> Step<H> {
        let Some(s) = &mut self.state else { return Step::Stay };
        let Some(pack) = s.repo.pack(id) else { return Step::Stay };
        if pack.compatibility.is_compatible() {
            s.model.select(&s.repo, id);
            return Step::Stay;
        }
        let key = match pack.compatibility {
            Compatibility::TooOld => "pack.incompatible.confirm.old",
            Compatibility::TooNew => "pack.incompatible.confirm.new",
            _ => "pack.incompatible.confirm.unknown",
        };
        let confirmed = self.confirmed.clone();
        let id = id.to_string();
        Step::push(
            Confirm::new(
                strings::get("pack.incompatible.confirm.title"),
                vec![strings::get(key).replace("Minecraft", "VoxelCraft")],
                strings::get("gui.yes"),
                move |_| {
                    *confirmed.borrow_mut() = Some(id);
                    Step::Stay
                },
            )
            .no(strings::get("gui.no")),
        )
    }

    /// `keyboardSelection`.
    fn toggle<H: OptionsHost>(&mut self, id: &str) -> Step<H> {
        let Some(s) = &mut self.state else { return Step::Stay };
        if s.model.can_select(id) {
            return self.select(id);
        }
        if s.model.can_unselect(&s.repo, id) {
            s.model.unselect(&s.repo, id);
        }
        Step::Stay
    }

    /// Done and Escape (`onClose`): commit, save and apply.
    fn done<H: OptionsHost>(&mut self, host: &mut H) -> Step<H> {
        self.ensure(host);
        if let Some(s) = self.state.take() {
            host.commit_resource_packs(s.repo, &s.model);
        }
        close(host)
    }
}

impl<H: OptionsHost> Screen<H> for ResourcePacks {
    type Id = Id;

    fn title(&self, _: &H) -> String {
        strings::get("resourcePack.title")
    }

    fn widgets(&self, _: &H, size: Size) -> Vec<Widget<Id>> {
        let (sw, sh) = size;
        let cx = (sw / 2.0).floor();
        let mut out = vec![Widget::field(Id::Search, [cx - 100.0, 30.0, 200.0, 15.0])];
        for side in [Side::Available, Side::Selected] {
            let [_, ly, _, lh] = list_rect(side, size);
            let scroll = self.scroll[index(side)];
            for k in 0..self.rows(side).len() {
                let [x, y, w, h] = row_rect(side, k, size, scroll);
                // Only the part inside the list takes the mouse.
                let (top, bottom) = (y.max(ly), (y + h).min(ly + lh));
                if bottom <= top {
                    continue;
                }
                out.push(Widget::custom(Id::Row(side, k), [x, top, w, bottom - top]));
            }
        }
        let y = (sh - FOOTER + (FOOTER - BUTTON_H) / 2.0).floor();
        let folder = self.state.as_ref().is_some_and(|s| s.repo.dir.is_some());
        out.push(
            Widget::button(Id::OpenFolder, [cx - 154.0, y, 150.0, BUTTON_H], strings::get("pack.openFolder"))
                .enabled(folder)
                .tooltip(strings::get("pack.folderInfo")),
        );
        let any = self.state.as_ref().is_none_or(|s| !s.model.selected.is_empty());
        out.push(Widget::button(Id::Done, [cx + 4.0, y, 150.0, BUTTON_H], strings::get("gui.done")).enabled(any));
        out
    }

    fn activate(&mut self, host: &mut H, id: Id) -> Step<H> {
        self.ensure(host);
        match id {
            Id::Search => Step::Stay,
            Id::Row(side, k) => match self.row_id(side, k) {
                Some(pack) => self.toggle(&pack),
                None => Step::Stay,
            },
            Id::OpenFolder => {
                if let Some(dir) = self.state.as_ref().and_then(|s| s.repo.dir.clone()) {
                    let _ = std::fs::create_dir_all(&dir);
                    host.open_folder(&dir);
                }
                Step::Stay
            }
            Id::Done => self.done(host),
        }
    }

    /// `PackEntry.mouseClicked`: the icon's zones.
    fn click(&mut self, host: &mut H, id: Id) -> Step<H> {
        self.ensure(host);
        let Id::Row(side, k) = id else { return self.activate(host, id) };
        let Some(pack) = self.row_id(side, k) else { return Step::Stay };
        self.focused = Some(pack.clone());
        let size = self.size;
        let [x, y, ..] = row_rect(side, k, size, self.scroll[index(side)]);
        // The content starts 2 pixels into the row.
        let (rx, ry) = (self.pointer.0 - (x + 2.0), self.pointer.1 - (y + 2.0));
        let Some(s) = &mut self.state else { return Step::Stay };
        if !shows_overlay(&s.repo, &pack) || !(0.0..32.0).contains(&rx) || !(0.0..32.0).contains(&ry) {
            return Step::Stay;
        }
        if s.model.can_select(&pack) {
            return self.select(&pack);
        }
        if rx < 16.0 && s.model.can_unselect(&s.repo, &pack) {
            s.model.unselect(&s.repo, &pack);
        } else if rx >= 16.0 && ry < 16.0 && s.model.can_move_up(&s.repo, &pack) {
            s.model.move_up(&s.repo, &pack);
        } else if rx >= 16.0 && ry >= 16.0 && s.model.can_move_down(&s.repo, &pack) {
            s.model.move_down(&s.repo, &pack);
        }
        Step::Stay
    }

    fn focus(&mut self, _: &mut H, id: Id) {
        if let Id::Row(side, k) = id {
            self.focused = self.row_id(side, k);
        }
    }

    fn field(&mut self, id: Id) -> Option<&mut TextField> {
        (id == Id::Search).then_some(&mut self.search)
    }

    fn field_ref(&self, id: Id) -> Option<&TextField> {
        (id == Id::Search).then_some(&self.search)
    }

    fn back(&mut self, host: &mut H) -> Step<H> {
        self.done(host)
    }

    /// Shift+Up and Shift+Down move the focused row's pack.
    fn typed(&mut self, host: &mut H, key: &Key) -> bool {
        if !key.shift || !matches!(key.code, KeyCode::ArrowUp | KeyCode::ArrowDown) {
            return false;
        }
        self.ensure(host);
        let (Some(pack), Some(s)) = (self.focused.clone(), &mut self.state) else { return false };
        if !s.model.is_selected(&pack) {
            return false;
        }
        if key.code == KeyCode::ArrowUp {
            s.model.move_up(&s.repo, &pack);
        } else {
            s.model.move_down(&s.repo, &pack);
        }
        true
    }

    fn pointer(&mut self, host: &mut H, at: (f32, f32), held: bool, size: Size) {
        self.ensure(host);
        // v1.7 Track 4: a held scroll bar follows the pointer.
        if let Some((side, last)) = self.dragging {
            if held {
                let [_, y, _, h] = list_rect(side, size);
                let max = max_scroll(self.rows(side).len(), size);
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

    /// v1.7 Track 4: a press on a list's scroll bar holds it
    /// (`AbstractScrollArea.updateScrolling`) instead of reaching the rows.
    fn raw(&mut self, _: &mut H, input: Raw) -> Option<Step<H>> {
        let Raw::Mouse(winit::event::MouseButton::Left) = input else { return None };
        let (px, py) = self.pointer;
        for side in [Side::Available, Side::Selected] {
            let [x, y, w, h] = list_rect(side, self.size);
            let scrollable = max_scroll(self.rows(side).len(), self.size) > 0.0;
            if scrollable && px >= x + w - 6.0 && px <= x + w && py >= y && py < y + h {
                self.dragging = Some((side, py));
                return Some(Step::Stay);
            }
        }
        None
    }

    /// v1.7 Track 4: `onFilesDrop`.
    fn dropped(&mut self, _: &mut H, files: Vec<PathBuf>) -> Step<H> {
        pack_drop::confirm(files, &self.dropped)
    }

    fn wheel(&mut self, _: &mut H, (_, lines): (f32, f32)) -> bool {
        let size = self.size;
        for side in [Side::Available, Side::Selected] {
            let [x, y, w, h] = list_rect(side, size);
            let (px, py) = self.pointer;
            if px >= x && px < x + w && py >= y && py < y + h {
                // Java scrolls a list by half a row a notch.
                let max = max_scroll(self.rows(side).len(), size);
                let s = &mut self.scroll[index(side)];
                *s = (*s - lines * ROW_H / 2.0).clamp(0.0, max);
                return true;
            }
        }
        false
    }

    fn tick(&mut self, host: &mut H) -> Step<H> {
        self.ensure(host);
        if let Some(id) = self.confirmed.borrow_mut().take()
            && let Some(s) = &mut self.state
        {
            s.model.select(&s.repo, &id);
        }
        // v1.7 Track 4: the confirmed drop, copied into the folder and
        // read again (`PackSelectionScreen.reload`).
        let dropped = self.dropped.borrow_mut().take();
        if let Some(files) = dropped
            && let Some(dir) = self.state.as_ref().and_then(|s| s.repo.dir.clone())
        {
            let (copied, next) = pack_drop::finish(&files, &dir, |title, folder| host.system_toast(&title, &folder));
            if copied && let Some(mut s) = self.state.take() {
                s.watcher = PackWatcher::new(s.repo.dir.as_deref());
                s.model.find_new_packs(&mut s.repo);
                s.load_icons(host);
                self.state = Some(s);
            }
            return next;
        }
        // `PackSelectionScreen.tick`'s watcher: read the folder again
        // when it changed, keeping the lists' order (`findNewPacks`).
        let changed = self.state.as_mut().is_some_and(|s| s.watcher.changed(s.repo.dir.as_deref()));
        if changed && let Some(mut s) = self.state.take() {
            s.model.find_new_packs(&mut s.repo);
            s.load_icons(host);
            self.state = Some(s);
        }
        Step::Stay
    }

    fn initial_focus(&self) -> Option<Id> {
        Some(Id::Search)
    }

    fn title_y(&self, _: Size, _: f32) -> f32 {
        4.0
    }

    fn draw(&self, _: &H, ui: &mut Ui, size: Size, _: f32) {
        // v1.7 Track 4: Java's grey `pack.dropInfo` line under the title.
        let info = strings::get("pack.dropInfo").replace("Minecraft", "VoxelCraft");
        ui.text(((size.0 - Ui::text_width(&info)) / 2.0).floor(), 17.0, &info, ui::rgb(0xAAAAAA));
        for side in [Side::Available, Side::Selected] {
            let [x, y, w, h] = list_rect(side, size);
            style::list_box(ui, [x, y, w, h]);
            let start = ui.verts.len();
            let title = strings::get(match side {
                Side::Available => "pack.available.title",
                Side::Selected => "pack.selected.title",
            });
            style::list_title(ui, [x, y, w, h], y + 6.0 - self.scroll[index(side)], &title);
            ui.clip(start, [x, y, w, h]);
            let rows = self.rows(side).len();
            scroll_bar(ui, [x, y, w, h], self.scroll[index(side)], max_scroll(rows, size));
        }
    }

    fn draw_custom(&self, _: &H, ui: &mut Ui, id: Id, _: Rect, look: Look) {
        let Id::Row(side, k) = id else { return };
        let (Some(s), Some(pack_id)) = (&self.state, self.rows(side).get(k).copied()) else { return };
        let Some(pack) = s.repo.pack(pack_id) else { return };
        let size = ui.size();
        let start = ui.verts.len();
        let scroll = self.scroll[index(side)];
        let [x, y, w, h] = row_rect(side, k, size, scroll);
        let scrollable = max_scroll(self.rows(side).len(), size) > 0.0;
        style::row(ui, [x, y, w, h], false, look.hovered, look.focused);
        let (cx, cy) = (x + 2.0, y + 2.0);
        let content_w = w - 4.0;
        let compatible = pack.compatibility.is_compatible();
        if !compatible {
            ui.rect(cx - 1.0, cy - 1.0, content_w + 2.0, 34.0, style::argb(INCOMPATIBLE_FILL));
        }
        let icon = s.icons.get(pack_id).copied().flatten().unwrap_or_else(unknown_icon);
        ui.image(cx, cy, 32.0, 32.0, icon, WHITE);
        let mut name = pack.title.clone();
        let mut name_colour = WHITE;
        let mut description = pack.extended_description();
        if shows_overlay(&s.repo, pack_id) && (look.hovered || look.focused) {
            ui.rect(cx, cy, 32.0, 32.0, style::argb(HOVER_FILL));
            let (rx, ry) = (self.pointer.0 - cx, self.pointer.1 - cy);
            let on_icon = (0.0..32.0).contains(&rx) && (0.0..32.0).contains(&ry) && look.hovered;
            if !compatible {
                name = strings::get("pack.incompatible");
                name_colour = DARK_RED;
                description = strings::get(&format!("pack.incompatible.{}", pack.compatibility.key()))
                    .replace("Minecraft", "VoxelCraft");
            }
            if s.model.can_select(pack_id) {
                arrow(ui, cx + 16.0, cy + 16.0, Dir::Right, on_icon);
            } else {
                if s.model.can_unselect(&s.repo, pack_id) {
                    arrow(ui, cx + 8.0, cy + 16.0, Dir::Left, on_icon && rx < 16.0);
                }
                if s.model.can_move_up(&s.repo, pack_id) {
                    arrow(ui, cx + 24.0, cy + 8.0, Dir::Up, on_icon && rx >= 16.0 && ry < 16.0);
                }
                if s.model.can_move_down(&s.repo, pack_id) {
                    arrow(ui, cx + 24.0, cy + 24.0, Dir::Down, on_icon && rx >= 16.0 && ry >= 16.0);
                }
            }
        }
        let room = 157.0 - if scrollable { 6.0 } else { 0.0 };
        ui.text(cx + 34.0, cy + 1.0, &fit(&name, room), name_colour);
        for (i, line) in crate::app::gui::wrap(&description, room).iter().take(2).enumerate() {
            ui.text(cx + 34.0, cy + 12.0 + i as f32 * 9.0, line.trim_start(), GREY);
        }
        ui.clip(start, list_rect(side, size));
    }
}

/// A list's scroll bar down its right edge, when it has `max` to scroll
/// (`AbstractScrollArea.extractScrollbar`).
pub(in crate::app) fn scroll_bar(ui: &mut Ui, [x, y, w, h]: Rect, scroll: f32, max: f32) {
    if max <= 0.0 {
        return;
    }
    // `scrollerHeight` and `scrollBarY`.
    let thumb = scroller_height(h, max);
    let t = (y + ((scroll.clamp(0.0, max)).floor() * (h - thumb) / max).floor()).max(y);
    let left = x + w - 5.0;
    style::scroll_bar(ui, [left, y, 4.0, h], [left, t, 4.0, thumb], false);
}

/// `showHoverOverlay`: every pack but one both fixed and required.
fn shows_overlay(repo: &Repository, id: &str) -> bool {
    repo.pack(id).is_none_or(|p| !p.fixed || !p.required)
}

#[derive(Clone, Copy)]
pub(in crate::app) enum Dir {
    Left,
    Right,
    Up,
    Down,
}

/// An arrow centred on `(x, y)`, white when the mouse is on its zone.
pub(in crate::app) fn arrow(ui: &mut Ui, x: f32, y: f32, dir: Dir, hot: bool) {
    let colour = if hot { WHITE } else { [0.8, 0.8, 0.8, 1.0] };
    // A triangle of 1, 3, 5, 7 and 9-pixel lines.
    for i in 0..5 {
        let (len, off) = (1.0 + 2.0 * i as f32, i as f32);
        match dir {
            Dir::Right => ui.rect(x - 2.0 + (4.0 - off), y - off, 1.0, len, colour),
            Dir::Left => ui.rect(x - 2.0 + off, y - off, 1.0, len, colour),
            Dir::Up => ui.rect(x - off, y - 2.0 + off, len, 1.0, colour),
            Dir::Down => ui.rect(x - off, y - 2.0 + (4.0 - off), len, 1.0, colour),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// v1.7 Track 4: the scroll bar as `AbstractScrollArea` sizes and drags
    /// it.
    #[test]
    fn scroll_bars_size_and_drag_as_javas() {
        // A list 100 high with 300 more to scroll: the thumb is 100²/400.
        assert_eq!(scroller_height(100.0, 300.0), 32.0, "at least 32");
        assert_eq!(scroller_height(200.0, 200.0), 100.0);
        assert_eq!(scroller_height(100.0, 0.0), 92.0, "at most 8 short of the list");
        // Dragging moves the content by the share the thumb's travel
        // stands for: 200 to scroll over 100 of travel, so 2 per pixel.
        assert_eq!(dragged_scroll(50.0, 200.0, 10.0, 200.0, 60.0, 5.0), 60.0);
        assert_eq!(dragged_scroll(50.0, 200.0, 10.0, 200.0, 60.0, -100.0), 0.0, "clamped");
        // Above or below the list: the top or the bottom.
        assert_eq!(dragged_scroll(50.0, 200.0, 10.0, 200.0, 5.0, 1.0), 0.0);
        assert_eq!(dragged_scroll(50.0, 200.0, 10.0, 200.0, 211.0, -1.0), 200.0);
        // Little to scroll: never less than a pixel per pixel.
        assert_eq!(dragged_scroll(0.0, 10.0, 0.0, 200.0, 50.0, 4.0), 4.0);
    }
}
