//! v1.4 Track 3: Java 26.3's advancement screen (`AdvancementsScreen`,
//! `AdvancementTab`, `AdvancementWidget`), opened with the Advancements key
//! or from the Game Menu, with original drawing.
//!
//! Beside Java's mouse, the keyboard and a controller can move between the
//! tabs and the advancements, which shows their cards and scrolls to them.

pub(super) mod art;
mod finish;
mod tree;

use std::time::{Duration, Instant};

use voxelcraft::advancement::{self as adv, Advancement, AdvancementId, Frame, Progress};
use voxelcraft::font;
use winit::event::MouseButton;

use super::Game;
use super::gui::style::{self, srgb};
use super::gui::{self, BUTTON_H, BUTTON_W, FOOTER, Look, Raw, Rect, Screen, Size, Step, Widget, inside};
use super::keys::{Action, Input};
use crate::inventory::Stack;
use crate::render::ui::{Ui, WHITE, shade};
use crate::world::block::Block;

/// The window, and the part of it the tree shows in.
const WINDOW: (f32, f32) = (252.0, 140.0);
const INSIDE: Rect = [9.0, 18.0, 234.0, 113.0];
const TITLE: &str = "Advancements";

/// `text` in lines of at most `max` pixels (`Font.split`).
pub(super) fn lines(text: &str, max: i32) -> Vec<String> {
    let mut rest = text;
    let mut out = Vec::new();
    while !rest.is_empty() {
        let line = font::first_line(rest, max);
        out.push(line.to_string());
        rest = &rest[line.len()..];
        rest = rest.strip_prefix(' ').unwrap_or(rest);
    }
    out
}

/// `AdvancementWidget.findOptimalLines`: the split nearest `wanted` wide.
fn card_lines(text: &str, wanted: i32) -> Vec<String> {
    let mut best: Option<(i32, Vec<String>)> = None;
    for margin in [0, 10, -10, 25, -25] {
        let split = lines(text, wanted - margin);
        let off = (widest(&split) - wanted).abs();
        if off <= 10 {
            return split;
        }
        if best.as_ref().is_none_or(|(b, _)| off < *b) {
            best = Some((off, split));
        }
    }
    best.map_or_else(Vec::new, |(_, split)| split)
}

fn widest(lines: &[String]) -> i32 {
    lines.iter().map(|l| font::width(l)).max().unwrap_or(0)
}

/// What an advancement's icon shows, its components included.
fn icon(id: AdvancementId) -> Option<Stack> {
    static ICONS: adv::PerTree<Vec<Option<Stack>>> = adv::PerTree::new();
    adv::per_tree(&ICONS, |tree| tree.iter().map(make_icon).collect())[id.0 as usize]
}

fn make_icon(a: &Advancement) -> Option<Stack> {
    let components = &a.icon_components;
    if components["minecraft:banner_patterns"].is_array() {
        // Both are the ominous banner.
        return Some(voxelcraft::content::banner_patterns::ominous_banner());
    }
    let mut stack = Stack::new(a.icon?, 1);
    if let Some(sides) = components["minecraft:pot_decorations"].as_object() {
        let side = |name: &str| {
            let id = sides.get(name)?["id"].as_str()?.trim_start_matches("minecraft:");
            let item = voxelcraft::java_registry::item(id, &id.replace('_', " "))?;
            Some(Stack::new(item, 1))
        };
        let sides = ["back", "left", "right", "front"].map(side);
        stack = stack.with_payload(voxelcraft::inventory::components::Payload::Pot(Box::new(
            voxelcraft::inventory::components::PotDecorations { sides },
        )));
    }
    Some(stack)
}

/// The texture behind a tab, in the game's own art: Java's backgrounds are
/// these blocks' textures.
fn background(root: AdvancementId) -> Block {
    match adv::get(root).background.as_deref().and_then(|b| b.rsplit('/').next()) {
        Some("nether") => Block::NETHERRACK,
        Some("end") => Block::END_STONE,
        Some("adventure") => Block::SAND,
        Some("husbandry") => Block::DIRT,
        _ => Block::STONE,
    }
}

/// One tab: the advancements the player sees, parents first, and how far
/// the tree is scrolled.
struct Tab {
    root: AdvancementId,
    nodes: Vec<(AdvancementId, i32, i32)>,
    /// Smallest and largest x and y.
    min: (i32, i32),
    max: (i32, i32),
    scroll: (f64, f64),
}

impl Tab {
    fn new(root: AdvancementId, seen: &[bool]) -> Self {
        let mut nodes: Vec<_> = (0..adv::all().len() as u16)
            .map(AdvancementId)
            .filter(|&id| seen[id.0 as usize] && tree::root(id) == root)
            .map(|id| {
                let (column, row) = tree::position(id);
                (id, (column * 28.0).floor() as i32, (row * 27.0).floor() as i32)
            })
            .collect();
        nodes.sort_by_key(|n| n.1);
        let by = |f: fn(&(AdvancementId, i32, i32)) -> i32| nodes.iter().map(f);
        let min = (by(|n| n.1).min().unwrap_or(0), by(|n| n.2).min().unwrap_or(0));
        let max = (by(|n| n.1).max().unwrap_or(0) + 28, by(|n| n.2).max().unwrap_or(0) + 27);
        // Centred, until it's first scrolled.
        let scroll = (f64::from(117 - (max.0 + min.0) / 2), f64::from(56 - (max.1 + min.1) / 2));
        Self { root, nodes, min, max, scroll }
    }

    fn scroll(&mut self, dx: f64, dy: f64) {
        if self.max.0 - self.min.0 > 234 {
            self.scroll.0 = (self.scroll.0 + dx).min(0.0).max(f64::from(234 - self.max.0));
        }
        if self.max.1 - self.min.1 > 113 {
            self.scroll.1 = (self.scroll.1 + dy).min(0.0).max(f64::from(113 - self.max.1));
        }
    }

    fn offset(&self) -> (i32, i32) {
        (self.scroll.0.floor() as i32, self.scroll.1.floor() as i32)
    }

    /// Scrolls an advancement into view.
    fn reveal(&mut self, id: AdvancementId) {
        let Some(&(_, x, y)) = self.nodes.iter().find(|n| n.0 == id) else { return };
        let (ox, oy) = self.offset();
        let into = |at: i32, size: i32, room: i32| (-at).max(0) + (room - size - at).min(0);
        self.scroll(f64::from(into(ox + x, 29, 234)), f64::from(into(oy + y, 26, 113)));
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Id {
    Done,
    Tab(usize),
    Node(AdvancementId),
}

pub(super) struct Advancements {
    tabs: Vec<Tab>,
    selected: usize,
    /// The progress the tabs were built from.
    revision: Option<u32>,
    /// The advancement tree they were built from ([`adv::tree_key`]).
    tree: usize,
    /// The advancement whose card shows, and how dark the rest is.
    hovered: Option<AdvancementId>,
    fade: f32,
    ticked: Instant,
    /// Chosen with the keyboard or a controller, until the mouse moves.
    focused: Option<AdvancementId>,
    mouse: (f32, f32),
    /// The left button is down on the window, and has moved.
    dragging: bool,
    size: Size,
    /// v1.5 Track 5: the split-screen player whose progress this shows
    /// (`None`: the player at the keyboard).
    player: Option<String>,
}

impl Advancements {
    /// `view` is a tab, or an advancement to show the card of (captures).
    pub fn new(progress: &Progress, view: Option<&str>) -> Self {
        let mut screen = Self {
            tabs: Vec::new(),
            selected: 0,
            revision: None,
            tree: adv::tree_key(),
            hovered: None,
            fade: 0.0,
            ticked: Instant::now(),
            focused: None,
            mouse: (-1.0, -1.0),
            dragging: false,
            size: (0.0, 0.0),
            player: None,
        };
        screen.refresh(progress);
        if let Some(id) = view.and_then(|v| adv::by_key(v).or_else(|| adv::by_key(&format!("{v}/root")))) {
            screen.selected = screen.tabs.iter().position(|t| t.root == tree::root(id)).unwrap_or(0);
            if adv::by_key(view.unwrap_or_default()).is_some() {
                screen.show(id);
            }
        }
        screen
    }

    /// v1.5 Track 5: split-screen player `name`'s own screen, in their view.
    pub fn of_player(game: &Game, name: &str) -> Self {
        Self { player: Some(name.to_string()), ..Self::new(game.progress_of(Some(name)), None) }
    }

    fn progress<'a>(&self, game: &'a Game) -> &'a Progress {
        game.progress_of(self.player.as_deref())
    }

    /// Rebuilds the tabs after progress, keeping the selected one and each
    /// tab's place.
    fn refresh(&mut self, progress: &Progress) {
        let tree_key = adv::tree_key();
        if self.revision == Some(progress.revision) && self.tree == tree_key {
            return;
        }
        self.revision = Some(progress.revision);
        let seen = tree::visible(|id| progress.is_done(id));
        let mut old = std::mem::take(&mut self.tabs);
        // v1.6: a reload changed the tree, so the old ids name nothing.
        if std::mem::replace(&mut self.tree, tree_key) != tree_key {
            old.clear();
            self.hovered = None;
            self.focused = None;
        }
        let selected = old.get(self.selected).map(|t| t.root);
        self.tabs = tree::roots().filter(|r| seen[r.0 as usize]).map(|r| Tab::new(r, &seen)).collect();
        for tab in &mut self.tabs {
            if let Some(before) = old.iter().find(|t| t.root == tab.root) {
                tab.scroll = before.scroll;
            }
        }
        self.selected = self.tabs.iter().position(|t| Some(t.root) == selected).unwrap_or(0);
    }

    /// Whether a reload changed the tree since the tabs were built.
    fn stale(&self) -> bool {
        self.tree != adv::tree_key()
    }

    fn show(&mut self, id: AdvancementId) {
        self.focused = Some(id);
        if let Some(tab) = self.tabs.get_mut(self.selected) {
            tab.reveal(id);
        }
    }

    fn window((sw, sh): Size) -> (f32, f32) {
        (((sw - WINDOW.0) / 2.0).floor(), ((sh - WINDOW.1) / 2.0).floor())
    }

    /// The tabs, shown once there is more than one.
    fn tab_rects(&self, size: Size) -> impl Iterator<Item = Rect> + use<> {
        let (x, y) = Self::window(size);
        let n = if self.tabs.len() > 1 { self.tabs.len() } else { 0 };
        (0..n).map(move |i| [x + i as f32 * (art::TAB_W + 4.0), y - 28.0, art::TAB_W, art::TAB_H])
    }

    fn done_rect((sw, sh): Size) -> Rect {
        let y = sh - FOOTER + ((FOOTER - BUTTON_H) / 2.0).floor();
        [((sw - BUTTON_W) / 2.0).floor(), y, BUTTON_W, BUTTON_H]
    }

    /// The advancement under the mouse, hidden ones left out.
    fn under_mouse(&self, progress: &Progress) -> Option<AdvancementId> {
        let tab = self.tabs.get(self.selected)?;
        let (wx, wy) = Self::window(self.size);
        let (mx, my) = ((self.mouse.0 - wx - INSIDE[0]).floor(), (self.mouse.1 - wy - INSIDE[1]).floor());
        if mx <= 0.0 || mx >= INSIDE[2] || my <= 0.0 || my >= INSIDE[3] {
            return None;
        }
        let (ox, oy) = tab.offset();
        let over = |&&(id, x, y): &&(AdvancementId, i32, i32)| {
            let (dx, dy) = (mx as i32 - ox - x, my as i32 - oy - y);
            (0..=26).contains(&dx) && (0..=26).contains(&dy) && drawn(progress, id)
        };
        tab.nodes.iter().find(over).map(|n| n.0)
    }

    /// `AdvancementTab.tick`, 20 times a second.
    fn fade_tick(&mut self) {
        self.fade = match self.hovered {
            Some(_) => (self.fade + 0.06).min(0.3),
            None => (self.fade - 0.12).max(0.0),
        };
    }

    fn contents(&self, game: &Game, ui: &mut Ui, (x, y): (f32, f32), tab: &Tab) {
        let start = ui.verts.len();
        let (ox, oy) = tab.offset();
        let layer = background(tab.root).info().tex[0];
        for column in -1..=15 {
            for row in -1..=8 {
                ui.icon(x + (ox % 16 + 16 * column) as f32, y + (oy % 16 + 16 * row) as f32, 16.0, layer, WHITE);
            }
        }
        let at = |id| tab.nodes.iter().find(|n| n.0 == id).map(|n| (n.1 + 13, n.2 + 13));
        // Every black edge lies under every white line.
        for edge in [true, false] {
            for &(id, nx, ny) in &tab.nodes {
                let Some((px, py)) = adv::get(id).parent.and_then(at) else { continue };
                // From the parent along its row, to this row, and along it.
                let (cx, cy, turn) = (nx + 13, ny + 13, px + 17);
                let between = (py.min(cy) + 1, (py - cy).abs() - 1);
                let colour = if edge { srgb(0x000000) } else { WHITE };
                let mut fill = |fx: i32, fy: i32, w: i32, h: i32| {
                    if h > 0 {
                        ui.rect(x + (ox + fx) as f32, y + (oy + fy) as f32, w as f32, h as f32, colour);
                    }
                };
                if edge {
                    fill(px, py - 1, 18, 3);
                    fill(turn + 1, py, 1, 1);
                    fill(turn - 1, cy - 1, cx - turn + 2, 3);
                    fill(turn - 1, between.0, 3, between.1);
                } else {
                    fill(px, py, 18, 1);
                    fill(turn, cy, cx - turn + 1, 1);
                    fill(turn, between.0, 1, between.1);
                }
            }
        }
        let progress = self.progress(game);
        for &(id, nx, ny) in tab.nodes.iter().filter(|n| drawn(progress, n.0)) {
            let (nx, ny) = (x + (ox + nx) as f32, y + (oy + ny) as f32);
            art::frame(ui, nx + 3.0, ny, adv::get(id).frame, progress.is_done(id));
            game.advancement_icon_ui(ui, nx + 8.0, ny + 5.0, id);
        }
        ui.clip(start, [x, y, INSIDE[2], INSIDE[3]]);
    }

    /// `AdvancementWidget.extractHover`: the title bar with its progress,
    /// and the description under it (over it near the window's bottom).
    fn card(&self, game: &Game, ui: &mut Ui, (x, y): (f32, f32), tab: &Tab, id: AdvancementId) {
        let size = ui.size();
        let Some(&(_, nx, ny)) = tab.nodes.iter().find(|n| n.0 == id) else { return };
        let a = adv::get(id);
        let (done, total) = self.progress(game).groups(id);
        let card = Card::new(id);
        let (ox, oy) = tab.offset();
        let (nx, ny) = (ox + nx, oy + ny);
        let bar_h = 9 * card.title.len() as i32 + 17;
        let top = ny + (26 - bar_h) / 2;
        let text_h = 9 * card.description.len() as i32;
        let above = top + bar_h + 6 + text_h >= 113;
        let left_side = Self::window(size).0 as i32 + nx + card.width + 26 >= size.0 as i32;
        let left = if left_side { nx - card.width + 32 } else { nx };
        let w = card.width as f32;
        let at = |px: i32, py: i32| (x + px as f32, y + py as f32);
        let (bx, by) = at(left, if above { top - 6 - text_h } else { top });
        art::card(ui, bx, by, w, (bar_h + 6 + text_h) as f32);
        // Less than two pixels of either colour shows none of it.
        let filled = (done as f32 / total as f32 * w).floor();
        let filled = match () {
            _ if done == total || filled > w - 2.0 => w,
            _ if filled < 2.0 => 0.0,
            _ => filled,
        };
        let (bx, by) = at(left, top);
        art::bar(ui, bx, by, w, bar_h as f32, filled);
        let (fx, fy) = at(nx, ny);
        art::frame(ui, fx + 3.0, fy, a.frame, done == total);
        let mut text = |lines: &[String], px: i32, py: i32, colour| {
            for (i, line) in lines.iter().enumerate() {
                let (tx, ty) = at(px, py + 9 * i as i32);
                ui.text(tx, ty, line, colour);
            }
        };
        text(&card.title, if left_side { left + 5 } else { nx + 32 }, top + 9, WHITE);
        if total > 1 {
            let count = format!("{done}/{total}");
            let right = if left_side { nx } else { nx + card.width - 5 };
            text(std::slice::from_ref(&count), right - font::width(&count), top + 9, WHITE);
        }
        let colour = srgb(if a.frame == Frame::Challenge { 0xAA00AA } else { 0x55FF55 });
        text(&card.description, left + 5, if above { top - text_h + 1 } else { top + bar_h }, colour);
        game.advancement_icon_ui(ui, fx + 8.0, fy + 5.0, id);
    }
}

/// Whether an advancement on a tab has a frame: a hidden one shown for what
/// comes after it has none until it's done.
/// v1.6 Track 6: whose progress a screen shows: the keyboard player's
/// (`own`) for `None`; split-screen player `name`'s while their agent is in
/// the game; and none once it has gone.
fn progress_in<'a>(agents: &'a super::agents::Agents, own: &'a Progress, player: Option<&str>) -> Option<&'a Progress> {
    match player {
        None => Some(own),
        Some(name) => agents.players.get(name).map(|b| &b.agent.session.advancements),
    }
}

fn drawn(progress: &Progress, id: AdvancementId) -> bool {
    !adv::get(id).hidden || progress.is_done(id)
}

fn completed_since(before: &Progress, now: &Progress) -> Vec<AdvancementId> {
    let ids = (0..adv::all().len() as u16).map(AdvancementId);
    ids.filter(|&id| now.is_done(id) && !before.is_done(id)).collect()
}

/// A hover card's text and width.
struct Card {
    title: Vec<String>,
    description: Vec<String>,
    width: i32,
}

impl Card {
    fn new(id: AdvancementId) -> Self {
        let a = adv::get(id);
        let title = lines(&a.title, 163);
        let count = match a.requirements.len() {
            0 | 1 => 0,
            n => font::width(&format!("{n}/{n}")) + 8,
        };
        let wanted = 29 + widest(&title).max(80) + count;
        let description = card_lines(&a.description, wanted);
        let width = wanted.max(widest(&description)) + 8;
        Self { title, description, width }
    }
}

impl Screen<Game> for Advancements {
    type Id = Id;

    fn title(&self, _: &Game) -> String {
        TITLE.into()
    }

    fn widgets(&self, game: &Game, size: Size) -> Vec<Widget<Id>> {
        let mut out = vec![Widget::button(Id::Done, Self::done_rect(size), "Done")];
        // A reload this frame left the tabs' ids for the old tree.
        if self.stale() {
            return out;
        }
        for (i, (rect, tab)) in self.tab_rects(size).zip(&self.tabs).enumerate() {
            out.push(Widget::custom(Id::Tab(i), rect).tooltip(adv::get(tab.root).title.as_str()));
        }
        if let Some(tab) = self.tabs.get(self.selected) {
            let (wx, wy) = Self::window(size);
            let (ox, oy) = tab.offset();
            for &(id, x, y) in tab.nodes.iter().filter(|n| drawn(self.progress(game), n.0)) {
                let at = [wx + INSIDE[0] + (ox + x + 3) as f32, wy + INSIDE[1] + (oy + y) as f32, 26.0, 26.0];
                out.push(Widget::custom(Id::Node(id), at));
            }
        }
        out
    }

    fn activate(&mut self, _: &mut Game, id: Id) -> Step<Game> {
        match id {
            Id::Done => return Step::Pop,
            Id::Tab(i) => self.selected = i,
            Id::Node(_) => {}
        }
        Step::Stay
    }

    fn focus(&mut self, _: &mut Game, id: Id) {
        match id {
            Id::Node(id) => self.show(id),
            _ => self.focused = None,
        }
    }

    fn initial_focus(&self) -> Option<Id> {
        let tab = self.tabs.get(self.selected)?;
        Some(if self.tabs.len() > 1 { Id::Tab(self.selected) } else { Id::Node(tab.root) })
    }

    fn raw(&mut self, game: &mut Game, input: Raw) -> Option<Step<Game>> {
        match input {
            Raw::Key(code) => game.settings.keys.is(Action::Advancements, Input::Key(code)).then_some(Step::Pop),
            // Only Done takes the click as other screens' buttons do.
            Raw::Mouse(MouseButton::Left) if !inside(Self::done_rect(self.size), self.mouse) => {
                if let Some(i) = self.tab_rects(self.size).position(|r| inside(r, self.mouse)) {
                    self.selected = i;
                }
                Some(Step::Stay)
            }
            Raw::Mouse(_) => None,
        }
    }

    fn pointer(&mut self, _: &mut Game, at: (f32, f32), held: bool, size: Size) {
        self.size = size;
        let (dx, dy) = (at.0 - self.mouse.0, at.1 - self.mouse.1);
        if (dx, dy) != (0.0, 0.0) {
            self.focused = None;
            // The first movement only starts the drag.
            if self.dragging
                && held
                && let Some(tab) = self.tabs.get_mut(self.selected)
            {
                tab.scroll(f64::from(dx), f64::from(dy));
            }
            self.dragging = held;
            self.mouse = at;
        }
        self.dragging &= held;
    }

    fn wheel(&mut self, _: &mut Game, (dx, dy): (f32, f32)) -> bool {
        if let Some(tab) = self.tabs.get_mut(self.selected) {
            tab.scroll(f64::from(dx) * 16.0, f64::from(dy) * 16.0);
        }
        true
    }

    fn tick(&mut self, game: &mut Game) -> Step<Game> {
        // v1.6 Track 6: a split-screen player's screen goes with them (it
        // never shows the host's progress in their place).
        if self.player.is_some()
            && progress_in(&game.agents, &game.session.advancements, self.player.as_deref()).is_none()
        {
            return Step::Close;
        }
        let progress = game.progress_of(self.player.as_deref());
        self.refresh(progress);
        self.hovered = self.focused.or_else(|| self.under_mouse(progress));
        const TICK: Duration = Duration::from_millis(50);
        // A long frame is a few ticks at most: the fade takes five.
        for _ in 0..5 {
            if self.ticked.elapsed() < TICK {
                return Step::Stay;
            }
            self.ticked += TICK;
            self.fade_tick();
        }
        self.ticked = Instant::now();
        Step::Stay
    }

    fn draw(&self, game: &Game, ui: &mut Ui, size: Size, _: f32) {
        let (x, y) = Self::window(size);
        let [ix, iy, iw, ih] = INSIDE;
        let (ix, iy) = (x + ix, y + iy);
        style::panel(ui, x, y, WINDOW.0, WINDOW.1);
        ui.rect(ix - 1.0, iy - 1.0, iw + 2.0, ih + 2.0, srgb(0x202020));
        ui.rect(ix, iy, iw + 1.0, ih + 1.0, srgb(0x949494));
        // Until the next tick rebuilds them, tabs from before a reload name
        // ids of the old tree: draw the window empty.
        let tabs: &[Tab] = if self.stale() { &[] } else { &self.tabs };
        let tab = tabs.get(self.selected);
        match tab {
            Some(tab) => self.contents(game, ui, (ix, iy), tab),
            None => {
                ui.rect(ix, iy, iw, ih, srgb(0x000000));
                for (text, ty) in [("There doesn't seem to be anything here...", 52.0), (":(", 104.0)] {
                    ui.text(ix + 117.0 - (font::width(text) / 2) as f32, iy + ty, text, WHITE);
                }
            }
        }
        // The window's shadow on what's inside.
        for (i, alpha) in [109, 78, 52, 31, 15, 5].into_iter().enumerate() {
            let i = i as f32;
            style::outline(ui, [ix + i, iy + i, iw - 2.0 * i, ih - 2.0 * i], shade(alpha as f32 / 255.0));
        }
        for (i, ([tx, ty, ..], tab)) in self.tab_rects(size).zip(tabs).enumerate() {
            art::tab(ui, tx, ty, i == self.selected, i == 0);
            game.advancement_icon_ui(ui, tx + 6.0, ty + 9.0, tab.root);
        }
        let root = tab.map(|t| adv::get(t.root));
        let title = root.as_ref().map_or(TITLE, |a| a.title.as_str());
        style::title(ui, x + 8.0, y + 6.0, title);
        if let Some(tab) = tab {
            ui.rect(ix, iy, iw, ih, shade((self.fade * 255.0).floor() / 255.0));
            if let Some(id) = self.hovered {
                self.card(game, ui, (ix, iy), tab, id);
            }
        }
    }

    fn draw_custom(&self, _: &Game, ui: &mut Ui, id: Id, rect: Rect, look: Look) {
        if matches!(id, Id::Tab(_)) && look.focused {
            gui::focus_frame(ui, [rect[0], rect[1], rect[2], rect[3] - 4.0]);
        }
    }
}

impl Game {
    /// v1.5 Track 5: the advancement progress of the player at the keyboard
    /// (`None`), or of split-screen player `name`: each is its own
    /// `ServerPlayer`, with its own `PlayerAdvancements`.
    ///
    /// v1.6 Track 6: a split-screen player whose agent has gone has no
    /// progress here: an empty one, never the host's.
    pub(super) fn progress_of(&self, player: Option<&str>) -> &Progress {
        static NONE: std::sync::OnceLock<Progress> = std::sync::OnceLock::new();
        progress_in(&self.agents, &self.session.advancements, player)
            .unwrap_or_else(|| NONE.get_or_init(Progress::default))
    }

    /// A LAN guest's progress from the host. Like Java's first packet, the
    /// first brings no toasts; later ones show what was just completed.
    pub(super) fn receive_advancements(&mut self, text: &str) {
        let mut progress = Progress::deserialize(text);
        progress.revision = self.session.advancements.revision.wrapping_add(1);
        let before = std::mem::replace(&mut self.session.advancements, progress);
        if std::mem::replace(&mut self.lan.advancements_synced, true) {
            for id in completed_since(&before, &self.session.advancements) {
                self.show_advancement_toast(id);
            }
        }
    }

    /// The capture flags `--advancement`, `--advancement-view` and `--toast`.
    pub(super) fn start_advancements(&mut self, args: &crate::Args) {
        if !args.advancements.is_empty() {
            let mut progress = self.session.advancements.clone();
            for &(id, n) in &args.advancements {
                let a = adv::get(id);
                for group in a.requirements.iter().take(n) {
                    progress.grant(id, &a.criteria[group[0]].name, 0);
                }
            }
            // Read back, so nothing counts as just completed.
            self.session.advancements = Progress::deserialize(&progress.serialize());
        }
        if let Some(view) = &args.advancement_view {
            self.menu.open(Advancements::new(&self.session.advancements, Some(view)));
        }
        self.toasts.hold = !args.toasts.is_empty();
        for &id in &args.toasts {
            self.show_advancement_toast(id);
        }
    }

    /// An advancement's icon, its item area at (x, y).
    pub(super) fn advancement_icon_ui(&self, ui: &mut Ui, x: f32, y: f32, id: AdvancementId) {
        if let Some(stack) = icon(id) {
            self.stack_ui(ui, x - 1.0, y - 1.0, stack);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(key: &str) -> AdvancementId {
        adv::by_key(key).unwrap()
    }

    /// v1.6 Track 6: a split-screen player's screen shows their own
    /// progress while their agent is in the game, and nothing (never the
    /// host's) once it has gone.
    #[test]
    fn a_split_screen_players_screen_never_shows_the_hosts_progress() {
        let mut agents = super::super::agents::Agents::default();
        agents.insert("Player2".into(), voxelcraft::agent::Agent::new(glam::DVec3::ZERO));
        let host = Progress::default();
        let theirs = progress_in(&agents, &host, Some("Player2")).unwrap();
        assert!(std::ptr::eq(theirs, &agents.players["Player2"].agent.session.advancements));
        assert!(std::ptr::eq(progress_in(&agents, &host, None).unwrap(), &host));
        agents.players.remove("Player2");
        assert!(progress_in(&agents, &host, Some("Player2")).is_none(), "gone: not the host's");
    }

    fn earned(keys: &[&str]) -> Progress {
        let mut p = Progress::default();
        for key in keys {
            for c in &adv::get(id(key)).criteria {
                p.grant(id(key), &c.name, 1);
            }
        }
        p
    }

    #[test]
    fn tabs_open_as_advancements_are_earned() {
        let mut progress = Progress::default();
        let mut s = Advancements::new(&progress, None);
        assert!(s.tabs.is_empty() && s.tab_rects((400.0, 240.0)).next().is_none());
        progress = earned(&["story/root"]);
        s.refresh(&progress);
        assert_eq!((s.tabs.len(), s.tab_rects((400.0, 240.0)).count()), (1, 0), "one tab shows no tab bar");
        // Centred: the root, its child and grandchild, 84 pixels of 234.
        assert_eq!(s.tabs[0].nodes.len(), 3);
        let (tab, y) = (&mut s.tabs[0], |t: &Tab| 56 - (t.min.1 + t.max.1) / 2);
        assert_eq!(tab.offset(), (75, y(tab)));
        tab.scroll(50.0, 50.0);
        assert_eq!(tab.offset(), (75, y(tab)), "a tree that fits doesn't scroll");
        progress = earned(&["story/root", "nether/root", "story/mine_stone"]);
        s.refresh(&progress);
        assert_eq!(s.tabs.len(), 2);
        assert_eq!(s.tabs[s.selected].root, id("story/root"));
    }

    #[test]
    fn a_full_tree_scrolls_to_its_edges_and_to_the_focused_advancement() {
        let tree = adv::all();
        let all: Vec<&str> = tree.iter().map(|a| a.key.as_str()).collect();
        let mut s = Advancements::new(&earned(&all), Some("husbandry"));
        assert_eq!(s.tabs.len(), 5);
        assert_eq!(s.tabs[s.selected].root, id("husbandry/root"));
        let tab = &mut s.tabs[s.selected];
        tab.scroll(1e4, 1e4);
        let vertical = tab.max.1 - tab.min.1 > 113;
        assert!(vertical && tab.scroll.1 == 0.0);
        tab.scroll(-1e4, -1e4);
        assert_eq!(tab.scroll.1, f64::from(113 - tab.max.1));
        for node in tab.nodes.clone() {
            tab.reveal(node.0);
            let (x, y) = (tab.offset().0 + node.1, tab.offset().1 + node.2);
            assert!((0..=205).contains(&x) && (0..=87).contains(&y), "{}: {x},{y}", adv::get(node.0).key);
        }
    }

    #[test]
    fn cards_are_sized_by_their_text() {
        for a in 0..adv::all().len() as u16 {
            let card = Card::new(AdvancementId(a));
            let a = adv::get(AdvancementId(a));
            assert!(card.width >= 117 && widest(&card.description) + 8 <= card.width, "{}", a.key);
            assert_eq!(card.description.join(" "), a.description);
            assert!(icon(adv::by_key(&a.key).unwrap()).is_some());
        }
        assert_eq!(lines("one two", 1000), ["one two"]);
        assert_eq!(lines("one two", font::width("one t")), ["one", "two"]);
    }

    #[test]
    fn a_guest_is_told_of_what_it_just_completed() {
        let before = earned(&["story/root"]);
        let now = Progress::deserialize(&earned(&["story/root", "story/mine_stone"]).serialize());
        assert_eq!(completed_since(&before, &now), [id("story/mine_stone")]);
        assert!(completed_since(&now, &before).is_empty());
    }

    #[test]
    fn every_icon_component_is_drawn() {
        let pot = icon(id("adventure/craft_decorated_pot_using_only_sherds")).unwrap();
        let sides = voxelcraft::inventory::components::PotDecorations::of(&pot).sides;
        assert!(sides.iter().any(Option::is_some));
        assert!(icon(id("adventure/voluntary_exile")).unwrap().banner_patterns().is_some());
    }
}
